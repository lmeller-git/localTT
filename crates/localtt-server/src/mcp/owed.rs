//! The rolls that attacks and spells wait for, and rolling them.

use std::collections::BTreeMap;

use localtt_core::types::{
    AmountKind,
    DiceExpr,
    EffectAmount,
    EffectCheck,
    EffectId,
    EffectTargetId,
    EntityId,
    PlayerId,
};
use localtt_engine::{
    authz::EntityView,
    commands::Command,
    effects::{AmountRoll, CheckRoll, EffectAnswer, EffectView, RollView},
    rules::RollHint,
};
use rmcp::schemars;
use serde::Deserialize;

use super::{
    Mistake,
    Seat,
    Table,
    acting::{Acted, Done},
};
use crate::protocol::play::bonus_dice;

/// How often the rolls are looked through for more that follow from them.
const ROUNDS: usize = 4;

/// A roll that a seat owes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owed {
    pub(super) effect: EffectId,
    what: What,
    /// What it is, such as `Aria: DEX save, DC 15 (Fireball)`.
    pub(super) text: String,
    /// Whether it is the damage of a hit, which somebody can still add to.
    of_hit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Check(EffectTargetId),
    Amounts(Option<EffectTargetId>),
}

/// Whether the better or the worse of two d20 counts.
#[derive(Clone, Copy, Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub(super) enum Mode {
    Advantage,
    Disadvantage,
    /// One die, whatever the sheet says.
    Normal,
}

impl From<Mode> for RollHint {
    #[inline]
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Advantage => Self::Advantage,
            Mode::Disadvantage => Self::Disadvantage,
            Mode::Normal => Self::Normal,
        }
    }
}

/// How to roll what is owed.
#[derive(Clone, Debug, Default)]
pub(super) struct Manner {
    /// `None` takes what the sheet says.
    pub(super) mode: Option<Mode>,
    /// What is rolled on top of an attack or a save.
    pub(super) dice: Option<DiceExpr>,
    /// What is rolled on top of an amount.
    pub(super) extra: Vec<EffectAmount>,
}

impl Manner {
    /// For an attack or a save, with the dice that somebody wrote down for it.
    pub(super) fn on_check(mode: Option<Mode>, dice: Option<&str>) -> Result<Self, Mistake> {
        let dice = bonus_dice(dice.unwrap_or_default())
            .map_err(|why| Mistake(format!("\"extra_dice\" is like \"1d4\": {why}")))?;
        Ok(Self {
            mode,
            dice,
            extra: Vec::new(),
        })
    }
}

impl Owed {
    /// Whether it is an amount such as damage, not an attack or a save.
    pub(super) const fn is_amount(&self) -> bool {
        matches!(self.what, What::Amounts(_))
    }

    fn by_engine(&self, manner: &Manner) -> EffectAnswer {
        match self.what {
            What::Check(target) => EffectAnswer::Check {
                target,
                roll: CheckRoll::Engine {
                    mode: manner.mode.map(RollHint::from),
                    extra: manner.dice.clone(),
                },
            },
            What::Amounts(target) => EffectAnswer::Amounts {
                target,
                roll: AmountRoll::Engine {
                    extra: manner.extra.clone(),
                },
            },
        }
    }

    /// The roll in words, once it is made.
    fn outcome(&self, effects: &[EffectView]) -> Option<String> {
        let effect = effects.iter().find(|effect| effect.id == self.effect)?;
        let mut targets = effect.targets.iter();
        let result = match self.what {
            What::Check(id) => match targets.find(|target| target.id == id)?.roll? {
                RollView::Rolled(roll) => match roll.natural {
                    Some(natural @ (1 | 20)) => format!("{} (a natural {natural})", roll.total),
                    _ => roll.total.to_string(),
                },
                RollView::Open | RollView::Secret => return None,
            },
            What::Amounts(id) => {
                let target = targets.find(|target| id.is_none_or(|id| target.id == id))?;
                let amounts = target.amounts.iter().map(|amount| {
                    let kind = match (amount.kind, amount.damage_type) {
                        (AmountKind::Damage, Some(kind)) => kind.as_str(),
                        (AmountKind::Damage, None) => "damage",
                        (AmountKind::Healing, _) => "healing",
                        (AmountKind::TempHp, _) => "temporary hit points",
                    };
                    format!("{} {kind}", amount.total)
                });
                amounts.collect::<Vec<_>>().join(" and ")
            }
        };
        Some(format!("{}: {result}", self.text))
    }
}

