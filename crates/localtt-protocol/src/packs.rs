//! The packs a campaign can use, for its DM.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{PackAbout, PackOrigin, RefId};
use serde::{Deserialize, Serialize};

use crate::ContentKindDto;

/// Every pack that is there, and what is wrong with them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PacksDto {
    /// The packs, by name.
    pub packs: Vec<PackDto>,
    /// What does not work as somebody meant it, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// One pack.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PackDto {
    /// Its name, which is also its namespace.
    pub name: String,
    /// The title of the book; empty when it cannot be read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The licence; empty when none is given.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    /// What sort of book it is.
    #[serde(default, skip_serializing_if = "is_unknown")]
    pub about: PackAbout,
    /// How it came to be; `None` when there is no pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PackOrigin>,
    /// How many entries of each kind it has.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub entries: BTreeMap<ContentKindDto, usize>,
    /// The folder on the machine of the server, for a pack added by its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether the campaign uses it.
    pub used: bool,
    /// Whether entries can be added to it, because it is written by hand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// Why it is not used although it was chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

fn is_unknown(about: &PackAbout) -> bool {
    *about == PackAbout::default()
}

/// Which packs a campaign uses: all that are there, except for `off`.
///
/// Both parts are required, so that an incomplete request switches nothing on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackChoiceDto {
    /// The names of the packs it does not use.
    pub off: BTreeSet<String>,
    /// Full paths of folders with a pack that lie elsewhere.
    pub folders: Vec<String>,
}

/// A text to make a pack entry of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftRequestDto {
    /// What it describes.
    pub kind: ContentKindDto,
    /// The text, such as a page of a book; empty for a form without values.
    pub text: String,
}

/// The file of a pack entry: facts between two `+++` lines, then the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryFileDto {
    /// The whole file.
    pub text: String,
}

/// A pack entry to keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepEntryDto {
    /// The name of a pack that is written by hand, or of a new one, which starts
    /// with `pack.`.
    pub pack: String,
    /// What the entry describes.
    pub kind: ContentKindDto,
    /// The whole file.
    pub text: String,
    /// The entry of this pack that it is written over; nothing is written over
    /// without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<RefId>,
}

/// Whether an entry was kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptEntryDto {
    /// The id it has now; `None` when it was not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<RefId>,
    /// What is wrong with it, for the person who wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl PacksDto {
    /// The choice that these packs are the result of.
    #[must_use]
    #[inline]
    pub fn choice(&self) -> PackChoiceDto {
        let off = self
            .packs
            .iter()
            .filter(|pack| !pack.used && pack.problem.is_none())
            .map(|pack| pack.name.clone());
        PackChoiceDto {
            off: off.collect(),
            folders: self
                .packs
                .iter()
                .filter_map(|pack| pack.folder.clone())
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_choice_follows_from_the_packs() {
        let packs: PacksDto = serde_json::from_value(json!({ "packs": [
            { "name": "a", "used": false },
            { "name": "b", "used": true, "folder": "/packs/b" },
            { "name": "/packs/c", "used": false, "folder": "/packs/c", "problem": "gone" },
        ]}))
        .expect("the packs parse");

        let choice = packs.choice();

        assert_eq!(
            serde_json::to_value(&choice).expect("it serializes"),
            json!({ "off": ["a"], "folders": ["/packs/b", "/packs/c"] })
        );
    }

    #[test]
    fn what_is_not_known_is_not_sent() {
        let pack = PackDto {
            name: "a".to_owned(),
            used: true,
            ..PackDto::default()
        };
        assert_eq!(
            serde_json::to_value(pack).expect("it serializes"),
            json!({ "name": "a", "used": true })
        );
    }

    #[test]
    fn a_pack_says_what_sort_of_book_it_is() {
        let sent = json!({
            "name": "a",
            "about": { "kind": "adventure", "edition": "2014", "published": "2016" },
            "origin": "by_hand",
            "entries": { "monster": 2 },
            "used": false,
        });
        let pack: PackDto = serde_json::from_value(sent.clone()).expect("the pack parses");
        assert_eq!(pack.origin, Some(PackOrigin::ByHand));
        assert_eq!(pack.entries[&ContentKindDto::Monster], 2);
        assert_eq!(serde_json::to_value(pack).expect("it serializes"), sent);
    }

    #[test]
    fn an_entry_and_its_answer_are_short_on_the_wire() {
        let entry: KeepEntryDto =
            serde_json::from_value(json!({ "pack": "pack.home", "kind": "item", "text": "+++" }))
                .expect("it reads");
        assert_eq!((entry.kind, &entry.instead), (ContentKindDto::Item, &None));
        assert_eq!(
            serde_json::to_value(entry).expect("it serializes"),
            json!({ "pack": "pack.home", "kind": "item", "text": "+++" })
        );
        assert_eq!(
            serde_json::to_value(KeptEntryDto::default()).expect("it serializes"),
            json!({})
        );
    }
}
