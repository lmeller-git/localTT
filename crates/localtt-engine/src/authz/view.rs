//! `EntityView` and the `ViewField` section map (see `docs/engine.md` section 5).

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    AclEntry,
    AnyEntity,
    AttachedFile,
    AttackEntry,
    Audience,
    Biography,
    Campaign,
    CampaignId,
    CampaignTime,
    ChallengeRating,
    ClassLevel,
    Clock,
    Coins,
    DeathSaves,
    Defences,
    EntityId,
    EntityKind,
    Ext,
    FeatureEntry,
    FeedEntryId,
    FeedPayload,
    FileId,
    GroupId,
    HandoutContent,
    Health,
    Hp,
    Identity,
    Initiative,
    InitiativeEntry,
    InlineItem,
    InventoryEntry,
    InventoryItem,
    ItemKind,
    ItemLook,
    OverrideValue,
    PausedGroup,
    PlayGroup,
    PlayerId,
    Profile,
    Resource,
    Role,
    RulesetId,
    Size,
    Skill,
    SkillProficiency,
    Speed,
    SpellcastingBlock,
    StatKey,
    StatblockEntity,
    Status,
    TurnUse,
    UnixTime,
    ViewField,
};

use crate::{
    authz::access::{self, ALL},
    error::EngineError,
    rules::hp_maximum,
};

/// An engine-owned mirror of one entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityView {
    /// Mirrored entity id.
    pub id: EntityId,
    /// Mirrored entity kind.
    pub kind: EntityKind,
    /// Mirrored owner.
    pub owner: PlayerId,
    /// Mirrored handout/companion parent.
    pub parent: Option<EntityId>,
    /// Mirrored document revision.
    pub rev: u64,
    /// Whether this viewer may write; `can_write` for the same arguments.
    pub writable: bool,
    /// Who the document is shared with; present only for its owner and the DM.
    pub acl: Option<Vec<AclEntry>>,
    /// Every section this viewer may not see; `ALL \ visible`.
    pub hidden: BTreeSet<ViewField>,
    /// Visible name; absent when `Name` is hidden.
    pub name: Option<String>,
    /// Visible plugin bucket; absent when `Ext` is hidden.
    pub ext: Option<Ext>,
    /// The attached files; absent when `Notes` is hidden.
    pub files: Option<Vec<AttachedFile>>,
    /// The visible body family; absent when no carrier section is visible.
    pub body: Option<EntityViewBody>,
}

/// The three visible body families (core `BodyKind`), tagged like the core
/// document bodies.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "the unboxed `Statblock(StatblockView)` shape is the pinned public contract (`docs/engine.md` section 5); one view is built per request, so the size is irrelevant"
)]
pub enum EntityViewBody {
    /// A statblock family entity.
    Statblock(StatblockView),
    /// A session note.
    Note(NoteView),
    /// A handout.
    Handout(HandoutView),
}

/// One statblock as a viewer sees it: one `Option` per carrier field.
///
/// Where the core field is already an `Option` (`cr`, `creature_type`), the
/// view keeps the core type; the visibility signal lives in `hidden`, so an
/// absent value and a hidden section stay distinguishable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatblockView {
    /// Profile; gated by `ViewField::Identity`.
    pub profile: Option<Profile>,
    /// Identity box; gated by `ViewField::Identity`.
    pub identity: Option<Identity>,
    /// Class levels; gated by `ViewField::Identity`.
    pub levels: Option<Vec<ClassLevel>>,
    /// Challenge rating; gated by `ViewField::Identity`, mirrors the core
    /// `Option`.
    pub cr: Option<ChallengeRating>,
    /// Creature type; gated by `ViewField::Identity`, mirrors the core
    /// `Option`.
    pub creature_type: Option<String>,
    /// Size; gated by `ViewField::Identity`.
    pub size: Option<Size>,
    /// Senses; gated by `ViewField::Identity`.
    pub senses: Option<String>,
    /// Damage resistances and the like, and condition immunities; gated by
    /// [`ViewField::Features`].
    pub defences: Option<Defences>,
    /// Ability scores; gated by `ViewField::Abilities`.
    pub abilities: Option<Abilities>,
    /// Saves, skills, tools and languages; one gate each (section 5.3).
    pub proficiencies: Option<ProficienciesView>,
    /// Hit points; gated by `ViewField::Hp`.
    pub hp: Option<Hp>,
    /// The hit point maximum at the moment, where something raised or lowered
    /// the one in `hp`; gated by `ViewField::Hp`.
    pub hp_maximum: Option<i32>,
    /// Movement speeds; gated by `ViewField::Speed`.
    pub speed: Option<Speed>,
    /// Death saves; gated by `ViewField::DeathSaves`.
    pub death_saves: Option<DeathSaves>,
    /// Coins; gated by `ViewField::Coins`.
    pub coins: Option<Coins>,
    /// Derived-value overrides; gated by `ViewField::Overrides`.
    pub overrides: Option<BTreeMap<StatKey, OverrideValue>>,
    /// Resources; gated by `ViewField::Resources`.
    pub resources: Option<Vec<Resource>>,
    /// Spellcasting blocks; gated by `ViewField::Spells`.
    pub spellcasting: Option<Vec<SpellcastingBlock>>,
    /// Inventory; gated by `ViewField::Inventory`.
    pub inventory: Option<Vec<InventoryEntry>>,
    /// Attack lines; gated by `ViewField::Attacks`.
    pub attacks: Option<Vec<AttackEntry>>,
    /// Features; gated by `ViewField::Features`.
    pub features: Option<Vec<FeatureEntry>>,
    /// Statuses; gated by `ViewField::Statuses`.
    pub statuses: Option<Vec<Status>>,
    /// Notes; gated by `ViewField::Notes`.
    pub notes: Option<String>,
    /// Personality, appearance and story boxes; gated by `ViewField::Notes`.
    pub biography: Option<Biography>,
    /// The attached picture that shows the creature; gated by
    /// [`ViewField::Notes`], like the files.
    pub portrait: Option<FileId>,
    /// Exhaustion level; an always-visible rider (section 9, OQ-1).
    pub exhaustion: u8,
    /// Inspiration flag; an always-visible rider (section 9, OQ-1).
    pub inspiration: bool,
}

