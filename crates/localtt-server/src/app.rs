//! The async façade and the single-writer actor (`docs/architecture.md`
//! sections 2 and 6).
//!
//! The actor owns one [`Executor`] (working set and command environment) and
//! the store. It runs on a dedicated thread with a current-thread Tokio
//! runtime. Each command is planned, written to the store and then committed,
//! so the executor is never borrowed across a save/backup. Read services and
//! projections run on the same thread, which keeps every view consistent with
//! the last commit.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use localtt_adapter::{
    character::{CharacterFile, ReadCharacter},
    pdf::PdfFile,
    reference::{EntryError, PackSelection},
    store::{FileFault, FileStore, StoreBackup},
};
use localtt_core::types::{
    AttachedFile,
    CampaignId,
    EntityId,
    FeedEntryId,
    FileId,
    HandoutContent,
    InventoryItem,
    PlayerId,
    RefId,
    RefOrText,
    SpellEntryId,
    StatblockEntity,
    TokenHash,
    UnixTime,
};
use localtt_engine::{
    authz::{
        self,
        CampaignView,
        EntityView,
        EntityViewBody,
        HandoutView,
        InitiativeView,
        RosterAdminEntry,
    },
    casting::CastPlan,
    chat::{ChatCursor, ChatPage},
    commands::{Command, CommandEnv, Event},
    content::{
        BrowseQuery,
        CatalogEntry,
        ContentEntry,
        ContentKind,
        ContentSummary,
        Provenance,
        ReferenceSource,
        SearchQuery,
        SpellSummary,
        browse,
    },
    creation::{CharacterDraft, NewCharacter, create},
    effects::EffectView,
    error::EngineError,
    executor::{Executed, Executor},
    import::{Carried, ImportedSheet, read_sheet, take_character},
    level_up::{LevelUp, LevelUpPlan},
    merge::{CharacterUpdate, MergePlan},
    ports::store::{CampaignSnapshot, CampaignStore},
    rules::SheetCheck,
    services::{self, SheetView},
    state::{LoadedCampaign, WorkingSet},
    transfer::{CharacterExport, LeftOut, export_character},
};
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::Instrument;

pub use crate::projection::{ActorStats, CommandOutcome, FeedPage, StreamEvent};
use crate::{
    compose::wall_clock,
    error::AppError,
    identity::{AuthIndex, Registry, VerifiedSnapshot},
    shelf::{NewEntry, Packs, Shelf},
};

/// How many unread requests the actor channel buffers.
const REQUEST_BUFFER: usize = 64;

/// How many events one subscriber may lag before [`StreamEvent::Lagged`].
const EVENT_BUFFER: usize = 64;

/// The most content hits one search may return, regardless of the request.
const CONTENT_LIMIT: usize = 100;

/// The name of the PDF that keeps a character as it was before an update.
const BACKUP_NAME: &str = "Before the update.pdf";

/// A character read from a PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadSheet {
    /// The character.
    pub imported: ImportedSheet,
    /// Set when it can update one in the campaign instead of being added.
    pub update: Option<UpdateOffer>,
}

/// The character in the campaign that an imported one can update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    /// The character in the campaign.
    pub entity: EntityId,
    /// When the file was written.
    pub exported_at: UnixTime,
    /// The last version that the campaign and the file both had, if it is known.
    pub shared: Option<StatblockEntity>,
}

/// A subscriber's projected event stream.
///
/// `recv` yields `None` once the actor is gone or this subscriber was revoked
/// and dropped. A lagged receiver yields [`StreamEvent::Lagged`] once and then
/// continues with the oldest retained event.
pub struct EventStream {
    receiver: broadcast::Receiver<StreamEvent>,
}

impl EventStream {
    /// Waits for the next event, `None` when the actor has shut down.
    #[inline]
    pub async fn recv(&mut self) -> Option<StreamEvent> {
        match self.receiver.recv().await {
            Ok(event) => Some(event),
            Err(broadcast::error::RecvError::Lagged(_)) => Some(StreamEvent::Lagged),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }
}

/// An owned reference-content search request.
///
/// The server converts this to the engine's borrowed
/// [`SearchQuery`]. `limit` is capped at
/// 100 by [`AppHandle::search_content`]; an empty `kinds` searches every kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentQuery {
    /// The search text; the source trims it and matches case-insensitively.
    pub text: String,
    /// Kinds to include, in ranking-priority order; empty means all.
    pub kinds: Vec<ContentKind>,
    /// Maximum hits requested; zero yields no hits.
    pub limit: usize,
    /// Whether the hits may include entries hidden from players.
    pub dm_only: bool,
}

/// The entries a sheet lists as items or classes, or that a handout gives.
fn links_of(entity: &EntityView) -> Vec<RefId> {
    let sheet = match &entity.body {
        Some(EntityViewBody::Statblock(sheet)) => sheet,
        Some(EntityViewBody::Handout(HandoutView {
            content:
                HandoutContent::Loot {
                    item: InventoryItem::Ref(reference),
                    ..
                },
        })) => return vec![reference.id.clone()],
        Some(EntityViewBody::Handout(_) | EntityViewBody::Note(_)) | None => return Vec::new(),
    };
    let items = sheet
        .inventory
        .iter()
        .flatten()
        .filter_map(|entry| match &entry.item {
            InventoryItem::Ref(reference) => Some(reference.id.clone()),
            InventoryItem::Inline(_) => None,
        });
    let classes = sheet
        .levels
        .iter()
        .flatten()
        .filter_map(|line| match &line.class {
            RefOrText::Ref(reference) => Some(reference.id.clone()),
            RefOrText::Text(_) => None,
        });
    items.chain(classes).collect()
}

/// The single async seam over the actor.
///
/// Clone freely; every clone shares the actor, the request channel and the
/// content source.
#[derive(Clone)]
pub struct AppHandle {
    inner: Arc<Inner>,
    files: Option<Arc<FileStore>>,
    shelf: Option<Arc<Shelf>>,
}

struct Inner {
    sender: mpsc::Sender<Request>,
    content: Arc<dyn ReferenceSource>,
    registry: Arc<Registry>,
    join: Mutex<Option<JoinHandle<()>>>,
    started: Instant,
}

impl AppHandle {
    /// Starts the actor on a dedicated thread.
    ///
    /// `snapshot` must be the current durable contents of `store`; its roster
    /// was verified when the [`VerifiedSnapshot`] was built. `env` is owned by
    /// the actor between commands. `content` must be the same source the
    /// environment serves; content reads use the handle's clone directly and
    /// never enter the actor queue.
    ///
    /// The actor thread owns a current-thread Tokio runtime that drives only
    /// the request loop; command writes, reads and backups all run inline on
    /// that serialized thread. A panic in the store ends the actor, after
    /// which every request answers [`AppError::ActorGone`].
    ///
    /// # Errors
    ///
    /// Returns the runtime-build or OS thread-spawn error if the actor cannot
    /// start.
    #[inline]
    pub fn start<S>(
        store: S,
        snapshot: VerifiedSnapshot,
        env: Box<dyn CommandEnv>,
        content: Arc<dyn ReferenceSource>,
    ) -> std::io::Result<Self>
    where
        S: CampaignStore + StoreBackup + 'static,
    {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (sender, receiver) = mpsc::channel(REQUEST_BUFFER);
        let started = Instant::now();
        let (snapshot, index) = snapshot.into_parts();
        let registry = Arc::new(Registry::new(index));
        let actor_registry = Arc::clone(&registry);
        let join = std::thread::Builder::new()
            .name("localtt-actor".to_owned())
            .spawn(move || {
                Actor::new(store, snapshot, env, actor_registry).run(receiver, runtime);
            })?;
        Ok(Self {
            inner: Arc::new(Inner {
                sender,
                content,
                registry,
                join: Mutex::new(Some(join)),
                started,
            }),
            files: None,
            shelf: None,
        })
    }

    /// Keeps attached files in `files`. Without it, uploads are refused.
    #[must_use]
    #[inline]
    pub fn with_files(mut self, files: FileStore) -> Self {
        self.files = Some(Arc::new(files));
        self
    }

    /// Lets the DM choose the packs of `shelf`, whose source the actor has to
    /// serve.
    #[must_use]
    pub(crate) fn with_shelf(mut self, shelf: Shelf) -> Self {
        self.shelf = Some(Arc::new(shelf));
        self
    }

    /// The current roster-derived auth index.
    ///
    /// The actor refreshes the index after every committed command that
    /// changes the campaign, so a token issued, rotated or revoked through the
    /// engine is visible here without an actor round-trip.
    #[must_use]
    #[inline]
    pub fn auth_index(&self) -> Arc<AuthIndex> {
        self.inner.registry.index()
    }

    /// Executes one command and returns the acting client's projection.
    ///
    /// # Errors
    ///
    /// Propagates engine refusals and store faults; [`AppError::ActorGone`]
    /// when the actor is no longer running.
    #[inline]
    pub async fn execute(
        &self,
        actor: PlayerId,
        command: Command,
    ) -> Result<CommandOutcome, AppError> {
        self.request(|reply| Request::Execute {
            actor,
            command,
            reply,
        })
        .await
    }

