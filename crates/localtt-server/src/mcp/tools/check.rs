//! `check`: a d20 with the numbers of the sheet.

use localtt_core::types::{
    Ability,
    DeathSaves,
    DiceExpr,
    FeedPayload,
    Hp,
    KnownStat,
    LifeState,
    Skill,
    StatKey,
};
use localtt_engine::{
    authz::{EntityView, FeedEntryView},
    commands::{Command, RollSpec},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::roll::RollResult;
use crate::mcp::{
    Answer,
    Mistake,
    Reply,
    Seat,
    Table,
    acting::{Acted, Done, sheet_of},
};

const ABILITIES: [(Ability, &str); 6] = [
    (Ability::Strength, "strength"),
    (Ability::Dexterity, "dexterity"),
    (Ability::Constitution, "constitution"),
    (Ability::Intelligence, "intelligence"),
    (Ability::Wisdom, "wisdom"),
    (Ability::Charisma, "charisma"),
];

/// What to roll for.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Check {
    /// A skill such as "stealth" or "sleight of hand", an ability such as
    /// "strength", a save such as "dexterity save", "initiative" or "death save".
    what: String,
    /// The number to reach, if somebody said one.
    dc: Option<i32>,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

#[derive(Serialize)]
struct Checked {
    #[serde(flatten)]
    roll: RollResult,
    /// Whether the number was reached; absent when nobody said one.
    #[serde(skip_serializing_if = "Option::is_none")]
    success: Option<bool>,
    #[serde(flatten)]
    done: Done,
}

/// What a check is for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Stat(KnownStat),
    Death,
}

#[tool_router(router = check_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Rolls a skill, an ability, a save or initiative for your creature, with
    /// the bonus, advantage and disadvantage from its sheet. "total" is what
    /// counts. Advantage that the sheet does not know of, such as from hiding,
    /// needs `roll` with "2d20kh1" and the bonus. Initiative goes into the order
    /// of the battle if your creature is in it, and a death save onto its sheet.
    /// For a save that `wait` lists under "to_roll" use `answer`.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn check(
        &self,
        seat: Seat,
        Parameters(Check { what, dc, creature }): Parameters<Check>,
    ) -> Reply<Checked> {
        let asked = asked(&what)?;
        let creature = self.creature(&seat, creature.as_deref()).await?;
        let (mut acted, known) = match asked {
            Asked::Death => return self.death_save(&seat, &creature).await.map(Answer),
            Asked::Stat(known) => {
                let spec = RollSpec::Check {
                    stat: StatKey::Known(known),
                    target_dc: dc,
                    bonus: None,
                };
                (self.act(&seat, roll_for(&creature, spec)).await?, known)
            }
        };
        let roll = rolled(&acted.feed)?;
        // The roll has fields of its own.
        acted.done.rolled.clear();
        if known == KnownStat::Initiative {
            let joined = self.join_battle(&seat, &creature, roll.total).await?;
            acted.done.notes.push(joined);
        }
        Ok(Answer(Checked {
            success: dc.map(|dc| roll.total >= dc),
            roll,
            done: acted.done,
        }))
    }
}

impl Table {
    /// Writes an initiative into the order. Only the DM adds somebody to it.
    async fn join_battle(
        &self,
        seat: &Seat,
        creature: &EntityView,
        value: i32,
    ) -> Result<String, Mistake> {
        let campaign = self.app.campaign(seat.id).await?;
        let mut order = campaign.initiative.entries.iter();
        if !order.any(|entry| entry.entity == creature.id) {
            return Ok(format!(
                "Your creature is not in the order of a battle. Tell the DM that its initiative \
                 is {value}."
            ));
        }
        let command = Command::SetInitiative {
            entity: creature.id,
            value,
            hidden: None,
        };
        self.app.execute(seat.id, command).await?;
        Ok(format!("It is in the order with {value}."))
    }

    async fn death_save(&self, seat: &Seat, creature: &EntityView) -> Result<Checked, Mistake> {
        let sheet = sheet_of(creature)?;
        let saves = sheet.death_saves.unwrap_or_default();
        let hp = sheet.hp.unwrap_or(Hp {
            max: 0,
            current: 0,
            temp: 0,
        });
        if LifeState::of(creature.kind, hp, saves) != LifeState::Dying {
            return Err(Mistake(
                "It is not dying, so it rolls no death save.".to_owned(),
            ));
        }
        let spec = RollSpec::Expression {
            expr: DiceExpr::Roll {
                count: 1,
                sides: 20,
                keep: None,
            },
            target: StatKey::parse("death_save").ok(),
        };
        let Acted { mut done, feed } = self.act(seat, roll_for(creature, spec)).await?;
        let roll = rolled(&feed)?;
        let command = match after_death_save(roll.total, saves) {
            Some(value) => Command::SetDeathSaves {
                entity: creature.id,
                value,
                expected_rev: None,
            },
            None => Command::Heal {
                entity: creature.id,
                amount: 1,
                expected_rev: None,
            },
        };
        let Acted { done: noted, .. } = self.act(seat, command).await?;
        done.rolled.clear();
        done.changed = noted.changed;
        done.notes = vec![match after_death_save(roll.total, saves) {
            Some(now) => format!(
                "Death saves now: {} successes, {} failures.",
                now.successes, now.failures
            ),
            None => "A natural 20: it is up again with 1 hit point.".to_owned(),
        }];
        Ok(Checked {
            success: Some(roll.total >= 10),
            roll,
            done,
        })
    }
}

