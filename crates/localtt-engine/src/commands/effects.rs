//! Effects on targets: starting one, its rolls, the verdict and what it does
//! (`docs/engine.md`, section 4.11).

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use localtt_core::types::{
    AnyEntity,
    Audience,
    Campaign,
    D20Result,
    DiceExpr,
    DiceResult,
    Effect,
    EffectAmount,
    EffectCheck,
    EffectId,
    EffectStep,
    EffectTarget,
    EffectTargetId,
    EntityId,
    FeedEntry,
    FeedEntryId,
    FeedPayload,
    KnownStat,
    PendingEffect,
    PlayerId,
    Roll,
    RollContext,
    RolledAmount,
    StatKey,
    StatblockEntity,
    TurnPart,
};

use super::{
    CommandEnv,
    Event,
    Transition,
    campaign_change,
    cap_feed,
    dice_cmd::{self, d20, parts_of, stat_family},
    hp,
    hunger::DEADLY,
    load_creature,
    load_statblock,
    notes_of,
    stamp,
    turn,
};
use crate::{
    authz,
    dice::{self, RollPlan, TermPlan},
    effects::{
        self,
        AmountRoll,
        CheckRoll,
        EffectAnswer,
        HpResult,
        Sight,
        Verdict,
        shares_amounts,
    },
    error::{ElementRef, EngineError, Warning},
    rules::{DiceTerm, RollHint, RollParts, hp_maximum},
    state::WorkingSet,
};

/// The most targets of one effect.
pub(super) const MAX_TARGETS: usize = 64;

/// The most steps of one effect.
const MAX_STEPS: usize = 8;

/// The most amounts of one step, and the most that are added to a roll.
const MAX_AMOUNTS: usize = 8;

/// The most effects that wait at the same time.
const MAX_WAITING: usize = 50;

/// The longest name, in characters after trimming.
const MAX_NAME: usize = 200;

/// The fields of one [`super::Command::ProposeEffect`].
pub(super) struct Proposal<'a> {
    pub(super) entity: Option<EntityId>,
    pub(super) effect: &'a Effect,
    pub(super) targets: &'a [EntityId],
    pub(super) audience: Option<Audience>,
    pub(super) spends: Option<TurnPart>,
}

/// The `ProposeEffect` command: stores the first step and rolls nothing.
pub(super) fn propose_effect_command(
    state: &dyn WorkingSet,
    proposal: &Proposal<'_>,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let actor = require_actor(actor)?;
    let source = match proposal.entity {
        Some(entity) => Some(load_creature(state, entity, None)?),
        None => None,
    };
    let name = proposal.effect.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(malformed(format!(
            "the name of an effect has 1 to {MAX_NAME} characters"
        )));
    }
    at_most("steps", proposal.effect.steps.len(), MAX_STEPS)?;
    let Some((first, further)) = proposal.effect.steps.split_first() else {
        return Err(malformed("an effect needs a step"));
    };
    for step in &proposal.effect.steps {
        check_step(step, source.as_ref())?;
    }
    let mut campaign = state.campaign().clone();
    let sight = Sight::of(state, actor)?;
    check_targets(state, first, proposal.targets, &sight)?;
    let default = campaign.settings.player_roll_audience_default;
    let effect = PendingEffect {
        id: env.new_id(),
        by: actor,
        entity: proposal.entity,
        name: name.to_owned(),
        qualities: proposal.effect.qualities.clone(),
        audience: proposal.audience.unwrap_or(default),
        step: first.clone(),
        further: further.to_vec(),
        shared: None,
        targets: entries(proposal.targets, env),
    };
    wait(&mut campaign, effect)?;
    let warning = match (proposal.entity, proposal.spends) {
        (Some(entity), Some(part)) => {
            let times = match part {
                TurnPart::Attack => proposal.targets.len(),
                TurnPart::Action | TurnPart::BonusAction | TurnPart::Reaction => 1,
            };
            turn::spend(&mut campaign, entity, part, times)
        }
        _ => None,
    };
    let mut transition = campaign_change(campaign);
    transition.warnings.extend(warning);
    Ok(transition)
}

/// The `AnswerEffect` command: takes all of the rolls or none.
pub(super) fn answer_effect_command(
    state: &dyn WorkingSet,
    effect: EffectId,
    answers: &[EffectAnswer],
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let actor = require_actor(actor)?;
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    let mut table = Table {
        state,
        actor,
        sight: Sight::of(state, actor)?,
        may_all: authz::dm(state.campaign(), actor),
        archer: None,
        rolls: Vec::new(),
    };
    for answer in answers {
        let effect = &mut campaign.effects[index];
        match answer {
            EffectAnswer::Check { target, roll } => table.check(effect, *target, roll, env)?,
            EffectAnswer::Amounts { target, roll } => table.amounts(effect, *target, roll, env)?,
        }
    }
    if campaign.effects[index] == state.campaign().effects[index] {
        return Ok(Transition::empty());
    }
    let Table { archer, rolls, .. } = table;
    Ok(changes(state, campaign, archer.into_iter(), rolls, env))
}

/// The `JudgeEffect` command.
pub(super) fn judge_effect_command(
    state: &dyn WorkingSet,
    effect: EffectId,
    verdicts: &[Verdict],
) -> Result<Transition, EngineError> {
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    for verdict in verdicts {
        let target = entry(&mut campaign.effects[index], verdict.target)?;
        target.landed = Some(verdict.landed);
    }
    if campaign.effects[index] == state.campaign().effects[index] {
        return Ok(Transition::empty());
    }
    Ok(campaign_change(campaign))
}

/// The `AimEffect` command: whoever stays keeps their entry.
pub(super) fn aim_effect_command(
    state: &dyn WorkingSet,
    effect: EffectId,
    targets: &[EntityId],
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let sight = Sight::of(state, require_actor(actor)?)?;
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    let effect = &mut campaign.effects[index];
    check_targets(state, &effect.step, targets, &sight)?;
    let mut old = mem::take(&mut effect.targets);
    for new in entries(targets, env) {
        let kept = old.iter().position(|entry| entry.entity == new.entity);
        effect
            .targets
            .push(kept.map_or(new, |index| old.remove(index)));
    }
    if campaign.effects[index] == state.campaign().effects[index] {
        return Ok(Transition::empty());
    }
    Ok(campaign_change(campaign))
}

/// The `ExtendEffect` command.
pub(super) fn extend_effect_command(
    state: &dyn WorkingSet,
    effect: EffectId,
    step: &EffectStep,
    actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    let effect = &mut campaign.effects[index];
    author_or_dm(state, effect, require_actor(actor)?)?;
    let source = match effect.entity {
        Some(entity) => Some(load_creature(state, entity, None)?),
        None => None,
    };
    check_step(step, source.as_ref())?;
    at_most("steps", effect.further.len() + 2, MAX_STEPS)?;
    effect.further.push(step.clone());
    Ok(campaign_change(campaign))
}

/// The fields of one [`super::Command::SettleEffect`].
pub(super) struct Settlement<'a> {
    pub(super) effect: EffectId,
    pub(super) results: &'a [HpResult],
    pub(super) next: &'a [EntityId],
}

