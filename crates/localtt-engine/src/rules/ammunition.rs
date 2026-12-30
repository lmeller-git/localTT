//! A guess at what a ranged weapon shoots (see `docs/engine.md` section 3.7), by
//! the names of the weapon and of the items.

use localtt_core::types::{InventoryEntryId, ItemProperties, ItemState};

use super::collect::ItemSource;

/// The ammunition that an attack takes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ammunition {
    /// The inventory entry it lies in.
    pub entry: InventoryEntryId,
    /// What the table calls it.
    pub name: String,
    /// How many are left; may be none.
    pub left: i32,
}

/// What `weapon` shoots, from the items the creature has. What is left goes
/// before what is used up, what is equipped before what is only carried.
pub(super) fn find(weapon: &str, items: &[ItemSource<'_>]) -> Option<Ammunition> {
    let kind = kind_for(weapon)?;
    let fitting = items.iter().filter(|source| is_kind(source, kind));
    let best = fitting.min_by_key(|source| {
        let state = source.entry.state;
        (
            source.entry.qty < 1,
            !state.is_equipped(),
            state == ItemState::Stowed,
        )
    })?;
    Some(Ammunition {
        entry: best.entry.id,
        name: best.entry.known_name().to_owned(),
        left: best.entry.qty.max(0),
    })
}

/// The word for what a weapon shoots.
fn kind_for(weapon: &str) -> Option<&'static str> {
    let weapon = weapon.to_lowercase();
    let kinds = [
        ("crossbow", "bolt"),
        ("blowgun", "needle"),
        ("bow", "arrow"),
        ("sling", "bullet"),
    ];
    let (_, kind) = kinds.into_iter().find(|(name, _)| weapon.contains(name))?;
    Some(kind)
}

/// Whether an item is such ammunition. A case for bolts is none, and an "arrow
/// of slaying" is only shot by who has it equipped.
fn is_kind(source: &ItemSource<'_>, kind: &str) -> bool {
    let properties = source.item.and_then(|item| item.properties.as_ref());
    match properties {
        Some(ItemProperties::Weapon(weapon)) if weapon.damage.is_some() => return false,
        Some(ItemProperties::Armor(_) | ItemProperties::Shield(_)) => return false,
        Some(ItemProperties::Weapon(_)) | None => {}
    }
    let name = source.entry.known_name().to_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    let has = |wanted: &str| words.contains(&wanted);
    let is_ammunition = words
        .iter()
        .any(|word| word.strip_suffix('s').unwrap_or(word) == kind);
    is_ammunition
        && !has("case")
        && !has("quiver")
        && (!has("of") || source.entry.state.is_equipped())
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ext, InlineItem, InventoryEntry, InventoryItem, ItemKind};

    use super::*;

    /// What `weapon` shoots, and how many are left, from items by name, amount
    /// and state.
    fn found(weapon: &str, items: &[(&str, i32, ItemState)]) -> Option<(String, i32)> {
        let entries: Vec<InventoryEntry> = items
            .iter()
            .map(|(name, qty, state)| InventoryEntry {
                id: InventoryEntryId::new(),
                item: InventoryItem::Inline(InlineItem {
                    name: (*name).to_owned(),
                    description: String::new(),
                    kind: ItemKind::Gear,
                    requires_attunement: false,
                    weight_oz: None,
                    value: None,
                    properties: None,
                    modifiers: Vec::new(),
                    resource: None,
                    ext: Ext::default(),
                }),
                qty: *qty,
                state: *state,
                attuned: false,
                notes: String::new(),
                unidentified: None,
                shot: 0,
            })
            .collect();
        let sources: Vec<ItemSource<'_>> = entries
            .iter()
            .map(|entry| ItemSource {
                entry,
                item: match &entry.item {
                    InventoryItem::Inline(item) => Some(item),
                    InventoryItem::Ref(_) => None,
                },
                magical: false,
                usable: entry.qty > 0,
            })
            .collect();
        find(weapon, &sources).map(|found| (found.name, found.left))
    }

    #[test]
    fn each_weapon_shoots_its_own_kind() {
        use ItemState::Carried;
        let items = [
            ("Case, Crossbow Bolt", 1, Carried),
            ("Quiver of Arrows", 1, Carried),
            ("Arrow of Slaying", 1, Carried),
            ("Crossbow Bolts", 12, Carried),
            ("Arrow (bow)", 20, Carried),
            ("Blowgun Needles", 50, Carried),
            ("Sling Bullets", 9, Carried),
        ];
        for (weapon, name, left) in [
            ("Longbow +1", "Arrow (bow)", 20),
            ("Crossbow, light", "Crossbow Bolts", 12),
            ("Blowgun", "Blowgun Needles", 50),
            ("Sling", "Sling Bullets", 9),
        ] {
            assert_eq!(found(weapon, &items), Some((name.to_owned(), left)));
        }
        assert_eq!(found("Net", &items), None);
        assert_eq!(found("Longbow", &items[..3]), None);
    }

    #[test]
    fn what_is_left_and_equipped_goes_first() {
        use ItemState::{Carried, Equipped, Stowed};
        let mut items = [
            ("Arrows", 5, Stowed),
            ("Silvered Arrows", 4, Carried),
            ("Arrow of Slaying", 1, Equipped),
        ];
        let name = |items: &[_]| found("Shortbow", items).map(|(name, _)| name);

        assert_eq!(name(&items).as_deref(), Some("Arrow of Slaying"));
        items[2].1 = 0;
        assert_eq!(name(&items).as_deref(), Some("Silvered Arrows"));
        items[1].1 = 0;
        assert_eq!(name(&items).as_deref(), Some("Arrows"));
        items[0].1 = 0;
        assert_eq!(
            found("Shortbow", &items),
            Some(("Arrow of Slaying".to_owned(), 0)),
            "none left is worth saying"
        );
    }
}
