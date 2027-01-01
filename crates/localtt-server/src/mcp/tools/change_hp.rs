//! `change_hp`: damage and healing for a creature of the seat.

use localtt_engine::commands::Command;
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::mcp::{Answer, Mistake, Reply, Seat, Table, acting::Done};

/// What happens to the hit points.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeHp {
    /// "damage", "healing" or "temporary" hit points.
    kind: Change,
    /// How many, as a positive number.
    amount: i32,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum Change {
    Damage,
    Healing,
    Temporary,
}

#[tool_router(router = change_hp_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Changes the hit points of your creature: damage, healing or temporary hit
    /// points. Use it when the DM says so, or for what you used yourself. Damage
    /// takes temporary hit points first, healing stops at the maximum, and of
    /// two lots of temporary hit points the higher one counts. Attacks and
    /// spells that the DM settles change them already: do not do it again.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn change_hp(
        &self,
        seat: Seat,
        Parameters(ChangeHp {
            kind,
            amount,
            creature,
        }): Parameters<ChangeHp>,
    ) -> Reply<Done> {
        if amount < 1 {
            return Err(Mistake(
                "The amount is a positive number; \"kind\" says what it does.".to_owned(),
            ));
        }
        let entity = self.creature(&seat, creature.as_deref()).await?.id;
        let expected_rev = None;
        let command = match kind {
            Change::Damage => Command::ApplyDamage {
                entity,
                amount,
                expected_rev,
            },
            Change::Healing => Command::Heal {
                entity,
                amount,
                expected_rev,
            },
            Change::Temporary => Command::SetTempHp {
                entity,
                amount,
                expected_rev,
            },
        };
        let mut done = self.act(&seat, command).await?.done;
        if done.changed.is_empty() {
            done.notes
                .push("The hit points stay as they were.".to_owned());
        }
        Ok(Answer(done))
    }
}
