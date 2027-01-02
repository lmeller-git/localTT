//! Client state shared by every panel.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use localtt_core::types::{
    CampaignTime,
    ChatMessageId,
    EntityId,
    EntityKind,
    FeedEntryId,
    PlayerId,
    RefId,
    Role,
    StatusDuration,
};
use localtt_protocol::{
    CampaignViewDto,
    ChatPageDto,
    ContentEntryDto,
    DiagnosticsDto,
    EffectViewDto,
    EntityViewBodyDto,
    EntityViewDto,
    FeedEntryViewDto,
    HealthDto,
    InviteDto,
    RosterAdminEntryDto,
    SheetViewDto,
    SourceInfoDto,
    StatblockViewDto,
    ToolCallDto,
};

use super::{detail::Detail, popover::Popover};
use crate::{
    chat::{self, ChatLog},
    combat,
    effects::Rolls,
    format,
    format::RollSlipText,
    groups,
    import::ImportNotes,
    merge::PendingUpdate,
    url::{Place, Screen},
};

pub(super) const DEBUG_LIMIT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DebugLevel {
    Info,
    Error,
}

impl DebugLevel {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DebugEntry {
    pub(super) seq: u64,
    pub(super) level: DebugLevel,
    pub(super) message: String,
}

/// Where the browser's credential stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Session {
    /// No credential is in use; the login form is showing.
    #[default]
    SignedOut,
    /// A token was submitted and its first reads are still in flight.
    Connecting,
    /// The token was accepted and the shell is live.
    Ready,
}

/// A concentration save the DM still has to settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ConcentrationPrompt {
    pub(super) entity: EntityId,
    pub(super) dc: i32,
    /// The save, once somebody rolled it.
    pub(super) rolled: Option<i32>,
    /// Whether the app was already told to roll it by itself.
    pub(super) tried: bool,
}

#[derive(Clone, Default)]
pub(super) struct AppState {
    pub(super) token: Option<String>,
    pub(super) session: Session,
    pub(super) health: Option<HealthDto>,
    pub(super) campaign: Option<CampaignViewDto>,
    pub(super) entities: Vec<EntityViewDto>,
    pub(super) screen: Screen,
    /// The open document: a paper on the papers screen, a sheet elsewhere.
    pub(super) selected: Option<EntityId>,
    /// The sheet to come back to while the papers screen shows.
    pub(super) parked: Option<EntityId>,
    /// The reference entry that is open, before and after it is loaded.
    pub(super) reading: Option<RefId>,
    /// The one form or list open on top of the screen.
    pub(super) popover: Option<Popover>,
    /// What is left to do by hand on sheets read from a PDF.
    pub(super) imports: BTreeMap<EntityId, ImportNotes>,
    /// Updates from a PDF that are not decided yet, by the sheet they change.
    pub(super) updates: BTreeMap<EntityId, Arc<PendingUpdate>>,
    /// The papers this browser has opened.
    pub(super) seen: BTreeSet<EntityId>,
    /// Derived sheets by entity; a stale one stays until its reload lands.
    pub(super) sheets: BTreeMap<EntityId, SheetViewDto>,
    /// Sheets a clock move may have changed without a new revision.
    pub(super) stale_sheets: BTreeSet<EntityId>,
    pub(super) sheets_loading: bool,
    pub(super) concentration: Vec<ConcentrationPrompt>,
    pub(super) feed: Vec<FeedEntryViewDto>,
    pub(super) feed_trimmed_before: Option<FeedEntryId>,
    pub(super) chat: ChatLog,
    /// The last message that was on the screen of this browser.
    pub(super) chat_read: Option<ChatMessageId>,
    /// The last message of somebody else, in one line.
    pub(super) chat_slip: Option<(ChatMessageId, String)>,
    /// Everybody's messages, once the debug panel asked for them.
    pub(super) inspection: Option<ChatLog>,
    /// The latest tool calls of agents, oldest first, if the server tells.
    pub(super) tool_calls: Vec<ToolCallDto>,
    pub(super) sources: Vec<SourceInfoDto>,
    pub(super) content: Option<ContentEntryDto>,
    pub(super) status: String,
    pub(super) stream_status: String,
    pub(super) error: Option<String>,
    pub(super) busy: bool,
    pub(super) roster: Option<Vec<RosterAdminEntryDto>>,
    pub(super) roster_busy: bool,
    pub(super) roster_draft: String,
    pub(super) roster_seq: u64,
    pub(super) roster_revision: u64,
    pub(super) show_roster: bool,
    pub(super) invite: Option<InviteDto>,
    pub(super) invite_copy_failed: bool,
    pub(super) pending_removal: Option<PlayerId>,
    pub(super) pending_join: Option<String>,
    pub(super) diagnostics: Option<DiagnosticsDto>,
    pub(super) debug: Vec<DebugEntry>,
    pub(super) debug_seq: u64,
    pub(super) show_debug: bool,
    /// Whether the DM's rolls are shown to the players.
    pub(super) open_rolls: bool,
    /// The last roll made here.
    pub(super) last_roll: Option<RollSlipText>,
    /// The effects on targets that wait and concern this person.
    pub(super) effects: Vec<EffectViewDto>,
    /// How often they were asked for.
    pub(super) effects_asked: u64,
    /// Belongs to the browser, so it outlives the session.
    pub(super) detail: Detail,
    /// Which rolls the browser leaves to the server; belongs to it as well.
    pub(super) rolls: Rolls,
}