/// The maskable parts of a statblock's proficiencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProficienciesView {
    /// Save proficiencies; gated by `ViewField::Saves`.
    pub saves: Option<BTreeSet<Ability>>,
    /// Skill proficiencies; gated by `ViewField::Skills`.
    pub skills: Option<BTreeMap<Skill, SkillProficiency>>,
    /// Armor lines; gated by `ViewField::Proficiencies`.
    pub armor: Option<String>,
    /// Weapon lines; gated by `ViewField::Proficiencies`.
    pub weapons: Option<String>,
    /// Tool lines; gated by `ViewField::Proficiencies`.
    pub tools: Option<String>,
    /// Language lines; gated by `ViewField::Proficiencies`.
    pub languages: Option<String>,
}

/// A session note as a viewer sees it; present iff `Notes` is visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteView {
    /// The note text.
    pub text: String,
}

/// A handout as a viewer sees it; present iff `Notes` is visible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoutView {
    /// The handout payload.
    pub content: HandoutContent,
}

/// One feed entry as a viewer sees it: the entry minus its audience.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedEntryView {
    /// Feed position.
    pub id: FeedEntryId,
    /// Wall-clock stamp.
    pub ts: UnixTime,
    /// Campaign-clock stamp.
    pub clock_s: CampaignTime,
    /// Acting player, when the entry has one.
    pub actor: Option<PlayerId>,
    /// Related entity, when the entry has one.
    pub entity: Option<EntityId>,
    /// What happened.
    pub payload: FeedPayload,
}

/// One campaign participant as the roster exposes them.
///
/// A roster entry never carries the join-token hash or the last-seen stamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterEntryView {
    /// Player id.
    pub id: PlayerId,
    /// Display name.
    pub display_name: String,
    /// Campaign role.
    pub role: Role,
    /// Whether an AI agent plays the seat.
    pub agent: bool,
}

/// One campaign participant as the DM's roster admin surface exposes them.
///
/// This is the DM-only projection: unlike [`RosterEntryView`] it reports
/// whether an invite hash is present, never the hash itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterAdminEntry {
    /// Player id.
    pub id: PlayerId,
    /// Display name.
    pub display_name: String,
    /// Campaign role.
    pub role: Role,
    /// Whether an AI agent plays the seat.
    pub agent: bool,
    /// Whether the seat currently has an invite hash.
    pub has_invite: bool,
}

/// The roster as the DM sees it for administration; a non-DM is unauthorized.
pub(super) fn admin_roster(
    campaign: &Campaign,
    viewer: PlayerId,
) -> Result<Vec<RosterAdminEntry>, EngineError> {
    if !access::dm(campaign, viewer) {
        return Err(EngineError::Unauthorized {
            actor: viewer,
            entity: None,
        });
    }
    Ok(campaign
        .players
        .iter()
        .map(|player| RosterAdminEntry {
            id: player.id,
            display_name: player.display_name.clone(),
            role: player.role,
            agent: player.agent,
            has_invite: player.token_hash.is_some(),
        })
        .collect())
}

/// Campaign-wide settings every roster member may read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignSettingsView {
    /// Default audience for player rolls.
    pub player_roll_audience_default: Audience,
    /// Feed ring-buffer capacity.
    pub feed_capacity: u32,
    /// Hour of day (0 to 23) at which Dawn recharges happen.
    pub dawn_hour: u8,
    /// Whether effects go on by themselves, as the rules suggest.
    pub automatic_effects: bool,
}

/// One participant in the shared initiative order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitiativeEntryView {
    /// The participating entity.
    pub entity: EntityId,
    /// Name snapshot, so the order is readable even when the entity is not.
    pub name: String,
    /// Owner snapshot; a player's client uses it to gate its own row.
    pub owner: PlayerId,
    /// The rolled or entered initiative value.
    pub value: i32,
    /// Whether the other players do not see this entry.
    pub hidden: bool,
    /// How hurt it looks, also to those who cannot read its sheet; `None`
    /// without hit points.
    pub health: Option<Health>,
    /// What it used since its turn began, for its owner and the DM.
    pub turn: Option<TurnUse>,
}

/// The initiative order as the viewer may know it.
///
/// While a hidden entry has its turn, players see the order as it stood at the
/// last turn they could see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitiativeView {
    /// Participants in turn order.
    pub entries: Vec<InitiativeEntryView>,
    /// The participant whose turn it is.
    pub current: Option<EntityId>,
    /// The current round; `0` while the encounter has not started.
    pub round: u32,
}

