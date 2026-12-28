//! Rest bookkeeping (see `docs/engine.md` section 3.8): short and long rests are
//! pure effects over a statblock plus the optional clock move.
//!
//! The rest target is always rewritten (a rest is an explicit checkpoint), and
//! a target that is also dawn-refilled is merged into a single new revision.

use std::collections::BTreeSet;

use localtt_core::types::{
    AnyEntity,
    CampaignTime,
    DeathSaves,
    EntityId,
    Recharge,
    ResourceKind,
    RestKind,
    StatblockEntity,
    StatusDuration,
};

use super::{
    CommandEnv,
    Transition,
    clock::{self, Note},
    consumption::{self, Meal},
    load_statblock,
    maxima::{Maxima, no_maximum},
    one_upsert,
    stamp,
};
use crate::{
    error::{EngineError, Warning},
    rules::hp_maximum,
    state::WorkingSet,
};

/// The `ShortRest` command (5.3): refills `Recharge::Short` resources and
/// clears `UntilRest { rest: Short }` statuses.
pub(super) fn short_rest_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    advance_seconds: Option<i64>,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    rest_command(
        state,
        RestCommand {
            entity,
            rest: RestKind::Short,
            advance_seconds,
            expected_rev,
        },
        env,
    )
}

/// The `LongRest` command (5.3): short plus `Recharge::Long` refills,
/// `UntilRest { rest: Long }` clears, and the long-rest recovery
/// (hit points, death saves, one exhaustion level).
pub(super) fn long_rest_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    advance_seconds: Option<i64>,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    rest_command(
        state,
        RestCommand {
            entity,
            rest: RestKind::Long,
            advance_seconds,
            expected_rev,
        },
        env,
    )
}

/// The fields of one [`super::Command::Rest`].
pub(super) struct TableRest<'a> {
    pub(super) rest: RestKind,
    pub(super) entities: &'a [EntityId],
    pub(super) advance_seconds: i64,
    pub(super) rations: bool,
}

/// The `Rest` command: the clock moves once, with everything that brings, and
/// then the rest effect lands on each creature named, all in one transition.
/// On a long rest the characters eat, if the command says so.
pub(super) fn table_rest_command(
    state: &dyn WorkingSet,
    table: &TableRest<'_>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let TableRest {
        rest,
        entities,
        advance_seconds,
        rations,
    } = *table;
    if advance_seconds <= 0 {
        return Err(EngineError::Malformed {
            reason: format!("a rest takes time, got {advance_seconds} seconds"),
        });
    }
    let resting = entities
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|entity| Ok((entity, load_statblock(state, entity, None)?)))
        .collect::<Result<Vec<_>, EngineError>>()?;
    let old = state.campaign().clock.now_s;
    let to = after_rest(old, advance_seconds)?;
    let mut moved = clock::clock_move(state, old, to, env.reference())?
        .expect("a positive advance always moves the clock");
    for (entity, stored) in resting {
        let mut document = moved.touched.remove(&entity).unwrap_or(stored);
        let maxima = Maxima::read(&document, to, env.reference())?;
        let mut hungry = false;
        if rations && rest == RestKind::Long {
            let meal = consumption::eat(&mut document);
            hungry = meal == Some(Meal::Nothing);
            moved.notes.extend(meal.map(|meal| Note {
                owner: document.owner,
                entity,
                text: meal.text(&document),
            }));
        }
        let resting = Resting {
            rest,
            until: to,
            hungry,
        };
        rest_effect(&mut document, resting, &maxima, &mut moved.warnings);
        moved.touched.insert(entity, document);
    }
    Ok(clock::finish(state, moved, env))
}

/// The instant a rest of `seconds` ends.
fn after_rest(from: CampaignTime, seconds: i64) -> Result<CampaignTime, EngineError> {
    from.seconds()
        .checked_add(seconds)
        .map(CampaignTime::from_seconds)
        .ok_or_else(|| EngineError::Malformed {
            reason: format!("rest advance {seconds} overflows campaign time"),
        })
}

/// The shared arguments of the two rest commands.
struct RestCommand {
    entity: EntityId,
    rest: RestKind,
    advance_seconds: Option<i64>,
    expected_rev: Option<u64>,
}