/// Whether documents of this kind open on the "Things" screen instead of as a sheet.
pub(super) const fn is_thing(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Note | EntityKind::Handout | EntityKind::Chest
    )
}

impl AppState {
    /// Drops everything owned by the current credential.
    ///
    /// The login input and the debug ring live outside the session so a
    /// rejected token can explain itself after the shell is gone.
    pub(super) fn reset_session(&mut self) {
        self.token = None;
        self.session = Session::SignedOut;
        self.health = None;
        self.campaign = None;
        self.entities.clear();
        self.screen = Screen::Home;
        self.selected = None;
        self.parked = None;
        self.reading = None;
        self.popover = None;
        self.imports.clear();
        self.updates.clear();
        self.sheets.clear();
        self.stale_sheets.clear();
        self.sheets_loading = false;
        self.concentration.clear();
        self.feed.clear();
        self.open_rolls = false;
        self.last_roll = None;
        self.effects.clear();
        self.feed_trimmed_before = None;
        self.chat = ChatLog::default();
        self.chat_read = None;
        self.chat_slip = None;
        self.inspection = None;
        self.tool_calls.clear();
        self.sources.clear();
        self.content = None;
        self.status.clear();
        self.stream_status.clear();
        self.busy = false;
        self.roster = None;
        self.roster_busy = false;
        self.roster_draft.clear();
        self.roster_revision = 0;
        self.show_roster = false;
        self.invite = None;
        self.invite_copy_failed = false;
        self.pending_removal = None;
        self.diagnostics = None;
        self.show_debug = false;
    }

    /// Switches the screen. The open sheet waits while papers show.
    pub(super) fn go(&mut self, screen: Screen) {
        let papers = |screen| screen == Screen::Papers;
        match (papers(self.screen), papers(screen)) {
            (false, true) => self.parked = self.selected.take(),
            (true, false) => self.selected = self.parked.take(),
            (true, true) | (false, false) => {}
        }
        self.screen = screen;
    }

    /// Opens a document on the screen it belongs to.
    pub(super) fn open(&mut self, id: EntityId) {
        let paper = self.entity(id).is_some_and(|entity| is_thing(entity.kind));
        self.go(if paper { Screen::Papers } else { Screen::Home });
        self.selected = Some(id);
    }

