//! A leg of travel (see `docs/engine.md` section 3.13): time passes, and
//! whoever marches for too long can get exhausted.

use std::collections::BTreeSet;

use localtt_core::{
    tally::Tally,
    types::{
        Ability,
        Audience,
        CampaignTime,
        DiceExpr,
        EntityId,
        FeedPayload,
        KnownStat,
        RestKind,
        Roll,
        RollContext,
        RollKind,
        StatKey,
        StatblockEntity,
        Status,
        StatusDuration,
        StatusKind,
    },
};

use super::{
    CommandEnv,
    Transition,
    clock::{self, Note},
    groups,
    hunger::DEADLY,
    load_creature,
};
use crate::{
    content::materialize_content,
    dice,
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
/// then each creature named saves for its hours past the eighth, all in one
/// transition.
pub(super) fn travel_command(
    state: &dyn WorkingSet,
    leg: Leg<'_>,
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
    let to = hours_before(old, -i64::from(hours))?;
    let mut moved = clock::clock_move(state, old, to, env.reference())?
        .expect("a positive advance always moves the clock");
    for (entity, stored) in travellers {
        let mut document = moved.touched.remove(&entity).unwrap_or(stored);
        let march = March::of(&document, leg);
        moved.notes.extend(march.endure(&mut document, to, env)?);
        if saves != Some(0) {
            count_hours(&mut document, hours, old, env);
        }
        moved.touched.insert(entity, document);
    }
    Ok(clock::finish(state, moved, env))
}

/// The saves of one creature on one leg.
struct March {
    /// How many it has to make, one for each of the last hours.
    saves: u32,
    /// Hours past the eighth that it already had behind it.
    behind: u32,
}

impl March {
    fn of(traveller: &StatblockEntity, leg: Leg<'_>) -> Self {
        let travelled = Tally::Travelled.of(&traveller.body.statuses);
        Self {
            saves: leg
                .saves
                .unwrap_or_else(|| Tally::forced_hours(travelled, leg.hours)),
            behind: Tally::forced_hours(0, travelled),
        }
    }

    /// Rolls the saves in order, so that a level of exhaustion already counts
    /// for the next one, and gives the lines for the feed.
    fn endure(
        &self,
        traveller: &mut StatblockEntity,
        end: CampaignTime,
        env: &mut dyn CommandEnv,
    ) -> Result<Vec<Note>, EngineError> {
        if self.saves == 0 {
            return Ok(Vec::new());
        }
        let content = materialize_content(traveller, env.reference())?;
        let context = RulesContext {
            now: end,
            content: &content,
        };
        if rules::immunity_to(traveller, "exhaustion", &context).is_some() {
            return Ok(Vec::new());
        }
        let stat = StatKey::Known(KnownStat::Save(Ability::Constitution));
        let before = traveller.body.exhaustion;
        let mut lines = Vec::new();
        for hour in 1..=self.saves {
            if traveller.body.exhaustion >= DEADLY {
                break;
            }
            let context = RulesContext {
                now: hours_before(end, i64::from(self.saves - hour))?,
                content: &content,
            };
            let parts = rules::roll_parts(traveller, &stat, &context)?;
            let die = DiceExpr::Roll {
                count: 1,
                sides: 20,
                keep: None,
            };
            let plan = dice::compose(die, &parts);
            dice::validate(&plan.expression)?;
            let result = env.roll(&plan)?;
            let past = self.behind.saturating_add(hour);
            let dc = i32::try_from(BASE_DC.saturating_add(past)).unwrap_or(i32::MAX);
            if result.total < dc {
                traveller.body.exhaustion += 1;
            }
            let roll = Roll {
                id: env.new_id(),
                roller: traveller.owner,
                entity: Some(traveller.id),
                ts: env.now(),
                expr: plan.expression,
                result,
                context: Some(RollContext {
                    kind: RollKind::Save,
                    stat: Some(stat.clone()),
                    target_dc: Some(dc),
                }),
                audience: Audience::RollerAndDm,
            };
            lines.push(FeedPayload::Roll { roll });
        }
        let level = traveller.body.exhaustion;
        if level > before {
            let name = &traveller.name;
            let text = format!("{name} is worn out by the march: exhaustion {level}");
            lines.push(FeedPayload::Hint { text });
        }
        let (owner, entity) = (traveller.owner, traveller.id);
        let note = |payload| Note {
            owner,
            entity,
            payload,
        };
        Ok(lines.into_iter().map(note).collect())
    }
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

/// The time `hours` before `end`; after it with a negative number.
fn hours_before(end: CampaignTime, hours: i64) -> Result<CampaignTime, EngineError> {
    end.seconds()
        .checked_sub(hours * HOUR)
        .map(CampaignTime::from_seconds)
        .ok_or_else(|| malformed("the journey leaves the campaign time".to_owned()))
}

fn malformed(reason: String) -> EngineError {
    EngineError::Malformed { reason }
}
