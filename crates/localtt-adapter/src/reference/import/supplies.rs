//! Items out of prose, such as `A longbow and a quiver of 20 arrows`.

use std::collections::BTreeSet;

use localtt_core::types::ItemKind;
use localtt_engine::content::{ContentData, ContentEntry, Supply, item_words, singular};

/// Names the rules use for an item whose entry is called something else.
const OTHER_NAMES: [(&str, &str); 3] = [
    ("flask oil", "Lamp Oil (flask)"),
    ("costume", "Clothes, Costume"),
    ("bolt", "Crossbow Bolt"),
];

/// Words before an item that name neither it nor how many there are.
const ARTICLES: [&str; 5] = ["a", "an", "any", "other", "set of"];

/// The mundane items and the groups that prose can mean.
pub(super) struct Names {
    items: Vec<(BTreeSet<String>, String)>,
    groups: BTreeSet<Vec<String>>,
}

impl Names {
    /// The names among `entries`. An item with many words in its name is only
    /// found when the prose has them all, so magic items do no harm.
    pub(super) fn new(entries: &[ContentEntry]) -> Self {
        let mut items = Vec::new();
        let mut groups = BTreeSet::new();
        for entry in entries {
            let ContentData::Item(item) = &entry.data else {
                continue;
            };
            if !matches!(item.kind, ItemKind::Wondrous | ItemKind::Other) {
                items.push((item_words(&entry.name), entry.name.clone()));
            }
            if !entry.item.group.is_empty() {
                groups.insert(entry.item.group.split(' ').map(str::to_owned).collect());
            }
        }
        Self { items, groups }
    }

    /// The items of a list with commas and `and`.
    pub(super) fn list(&self, text: &str) -> Vec<Supply> {
        let text = without_remarks(text);
        text.split(", ")
            .map(|part| part.trim().trim_start_matches("and "))
            .flat_map(|part| self.halves(part))
            .flat_map(|part| self.phrase(part))
            .collect()
    }

    /// Splits at an `and` between two items, but not in `cases for maps and
    /// scrolls`.
    fn halves<'a>(&self, part: &'a str) -> Vec<&'a str> {
        match part.split_once(" and ") {
            Some((first, second))
                if counted(second).is_some_and(|(_, rest)| rest != second)
                    || self.item(second).is_some() =>
            {
                let mut halves = vec![first];
                halves.extend(self.halves(second));
                halves
            }
            _ => vec![part],
        }
    }

    /// One item with its count. A quiver of 20 arrows is a quiver and arrows.
    fn phrase(&self, phrase: &str) -> Vec<Supply> {
        let phrase = phrase.trim().trim_end_matches('.');
        let Some((count, name)) = counted(phrase) else {
            return Vec::new();
        };
        if let Some((holder, held)) = name.split_once(" of ")
            && held.starts_with(|first: char| first.is_ascii_digit())
            && let Some(holder) = self.item(holder)
        {
            let mut both = vec![Supply {
                name: holder.to_owned(),
                count,
                any: false,
            }];
            both.extend(self.phrase(held));
            return both;
        }
        if let Some(group) = self.group(name) {
            return vec![Supply {
                name: group,
                count,
                any: true,
            }];
        }
        let name = self.item(name).map_or_else(
            || own_name(if count == 1 { phrase } else { name }, count),
            str::to_owned,
        );
        vec![Supply {
            name,
            count,
            any: false,
        }]
    }

    /// The group a phrase asks for, in the singular; every word has to belong to
    /// it.
    pub(super) fn group(&self, phrase: &str) -> Option<String> {
        let words: Vec<String> = phrase
            .to_lowercase()
            .split_whitespace()
            .filter(|word| !ARTICLES.contains(word))
            .map(str::to_owned)
            .collect();
        let last = words.last()?;
        self.groups.iter().find_map(|group| {
            let noun = group.last()?;
            let matches = singular(last) == singular(noun)
                && words[..words.len() - 1]
                    .iter()
                    .all(|word| group.contains(word));
            // "Two shields" are a plain item, not a choice.
            (matches && group.len() > 1).then(|| {
                let mut name = words[..words.len() - 1].to_vec();
                name.push(noun.clone());
                name.join(" ")
            })
        })
    }

    /// The entry a phrase means: the one with the most words, all of them in the
    /// phrase.
    fn item(&self, phrase: &str) -> Option<&str> {
        let words = item_words(phrase);
        let other = OTHER_NAMES
            .iter()
            .find(|(name, _)| item_words(name).is_subset(&words))
            .and_then(|(_, name)| self.items.iter().find(|(_, known)| known == name));
        if let Some((_, name)) = other {
            return Some(name);
        }
        let mut best: Option<&(BTreeSet<String>, String)> = None;
        for item in &self.items {
            let longer = best.is_none_or(|(known, _)| item.0.len() > known.len());
            if longer && !item.0.is_empty() && item.0.is_subset(&words) {
                best = Some(item);
            }
        }
        best.map(|(_, name)| name.as_str())
    }
}

/// Splits the count off a phrase; an article counts as one. `None` for an empty
/// phrase.
fn counted(phrase: &str) -> Option<(u16, &str)> {
    let phrase = phrase.trim();
    let (first, rest) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let count = match first.to_lowercase().as_str() {
        "" => return None,
        "a" | "an" | "any" | "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "ten" => Some(10),
        "twenty" => Some(20),
        digits => digits.replace(',', "").parse().ok(),
    };
    Some(match count {
        // Fifty feet of rope are one rope.
        Some(_) if rest.starts_with("feet ") => (1, phrase),
        Some(count) if !rest.is_empty() => (count, rest),
        _ => (1, phrase),
    })
}

