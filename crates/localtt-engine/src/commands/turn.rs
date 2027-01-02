//! What a turn costs: attacks, actions, bonus actions and reactions (see
//! `docs/engine.md` section 2).
//!
//! It is bookkeeping and stops nobody: who acts without an action left gets a
//! warning, because the table may know something that the sheet does not.

use localtt_core::types::{
    AnyEntity,
    Campaign,
    CampaignTime,
    EntityId,
    Initiative,
    Tally,
    TurnPart,
};

use super::{CommandEnv, Event, Transition, campaign_change, groups};
use crate::{
    content::materialize_content,
    error::{EngineError, Warning, WarningCode},
    rules::{self, RulesContext},
    state::WorkingSet,
};

/// The most of one part that somebody can write down.
const MOST: u8 = 20;

/// The `SetTurnUse` command: writes down how many of `part` are used, and how
/// many there are until the next turn.
pub(super) fn set_turn_use_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    part: TurnPart,
    tally: Tally,
) -> Result<Transition, EngineError> {
    groups::require_playing(state.campaign(), entity)?;
    if tally.used > tally.of || tally.of > MOST {
        return Err(EngineError::Malformed {
            reason: format!("{} of {} cannot be used", tally.used, tally.of),
        });
    }
    let mut campaign = state.campaign().clone();
    let mut entries = campaign.initiative.entries.iter_mut();
    let Some(entry) = entries.find(|entry| entry.entity == entity) else {
        return Err(EngineError::Malformed {
            reason: format!("entity {entity} is not in the initiative order"),
        });
    };
    if entry.turn.of(part) == tally {
        return Ok(Transition::empty());
    }
    *entry.turn.of_mut(part) = tally;
    Ok(campaign_change(campaign))
}

/// Gives `entity` everything back, as many as its sheet says at `now`.
pub(super) fn begin(
    state: &dyn WorkingSet,
    initiative: &mut Initiative,
    entity: EntityId,
    now: CampaignTime,
    env: &dyn CommandEnv,
) -> Result<(), EngineError> {
    let mut entries = initiative.entries.iter_mut();
    let Some(entry) = entries.find(|entry| entry.entity == entity) else {
        return Ok(());
    };
    let Some(AnyEntity::Statblock(creature)) = state.entity(entity)? else {
        return Ok(());
    };
    let content = materialize_content(&creature, env.reference())?;
    let ctx = RulesContext {
        now,
        content: &content,
    };
    entry.turn = rules::turn::of_sheet(&rules::derive(&creature, &ctx));
    Ok(())
}

/// Uses `times` of `part` for `entity`, if it is in a battle that has begun.
///
/// Out of its own turn whatever it does is one reaction.
pub(super) fn spend(
    campaign: &mut Campaign,
    entity: EntityId,
    part: TurnPart,
    times: usize,
) -> Option<Warning> {
    let initiative = &mut campaign.initiative;
    let acts = initiative.current?;
    let mut entries = initiative.entries.iter_mut();
    let entry = entries.find(|entry| entry.entity == entity)?;
    let (part, times) = if acts == entity {
        (part, times)
    } else {
        (TurnPart::Reaction, 1)
    };
    let had = (0..times).fold(true, |had, _| entry.turn.take(part) && had);
    (!had).then(|| Warning {
        code: WarningCode::TurnOverspent,
        message: format!("{} has no {} left", entry.name, part.label()),
        entity: Some(entity),
        element: None,
    })
}

/// [`spend`] on top of a transition that is about something else.
pub(super) fn spend_too(
    state: &dyn WorkingSet,
    transition: Transition,
    entity: EntityId,
    part: TurnPart,
) -> Transition {
    let mut warning = None;
    let mut transition = change(state, transition, |campaign| {
        warning = spend(campaign, entity, part, 1);
    });
    transition.warnings.extend(warning);
    transition
}

/// Gives one more of what `tracker` is for, when `entity` uses it in its turn.
pub(super) fn refill(
    state: &dyn WorkingSet,
    transition: Transition,
    entity: EntityId,
    tracker: &str,
) -> Transition {
    // The one tracker of the free rules that does it. Everything else is a
    // modifier, or a box that somebody adds.
    let surge = "action surge";
    let name = tracker.trim().to_lowercase();
    if !name.starts_with(surge) {
        return transition;
    }
    change(state, transition, |campaign| {
        let initiative = &mut campaign.initiative;
        if initiative.current != Some(entity) {
            return;
        }
        let mut entries = initiative.entries.iter_mut();
        if let Some(entry) = entries.find(|entry| entry.entity == entity) {
            let actions = &mut entry.turn.actions;
            actions.of = actions.of.saturating_add(1).min(MOST);
        }
    })
}

/// Lets `edit` change the campaign of a transition as well.
fn change(
    state: &dyn WorkingSet,
    mut transition: Transition,
    edit: impl FnOnce(&mut Campaign),
) -> Transition {
    let known = transition.campaign.as_ref().unwrap_or(state.campaign());
    let mut campaign = known.clone();
    edit(&mut campaign);
    if campaign == *known {
        return transition;
    }
    if transition.campaign.replace(campaign).is_none() {
        transition.events.push(Event::CampaignChanged);
    }
    transition
}

/// What casting takes, from a casting time such as `1 bonus action`. Longer
/// times take the action of every turn.
pub(super) fn of_casting_time(time: Option<&str>) -> TurnPart {
    let time = time.unwrap_or_default().to_lowercase();
    if time.contains("bonus") {
        TurnPart::BonusAction
    } else if time.contains("reaction") {
        TurnPart::Reaction
    } else {
        TurnPart::Action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_casting_time_says_what_it_takes() {
        for (time, part) in [
            (Some("1 action"), TurnPart::Action),
            (Some("1 Bonus Action"), TurnPart::BonusAction),
            (
                Some("1 reaction, which you take when you are hit"),
                TurnPart::Reaction,
            ),
            (Some("10 minutes"), TurnPart::Action),
            (None, TurnPart::Action),
        ] {
            assert_eq!(of_casting_time(time), part, "{time:?}");
        }
    }
}
