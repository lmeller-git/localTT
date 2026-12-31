//! The list of the reference: which entries show, in which order, and what is
//! written beside their names.
//!
//! The server sends every entry of a kind once. Filters and sorting work here,
//! so they answer at once.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{AreaShape, DamageType, ItemKind, Rarity, SpellArea};
use localtt_protocol::{
    CatalogEntryDto,
    ContentKindDto,
    EntryFactsDto,
    ItemTraitsDto,
    MonsterTraitsDto,
    SourceInfoDto,
    SpellTraitsDto,
};

use crate::{check::ability_name, creation::capitalized, format};

/// How many entries show before somebody asks for more.
pub const PAGE: usize = 100;

/// Something that entries can be filtered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facet {
    /// The level of a spell.
    Level,
    /// A class: the lists a spell is on, or what a subclass belongs to.
    Class,
    /// Damage, its types, and healing.
    Effect,
    /// The shape of the area.
    Area,
    /// The save against a spell.
    Save,
    /// How long casting takes.
    Casting,
    /// Concentration and rituals.
    Special,
    /// The school of a spell.
    School,
    /// The kind of an item.
    Kind,
    /// How rare an item is.
    Rarity,
    /// What rules call an item, such as a martial weapon.
    Group,
    /// Whether an item needs attunement.
    Attunement,
    /// The challenge rating.
    Rating,
    /// The type of a creature.
    CreatureType,
    /// The size of a creature.
    Size,
    /// The race a subrace belongs to.
    Race,
    /// The book or pack.
    Source,
}

impl Facet {
    /// What entries of `kind` can be filtered by; `None` is every kind.
    #[must_use]
    pub const fn of(kind: Option<ContentKindDto>) -> &'static [Self] {
        match kind {
            Some(ContentKindDto::Spell) => &[
                Self::Level,
                Self::Class,
                Self::Effect,
                Self::Area,
                Self::Save,
                Self::Casting,
                Self::Special,
                Self::School,
                Self::Source,
            ],
            Some(ContentKindDto::Item) => &[
                Self::Kind,
                Self::Rarity,
                Self::Group,
                Self::Attunement,
                Self::Source,
            ],
            Some(ContentKindDto::Monster) => {
                &[Self::Rating, Self::CreatureType, Self::Size, Self::Source]
            }
            Some(ContentKindDto::Subclass) => &[Self::Class, Self::Source],
            Some(ContentKindDto::Race) => &[Self::Race, Self::Source],
            _ => &[Self::Source],
        }
    }

    /// What entries of `kind` can be sorted by, besides their names.
    #[must_use]
    pub const fn sorts(kind: Option<ContentKindDto>) -> &'static [Self] {
        match kind {
            Some(ContentKindDto::Spell) => &[Self::Level, Self::School],
            Some(ContentKindDto::Item) => &[Self::Rarity, Self::Kind],
            Some(ContentKindDto::Monster) => &[Self::Rating, Self::CreatureType, Self::Size],
            Some(ContentKindDto::Subclass) => &[Self::Class],
            Some(ContentKindDto::Race) => &[Self::Race],
            _ => &[Self::Source],
        }
    }

    /// The name of the filter.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Level => "Level",
            Self::Class => "Class",
            Self::Effect => "Effect",
            Self::Area => "Area",
            Self::Save => "Save",
            Self::Casting => "Casting time",
            Self::Special => "Special",
            Self::School => "School",
            Self::Kind | Self::CreatureType => "Type",
            Self::Rarity => "Rarity",
            Self::Group => "Group",
            Self::Attunement => "Attunement",
            Self::Rating => "Challenge",
            Self::Size => "Size",
            Self::Race => "Race",
            Self::Source => "Source",
        }
    }

    /// The word for this filter in ids of the page and in option values.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Level => "level",
            Self::Class => "class",
            Self::Effect => "effect",
            Self::Area => "area",
            Self::Save => "save",
            Self::Casting => "casting",
            Self::Special => "special",
            Self::School => "school",
            Self::Kind => "kind",
            Self::Rarity => "rarity",
            Self::Group => "group",
            Self::Attunement => "attunement",
            Self::Rating => "rating",
            Self::CreatureType => "creature-type",
            Self::Size => "size",
            Self::Race => "race",
            Self::Source => "source",
        }
    }
}

/// One value of a [`Facet`]: its place among the others, and its text.
type Choice = (u32, String);

