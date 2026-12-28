//! Recognizing the entries of a sheet in another version of it.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Debug,
};

use localtt_core::types::{
    AttackEntry,
    AttackEntryId,
    ClassLevel,
    ClassLevelId,
    FeatureEntry,
    FeatureEntryId,
    InventoryEntry,
    InventoryEntryId,
    InventoryItem,
    RefId,
    RefOrText,
    Resource,
    ResourceId,
    ResourceKind,
    SpellEntry,
    SpellEntryId,
    SpellcastingBlock,
    SpellcastingBlockId,
};

/// One entry of a list on the sheet.
pub(super) trait Entry: Clone + PartialEq + Debug {
    type Id: Copy + Ord;

    fn id(&self) -> Self::Id;

    fn set_id(&mut self, id: Self::Id);

    /// Whether both mean the same thing, although their ids differ.
    fn is_like(&self, other: &Self) -> bool;
}

macro_rules! entry {
    ($entry:ty, $id:ty, $is_like:expr) => {
        impl Entry for $entry {
            type Id = $id;

            fn id(&self) -> Self::Id {
                self.id
            }

            fn set_id(&mut self, id: Self::Id) {
                self.id = id;
            }

            fn is_like(&self, other: &Self) -> bool {
                let is_like: fn(&Self, &Self) -> bool = $is_like;
                is_like(self, other)
            }
        }
    };
}

entry!(ClassLevel, ClassLevelId, |a, b| same_source(
    &a.class, &b.class
));
entry!(SpellcastingBlock, SpellcastingBlockId, |a, b| {
    same_source(&a.source, &b.source)
});
entry!(SpellEntry, SpellEntryId, |a, b| {
    same_content(
        (a.reference.as_ref(), &a.name),
        (b.reference.as_ref(), &b.name),
    )
});
entry!(InventoryEntry, InventoryEntryId, |a, b| {
    same_content(
        (item_reference(a), a.known_name()),
        (item_reference(b), b.known_name()),
    )
});
entry!(AttackEntry, AttackEntryId, |a, b| same_name(
    &a.name, &b.name
));
// The features of a class all refer to that class.
entry!(FeatureEntry, FeatureEntryId, |a, b| same_name(
    &a.name, &b.name
));
entry!(Resource, ResourceId, |a, b| {
    a.kind == b.kind
        && match a.kind {
            ResourceKind::SpellSlot { .. }
            | ResourceKind::PactSlot
            | ResourceKind::HitDie { .. } => true,
            ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => {
                same_name(&a.name, &b.name)
            }
        }
});

fn item_reference(entry: &InventoryEntry) -> Option<&RefId> {
    match &entry.item {
        InventoryItem::Ref(reference) => Some(&reference.id),
        InventoryItem::Inline(_) => None,
    }
}

fn same_source(a: &RefOrText, b: &RefOrText) -> bool {
    fn parts(source: &RefOrText) -> (Option<&RefId>, &str) {
        match source {
            RefOrText::Ref(reference) => (Some(&reference.id), &reference.name),
            RefOrText::Text(name) => (None, name),
        }
    }
    same_content(parts(a), parts(b))
}

/// Two references decide; a name decides when one of them has none.
fn same_content(a: (Option<&RefId>, &str), b: (Option<&RefId>, &str)) -> bool {
    match (a.0, b.0) {
        (Some(a), Some(b)) => a == b,
        _ => same_name(a.1, b.1),
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Gives every entry of `file` that means one of `ours` the id it has there, and
/// the entries of `shared` the same new ids. Returns which ids were replaced.
///
/// Both sides may have added the same spell, and each gave it an id of its own.
/// Two entries that were both in the shared version are two different ones, even
/// if they look the same.
pub(super) fn align<E: Entry>(
    ours: &[E],
    file: &mut Vec<E>,
    mut shared: Option<&mut Vec<E>>,
) -> BTreeMap<E::Id, E::Id> {
    // A file can say anything, also the same id twice.
    let mut seen = BTreeSet::new();
    file.retain(|entry| seen.insert(entry.id()));
    let before: BTreeSet<E::Id> = shared
        .iter()
        .flat_map(|entries| entries.iter().map(Entry::id))
        .collect();
    let ids: BTreeSet<E::Id> = ours.iter().map(Entry::id).collect();
    let mut free: Vec<&E> = ours
        .iter()
        .filter(|entry| !seen.contains(&entry.id()))
        .collect();
    let mut replaced = BTreeMap::new();
    for entry in file.iter_mut().filter(|entry| !ids.contains(&entry.id())) {
        let old = entry.id();
        let found = free.iter().position(|known| {
            known.is_like(entry) && !(before.contains(&old) && before.contains(&known.id()))
        });
        if let Some(index) = found {
            let id = free.remove(index).id();
            entry.set_id(id);
            replaced.insert(old, id);
        }
    }
    for entry in shared.iter_mut().flat_map(|entries| entries.iter_mut()) {
        if let Some(id) = replaced.get(&entry.id()) {
            entry.set_id(*id);
        }
    }
    replaced
}

pub(super) fn find<E: Entry>(entries: &[E], id: E::Id) -> Option<&E> {
    entries.iter().find(|entry| entry.id() == id)
}
