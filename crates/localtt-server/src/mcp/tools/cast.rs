//! `cast`: a spell from the sheet, with what it takes and what it does.

use localtt_core::types::{EffectCheck, InventoryEntryId, SpellEntry, TurnPart};
use localtt_engine::{authz::StatblockView, commands::Command};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::{
    mcp::{
        Answer,
        Mistake,
        Reply,
        Seat,
        Table,
        acting::{Done, sheet_of},
        names::Names,
        owed::{Manner, Mode},
        tools::spend_turn::Part,
    },
    protocol::{
        CastPlanDto,
        CommandDto,
        UnsupportedCommand,
        play::{Payment, cast_command, effect, problems, propose, spell, usual_payment},
    },
};

/// Which spell, how and at whom.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Cast {
    /// The spell as the sheet calls it.
    spell: String,
    /// Everybody it reaches, by name. An empty list if it reaches nobody. For a
    /// spell with several rays or darts name one creature for each, the same one
    /// more than once if you like.
    targets: Option<Vec<String>>,
    /// The level of the slot; the lowest one that is left if you leave it out.
    slot_level: Option<u8>,
    /// Whether to cast it as a ritual: ten minutes longer, without a slot.
    #[serde(default)]
    ritual: bool,
    /// The item that is the material, if the spell needs one with a price.
    material: Option<String>,
    /// Whether to cast it although something speaks against it.
    #[serde(default)]
    anyway: bool,
    /// For a spell attack, if the situation gives it.
    mode: Option<Mode>,
    /// Dice on top of every roll of a spell attack, such as "1d4" that somebody
    /// gave you. What stands on the sheet, such as Bless, counts by itself.
    extra_dice: Option<String>,
    /// What it takes of your turn, if not what its casting time says, such as
    /// "bonus_action" for a quickened spell.
    takes: Option<Part>,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

#[tool_router(router = cast_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Casts a spell of your creature: pays for it, takes concentration, and rolls
    /// the attack or the damage against its targets. If something speaks against
    /// it, such as no slot or another concentration, it says so and casts nothing.
    /// The DM says who is hit and applies what comes of it. What else the spell
    /// does stands in its text: see `read_entry`.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn cast(&self, seat: Seat, Parameters(cast): Parameters<Cast>) -> Reply<Done> {
        let creature = self.creature(&seat, cast.creature.as_deref()).await?;
        let sheet = sheet_of(&creature)?;
        let known = known(sheet, &cast.spell)?;
        let plan = self.app.cast_plan(seat.id, creature.id, known.id).await?;
        let plan = CastPlanDto::from(plan);
        let payment = payment(&plan, cast.slot_level, cast.ritual)?;
        let material = cast.material.as_deref();
        let material = material.map(|item| carried(sheet, item)).transpose()?;

        let does = effect(&plan, payment);
        let strikes = does.rolls.iter().map(|roll| roll.count).max().unwrap_or(1);
        let effect = spell(&known.name, &does, None);
        let mut targets = match (&effect, &cast.targets) {
            (Some(_), None) => {
                return Err(Mistake(
                    "Say in \"targets\" whom it reaches; an empty list if nobody.".to_owned(),
                ));
            }
            (_, Some(named)) => self.targets(&seat, named).await?,
            (None, None) => Vec::new(),
        };
        let shared = effect.as_ref().is_some_and(|effect| {
            matches!(
                effect.steps[0].check,
                EffectCheck::Save { .. } | EffectCheck::None { each: false }
            )
        });
        if shared {
            let mut seen = Vec::new();
            targets.retain(|target| {
                !seen.contains(target) && {
                    seen.push(*target);
                    true
                }
            });
        }

        let manner = Manner::on_check(cast.mode, cast.extra_dice.as_deref())?;
        let attacks = effect
            .as_ref()
            .is_some_and(|effect| matches!(effect.steps[0].check, EffectCheck::Attack { .. }));
        if manner.dice.is_some() && !attacks {
            return Err(Mistake(
                "Nothing is cast yet. The spell makes no attack, so \"extra_dice\" has nothing \
                 to add to."
                    .to_owned(),
            ));
        }

        let mut against = problems(&plan, payment, material);
        if !plan.ends.is_empty() {
            against.push(format!(
                "It ends the concentration on {}.",
                plan.ends.join(", ")
            ));
        }
        let aimed = u8::try_from(targets.len()).unwrap_or(u8::MAX);
        if !shared && strikes > 1 && aimed > 0 && aimed != strikes {
            against.push(format!(
                "It strikes {strikes} times, and {aimed} targets are named."
            ));
        }
        if !cast.anyway && !against.is_empty() {
            return Err(Mistake(format!(
                "Nothing is cast yet. {} Set \"anyway\" to cast it all the same.",
                against.join(" ")
            )));
        }

        let mut command = cast_command(
            creature.id,
            known.id,
            &plan,
            payment,
            material,
            plan.concentration,
        );
        if let CommandDto::CastSpell { spends, .. } = &mut command {
            *spends = cast.takes.map(TurnPart::from);
        }
        let mut done = self
            .act(&seat, command.try_into().map_err(unsupported)?)
            .await?
            .done;
        done.notes
            .extend(self.what_is_left(&seat, creature.id).await?);
        if !known.prepared && plan.level != Some(0) {
            done.notes
                .push("The sheet does not mark it as prepared.".to_owned());
        }
        let Some(effect) = effect else {
            done.notes
                .push("What it does stands in its text. Tell the table about it.".to_owned());
            return Ok(Answer(done));
        };
        if targets.is_empty() {
            return Ok(Answer(done));
        }
        let command: Command = propose(creature.id, effect, targets, None)
            .try_into()
            .map_err(unsupported)?;
        let strike = self.begin(&seat, command, &manner).await;
        let strike = strike.map_err(|Mistake(why)| {
            Mistake(format!(
                "The spell is cast and paid for, but the rolls are missing: {why}"
            ))
        })?;
        done.rolled.extend(strike.rolled);
        done.changed.extend(strike.changed);
        done.notes.extend(strike.notes);
        done.notes
            .push("The DM says whom it reaches and applies it: `wait`.".to_owned());
        Ok(Answer(done))
    }
}

