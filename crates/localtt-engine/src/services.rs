//! Read-only services over the working set (see `docs/engine.md` section 5).

use localtt_core::types::{
    AnyEntity,
    CampaignTime,
    EntityId,
    FeedEntry,
    FeedEntryId,
    Health,
    PlayerId,
    SpellEntryId,
    StatblockEntity,
};

use crate::{
    authz::{
        self,
        Acquaintance,
        CampaignView,
        EntityView,
        FeedEntryView,
        InitiativeView,
        RosterAdminEntry,
    },
    casting::{self, CastPlan},
    chat::{self, ChatCursor, ChatPage},
    commands::Event,
    content::{ReferenceSource, materialize_content, weapon_named},
    effects::{self, EffectView},
    error::EngineError,
    executor::Executed,
    level_up::{self, LevelUp, LevelUpPlan},
    merge::{self, CharacterUpdate, MergePlan},
    rules::{self, DerivedSheet, Named, RulesContext, SheetCheck, WrittenNumbers},
    state::WorkingSet,
    transfer::require_character,
};

/// The acting client's post-commit projection.
///
/// Views are scoped to the actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutcome {
    /// Warnings and delivery hints returned by the engine.
    pub executed: Executed,
    /// Fresh views of entities the actor can still read.
    pub views: Vec<EntityView>,
    /// The fresh campaign view when the campaign document changed.
    pub campaign: Option<CampaignView>,
    /// Fresh views of the visible entries appended by this command.
    pub feed: Vec<FeedEntryView>,
}

/// One ascending feed page plus the ring-trim signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedPage {
    /// Visible entries after the cursor, ascending.
    pub entries: Vec<FeedEntryView>,
    /// Oldest retained id when the cursor sits below the ring, so the client
    /// knows entries between its cursor and the retained window were lost.
    pub trimmed_before: Option<FeedEntryId>,
}

/// Every entity the viewer may read, ascending id.
///
/// Infallible: ids come from `WorkingSet::headers`, and an id its own working
/// set cannot resolve (absent or a store fault) is skipped (it cannot happen;
/// engine unit tests pin the behavior).
#[inline]
pub fn list_entities(state: &dyn WorkingSet, viewer: PlayerId) -> Vec<EntityView> {
    let campaign = state.campaign();
    state
        .headers()
        .into_iter()
        .filter_map(|header| {
            let entity = state.entity(header.id).ok().flatten()?;
            authz::can_read(campaign, &entity, viewer)
                .then(|| authz::view_of(campaign, &entity, viewer))
        })
        .collect()
}

/// One entity view for one viewer: missing before unauthorized.
///
/// `NotFound { entity, element: None }` when the id is absent;
/// `Unauthorized { actor: viewer, entity: Some(id) }` when present but
/// unreadable; otherwise the same view `list_entities` would return.
#[inline]
pub fn get_entity(
    state: &dyn WorkingSet,
    id: EntityId,
    viewer: PlayerId,
) -> Result<EntityView, EngineError> {
    let Some(entity) = state.entity(id)? else {
        return Err(EngineError::NotFound {
            entity: id,
            element: None,
        });
    };
    let campaign = state.campaign();
    if !authz::can_read(campaign, &entity, viewer) {
        return Err(EngineError::Unauthorized {
            actor: viewer,
            entity: Some(id),
        });
    }
    Ok(authz::view_of(campaign, &entity, viewer))
}

/// The campaign as one roster member sees it; a non-member is unauthorized.
///
/// This is the campaign-level companion to [`get_entity`]: membership gates
/// the document, and the roster carries no join-token material.
///
/// # Errors
///
/// Returns [`EngineError::Unauthorized`] when `viewer` is not on the roster.
#[inline]
pub fn campaign_view(
    state: &dyn WorkingSet,
    viewer: PlayerId,
) -> Result<CampaignView, EngineError> {
    let campaign = state.campaign();
    if campaign.split.is_none() {
        let mut view = authz::view_of_campaign(campaign, viewer)?;
        look_at(state, &mut view.initiative, view.clock)?;
        return Ok(view);
    }
    let mut knows = Acquaintance::default();
    for header in state.headers() {
        let Some(entity) = state.entity(header.id)? else {
            continue;
        };
        if authz::can_read(campaign, &entity, viewer) {
            knows.known.insert(header.id);
        }
        if header.owner == viewer {
            knows.owned.insert(header.id);
        }
    }
    let mut view = authz::view_of_split_campaign(campaign, viewer, &knows)?;
    look_at(state, &mut view.initiative, view.clock)?;
    for group in &mut view.groups {
        if let Some(battle) = &mut group.initiative {
            look_at(state, battle, group.clock)?;
        }
    }
    Ok(view)
}

