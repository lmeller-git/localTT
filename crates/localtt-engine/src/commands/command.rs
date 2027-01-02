//! The command vocabulary: the [`Command`] enum and its supporting value types.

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
    TokenHash,
    TurnPart,
};

use crate::{
    casting::CastSlot,
    effects::{EffectAnswer, HpResult, Verdict},
    level_up::LevelUp,
    merge::CharacterUpdate,
};

/// The largest number of player seats the engine accepts.
///
/// DM seats do not count against this cap.
pub const MAX_PLAYERS: usize = 64;

/// The longest display name, in characters after trimming.
pub const MAX_DISPLAY_NAME: usize = 80;

/// Who speaks in a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Voice {
    /// The person.
    Own,
    /// A creature that the actor may write to, under its name.
    Creature {
        /// The creature.
        entity: EntityId,
    },
    /// Somebody without a sheet, or who should not be recognized; for the DM.
    Name {
        /// The name; trimmed, not blank and at most [`MAX_DISPLAY_NAME`]
        /// characters.
        name: String,
    },
}

/// The command surface: U3's clock, statuses, hp, resources and rests, plus
/// U5's dice, casting and hit-die commands. Later units add variants
/// (inventory, entities, seats).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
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
    /// Adds a participant to the initiative order, or replaces its value.
    ///
    /// The DM may target any statblock and adds a missing entry. A player may
    /// only update a queued statblock they own, so participants are still
    /// chosen by the DM. The entry is kept in descending-value order; ties
    /// keep their previous relative order.
    SetInitiative {
        /// The participating entity.
        entity: EntityId,
        /// The rolled or entered initiative value.
        value: i32,
        /// Whether the entry is hidden from the players; a DM choice. Absent
        /// keeps the entry as it is, and a new entry is shown.
        hidden: Option<bool>,
    },
    /// Removes one participant from the initiative order; a DM command.
    RemoveInitiative {
        /// The participant to remove.
        entity: EntityId,
    },
    /// Empties the initiative order and clears the current turn and round; a
    /// DM command.
    ClearInitiative,
    /// Advances to the next participant; a DM command.
    ///
    /// Starting an encounter selects the first participant without moving the
    /// clock. Moving to a later participant also leaves the clock alone;
    /// wrapping back to the first one moves it by
    /// [`SECONDS_PER_ROUND`](localtt_core::types::SECONDS_PER_ROUND) and
    /// increments the round.
    AdvanceInitiative,
    /// Ends the turn of one participant, for its owner and the DM, and goes on
    /// as [`Self::AdvanceInitiative`] does.
    ///
    /// It names whose turn it ends. Nothing happens when that turn is over
    /// already, so two people who press at once do not skip anybody.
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
    /// command. Starting an encounter sets the round to one.
    SetInitiativeTurn {
        /// The participant whose turn it becomes.
        entity: EntityId,
    },
    /// Creates one entity from a client-supplied document.
    ///
    /// The command layer rejects a nonzero revision, stamps revision 1 and
    /// both timestamps from the environment, and sets the schema version to
    /// the current build. A player may create only their own entities and may
    /// set no ACL grants; the DM may create for any roster member and set
    /// grants. The entity id must be fresh.
    CreateEntity {
        /// The draft document; its header fields are validated and stamped.
        entity: Box<AnyEntity>,
    },
    /// Adds a player character that comes from a file, for its owner.
    ///
    /// The access rules are those of [`Self::CreateEntity`]. The sheet is taken
    /// as it is: nothing is filled in from its classes, because what is missing
    /// there was left out on purpose. What only means something in another
    /// campaign is dropped (see [`crate::transfer`]).
    ImportCharacter {
        /// The character; its id must be fresh.
        character: Box<StatblockEntity>,
    },
    /// Brings a player character up to date with a file (see [`crate::merge`]).
    ///
    /// A question that the choices leave open keeps the campaign's side.
    UpdateCharacter {
        /// The character to change.
        entity: EntityId,
        /// The file's versions, and what the player decided.
        update: Box<CharacterUpdate>,
        /// The version before the update, attached to the character in the same
        /// revision. Its bytes are stored already.
        backup: Option<AttachedFile>,
        /// The revision the player saw. It is not optional, because the
        /// decisions are about that version.
        expected_rev: u64,
    },
    /// Renames a document of any kind, and its row in the initiative order.
    RenameEntity {
        /// The document to rename.
        entity: EntityId,
        /// The new name; trimmed, non-empty and at most 200 characters.
        name: String,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Replaces a note's text, a text handout's text or a statblock's notes.
    ///
    /// A handout that holds an item is `Malformed`.
    EditText {
        /// The document to edit.
        entity: EntityId,
        /// The new text.
        text: String,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Replaces the set fields of a statblock.
    EditStatblock {
        /// The target statblock.
        entity: EntityId,
        /// The new values; an unset field is left unchanged.
        edit: Box<StatblockEdit>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Adds one level to a character, with the choices that come with it.
    ///
    /// The features, trackers and hit points of the level follow by themselves.
    /// Choices that are left open are no obstacle: `services::level_up_plan`
    /// names them.
    LevelUp {
        /// The target character.
        entity: EntityId,
        /// What the player decided.
        choices: Box<LevelUp>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Overrides one derived value, or clears the override.
    SetOverride {
        /// The target statblock.
        entity: EntityId,
        /// The stat to override; a group such as `"save"` is `Malformed`.
        stat: StatKey,
        /// The override, or `None` to go back to the computed value.
        value: Option<OverrideValue>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Replaces who a document is shared with; its owner or the DM may do so.
    ///
    /// Every grantee must be on the roster. A write grant does not allow
    /// sharing further.
    SetAcl {
        /// The document to share.
        entity: EntityId,
        /// The complete new grant list; empty shares with nobody.
        acl: Vec<AclEntry>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Attaches a file whose bytes are stored already.
    ///
    /// Only the server builds this command, after it stored an upload; no client
    /// can send it, because naming a file id would open that file.
    AttachFile {
        /// The document to attach to.
        entity: EntityId,
        /// The file; a name the document has gets a number.
        file: AttachedFile,
    },
    /// Takes a file off a document.
    RemoveFile {
        /// The document that has the file.
        entity: EntityId,
        /// The file to remove.
        file: FileId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Makes one of the attached files the portrait of a creature.
    SetPortrait {
        /// The creature.
        entity: EntityId,
        /// The attached file; `None` takes the portrait away.
        file: Option<FileId>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Deletes a document for good; its owner or the DM may do so.
    ///
    /// The entity leaves the initiative order, and documents naming it as
    /// their parent lose that link. Feed entries are kept.
    DeleteEntity {
        /// The document to delete.
        entity: EntityId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Adds one inventory entry to a statblock.
    ///
    /// The command layer mints the entry id and stamps the revision. `qty`
    /// must not be negative; a zero quantity is stored and derivation warns.
    AddInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The item definition or reference.
        item: Box<InventoryItem>,
        /// Quantity; must not be negative.
        qty: i32,
        /// Whether the entry starts carried, equipped or stowed.
        state: ItemState,
        /// Whether the entry starts attuned.
        attuned: bool,
        /// Free-text notes.
        notes: String,
        /// What players see instead of the item, when it is not identified; only
        /// the DM may set it.
        unidentified: Option<ItemLook>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Shows players what an unidentified entry is; a DM command.
    IdentifyItem {
        /// The target statblock.
        entity: EntityId,
        /// The unidentified entry.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Edits one inventory entry; `None` leaves a field unchanged.
    EditInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to edit.
        entry: InventoryEntryId,
        /// New quantity, when set; must not be negative.
        qty: Option<i32>,
        /// New carried/equipped/stowed state, when set.
        state: Option<ItemState>,
        /// New attunement flag, when set.
        attuned: Option<bool>,
        /// New notes, when set.
        notes: Option<String>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Takes one of an inventory entry, because it is used up.
    UseItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to take one of.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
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
        expected_rev: Option<u64>,
    },
    /// Removes one inventory entry.
    RemoveInventoryItem {
        /// The target statblock.
        entity: EntityId,
        /// The entry to remove.
        entry: InventoryEntryId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Moves a handout's item into a recipient's inventory; a DM command.
    ///
    /// The item is a thing and exists once: with the last one the handout is gone,
    /// and its files go along to the recipient. A text handout has no inventory
    /// effect and is `Malformed`.
    GiveHandout {
        /// The handout to give.
        handout: EntityId,
        /// The statblock receiving the item.
        recipient: EntityId,
        /// How many to give; all of them without a number.
        qty: Option<i32>,
        /// Optional compare-and-swap on the recipient's revision.
        expected_rev: Option<u64>,
    },
    /// Moves inventory lines from one statblock to a recipient's statblock.
    ///
    /// The actor must be able to write `source`. A non-DM may address only a
    /// `Role::Player` recipient and may not set a destination. A DM may set a
    /// destination statblock owned by the recipient; otherwise the recipient's
    /// primary character receives the items. The party chest is a destination for
    /// everyone; its recipient is the owner it names. The whole batch is one atomic
    /// transition.
    TransferItems {
        /// The statblock the items leave.
        source: EntityId,
        /// The lines to move; non-empty, distinct entries, positive quantities.
        moves: Vec<ItemMove>,
        /// The player receiving the items.
        recipient: PlayerId,
        /// The recipient's statblock, when the DM wants a specific one.
        destination: Option<EntityId>,
        /// Optional compare-and-swap on the source's revision.
        expected_source_rev: Option<u64>,
        /// Optional compare-and-swap on the destination's revision.
        expected_destination_rev: Option<u64>,
    },
    /// Moves coins from one statblock to a recipient's statblock.
    ///
    /// The actor must be able to write `source`. A non-DM may address only a
    /// `Role::Player` recipient and may not set a destination. A DM may set a
    /// destination statblock owned by the recipient; otherwise the recipient's
    /// primary character receives the coins. The party chest is a destination for
    /// everyone. Every amount field is
    /// non-negative and at least one is positive. The transfer is one atomic
    /// transition and moves the exact denominations named.
    TransferCoins {
        /// The statblock the coins leave.
        source: EntityId,
        /// The exact per-denomination amounts to move.
        amount: Coins,
        /// The player receiving the coins.
        recipient: PlayerId,
        /// The recipient's statblock, when the DM wants a specific one.
        destination: Option<EntityId>,
        /// Optional compare-and-swap on the source's revision.
        expected_source_rev: Option<u64>,
        /// Optional compare-and-swap on the destination's revision.
        expected_destination_rev: Option<u64>,
    },
    /// Moves an entity's ownership to another player.
    ///
    /// The actor must be the entity's owner or the DM. A non-DM may address
    /// only a `Role::Player` recipient. ACL grants, the body, the parent link
    /// and child entities are untouched.
    TransferEntity {
        /// The entity whose owner changes.
        entity: EntityId,
        /// The player who becomes the owner.
        recipient: PlayerId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Adds a status; the command layer mints its id and stamps
    /// `started_at` from the campaign clock.
    AddStatus {
        /// The target entity.
        entity: EntityId,
        /// The client-supplied part of the new status.
        status: StatusSpec,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Removes a status from an entity.
    RemoveStatus {
        /// The target entity.
        entity: EntityId,
        /// The status to remove.
        status: StatusId,
        /// Optional compare-and-swap on the entity's revision.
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
        expected_rev: Option<u64>,
    },
    /// Applies damage: temp HP absorbs first, then current.
    ApplyDamage {
        /// The target entity.
        entity: EntityId,
        /// The damage amount; negative amounts are `Malformed`.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Heals: current HP rises, never above max; temp HP is untouched.
    Heal {
        /// The target entity.
        entity: EntityId,
        /// The healing amount; negative amounts are `Malformed`.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Sets temp HP, non-stacking (keeps the higher value).
    SetTempHp {
        /// The target entity.
        entity: EntityId,
        /// The temp HP amount; negative amounts are `Malformed`.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Replaces an entity's death-save tally.
    SetDeathSaves {
        /// The target entity.
        entity: EntityId,
        /// The new tally; fields above 3 are `Malformed`.
        value: DeathSaves,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Spends a tracked resource; overspending is allowed and warned.
    SpendResource {
        /// The target entity.
        entity: EntityId,
        /// The resource to spend.
        resource: ResourceId,
        /// The amount; negative amounts are `Malformed`.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Restores a tracked resource; clamped when the maximum is a constant.
    RestoreResource {
        /// The target entity.
        entity: EntityId,
        /// The resource to restore.
        resource: ResourceId,
        /// The amount; negative amounts are `Malformed`.
        amount: i32,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Adds one tracked resource to a statblock.
    ///
    /// The command layer mints the resource id. A spell slot's level and a hit
    /// die's sides are validated here.
    AddResource {
        /// The target statblock.
        entity: EntityId,
        /// Display name; trimmed and non-empty.
        name: String,
        /// Resource kind.
        kind: ResourceKind,
        /// Maximum; a constant must be non-negative.
        max: Formula,
        /// Starting value; defaults to the maximum, or zero when that has no
        /// value.
        current: Option<i32>,
        /// Recharge trigger.
        recharge: Recharge,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Edits one tracked resource; the kind is immutable.
    EditResource {
        /// The target statblock.
        entity: EntityId,
        /// The resource to edit.
        resource: ResourceId,
        /// New display name, when set.
        name: Option<String>,
        /// New maximum, when set; a constant must be non-negative.
        max: Option<Formula>,
        /// New current value, when set.
        current: Option<i32>,
        /// New recharge trigger, when set.
        recharge: Option<Recharge>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Removes one tracked resource.
    RemoveResource {
        /// The target statblock.
        entity: EntityId,
        /// The resource to remove.
        resource: ResourceId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// A short rest: refills `Recharge::Short` resources and clears
    /// `UntilRest { rest: Short }` statuses.
    ShortRest {
        /// The target entity.
        entity: EntityId,
        /// Optional clock advance; negative values are `Malformed`.
        advance_seconds: Option<i64>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// A long rest: short plus `Recharge::Long` refills, `UntilRest { rest:
    /// Long }` clears, and the long-rest recovery (hit points, death
    /// saves, one exhaustion level).
    LongRest {
        /// The target entity.
        entity: EntityId,
        /// Optional clock advance; negative values are `Malformed`.
        advance_seconds: Option<i64>,
        /// Optional compare-and-swap on the entity's revision.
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
    /// Rolls dice; the actor comes from [`Executor::execute_as`].
    ///
    /// [`Executor::execute_as`]: crate::executor::Executor::execute_as
    Roll {
        /// The entity the roll is for; may be absent for a free expression.
        entity: Option<EntityId>,
        /// What to roll.
        spec: RollSpec,
        /// Audience override; `None` means the campaign default.
        audience: Option<Audience>,
        /// The inventory entry a shot takes one from. None left does not stop
        /// the roll.
        ammunition: Option<InventoryEntryId>,
    },
    /// Says something in the chat, for every member.
    ///
    /// A whisper reaches whom it names and nobody else, not even the DM.
    Say {
        /// Who speaks.
        voice: Voice,
        /// Who gets it. The author does not have to be named.
        to: Recipients,
        /// What is said; trimmed, not blank and at most
        /// [`MAX_MESSAGE`](crate::chat::MAX_MESSAGE) characters.
        text: String,
    },
    /// Casts a known spell: spends the slot, uses up the material and starts
    /// concentration.
    CastSpell {
        /// The caster.
        entity: EntityId,
        /// The known spell entry inside one of the entity's blocks.
        spell: SpellEntryId,
        /// The slot to spend; `None` for a cantrip, a ritual or a spell that
        /// something else pays for.
        slot: Option<CastSlot>,
        /// The upcast in slot levels above the spell's level, which is checked
        /// when it is given.
        upcast_slots: Option<u32>,
        /// The inventory line that serves as the material. One of it is gone if
        /// the spell uses it up.
        material: Option<InventoryEntryId>,
        /// The client's concentration request; the resolved spell may
        /// concentrate on its own.
        concentrate: bool,
        /// What the cast takes of the turn in a battle; `None` for what the
        /// casting time says.
        spends: Option<TurnPart>,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Starts an effect on some targets and rolls nothing.
    ///
    /// Needs write access to `entity`; without one, such as a trap, only the DM
    /// may. A target that the actor cannot see is `NotFound`.
    ProposeEffect {
        /// The creature it comes from.
        entity: Option<EntityId>,
        /// What hits.
        effect: Effect,
        /// Whom. A creature can be in it twice when every entry has its own
        /// amounts.
        targets: Vec<EntityId>,
        /// Who sees the rolls of the engine; the campaign default when absent.
        audience: Option<Audience>,
        /// What it takes of the turn in a battle. An attack counts once for
        /// each target. `None` for what is paid for already, such as the rays of
        /// a spell, and for what takes nothing.
        spends: Option<TurnPart>,
    },
    /// Gives rolls for an effect, all of them or none.
    ///
    /// Its author gives attacks and amounts, whoever writes a target gives its
    /// save, and the DM gives everything.
    AnswerEffect {
        /// The effect.
        effect: EffectId,
        /// The rolls, in the order in which the engine rolls its share.
        answers: Vec<EffectAnswer>,
    },
    /// Says whom an effect reaches; a DM command. It beats every roll.
    JudgeEffect {
        /// The effect.
        effect: EffectId,
        /// Hit or miss for some of the targets.
        verdicts: Vec<Verdict>,
    },
    /// Replaces the targets of an effect; a DM command. Whoever stays keeps
    /// their rolls.
    AimEffect {
        /// The effect.
        effect: EffectId,
        /// All targets.
        targets: Vec<EntityId>,
    },
    /// Adds a step after the last one; for the author and the DM.
    ExtendEffect {
        /// The effect.
        effect: EffectId,
        /// The step.
        step: EffectStep,
    },
    /// Applies an effect and ends its step; a DM command.
    ///
    /// The next step is an effect with an id of its own, so settling the same
    /// step again is `EffectNotFound`.
    SettleEffect {
        /// The effect.
        effect: EffectId,
        /// What happens to whom, one entry for each hit.
        results: Vec<HpResult>,
        /// The targets of the next step; with nobody in it the effect is over.
        next: Vec<EntityId>,
    },
    /// Ends an effect without a result; for the author and the DM.
    WithdrawEffect {
        /// The effect.
        effect: EffectId,
    },
    /// Adds one spell entry to a spellcasting block.
    ///
    /// The command layer mints the spell id, and the block id when the
    /// placement asks for a new block.
    AddSpell {
        /// The target statblock.
        entity: EntityId,
        /// Where the spell goes.
        placement: SpellPlacement,
        /// The client-supplied spell fields.
        spell: NewSpell,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Replaces one spell entry's client-editable fields.
    ///
    /// This is a full replacement: an absent reference or level clears the
    /// stored snapshot.
    EditSpell {
        /// The target statblock.
        entity: EntityId,
        /// The spell entry to edit.
        spell: SpellEntryId,
        /// The new name snapshot; trimmed and non-empty.
        name: String,
        /// The new content reference, or `None` to clear it.
        reference: Option<RefId>,
        /// The new level snapshot; `None` means unknown.
        level: Option<u8>,
        /// Whether the spell is prepared.
        prepared: bool,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Removes one spell entry from its block.
    RemoveSpell {
        /// The target statblock.
        entity: EntityId,
        /// The spell entry to remove.
        spell: SpellEntryId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Starts (or replaces) concentration from a client-supplied status.
    BeginConcentration {
        /// The concentrating entity.
        entity: EntityId,
        /// The new status; `kind` must be `Concentration`.
        status: StatusSpec,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Ends every concentration status on the entity.
    EndConcentration {
        /// The entity.
        entity: EntityId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
    },
    /// Spends one hit die and heals by it and the Constitution modifier; the actor comes from
    /// [`Executor::execute_as`].
    ///
    /// [`Executor::execute_as`]: crate::executor::Executor::execute_as
    SpendHitDie {
        /// The creature spending the die.
        entity: EntityId,
        /// The `ResourceKind::HitDie` resource to spend.
        resource: ResourceId,
        /// Optional compare-and-swap on the entity's revision.
        expected_rev: Option<u64>,
        /// What the die shows; absent lets the engine roll it.
        roll: Option<i32>,
    },
    /// Adds a player seat to the campaign; a DM command.
    ///
    /// The id must be fresh. The display name is trimmed and bounded, the role
    /// is always the player role, and `created_at` comes from the environment.
    /// A token hash may be supplied when the seat is created with an invite.
    AddPlayer {
        /// The new seat id.
        id: PlayerId,
        /// The display name; trimmed and bounded.
        display_name: String,
        /// The invite hash, when the seat starts invited.
        token_hash: Option<TokenHash>,
    },
    /// Replaces or clears a player's invite hash; a DM command.
    ///
    /// The target must be a player seat. `None` revokes the invite.
    SetPlayerToken {
        /// The player seat.
        player: PlayerId,
        /// The new hash, or `None` to revoke.
        token_hash: Option<TokenHash>,
    },
    /// Says whether an AI agent plays a seat; everybody sees the mark.
    ///
    /// The DM may set and clear it for every seat, and a seat may set its own.
    MarkAgent {
        /// The seat.
        player: PlayerId,
        /// Whether an agent plays it.
        agent: bool,
    },
    /// Chooses whether effects go on by themselves, as the rules suggest; a DM
    /// command.
    ///
    /// Then the engine rolls the saves of the DM's creatures, accepts hits and
    /// misses, and applies what comes of them. Effects that wait already go on
    /// at once. What the rules cannot judge still waits for the DM.
    SetAutomaticEffects {
        /// Whether they do.
        on: bool,
    },
    /// Replaces a DM seat's bearer-token hash; a DM command.
    ///
    /// The target must be a DM seat. The server uses this for the DM key and
    /// for `--rotate-dm-key`.
    RotateDmKey {
        /// The DM seat.
        player: PlayerId,
        /// The new key hash.
        token_hash: TokenHash,
    },
    /// Removes a player seat and transfers its entities; a DM command.
    ///
    /// The target must be a player seat. Every entity owned by the seat is
    /// reassigned to `reassign_to`, and ACL entries naming the seat are
    /// removed. DM seats are protected.
    RemovePlayer {
        /// The player seat to remove.
        player: PlayerId,
        /// The DM seat that receives the removed player's entities.
        reassign_to: PlayerId,
    },
}

/// What a `Roll` command rolls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RollSpec {
    /// Rolls a client-supplied expression.
    Expression {
        /// The expression; validated before rolling.
        expr: DiceExpr,
        /// The stat the roll is for; drives `RollContext.kind` and the
        /// context's `stat`, and has no mechanical effect on the dice.
        target: Option<StatKey>,
    },
    /// Rolls a check for one stat: the engine derives the flat part, the
    /// attributed dice and the hint, then rolls `1d20` composed with them.
    Check {
        /// The stat, e.g. `"save.wis"`.
        stat: StatKey,
        /// The DC, when the client compares one.
        target_dc: Option<i32>,
        /// A bonus that replaces the derived flat part, such as the printed one
        /// of an attack line. The dice and the advantage hint still come from
        /// the stat, and the stat may be one the sheet does not derive.
        bonus: Option<i32>,
    },
}

/// One inventory entry, or part of one, moved by [`Command::TransferItems`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemMove {
    /// The source entry.
    pub entry: InventoryEntryId,
    /// How many units to move; positive and at most the stored quantity.
    pub qty: i32,
}

/// The fields [`Command::EditStatblock`] replaces; `None` leaves one unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatblockEdit {
    /// Ability scores, 1 to 30 each.
    pub abilities: Option<Abilities>,
    /// Hit point maximum, at least 1. A creature at full hit points stays at
    /// full; a wounded one keeps its hit points up to the new maximum.
    pub hp_max: Option<i32>,
    /// Current hit points written over the old number: no damage, no healing,
    /// so temporary hit points and concentration stay as they are. At most the
    /// maximum. Above zero it clears the death saves.
    pub hp_current: Option<i32>,
    /// Temporary hit points written over the old number; not negative.
    pub hp_temp: Option<i32>,
    /// Movement speeds; none may be negative.
    pub speed: Option<Speed>,
    /// Class levels, 1 to 20 each, with unique ids.
    pub levels: Option<Vec<ClassLevel>>,
    /// Save proficiencies.
    pub saves: Option<BTreeSet<Ability>>,
    /// Skill proficiencies.
    pub skills: Option<BTreeMap<Skill, SkillProficiency>>,
    /// Senses, free text.
    pub senses: Option<String>,
    /// Damage resistances and the like, and condition immunities, replaced as
    /// one box.
    pub defences: Option<Defences>,
    /// Exhaustion level, at most 6.
    pub exhaustion: Option<u8>,
    /// Inspiration flag.
    pub inspiration: Option<bool>,
    /// Race, background, alignment and experience, replaced as one box.
    pub identity: Option<Identity>,
    /// Size category.
    pub size: Option<Size>,
    /// Creature type; empty clears it. Creatures only.
    pub creature_type: Option<String>,
    /// Challenge rating. Creatures only.
    pub cr: Option<ChallengeRating>,
    /// Armor proficiencies, free text.
    pub armor: Option<String>,
    /// Weapon proficiencies, free text.
    pub weapons: Option<String>,
    /// Tool proficiencies, free text.
    pub tools: Option<String>,
    /// Languages, free text.
    pub languages: Option<String>,
    /// The whole purse; no amount may be negative.
    pub coins: Option<Coins>,
    /// Personality, appearance and story boxes, replaced as one.
    pub biography: Option<Biography>,
    /// Manual attack lines with unique ids and non-empty names.
    pub attacks: Option<Vec<AttackEntry>>,
    /// Features with unique ids and non-empty names.
    pub features: Option<Vec<FeatureEntry>>,
}

/// Where [`Command::AddSpell`] puts a new spell entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellPlacement {
    /// Append to an existing spellcasting block.
    Existing(SpellcastingBlockId),
    /// Create a block and append the spell to it.
    New {
        /// Class or other source, referenced or inline.
        source: RefOrText,
        /// Spellcasting ability.
        ability: Ability,
    },
}

/// The client-supplied part of a new spell entry; the command layer mints the
/// id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewSpell {
    /// Name snapshot; trimmed and non-empty.
    pub name: String,
    /// Content reference, when the spell comes from a source.
    pub reference: Option<RefId>,
    /// Level snapshot: 0 for a cantrip, 1 to 9, or `None` for unknown.
    pub level: Option<u8>,
    /// Whether the spell starts prepared.
    pub prepared: bool,
}

/// The client-supplied part of a new status; the command layer mints the id
/// and stamps `started_at` from the campaign clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusSpec {
    /// The status kind; adding a `Concentration` status while one is already
    /// active warns `MultipleConcentration` (5.4) and appends the new status.
    /// Contrast [`Command::BeginConcentration`], which replaces the active
    /// concentration instead of appending.
    pub kind: StatusKind,
    /// Display name.
    pub name: String,
    /// Optional reference into the content catalogs.
    pub reference: Option<RefId>,
    /// Optional free text (markdown, opaque).
    pub text: Option<String>,
    /// How the status ends.
    pub duration: StatusDuration,
    /// Optional provenance of the status.
    pub source: Option<StatusSource>,
    /// Stat modifiers the status applies.
    pub modifiers: Vec<Modifier>,
}