/// What the list is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// How well an entry fits the text that was searched for.
    Match,
    /// The name.
    Name,
    /// A filter, then the name.
    By(Facet),
}

impl Sort {
    /// What it is called.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Match => "Best match",
            Self::Name => "Name",
            Self::By(facet) => facet.label(),
        }
    }

    /// The word for it in option values.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Name => "name",
            Self::By(facet) => facet.value(),
        }
    }
}

/// One entry of the list, with the name of its book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    entry: CatalogEntryDto,
    source: String,
}

impl Row {
    /// The entry.
    #[must_use]
    pub const fn entry(&self) -> &CatalogEntryDto {
        &self.entry
    }

    /// The book or pack it is from.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Every value the entry has for a filter, the first to sort by.
    fn values(&self, facet: Facet) -> Vec<Choice> {
        if facet == Facet::Source {
            return vec![(0, self.source.clone())];
        }
        match &self.entry.facts {
            EntryFactsDto::Spell(spell) => spell_values(spell, facet),
            EntryFactsDto::Item(item) => item_values(item, facet),
            EntryFactsDto::Monster(monster) => monster_values(monster, facet),
            EntryFactsDto::Subclass { class } if facet == Facet::Class => {
                vec![(0, class.clone())]
            }
            EntryFactsDto::Subrace { of } if facet == Facet::Race => vec![(0, of.clone())],
            EntryFactsDto::Subclass { .. }
            | EntryFactsDto::Subrace { .. }
            | EntryFactsDto::Plain => Vec::new(),
        }
    }

    fn has(&self, facet: Facet, text: &str) -> bool {
        self.values(facet).iter().any(|(_, value)| value == text)
    }
}

/// What somebody looks for in the reference, and what was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lookup {
    kind: Option<ContentKindDto>,
    text: String,
    rows: Vec<Row>,
    loaded: bool,
    picks: BTreeMap<Facet, String>,
    sort: Option<Sort>,
    pages: usize,
}

impl Lookup {
    /// The kind it is limited to.
    #[must_use]
    pub const fn kind(&self) -> Option<ContentKindDto> {
        self.kind
    }

    /// The text that was searched for.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether an answer has arrived.
    #[must_use]
    pub const fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Asks for something else. The filters stay as long as the kind does.
    pub fn ask(&mut self, text: &str, kind: Option<ContentKindDto>) {
        if self.kind == kind && self.text == text.trim() {
            return;
        }
        if self.kind != kind {
            self.picks.clear();
            self.sort = None;
            self.rows.clear();
            self.loaded = false;
        }
        self.kind = kind;
        text.trim().clone_into(&mut self.text);
        self.pages = 0;
    }

