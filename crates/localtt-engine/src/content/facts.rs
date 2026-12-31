//! What a list of entries can be filtered and sorted by.
//!
//! Some of it stands only in the text or in the record of the source. It is read
//! when a list is made and not stored, so that a book works however long ago it
//! was built.

use std::collections::BTreeMap;

use localtt_core::types::{
    Ability,
    AreaShape,
    ChallengeRating,
    DamageType,
    InlineItem,
    ItemKind,
    Json,
    Rarity,
    RefId,
    Size,
    SpellArea,
};

use super::{
    ContentData,
    ContentEntry,
    ContentFault,
    ContentKind,
    ItemSummary,
    MonsterData,
    ReferenceSource,
    SearchQuery,
    SpellData,
    SpellRollKind,
};

/// The types of creature, as their books call them.
const CREATURE_TYPES: [&str; 14] = [
    "aberration",
    "beast",
    "celestial",
    "construct",
    "dragon",
    "elemental",
    "fey",
    "fiend",
    "giant",
    "humanoid",
    "monstrosity",
    "ooze",
    "plant",
    "undead",
];

const SIZES: [(&str, Size); 6] = [
    ("tiny", Size::Tiny),
    ("small", Size::Small),
    ("medium", Size::Medium),
    ("large", Size::Large),
    ("huge", Size::Huge),
    ("gargantuan", Size::Gargantuan),
];

/// An entry as lists show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    /// The reference id.
    pub id: RefId,
    /// The content kind.
    pub kind: ContentKind,
    /// Display name.
    pub name: String,
    /// What it can be filtered and sorted by.
    pub facts: EntryFacts,
}

impl From<&ContentEntry> for CatalogEntry {
    #[inline]
    fn from(entry: &ContentEntry) -> Self {
        Self {
            id: entry.id.clone(),
            kind: entry.kind,
            name: entry.name.clone(),
            facts: EntryFacts::from(entry),
        }
    }
}

/// What an entry can be filtered and sorted by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EntryFacts {
    /// A spell.
    Spell(SpellTraits),
    /// An item.
    Item(ItemTraits),
    /// A creature.
    Monster(MonsterTraits),
    /// A subclass.
    Subclass {
        /// The name of the class it belongs to.
        class: String,
    },
    /// A race that is a kind of another one.
    Subrace {
        /// The name of the other one.
        of: String,
    },
    /// Nothing but a name and a text.
    #[default]
    Plain,
}

/// What a spell can be filtered and sorted by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpellTraits {
    /// Spell level; 0 for cantrips.
    pub level: u8,
    /// School of magic.
    pub school: String,
    /// The names of the classes that have it on their list.
    pub classes: Vec<String>,
    /// Whether it takes concentration.
    pub concentration: bool,
    /// Whether it can be cast as a ritual.
    pub ritual: bool,
    /// How long casting takes, without the condition of a reaction.
    pub casting_time: Option<String>,
    /// Whether it deals damage.
    pub damage: bool,
    /// The types of the damage; empty when the text names none.
    pub damage_types: Vec<DamageType>,
    /// Whether it gives hit points back.
    pub healing: bool,
    /// The saves against it.
    pub saves: Vec<Ability>,
    /// Whether it covers an area. Some books leave out the shape and the size.
    pub in_area: bool,
    /// The area, when the text says how large it is.
    pub area: Option<SpellArea>,
}

/// What an item can be filtered and sorted by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTraits {
    /// The kind of item.
    pub kind: ItemKind,
    /// What rules call it, such as `martial melee weapon`; can be empty.
    pub group: String,
    /// How rare a magic item is. Several for one that comes in more than one.
    pub rarity: Vec<Rarity>,
    /// Whether it needs attunement.
    pub attunement: bool,
}

/// What a creature can be filtered and sorted by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterTraits {
    /// Challenge rating.
    pub challenge_rating: ChallengeRating,
    /// Its type, such as `humanoid`, when the source says it.
    pub creature_type: Option<String>,
    /// Its size, when the source says it.
    pub size: Option<Size>,
}

