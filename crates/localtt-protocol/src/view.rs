//! Per-viewer view DTOs (`docs/architecture.md` section 6).
//!
//! These are the wire shapes of the engine's `authz` views: one `Option` per
//! maskable section, absent keys (never `null`) for hidden sections, and no
//! join-token material. The engine's view types stay serde-free; every shape
//! here is built from one by a `From` impl. Core value types (`Hp`, `Resource`,
//! `InventoryEntry`, ...) appear unchanged inside these DTOs, so their serde
//! shape is part of the transport contract as well (`crates/localtt-core/DESIGN.md`
//! section 4).

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    AclEntry,
    AttachedFile,
    AttackEntry,
    Audience,
    Biography,
    CampaignId,
    CampaignTime,
    ChallengeRating,
    ClassLevel,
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
    InventoryEntry,
    OverrideValue,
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
    Status,
    TurnUse,
    UnixTime,
    ViewField,
};
use serde::{Deserialize, Serialize};

/// One entity as a viewer sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityViewDto {
    /// Entity id.
    pub id: EntityId,
    /// Entity kind.
    pub kind: EntityKind,
    /// Owner.
    pub owner: PlayerId,
    /// Handout/companion parent.
    pub parent: Option<EntityId>,
    /// Document revision.
    pub rev: u64,
    /// Whether this viewer may write.
    pub writable: bool,
    /// Who the document is shared with; present only for its owner and the DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acl: Option<Vec<AclEntry>>,
    /// Every section this viewer may not see.
    pub hidden: BTreeSet<ViewField>,
    /// Visible name; absent when `Name` is hidden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Visible plugin bucket; absent when `Ext` is hidden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// The attached files; absent when `Notes` is hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<AttachedFile>>,
    /// The visible body family; absent when no carrier section is visible.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<EntityViewBodyDto>,
}

/// The three visible body families, tagged like the core document bodies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "the unboxed `Statblock(StatblockViewDto)` shape is the pinned wire contract; one view is built per request, so the size is irrelevant"
)]
pub enum EntityViewBodyDto {
    /// A statblock family entity.
    Statblock(StatblockViewDto),
    /// A session note.
    Note(NoteViewDto),
    /// A handout.
    Handout(HandoutViewDto),
}

/// One statblock as a viewer sees it: one `Option` per carrier field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatblockViewDto {
    /// Profile; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    /// Identity box; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    /// Class levels; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Vec<ClassLevel>>,
    /// Challenge rating; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cr: Option<ChallengeRating>,
    /// Creature type; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<String>,
    /// Size; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// Senses; gated by `ViewField::Identity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub senses: Option<String>,
    /// Damage resistances and the like, and condition immunities; gated by
    /// `ViewField::Features`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defences: Option<Defences>,
    /// Ability scores; gated by `ViewField::Abilities`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abilities: Option<Abilities>,
    /// Saves, skills, tools and languages; one gate each.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proficiencies: Option<ProficienciesViewDto>,
    /// Hit points; gated by `ViewField::Hp`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp: Option<Hp>,
    /// The hit point maximum at the moment, where something raised or lowered
    /// the one in `hp`; gated by `ViewField::Hp`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_maximum: Option<i32>,
    /// Movement speeds; gated by `ViewField::Speed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    /// Death saves; gated by `ViewField::DeathSaves`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death_saves: Option<DeathSaves>,
    /// Coins; gated by `ViewField::Coins`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coins: Option<Coins>,
    /// Derived-value overrides; gated by `ViewField::Overrides`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overrides: Option<BTreeMap<StatKey, OverrideValue>>,
    /// Resources; gated by `ViewField::Resources`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<Vec<Resource>>,
    /// Spellcasting blocks; gated by `ViewField::Spells`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spellcasting: Option<Vec<SpellcastingBlock>>,
    /// Inventory; gated by `ViewField::Inventory`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inventory: Option<Vec<InventoryEntry>>,
    /// Attack lines; gated by `ViewField::Attacks`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attacks: Option<Vec<AttackEntry>>,
    /// Features; gated by `ViewField::Features`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<FeatureEntry>>,
    /// Statuses; gated by `ViewField::Statuses`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statuses: Option<Vec<Status>>,
    /// Notes; gated by `ViewField::Notes`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Personality, appearance and story boxes; gated by `ViewField::Notes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biography: Option<Biography>,
    /// The attached picture that shows the creature; gated by
    /// `ViewField::Notes`, like the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<FileId>,
    /// Exhaustion level; an always-visible rider.
    pub exhaustion: u8,
    /// Inspiration flag; an always-visible rider.
    pub inspiration: bool,
}