    /// Forgets the answer, for when nothing is asked.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.loaded = false;
    }

    /// Takes the answer to a question, unless something else was asked since.
    pub fn answer(
        &mut self,
        (text, kind): (&str, Option<ContentKindDto>),
        entries: Vec<CatalogEntryDto>,
        sources: &[SourceInfoDto],
    ) {
        if text.trim() != self.text || kind != self.kind {
            return;
        }
        let names: BTreeMap<&str, &str> = sources
            .iter()
            .map(|source| (source.namespace.as_str(), source_label(&source.source)))
            .collect();
        self.rows = entries
            .into_iter()
            .map(|entry| {
                let namespace = entry.id.namespace();
                let source = names.get(namespace).copied().unwrap_or(namespace);
                Row {
                    source: source.to_owned(),
                    entry,
                }
            })
            .collect();
        self.loaded = true;
    }

    /// The filters that tell these entries apart, and those in use.
    #[must_use]
    pub fn facets(&self) -> Vec<Facet> {
        let useful = |facet: &Facet| {
            self.picks.contains_key(facet) || {
                let mut values: BTreeSet<Vec<Choice>> = BTreeSet::new();
                self.rows.iter().any(|row| {
                    values.insert(row.values(*facet));
                    values.len() > 1
                })
            }
        };
        let facets = Facet::of(self.kind).iter().copied();
        facets.filter(useful).collect()
    }

    /// What a filter offers and how many entries each choice leaves, given the
    /// other filters.
    #[must_use]
    pub fn options(&self, facet: Facet) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<Choice, usize> = BTreeMap::new();
        for row in self.rows.iter().filter(|row| self.fits(row, Some(facet))) {
            for value in row.values(facet) {
                *counts.entry(value).or_default() += 1;
            }
        }
        let mut options: Vec<_> = counts
            .into_iter()
            .map(|((_, text), count)| (text, count))
            .collect();
        if let Some(pick) = self.picks.get(&facet)
            && options.iter().all(|(text, _)| text != pick)
        {
            options.push((pick.clone(), 0));
        }
        options
    }

    /// What is picked in a filter; empty for anything.
    #[must_use]
    pub fn pick(&self, facet: Facet) -> &str {
        self.picks.get(&facet).map_or("", String::as_str)
    }

    /// Picks a choice of a filter; an empty text takes it away.
    pub fn set_pick(&mut self, facet: Facet, text: &str) {
        if text.is_empty() {
            self.picks.remove(&facet);
        } else {
            self.picks.insert(facet, text.to_owned());
        }
        self.pages = 0;
    }

    /// Whether a filter is in use.
    #[must_use]
    pub fn is_filtered(&self) -> bool {
        !self.picks.is_empty()
    }

    /// Takes every filter away.
    pub fn clear_picks(&mut self) {
        self.picks.clear();
        self.pages = 0;
    }

    /// What the list can be sorted by.
    #[must_use]
    pub fn sorts(&self) -> Vec<Sort> {
        let by_match = (!self.text.is_empty()).then_some(Sort::Match);
        let facets = Facet::sorts(self.kind).iter().copied().map(Sort::By);
        by_match
            .into_iter()
            .chain([Sort::Name])
            .chain(facets)
            .collect()
    }

    /// What the list is sorted by: what was picked, if that is still offered.
    #[must_use]
    pub fn sort(&self) -> Sort {
        let sorts = self.sorts();
        let picked = self.sort.filter(|sort| sorts.contains(sort));
        picked.or(sorts.first().copied()).unwrap_or(Sort::Name)
    }

    /// Sorts by what the option `value` stands for.
    pub fn set_sort(&mut self, value: &str) {
        self.sort = self.sorts().into_iter().find(|sort| sort.value() == value);
    }

    /// How many entries fit the filters, and how many there are.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let found = self.rows.iter().filter(|row| self.fits(row, None)).count();
        (found, self.rows.len())
    }

    /// The first entries that fit the filters, in order.
    #[must_use]
    pub fn shown(&self) -> Vec<Row> {
        let mut found: Vec<&Row> = self
            .rows
            .iter()
            .filter(|row| self.fits(row, None))
            .collect();
        let name = |row: &Row| (row.entry.name.to_lowercase(), row.entry.id.clone());
        match self.sort() {
            Sort::Match => {}
            Sort::Name => found.sort_by_cached_key(|row| name(row)),
            Sort::By(facet) => found.sort_by_cached_key(|row| {
                let value = row.values(facet).into_iter().next();
                // What says nothing comes last.
                (value.is_none(), value, name(row))
            }),
        }
        let limit = PAGE.saturating_mul(self.pages.saturating_add(1));
        found.into_iter().take(limit).cloned().collect()
    }

    /// Shows more of the list.
    pub fn show_more(&mut self) {
        self.pages += 1;
    }

    /// Whether the entries come from more than one book.
    #[must_use]
    pub fn has_sources(&self) -> bool {
        let first = self.rows.first().map(Row::source);
        self.rows.iter().any(|row| Some(row.source()) != first)
    }

    /// Whether `row` fits the filters, not counting that for `except`.
    fn fits(&self, row: &Row, except: Option<Facet>) -> bool {
        self.picks
            .iter()
            .filter(|(facet, _)| Some(**facet) != except)
            .all(|(facet, text)| row.has(*facet, text))
    }
}

/// The name of a book, without its licence and where the text is from.
#[must_use]
pub fn source_label(source: &str) -> &str {
    let name = source.split(" (").next().unwrap_or(source).trim();
    if name.is_empty() { source } else { name }
}

