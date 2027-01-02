//! `spend_turn`: what a creature does in its turn without another tool.

use localtt_core::types::{EntityId, Tally, TurnPart, TurnUse};
use localtt_engine::{authz::InitiativeView, commands::Command};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::mcp::{Answer, Mistake, Reply, Seat, Table, acting::Done};

/// A part of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Part {
    Action,
    BonusAction,
    Reaction,
}

impl From<Part> for TurnPart {
    #[inline]
    fn from(part: Part) -> Self {
        match part {
            Part::Action => Self::Action,
            Part::BonusAction => Self::BonusAction,
            Part::Reaction => Self::Reaction,
        }
    }
}

/// What happens to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Change {
    /// One less is left.
    #[default]
    Spend,
    /// One was counted that should not have been.
    GiveBack,
    /// Something gives one more for this turn.
    Gain,
}

/// What to count.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SpendTurn {
    /// Which part of the turn.
    what: Part,
    /// "spend" if you leave it out. "give_back" takes a count back, and "gain"
    /// adds one for this turn, if a feature or a spell gives it.
    #[serde(default)]
    change: Change,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

#[tool_router(router = spend_turn_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Counts an action, a bonus action or a reaction of your creature in a
    /// battle, for what has no tool, such as Dash, Dodge, Help or Hide. `attack`
    /// and `cast` count by themselves, and so does Action Surge with `use`. It
    /// only counts: say what you do with `say`.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn spend_turn(
        &self,
        seat: Seat,
        Parameters(SpendTurn {
            what,
            change,
            creature,
        }): Parameters<SpendTurn>,
    ) -> Reply<Done> {
        let creature = self.creature(&seat, creature.as_deref()).await?;
        let order = self.app.campaign(seat.id).await?.initiative;
        let turn = turn_of(&order, creature.id)
            .ok_or_else(|| Mistake("Your creature is in no battle.".to_owned()))?;
        let part = TurnPart::from(what);
        let tally = changed(turn.of(part), change).ok_or_else(|| {
            Mistake(format!(
                "No {} is left. You have {}.",
                part.label(),
                left(&turn)
            ))
        })?;
        let command = Command::SetTurnUse {
            entity: creature.id,
            part,
            tally,
        };
        let mut done = self.act(&seat, command).await?.done;
        done.notes
            .extend(self.what_is_left(&seat, creature.id).await?);
        Ok(Answer(done))
    }
}

impl Table {
    /// What a creature of the seat can still do until its next turn, as a
    /// sentence; `None` outside of a battle.
    pub(super) async fn what_is_left(
        &self,
        seat: &Seat,
        creature: EntityId,
    ) -> Result<Option<String>, Mistake> {
        let order = self.app.campaign(seat.id).await?.initiative;
        let begun = order.current.is_some();
        let turn = turn_of(&order, creature).filter(|_| begun);
        Ok(turn.map(|turn| format!("Until the next turn you have {}.", left(&turn))))
    }
}

/// What the seat knows about the turn of a creature.
pub(in crate::mcp) fn turn_of(order: &InitiativeView, creature: EntityId) -> Option<TurnUse> {
    let mut entries = order.entries.iter();
    entries.find(|entry| entry.entity == creature)?.turn
}

/// What is left of a turn, such as `1 action (2 attacks) and 1 reaction`.
pub(in crate::mcp) fn left(turn: &TurnUse) -> String {
    let count = |number: u8, part: TurnPart| {
        let plural = if number == 1 { "" } else { "s" };
        format!("{number} {}{plural}", part.label())
    };
    let mut parts = Vec::new();
    // An Attack action is under way.
    if turn.attacks.used > 0 && turn.attacks.left() > 0 {
        let more = count(turn.attacks.left(), TurnPart::Attack);
        parts.push(format!("{more} of this action"));
    }
    for part in [TurnPart::Action, TurnPart::BonusAction, TurnPart::Reaction] {
        let number = turn.of(part).left();
        if number == 0 {
            continue;
        }
        let several = part == TurnPart::Action && turn.attacks.of > 1;
        let attacks = several.then(|| {
            let attacks = count(turn.attacks.of, TurnPart::Attack);
            let each = if number > 1 { " each" } else { "" };
            format!(" ({attacks}{each})")
        });
        parts.push(format!(
            "{}{}",
            count(number, part),
            attacks.unwrap_or_default()
        ));
    }
    match parts.pop() {
        None => "nothing left".to_owned(),
        Some(last) if parts.is_empty() => last,
        Some(last) => format!("{} and {last}", parts.join(", ")),
    }
}

/// `None` when there is nothing to spend. Giving back what nobody spent changes
/// nothing.
fn changed(tally: Tally, change: Change) -> Option<Tally> {
    let Tally { used, of } = tally;
    Some(match change {
        Change::Spend if tally.left() == 0 => return None,
        Change::Spend => Tally { used: used + 1, of },
        Change::GiveBack => Tally {
            used: used.saturating_sub(1),
            of,
        },
        Change::Gain => Tally {
            used,
            of: of.saturating_add(1),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_reads_as_a_sentence() {
        let mut turn = TurnUse::default();
        assert_eq!(left(&turn), "1 action, 1 bonus action and 1 reaction");
        turn.attacks.of = 3;
        turn.actions.of = 2;
        assert_eq!(
            left(&turn),
            "2 actions (3 attacks each), 1 bonus action and 1 reaction"
        );
        turn.take(TurnPart::Attack);
        turn.take(TurnPart::BonusAction);
        turn.take(TurnPart::Reaction);
        assert_eq!(
            left(&turn),
            "2 attacks of this action and 1 action (3 attacks)"
        );
        turn.take(TurnPart::Action);
        assert_eq!(left(&turn), "2 attacks of this action");
        turn.take(TurnPart::Attack);
        turn.take(TurnPart::Attack);
        assert_eq!(left(&turn), "nothing left");
    }

    #[test]
    fn a_count_goes_both_ways() {
        let all = Tally { used: 1, of: 1 };
        assert_eq!(changed(Tally::fresh(1), Change::Spend), Some(all));
        assert_eq!(changed(all, Change::Spend), None);
        assert_eq!(changed(all, Change::GiveBack), Some(Tally::fresh(1)));
        assert_eq!(
            changed(Tally::fresh(1), Change::GiveBack),
            Some(Tally::fresh(1))
        );
        assert_eq!(changed(all, Change::Gain), Some(Tally { used: 1, of: 2 }));
    }
}
