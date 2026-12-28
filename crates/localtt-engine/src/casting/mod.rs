//! What casting a spell takes: the slots, the components and what is in the way
//! (`docs/engine.md` section 4.5).
//!
//! The plan and the `CastSpell` command share the check, so the form cannot say
//! something else than the command does.

mod focus;

use std::collections::BTreeMap;

use focus::Carried;
use localtt_core::types::{
    Ability,
    AttackKind,
    CampaignTime,
    DamageType,
    DiceExpr,
    Formula,
    InventoryEntry,
    InventoryEntryId,
    ItemState,
    KnownStat,
    Recharge,
    RefId,
    Resource,
    ResourceId,
    ResourceKind,
    SpellEntry,
    SpellEntryId,
    SpellcastingBlock,
    StatblockEntity,
    StatusKind,
};

use crate::{
    authz,
    content::{
        ContentData,
        ContentEntry,
        ReferenceSource,
        SpellAttack,
        SpellComponents,
        SpellData,
        SpellEffect,
        SpellMaterial,
        SpellRollKind,
        cantrip_steps,
        materialize_content,
    },
    error::{ElementRef, EngineError},
    rules::{self, DerivedSheet, RulesContext, SlotMaxima, is_expired},
};

/// Conditions that take a creature's actions away, and with them its spells.
const NO_ACTIONS: [&str; 5] = [
    "incapacitated",
    "paralyzed",
    "petrified",
    "stunned",
    "unconscious",
];

/// Words that keep only spells with a spoken part from being cast.
const NO_VOICE: [&str; 2] = ["silence", "silenced"];

/// The slot that pays for a spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastSlot {
    /// A tracker on the sheet.
    Tracked(ResourceId),
    /// A slot of the class table, tracked or not. The first one spent starts the
    /// tracker.
    Granted(ResourceKind),
}

impl From<ResourceId> for CastSlot {
    #[inline]
    fn from(resource: ResourceId) -> Self {
        Self::Tracked(resource)
    }
}

/// One way to pay for a spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotChoice {
    /// What to spend.
    pub slot: CastSlot,
    /// Whether it is a Pact Magic slot.
    pub pact: bool,
    /// The level of the slot; `None` when neither the sheet nor a class says it.
    pub level: Option<u8>,
    /// How many are left.
    pub left: i32,
}

/// What casting a spell takes, and what the sheet has for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastPlan {
    /// The revision of the sheet that this is about.
    pub rev: u64,
    /// The level of the spell, 0 for a cantrip; `None` when nobody knows it.
    pub level: Option<u8>,
    /// Whether it can be cast as a ritual, without a slot.
    pub ritual: bool,
    /// Whether it takes concentration.
    pub concentration: bool,
    /// The concentration that would end.
    pub ends: Vec<String>,
    /// The slots of at least the spell's level, lowest first.
    pub slots: Vec<SlotChoice>,
    /// What the caster needs; `None` when the reference does not say.
    pub components: Option<SpellComponents>,
    /// The component pouch or focus at hand.
    pub focus: Option<InventoryEntryId>,
    /// The line that looks like a material which no focus replaces.
    pub material: Option<InventoryEntryId>,
    /// What keeps the creature from casting this, such as a condition or armor.
    pub hindered_by: Vec<String>,
    /// How long casting takes, such as `1 action`.
    pub casting_time: Option<String>,
    /// How far the spell reaches.
    pub range: Option<String>,
    /// How long it lasts.
    pub duration: Option<String>,
    /// What a higher slot changes, as the source says it.
    pub higher_levels: Option<String>,
    /// What there is to roll; `None` when that is nothing or nobody knows.
    pub effect: Option<CastEffect>,
}

/// What a spell makes the table roll, with the numbers of the caster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastEffect {
    /// The spell attack and its bonus.
    pub attack: Option<(SpellAttack, i32)>,
    /// The saves against it.
    pub save: Option<CastSave>,
    /// The rolls by the level the spell is cast at, its own level first.
    pub rolls: Vec<LeveledRolls>,
}

/// The save against a spell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastSave {
    /// The abilities, in the order of the text.
    pub abilities: Vec<Ability>,
    /// The number to reach.
    pub dc: i32,
    /// Whether half the damage is left after a save.
    pub half: bool,
}