/// Says how hurt everybody in an order looks.
fn look_at(
    state: &dyn WorkingSet,
    order: &mut InitiativeView,
    now: CampaignTime,
) -> Result<(), EngineError> {
    for entry in &mut order.entries {
        if let Some(AnyEntity::Statblock(creature)) = state.entity(entry.entity)? {
            let maximum = rules::hp_maximum(&creature, now);
            entry.health = Health::of(creature.body.hp.current, maximum);
        }
    }
    Ok(())
}

/// The DM's roster administration projection.
///
/// This is the only roster read that reports `has_invite`; ordinary campaign
/// views stay secret-free (ENG-30).
///
/// # Errors
///
/// Returns [`EngineError::Unauthorized`] when `viewer` is not the campaign DM.
#[inline]
pub fn admin_roster(
    state: &dyn WorkingSet,
    viewer: PlayerId,
) -> Result<Vec<RosterAdminEntry>, EngineError> {
    authz::admin_roster(state.campaign(), viewer)
}

/// One statblock's derived sheet at the campaign instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetView {
    /// The entity the sheet belongs to.
    pub entity: EntityId,
    /// The entity revision the derivation read.
    pub rev: u64,
    /// Computed values, resources, slots, hit dice and warnings.
    pub sheet: DerivedSheet,
}

/// Derives one statblock for one viewer.
///
/// The viewer must be able to read the whole document: a masked read sees an
/// [`EntityView`], but the derived sheet recomputes from sections that may be
/// hidden, so a partial derivation is denied rather than leaked. The
/// derivation resolves inventory references through `reference` and uses the
/// campaign clock for time-gated rules.
///
/// # Errors
///
/// [`EngineError::NotFound`] for a missing id, [`EngineError::Unauthorized`]
/// for a non-member, an unreadable entity or a masked read,
/// [`EngineError::Malformed`] for a non-statblock, and
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn derived_sheet(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    id: EntityId,
    viewer: PlayerId,
) -> Result<SheetView, EngineError> {
    let statblock = whole_statblock(state, id, viewer)?;
    Ok(SheetView {
        entity: id,
        rev: statblock.rev,
        sheet: detached_sheet(&statblock, reference, state.campaign().time_of(id))?,
    })
}

/// Derives a character that is in no campaign, at the clock time `now`.
///
/// # Errors
///
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn detached_sheet(
    character: &StatblockEntity,
    reference: &dyn ReferenceSource,
    now: CampaignTime,
) -> Result<DerivedSheet, EngineError> {
    let content = materialize_content(character, reference)?;
    let context = RulesContext {
        now,
        content: &content,
    };
    Ok(rules::derive(character, &context))
}

/// Compares one character with the rules, for one viewer.
///
/// The access rules are those of [`derived_sheet`]: a masked read is denied,
/// because a finding would tell what the mask hides.
///
/// # Errors
///
/// As [`derived_sheet`].
#[inline]
pub fn check_sheet(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    id: EntityId,
    viewer: PlayerId,
) -> Result<SheetCheck, EngineError> {
    let statblock = whole_statblock(state, id, viewer)?;
    let now = state.campaign().time_of(id);
    check_draft(&statblock, &WrittenNumbers::default(), reference, now)
}

/// Compares a character that need not be in the campaign with the rules, and
/// `written` numbers with the calculated ones.
///
/// # Errors
///
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn check_draft(
    draft: &StatblockEntity,
    written: &WrittenNumbers,
    reference: &dyn ReferenceSource,
    now: CampaignTime,
) -> Result<SheetCheck, EngineError> {
    let content = materialize_content(draft, reference)?;
    let mut named = spells_named(draft, reference)?;
    for line in &draft.body.attacks {
        if let Some(weapon) = weapon_named(&line.name, reference)? {
            named.weapons.insert(line.id, weapon);
        }
    }
    let context = RulesContext {
        now,
        content: &content,
    };
    Ok(rules::check(draft, written, &named, &context))
}

