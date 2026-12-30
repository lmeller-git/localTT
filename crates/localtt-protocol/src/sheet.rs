//! The derived-sheet DTO (`docs/architecture.md` section 6).
//!
//! `DerivedSheet` is an engine value type without serde derives. This module
//! owns the transport form, including the contribution breakdown, so the web
//! client can show computed values and their sources without coupling to the
//! engine's Rust types.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    AttackEntryId,
    AttackQuality,
    DamageType,
    DefenceKind,
    DiceExpr,
    EntityId,
    FeatureEntryId,
    InventoryEntryId,
    OverrideValue,
    ResourceId,
    ResourceKind,
    Skill,
    StatKey,
    StatblockEntity,
    StatusId,
};
use serde::{Deserialize, Serialize};

use super::{event::WarningDto, merge::UpdateOfferDto};

/// One statblock's derived sheet at the campaign instant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetViewDto {
    /// The entity the sheet belongs to.
    pub entity: EntityId,
    /// The entity revision the derivation read.
    pub rev: u64,
    /// Computed values, resources, slots, hit dice and warnings.
    pub sheet: DerivedSheetDto,
}

/// The static sheet of one entity at one instant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedSheetDto {
    /// Derived stat values by canonical key.
    pub values: BTreeMap<StatKey, DerivedValueDto>,
    /// Derived maxima for tracked resources, keyed by element id.
    pub resources: BTreeMap<ResourceId, DerivedResourceDto>,
    /// Spell-slot capacity from the class tables.
    pub slots: SlotMaximaDto,
    /// Hit-dice pools by die sides.
    pub hit_dice: BTreeMap<u8, i32>,
    /// Non-blocking rule outcomes, entity-scoped.
    pub warnings: Vec<WarningDto>,
    /// Equipped weapon attacks in inventory order.
    #[serde(default)]
    pub attacks: Vec<DerivedAttackDto>,
    /// What protects the entity or hurts it more, its own boxes first.
    #[serde(default)]
    pub defences: Vec<DerivedDefenceDto>,
}

/// One line about what protects a creature, or what hurts it more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedDefenceDto {
    /// The box of a stat block it belongs in.
    pub kind: DefenceKind,
    /// The text, such as `"cold, fire"`.
    pub text: String,
    /// The feature, item or status that gives it; absent for the box on the
    /// sheet itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One derived stat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedValueDto {
    /// The computed value, when the rules know how to compute one.
    pub computed: Option<i32>,
    /// The sheet's sparse override, when present.
    pub override_value: Option<OverrideValue>,
    /// The value a client shows as "the" value.
    pub effective: Option<OverrideValue>,
    /// The contributions that produced `computed`, in application order.
    pub breakdown: Vec<ContributionDto>,
    /// Net advantage or disadvantage from contributions.
    pub hint: Option<RollHintDto>,
}

/// One contribution to a derived value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContributionDto {
    /// Where the contribution came from.
    pub source: ContributionSourceDto,
    /// Display attribution.
    pub label: String,
    /// The operation the source applied.
    pub op: ContributionOpDto,
    /// The operand; absent for advantage or disadvantage.
    pub value: Option<i32>,
}

/// The origin of one contribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContributionSourceDto {
    /// The rules' own base value.
    Base,
    /// One inventory entry.
    Item {
        /// The inventory entry id.
        id: InventoryEntryId,
    },
    /// One feature entry.
    Feature {
        /// The feature entry id.
        id: FeatureEntryId,
    },
    /// One status.
    Status {
        /// The status id.
        id: StatusId,
    },
}

/// What a contribution does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContributionOpDto {
    /// Replace the running value.
    Set,
    /// Add to the running value.
    Add,
    /// Clamp to at least the operand.
    Min,
    /// Clamp to at most the operand.
    Max,
    /// Grant advantage.
    Advantage,
    /// Grant disadvantage.
    Disadvantage,
}