/// The `SettleEffect` command: every creature and the end of the step are one
/// transition.
pub(super) fn settle_effect_command(
    state: &dyn WorkingSet,
    settlement: &Settlement<'_>,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let Settlement {
        effect,
        results,
        next,
    } = *settlement;
    let sight = Sight::of(state, require_actor(actor)?)?;
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    at_most("results", results.len(), MAX_TARGETS)?;
    let mut settled = campaign.effects.remove(index);

    let mut creatures = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut notes = Vec::new();
    for result in results {
        let creature = match creatures.remove(&result.entity) {
            Some(creature) => creature,
            None => load_creature(state, result.entity, None)?,
        };
        let (creature, blow) = apply_result(state, creature, result)?;
        warnings.retain(|old: &Warning| {
            !blow
                .warnings
                .iter()
                .any(|new| (new.code, new.entity) == (old.code, old.entity))
        });
        warnings.extend(blow.warnings);
        let payloads = blow.payloads.into_iter();
        notes.extend(notes_of(state, &creature, env.now(), payloads));
        creatures.insert(result.entity, creature);
    }
    let mut rolls: Vec<_> = public_line(state, &settled, results, env)?
        .into_iter()
        .collect();
    rolls.append(&mut notes);

    if !next.is_empty() {
        if settled.further.is_empty() {
            return Err(malformed("the effect has no further step"));
        }
        let step = settled.further.remove(0);
        check_targets(state, &step, next, &sight)?;
        let following = PendingEffect {
            id: env.new_id(),
            step,
            shared: None,
            targets: entries(next, env),
            ..settled
        };
        campaign.effects.insert(index, following);
    }
    let touched = results.iter().filter(|result| changes_something(result));
    let touched: BTreeSet<_> = touched.map(|result| result.entity).collect();
    let creatures = creatures.into_values();
    let changed = creatures.filter(|creature| touched.contains(&creature.id));
    let mut transition = changes(state, campaign, changed, rolls, env);
    transition.warnings = warnings;
    Ok(transition)
}

/// The `WithdrawEffect` command.
pub(super) fn withdraw_effect_command(
    state: &dyn WorkingSet,
    effect: EffectId,
    actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    let mut campaign = state.campaign().clone();
    let index = position(&campaign, effect)?;
    author_or_dm(state, &campaign.effects[index], require_actor(actor)?)?;
    campaign.effects.remove(index);
    Ok(campaign_change(campaign))
}

/// Takes a deleted creature off every effect; an effect without targets is over.
/// `true` when that changed anything.
pub(super) fn forget_creature(campaign: &mut Campaign, entity: EntityId) -> bool {
    let mut changed = false;
    for effect in &mut campaign.effects {
        let before = effect.targets.len();
        effect.targets.retain(|target| target.entity != entity);
        changed |= effect.targets.len() != before;
        if effect.entity == Some(entity) {
            effect.entity = None;
            changed = true;
        }
    }
    campaign.effects.retain(|effect| !effect.targets.is_empty());
    changed
}

/// Ends the effects of a player who is removed.
pub(super) fn forget_player(campaign: &mut Campaign, player: PlayerId) {
    campaign.effects.retain(|effect| effect.by != player);
}

fn malformed(reason: impl Into<String>) -> EngineError {
    EngineError::Malformed {
        reason: reason.into(),
    }
}

pub(super) fn require_actor(actor: Option<PlayerId>) -> Result<PlayerId, EngineError> {
    actor.ok_or_else(|| malformed("an effect requires an actor"))
}

fn at_most(what: &'static str, count: usize, limit: usize) -> Result<(), EngineError> {
    if count <= limit {
        return Ok(());
    }
    let limit = u32::try_from(limit).expect("the limits here are small");
    Err(EngineError::TooLarge { what, limit })
}

fn position(campaign: &Campaign, effect: EffectId) -> Result<usize, EngineError> {
    let mut effects = campaign.effects.iter();
    effects
        .position(|waiting| waiting.id == effect)
        .ok_or(EngineError::EffectNotFound {
            effect,
            target: None,
        })
}

fn entry(
    effect: &mut PendingEffect,
    target: EffectTargetId,
) -> Result<&mut EffectTarget, EngineError> {
    let missing = EngineError::EffectNotFound {
        effect: effect.id,
        target: Some(target),
    };
    let mut targets = effect.targets.iter_mut();
    targets.find(|entry| entry.id == target).ok_or(missing)
}

fn author_or_dm(
    state: &dyn WorkingSet,
    effect: &PendingEffect,
    actor: PlayerId,
) -> Result<(), EngineError> {
    if effect.by == actor || authz::dm(state.campaign(), actor) {
        return Ok(());
    }
    Err(EngineError::Unauthorized {
        actor,
        entity: effect.entity,
    })
}

/// Lets `effect` wait with the others.
///
/// # Errors
///
/// [`EngineError::TooLarge`] when too many wait already.
pub(super) fn wait(campaign: &mut Campaign, effect: PendingEffect) -> Result<(), EngineError> {
    at_most("effects that wait", campaign.effects.len() + 1, MAX_WAITING)?;
    campaign.effects.push(effect);
    Ok(())
}

/// Fresh entries for `targets`, with everything still to roll.
pub(super) fn entries(targets: &[EntityId], env: &mut dyn CommandEnv) -> Vec<EffectTarget> {
    let targets = targets.iter();
    targets
        .map(|entity| EffectTarget {
            id: env.new_id(),
            entity: *entity,
            roll: None,
            landed: None,
            amounts: None,
        })
        .collect()
}

/// Checks a step before anything is stored. `source` is the creature it comes
/// from, which has to own the ammunition.
fn check_step(step: &EffectStep, source: Option<&StatblockEntity>) -> Result<(), EngineError> {
    at_most("amounts", step.amounts.len(), MAX_AMOUNTS)?;
    let rolls = !matches!(step.check, EffectCheck::None { .. });
    if step.amounts.is_empty() && step.exhaustion == 0 && !rolls {
        return Err(malformed("a step needs an amount, an attack or a save"));
    }
    if step.exhaustion > DEADLY {
        return Err(malformed(format!(
            "there are {DEADLY} levels of exhaustion"
        )));
    }
    for amount in &step.amounts {
        dice::validate(&amount.dice)?;
    }
    if let EffectCheck::Attack {
        ammunition: Some(entry),
        ..
    } = step.check
    {
        let Some(source) = source else {
            return Err(malformed("a shot requires a creature with the ammunition"));
        };
        let mut inventory = source.body.inventory.iter();
        if !inventory.any(|stored| stored.id == entry) {
            return Err(EngineError::NotFound {
                entity: source.id,
                element: Some(ElementRef::Item(entry)),
            });
        }
    }
    Ok(())
}

/// Checks the targets of a step. One that the actor cannot see answers like one
/// that does not exist.
fn check_targets(
    state: &dyn WorkingSet,
    step: &EffectStep,
    targets: &[EntityId],
    sight: &Sight<'_>,
) -> Result<(), EngineError> {
    if targets.is_empty() {
        return Err(malformed("an effect needs a target"));
    }
    at_most("targets", targets.len(), MAX_TARGETS)?;
    let mut seen = BTreeSet::new();
    for target in targets {
        if sight.name(*target)?.is_none() {
            return Err(EngineError::NotFound {
                entity: *target,
                element: None,
            });
        }
        load_creature(state, *target, None)?;
        if !seen.insert(*target) && shares_amounts(step.check) {
            return Err(malformed(
                "one roll for everybody reaches a creature only once",
            ));
        }
    }
    Ok(())
}

