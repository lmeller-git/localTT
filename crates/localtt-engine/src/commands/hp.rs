//! Hit points: the provisional arithmetic (RFC-0001 2.2) and, from the U3
//! implement phase, the hp command effects (see `docs/engine.md` section 2).

use localtt_core::types::{
    AnyEntity,
    CampaignTime,
    DeathSaves,
    EntityId,
    EntityKind,
    FeedPayload,
    LifeState,
    StatblockEntity,
};

use super::{
    CommandEnv,
    Transition,
    cap_feed,
    casting::take_concentration,
    load_creature,
    notes_of,
    one_upsert,
    stamp,
    stamped_with_feed,
    statuses,
};
use crate::{
    error::{EngineError, Warning, WarningCode},
    rules::hp_maximum,
    state::WorkingSet,
};

/// Applies `amount` damage: temp HP absorbs first, then current, which stops at
/// zero. Hit points that somebody wrote below zero stay where they are. The
/// arithmetic saturates at the `i32` bounds rather than panicking in debug builds
/// or wrapping in release.
#[inline]
pub(crate) fn apply_damage(entity: &mut StatblockEntity, amount: i32) {
    let hp = &mut entity.body.hp;
    let absorbed = amount.min(hp.temp);
    hp.temp = hp.temp.saturating_sub(absorbed);
    let left = hp.current.saturating_sub(amount.saturating_sub(absorbed));
    hp.current = left.max(hp.current.min(0));
}

/// Applies `amount` damage and what it does to a creature's life: a fresh
/// tally when it drops, a failed death save when it was already down, and
/// death when the overflow reaches `maximum`, its hit point maximum at the moment.
/// Returns the overflow: the damage for which no hit points were left.
fn injure(entity: &mut StatblockEntity, amount: i32, maximum: i32) -> i32 {
    let before = LifeState::of(entity.kind(), entity.body.hp, entity.body.death_saves);
    let overflow = amount
        .saturating_sub(entity.body.hp.temp)
        .saturating_sub(entity.body.hp.current.max(0))
        .max(0);
    apply_damage(entity, amount);
    if entity.body.hp.current > 0 || entity.kind() != EntityKind::Pc {
        return overflow;
    }
    let saves = &mut entity.body.death_saves;
    if before == LifeState::Up || before == LifeState::Stable {
        *saves = DeathSaves::default();
    }
    if overflow > 0 && overflow >= maximum {
        saves.failures = 3;
    } else if overflow > 0 && before != LifeState::Up {
        saves.failures = saves.failures.saturating_add(1).min(3);
    }
    overflow
}

/// Heals `amount`; healing does not restore temp HP. A creature that is down
/// heals from zero, whatever its overflow, and gets up with its death saves
/// cleared. Saturates at the `i32` bounds before clamping to `maximum`, its hit
/// point maximum at the moment.
#[inline]
pub(crate) fn heal(entity: &mut StatblockEntity, amount: i32, maximum: i32) {
    if amount <= 0 {
        return;
    }
    let hp = &mut entity.body.hp;
    hp.current = hp.current.max(0).saturating_add(amount).min(maximum);
    if hp.current > 0 {
        entity.body.death_saves = DeathSaves::default();
    }
}

/// Sets temp HP; non-stacking (keeps the higher value).
#[inline]
pub(crate) fn set_temp_hp(entity: &mut StatblockEntity, amount: i32) {
    let hp = &mut entity.body.hp;
    hp.temp = hp.temp.max(amount);
}

/// Lowers the hit points of a changed creature to a maximum that has fallen,
/// for whatever reason. `before` is how it was at `old`. Hit points that were
/// above the maximum already stay where somebody wrote them.
pub(super) fn follow_maximum(
    before: &StatblockEntity,
    old: CampaignTime,
    entity: &mut StatblockEntity,
    now: CampaignTime,
) {
    let was = hp_maximum(before, old);
    let is = hp_maximum(entity, now);
    let hp = &mut entity.body.hp;
    if hp.current > is && (is < was || before.body.hp.current <= was) {
        hp.current = is;
    }
}