/// A tracked resource's derived maximum.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedResourceDto {
    /// The evaluated maximum; absent when unevaluable.
    pub max: Option<i32>,
    /// The evaluated formula as a contribution, or empty.
    pub breakdown: Vec<ContributionDto>,
}

/// Spell-slot capacity from the class tables.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotMaximaDto {
    /// Regular slots by spell level, 1 to 9.
    pub spell: BTreeMap<u8, i32>,
    /// Pact Magic capacity, when present.
    pub pact: Option<PactSlotsDto>,
}

/// Pact Magic capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PactSlotsDto {
    /// Slot level.
    pub level: u8,
    /// Number of slots.
    pub count: i32,
}

/// Net advantage or disadvantage on a roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollHintDto {
    /// Neither, or a pairwise cancellation.
    Normal,
    /// Net advantage.
    Advantage,
    /// Net disadvantage.
    Disadvantage,
}

/// The wire form of a weapon attack's melee/ranged kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponAttackKindDto {
    /// A melee attack.
    Melee,
    /// A ranged attack.
    Ranged,
}

/// The ammunition that an attack takes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmmunitionDto {
    /// The inventory entry it lies in.
    pub entry: InventoryEntryId,
    /// What the table calls it.
    pub name: String,
    /// How many are left; may be none.
    pub left: i32,
}

/// One equipped weapon's derived attack line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivedAttackDto {
    /// The inventory entry that produced this line.
    pub entry: InventoryEntryId,
    /// The resolved item's display name.
    pub name: String,
    /// Melee or ranged.
    pub kind: WeaponAttackKindDto,
    /// The ability that adds its modifier to attack and damage.
    pub ability: Ability,
    /// Ability modifier plus proficiency plus applicable attack modifiers.
    pub attack_bonus: i32,
    /// The weapon's damage dice, without the ability modifier.
    pub damage: DiceExpr,
    /// The ability modifier added to each damage line.
    pub damage_bonus: i32,
    /// The versatile damage dice, when the weapon has them and is not held with
    /// both hands already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versatile_damage: Option<DiceExpr>,
    /// The weapon's damage type, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<DamageType>,
    /// Normal and long range in feet, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_ft: Option<(i32, i32)>,
    /// Whether the attack counts the proficiency bonus.
    #[serde(default)]
    pub proficiency: WeaponProficiencyDto,
    /// Whether the attack, or its versatile damage, takes the hand that an
    /// equipped shield is in.
    #[serde(default)]
    pub shield_in_the_way: bool,
    /// What the weapon shoots, when the inventory lists any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ammunition: Option<AmmunitionDto>,
    /// Whether it is magical, silvered or adamantine.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub qualities: BTreeSet<AttackQuality>,
    /// Net advantage or disadvantage from attack contributions.
    pub hint: RollHintDto,
    /// The attack-bonus contributions in application order.
    pub breakdown: Vec<ContributionDto>,
}

/// Whether an attack counts the proficiency bonus, and why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponProficiencyDto {
    /// The sheet names the weapon or its category; the bonus counts.
    Proficient,
    /// Nothing on the sheet settles it; the bonus counts.
    #[default]
    Assumed,
    /// The sheet lists proficiencies and none covers the weapon; the bonus
    /// does not count.
    Missing,
}

/// How a character compares with the rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetCheckDto {
    /// The differences; each can be on purpose.
    pub findings: Vec<FindingDto>,
    /// Classes without data. What depends on them was not checked.
    pub unknown_classes: Vec<String>,
}