/// Takes the rolls of one command.
struct Table<'a> {
    state: &'a dyn WorkingSet,
    actor: PlayerId,
    sight: Sight<'a>,
    /// The actor is the DM, who may give every roll.
    may_all: bool,
    /// The creature that shoots, with the arrows that are gone.
    archer: Option<StatblockEntity>,
    /// What the engine rolled, as feed entries.
    rolls: Vec<FeedEntry>,
}

impl Table<'_> {
    /// An attack or a save.
    fn check(
        &mut self,
        effect: &mut PendingEffect,
        target: EffectTargetId,
        roll: &CheckRoll,
        env: &mut dyn CommandEnv,
    ) -> Result<(), EngineError> {
        let known = entry(effect, target)?.clone();
        let (stat, allowed) = match effect.step.check {
            EffectCheck::None { .. } => {
                return Err(malformed("the step has no attack and no save"));
            }
            EffectCheck::Attack { kind, .. } => (KnownStat::Attack(kind), effect.by == self.actor),
            EffectCheck::Save { ability, .. } => {
                (KnownStat::Save(ability), self.sight.writes(known.entity)?)
            }
        };
        if !allowed && !self.may_all {
            return Err(EngineError::Unauthorized {
                actor: self.actor,
                entity: Some(known.entity),
            });
        }
        let result = match roll {
            CheckRoll::Typed(result) => {
                if result.natural.is_some_and(|die| !(1..=20).contains(&die)) {
                    return Err(malformed("a d20 shows 1 to 20"));
                }
                *result
            }
            CheckRoll::Engine { .. } if known.roll.is_some() => return Ok(()),
            CheckRoll::Engine { mode, extra } => {
                let on_top = (*mode, extra.as_ref());
                self.roll_check(effect, known.entity, StatKey::Known(stat), on_top, env)?
            }
        };
        if known.roll.is_none() {
            self.shoot(effect)?;
        }
        entry(effect, target)?.roll = Some(result);
        Ok(())
    }

    /// Lets the engine roll an attack or the save of `target`.
    fn roll_check(
        &mut self,
        effect: &PendingEffect,
        target: EntityId,
        stat: StatKey,
        (mode, extra): (Option<RollHint>, Option<&DiceExpr>),
        env: &mut dyn CommandEnv,
    ) -> Result<D20Result, EngineError> {
        let (entity, bonus, target_dc) = match effect.step.check {
            EffectCheck::Attack { bonus, .. } => (effect.entity, Some(bonus), None),
            EffectCheck::Save { dc, .. } => (Some(target), None, Some(dc)),
            EffectCheck::None { .. } => (effect.entity, None, None),
        };
        let mut parts = match entity {
            Some(entity) => parts_of(self.state, entity, &stat, bonus, env)?,
            None => RollParts {
                flat: bonus.unwrap_or_default(),
                dice: Vec::new(),
                hint: RollHint::Normal,
            },
        };
        parts.hint = mode.unwrap_or(parts.hint);
        parts.dice.extend(extra.map(|dice| DiceTerm {
            source: None,
            expr: dice.clone(),
        }));
        let saves = matches!(effect.step.check, EffectCheck::Save { .. });
        let audience = if saves {
            self.save_audience(target)?
        } else {
            effect.audience
        };
        let context = RollContext {
            kind: stat_family(&stat),
            stat: Some(stat),
            target_dc,
        };
        let result = self.roll(&d20(&parts), (entity, context, audience), env)?;
        let die = result.terms.first().and_then(|term| {
            let mut dice = term.dice.iter();
            dice.find(|die| die.kept).map(|die| die.value)
        });
        Ok(D20Result {
            total: result.total,
            natural: die,
        })
    }

    /// Saves of the DM's creatures are nobody else's business.
    fn save_audience(&self, target: EntityId) -> Result<Audience, EngineError> {
        let campaign = self.state.campaign();
        let owner = load_statblock(self.state, target, None)?.owner;
        Ok(if authz::dm(campaign, owner) {
            Audience::RollerAndDm
        } else {
            campaign.settings.player_roll_audience_default
        })
    }

    /// The amounts of one target, or those that everybody shares.
    fn amounts(
        &mut self,
        effect: &mut PendingEffect,
        target: Option<EffectTargetId>,
        roll: &AmountRoll,
        env: &mut dyn CommandEnv,
    ) -> Result<(), EngineError> {
        if !self.may_all {
            author_or_dm(self.state, effect, self.actor)?;
        }
        if target.is_none() != shares_amounts(effect.step.check) {
            return Err(malformed(
                "the amounts are for everybody or for one target, as the step says",
            ));
        }
        let known = match target {
            Some(target) => Some(entry(effect, target)?.clone()),
            None => None,
        };
        if let Some(target) = &known
            && effects::landed(&effect.step, target) != Some(true)
        {
            return Err(malformed("amounts are rolled once the DM says it hits"));
        }
        let answered = match &known {
            Some(target) => target.amounts.is_some(),
            None => effect.shared.is_some(),
        };
        let rolled = match roll {
            AmountRoll::Typed(amounts) => {
                at_most("amounts", amounts.len(), 2 * MAX_AMOUNTS)?;
                if amounts.is_empty() || amounts.iter().any(|amount| amount.total < 0) {
                    return Err(malformed("an amount is a number from 0"));
                }
                amounts.clone()
            }
            AmountRoll::Engine { .. } if answered => return Ok(()),
            AmountRoll::Engine { extra } => {
                at_most("amounts", extra.len(), MAX_AMOUNTS)?;
                let critical = known
                    .as_ref()
                    .is_some_and(|target| effects::is_critical(&effect.step, target));
                let dice = effect.step.amounts.iter().chain(extra);
                let mut rolled = Vec::new();
                for amount in dice {
                    rolled.push(self.roll_amount(effect, amount.clone(), critical, env)?);
                }
                if rolled.is_empty() {
                    return Err(malformed("the step has nothing to roll"));
                }
                rolled
            }
        };
        match target {
            Some(target) => entry(effect, target)?.amounts = Some(rolled),
            None => effect.shared = Some(rolled),
        }
        Ok(())
    }

    fn roll_amount(
        &mut self,
        effect: &PendingEffect,
        mut amount: EffectAmount,
        critical: bool,
        env: &mut dyn CommandEnv,
    ) -> Result<RolledAmount, EngineError> {
        if critical {
            effects::double(&mut amount);
        }
        let plan = RollPlan {
            terms: vec![TermPlan {
                expr: amount.dice.clone(),
                source: None,
            }],
            expression: amount.dice,
        };
        let stat = effects::amount_key(amount.kind, amount.damage_type);
        let context = RollContext {
            kind: stat_family(&stat),
            stat: Some(stat),
            target_dc: None,
        };
        let about = (effect.entity, context, effect.audience);
        let result = self.roll(&plan, about, env)?;
        Ok(RolledAmount {
            kind: amount.kind,
            damage_type: amount.damage_type,
            total: result.total.max(0),
        })
    }

    /// Rolls `plan` and keeps the feed entry.
    fn roll(
        &mut self,
        plan: &RollPlan,
        (entity, context, audience): (Option<EntityId>, RollContext, Audience),
        env: &mut dyn CommandEnv,
    ) -> Result<DiceResult, EngineError> {
        dice::validate(&plan.expression)?;
        let result = env.roll(plan)?;
        let roll = Roll {
            id: env.new_id(),
            roller: self.actor,
            entity,
            ts: env.now(),
            expr: plan.expression.clone(),
            result: result.clone(),
            context: Some(context),
            audience,
        };
        self.rolls.push(dice_cmd::roll_entry(self.state, roll));
        Ok(result)
    }

    /// Takes the arrow of an attack, if it has one. An archer that is gone, or
    /// a quiver that is, stops nobody.
    fn shoot(&mut self, effect: &PendingEffect) -> Result<(), EngineError> {
        let EffectCheck::Attack {
            ammunition: Some(ammunition),
            ..
        } = effect.step.check
        else {
            return Ok(());
        };
        let Some(entity) = effect.entity else {
            return Ok(());
        };
        let mut archer = match self.archer.take() {
            Some(archer) => archer,
            None => load_statblock(self.state, entity, None)?,
        };
        match dice_cmd::shoot(&mut archer, ammunition) {
            Ok(_) | Err(EngineError::NotFound { .. }) => {}
            Err(error) => return Err(error),
        }
        self.archer = Some(archer);
        Ok(())
    }
}

