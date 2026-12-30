//! A guess at what a creature has in its hands (see `docs/engine.md` section 3.10).
//!
//! "Equipped" also lists the weapons somebody wears on the belt, because only
//! equipped weapons have an attack line. So a second weapon alone says nothing,
//! while a shield is strapped on and stays there. A weapon marked as held with
//! both hands says that the others are not in hand.

use localtt_core::types::{ItemProperties, ItemState, WeaponTag};

use super::collect::ItemSource;

/// The equipped shield, if there is one.
pub(super) fn shield<'a>(items: &[ItemSource<'a>]) -> Option<&'a str> {
    let mut worn = items.iter().filter(|source| source.is_worn());
    let shield = worn.find(|source| {
        let properties = source.item.and_then(|item| item.properties.as_ref());
        matches!(properties, Some(ItemProperties::Shield(_)))
    })?;
    Some(shield.entry.known_name())
}

/// What fills both hands: a shield beside a weapon, or two light melee weapons,
/// which only a fighter with one in each hand equips together. Empty when a hand
/// is likely free; one that holds a weapon along with the other can let go.
pub(super) fn full<'a>(items: &[ItemSource<'a>]) -> Vec<&'a str> {
    let weapons = || {
        let worn = items.iter().filter(|source| source.is_worn());
        worn.filter_map(|source| match source.item?.properties.as_ref()? {
            ItemProperties::Weapon(weapon) => Some((source.entry.known_name(), weapon)),
            ItemProperties::Armor(_) | ItemProperties::Shield(_) => None,
        })
    };
    if let Some(shield) = shield(items) {
        let mut weapons = weapons();
        return weapons
            .next()
            .map_or_else(Vec::new, |(weapon, _)| vec![shield, weapon]);
    }
    if items
        .iter()
        .any(|source| source.usable && source.entry.state == ItemState::BothHands)
    {
        return Vec::new();
    }
    let light: Vec<_> = weapons()
        .filter(|(_, weapon)| {
            weapon.tags.contains(&WeaponTag::Light) && !weapon.tags.contains(&WeaponTag::Ammunition)
        })
        .map(|(name, _)| name)
        .take(2)
        .collect();
    if light.len() == 2 { light } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        Ext,
        InlineItem,
        InventoryEntry,
        InventoryEntryId,
        InventoryItem,
        ItemKind,
        ItemState,
        ShieldProperties,
        WeaponProperties,
    };

    use super::*;

    fn entry(name: &str, properties: ItemProperties) -> InventoryEntry {
        InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Inline(InlineItem {
                name: name.to_owned(),
                description: String::new(),
                kind: ItemKind::Other,
                requires_attunement: false,
                weight_oz: None,
                value: None,
                properties: Some(properties),
                modifiers: Vec::new(),
                resource: None,
                ext: Ext::default(),
            }),
            qty: 1,
            state: ItemState::Equipped,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    fn weapon(name: &str, tags: &[WeaponTag]) -> InventoryEntry {
        let weapon = WeaponProperties {
            category: None,
            damage: None,
            damage_type: None,
            range_ft: None,
            versatile_damage: None,
            tags: tags.to_vec(),
            bonus: 0,
        };
        entry(name, ItemProperties::Weapon(weapon))
    }

    fn a_shield() -> InventoryEntry {
        entry(
            "Shield",
            ItemProperties::Shield(ShieldProperties { ac_bonus: 2 }),
        )
    }

    fn full_with(entries: &[InventoryEntry]) -> Vec<&str> {
        let sources: Vec<_> = entries
            .iter()
            .map(|entry| ItemSource {
                entry,
                item: match &entry.item {
                    InventoryItem::Inline(item) => Some(item),
                    InventoryItem::Ref(_) => None,
                },
                magical: false,
                usable: true,
            })
            .collect();
        full(&sources)
    }

    #[test]
    fn a_shield_and_a_weapon_fill_both_hands() {
        let mace = weapon("Mace", &[]);

        assert_eq!(full_with(&[mace.clone(), a_shield()]), ["Shield", "Mace"]);
        assert!(full_with(&[a_shield()]).is_empty());
        let mut away = a_shield();
        away.state = ItemState::Carried;
        assert!(full_with(&[mace, away]).is_empty());
    }

    #[test]
    fn only_two_light_melee_weapons_count_as_one_in_each_hand() {
        let light = [WeaponTag::Light];
        let dagger = weapon("Dagger", &light);
        let staff = weapon("Quarterstaff", &[WeaponTag::Versatile]);
        let greatsword = weapon("Greatsword", &[WeaponTag::TwoHanded]);
        let crossbow = weapon("Hand crossbow", &[WeaponTag::Light, WeaponTag::Ammunition]);

        assert_eq!(
            full_with(&[staff.clone(), dagger.clone(), weapon("Shortsword", &light)]),
            ["Dagger", "Shortsword"]
        );
        assert!(full_with(&[dagger.clone(), staff.clone(), crossbow]).is_empty());
        let mut both = staff;
        both.state = ItemState::BothHands;
        assert!(
            full_with(&[dagger, weapon("Shortsword", &light), both]).is_empty(),
            "the light ones are on the belt"
        );
        assert!(
            full_with(&[greatsword]).is_empty(),
            "one hand holds it while the other casts"
        );
    }
}