/// What an entry is, in a few words, such as `3rd-level evocation, 20 ft sphere`
/// or `Fighter subclass`. Empty for an entry that is only a text.
#[must_use]
pub fn detail(facts: &EntryFactsDto) -> String {
    match facts {
        EntryFactsDto::Spell(spell) => {
            let school = spell.school.to_lowercase();
            let level = if spell.level == 0 {
                capitalized(format!("{school} cantrip").trim())
            } else {
                let level = format::spell_level_label(Some(spell.level));
                format!("{level}-level {school}").trim().to_owned()
            };
            let area = spell.area.map(area_label);
            joined([Some(level), area])
        }
        EntryFactsDto::Item(item) => {
            let group =
                Some(&item.group).filter(|group| !group.is_empty() && *group != "magic item");
            let kind = group.map_or_else(
                || item_kind_label(item.kind).to_owned(),
                |group| capitalized(group),
            );
            let rarity: Vec<_> = item.rarity.iter().copied().map(rarity_label).collect();
            let rarity = rarity.join(" or ").to_lowercase();
            let attunement = item.attunement.then(|| "attunement".to_owned());
            joined([Some(kind), Some(rarity), attunement])
        }
        EntryFactsDto::Monster(monster) => {
            let size = monster.size.map(format::size_label).unwrap_or_default();
            let kind = monster.creature_type.as_deref().unwrap_or_default();
            let kind = format!("{size} {kind}").trim().to_lowercase();
            joined([Some(format!("CR {}", monster.challenge_rating)), Some(kind)])
        }
        EntryFactsDto::Subclass { class } => format!("{class} subclass"),
        EntryFactsDto::Subrace { of } => format!("{of} subrace"),
        EntryFactsDto::Plain => String::new(),
    }
}

/// The line under the name of an open entry.
#[must_use]
pub fn headline(kind: ContentKindDto, facts: &EntryFactsDto) -> String {
    match facts {
        // The level and the school are the first line of its text.
        EntryFactsDto::Spell(spell) if spell.classes.is_empty() => kind_label(kind).to_owned(),
        EntryFactsDto::Spell(spell) => {
            format!("{} / {}", kind_label(kind), spell.classes.join(", "))
        }
        EntryFactsDto::Item(_) | EntryFactsDto::Monster(_) => {
            format!("{} / {}", kind_label(kind), detail(facts))
        }
        EntryFactsDto::Subclass { .. } | EntryFactsDto::Subrace { .. } => detail(facts),
        EntryFactsDto::Plain => kind_label(kind).to_owned(),
    }
}

/// What an entry of a kind is called.
#[must_use]
pub const fn kind_label(kind: ContentKindDto) -> &'static str {
    match kind {
        ContentKindDto::Spell => "Spell",
        ContentKindDto::Item => "Item",
        ContentKindDto::Monster => "Monster",
        ContentKindDto::Condition => "Condition",
        ContentKindDto::Class => "Class",
        ContentKindDto::Subclass => "Subclass",
        ContentKindDto::Race => "Race",
        ContentKindDto::Background => "Background",
        ContentKindDto::Feat => "Feat",
        ContentKindDto::Feature => "Feature",
        ContentKindDto::Rule => "Rule",
    }
}

fn spell_values(spell: &SpellTraitsDto, facet: Facet) -> Vec<Choice> {
    match facet {
        Facet::Level => {
            let label = match spell.level {
                0 => "Cantrip".to_owned(),
                level => format::spell_level_label(Some(level)),
            };
            vec![(spell.level.into(), label)]
        }
        Facet::Class => unranked(&spell.classes),
        Facet::Effect => {
            let damage = spell.damage.then(|| (0, "Damage".to_owned()));
            let healing = spell.healing.then(|| (1, "Healing".to_owned()));
            let types = spell.damage_types.iter().copied();
            let types = types.map(|kind| (2, format!("{} damage", damage_label(kind))));
            damage.into_iter().chain(healing).chain(types).collect()
        }
        Facet::Area => {
            let any = spell.in_area.then(|| (0, "Any area".to_owned()));
            let shape = spell
                .area
                .map(|area| (1, shape_label(area.shape).to_owned()));
            any.into_iter().chain(shape).collect()
        }
        Facet::Save => {
            let saves = spell.saves.iter().copied();
            saves
                .map(|ability| (ability as u32, ability_name(ability).to_owned()))
                .collect()
        }
        Facet::Casting => spell
            .casting_time
            .as_deref()
            .map(casting)
            .into_iter()
            .collect(),
        Facet::Special => {
            let concentration = if spell.concentration {
                (1, "Concentration".to_owned())
            } else {
                (2, "No concentration".to_owned())
            };
            let ritual = spell.ritual.then(|| (0, "Ritual".to_owned()));
            ritual.into_iter().chain([concentration]).collect()
        }
        Facet::School if !spell.school.is_empty() => vec![(0, capitalized(&spell.school))],
        _ => Vec::new(),
    }
}

