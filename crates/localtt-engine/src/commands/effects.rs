//! Effects on targets: starting one, its rolls, the verdict and what it does
//! (RFC-0007).

use localtt_core::types::{
    Audience,
    Campaign,
    Effect,
    EffectId,
    EffectStep,
    EntityId,
    PendingEffect,
    PlayerId,
};

use super::{CommandEnv, Transition};
use crate::{
    effects::{EffectAnswer, HpResult, Verdict},
    error::EngineError,
    state::WorkingSet,
};

/// The most targets of one effect.
const MAX_TARGETS: usize = 64;

/// The most steps of one effect.
const MAX_STEPS: usize = 8;

/// The most amounts of one step.
const MAX_AMOUNTS: usize = 8;

/// The most effects that wait at the same time.
const MAX_WAITING: usize = 50;

/// The fields of one [`super::Command::ProposeEffect`].
pub(super) struct Proposal<'a> {
    pub(super) entity: Option<EntityId>,
    pub(super) effect: &'a Effect,
    pub(super) targets: &'a [EntityId],
    pub(super) audience: Option<Audience>,
}

/// The `ProposeEffect` command: stores the first step and rolls nothing.
pub(super) fn propose_effect_command(
    _state: &dyn WorkingSet,
    _proposal: &Proposal<'_>,
    _actor: Option<PlayerId>,
    _env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `AnswerEffect` command: takes all of the rolls or none.
pub(super) fn answer_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _answers: &[EffectAnswer],
    _actor: Option<PlayerId>,
    _env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `JudgeEffect` command.
pub(super) fn judge_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _verdicts: &[Verdict],
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `AimEffect` command: whoever stays keeps their entry.
pub(super) fn aim_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _targets: &[EntityId],
    _env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `ExtendEffect` command.
pub(super) fn extend_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _step: &EffectStep,
    _actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `SettleEffect` command: every creature and the end of the step are one
/// transition.
pub(super) fn settle_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _results: &[HpResult],
    _next: &[EntityId],
    _env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    todo!()
}

/// The `WithdrawEffect` command.
pub(super) fn withdraw_effect_command(
    _state: &dyn WorkingSet,
    _effect: EffectId,
    _actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    todo!()
}

/// Checks a step before anything is stored.
fn check_step(_step: &EffectStep) -> Result<(), EngineError> {
    todo!()
}

/// Makes `step` wait for the rolls on `targets`.
fn begin(
    _from: PendingEffect,
    _step: EffectStep,
    _targets: &[EntityId],
    _env: &mut dyn CommandEnv,
) -> Result<PendingEffect, EngineError> {
    todo!()
}

/// Takes a deleted creature off every effect; an effect without targets is over.
pub(super) fn forget_creature(_campaign: &mut Campaign, _entity: EntityId) {
    todo!()
}

/// Ends the effects of a player who is removed.
pub(super) fn forget_player(_campaign: &mut Campaign, _player: PlayerId) {
    todo!()
}
