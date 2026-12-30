//! A leg of travel (see `docs/engine.md` section 3.13): time passes, and
//! whoever marches for too long owes saves against exhaustion.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::{
    tally::Tally,
    types::{
        Ability,
        Audience,
        CampaignTime,
        EffectCheck,
        EffectStep,
        EntityId,
        PendingEffect,
        PlayerId,
        RestKind,
        StatblockEntity,
        Status,
        StatusDuration,
        StatusKind,
    },
};

use super::{CommandEnv, Transition, clock, effects, groups, hunger::DEADLY, load_creature};
use crate::{
    content::{ReferenceSource, materialize_content},
    error::EngineError,
    rules::{self, RulesContext},
    state::WorkingSet,
};

const HOUR: i64 = 3600;

/// The most hours of one leg: longer than a day has a night in it.
const LONGEST: u32 = 24;

/// The DC of a forced march before the hours are added.
const BASE_DC: u32 = 10;

/// The fields of one [`super::Command::Travel`].
#[derive(Clone, Copy)]
pub(super) struct Leg<'a> {
    pub(super) entities: &'a [EntityId],
    pub(super) hours: u32,
    pub(super) saves: Option<u32>,
}

/// The `Travel` command: the clock moves once, with everything that brings, and
/// the saves for the hours past the eighth wait for whoever walked, all in one
/// transition.
pub(super) fn travel_command(
    state: &dyn WorkingSet,
    leg: Leg<'_>,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let Leg {
        entities,
        hours,
        saves,
    } = leg;
    if !(1..=LONGEST).contains(&hours) {
        return Err(malformed(format!(
            "a leg of travel takes 1 to {LONGEST} hours, got {hours}"
        )));
    }
    if saves.is_some_and(|saves| saves > hours) {
        return Err(malformed(format!(
            "{hours} hours of travel have at most {hours} saves"
        )));
    }
    let travellers = entities
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|entity| {
            groups::require_playing(state.campaign(), entity)?;
            Ok((entity, load_creature(state, entity, None)?))
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    let old = state.campaign().clock.now_s;
    let to = old
        .seconds()
        .checked_add(i64::from(hours) * HOUR)
        .map(CampaignTime::from_seconds)
        .ok_or_else(|| malformed("the journey leaves the campaign time".to_owned()))?;
    let mut moved = clock::clock_move(state, old, to, env.reference())?
        .expect("a positive advance always moves the clock");
    let mut marches = BTreeMap::<March, Vec<EntityId>>::new();
    for (entity, stored) in travellers {
        let mut document = moved.touched.remove(&entity).unwrap_or(stored);
        let march = March::of(&document, leg);
        if march.saves > 0 && can_tire(&document, to, env.reference())? {
            marches.entry(march).or_default().push(entity);
        }
        if saves != Some(0) {
            count_hours(&mut document, hours, old, env);
        }
        moved.touched.insert(entity, document);
    }
    for (march, marchers) in marches {
        let by = effects::require_actor(actor)?;
        for marchers in marchers.chunks(effects::MAX_TARGETS) {
            effects::wait(&mut moved.campaign, march.effect(by, marchers, env))?;
        }
    }
    Ok(clock::finish(state, moved, env))
}

/// The saves of one creature on one leg.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct March {
    /// Hours past the eighth that it already had behind it.
    behind: u32,
    /// How many it has to make, one for each of the last hours.
    saves: u32,
}

impl March {
    fn of(traveller: &StatblockEntity, leg: Leg<'_>) -> Self {
        let travelled = Tally::Travelled.of(&traveller.body.statuses);
        Self {
            behind: Tally::forced_hours(0, travelled),
            saves: leg
                .saves
                .unwrap_or_else(|| Tally::forced_hours(travelled, leg.hours)),
        }
    }

    /// The saves of `marchers`. Every hour is a step of its own, so that a level
    /// of exhaustion already counts for the next one.
    fn effect(
        self,
        by: PlayerId,
        marchers: &[EntityId],
        env: &mut dyn CommandEnv,
    ) -> PendingEffect {
        let hour = |hour: u32| {
            let dc = BASE_DC.saturating_add(self.behind).saturating_add(hour);
            EffectStep {
                check: EffectCheck::Save {
                    ability: Ability::Constitution,
                    dc: i32::try_from(dc).unwrap_or(i32::MAX),
                    half: false,
                },
                amounts: Vec::new(),
                exhaustion: 1,
                everybody: true,
            }
        };
        PendingEffect {
            id: env.new_id(),
            by,
            entity: None,
            name: "Forced march".to_owned(),
            qualities: BTreeSet::new(),
            audience: Audience::RollerAndDm,
            step: hour(1),
            further: (2..=self.saves).map(hour).collect(),
            shared: None,
            targets: effects::entries(marchers, env),
        }
    }
}

/// Whether another level of exhaustion could harm the creature at `now`.
fn can_tire(
    traveller: &StatblockEntity,
    now: CampaignTime,
    reference: &dyn ReferenceSource,
) -> Result<bool, EngineError> {
    if traveller.body.exhaustion >= DEADLY {
        return Ok(false);
    }
    let content = materialize_content(traveller, reference)?;
    let context = RulesContext {
        now,
        content: &content,
    };
    Ok(rules::immunity_to(traveller, "exhaustion", &context).is_none())
}

/// Adds `hours` to what the creature has travelled since its last long rest,
/// which ends the count.
fn count_hours(
    traveller: &mut StatblockEntity,
    hours: u32,
    start: CampaignTime,
    env: &mut dyn CommandEnv,
) {
    let statuses = &mut traveller.body.statuses;
    let travelled = Tally::Travelled.of(statuses).saturating_add(hours);
    let name = Tally::Travelled.name(travelled);
    let kept = statuses
        .iter_mut()
        .find(|status| Tally::Travelled.read(status).is_some());
    if let Some(status) = kept {
        status.name = name;
        return;
    }
    statuses.push(Status {
        id: env.new_id(),
        kind: StatusKind::Effect,
        name,
        reference: None,
        text: Some(
            "Past 8 hours without a long rest, every hour takes a Constitution save \
             against exhaustion."
                .to_owned(),
        ),
        started_at: start,
        duration: StatusDuration::UntilRest {
            rest: RestKind::Long,
        },
        source: None,
        modifiers: Vec::new(),
    });
}

fn malformed(reason: String) -> EngineError {
    EngineError::Malformed { reason }
}
