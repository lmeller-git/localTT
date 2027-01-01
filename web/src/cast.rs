//! Casting a spell from the sheet: how to pay for it and what is missing.

use localtt_core::types::{DamageType, DiceExpr, InventoryEntry, InventoryEntryId};
pub use localtt_protocol::play::{
    Payment,
    SpellEffect,
    asks_for_material,
    cast_command,
    effect,
    problems,
    usual_payment,
};
use localtt_protocol::{
    CastPlanDto,
    CastRollDto,
    CastSaveDto,
    SlotChoiceDto,
    SpellComponentsDto,
    SpellRollKindDto,
};

use crate::{check::ability_name, format};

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

/// A save as a sentence, such as `DC 13 DEX save, half damage on a success`.
#[must_use]
pub fn save_text(save: &CastSaveDto) -> String {
    let abilities: Vec<_> = save.abilities.iter().copied().map(ability_name).collect();
    let half = if save.half {
        ", half damage on a success"
    } else {
        ""
    };
    format!("DC {} {} save{half}", save.dc, abilities.join(" or "))
}

/// A roll of a spell with `dice` in place of its own, such as `3 x 1d4+1 force`.
#[must_use]
pub fn roll_text(roll: &CastRollDto, dice: &DiceExpr) -> String {
    let times = if roll.count > 1 {
        format!("{} x ", roll.count)
    } else {
        String::new()
    };
    let types: Vec<_> = roll.types.iter().copied().map(DamageType::as_str).collect();
    let what = match roll.kind {
        SpellRollKindDto::Damage if types.is_empty() => "damage".to_owned(),
        SpellRollKindDto::Damage => types.join(" or "),
        SpellRollKindDto::Healing => "healing".to_owned(),
        SpellRollKindDto::TempHp => "temporary hit points".to_owned(),
        SpellRollKindDto::Affected => "hit points of creatures".to_owned(),
    };
    format!("{times}{} {what}", format::dice_expr(dice))
}

/// The casting time, range and duration on one line; `None` when nobody knows them.
#[must_use]
pub fn facts_text(plan: &CastPlanDto) -> Option<String> {
    let facts = [&plan.casting_time, &plan.range, &plan.duration];
    let known: Vec<&str> = facts.into_iter().flatten().map(String::as_str).collect();
    (!known.is_empty()).then(|| known.join(" / "))
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ability, DamageType, ResourceId, ResourceKind};
    use localtt_protocol::{CastSlotDto, SpellMaterialDto};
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
            casting_time: None,
            range: None,
            duration: None,
            higher_levels: None,
            effect: None,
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

    fn dice(count: i32) -> DiceExpr {
        DiceExpr::Roll {
            count,
            sides: 6,
            keep: None,
        }
    }

    #[test]
    fn a_save_is_a_sentence() {
        let mut save = CastSaveDto {
            abilities: vec![Ability::Dexterity],
            dc: 13,
            half: true,
        };
        assert_eq!(
            save_text(&save),
            "DC 13 Dexterity save, half damage on a success"
        );
        save.abilities.insert(0, Ability::Strength);
        save.half = false;
        assert_eq!(save_text(&save), "DC 13 Strength or Dexterity save");
    }

    #[test]
    fn a_roll_says_what_it_is() {
        let of = |kind, types: &[DamageType], count| {
            let roll = CastRollDto {
                kind,
                types: types.to_vec(),
                dice: dice(1),
                count,
            };
            roll_text(&roll, &dice(2))
        };
        let damage = SpellRollKindDto::Damage;

        assert_eq!(of(damage, &[DamageType::Force], 3), "3 x 2d6 force");
        assert_eq!(of(damage, &[], 1), "2d6 damage");
        assert_eq!(
            of(damage, &[DamageType::Fire, DamageType::Cold], 1),
            "2d6 fire or cold"
        );
        assert_eq!(of(SpellRollKindDto::Healing, &[], 1), "2d6 healing");
        assert_eq!(
            of(SpellRollKindDto::TempHp, &[], 1),
            "2d6 temporary hit points"
        );
        assert_eq!(
            of(SpellRollKindDto::Affected, &[], 1),
            "2d6 hit points of creatures"
        );
    }

    #[test]
    fn the_facts_are_one_line_of_what_is_known() {
        let mut plan = plan(Vec::new());
        assert_eq!(facts_text(&plan), None);
        plan.casting_time = Some("1 action".to_owned());
        plan.duration = Some("1 minute".to_owned());
        assert_eq!(facts_text(&plan).as_deref(), Some("1 action / 1 minute"));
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
}