    /// Stores `bytes` and attaches them to `entity` as a file called `name`.
    ///
    /// # Errors
    ///
    /// [`AppError::File`] when the bytes cannot be stored, and as
    /// [`Self::execute`]. A refused file is not kept.
    #[inline]
    pub async fn attach_file(
        &self,
        actor: PlayerId,
        entity: EntityId,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<CommandOutcome, AppError> {
        let id = FileId::new();
        let size = bytes.len() as u64;
        self.with_file_store(move |files| files.save(id, &bytes))
            .await?;
        let command = Command::AttachFile {
            entity,
            file: AttachedFile { id, name, size },
        };
        let outcome = self.execute(actor, command).await;
        // After any other failure the document may name the file already; the
        // next cleanup decides.
        if matches!(outcome, Err(AppError::Engine(_))) {
            self.with_file_store(move |files| files.remove(id)).await?;
        }
        outcome
    }

    /// A file attached to `entity`, when `viewer` may read it.
    ///
    /// `Ok(None)` means there is no such file for this viewer.
    ///
    /// # Errors
    ///
    /// As [`Self::get_entity`], and [`AppError::File`] when the bytes cannot be
    /// read.
    #[inline]
    pub async fn attached_file(
        &self,
        viewer: PlayerId,
        entity: EntityId,
        id: FileId,
    ) -> Result<Option<(AttachedFile, Vec<u8>)>, AppError> {
        let view = self.get_entity(viewer, entity).await?;
        let file = view
            .files
            .and_then(|files| files.into_iter().find(|file| file.id == id));
        let Some(file) = file else {
            return Ok(None);
        };
        let bytes = self.with_file_store(move |files| files.read(id)).await?;
        Ok(bytes.map(|bytes| (file, bytes)))
    }

    /// Runs `task` on the blocking pool with the directory of this campaign.
    async fn with_file_store<T: Send + 'static>(
        &self,
        task: impl FnOnce(&FileStore) -> Result<T, FileFault> + Send + 'static,
    ) -> Result<T, AppError> {
        let files = Arc::clone(self.files.as_ref().ok_or(AppError::NoFiles)?);
        tokio::task::spawn_blocking(move || task(&files))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::File)
    }

    /// Every entity `viewer` may read.
    ///
    /// # Errors
    ///
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn list_entities(&self, viewer: PlayerId) -> Result<Vec<EntityView>, AppError> {
        self.request(|reply| Request::ListEntities { viewer, reply })
            .await
    }

    /// One entity view, with the engine's missing-before-unauthorized order.
    ///
    /// # Errors
    ///
    /// Propagates the engine refusal; [`AppError::ActorGone`] when the actor is
    /// no longer running.
    #[inline]
    pub async fn get_entity(&self, viewer: PlayerId, id: EntityId) -> Result<EntityView, AppError> {
        self.request(|reply| Request::GetEntity { viewer, id, reply })
            .await
    }

    /// One feed page and the trim signal for the viewer.
    ///
    /// # Errors
    ///
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn feed_after(
        &self,
        viewer: PlayerId,
        cursor: Option<FeedEntryId>,
        limit: usize,
    ) -> Result<FeedPage, AppError> {
        self.request(|reply| Request::FeedAfter {
            viewer,
            cursor,
            limit,
            reply,
        })
        .await
    }

    /// The messages that `viewer` wrote or that are for them.
    ///
    /// # Errors
    ///
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn chat(
        &self,
        viewer: PlayerId,
        cursor: ChatCursor,
        limit: usize,
    ) -> Result<ChatPage, AppError> {
        self.request(|reply| Request::Chat {
            viewer,
            cursor,
            limit,
            inspect: false,
            reply,
        })
        .await
    }

    /// Every message, whoever it is for. A caller offers this only when the
    /// server was started to debug.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for anybody but the DM;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn inspect_chat(
        &self,
        viewer: PlayerId,
        cursor: ChatCursor,
        limit: usize,
    ) -> Result<ChatPage, AppError> {
        self.request(|reply| Request::Chat {
            viewer,
            cursor,
            limit,
            inspect: true,
            reply,
        })
        .await
    }

    /// The campaign as one roster member sees them.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for a non-member;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn campaign(&self, viewer: PlayerId) -> Result<CampaignView, AppError> {
        self.request(|reply| Request::Campaign { viewer, reply })
            .await
    }

    /// The effects on targets that wait and concern the viewer.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for a non-member;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn effects(&self, viewer: PlayerId) -> Result<Vec<EffectView>, AppError> {
        self.request(|reply| Request::Effects { viewer, reply })
            .await
    }

    /// The DM's roster administration projection.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for a non-DM;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn roster_admin(&self, viewer: PlayerId) -> Result<Vec<RosterAdminEntry>, AppError> {
        self.request(|reply| Request::RosterAdmin { viewer, reply })
            .await
    }

    /// One derived sheet for the viewer.
    ///
    /// # Errors
    ///
    /// Propagates the engine refusal (missing, unauthorized, masked or not a
    /// statblock); [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn sheet(&self, viewer: PlayerId, id: EntityId) -> Result<SheetView, AppError> {
        self.request(|reply| Request::Sheet { viewer, id, reply })
            .await
    }

    /// How one character compares with the rules.
    ///
    /// # Errors
    ///
    /// As [`Self::sheet`].
    #[inline]
    pub async fn check(&self, viewer: PlayerId, id: EntityId) -> Result<SheetCheck, AppError> {
        self.request(|reply| Request::Check { viewer, id, reply })
            .await
    }

    /// What one more level with these choices would change.
    ///
    /// # Errors
    ///
    /// As [`Self::sheet`], and for a choice that no level can offer.
    #[inline]
    pub async fn level_up_plan(
        &self,
        viewer: PlayerId,
        id: EntityId,
        choices: LevelUp,
    ) -> Result<LevelUpPlan, AppError> {
        self.request(|reply| Request::LevelUpPlan {
            viewer,
            id,
            choices: Box::new(choices),
            reply,
        })
        .await
    }

    /// What casting a spell from a sheet takes, and what the sheet has for it.
    ///
    /// # Errors
    ///
    /// As [`Self::sheet`], and for a viewer who may not read the whole sheet or a
    /// spell that is not on it.
    #[inline]
    pub async fn cast_plan(
        &self,
        viewer: PlayerId,
        id: EntityId,
        spell: SpellEntryId,
    ) -> Result<CastPlan, AppError> {
        self.request(|reply| Request::CastPlan {
            viewer,
            id,
            spell,
            reply,
        })
        .await
    }

    /// What an update from a file would change, and what is to decide.
    ///
    /// # Errors
    ///
    /// As [`Self::sheet`], and for a viewer who may not write the character or a
    /// file that does not fit it.
    #[inline]
    pub async fn update_plan(
        &self,
        viewer: PlayerId,
        id: EntityId,
        update: CharacterUpdate,
    ) -> Result<MergePlan, AppError> {
        self.request(|reply| Request::UpdatePlan {
            viewer,
            id,
            update: Box::new(update),
            reply,
        })
        .await
    }

    /// Updates a character from a file, and attaches the version before to it as
    /// a PDF.
    ///
    /// # Errors
    ///
    /// As [`Self::update_plan`] and [`Self::attach_file`]; a conflict when the
    /// character is not at `expected_rev` anymore.
    #[inline]
    pub async fn update_character(
        &self,
        actor: PlayerId,
        id: EntityId,
        update: CharacterUpdate,
        exported_at: UnixTime,
        expected_rev: u64,
    ) -> Result<CommandOutcome, AppError> {
        let file = FileId::new();
        let before = self.character_file(actor, id).await?;
        let noted = before.before_merging(update.character.clone(), exported_at, file);
        let pdf = self.print(noted).await?;
        let backup = AttachedFile {
            id: file,
            name: BACKUP_NAME.to_owned(),
            size: pdf.len() as u64,
        };
        self.with_file_store(move |files| files.save(file, &pdf))
            .await?;
        let command = Command::UpdateCharacter {
            entity: id,
            update: Box::new(update),
            backup: Some(backup),
            expected_rev,
        };
        let outcome = self.execute(actor, command).await;
        let unused = match &outcome {
            Ok(outcome) => outcome.executed.events.is_empty(),
            // As in `attach_file`.
            Err(error) => matches!(error, AppError::Engine(_)),
        };
        if unused {
            self.with_file_store(move |files| files.remove(file))
                .await?;
        }
        outcome
    }

    /// The sheet of a new character for `owner`, and what is still to choose.
    /// Nothing is stored, and the actor queue is not entered.
    ///
    /// `dm` offers entries that are hidden from players.
    ///
    /// # Errors
    ///
    /// Propagates the engine refusal of a choice that no first level can offer;
    /// [`AppError::ContentTask`] when the blocking work cannot join.
    #[inline]
    pub async fn draft_character(
        &self,
        owner: PlayerId,
        dm: bool,
        choices: NewCharacter,
    ) -> Result<CharacterDraft, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || create(&choices, owner, dm, content.as_ref()))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Engine)
    }

    /// Every spell of the reference, without entering the actor queue.
    ///
    /// `dm_only` includes those hidden from players.
    ///
    /// # Errors
    ///
    /// As [`Self::search_content`].
    #[inline]
    pub async fn spells(&self, dm_only: bool) -> Result<Vec<SpellSummary>, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || {
            let mut spells = content.spells()?;
            if !dm_only {
                spells.retain(|spell| !content.is_dm_only(&spell.id));
            }
            Ok(spells)
        })
        .await
        .map_err(|_| AppError::ContentTask)?
        .map_err(AppError::Content)
    }

    /// The entries of the reference with what lists can filter and sort by,
    /// without entering the actor queue: every one of `query.kinds`, or those
    /// that `query.text` finds. The limit does not count.
    ///
    /// # Errors
    ///
    /// As [`Self::search_content`].
    #[inline]
    pub async fn browse_content(&self, query: ContentQuery) -> Result<Vec<CatalogEntry>, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || {
            let query = BrowseQuery {
                text: &query.text,
                kinds: &query.kinds,
                dm_only: query.dm_only,
            };
            browse(content.as_ref(), &query)
        })
        .await
        .map_err(|_| AppError::ContentTask)?
        .map_err(AppError::Content)
    }

    /// Searches reference content without entering the actor queue.
    ///
    /// The query runs on the blocking pool because a source may read files.
    /// The requested limit is capped at 100.
    ///
    /// # Errors
    ///
    /// Propagates content faults; [`AppError::ContentTask`] when the blocking
    /// read cannot join.
    #[inline]
    pub async fn search_content(
        &self,
        query: ContentQuery,
    ) -> Result<Vec<ContentSummary>, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || {
            let limit = query.limit.min(CONTENT_LIMIT);
            let search = SearchQuery {
                text: &query.text,
                kinds: &query.kinds,
                // Hidden hits must not take places, or a short list gives them away.
                limit: if query.dm_only { limit } else { usize::MAX },
            };
            let mut hits = content.search(&search)?;
            if !query.dm_only {
                hits.retain(|hit| !content.is_dm_only(&hit.id));
                hits.truncate(limit);
            }
            Ok(hits)
        })
        .await
        .map_err(|_| AppError::ContentTask)?
        .map_err(AppError::Content)
    }

    /// What the PDF of a character would leave out.
    ///
    /// # Errors
    ///
    /// As [`Self::sheet`], and for anything but a player character.
    #[inline]
    pub async fn left_out(&self, viewer: PlayerId, id: EntityId) -> Result<LeftOut, AppError> {
        Ok(self.export(viewer, id).await?.left_out)
    }

    /// The PDF of a character, which carries it whole.
    ///
    /// # Errors
    ///
    /// As [`Self::left_out`]; [`AppError::ContentTask`] when the blocking work
    /// cannot join.
    #[inline]
    pub async fn character_pdf(&self, viewer: PlayerId, id: EntityId) -> Result<Vec<u8>, AppError> {
        let file = self.character_file(viewer, id).await?;
        self.print(file).await
    }

    async fn character_file(
        &self,
        viewer: PlayerId,
        id: EntityId,
    ) -> Result<CharacterFile, AppError> {
        let CharacterExport {
            campaign,
            character,
            left_out: _,
        } = self.export(viewer, id).await?;
        Ok(CharacterFile::from_campaign(
            character,
            campaign,
            wall_clock(),
        ))
    }

    async fn print(&self, file: CharacterFile) -> Result<Vec<u8>, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || file.to_pdf(content.as_ref()))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Engine)
    }

    async fn export(&self, viewer: PlayerId, id: EntityId) -> Result<CharacterExport, AppError> {
        self.request(|reply| Request::Export { viewer, id, reply })
            .await
    }

    /// Reads the character in `pdf` for `owner`: the one the file carries as
    /// data, or else a filled-in sheet. `None` when it is neither. Nothing is
    /// stored.
    ///
    /// A carried character keeps its id, unless the campaign has a document with
    /// that id.
    ///
    /// # Errors
    ///
    /// [`AppError::Character`] when the carried character cannot be used.
    /// Propagates content faults; [`AppError::ContentTask`] when the blocking
    /// read cannot join.
    #[inline]
    pub async fn read_sheet(
        &self,
        owner: PlayerId,
        pdf: Vec<u8>,
    ) -> Result<Option<ReadSheet>, AppError> {
        let content = Arc::clone(&self.inner.content);
        let read = tokio::task::spawn_blocking(move || read_pdf(&pdf, owner, content.as_ref()))
            .await
            .map_err(|_| AppError::ContentTask)??;
        let ReadCharacter { file, newer } = match read {
            PdfContent::Sheet(sheet) => {
                return Ok(sheet.map(|sheet| ReadSheet {
                    imported: *sheet,
                    update: None,
                }));
            }
            PdfContent::Character(read) => *read,
        };
        let update = self.update_offer(owner, &file).await?;
        let character = file.into_character();
        let copy = match self.get_entity(owner, character.id).await {
            Err(AppError::Engine(EngineError::NotFound { .. })) => None,
            Ok(_) | Err(AppError::Engine(EngineError::Unauthorized { .. })) => {
                Some(EntityId::new())
            }
            Err(error) => return Err(error),
        };
        let content = Arc::clone(&self.inner.content);
        let carried = Carried { newer };
        tokio::task::spawn_blocking(move || {
            take_character(character, carried, owner, copy, content.as_ref())
        })
        .await
        .map_err(|_| AppError::ContentTask)?
        .map(|imported| Some(ReadSheet { imported, update }))
        .map_err(AppError::Engine)
    }

    /// The character that `file` can update, with the last version both had.
    async fn update_offer(
        &self,
        actor: PlayerId,
        file: &CharacterFile,
    ) -> Result<Option<UpdateOffer>, AppError> {
        let character = Box::new(file.character().clone());
        let target = self
            .request(|reply| Request::UpdateTarget {
                actor,
                character,
                reply,
            })
            .await?;
        let Some(UpdateTarget {
            campaign,
            entity,
            files: attached,
        }) = target
        else {
            return Ok(None);
        };
        let shared = if self.files.is_none() {
            file.shared_with(campaign).cloned()
        } else {
            let file = file.clone();
            self.with_file_store(move |files| Ok(last_shared(files, &attached, &file, campaign)))
                .await?
        };
        Ok(Some(UpdateOffer {
            entity,
            exported_at: file.exported_at(),
            shared,
        }))
    }

    /// Resolves one reference entry by id without entering the actor queue.
    ///
    /// `Ok(None)` means no loaded source has the id.
    ///
    /// # Errors
    ///
    /// Propagates content faults; [`AppError::ContentTask`] when the blocking
    /// read cannot join.
    #[inline]
    pub async fn content_entry(&self, id: &RefId) -> Result<Option<ContentEntry>, AppError> {
        let content = Arc::clone(&self.inner.content);
        let id = id.clone();
        tokio::task::spawn_blocking(move || content.get(&id))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Content)
    }

    /// Whether `viewer`, who is not the DM, may read the entry behind `id`.
    ///
    /// A DM-only entry is readable once one of the viewer's own sheets links to
    /// it.
    ///
    /// # Errors
    ///
    /// Propagates the entity-list refusal; [`AppError::ActorGone`] when the actor
    /// is no longer running.
    #[inline]
    pub async fn player_may_read(&self, viewer: PlayerId, id: &RefId) -> Result<bool, AppError> {
        if !self.inner.content.is_dm_only(id) {
            return Ok(true);
        }
        let mut links = Vec::new();
        for entity in self.list_entities(viewer).await? {
            // Sharing a handout shows what it links to; sharing a sheet does not.
            let handout = matches!(entity.body, Some(EntityViewBody::Handout(_)));
            if entity.owner == viewer || handout {
                links.extend(links_of(&entity));
            }
        }
        let content = Arc::clone(&self.inner.content);
        let id = id.clone();
        tokio::task::spawn_blocking(move || {
            // A sheet may link to an entry that this one replaces.
            let target = content.get(&id)?.map(|entry| entry.id);
            for link in links {
                if link == id || content.get(&link)?.map(|entry| entry.id) == target {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await
        .map_err(|_| AppError::ContentTask)?
        .map_err(AppError::Content)
    }

    /// The bytes of a file that a reference entry links to, when `player` may read
    /// one of those entries. `None` as the player stands for the DM.
    ///
    /// `Ok(None)` means there is no such file for this viewer.
    ///
    /// # Errors
    ///
    /// As [`Self::player_may_read`], and content faults when the file cannot be read.
    #[inline]
    pub async fn content_file(
        &self,
        player: Option<PlayerId>,
        path: &str,
    ) -> Result<Option<Vec<u8>>, AppError> {
        if let Some(player) = player {
            let mut allowed = false;
            for user in self.inner.content.file_users(path) {
                if self.player_may_read(player, &user).await? {
                    allowed = true;
                    break;
                }
            }
            if !allowed {
                return Ok(None);
            }
        }
        let content = Arc::clone(&self.inner.content);
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || content.read_file(&path))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Content)
    }

    /// Every loaded reference source, in load order.
    ///
    /// # Errors
    ///
    /// [`AppError::ContentTask`] when the blocking read cannot join.
    #[inline]
    pub async fn content_sources(&self) -> Result<Vec<Provenance>, AppError> {
        let content = Arc::clone(&self.inner.content);
        tokio::task::spawn_blocking(move || content.sources())
            .await
            .map_err(|_| AppError::ContentTask)
    }

    /// The packs that are there and which of them are used; none when the
    /// session was started with a source of its own.
    #[must_use]
    #[inline]
    pub fn packs(&self) -> Packs {
        self.shelf
            .as_ref()
            .map(|shelf| shelf.packs())
            .unwrap_or_default()
    }

    /// Uses other packs from now on. Every open stream is told to load all it
    /// shows again.
    ///
    /// # Errors
    ///
    /// [`AppError::NoPacks`] without packs to choose from, [`AppError::Choice`]
    /// when the choice cannot be written, and as [`Self::content_sources`].
    #[inline]
    pub async fn choose_packs(&self, selection: PackSelection) -> Result<Packs, AppError> {
        let shelf = Arc::clone(self.shelf.as_ref().ok_or(AppError::NoPacks)?);
        let packs = tokio::task::spawn_blocking(move || shelf.choose(selection))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Choice)?;
        self.request(|reply| Request::ContentChanged { reply })
            .await?;
        Ok(packs)
    }

    /// Keeps an entry in a pack that is written by hand, and uses it from now
    /// on. Every open stream is told to load all it shows again.
    ///
    /// The inner error says what is wrong with the entry, for the person who
    /// wrote it.
    ///
    /// # Errors
    ///
    /// [`AppError::NoPacks`] without packs, [`AppError::Pack`] when a file cannot
    /// be written, and as [`Self::content_sources`].
    #[inline]
    pub async fn keep_entry(&self, entry: NewEntry) -> Result<Result<RefId, String>, AppError> {
        let shelf = Arc::clone(self.shelf.as_ref().ok_or(AppError::NoPacks)?);
        let kept = tokio::task::spawn_blocking(move || shelf.keep(&entry))
            .await
            .map_err(|_| AppError::ContentTask)?;
        match kept {
            Ok(id) => {
                self.request(|reply| Request::ContentChanged { reply })
                    .await?;
                Ok(Ok(id))
            }
            Err(EntryError::Io(error)) => Err(AppError::Pack(error)),
            Err(wrong @ (EntryError::Invalid(_) | EntryError::Taken(_))) => {
                Ok(Err(wrong.to_string()))
            }
        }
    }

    /// The file of an entry in a pack that is written by hand; `None` for any
    /// other entry.
    ///
    /// # Errors
    ///
    /// As [`Self::keep_entry`].
    #[inline]
    pub async fn entry_file(&self, id: RefId) -> Result<Option<String>, AppError> {
        let shelf = Arc::clone(self.shelf.as_ref().ok_or(AppError::NoPacks)?);
        tokio::task::spawn_blocking(move || shelf.entry_file(&id))
            .await
            .map_err(|_| AppError::ContentTask)?
            .map_err(AppError::Pack)
    }

    /// Subscribes `viewer` to the projected event stream.
    ///
    /// The stream is not tied to a bearer token, so it is never revoked; this
    /// is the trusted local path for embedders.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for a non-member;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn subscribe(&self, viewer: PlayerId) -> Result<EventStream, AppError> {
        self.request(|reply| Request::Subscribe {
            viewer,
            token_hash: None,
            reply,
        })
        .await
    }

    /// Subscribes `viewer` and ties the stream to `token_hash`.
    ///
    /// After every campaign change the actor checks that the hash still
    /// resolves to `viewer`. When it does not, the stream receives
    /// [`StreamEvent::Revoked`] and is dropped.
    ///
    /// # Errors
    ///
    /// Propagates [`EngineError::Unauthorized`] for a non-member;
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn subscribe_with_token(
        &self,
        viewer: PlayerId,
        token_hash: TokenHash,
    ) -> Result<EventStream, AppError> {
        self.request(|reply| Request::Subscribe {
            viewer,
            token_hash: Some(token_hash),
            reply,
        })
        .await
    }

    /// Flushes the store durability boundary.
    ///
    /// # Errors
    ///
    /// Propagates store faults; [`AppError::ActorGone`] when the actor is no
    /// longer running.
    #[inline]
    pub async fn save(&self) -> Result<(), AppError> {
        self.request(|reply| Request::Save { reply }).await
    }

    /// Samples the actor counters and channel state.
    ///
    /// The queue depth is read before the stats request enters the actor, so it
    /// is the number of other requests already waiting.
    ///
    /// # Errors
    ///
    /// [`AppError::ActorGone`] when the actor is no longer running.
    #[inline]
    pub async fn stats(&self) -> Result<ActorStats, AppError> {
        let queue_capacity = self.inner.sender.max_capacity();
        let queue_depth = queue_capacity.saturating_sub(self.inner.sender.capacity());
        let mut stats = self.request(|reply| Request::Stats { reply }).await?;
        stats.queue_capacity = queue_capacity;
        stats.queue_depth = queue_depth;
        Ok(stats)
    }

    /// Whole time since the actor was started.
    ///
    /// The value is measured on the handle's clock and is not persisted.
    #[must_use]
    #[inline]
    pub fn uptime(&self) -> Duration {
        self.inner.started.elapsed()
    }

    /// Stops the actor and joins its thread.
    ///
    /// Idempotent: a second call after the actor is gone returns `Ok`.
    ///
    /// # Errors
    ///
    /// [`AppError::ActorGone`] when the actor thread panicked.
    #[inline]
    pub async fn shutdown(&self) -> Result<(), AppError> {
        let (reply, response) = oneshot::channel();
        if self
            .inner
            .sender
            .send(Request::Shutdown { reply })
            .await
            .is_ok()
        {
            let _ = response.await;
        }
        let join = {
            self.inner
                .join
                .lock()
                .expect("the actor join handle mutex is not poisoned")
                .take()
        };
        if let Some(join) = join {
            tokio::task::spawn_blocking(move || join.join())
                .await
                .map_err(|_| AppError::ActorGone)?
                .map_err(|_| AppError::ActorGone)?;
        }
        Ok(())
    }

    async fn request<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<Result<T, AppError>>) -> Request,
    ) -> Result<T, AppError>
    where
        T: Send + 'static,
    {
        let (reply, response) = oneshot::channel();
        self.inner
            .sender
            .send(build(reply))
            .await
            .map_err(|_| AppError::ActorGone)?;
        response.await.map_err(|_| AppError::ActorGone)?
    }
}

