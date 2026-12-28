//! Conversions of the cast plan.

use localtt_engine::{
    casting::{CastEffect, CastPlan, CastRoll, CastSave, CastSlot, LeveledRolls, SlotChoice},
    content::{SpellAttack, SpellComponents, SpellMaterial, SpellRollKind},
};

use crate::{
    CastAttackDto,
    CastEffectDto,
    CastPlanDto,
    CastRollDto,
    CastSaveDto,
    CastSlotDto,
    LeveledRollsDto,
    SlotChoiceDto,
    SpellComponentsDto,
    SpellMaterialDto,
    SpellRollKindDto,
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
            casting_time: plan.casting_time,
            range: plan.range,
            duration: plan.duration,
            higher_levels: plan.higher_levels,
            effect: plan.effect.map(CastEffectDto::from),
        }
    }
}

impl From<CastEffect> for CastEffectDto {
    #[inline]
    fn from(effect: CastEffect) -> Self {
        Self {
            attack: effect.attack.map(|(kind, bonus)| CastAttackDto {
                ranged: match kind {
                    SpellAttack::Melee => false,
                    SpellAttack::Ranged => true,
                },
                bonus,
            }),
            save: effect.save.map(CastSaveDto::from),
            rolls: all(effect.rolls),
        }
    }
}

impl From<CastSave> for CastSaveDto {
    #[inline]
    fn from(save: CastSave) -> Self {
        Self {
            abilities: save.abilities,
            dc: save.dc,
            half: save.half,
        }
    }
}

impl From<LeveledRolls> for LeveledRollsDto {
    #[inline]
    fn from(leveled: LeveledRolls) -> Self {
        Self {
            level: leveled.level,
            rolls: all(leveled.rolls),
        }
    }
}

impl From<CastRoll> for CastRollDto {
    #[inline]
    fn from(roll: CastRoll) -> Self {
        Self {
            kind: roll.kind.into(),
            types: roll.types,
            dice: roll.dice,
            count: roll.count,
        }
    }
}

impl From<SpellRollKind> for SpellRollKindDto {
    #[inline]
    fn from(kind: SpellRollKind) -> Self {
        match kind {
            SpellRollKind::Damage => Self::Damage,
            SpellRollKind::Healing => Self::Healing,
            SpellRollKind::TempHp => Self::TempHp,
            SpellRollKind::Affected => Self::Affected,
        }
    }
}
