//! `CastSpell`, `BeginConcentration` and `EndConcentration` (see `docs/engine.md` section 4).

use std::iter;

use localtt_core::types::{
    Audience,
    EntityId,
    FeedEntry,
    FeedEntryId,
    FeedPayload,
    InventoryEntryId,
    ResourceId,
    ResourceKind,
    SpellEntryId,
    StatblockEntity,
    Status,
    StatusDuration,
    StatusKind,
    UnixTime,
};

use super::{
    CommandEnv,
    StatusSpec,
    Transition,
    cap_feed,
    load_statblock,
    spend_resource,
    stamped_with_feed,
};
use crate::{
    casting::{self, CastSlot},
    content::{SpellMaterial, materialize_content},
    error::{ElementRef, EngineError, Warning, WarningCode},
    rules::{RulesContext, SlotMaxima},
    state::WorkingSet,
};

/// What `CastSpell` (5.7) spends on which spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cast {
    /// The spell on the sheet.
    pub(super) spell: SpellEntryId,
    /// The slot that pays for it, if one does.
    pub(super) slot: Option<CastSlot>,
    /// Slot levels above the level of the spell, to check.
    pub(super) upcast_slots: Option<u32>,
    /// The inventory line that serves as the material.
    pub(super) material: Option<InventoryEntryId>,
    /// Whether the client asks this cast to concentrate.
    pub(super) concentrate: bool,
}

/// The `CastSpell` command (5.7): validates the spell and the slot, spends the
/// slot, uses up the material and replaces concentration when the spell (or the
/// client) concentrates. Never rolls.
pub(super) fn cast_spell_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    cast: Cast,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let known = casting::known_spell(&statblock, cast.spell)?.clone();
    let data = casting::spell_data(&known, env.reference())?;
    let clock_s = state.campaign().clock.now_s;
    let warn = |code, message| Warning {
        code,
        message,
        entity: Some(entity),
        element: Some(ElementRef::Spell(cast.spell)),
    };
    let mut warnings = Vec::new();
    if data.is_none() {
        warnings.push(warn(
            WarningCode::UnresolvedReference,
            format!("`{}` does not resolve to spell content", known.name),
        ));
    }

    let content = materialize_content(&statblock, env.reference())?;
    let components = data.as_ref().and_then(|data| data.components.as_ref());
    let ctx = RulesContext {
        now: clock_s,
        content: &content,
    };
    let found = casting::at_hand(&statblock, cast.spell, components, &ctx);
    if !found.hindered_by.is_empty() {
        warnings.push(warn(
            WarningCode::CastHindered,
            format!(
                "`{}` is cast in spite of: {}",
                known.name,
                found.hindered_by.join(", ")
            ),
        ));
    }

    // A stored level keeps homebrew and unresolved spells usable. Resolved
    // content wins when it exists.
    let level = data.as_ref().map(|data| data.level).or(known.level);
    let paid = match cast.slot {
        Some(slot) => {
            let granted = casting::granted_slots(&statblock, &content, clock_s);
            let slot = payable(&mut statblock, slot, &granted, env)?;
            check_slot(&known.name, level, slot.level, cast.upcast_slots)?;
            warnings.extend(spend_slot(&mut statblock, slot.resource));
            slot.text
        }
        None if cast.upcast_slots.is_some_and(|slots| slots > 0) => {
            return Err(EngineError::Malformed {
                reason: "a cast without a slot has no upcast".to_owned(),
            });
        }
        None if level == Some(0) => String::new(),
        None => " without a slot".to_owned(),
    };

    let material = components.and_then(|components| components.material.as_ref());
    let used_up = match cast.material {
        Some(entry) => take_material(&mut statblock, entry, material)?,
        None => Material::Missing,
    };
    if let Some(material) = material
        && used_up == Material::Missing
        && found.focus.is_none()
    {
        warnings.push(warn(
            WarningCode::MissingMaterial,
            format!(
                "`{}` lacks its material: {}",
                known.name,
                material_name(material)
            ),
        ));
    }

    let concentrates = data.as_ref().map(|data| data.concentration);
    if cast.concentrate && concentrates == Some(false) {
        warnings.push(warn(
            WarningCode::ConcentrationUnsupported,
            format!("`{}` does not require concentration", known.name),
        ));
    }
    let mut removed = Vec::new();
    let mut text = format!("{} casts {}{paid}", statblock.name, known.name);
    if let Material::UsedUp(name) = used_up {
        text = format!("{text}, using up {name}");
    }
    if cast.concentrate || concentrates == Some(true) {
        removed = take_concentration(&mut statblock);
        statblock.body.statuses.push(Status {
            id: env.new_id(),
            kind: StatusKind::Concentration,
            name: known.name,
            reference: known.reference,
            text: None,
            started_at: clock_s,
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        });
    }

    let now = env.now();
    let payloads = iter::once(FeedPayload::Hint { text }).chain(
        removed
            .into_iter()
            .map(|name| FeedPayload::ConcentrationEnded { name }),
    );
    let minted = notes_of(state, &statblock, now, payloads);
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, minted);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        warnings,
    ))
}