    /// Closes what is open on this screen. A player's sheet stays.
    pub(super) fn close(&mut self) {
        match self.screen {
            Screen::Reference => {
                self.reading = None;
                self.content = None;
            }
            Screen::Home if !self.is_dm() => {}
            Screen::Home | Screen::Papers => self.selected = None,
            Screen::Talk | Screen::Log => {}
        }
    }

    /// The open sheet, also while papers show.
    pub(super) fn sheet_id(&self) -> Option<EntityId> {
        if self.screen == Screen::Papers {
            self.parked
        } else {
            self.selected
        }
    }

    /// Whether the document is open, on this screen or waiting behind it.
    pub(super) fn is_open(&self, id: EntityId) -> bool {
        self.selected == Some(id) || self.parked == Some(id)
    }

    /// The sheet a player starts on: their own, else one they may read.
    pub(super) fn first_sheet(&self) -> Option<EntityId> {
        let sheets = || self.entities.iter().filter(|entity| !is_thing(entity.kind));
        sheets()
            .find(|entity| entity.writable)
            .or_else(|| sheets().next())
            .map(|entity| entity.id)
    }

    /// What the address bar should say.
    pub(super) fn place(&self) -> Place {
        Place {
            screen: self.screen,
            open: match self.screen {
                Screen::Home | Screen::Papers => self.selected.map(|id| id.to_string()),
                Screen::Reference => self.reading.as_ref().map(ToString::to_string),
                Screen::Talk | Screen::Log => None,
            },
        }
    }

    /// Whether someone else's paper reached this player and is still unread.
    pub(super) fn is_unread(&self, entity: &EntityViewDto) -> bool {
        matches!(entity.kind, EntityKind::Note | EntityKind::Handout)
            && !self.is_dm()
            && !self.seen.contains(&entity.id)
            && self
                .campaign
                .as_ref()
                .is_some_and(|campaign| campaign.viewer != entity.owner)
    }

    /// Who is signed in, once the campaign is loaded.
    pub(super) fn viewer(&self) -> Option<PlayerId> {
        self.campaign.as_ref().map(|campaign| campaign.viewer)
    }

    /// Takes messages that were just said and points out the last one of
    /// somebody else.
    pub(super) fn hear(&mut self, page: ChatPageDto) {
        let new = self.chat.follow(page);
        let Some(campaign) = &self.campaign else {
            return;
        };
        let mut others = new.iter().rev();
        if let Some(message) = others.find(|message| message.by != campaign.viewer) {
            let line = chat::line(message, campaign.viewer, &campaign.roster);
            self.chat_slip = Some((message.id, chat::notice(&line)));
        }
    }

    /// How many messages wait on the "Talk" screen.
    pub(super) fn unread_messages(&self) -> usize {
        let viewer = self.viewer();
        viewer.map_or(0, |viewer| self.chat.unread(self.chat_read, viewer))
    }

    /// The visible view of one entity.
    pub(super) fn entity(&self, id: EntityId) -> Option<&EntityViewDto> {
        self.entities.iter().find(|entity| entity.id == id)
    }

    /// Whether a creature is the DM's own and not a player's.
    pub(super) fn is_monster(&self, id: EntityId) -> bool {
        let Some(campaign) = &self.campaign else {
            return false;
        };
        self.entity(id).is_some_and(|entity| {
            let mut seats = campaign.roster.iter();
            let owner = seats.find(|seat| seat.id == entity.owner);
            owner.is_none_or(|seat| seat.role == Role::Dm)
        })
    }

    /// Whether effects go on without the word of the DM.
    pub(super) fn automatic_effects(&self) -> bool {
        let campaign = self.campaign.as_ref();
        campaign.is_some_and(|campaign| campaign.settings.automatic_effects)
    }

    /// Whether this browser rolls for a creature without asking, because its DM
    /// chose that.
    pub(super) fn rolls_by_itself(&self, id: EntityId) -> bool {
        self.is_dm() && self.rolls.for_monsters() && self.is_monster(id)
    }