/// Whether a result changes hit points at all.
fn changes_something(result: &HpResult) -> bool {
    result.damage != 0 || result.healing != 0 || result.temp_hp != 0 || result.exhaustion != 0
}

/// One hit on one creature: damage first, then what it gets back.
fn apply_result(
    state: &dyn WorkingSet,
    mut creature: StatblockEntity,
    result: &HpResult,
) -> Result<(StatblockEntity, hp::Blow), EngineError> {
    if result.damage < 0 || result.healing < 0 || result.temp_hp < 0 {
        return Err(malformed("a result has no negative numbers"));
    }
    let clock_s = state.campaign().time_of(creature.id);
    let mut blow = if result.damage > 0 {
        hp::take_damage(&mut creature, result.damage, clock_s)
    } else {
        hp::Blow::default()
    };
    if result.healing > 0 {
        let maximum = hp_maximum(&creature, clock_s);
        hp::heal(&mut creature, result.healing, maximum);
    }
    if result.temp_hp > 0 {
        hp::set_temp_hp(&mut creature, result.temp_hp);
    }
    if result.exhaustion > 0 {
        let level = creature.body.exhaustion.saturating_add(result.exhaustion);
        let level = level.min(DEADLY);
        creature.body.exhaustion = level;
        let text = format!("{} is worn out: exhaustion {level}", creature.name);
        blow.payloads.push(FeedPayload::Hint { text });
    }
    Ok((creature, blow))
}

/// Says to everybody who was hit, missed, failed or saved, and by whom. Hidden
/// creatures and those that the DM took out are not in it.
fn public_line(
    state: &dyn WorkingSet,
    effect: &PendingEffect,
    results: &[HpResult],
    env: &dyn CommandEnv,
) -> Result<Option<FeedEntry>, EngineError> {
    let campaign = state.campaign();
    let (mut reached, mut spared) = (Vec::new(), Vec::new());
    for target in &effect.targets {
        let is_in = results.iter().any(|result| result.entity == target.entity);
        let Some(landed) = effects::landed(&effect.step, target).filter(|_| is_in) else {
            continue;
        };
        let creature = load_statblock(state, target.entity, None)?;
        if let Some(name) = public_name(campaign, &creature) {
            if landed { &mut reached } else { &mut spared }.push(name);
        }
    }
    if reached.is_empty() && spared.is_empty() {
        return Ok(None);
    }
    let (reached_word, spared_word) = match effect.step.check {
        EffectCheck::None { .. } => ("On", "Not on"),
        EffectCheck::Attack { .. } => ("Hit", "Missed"),
        EffectCheck::Save { .. } => ("Failed", "Saved"),
    };
    let by = effect.entity.map(|id| load_statblock(state, id, None));
    // Whoever started it can be deleted by now.
    let by = by.and_then(Result::ok);
    let by = by.and_then(|creature| public_name(campaign, &creature));
    let by = by.map_or_else(String::new, |name| format!("{name}: "));
    let mut text = format!("{by}{}.", effect.name);
    for (word, names) in [(reached_word, reached), (spared_word, spared)] {
        if !names.is_empty() {
            text = format!("{text} {word}: {}.", names.join(", "));
        }
    }
    let clock_s = effect
        .entity
        .map_or(campaign.clock.now_s, |id| campaign.time_of(id));
    Ok(Some(FeedEntry {
        id: FeedEntryId::new(state.next_feed_id()),
        ts: env.now(),
        clock_s,
        actor: Some(effect.by),
        entity: effect.entity,
        audience: Audience::Public,
        payload: FeedPayload::Hint { text },
    }))
}

/// The name under which everybody knows a creature: that of a player's, or the
/// one in the order of a battle. `None` when it stands nowhere openly.
fn public_name(campaign: &Campaign, creature: &StatblockEntity) -> Option<String> {
    if !authz::dm(campaign, creature.owner) {
        return Some(creature.name.clone());
    }
    let paused = campaign.split.iter().flat_map(|split| &split.paused);
    let battles = paused
        .map(|group| &group.initiative)
        .chain([&campaign.initiative]);
    let mut rows = battles.flat_map(|battle| &battle.entries);
    rows.find(|row| row.entity == creature.id && !row.hidden)
        .map(|row| row.name.clone())
}