/// The `ApplyDamage` command (5.4): the prelude runs first, then the
/// arithmetic; damage for which no hit points were left warns.
/// Real damage to a concentrating entity appends the concentration-save hint,
/// and ends the concentration when it drops the entity to 0 hit points (see
/// `docs/engine.md` section 4).
pub(super) fn apply_damage_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    amount: i32,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_creature(state, entity, expected_rev)?;
    // The prelude runs before request validation (5.4): a missing target is
    // `NotFound` even when the amount is also negative.
    if amount < 0 {
        return Err(EngineError::Malformed {
            reason: format!("damage amount {amount} is negative"),
        });
    }
    let clock_s = state.campaign().time_of(entity);
    let blow = take_damage(&mut statblock, amount, clock_s);
    let now = env.now();
    let entries = notes_of(state, &statblock, now, blow.payloads.into_iter());
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, entries);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        blow.warnings,
    ))
}

/// What a hit leads to besides the lost hit points.
#[derive(Default)]
pub(super) struct Blow {
    pub(super) warnings: Vec<Warning>,
    /// What its owner should know, such as the save for concentration.
    pub(super) payloads: Vec<FeedPayload>,
}

/// Hurts a creature at the clock time `clock_s`, with everything that follows
/// for its life and its concentration.
pub(super) fn take_damage(
    statblock: &mut StatblockEntity,
    amount: i32,
    clock_s: CampaignTime,
) -> Blow {
    let maximum = hp_maximum(statblock, clock_s);
    let overflow = injure(statblock, amount, maximum);
    let mut warnings = Vec::new();
    if overflow > 0 {
        warnings.push(Warning {
            code: WarningCode::NegativeHp,
            message: format!("{} took more damage than it had hit points", statblock.name),
            entity: Some(statblock.id),
            element: None,
        });
    }
    let concentrating = amount > 0 && statuses::has_active_concentration(statblock, clock_s);
    let payloads = if !concentrating {
        Vec::new()
    } else if statblock.body.hp.current <= 0 {
        take_concentration(statblock)
            .into_iter()
            .map(|name| FeedPayload::ConcentrationEnded { name })
            .collect()
    } else {
        vec![FeedPayload::Hint {
            text: format!("Concentration: CON save DC {}", (amount / 2).max(10)),
        }]
    };
    Blow { warnings, payloads }
}