/// The rolls that `me` owes: saves of its creatures, and what its own attacks and
/// spells ask for.
pub(super) fn owed(
    me: PlayerId,
    effects: &[EffectView],
    things: &BTreeMap<EntityId, EntityView>,
) -> Vec<Owed> {
    let mut rolls = Vec::new();
    for effect in effects {
        let name = &effect.name;
        let open = effect.targets.iter();
        for target in open.filter(|target| target.roll == Some(RollView::Open)) {
            let plays = things.get(&target.entity).is_some_and(|it| it.owner == me);
            let whom = &target.name;
            let text = match effect.step.check {
                EffectCheck::Save { ability, dc, .. } if plays => {
                    let ability = ability.to_string().to_uppercase();
                    format!("{whom}: {ability} save, DC {dc} ({name})")
                }
                EffectCheck::Attack { .. } if effect.by == me => {
                    format!("{name}: the attack on {whom}")
                }
                _ => continue,
            };
            rolls.push(Owed {
                effect: effect.id,
                what: What::Check(target.id),
                text,
                of_hit: false,
            });
        }
        if effect.by != me {
            continue;
        }
        for ask in &effect.asks {
            let mut targets = effect.targets.iter();
            let whom = targets.find(|target| Some(target.id) == ask.target);
            let whom = whom.map_or("everybody", |target| &target.name);
            rolls.push(Owed {
                effect: effect.id,
                what: What::Amounts(ask.target),
                text: format!("{name}: the amount for {whom}"),
                of_hit: matches!(effect.step.check, EffectCheck::Attack { .. }),
            });
        }
    }
    rolls
}

impl Table {
    /// What a seat has to roll now.
    pub(super) async fn owes(&self, seat: &Seat) -> Result<Vec<Owed>, Mistake> {
        let effects = self.app.effects(seat.id).await?;
        Ok(owed(seat.id, &effects, &self.things(seat).await?))
    }

    /// Has the server roll everything of `rolls`.
    pub(super) async fn settle(
        &self,
        seat: &Seat,
        rolls: &[Owed],
        manner: &Manner,
    ) -> Result<Done, Mistake> {
        let mut done = Done::default();
        for of_one in rolls.chunk_by(|one, next| one.effect == next.effect) {
            let command = Command::AnswerEffect {
                effect: of_one[0].effect,
                answers: of_one.iter().map(|roll| roll.by_engine(manner)).collect(),
            };
            let Acted { done: more, .. } = self.act(seat, command).await?;
            let effects = self.app.effects(seat.id).await?;
            if effects.iter().any(|effect| effect.id == of_one[0].effect) {
                let rolled = of_one.iter().filter_map(|roll| roll.outcome(&effects));
                done.rolled.extend(rolled);
            } else {
                // The step is over already, so only the log knows the rolls.
                done.rolled.extend(more.rolled);
            }
            done.changed.extend(more.changed);
            done.notes.extend(more.notes);
        }
        Ok(done)
    }

    /// Starts an effect and rolls what the seat owes for it, but not the damage of
    /// a hit. `waits` is what to say when it waits for the DM.
    pub(super) async fn begin(
        &self,
        seat: &Seat,
        command: Command,
        manner: &Manner,
        waits: &str,
    ) -> Result<Done, Mistake> {
        let before = self.app.effects(seat.id).await?;
        let Acted { mut done, .. } = self.act(seat, command).await?;
        // An amount can follow from a roll.
        for _ in 0..ROUNDS {
            let mut rolls = self.owes(seat).await?;
            rolls.retain(|roll| !before.iter().any(|old| old.id == roll.effect));
            rolls.retain(|roll| !roll.of_hit);
            if rolls.is_empty() {
                break;
            }
            let more = self.settle(seat, &rolls, manner).await?;
            done.rolled.extend(more.rolled);
            done.changed.extend(more.changed);
            done.notes.extend(more.notes);
        }
        let open = self.to_roll(seat).await?;
        let after = self.app.effects(seat.id).await?;
        let mut new = after
            .iter()
            .filter(|effect| !before.iter().any(|old| old.id == effect.id));
        if open.is_none() && new.any(|effect| effect.by == seat.id) {
            done.notes.push(waits.to_owned());
        }
        done.notes.extend(open);
        Ok(done)
    }

    /// Says what is still to roll; `None` when nothing is.
    pub(super) async fn to_roll(&self, seat: &Seat) -> Result<Option<String>, Mistake> {
        let rolls = self.owes(seat).await?;
        if rolls.is_empty() {
            return Ok(None);
        }
        let extra = if rolls.iter().any(|roll| roll.of_hit) {
            " \"extra_damage\" adds a smite or a sneak attack."
        } else {
            ""
        };
        let texts: Vec<_> = rolls.into_iter().map(|roll| roll.text).collect();
        Ok(Some(format!(
            "To roll now with `answer`: {}.{extra}",
            texts.join("; ")
        )))
    }
}