/// A slot that is on the sheet now.
struct Payable {
    resource: ResourceId,
    level: Option<i32>,
    text: String,
}

/// Finds the tracker to spend from, and starts it for a slot of the class table
/// that has none.
fn payable(
    statblock: &mut StatblockEntity,
    slot: CastSlot,
    granted: &SlotMaxima,
    env: &mut dyn CommandEnv,
) -> Result<Payable, EngineError> {
    let stored = statblock.body.resources.iter().find(|stored| match slot {
        CastSlot::Tracked(id) => stored.id == id,
        CastSlot::Granted(kind) => stored.kind == kind,
    });
    let (resource, kind) = match (stored, slot) {
        (Some(stored), _) => (stored.id, stored.kind),
        (None, CastSlot::Tracked(id)) => {
            return Err(EngineError::NotFound {
                entity: statblock.id,
                element: Some(ElementRef::Resource(id)),
            });
        }
        (None, CastSlot::Granted(kind)) => {
            let count = granted_count(kind, granted).ok_or_else(|| EngineError::Malformed {
                reason: "no class of the sheet gives that slot".to_owned(),
            })?;
            let id = env.new_id();
            statblock
                .body
                .resources
                .push(CastSlot::tracker(kind, id, count));
            (id, kind)
        }
    };
    let (level, text) = match kind {
        ResourceKind::SpellSlot { level } => (Some(level), format!(" with a level {level} slot")),
        ResourceKind::PactSlot => (
            granted.pact.map(|pact| i32::from(pact.level)),
            " with a pact slot".to_owned(),
        ),
        ResourceKind::HitDie { .. }
        | ResourceKind::Feature
        | ResourceKind::Item
        | ResourceKind::Other => {
            return Err(EngineError::Malformed {
                reason: format!("resource {resource} is not a spell slot"),
            });
        }
    };
    Ok(Payable {
        resource,
        level,
        text,
    })
}

fn granted_count(kind: ResourceKind, granted: &SlotMaxima) -> Option<i32> {
    match kind {
        ResourceKind::SpellSlot { level } => granted.spell.get(&u8::try_from(level).ok()?).copied(),
        ResourceKind::PactSlot => granted.pact.map(|pact| pact.count),
        ResourceKind::HitDie { .. }
        | ResourceKind::Feature
        | ResourceKind::Item
        | ResourceKind::Other => None,
    }
}

/// Checks that a slot fits the spell, and the upcast that the client declared.
fn check_slot(
    name: &str,
    level: Option<u8>,
    slot_level: Option<i32>,
    upcast_slots: Option<u32>,
) -> Result<(), EngineError> {
    let refuse = |reason| Err(EngineError::Malformed { reason });
    if level == Some(0) {
        return refuse(format!(
            "`{name}` is a cantrip and cannot be cast with a slot"
        ));
    }
    let above = slot_level
        .zip(level)
        .map(|(slot, spell)| i64::from(slot) - i64::from(spell));
    match (above, upcast_slots.map(i64::from)) {
        (Some(above), _) if above < 0 => refuse(format!("the slot is too low for `{name}`")),
        (Some(above), Some(declared)) if above != declared => refuse(format!(
            "upcast_slots {declared} does not match the slot, which is {above} above the spell"
        )),
        (None, Some(declared)) if declared != 0 => refuse(format!(
            "upcast_slots {declared} cannot be validated without a known slot or spell level"
        )),
        _ => Ok(()),
    }
}

/// Spends one, and warns when there was none left.
fn spend_slot(statblock: &mut StatblockEntity, slot: ResourceId) -> Option<Warning> {
    spend_resource(statblock, slot, 1);
    let spent = statblock
        .body
        .resources
        .iter()
        .find(|stored| stored.id == slot)?;
    (spent.current < 0).then(|| Warning {
        code: WarningCode::ResourceOverspent,
        message: format!(
            "{} has {} {} left",
            statblock.name, spent.current, spent.name
        ),
        entity: Some(statblock.id),
        element: Some(ElementRef::Resource(slot)),
    })
}