/// The last version that `campaign` and the holder of `file` both had: the last
/// one merged that `file` was made from, or else the one in the file, or else the
/// one the character once came with. A PDF that cannot be read says nothing.
fn last_shared(
    files: &FileStore,
    attached: &[AttachedFile],
    file: &CharacterFile,
    campaign: CampaignId,
) -> Option<StatblockEntity> {
    let known: Vec<(FileId, CharacterFile)> = attached
        .iter()
        .filter(|attached| attached.name.to_lowercase().ends_with(".pdf"))
        .filter_map(|attached| {
            let bytes = files.read(attached.id).ok().flatten()?;
            let pdf = PdfFile::read(&bytes).ok()?;
            let read = CharacterFile::from_pdf(&pdf).ok().flatten()?;
            Some((attached.id, read.file))
        })
        .collect();
    let merged = known
        .iter()
        .filter_map(|(id, known)| known.merged_before(file, *id))
        .max_by_key(|(at, _)| *at);
    let first = || {
        known
            .iter()
            .map(|(_, known)| known)
            .find(|known| known.came_before(file, campaign))
            .map(CharacterFile::character)
    };
    merged
        .map(|(_, character)| character)
        .or_else(|| file.shared_with(campaign))
        .or_else(first)
        .cloned()
}

/// What was found in an uploaded PDF.
enum PdfContent {
    /// The character it carries as data.
    Character(Box<ReadCharacter>),
    /// What the boxes of a filled-in sheet say; `None` for another file.
    Sheet(Option<Box<ImportedSheet>>),
}

