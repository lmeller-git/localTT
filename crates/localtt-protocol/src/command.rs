//! The client-to-server command DTOs (`docs/architecture.md` section 6).
//!
//! The engine's [`Command`] stays Rust-only. This module owns the tagged wire
//! form, the unknown fallback for a newer engine, and the conversion into the
//! engine command. Every known variant is accepted; an unknown tag is a
//! client error, never a silently ignored command.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    AclEntry,
    AnyEntity,
    AttackEntry,
    Audience,
    Biography,
    CampaignTime,
    ChallengeRating,
    ClassLevel,
    Coins,
    DeathSaves,
    Defences,
    DiceExpr,
    Effect,
    EffectId,
    EffectStep,
    EntityId,
    FeatureEntry,
    FileId,
    Formula,
    GroupId,
    Identity,
    InventoryEntryId,
    InventoryItem,
    ItemLook,
    ItemState,
    Modifier,
    OverrideValue,
    PlayerId,
    Recharge,
    Recipients,
    RefId,
    RefOrText,
    ResourceId,
    ResourceKind,
    RestKind,
    Size,
    Skill,
    SkillProficiency,
    Speed,
    SpellEntryId,
    SpellcastingBlockId,
    StatKey,
    StatblockEntity,
    StatusDuration,
    StatusId,
    StatusKind,
    StatusSource,
    Tally,
    TurnPart,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{CastSlotDto, EffectAnswerDto, HpResultDto, LevelUpDto, VerdictDto, VoiceDto};

/// One line of a `transfer_items` command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMoveDto {
    /// The source entry.
    pub entry: InventoryEntryId,
    /// How many units to move.
    pub qty: i32,
}

/// Where an `add_spell` command puts the new entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpellPlacementDto {
    /// Append to an existing spellcasting block.
    Existing {
        /// The block to append to.
        block: SpellcastingBlockId,
    },
    /// Create a block and append the spell to it.
    New {
        /// Class or other source, referenced or inline.
        source: RefOrText,
        /// Spellcasting ability.
        ability: Ability,
    },
}

/// The client-supplied part of a new spell entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSpellDto {
    /// Name snapshot; the engine trims it and rejects an empty one.
    pub name: String,
    /// Content reference, when the spell comes from a source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<RefId>,
    /// Level snapshot: 0 for a cantrip, 1 to 9, or absent for unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Whether the spell starts prepared.
    pub prepared: bool,
}

/// The fields an `edit_statblock` command replaces; an absent one is unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatblockEditDto {
    /// Ability scores, 1 to 30 each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abilities: Option<Abilities>,
    /// Hit point maximum, at least 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_max: Option<i32>,
    /// Current hit points written over the old number, at most the maximum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_current: Option<i32>,
    /// Temporary hit points written over the old number; not negative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_temp: Option<i32>,
    /// Movement speeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    /// Class levels, 1 to 20 each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levels: Option<Vec<ClassLevel>>,
    /// Save proficiencies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saves: Option<BTreeSet<Ability>>,
    /// Skill proficiencies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<BTreeMap<Skill, SkillProficiency>>,
    /// Senses, free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub senses: Option<String>,
    /// Damage resistances and the like, and condition immunities, replaced as
    /// one box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defences: Option<Defences>,
    /// Exhaustion level, at most 6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhaustion: Option<u8>,
    /// Inspiration flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspiration: Option<bool>,
    /// Race, background, alignment and experience, replaced as one box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    /// Size category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// Creature type; empty clears it. Creatures only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<String>,
    /// Challenge rating. Creatures only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cr: Option<ChallengeRating>,
    /// Armor proficiencies, free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor: Option<String>,
    /// Weapon proficiencies, free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapons: Option<String>,
    /// Tool proficiencies, free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<String>,
    /// Languages, free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<String>,
    /// The whole purse; no amount may be negative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coins: Option<Coins>,
    /// Personality, appearance and story boxes, replaced as one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biography: Option<Biography>,
    /// Manual attack lines with unique ids and non-empty names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attacks: Option<Vec<AttackEntry>>,
    /// Features with unique ids and non-empty names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<FeatureEntry>>,
}