impl From<&ContentEntry> for EntryFacts {
    #[inline]
    fn from(entry: &ContentEntry) -> Self {
        match &entry.data {
            ContentData::Spell(data) => Self::Spell(spell_traits(data, &entry.description)),
            ContentData::Item(item) => Self::Item(item_traits(entry, item)),
            ContentData::Monster(data) => Self::Monster(monster_traits(entry, data)),
            ContentData::Subclass(data) => Self::Subclass {
                class: data.class.clone(),
            },
            ContentData::Race(data) => data
                .of
                .clone()
                .map_or(Self::Plain, |of| Self::Subrace { of }),
            ContentData::Class(_)
            | ContentData::Background(_)
            | ContentData::Feature(_)
            | ContentData::Text => Self::Plain,
        }
    }
}

/// One request for a list of entries.
#[derive(Clone, Copy, Debug)]
pub struct BrowseQuery<'a> {
    /// What to find in names and texts; empty for every entry.
    pub text: &'a str,
    /// Kinds to include; empty means all.
    pub kinds: &'a [ContentKind],
    /// Whether to include what is hidden from players.
    pub dm_only: bool,
}

/// The entries a query asks for: the best match first, or by name without a text.
///
/// # Errors
///
/// [`ContentFault`] when the source itself fails.
#[inline]
pub fn browse(
    reference: &dyn ReferenceSource,
    query: &BrowseQuery<'_>,
) -> Result<Vec<CatalogEntry>, ContentFault> {
    let mut found = reference.catalog()?;
    found.retain(|entry| {
        (query.kinds.is_empty() || query.kinds.contains(&entry.kind))
            && (query.dm_only || !reference.is_dm_only(&entry.id))
    });
    if query.text.trim().is_empty() {
        return Ok(found);
    }
    let hits = reference.search(&SearchQuery {
        text: query.text,
        kinds: query.kinds,
        limit: usize::MAX,
    })?;
    let ranks: BTreeMap<_, _> = hits
        .into_iter()
        .enumerate()
        .map(|(rank, hit)| (hit.id, rank))
        .collect();
    found.retain(|entry| ranks.contains_key(&entry.id));
    found.sort_by_key(|entry| ranks.get(&entry.id).copied());
    Ok(found)
}

fn spell_traits(data: &SpellData, text: &str) -> SpellTraits {
    let rolls = data.effect.iter().flat_map(|effect| &effect.rolls);
    let area = data.range.as_deref().and_then(area).or_else(|| area(text));
    let mut traits = SpellTraits {
        level: data.level,
        school: data.school.clone(),
        classes: data.classes.clone(),
        concentration: data.concentration,
        ritual: data.ritual,
        casting_time: data.casting_time.as_deref().map(|time| {
            // "1 reaction, which you take when..."
            let time = time.split(',').next().unwrap_or_default();
            time.trim().to_lowercase()
        }),
        saves: data
            .effect
            .as_ref()
            .map(|effect| effect.saves.clone())
            .unwrap_or_default(),
        in_area: area.is_some() || names_area(text),
        area,
        ..SpellTraits::default()
    };
    for roll in rolls {
        match roll.kind {
            SpellRollKind::Damage => {
                traits.damage = true;
                for kind in &roll.types {
                    if !traits.damage_types.contains(kind) {
                        traits.damage_types.push(*kind);
                    }
                }
            }
            SpellRollKind::Healing => traits.healing = true,
            SpellRollKind::TempHp | SpellRollKind::Affected => {}
        }
    }
    traits
}

fn item_traits(entry: &ContentEntry, item: &InlineItem) -> ItemTraits {
    let rarity = match recorded(entry, "rarity") {
        Some(rarity) => rarities(rarity),
        None => headline(&entry.description).map_or_else(Vec::new, rarities),
    };
    ItemTraits {
        kind: item.kind,
        group: ItemSummary::new(entry.id.clone(), item.clone(), entry.item.clone())
            .facts
            .group,
        rarity,
        attunement: item.requires_attunement,
    }
}

