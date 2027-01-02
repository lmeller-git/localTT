//! `answer`: rolls what an attack or a spell waits for.

use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::{
    mcp::{
        Answer as Told,
        Mistake,
        Reply,
        Seat,
        Table,
        acting::Done,
        owed::{Manner, Mode, Owed},
    },
    protocol::play::written_amounts,
};

/// Which of the open rolls to make.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Answer {
    /// Part of the line under "to_roll", such as "Fireball" or "Goblin". Leave it
    /// out to roll everything that is open.
    what: Option<String>,
    /// For an attack or a save, if the situation gives it. What the sheet says
    /// counts by itself.
    mode: Option<Mode>,
    /// Dice on top of one attack or save, such as "1d4" that somebody gave you.
    /// What stands on the sheet, such as Bless, counts by itself.
    extra_dice: Option<String>,
    /// Dice on top of the damage of one hit, such as "2d8 radiant" for a smite or
    /// "3d6" for a sneak attack.
    extra_damage: Option<String>,
}

#[tool_router(router = answer_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Rolls what `wait` lists under "to_roll": a save of your creature, or the
    /// damage once your attack hit. The server takes the dice and bonuses from the
    /// sheets. The DM then applies what comes of it, or lets the server do it.
    #[tool(
        name = "answer",
        annotations(destructive_hint = false, open_world_hint = false)
    )]
    async fn answer_rolls(
        &self,
        seat: Seat,
        Parameters(Answer {
            what,
            mode,
            extra_dice,
            extra_damage,
        }): Parameters<Answer>,
    ) -> Reply<Done> {
        let rolls = chosen(self.owes(&seat).await?, what.as_deref())?;
        let extra = match extra_damage.as_deref().map(str::trim) {
            None | Some("") => Vec::new(),
            Some(line) => {
                let extra = written_amounts(line);
                if extra.is_empty() {
                    return Err(Mistake(format!(
                        "{line:?} is no damage. Write it like \"2d8 radiant\"."
                    )));
                }
                let amounts = rolls.iter().filter(|roll| roll.is_amount());
                match amounts.count() {
                    1 => extra,
                    0 => {
                        return Err(Mistake(
                            "No damage is to roll, so there is nothing to add to.".to_owned(),
                        ));
                    }
                    _ => {
                        return Err(Mistake(format!(
                            "Say in \"what\" which hit the extra damage belongs to: {}.",
                            texts(&rolls)
                        )));
                    }
                }
            }
        };
        let mut manner = Manner::on_check(mode, extra_dice.as_deref())?;
        manner.extra = extra;
        if manner.dice.is_some() {
            match rolls.iter().filter(|roll| !roll.is_amount()).count() {
                1 => {}
                0 => {
                    return Err(Mistake(
                        "No attack and no save is to roll. For damage use \"extra_damage\"."
                            .to_owned(),
                    ));
                }
                _ => {
                    return Err(Mistake(format!(
                        "Say in \"what\" which roll the extra dice belong to: {}.",
                        texts(&rolls)
                    )));
                }
            }
        }
        let mut done = self.settle(&seat, &rolls, &manner).await?;
        done.notes.extend(self.to_roll(&seat).await?);
        Ok(Told(done))
    }
}

/// The rolls that `what` means.
fn chosen(rolls: Vec<Owed>, what: Option<&str>) -> Result<Vec<Owed>, Mistake> {
    if rolls.is_empty() {
        return Err(Mistake("You have nothing to roll right now.".to_owned()));
    }
    let Some(what) = what.map(|what| what.trim().to_lowercase()) else {
        return Ok(rolls);
    };
    let fits = |roll: &&Owed| roll.text.to_lowercase().contains(&what);
    let found: Vec<_> = rolls.iter().filter(fits).cloned().collect();
    if found.is_empty() {
        return Err(Mistake(format!(
            "Nothing to roll is called that. There is: {}.",
            texts(&rolls)
        )));
    }
    Ok(found)
}

fn texts(rolls: &[Owed]) -> String {
    let texts: Vec<_> = rolls.iter().map(|roll| roll.text.as_str()).collect();
    texts.join("; ")
}
