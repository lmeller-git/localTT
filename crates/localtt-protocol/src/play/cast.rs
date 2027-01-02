//! Casting a spell: how to pay for it, what is missing and what it does.

use std::collections::BTreeSet;

use localtt_core::types::{
    Ability,
    AmountKind,
    AttackKind,
    AttackQuality,
    DamageType,
    Effect,
    EffectAmount,
    EffectCheck,
    EffectStep,
    EntityId,
    InventoryEntryId,
    SpellEntryId,
};

use crate::{
    CastAttackDto,
    CastPlanDto,
    CastRollDto,
    CastSaveDto,
    CastSlotDto,
    CommandDto,
    SlotChoiceDto,
    SpellMaterialDto,
    SpellRollKindDto,
};

/// How a spell is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payment {
    /// With a slot.
    Slot(CastSlotDto),
    /// With ten minutes more.
    Ritual,
    /// By something else, such as a scroll or a trait.
    Free,
}

/// The lowest slot that is left, or else a ritual, or else the lowest slot.
#[must_use]
#[inline]
pub fn usual_payment(plan: &CastPlanDto) -> Payment {
    let slot = |choice: &SlotChoiceDto| Payment::Slot(choice.slot);
    let mut left = plan.slots.iter().filter(|choice| choice.left > 0);
    left.next()
        .map(slot)
        .or_else(|| plan.ritual.then_some(Payment::Ritual))
        .or_else(|| plan.slots.first().map(slot))
        .unwrap_or(Payment::Free)
}

/// Whether the player names the item that is the material, because no pouch or
/// focus replaces it.
#[must_use]
#[inline]
pub fn asks_for_material(plan: &CastPlanDto) -> bool {
    let components = plan.components.as_ref();
    let material = components.and_then(|components| components.material.as_ref());
    material.is_some_and(SpellMaterialDto::needs_item)
}

/// What speaks against the cast, one sentence each. The player decides.
#[must_use]
#[inline]
pub fn problems(
    plan: &CastPlanDto,
    payment: Payment,
    material: Option<InventoryEntryId>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if let Payment::Slot(slot) = payment
        && let Some(choice) = plan.slots.iter().find(|choice| choice.slot == slot)
        && choice.left < 1
    {
        problems.push("No slot of this level is left.".to_owned());
    }
    if payment == Payment::Free && plan.slots.is_empty() && plan.level != Some(0) {
        problems.push("The sheet has no slot for this spell.".to_owned());
    }
    let components = plan.components.as_ref();
    if components
        .and_then(|components| components.material.as_ref())
        .is_some()
    {
        if asks_for_material(plan) {
            if material.is_none() {
                problems.push("The material is not chosen from the inventory.".to_owned());
            }
        } else if plan.focus.is_none() {
            problems.push("No component pouch or focus is at hand for the material.".to_owned());
        }
    }
    if !plan.hindered_by.is_empty() {
        problems.push(format!("In the way: {}.", plan.hindered_by.join(", ")));
    }
    problems
}

/// What a spell does when it is paid for in one way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpellEffect {
    /// The spell attack.
    pub attack: Option<CastAttackDto>,
    /// The save against it.
    pub save: Option<CastSaveDto>,
    /// The rolls at that level.
    pub rolls: Vec<CastRollDto>,
    /// What a higher slot changes, when a higher slot pays.
    pub higher: Option<String>,
}

impl SpellEffect {
    /// Whether the table has something to roll or to beat.
    #[must_use]
    #[inline]
    pub fn is_something(&self) -> bool {
        self.attack.is_some() || self.save.is_some() || !self.rolls.is_empty()
    }
}

