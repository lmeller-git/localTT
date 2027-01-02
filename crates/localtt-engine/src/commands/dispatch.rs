//! Command dispatch: one pure function from `(state, command)` to a [`Transition`].

use localtt_core::types::{AnyEntity, PlayerId};

use crate::{
    commands::{
        Command,
        CommandEnv,
        Transition,
        automatic,
        casting,
        chat,
        clock,
        consumption,
        creation,
        dice_cmd,
        editing,
        effects,
        files,
        groups,
        hp,
        initiative,
        inventory,
        players,
        resources,
        rests,
        sharing,
        spells,
        statuses,
        trading,
        travel,
        turn,
    },
    error::EngineError,
    state::WorkingSet,
};

/// The unauthenticated form: computes what should happen and what it costs with
/// no actor and no authorization pre-check. State is not modified.
///
/// Test support only: production code reaches commands through
/// [`Executor::plan_as`](crate::executor::Executor::plan_as), which checks the
/// actor first.
#[cfg(any(test, feature = "testing"))]
#[inline]
pub fn apply(
    state: &dyn WorkingSet,
    command: &Command,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    apply_as(state, command, env, None)
}

/// Computes one command's transition (see `docs/engine.md` section 4): U5
/// records the actor for roll attribution, and the actor-requiring handlers
/// reject `None`.
pub(crate) fn apply_as(
    state: &dyn WorkingSet,
    command: &Command,
    env: &mut dyn CommandEnv,
    actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    let transition = apply_one(state, command, env, actor)?;
    automatic::follow_up(state, command, transition, actor, env)
}

/// One command without what follows from it by itself.
pub(super) fn apply_one(
    state: &dyn WorkingSet,
    command: &Command,
    env: &mut dyn CommandEnv,
    actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    let mut transition = transition_of(state, command, env, actor)?;
    let before_it = state.campaign();
    let after_it = transition.campaign.as_ref().unwrap_or(before_it);
    for document in &mut transition.upserts {
        if let AnyEntity::Statblock(entity) = document
            && let Some(AnyEntity::Statblock(before)) = state.entity(entity.id)?
        {
            let (old, now) = (before_it.time_of(entity.id), after_it.time_of(entity.id));
            hp::follow_maximum(&before, old, entity, now);
        }
    }
    Ok(transition)
}

