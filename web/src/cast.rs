//! Casting a spell from the sheet: how to pay for it and what is missing.

use localtt_core::types::{EntityId, InventoryEntry, InventoryEntryId, SpellEntryId};
use localtt_protocol::{CastPlanDto, CastSlotDto, CommandDto, SlotChoiceDto, SpellComponentsDto};

/// How a spell is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payment {
    /// With a slot.
    Slot(CastSlotDto),
    /// With ten minutes more.
    Ritual,
    /// By something else, such as a scroll or a trait.
    Free,
}

/// The ways to pay for a spell with their labels, the usual one first in line
/// when it is chosen by [`usual_payment`]. Empty for a cantrip.
#[must_use]
pub fn payments(plan: &CastPlanDto) -> Vec<(Payment, String)> {
    if plan.level == Some(0) {
        return Vec::new();
    }
    let slots = plan
        .slots
        .iter()
        .map(|choice| (Payment::Slot(choice.slot), slot_text(choice)));
    let ritual = plan.ritual.then(|| {
        let text = "As a ritual: 10 minutes longer, no slot".to_owned();
        (Payment::Ritual, text)
    });
    let free = (
        Payment::Free,
        "Without a slot: a scroll, an item, a trait".to_owned(),
    );
    slots.chain(ritual).chain([free]).collect()
}

fn slot_text(choice: &SlotChoiceDto) -> String {
    let left = choice.left.max(0);
    match (choice.pact, choice.level) {
        (false, Some(level)) => format!("Level {level} slot ({left} left)"),
        (true, Some(level)) => format!("Pact slot, level {level} ({left} left)"),
        (true, None) => format!("Pact slot ({left} left)"),
        (false, None) => format!("Slot ({left} left)"),
    }
}

/// The lowest slot that is left, or else a ritual, or else the lowest slot.
#[must_use]
pub fn usual_payment(plan: &CastPlanDto) -> Payment {
    let slot = |choice: &SlotChoiceDto| Payment::Slot(choice.slot);
    let mut left = plan.slots.iter().filter(|choice| choice.left > 0);
    left.next()
        .map(slot)
        .or_else(|| plan.ritual.then_some(Payment::Ritual))
        .or_else(|| plan.slots.first().map(slot))
        .unwrap_or(Payment::Free)
}

/// The components as a rulebook writes them, such as `V, S, M (a tiny ball)`.
#[must_use]
pub fn components_text(components: &SpellComponentsDto) -> String {
    let letters = [(components.verbal, "V"), (components.somatic, "S")];
    let letters = letters.into_iter().filter(|(needed, _)| *needed);
    let mut parts: Vec<String> = letters.map(|(_, letter)| letter.to_owned()).collect();
    if let Some(material) = &components.material {
        let text = material.text.trim_end_matches('.');
        parts.push(if text.is_empty() {
            "M".to_owned()
        } else {
            format!("M ({text})")
        });
    }
    if parts.is_empty() {
        "none".to_owned()
    } else {
        parts.join(", ")
    }
}

/// Whether the player names the item that is the material, because no pouch or
/// focus replaces it.
#[must_use]
pub fn asks_for_material(plan: &CastPlanDto) -> bool {
    let components = plan.components.as_ref();
    let material = components.and_then(|components| components.material.as_ref());
    material.is_some_and(localtt_protocol::SpellMaterialDto::needs_item)
}

/// The lines that can be a material: everything there is at least one of.
#[must_use]
pub fn material_options(inventory: &[InventoryEntry]) -> Vec<(InventoryEntryId, String)> {
    inventory
        .iter()
        .filter(|entry| entry.qty > 0)
        .map(|entry| {
            let name = entry.known_name();
            let text = if entry.qty > 1 {
                format!("{name} ({})", entry.qty)
            } else {
                name.to_owned()
            };
            (entry.id, text)
        })
        .collect()
}