    /// The visible statblock of one entity.
    pub(super) fn statblock(&self, id: EntityId) -> Option<&StatblockViewDto> {
        match self.entity(id)?.body.as_ref()? {
            EntityViewBodyDto::Statblock(stats) => Some(stats),
            _ => None,
        }
    }

    /// The campaign instant; the origin until the campaign is loaded.
    pub(super) fn now(&self) -> CampaignTime {
        self.campaign
            .as_ref()
            .map_or_else(|| CampaignTime::from_seconds(0), |campaign| campaign.clock)
    }

    /// The time it is for one creature, which differs while the party is split.
    pub(super) fn time_of(&self, id: EntityId) -> CampaignTime {
        self.campaign
            .as_ref()
            .map_or_else(|| self.now(), |campaign| groups::time_of(campaign, id))
    }

    /// Whether the creature waits with a group that is not played.
    pub(super) fn is_paused(&self, id: EntityId) -> bool {
        self.group_of_paused(id).is_some()
    }

    /// The name of the paused group that the creature waits with.
    pub(super) fn group_of_paused(&self, id: EntityId) -> Option<String> {
        let group = groups::paused_with(self.campaign.as_ref()?, id)?;
        Some(group.name.clone())
    }

    /// Whether the sun is up in the game; it is until the campaign is known.
    pub(super) fn is_day(&self) -> bool {
        self.campaign
            .as_ref()
            .is_none_or(|campaign| format::is_day(campaign.clock, campaign.settings.dawn_hour))
    }

    /// Stores the campaign and marks the sheets a clock move can change.
    ///
    /// A timed status that runs out changes derived values without touching
    /// the entity's revision.
    pub(super) fn set_campaign(&mut self, campaign: CampaignViewDto) {
        if let Some(known) = &self.campaign {
            let moved =
                |id: &EntityId| groups::time_of(known, *id) != groups::time_of(&campaign, *id);
            let timed = self
                .entities
                .iter()
                .map(|entity| entity.id)
                .filter(moved)
                .filter(|id| {
                    self.statblock(*id)
                        .and_then(|stats| stats.statuses.as_ref())
                        .is_some_and(|statuses| {
                            statuses.iter().any(|status| {
                                matches!(status.duration, StatusDuration::Timed { .. })
                            })
                        })
                })
                .collect::<Vec<_>>();
            self.stale_sheets.extend(timed);
        }
        if let Some(health) = self.health.as_mut() {
            health.clock = campaign.clock;
        }
        self.campaign = Some(campaign);
    }

    /// The next statblock whose derived sheet is missing or out of date.
    pub(super) fn next_stale_sheet(&self) -> Option<EntityId> {
        self.entities
            .iter()
            .filter(|entity| {
                entity.kind.is_creature()
                    && matches!(entity.body, Some(EntityViewBodyDto::Statblock(_)))
            })
            .find(|entity| {
                self.stale_sheets.contains(&entity.id)
                    || self
                        .sheets
                        .get(&entity.id)
                        .is_none_or(|sheet| sheet.rev < entity.rev)
            })
            .map(|entity| entity.id)
    }

    /// Whether the entity has a running concentration.
    pub(super) fn is_concentrating(&self, id: EntityId) -> bool {
        self.statblock(id)
            .and_then(|stats| stats.statuses.as_deref())
            .is_some_and(|statuses| combat::is_concentrating(statuses, self.time_of(id)))
    }

    /// Switches the view. Open prompts go, because the simple view cannot
    /// settle them.
    pub(super) fn set_detail(&mut self, detail: Detail) {
        self.detail = detail;
        self.concentration.clear();
    }

    /// Asks for a concentration save, replacing an older one of the creature.
    /// The simple view leaves saves to the table.
    pub(super) fn prompt_concentration(&mut self, entity: EntityId, damage: i32) {
        if self.detail == Detail::Simple {
            return;
        }
        self.concentration.retain(|prompt| prompt.entity != entity);
        self.concentration.push(ConcentrationPrompt {
            entity,
            dc: combat::concentration_dc(damage),
            rolled: None,
            tried: false,
        });
    }