/// One difference between a sheet and the rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FindingDto {
    /// A written value is not the calculated one.
    Value {
        /// The stat.
        stat: StatKey,
        /// What is written.
        written: i32,
        /// What the rules give.
        calculated: i32,
    },
    /// Slots or hit dice have another maximum than the classes give.
    Tracker {
        /// Which slots or dice.
        kind: ResourceKind,
        /// What is written.
        written: i32,
        /// What the classes give.
        calculated: i32,
    },
    /// The hit point maximum cannot be rolled with these classes.
    HitPoints {
        /// The maximum on the sheet.
        written: i32,
        /// The lowest possible roll.
        lowest: i32,
        /// The highest possible roll.
        highest: i32,
    },
    /// An attack line does not fit its weapon.
    Attack {
        /// The attack line.
        id: AttackEntryId,
        /// Its name.
        name: String,
        /// The bonus on the line.
        written: i32,
        /// The bonus with proficiency and no magic.
        calculated: i32,
    },
    /// The class gives proficiency in these saves, and the sheet lacks it.
    MissingSaves {
        /// The saves.
        saves: Vec<Ability>,
    },
    /// Proficiency in saves that no class on the sheet starts with.
    ExtraSaves {
        /// The saves.
        saves: Vec<Ability>,
    },
    /// More or fewer skills than class and background give.
    Skills {
        /// How many there are, and should be.
        count: CountDto,
    },
    /// Fewer skills from the list of the class than it lets one choose.
    ClassSkills {
        /// The class.
        class: String,
        /// How many of its skills are on the sheet.
        written: usize,
        /// How many it gives.
        given: usize,
        /// The skills to choose from.
        from: Vec<Skill>,
    },
    /// Fewer skills with expertise than the classes give.
    Expertise {
        /// How many there are, and should be.
        count: CountDto,
    },
    /// The class has the level for a subclass, and none is chosen.
    Subclass {
        /// The class.
        class: String,
        /// What it calls the choice, such as `Sacred Oath`.
        choice: String,
    },
    /// Fewer options of a feature than the classes give, such as fighting
    /// styles.
    Choice {
        /// The feature.
        feature: String,
        /// How many of its options are on the sheet.
        written: usize,
        /// How many the classes give.
        given: usize,
    },
    /// More or fewer cantrips than the classes know.
    Cantrips {
        /// How many there are, and should be.
        count: CountDto,
    },
    /// More spells than the classes know or prepare, or fewer than they know.
    Spells {
        /// How many there are, and should be.
        count: CountDto,
    },
    /// A spell of a level that no slot reaches.
    SpellLevel {
        /// The spell.
        name: String,
        /// Its level.
        level: u8,
        /// The highest level there is a slot for.
        highest: u8,
    },
    /// Spells that are on the list of no class here.
    OtherSpells {
        /// The names of the spells.
        spells: Vec<String>,
        /// The classes that cast.
        classes: Vec<String>,
    },
}

/// How many there are, and how many the rules give.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountDto {
    /// How many are on the sheet.
    pub written: usize,
    /// The fewest the rules give.
    pub lowest: usize,
    /// The most the rules usually give.
    pub highest: usize,
}

/// A character read from a PDF. It is not in the campaign until it is sent back:
/// in an `ImportCharacter` command when the file carried it as data, and in a
/// `CreateEntity` command when it was read from the boxes of a sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedSheetDto {
    /// The character, as far as it could be read.
    pub sheet: Box<StatblockEntity>,
    /// The boxes that were not understood.
    pub unread: Vec<UnreadDto>,
    /// How the numbers on the sheet compare with the rules.
    pub check: SheetCheckDto,
    /// Set when the file carried the character as data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedDto>,
    /// Set when the character can update one in the campaign instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<UpdateOfferDto>,
}

/// About a character that a file carried as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedDto {
    /// A newer version wrote the file, and what this one does not know is
    /// missing from the sheet.
    pub newer: bool,
}

/// What the PDF of a character does not contain, by name. Rolls and handouts
/// are never in it, so they are not listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOutDto {
    /// The attached files.
    pub files: Vec<String>,
    /// The companions, summons and familiars.
    pub companions: Vec<String>,
    /// The statuses that end at a time of the campaign clock.
    pub effects: Vec<String>,
}

/// A box that has to be filled by hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadDto {
    /// The box, as the sheet names it.
    pub label: String,
    /// What is written there; empty when something is missing.
    pub text: String,
}