fn item_values(item: &ItemTraitsDto, facet: Facet) -> Vec<Choice> {
    match facet {
        Facet::Kind => vec![(item.kind as u32, item_kind_label(item.kind).to_owned())],
        Facet::Rarity if item.rarity.is_empty() => vec![(0, "None given".to_owned())],
        Facet::Rarity => {
            let rarity = item.rarity.iter().copied();
            rarity
                .map(|rarity| (rarity as u32 + 1, rarity_label(rarity).to_owned()))
                .collect()
        }
        Facet::Group if !item.group.is_empty() => vec![(0, capitalized(&item.group))],
        Facet::Attunement if item.attunement => vec![(0, "Needed".to_owned())],
        Facet::Attunement => vec![(1, "Not needed".to_owned())],
        _ => Vec::new(),
    }
}

fn monster_values(monster: &MonsterTraitsDto, facet: Facet) -> Vec<Choice> {
    match facet {
        Facet::Rating => {
            let rating = monster.challenge_rating;
            let rank = u32::try_from(rating.as_eighths()).unwrap_or(u32::MAX);
            vec![(rank, rating.to_string())]
        }
        Facet::CreatureType => {
            let kind = monster.creature_type.as_deref().map(capitalized);
            kind.map(|kind| (0, kind)).into_iter().collect()
        }
        Facet::Size => {
            let size = monster.size;
            size.map(|size| (size as u32, format::size_label(size).to_owned()))
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

fn unranked(texts: &[String]) -> Vec<Choice> {
    texts.iter().map(|text| (0, text.clone())).collect()
}

/// A casting time, the shortest first: `1 bonus action` is `Bonus action`.
fn casting(time: &str) -> Choice {
    let (count, unit) = time.split_once(' ').unwrap_or(("1", time));
    let count: u32 = count.parse().unwrap_or(1);
    let (rank, is_long) = match unit.trim_end_matches('s') {
        "action" => (0, false),
        "bonus action" => (1, false),
        "reaction" => (2, false),
        "round" => (10, true),
        "minute" => (100, true),
        "hour" => (6_000, true),
        _ => (1_000_000, true),
    };
    if is_long {
        (count.saturating_mul(rank), time.to_owned())
    } else {
        (rank, capitalized(unit))
    }
}

fn area_label(area: SpellArea) -> String {
    let shape = shape_label(area.shape).to_lowercase();
    format!("{} ft {shape}", area.feet)
}

const fn shape_label(shape: AreaShape) -> &'static str {
    match shape {
        AreaShape::Cone => "Cone",
        AreaShape::Cube => "Cube",
        AreaShape::Cylinder => "Cylinder",
        AreaShape::Line => "Line",
        AreaShape::Sphere => "Sphere",
        AreaShape::Square => "Square",
        AreaShape::Circle => "Radius",
    }
}

const fn rarity_label(rarity: Rarity) -> &'static str {
    match rarity {
        Rarity::Common => "Common",
        Rarity::Uncommon => "Uncommon",
        Rarity::Rare => "Rare",
        Rarity::VeryRare => "Very rare",
        Rarity::Legendary => "Legendary",
        Rarity::Artifact => "Artifact",
    }
}

const fn item_kind_label(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Weapon => "Weapon",
        ItemKind::Armor => "Armor",
        ItemKind::Shield => "Shield",
        ItemKind::Wondrous => "Wondrous item",
        ItemKind::Gear => "Gear",
        ItemKind::Other => "Other",
    }
}

fn damage_label(kind: DamageType) -> String {
    format!("{kind:?}")
}