/// The spells a sheet links to or names, and the classes that have a list.
///
/// As with every typed name, one that only the DM can see needs a link.
fn spells_named(
    draft: &StatblockEntity,
    reference: &dyn ReferenceSource,
) -> Result<Named, EngineError> {
    let mut named = Named::default();
    let mut blocks = draft.body.spellcasting.iter();
    if blocks.all(|block| block.spells.is_empty()) {
        return Ok(named);
    }
    let known = reference.spells().map_err(EngineError::Content)?;
    let written = draft.body.spellcasting.iter();
    for spell in written.flat_map(|block| &block.spells) {
        let found = known.iter().find(|known| match &spell.reference {
            Some(id) => known.id == *id,
            None => {
                known.name.eq_ignore_ascii_case(spell.name.trim())
                    && !reference.is_dm_only(&known.id)
            }
        });
        if let Some(found) = found {
            named.spells.insert(spell.id, found.data.clone());
        }
    }
    named.spell_lists = known
        .into_iter()
        .flat_map(|spell| spell.data.classes)
        .collect();
    Ok(named)
}

/// Says what one more level with these choices would change, without changing
/// anything.
///
/// The access rules are those of [`derived_sheet`]. A subclass or feat that only
/// the DM may look up is not offered to a player.
///
/// # Errors
///
/// As [`derived_sheet`], and [`EngineError::Malformed`] for a creature, a level
/// above 20 or a choice that no level can offer.
#[inline]
pub fn level_up_plan(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    id: EntityId,
    choices: &LevelUp,
    viewer: PlayerId,
) -> Result<LevelUpPlan, EngineError> {
    let statblock = whole_statblock(state, id, viewer)?;
    let now = state.campaign().time_of(id);
    let mut plan = level_up_draft(&statblock, choices, reference, now)?;
    if !authz::dm(state.campaign(), viewer) {
        level_up::hide_from_players(&mut plan, reference);
    }
    Ok(plan)
}

/// Says what casting a spell from a sheet takes and what the sheet has for it,
/// without changing anything.
///
/// # Errors
///
/// [`EngineError::NotFound`] for a missing sheet or spell,
/// [`EngineError::Unauthorized`] for a viewer who may not read the whole sheet,
/// [`EngineError::Malformed`] for anything but a statblock, and
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn cast_plan(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    id: EntityId,
    spell: SpellEntryId,
    viewer: PlayerId,
) -> Result<CastPlan, EngineError> {
    let caster = whole_statblock(state, id, viewer)?;
    casting::plan(&caster, spell, reference, state.campaign().time_of(id))
}

/// The effects that wait and concern `viewer`, oldest first.
///
/// The DM sees all of them with what the rolls come to. A player sees their own,
/// and those that ask one of their creatures for a save.
///
/// # Errors
///
/// [`EngineError::Unauthorized`] for a non-member, and [`EngineError::Content`]
/// when the reference source fails.
#[inline]
pub fn effects(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    viewer: PlayerId,
) -> Result<Vec<EffectView>, EngineError> {
    effects::views(state, reference, viewer)
}

/// The character in the campaign that a character from a file can update: the same
/// one, or else the one it was copied from.
///
/// `None` when there is none of the same ruleset that `actor` may change.
#[must_use]
#[inline]
pub fn update_target(
    state: &dyn WorkingSet,
    character: &StatblockEntity,
    actor: PlayerId,
) -> Option<EntityId> {
    [Some(character.id), character.origin]
        .into_iter()
        .flatten()
        .find(|id| {
            writable_character(state, *id, actor)
                .is_ok_and(|known| known.ruleset == character.ruleset)
        })
}

/// Says what an update from a file would change and what is to decide, without
/// changing anything.
///
/// # Errors
///
/// [`EngineError::NotFound`] for a missing id, [`EngineError::Unauthorized`] for
/// a viewer who may not read and write the whole sheet,
/// [`EngineError::Malformed`] for anything but player characters of one ruleset,
/// and [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn update_plan(
    state: &dyn WorkingSet,
    reference: &dyn ReferenceSource,
    id: EntityId,
    update: &CharacterUpdate,
    viewer: PlayerId,
) -> Result<MergePlan, EngineError> {
    let character = writable_character(state, id, viewer)?;
    let now = state.campaign().time_of(id);
    merge::apply(&character, update, now, reference).map(|(_, plan)| plan)
}

fn writable_character(
    state: &dyn WorkingSet,
    id: EntityId,
    actor: PlayerId,
) -> Result<StatblockEntity, EngineError> {
    let character = whole_statblock(state, id, actor)?;
    require_character(&character)?;
    if authz::can_write(state.campaign(), &AnyEntity::from(character.clone()), actor) {
        Ok(character)
    } else {
        Err(EngineError::Unauthorized {
            actor,
            entity: Some(id),
        })
    }
}

/// Says what one more level would change for a character that need not be in the
/// campaign.
///
/// # Errors
///
/// [`EngineError::Malformed`] and [`EngineError::Content`] as
/// [`level_up_plan`].
#[inline]
pub fn level_up_draft(
    draft: &StatblockEntity,
    choices: &LevelUp,
    reference: &dyn ReferenceSource,
    now: CampaignTime,
) -> Result<LevelUpPlan, EngineError> {
    level_up::plan(draft, choices, reference, now)
}

