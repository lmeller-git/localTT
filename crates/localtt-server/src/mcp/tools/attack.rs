//! `attack`: with a line of the sheet, at creatures in sight.

use localtt_core::types::{AttackEntry, Effect, EntityId, TurnPart};
use localtt_engine::commands::Command;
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
    },
    protocol::{
        DerivedAttackDto,
        SheetViewDto,
        WeaponAttackKindDto,
        play::{weapon, written_attack},
    },
};

/// Who is attacked with what.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Attack {
    /// The attack as the sheet calls it, such as "Longsword". It needs an
    /// equipped weapon or an attack that is written on the sheet.
    with: String,
    /// Whom to attack, by name. One roll for each, so name a creature twice to
    /// attack it twice.
    targets: Vec<String>,
    /// Whether a versatile weapon is held with both hands.
    #[serde(default)]
    two_handed: bool,
    /// If the situation gives it. What the sheet says counts by itself.
    mode: Option<Mode>,
    /// Dice on top of every roll to hit, such as "1d4" that somebody gave you.
    /// Leave out what stands on the sheet, such as Bless: it counts by itself.
    extra_dice: Option<String>,
    /// What it takes of your turn. Leave it out for an attack of the Attack
    /// action; out of your turn it is always a reaction. "nothing" is for what
    /// another rule pays for.
    takes: Option<Takes>,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

/// What an attack takes of a turn, if not an attack of an action.
#[derive(Clone, Copy, Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Takes {
    BonusAction,
    Reaction,
    Nothing,
}

/// An attack line of a sheet.
#[derive(Clone, Copy)]
pub(super) enum Line<'a> {
    Weapon(&'a DerivedAttackDto),
    Written(&'a AttackEntry),
}

#[tool_router(router = attack_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Attacks one or more creatures with a weapon of your creature and rolls to
    /// hit. The DM says whether it hits. After that `wait` lists the damage under
    /// "to_roll", and `answer` rolls it. For a spell use `cast`.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn attack(&self, seat: Seat, Parameters(attack): Parameters<Attack>) -> Reply<Done> {
        let creature = self.creature(&seat, attack.creature.as_deref()).await?;
        let derived = SheetViewDto::from(self.app.sheet(seat.id, creature.id).await?);
        let written = sheet_of(&creature)?.attacks.as_deref().unwrap_or_default();
        let lines = lines(&derived.sheet.attacks, written);
        let index = Names::new(lines.iter().enumerate().map(|(at, (name, _))| {
            let name = Some(name.clone());
            (at, name)
        }));
        let line = lines[index.find(&attack.with)?].1;
        let effect = effect(line, attack.two_handed)?;
        if attack.targets.is_empty() {
            return Err(Mistake("Say in \"targets\" whom to attack.".to_owned()));
        }
        let targets = self.targets(&seat, &attack.targets).await?;
        let mut notes = Vec::new();
        if let Line::Weapon(weapon) = line
            && let Some(shoots) = &weapon.ammunition
            && usize::try_from(shoots.left).unwrap_or(0) < targets.len()
        {
            notes.push(format!(
                "Only {} left of {}.",
                shoots.left.max(0),
                shoots.name
            ));
        }
        if effect.steps.iter().all(|step| step.amounts.is_empty()) {
            notes.push("The sheet has no dice for the damage. Tell the DM about it.".to_owned());
        }
        let manner = Manner::on_check(attack.mode, attack.extra_dice.as_deref())?;
        let command = Command::ProposeEffect {
            entity: Some(creature.id),
            effect,
            targets,
            audience: None,
            spends: match attack.takes {
                None => Some(TurnPart::Attack),
                Some(Takes::BonusAction) => Some(TurnPart::BonusAction),
                Some(Takes::Reaction) => Some(TurnPart::Reaction),
                Some(Takes::Nothing) => None,
            },
        };
        let mut done = self.begin(&seat, command, &manner).await?;
        done.notes.extend(notes);
        done.notes
            .extend(self.what_is_left(&seat, creature.id).await?);
        done.notes.push(
            "The DM says whether it hits. Until then the damage is not rolled: `wait`.".to_owned(),
        );
        Ok(Answer(done))
    }
}

impl Table {
    /// Finds whom an attack or a spell is for: in the battle, or without one
    /// among all creatures in sight.
    pub(super) async fn targets(
        &self,
        seat: &Seat,
        named: &[String],
    ) -> Result<Vec<EntityId>, Mistake> {
        let order = self.app.campaign(seat.id).await?.initiative.entries;
        let names = if order.is_empty() {
            let things = self.things(seat).await?.into_values();
            let creatures = things.filter(|thing| thing.kind.is_creature());
            Names::new(creatures.map(|thing| (thing.id, thing.name)))
        } else {
            Names::new(order.into_iter().map(|row| (row.entity, Some(row.name))))
        };
        named.iter().map(|name| names.find(name)).collect()
    }
}

/// Every line with a bonus to hit by name. A weapon that can be thrown has two.
pub(super) fn lines<'a>(
    derived: &'a [DerivedAttackDto],
    written: &'a [AttackEntry],
) -> Vec<(String, Line<'a>)> {
    let weapons = derived.iter().map(|line| {
        let same = derived.iter().filter(|other| other.name == line.name);
        let name = match line.kind {
            _ if same.count() == 1 => line.name.clone(),
            WeaponAttackKindDto::Melee => format!("{} (melee)", line.name),
            WeaponAttackKindDto::Ranged => format!("{} (ranged)", line.name),
        };
        (name, Line::Weapon(line))
    });
    let written = written.iter().filter(|line| line.bonus.is_some());
    let written = written.map(|line| (line.name.clone(), Line::Written(line)));
    weapons.chain(written).collect()
}

fn effect(line: Line<'_>, two_handed: bool) -> Result<Effect, Mistake> {
    match line {
        Line::Weapon(line) if two_handed => {
            // Without other dice it is held with both hands already, or never.
            let dice = line.versatile_damage.as_ref();
            Ok(weapon(line, dice.unwrap_or(&line.damage)))
        }
        Line::Weapon(line) => Ok(weapon(line, &line.damage)),
        Line::Written(line) => written_attack(line)
            .ok_or_else(|| Mistake("The sheet has no bonus to hit for it.".to_owned())),
    }
}
