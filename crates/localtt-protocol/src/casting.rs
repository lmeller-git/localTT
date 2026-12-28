//! What casting a spell takes, and the slot that pays for it.

use localtt_core::types::{InventoryEntryId, ResourceId, ResourceKind, SpellEntryId};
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
