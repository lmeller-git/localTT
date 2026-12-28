//! Whether an item stands in for cheap materials, and for whom.

use std::collections::BTreeMap;

use localtt_core::types::{InventoryEntry, InventoryItem, RefId};

use crate::content::{ContentData, ContentEntry};

/// What the text of a focus calls it, and the names it goes by without a text.
struct Kind {
    text: &'static str,
    names: &'static [&'static str],
    classes: &'static [&'static str],
}

const ARCANE: Kind = Kind {
    text: "arcane focus",
    names: &["crystal", "orb", "rod", "staff", "wand"],
    classes: &["sorcerer", "warlock", "wizard"],
};

const DRUIDIC: Kind = Kind {
    text: "druidic focus",
    names: &["sprig of mistletoe", "totem", "wooden staff", "yew wand"],
    classes: &["druid", "ranger"],
};

const HOLY: Kind = Kind {
    text: "holy symbol",
    names: &["amulet", "emblem", "reliquary"],
    classes: &["cleric", "paladin"],
};

const INSTRUMENT: Kind = Kind {
    text: "musical instrument",
    names: &[
        "bagpipes",
        "drum",
        "dulcimer",
        "flute",
        "horn",
        "lute",
        "lyre",
        "pan flute",
        "shawm",
        "viol",
    ],
    classes: &["bard"],
};

const KINDS: [Kind; 4] = [ARCANE, DRUIDIC, HOLY, INSTRUMENT];

/// How a focus is with its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Carried {
    /// In a hand, or worn like a holy symbol, so that no other hand is needed.
    InHand,
    /// Somewhere that a free hand can reach.
    WithinReach,
}

/// Whether an item replaces cheap materials for a spell of `class`.
///
/// A component pouch does for everybody. A focus does for its classes, and for
/// a class that is not in the 2014 rules, because nobody knows better. A focus
/// that does not say which kind it is does as well.
pub(super) fn carried(
    item: &InventoryEntry,
    class: &str,
    content: &BTreeMap<RefId, ContentEntry>,
) -> Option<Carried> {
    let name = item.known_name().trim().to_lowercase();
    let description = match &item.item {
        InventoryItem::Inline(inline) => inline.description.to_lowercase(),
        InventoryItem::Ref(link) => match content.get(&link.id).map(|entry| &entry.data) {
            Some(ContentData::Item(item)) => item.description.to_lowercase(),
            _ => String::new(),
        },
    };
    if name.contains("component pouch") {
        return Some(Carried::WithinReach);
    }
    let class = class.to_lowercase();
    let own = KINDS
        .iter()
        .find(|kind| kind.classes.iter().any(|known| class.contains(known)));
    let is_one = |kind: &Kind| {
        name.contains(kind.text)
            || description.contains(kind.text)
            || kind.names.contains(&name.as_str())
    };
    let suits = match own {
        Some(own) if is_one(own) => true,
        Some(_) if KINDS.iter().any(is_one) => false,
        None if KINDS.iter().any(is_one) => true,
        Some(_) | None => name.contains("focus") || description.contains("spellcasting focus"),
    };
    suits.then(|| {
        if item.state.is_equipped() || is_one(&HOLY) {
            Carried::InHand
        } else {
            Carried::WithinReach
        }
    })
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ext, InlineItem, InventoryEntryId, ItemKind, ItemState};

    use super::*;

    fn item(name: &str, description: &str) -> InventoryEntry {
        InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Inline(InlineItem {
                name: name.to_owned(),
                description: description.to_owned(),
                kind: ItemKind::Gear,
                requires_attunement: false,
                weight_oz: None,
                value: None,
                properties: None,
                modifiers: Vec::new(),
                resource: None,
                ext: Ext::default(),
            }),
            qty: 1,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    /// The classes for which the item is a focus.
    fn suits(name: &str, description: &str) -> Vec<&'static str> {
        let item = item(name, description);
        ["Bard", "Cleric", "Druid", "Wizard", "Blood Mage"]
            .into_iter()
            .filter(|class| carried(&item, class, &BTreeMap::new()).is_some())
            .collect()
    }

    #[test]
    fn a_focus_does_for_its_classes() {
        let everybody = ["Bard", "Cleric", "Druid", "Wizard", "Blood Mage"];

        assert_eq!(suits("Component Pouch", ""), everybody);
        assert_eq!(suits("Gnarled focus", ""), everybody);
        assert_eq!(
            suits("Crystal", "Can be used as an Arcane Focus."),
            ["Wizard", "Blood Mage"]
        );
        assert_eq!(suits("Druidic focus of oak", ""), ["Druid", "Blood Mage"]);
        assert_eq!(suits("Holy Symbol", ""), ["Cleric", "Blood Mage"]);
        assert_eq!(suits("Lute", ""), ["Bard", "Blood Mage"]);
        assert!(suits("Rope", "").is_empty());
        assert!(suits("Wand of Secrets", "It finds doors.").is_empty());
    }

    #[test]
    fn a_holy_symbol_is_worn_and_other_foci_are_held_once_equipped() {
        let none = BTreeMap::new();
        let mut orb = item("Orb", "");

        let packed = carried(&orb, "Wizard", &none);
        orb.state = ItemState::Equipped;
        let held = carried(&orb, "Wizard", &none);
        let symbol = carried(&item("Emblem", ""), "Paladin", &none);

        assert_eq!(packed, Some(Carried::WithinReach));
        assert_eq!(
            (held, symbol),
            (Some(Carried::InHand), Some(Carried::InHand))
        );
    }
}