fn unsupported(error: UnsupportedCommand) -> Mistake {
    Mistake(error.to_string())
}

fn known<'a>(sheet: &'a StatblockView, name: &str) -> Result<&'a SpellEntry, Mistake> {
    let blocks = sheet.spellcasting.iter().flatten();
    let spells: Vec<_> = blocks.flat_map(|block| &block.spells).collect();
    let names = Names::new(
        spells
            .iter()
            .map(|spell| (spell.id, Some(spell.name.clone()))),
    );
    let id = names.find(name)?;
    let found = spells.into_iter().find(|spell| spell.id == id);
    found.ok_or_else(|| Mistake("That spell is gone.".to_owned()))
}

fn carried(sheet: &StatblockView, item: &str) -> Result<InventoryEntryId, Mistake> {
    let lines = sheet.inventory.iter().flatten().filter(|line| line.qty > 0);
    Names::new(lines.map(|line| (line.id, Some(line.known_name().to_owned())))).find(item)
}

fn payment(plan: &CastPlanDto, level: Option<u8>, ritual: bool) -> Result<Payment, Mistake> {
    if ritual {
        return if plan.ritual {
            Ok(Payment::Ritual)
        } else {
            Err(Mistake("It cannot be cast as a ritual.".to_owned()))
        };
    }
    let Some(level) = level.filter(|_| plan.level != Some(0)) else {
        return Ok(usual_payment(plan));
    };
    let fits = plan.slots.iter().filter(|slot| slot.level == Some(level));
    let slot = fits.max_by_key(|slot| (slot.left > 0, !slot.pact));
    let slot = slot.ok_or_else(|| {
        let levels = plan.slots.iter().filter(|slot| slot.left > 0);
        let levels: Vec<_> = levels
            .filter_map(|slot| slot.level)
            .map(|it| it.to_string())
            .collect();
        Mistake(format!(
            "There is no slot of level {level} for it. Slots that are left: {}.",
            if levels.is_empty() {
                "none".to_owned()
            } else {
                levels.join(", ")
            }
        ))
    })?;
    Ok(Payment::Slot(slot.slot))
}