/// The name of an item without an entry.
fn own_name(phrase: &str, count: u16) -> String {
    let mut name = phrase.trim();
    for article in ["a ", "an ", "A ", "An "] {
        name = name.strip_prefix(article).unwrap_or(name);
    }
    let name = match name.split_once(' ') {
        Some((first, rest)) if count > 1 => format!("{} {rest}", singular(first)),
        None if count > 1 => singular(name).to_owned(),
        _ => name.to_owned(),
    };
    let mut characters = name.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// The text without what is in parentheses.
pub(super) fn without_remarks(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('(') {
        kept.push_str(before.trim_end());
        rest = after.split_once(')').map_or("", |(_, after)| after);
    }
    kept.push_str(rest);
    kept
}

#[cfg(test)]
pub(super) mod tests {
    use localtt_core::types::{Ext, InlineItem, Namespace, RefId};
    use localtt_engine::content::{ContentKind, ItemFacts, Provenance};

    use super::*;

    /// Entries for these items; the second name is that of the group.
    pub(in crate::reference::import) fn entries(items: &[(&str, &str)]) -> Vec<ContentEntry> {
        let entry = |(position, (name, group)): (usize, &(&str, &str))| ContentEntry {
            id: RefId::parse(&format!("test:item/i{position}")).expect("a literal id"),
            kind: ContentKind::Item,
            name: (*name).to_owned(),
            description: String::new(),
            data: ContentData::Item(InlineItem {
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
            item: ItemFacts {
                group: (*group).to_owned(),
                contents: Vec::new(),
            },
            provenance: Provenance {
                namespace: Namespace::parse("test").expect("a literal namespace"),
                source: String::new(),
                source_revision: String::new(),
                license: String::new(),
                attribution: String::new(),
                url: None,
            },
            needs_review: false,
            review_notes: Vec::new(),
            ext: Ext::default(),
        };
        items.iter().enumerate().map(entry).collect()
    }

    fn names() -> Names {
        Names::new(&entries(&[
            ("Arrow (bow)", ""),
            ("Ball Bearings (bag of 1000)", ""),
            ("Case, Map or Scroll", ""),
            ("Clothes, Costume", ""),
            ("Clothes, Fine", ""),
            ("Crossbow Bolt", ""),
            ("Crossbow, light", "simple ranged weapon"),
            ("Greataxe", "martial melee weapon"),
            ("Handaxe", "simple melee weapon"),
            ("Ink (1 ounce bottle)", ""),
            ("Ink Pen", ""),
            ("Lamp Oil (flask)", ""),
            ("Leather", "light armor"),
            ("Lute", "musical instrument"),
            ("Quiver", ""),
            ("Rations (1 day)", ""),
            ("Rope, Hempen (50 feet)", ""),
            ("Shield", "shield"),
            ("Smith's Tools", "artisan's tools"),
            ("Torch", ""),
        ]))
    }

    fn read(text: &str) -> Vec<String> {
        let supplies = names().list(text);
        supplies
            .into_iter()
            .map(|supply| {
                let any = if supply.any { "any " } else { "" };
                format!("{} {any}{}", supply.count, supply.name)
            })
            .collect()
    }

    #[test]
    fn a_list_becomes_items_with_counts() {
        assert_eq!(
            read(
                "a bag of 1,000 ball bearings, 10 feet of string, 2 flasks of oil, 5 days rations, \
                 10 torches, 2 blocks of incense, vestments, and a small knife"
            ),
            [
                "1 Ball Bearings (bag of 1000)",
                "1 10 feet of string",
                "2 Lamp Oil (flask)",
                "5 Rations (1 day)",
                "10 Torch",
                "2 Block of incense",
                "1 Vestments",
                "1 Small knife",
            ]
        );
        assert_eq!(
            read(
                "2 cases for maps and scrolls, a set of fine clothes, 2 costumes, a bottle of \
                  ink, an ink pen, and 50 feet of hempen rope"
            ),
            [
                "2 Case, Map or Scroll",
                "1 Clothes, Fine",
                "2 Clothes, Costume",
                "1 Ink (1 ounce bottle)",
                "1 Ink Pen",
                "1 Rope, Hempen (50 feet)",
            ]
        );
    }

    #[test]
    fn and_joins_two_items() {
        assert_eq!(
            read("a light crossbow and 20 bolts"),
            ["1 Crossbow, light", "20 Crossbow Bolt"]
        );
        assert_eq!(
            read("A greataxe and quiver of 20 arrows"),
            ["1 Greataxe", "1 Quiver", "20 Arrow (bow)"]
        );
        assert_eq!(
            read("Leather armor and a shield (if proficient)"),
            ["1 Leather", "1 Shield"]
        );
        assert_eq!(read("two handaxes"), ["2 Handaxe"]);
    }

    #[test]
    fn a_group_leaves_the_choice_to_the_player() {
        assert_eq!(
            read("any martial melee weapon"),
            ["1 any martial melee weapon"]
        );
        assert_eq!(read("two martial weapons"), ["2 any martial weapon"]);
        assert_eq!(
            read("any other musical instrument"),
            ["1 any musical instrument"]
        );
        assert_eq!(
            names().group("one type of artisan's tools"),
            None,
            "only the words of the group"
        );
        assert_eq!(
            names().group("artisan's tools").as_deref(),
            Some("artisan's tools")
        );
    }

    #[test]
    fn nothing_gives_nothing() {
        assert_eq!(read(""), Vec::<String>::new());
        assert_eq!(names().group(""), None);
        assert_eq!(without_remarks("a (b) c (d"), "a c");
    }
}
