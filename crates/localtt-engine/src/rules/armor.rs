//! AC bases: body armor, shields, strength requirements and over-armor
//! warnings (see `docs/engine.md` section 3).

use localtt_core::types::{ArmorProperties, EntityId, InlineItem, ItemProperties};

use super::{Contribution, ContributionOp, ContributionSource, base_contribution, collect};
use crate::error::{ElementRef, Warning, WarningCode};

/// The AC contributions armor and shields provide, plus their warnings.
pub(super) struct ArmorBase {
    /// The structural base contributions, staged before the item modifiers.
    pub(super) contributions: Vec<Contribution>,
    /// The armor warnings.
    pub(super) warnings: Vec<Warning>,
    /// What the worn body armor takes from the walking speed.
    pub(super) slowed: Option<Contribution>,
}

/// The feet that armor costs somebody who is not strong enough for it.
const TOO_HEAVY: i32 = 10;

/// Derives the AC base from the entity's equipped body armor and shields
/// (see `docs/engine.md` section 3).
///
/// `dex_modifier` and `strength_score` are read from the final computed
/// ability scores. Body armor: the highest `base_ac + dex` wins, ties keep the
/// earliest entry; `max_dex_bonus` clamps a positive modifier, `Some(0)` means
/// the armor ignores Dexterity entirely and `None` is uncapped. Without armor,
/// AC starts from the unarmored base. Shields: the highest `ac_bonus` wins,
/// ties earliest.
pub(super) fn ac_base(
    items: &[collect::ItemSource<'_>],
    dex_modifier: i32,
    strength_score: i32,
    entity: EntityId,
) -> ArmorBase {
    let mut contributions = Vec::new();
    let mut warnings = Vec::new();
    let mut slowed = None;

    let armors = candidates(items, |item| match &item.properties {
        Some(ItemProperties::Armor(armor)) => Some(*armor),
        _ => None,
    });
    if armors.len() > 1 {
        warnings.push(over_armored(entity, "more than one body armor is equipped"));
    }
    let mut best_armor: Option<(&collect::ItemSource<'_>, ArmorProperties, i32)> = None;
    for (source, armor) in armors {
        let dex = match armor.max_dex_bonus {
            Some(0) => 0,
            Some(cap) => dex_modifier.min(cap),
            None => dex_modifier,
        };
        let value = armor.base_ac.saturating_add(dex);
        if best_armor.is_none_or(|(_, _, best)| value > best) {
            best_armor = Some((source, armor, value));
        }
    }
    match best_armor {
        Some((source, armor, value)) => {
            if let Some(required) = armor.strength_requirement
                && required > strength_score
            {
                warnings.push(Warning {
                    code: WarningCode::StrengthRequirement,
                    message: format!(
                        "`{}` requires a Strength score of {required} or more",
                        source.entry.known_name()
                    ),
                    entity: Some(entity),
                    element: Some(ElementRef::Item(source.entry.id)),
                });
                slowed = Some(Contribution {
                    source: ContributionSource::Item(source.entry.id),
                    label: format!("{} (too heavy)", source.entry.known_name()),
                    op: ContributionOp::Add,
                    value: Some(-TOO_HEAVY),
                });
            }
            contributions.push(Contribution {
                source: ContributionSource::Item(source.entry.id),
                label: source.entry.known_name().to_owned(),
                op: ContributionOp::Set,
                value: Some(value),
            });
        }
        None => {
            contributions.push(base_contribution(ContributionOp::Set, 10));
            contributions.push(base_contribution(ContributionOp::Add, dex_modifier));
        }
    }

    let shields = candidates(items, |item| match &item.properties {
        Some(ItemProperties::Shield(shield)) => Some(*shield),
        _ => None,
    });
    if shields.len() > 1 {
        warnings.push(over_armored(entity, "more than one shield is equipped"));
    }
    let mut best_shield: Option<(&collect::ItemSource<'_>, i32)> = None;
    for (source, shield) in shields {
        if best_shield.is_none_or(|(_, best)| shield.ac_bonus > best) {
            best_shield = Some((source, shield.ac_bonus));
        }
    }
    if let Some((source, bonus)) = best_shield {
        contributions.push(Contribution {
            source: ContributionSource::Item(source.entry.id),
            label: source.entry.known_name().to_owned(),
            op: ContributionOp::Add,
            value: Some(bonus),
        });
    }

    ArmorBase {
        contributions,
        warnings,
        slowed,
    }
}

/// The equipped, usable, resolved entries whose item carries a properties
/// payload of the requested kind, in document order.
fn candidates<'i, 'a, T>(
    items: &'i [collect::ItemSource<'a>],
    properties: impl Fn(&InlineItem) -> Option<T>,
) -> Vec<(&'i collect::ItemSource<'a>, T)> {
    items
        .iter()
        .filter(|source| source.is_worn())
        .filter_map(|source| {
            let item = source.item?;
            Some((source, properties(item)?))
        })
        .collect()
}

/// The element-less over-armor warning.
fn over_armored(entity: EntityId, message: &str) -> Warning {
    Warning {
        code: WarningCode::OverArmored,
        message: message.to_owned(),
        entity: Some(entity),
        element: None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use localtt_core::{
        builders::{StatblockBuilder, literal::stat},
        types::{
            Abilities,
            CampaignTime,
            Condition,
            EntityId,
            EntityKind,
            Ext,
            Formula,
            InventoryEntry,
            InventoryEntryId,
            InventoryItem,
            ItemKind,
            ItemState,
            Modifier,
            ModifierOp,
            OverrideValue,
            PlayerId,
            RefId,
            RefOrText,
            ShieldProperties,
            StatblockEntity,
        },
    };

    use super::*;
    use crate::{
        content::ContentEntry,
        rules::{DerivedSheet, RollHint, RulesContext, derive},
    };

    fn hero() -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder
            .abilities(Abilities {
                strength: 8,
                dexterity: 14,
                constitution: 12,
                intelligence: 10,
                wisdom: 10,
                charisma: 10,
            })
            .hp(20, 20);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn inline(
        name: &str,
        properties: Option<ItemProperties>,
        modifiers: Vec<Modifier>,
    ) -> InlineItem {
        InlineItem {
            name: name.to_owned(),
            description: String::new(),
            kind: ItemKind::Armor,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties,
            modifiers,
            resource: None,
            ext: Ext::default(),
        }
    }

    fn entry(id: InventoryEntryId, item: InlineItem, qty: i32, state: ItemState) -> InventoryEntry {
        InventoryEntry {
            id,
            item: InventoryItem::Inline(item),
            qty,
            state,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    fn armor(base_ac: i32, max_dex_bonus: Option<i32>) -> ArmorProperties {
        ArmorProperties {
            base_ac,
            max_dex_bonus,
            stealth_disadvantage: false,
            strength_requirement: None,
        }
    }

    fn derive_ac(
        entity: &StatblockEntity,
        content: &BTreeMap<RefId, ContentEntry>,
    ) -> DerivedSheet {
        derive(
            entity,
            &RulesContext {
                now: CampaignTime::from_seconds(0),
                content,
            },
        )
    }

    fn effective_ac(sheet: &DerivedSheet) -> i32 {
        match &sheet
            .values
            .get(&stat("ac").expect("a literal stat"))
            .expect("ac always derives")
            .effective
        {
            Some(OverrideValue::Int(value)) => *value,
            other => panic!("ac has no integer effective value, got {other:?}"),
        }
    }

    #[test]
    fn the_highest_armor_value_wins_and_ties_keep_the_earliest() {
        let tied = InventoryEntryId::new();
        let mut entity = hero();
        entity.body.inventory.push(entry(
            tied,
            inline(
                "Leather A",
                Some(ItemProperties::Armor(armor(12, None))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Leather B",
                Some(ItemProperties::Armor(armor(12, None))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let content = BTreeMap::new();

        let sheet = derive_ac(&entity, &content);

        assert_eq!(effective_ac(&sheet), 14, "12 base plus the dex modifier 2");
        let base = sheet
            .values
            .get(&stat("ac").expect("a literal stat"))
            .expect("ac derives")
            .breakdown
            .iter()
            .find(|contribution| contribution.op == ContributionOp::Set)
            .expect("a set base applies");
        assert_eq!(
            base.source,
            ContributionSource::Item(tied),
            "the tie keeps the earliest entry"
        );

        // A better armor takes over.
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Half Plate",
                Some(ItemProperties::Armor(armor(15, Some(0)))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let sheet = derive_ac(&entity, &content);
        assert_eq!(effective_ac(&sheet), 15);
    }

    #[test]
    fn the_dexterity_cap_clamps_the_armor_bonus() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Chain Mail",
                Some(ItemProperties::Armor(armor(16, Some(0)))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let content = BTreeMap::new();

        assert_eq!(effective_ac(&derive_ac(&entity, &content)), 16);

        // No armor: the unarmored base keeps the full dexterity modifier.
        entity.body.inventory.clear();
        assert_eq!(effective_ac(&derive_ac(&entity, &content)), 12);
    }

    #[test]
    fn carried_armor_and_stowed_shields_contribute_nothing() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Chain Mail",
                Some(ItemProperties::Armor(armor(16, Some(0)))),
                Vec::new(),
            ),
            1,
            ItemState::Carried,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Shield",
                Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 2 })),
                Vec::new(),
            ),
            1,
            ItemState::Stowed,
        ));
        let content = BTreeMap::new();

        assert_eq!(effective_ac(&derive_ac(&entity, &content)), 12);
    }

    #[test]
    fn the_dex_cap_does_not_neutralize_a_negative_modifier() {
        let mut entity = hero();
        entity.body.abilities.dexterity = 6;
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Leather",
                Some(ItemProperties::Armor(armor(11, Some(4)))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let content = BTreeMap::new();

        assert_eq!(
            effective_ac(&derive_ac(&entity, &content)),
            9,
            "11 plus the -2 dex modifier"
        );
    }

    #[test]
    fn a_zero_dex_cap_ignores_a_negative_modifier() {
        let mut entity = hero();
        entity.body.abilities.dexterity = 6;
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Chain Mail",
                Some(ItemProperties::Armor(armor(16, Some(0)))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let content = BTreeMap::new();

        assert_eq!(
            effective_ac(&derive_ac(&entity, &content)),
            16,
            "heavy armor adds no dexterity modifier"
        );
    }

    #[test]
    fn over_armor_warnings_are_per_category_and_element_less() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Leather",
                Some(ItemProperties::Armor(armor(11, None))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Chain Mail",
                Some(ItemProperties::Armor(armor(16, Some(0)))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Shield",
                Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 2 })),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Buckler",
                Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 1 })),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        let entity_id = entity.id;
        let content = BTreeMap::new();

        let sheet = derive_ac(&entity, &content);

        assert_eq!(effective_ac(&sheet), 18, "chain 16 plus the best shield 2");
        let over_armored: Vec<_> = sheet
            .warnings
            .iter()
            .filter(|warning| warning.code == WarningCode::OverArmored)
            .collect();
        assert_eq!(over_armored.len(), 2, "one per category");
        assert!(over_armored.iter().all(|warning| warning.element.is_none()));
        assert!(
            sheet
                .warnings
                .iter()
                .all(|warning| warning.entity == Some(entity_id))
        );
    }

    #[test]
    fn a_strength_requirement_warns_on_the_winner_only() {
        let wearing = InventoryEntryId::new();
        let mut entity = hero();
        let mut heavy = armor(16, Some(0));
        heavy.strength_requirement = Some(13);
        entity.body.inventory.push(entry(
            wearing,
            inline("Chain Mail", Some(ItemProperties::Armor(heavy)), Vec::new()),
            1,
            ItemState::Equipped,
        ));
        // A second armor that also demands Strength loses the comparison and
        // stays silent.
        let mut loser = armor(15, Some(0));
        loser.strength_requirement = Some(15);
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline("Ring Mail", Some(ItemProperties::Armor(loser)), Vec::new()),
            1,
            ItemState::Equipped,
        ));
        let content = BTreeMap::new();

        let sheet = derive_ac(&entity, &content);

        let strength_warnings: Vec<_> = sheet
            .warnings
            .iter()
            .filter(|warning| warning.code == WarningCode::StrengthRequirement)
            .collect();
        assert_eq!(strength_warnings.len(), 1);
        assert_eq!(
            strength_warnings[0].element,
            Some(ElementRef::Item(wearing))
        );
    }

    #[test]
    fn equipped_item_modifiers_add_on_top_of_the_armor_base() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Leather",
                Some(ItemProperties::Armor(armor(11, None))),
                Vec::new(),
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Ring of Protection",
                None,
                vec![Modifier {
                    target: stat("ac").expect("a literal stat"),
                    op: ModifierOp::Add {
                        value: Formula::Const(1),
                    },
                    when: Some(Condition::Attuned),
                    note: None,
                }],
            ),
            1,
            ItemState::Equipped,
        ));
        entity.body.inventory[1].attuned = true;
        let content = BTreeMap::new();

        assert_eq!(
            effective_ac(&derive_ac(&entity, &content)),
            14,
            "11 + 2 dex + 1 ring"
        );
    }

    /// The stats with disadvantage, in canonical order.
    fn hindered(sheet: &DerivedSheet) -> Vec<String> {
        sheet
            .values
            .iter()
            .filter(|(_, value)| value.hint == Some(RollHint::Disadvantage))
            .map(|(stat, _)| stat.to_string())
            .collect()
    }

    fn worn(name: &str, properties: ItemProperties) -> InventoryEntry {
        let item = inline(name, Some(properties), Vec::new());
        entry(InventoryEntryId::new(), item, 1, ItemState::Equipped)
    }

    fn codes(sheet: &DerivedSheet) -> Vec<WarningCode> {
        sheet.warnings.iter().map(|warning| warning.code).collect()
    }

    #[test]
    fn armor_without_proficiency_hinders_strength_and_dexterity() {
        let mut entity = hero();
        entity.body.proficiencies.armor = "light armor".to_owned();
        let plate = ArmorProperties {
            stealth_disadvantage: true,
            ..armor(18, Some(0))
        };
        let shield = ShieldProperties { ac_bonus: 2 };
        entity.body.inventory = vec![
            worn("Plate", ItemProperties::Armor(plate)),
            worn("Shield", ItemProperties::Shield(shield)),
        ];

        let sheet = derive_ac(&entity, &BTreeMap::new());

        assert_eq!(
            codes(&sheet),
            [WarningCode::ArmorProficiency, WarningCode::ArmorProficiency]
        );
        let mut expected = [
            "ability_mod.str",
            "ability_mod.dex",
            "save.str",
            "save.dex",
            "skill.athletics",
            "skill.acrobatics",
            "skill.sleight_of_hand",
            "skill.stealth",
            "initiative",
            "attack.melee",
            "attack.ranged",
        ];
        let mut hindered = hindered(&sheet);
        hindered.sort();
        expected.sort_unstable();
        assert_eq!(hindered, expected);
        let stealth = &sheet.values[&stat("skill.stealth").expect("a literal stat")];
        let reasons = stealth.breakdown.iter();
        let reasons: Vec<_> = reasons
            .filter(|it| it.op == ContributionOp::Disadvantage)
            .map(|it| it.label.as_str())
            .collect();
        assert_eq!(reasons, ["Plate (not proficient)"], "it does not add up");
        assert_eq!(effective_ac(&sheet), 20, "the armor still protects");
    }

    #[test]
    fn noisy_armor_hinders_stealth_alone() {
        let mut entity = hero();
        entity.body.proficiencies.armor = "all armor".to_owned();
        let mail = ArmorProperties {
            stealth_disadvantage: true,
            ..armor(16, Some(0))
        };
        entity.body.inventory = vec![worn("Chain Mail", ItemProperties::Armor(mail))];

        let on = derive_ac(&entity, &BTreeMap::new());
        entity.body.inventory[0].state = ItemState::Carried;
        let off = derive_ac(&entity, &BTreeMap::new());

        assert_eq!(hindered(&on), ["skill.stealth"]);
        assert!(on.warnings.is_empty(), "{:?}", on.warnings);
        assert!(hindered(&off).is_empty());
    }

    #[test]
    fn an_equipped_item_that_needs_attunement_says_so() {
        let mut entity = hero();
        let mut ring = inline("Ring", None, Vec::new());
        ring.requires_attunement = true;
        let id = InventoryEntryId::new();
        entity.body.inventory = vec![entry(id, ring, 1, ItemState::Equipped)];

        let without = derive_ac(&entity, &BTreeMap::new());
        entity.body.inventory[0].attuned = true;
        let attuned = derive_ac(&entity, &BTreeMap::new());
        entity.body.inventory[0].attuned = false;
        entity.body.inventory[0].state = ItemState::Carried;
        let carried = derive_ac(&entity, &BTreeMap::new());

        assert_eq!(codes(&without), [WarningCode::NotAttuned]);
        assert_eq!(without.warnings[0].element, Some(ElementRef::Item(id)));
        assert!(attuned.warnings.is_empty() && carried.warnings.is_empty());
    }

    fn number(sheet: &DerivedSheet, key: &str) -> Option<i32> {
        sheet.values[&stat(key).expect("a literal stat")].computed
    }

    #[test]
    fn armor_that_is_too_heavy_slows_everybody_but_dwarves() {
        let mut entity = hero();
        entity.body.speed.walk_ft = 30;
        let plate = ArmorProperties {
            strength_requirement: Some(15),
            ..armor(18, Some(0))
        };
        entity.body.inventory = vec![worn("Plate", ItemProperties::Armor(plate))];
        let speed =
            |entity: &StatblockEntity| number(&derive_ac(entity, &BTreeMap::new()), "speed");

        assert_eq!(speed(&entity), Some(20));
        entity.body.identity.race = Some(RefOrText::Text("Hill Dwarf".to_owned()));
        assert_eq!(speed(&entity), Some(30));
        entity.body.identity.race = None;
        entity.body.abilities.strength = 15;
        assert_eq!(speed(&entity), Some(30));
    }

    #[test]
    fn a_passive_score_follows_the_advantage_on_its_skill() {
        let mut entity = hero();
        let mail = ArmorProperties {
            stealth_disadvantage: true,
            ..armor(16, Some(0))
        };
        entity.body.inventory = vec![worn("Chain Mail", ItemProperties::Armor(mail))];

        let noisy = derive_ac(&entity, &BTreeMap::new());
        let InventoryItem::Inline(item) = &mut entity.body.inventory[0].item else {
            panic!("the armor is inline");
        };
        for skill in ["skill.stealth", "skill.perception"] {
            item.modifiers.push(Modifier {
                target: stat(skill).expect("a literal stat"),
                op: ModifierOp::Advantage,
                when: None,
                note: None,
            });
        }
        let helped = derive_ac(&entity, &BTreeMap::new());

        let passive = |sheet| {
            (
                number(sheet, "passive.stealth"),
                number(sheet, "passive.perception"),
            )
        };
        assert_eq!(passive(&noisy), (Some(7), Some(10)), "12 without the armor");
        assert_eq!(passive(&helped), (Some(12), Some(15)), "both cancel out");
    }
}
