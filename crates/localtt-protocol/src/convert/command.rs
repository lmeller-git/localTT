//! Conversions between the engine's `command` types and their DTOs.

use localtt_engine::{
    casting::CastSlot,
    commands::{Command, ItemMove, NewSpell, RollSpec, SpellPlacement, StatblockEdit, StatusSpec},
};

use crate::{
    CommandDto,
    ItemMoveDto,
    NewSpellDto,
    RollSpecDto,
    SpellPlacementDto,
    StatblockEditDto,
    StatusSpecDto,
    UnsupportedCommand,
};

impl From<ItemMoveDto> for ItemMove {
    #[inline]
    fn from(dto: ItemMoveDto) -> Self {
        Self {
            entry: dto.entry,
            qty: dto.qty,
        }
    }
}

impl From<SpellPlacementDto> for SpellPlacement {
    #[inline]
    fn from(dto: SpellPlacementDto) -> Self {
        match dto {
            SpellPlacementDto::Existing { block } => Self::Existing(block),
            SpellPlacementDto::New { source, ability } => Self::New { source, ability },
        }
    }
}

impl From<NewSpellDto> for NewSpell {
    #[inline]
    fn from(dto: NewSpellDto) -> Self {
        Self {
            name: dto.name,
            reference: dto.reference,
            level: dto.level,
            prepared: dto.prepared,
        }
    }
}

impl From<StatblockEditDto> for StatblockEdit {
    #[inline]
    fn from(dto: StatblockEditDto) -> Self {
        Self {
            abilities: dto.abilities,
            hp_max: dto.hp_max,
            hp_current: dto.hp_current,
            hp_temp: dto.hp_temp,
            speed: dto.speed,
            levels: dto.levels,
            saves: dto.saves,
            skills: dto.skills,
            senses: dto.senses,
            defences: dto.defences,
            exhaustion: dto.exhaustion,
            inspiration: dto.inspiration,
            identity: dto.identity,
            size: dto.size,
            creature_type: dto.creature_type,
            cr: dto.cr,
            armor: dto.armor,
            weapons: dto.weapons,
            tools: dto.tools,
            languages: dto.languages,
            coins: dto.coins,
            biography: dto.biography,
            attacks: dto.attacks,
            features: dto.features,
        }
    }
}

impl From<StatusSpecDto> for StatusSpec {
    #[inline]
    fn from(dto: StatusSpecDto) -> Self {
        Self {
            kind: dto.kind,
            name: dto.name,
            reference: dto.reference,
            text: dto.text,
            duration: dto.duration,
            source: dto.source,
            modifiers: dto.modifiers,
        }
    }
}

impl From<RollSpecDto> for RollSpec {
    #[inline]
    fn from(dto: RollSpecDto) -> Self {
        match dto {
            RollSpecDto::Expression { expr, target } => Self::Expression { expr, target },
            RollSpecDto::Check {
                stat,
                target_dc,
                bonus,
            } => Self::Check {
                stat,
                target_dc,
                bonus,
            },
        }
    }
}

impl TryFrom<CommandDto> for Command {
    type Error = UnsupportedCommand;