fn monster_traits(entry: &ContentEntry, data: &MonsterData) -> MonsterTraits {
    let headline = headline(&entry.description).unwrap_or_default();
    // "Medium humanoid (elf), neutral evil": the tags and the alignment are no type.
    let headline = headline.split(['(', ',']).next().unwrap_or_default();
    MonsterTraits {
        challenge_rating: data.challenge_rating,
        creature_type: creature_type(recorded(entry, "type").unwrap_or(headline)),
        size: size(recorded(entry, "size").unwrap_or(headline)),
    }
}

/// What the record of the source says under `key`.
fn recorded<'a>(entry: &'a ContentEntry, key: &str) -> Option<&'a str> {
    entry
        .ext
        .values()
        .find_map(|record| record.get(key).and_then(Json::as_str))
        .filter(|value| !value.trim().is_empty())
}

/// The line in italics that books print below a name, such as
/// `*Weapon (longsword), rare*`.
fn headline(text: &str) -> Option<&str> {
    let line = text.lines().next()?.trim();
    let line = line.strip_prefix('*')?.strip_suffix('*')?;
    (!line.contains('*')).then_some(line)
}

/// The words of a text in lower case, without the marks around them. The end of
/// a sentence is an empty word, so that nothing reads across it.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        let parts = word.split(['-', '\u{2011}', '\u{2013}']);
        let parts = parts.map(|part| part.trim_matches(|c: char| !c.is_alphanumeric()));
        words.extend(parts.filter(|part| !part.is_empty()).map(str::to_lowercase));
        if word.ends_with(['.', ';', ':']) {
            words.push(String::new());
        }
    }
    words
}

/// Every rarity that a text names, each once.
fn rarities(text: &str) -> Vec<Rarity> {
    let words = words(text);
    let mut found = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let very = index > 0 && words[index - 1] == "very";
        let rarity = match word.as_str() {
            "common" => Rarity::Common,
            "uncommon" => Rarity::Uncommon,
            "rare" if very => Rarity::VeryRare,
            "rare" => Rarity::Rare,
            "legendary" => Rarity::Legendary,
            "artifact" => Rarity::Artifact,
            _ => continue,
        };
        if !found.contains(&rarity) {
            found.push(rarity);
        }
    }
    found
}

/// The type of a creature: a swarm is of the type of what swarms.
fn creature_type(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    CREATURE_TYPES
        .iter()
        .find(|known| {
            text.split(|c: char| !c.is_alphabetic())
                .any(|word| word == **known || word.strip_suffix('s') == Some(known))
        })
        .map(|known| (*known).to_owned())
}

/// The first size a text names; a swarm has its own before that of its parts.
fn size(text: &str) -> Option<Size> {
    words(text).iter().find_map(|word| {
        let (_, size) = SIZES.iter().find(|(name, _)| name == word)?;
        Some(*size)
    })
}

/// The area that the text of a spell covers, as far as it is worded like a book.
fn area(text: &str) -> Option<SpellArea> {
    let words = words(text);
    (0..words.len()).find_map(|index| area_at(&words, index))
}

/// Whether a text speaks of what is in the area of the spell.
fn names_area(text: &str) -> bool {
    words(text).windows(3).any(|part| {
        let into = ["in", "within", "into", "enters", "fill", "filling"];
        into.contains(&part[0].as_str())
            && matches!(part[1].as_str(), "the" | "its")
            && part[2] == "area"
    })
}

