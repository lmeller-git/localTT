//! Conversions of the cast plan.

use localtt_engine::{
    casting::{CastPlan, CastSlot, SlotChoice},
    content::{SpellComponents, SpellMaterial},
};

use crate::{
    CastPlanDto,
    CastSlotDto,
    SlotChoiceDto,
    SpellComponentsDto,
    SpellMaterialDto,
    convert::all,
};

impl From<CastSlotDto> for CastSlot {
    #[inline]
    fn from(dto: CastSlotDto) -> Self {
        match dto {
            CastSlotDto::Tracked(id) => Self::Tracked(id),
            CastSlotDto::Granted(kind) => Self::Granted(kind),
        }
    }
}

impl From<CastSlot> for CastSlotDto {
    #[inline]
    fn from(slot: CastSlot) -> Self {
        match slot {
            CastSlot::Tracked(id) => Self::Tracked(id),
            CastSlot::Granted(kind) => Self::Granted(kind),
        }
    }
}

impl From<SlotChoice> for SlotChoiceDto {
    #[inline]
    fn from(choice: SlotChoice) -> Self {
        Self {
            slot: choice.slot.into(),
            pact: choice.pact,
            level: choice.level,
            left: choice.left,
        }
    }
}

impl From<SpellComponents> for SpellComponentsDto {
    #[inline]
    fn from(components: SpellComponents) -> Self {
        Self {
            verbal: components.verbal,
            somatic: components.somatic,
            material: components.material.map(SpellMaterialDto::from),
        }
    }
}

impl From<SpellMaterial> for SpellMaterialDto {
    #[inline]
    fn from(material: SpellMaterial) -> Self {
        Self {
            text: material.text,
            price_gp: material.price_gp,
            consumed: material.consumed,
        }
    }
}

impl From<CastPlan> for CastPlanDto {
    #[inline]
    fn from(plan: CastPlan) -> Self {
        Self {
            rev: plan.rev,
            level: plan.level,
            ritual: plan.ritual,
            concentration: plan.concentration,
            ends: plan.ends,
            slots: all(plan.slots),
            components: plan.components.map(SpellComponentsDto::from),
            focus: plan.focus,
            material: plan.material,
            hindered_by: plan.hindered_by,
        }
    }
}