    #[inline]
    fn try_from(dto: CommandDto) -> Result<Self, Self::Error> {
        match dto {
            CommandDto::AdvanceClock { by_seconds } => Ok(Self::AdvanceClock { by_seconds }),
            CommandDto::SetClock { to } => Ok(Self::SetClock { to }),
            CommandDto::SetInitiative {
                entity,
                value,
                hidden,
            } => Ok(Self::SetInitiative {
                entity,
                value,
                hidden,
            }),
            CommandDto::RemoveInitiative { entity } => Ok(Self::RemoveInitiative { entity }),
            CommandDto::ClearInitiative => Ok(Self::ClearInitiative),
            CommandDto::AdvanceInitiative => Ok(Self::AdvanceInitiative),
            CommandDto::EndTurn { entity } => Ok(Self::EndTurn { entity }),
            CommandDto::SetTurnUse {
                entity,
                part,
                tally,
            } => Ok(Self::SetTurnUse {
                entity,
                part,
                tally,
            }),
            CommandDto::SetInitiativeTurn { entity } => Ok(Self::SetInitiativeTurn { entity }),
            CommandDto::CreateEntity { entity } => Ok(Self::CreateEntity { entity }),
            CommandDto::ImportCharacter { character } => Ok(Self::ImportCharacter { character }),
            CommandDto::RenameEntity {
                entity,
                name,
                expected_rev,
            } => Ok(Self::RenameEntity {
                entity,
                name,
                expected_rev,
            }),
            CommandDto::EditText {
                entity,
                text,
                expected_rev,
            } => Ok(Self::EditText {
                entity,
                text,
                expected_rev,
            }),
            CommandDto::EditStatblock {
                entity,
                edit,
                expected_rev,
            } => Ok(Self::EditStatblock {
                entity,
                edit: Box::new((*edit).into()),
                expected_rev,
            }),
            CommandDto::LevelUp {
                entity,
                choices,
                expected_rev,
            } => Ok(Self::LevelUp {
                entity,
                choices: Box::new((*choices).into()),
                expected_rev,
            }),
            CommandDto::SetOverride {
                entity,
                stat,
                value,
                expected_rev,
            } => Ok(Self::SetOverride {
                entity,
                stat,
                value,
                expected_rev,
            }),
            CommandDto::SetAcl {
                entity,
                acl,
                expected_rev,
            } => Ok(Self::SetAcl {
                entity,
                acl,
                expected_rev,
            }),
            CommandDto::RemoveFile {
                entity,
                file,
                expected_rev,
            } => Ok(Self::RemoveFile {
                entity,
                file,
                expected_rev,
            }),
            CommandDto::SetPortrait {
                entity,
                file,
                expected_rev,
            } => Ok(Self::SetPortrait {
                entity,
                file,
                expected_rev,
            }),
            CommandDto::DeleteEntity {
                entity,
                expected_rev,
            } => Ok(Self::DeleteEntity {
                entity,
                expected_rev,
            }),
            CommandDto::AddInventoryItem {
                entity,
                item,
                qty,
                state,
                attuned,
                notes,
                unidentified,
                expected_rev,
            } => Ok(Self::AddInventoryItem {
                entity,
                item,
                qty,
                state,
                attuned,
                notes,
                unidentified,
                expected_rev,
            }),
            CommandDto::IdentifyItem {
                entity,
                entry,
                expected_rev,
            } => Ok(Self::IdentifyItem {
                entity,
                entry,
                expected_rev,
            }),
            CommandDto::EditInventoryItem {
                entity,
                entry,
                qty,
                state,
                attuned,
                notes,
                expected_rev,
            } => Ok(Self::EditInventoryItem {
                entity,
                entry,
                qty,
                state,
                attuned,
                notes,
                expected_rev,
            }),
            CommandDto::UseItem {
                entity,
                entry,
                expected_rev,
            } => Ok(Self::UseItem {
                entity,
                entry,
                expected_rev,
            }),
            CommandDto::CollectAmmunition {
                entity,
                entry,
                expected_rev,
            } => Ok(Self::CollectAmmunition {
                entity,
                entry,
                expected_rev,
            }),
            CommandDto::RemoveInventoryItem {
                entity,
                entry,
                expected_rev,
            } => Ok(Self::RemoveInventoryItem {
                entity,
                entry,
                expected_rev,
            }),
            CommandDto::GiveHandout {
                handout,
                recipient,
                qty,
                expected_rev,
            } => Ok(Self::GiveHandout {
                handout,
                recipient,
                qty,
                expected_rev,
            }),
            CommandDto::TransferItems {
                source,
                moves,
                recipient,
                destination,
                expected_source_rev,
                expected_destination_rev,
            } => Ok(Self::TransferItems {
                source,
                moves: moves.into_iter().map(ItemMove::from).collect(),
                recipient,
                destination,
                expected_source_rev,
                expected_destination_rev,
            }),
            CommandDto::TransferCoins {
                source,
                amount,
                recipient,
                destination,
                expected_source_rev,
                expected_destination_rev,
            } => Ok(Self::TransferCoins {
                source,
                amount,
                recipient,
                destination,
                expected_source_rev,
                expected_destination_rev,
            }),
            CommandDto::TransferEntity {
                entity,
                recipient,
                expected_rev,
            } => Ok(Self::TransferEntity {
                entity,
                recipient,
                expected_rev,
            }),
            CommandDto::AddStatus {
                entity,
                status,
                expected_rev,
            } => Ok(Self::AddStatus {
                entity,
                status: status.into(),
                expected_rev,
            }),
            CommandDto::RemoveStatus {
                entity,
                status,
                expected_rev,
            } => Ok(Self::RemoveStatus {
                entity,
                status,
                expected_rev,
            }),
            CommandDto::EditStatusDuration {
                entity,
                status,
                duration,
                expected_rev,
            } => Ok(Self::EditStatusDuration {
                entity,
                status,
                duration,
                expected_rev,
            }),
            CommandDto::ApplyDamage {
                entity,
                amount,
                expected_rev,
            } => Ok(Self::ApplyDamage {
                entity,
                amount,
                expected_rev,
            }),
            CommandDto::Heal {
                entity,
                amount,
                expected_rev,
            } => Ok(Self::Heal {
                entity,
                amount,
                expected_rev,
            }),
            CommandDto::SetTempHp {
                entity,
                amount,
                expected_rev,
            } => Ok(Self::SetTempHp {
                entity,
                amount,
                expected_rev,
            }),
            CommandDto::SetDeathSaves {
                entity,
                value,
                expected_rev,
            } => Ok(Self::SetDeathSaves {
                entity,
                value,
                expected_rev,
            }),
            CommandDto::SpendResource {
                entity,
                resource,
                amount,
                expected_rev,
            } => Ok(Self::SpendResource {
                entity,
                resource,
                amount,
                expected_rev,
            }),
            CommandDto::RestoreResource {
                entity,
                resource,
                amount,
                expected_rev,
            } => Ok(Self::RestoreResource {
                entity,
                resource,
                amount,
                expected_rev,
            }),
            CommandDto::AddResource {
                entity,
                name,
                kind,
                max,
                current,
                recharge,
                expected_rev,
            } => Ok(Self::AddResource {
                entity,
                name,
                kind,
                max,
                current,
                recharge,
                expected_rev,
            }),
            CommandDto::EditResource {
                entity,
                resource,
                name,
                max,
                current,
                recharge,
                expected_rev,
            } => Ok(Self::EditResource {
                entity,
                resource,
                name,
                max,
                current,
                recharge,
                expected_rev,
            }),
            CommandDto::RemoveResource {
                entity,
                resource,
                expected_rev,
            } => Ok(Self::RemoveResource {
                entity,
                resource,
                expected_rev,
            }),
            CommandDto::ShortRest {
                entity,
                advance_seconds,
                expected_rev,
            } => Ok(Self::ShortRest {
                entity,
                advance_seconds,
                expected_rev,
            }),
            CommandDto::LongRest {
                entity,
                advance_seconds,
                expected_rev,
            } => Ok(Self::LongRest {
                entity,
                advance_seconds,
                expected_rev,
            }),
            CommandDto::Rest {
                rest,
                entities,
                advance_seconds,
                rations,
            } => Ok(Self::Rest {
                rest,
                entities,
                advance_seconds,
                rations,
            }),
            CommandDto::Travel {
                entities,
                hours,
                saves,
            } => Ok(Self::Travel {
                entities,
                hours,
                saves,
            }),
            CommandDto::SplitParty { name, members } => Ok(Self::SplitParty { name, members }),
            CommandDto::SwitchGroup { group } => Ok(Self::SwitchGroup { group }),
            CommandDto::MeetGroup { group } => Ok(Self::MeetGroup { group }),
            CommandDto::Roll {
                entity,
                spec,
                audience,
                ammunition,
            } => Ok(Self::Roll {
                entity,
                spec: spec.into(),
                audience,
                ammunition,
            }),
            CommandDto::Say { voice, to, text } => Ok(Self::Say {
                voice: voice.into(),
                to,
                text,
            }),
            CommandDto::MarkAgent { player, agent } => Ok(Self::MarkAgent { player, agent }),
            CommandDto::SetAutomaticEffects { on } => Ok(Self::SetAutomaticEffects { on }),
            CommandDto::CastSpell {
                entity,
                spell,
                slot,
                upcast_slots,
                material,
                concentrate,
                spends,
                expected_rev,
            } => Ok(Self::CastSpell {
                entity,
                spell,
                slot: slot.map(CastSlot::from),
                upcast_slots,
                material,
                concentrate,
                spends,
                expected_rev,
            }),
            CommandDto::ProposeEffect {
                entity,
                effect,
                targets,
                audience,
                spends,
            } => Ok(Self::ProposeEffect {
                entity,
                effect,
                targets,
                audience,
                spends,
            }),
            CommandDto::AnswerEffect { effect, answers } => Ok(Self::AnswerEffect {
                effect,
                answers: answers.into_iter().map(Into::into).collect(),
            }),
            CommandDto::JudgeEffect { effect, verdicts } => Ok(Self::JudgeEffect {
                effect,
                verdicts: verdicts.into_iter().map(Into::into).collect(),
            }),
            CommandDto::AimEffect { effect, targets } => Ok(Self::AimEffect { effect, targets }),
            CommandDto::ExtendEffect { effect, step } => Ok(Self::ExtendEffect { effect, step }),
            CommandDto::SettleEffect {
                effect,
                results,
                next,
            } => Ok(Self::SettleEffect {
                effect,
                results: results.into_iter().map(Into::into).collect(),
                next,
            }),
            CommandDto::WithdrawEffect { effect } => Ok(Self::WithdrawEffect { effect }),
            CommandDto::AddSpell {
                entity,
                placement,
                spell,
                expected_rev,
            } => Ok(Self::AddSpell {
                entity,
                placement: placement.into(),
                spell: spell.into(),
                expected_rev,
            }),
            CommandDto::EditSpell {
                entity,
                spell,
                name,
                reference,
                level,
                prepared,
                expected_rev,
            } => Ok(Self::EditSpell {
                entity,
                spell,
                name,
                reference,
                level,
                prepared,
                expected_rev,
            }),
            CommandDto::RemoveSpell {
                entity,
                spell,
                expected_rev,
            } => Ok(Self::RemoveSpell {
                entity,
                spell,
                expected_rev,
            }),
            CommandDto::BeginConcentration {
                entity,
                status,
                expected_rev,
            } => Ok(Self::BeginConcentration {
                entity,
                status: status.into(),
                expected_rev,
            }),
            CommandDto::EndConcentration {
                entity,
                expected_rev,
            } => Ok(Self::EndConcentration {
                entity,
                expected_rev,
            }),
            CommandDto::SpendHitDie {
                entity,
                resource,
                expected_rev,
                roll,
            } => Ok(Self::SpendHitDie {
                entity,
                resource,
                expected_rev,
                roll,
            }),
            CommandDto::Unknown => Err(UnsupportedCommand),
        }
    }
}