/// A tagged command sent to `POST /api/v1/commands`.
///
/// The tag is `type`; variant spelling is `snake_case`. Optional fields are
/// omitted when absent, so a command written by hand can leave them out.
/// [`Self::Unknown`] is the forward-compatible input fallback; it is rejected
/// by `Command::try_from` (with the `engine` feature) with [`UnsupportedCommand`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommandDto {
    /// Moves the clock by `by_seconds`; a DM command.
    AdvanceClock {
        /// The signed move in campaign seconds.
        by_seconds: i64,
    },
    /// Sets the clock to an absolute instant; a DM command.
    SetClock {
        /// The new campaign instant; pre-origin times are legal.
        to: CampaignTime,
    },
    /// Adds a participant to the initiative order or replaces its value.
    SetInitiative {
        /// The participating entity.
        entity: EntityId,
        /// The rolled or entered initiative value.
        value: i32,
        /// Whether the entry is hidden from the players; a DM choice. Absent
        /// keeps the entry as it is, and a new entry is shown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
    },
    /// Removes one participant; a DM command.
    RemoveInitiative {
        /// The participant to remove.
        entity: EntityId,
    },
    /// Empties the initiative order; a DM command.
    ClearInitiative,
    /// Advances to the next participant and one round of clock; a DM command.
    AdvanceInitiative,
    /// Ends the turn of one participant; for its owner and the DM. Nothing
    /// happens when that turn is over already.
    EndTurn {
        /// The participant whose turn is over.
        entity: EntityId,
    },
    /// Writes down how many of a part of the turn are used, and how many there
    /// are until the next turn; for the owner and the DM.
    SetTurnUse {
        /// The participant.
        entity: EntityId,
        /// What is used.
        part: TurnPart,
        /// How many of how many, at most 20.
        tally: Tally,
    },
    /// Makes one participant the current turn without moving the clock; a DM
    /// command.
    SetInitiativeTurn {
        /// The participant whose turn it becomes.
        entity: EntityId,
    },
    /// Creates one entity from a client-supplied document.
    CreateEntity {
        /// The draft document.
        entity: Box<AnyEntity>,
    },
    /// Adds a player character that comes from a file, as it is.
    ImportCharacter {
        /// The character.
        character: Box<StatblockEntity>,
    },
    /// Renames a document of any kind, and its row in the initiative order.
    RenameEntity {
        /// The document to rename.
        entity: EntityId,
        /// The new name; the engine trims it and rejects an empty one.
        name: String,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces a note's text, a text handout's text or a statblock's notes.
    EditText {
        /// The document to edit.
        entity: EntityId,
        /// The new text.
        text: String,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces the set fields of a statblock.
    EditStatblock {
        /// The target statblock.
        entity: EntityId,
        /// The new values; an absent field is left unchanged.
        edit: Box<StatblockEditDto>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Adds one level to a character, with the choices that come with it.
    LevelUp {
        /// The target character.
        entity: EntityId,
        /// What the player decided.
        choices: Box<LevelUpDto>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Overrides one derived value, or clears the override.
    SetOverride {
        /// The target statblock.
        entity: EntityId,
        /// The stat to override; the engine rejects a group such as `"save"`.
        stat: StatKey,
        /// The override, or absent to go back to the computed value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<OverrideValue>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces who a document is shared with; its owner or the DM may do so.
    SetAcl {
        /// The document to share.
        entity: EntityId,
        /// The complete new grant list; empty shares with nobody.
        acl: Vec<AclEntry>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Takes a file off a document. A file is added by uploading it, see
    /// [`ENTITY_FILES_ROUTE`](crate::endpoint::ENTITY_FILES_ROUTE).
    RemoveFile {
        /// The document that has the file.
        entity: EntityId,
        /// The file to remove.
        file: FileId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Makes one of the attached files the portrait of a creature.
    SetPortrait {
        /// The creature.
        entity: EntityId,
        /// The attached file; `None` takes the portrait away.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<FileId>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Deletes a document for good; its owner or the DM may do so.
    DeleteEntity {
        /// The document to delete.
        entity: EntityId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Adds one inventory entry to a statblock.
    AddInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The item definition or reference.
        item: Box<InventoryItem>,
        /// Quantity; the engine rejects a negative value.
        qty: i32,
        /// Whether the entry starts carried, equipped or stowed.
        state: ItemState,
        /// Whether the entry starts attuned.
        attuned: bool,
        /// Free-text notes.
        notes: String,
        /// What players see instead of the item, when it is not identified; only
        /// the DM may set it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unidentified: Option<ItemLook>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Shows players what an unidentified entry is; a DM command.
    IdentifyItem {
        /// The target statblock.
        entity: EntityId,
        /// The unidentified entry.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Edits one inventory entry; an absent field leaves it unchanged.
    EditInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to edit.
        entry: InventoryEntryId,
        /// New quantity, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        qty: Option<i32>,
        /// New carried/equipped/stowed state, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<ItemState>,
        /// New attunement flag, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attuned: Option<bool>,
        /// New notes, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes: Option<String>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Takes one of an inventory entry, because it is used up.
    UseItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to take one of.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Picks up half of the ammunition that was shot from an entry; the rest is
    /// lost.
    CollectAmmunition {
        /// The target statblock.
        entity: EntityId,
        /// The entry it was shot from.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Removes one inventory entry.
    RemoveInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to remove.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Moves a handout's item into a recipient's inventory; a DM command.
    ///
    /// With the last one the handout is gone.
    GiveHandout {
        /// The handout to give.
        handout: EntityId,
        /// The statblock receiving the item.
        recipient: EntityId,
        /// How many to give; all of them without a number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        qty: Option<i32>,
        /// Optional compare-and-swap on the recipient's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Moves inventory lines to a recipient's statblock.
    TransferItems {
        /// The statblock the items leave.
        source: EntityId,
        /// The lines to move.
        moves: Vec<ItemMoveDto>,
        /// The player receiving the items.
        recipient: PlayerId,
        /// The recipient's statblock, when the DM pinned one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        destination: Option<EntityId>,
        /// Optional compare-and-swap on the source's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_source_rev: Option<u64>,
        /// Optional compare-and-swap on the destination's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_destination_rev: Option<u64>,
    },
    /// Moves coins to a recipient's statblock.
    TransferCoins {
        /// The statblock the coins leave.
        source: EntityId,
        /// The exact per-denomination amounts to move.
        amount: Coins,
        /// The player receiving the coins.
        recipient: PlayerId,
        /// The recipient's statblock, when the DM pinned one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        destination: Option<EntityId>,
        /// Optional compare-and-swap on the source's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_source_rev: Option<u64>,
        /// Optional compare-and-swap on the destination's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_destination_rev: Option<u64>,
    },
    /// Moves an entity's ownership to another player.
    TransferEntity {
        /// The entity whose owner changes.
        entity: EntityId,
        /// The player who becomes the owner.
        recipient: PlayerId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Adds a status; the engine mints its id and stamps its start.
    AddStatus {
        /// The target entity.
        entity: EntityId,
        /// The client-supplied part of the new status.
        status: StatusSpecDto,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Removes a status from an entity.
    RemoveStatus {
        /// The target entity.
        entity: EntityId,
        /// The status to remove.
        status: StatusId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces a status's duration.
    EditStatusDuration {
        /// The target entity.
        entity: EntityId,
        /// The status to edit.
        status: StatusId,
        /// The new duration.
        duration: StatusDuration,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Applies damage: temp HP absorbs first, then current.
    ApplyDamage {
        /// The target entity.
        entity: EntityId,
        /// The damage amount; negative amounts are malformed.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Heals: current HP rises, never above max.
    Heal {
        /// The target entity.
        entity: EntityId,
        /// The healing amount; negative amounts are malformed.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Sets temp HP, non-stacking.
    SetTempHp {
        /// The target entity.
        entity: EntityId,
        /// The temp HP amount; negative amounts are malformed.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces an entity's death-save tally.
    SetDeathSaves {
        /// The target entity.
        entity: EntityId,
        /// The new tally; fields above 3 are malformed.
        value: DeathSaves,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Spends a tracked resource; overspending is allowed and warned.
    SpendResource {
        /// The target entity.
        entity: EntityId,
        /// The resource to spend.
        resource: ResourceId,
        /// The amount; negative amounts are malformed.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Restores a tracked resource; clamped when the maximum is constant.
    RestoreResource {
        /// The target entity.
        entity: EntityId,
        /// The resource to restore.
        resource: ResourceId,
        /// The amount; negative amounts are malformed.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Adds one tracked resource to a statblock.
    AddResource {
        /// The target statblock.
        entity: EntityId,
        /// Display name; trimmed and non-empty.
        name: String,
        /// Resource kind.
        kind: ResourceKind,
        /// Maximum; a constant must be non-negative.
        max: Formula,
        /// Starting value; absent means the maximum, or zero when that has no
        /// value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<i32>,
        /// Recharge trigger.
        recharge: Recharge,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Edits one tracked resource; the kind is immutable.
    EditResource {
        /// The target statblock.
        entity: EntityId,
        /// The resource to edit.
        resource: ResourceId,
        /// New display name, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// New maximum, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Formula>,
        /// New current value, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<i32>,
        /// New recharge trigger, when set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recharge: Option<Recharge>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Removes one tracked resource.
    RemoveResource {
        /// The target statblock.
        entity: EntityId,
        /// The resource to remove.
        resource: ResourceId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// A short rest.
    ShortRest {
        /// The target entity.
        entity: EntityId,
        /// Optional clock advance; negative values are malformed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        advance_seconds: Option<i64>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// A long rest.
    LongRest {
        /// The target entity.
        entity: EntityId,
        /// Optional clock advance; negative values are malformed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        advance_seconds: Option<i64>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// A rest at the table: the clock moves once and everyone named recovers;
    /// a DM command.
    Rest {
        /// Short or long.
        rest: RestKind,
        /// Who rests; repeated ids count once.
        entities: Vec<EntityId>,
        /// How long the rest takes; must be positive.
        advance_seconds: i64,
        /// Whether each character eats a ration; only on a long rest.
        #[serde(default)]
        rations: bool,
    },
    /// A leg of travel at the table: the clock moves once, and everyone named
    /// owes a save against exhaustion for every hour past the eighth since their
    /// last long rest. The saves wait as an effect; a DM command.
    Travel {
        /// Who travels under their own power; repeated ids count once.
        entities: Vec<EntityId>,
        /// How many hours, from 1 to 24.
        hours: u32,
        /// How many saves each makes instead, at most one per hour. With 0 the
        /// hours do not count towards the eight either.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        saves: Option<u32>,
    },
    /// Splits some creatures off from the group that is played. They wait at the
    /// time it is now, out of its battle; a DM command.
    SplitParty {
        /// What the new group is called.
        name: String,
        /// Who leaves.
        members: Vec<EntityId>,
    },
    /// Plays a paused group: its clock and its battle become the campaign's, and
    /// the group that was played waits; a DM command.
    SwitchGroup {
        /// The paused group.
        group: GroupId,
    },
    /// Lets a paused group join the one that is played. The one that is behind
    /// catches up, unless it is in a battle; a DM command.
    MeetGroup {
        /// The paused group.
        group: GroupId,
    },
    /// Rolls dice; the actor comes from the authenticated request.
    Roll {
        /// The entity the roll is for; absent for a free expression.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<EntityId>,
        /// What to roll.
        spec: RollSpecDto,
        /// Audience override; absent means the campaign default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        audience: Option<Audience>,
        /// The inventory entry a shot takes one from. None left does not stop
        /// the roll.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ammunition: Option<InventoryEntryId>,
    },
    /// Says something in the chat.
    Say {
        /// Who speaks.
        voice: VoiceDto,
        /// Who gets it. The author does not have to be named.
        to: Recipients,
        /// What is said; not blank and at most 4000 characters.
        text: String,
    },
    /// Says whether an AI agent plays a seat; for the DM, or for one's own seat
    /// if one does.
    MarkAgent {
        /// The seat.
        player: PlayerId,
        /// Whether an agent plays it.
        agent: bool,
    },
    /// Chooses whether effects go on by themselves, as the rules suggest; for the
    /// DM.
    SetAutomaticEffects {
        /// Whether they do.
        on: bool,
    },
    /// Casts a known spell: spends the slot, uses up the material and starts
    /// concentration.
    CastSpell {
        /// The caster.
        entity: EntityId,
        /// The known spell entry.
        spell: SpellEntryId,
        /// The slot to spend; absent for a cantrip, a ritual or a spell that
        /// something else pays for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<CastSlotDto>,
        /// The upcast in slot levels above the spell's level, which is checked
        /// when it is given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upcast_slots: Option<u32>,
        /// The inventory line that serves as the material. One of it is gone if
        /// the spell uses it up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<InventoryEntryId>,
        /// The client's concentration request.
        concentrate: bool,
        /// What the cast takes of the turn in a battle; absent for what the
        /// casting time says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spends: Option<TurnPart>,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Starts an effect on targets and rolls nothing.
    ProposeEffect {
        /// The creature it comes from; only the DM can leave it out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<EntityId>,
        /// What hits.
        effect: Effect,
        /// Whom. A creature can be in it twice when every entry has its own
        /// amounts.
        targets: Vec<EntityId>,
        /// Who sees the rolls of the engine; absent means the campaign default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        audience: Option<Audience>,
        /// What it takes of the turn in a battle, an attack once for each target;
        /// absent when it is paid for or takes nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spends: Option<TurnPart>,
    },
    /// Gives rolls for an effect, all of them or none.
    AnswerEffect {
        /// The effect.
        effect: EffectId,
        /// The rolls, in the order in which the engine rolls its share.
        answers: Vec<EffectAnswerDto>,
    },
    /// Says whom an effect reaches; for the DM.
    JudgeEffect {
        /// The effect.
        effect: EffectId,
        /// Hit or miss for some of the targets.
        verdicts: Vec<VerdictDto>,
    },
    /// Replaces the targets of an effect; for the DM.
    AimEffect {
        /// The effect.
        effect: EffectId,
        /// All targets. Whoever stays keeps their rolls.
        targets: Vec<EntityId>,
    },
    /// Adds a step after the last one; for the author and the DM.
    ExtendEffect {
        /// The effect.
        effect: EffectId,
        /// The step.
        step: EffectStep,
    },
    /// Applies an effect and ends its step; for the DM.
    SettleEffect {
        /// The effect.
        effect: EffectId,
        /// What happens to whom, one entry for each hit.
        results: Vec<HpResultDto>,
        /// The targets of the next step; with nobody in it the effect is over.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        next: Vec<EntityId>,
    },
    /// Ends an effect without a result; for the author and the DM.
    WithdrawEffect {
        /// The effect.
        effect: EffectId,
    },
    /// Adds one spell entry to a spellcasting block.
    AddSpell {
        /// The target statblock.
        entity: EntityId,
        /// Where the spell goes.
        placement: SpellPlacementDto,
        /// The client-supplied spell fields.
        spell: NewSpellDto,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Replaces one spell entry's client-editable fields.
    EditSpell {
        /// The target statblock.
        entity: EntityId,
        /// The spell entry to edit.
        spell: SpellEntryId,
        /// The new name snapshot.
        name: String,
        /// The new reference, or absent to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference: Option<RefId>,
        /// The new level, or absent for unknown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<u8>,
        /// Whether the spell is prepared.
        prepared: bool,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Removes one spell entry.
    RemoveSpell {
        /// The target statblock.
        entity: EntityId,
        /// The spell entry to remove.
        spell: SpellEntryId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Starts (or replaces) concentration from a client-supplied status.
    BeginConcentration {
        /// The concentrating entity.
        entity: EntityId,
        /// The new status; its kind must be `Concentration`.
        status: StatusSpecDto,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Ends every concentration status on the entity.
    EndConcentration {
        /// The entity.
        entity: EntityId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
    },
    /// Spends one hit die and heals by it and the Constitution modifier.
    SpendHitDie {
        /// The creature spending the die.
        entity: EntityId,
        /// The `ResourceKind::HitDie` resource to spend.
        resource: ResourceId,
        /// Optional compare-and-swap on the entity's revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_rev: Option<u64>,
        /// What the die shows; absent lets the engine roll it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        roll: Option<i32>,
    },
    /// A command tag this build does not know.
    ///
    /// This is only produced by deserialization. It is rejected by
    /// `Command::try_from` (with the `engine` feature) with [`UnsupportedCommand`].
    #[serde(other)]
    Unknown,
}

/// What a `roll` command rolls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RollSpecDto {
    /// Rolls a client-supplied expression.
    Expression {
        /// The expression; validated before rolling.
        expr: DiceExpr,
        /// The stat the roll is for, when any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<StatKey>,
    },
    /// Rolls a check for one stat.
    Check {
        /// The stat, e.g. `"save.wis"`.
        stat: StatKey,
        /// The DC, when the client compares one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_dc: Option<i32>,
        /// A bonus that replaces the derived flat part, such as the printed one
        /// of an attack line. The dice and the advantage hint still come from
        /// the stat, and the stat may be one the sheet does not derive.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bonus: Option<i32>,
    },
}

/// The client-supplied part of a new status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSpecDto {
    /// The status kind.
    pub kind: StatusKind,
    /// Display name.
    pub name: String,
    /// Optional reference into the content catalogs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<RefId>,
    /// Optional free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How the status ends.
    pub duration: StatusDuration,
    /// Optional provenance of the status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<StatusSource>,
    /// Stat modifiers the status applies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<Modifier>,
}

/// A command tag this build does not support.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("the command type is not supported by this build")]
pub struct UnsupportedCommand;