/// The area whose size is the word at `index`.
fn area_at(words: &[String], index: usize) -> Option<SpellArea> {
    let feet: u16 = words[index].parse().ok()?;
    if !matches!(words.get(index + 1)?.as_str(), "foot" | "feet" | "ft") {
        return None;
    }
    let sentence_start = words[..index]
        .iter()
        .rposition(String::is_empty)
        .map_or(0, |end| end + 1);
    let before = &words[sentence_start.max(index.saturating_sub(12))..index];
    let after = &words[index + 2..];
    let after = &after[..after
        .iter()
        .position(String::is_empty)
        .unwrap_or(after.len())];
    let after = &after[..after.len().min(8)];
    let says = |words: &[String], word: &str| words.iter().any(|known| known == word);
    let next = |place: usize| after.get(place).map_or("", String::as_str);

    let shape = match next(0) {
        "cone" => AreaShape::Cone,
        // What has to fit into a cube is an object.
        "cube" | "cubes" if next(1) != "portion" && !says(before, "fit") => AreaShape::Cube,
        "square" if next(1) != "panels" => AreaShape::Square,
        "on" if matches!(next(1), "a" | "each" | "one") && says(before, "cube") => AreaShape::Cube,
        "long" if says(before, "line") || says(after, "line") => AreaShape::Line,
        "radius" if says(before, "cylinder") || says(after, "cylinder") => AreaShape::Cylinder,
        "radius" if says(before, "sphere") || says(after, "sphere") => AreaShape::Sphere,
        // A light is no area that does something.
        "radius" if !says(before, "light") && !says(after, "light") => AreaShape::Circle,
        _ if everybody_within(before) => AreaShape::Circle,
        _ => return None,
    };
    Some(SpellArea { shape, feet })
}