/// What the spell does when `payment` pays for it.
#[must_use]
#[inline]
pub fn effect(plan: &CastPlanDto, payment: Payment) -> SpellEffect {
    let slot = match payment {
        Payment::Slot(slot) => plan.slots.iter().find(|choice| choice.slot == slot),
        Payment::Ritual | Payment::Free => None,
    };
    let level = slot.and_then(|choice| choice.level).or(plan.level);
    let higher = plan.higher_levels.clone().filter(|_| level > plan.level);
    let Some(effect) = &plan.effect else {
        return SpellEffect {
            higher,
            ..SpellEffect::default()
        };
    };
    let mut leveled = effect.rolls.iter();
    let rolls = leveled
        .find(|rolls| Some(rolls.level) == level)
        .or(effect.rolls.first());
    SpellEffect {
        attack: effect.attack,
        save: effect.save.clone(),
        rolls: rolls
            .map(|leveled| leveled.rolls.clone())
            .unwrap_or_default(),
        higher,
    }
}

/// A spell that is paid for as an effect on targets. `None` when it does
/// nothing to anybody that the table rolls for.
///
/// A spell with an attack and a save has two steps, such as Ice Knife: the first
/// roll belongs to the attack, the others to the save.
#[must_use]
#[inline]
pub fn spell(name: &str, spell: &SpellEffect, ability: Option<Ability>) -> Option<Effect> {
    let mut amounts = spell.rolls.iter().filter_map(|roll| {
        let kind = match roll.kind {
            SpellRollKindDto::Damage => AmountKind::Damage,
            SpellRollKindDto::Healing => AmountKind::Healing,
            SpellRollKindDto::TempHp => AmountKind::TempHp,
            SpellRollKindDto::Affected => return None,
        };
        let one = <[DamageType; 1]>::try_from(roll.types.clone()).ok();
        Some(EffectAmount {
            kind,
            damage_type: one.map(|[kind]| kind),
            dice: roll.dice.clone(),
        })
    });
    let save = spell.save.as_ref().and_then(|save| {
        let ability = ability.filter(|ability| save.abilities.contains(ability));
        Some(EffectCheck::Save {
            ability: ability.or(save.abilities.first().copied())?,
            dc: save.dc,
            half: save.half,
        })
    });
    let mut steps = Vec::new();
    if let Some(attack) = spell.attack {
        let check = EffectCheck::Attack {
            kind: AttackKind::Spell,
            bonus: attack.bonus,
            ammunition: None,
        };
        steps.push(EffectStep {
            check,
            amounts: if save.is_some() {
                amounts.next().into_iter().collect()
            } else {
                amounts.by_ref().collect()
            },
            exhaustion: 0,
            everybody: false,
        });
    }
    let amounts: Vec<_> = amounts.collect();
    if let Some(check) = save {
        steps.push(EffectStep::new(check, amounts));
    } else if !amounts.is_empty() {
        let each = spell.rolls.iter().any(|roll| roll.count > 1);
        let check = EffectCheck::None { each };
        steps.push(EffectStep::new(check, amounts));
    }
    (!steps.is_empty()).then(|| Effect {
        name: name.to_owned(),
        qualities: BTreeSet::from([AttackQuality::Magical]),
        steps,
    })
}