/// The `Heal` command (5.4): clamping at max is not an error and temp HP is
/// untouched.
pub(super) fn heal_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    amount: i32,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_creature(state, entity, expected_rev)?;
    if amount < 0 {
        return Err(EngineError::Malformed {
            reason: format!("healing amount {amount} is negative"),
        });
    }
    let maximum = hp_maximum(&statblock, state.campaign().time_of(entity));
    heal(&mut statblock, amount, maximum);
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `SetTempHp` command (5.4): non-stacking; a lower amount keeps the
/// higher existing value.
pub(super) fn set_temp_hp_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    amount: i32,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_creature(state, entity, expected_rev)?;
    if amount < 0 {
        return Err(EngineError::Malformed {
            reason: format!("temp hit points {amount} are negative"),
        });
    }
    set_temp_hp(&mut statblock, amount);
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `SetDeathSaves` command (5.4): replaces the tally; a field above 3 is
/// `Malformed`.
pub(super) fn set_death_saves_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    value: DeathSaves,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_creature(state, entity, expected_rev)?;
    if value.successes > 3 || value.failures > 3 {
        return Err(EngineError::Malformed {
            reason: format!(
                "death saves go up to 3, got {} successes and {} failures",
                value.successes, value.failures
            ),
        });
    }
    statblock.body.death_saves = value;
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{Abilities, PlayerId},
    };

    use super::*;

    fn creature(kind: EntityKind, current: i32, saves: (u8, u8)) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder
            .abilities(Abilities::all(10))
            .hp(20, current)
            .death_saves(saves.0, saves.1);
        builder
            .build_entity(kind, EntityId::new(), "Borin", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn life(entity: &StatblockEntity) -> LifeState {
        LifeState::of(entity.kind(), entity.body.hp, entity.body.death_saves)
    }

    fn tally(entity: &StatblockEntity) -> (u8, u8) {
        let saves = entity.body.death_saves;
        (saves.successes, saves.failures)
    }

    #[test]
    fn damage_moves_a_character_through_dying_to_death() {
        for (current, saves, amount, expected, state) in [
            // Dropping starts a fresh tally.
            (5, (2, 2), 5, (0, 0), LifeState::Dying),
            // A hit while down is a failed save.
            (0, (1, 1), 3, (1, 2), LifeState::Dying),
            (0, (1, 2), 3, (1, 3), LifeState::Dead),
            // A hit on a stable character starts the dying over.
            (0, (3, 1), 3, (0, 1), LifeState::Dying),
            // An overflow of the maximum kills outright.
            (5, (0, 0), 24, (0, 0), LifeState::Dying),
            (5, (0, 0), 25, (0, 3), LifeState::Dead),
            // No damage, no change.
            (0, (1, 1), 0, (1, 1), LifeState::Dying),
            (9, (0, 0), 3, (0, 0), LifeState::Up),
        ] {
            let mut entity = creature(EntityKind::Pc, current, saves);
            let maximum = entity.body.hp.max;
            injure(&mut entity, amount, maximum);
            assert_eq!(tally(&entity), expected, "{amount} at {current} {saves:?}");
            assert_eq!(life(&entity), state, "{amount} at {current} {saves:?}");
        }
    }

    #[test]
    fn damage_stops_at_zero_and_tells_the_rest() {
        for (current, temp, amount, left, overflow) in [
            (5, 0, 12, 0, 7),
            (5, 4, 12, 0, 3),
            (5, 0, 5, 0, 0),
            (5, 0, 3, 2, 0),
            (0, 0, 3, 0, 3),
            (0, 5, 3, 0, 0),
            (5, 0, i32::MAX, 0, i32::MAX - 5),
            // Somebody wrote it down like this.
            (-4, 0, 3, -4, 3),
        ] {
            for kind in [EntityKind::Pc, EntityKind::Monster] {
                let mut entity = creature(kind, current, (0, 0));
                entity.body.hp.temp = temp;
                assert_eq!(
                    injure(&mut entity, amount, 20),
                    overflow,
                    "{amount} at {current}"
                );
                assert_eq!(entity.body.hp.current, left, "{amount} at {current}");
            }
        }
    }

    #[test]
    fn temporary_hit_points_spare_a_downed_character() {
        let mut entity = creature(EntityKind::Pc, 0, (1, 1));
        entity.body.hp.temp = 5;
        injure(&mut entity, 5, 20);
        assert_eq!(tally(&entity), (1, 1));
    }

    #[test]
    fn a_monster_dies_without_death_saves() {
        let mut entity = creature(EntityKind::Monster, 3, (0, 0));
        injure(&mut entity, 40, 20);
        assert_eq!(tally(&entity), (0, 0));
        assert_eq!(life(&entity), LifeState::Dead);
    }

    #[test]
    fn healing_gets_a_downed_character_up_with_a_clean_tally() {
        let mut entity = creature(EntityKind::Pc, -10, (1, 2));
        heal(&mut entity, 5, 20);
        assert_eq!(entity.body.hp.current, 5);
        assert_eq!(tally(&entity), (0, 0));

        let mut entity = creature(EntityKind::Pc, -10, (1, 2));
        heal(&mut entity, 0, 20);
        assert_eq!(entity.body.hp.current, -10);
        assert_eq!(tally(&entity), (1, 2));
    }
}