/// A changed campaign with changed creatures and new feed entries, which get
/// their positions here.
fn changes(
    state: &dyn WorkingSet,
    campaign: Campaign,
    creatures: impl Iterator<Item = StatblockEntity>,
    entries: Vec<FeedEntry>,
    env: &dyn CommandEnv,
) -> Transition {
    let mut transition = campaign_change(campaign);
    for creature in creatures {
        let mut document = AnyEntity::from(creature);
        stamp(&mut document, env.now());
        transition.events.push(Event::EntityChanged {
            id: document.id(),
            rev: document.rev(),
            kind: document.kind(),
        });
        transition.upserts.push(document);
    }
    let entries = (state.next_feed_id()..)
        .zip(entries)
        .map(|(id, entry)| FeedEntry {
            id: FeedEntryId::new(id),
            ..entry
        })
        .collect();
    let capacity = state.campaign().settings.feed_capacity;
    (transition.feed_appends, transition.feed_keep_from) = cap_feed(capacity, entries);
    if !transition.feed_appends.is_empty() {
        let ids = transition.feed_appends.iter().map(|entry| entry.id);
        let ids = ids.collect();
        transition.events.push(Event::FeedAppended { ids });
    }
    transition
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{
            CampaignBuilder,
            StatblockBuilder,
            literal::{content_ref, dice_pool},
        },
        types::{
            Abilities,
            Ability,
            AmountKind,
            AttackKind,
            CampaignTime,
            DamageType,
            Entity,
            EntityKind,
            InitiativeEntry,
            InventoryEntry,
            InventoryEntryId,
            InventoryItem,
            ItemState,
            NoteBody,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
            TurnUse,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{Command, apply_as},
        content::{EmptyReference, ReferenceSource},
        dice::tests::ScriptedRng,
        error::WarningCode,
        ports::store::{CampaignSnapshot, StatePatch},
        state::{LoadedCampaign, WorkingSetMut},
    };

    struct Dice(ScriptedRng);

    impl CommandEnv for Dice {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(1_750_000_000)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(&mut self, plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Ok(dice::roll(plan, &mut self.0))
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    /// Ada of a player against two ogres of the DM, all openly in a battle.
    struct World {
        state: LoadedCampaign,
        dm: PlayerId,
        player: PlayerId,
        ada: EntityId,
        ogres: [EntityId; 2],
    }

    fn creature(kind: EntityKind, name: &str, owner: PlayerId) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(20, 20);
        builder
            .build_entity(kind, EntityId::new(), name, owner)
            .expect("abilities and hp are set")
    }

    fn row(creature: &StatblockEntity, name: &str) -> InitiativeEntry {
        InitiativeEntry {
            entity: creature.id,
            name: name.to_owned(),
            owner: creature.owner,
            value: 10,
            hidden: false,
            turn: TurnUse::default(),
        }
    }

    impl World {
        fn new() -> Self {
            Self::with(|_, _| {})
        }

        /// `change` gets Ada and the ogres before the campaign starts.
        fn with(change: impl FnOnce(&mut StatblockEntity, &mut [StatblockEntity; 2])) -> Self {
            let mut campaign = CampaignBuilder::new("The table");
            let (dm, player) = (campaign.dm("Mara"), campaign.player("Ilya"));
            let mut campaign = campaign.build();
            let mut ada = creature(EntityKind::Pc, "Ada", player);
            let mut ogres = ["Ogre 1", "Ogre 2"].map(|name| creature(EntityKind::Npc, name, dm));
            change(&mut ada, &mut ogres);
            let ids = ogres.each_ref().map(|ogre| ogre.id);
            campaign.initiative.entries = vec![
                row(&ada, "Ada"),
                row(&ogres[0], "Ogre 1"),
                row(&ogres[1], "Ogre 2"),
            ];
            let ada_id = ada.id;
            let entities = [ada].into_iter().chain(ogres).map(AnyEntity::from);
            let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
                campaign,
                entities: entities.collect(),
                feed: Vec::new(),
                chat: Vec::new(),
            });
            Self {
                state,
                dm,
                player,
                ada: ada_id,
                ogres: ids,
            }
        }

        fn act(
            &mut self,
            actor: PlayerId,
            command: &Command,
            dice: &[u32],
        ) -> Result<Transition, EngineError> {
            let mut env = Dice(ScriptedRng::new(dice));
            let transition = apply_as(&self.state, command, &mut env, Some(actor))?;
            self.state.apply(&StatePatch {
                campaign: transition.campaign.as_ref(),
                upserts: transition.upserts.iter().collect(),
                removals: transition.removals.clone(),
                feed_appends: transition.feed_appends.iter().collect(),
                feed_keep_from: transition.feed_keep_from,
                ..StatePatch::default()
            });
            Ok(transition)
        }

        fn propose(&mut self, steps: Vec<EffectStep>, targets: &[EntityId]) -> EffectId {
            let command = proposal(Some(self.ada), steps, targets);
            self.act(self.player, &command, &[])
                .expect("she sees the ogres");
            self.only().id
        }

        fn only(&self) -> &PendingEffect {
            let [effect] = &self.state.campaign().effects[..] else {
                panic!("one effect waits");
            };
            effect
        }

        fn entry(&self, index: usize) -> EffectTargetId {
            self.only().targets[index].id
        }

        fn sheet(&self, id: EntityId) -> StatblockEntity {
            load_statblock(&self.state, id, None).expect("the creature is there")
        }

        fn settle(&mut self, results: Vec<HpResult>) -> Transition {
            let settle = Command::SettleEffect {
                effect: self.only().id,
                results,
                next: Vec::new(),
            };
            self.act(self.dm, &settle, &[]).expect("the DM applies")
        }
    }

    fn proposal(entity: Option<EntityId>, steps: Vec<EffectStep>, targets: &[EntityId]) -> Command {
        Command::ProposeEffect {
            entity,
            effect: Effect {
                name: " Test ".to_owned(),
                qualities: BTreeSet::new(),
                steps,
            },
            targets: targets.to_vec(),
            audience: None,
            spends: None,
        }
    }

    fn damage(count: i32, sides: i32) -> EffectAmount {
        EffectAmount {
            kind: AmountKind::Damage,
            damage_type: Some(DamageType::Fire),
            dice: dice_pool(count, sides),
        }
    }

    fn save(amounts: Vec<EffectAmount>) -> EffectStep {
        EffectStep {
            check: EffectCheck::Save {
                ability: Ability::Dexterity,
                dc: 13,
                half: true,
            },
            amounts,
            exhaustion: 0,
            everybody: false,
        }
    }

    fn shot(ammunition: Option<InventoryEntryId>) -> EffectStep {
        EffectStep {
            check: EffectCheck::Attack {
                kind: AttackKind::Ranged,
                bonus: 5,
                ammunition,
            },
            amounts: vec![damage(1, 8)],
            exhaustion: 0,
            everybody: false,
        }
    }

    fn engine(target: EffectTargetId) -> EffectAnswer {
        EffectAnswer::Check {
            target,
            roll: CheckRoll::Engine {
                mode: None,
                extra: None,
            },
        }
    }

    fn hurt(entity: EntityId, damage: i32) -> HpResult {
        HpResult {
            entity,
            damage,
            healing: 0,
            temp_hp: 0,
            exhaustion: 0,
        }
    }

    fn arrows(qty: i32) -> InventoryEntry {
        InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Ref(
                content_ref("test:item/arrows", "Arrows").expect("a reference"),
            ),
            qty,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    fn texts(transition: &Transition) -> Vec<&str> {
        let payloads = transition.feed_appends.iter().map(|entry| &entry.payload);
        payloads
            .filter_map(|payload| match payload {
                FeedPayload::Hint { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_proposal_that_makes_no_sense_is_refused() {
        let mut world = World::new();
        let (ada, [ogre, _]) = (world.ada, world.ogres);
        let mut refused = |steps: Vec<EffectStep>, targets: &[EntityId]| {
            let command = proposal(Some(ada), steps, targets);
            let error = world.act(world.player, &command, &[]);
            error.expect_err("it is refused")
        };
        let nothing = EffectStep {
            check: EffectCheck::None { each: false },
            amounts: Vec::new(),
            exhaustion: 0,
            everybody: false,
        };

        assert!(matches!(
            refused(Vec::new(), &[ogre]),
            EngineError::Malformed { .. }
        ));
        assert!(matches!(
            refused(vec![nothing], &[ogre]),
            EngineError::Malformed { .. }
        ));
        for (steps, targets) in [
            (vec![save(Vec::new()); MAX_STEPS + 1], vec![ogre]),
            (vec![save(vec![damage(1, 6); MAX_AMOUNTS + 1])], vec![ogre]),
            (vec![shot(None)], vec![ogre; MAX_TARGETS + 1]),
            (vec![save(vec![damage(100_000, 6)])], vec![ogre]),
        ] {
            assert!(matches!(
                refused(steps, &targets),
                EngineError::TooLarge { .. }
            ));
        }
        assert!(matches!(
            refused(vec![shot(Some(InventoryEntryId::new()))], &[ogre]),
            EngineError::NotFound { entity, .. } if entity == ada
        ));
    }

    #[test]
    fn a_name_is_trimmed_and_has_to_say_something() {
        let mut world = World::new();
        let targets = world.ogres;
        world.propose(vec![save(Vec::new())], &targets);
        assert_eq!(world.only().name, "Test");

        for name in ["  ".to_owned(), "x".repeat(MAX_NAME + 1)] {
            let command = Command::ProposeEffect {
                entity: None,
                effect: Effect {
                    qualities: BTreeSet::new(),
                    name,
                    steps: vec![save(Vec::new())],
                },
                targets: targets.to_vec(),
                audience: None,
                spends: None,
            };
            let refused = world.act(world.dm, &command, &[]);
            assert!(matches!(refused, Err(EngineError::Malformed { .. })));
        }
    }

    #[test]
    fn a_shot_from_nowhere_needs_no_arrow() {
        let mut world = World::new();
        let target = world.ogres[0];
        let from_a_quiver = proposal(None, vec![shot(Some(InventoryEntryId::new()))], &[target]);
        let refused = world.act(world.dm, &from_a_quiver, &[]);
        assert!(matches!(refused, Err(EngineError::Malformed { .. })));

        let trap = proposal(None, vec![shot(None)], &[target]);
        world.act(world.dm, &trap, &[]).expect("a trap shoots");
        let answer = Command::AnswerEffect {
            effect: world.only().id,
            answers: vec![engine(world.entry(0))],
        };
        world.act(world.dm, &answer, &[12]).expect("the DM rolls");
        let roll = world.only().targets[0].roll.expect("it was rolled");
        assert_eq!((roll.total, roll.natural), (17, Some(12)));
    }

    #[test]
    fn only_so_many_effects_wait() {
        let mut world = World::new();
        let command = proposal(Some(world.ada), vec![save(Vec::new())], &world.ogres);
        for _ in 0..MAX_WAITING {
            world
                .act(world.player, &command, &[])
                .expect("there is room");
        }

        let refused = world.act(world.player, &command, &[]);

        assert!(matches!(refused, Err(EngineError::TooLarge { .. })));
    }

    #[test]
    fn a_note_is_no_target() {
        let mut world = World::new();
        let note = Entity::builder(
            EntityKind::Note,
            EntityId::new(),
            "A letter",
            world.dm,
            NoteBody {
                text: String::new(),
            },
        );
        let note = AnyEntity::from(note.build().expect("a note has a note body"));
        world.state.apply(&StatePatch {
            upserts: vec![&note],
            ..StatePatch::default()
        });

        let command = proposal(None, vec![save(Vec::new())], &[note.id()]);
        let refused = world.act(world.dm, &command, &[]);

        assert!(matches!(refused, Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn each_shot_takes_an_arrow_and_a_correction_takes_none() {
        // Arrange
        let quiver = arrows(2);
        let entry = quiver.id;
        let mut world = World::with(|ada, _| ada.body.inventory.push(quiver));
        let [one, two] = world.ogres;
        let effect = world.propose(vec![shot(Some(entry))], &[one, two, two]);
        let targets = [0, 1, 2].map(|index| world.entry(index));

        // Act
        let answers = targets.map(engine).to_vec();
        let answer = Command::AnswerEffect { effect, answers };
        world
            .act(world.player, &answer, &[8, 9, 10])
            .expect("rolls");
        let typed = EffectAnswer::Check {
            target: targets[0],
            roll: CheckRoll::Typed(D20Result {
                total: 20,
                natural: Some(15),
            }),
        };
        let answer = Command::AnswerEffect {
            effect,
            answers: vec![typed],
        };
        world.act(world.player, &answer, &[]).expect("a correction");

        // Assert: the third shot is one from an empty quiver.
        let left = &world.sheet(world.ada).body.inventory[0];
        assert_eq!((left.qty, left.shot), (0, 2));
        assert_eq!(world.state.feed().len(), 3);
    }

    #[test]
    fn a_quiver_that_is_gone_stops_nobody() {
        let quiver = arrows(2);
        let entry = quiver.id;
        let mut world = World::with(|ada, _| ada.body.inventory.push(quiver));
        let target = world.ogres[0];
        let effect = world.propose(vec![shot(Some(entry))], &[target]);
        let mut ada = world.sheet(world.ada);
        ada.body.inventory.clear();
        let ada = AnyEntity::from(ada);
        world.state.apply(&StatePatch {
            upserts: vec![&ada],
            ..StatePatch::default()
        });

        let answer = Command::AnswerEffect {
            effect,
            answers: vec![engine(world.entry(0))],
        };
        world.act(world.player, &answer, &[8]).expect("she shot it");

        assert!(world.only().targets[0].roll.is_some());
    }

    #[test]
    fn an_answer_that_does_not_fit_is_refused() {
        // Arrange
        let mut world = World::new();
        let targets = world.ogres;
        let effect = world.propose(vec![save(vec![damage(1, 6)])], &targets);
        let (dm, player, target) = (world.dm, world.player, world.entry(0));
        let typed = |amounts: Vec<i32>| {
            let amounts = amounts.into_iter().map(|total| RolledAmount {
                kind: AmountKind::Damage,
                damage_type: None,
                total,
            });
            AmountRoll::Typed(amounts.collect())
        };
        let die = |natural| EffectAnswer::Check {
            target,
            roll: CheckRoll::Typed(D20Result {
                total: 12,
                natural: Some(natural),
            }),
        };
        let amounts = |target, roll| EffectAnswer::Amounts { target, roll };
        let mut refused = |actor, answer| {
            let answer = Command::AnswerEffect {
                effect,
                answers: vec![answer],
            };
            world.act(actor, &answer, &[]).expect_err("it is refused")
        };

        // Act and assert
        for answer in [
            die(0),
            die(21),
            amounts(Some(target), typed(vec![3])),
            amounts(None, typed(Vec::new())),
            amounts(None, typed(vec![4, -1])),
        ] {
            let error = refused(dm, answer.clone());
            assert!(matches!(error, EngineError::Malformed { .. }), "{answer:?}");
        }
        let error = refused(player, engine(target));
        assert!(matches!(error, EngineError::Unauthorized { .. }));
        let gone = EffectTargetId::new();
        let error = refused(dm, engine(gone));
        assert!(matches!(
            error,
            EngineError::EffectNotFound { target: Some(id), .. } if id == gone
        ));
    }

    fn tiring(exhaustion: u8) -> EffectStep {
        EffectStep {
            exhaustion,
            ..save(Vec::new())
        }
    }

    #[test]
    fn a_step_can_exhaust_whoever_it_reaches() {
        // Arrange
        let mut world = World::with(|ada, [ogre, _]| {
            ada.body.exhaustion = 5;
            ogre.body.defences.conditions = "exhaustion".to_owned();
        });
        let (ada, [ogre, other]) = (world.ada, world.ogres);
        let effect = world.propose(vec![tiring(2)], &[ada, ogre, other]);
        let typed = |target, total| EffectAnswer::Check {
            target,
            roll: CheckRoll::Typed(D20Result {
                total,
                natural: None,
            }),
        };
        let answer = Command::AnswerEffect {
            effect,
            answers: vec![
                typed(world.entry(0), 12),
                typed(world.entry(1), 12),
                typed(world.entry(2), 13),
            ],
        };
        world.act(world.dm, &answer, &[]).expect("the DM types");

        // Act
        let env = Dice(ScriptedRng::new(&[]));
        let views = effects::views(&world.state, env.reference(), world.dm);
        let views = views.expect("the DM looks");
        let results = views[0].targets.iter().map(|target| target.result);
        let results: Vec<_> = results.map(|it| it.expect("it is decided")).collect();
        let applied = world.settle(results.clone());

        // Assert
        let levels: Vec<_> = results.iter().map(|result| result.exhaustion).collect();
        assert_eq!(levels, [2, 0, 0], "one is immune, one saved");
        assert_eq!(world.sheet(ada).body.exhaustion, 6, "there is no seventh");
        assert_eq!(world.sheet(other).body.exhaustion, 0);
        assert!(texts(&applied).contains(&"Ada is worn out: exhaustion 6"));
        let too_much = proposal(None, vec![tiring(7)], &[ada]);
        let refused = world.act(world.dm, &too_much, &[]);
        assert!(matches!(refused, Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn amounts_without_a_check_refuse_a_check() {
        let mut world = World::new();
        let step = EffectStep {
            check: EffectCheck::None { each: false },
            amounts: vec![damage(1, 4)],
            exhaustion: 0,
            everybody: false,
        };
        let targets = world.ogres;
        let effect = world.propose(vec![step], &targets);

        let answer = Command::AnswerEffect {
            effect,
            answers: vec![engine(world.entry(0))],
        };
        let refused = world.act(world.player, &answer, &[]);

        assert!(matches!(refused, Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn a_step_without_amounts_has_nothing_to_roll_but_what_is_added() {
        // Arrange
        let mut world = World::new();
        let targets = world.ogres;
        let effect = world.propose(vec![save(Vec::new())], &targets);
        let roll = |extra| Command::AnswerEffect {
            effect,
            answers: vec![EffectAnswer::Amounts {
                target: None,
                roll: AmountRoll::Engine { extra },
            }],
        };

        // Act
        let nothing = world.act(world.player, &roll(Vec::new()), &[]);
        world
            .act(world.player, &roll(vec![damage(1, 6)]), &[5])
            .expect("one die is added");

        // Assert
        assert!(matches!(nothing, Err(EngineError::Malformed { .. })));
        let shared = world.only().shared.as_ref().expect("it was rolled");
        assert_eq!(shared[0].total, 5);
    }

    #[test]
    fn the_engine_adds_the_dice_and_the_choice_of_the_player() {
        // Arrange
        let mut world = World::new();
        let target = world.ogres[0];
        let effect = world.propose(vec![shot(None)], &[target]);
        let answer = Command::AnswerEffect {
            effect,
            answers: vec![EffectAnswer::Check {
                target: world.entry(0),
                roll: CheckRoll::Engine {
                    mode: Some(RollHint::Advantage),
                    extra: None,
                },
            }],
        };

        // Act
        world
            .act(world.player, &answer, &[4, 17])
            .expect("two dice");
        let again = world.act(world.player, &answer, &[]).expect("no more dice");

        // Assert
        let roll = world.only().targets[0].roll.expect("it was rolled");
        assert_eq!((roll.total, roll.natural), (22, Some(17)));
        assert!(again.campaign.is_none(), "nothing changed");
    }

    #[test]
    fn whoever_stays_a_target_keeps_the_roll() {
        // Arrange
        let mut world = World::new();
        let [one, two] = world.ogres;
        let effect = world.propose(vec![save(Vec::new())], &[one, two]);
        let kept = world.entry(1);
        let answer = Command::AnswerEffect {
            effect,
            answers: vec![engine(kept)],
        };
        world.act(world.dm, &answer, &[11]).expect("the DM rolls");
        let aim = |targets: Vec<EntityId>| Command::AimEffect { effect, targets };

        // Act
        world
            .act(world.dm, &aim(vec![world.ada, two]), &[])
            .expect("the DM aims");
        let same = world
            .act(world.dm, &aim(vec![world.ada, two]), &[])
            .expect("the same targets");

        // Assert
        let targets = &world.only().targets;
        assert_eq!(
            targets.iter().map(|t| t.entity).collect::<Vec<_>>(),
            [world.ada, two]
        );
        assert_eq!(targets[1].id, kept);
        assert_eq!(targets[1].roll.map(|roll| roll.total), Some(11));
        assert!(same.campaign.is_none());
    }

    #[test]
    fn a_verdict_that_is_already_given_changes_nothing() {
        let mut world = World::new();
        let target = world.ogres[0];
        let effect = world.propose(vec![shot(None)], &[target]);
        let judge = Command::JudgeEffect {
            effect,
            verdicts: vec![Verdict {
                target: world.entry(0),
                landed: true,
            }],
        };

        world.act(world.dm, &judge, &[]).expect("the DM decides");
        let again = world.act(world.dm, &judge, &[]).expect("again");

        assert!(again.campaign.is_none());
    }

    #[test]
    fn a_stranger_cannot_add_a_step_and_eight_are_enough() {
        let mut world = World::new();
        let target = world.ogres[0];
        let effect = world.propose(vec![save(Vec::new()); MAX_STEPS], &[target]);
        let extend = Command::ExtendEffect {
            effect,
            step: save(Vec::new()),
        };

        let too_many = world.act(world.player, &extend, &[]);
        let stranger = world.act(PlayerId::new(), &extend, &[]);

        assert!(matches!(too_many, Err(EngineError::TooLarge { .. })));
        assert!(matches!(stranger, Err(EngineError::Unauthorized { .. })));
    }

    #[test]
    fn everybody_hears_who_was_reached_under_the_name_they_know() {
        // Arrange: the DM has renamed one ogre since the battle began.
        let mut world = World::with(|_, ogres| ogres[1].name = "The traitor".to_owned());
        let [one, two] = world.ogres;
        let effect = world.propose(vec![save(vec![damage(1, 6)])], &[one, two, world.ada]);
        let answers = [0, 1, 2].map(|index| engine(world.entry(index))).to_vec();
        let answer = Command::AnswerEffect { effect, answers };
        let rolled = world
            .act(world.dm, &answer, &[3, 18, 19])
            .expect("the DM rolls all saves");

        // Act
        let settled = world.settle(vec![hurt(one, 4), hurt(two, 2), hurt(world.ada, 2)]);

        // Assert
        assert_eq!(
            texts(&settled),
            ["Ada: Test. Failed: Ogre 1. Saved: Ogre 2, Ada."]
        );
        let audiences = rolled.feed_appends.iter().map(|entry| entry.audience);
        assert!(audiences.eq([Audience::RollerAndDm; 3]));
        assert_eq!(settled.feed_appends[0].audience, Audience::Public);
    }

    #[test]
    fn a_hit_on_a_concentrating_creature_counts_once_each() {
        // Arrange
        let mut world = World::with(|_, ogres| {
            ogres[0].body.statuses.push(Status {
                id: StatusId::new(),
                kind: StatusKind::Concentration,
                name: "Bless".to_owned(),
                reference: None,
                text: None,
                started_at: CampaignTime::from_seconds(0),
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            });
        });
        let [ogre, other] = world.ogres;
        world.propose(vec![shot(None)], &[ogre, other]);

        // Act
        let hits = vec![hurt(ogre, 3), hurt(ogre, 30), hurt(ogre, 1), hurt(other, 0)];
        let settled = world.settle(hits);

        // Assert: one save, then it is over, and one warning for both blows.
        assert_eq!(texts(&settled), ["Concentration: CON save DC 10"]);
        let ended = settled.feed_appends.iter().filter(|entry| {
            matches!(&entry.payload, FeedPayload::ConcentrationEnded { name } if name == "Bless")
        });
        assert_eq!(ended.count(), 1);
        let ids = settled.feed_appends.iter().map(|entry| entry.id.get());
        assert!(ids.eq([1, 2]));
        let [warning] = &settled.warnings[..] else {
            panic!("one warning: {:?}", settled.warnings);
        };
        assert_eq!(warning.code, WarningCode::NegativeHp);
        assert!(
            warning.message.contains("more damage"),
            "{}",
            warning.message
        );
        assert_eq!(settled.upserts.len(), 1, "the other ogre is untouched");
    }

    #[test]
    fn a_hidden_attacker_is_not_named() {
        let mut world = World::new();
        let [lurker, _] = world.ogres;
        for (hidden, line) in [
            (false, "Ogre 1: Test. Failed: Ada."),
            (true, "Test. Failed: Ada."),
        ] {
            let hide = Command::SetInitiative {
                entity: lurker,
                value: 9,
                hidden: Some(hidden),
            };
            world.act(world.dm, &hide, &[]).expect("the DM may");
            let gas = proposal(Some(lurker), vec![save(vec![damage(1, 6)])], &[world.ada]);
            world.act(world.dm, &gas, &[]).expect("the DM may");
            let effect = world.only().id;
            let answers = vec![engine(world.entry(0))];
            let answer = Command::AnswerEffect { effect, answers };
            world.act(world.dm, &answer, &[2]).expect("the DM may");

            let settled = world.settle(vec![hurt(world.ada, 1)]);

            assert_eq!(texts(&settled), [line]);
        }
    }

    #[test]
    fn healing_and_temporary_hit_points_arrive_too() {
        let mut world = World::with(|ada, _| ada.body.hp.current = 5);
        let ada = world.ada;
        world.propose(vec![save(Vec::new())], &[ada]);

        world.settle(vec![HpResult {
            entity: ada,
            damage: 0,
            healing: 30,
            temp_hp: 6,
            exhaustion: 0,
        }]);

        let hp = &world.sheet(ada).body.hp;
        assert_eq!((hp.current, hp.temp), (20, 6));
    }

    #[test]
    fn a_result_or_a_next_step_that_makes_no_sense_changes_nothing() {
        let mut world = World::new();
        let [ogre, other] = world.ogres;
        let effect = world.propose(vec![save(Vec::new())], &[ogre]);
        for (results, next) in [
            (vec![hurt(ogre, 3), hurt(ogre, -1)], Vec::new()),
            (vec![hurt(ogre, 3)], vec![other]),
        ] {
            let settle = Command::SettleEffect {
                effect,
                results,
                next,
            };
            let refused = world.act(world.dm, &settle, &[]);
            assert!(matches!(refused, Err(EngineError::Malformed { .. })));
        }

        assert_eq!(world.sheet(ogre).body.hp.current, 20);
        assert_eq!(world.only().id, effect);
    }

    #[test]
    fn deleting_a_creature_takes_it_off_every_effect() {
        // Arrange
        let mut world = World::new();
        let [one, two] = world.ogres;
        world.propose(vec![save(Vec::new())], &[one, two]);
        let delete = |entity| Command::DeleteEntity {
            entity,
            expected_rev: None,
        };

        // Act and assert
        world.act(world.dm, &delete(one), &[]).expect("deleted");
        assert_eq!(world.only().targets.len(), 1);
        world
            .act(world.dm, &delete(world.ada), &[])
            .expect("deleted");
        assert_eq!(world.only().entity, None);
        world.act(world.dm, &delete(two), &[]).expect("deleted");
        assert!(world.state.campaign().effects.is_empty());
    }

    #[test]
    fn a_player_who_leaves_takes_their_effects_along() {
        let mut world = World::new();
        let targets = world.ogres;
        world.propose(vec![save(Vec::new())], &targets);
        let trap = proposal(None, vec![save(Vec::new())], &targets);
        world.act(world.dm, &trap, &[]).expect("the DM has a trap");

        let remove = Command::RemovePlayer {
            player: world.player,
            reassign_to: world.dm,
        };
        world
            .act(world.dm, &remove, &[])
            .expect("the player leaves");

        assert_eq!(world.only().by, world.dm);
    }

    #[test]
    fn who_saves_does_not_learn_of_an_unseen_source() {
        // Arrange: the first ogre is in ambush and breathes on Ada and the other one.
        let mut world = World::new();
        let mut campaign = world.state.campaign().clone();
        campaign.initiative.entries[1].hidden = true;
        world.state.apply(&StatePatch {
            campaign: Some(&campaign),
            ..StatePatch::default()
        });
        let save = EffectCheck::Save {
            ability: Ability::Dexterity,
            dc: 12,
            half: true,
        };
        let [ambusher, other] = world.ogres;
        let breath = vec![EffectStep {
            check: save,
            amounts: vec![damage(2, 6)],
            exhaustion: 0,
            everybody: false,
        }];
        let command = proposal(Some(ambusher), breath, &[world.ada, other]);
        world.act(world.dm, &command, &[]).expect("the DM may");
        let seen_by = |viewer| {
            let effects = crate::services::effects(&world.state, &EmptyReference, viewer);
            let [effect] = &effects.expect("a member reads")[..] else {
                panic!("one effect waits");
            };
            effect.clone()
        };

        // Act
        let (hers, all) = (seen_by(world.player), seen_by(world.dm));

        // Assert
        assert_eq!(hers.entity, None);
        assert_eq!(hers.step.check, save);
        assert!(hers.step.amounts.is_empty());
        let names: Vec<_> = hers.targets.iter().map(|target| &target.name).collect();
        assert_eq!(names, ["Ada"]);
        assert_eq!(all.entity, Some(ambusher));
        assert_eq!(all.targets.len(), 2);
    }

    /// An environment in which no die can be rolled.
    struct NoDice;

    impl CommandEnv for NoDice {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(1_750_000_000)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Err(EngineError::Environment {
                reason: "there are no dice".to_owned(),
            })
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    #[test]
    fn what_cannot_go_on_by_itself_does_not_stop_the_player() {
        // Arrange
        let mut world = World::new();
        let automatic = Command::SetAutomaticEffects { on: true };
        world.act(world.dm, &automatic, &[]).expect("the DM may");
        let again = world.act(world.dm, &automatic, &[]).expect("the DM may");
        assert!(again.campaign.is_none(), "it is on already");
        let fire = proposal(
            Some(world.ada),
            vec![save(vec![damage(1, 6)])],
            &world.ogres,
        );

        // Act
        let done = apply_as(&world.state, &fire, &mut NoDice, Some(world.player));

        // Assert: her effect waits with the saves of the ogres open.
        let campaign = done.expect("hers is fine").campaign.expect("it waits");
        let [effect] = &campaign.effects[..] else {
            panic!("one effect waits, not {:?}", campaign.effects);
        };
        assert!(effect.targets.iter().all(|target| target.roll.is_none()));
    }
}