/// Casts a spell the way it was planned.
#[must_use]
#[inline]
pub fn cast_command(
    entity: EntityId,
    spell: SpellEntryId,
    plan: &CastPlanDto,
    payment: Payment,
    material: Option<InventoryEntryId>,
    concentrate: bool,
) -> CommandDto {
    CommandDto::CastSpell {
        entity,
        spell,
        slot: match payment {
            Payment::Slot(slot) => Some(slot),
            Payment::Ritual | Payment::Free => None,
        },
        upcast_slots: None,
        material: material.filter(|_| asks_for_material(plan)),
        concentrate,
        spends: None,
        expected_rev: Some(plan.rev),
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{DiceExpr, ResourceKind};

    use super::*;
    use crate::{CastEffectDto, LeveledRollsDto, SpellComponentsDto};

    fn slot(level: u8, left: i32) -> SlotChoiceDto {
        SlotChoiceDto {
            slot: CastSlotDto::Granted(ResourceKind::SpellSlot {
                level: i32::from(level),
            }),
            pact: false,
            level: Some(level),
            left,
        }
    }

    fn plan(slots: Vec<SlotChoiceDto>) -> CastPlanDto {
        CastPlanDto {
            rev: 4,
            level: Some(1),
            ritual: false,
            concentration: false,
            ends: Vec::new(),
            slots,
            components: Some(SpellComponentsDto {
                verbal: true,
                somatic: true,
                material: None,
            }),
            focus: None,
            material: None,
            hindered_by: Vec::new(),
            casting_time: None,
            range: None,
            duration: None,
            higher_levels: None,
            effect: None,
        }
    }

    fn with_material(mut plan: CastPlanDto, price_gp: Option<u32>) -> CastPlanDto {
        let components = plan.components.as_mut().expect("the plan has components");
        components.material = Some(SpellMaterialDto {
            text: "A diamond.".to_owned(),
            price_gp,
            consumed: false,
        });
        plan
    }

    fn dice(count: i32) -> DiceExpr {
        DiceExpr::Roll {
            count,
            sides: 6,
            keep: None,
        }
    }

    fn fire(count: i32) -> CastRollDto {
        CastRollDto {
            kind: SpellRollKindDto::Damage,
            types: vec![DamageType::Fire],
            dice: dice(count),
            count: 1,
        }
    }

    #[test]
    fn the_effect_follows_the_slot_that_pays() {
        let mut plan = plan(vec![slot(1, 1), slot(2, 1)]);
        plan.higher_levels = Some("More dice.".to_owned());
        let unknown = effect(&plan, Payment::Slot(slot(2, 1).slot));
        plan.effect = Some(CastEffectDto {
            attack: None,
            save: Some(CastSaveDto {
                abilities: vec![Ability::Dexterity],
                dc: 13,
                half: true,
            }),
            rolls: (1..=2)
                .map(|level| LeveledRollsDto {
                    level,
                    rolls: vec![fire(i32::from(level) + 2)],
                })
                .collect(),
        });

        let low = effect(&plan, usual_payment(&plan));
        let high = effect(&plan, Payment::Slot(slot(2, 1).slot));
        let free = effect(&plan, Payment::Free);

        assert_eq!((low.rolls, low.higher), (vec![fire(3)], None));
        assert_eq!(high.rolls, [fire(4)]);
        assert_eq!(high.higher.as_deref(), Some("More dice."));
        assert_eq!(free.rolls, [fire(3)]);
        assert_eq!(free.save.map(|save| save.dc), Some(13));
        assert!(!unknown.is_something(), "nobody knows what it does");
        assert_eq!(unknown.higher.as_deref(), Some("More dice."));
    }

    #[test]
    fn a_spell_becomes_steps() {
        // Arrange
        let roll = |kind, types: Vec<DamageType>, count| CastRollDto {
            kind,
            types,
            dice: dice(2),
            count,
        };
        let one = |rolls| SpellEffect {
            rolls,
            ..SpellEffect::default()
        };
        let save = CastSaveDto {
            abilities: vec![Ability::Strength, Ability::Dexterity],
            dc: 13,
            half: false,
        };
        let damage = |types, count| roll(SpellRollKindDto::Damage, types, count);
        let steps = |effect: &SpellEffect, ability| {
            let effect = spell("Test", effect, ability).expect("it does something");
            assert!(effect.qualities.contains(&AttackQuality::Magical));
            let steps = effect.steps.into_iter();
            let steps = steps.map(|step| (step.check, step.amounts));
            steps.collect::<Vec<_>>()
        };
        let amount = |kind, damage_type| EffectAmount {
            kind,
            damage_type,
            dice: dice(2),
        };
        let hurt = |damage_type| amount(AmountKind::Damage, damage_type);
        let hit = EffectCheck::Attack {
            kind: AttackKind::Spell,
            bonus: 5,
            ammunition: None,
        };
        let against = |ability| EffectCheck::Save {
            ability,
            dc: 13,
            half: false,
        };
        let (piercing, cold) = (Some(DamageType::Piercing), Some(DamageType::Cold));

        // Act and assert
        let knife = SpellEffect {
            attack: Some(CastAttackDto {
                ranged: true,
                bonus: 5,
            }),
            save: Some(save.clone()),
            rolls: vec![
                damage(vec![DamageType::Piercing], 1),
                damage(vec![DamageType::Cold], 1),
            ],
            higher: None,
        };
        assert_eq!(
            steps(&knife, Some(Ability::Dexterity)),
            [
                (hit, vec![hurt(piercing)]),
                (against(Ability::Dexterity), vec![hurt(cold)]),
            ]
        );
        let rays = SpellEffect {
            save: None,
            ..knife.clone()
        };
        assert_eq!(
            steps(&rays, None),
            [(hit, vec![hurt(piercing), hurt(cold)])]
        );
        let hold = SpellEffect {
            save: Some(save),
            ..SpellEffect::default()
        };
        assert_eq!(
            steps(&hold, Some(Ability::Wisdom)),
            [(against(Ability::Strength), Vec::new())]
        );
        let missiles = one(vec![damage(vec![DamageType::Cold, DamageType::Fire], 3)]);
        assert_eq!(
            steps(&missiles, None),
            [(EffectCheck::None { each: true }, vec![hurt(None)])]
        );
        let cure = one(vec![
            roll(SpellRollKindDto::Healing, Vec::new(), 1),
            roll(SpellRollKindDto::TempHp, Vec::new(), 1),
        ]);
        let amounts = vec![
            amount(AmountKind::Healing, None),
            amount(AmountKind::TempHp, None),
        ];
        assert_eq!(
            steps(&cure, None),
            [(EffectCheck::None { each: false }, amounts)]
        );
        let sleep = one(vec![roll(SpellRollKindDto::Affected, Vec::new(), 1)]);
        assert_eq!(spell("Sleep", &sleep, None), None);
    }

    #[test]
    fn a_spell_with_everything_has_no_problem() {
        let ready = plan(vec![slot(1, 1)]);
        let mut focused = with_material(ready.clone(), None);
        focused.focus = Some(InventoryEntryId::new());
        let dear = with_material(ready.clone(), Some(300));
        let mut cantrip = plan(Vec::new());
        cantrip.level = Some(0);

        let none = Vec::<String>::new();
        assert_eq!(problems(&ready, usual_payment(&ready), None), none);
        assert_eq!(problems(&focused, usual_payment(&focused), None), none);
        let diamond = Some(InventoryEntryId::new());
        assert_eq!(problems(&dear, usual_payment(&dear), diamond), none);
        assert_eq!(problems(&cantrip, usual_payment(&cantrip), None), none);
        assert_eq!(problems(&ready, Payment::Free, None), none);
    }

    #[test]
    fn each_thing_that_is_missing_is_named() {
        let mut spent = with_material(plan(vec![slot(1, 0)]), None);
        spent.hindered_by = vec!["Stunned".to_owned(), "Silence".to_owned()];
        let dear = with_material(plan(Vec::new()), Some(300));

        assert_eq!(
            problems(&spent, usual_payment(&spent), None),
            [
                "No slot of this level is left.",
                "No component pouch or focus is at hand for the material.",
                "In the way: Stunned, Silence.",
            ]
        );
        assert_eq!(
            problems(&dear, usual_payment(&dear), None),
            [
                "The sheet has no slot for this spell.",
                "The material is not chosen from the inventory.",
            ]
        );
    }

    #[test]
    fn the_command_takes_only_what_the_spell_asks_for() {
        let cheap = with_material(plan(vec![slot(1, 1)]), None);
        let dear = with_material(plan(vec![slot(1, 1)]), Some(300));
        let item = Some(InventoryEntryId::new());
        let of = |plan: &CastPlanDto, payment| {
            let (entity, spell) = (EntityId::new(), SpellEntryId::new());
            match cast_command(entity, spell, plan, payment, item, false) {
                CommandDto::CastSpell {
                    slot,
                    material,
                    expected_rev,
                    ..
                } => (slot, material, expected_rev),
                other => panic!("expected a cast, got {other:?}"),
            }
        };

        assert_eq!(
            of(&cheap, usual_payment(&cheap)),
            (Some(slot(1, 1).slot), None, Some(4))
        );
        assert_eq!(of(&dear, Payment::Ritual), (None, item, Some(4)));
    }
}