    /// Stores one entity view.
    ///
    /// A response that was overtaken by a newer revision is ignored.
    pub(super) fn upsert_entity(&mut self, view: EntityViewDto) {
        let Some(known) = self.entities.iter_mut().find(|entity| entity.id == view.id) else {
            self.entities.push(view);
            return;
        };
        if view.rev >= known.rev {
            *known = view;
        }
    }

    /// Stores one derived sheet unless a newer one is already cached.
    pub(super) fn upsert_sheet(&mut self, sheet: SheetViewDto) {
        self.stale_sheets.remove(&sheet.entity);
        if self
            .sheets
            .get(&sheet.entity)
            .is_none_or(|known| sheet.rev >= known.rev)
        {
            self.sheets.insert(sheet.entity, sheet);
        }
    }

    /// Replaces every entity view, dropping the sheets and the selection that
    /// no longer match one.
    pub(super) fn replace_entities(&mut self, entities: Vec<EntityViewDto>) {
        self.entities = entities;
        let entities = &self.entities;
        self.sheets.retain(|id, sheet| {
            entities
                .iter()
                .any(|entity| entity.id == *id && sheet.rev <= entity.rev)
        });
        for open in [&mut self.selected, &mut self.parked] {
            open.take_if(|id| !entities.iter().any(|entity| entity.id == *id));
        }
    }

    /// Forgets one entity the viewer can no longer read.
    pub(super) fn forget_entity(&mut self, id: EntityId) {
        self.entities.retain(|entity| entity.id != id);
        self.sheets.remove(&id);
        self.imports.remove(&id);
        self.updates.remove(&id);
        self.stale_sheets.remove(&id);
        self.concentration.retain(|prompt| prompt.entity != id);
        for open in [&mut self.selected, &mut self.parked] {
            open.take_if(|open| *open == id);
        }
    }

    /// Whether the signed-in viewer holds the DM role.
    pub(super) fn is_dm(&self) -> bool {
        let Some(campaign) = self.campaign.as_ref() else {
            return false;
        };
        campaign
            .roster
            .iter()
            .any(|entry| entry.id == campaign.viewer && entry.role == Role::Dm)
    }

    /// Whether the signed-in viewer may share or delete the entity.
    pub(super) fn manages(&self, id: EntityId) -> bool {
        self.is_dm()
            || self.entity(id).is_some_and(|entity| {
                self.campaign
                    .as_ref()
                    .is_some_and(|campaign| campaign.viewer == entity.owner)
            })
    }

    /// Monsters without hit points that are not part of the battle.
    pub(super) fn fallen_monsters(&self) -> Vec<(EntityId, String)> {
        let queued = |id| {
            self.is_paused(id)
                || self.campaign.as_ref().is_some_and(|campaign| {
                    let mut order = campaign.initiative.entries.iter();
                    order.any(|entry| entry.entity == id)
                })
        };
        self.entities
            .iter()
            .filter(|entity| entity.kind == EntityKind::Monster && !queued(entity.id))
            .filter(|entity| {
                self.statblock(entity.id)
                    .and_then(|stats| stats.hp)
                    .is_some_and(|hp| hp.current <= 0)
            })
            .map(|entity| (entity.id, format::entity_name(entity)))
            .collect()
    }

    pub(super) fn record_debug(&mut self, level: DebugLevel, message: impl Into<String>) {
        self.debug_seq = self.debug_seq.saturating_add(1);
        if self.debug.len() >= DEBUG_LIMIT {
            self.debug.remove(0);
        }
        self.debug.push(DebugEntry {
            seq: self.debug_seq,
            level,
            message: message.into(),
        });
    }

    pub(super) fn note(&mut self, message: impl Into<String>) {
        self.record_debug(DebugLevel::Info, message);
    }

    pub(super) fn fail(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.error = Some(message.clone());
        self.record_debug(DebugLevel::Error, message);
    }
}
