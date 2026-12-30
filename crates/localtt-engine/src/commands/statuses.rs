//! Statuses: the provisional concentration helper and, from the U3 implement
//! phase, the status command effects (see `docs/engine.md` section 2).

use localtt_core::types::{
    AnyEntity,
    CampaignTime,
    EntityId,
    StatblockEntity,
    Status,
    StatusDuration,
    StatusId,
    StatusKind,
};

use super::{CommandEnv, StatusSpec, Transition, load_creature, load_statblock, one_upsert, stamp};
use crate::{
    content::{ReferenceSource, materialize_content},
    error::{ElementRef, EngineError, Warning, WarningCode},
    rules::{self, RulesContext},
    state::WorkingSet,
};

/// Begins concentration: replaces any existing concentration status
/// (RFC-0001 5.4, command-layer semantics).
///
/// This is the "one concentration at a time" spelling. The
/// [`AddStatus`](crate::commands::Command::AddStatus) command with
/// `kind == Concentration` is the U3 wire spelling: it appends and warns
/// `MultipleConcentration` on a second status instead of replacing.
#[cfg(any(test, feature = "testing"))]
#[inline]
pub fn begin_concentration(entity: &mut StatblockEntity, status: Status) {
    entity
        .body
        .statuses
        .retain(|s| s.kind != StatusKind::Concentration);
    entity.body.statuses.push(status);
}

/// The `AddStatus` command (5.4): mints the id, stamps `started_at` from the
/// campaign clock, and warns when a concentration status is already active.
pub(super) fn add_status_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    spec: &StatusSpec,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_creature(state, entity, expected_rev)?;
    let now = state.campaign().time_of(entity);
    let mut warnings = Vec::new();
    if spec.kind == StatusKind::Concentration && has_active_concentration(&statblock, now) {
        warnings.push(Warning {
            code: WarningCode::MultipleConcentration,
            message: format!("{} is already concentrating", statblock.name),
            entity: Some(entity),
            element: None,
        });
    }
    if spec.kind != StatusKind::Concentration {
        warnings.extend(immunity_warning(
            &statblock,
            &spec.name,
            now,
            env.reference(),
        )?);
    }
    statblock.body.statuses.push(Status {
        id: env.new_id(),
        kind: spec.kind,
        name: spec.name.clone(),
        reference: spec.reference.clone(),
        text: spec.text.clone(),
        started_at: now,
        duration: spec.duration.clone(),
        source: spec.source.clone(),
        modifiers: spec.modifiers.clone(),
    });
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, warnings))
}

/// The warning about a status that `statblock` is immune to; `None` when it is
/// not. The status is put on the sheet all the same.
pub(super) fn immunity_warning(
    statblock: &StatblockEntity,
    status: &str,
    now: CampaignTime,
    reference: &dyn ReferenceSource,
) -> Result<Option<Warning>, EngineError> {
    let content = materialize_content(statblock, reference)?;
    let context = RulesContext {
        now,
        content: &content,
    };
    let immunity = rules::immunity_to(statblock, status, &context);
    Ok(immunity.map(|immunity| {
        let by = immunity
            .label
            .map_or_else(String::new, |label| format!(" by {label}"));
        Warning {
            code: WarningCode::Immune,
            message: format!("{} is immune{by}: {status}", statblock.name),
            entity: Some(statblock.id),
            element: None,
        }
    }))
}

/// A concentration status is active while the soft-expiry predicate
/// (`now < expires_at`, 5.2) holds: an expired status kept on the sheet does
/// not block a new concentration and does not ask for a save hint.
pub(super) fn has_active_concentration(statblock: &StatblockEntity, now: CampaignTime) -> bool {
    statblock.body.statuses.iter().any(|status| {
        status.kind == StatusKind::Concentration
            && !matches!(
                &status.duration,
                StatusDuration::Timed { expires_at } if now >= *expires_at
            )
    })
}

/// The `RemoveStatus` command (5.4): the status must be on the sheet.
pub(super) fn remove_status_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    status: StatusId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    if !statblock
        .body
        .statuses
        .iter()
        .any(|candidate| candidate.id == status)
    {
        return Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Status(status)),
        });
    }
    statblock
        .body
        .statuses
        .retain(|candidate| candidate.id != status);
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `EditStatusDuration` command (5.4): replaces the duration in place.
pub(super) fn edit_status_duration_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    status: StatusId,
    duration: &StatusDuration,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let Some(found) = statblock
        .body
        .statuses
        .iter_mut()
        .find(|candidate| candidate.id == status)
    else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Status(status)),
        });
    };
    found.duration = duration.clone();
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}