/// What a spell rolls when it is cast at one level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeveledRolls {
    /// The level; 0 for a cantrip.
    pub level: u8,
    /// The rolls, in the order of the text.
    pub rolls: Vec<CastRoll>,
}

/// One roll of a spell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CastRoll {
    /// What it is.
    pub kind: SpellRollKind,
    /// The damage types. Several are a choice; empty when nobody knows.
    pub types: Vec<DamageType>,
    /// The dice, with everything that is added.
    pub dice: DiceExpr,
    /// How many of them there are, such as three darts.
    pub count: u8,
}

/// What the sheet has for the components of one spell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AtHand {
    pub(crate) focus: Option<InventoryEntryId>,
    pub(crate) material: Option<InventoryEntryId>,
    pub(crate) hindered_by: Vec<String>,
}

/// The entry of a spell on the sheet.
///
/// # Errors
///
/// [`EngineError::NotFound`] when it is not there.
pub(crate) fn known_spell(
    caster: &StatblockEntity,
    spell: SpellEntryId,
) -> Result<&SpellEntry, EngineError> {
    caster
        .body
        .spellcasting
        .iter()
        .flat_map(|block| &block.spells)
        .find(|known| known.id == spell)
        .ok_or(EngineError::NotFound {
            entity: caster.id,
            element: Some(ElementRef::Spell(spell)),
        })
}

/// What the reference says about a spell on a sheet.
///
/// # Errors
///
/// [`EngineError::Content`] when the reference source fails.
pub(crate) fn spell_data(
    known: &SpellEntry,
    reference: &dyn ReferenceSource,
) -> Result<Option<SpellData>, EngineError> {
    let Some(id) = &known.reference else {
        return Ok(None);
    };
    let entry = reference.get(id).map_err(EngineError::Content)?;
    Ok(entry.and_then(|entry| match entry.data {
        ContentData::Spell(data) => Some(data),
        _ => None,
    }))
}

/// The slots that the classes of a sheet give.
pub(crate) fn granted_slots(
    caster: &StatblockEntity,
    content: &BTreeMap<RefId, ContentEntry>,
    now: CampaignTime,
) -> SlotMaxima {
    rules::derive(caster, &RulesContext { now, content }).slots
}

/// Looks for a focus, the material and what is in the way.
///
/// An unidentified item counts as what the players take it for, because the
/// answer is shown to them.
pub(crate) fn at_hand(
    caster: &StatblockEntity,
    spell: SpellEntryId,
    components: Option<&SpellComponents>,
    ctx: &RulesContext<'_>,
) -> AtHand {
    let material = components.and_then(|components| components.material.as_ref());
    let spoken = components.is_some_and(|components| components.verbal);
    let items: Vec<InventoryEntry> = caster
        .body
        .inventory
        .iter()
        .filter(|entry| entry.qty > 0 && entry.state != ItemState::Stowed)
        .map(authz::known_to_players)
        .collect();
    let class = class_of(caster, spell);
    let focus = material.filter(|it| !it.needs_item()).and_then(|_| {
        items
            .iter()
            .find_map(|item| Some((item.id, focus::carried(item, &class, ctx.content)?)))
    });
    let burden = rules::burden(caster, ctx);
    let untrained = in_the_way("no proficiency with", &burden.untrained);
    let hands = components
        .filter(|components| {
            let held = focus.is_some_and(|(_, carried)| carried == Carried::InHand);
            needs_free_hand(caster, components, held)
        })
        .and_then(|_| in_the_way("both hands full with", &burden.hands));
    AtHand {
        focus: focus.map(|(id, _)| id),
        material: material
            .filter(|it| it.needs_item())
            .and_then(|it| likely_material(it, &items)),
        hindered_by: conditions_in_the_way(caster, spoken, ctx.now)
            .chain(untrained)
            .chain(hands)
            .collect(),
    }
}

/// The line whose name has the most words in common with the material, if that
/// is more than half of its own words.
fn likely_material(material: &SpellMaterial, items: &[InventoryEntry]) -> Option<InventoryEntryId> {
    let wanted = words(&material.text);
    let mut best = None;
    let mut most = 0;
    for item in items {
        let name = words(item.known_name());
        let shared = name.iter().filter(|word| wanted.contains(word)).count();
        if shared > most && shared * 2 > name.len() {
            most = shared;
            best = Some(item.id);
        }
    }
    best
}

