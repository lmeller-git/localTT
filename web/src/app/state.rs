//! Client state shared by every panel.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    CampaignTime,
    EntityId,
    EntityKind,
    FeedEntryId,
    PlayerId,
    Role,
    StatusDuration,
};
use localtt_protocol::{
    CampaignViewDto,
    ContentEntryDto,
    ContentSummaryDto,
    DiagnosticsDto,
    EntityViewBodyDto,
    EntityViewDto,
    FeedEntryViewDto,
    HealthDto,
    InviteDto,
    RosterAdminEntryDto,
    SheetViewDto,
    SourceInfoDto,
    StatblockViewDto,
};

use super::detail::Detail;
use crate::{combat, format, format::RollSlipText};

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
    /// The rolled save, once there is one.
    pub(super) rolled: Option<i32>,
}

#[derive(Clone, Default)]
pub(super) struct AppState {
    pub(super) token: Option<String>,
    pub(super) session: Session,
    pub(super) health: Option<HealthDto>,
    pub(super) campaign: Option<CampaignViewDto>,
    pub(super) entities: Vec<EntityViewDto>,
    pub(super) selected: Option<EntityId>,
    /// Derived sheets by entity; a stale one stays until its reload lands.
    pub(super) sheets: BTreeMap<EntityId, SheetViewDto>,
    /// Sheets a clock move may have changed without a new revision.
    pub(super) stale_sheets: BTreeSet<EntityId>,
    pub(super) sheets_loading: bool,
    pub(super) concentration: Vec<ConcentrationPrompt>,
    pub(super) feed: Vec<FeedEntryViewDto>,
    pub(super) feed_trimmed_before: Option<FeedEntryId>,
    pub(super) sources: Vec<SourceInfoDto>,
    pub(super) search_results: Vec<ContentSummaryDto>,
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
    /// Belongs to the browser, so it outlives the session.
    pub(super) detail: Detail,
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
        self.selected = None;
        self.sheets.clear();
        self.stale_sheets.clear();
        self.sheets_loading = false;
        self.concentration.clear();
        self.feed.clear();
        self.open_rolls = false;
        self.last_roll = None;
        self.feed_trimmed_before = None;
        self.sources.clear();
        self.search_results.clear();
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

    /// The visible view of one entity.
    pub(super) fn entity(&self, id: EntityId) -> Option<&EntityViewDto> {
        self.entities.iter().find(|entity| entity.id == id)
    }

    /// The view of the selected entity.
    pub(super) fn selected_view(&self) -> Option<&EntityViewDto> {
        self.selected.and_then(|id| self.entity(id))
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

    /// Stores the campaign and marks the sheets a clock move can change.
    ///
    /// A timed status that runs out changes derived values without touching
    /// the entity's revision.
    pub(super) fn set_campaign(&mut self, campaign: CampaignViewDto) {
        if self
            .campaign
            .as_ref()
            .is_some_and(|known| known.clock != campaign.clock)
        {
            let timed = self
                .entities
                .iter()
                .map(|entity| entity.id)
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
            .filter(|entity| matches!(entity.body, Some(EntityViewBodyDto::Statblock(_))))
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
            .is_some_and(|statuses| combat::is_concentrating(statuses, self.now()))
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
        });
    }

    /// Stores one entity view and returns whether the entity is new.
    ///
    /// A response that was overtaken by a newer revision is ignored.
    pub(super) fn upsert_entity(&mut self, view: EntityViewDto) -> bool {
        let Some(known) = self.entities.iter_mut().find(|entity| entity.id == view.id) else {
            self.entities.push(view);
            return true;
        };
        if view.rev >= known.rev {
            *known = view;
        }
        false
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
        if self.selected.is_some() && self.selected_view().is_none() {
            self.selected = None;
        }
    }

    /// Forgets one entity the viewer can no longer read.
    pub(super) fn forget_entity(&mut self, id: EntityId) {
        self.entities.retain(|entity| entity.id != id);
        self.sheets.remove(&id);
        self.stale_sheets.remove(&id);
        self.concentration.retain(|prompt| prompt.entity != id);
        if self.selected == Some(id) {
            self.selected = None;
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
            self.campaign.as_ref().is_some_and(|campaign| {
                campaign
                    .initiative
                    .entries
                    .iter()
                    .any(|entry| entry.entity == id)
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