/// A statblock that `viewer` may read in full.
pub(crate) fn whole_statblock(
    state: &dyn WorkingSet,
    id: EntityId,
    viewer: PlayerId,
) -> Result<StatblockEntity, EngineError> {
    let Some(entity) = state.entity(id)? else {
        return Err(EngineError::NotFound {
            entity: id,
            element: None,
        });
    };
    let campaign = state.campaign();
    if !authz::can_read(campaign, &entity, viewer)
        || !authz::view_of(campaign, &entity, viewer).hidden.is_empty()
    {
        return Err(EngineError::Unauthorized {
            actor: viewer,
            entity: Some(id),
        });
    }
    match entity {
        AnyEntity::Statblock(statblock) => Ok(statblock),
        AnyEntity::Note(_) | AnyEntity::Handout(_) => Err(EngineError::Malformed {
            reason: format!("entity {id} is not a statblock"),
        }),
    }
}

/// One ascending page of feed entries the viewer may see.
///
/// `cursor` is exclusive (`id > cursor`), the cursor may name an invisible
/// entry, `limit == 0` is an empty page, and the returned views drop the
/// audience (section 5.5).
#[inline]
pub fn feed_after(
    state: &dyn WorkingSet,
    viewer: PlayerId,
    cursor: Option<FeedEntryId>,
    limit: usize,
) -> Vec<FeedEntryView> {
    state
        .feed()
        .into_iter()
        .filter(|entry| cursor.is_none_or(|cursor| entry.id > cursor))
        .filter(|entry| authz::entry_visible(state.campaign(), entry, viewer))
        .take(limit)
        .map(view_of_entry)
        .collect()
}

fn view_of_entry(entry: FeedEntry) -> FeedEntryView {
    FeedEntryView {
        id: entry.id,
        ts: entry.ts,
        clock_s: entry.clock_s,
        actor: entry.actor,
        entity: entry.entity,
        payload: entry.payload,
    }
}

/// The entries after `cursor`, or the newest ones without a cursor, and the sign
/// that the ring dropped entries after `cursor`. Ascending in both cases.
#[must_use]
#[inline]
pub fn feed_page(
    state: &dyn WorkingSet,
    viewer: PlayerId,
    cursor: Option<FeedEntryId>,
    limit: usize,
) -> FeedPage {
    let trimmed_before = cursor.and_then(|cursor| {
        state
            .feed()
            .first()
            .map(|entry| entry.id)
            .filter(|oldest| cursor < *oldest)
    });
    let entries = if cursor.is_some() {
        feed_after(state, viewer, cursor, limit)
    } else {
        let mut visible = feed_after(state, viewer, None, usize::MAX);
        visible.split_off(visible.len().saturating_sub(limit))
    };
    FeedPage {
        entries,
        trimmed_before,
    }
}

/// The messages that `viewer` wrote or that are for them.
#[must_use]
#[inline]
pub fn chat_page(
    state: &dyn WorkingSet,
    viewer: PlayerId,
    cursor: ChatCursor,
    limit: usize,
) -> ChatPage {
    let messages = state.chat().into_iter();
    let visible =
        messages.filter(|message| authz::message_visible(state.campaign(), message, viewer));
    chat::page(visible, cursor, limit)
}

/// Every message, whoever it is for. To debug how people and agents talk; the
/// server offers it only when it was started for that.
///
/// # Errors
///
/// [`EngineError::Unauthorized`] for anybody but the DM.
#[inline]
pub fn inspect_chat(
    state: &dyn WorkingSet,
    viewer: PlayerId,
    cursor: ChatCursor,
    limit: usize,
) -> Result<ChatPage, EngineError> {
    if !authz::dm(state.campaign(), viewer) {
        return Err(EngineError::Unauthorized {
            actor: viewer,
            entity: None,
        });
    }
    Ok(chat::page(state.chat().into_iter(), cursor, limit))
}