/// The campaign as one roster member sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignView {
    /// The roster member this view was projected for.
    pub viewer: PlayerId,
    /// Campaign id.
    pub id: CampaignId,
    /// Display name.
    pub name: String,
    /// Default ruleset for new entities.
    pub default_ruleset: RulesetId,
    /// The campaign clock.
    pub clock: CampaignTime,
    /// Member-visible campaign settings.
    pub settings: CampaignSettingsView,
    /// The shared initiative order.
    pub initiative: InitiativeView,
    /// The viewer's group of a split party, which `clock` and `initiative` are
    /// of: the DM's is the one that is played.
    pub group: Option<GroupId>,
    /// The groups of a split party that the viewer knows of.
    pub groups: Vec<GroupView>,
    /// The roster in stored order; no join-token material.
    pub roster: Vec<RosterEntryView>,
}

/// One group of a split party.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupView {
    /// Group id.
    pub id: GroupId,
    /// Display name.
    pub name: String,
    /// Who belongs to it, as far as the viewer knows them.
    pub members: Vec<EntityId>,
    /// The time it is for them.
    pub clock: CampaignTime,
    /// Whether it is the group that is played.
    pub playing: bool,
    /// The battle of a paused group; only for the DM.
    pub initiative: Option<InitiativeView>,
}

/// Which creatures of a split party a viewer owns, and which they know of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Acquaintance {
    /// The creatures that decide which group is the viewer's.
    pub owned: BTreeSet<EntityId>,
    /// The creatures that the viewer can see.
    pub known: BTreeSet<EntityId>,
}

/// The viewer's campaign mirror; a non-member is unauthorized.
///
/// Membership, not entity access, gates the campaign document (see
/// `docs/engine.md` section 5). The roster is the same for every member; only
/// the entity/feed views vary by role and grants.
pub(super) fn view_of_campaign(
    campaign: &Campaign,
    viewer: PlayerId,
    knows: &Acquaintance,
) -> Result<CampaignView, EngineError> {
    if !access::member(campaign, viewer) {
        return Err(EngineError::Unauthorized {
            actor: viewer,
            entity: None,
        });
    }
    let own = own_group(campaign, viewer, knows);
    let (clock, initiative) = own.map_or((campaign.clock, &campaign.initiative), |paused| {
        (paused.clock, &paused.initiative)
    });
    let playing = campaign.split.as_ref().map(|split| split.playing.id);
    Ok(CampaignView {
        viewer,
        id: campaign.id,
        name: campaign.name.clone(),
        default_ruleset: campaign.default_ruleset.clone(),
        clock: clock.now_s,
        settings: CampaignSettingsView {
            player_roll_audience_default: campaign.settings.player_roll_audience_default,
            feed_capacity: campaign.settings.feed_capacity,
            dawn_hour: campaign.settings.dawn_hour,
            automatic_effects: campaign.settings.automatic_effects,
        },
        initiative: initiative_of(campaign, initiative, viewer),
        group: own.map(|paused| paused.group.id).or(playing),
        groups: groups_of(campaign, viewer, own, knows),
        roster: campaign
            .players
            .iter()
            .map(|player| RosterEntryView {
                id: player.id,
                display_name: player.display_name.clone(),
                role: player.role,
                agent: player.agent,
            })
            .collect(),
    })
}

/// The paused group that `viewer` waits with: one with a character of theirs,
/// when they have none in the group that is played. The DM plays every group.
fn own_group<'a>(
    campaign: &'a Campaign,
    viewer: PlayerId,
    knows: &Acquaintance,
) -> Option<&'a PausedGroup> {
    let split = campaign.split.as_ref()?;
    let theirs = |group: &PlayGroup| !group.members.is_disjoint(&knows.owned);
    if access::dm(campaign, viewer) || theirs(&split.playing) {
        return None;
    }
    split.paused.iter().find(|paused| theirs(&paused.group))
}

/// The groups of a split party. A player learns of a group only through
/// somebody in it that they can see, and nothing of another battle.
fn groups_of(
    campaign: &Campaign,
    viewer: PlayerId,
    own: Option<&PausedGroup>,
    knows: &Acquaintance,
) -> Vec<GroupView> {
    let Some(split) = &campaign.split else {
        return Vec::new();
    };
    let is_dm = access::dm(campaign, viewer);
    let view = |group: &PlayGroup, clock: Clock, battle: Option<&Initiative>| {
        let is_own = own.is_some_and(|own| own.group.id == group.id);
        let sees = |id: &&EntityId| is_dm || knows.known.contains(*id);
        let members: Vec<_> = group.members.iter().filter(sees).copied().collect();
        (is_dm || is_own || !members.is_empty()).then(|| GroupView {
            id: group.id,
            name: group.name.clone(),
            members,
            clock: clock.now_s,
            playing: group.id == split.playing.id,
            initiative: battle
                .filter(|_| is_dm)
                .map(|battle| initiative_of(campaign, battle, viewer)),
        })
    };
    let playing = view(&split.playing, campaign.clock, None);
    let paused = split
        .paused
        .iter()
        .filter_map(|it| view(&it.group, it.clock, Some(&it.initiative)));
    playing.into_iter().chain(paused).collect()
}

