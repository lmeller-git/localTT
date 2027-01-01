//! Transport DTOs shared by local-tt clients
//! (`docs/architecture.md` section 6).
//!
//! The engine and actor stay transport-free. This crate owns the tagged command
//! input, the stable error projection, and the view, content, sheet, health,
//! diagnostics, response and stream DTOs, plus `parse_dice`, the entry point to
//! core's dice notation parser that clients share. Diagnostic strings are never
//! serialized into error DTOs; unknown engine variants map to explicit
//! `Unknown` values.
//!
//! The DTOs depend on `localtt-core` only. The `engine` feature adds the
//! `From`/`TryFrom` conversions that name engine types (`convert`); the server
//! enables it, the browser client does not, so the WASM bundle never links the
//! engine.

#![deny(missing_docs)]

mod casting;
mod chat;
mod command;
mod content;
#[cfg(feature = "engine")]
mod convert;
mod creation;
mod diagnostics;
mod effect;
pub mod endpoint;
mod error;
mod event;
mod health;
mod level_up;
mod merge;
mod outcome;
mod packs;
pub mod play;
mod roster;
mod sheet;
mod view;

pub use self::{
    casting::{
        CastAttackDto,
        CastDto,
        CastEffectDto,
        CastPlanDto,
        CastRollDto,
        CastSaveDto,
        CastSlotDto,
        LeveledRollsDto,
        SlotChoiceDto,
        SpellComponentsDto,
        SpellMaterialDto,
        SpellRollKindDto,
    },
    chat::{ChatCursorDto, ChatMessageDto, ChatPageDto, VoiceDto},
    command::{
        CommandDto,
        ItemMoveDto,
        NewSpellDto,
        RollSpecDto,
        SpellPlacementDto,
        StatblockEditDto,
        StatusSpecDto,
        UnsupportedCommand,
    },
    content::{
        CatalogEntryDto,
        ChoiceOptionDto,
        ClassChoiceDto,
        ClassChoiceKindDto,
        ClassDataDto,
        ClassFeatureDto,
        ClassFeatureKindDto,
        ClassSpellcastingDto,
        ContentDataDto,
        ContentEntryDto,
        ContentKindDto,
        ContentSummaryDto,
        EntryFactsDto,
        FeatureDataDto,
        ItemTraitsDto,
        MonsterAttackDto,
        MonsterDataDto,
        MonsterTraitsDto,
        MulticlassDto,
        ScoreRequirementDto,
        SkillChoiceDto,
        SourceInfoDto,
        SpellDataDto,
        SpellSummaryDto,
        SpellTraitsDto,
        SubclassDataDto,
        SubclassSpellsDto,
    },
    creation::{
        BackgroundOfferDto,
        CharacterDraftDto,
        CreationPlanDto,
        EquipmentOfferDto,
        EquipmentOptionDto,
        EquipmentPickDto,
        KnownRaceDto,
        NewCharacterDto,
        OriginDto,
        PersonDto,
        RaceCantripDto,
        RaceOfferDto,
        StartingEquipmentDto,
        SupplyDto,
        TrainingKindDto,
        TrainingOfferDto,
        TrainingPickDto,
        TraitOptionsDto,
        UndecidedDto,
    },
    diagnostics::{ActorStatsDto, DiagnosticsDto, ToolCallDto},
    effect::{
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
    },
    error::{ErrorBody, ErrorCode, ErrorResponse, HttpStatus},
    event::{ElementRefDto, EventDto, WarningCodeDto, WarningDto},
    health::{HealthDto, PROTOCOL_VERSION},
    level_up::{
        HitPointGainDto,
        KeptNumberDto,
        LearnsDto,
        LevelInDto,
        LevelUpDto,
        LevelUpPlanDto,
        MissingDto,
        NumberChangeDto,
        OffersDto,
        OptionPickDto,
        OptionPoolDto,
        RequirementDto,
        SpellOfferDto,
        SpellPoolDto,
        SubclassOfferDto,
        TrackerChangeDto,
    },
    merge::{
        CharacterUpdateDto,
        MergeChoicesDto,
        MergePlanDto,
        PartDto,
        UpdateCharacterRequest,
        UpdateOfferDto,
    },
    outcome::{CommandOutcomeDto, ExecutedDto, FeedPageDto, StreamEventDto},
    packs::{
        DraftRequestDto,
        EntryFileDto,
        KeepEntryDto,
        KeptEntryDto,
        PackChoiceDto,
        PackDto,
        PacksDto,
    },
    roster::{CreateRosterEntryRequest, InviteDto},
    sheet::{
        AmmunitionDto,
        CarriedDto,
        ContributionDto,
        ContributionOpDto,
        ContributionSourceDto,
        CountDto,
        DerivedAttackDto,
        DerivedDefenceDto,
        DerivedResourceDto,
        DerivedSheetDto,
        DerivedValueDto,
        FindingDto,
        ImportedSheetDto,
        LeftOutDto,
        PactSlotsDto,
        RollHintDto,
        SheetCheckDto,
        SheetViewDto,
        SlotMaximaDto,
        UnreadDto,
        WeaponAttackKindDto,
        WeaponProficiencyDto,
    },
    view::{
        CampaignSettingsViewDto,
        CampaignViewDto,
        EntityViewBodyDto,
        EntityViewDto,
        FeedEntryViewDto,
        GroupViewDto,
        HandoutViewDto,
        InitiativeEntryViewDto,
        InitiativeViewDto,
        NoteViewDto,
        ProficienciesViewDto,
        RosterAdminEntryDto,
        RosterEntryViewDto,
        StatblockViewDto,
    },
};

/// Parses dice notation with the shared validated grammar (`localtt_core::dice`).
///
/// Client adapters that build [`CommandDto::Roll`] use this instead of carrying
/// a second parser. Errors are display strings; the server still validates the
/// expression after deserialization.
///
/// # Errors
///
/// Returns the engine's syntax or range message when `notation` is malformed.
#[inline]
pub fn parse_dice(notation: &str) -> Result<localtt_core::types::DiceExpr, String> {
    localtt_core::dice::parse(notation).map_err(|error| error.to_string())
}

#[cfg(all(test, feature = "engine"))]
mod tests;