/// Reads `pdf`. Data that it carries counts before what its boxes say.
fn read_pdf(
    pdf: &[u8],
    owner: PlayerId,
    content: &dyn ReferenceSource,
) -> Result<PdfContent, AppError> {
    let pdf = match PdfFile::read(pdf) {
        Ok(pdf) => pdf,
        Err(fault) => {
            tracing::debug!(%fault, "an uploaded sheet cannot be read");
            return Ok(PdfContent::Sheet(None));
        }
    };
    if let Some(read) = CharacterFile::from_pdf(&pdf)? {
        return Ok(PdfContent::Character(Box::new(read)));
    }
    let sheet = read_sheet(pdf.form_fields(), owner, content)?;
    Ok(PdfContent::Sheet(sheet.map(Box::new)))
}

/// The character that a file can update.
struct UpdateTarget {
    campaign: CampaignId,
    entity: EntityId,
    files: Vec<AttachedFile>,
}

enum Request {
    Execute {
        actor: PlayerId,
        command: Command,
        reply: oneshot::Sender<Result<CommandOutcome, AppError>>,
    },
    ListEntities {
        viewer: PlayerId,
        reply: oneshot::Sender<Result<Vec<EntityView>, AppError>>,
    },
    GetEntity {
        viewer: PlayerId,
        id: EntityId,
        reply: oneshot::Sender<Result<EntityView, AppError>>,
    },
    FeedAfter {
        viewer: PlayerId,
        cursor: Option<FeedEntryId>,
        limit: usize,
        reply: oneshot::Sender<Result<FeedPage, AppError>>,
    },
    Chat {
        viewer: PlayerId,
        cursor: ChatCursor,
        limit: usize,
        /// Everybody's messages instead of the viewer's.
        inspect: bool,
        reply: oneshot::Sender<Result<ChatPage, AppError>>,
    },
    Campaign {
        viewer: PlayerId,
        reply: oneshot::Sender<Result<CampaignView, AppError>>,
    },
    Effects {
        viewer: PlayerId,
        reply: oneshot::Sender<Result<Vec<EffectView>, AppError>>,
    },
    RosterAdmin {
        viewer: PlayerId,
        reply: oneshot::Sender<Result<Vec<RosterAdminEntry>, AppError>>,
    },
    Sheet {
        viewer: PlayerId,
        id: EntityId,
        reply: oneshot::Sender<Result<SheetView, AppError>>,
    },
    Check {
        viewer: PlayerId,
        id: EntityId,
        reply: oneshot::Sender<Result<SheetCheck, AppError>>,
    },
    Export {
        viewer: PlayerId,
        id: EntityId,
        reply: oneshot::Sender<Result<CharacterExport, AppError>>,
    },
    UpdateTarget {
        actor: PlayerId,
        character: Box<StatblockEntity>,
        reply: oneshot::Sender<Result<Option<UpdateTarget>, AppError>>,
    },
    UpdatePlan {
        viewer: PlayerId,
        id: EntityId,
        update: Box<CharacterUpdate>,
        reply: oneshot::Sender<Result<MergePlan, AppError>>,
    },
    CastPlan {
        viewer: PlayerId,
        id: EntityId,
        spell: SpellEntryId,
        reply: oneshot::Sender<Result<CastPlan, AppError>>,
    },
    LevelUpPlan {
        viewer: PlayerId,
        id: EntityId,
        choices: Box<LevelUp>,
        reply: oneshot::Sender<Result<LevelUpPlan, AppError>>,
    },
    Subscribe {
        viewer: PlayerId,
        token_hash: Option<TokenHash>,
        reply: oneshot::Sender<Result<EventStream, AppError>>,
    },
    Save {
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    ContentChanged {
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    Stats {
        reply: oneshot::Sender<Result<ActorStats, AppError>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

/// The coarse class of an actor request, used for counters and span names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestKind {
    Execute,
    Read,
    Subscribe,
    Save,
    ContentChanged,
    Stats,
    Shutdown,
}

impl RequestKind {
    fn label(self) -> &'static str {
        match self {
            Self::Execute => "execute",
            Self::Read => "read",
            Self::Subscribe => "subscribe",
            Self::Save => "save",
            Self::ContentChanged => "content",
            Self::Stats => "stats",
            Self::Shutdown => "shutdown",
        }
    }
}

impl Request {
    fn kind(&self) -> RequestKind {
        match self {
            Self::Execute { .. } => RequestKind::Execute,
            Self::ListEntities { .. }
            | Self::GetEntity { .. }
            | Self::FeedAfter { .. }
            | Self::Chat { .. }
            | Self::Campaign { .. }
            | Self::Effects { .. }
            | Self::RosterAdmin { .. }
            | Self::Sheet { .. }
            | Self::Check { .. }
            | Self::Export { .. }
            | Self::UpdateTarget { .. }
            | Self::UpdatePlan { .. }
            | Self::CastPlan { .. }
            | Self::LevelUpPlan { .. } => RequestKind::Read,
            Self::Subscribe { .. } => RequestKind::Subscribe,
            Self::Save { .. } => RequestKind::Save,
            Self::ContentChanged { .. } => RequestKind::ContentChanged,
            Self::Stats { .. } => RequestKind::Stats,
            Self::Shutdown { .. } => RequestKind::Shutdown,
        }
    }
}

struct Subscriber {
    viewer: PlayerId,
    token_hash: Option<TokenHash>,
    sender: broadcast::Sender<StreamEvent>,
    known: BTreeSet<EntityId>,
    /// The order of the battle as it was last announced. It says how hurt those
    /// are whose sheets the viewer cannot read.
    battle: InitiativeView,
}

struct Actor<S> {
    executor: Executor,
    store: S,
    registry: Arc<Registry>,
    subscribers: Vec<Subscriber>,
    stats: ActorStats,
}

impl<S> Actor<S>
where
    S: CampaignStore + StoreBackup,
{
    fn new(
        store: S,
        snapshot: CampaignSnapshot,
        env: Box<dyn CommandEnv>,
        registry: Arc<Registry>,
    ) -> Self {
        Self {
            executor: Executor::new(Box::new(LoadedCampaign::from_snapshot(snapshot)), env),
            store,
            registry,
            subscribers: Vec::new(),
            stats: ActorStats::default(),
        }
    }

    fn run(mut self, mut receiver: mpsc::Receiver<Request>, runtime: tokio::runtime::Runtime) {
        runtime.block_on(async move {
            while let Some(request) = receiver.recv().await {
                if self.handle(request).await {
                    break;
                }
            }
        });
    }

    async fn handle(&mut self, request: Request) -> bool {
        let kind = request.kind();
        self.stats.requests = self.stats.requests.saturating_add(1);
        match kind {
            RequestKind::Execute => self.stats.commands = self.stats.commands.saturating_add(1),
            RequestKind::Read => self.stats.reads = self.stats.reads.saturating_add(1),
            RequestKind::Save => self.stats.saves = self.stats.saves.saturating_add(1),
            RequestKind::Subscribe
            | RequestKind::ContentChanged
            | RequestKind::Stats
            | RequestKind::Shutdown => {}
        }
        let (stop, failed) = self
            .handle_request(request)
            .instrument(tracing::debug_span!("actor.request", kind = kind.label()))
            .await;
        if failed {
            self.stats.errors = self.stats.errors.saturating_add(1);
        }
        stop
    }

    async fn handle_request(&mut self, request: Request) -> (bool, bool) {
        match request {
            Request::Execute {
                actor,
                command,
                reply,
            } => {
                let failed = self.execute(actor, command, reply).await;
                (false, failed)
            }
            Request::ListEntities { viewer, reply } => {
                let _ = reply.send(Ok(services::list_entities(self.working_set(), viewer)));
                (false, false)
            }
            Request::GetEntity { viewer, id, reply } => {
                let result =
                    services::get_entity(self.working_set(), id, viewer).map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::FeedAfter {
                viewer,
                cursor,
                limit,
                reply,
            } => {
                let _ = reply.send(Ok(services::feed_page(
                    self.working_set(),
                    viewer,
                    cursor,
                    limit,
                )));
                (false, false)
            }
            Request::Chat {
                viewer,
                cursor,
                limit,
                inspect,
                reply,
            } => {
                let state = self.working_set();
                let result = if inspect {
                    services::inspect_chat(state, viewer, cursor, limit).map_err(AppError::Engine)
                } else {
                    Ok(services::chat_page(state, viewer, cursor, limit))
                };
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Campaign { viewer, reply } => {
                let result =
                    services::campaign_view(self.working_set(), viewer).map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Effects { viewer, reply } => {
                let result =
                    services::effects(self.working_set(), self.executor.reference(), viewer)
                        .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::RosterAdmin { viewer, reply } => {
                let result =
                    services::admin_roster(self.working_set(), viewer).map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Sheet { viewer, id, reply } => {
                let result = services::derived_sheet(
                    self.working_set(),
                    self.executor.reference(),
                    id,
                    viewer,
                )
                .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Check { viewer, id, reply } => {
                let result = services::check_sheet(
                    self.working_set(),
                    self.executor.reference(),
                    id,
                    viewer,
                )
                .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Export { viewer, id, reply } => {
                let result =
                    export_character(self.working_set(), id, viewer).map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::UpdateTarget {
                actor,
                character,
                reply,
            } => {
                let result = self.update_target(actor, &character);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::UpdatePlan {
                viewer,
                id,
                update,
                reply,
            } => {
                let result = services::update_plan(
                    self.working_set(),
                    self.executor.reference(),
                    id,
                    &update,
                    viewer,
                )
                .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::CastPlan {
                viewer,
                id,
                spell,
                reply,
            } => {
                let result = services::cast_plan(
                    self.working_set(),
                    self.executor.reference(),
                    id,
                    spell,
                    viewer,
                )
                .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::LevelUpPlan {
                viewer,
                id,
                choices,
                reply,
            } => {
                let result = services::level_up_plan(
                    self.working_set(),
                    self.executor.reference(),
                    id,
                    &choices,
                    viewer,
                )
                .map_err(AppError::Engine);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Subscribe {
                viewer,
                token_hash,
                reply,
            } => {
                let result = self.subscribe(viewer, token_hash);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::Save { reply } => {
                let result = self.store.sync().map_err(AppError::Store);
                let failed = result.is_err();
                let _ = reply.send(result);
                (false, failed)
            }
            Request::ContentChanged { reply } => {
                for subscriber in &self.subscribers {
                    let _ = subscriber.sender.send(StreamEvent::Lagged);
                }
                let _ = reply.send(Ok(()));
                (false, false)
            }
            Request::Stats { reply } => {
                self.retain_live_subscribers();
                let mut stats = self.stats;
                stats.subscribers = self.subscribers.len();
                let _ = reply.send(Ok(stats));
                (false, false)
            }
            Request::Shutdown { reply } => {
                let _ = reply.send(());
                (true, false)
            }
        }
    }

    fn update_target(
        &self,
        actor: PlayerId,
        character: &StatblockEntity,
    ) -> Result<Option<UpdateTarget>, AppError> {
        let state = self.working_set();
        let Some(entity) = services::update_target(state, character, actor) else {
            return Ok(None);
        };
        let view = services::get_entity(state, entity, actor).map_err(AppError::Engine)?;
        Ok(Some(UpdateTarget {
            campaign: state.campaign().id,
            entity,
            files: view.files.unwrap_or_default(),
        }))
    }

    async fn execute(
        &mut self,
        actor: PlayerId,
        command: Command,
        reply: oneshot::Sender<Result<CommandOutcome, AppError>>,
    ) -> bool {
        let result = self.executor.execute_as(&mut self.store, actor, &command);

        let response = match result {
            Ok(executed) => {
                self.refresh_registry(&executed);
                let outcome = services::outcome(self.working_set(), actor, executed);
                self.dispatch(&outcome.executed);
                Ok(outcome)
            }
            Err(error) => Err(AppError::Engine(error)),
        };
        let failed = response.is_err();
        let _ = reply.send(response);
        failed
    }

    /// Refreshes the credential registry after a command that changed the
    /// campaign document, the only place the roster lives. A registry left
    /// degraded by an earlier failed refresh is retried on every command.
    fn refresh_registry(&self, executed: &Executed) {
        let campaign_changed = executed
            .events
            .iter()
            .any(|event| matches!(event, Event::CampaignChanged));
        if campaign_changed || self.registry.is_degraded() {
            self.registry.refresh(self.working_set().campaign());
        }
    }

    fn dispatch(&mut self, executed: &Executed) {
        self.retain_live_subscribers();
        if self.subscribers.is_empty() {
            return;
        }

        let mut changed = BTreeSet::new();
        let mut removed = BTreeSet::new();
        let mut feed = BTreeSet::new();
        let mut said = BTreeSet::new();
        let mut campaign_changed = false;
        for event in &executed.events {
            match event {
                Event::EntityChanged { id, .. } => {
                    changed.insert(*id);
                }
                Event::EntityRemoved { id } => {
                    removed.insert(*id);
                }
                Event::CampaignChanged => campaign_changed = true,
                Event::FeedAppended { ids } => feed.extend(ids.iter().copied()),
                Event::ChatAppended { id } => {
                    said.insert(*id);
                }
                _ => {}
            }
        }
        for id in &removed {
            changed.remove(id);
        }

        if campaign_changed || self.registry.is_degraded() {
            self.revoke_stale_subscribers();
            if self.subscribers.is_empty() {
                return;
            }
        }

        let Self {
            executor,
            subscribers,
            ..
        } = self;
        let state = executor.state();
        let mut messages = Vec::new();
        if !said.is_empty() {
            messages = state.chat();
            messages.retain(|message| said.contains(&message.id));
        }
        for subscriber in subscribers {
            for id in &changed {
                if services::get_entity(state, *id, subscriber.viewer).is_ok() {
                    subscriber.known.insert(*id);
                    let _ = subscriber.sender.send(StreamEvent::EntityChanged(*id));
                } else if subscriber.known.remove(id) {
                    let _ = subscriber.sender.send(StreamEvent::Forgotten(*id));
                }
            }
            for id in &removed {
                if subscriber.known.remove(id) {
                    let _ = subscriber.sender.send(StreamEvent::Forgotten(*id));
                }
            }
            let mut looks_different = false;
            if (campaign_changed || !changed.is_empty())
                && let Ok(view) = services::campaign_view(state, subscriber.viewer)
            {
                looks_different = view.initiative != subscriber.battle;
                subscriber.battle = view.initiative;
            }
            if campaign_changed || looks_different {
                let _ = subscriber.sender.send(StreamEvent::CampaignChanged);
            }
            for id in &feed {
                if services::feed_entry(state, subscriber.viewer, *id).is_some() {
                    let _ = subscriber.sender.send(StreamEvent::FeedAppended(*id));
                }
            }
            for message in &messages {
                if authz::message_visible(state.campaign(), message, subscriber.viewer) {
                    let _ = subscriber
                        .sender
                        .send(StreamEvent::ChatAppended(message.id));
                }
            }
        }
    }

    fn retain_live_subscribers(&mut self) {
        self.subscribers
            .retain(|subscriber| subscriber.sender.receiver_count() > 0);
    }

    /// Drops subscribers whose token no longer resolves to their seat.
    ///
    /// The revoked subscriber receives [`StreamEvent::Revoked`] before the
    /// sender is dropped, which closes the channel once that event is read.
    /// Tokenless subscribers are the trusted local path and are never revoked.
    fn revoke_stale_subscribers(&mut self) {
        let registry = &self.registry;
        self.subscribers.retain(|subscriber| {
            let current = subscriber
                .token_hash
                .as_ref()
                .is_none_or(|hash| registry.admits(hash, subscriber.viewer));
            if !current {
                let _ = subscriber.sender.send(StreamEvent::Revoked);
            }
            current
        });
    }

    fn subscribe(
        &mut self,
        viewer: PlayerId,
        token_hash: Option<TokenHash>,
    ) -> Result<EventStream, AppError> {
        let state = self.working_set();
        let campaign = services::campaign_view(state, viewer).map_err(AppError::Engine)?;
        if let Some(hash) = &token_hash
            && !self.registry.admits(hash, viewer)
        {
            return Err(AppError::Unauthorized);
        }
        let known = state
            .headers()
            .into_iter()
            .filter(|header| services::get_entity(state, header.id, viewer).is_ok())
            .map(|header| header.id)
            .collect();
        let (sender, receiver) = broadcast::channel(EVENT_BUFFER);
        self.subscribers.push(Subscriber {
            viewer,
            token_hash,
            sender,
            known,
            battle: campaign.initiative,
        });
        Ok(EventStream { receiver })
    }

    fn working_set(&self) -> &dyn WorkingSet {
        self.executor.state()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use localtt_adapter::{
        reference::FixtureSource,
        rng::ChaChaRng,
        store::{MemoryStore, StoreBackup},
    };
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AclEntry,
            AclLevel,
            AnyEntity,
            Audience,
            Campaign,
            CampaignTime,
            EntityId,
            EntityKind,
            FeedEntry,
            FeedEntryId,
            FeedPayload,
            FieldMask,
            Health,
            KnownStat,
            PlayerId,
            StatKey,
            TokenHash,
            UnixTime,
        },
    };
    use localtt_engine::{
        commands::{Command, Event},
        content::ReferenceSource,
        error::EngineError,
        ports::store::{CampaignSnapshot, CampaignStore, StatePatch, StoreFault},
    };
    use tokio::{sync::broadcast, time::timeout};

    use super::*;
    use crate::compose::ServerEnv;

    struct BackupSpy<S> {
        inner: S,
        syncs: Arc<AtomicUsize>,
    }

    impl<S: CampaignStore> CampaignStore for BackupSpy<S> {
        fn load(&self) -> Result<CampaignSnapshot, StoreFault> {
            self.inner.load()
        }

        fn apply(&mut self, patch: &StatePatch<'_>) -> Result<(), StoreFault> {
            self.inner.apply(patch)
        }
    }

    impl<S: CampaignStore> StoreBackup for BackupSpy<S> {
        fn backup(&mut self, _to: &Path) -> Result<(), StoreFault> {
            Err(StoreFault::Unavailable {
                message: "the backup spy has no file".to_owned(),
            })
        }

        fn sync(&mut self) -> Result<(), StoreFault> {
            self.syncs.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    struct Fixture {
        campaign: Campaign,
        dm: PlayerId,
        owner: PlayerId,
        other: PlayerId,
        entity: AnyEntity,
        entity_id: EntityId,
    }

    fn fixture(acl: Vec<AclEntry>) -> Fixture {
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let owner = builder.player("Owner");
        let other = builder.player("Other");
        let campaign = builder.build();
        let mut stats = StatblockBuilder::character();
        stats.abilities(Abilities::all(10)).hp(32, 32);
        let mut entity = stats
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
            .expect("abilities and hp are set");
        entity.acl = acl;
        let entity_id = entity.id;
        Fixture {
            campaign,
            dm,
            owner,
            other,
            entity: AnyEntity::from(entity),
            entity_id,
        }
    }

    fn seed(fixture: &Fixture) -> MemoryStore {
        let mut store = MemoryStore::new();
        CampaignStore::apply(
            &mut store,
            &StatePatch {
                campaign: Some(&fixture.campaign),
                upserts: vec![&fixture.entity],
                ..StatePatch::default()
            },
        )
        .expect("the fixture is a valid patch");
        store
    }

    fn content() -> Arc<dyn ReferenceSource> {
        Arc::new(FixtureSource::new())
    }

    fn env(content: Arc<dyn ReferenceSource>) -> Box<dyn CommandEnv> {
        Box::new(ServerEnv::with_rng(
            content,
            Box::new(ChaChaRng::from_seed([11; 32])),
        ))
    }

    fn registry() -> Arc<Registry> {
        Arc::new(Registry::new(AuthIndex::default()))
    }

    fn verified(snapshot: CampaignSnapshot) -> VerifiedSnapshot {
        VerifiedSnapshot::new(snapshot).expect("the fixture roster is indexable")
    }

    fn assign_token(campaign: &mut Campaign, seat: PlayerId, token: &str) -> TokenHash {
        let hash = crate::identity::hash_token(token);
        campaign
            .players
            .iter_mut()
            .find(|player| player.id == seat)
            .expect("the seat exists")
            .token_hash = Some(hash.clone());
        hash
    }

    async fn next_event(stream: &mut EventStream) -> Option<StreamEvent> {
        timeout(Duration::from_secs(1), stream.recv())
            .await
            .expect("the stream yields an event or closes")
    }

    fn start_app(fixture: &Fixture) -> (AppHandle, Arc<AtomicUsize>) {
        let store = seed(fixture);
        let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
        let syncs = Arc::new(AtomicUsize::new(0));
        let store = BackupSpy {
            inner: store,
            syncs: Arc::clone(&syncs),
        };
        let content = content();
        let app = AppHandle::start(
            store,
            verified(snapshot),
            env(Arc::clone(&content)),
            content,
        )
        .expect("the actor starts");
        (app, syncs)
    }

    fn hp(view: &EntityView) -> i32 {
        match view.body.as_ref().expect("a visible body") {
            EntityViewBody::Statblock(body) => body.hp.as_ref().expect("HP is visible").current,
            _ => panic!("expected a statblock view"),
        }
    }

    #[tokio::test]
    async fn execute_projects_the_actor_and_dispatches_one_change() {
        let fixture = fixture(Vec::new());
        let (app, syncs) = start_app(&fixture);
        let mut stream = app.subscribe(fixture.dm).await.expect("the DM subscribes");
        let mut other_stream = app
            .subscribe(fixture.other)
            .await
            .expect("another member subscribes");

        let campaign = app
            .campaign(fixture.owner)
            .await
            .expect("a member reads the campaign");
        assert_eq!(campaign.roster.len(), 3);

        let outcome = app
            .execute(
                fixture.dm,
                Command::ApplyDamage {
                    entity: fixture.entity_id,
                    amount: 12,
                    expected_rev: None,
                },
            )
            .await
            .expect("the DM may damage");
        assert_eq!(hp(&outcome.views[0]), 20);
        assert!(outcome.campaign.is_none());
        assert!(outcome.feed.is_empty());
        assert!(outcome.executed.events.iter().any(|event| matches!(
            event,
            Event::EntityChanged { id, .. } if *id == fixture.entity_id
        )));

        let stored = app
            .get_entity(fixture.dm, fixture.entity_id)
            .await
            .expect("the DM reads the updated entity");
        assert_eq!(hp(&stored), 20);
        assert_eq!(
            next_event(&mut stream).await,
            Some(StreamEvent::EntityChanged(fixture.entity_id))
        );
        assert!(
            timeout(Duration::from_millis(50), other_stream.recv())
                .await
                .is_err(),
            "an unrelated member must not receive an event for an unreadable entity"
        );
        assert!(
            app.list_entities(fixture.other)
                .await
                .expect("the call runs")
                .is_empty()
        );

        app.save().await.expect("the spy saves");
        assert_eq!(syncs.load(Ordering::SeqCst), 1);

        app.shutdown().await.expect("the actor stops");
        assert!(matches!(
            app.list_entities(fixture.dm).await,
            Err(AppError::ActorGone)
        ));
        app.shutdown().await.expect("shutdown is idempotent");
    }

    #[tokio::test]
    async fn the_auth_index_tracks_committed_token_changes() {
        // Arrange: the DM seat starts with a known token.
        let mut fixture = fixture(Vec::new());
        let dm_token = "dm-secret";
        fixture
            .campaign
            .players
            .iter_mut()
            .find(|seat| seat.id == fixture.dm)
            .expect("the DM exists")
            .token_hash = Some(crate::identity::hash_token(dm_token));
        let (app, _) = start_app(&fixture);
        assert_eq!(
            app.auth_index()
                .authenticate(dm_token)
                .map(|viewer| viewer.id),
            Some(fixture.dm)
        );

        // Act: issue a player token, then revoke it.
        let player_token = "player-secret";
        app.execute(
            fixture.dm,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: Some(crate::identity::hash_token(player_token)),
            },
        )
        .await
        .expect("the DM may issue a player token");
        let issued = app.auth_index().authenticate(player_token);
        app.execute(
            fixture.dm,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: None,
            },
        )
        .await
        .expect("the DM may revoke a player token");
        let revoked = app.auth_index().authenticate(player_token);

        // Assert
        assert_eq!(issued.map(|viewer| viewer.id), Some(fixture.owner));
        assert_eq!(revoked, None);
    }

    #[tokio::test]
    async fn a_revoked_token_receives_revoked_and_the_stream_closes() {
        // Arrange
        let mut fixture = fixture(Vec::new());
        let owner_hash = assign_token(&mut fixture.campaign, fixture.owner, "owner-secret");
        let (app, _) = start_app(&fixture);
        let mut stream = app
            .subscribe_with_token(fixture.owner, owner_hash)
            .await
            .expect("the owner subscribes");

        // Act
        app.execute(
            fixture.dm,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: None,
            },
        )
        .await
        .expect("the DM revokes the token");

        // Assert
        assert_eq!(next_event(&mut stream).await, Some(StreamEvent::Revoked));
        assert_eq!(
            next_event(&mut stream).await,
            None,
            "the revoked channel closes"
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_token_revoked_before_subscribe_is_refused() {
        // Arrange
        let mut fixture = fixture(Vec::new());
        let owner_hash = assign_token(&mut fixture.campaign, fixture.owner, "owner-secret");
        let dm_hash = assign_token(&mut fixture.campaign, fixture.dm, "dm-secret");
        let (app, _) = start_app(&fixture);
        app.execute(
            fixture.dm,
            Command::SetPlayerToken {
                player: fixture.owner,
                token_hash: None,
            },
        )
        .await
        .expect("the DM revokes the token");

        // Act
        let revoked = app.subscribe_with_token(fixture.owner, owner_hash).await;
        let foreign = app.subscribe_with_token(fixture.owner, dm_hash).await;

        // Assert
        assert!(
            matches!(revoked, Err(AppError::Unauthorized)),
            "a hash revoked before subscribe must not open a stream"
        );
        assert!(
            matches!(foreign, Err(AppError::Unauthorized)),
            "a hash for another seat must not open a stream"
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_failed_auth_rebuild_revokes_token_bound_streams() {
        // Arrange
        let fixture = fixture(Vec::new());
        let store = seed(&fixture);
        let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
        let mut actor = Actor::new(
            BackupSpy {
                inner: store,
                syncs: Arc::new(AtomicUsize::new(0)),
            },
            snapshot,
            env(content()),
            registry(),
        );
        let hash = crate::identity::hash_token("owner-secret");
        let (sender, mut receiver) = broadcast::channel(8);
        actor.subscribers.push(Subscriber {
            viewer: fixture.owner,
            token_hash: Some(hash.clone()),
            sender,
            known: BTreeSet::new(),
            battle: InitiativeView::default(),
        });
        let mut campaign = actor.working_set().campaign().clone();
        for seat in &mut campaign.players {
            if seat.id == fixture.dm || seat.id == fixture.owner {
                seat.token_hash = Some(hash.clone());
            }
        }
        actor.executor.state_mut().apply(&StatePatch {
            campaign: Some(&campaign),
            ..StatePatch::default()
        });

        // Act
        actor.registry.refresh(actor.working_set().campaign());
        actor.dispatch(&Executed {
            warnings: Vec::new(),
            events: Vec::new(),
        });
        let subscribe = actor.subscribe(fixture.owner, Some(hash));

        // Assert
        assert!(
            actor.registry.is_degraded(),
            "the duplicate roster is not indexed"
        );
        assert_eq!(
            timeout(Duration::from_secs(1), receiver.recv())
                .await
                .expect("the stream yields an event"),
            Ok(StreamEvent::Revoked)
        );
        assert!(
            matches!(subscribe, Err(AppError::Unauthorized)),
            "a degraded index refuses new token-bound streams"
        );
    }

    #[tokio::test]
    async fn rotating_the_dm_key_revokes_the_dm_stream() {
        // Arrange
        let mut fixture = fixture(Vec::new());
        let old_hash = assign_token(&mut fixture.campaign, fixture.dm, "old-dm-secret");
        let (app, _) = start_app(&fixture);
        let mut stream = app
            .subscribe_with_token(fixture.dm, old_hash)
            .await
            .expect("the DM subscribes");

        // Act
        app.execute(
            fixture.dm,
            Command::RotateDmKey {
                player: fixture.dm,
                token_hash: crate::identity::hash_token("new-dm-secret"),
            },
        )
        .await
        .expect("the DM key rotates");

        // Assert
        assert_eq!(next_event(&mut stream).await, Some(StreamEvent::Revoked));
        assert_eq!(
            next_event(&mut stream).await,
            None,
            "the revoked channel closes"
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn removing_a_player_revokes_their_stream() {
        // Arrange
        let mut fixture = fixture(Vec::new());
        let owner_hash = assign_token(&mut fixture.campaign, fixture.owner, "owner-secret");
        let (app, _) = start_app(&fixture);
        let mut stream = app
            .subscribe_with_token(fixture.owner, owner_hash)
            .await
            .expect("the owner subscribes");

        // Act
        app.execute(
            fixture.dm,
            Command::RemovePlayer {
                player: fixture.owner,
                reassign_to: fixture.dm,
            },
        )
        .await
        .expect("the DM removes the player");

        // Assert
        assert_eq!(next_event(&mut stream).await, Some(StreamEvent::Revoked));
        assert_eq!(
            next_event(&mut stream).await,
            None,
            "the revoked channel closes"
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_live_token_stays_subscribed_when_another_seat_is_revoked() {
        // Arrange
        let mut fixture = fixture(Vec::new());
        let owner_hash = assign_token(&mut fixture.campaign, fixture.owner, "owner-secret");
        let other_hash = assign_token(&mut fixture.campaign, fixture.other, "other-secret");
        let (app, _) = start_app(&fixture);
        let mut owner_stream = app
            .subscribe_with_token(fixture.owner, owner_hash)
            .await
            .expect("the owner subscribes");
        let mut other_stream = app
            .subscribe_with_token(fixture.other, other_hash)
            .await
            .expect("the other player subscribes");

        // Act
        app.execute(
            fixture.dm,
            Command::SetPlayerToken {
                player: fixture.other,
                token_hash: None,
            },
        )
        .await
        .expect("the DM revokes the other token");
        app.execute(fixture.dm, Command::AdvanceClock { by_seconds: 60 })
            .await
            .expect("the DM advances the clock");

        // Assert
        assert_eq!(
            next_event(&mut owner_stream).await,
            Some(StreamEvent::CampaignChanged)
        );
        assert_eq!(
            next_event(&mut owner_stream).await,
            Some(StreamEvent::CampaignChanged)
        );
        assert_eq!(
            next_event(&mut other_stream).await,
            Some(StreamEvent::Revoked)
        );
        assert_eq!(
            next_event(&mut other_stream).await,
            None,
            "the revoked channel closes"
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn sheet_reads_derive_through_the_actor() {
        let fixture = fixture(Vec::new());
        let (app, _syncs) = start_app(&fixture);

        let sheet = app
            .sheet(fixture.dm, fixture.entity_id)
            .await
            .expect("the DM reads Aria's sheet");
        assert_eq!(sheet.entity, fixture.entity_id);
        assert_eq!(sheet.rev, 0);
        assert!(
            sheet
                .sheet
                .values
                .contains_key(&StatKey::Known(KnownStat::Ac))
        );

        assert!(matches!(
            app.sheet(fixture.other, fixture.entity_id).await,
            Err(AppError::Engine(EngineError::Unauthorized {
                actor,
                entity: Some(id)
            })) if actor == fixture.other && id == fixture.entity_id
        ));
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_check_needs_the_whole_sheet() {
        let mut fixture = fixture(Vec::new());
        let AnyEntity::Statblock(sheet) = &mut fixture.entity else {
            panic!("the fixture is a sheet");
        };
        sheet.acl.push(AclEntry {
            player: fixture.other,
            level: AclLevel::Read,
            field_mask: Some(FieldMask::default()),
        });
        let (app, _syncs) = start_app(&fixture);

        let check = app
            .check(fixture.owner, fixture.entity_id)
            .await
            .expect("the owner checks their sheet");
        assert_eq!(check, SheetCheck::default());
        assert!(matches!(
            app.check(fixture.other, fixture.entity_id).await,
            Err(AppError::Engine(EngineError::Unauthorized { .. }))
        ));
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn content_reads_use_the_shared_source_without_the_actor() {
        let fixture = fixture(Vec::new());
        let (app, _syncs) = start_app(&fixture);
        let query = ContentQuery {
            text: "fire".to_owned(),
            kinds: vec![ContentKind::Spell],
            limit: 10,
            dm_only: false,
        };

        let hits = app
            .search_content(query.clone())
            .await
            .expect("the spell search succeeds");
        assert_eq!(
            hits.iter().map(|hit| hit.id.as_str()).collect::<Vec<_>>(),
            vec!["fixture:spell/fire-bolt"]
        );

        let entry = app
            .content_entry(&hits[0].id)
            .await
            .expect("the entry read succeeds")
            .expect("the fixture entry exists");
        assert_eq!(entry.name, "Fire Bolt");
        assert_eq!(
            entry.description,
            "A mote of fire streaks toward a creature in range."
        );
        assert!(
            !app.content_sources()
                .await
                .expect("sources read")
                .is_empty()
        );

        app.shutdown().await.expect("the actor stops");
        assert_eq!(
            app.search_content(query)
                .await
                .expect("content survives the actor"),
            hits
        );
    }

    #[tokio::test]
    async fn giving_a_handout_is_dm_only_and_refuses_a_non_handout() {
        let fixture = fixture(Vec::new());
        let (app, _syncs) = start_app(&fixture);
        let command = Command::GiveHandout {
            handout: fixture.entity_id,
            recipient: fixture.entity_id,
            qty: None,
            expected_rev: None,
        };

        assert!(matches!(
            app.execute(fixture.owner, command.clone()).await,
            Err(AppError::Engine(EngineError::Unauthorized {
                actor,
                entity: None
            })) if actor == fixture.owner
        ));
        assert!(matches!(
            app.execute(fixture.dm, command).await,
            Err(AppError::Engine(EngineError::Malformed { .. }))
        ));
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn a_non_member_cannot_subscribe() {
        let fixture = fixture(Vec::new());
        let (app, _syncs) = start_app(&fixture);
        let outsider = PlayerId::new();
        assert!(matches!(
            app.subscribe(outsider).await,
            Err(AppError::Engine(EngineError::Unauthorized {
                actor,
                entity: None
            })) if actor == outsider
        ));
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn sharing_reaches_the_grantee_and_unsharing_takes_it_back() {
        let fixture = fixture(Vec::new());
        let (app, _) = start_app(&fixture);
        let mut stream = app
            .subscribe(fixture.other)
            .await
            .expect("a member subscribes");
        let share = |level: Option<AclLevel>| Command::SetAcl {
            entity: fixture.entity_id,
            acl: level
                .map(|level| AclEntry {
                    player: fixture.other,
                    level,
                    field_mask: None,
                })
                .into_iter()
                .collect(),
            expected_rev: None,
        };

        app.execute(fixture.owner, share(Some(AclLevel::Write)))
            .await
            .expect("the owner shares");
        assert_eq!(
            next_event(&mut stream).await,
            Some(StreamEvent::EntityChanged(fixture.entity_id))
        );
        let view = app
            .get_entity(fixture.other, fixture.entity_id)
            .await
            .expect("the grantee reads it");
        assert!(view.writable);
        assert_eq!(view.acl, None, "a grantee does not see the grants");

        assert!(
            matches!(
                app.execute(fixture.other, share(None)).await,
                Err(AppError::Engine(EngineError::Unauthorized { .. }))
            ),
            "write access does not include sharing"
        );

        app.execute(fixture.dm, share(None))
            .await
            .expect("the DM withdraws the grant");
        assert_eq!(
            next_event(&mut stream).await,
            Some(StreamEvent::Forgotten(fixture.entity_id))
        );
        assert!(
            app.get_entity(fixture.other, fixture.entity_id)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_stranger_hears_when_somebody_in_a_battle_looks_different() {
        // Arrange: `other` cannot read Aria's sheet.
        let fixture = fixture(Vec::new());
        let (app, _) = start_app(&fixture);
        let entity = fixture.entity_id;
        let run = async |command| {
            let done = app.execute(fixture.dm, command).await;
            done.expect("the DM may");
        };
        let hurt = |amount| Command::ApplyDamage {
            entity,
            amount,
            expected_rev: None,
        };
        let join = |hidden| Command::SetInitiative {
            entity,
            value: 12,
            hidden: Some(hidden),
        };
        run(join(false)).await;
        let mut stream = app.subscribe(fixture.other).await.expect("a member");
        let told = async |stream: &mut EventStream| {
            let mut events = Vec::new();
            while let Ok(Some(event)) = timeout(Duration::from_millis(50), stream.recv()).await {
                events.push(event);
            }
            events
        };

        // Act and assert: 32 hit points at first.
        run(hurt(1)).await;
        assert_eq!(told(&mut stream).await, [StreamEvent::CampaignChanged]);
        run(hurt(1)).await;
        assert_eq!(told(&mut stream).await, [], "hurt before and hurt now");
        run(hurt(20)).await;
        assert_eq!(told(&mut stream).await, [StreamEvent::CampaignChanged]);
        let view = app.campaign(fixture.other).await.expect("a member");
        assert_eq!(view.initiative.entries[0].health, Some(Health::Bloodied));

        run(join(true)).await;
        told(&mut stream).await;
        run(hurt(20)).await;
        assert_eq!(told(&mut stream).await, [], "nobody hears of a hidden one");
    }

    #[tokio::test]
    async fn a_hidden_entity_is_forgotten_by_a_known_subscriber() {
        let fixture = fixture(Vec::new());
        let store = seed(&fixture);
        let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
        let mut actor = Actor::new(
            BackupSpy {
                inner: store,
                syncs: Arc::new(AtomicUsize::new(0)),
            },
            snapshot,
            env(content()),
            registry(),
        );
        let (sender, mut receiver) = broadcast::channel(8);
        actor.subscribers.push(Subscriber {
            viewer: fixture.other,
            token_hash: None,
            sender,
            known: BTreeSet::from([fixture.entity_id]),
            battle: InitiativeView::default(),
        });

        actor.dispatch(&Executed {
            warnings: Vec::new(),
            events: vec![Event::EntityChanged {
                id: fixture.entity_id,
                rev: 2,
                kind: EntityKind::Pc,
            }],
        });

        assert_eq!(
            timeout(Duration::from_secs(1), receiver.recv())
                .await
                .expect("the stream yields an event")
                .expect("an event"),
            StreamEvent::Forgotten(fixture.entity_id)
        );
    }

    #[tokio::test]
    async fn a_removed_entity_is_forgotten() {
        let fixture = fixture(Vec::new());
        let store = seed(&fixture);
        let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
        let mut actor = Actor::new(
            BackupSpy {
                inner: store,
                syncs: Arc::new(AtomicUsize::new(0)),
            },
            snapshot,
            env(content()),
            registry(),
        );
        let (sender, mut receiver) = broadcast::channel(8);
        actor.subscribers.push(Subscriber {
            viewer: fixture.other,
            token_hash: None,
            sender,
            known: BTreeSet::from([fixture.entity_id]),
            battle: InitiativeView::default(),
        });
        actor.executor.state_mut().apply(&StatePatch {
            removals: vec![fixture.entity_id],
            ..StatePatch::default()
        });

        actor.dispatch(&Executed {
            warnings: Vec::new(),
            events: vec![Event::EntityRemoved {
                id: fixture.entity_id,
            }],
        });

        assert_eq!(
            timeout(Duration::from_secs(1), receiver.recv())
                .await
                .expect("the stream yields an event")
                .expect("an event"),
            StreamEvent::Forgotten(fixture.entity_id)
        );
    }

    #[tokio::test]
    async fn feed_pages_report_a_trimmed_cursor() {
        let fixture = fixture(Vec::new());
        let mut store = MemoryStore::new();
        let feed = [
            FeedEntry {
                id: FeedEntryId::new(3),
                ts: UnixTime::from_seconds(0),
                clock_s: CampaignTime::from_seconds(0),
                actor: None,
                entity: None,
                audience: Audience::Public,
                payload: FeedPayload::Hint {
                    text: "three".to_owned(),
                },
            },
            FeedEntry {
                id: FeedEntryId::new(4),
                ts: UnixTime::from_seconds(0),
                clock_s: CampaignTime::from_seconds(0),
                actor: None,
                entity: None,
                audience: Audience::Public,
                payload: FeedPayload::Hint {
                    text: "four".to_owned(),
                },
            },
        ];
        CampaignStore::apply(
            &mut store,
            &StatePatch {
                campaign: Some(&fixture.campaign),
                upserts: vec![&fixture.entity],
                feed_appends: feed.iter().collect(),
                ..StatePatch::default()
            },
        )
        .expect("the feed is a valid patch");
        let snapshot = CampaignStore::load(&store).expect("the fixture loaded");
        let content = content();
        let app = AppHandle::start(
            BackupSpy {
                inner: store,
                syncs: Arc::new(AtomicUsize::new(0)),
            },
            verified(snapshot),
            env(Arc::clone(&content)),
            content,
        )
        .expect("the actor starts");

        let page = app
            .feed_after(fixture.dm, Some(FeedEntryId::new(1)), 10)
            .await
            .expect("the DM reads the feed");
        assert_eq!(page.trimmed_before, Some(FeedEntryId::new(3)));
        assert_eq!(
            page.entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![FeedEntryId::new(3), FeedEntryId::new(4)]
        );

        let page = app
            .feed_after(fixture.dm, Some(FeedEntryId::new(3)), 10)
            .await
            .expect("the DM reads the feed");
        assert_eq!(page.trimmed_before, None);
        assert_eq!(
            page.entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![FeedEntryId::new(4)]
        );
        app.shutdown().await.expect("the actor stops");
    }

    #[tokio::test]
    async fn stats_count_requests_errors_and_live_subscribers() {
        let fixture = fixture(Vec::new());
        let (app, _syncs) = start_app(&fixture);
        let _stream = app.subscribe(fixture.dm).await.expect("the DM subscribes");
        app.list_entities(fixture.dm)
            .await
            .expect("the DM lists entities");
        assert!(
            app.get_entity(fixture.other, fixture.entity_id)
                .await
                .is_err(),
            "a hidden entity is an error"
        );

        let stats = app.stats().await.expect("stats are readable");

        assert!(stats.requests >= 4);
        assert_eq!(stats.errors, 1);
        assert_eq!(stats.reads, 2);
        assert_eq!(stats.commands, 0);
        assert_eq!(stats.saves, 0);
        assert_eq!(stats.subscribers, 1);
        assert_eq!(stats.queue_capacity, 64);
        assert_eq!(stats.queue_depth, 0);
        assert!(app.uptime() > Duration::ZERO);

        app.shutdown().await.expect("the actor stops");
    }
}