/// The shared `ShortRest` / `LongRest` command (5.3): the prelude runs first,
/// then the optional clock move through the same machinery as 5.2/5.3, then
/// the rest effect merged into the target's single new revision.
fn rest_command(
    state: &dyn WorkingSet,
    command: RestCommand,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let RestCommand {
        entity,
        rest,
        advance_seconds,
        expected_rev,
    } = command;
    let target = load_statblock(state, entity, expected_rev)?;
    if advance_seconds.is_some_and(|seconds| seconds < 0) {
        return Err(EngineError::Malformed {
            reason: format!("rest advance {advance_seconds:?} is negative"),
        });
    }
    let old = state.campaign().clock.now_s;
    let to = match advance_seconds {
        Some(seconds) if seconds > 0 => after_rest(old, seconds)?,
        Some(_) | None => old,
    };
    let resting = Resting {
        rest,
        until: to,
        hungry: false,
    };
    match clock::clock_move(state, old, to, env.reference())? {
        Some(mut moved) => {
            let mut document = moved.touched.remove(&entity).unwrap_or(target);
            let maxima = Maxima::read(&document, to, env.reference())?;
            rest_effect(&mut document, resting, &maxima, &mut moved.warnings);
            moved.touched.insert(entity, document);
            Ok(clock::finish(state, moved, env))
        }
        None => {
            let mut document = target;
            let mut warnings = Vec::new();
            let maxima = Maxima::read(&document, to, env.reference())?;
            rest_effect(&mut document, resting, &maxima, &mut warnings);
            let mut document = AnyEntity::from(document);
            stamp(&mut document, env.now());
            Ok(one_upsert(document, warnings))
        }
    }
}

/// How one creature rests.
#[derive(Clone, Copy)]
struct Resting {
    rest: RestKind,
    /// When the rest is over.
    until: CampaignTime,
    /// Whether it had to go without food, which keeps the exhaustion.
    hungry: bool,
}

/// Applies one rest to one document (5.3): refills by recharge class and
/// clears the covered `UntilRest` statuses. A long rest additionally recovers
/// hit points up to the maximum at the moment (temporary hit points are
/// untouched), death saves and one exhaustion level (see `docs/engine.md` section 3), and
/// regains hit dice (see `docs/engine.md` section 3.8).
fn rest_effect(
    statblock: &mut StatblockEntity,
    resting: Resting,
    maxima: &Maxima,
    warnings: &mut Vec<Warning>,
) {
    let Resting {
        rest,
        until,
        hungry,
    } = resting;
    statblock.body.statuses.retain(|status| {
        let StatusDuration::UntilRest { rest: attached } = &status.duration else {
            return true;
        };
        !covers(rest, *attached)
    });
    clock::refill_resources(statblock, Recharge::Short, maxima, warnings);
    if rest == RestKind::Long {
        clock::refill_resources(statblock, Recharge::Long, maxima, warnings);
        if !hungry {
            statblock.body.exhaustion = statblock.body.exhaustion.saturating_sub(1);
        }
        // What lowered the maximum until this rest is gone by now.
        statblock.body.hp.current = hp_maximum(statblock, until);
        statblock.body.death_saves = DeathSaves::default();
        regain_hit_dice(statblock, maxima, warnings);
    }
}

/// Long-rest hit-dice regain (see `docs/engine.md` section 3.8): `max(1, max / 2)` dice back,
/// clamped to `max`; a maximum without a value is skipped and warns
/// `FormulaUnevaluated` like every other refill (OQ-2).
fn regain_hit_dice(statblock: &mut StatblockEntity, maxima: &Maxima, warnings: &mut Vec<Warning>) {
    let id = statblock.id;
    for resource in &mut statblock.body.resources {
        if !matches!(resource.kind, ResourceKind::HitDie { .. }) {
            continue;
        }
        match maxima.of(resource) {
            Some(max) => {
                let regain = (max / 2).max(1);
                resource.current = resource.current.saturating_add(regain).min(max);
            }
            None => warnings.push(no_maximum(id, resource, "regained nothing")),
        }
    }
}

/// A long rest includes a short rest (5.3): short clears only `Short`,
/// long clears both.
fn covers(rest: RestKind, attached: RestKind) -> bool {
    match rest {
        RestKind::Short => attached == RestKind::Short,
        RestKind::Long => true,
    }
}
