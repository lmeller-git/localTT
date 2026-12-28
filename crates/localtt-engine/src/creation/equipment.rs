//! What a new character carries.

use localtt_core::types::{
    ContentRef,
    Ext,
    InlineItem,
    InventoryEntry,
    InventoryEntryId,
    InventoryItem,
    ItemKind,
    ItemState,
    RefOrText,
};

use super::Undecided;
use crate::content::{EquipmentOption, ItemSummary, Supply, item_named};

/// The items taken so far.
pub(super) struct Bag<'a> {
    known: &'a [ItemSummary],
    entries: Vec<InventoryEntry>,
}

impl<'a> Bag<'a> {
    pub(super) const fn new(known: &'a [ItemSummary]) -> Self {
        Self {
            known,
            entries: Vec::new(),
        }
    }

    pub(super) fn into_entries(self) -> Vec<InventoryEntry> {
        self.entries
    }

    /// Takes everything in one option, with `picks` where it leaves the item
    /// open, and says what is still missing.
    pub(super) fn take(
        &mut self,
        option: &EquipmentOption,
        picks: &[Option<RefOrText>],
    ) -> Vec<Undecided> {
        let mut picks = picks.iter();
        let mut missing = Vec::new();
        for supply in &option.items {
            if !supply.any {
                self.add_supply(supply);
                continue;
            }
            let mut open = 0;
            for _ in 0..supply.count {
                match picks.next() {
                    Some(Some(item)) => self.add_choice(item),
                    Some(None) | None => open += 1,
                }
            }
            if open > 0 {
                missing.push(Undecided::Item {
                    group: supply.name.clone(),
                    count: open,
                });
            }
        }
        missing
    }

    fn add_supply(&mut self, supply: &Supply) {
        match item_named(self.known, &supply.name) {
            Some(item) => self.add_or_unpack(item, supply.count),
            None => self.add_unknown(&supply.name, supply.count),
        }
    }

    fn add_choice(&mut self, choice: &RefOrText) {
        let item = match choice {
            RefOrText::Ref(link) => self.known.iter().find(|item| item.id == link.id),
            RefOrText::Text(name) => item_named(self.known, name),
        };
        match (item, choice) {
            (Some(item), _) => self.add_or_unpack(item, 1),
            (None, RefOrText::Ref(link)) => {
                self.push(InventoryItem::Ref(link.clone()), ItemKind::Other, 1);
            }
            (None, RefOrText::Text(name)) => self.add_unknown(name.trim(), 1),
        }
    }

    /// Adds an item, or what is inside a pack.
    fn add_or_unpack(&mut self, item: &ItemSummary, count: u16) {
        if item.facts.contents.is_empty() {
            self.add(item, count);
            return;
        }
        for supply in &item.facts.contents {
            let count = supply.count.saturating_mul(count);
            // A pack inside a pack stays closed, so that no pack can hold itself.
            match item_named(self.known, &supply.name) {
                Some(item) => self.add(item, count),
                None => self.add_unknown(&supply.name, count),
            }
        }
    }

    fn add(&mut self, item: &ItemSummary, count: u16) {
        let link = ContentRef {
            id: item.id.clone(),
            name: item.name.clone(),
        };
        self.push(InventoryItem::Ref(link), item.kind, count);
    }

    fn add_unknown(&mut self, name: &str, count: u16) {
        let item = InlineItem {
            name: name.to_owned(),
            description: String::new(),
            kind: ItemKind::Gear,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::new(),
        };
        self.push(InventoryItem::Inline(item), ItemKind::Gear, count);
    }

    fn push(&mut self, item: InventoryItem, kind: ItemKind, count: u16) {
        let qty = i32::from(count);
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.item == item) {
            entry.qty += qty;
            return;
        }
        let state = self.state(kind);
        self.entries.push(InventoryEntry {
            id: InventoryEntryId::new(),
            item,
            qty,
            state,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        });
    }

    /// Weapons are at hand, and so are the first armor and the first shield.
    fn state(&self, kind: ItemKind) -> ItemState {
        let worn = |kind: ItemKind| {
            self.entries.iter().any(|entry| {
                let InventoryItem::Ref(link) = &entry.item else {
                    return false;
                };
                let known = self.known.iter().find(|item| item.id == link.id);
                entry.state.is_equipped() && known.is_some_and(|item| item.kind == kind)
            })
        };
        match kind {
            ItemKind::Weapon => ItemState::Equipped,
            ItemKind::Armor | ItemKind::Shield if !worn(kind) => ItemState::Equipped,
            _ => ItemState::Carried,
        }
    }
}
