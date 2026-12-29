//! The packs a campaign can use, for its DM.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackDto {
    /// Its name, which is also its namespace.
    pub name: String,
    /// The title of the book; empty when it cannot be read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The licence; empty when none is given.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    /// The folder on the machine of the server, for a pack added by its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Whether the campaign uses it.
    pub used: bool,
    /// Why it is not used although it was chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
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
}
