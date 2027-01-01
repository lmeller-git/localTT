//! `level_up`: one more level for a character.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{DiceExpr, EntityId, KnownStat, Role, Skill, SpellEntryId, StatKey};
use localtt_engine::{
    authz::StatblockView,
    commands::{Command, RollSpec},
    content::ContentKind,
    level_up::{LevelIn, LevelUp, LevelUpPlan},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use super::{
    Growth,
    ability,
    brought,
    open,
    picks::{Pool, beyond, name, options, spells},
    skills,
};
use crate::mcp::{
    Answer,
    Mistake,
    Reply,
    Seat,
    Table,
    acting::{Done, sheet_of},
    names::Names,
    tools::check::rolled,
};

/// The choices for the level. Everything can be left out at first.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct NextLevel {
    /// The class that gets the level; the main class if you leave it out. A new
    /// one makes a multiclass character.
    class: Option<String>,
    /// The subclass, when the level brings it.
    subclass: Option<String>,
    /// Points for ability scores, such as {"strength": 2}.
    abilities: BTreeMap<String, u8>,
    /// A feat instead of two points.
    feat: Option<String>,
    /// New skills.
    skills: Vec<String>,
    /// Skills that count twice from now on.
    expertise: Vec<String>,
    /// Options of class features, such as "Defense" for a fighting style.
    options: Vec<String>,
    /// Spells and cantrips to learn or to prepare.
    spells: Vec<String>,
    /// A spell to give up for one of them, if the class may trade.
    forget: Option<String>,
    /// Whether the server rolls the hit die; the average counts otherwise.
    roll_hit_die: bool,
    /// Whether to write the level down. Leave it out to see the plan.
    confirm: bool,
    /// Whether to write it down although something is open.
    leave_open: bool,
    /// Which of your characters; leave it out if you play only one.
    creature: Option<String>,
}

#[tool_router(router = level_up_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Adds a level to your character, once the DM says that it has earned one.
    /// Call it first without "confirm": it changes nothing and tells what the
    /// level brings and under "open" what you have to choose. Call it again with
    /// your choices, and with "confirm" when nothing is open or wrong.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn level_up(
        &self,
        seat: Seat,
        Parameters(asked): Parameters<NextLevel>,
    ) -> Reply<Growth> {
        let creature = self.creature(&seat, asked.creature.as_deref()).await?;
        let sheet = sheet_of(&creature)?;
        let mut unknown = Vec::new();
        let mut choices = self
            .first_choices(&seat, sheet, &asked, &mut unknown)
            .await?;
        let plan = self.plan(&seat, creature.id, &choices).await?;
        choices.options = options(&Pool::of_level(&plan), &asked.options)?;
        let known = self.app.spells(seat.role == Role::Dm).await?;
        if let Some(offer) = &plan.spells {
            choices.spells = spells(&asked.spells, &known, offer.learns, &mut unknown);
        }
        let plan = self.plan(&seat, creature.id, &choices).await?;

        let had: BTreeSet<Skill> = sheet
            .proficiencies
            .iter()
            .flat_map(|boxes| boxes.skills.iter().flatten().map(|(skill, _)| *skill))
            .collect();
        let mut wrong = beyond(&plan, &choices, &had, &known);
        if plan.spells.is_none() && !asked.spells.is_empty() {
            wrong.push("The class has no spells.".to_owned());
        }
        let trades = plan.spells.as_ref().is_some_and(|offer| offer.trade);
        if choices.forget.is_some() && !trades {
            wrong.push("The class may not trade a spell.".to_owned());
        }
        wrong.extend(
            plan.requirements
                .iter()
                .filter(|needed| !needed.met())
                .map(|needed| {
                    let scores: Vec<_> = needed.any_of.iter().map(ToString::to_string).collect();
                    format!(
                        "{} needs {} in {}, and it is {}.",
                        needed.class,
                        needed.minimum,
                        scores.join(" or ").to_uppercase(),
                        needed.score
                    )
                }),
        );
        let mut growth = Growth {
            done: false,
            becomes: format!(
                "{} {} (level {} in all)",
                plan.class, plan.class_level, plan.total_level
            ),
            brings: brought(&plan),
            open: unknown.into_iter().chain(open(&plan)).collect(),
            wrong,
            next: None,
            told: Done::default(),
        };
        if !growth.go(asked.confirm, asked.leave_open)? {
            return Ok(Answer(growth.with_next()));
        }
        if asked.roll_hit_die
            && let Some(sides) = plan.hit_points.die
        {
            let (roll, line) = self.hit_die(&seat, creature.id, sides).await?;
            choices.hit_die_roll = Some(roll);
            growth.told.rolled.push(line);
            growth.brings = brought(&self.plan(&seat, creature.id, &choices).await?);
        }
        let command = Command::LevelUp {
            entity: creature.id,
            choices: Box::new(choices),
            expected_rev: None,
        };
        let done = self.act(&seat, command).await?.done;
        growth.done = true;
        growth.told.changed = done.changed;
        growth.told.notes = done.notes;
        Ok(Answer(growth))
    }
}

