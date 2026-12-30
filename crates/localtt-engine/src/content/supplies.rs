//! Items as starting equipment and packs name them.

use std::collections::BTreeSet;

use localtt_core::types::{
    InlineItem,
    ItemKind,
    ItemProperties,
    RefId,
    WeaponProperties,
    WeaponTag,
};
use serde::{Deserialize, Serialize};

/// Words that say nothing about which item is meant.
const FILLERS: [&str; 8] = ["a", "an", "and", "for", "of", "or", "the", "with"];

/// The [`ItemFacts::group`] of a magic item.
pub const MAGIC_ITEM: &str = "magic item";

/// What a source knows about an item beyond what a sheet keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFacts {
    /// The kind of item that rules ask for, such as `martial melee weapon` or
    /// `musical instrument`; empty when they never do.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// What comes out when it is unpacked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contents: Vec<Supply>,
}

impl ItemFacts {
    /// Whether there is nothing to know.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.group.is_empty() && self.contents.is_empty()
    }
}

/// So many of one item, or of any item of a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Supply {
    /// The name of the item, or of the group.
    pub name: String,
    /// How many.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub count: u16,
    /// Whether `name` is a group and the player picks the item.
    #[serde(default, skip_serializing_if = "is_false")]
    pub any: bool,
}

const fn one() -> u16 {
    1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to skip_serializing_if"
)]
const fn is_one(count: &u16) -> bool {
    *count == 1
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to skip_serializing_if"
)]
const fn is_false(any: &bool) -> bool {
    !*any
}

/// An item as lists of items show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemSummary {
    /// The reference id.
    pub id: RefId,
    /// Display name.
    pub name: String,
    /// The kind of item.
    pub kind: ItemKind,
    /// What it does as a weapon, armor or a shield.
    pub properties: Option<ItemProperties>,
    /// Its group and contents.
    pub facts: ItemFacts,
}

impl ItemSummary {
    /// An item. The group of an ordinary weapon follows from its table when the
    /// source does not name one; a magic weapon is not what "any weapon" means.
    #[must_use]
    #[inline]
    pub fn new(id: RefId, item: InlineItem, mut facts: ItemFacts) -> Self {
        let ordinary = item.modifiers.is_empty() && !item.requires_attunement;
        if facts.group.is_empty()
            && ordinary
            && let Some(ItemProperties::Weapon(weapon)) = &item.properties
        {
            facts.group = weapon_group(weapon);
        }
        Self {
            id,
            name: item.name,
            kind: item.kind,
            properties: item.properties,
            facts,
        }
    }

    /// Whether the item is one of a group: a `martial weapon` is any item whose
    /// group has both words.
    #[must_use]
    #[inline]
    pub fn is_any(&self, group: &str) -> bool {
        let asked = item_words(group);
        !asked.is_empty() && asked.is_subset(&item_words(&self.facts.group))
    }
}

/// The group of a weapon without one of its own; empty without a category and
/// for a +1 weapon.
fn weapon_group(weapon: &WeaponProperties) -> String {
    let has = |tag| weapon.tags.contains(&tag);
    let ranged =
        has(WeaponTag::Ammunition) || (weapon.range_ft.is_some() && !has(WeaponTag::Thrown));
    let category = weapon.category.filter(|_| weapon.bonus == 0);
    category.map_or_else(String::new, |category| {
        let category = format!("{category:?}").to_lowercase();
        let reach = if ranged { "ranged" } else { "melee" };
        format!("{category} {reach} weapon")
    })
}

/// The item that `name` means: the one called that, or else the first with the
/// same words, so that `hempen ropes` finds `Rope, Hempen (50 feet)`.
#[must_use]
#[inline]
pub fn item_named<'a>(items: &'a [ItemSummary], name: &str) -> Option<&'a ItemSummary> {
    let name = name.trim();
    let words = item_words(name);
    items
        .iter()
        .find(|item| item.name.eq_ignore_ascii_case(name))
        .or_else(|| {
            items
                .iter()
                .find(|item| !words.is_empty() && item_words(&item.name) == words)
        })
}

/// The words that tell which item a text means, in the singular and without
/// what is in parentheses.
#[must_use]
#[inline]
pub fn item_words(text: &str) -> BTreeSet<String> {
    let text = text.split('(').next().unwrap_or_default().to_lowercase();
    text.replace('\u{2019}', "'")
        .replace("'s", "")
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty() && !FILLERS.contains(word))
        .map(|word| singular(word).to_owned())
        .collect()
}

