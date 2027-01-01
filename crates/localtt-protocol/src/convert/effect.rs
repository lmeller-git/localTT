//! Conversions between the engine's effects on targets and their DTOs.

use localtt_engine::effects::{
    AmountAsk,
    AmountRoll,
    CheckRoll,
    DamageDefence,
    EffectAnswer,
    EffectTargetView,
    EffectView,
    HpResult,
    RollView,
    Verdict,
};

use crate::{
    AmountAskDto,
    AmountRollDto,
    CheckRollDto,
    DamageDefenceDto,
    EffectAnswerDto,
    EffectTargetViewDto,
    EffectViewDto,
    HpResultDto,
    RollViewDto,
    VerdictDto,
};

impl From<EffectAnswerDto> for EffectAnswer {
    #[inline]
    fn from(dto: EffectAnswerDto) -> Self {
        match dto {
            EffectAnswerDto::Check { target, roll } => Self::Check {
                target,
                roll: roll.into(),
            },
            EffectAnswerDto::Amounts { target, roll } => Self::Amounts {
                target,
                roll: roll.into(),
            },
        }
    }
}

impl From<CheckRollDto> for CheckRoll {
    #[inline]
    fn from(dto: CheckRollDto) -> Self {
        match dto {
            CheckRollDto::Person(result) => Self::Typed(result),
            CheckRollDto::Engine { mode, extra } => Self::Engine {
                mode: mode.map(Into::into),
                extra,
            },
        }
    }
}

impl From<AmountRollDto> for AmountRoll {
    #[inline]
    fn from(dto: AmountRollDto) -> Self {
        match dto {
            AmountRollDto::Person { amounts } => Self::Typed(amounts),
            AmountRollDto::Engine { extra } => Self::Engine { extra },
        }
    }
}

impl From<VerdictDto> for Verdict {
    #[inline]
    fn from(dto: VerdictDto) -> Self {
        Self {
            target: dto.target,
            landed: dto.landed,
        }
    }
}

impl From<HpResultDto> for HpResult {
    #[inline]
    fn from(dto: HpResultDto) -> Self {
        Self {
            entity: dto.entity,
            damage: dto.damage,
            healing: dto.healing,
            temp_hp: dto.temp_hp,
            exhaustion: dto.exhaustion,
        }
    }
}

impl From<HpResult> for HpResultDto {
    #[inline]
    fn from(result: HpResult) -> Self {
        Self {
            entity: result.entity,
            damage: result.damage,
            healing: result.healing,
            temp_hp: result.temp_hp,
            exhaustion: result.exhaustion,
        }
    }
}

impl From<EffectView> for EffectViewDto {
    #[inline]
    fn from(view: EffectView) -> Self {
        Self {
            id: view.id,
            by: view.by,
            entity: view.entity,
            name: view.name,
            qualities: view.qualities,
            step: view.step,
            further: view.further,
            asks: view.asks.into_iter().map(Into::into).collect(),
            targets: view.targets.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<AmountAsk> for AmountAskDto {
    #[inline]
    fn from(ask: AmountAsk) -> Self {
        Self {
            target: ask.target,
            dice: ask.dice,
        }
    }
}

impl From<EffectTargetView> for EffectTargetViewDto {
    #[inline]
    fn from(view: EffectTargetView) -> Self {
        Self {
            id: view.id,
            entity: view.entity,
            name: view.name,
            roll: view.roll.map(Into::into),
            suggested: view.suggested,
            landed: view.landed,
            amounts: view.amounts,
            defences: view.defences.into_iter().map(Into::into).collect(),
            remarks: view.remarks,
            result: view.result.map(Into::into),
        }
    }
}

impl From<DamageDefence> for DamageDefenceDto {
    #[inline]
    fn from(found: DamageDefence) -> Self {
        Self {
            damage_type: found.damage_type,
            defences: found.defences,
            because: found.because,
        }
    }
}

impl From<RollView> for RollViewDto {
    #[inline]
    fn from(view: RollView) -> Self {
        match view {
            RollView::Open => Self::Open,
            RollView::Rolled(result) => Self::Rolled(result),
            RollView::Secret => Self::Secret,
        }
    }
}