/// The words of a text in lower case and without a plural.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 2)
        .map(|word| word.strip_suffix('s').unwrap_or(word).to_owned())
        .collect()
}

fn in_the_way(reason: &str, items: &[String]) -> Option<String> {
    (!items.is_empty()).then(|| format!("{reason} {}", items.join(", ")))
}

/// Whether the components take a hand that holds nothing else.
///
/// The hand with the focus also makes the gestures, but only of a spell with a
/// material. War Caster makes them with full hands.
fn needs_free_hand(
    caster: &StatblockEntity,
    components: &SpellComponents,
    focus_in_hand: bool,
) -> bool {
    if focus_in_hand {
        return false;
    }
    let war_caster = || {
        let mut features = caster.body.features.iter();
        features.any(|feature| feature.name.trim().eq_ignore_ascii_case("war caster"))
    };
    components.material.is_some() || components.somatic && !war_caster()
}

/// The name of the class, or other source, that a spell on the sheet is from.
fn class_of(caster: &StatblockEntity, spell: SpellEntryId) -> String {
    let mut blocks = caster.body.spellcasting.iter();
    blocks
        .find(|block| block.spells.iter().any(|known| known.id == spell))
        .map_or_else(String::new, |block| rules::class_name(&block.source))
}

fn conditions_in_the_way(
    caster: &StatblockEntity,
    spoken: bool,
    now: CampaignTime,
) -> impl Iterator<Item = String> + '_ {
    let is_one = |name: &str, words: &[&str]| words.iter().any(|it| name.eq_ignore_ascii_case(it));
    caster
        .body
        .statuses
        .iter()
        .filter(move |status| {
            !is_expired(&status.duration, now)
                && (is_one(&status.name, &NO_ACTIONS) || spoken && is_one(&status.name, &NO_VOICE))
        })
        .map(|status| status.name.clone())
}

impl CastSlot {
    /// The tracker that a slot of the class table starts with.
    pub(crate) fn tracker(kind: ResourceKind, id: ResourceId, count: i32) -> Resource {
        let (name, recharge) = match kind {
            ResourceKind::SpellSlot { level } => (format!("Level {level} slots"), Recharge::Long),
            _ => ("Pact slots".to_owned(), Recharge::Short),
        };
        Resource {
            id,
            name,
            kind,
            max: Formula::Const(count),
            current: count,
            recharge,
        }
    }
}

/// The numbers of `effect` for a caster whose block with the spell is
/// `ability`, at each level in `levels`.
fn cast_effect(
    effect: &SpellEffect,
    (ability, sheet): (Ability, &DerivedSheet),
    character_level: i32,
    levels: &[u8],
) -> CastEffect {
    let value = |stat| rules::stat_value(sheet, stat);
    let modifier = value(KnownStat::AbilityModifier(ability));
    let own = levels.first().copied().unwrap_or_default();
    let rolls_at = |level: u8| {
        let rolls = effect.rolls.iter().map(|roll| {
            let steps = match &roll.growth {
                Some(_) if own == 0 => cantrip_steps(character_level),
                Some(growth) => growth.steps(own, level),
                None => 0,
            };
            let (dice, count) = roll.after(steps, modifier);
            CastRoll {
                kind: roll.kind,
                types: roll.types.clone(),
                dice,
                count,
            }
        });
        LeveledRolls {
            level,
            rolls: rolls.collect(),
        }
    };
    CastEffect {
        attack: effect
            .attack
            .map(|kind| (kind, value(KnownStat::Attack(AttackKind::Spell)))),
        save: (!effect.saves.is_empty()).then(|| CastSave {
            abilities: effect.saves.clone(),
            dc: value(KnownStat::SpellDc),
            half: effect.half_on_save,
        }),
        rolls: levels.iter().map(|level| rolls_at(*level)).collect(),
    }
}

/// The sheet as the block with `spell` sees it. The numbers of a caster are
/// those of the first block, so that block comes first.
fn seen_by_block(caster: &StatblockEntity, spell: SpellEntryId) -> StatblockEntity {
    let mut caster = caster.clone();
    let has_spell = |block: &SpellcastingBlock| block.spells.iter().any(|known| known.id == spell);
    if let Some(at) = caster.body.spellcasting.iter().position(has_spell) {
        caster.body.spellcasting.swap(0, at);
    }
    caster
}

