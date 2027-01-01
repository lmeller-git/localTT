//! `end_turn`: goes on to the next one in a battle.

use localtt_core::types::Role;
use localtt_engine::{
    authz::{InitiativeEntryView, InitiativeView},
    commands::Command,
};
use rmcp::{tool, tool_router};

use crate::mcp::{Answer, Mistake, Reply, Seat, Table, acting::Done, news::turn};

#[tool_router(router = end_turn_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Ends the turn of your creature in a battle, so that the next one can act.
    /// Call it once you have moved, acted and said what you do. A roll that is
    /// still open, such as the damage of your attack, can follow later with
    /// `answer`.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn end_turn(&self, seat: Seat) -> Reply<Done> {
        let campaign = self.app.campaign(seat.id).await?;
        let (entity, name) = match on_turn(&campaign.initiative) {
            Some(now) if now.owner == seat.id || seat.role == Role::Dm => (now.entity, &now.name),
            Some(now) => {
                let name = &now.name;
                return Err(Mistake(format!("It is the turn of {name}, not yours.")));
            }
            None => return Err(Mistake("It is nobody's turn.".to_owned())),
        };
        let ended = turn(seat.id, &campaign);
        if ended
            .as_ref()
            .is_some_and(|it| self.memory.is_over(&seat, it))
        {
            return Err(Mistake(format!(
                "You ended the turn of {name} already. `wait` for what comes."
            )));
        }

        let mut done = self.act(&seat, Command::EndTurn { entity }).await?.done;

        let campaign = self.app.campaign(seat.id).await?;
        let over = format!("The turn of {name} is over.");
        let same = ended.filter(|ended| turn(seat.id, &campaign).as_ref() == Some(ended));
        let next = on_turn(&campaign.initiative).filter(|_| same.is_none());
        done.notes.push(match next {
            Some(next) => format!("{over} Now it is the turn of {}.", next.name),
            None => over,
        });
        if let Some(same) = same {
            self.memory.has_ended(&seat, same);
        }
        Ok(Answer(done))
    }
}

/// The one whose turn it is, as far as a seat sees.
fn on_turn(order: &InitiativeView) -> Option<&InitiativeEntryView> {
    let mut entries = order.entries.iter();
    entries.find(|entry| Some(entry.entity) == order.current)
}