fn material_name(material: &SpellMaterial) -> &str {
    if material.text.is_empty() {
        "the source does not name it"
    } else {
        &material.text
    }
}

/// What became of the material of a cast.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Material {
    /// None was at hand.
    Missing,
    /// It is still there.
    Kept,
    /// One of the item with this name is gone.
    UsedUp(String),
}

/// Takes one of an inventory line if the spell uses its material up.
fn take_material(
    statblock: &mut StatblockEntity,
    entry: InventoryEntryId,
    material: Option<&SpellMaterial>,
) -> Result<Material, EngineError> {
    let inventory = &mut statblock.body.inventory;
    let Some(index) = inventory.iter().position(|stored| stored.id == entry) else {
        return Err(EngineError::NotFound {
            entity: statblock.id,
            element: Some(ElementRef::Item(entry)),
        });
    };
    if inventory[index].qty < 1 {
        return Ok(Material::Missing);
    }
    if !material.is_some_and(|material| material.consumed) {
        return Ok(Material::Kept);
    }
    let name = inventory[index].known_name().to_owned();
    inventory[index].qty -= 1;
    if inventory[index].qty == 0 {
        inventory.remove(index);
    }
    Ok(Material::UsedUp(name))
}

/// The `BeginConcentration` command (5.8): the spec must be a concentration
/// status; every existing concentration is replaced and announced.
pub(super) fn begin_concentration_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    spec: &StatusSpec,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    if spec.kind != StatusKind::Concentration {
        return Err(EngineError::Malformed {
            reason: "BeginConcentration requires a concentration status".to_owned(),
        });
    }
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let now = env.now();
    let clock_s = state.campaign().clock.now_s;
    let removed = take_concentration(&mut statblock);
    statblock.body.statuses.push(Status {
        id: env.new_id(),
        kind: StatusKind::Concentration,
        name: spec.name.clone(),
        reference: spec.reference.clone(),
        text: spec.text.clone(),
        started_at: clock_s,
        duration: spec.duration.clone(),
        source: spec.source.clone(),
        modifiers: spec.modifiers.clone(),
    });
    let minted = concentration_ends(state, &statblock, now, removed);
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, minted);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        Vec::new(),
    ))
}

/// The `EndConcentration` command (5.8): removes every concentration status
/// and announces each; with none present the command is `NotFound`.
pub(super) fn end_concentration_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let removed = take_concentration(&mut statblock);
    if removed.is_empty() {
        return Err(EngineError::NotFound {
            entity,
            element: None,
        });
    }
    let now = env.now();
    let minted = concentration_ends(state, &statblock, now, removed);
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, minted);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        Vec::new(),
    ))
}

/// Takes every concentration status off the sheet and returns their names in
/// document order.
pub(super) fn take_concentration(statblock: &mut StatblockEntity) -> Vec<String> {
    let mut names = Vec::new();
    statblock.body.statuses.retain(|status| {
        let concentration = status.kind == StatusKind::Concentration;
        if concentration {
            names.push(status.name.clone());
        }
        !concentration
    });
    names
}

/// One `ConcentrationEnded` entry per removed status, in document order
/// (5.7); ids come from the campaign's feed counter.
pub(super) fn concentration_ends(
    state: &dyn WorkingSet,
    statblock: &StatblockEntity,
    now: UnixTime,
    names: Vec<String>,
) -> Vec<FeedEntry> {
    let payloads = names
        .into_iter()
        .map(|name| FeedPayload::ConcentrationEnded { name });
    notes_of(state, statblock, now, payloads)
}

/// Feed entries about one sheet, for its owner and the DM.
fn notes_of(
    state: &dyn WorkingSet,
    statblock: &StatblockEntity,
    now: UnixTime,
    payloads: impl Iterator<Item = FeedPayload>,
) -> Vec<FeedEntry> {
    (state.next_feed_id()..)
        .zip(payloads)
        .map(|(id, payload)| FeedEntry {
            id: FeedEntryId::new(id),
            ts: now,
            clock_s: state.campaign().clock.now_s,
            actor: Some(statblock.owner),
            entity: Some(statblock.id),
            audience: Audience::RollerAndDm,
            payload,
        })
        .collect()
}