/// Whether the words before a distance make it one around somebody, such as
/// "each creature within" or "around you to a distance of".
fn everybody_within(before: &[String]) -> bool {
    let says = |word: &str| before.iter().any(|known| known == word);
    match before {
        [.., within] if within == "within" => {
            (says("each") || says("all")) && (says("creature") || says("creatures"))
        }
        [.., distance, of] => distance == "distance" && of == "of" && says("around"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ext, Namespace};

    use super::*;
    use crate::content::{ContentSummary, ItemFacts, Provenance, RaceData, SubclassData};

    fn entry(id: &str, kind: ContentKind, data: ContentData, text: &str) -> ContentEntry {
        ContentEntry {
            id: RefId::parse(id).expect("a literal reference"),
            kind,
            name: id.rsplit('/').next().unwrap_or_default().to_owned(),
            description: text.to_owned(),
            data,
            item: ItemFacts::default(),
            provenance: Provenance {
                namespace: Namespace::parse("srd2014").expect("a literal namespace"),
                source: "SRD".to_owned(),
                source_revision: "1".to_owned(),
                license: "CC-BY-4.0".to_owned(),
                attribution: String::new(),
                url: None,
            },
            needs_review: false,
            review_notes: Vec::new(),
            ext: Ext::new(),
        }
    }

    fn with_record(mut entry: ContentEntry, record: Json) -> ContentEntry {
        let format = Namespace::parse("src.open5e").expect("a literal namespace");
        entry.ext.insert(format, record);
        entry
    }

    #[test]
    fn an_area_has_a_shape_and_a_size() {
        for (text, shape, feet) in [
            (
                "Each creature in a 20-foot-radius sphere centered on it burns.",
                AreaShape::Sphere,
                20,
            ),
            (
                "A sphere of negative energy ripples out in a 60-foot radius.",
                AreaShape::Sphere,
                60,
            ),
            ("Each creature in a 15-foot cone.", AreaShape::Cone, 15),
            ("Self (15-foot cone)", AreaShape::Cone, 15),
            ("A 40-foot cube within range.", AreaShape::Cube, 40),
            ("A cube up to 100 feet on a side.", AreaShape::Cube, 100),
            (
                "Forming a line 100 feet long and 5 feet wide.",
                AreaShape::Line,
                100,
            ),
            ("A 5-foot-wide, 60-foot-long line.", AreaShape::Line, 60),
            (
                "A cylinder that is 10 feet tall with a 60-foot radius.",
                AreaShape::Cylinder,
                60,
            ),
            (
                "A 10-foot-radius, 40-foot-high cylinder.",
                AreaShape::Cylinder,
                10,
            ),
            ("Tentacles fill a 20-foot square.", AreaShape::Square, 20),
            (
                "All other creatures within 5 feet of you must save.",
                AreaShape::Circle,
                5,
            ),
            (
                "They flit around you to a distance of 15 feet.",
                AreaShape::Circle,
                15,
            ),
        ] {
            assert_eq!(area(text), Some(SpellArea { shape, feet }), "{text}");
        }
    }

    #[test]
    fn a_distance_a_light_and_an_object_are_no_area() {
        for text in [
            "A creature within 60 feet of you.",
            "It sheds bright light in a 20-foot radius and dim light beyond.",
            "The object must fit in a 10-foot cube.",
            "It destroys a 10-foot-cube portion of it.",
            "It is made of ten 10-foot-square panels.",
            "Choose one creature. Within 30 feet, nothing happens.",
        ] {
            assert_eq!(area(text), None, "{text}");
        }
        assert!(names_area("Each creature in the area takes 6d6 damage."));
        assert!(!names_area("You know the area well."));
    }

    #[test]
    fn a_spell_says_what_it_does() {
        let effect = serde_json::json!({ "saves": ["dex"], "rolls": [
            { "kind": "damage", "types": ["fire"], "dice": { "type": "const", "value": 1 } },
            { "kind": "damage", "types": ["fire", "cold"], "dice": { "type": "const", "value": 1 } },
            { "kind": "healing", "dice": { "type": "const", "value": 1 } },
        ] });
        let data = SpellData {
            level: 3,
            casting_time: Some("1 Reaction, which you take when you fall".to_owned()),
            effect: Some(serde_json::from_value(effect).expect("an effect")),
            ..SpellData::default()
        };
        let text = "Each creature in the area burns.";
        let spell = entry(
            "srd2014:spell/burn",
            ContentKind::Spell,
            ContentData::Spell(data),
            text,
        );

        let EntryFacts::Spell(traits) = EntryFacts::from(&spell) else {
            panic!("a spell has the facts of one");
        };

        assert_eq!(traits.level, 3);
        assert_eq!(traits.casting_time.as_deref(), Some("1 reaction"));
        assert!(traits.damage && traits.healing);
        assert_eq!(traits.damage_types, [DamageType::Fire, DamageType::Cold]);
        assert_eq!(traits.saves, [Ability::Dexterity]);
        assert_eq!((traits.in_area, traits.area), (true, None));
    }

    fn cloak(text: &str) -> ContentEntry {
        let item = serde_json::json!({
            "name": "Cloak", "description": text, "kind": "wondrous",
            "requires_attunement": true, "modifiers": [], "ext": {},
        });
        let item = serde_json::from_value(item).expect("an item");
        let data = ContentData::Item(item);
        entry("srd2014:item/cloak", ContentKind::Item, data, text)
    }

    #[test]
    fn a_rarity_comes_from_the_record_or_the_first_line() {
        let rarity = |entry: &ContentEntry| match EntryFacts::from(entry) {
            EntryFacts::Item(traits) => traits.rarity,
            other => panic!("expected an item, got {other:?}"),
        };
        let printed = "*Wondrous item, very rare (requires attunement)*\n\nA common cloak.";

        assert_eq!(rarity(&cloak(printed)), [Rarity::VeryRare]);
        assert_eq!(rarity(&cloak("A rare cloak.")), []);
        let recorded = |raw: &str| {
            let record = serde_json::json!({ "rarity": raw });
            rarity(&with_record(cloak(printed), record))
        };
        assert_eq!(recorded("very-rare"), [Rarity::VeryRare]);
        assert_eq!(
            recorded("uncommon (+1), rare (+2), or very rare (+3)"),
            [Rarity::Uncommon, Rarity::Rare, Rarity::VeryRare]
        );
        assert_eq!(recorded("Legendary"), [Rarity::Legendary]);
        assert_eq!(
            recorded("artifact, common"),
            [Rarity::Artifact, Rarity::Common]
        );
    }

    #[test]
    fn a_creature_has_the_type_of_its_record_or_its_first_line() {
        let data = serde_json::json!({
            "abilities": { "str": 1, "dex": 1, "con": 1, "int": 1, "wis": 1, "cha": 1 },
            "challenge_rating": "1/4", "armor_class": 10, "hit_points": 5,
        });
        let data: MonsterData = serde_json::from_value(data).expect("a creature");
        let creature = |text| {
            let data = ContentData::Monster(data.clone());
            entry("srd2014:monster/rats", ContentKind::Monster, data, text)
        };
        let of = |entry: &ContentEntry| match EntryFacts::from(entry) {
            EntryFacts::Monster(traits) => (traits.creature_type, traits.size),
            other => panic!("expected a creature, got {other:?}"),
        };

        let recorded = serde_json::json!({ "type": "swarm of Tiny beasts", "size": "Medium" });
        assert_eq!(
            of(&with_record(creature("Bites."), recorded)),
            (Some("beast".to_owned()), Some(Size::Medium))
        );
        assert_eq!(
            of(&creature(
                "*Large humanoid (dragon), any alignment*\n\nText"
            )),
            (Some("humanoid".to_owned()), Some(Size::Large))
        );
        assert_eq!(of(&creature("**Bite.** A fey bite.")), (None, None));
    }

    #[test]
    fn subclasses_and_subraces_say_what_they_belong_to() {
        let data = serde_json::json!({ "class": "Fighter" });
        let data: SubclassData = serde_json::from_value(data).expect("a subclass");
        let data = ContentData::Subclass(data);
        let champion = entry("srd2014:subclass/champion", ContentKind::Subclass, data, "");
        let race = |of: Option<&str>| {
            let data = ContentData::Race(RaceData {
                of: of.map(str::to_owned),
                ..RaceData::default()
            });
            entry("srd2014:race/hill-dwarf", ContentKind::Race, data, "")
        };

        assert_eq!(
            CatalogEntry::from(&champion).facts,
            EntryFacts::Subclass {
                class: "Fighter".to_owned()
            }
        );
        let dwarf = EntryFacts::Subrace {
            of: "Dwarf".to_owned(),
        };
        assert_eq!(EntryFacts::from(&race(Some("Dwarf"))), dwarf);
        assert_eq!(EntryFacts::from(&race(None)), EntryFacts::Plain);
    }

    /// Three rules, of which the last is for the DM; a search finds the last two.
    struct Shelf;

    impl Shelf {
        fn rules() -> [ContentEntry; 3] {
            ["ale", "bread", "cheese"].map(|name| {
                let id = format!("srd2014:rule/{name}");
                entry(&id, ContentKind::Rule, ContentData::Text, "")
            })
        }
    }

    impl ReferenceSource for Shelf {
        fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
            Ok(Self::rules().into_iter().find(|rule| rule.id == *id))
        }

        fn search(&self, _: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
            let found = Self::rules().into_iter().rev().take(2);
            Ok(found
                .map(|rule| ContentSummary {
                    id: rule.id,
                    kind: rule.kind,
                    name: rule.name,
                })
                .collect())
        }

        fn autocomplete(
            &self,
            query: &SearchQuery<'_>,
        ) -> Result<Vec<ContentSummary>, ContentFault> {
            self.search(query)
        }

        fn catalog(&self) -> Result<Vec<CatalogEntry>, ContentFault> {
            Ok(Self::rules().iter().map(CatalogEntry::from).collect())
        }

        fn is_dm_only(&self, id: &RefId) -> bool {
            id.as_str().ends_with("cheese")
        }

        fn sources(&self) -> Vec<Provenance> {
            Vec::new()
        }
    }

    #[test]
    fn browsing_limits_the_catalogue_and_keeps_the_order_of_a_search() {
        let names = |text, kinds, dm_only| {
            let query = BrowseQuery {
                text,
                kinds,
                dm_only,
            };
            let found = browse(&Shelf, &query).expect("the catalogue");
            let names = found.into_iter().map(|entry| entry.name);
            names.collect::<Vec<_>>()
        };

        assert_eq!(names(" ", &[], true), ["ale", "bread", "cheese"]);
        assert_eq!(names("", &[], false), ["ale", "bread"]);
        assert_eq!(names("", &[ContentKind::Rule], false), ["ale", "bread"]);
        assert!(names("", &[ContentKind::Spell], true).is_empty());
        assert_eq!(names("e", &[], true), ["cheese", "bread"]);
        assert_eq!(names("e", &[], false), ["bread"]);
    }
}
