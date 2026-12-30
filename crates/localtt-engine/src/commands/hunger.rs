//! Going without food (see `docs/engine.md` section 3.8): the days are a tally
//! on the sheet, and too many of them exhaust.

use localtt_core::{
    tally::Tally,
    types::{
        Ability,
        CampaignTime,
        KnownStat,
        OverrideValue,
        StatKey,
        StatblockEntity,
        Status,
        StatusDuration,
        StatusKind,
    },
};

use super::CommandEnv;
use crate::{
    content::{ReferenceSource, materialize_content},
    error::EngineError,
    rules::{self, RulesContext},
};

/// The most levels of exhaustion.
pub(super) const DEADLY: u8 = 6;

/// A creature that had nothing to eat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hunger {
    /// Days without food, with this one.
    days: u32,
    /// How many of them it can bear; `None` for a creature that cannot be
    /// exhausted.
    bearable: Option<u32>,
}

impl Hunger {
    /// Counts another day without food on the sheet.
    ///
    /// # Errors
    ///
    /// [`EngineError::Content`] when the reference source fails.
    pub(super) fn another_day(
        statblock: &mut StatblockEntity,
        now: CampaignTime,
        env: &mut dyn CommandEnv,
    ) -> Result<Self, EngineError> {
        let bearable = bearable_days(statblock, now, env.reference())?;
        let statuses = &mut statblock.body.statuses;
        let days = Tally::WithoutFood.of(statuses).saturating_add(1);
        let name = Tally::WithoutFood.name(days);
        let kept = statuses
            .iter_mut()
            .find(|status| Tally::WithoutFood.read(status).is_some());
        if let Some(status) = kept {
            status.name = name;
        } else {
            statuses.push(Status {
                id: env.new_id(),
                kind: StatusKind::Effect,
                name,
                reference: None,
                text: Some(
                    "3 days and the Constitution modifier are bearable, but at least one. \
                     Every day after that is a level of exhaustion."
                        .to_owned(),
                ),
                started_at: now,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            });
        }
        Ok(Self { days, bearable })
    }

    /// Whether the day costs a level of exhaustion.
    pub(super) fn starves(self) -> bool {
        self.bearable.is_some_and(|bearable| self.days > bearable)
    }

    /// The line for the feed. It is written before the rest changes `eater`.
    pub(super) fn text(self, eater: &StatblockEntity) -> String {
        let Self { days, bearable } = self;
        let name = &eater.name;
        let exhaustion = eater.body.exhaustion;
        let count = if days == 1 { "day" } else { "days" };
        if self.starves() {
            let level = exhaustion.saturating_add(1).min(DEADLY);
            return format!("{name} starves: {days} {count} without food, now exhaustion {level}");
        }
        let stays = if exhaustion > 0 {
            " and stays exhausted"
        } else {
            ""
        };
        let bearable = bearable.map_or_else(
            || "cannot be exhausted".to_owned(),
            |bearable| format!("{bearable} bearable"),
        );
        format!("{name} has no rations to eat{stays}: {days} {count} without food, {bearable}")
    }
}

/// Forgets the days without food, because the creature ate.
pub(super) fn end(statblock: &mut StatblockEntity) {
    let statuses = &mut statblock.body.statuses;
    statuses.retain(|status| Tally::WithoutFood.read(status).is_none());
}

/// How many days without food do no harm: three and the Constitution modifier
/// of the sheet, but at least one. `None` when exhaustion does not harm it.
fn bearable_days(
    statblock: &StatblockEntity,
    now: CampaignTime,
    reference: &dyn ReferenceSource,
) -> Result<Option<u32>, EngineError> {
    let content = materialize_content(statblock, reference)?;
    let context = RulesContext {
        now,
        content: &content,
    };
    let sheet = rules::derive(statblock, &context);
    if sheet.defences.iter().any(|it| it.wards_off("exhaustion")) {
        return Ok(None);
    }
    let key = StatKey::Known(KnownStat::AbilityModifier(Ability::Constitution));
    let modifier = match sheet.values.get(&key).and_then(|it| it.effective.as_ref()) {
        Some(OverrideValue::Int(modifier)) => *modifier,
        Some(OverrideValue::Bool(_) | OverrideValue::Text(_)) | None => 0,
    };
    let days = 3_i32.saturating_add(modifier).max(1);
    Ok(Some(days.unsigned_abs()))
}
