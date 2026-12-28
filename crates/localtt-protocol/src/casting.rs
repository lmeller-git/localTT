//! What casting a spell takes, and the slot that pays for it.

use localtt_core::types::{
    Ability,
    DamageType,
    DiceExpr,
    InventoryEntryId,
    ResourceId,
    ResourceKind,
    SpellEntryId,
};
use serde::{Deserialize, Serialize};

/// The spell that a cast plan is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastDto {
    /// The spell on the sheet.
    pub spell: SpellEntryId,
}

/// The slot that pays for a spell: the id of a tracker, or the kind of slot that
/// a class gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CastSlotDto {
    /// A tracker on the sheet.
    Tracked(ResourceId),
    /// A slot of the class table, tracked or not.
    Granted(ResourceKind),
}

/// What casting a spell takes, and what the sheet has for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastPlanDto {
    /// The revision of the sheet that this is about.
    pub rev: u64,
    /// The level of the spell, 0 for a cantrip; absent when nobody knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Whether it can be cast as a ritual, without a slot.
    pub ritual: bool,
    /// Whether it takes concentration.
    pub concentration: bool,
    /// The concentration that would end.
    #[serde(default)]
    pub ends: Vec<String>,
    /// The slots of at least the spell's level, lowest first.
    #[serde(default)]
    pub slots: Vec<SlotChoiceDto>,
    /// What the caster needs; absent when the reference does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<SpellComponentsDto>,
    /// The component pouch or focus at hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<InventoryEntryId>,
    /// The line that looks like a material which no focus replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<InventoryEntryId>,
    /// What keeps the creature from casting this, such as a condition or armor.
    #[serde(default)]
    pub hindered_by: Vec<String>,
    /// How long casting takes, such as `1 action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub casting_time: Option<String>,
    /// How far the spell reaches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// How long it lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    /// What a higher slot changes, as the source says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub higher_levels: Option<String>,
    /// What there is to roll; absent when that is nothing or nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<CastEffectDto>,
}

/// What a spell makes the table roll, with the numbers of the caster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastEffectDto {
    /// The spell attack it takes to hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack: Option<CastAttackDto>,
    /// The saves against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<CastSaveDto>,
    /// The rolls by the level the spell is cast at, its own level first.
    #[serde(default)]
    pub rolls: Vec<LeveledRollsDto>,
}

/// A spell attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastAttackDto {
    /// Whether it is made from afar.
    pub ranged: bool,
    /// The bonus to hit.
    pub bonus: i32,
}

/// The save against a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastSaveDto {
    /// The abilities, in the order of the text.
    pub abilities: Vec<Ability>,
    /// The number to reach.
    pub dc: i32,
    /// Whether half the damage is left after a save.
    #[serde(default)]
    pub half: bool,
}

/// What a spell rolls when it is cast at one level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeveledRollsDto {
    /// The level; 0 for a cantrip.
    pub level: u8,
    /// The rolls, in the order of the text.
    #[serde(default)]
    pub rolls: Vec<CastRollDto>,
}

/// One roll of a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastRollDto {
    /// What it is.
    pub kind: SpellRollKindDto,
    /// The damage types. Several are a choice; empty when nobody knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<DamageType>,
    /// The dice, with everything that is added.
    pub dice: DiceExpr,
    /// How many of them there are, such as three darts.
    pub count: u8,
}

/// What a roll of a spell is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpellRollKindDto {
    /// Damage.
    Damage,
    /// Hit points that come back.
    Healing,
    /// Temporary hit points.
    TempHp,
    /// How many hit points of creatures the spell affects.
    Affected,
}

/// One way to pay for a spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotChoiceDto {
    /// What to spend.
    pub slot: CastSlotDto,
    /// Whether it is a Pact Magic slot.
    pub pact: bool,
    /// The level of the slot; absent when neither the sheet nor a class says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// How many are left.
    pub left: i32,
}

/// The components of a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellComponentsDto {
    /// Whether it is spoken.
    pub verbal: bool,
    /// Whether it takes gestures.
    pub somatic: bool,
    /// The material, if it takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<SpellMaterialDto>,
}

/// The material component of a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellMaterialDto {
    /// What the source says; empty if it says nothing.
    pub text: String,
    /// What it has to be worth in gold pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_gp: Option<u32>,
    /// Whether the spell uses it up.
    pub consumed: bool,
}

impl SpellMaterialDto {
    /// Whether a component pouch or focus cannot replace it.
    #[must_use]
    #[inline]
    pub const fn needs_item(&self) -> bool {
        self.price_gp.is_some() || self.consumed
    }
}