/// The maskable parts of a statblock's proficiencies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProficienciesViewDto {
    /// Save proficiencies; gated by `ViewField::Saves`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saves: Option<BTreeSet<Ability>>,
    /// Skill proficiencies; gated by `ViewField::Skills`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<BTreeMap<Skill, SkillProficiency>>,
    /// Armor lines; gated by `ViewField::Proficiencies`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor: Option<String>,
    /// Weapon lines; gated by `ViewField::Proficiencies`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapons: Option<String>,
    /// Tool lines; gated by `ViewField::Proficiencies`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<String>,
    /// Language lines; gated by `ViewField::Proficiencies`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<String>,
}

/// A session note as a viewer sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteViewDto {
    /// The note text.
    pub text: String,
}

/// A handout as a viewer sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoutViewDto {
    /// The handout payload.
    pub content: HandoutContent,
}

/// One feed entry as a viewer sees it: the entry minus its audience.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntryViewDto {
    /// Feed position.
    pub id: FeedEntryId,
    /// Wall-clock stamp.
    pub ts: UnixTime,
    /// Campaign-clock stamp.
    pub clock_s: CampaignTime,
    /// Acting player, when the entry has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<PlayerId>,
    /// Related entity, when the entry has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityId>,
    /// What happened.
    pub payload: FeedPayload,
}

/// One campaign participant as the roster exposes them.
///
/// Never carries the join-token hash or the last-seen stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntryViewDto {
    /// Player id.
    pub id: PlayerId,
    /// Display name.
    pub display_name: String,
    /// Campaign role.
    pub role: Role,
    /// Whether an AI agent plays the seat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
}

/// One campaign participant as the DM's roster admin surface exposes them.
///
/// Reports whether an invite hash is present, never the hash itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterAdminEntryDto {
    /// Player id.
    pub id: PlayerId,
    /// Display name.
    pub display_name: String,
    /// Campaign role.
    pub role: Role,
    /// Whether an AI agent plays the seat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
    /// Whether the seat currently has an invite hash.
    pub has_invite: bool,
}

/// Campaign-wide settings every roster member may read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignSettingsViewDto {
    /// Default audience for player rolls.
    pub player_roll_audience_default: Audience,
    /// Feed ring-buffer capacity.
    pub feed_capacity: u32,
    /// Hour of day (0 to 23) at which Dawn recharges happen.
    pub dawn_hour: u8,
    /// Whether attacks, saves and what comes of them count as the rules suggest,
    /// without the word of the DM.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_effects: bool,
}

/// One participant in the shared initiative order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitiativeEntryViewDto {
    /// The participating entity.
    pub entity: EntityId,
    /// Name snapshot.
    pub name: String,
    /// Owner snapshot.
    pub owner: PlayerId,
    /// The rolled or entered initiative value.
    pub value: i32,
    /// Whether the other players do not see this entry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// How hurt it looks; absent without hit points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<Health>,
    /// What it used since its turn began; only for its owner and the DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnUse>,
}

/// The shared initiative order, current turn and round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitiativeViewDto {
    /// Participants in turn order.
    pub entries: Vec<InitiativeEntryViewDto>,
    /// The participant whose turn it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<EntityId>,
    /// The current round; `0` while the encounter has not started.
    pub round: u32,
}

/// One group of a split party.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupViewDto {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiative: Option<InitiativeViewDto>,
}

impl GroupViewDto {
    /// Whether `entity` belongs to the group or fights in its battle.
    #[must_use]
    #[inline]
    pub fn holds(&self, entity: EntityId) -> bool {
        let battle = self.initiative.iter();
        self.members.contains(&entity)
            || battle
                .flat_map(|battle| &battle.entries)
                .any(|entry| entry.entity == entity)
    }
}

/// The campaign as one roster member sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignViewDto {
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
    pub settings: CampaignSettingsViewDto,
    /// The shared initiative order.
    pub initiative: InitiativeViewDto,
    /// The viewer's group of a split party, which `clock` and `initiative` are
    /// of: the DM's is the one that is played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    /// The groups of a split party that the viewer knows of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GroupViewDto>,
    /// The roster in stored order; no join-token material.
    pub roster: Vec<RosterEntryViewDto>,
}