/// The parts that say something, with commas between them.
fn joined<const N: usize>(parts: [Option<String>; N]) -> String {
    let parts = parts.into_iter().flatten();
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ability, ChallengeRating, RefId, Size};

    use super::*;

    fn entry(id: &str, kind: ContentKindDto, facts: EntryFactsDto) -> CatalogEntryDto {
        CatalogEntryDto {
            id: RefId::parse(id).expect("a literal reference"),
            kind,
            name: capitalized(id.rsplit('/').next().unwrap_or_default()),
            facts,
        }
    }

    fn spell(id: &str, traits: SpellTraitsDto) -> CatalogEntryDto {
        entry(id, ContentKindDto::Spell, EntryFactsDto::Spell(traits))
    }

    fn sources() -> Vec<SourceInfoDto> {
        let source = |namespace: &str, source: &str| {
            serde_json::from_value(serde_json::json!({
                "namespace": namespace, "source": source, "source_revision": "1",
                "license": "CC-BY-4.0", "attribution": "",
            }))
            .expect("a source")
        };
        vec![
            source("srd2014", "SRD 5.1 (CC-BY-4.0), via Open5e"),
            source("pack.home", "Our homebrew"),
        ]
    }

    fn fireball() -> SpellTraitsDto {
        SpellTraitsDto {
            level: 3,
            school: "Evocation".to_owned(),
            classes: vec!["Sorcerer".to_owned(), "Wizard".to_owned()],
            casting_time: Some("1 action".to_owned()),
            damage: true,
            damage_types: vec![DamageType::Fire],
            saves: vec![Ability::Dexterity],
            in_area: true,
            area: Some(SpellArea {
                shape: AreaShape::Sphere,
                feet: 20,
            }),
            ..SpellTraitsDto::default()
        }
    }

    /// Four spells, in the order of a search.
    fn spells(text: &str) -> Lookup {
        let kind = Some(ContentKindDto::Spell);
        let mut lookup = Lookup::default();
        lookup.ask(text, kind);
        let entries = vec![
            spell("srd2014:spell/fireball", fireball()),
            spell(
                "srd2014:spell/burst",
                SpellTraitsDto {
                    level: 1,
                    area: None,
                    damage_types: vec![DamageType::Thunder],
                    ..fireball()
                },
            ),
            spell(
                "pack.home:spell/ember",
                SpellTraitsDto {
                    in_area: false,
                    area: None,
                    level: 0,
                    classes: vec!["Druid".to_owned()],
                    ..fireball()
                },
            ),
            spell(
                "srd2014:spell/cure",
                SpellTraitsDto {
                    level: 1,
                    school: "Evocation".to_owned(),
                    casting_time: Some("1 bonus action".to_owned()),
                    healing: true,
                    ritual: true,
                    ..SpellTraitsDto::default()
                },
            ),
        ];
        lookup.answer((text, kind), entries, &sources());
        lookup
    }

    fn names(lookup: &Lookup) -> Vec<String> {
        let rows = lookup.shown();
        rows.into_iter().map(|row| row.entry.name).collect()
    }

    fn option(text: &str, count: usize) -> (String, usize) {
        (text.to_owned(), count)
    }

    #[test]
    fn spells_are_filtered_by_what_they_do_and_sorted_by_level() {
        let mut lookup = spells("");
        assert_eq!(names(&lookup), ["Burst", "Cure", "Ember", "Fireball"]);

        lookup.set_pick(Facet::Effect, "Damage");
        lookup.set_sort("level");
        assert_eq!(names(&lookup), ["Ember", "Burst", "Fireball"]);

        lookup.set_pick(Facet::Area, "Any area");
        assert_eq!(names(&lookup), ["Burst", "Fireball"]);
        assert_eq!(lookup.counts(), (2, 4));

        lookup.set_pick(Facet::Effect, "Fire damage");
        assert_eq!(names(&lookup), ["Fireball"]);

        lookup.clear_picks();
        assert!(!lookup.is_filtered());
        assert_eq!(lookup.counts(), (4, 4));
    }

    #[test]
    fn a_filter_counts_what_the_others_leave() {
        let mut lookup = spells("");
        assert_eq!(
            lookup.options(Facet::Effect),
            [
                option("Damage", 3),
                option("Healing", 1),
                option("Fire damage", 2),
                option("Thunder damage", 1),
            ]
        );

        lookup.set_pick(Facet::Class, "Druid");
        assert_eq!(
            lookup.options(Facet::Effect),
            [option("Damage", 1), option("Fire damage", 1)]
        );
        assert_eq!(
            lookup.options(Facet::Class),
            [
                option("Druid", 1),
                option("Sorcerer", 2),
                option("Wizard", 2)
            ],
            "a filter does not limit itself"
        );

        lookup.set_pick(Facet::Level, "3rd");
        assert_eq!(names(&lookup), Vec::<String>::new());
        assert_eq!(
            lookup.options(Facet::Level),
            [option("Cantrip", 1), option("3rd", 0)],
            "what is picked stays, so that it can be taken away"
        );
        assert_eq!(lookup.pick(Facet::Level), "3rd");
        lookup.set_pick(Facet::Level, "");
        assert_eq!(names(&lookup), ["Ember"]);
    }

    #[test]
    fn only_filters_that_tell_entries_apart_are_offered() {
        let facets = spells("").facets();

        assert!(facets.contains(&Facet::Level) && facets.contains(&Facet::Source));
        assert!(
            !facets.contains(&Facet::School),
            "they are all of the same school"
        );
        assert_eq!(Lookup::default().facets(), []);
    }

    #[test]
    fn a_search_keeps_its_order_until_another_one_is_picked() {
        let mut lookup = spells("fire");
        assert_eq!(lookup.sort(), Sort::Match);
        assert_eq!(names(&lookup), ["Fireball", "Burst", "Ember", "Cure"]);

        lookup.set_sort("name");
        assert_eq!(names(&lookup), ["Burst", "Cure", "Ember", "Fireball"]);

        // Without a text nothing is a better match.
        lookup.set_sort("match");
        lookup.ask("", Some(ContentKindDto::Spell));
        assert_eq!(lookup.sort(), Sort::Name);
        let labels: Vec<_> = lookup.sorts().into_iter().map(Sort::label).collect();
        assert_eq!(labels, ["Name", "Level", "School"]);
    }

    #[test]
    fn filters_stay_for_another_text_and_go_with_the_kind() {
        let mut lookup = spells("");
        lookup.set_pick(Facet::Level, "1st");

        lookup.ask(" cure ", Some(ContentKindDto::Spell));
        assert_eq!((lookup.text(), lookup.pick(Facet::Level)), ("cure", "1st"));
        assert!(
            lookup.is_loaded(),
            "the old answer stands until the new one"
        );

        lookup.ask("cure", Some(ContentKindDto::Item));
        assert!(!lookup.is_filtered() && !lookup.is_loaded());
        lookup.answer(("cure", Some(ContentKindDto::Spell)), Vec::new(), &[]);
        assert!(!lookup.is_loaded(), "a late answer is for another question");
        lookup.answer(("cure", Some(ContentKindDto::Item)), Vec::new(), &[]);
        assert!(lookup.is_loaded());
        lookup.clear();
        assert!(!lookup.is_loaded());
    }

    #[test]
    fn a_long_list_shows_in_parts() {
        let mut lookup = Lookup::default();
        let entries = (0..250).map(|number| {
            let id = format!("srd2014:rule/rule-{number:03}");
            entry(&id, ContentKindDto::Rule, EntryFactsDto::Plain)
        });
        lookup.answer(("", None), entries.collect(), &sources());

        assert_eq!(lookup.shown().len(), PAGE);
        lookup.show_more();
        lookup.show_more();
        assert_eq!(lookup.shown().len(), 250);
        lookup.ask(" ", None);
        assert_eq!(lookup.shown().len(), 250, "the same question again");
        lookup.ask("rule", None);
        assert_eq!(lookup.shown().len(), PAGE);
    }

    #[test]
    fn a_row_names_its_book() {
        let lookup = spells("");
        let sources: Vec<_> = lookup
            .shown()
            .iter()
            .map(|row| row.source().to_owned())
            .collect();

        assert!(lookup.has_sources());
        assert_eq!(sources, ["SRD 5.1", "SRD 5.1", "Our homebrew", "SRD 5.1"]);
        assert_eq!(source_label("(untitled)"), "(untitled)");
        let mut unnamed = Lookup::default();
        let rule = entry("pack.x:rule/a", ContentKindDto::Rule, EntryFactsDto::Plain);
        unnamed.answer(("", None), vec![rule], &[]);
        assert_eq!(unnamed.shown()[0].source(), "pack.x");
        assert!(!unnamed.has_sources());
    }

    fn sword() -> ItemTraitsDto {
        ItemTraitsDto {
            kind: ItemKind::Weapon,
            group: String::new(),
            rarity: vec![Rarity::Rare, Rarity::VeryRare],
            attunement: true,
        }
    }

    fn goblin() -> MonsterTraitsDto {
        MonsterTraitsDto {
            challenge_rating: ChallengeRating::parse("1/4").expect("a rating"),
            creature_type: Some("humanoid".to_owned()),
            size: Some(Size::Small),
        }
    }

    #[test]
    fn every_kind_says_what_it_is() {
        let class = "Fighter".to_owned();
        let of = "Dwarf".to_owned();
        let cantrip = SpellTraitsDto {
            level: 0,
            area: None,
            ..fireball()
        };
        let club = ItemTraitsDto {
            group: "simple melee weapon".to_owned(),
            rarity: Vec::new(),
            attunement: false,
            ..sword()
        };
        for (facts, text) in [
            (
                EntryFactsDto::Spell(fireball()),
                "3rd-level evocation, 20 ft sphere",
            ),
            (EntryFactsDto::Spell(cantrip), "Evocation cantrip"),
            (
                EntryFactsDto::Item(sword()),
                "Weapon, rare or very rare, attunement",
            ),
            (EntryFactsDto::Item(club), "Simple melee weapon"),
            (EntryFactsDto::Monster(goblin()), "CR 1/4, small humanoid"),
            (EntryFactsDto::Subclass { class }, "Fighter subclass"),
            (EntryFactsDto::Subrace { of }, "Dwarf subrace"),
            (EntryFactsDto::Plain, ""),
        ] {
            assert_eq!(detail(&facts), text);
        }
    }

    #[test]
    fn the_head_of_an_entry_says_whose_it_is() {
        let class = "Fighter".to_owned();
        let subclass = EntryFactsDto::Subclass { class };
        let spell = EntryFactsDto::Spell(fireball());
        let nobody = EntryFactsDto::Spell(SpellTraitsDto::default());
        let monster = EntryFactsDto::Monster(goblin());

        let kind = ContentKindDto::Subclass;
        assert_eq!(headline(kind, &subclass), "Fighter subclass");
        let kind = ContentKindDto::Spell;
        assert_eq!(headline(kind, &spell), "Spell / Sorcerer, Wizard");
        assert_eq!(headline(kind, &nobody), "Spell");
        assert_eq!(
            headline(ContentKindDto::Monster, &monster),
            "Monster / CR 1/4, small humanoid"
        );
        for kind in ContentKindDto::ALL {
            assert_eq!(headline(kind, &EntryFactsDto::Plain), kind_label(kind));
        }
    }

    #[test]
    fn items_creatures_and_subclasses_have_their_own_filters() {
        let row = |kind, facts| Row {
            entry: entry("srd2014:rule/x", kind, facts),
            source: "SRD".to_owned(),
        };
        let texts = |row: &Row, facet| -> Vec<String> {
            row.values(facet)
                .into_iter()
                .map(|(_, text)| text)
                .collect()
        };

        let item = row(ContentKindDto::Item, EntryFactsDto::Item(sword()));
        assert_eq!(texts(&item, Facet::Rarity), ["Rare", "Very rare"]);
        assert_eq!(texts(&item, Facet::Kind), ["Weapon"]);
        assert_eq!(texts(&item, Facet::Attunement), ["Needed"]);
        assert!(texts(&item, Facet::Group).is_empty());

        let monster = row(ContentKindDto::Monster, EntryFactsDto::Monster(goblin()));
        assert_eq!(monster.values(Facet::Rating), [(2, "1/4".to_owned())]);
        assert_eq!(texts(&monster, Facet::CreatureType), ["Humanoid"]);
        assert_eq!(texts(&monster, Facet::Size), ["Small"]);

        let class = "Fighter".to_owned();
        let subclass = row(ContentKindDto::Subclass, EntryFactsDto::Subclass { class });
        assert_eq!(texts(&subclass, Facet::Class), ["Fighter"]);
        assert!(texts(&subclass, Facet::Level).is_empty());
        let of = "Dwarf".to_owned();
        let race = row(ContentKindDto::Race, EntryFactsDto::Subrace { of });
        assert_eq!(texts(&race, Facet::Race), ["Dwarf"]);
    }

    #[test]
    fn casting_times_go_from_short_to_long() {
        let times = [
            "1 action",
            "1 bonus action",
            "1 reaction",
            "1 round",
            "1 minute",
            "10 minutes",
            "1 hour",
            "24 hours",
            "1 week",
        ];
        let choices: Vec<_> = times.into_iter().map(casting).collect();

        assert!(choices.is_sorted(), "{choices:?}");
        assert_eq!(choices[1].1, "Bonus action");
        assert_eq!(choices[5].1, "10 minutes");
    }

    #[test]
    fn filters_and_sorts_have_their_own_words() {
        for kind in ContentKindDto::ALL.map(Some).into_iter().chain([None]) {
            for list in [Facet::of(kind), Facet::sorts(kind)] {
                let words: BTreeSet<_> = list.iter().map(|facet| facet.value()).collect();
                let labels: BTreeSet<_> = list.iter().map(|facet| facet.label()).collect();
                assert_eq!((words.len(), labels.len()), (list.len(), list.len()));
            }
        }
    }
}