/// What the command itself does.
fn transition_of(
    state: &dyn WorkingSet,
    command: &Command,
    env: &mut dyn CommandEnv,
    actor: Option<PlayerId>,
) -> Result<Transition, EngineError> {
    match command {
        Command::AdvanceClock { by_seconds } => {
            clock::advance_clock_command(state, *by_seconds, env)
        }
        Command::SetClock { to } => clock::set_clock_command(state, *to, env),
        Command::SetInitiative {
            entity,
            value,
            hidden,
        } => initiative::set_initiative_command(state, *entity, *value, *hidden, actor),
        Command::RemoveInitiative { entity } => {
            initiative::remove_initiative_command(state, *entity)
        }
        Command::ClearInitiative => initiative::clear_initiative_command(state),
        Command::AdvanceInitiative => initiative::advance_initiative_command(state, env),
        Command::EndTurn { entity } => initiative::end_turn_command(state, *entity, actor, env),
        Command::SetInitiativeTurn { entity } => {
            initiative::set_initiative_turn_command(state, *entity, env)
        }
        Command::SetTurnUse {
            entity,
            part,
            tally,
        } => turn::set_turn_use_command(state, *entity, *part, *tally),
        Command::CreateEntity { entity } => {
            creation::create_entity_command(state, entity.as_ref().clone(), actor, env)
        }
        Command::ImportCharacter { character } => {
            creation::import_character_command(state, character.as_ref().clone(), actor, env)
        }
        Command::UpdateCharacter {
            entity,
            update,
            backup,
            expected_rev,
        } => {
            let before = editing::Before {
                rev: *expected_rev,
                backup: backup.as_ref(),
            };
            editing::update_character_command(state, *entity, update, &before, env)
        }
        Command::RenameEntity {
            entity,
            name,
            expected_rev,
        } => editing::rename_entity_command(state, *entity, name, *expected_rev, env),
        Command::EditText {
            entity,
            text,
            expected_rev,
        } => editing::edit_text_command(state, *entity, text, *expected_rev, env),
        Command::EditStatblock {
            entity,
            edit,
            expected_rev,
        } => editing::edit_statblock_command(state, *entity, edit, *expected_rev, env),
        Command::LevelUp {
            entity,
            choices,
            expected_rev,
        } => editing::level_up_command(state, *entity, choices, *expected_rev, env),
        Command::SetOverride {
            entity,
            stat,
            value,
            expected_rev,
        } => {
            editing::set_override_command(state, *entity, stat, value.as_ref(), *expected_rev, env)
        }
        Command::SetAcl {
            entity,
            acl,
            expected_rev,
        } => sharing::set_acl_command(state, *entity, acl, *expected_rev, env),
        Command::AttachFile { entity, file } => {
            files::attach_file_command(state, *entity, file, env)
        }
        Command::RemoveFile {
            entity,
            file,
            expected_rev,
        } => files::remove_file_command(state, *entity, *file, *expected_rev, env),
        Command::SetPortrait {
            entity,
            file,
            expected_rev,
        } => files::set_portrait_command(state, *entity, *file, *expected_rev, env),
        Command::DeleteEntity {
            entity,
            expected_rev,
        } => editing::delete_entity_command(state, *entity, *expected_rev, env),
        Command::AddInventoryItem {
            entity,
            item,
            qty,
            state: item_state,
            attuned,
            notes,
            unidentified,
            expected_rev,
        } => inventory::add_inventory_item_command(
            state,
            *entity,
            inventory::NewItem {
                item: item.as_ref().clone(),
                qty: *qty,
                state: *item_state,
                attuned: *attuned,
                notes: notes.clone(),
                unidentified: unidentified.clone(),
            },
            *expected_rev,
            env,
        ),
        Command::IdentifyItem {
            entity,
            entry,
            expected_rev,
        } => inventory::identify_item_command(state, *entity, *entry, *expected_rev, env),
        Command::EditInventoryItem {
            entity,
            entry,
            qty,
            state: item_state,
            attuned,
            notes,
            expected_rev,
        } => inventory::edit_inventory_item_command(
            state,
            *entity,
            *entry,
            inventory::ItemEdit {
                qty: *qty,
                state: *item_state,
                attuned: *attuned,
                notes: notes.clone(),
            },
            *expected_rev,
            env,
        ),
        Command::UseItem {
            entity,
            entry,
            expected_rev,
        } => consumption::use_item_command(state, *entity, *entry, *expected_rev, env),
        Command::CollectAmmunition {
            entity,
            entry,
            expected_rev,
        } => consumption::collect_ammunition_command(state, *entity, *entry, *expected_rev, env),
        Command::RemoveInventoryItem {
            entity,
            entry,
            expected_rev,
        } => inventory::remove_inventory_item_command(state, *entity, *entry, *expected_rev, env),
        Command::GiveHandout {
            handout,
            recipient,
            qty,
            expected_rev,
        } => {
            let gift = inventory::Gift {
                handout: *handout,
                recipient: *recipient,
                qty: *qty,
                expected_rev: *expected_rev,
            };
            inventory::give_handout_command(state, &gift, env)
        }
        Command::TransferItems {
            source,
            moves,
            recipient,
            destination,
            expected_source_rev,
            expected_destination_rev,
        } => trading::transfer_items_command(
            state,
            trading::ItemTransfer {
                source: *source,
                moves,
                recipient: *recipient,
                destination: *destination,
                expected_source_rev: *expected_source_rev,
                expected_destination_rev: *expected_destination_rev,
            },
            actor,
            env,
        ),
        Command::TransferCoins {
            source,
            amount,
            recipient,
            destination,
            expected_source_rev,
            expected_destination_rev,
        } => trading::transfer_coins_command(
            state,
            trading::CoinTransfer {
                source: *source,
                amount: *amount,
                recipient: *recipient,
                destination: *destination,
                expected_source_rev: *expected_source_rev,
                expected_destination_rev: *expected_destination_rev,
            },
            actor,
            env,
        ),
        Command::TransferEntity {
            entity,
            recipient,
            expected_rev,
        } => trading::transfer_entity_command(
            state,
            trading::EntityTransfer {
                entity: *entity,
                recipient: *recipient,
                expected_rev: *expected_rev,
            },
            actor,
            env,
        ),
        Command::AddStatus {
            entity,
            status,
            expected_rev,
        } => statuses::add_status_command(state, *entity, status, *expected_rev, env),
        Command::RemoveStatus {
            entity,
            status,
            expected_rev,
        } => statuses::remove_status_command(state, *entity, *status, *expected_rev, env),
        Command::EditStatusDuration {
            entity,
            status,
            duration,
            expected_rev,
        } => statuses::edit_status_duration_command(
            state,
            *entity,
            *status,
            duration,
            *expected_rev,
            env,
        ),
        Command::ApplyDamage {
            entity,
            amount,
            expected_rev,
        } => hp::apply_damage_command(state, *entity, *amount, *expected_rev, env),
        Command::Heal {
            entity,
            amount,
            expected_rev,
        } => hp::heal_command(state, *entity, *amount, *expected_rev, env),
        Command::SetTempHp {
            entity,
            amount,
            expected_rev,
        } => hp::set_temp_hp_command(state, *entity, *amount, *expected_rev, env),
        Command::SetDeathSaves {
            entity,
            value,
            expected_rev,
        } => hp::set_death_saves_command(state, *entity, *value, *expected_rev, env),
        Command::SpendResource {
            entity,
            resource,
            amount,
            expected_rev,
        } => resources::spend_resource_command(
            state,
            *entity,
            *resource,
            *amount,
            *expected_rev,
            env,
        ),
        Command::RestoreResource {
            entity,
            resource,
            amount,
            expected_rev,
        } => resources::restore_resource_command(
            state,
            *entity,
            *resource,
            *amount,
            *expected_rev,
            env,
        ),
        Command::AddResource {
            entity,
            name,
            kind,
            max,
            current,
            recharge,
            expected_rev,
        } => resources::add_resource_command(
            state,
            *entity,
            resources::NewResource {
                name,
                kind: *kind,
                max,
                current: *current,
                recharge: *recharge,
            },
            *expected_rev,
            env,
        ),
        Command::EditResource {
            entity,
            resource,
            name,
            max,
            current,
            recharge,
            expected_rev,
        } => resources::edit_resource_command(
            state,
            *entity,
            *resource,
            resources::ResourceEdit {
                name: name.clone(),
                max: max.clone(),
                current: *current,
                recharge: *recharge,
            },
            *expected_rev,
            env,
        ),
        Command::RemoveResource {
            entity,
            resource,
            expected_rev,
        } => resources::remove_resource_command(state, *entity, *resource, *expected_rev, env),
        Command::ShortRest {
            entity,
            advance_seconds,
            expected_rev,
        } => rests::short_rest_command(state, *entity, *advance_seconds, *expected_rev, env),
        Command::LongRest {
            entity,
            advance_seconds,
            expected_rev,
        } => rests::long_rest_command(state, *entity, *advance_seconds, *expected_rev, env),
        Command::Rest {
            rest,
            entities,
            advance_seconds,
            rations,
        } => {
            let table = rests::TableRest {
                rest: *rest,
                entities,
                advance_seconds: *advance_seconds,
                rations: *rations,
            };
            rests::table_rest_command(state, &table, env)
        }
        Command::Travel {
            entities,
            hours,
            saves,
        } => {
            let leg = travel::Leg {
                entities,
                hours: *hours,
                saves: *saves,
            };
            travel::travel_command(state, leg, actor, env)
        }
        Command::SplitParty { name, members } => groups::split_command(state, name, members, env),
        Command::SwitchGroup { group } => groups::switch_command(state, *group),
        Command::MeetGroup { group } => groups::meet_command(state, *group, env),
        Command::Roll {
            entity,
            spec,
            audience,
            ammunition,
        } => {
            let request = dice_cmd::RollRequest {
                entity: *entity,
                spec,
                audience: *audience,
                ammunition: *ammunition,
            };
            dice_cmd::roll_command(state, &request, actor, env)
        }
        Command::Say { voice, to, text } => chat::say_command(state, voice, to, text, actor, env),
        Command::CastSpell {
            entity,
            spell,
            slot,
            upcast_slots,
            material,
            concentrate,
            spends,
            expected_rev,
        } => casting::cast_spell_command(
            state,
            *entity,
            casting::Cast {
                spell: *spell,
                slot: *slot,
                upcast_slots: *upcast_slots,
                material: *material,
                concentrate: *concentrate,
                spends: *spends,
            },
            *expected_rev,
            env,
        ),
        Command::ProposeEffect {
            entity,
            effect,
            targets,
            audience,
            spends,
        } => {
            let proposal = effects::Proposal {
                entity: *entity,
                effect,
                targets,
                audience: *audience,
                spends: *spends,
            };
            effects::propose_effect_command(state, &proposal, actor, env)
        }
        Command::AnswerEffect { effect, answers } => {
            effects::answer_effect_command(state, *effect, answers, actor, env)
        }
        Command::JudgeEffect { effect, verdicts } => {
            effects::judge_effect_command(state, *effect, verdicts)
        }
        Command::AimEffect { effect, targets } => {
            effects::aim_effect_command(state, *effect, targets, actor, env)
        }
        Command::ExtendEffect { effect, step } => {
            effects::extend_effect_command(state, *effect, step, actor)
        }
        Command::SettleEffect {
            effect,
            results,
            next,
        } => {
            let settlement = effects::Settlement {
                effect: *effect,
                results,
                next,
            };
            effects::settle_effect_command(state, &settlement, actor, env)
        }
        Command::WithdrawEffect { effect } => {
            effects::withdraw_effect_command(state, *effect, actor)
        }
        Command::SetAutomaticEffects { on } => {
            Ok(automatic::set_automatic_effects_command(state, *on))
        }
        Command::AddSpell {
            entity,
            placement,
            spell,
            expected_rev,
        } => spells::add_spell_command(state, *entity, placement, spell, *expected_rev, env),
        Command::EditSpell {
            entity,
            spell,
            name,
            reference,
            level,
            prepared,
            expected_rev,
        } => spells::edit_spell_command(
            state,
            *entity,
            *spell,
            spells::SpellEdit {
                name,
                reference: reference.as_ref(),
                level: *level,
                prepared: *prepared,
            },
            *expected_rev,
            env,
        ),
        Command::RemoveSpell {
            entity,
            spell,
            expected_rev,
        } => spells::remove_spell_command(state, *entity, *spell, *expected_rev, env),
        Command::BeginConcentration {
            entity,
            status,
            expected_rev,
        } => casting::begin_concentration_command(state, *entity, status, *expected_rev, env),
        Command::EndConcentration {
            entity,
            expected_rev,
        } => casting::end_concentration_command(state, *entity, *expected_rev, env),
        Command::SpendHitDie {
            entity,
            resource,
            expected_rev,
            roll,
        } => {
            let spent = resources::SpentDie {
                entity: *entity,
                resource: *resource,
                expected_rev: *expected_rev,
                shown: *roll,
            };
            resources::spend_hit_die_command(state, spent, actor, env)
        }
        Command::AddPlayer {
            id,
            display_name,
            token_hash,
        } => players::add_player_command(state, *id, display_name, token_hash.as_ref(), env),
        Command::SetPlayerToken { player, token_hash } => {
            players::set_player_token_command(state, *player, token_hash.as_ref())
        }
        Command::MarkAgent { player, agent } => {
            players::mark_agent_command(state, *player, *agent, actor)
        }
        Command::RotateDmKey { player, token_hash } => {
            players::rotate_dm_key_command(state, *player, token_hash)
        }
        Command::RemovePlayer {
            player,
            reassign_to,
        } => players::remove_player_command(state, *player, *reassign_to, env),
    }
}