/// One word without the ending of the plural. It only has to come out the same
/// for the word and its plural, not to be a word.
#[must_use]
#[inline]
pub fn singular(word: &str) -> &str {
    if word.ends_with("ches") || word.ends_with("shes") {
        &word[..word.len() - 2]
    } else if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        &word[..word.len() - 1]
    } else {
        word
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ext, WeaponCategory};

    use super::*;

    fn weapon(tags: Vec<WeaponTag>, range_ft: Option<(i32, i32)>) -> WeaponProperties {
        WeaponProperties {
            category: Some(WeaponCategory::Martial),
            damage: None,
            damage_type: None,
            range_ft,
            versatile_damage: None,
            tags,
            bonus: 0,
        }
    }

    fn item(name: &str, group: &str, weapon: Option<WeaponProperties>) -> ItemSummary {
        ItemSummary::new(
            RefId::parse("pack.home:item/thing").expect("a literal id"),
            InlineItem {
                name: name.to_owned(),
                description: String::new(),
                kind: ItemKind::Gear,
                requires_attunement: false,
                weight_oz: None,
                value: None,
                properties: weapon.map(ItemProperties::Weapon),
                modifiers: Vec::new(),
                resource: None,
                ext: Ext::default(),
            },
            ItemFacts {
                group: group.to_owned(),
                contents: Vec::new(),
            },
        )
    }

    #[test]
    fn a_group_has_every_item_with_its_words() {
        let axe = item("Greataxe", "", Some(weapon(vec![WeaponTag::Heavy], None)));
        let musket = item(
            "Musket",
            "",
            Some(weapon(vec![WeaponTag::Ammunition], Some((40, 120)))),
        );
        let net = item(
            "Net",
            "martial ranged weapon",
            Some(weapon(vec![WeaponTag::Thrown], Some((5, 15)))),
        );

        assert_eq!(axe.facts.group, "martial melee weapon");
        assert_eq!(musket.facts.group, "martial ranged weapon");
        for weapon in [&axe, &musket, &net] {
            assert!(weapon.is_any("martial weapons"));
            assert!(!weapon.is_any("simple weapon"));
            assert!(!weapon.is_any(""));
        }
        assert!(axe.is_any("martial melee weapon"));
        assert!(!net.is_any("martial melee weapon"));
        assert!(item("Lute", "musical instrument", None).is_any("musical instrument"));
        assert!(!item("Rope", "", None).is_any("musical instrument"));
    }

    #[test]
    fn a_thrown_weapon_is_a_melee_one_unless_the_source_says_otherwise() {
        let mut axe = weapon(vec![WeaponTag::Thrown], Some((20, 60)));
        assert_eq!(weapon_group(&axe), "martial melee weapon");

        axe.bonus = 1;
        assert_eq!(weapon_group(&axe), "", "a +1 weapon is not any weapon");

        axe.bonus = 0;
        axe.category = None;
        assert_eq!(weapon_group(&axe), "");
    }

    #[test]
    fn items_are_found_by_name_or_by_the_same_words() {
        let items = [
            item("Rope, Silk (50 feet)", "", None),
            item("Torch", "", None),
            item("Smith's Tools", "", None),
        ];
        let named = |name| item_named(&items, name).map(|item| item.name.as_str());

        assert_eq!(named(" torch "), Some("Torch"));
        assert_eq!(named("torches"), Some("Torch"));
        assert_eq!(named("silk rope"), Some("Rope, Silk (50 feet)"));
        assert_eq!(named("smith\u{2019}s tools"), Some("Smith's Tools"));
        assert_eq!(named("rope"), None);
        assert_eq!(named(""), None);
    }

    #[test]
    fn supplies_are_short_when_there_is_one_of_an_item() {
        let one = Supply {
            name: "Torch".to_owned(),
            count: 1,
            any: false,
        };
        let raw = serde_json::to_string(&one).expect("supplies serialize");

        assert_eq!(raw, r#"{"name":"Torch"}"#);
        assert_eq!(
            serde_json::from_str::<Supply>(&raw).expect("they read back"),
            one
        );
        assert_eq!(
            serde_json::to_string(&Supply {
                count: 2,
                any: true,
                ..one
            })
            .expect("supplies serialize"),
            r#"{"name":"Torch","count":2,"any":true}"#
        );
        assert!(ItemFacts::default().is_empty());
    }
}
