//! Attack lines of a sheet as effects on targets.

use std::collections::BTreeSet;

use localtt_core::types::{
    AttackEntry,
    AttackKind,
    AttackQuality,
    DiceExpr,
    Effect,
    EffectAmount,
    EffectCheck,
    EffectStep,
    EntityId,
    TurnPart,
};

use super::{damage_of, with_bonus, written_amounts};
use crate::{CommandDto, DerivedAttackDto, WeaponAttackKindDto};

/// A derived weapon line with `dice` for its damage: those of one hand or of
/// both.
#[must_use]
#[inline]
pub fn weapon(line: &DerivedAttackDto, dice: &DiceExpr) -> Effect {
    let dice = with_bonus(dice.clone(), line.damage_bonus);
    let check = EffectCheck::Attack {
        kind: match line.kind {
            WeaponAttackKindDto::Melee => AttackKind::Melee,
            WeaponAttackKindDto::Ranged => AttackKind::Ranged,
        },
        bonus: line.attack_bonus,
        ammunition: line.ammunition.as_ref().map(|found| found.entry),
    };
    let damage = vec![damage_of(dice, line.damage_type)];
    attack(line.name.clone(), check, damage, line.qualities.clone())
}

/// An attack line that somebody wrote; `None` without a bonus to hit.
#[must_use]
#[inline]
pub fn written_attack(line: &AttackEntry) -> Option<Effect> {
    let check = EffectCheck::Attack {
        kind: AttackKind::Melee,
        bonus: line.bonus?,
        ammunition: None,
    };
    let damage = written_amounts(&line.damage_text);
    let qualities = AttackQuality::named_in(&line.damage_text);
    Some(attack(line.name.clone(), check, damage, qualities))
}

fn attack(
    name: String,
    check: EffectCheck,
    amounts: Vec<EffectAmount>,
    qualities: BTreeSet<AttackQuality>,
) -> Effect {
    Effect {
        name,
        qualities,
        steps: vec![EffectStep::new(check, amounts)],
    }
}

/// Starts `effect` on `targets`. `spends` is what it takes of the turn in a
/// battle; `None` for the effect of a spell, which the cast has paid for.
#[must_use]
#[inline]
pub fn propose(
    entity: EntityId,
    effect: Effect,
    targets: Vec<EntityId>,
    spends: Option<TurnPart>,
) -> CommandDto {
    CommandDto::ProposeEffect {
        entity: Some(entity),
        effect,
        targets,
        audience: None,
        spends,
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ability, AttackEntryId, DamageType, InventoryEntryId};

    use super::*;
    use crate::{AmmunitionDto, RollHintDto, WeaponProficiencyDto, parse_dice};

    fn dice(notation: &str) -> DiceExpr {
        parse_dice(notation).expect("dice")
    }

    #[test]
    fn a_weapon_hits_and_deals_what_its_line_says() {
        // Arrange
        let arrows = InventoryEntryId::new();
        let mut line = DerivedAttackDto {
            entry: InventoryEntryId::new(),
            name: "Longsword".to_owned(),
            kind: WeaponAttackKindDto::Melee,
            ability: Ability::Strength,
            attack_bonus: 5,
            damage: dice("1d8"),
            damage_bonus: 3,
            versatile_damage: Some(dice("1d10")),
            damage_type: Some(DamageType::Slashing),
            range_ft: None,
            proficiency: WeaponProficiencyDto::default(),
            shield_in_the_way: false,
            ammunition: None,
            qualities: BTreeSet::from([AttackQuality::Silvered]),
            hint: RollHintDto::Normal,
            breakdown: Vec::new(),
        };

        // Act
        let sword = weapon(&line, &dice("1d10"));
        line.kind = WeaponAttackKindDto::Ranged;
        line.ammunition = Some(AmmunitionDto {
            entry: arrows,
            name: "Arrow".to_owned(),
            left: 3,
        });
        let bow = weapon(&line, &line.damage);

        // Assert
        let check = |kind, ammunition| EffectCheck::Attack {
            kind,
            bonus: 5,
            ammunition,
        };
        assert_eq!(sword.name, "Longsword");
        assert_eq!(sword.qualities, line.qualities);
        assert_eq!(sword.steps[0].check, check(AttackKind::Melee, None));
        let damage = damage_of(dice("1d10+3"), Some(DamageType::Slashing));
        assert_eq!(sword.steps[0].amounts, [damage]);
        assert_eq!(bow.steps[0].check, check(AttackKind::Ranged, Some(arrows)));
    }

    #[test]
    fn a_written_line_needs_a_bonus_to_hit() {
        let mut line = AttackEntry {
            id: AttackEntryId::new(),
            name: "Claws".to_owned(),
            bonus: Some(4),
            damage_text: "1d6+2 slashing".to_owned(),
            from_inventory: None,
        };

        let claws = written_attack(&line).expect("it has a bonus");
        line.bonus = None;

        let damage = damage_of(dice("1d6+2"), Some(DamageType::Slashing));
        assert_eq!(claws.steps[0].amounts, [damage]);
        assert_eq!(written_attack(&line), None);
    }

    #[test]
    fn an_effect_starts_from_its_creature() {
        let (entity, target) = (EntityId::new(), EntityId::new());
        let effect = Effect {
            name: "Claws".to_owned(),
            qualities: BTreeSet::new(),
            steps: Vec::new(),
        };

        let command = propose(entity, effect.clone(), vec![target], Some(TurnPart::Attack));

        assert!(matches!(
            command,
            CommandDto::ProposeEffect { entity: Some(from), effect: same, targets, audience: None, spends: Some(TurnPart::Attack) }
                if from == entity && same == effect && targets == [target]
        ));
    }
}