/// The initiative order without the entries hidden from `viewer`.
///
/// A turn marker on nobody, or a round that ticks before anyone visible acts,
/// would announce a hidden creature. So the turn stays with the last entry the
/// viewer can see, in the round that entry acted in.
fn initiative_of(campaign: &Campaign, initiative: &Initiative, viewer: PlayerId) -> InitiativeView {
    let is_dm = access::dm(campaign, viewer);
    let shown = |entry: &InitiativeEntry| is_dm || !entry.hidden || entry.owner == viewer;
    let turn = initiative.current.and_then(|current| {
        initiative
            .entries
            .iter()
            .position(|entry| entry.entity == current)
    });
    let (current, round) = match turn {
        None => (None, initiative.round),
        Some(turn) => {
            let (gone, ahead) = initiative.entries.split_at(turn + 1);
            let last = |entries: &[InitiativeEntry]| {
                entries
                    .iter()
                    .rfind(|entry| shown(entry))
                    .map(|entry| entry.entity)
            };
            let before = initiative.round.saturating_sub(1);
            if let Some(entity) = last(gone) {
                (Some(entity), initiative.round)
            } else if before > 0
                && let Some(entity) = last(ahead)
            {
                (Some(entity), before)
            } else {
                (None, 0)
            }
        }
    };
    InitiativeView {
        entries: initiative
            .entries
            .iter()
            .filter(|entry| shown(entry))
            .map(|entry| InitiativeEntryView {
                entity: entry.entity,
                name: entry.name.clone(),
                owner: entry.owner,
                value: entry.value,
                hidden: entry.hidden,
                // The sheets are not at hand here.
                health: None,
                turn: (is_dm || entry.owner == viewer).then_some(entry.turn),
            })
            .collect(),
        current,
        round,
    }
}

/// The viewer's mirror of one entity (see `docs/engine.md` section 5): mirrored
/// headers, the visible sections, the hidden complement and the write flag.
pub(super) fn view_of(campaign: &Campaign, entity: &AnyEntity, viewer: PlayerId) -> EntityView {
    let (manage, writable, visible) = match access::resolve(campaign, entity, viewer) {
        Some(access) => (access.manage, access.write, access.visible),
        None => (false, false, BTreeSet::new()),
    };
    let hidden = ALL
        .iter()
        .copied()
        .filter(|field| !visible.contains(field))
        .collect();
    EntityView {
        id: entity.id(),
        kind: entity.kind(),
        owner: entity.owner(),
        parent: entity.parent(),
        rev: entity.rev(),
        writable,
        acl: manage.then(|| entity.acl().to_vec()),
        hidden,
        name: visible
            .contains(&ViewField::Name)
            .then(|| entity.name().to_owned()),
        ext: visible
            .contains(&ViewField::Ext)
            .then(|| entity.ext().clone()),
        files: visible
            .contains(&ViewField::Notes)
            .then(|| entity.files().to_vec()),
        body: body_of(
            entity,
            &visible,
            access::dm(campaign, viewer),
            campaign.time_of(entity.id()),
        ),
    }
}

/// The carrier fields of a statblock body (5.3): every section except the
/// header-only `Name` and `Ext` and the carrier-less `Ac`.
const STATBLOCK_CARRIERS: [ViewField; 17] = [
    ViewField::Identity,
    ViewField::Abilities,
    ViewField::Saves,
    ViewField::Skills,
    ViewField::Proficiencies,
    ViewField::Hp,
    ViewField::Speed,
    ViewField::DeathSaves,
    ViewField::Coins,
    ViewField::Overrides,
    ViewField::Resources,
    ViewField::Spells,
    ViewField::Inventory,
    ViewField::Attacks,
    ViewField::Features,
    ViewField::Statuses,
    ViewField::Notes,
];

/// The body gate (5.3): a statblock body appears with its first visible
/// carrier; a note or handout body rides `Notes` alone. Only the DM's body
/// says what an unidentified item is.
fn body_of(
    entity: &AnyEntity,
    visible: &BTreeSet<ViewField>,
    dm: bool,
    now: CampaignTime,
) -> Option<EntityViewBody> {
    match entity {
        AnyEntity::Statblock(document) => STATBLOCK_CARRIERS
            .iter()
            .any(|field| visible.contains(field))
            .then(|| EntityViewBody::Statblock(statblock_view(document, visible, dm, now))),
        AnyEntity::Note(document) => visible.contains(&ViewField::Notes).then(|| {
            EntityViewBody::Note(NoteView {
                text: document.body.text.clone(),
            })
        }),
        AnyEntity::Handout(document) => visible.contains(&ViewField::Notes).then(|| {
            EntityViewBody::Handout(HandoutView {
                content: known_content(&document.body.content, dm),
            })
        }),
    }
}

/// The handout as the viewer knows it; see [`known`].
fn known_content(content: &HandoutContent, dm: bool) -> HandoutContent {
    match content {
        HandoutContent::Loot {
            qty,
            unidentified: Some(look),
            ..
        } if !dm => HandoutContent::Loot {
            item: look_item(look.clone()),
            qty: *qty,
            unidentified: None,
        },
        HandoutContent::Text { .. } | HandoutContent::Item { .. } | HandoutContent::Loot { .. } => {
            content.clone()
        }
    }
}

/// The entry as the viewer knows it. A player gets the look of an unidentified
/// item as if it were a plain item written by hand, with no sign of more.
pub(super) fn known(entry: &InventoryEntry, dm: bool) -> InventoryEntry {
    let mut entry = entry.clone();
    if dm {
        return entry;
    }
    if let Some(look) = entry.unidentified.take() {
        entry.item = look_item(look);
    }
    entry
}

/// The plain item a player takes an unidentified one for.
fn look_item(look: ItemLook) -> InventoryItem {
    InventoryItem::Inline(InlineItem {
        name: look.name,
        description: look.text,
        kind: ItemKind::Other,
        requires_attunement: false,
        weight_oz: None,
        value: None,
        properties: None,
        modifiers: Vec::new(),
        resource: None,
        ext: Ext::default(),
    })
}