/// What speaks against the cast, one sentence each. The player decides.
#[must_use]
pub fn problems(
    plan: &CastPlanDto,
    payment: Payment,
    material: Option<InventoryEntryId>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if let Payment::Slot(slot) = payment
        && let Some(choice) = plan.slots.iter().find(|choice| choice.slot == slot)
        && choice.left < 1
    {
        problems.push("No slot of this level is left.".to_owned());
    }
    if payment == Payment::Free && plan.slots.is_empty() && plan.level != Some(0) {
        problems.push("The sheet has no slot for this spell.".to_owned());
    }
    let components = plan.components.as_ref();
    if components
        .and_then(|components| components.material.as_ref())
        .is_some()
    {
        if asks_for_material(plan) {
            if material.is_none() {
                problems.push("The material is not chosen from the inventory.".to_owned());
            }
        } else if plan.focus.is_none() {
            problems.push("No component pouch or focus is at hand for the material.".to_owned());
        }
    }
    if !plan.hindered_by.is_empty() {
        problems.push(format!("In the way: {}.", plan.hindered_by.join(", ")));
    }
    problems
}

/// Casts a spell the way it was planned.
#[must_use]
pub fn cast_command(
    entity: EntityId,
    spell: SpellEntryId,
    plan: &CastPlanDto,
    payment: Payment,
    material: Option<InventoryEntryId>,
    concentrate: bool,
) -> CommandDto {
    CommandDto::CastSpell {
        entity,
        spell,
        slot: match payment {
            Payment::Slot(slot) => Some(slot),
            Payment::Ritual | Payment::Free => None,
        },
        upcast_slots: None,
        material: material.filter(|_| asks_for_material(plan)),
        concentrate,
        expected_rev: Some(plan.rev),
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{ResourceId, ResourceKind};
    use localtt_protocol::SpellMaterialDto;
    use serde_json::json;

    use super::*;

    fn slot(level: u8, left: i32) -> SlotChoiceDto {
        SlotChoiceDto {
            slot: CastSlotDto::Granted(ResourceKind::SpellSlot {
                level: i32::from(level),
            }),
            pact: false,
            level: Some(level),
            left,
        }
    }

    fn plan(slots: Vec<SlotChoiceDto>) -> CastPlanDto {
        CastPlanDto {
            rev: 4,
            level: Some(1),
            ritual: false,
            concentration: false,
            ends: Vec::new(),
            slots,
            components: Some(SpellComponentsDto {
                verbal: true,
                somatic: true,
                material: None,
            }),
            focus: None,
            material: None,
            hindered_by: Vec::new(),
        }
    }

    fn with_material(mut plan: CastPlanDto, price_gp: Option<u32>) -> CastPlanDto {
        let components = plan.components.as_mut().expect("the plan has components");
        components.material = Some(SpellMaterialDto {
            text: "A diamond.".to_owned(),
            price_gp,
            consumed: false,
        });
        plan
    }

    #[test]
    fn the_lowest_slot_that_is_left_is_the_usual_one() {
        let plan = |slots, ritual| CastPlanDto {
            ritual,
            ..plan(slots)
        };
        let paid = |slot: SlotChoiceDto| Payment::Slot(slot.slot);

        let next = plan(vec![slot(1, 0), slot(2, 1)], true);
        let ritual = plan(vec![slot(1, 0)], true);
        let spent = plan(vec![slot(1, 0), slot(2, 0)], false);

        assert_eq!(usual_payment(&next), paid(slot(2, 1)));
        assert_eq!(usual_payment(&ritual), Payment::Ritual);
        assert_eq!(usual_payment(&spent), paid(slot(1, 0)));
        assert_eq!(usual_payment(&plan(Vec::new(), false)), Payment::Free);
    }

    #[test]
    fn every_way_to_pay_says_what_it_takes() {
        let mut plan = plan(vec![slot(1, 3), slot(2, -1)]);
        plan.slots.push(SlotChoiceDto {
            slot: CastSlotDto::Tracked(ResourceId::new()),
            pact: true,
            level: Some(3),
            left: 2,
        });
        plan.slots.push(SlotChoiceDto {
            slot: CastSlotDto::Tracked(ResourceId::new()),
            pact: true,
            level: None,
            left: 1,
        });
        plan.slots.push(SlotChoiceDto {
            slot: CastSlotDto::Tracked(ResourceId::new()),
            pact: false,
            level: None,
            left: 1,
        });
        plan.ritual = true;

        let texts: Vec<_> = payments(&plan).into_iter().map(|(_, text)| text).collect();

        assert_eq!(
            texts,
            [
                "Level 1 slot (3 left)",
                "Level 2 slot (0 left)",
                "Pact slot, level 3 (2 left)",
                "Pact slot (1 left)",
                "Slot (1 left)",
                "As a ritual: 10 minutes longer, no slot",
                "Without a slot: a scroll, an item, a trait",
            ]
        );
        plan.level = Some(0);
        assert!(payments(&plan).is_empty());
    }

    #[test]
    fn components_read_like_in_a_rulebook() {
        let mut components = with_material(plan(Vec::new()), None)
            .components
            .expect("the plan has components");
        assert_eq!(components_text(&components), "V, S, M (A diamond)");
        components.material.as_mut().expect("it has one").text = String::new();
        assert_eq!(components_text(&components), "V, S, M");
        components.material = None;
        components.verbal = false;
        assert_eq!(components_text(&components), "S");
        components.somatic = false;
        assert_eq!(components_text(&components), "none");
    }

    #[test]
    fn a_spell_with_everything_has_no_problem() {
        let ready = plan(vec![slot(1, 1)]);
        let mut focused = with_material(ready.clone(), None);
        focused.focus = Some(InventoryEntryId::new());
        let dear = with_material(ready.clone(), Some(300));
        let mut cantrip = plan(Vec::new());
        cantrip.level = Some(0);

        let none = Vec::<String>::new();
        assert_eq!(problems(&ready, usual_payment(&ready), None), none);
        assert_eq!(problems(&focused, usual_payment(&focused), None), none);
        let diamond = Some(InventoryEntryId::new());
        assert_eq!(problems(&dear, usual_payment(&dear), diamond), none);
        assert_eq!(problems(&cantrip, usual_payment(&cantrip), None), none);
        assert_eq!(problems(&ready, Payment::Free, None), none);
    }

    #[test]
    fn each_thing_that_is_missing_is_named() {
        let mut spent = with_material(plan(vec![slot(1, 0)]), None);
        spent.hindered_by = vec!["Stunned".to_owned(), "Silence".to_owned()];
        let dear = with_material(plan(Vec::new()), Some(300));

        assert_eq!(
            problems(&spent, usual_payment(&spent), None),
            [
                "No slot of this level is left.",
                "No component pouch or focus is at hand for the material.",
                "In the way: Stunned, Silence.",
            ]
        );
        assert_eq!(
            problems(&dear, usual_payment(&dear), None),
            [
                "The sheet has no slot for this spell.",
                "The material is not chosen from the inventory.",
            ]
        );
    }

    #[test]
    fn materials_are_offered_with_their_count() {
        let line = |name: &str, qty: i32| -> InventoryEntry {
            serde_json::from_value(json!({
                "id": InventoryEntryId::new(),
                "item": { "type": "ref", "id": "srd2014:item/x", "name": name },
                "qty": qty,
                "state": "carried",
                "attuned": false,
                "notes": "",
            }))
            .expect("an inventory line")
        };
        let inventory = [line("Diamond", 1), line("Pearl", 3), line("Ruby", 0)];

        let texts: Vec<_> = material_options(&inventory)
            .into_iter()
            .map(|(_, text)| text)
            .collect();

        assert_eq!(texts, ["Diamond", "Pearl (3)"]);
    }

    #[test]
    fn the_command_takes_only_what_the_spell_asks_for() {
        let cheap = with_material(plan(vec![slot(1, 1)]), None);
        let dear = with_material(plan(vec![slot(1, 1)]), Some(300));
        let item = Some(InventoryEntryId::new());
        let of = |plan: &CastPlanDto, payment| {
            let (entity, spell) = (EntityId::new(), SpellEntryId::new());
            match cast_command(entity, spell, plan, payment, item, false) {
                CommandDto::CastSpell {
                    slot,
                    material,
                    expected_rev,
                    ..
                } => (slot, material, expected_rev),
                other => panic!("expected a cast, got {other:?}"),
            }
        };

        assert_eq!(
            of(&cheap, usual_payment(&cheap)),
            (Some(slot(1, 1).slot), None, Some(4))
        );
        assert_eq!(of(&dear, Payment::Ritual), (None, item, Some(4)));
    }
}
