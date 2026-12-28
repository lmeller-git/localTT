//! The shipped `srd2014` snapshot inside the program (feature `srd`).
//!
//! A browser page has no folder to read, so the files are part of the build.

use std::path::Path;

use localtt_core::types::RefId;
use localtt_engine::content::{ContentEntry, ContentFault, ContentSummary, Provenance};

use crate::reference::{
    IndexedSources,
    SnapshotReader,
    snapshot::{IndexRow, parse_aliases, parse_entry, parse_index},
    source::summaries_of,
};

/// `index.json` of the shipped snapshot.
const INDEX: &[u8] = include_bytes!("../../data/srd2014/index.json");

/// `entries.jsonl` of the shipped snapshot.
const ENTRIES: &[u8] = include_bytes!("../../data/srd2014/entries.jsonl");

/// `aliases.json` of the shipped snapshot.
const ALIASES: &[u8] = include_bytes!("../../data/srd2014/aliases.json");

/// A snapshot whose files are in memory; bodies are parsed when asked for.
struct EmbeddedSnapshot {
    /// Provenance from `index.json`.
    provenance: Provenance,
    /// Index rows, ascending by id.
    rows: Vec<IndexRow>,
    /// `(alias, target)` rows.
    aliases: Vec<(RefId, RefId)>,
    /// The content of `entries.jsonl`.
    entries: &'static [u8],
}

impl EmbeddedSnapshot {
    /// Reads the index and the aliases, with the checks a directory gets.
    fn open(index: &[u8], entries: &'static [u8], aliases: &[u8]) -> Result<Self, ContentFault> {
        let index = parse_index(Path::new("index.json"), index)?;
        let aliases = parse_aliases(Path::new("aliases.json"), aliases)?
            .into_iter()
            .map(|row| (row.alias, row.target))
            .collect();
        Ok(Self {
            provenance: index.provenance,
            rows: index.rows,
            aliases,
            entries,
        })
    }

    /// The line that starts at `offset`; empty past the end.
    fn line(&self, offset: u64) -> &'static [u8] {
        usize::try_from(offset)
            .ok()
            .and_then(|start| self.entries.get(start..))
            .and_then(|rest| rest.split(|byte| *byte == b'\n').next())
            .unwrap_or_default()
    }
}

impl SnapshotReader for EmbeddedSnapshot {
    #[inline]
    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    #[inline]
    fn summaries(&self) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(summaries_of(&self.rows))
    }

    #[inline]
    fn entry(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        let Ok(position) = self.rows.binary_search_by(|row| row.id.cmp(id)) else {
            return Ok(None);
        };
        let row = &self.rows[position];
        parse_entry(
            Path::new("entries.jsonl"),
            self.line(row.offset),
            row,
            &self.provenance,
        )
        .map(Some)
    }

    #[inline]
    fn aliases(&self) -> Result<Vec<(RefId, RefId)>, ContentFault> {
        Ok(self.aliases.clone())
    }
}

impl IndexedSources {
    /// The free rules that are part of the program (feature `srd`): the same
    /// entries as under [`SHIPPED_DATA_ROOT`](crate::reference::SHIPPED_DATA_ROOT),
    /// without a file system.
    ///
    /// # Errors
    ///
    /// A [`ContentFault`] if the files this program was built with are damaged.
    #[inline]
    pub fn built_in() -> Result<Self, ContentFault> {
        let snapshot = EmbeddedSnapshot::open(INDEX, ENTRIES, ALIASES)?;
        Self::from_readers(vec![Box::new(snapshot)])
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ability, DiceExpr};
    use localtt_engine::content::{ContentData, ContentKind, SpellEffect};

    use super::*;
    use crate::reference::{SHIPPED_DATA_ROOT, source::DirSnapshot};

    #[test]
    fn the_shipped_spells_say_what_they_roll() {
        let built_in = EmbeddedSnapshot::open(INDEX, ENTRIES, ALIASES).expect("the files open");
        let mut effects: Vec<(String, SpellEffect)> = Vec::new();
        for summary in built_in.summaries().expect("the names read") {
            let entry = built_in.entry(&summary.id).expect("the entry reads");
            if summary.kind == ContentKind::Spell
                && let Some(ContentData::Spell(spell)) = entry.map(|entry| entry.data)
                && let Some(effect) = spell.effect
            {
                effects.push((summary.name, effect));
            }
        }

        let with_rolls = effects
            .iter()
            .filter(|(_, effect)| !effect.rolls.is_empty());
        assert_eq!((effects.len(), with_rolls.count()), (147, 90));
        let (_, fireball) = effects
            .iter()
            .find(|(name, _)| name == "Fireball")
            .expect("the free rules have it");
        assert_eq!(fireball.saves, [Ability::Dexterity]);
        let dice = DiceExpr::Roll {
            count: 10,
            sides: 6,
            keep: None,
        };
        assert_eq!(fireball.rolls[0].after(2, 4), (dice, 1));
    }

    #[test]
    fn the_built_in_rules_equal_the_directory() {
        let built_in = EmbeddedSnapshot::open(INDEX, ENTRIES, ALIASES).expect("the files open");
        let directory = DirSnapshot::open(&Path::new(SHIPPED_DATA_ROOT).join("srd2014"))
            .expect("the directory opens");

        assert_eq!(built_in.provenance(), directory.provenance());
        assert_eq!(
            built_in.aliases,
            directory.aliases().expect("the aliases read")
        );
        let summaries = built_in.summaries().expect("the names read");
        assert_eq!(summaries, directory.summaries().expect("the names read"));
        assert!(!summaries.is_empty());
        for summary in summaries {
            let entry = built_in.entry(&summary.id).expect("the entry reads");
            assert!(entry.is_some(), "{} is missing", summary.id);
            assert_eq!(
                entry,
                directory.entry(&summary.id).expect("the entry reads")
            );
        }
    }

    #[test]
    fn an_offset_past_the_end_is_a_fault() {
        let snapshot = EmbeddedSnapshot::open(INDEX, b"", ALIASES).expect("the index opens");
        let id = snapshot.rows[1].id.clone();

        assert!(matches!(
            snapshot.entry(&id),
            Err(ContentFault::Corrupt { .. })
        ));
    }
}