/// One statblock body per the section map (5.3): each carrier appears iff
/// its `ViewField` is visible, and `cr`/`creature_type` mirror the core
/// `Option` behind the `Identity` gate.
fn statblock_view(
    entity: &StatblockEntity,
    visible: &BTreeSet<ViewField>,
    dm: bool,
    now: CampaignTime,
) -> StatblockView {
    let body = &entity.body;
    let identity = visible.contains(&ViewField::Identity);
    let saves = visible.contains(&ViewField::Saves);
    let skills = visible.contains(&ViewField::Skills);
    let proficiencies = visible.contains(&ViewField::Proficiencies);
    StatblockView {
        profile: identity.then_some(body.profile),
        identity: identity.then(|| body.identity.clone()),
        levels: identity.then(|| body.levels.clone()),
        cr: if identity { body.cr } else { None },
        creature_type: if identity {
            body.creature_type.clone()
        } else {
            None
        },
        size: identity.then_some(body.size),
        senses: identity.then(|| body.senses.clone()),
        defences: visible
            .contains(&ViewField::Features)
            .then(|| body.defences.clone()),
        abilities: visible
            .contains(&ViewField::Abilities)
            .then_some(body.abilities),
        proficiencies: (saves || skills || proficiencies).then(|| ProficienciesView {
            saves: saves.then(|| body.proficiencies.saves.clone()),
            skills: skills.then(|| body.proficiencies.skills.clone()),
            armor: proficiencies.then(|| body.proficiencies.armor.clone()),
            weapons: proficiencies.then(|| body.proficiencies.weapons.clone()),
            tools: proficiencies.then(|| body.proficiencies.tools.clone()),
            languages: proficiencies.then(|| body.proficiencies.languages.clone()),
        }),
        hp: visible.contains(&ViewField::Hp).then_some(body.hp),
        hp_maximum: visible
            .contains(&ViewField::Hp)
            .then(|| hp_maximum(entity, now))
            .filter(|maximum| *maximum != body.hp.max),
        speed: visible.contains(&ViewField::Speed).then_some(body.speed),
        death_saves: visible
            .contains(&ViewField::DeathSaves)
            .then_some(body.death_saves),
        coins: visible.contains(&ViewField::Coins).then_some(body.coins),
        overrides: visible
            .contains(&ViewField::Overrides)
            .then(|| body.overrides.clone()),
        resources: visible
            .contains(&ViewField::Resources)
            .then(|| body.resources.clone()),
        spellcasting: visible
            .contains(&ViewField::Spells)
            .then(|| body.spellcasting.clone()),
        inventory: visible.contains(&ViewField::Inventory).then(|| {
            body.inventory
                .iter()
                .map(|entry| known(entry, dm))
                .collect()
        }),
        attacks: visible
            .contains(&ViewField::Attacks)
            .then(|| body.attacks.clone()),
        features: visible
            .contains(&ViewField::Features)
            .then(|| body.features.clone()),
        statuses: visible
            .contains(&ViewField::Statuses)
            .then(|| body.statuses.clone()),
        notes: visible
            .contains(&ViewField::Notes)
            .then(|| body.notes.clone()),
        biography: visible
            .contains(&ViewField::Notes)
            .then(|| body.biography.clone()),
        portrait: body.portrait.filter(|portrait| {
            let mut files = entity.files.iter();
            visible.contains(&ViewField::Notes) && files.any(|file| file.id == *portrait)
        }),
        exhaustion: body.exhaustion,
        inspiration: body.inspiration,
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            AclEntry,
            AclLevel,
            ClassLevelId,
            Entity,
            FeatureCategory,
            FeatureEntryId,
            FieldMask,
            FileId,
            Formula,
            ItemState,
            NoteBody,
            Recharge,
            RefOrText,
            ResourceId,
            ResourceKind,
            SpellEntry,
            SpellEntryId,
            StatblockEntity,
            StatusDuration,
            StatusId,
            StatusKind,
            TokenHash,
            TurnUse,
        },
    };

    use super::*;

    /// A campaign with an owner and one unrelated member.
    fn campaign() -> (Campaign, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let owner = builder.player("Owner");
        let other = builder.player("Other");
        (builder.build(), owner, other)
    }

    /// A pc owned by `owner` and carrying `acl`.
    fn wizard(owner: PlayerId, acl: Vec<AclEntry>) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder
            .abilities(Abilities::all(10))
            .hp(32, 32)
            .notes("session notes")
            .exhaustion(2)
            .inspiration(true);
        let mut entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
            .expect("abilities and hp are set");
        entity.acl = acl;
        AnyEntity::from(entity)
    }

    /// A note owned by `owner` and carrying `acl`.
    fn note(owner: PlayerId, acl: Vec<AclEntry>) -> AnyEntity {
        let mut entity = Entity::builder(
            EntityKind::Note,
            EntityId::new(),
            "A session note",
            owner,
            NoteBody {
                text: "the secret".to_owned(),
            },
        )
        .build()
        .expect("a note kind pairs with a note body");
        entity.acl = acl;
        AnyEntity::from(entity)
    }

    /// A read grant over exactly `fields`.
    fn read(player: PlayerId, fields: &[ViewField]) -> AclEntry {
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

    fn all_fields() -> BTreeSet<ViewField> {
        ALL.into_iter().collect()
    }

    #[test]
    fn carrierless_sections_open_no_body() {
        let (campaign, owner, other) = campaign();
        let entity = wizard(
            owner,
            vec![read(
                other,
                &[ViewField::Name, ViewField::Ac, ViewField::Ext],
            )],
        );

        let view = view_of(&campaign, &entity, other);
        assert_eq!(view.name.as_deref(), Some("Aria"));
        assert!(view.ext.is_some());
        assert!(view.body.is_none(), "Name, Ac and Ext carry no body");
        let mut hidden = all_fields();
        for field in [ViewField::Name, ViewField::Ac, ViewField::Ext] {
            hidden.remove(&field);
        }
        assert_eq!(view.hidden, hidden);
    }

    #[test]
    fn statblock_sections_gate_one_by_one() {
        let (campaign, owner, other) = campaign();
        let entity = wizard(owner, vec![read(other, &[ViewField::Hp, ViewField::Notes])]);

        let view = view_of(&campaign, &entity, other);
        let EntityViewBody::Statblock(body) = view.body.expect("Hp opens the body") else {
            panic!("the pc is a statblock");
        };
        assert_eq!(body.hp.map(|hp| (hp.max, hp.current)), Some((32, 32)));
        assert_eq!(body.notes.as_deref(), Some("session notes"));
        assert!(body.identity.is_none());
        assert!(body.abilities.is_none());
        assert!(body.proficiencies.is_none());
        assert_eq!(body.exhaustion, 2, "the riders are not masked");
        assert!(body.inspiration, "the riders are not masked");
    }

    #[test]
    fn the_maximum_of_the_moment_comes_with_the_hit_points() {
        let (campaign, owner, other) = campaign();
        let fields = [ViewField::Hp, ViewField::Notes];
        let maximum = |field, exhaustion| {
            let mut entity = wizard(owner, vec![read(other, &[field])]);
            if let AnyEntity::Statblock(statblock) = &mut entity {
                statblock.body.exhaustion = exhaustion;
            }
            match view_of(&campaign, &entity, other).body {
                Some(EntityViewBody::Statblock(body)) => body.hp_maximum,
                _ => panic!("{field:?} opens the body"),
            }
        };

        assert_eq!(fields.map(|field| maximum(field, 4)), [Some(16), None]);
        assert_eq!(maximum(ViewField::Hp, 3), None, "it is the written one");
    }

    #[test]
    fn a_note_body_rides_notes_alone() {
        let (campaign, owner, other) = campaign();

        let hidden_by_mask = note(owner, vec![read(other, &[ViewField::Hp])]);
        let view = view_of(&campaign, &hidden_by_mask, other);
        assert!(
            view.body.is_none(),
            "a mask without Notes hides the note body"
        );

        let visible = note(owner, vec![read(other, &[ViewField::Notes])]);
        let view = view_of(&campaign, &visible, other);
        assert_eq!(view.hidden, {
            let mut hidden = all_fields();
            hidden.remove(&ViewField::Notes);
            hidden
        });
        assert_eq!(
            view.body,
            Some(EntityViewBody::Note(NoteView {
                text: "the secret".to_owned(),
            }))
        );
    }

    #[test]
    fn files_are_seen_with_the_notes() {
        let (campaign, owner, other) = campaign();
        let file = AttachedFile {
            id: FileId::new(),
            name: "map.png".to_owned(),
            size: 3,
        };
        for (mask, expected) in [
            (ViewField::Hp, None),
            (ViewField::Notes, Some(vec![file.clone()])),
        ] {
            let mut entity = note(owner, vec![read(other, &[mask])]);
            entity.files_mut().push(file.clone());
            assert_eq!(view_of(&campaign, &entity, other).files, expected);
        }
    }

    #[test]
    fn a_portrait_is_seen_with_the_files_while_it_is_one_of_them() {
        let (campaign, owner, other) = campaign();
        let portrait = |mask, attached: bool| {
            let mut creature = marked_creature(owner);
            creature.acl = vec![read(other, &[mask])];
            let file = AttachedFile {
                id: FileId::new(),
                name: "face.png".to_owned(),
                size: 3,
            };
            creature.body.portrait = Some(file.id);
            creature.files = attached.then_some(file).into_iter().collect();
            match view_of(&campaign, &creature.into(), other).body {
                Some(EntityViewBody::Statblock(stats)) => stats.portrait,
                other => panic!("expected a statblock, got {other:?}"),
            }
        };

        assert!(portrait(ViewField::Notes, true).is_some());
        assert_eq!(portrait(ViewField::Hp, true), None);
        assert_eq!(portrait(ViewField::Notes, false), None);
    }

    /// A monster with every view section populated, for the mask sweep.
    fn marked_creature(owner: PlayerId) -> StatblockEntity {
        let mut builder = StatblockBuilder::creature(
            ChallengeRating::parse("1/4").expect("a literal challenge rating"),
        );
        builder
            .abilities(Abilities::all(10))
            .hp(40, 33)
            .size(Size::Small)
            .creature_type("TYPE")
            .senses("SENSES")
            .defences(Defences {
                resistances: "RESISTANCES".to_owned(),
                ..Defences::default()
            })
            .identity(Identity {
                race: Some(RefOrText::Text("RACE".to_owned())),
                background: Some(RefOrText::Text("BG".to_owned())),
                alignment: "ALIGNMENT".to_owned(),
                experience: None,
            })
            .class_level_with_id(
                ClassLevelId::new(),
                RefOrText::Text("LEVEL".to_owned()),
                1,
                None,
            )
            .save_proficiency(Ability::Strength)
            .skill(Skill::Arcana, SkillProficiency::Proficient)
            .tools("TOOLS")
            .languages("LANGS")
            .speed(Speed {
                walk_ft: 40,
                ..Speed::default()
            })
            .death_saves(1, 2)
            .exhaustion(2)
            .inspiration(true)
            .coins(Coins {
                cp: 1,
                sp: 2,
                ep: 3,
                gp: 4,
                pp: 5,
            })
            .override_stat(
                StatKey::parse("ac").expect("a literal stat key"),
                OverrideValue::Int(99),
            )
            .notes("NOTES");
        builder.resource(Resource {
            id: ResourceId::new(),
            name: "RESOURCE".to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::Const(3),
            current: 2,
            recharge: Recharge::Long,
        });
        builder.spellcasting_block(
            RefOrText::Text("SPELL-SOURCE".to_owned()),
            Ability::Charisma,
            vec![SpellEntry {
                id: SpellEntryId::new(),
                name: "SPELL".to_owned(),
                reference: None,
                level: Some(0),
                prepared: true,
            }],
        );
        builder.item_inline("ITEM", ItemKind::Weapon, ItemState::Carried, false, false);
        builder.attack("ATTACK", Some(5), "1d6 + 3", None);
        builder.feature(FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Trait,
            name: "FEATURE".to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        });
        builder.status(Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: "STATUS".to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        });

        let body = builder.build().expect("abilities and hp are set");
        Entity::builder(EntityKind::Monster, EntityId::new(), "NAME", owner, body)
            .build()
            .expect("a monster kind pairs with a statblock body")
    }

    /// The sections a view actually carries, read off the mirrored view.
    fn present(view: &EntityView) -> BTreeSet<ViewField> {
        let mut present = BTreeSet::new();
        if view.name.is_some() {
            present.insert(ViewField::Name);
        }
        if view.ext.is_some() {
            present.insert(ViewField::Ext);
        }
        let Some(EntityViewBody::Statblock(body)) = &view.body else {
            return present;
        };
        let prof = body.proficiencies.as_ref();
        let carriers = [
            (ViewField::Identity, body.profile.is_some()),
            (ViewField::Abilities, body.abilities.is_some()),
            (
                ViewField::Saves,
                prof.and_then(|p| p.saves.as_ref()).is_some(),
            ),
            (
                ViewField::Skills,
                prof.and_then(|p| p.skills.as_ref()).is_some(),
            ),
            (
                ViewField::Proficiencies,
                prof.is_some_and(|p| p.tools.is_some() && p.languages.is_some()),
            ),
            (ViewField::Hp, body.hp.is_some()),
            (ViewField::Speed, body.speed.is_some()),
            (ViewField::DeathSaves, body.death_saves.is_some()),
            (ViewField::Coins, body.coins.is_some()),
            (ViewField::Overrides, body.overrides.is_some()),
            (ViewField::Resources, body.resources.is_some()),
            (ViewField::Spells, body.spellcasting.is_some()),
            (ViewField::Inventory, body.inventory.is_some()),
            (ViewField::Attacks, body.attacks.is_some()),
            (ViewField::Features, body.features.is_some()),
            (ViewField::Statuses, body.statuses.is_some()),
            (ViewField::Notes, body.notes.is_some()),
        ];
        for (field, is_present) in carriers {
            if is_present {
                present.insert(field);
            }
        }
        present
    }

    #[test]
    fn campaign_view_is_member_only_and_never_carries_join_secrets() {
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let player = builder.player("Aria");
        let mut campaign = builder.build();
        campaign.players[0].token_hash = Some(TokenHash::parse("deadbeef").expect("lowercase hex"));
        campaign.players[0].last_seen = Some(UnixTime::from_seconds(1));

        let view = view_of_campaign(&campaign, player, &Acquaintance::default())
            .expect("a member reads the campaign");
        assert_eq!(view.viewer, player);
        assert_eq!(view.id, campaign.id);
        assert_eq!(view.name, "Curse of the Vault");
        assert_eq!(view.default_ruleset, campaign.default_ruleset);
        assert_eq!(view.clock, campaign.clock.now_s);
        assert_eq!(
            view.roster,
            vec![
                RosterEntryView {
                    id: dm,
                    display_name: "Dungeon Master".to_owned(),
                    role: Role::Dm,
                    agent: false,
                },
                RosterEntryView {
                    id: player,
                    display_name: "Aria".to_owned(),
                    role: Role::Player,
                    agent: false,
                },
            ]
        );
        assert_eq!(
            view.settings,
            CampaignSettingsView {
                player_roll_audience_default: campaign.settings.player_roll_audience_default,
                feed_capacity: campaign.settings.feed_capacity,
                dawn_hour: campaign.settings.dawn_hour,
                automatic_effects: false,
            }
        );

        let dm_view =
            view_of_campaign(&campaign, dm, &Acquaintance::default()).expect("the DM is a member");
        assert_eq!(dm_view.viewer, dm);
        assert_eq!(dm_view.roster, view.roster);

        let outsider = PlayerId::new();
        assert!(matches!(
            view_of_campaign(&campaign, outsider, &Acquaintance::default()),
            Err(EngineError::Unauthorized {
                actor,
                entity: None
            }) if actor == outsider
        ));
    }

    #[test]
    fn a_hidden_entry_leaves_no_trace_in_a_players_order() {
        // Arrange: an ambusher first, a visible pair, a sniper last.
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let player = builder.player("Aria");
        let other = builder.player("Borin");
        let mut campaign = builder.build();
        let entry = |name: &str, owner, value, hidden| InitiativeEntry {
            entity: EntityId::new(),
            name: name.to_owned(),
            owner,
            value,
            hidden,
            turn: TurnUse::default(),
        };
        campaign.initiative.entries = vec![
            entry("Ambusher", dm, 20, true),
            entry("Aria", player, 15, false),
            entry("Goblin", dm, 10, false),
            entry("Sniper", dm, 5, true),
        ];
        let ids = campaign
            .initiative
            .entries
            .iter()
            .map(|entry| entry.entity)
            .collect::<Vec<_>>();
        let seen = |campaign: &Campaign, viewer| {
            view_of_campaign(campaign, viewer, &Acquaintance::default())
                .expect("a member reads the campaign")
                .initiative
        };

        // Act and assert: the marker and the round follow the visible turns.
        for (turn, round, expected) in [
            (0, 1, (None, 0)),
            (1, 1, (Some(ids[1]), 1)),
            (2, 1, (Some(ids[2]), 1)),
            (3, 1, (Some(ids[2]), 1)),
            (0, 2, (Some(ids[2]), 1)),
            (1, 2, (Some(ids[1]), 2)),
        ] {
            campaign.initiative.current = Some(ids[turn]);
            campaign.initiative.round = round;
            let view = seen(&campaign, player);
            assert_eq!(
                (view.current, view.round),
                expected,
                "turn {turn} of {round}"
            );
            let names = view
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>();
            assert_eq!(names, ["Aria", "Goblin"]);

            let full = seen(&campaign, dm);
            assert_eq!((full.current, full.round), (Some(ids[turn]), round));
            assert_eq!(full.entries.len(), 4);
            assert!(full.entries[0].hidden);
        }

        // A hidden row stays visible to the player who owns it.
        campaign.initiative.entries[0].owner = other;
        assert_eq!(seen(&campaign, other).entries.len(), 3);
        assert_eq!(seen(&campaign, player).entries.len(), 2);

        // With nobody left to see, the battle looks as if it never started.
        for entry in &mut campaign.initiative.entries {
            entry.hidden = true;
        }
        campaign.initiative.entries[1].owner = dm;
        assert_eq!(seen(&campaign, player), InitiativeView::default());
    }

    #[test]
    fn admin_roster_is_dm_only_and_reports_invites() {
        // Arrange
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let invited = builder.player("Aria");
        let uninvited = builder.player("Borin");
        let mut campaign = builder.build();
        campaign
            .players
            .iter_mut()
            .find(|player| player.id == invited)
            .expect("the invited seat exists")
            .token_hash = Some(TokenHash::parse("deadbeef").expect("lowercase hex"));
        campaign.players[1].agent = true;

        // Act
        let entries = admin_roster(&campaign, dm).expect("the DM reads the admin roster");

        // Assert
        assert_eq!(
            entries,
            vec![
                RosterAdminEntry {
                    id: dm,
                    display_name: "Dungeon Master".to_owned(),
                    role: Role::Dm,
                    agent: false,
                    has_invite: false,
                },
                RosterAdminEntry {
                    id: invited,
                    display_name: "Aria".to_owned(),
                    role: Role::Player,
                    agent: true,
                    has_invite: true,
                },
                RosterAdminEntry {
                    id: uninvited,
                    display_name: "Borin".to_owned(),
                    role: Role::Player,
                    agent: false,
                    has_invite: false,
                },
            ]
        );

        let seen = view_of_campaign(&campaign, uninvited, &Acquaintance::default());
        let agents = seen
            .expect("a member")
            .roster
            .into_iter()
            .map(|seat| seat.agent);
        assert_eq!(
            agents.collect::<Vec<_>>(),
            [false, true, false],
            "for everybody"
        );

        for outsider in [invited, uninvited, PlayerId::new()] {
            assert!(matches!(
                admin_roster(&campaign, outsider),
                Err(EngineError::Unauthorized {
                    actor,
                    entity: None
                }) if actor == outsider
            ));
        }
    }

    #[test]
    fn every_single_field_mask_mirrors_exactly_that_section() {
        let (campaign, owner, other) = campaign();
        let source = marked_creature(owner);

        for field in ALL {
            let mut entity = source.clone();
            let mut mask = FieldMask::default();
            mask.insert(field);
            entity.acl = vec![AclEntry {
                player: other,
                level: AclLevel::Read,
                field_mask: Some(mask),
            }];
            let view = view_of(&campaign, &AnyEntity::from(entity), other);

            let mut hidden = all_fields();
            hidden.remove(&field);
            assert_eq!(view.hidden, hidden, "{field:?}");

            let mut expected = BTreeSet::new();
            if field != ViewField::Ac {
                expected.insert(field);
            }
            assert_eq!(present(&view), expected, "{field:?}");

            let has_body = !matches!(field, ViewField::Name | ViewField::Ac | ViewField::Ext);
            assert_eq!(view.body.is_some(), has_body, "{field:?}");
            if let Some(EntityViewBody::Statblock(body)) = &view.body {
                assert_eq!(body.exhaustion, 2, "the riders ride any body: {field:?}");
                assert!(body.inspiration, "the riders ride any body: {field:?}");
                let shown = body
                    .defences
                    .as_ref()
                    .map(|defences| &*defences.resistances);
                let known = (field == ViewField::Features).then_some("RESISTANCES");
                assert_eq!(shown, known, "{field:?}");
            }
        }
    }
}
