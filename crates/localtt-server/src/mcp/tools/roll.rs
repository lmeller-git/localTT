//! `roll`: dice that the engine rolls.

use localtt_core::types::{DiceResult, DieResult, FeedPayload};
use localtt_engine::{
    commands::{Command, RollSpec},
    dice,
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    mcp::{Answer, Mistake, Reply, Seat, Table},
};

/// What to roll.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Roll {
    /// The dice, such as "1d20+5" or "2d6". For advantage "2d20kh1+5" keeps the
    /// higher die, and for disadvantage "2d20kl1+5" the lower one.
    expr: String,
}

#[derive(Serialize)]
pub(super) struct RollResult {
    /// The sum, with everything that is added.
    pub(super) total: i32,
    /// The dice that count.
    dice: Vec<i32>,
    /// The dice that do not count, as with advantage.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dropped: Vec<i32>,
}

#[tool_router(router = roll_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Rolls dice and writes the result into the log of the table. This is the
    /// only way to roll: never make up a result. "total" is what counts. Not
    /// everybody may see the log, so say the total in the chat if it matters.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn roll(
        &self,
        seat: Seat,
        Parameters(Roll { expr }): Parameters<Roll>,
    ) -> Reply<RollResult> {
        let parsed = dice::parse(&expr).map_err(AppError::Engine)?;
        // Nothing but dice has a "d" in the notation.
        if !expr.contains(['d', 'D']) {
            return Err(Mistake(format!(
                "{expr:?} has no dice. Write something like \"1d20+5\"."
            )));
        }
        let command = Command::Roll {
            entity: None,
            spec: RollSpec::Expression {
                expr: parsed,
                target: None,
            },
            audience: None,
            ammunition: None,
        };
        let outcome = self.app.execute(seat.id, command).await?;
        let mut entries = outcome.feed.into_iter();
        let result = entries.find_map(|entry| match entry.payload {
            FeedPayload::Roll { roll } => Some(roll.result),
            _ => None,
        });
        let result = result.ok_or_else(|| Mistake("The roll was not kept.".to_owned()))?;
        Ok(Answer(result.into()))
    }
}

impl From<DiceResult> for RollResult {
    fn from(result: DiceResult) -> Self {
        let dice = result.terms.into_iter().flat_map(|term| term.dice);
        let (kept, dropped): (Vec<_>, Vec<_>) = dice.partition(|die| die.kept);
        let values = |dice: Vec<DieResult>| dice.into_iter().map(|die| die.value).collect();
        Self {
            total: result.total,
            dice: values(kept),
            dropped: values(dropped),
        }
    }
}