/// What `actor` sees of a command that was just committed to `state`.
#[must_use]
#[inline]
pub fn outcome(state: &dyn WorkingSet, actor: PlayerId, executed: Executed) -> CommandOutcome {
    let mut views: Vec<EntityView> = Vec::new();
    let mut campaign = None;
    let mut feed: Vec<FeedEntryView> = Vec::new();
    for event in &executed.events {
        match event {
            Event::EntityChanged { id, .. } => {
                if !views.iter().any(|view| view.id == *id)
                    && let Ok(view) = get_entity(state, *id, actor)
                {
                    views.push(view);
                }
            }
            // The author knows what they said, and reads the chat for the rest.
            Event::EntityRemoved { .. } | Event::ChatAppended { .. } => {}
            Event::CampaignChanged => {
                if campaign.is_none() {
                    campaign = campaign_view(state, actor).ok();
                }
            }
            Event::FeedAppended { ids } => {
                for id in ids {
                    if feed.iter().any(|entry| entry.id == *id) {
                        continue;
                    }
                    feed.extend(feed_entry(state, actor, *id));
                }
            }
        }
    }
    CommandOutcome {
        executed,
        views,
        campaign,
        feed,
    }
}

/// One visible feed entry by id, or `None` when absent or hidden.
#[must_use]
#[inline]
pub fn feed_entry(
    state: &dyn WorkingSet,
    viewer: PlayerId,
    id: FeedEntryId,
) -> Option<FeedEntryView> {
    state
        .feed()
        .into_iter()
        .find(|entry| entry.id == id)
        .filter(|entry| authz::entry_visible(state.campaign(), entry, viewer))
        .map(view_of_entry)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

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
            ChatMessage,
            Clock,
            Entity,
            EntityKind,
            FeedEntry,
            FeedPayload,
            FieldMask,
            GroupId,
            Initiative,
            InitiativeEntry,
            KnownStat,
            NoteBody,
            PausedGroup,
            PlayGroup,
            Split,
            StatKey,
            StatusId,
            TurnUse,
            UnixTime,
            ViewField,
        },
    };

    use super::*;
    use crate::{
        content::EmptyReference,
        ports::store::CampaignSnapshot,
        state::{EntityHeader, LoadedCampaign},
    };

    const STAMP: i64 = 1_750_000_000;

    /// A campaign with a DM and one roller.
    fn campaign() -> (Campaign, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let roller = builder.player("Roller");
        (builder.build(), dm, roller)
    }

    /// One feed entry with a fixed stamp and no links.
    fn entry(id: u64, audience: Audience, actor: Option<PlayerId>) -> FeedEntry {
        FeedEntry {
            id: FeedEntryId::new(id),
            ts: UnixTime::from_seconds(STAMP),
            clock_s: CampaignTime::from_seconds(0),
            actor,
            entity: None,
            audience,
            payload: FeedPayload::Hint {
                text: format!("entry {id}"),
            },
        }
    }

    /// A campaign with a DM, an owner, a reader and a stranger.
    fn party() -> (Campaign, PlayerId, PlayerId, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let owner = builder.player("Owner");
        let reader = builder.player("Reader");
        let stranger = builder.player("Stranger");
        (builder.build(), dm, owner, reader, stranger)
    }

    /// A pc owned by `owner` and carrying `acl`.
    fn pc(id: EntityId, owner: PlayerId, acl: Vec<AclEntry>) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(32, 32);
        let mut entity = builder
            .build_entity(EntityKind::Pc, id, "Aria", owner)
            .expect("abilities and hp are set");
        entity.acl = acl;
        AnyEntity::from(entity)
    }

    /// A note owned by `owner` and carrying `acl`.
    fn note(id: EntityId, owner: PlayerId, acl: Vec<AclEntry>) -> AnyEntity {
        let mut entity = Entity::builder(
            EntityKind::Note,
            id,
            "Session 4",
            owner,
            NoteBody {
                text: "the party opened the vault".to_owned(),
            },
        )
        .build()
        .expect("a note kind pairs with a note body");
        entity.acl = acl;
        AnyEntity::from(entity)
    }

    /// A read grant over exactly `fields`.
    fn masked_read(player: PlayerId, fields: &[ViewField]) -> AclEntry {
        let mut mask = FieldMask::default();
        for &field in fields {
            mask.insert(field);
        }
        AclEntry {
            player,
            level: AclLevel::Read,
            field_mask: Some(mask),
        }
    }

    /// A read grant over every section.
    fn full_read(player: PlayerId) -> AclEntry {
        AclEntry {
            player,
            level: AclLevel::Read,
            field_mask: None,
        }
    }

    fn loaded(campaign: &Campaign, entities: &[AnyEntity], feed: &[FeedEntry]) -> LoadedCampaign {
        LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: campaign.clone(),
            entities: entities.to_vec(),
            feed: feed.to_vec(),
            chat: Vec::new(),
        })
    }

    fn ids(views: &[FeedEntryView]) -> Vec<u64> {
        views.iter().map(|view| view.id.get()).collect()
    }

    fn entity_ids(views: &[EntityView]) -> Vec<EntityId> {
        views.iter().map(|view| view.id).collect()
    }

    #[test]
    fn an_outcome_holds_what_its_actor_may_see() {
        let (campaign, dm, owner, reader, _) = party();
        let id = EntityId::new();
        let feed = [
            entry(4, Audience::Public, None),
            entry(5, Audience::RollerOnly, Some(owner)),
        ];
        let state = loaded(&campaign, &[pc(id, owner, Vec::new())], &feed);
        let changed = Event::EntityChanged {
            id,
            rev: 1,
            kind: EntityKind::Pc,
        };
        let executed = Executed {
            warnings: Vec::new(),
            events: vec![
                changed.clone(),
                changed,
                Event::FeedAppended {
                    ids: feed.iter().map(|entry| entry.id).collect(),
                },
            ],
        };
        let seen_by = |viewer| {
            let outcome = outcome(&state, viewer, executed.clone());
            assert!(outcome.campaign.is_none());
            (entity_ids(&outcome.views), ids(&outcome.feed))
        };

        assert_eq!(seen_by(owner), (vec![id], vec![4, 5]));
        assert_eq!(seen_by(dm), (vec![id], vec![4]));
        assert_eq!(seen_by(reader), (vec![], vec![4]));

        let trimmed = |cursor| {
            let cursor = Some(FeedEntryId::new(cursor));
            feed_page(&state, owner, cursor, 10).trimmed_before
        };
        assert_eq!(trimmed(2), Some(FeedEntryId::new(4)));
        assert_eq!(trimmed(4), None);
    }

    #[test]
    fn the_campaign_view_is_member_only() {
        let (campaign, dm, roller) = campaign();
        let state = loaded(&campaign, &[], &[]);

        let view = campaign_view(&state, roller).expect("a roster member reads the campaign");
        assert_eq!(view.roster.len(), 2);
        assert_eq!(view.roster[0].id, dm);
        assert_eq!(view.roster[1].id, roller);

        let outsider = PlayerId::new();
        assert!(matches!(
            campaign_view(&state, outsider),
            Err(EngineError::Unauthorized {
                actor,
                entity: None
            }) if actor == outsider
        ));
    }

    #[test]
    fn each_player_sees_the_clock_and_the_battle_of_their_group() {
        let (mut campaign, dm, owner, reader, stranger) = party();
        let [hero, scout] = [(); 2].map(|()| EntityId::new());
        let entities = [
            pc(hero, owner, vec![full_read(reader)]),
            pc(scout, reader, Vec::new()),
        ];
        let battle = |entity, round| Initiative {
            entries: vec![InitiativeEntry {
                entity,
                name: "Fighter".to_owned(),
                owner: dm,
                value: 10,
                hidden: false,
                turn: TurnUse::default(),
            }],
            current: Some(entity),
            round,
        };
        let group = |name: &str, member| PlayGroup {
            id: GroupId::new(),
            name: name.to_owned(),
            members: BTreeSet::from([member]),
        };
        let at = CampaignTime::from_seconds;
        campaign.clock.now_s = at(100);
        campaign.initiative = battle(hero, 3);
        campaign.split = Some(Split {
            playing: group("Party", hero),
            paused: vec![PausedGroup {
                group: group("Scouts", scout),
                clock: Clock { now_s: at(40) },
                initiative: battle(scout, 1),
            }],
        });
        let state = loaded(&campaign, &entities, &[]);
        let seen = |viewer| {
            let view = campaign_view(&state, viewer).expect("a member reads the campaign");
            let groups: Vec<_> = view
                .groups
                .iter()
                .map(|group| (group.name.clone(), group.initiative.is_some()))
                .collect();
            let own = view
                .groups
                .iter()
                .find(|group| Some(group.id) == view.group);
            let playing = own.is_some_and(|group| group.playing);
            (view.clock, view.initiative.round, playing, groups)
        };
        let (party, scouts) = ("Party".to_owned(), "Scouts".to_owned());

        let all = vec![(party.clone(), false), (scouts.clone(), true)];
        assert_eq!(seen(dm), (at(100), 3, true, all));
        let known = vec![(party.clone(), false)];
        assert_eq!(seen(owner), (at(100), 3, true, known));
        let both = vec![(party, false), (scouts, false)];
        assert_eq!(seen(reader), (at(40), 1, false, both));
        assert_eq!(seen(stranger), (at(100), 3, false, Vec::new()));

        // How hurt somebody looks needs no access to the sheet.
        let view = campaign_view(&state, stranger).expect("a member");
        assert_eq!(view.initiative.entries[0].health, Some(Health::Unhurt));
        let view = campaign_view(&state, dm).expect("the DM");
        let mut battles = view.groups.iter().filter_map(|it| it.initiative.as_ref());
        let scouts = battles.next().expect("the battle that waits");
        assert_eq!(scouts.entries[0].health, Some(Health::Unhurt));
    }

    #[test]
    fn a_full_sheet_derives_for_a_reader_but_not_for_a_masked_or_non_member() {
        let (campaign, dm, owner, reader, stranger) = party();
        let id = EntityId::new();
        let entity = pc(id, owner, vec![full_read(reader)]);
        let state = loaded(&campaign, std::slice::from_ref(&entity), &[]);

        let view = derived_sheet(&state, &EmptyReference, id, owner).expect("the owner derives");
        assert_eq!(view.entity, id);
        assert_eq!(view.rev, 0);
        assert!(
            view.sheet
                .values
                .contains_key(&StatKey::Known(KnownStat::Ac))
        );

        let view = derived_sheet(&state, &EmptyReference, id, dm).expect("the DM derives");
        assert!(
            view.sheet
                .values
                .contains_key(&StatKey::Known(KnownStat::Ac))
        );
        let view = derived_sheet(&state, &EmptyReference, id, reader).expect("a full read derives");
        assert_eq!(view.rev, 0);

        assert!(matches!(
            derived_sheet(&state, &EmptyReference, id, stranger),
            Err(EngineError::Unauthorized { actor, entity }) if actor == stranger && entity == Some(id)
        ));

        let mut masked = entity.clone();
        match &mut masked {
            AnyEntity::Statblock(document) => {
                document.acl = vec![masked_read(reader, &[ViewField::Name])];
            }
            _ => panic!("the fixture is a statblock"),
        }
        let state = loaded(&campaign, &[masked], &[]);
        assert!(matches!(
            derived_sheet(&state, &EmptyReference, id, reader),
            Err(EngineError::Unauthorized { actor, entity }) if actor == reader && entity == Some(id)
        ));
    }

    #[test]
    fn the_sheet_service_orders_missing_before_unauthorized_and_rejects_notes() {
        let (campaign, dm, owner, _reader, _stranger) = party();
        let note = note(EntityId::new(), owner, Vec::new());
        let note_id = note.id();
        let state = loaded(&campaign, &[note], &[]);

        assert!(matches!(
            derived_sheet(&state, &EmptyReference, EntityId::new(), dm),
            Err(EngineError::NotFound { .. })
        ));
        assert!(matches!(
            derived_sheet(&state, &EmptyReference, note_id, dm),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn a_page_is_visible_ascending_and_cursor_exclusive() {
        let (campaign, dm, roller) = campaign();
        let feed = vec![
            entry(1, Audience::Public, None),
            entry(2, Audience::RollerOnly, Some(roller)),
            entry(3, Audience::RollerAndDm, Some(roller)),
            entry(4, Audience::RollerAndDm, None),
        ];
        let state = loaded(&campaign, &[], &feed);

        assert_eq!(ids(&feed_after(&state, dm, None, 10)), vec![1, 3, 4]);
        assert_eq!(ids(&feed_after(&state, roller, None, 10)), vec![1, 2, 3]);

        // The cursor is exclusive, and an invisible position still pages by id.
        assert_eq!(
            ids(&feed_after(&state, dm, Some(FeedEntryId::new(2)), 10)),
            vec![3, 4]
        );
        assert_eq!(
            ids(&feed_after(&state, roller, Some(FeedEntryId::new(1)), 10)),
            vec![2, 3]
        );

        // The limit truncates the page; zero is an empty page, not everything.
        assert_eq!(ids(&feed_after(&state, dm, None, 2)), vec![1, 3]);
        assert!(feed_after(&state, dm, None, 0).is_empty());

        // Without a cursor a page is the newest that the viewer may see.
        let page = |cursor: Option<u64>, limit| {
            let page = feed_page(&state, dm, cursor.map(FeedEntryId::new), limit);
            ids(&page.entries)
        };
        assert_eq!(page(None, 2), vec![3, 4]);
        assert_eq!(page(None, 10), vec![1, 3, 4]);
        assert!(page(None, 0).is_empty());
        assert_eq!(page(Some(1), 1), vec![3]);

        // A non-member sees nothing, however public the entry.
        assert!(feed_after(&state, PlayerId::new(), None, 10).is_empty());
    }

    #[test]
    fn a_view_mirrors_the_entry_without_the_audience() {
        let (campaign, dm, roller) = campaign();
        let state = loaded(&campaign, &[], &[entry(7, Audience::Public, Some(roller))]);

        let views = feed_after(&state, dm, None, 10);
        let view = views.first().expect("the public entry is visible");
        assert_eq!(view.id, FeedEntryId::new(7));
        assert_eq!(view.ts, UnixTime::from_seconds(STAMP));
        assert_eq!(view.clock_s, CampaignTime::from_seconds(0));
        assert_eq!(view.actor, Some(roller));
        assert_eq!(view.entity, None);
        assert_eq!(
            view.payload,
            FeedPayload::Hint {
                text: "entry 7".to_owned(),
            }
        );
    }

    #[test]
    fn read_services_filter_and_share_one_view() {
        let (campaign, dm, owner, reader, stranger) = party();
        let pc_id = EntityId::new();
        let note_id = EntityId::new();
        let entities = vec![
            pc(pc_id, owner, vec![masked_read(reader, &[ViewField::Hp])]),
            note(note_id, dm, vec![full_read(reader)]),
        ];
        let state = loaded(&campaign, &entities, &[]);
        let mut both = vec![pc_id, note_id];
        both.sort();

        let listed = list_entities(&state, dm);
        assert_eq!(entity_ids(&listed), both);
        assert!(listed.iter().all(|view| view.hidden.is_empty()));

        let listed = list_entities(&state, owner);
        assert_eq!(entity_ids(&listed), vec![pc_id]);
        assert!(listed[0].writable);

        let listed = list_entities(&state, reader);
        assert_eq!(entity_ids(&listed), both);
        let pc_view = listed
            .iter()
            .find(|view| view.id == pc_id)
            .expect("the mask still lists the pc");
        assert_eq!(pc_view.hidden.len(), 19, "the reader sees exactly Hp");

        assert!(list_entities(&state, stranger).is_empty());

        // The list view is the get view.
        let got = get_entity(&state, pc_id, reader).expect("the masked share reads");
        assert_eq!(got, *pc_view);
    }

    #[test]
    fn get_reports_missing_before_unauthorized() {
        let (campaign, dm, owner, reader, stranger) = party();
        let pc_id = EntityId::new();
        let entities = vec![pc(
            pc_id,
            owner,
            vec![masked_read(reader, &[ViewField::Hp])],
        )];
        let state = loaded(&campaign, &entities, &[]);

        assert!(get_entity(&state, pc_id, dm).is_ok());
        assert!(get_entity(&state, pc_id, reader).is_ok());

        assert!(matches!(
            get_entity(&state, pc_id, stranger),
            Err(EngineError::Unauthorized { actor, entity: Some(target) })
                if actor == stranger && target == pc_id
        ));
        assert!(matches!(
            get_entity(&state, pc_id, PlayerId::new()),
            Err(EngineError::Unauthorized { .. })
        ));

        let ghost = EntityId::new();
        assert!(matches!(
            get_entity(&state, ghost, stranger),
            Err(EngineError::NotFound { entity, element: None }) if entity == ghost
        ));
    }

    /// A working set whose only header names an id it cannot materialize.
    struct GhostHeaders {
        campaign: Campaign,
        header: EntityHeader,
    }

    impl WorkingSet for GhostHeaders {
        fn campaign(&self) -> &Campaign {
            &self.campaign
        }

        fn entity(&self, _id: EntityId) -> Result<Option<AnyEntity>, EngineError> {
            Ok(None)
        }

        fn headers(&self) -> Vec<EntityHeader> {
            vec![self.header.clone()]
        }

        fn feed(&self) -> Vec<FeedEntry> {
            Vec::new()
        }

        fn next_feed_id(&self) -> u64 {
            0
        }

        fn chat(&self) -> Vec<&ChatMessage> {
            Vec::new()
        }

        fn next_chat_id(&self) -> u64 {
            0
        }

        fn expiry_candidates_until(&self, _until: CampaignTime) -> Vec<(EntityId, StatusId)> {
            Vec::new()
        }
    }

    #[test]
    fn a_header_the_set_cannot_materialize_is_skipped() {
        let (campaign, dm, owner, _reader, _stranger) = party();
        let ghost = EntityId::new();
        let state = GhostHeaders {
            campaign,
            header: EntityHeader {
                id: ghost,
                kind: EntityKind::Pc,
                name: "Ghost".to_owned(),
                owner,
                parent: None,
                acl: Vec::new(),
                rev: 0,
                created_at: UnixTime::from_seconds(STAMP),
                updated_at: UnixTime::from_seconds(STAMP),
            },
        };

        assert!(list_entities(&state, dm).is_empty());
        assert!(
            list_entities(&state, owner).is_empty(),
            "even the owner learns nothing the set cannot materialize"
        );
    }
}