impl Table {
    /// The choices that need nothing from a plan.
    async fn first_choices(
        &self,
        seat: &Seat,
        sheet: &StatblockView,
        asked: &NextLevel,
        unknown: &mut Vec<String>,
    ) -> Result<LevelUp, Mistake> {
        let lines = sheet.levels.as_deref().unwrap_or_default();
        let line = match &asked.class {
            Some(class) => lines
                .iter()
                .find(|line| super::same(name(&line.class), class)),
            // Of two alike the earlier one.
            None => lines.iter().rev().max_by_key(|line| line.level),
        };
        let class = match line {
            Some(line) => LevelIn::Line(line.id),
            None => {
                let class = asked.class.as_deref();
                let class = self.link(seat, ContentKind::Class, class, unknown).await?;
                LevelIn::Class {
                    class: class
                        .ok_or_else(|| Mistake("Say in \"class\" which one.".to_owned()))?,
                    hit_die: None,
                }
            }
        };
        let subclass = asked.subclass.as_deref();
        let feat = asked.feat.as_deref();
        let points = asked.abilities.iter().filter(|(_, points)| **points > 0);
        Ok(LevelUp {
            class,
            hit_die_roll: None,
            subclass: self
                .link(seat, ContentKind::Subclass, subclass, unknown)
                .await?,
            abilities: points
                .map(|(name, points)| Ok((ability(name)?, *points)))
                .collect::<Result<_, Mistake>>()?,
            feat: self.link(seat, ContentKind::Feat, feat, unknown).await?,
            skills: skills(&asked.skills)?,
            expertise: skills(&asked.expertise)?,
            options: Vec::new(),
            spells: Vec::new(),
            forget: asked
                .forget
                .as_deref()
                .map(|name| forgotten(sheet, name))
                .transpose()?,
            release: BTreeSet::new(),
        })
    }

    async fn plan(
        &self,
        seat: &Seat,
        character: EntityId,
        choices: &LevelUp,
    ) -> Result<LevelUpPlan, Mistake> {
        let plan = self.app.level_up_plan(seat.id, character, choices.clone());
        Ok(plan.await?)
    }

    async fn hit_die(
        &self,
        seat: &Seat,
        character: EntityId,
        sides: u8,
    ) -> Result<(u8, String), Mistake> {
        let command = Command::Roll {
            entity: Some(character),
            spec: RollSpec::Expression {
                expr: DiceExpr::Roll {
                    count: 1,
                    sides: i32::from(sides),
                    keep: None,
                },
                target: Some(StatKey::Known(KnownStat::HpMax)),
            },
            audience: None,
            ammunition: None,
        };
        let roll = rolled(&self.act(seat, command).await?.feed)?.total;
        let shown = u8::try_from(roll);
        let shown = shown.map_err(|_| Mistake("The hit die shows no number.".to_owned()))?;
        Ok((shown, format!("hit die (d{sides}): {roll}")))
    }
}

fn forgotten(sheet: &StatblockView, name: &str) -> Result<SpellEntryId, Mistake> {
    let spells = sheet
        .spellcasting
        .iter()
        .flatten()
        .flat_map(|block| &block.spells);
    Names::new(spells.map(|spell| (spell.id, Some(spell.name.clone())))).find(name)
}