/// Says what casting `spell` takes, without changing anything.
///
/// # Errors
///
/// [`EngineError::NotFound`] when the sheet does not have the spell, and
/// [`EngineError::Content`] when the reference source fails.
pub(crate) fn plan(
    caster: &StatblockEntity,
    spell: SpellEntryId,
    reference: &dyn ReferenceSource,
    now: CampaignTime,
) -> Result<CastPlan, EngineError> {
    let known = known_spell(caster, spell)?;
    let data = spell_data(known, reference)?;
    let content = materialize_content(caster, reference)?;
    let level = data.as_ref().map(|data| data.level).or(known.level);
    let components = data.as_ref().and_then(|data| data.components.clone());
    let ctx = RulesContext {
        now,
        content: &content,
    };
    let found = at_hand(caster, spell, components.as_ref(), &ctx);
    let seen = seen_by_block(caster, spell);
    let sheet = rules::derive(&seen, &ctx);
    let slots = if level == Some(0) {
        Vec::new()
    } else {
        slot_choices(caster, &sheet.slots, level.unwrap_or_default())
    };
    let effect = data.as_ref().and_then(|data| {
        let mut levels = vec![data.level];
        levels.extend(slots.iter().filter_map(|slot| slot.level));
        levels.dedup();
        let ability = seen.body.spellcasting.first()?.ability;
        let class_levels = seen.body.levels.iter().map(|line| line.level);
        let character_level = class_levels.fold(0, i32::saturating_add);
        let effect = data.effect.as_ref()?;
        Some(cast_effect(
            effect,
            (ability, &sheet),
            character_level,
            &levels,
        ))
    });
    let concentration = data.as_ref().is_some_and(|data| data.concentration);
    let ends = caster
        .body
        .statuses
        .iter()
        .filter(|status| concentration && status.kind == StatusKind::Concentration)
        .map(|status| status.name.clone())
        .collect();
    Ok(CastPlan {
        rev: caster.rev,
        level,
        ritual: data.as_ref().is_some_and(|data| data.ritual),
        concentration,
        ends,
        slots,
        components,
        focus: found.focus,
        material: found.material,
        hindered_by: found.hindered_by,
        casting_time: data.as_ref().and_then(|data| data.casting_time.clone()),
        range: data.as_ref().and_then(|data| data.range.clone()),
        duration: data.as_ref().and_then(|data| data.duration.clone()),
        higher_levels: data.and_then(|data| data.higher_levels),
        effect,
    })
}

/// The stored trackers and the slots of the class without one.
fn slot_choices(caster: &StatblockEntity, granted: &SlotMaxima, least: u8) -> Vec<SlotChoice> {
    let resources = &caster.body.resources;
    let pact_level = granted.pact.map(|pact| pact.level);
    let mut choices: Vec<SlotChoice> = resources
        .iter()
        .filter_map(|resource| {
            let (pact, level) = match resource.kind {
                ResourceKind::SpellSlot { level } => (false, u8::try_from(level).ok()),
                ResourceKind::PactSlot => (true, pact_level),
                _ => return None,
            };
            Some(SlotChoice {
                slot: CastSlot::Tracked(resource.id),
                pact,
                level,
                left: resource.current,
            })
        })
        .collect();
    let untracked = |kind| !resources.iter().any(|resource| resource.kind == kind);
    for (&level, &count) in &granted.spell {
        let kind = ResourceKind::SpellSlot {
            level: i32::from(level),
        };
        if untracked(kind) {
            choices.push(SlotChoice {
                slot: CastSlot::Granted(kind),
                pact: false,
                level: Some(level),
                left: count,
            });
        }
    }
    if let Some(pact) = granted.pact.filter(|_| untracked(ResourceKind::PactSlot)) {
        choices.push(SlotChoice {
            slot: CastSlot::Granted(ResourceKind::PactSlot),
            pact: true,
            level: Some(pact.level),
            left: pact.count,
        });
    }
    choices.retain(|choice| choice.level.is_none_or(|level| level >= least));
    // Pact slots return with a short rest, so they come first at equal levels.
    choices.sort_by_key(|choice| (choice.level, !choice.pact));
    choices
}

#[cfg(test)]
mod tests;