fn roll_for(creature: &EntityView, spec: RollSpec) -> Command {
    Command::Roll {
        entity: Some(creature.id),
        spec,
        audience: None,
        ammunition: None,
    }
}

/// The tally after a death save shows `die`; `None` when the creature gets up.
fn after_death_save(die: i32, saves: DeathSaves) -> Option<DeathSaves> {
    let (successes, failures) = match die {
        20 => return None,
        1 => (0, 2),
        2..=9 => (0, 1),
        _ => (1, 0),
    };
    Some(DeathSaves {
        successes: (saves.successes + successes).min(3),
        failures: (saves.failures + failures).min(3),
    })
}

/// The roll among what a command wrote into the log.
pub(super) fn rolled(feed: &[FeedEntryView]) -> Result<RollResult, Mistake> {
    let mut entries = feed.iter();
    let result = entries.find_map(|entry| match &entry.payload {
        FeedPayload::Roll { roll } => Some(roll.result.clone()),
        _ => None,
    });
    let result = result.ok_or_else(|| Mistake("The roll was not kept.".to_owned()))?;
    Ok(result.into())
}

/// Reads what a person would ask for.
fn asked(what: &str) -> Result<Asked, Mistake> {
    let said = what.trim().to_lowercase().replace(['_', '-'], " ");
    let said = said.replace("saving throw", "save");
    let said = said
        .trim_end_matches(" check")
        .trim_end_matches(" roll")
        .trim();
    let stat = match said {
        "death save" => return Ok(Asked::Death),
        "initiative" => Some(KnownStat::Initiative),
        _ => match said.strip_suffix(" save") {
            Some(name) => ability(name).map(KnownStat::Save),
            None => ability(said)
                .map(KnownStat::AbilityModifier)
                .or_else(|| skill(said).map(KnownStat::Skill)),
        },
    };
    stat.map(Asked::Stat).ok_or_else(|| {
        Mistake(format!(
            "{what:?} is nothing to roll for. Use a skill such as \"stealth\", an ability such as \
             \"strength\", a save such as \"wisdom save\", \"initiative\" or \"death save\"."
        ))
    })
}

pub(super) fn ability(name: &str) -> Option<Ability> {
    let mut known = ABILITIES.iter();
    let found = known.find(|(_, full)| *full == name || full.get(..3) == Some(name));
    found.map(|(ability, _)| *ability)
}

/// Finds a skill by its name in small letters.
pub(super) fn skill(name: &str) -> Option<Skill> {
    match StatKey::parse(&format!("skill.{}", name.replace(' ', "_"))) {
        Ok(StatKey::Known(KnownStat::Skill(skill))) => Some(skill),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_ask_for_a_check_in_many_ways() {
        for (said, stat) in [
            ("Stealth", KnownStat::Skill(Skill::Stealth)),
            (
                "sleight of hand check",
                KnownStat::Skill(Skill::SleightOfHand),
            ),
            ("animal_handling", KnownStat::Skill(Skill::AnimalHandling)),
            ("STR", KnownStat::AbilityModifier(Ability::Strength)),
            ("wisdom roll", KnownStat::AbilityModifier(Ability::Wisdom)),
            ("dex save", KnownStat::Save(Ability::Dexterity)),
            (
                "Constitution saving throw",
                KnownStat::Save(Ability::Constitution),
            ),
            ("initiative", KnownStat::Initiative),
        ] {
            assert_eq!(asked(said), Ok(Asked::Stat(stat)), "{said}");
        }
        assert_eq!(asked("Death saving throw"), Ok(Asked::Death));
        for wrong in ["", "luck", "stealth save", "save"] {
            assert!(asked(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn death_saves_add_up_to_three() {
        let saves = |successes, failures| DeathSaves {
            successes,
            failures,
        };
        for (die, before, after) in [
            (10, saves(0, 0), Some(saves(1, 0))),
            (19, saves(2, 2), Some(saves(3, 2))),
            (9, saves(1, 1), Some(saves(1, 2))),
            (1, saves(0, 2), Some(saves(0, 3))),
            (20, saves(0, 2), None),
        ] {
            assert_eq!(after_death_save(die, before), after, "{die}");
        }
    }

    /// Dice that always show the same.
    struct Loaded(u32);

    impl localtt_engine::ports::rng::Rng for Loaded {
        fn roll_die(&mut self, _sides: u32) -> u32 {
            self.0
        }
    }

    #[tokio::test]
    async fn a_death_save_changes_the_sheet() {
        for (die, success, note, changed) in [
            (
                20,
                true,
                "up again with 1 hit point",
                "has 1 of 20 hit points",
            ),
            (1, false, "0 successes, 2 failures", "Aria changed"),
            (12, true, "1 successes, 0 failures", "Aria changed"),
        ] {
            let scene = crate::mcp::testing::Scene::with_dice(Box::new(Loaded(die)), 0).await;
            let aria = scene.table.creature(&scene.seat, None).await.expect("hers");

            let saved = scene.table.death_save(&scene.seat, &aria).await;

            let saved = saved.expect("she is dying");
            assert_eq!(saved.success, Some(success));
            assert!(saved.done.notes[0].contains(note), "{:?}", saved.done);
            assert!(saved.done.changed[0].contains(changed), "{:?}", saved.done);
        }
    }
}
