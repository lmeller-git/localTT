//! The list of books and packs: which show, in which order, and what is written
//! about each.

use std::cmp::Reverse;

use localtt_core::types::{PackAbout, PackKind, PackOrigin, PublicationDate, RulesEdition};
use localtt_protocol::{ContentKindDto, PackChoiceDto, PackDto, PacksDto};

use crate::{
    catalog::{kind_label, source_label},
    picks::{Choice, Picks},
};

/// Up to this many packs are read faster than they are filtered.
const FEW: usize = 8;

/// How many authors a line names.
const NAMED: usize = 3;

/// Something that packs can be filtered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackFacet {
    /// What sort of book it is.
    Kind,
    /// The edition of the rules.
    Edition,
    /// The year it came out.
    Year,
    /// The licence.
    License,
    /// Who made it.
    By,
    /// How it came to be.
    Source,
    /// What is in it.
    Contains,
    /// Whether it is used.
    Used,
}

impl PackFacet {
    /// Every filter, in the order in which they show.
    pub const ALL: [Self; 8] = [
        Self::Kind,
        Self::Edition,
        Self::Year,
        Self::License,
        Self::By,
        Self::Source,
        Self::Contains,
        Self::Used,
    ];

    /// The name of the filter.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Kind => "Type",
            Self::Edition => "Edition",
            Self::Year => "Year",
            Self::License => "License",
            Self::By => "By",
            Self::Source => "Source",
            Self::Contains => "Contains",
            Self::Used => "Used",
        }
    }

    /// The word for this filter in ids of the page and in option values.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Kind => "kind",
            Self::Edition => "edition",
            Self::Year => "year",
            Self::License => "license",
            Self::By => "by",
            Self::Source => "source",
            Self::Contains => "contains",
            Self::Used => "used",
        }
    }
}

/// What the packs are sorted by. Whatever is alike is sorted by title, and what
/// says nothing comes last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackSort {
    /// The title.
    #[default]
    Name,
    /// The date, the newest first.
    Newest,
    /// How many entries are in it, the most first.
    Entries,
    /// A filter.
    By(PackFacet),
}

impl PackSort {
    /// Every way to sort, in the order in which they show.
    pub const ALL: [Self; 7] = [
        Self::Name,
        Self::Newest,
        Self::Entries,
        Self::By(PackFacet::Kind),
        Self::By(PackFacet::Edition),
        Self::By(PackFacet::License),
        Self::By(PackFacet::Source),
    ];

    /// What it is called.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Newest => "Newest",
            Self::Entries => "Most entries",
            Self::By(facet) => facet.label(),
        }
    }

    /// The word for it in option values.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Newest => "newest",
            Self::Entries => "entries",
            Self::By(facet) => facet.value(),
        }
    }
}

/// The packs that are there, and which of them somebody looks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    packs: PacksDto,
    text: String,
    picks: Picks<PackFacet>,
    sort: PackSort,
}

impl Shelf {
    /// The packs as the server sent them.
    #[must_use]
    pub const fn packs(&self) -> &PacksDto {
        &self.packs
    }

    /// Takes the packs from the server. What somebody looks for stays.
    pub fn fill(&mut self, packs: PacksDto) {
        self.packs = packs;
    }

    /// The text that titles are searched for.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Searches the titles for every word of `text`.
    pub fn search(&mut self, text: &str) {
        text.clone_into(&mut self.text);
    }

    /// Whether there are so many packs that searching them helps.
    #[must_use]
    pub fn is_long(&self) -> bool {
        self.packs.packs.len() > FEW || self.is_narrowed()
    }

    /// The filters that tell the packs apart, and those in use.
    #[must_use]
    pub fn facets(&self) -> Vec<PackFacet> {
        self.picks
            .useful(&PackFacet::ALL, &self.packs.packs, values)
    }

    /// What a filter offers and how many packs each choice leaves.
    #[must_use]
    pub fn options(&self, facet: PackFacet) -> Vec<(String, usize)> {
        self.picks.options(facet, self.named(), values)
    }

    /// What is picked in a filter; empty for anything.
    #[must_use]
    pub fn pick(&self, facet: PackFacet) -> &str {
        self.picks.get(facet)
    }

    /// Picks a choice of a filter; an empty text takes it away.
    pub fn set_pick(&mut self, facet: PackFacet, text: &str) {
        self.picks.set(facet, text);
    }

    /// Whether only some of the packs are looked for.
    #[must_use]
    pub fn is_narrowed(&self) -> bool {
        !self.text.trim().is_empty() || !self.picks.is_empty()
    }

    /// Looks for every pack again.
    pub fn widen(&mut self) {
        self.text.clear();
        self.picks.clear();
    }

    /// What the packs are sorted by.
    #[must_use]
    pub const fn sort(&self) -> PackSort {
        self.sort
    }

    /// Sorts by what the option `value` stands for.
    pub fn set_sort(&mut self, value: &str) {
        let known = PackSort::ALL.into_iter().find(|sort| sort.value() == value);
        self.sort = known.unwrap_or_default();
    }

    /// The packs that are looked for, in order.
    #[must_use]
    pub fn shown(&self) -> Vec<PackDto> {
        let mut found: Vec<&PackDto> = self.found().collect();
        let name = |pack: &PackDto| (title(pack).to_lowercase(), pack.name.clone());
        match self.sort {
            PackSort::Name => found.sort_by_cached_key(|pack| name(pack)),
            PackSort::Newest => found.sort_by_cached_key(|pack| {
                let date = pack.about.published.clone();
                (Reverse(date), name(pack))
            }),
            PackSort::Entries => found.sort_by_cached_key(|pack| {
                let count: usize = pack.entries.values().sum();
                (Reverse(count), name(pack))
            }),
            PackSort::By(facet) => found.sort_by_cached_key(|pack| {
                let value = values(pack, facet).into_iter().next();
                (value.is_none(), value, name(pack))
            }),
        }
        found.into_iter().cloned().collect()
    }

    /// Such as `12 of 116, 9 used`.
    #[must_use]
    pub fn summary(&self) -> String {
        let all = self.packs.packs.len();
        let found = self.found().count();
        let used = self.found().filter(|pack| pack.used).count();
        if found == all {
            format!("{all} packs, {used} used")
        } else {
            format!("{found} of {all} packs, {used} used")
        }
    }

    /// The choice after every pack that is looked for is switched on or off;
    /// `None` when that changes nothing.
    #[must_use]
    pub fn switched(&self, on: bool) -> Option<PackChoiceDto> {
        let mut choice = self.packs.choice();
        let before = choice.off.len();
        let sound = self.found().filter(|pack| pack.problem.is_none());
        for pack in sound {
            if on {
                choice.off.remove(&pack.name);
            } else {
                choice.off.insert(pack.name.clone());
            }
        }
        (choice.off.len() != before).then_some(choice)
    }

    /// The packs whose title or name has every word of the text.
    fn named(&self) -> impl Iterator<Item = &PackDto> {
        let text = self.text.to_lowercase();
        self.packs.packs.iter().filter(move |pack| {
            let name = format!("{} {}", pack.title, pack.name).to_lowercase();
            text.split_whitespace().all(|word| name.contains(word))
        })
    }

    fn found(&self) -> impl Iterator<Item = &PackDto> {
        self.named()
            .filter(|pack| self.picks.fits(None, |facet| values(pack, facet)))
    }
}

/// The title of a pack, or its name when it has none.
#[must_use]
pub fn title(pack: &PackDto) -> &str {
    if pack.title.is_empty() {
        &pack.name
    } else {
        source_label(&pack.title)
    }
}

/// What sort of book a pack is, in a few words, such as `Adventure, 2014 rules,
/// March 2016, by Ann`. Empty when nothing is known.
#[must_use]
pub fn description(about: &PackAbout) -> String {
    let edition = about
        .edition
        .map(|edition| format!("{} rules", edition_label(edition)));
    let authors: Vec<&str> = authors(&about.by).collect();
    let mut by = authors
        .iter()
        .take(NAMED)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if authors.len() > NAMED {
        by = format!("{by} and {} more", authors.len() - NAMED);
    }
    let parts = [
        about.kind.map(|kind| pack_kind_label(kind).to_owned()),
        edition,
        about.published.as_ref().map(date_label),
        (!by.is_empty()).then(|| format!("by {by}")),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// What is in a pack, such as `2 spells, 1 monster`.
#[must_use]
pub fn contents(pack: &PackDto) -> String {
    let parts = pack.entries.iter().map(|(kind, count)| {
        let kind = if *count == 1 {
            kind_label(*kind).to_owned()
        } else {
            kinds_label(*kind)
        };
        format!("{count} {}", kind.to_lowercase())
    });
    parts.collect::<Vec<_>>().join(", ")
}

/// The licence, or that there is none; empty when nobody knows.
#[must_use]
pub fn license(pack: &PackDto) -> String {
    if pack.license.eq_ignore_ascii_case("not stated") {
        "license not stated".to_owned()
    } else {
        pack.license.clone()
    }
}

/// Every value a pack has for a filter, the first to sort by.
fn values(pack: &PackDto, facet: PackFacet) -> Vec<Choice> {
    let about = &pack.about;
    match facet {
        PackFacet::Kind => one(about.kind.map(|kind| (kind as u32, pack_kind_label(kind)))),
        PackFacet::Edition => one(about
            .edition
            .map(|edition| (edition as u32, edition_label(edition)))),
        PackFacet::Year => one(about.published.as_ref().map(|date| {
            let year = date.year();
            // The newest comes first.
            (u32::MAX - year.parse::<u32>().unwrap_or_default(), year)
        })),
        PackFacet::License => one((!pack.license.is_empty()).then_some((0, &pack.license))),
        PackFacet::By => authors(&about.by).map(|by| (0, by.to_owned())).collect(),
        PackFacet::Source => one(pack
            .origin
            .map(|origin| (origin as u32, origin_label(origin)))),
        PackFacet::Contains => {
            let kinds = pack.entries.keys();
            kinds
                .map(|kind| (*kind as u32, kinds_label(*kind)))
                .collect()
        }
        PackFacet::Used => one(Some(match (&pack.problem, pack.used) {
            (Some(_), _) => (2, "Broken"),
            (None, true) => (0, "Used"),
            (None, false) => (1, "Off"),
        })),
    }
}

fn one(value: Option<(u32, impl AsRef<str>)>) -> Vec<Choice> {
    let value = value.map(|(place, text)| (place, text.as_ref().to_owned()));
    value.into_iter().collect()
}

fn authors(by: &str) -> impl Iterator<Item = &str> {
    by.split(',').map(str::trim).filter(|by| !by.is_empty())
}

const fn pack_kind_label(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Core => "Core rules",
        PackKind::Supplement => "Supplement",
        PackKind::Setting => "Setting",
        PackKind::Adventure => "Adventure",
        PackKind::Homebrew => "Homebrew",
    }
}

const fn edition_label(edition: RulesEdition) -> &'static str {
    match edition {
        RulesEdition::Of2014 => "2014",
        RulesEdition::Of2024 => "2024",
    }
}

const fn origin_label(origin: PackOrigin) -> &'static str {
    match origin {
        PackOrigin::Built => "Open book",
        PackOrigin::Converted => "Converted",
        PackOrigin::ByHand => "Written by hand",
    }
}

fn kinds_label(kind: ContentKindDto) -> String {
    let label = kind_label(kind);
    let ending = if label.ends_with('s') { "es" } else { "s" };
    format!("{label}{ending}")
}

/// A date for people; the day is more than anybody asks.
fn date_label(date: &PublicationDate) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = date.as_str().split('-').nth(1);
    let month = month.and_then(|month| month.parse::<usize>().ok()?.checked_sub(1));
    match month.and_then(|month| MONTHS.get(month)) {
        Some(month) => format!("{month} {}", date.year()),
        None => date.year().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use super::*;

    fn shelf() -> Shelf {
        let packs = json!({ "packs": [
            { "name": "brew.crypt", "title": "The Deep Crypt", "license": "not stated", "used": true,
              "about": { "kind": "adventure", "edition": "2014", "published": "2016-03-15",
                         "by": "Ann, Ben, Cid, Dee, Eve" },
              "origin": "converted", "entries": { "monster": 12, "item": 1 } },
            { "name": "brew.new", "title": "New Paths", "license": "not stated", "used": false,
              "about": { "kind": "supplement", "edition": "2024", "published": "2025", "by": "Ann" },
              "origin": "converted", "entries": { "class": 2, "spell": 1 } },
            { "name": "pack.home", "used": true, "about": { "kind": "homebrew" },
              "origin": "by_hand" },
            { "name": "srd", "title": "Reference (Book, 5.1)", "license": "CC-BY-4.0", "used": true,
              "about": { "kind": "core", "edition": "2014", "published": "2016" },
              "origin": "built", "entries": { "spell": 319 } },
            { "name": "/gone", "used": false, "folder": "/gone", "problem": "no pack" },
        ]});
        let mut shelf = Shelf::default();
        shelf.fill(serde_json::from_value(packs).expect("the packs parse"));
        shelf
    }

    fn names(shelf: &Shelf) -> Vec<String> {
        shelf.shown().into_iter().map(|pack| pack.name).collect()
    }

    #[test]
    fn packs_are_found_by_the_words_of_their_names() {
        let mut shelf = shelf();
        assert_eq!(shelf.summary(), "5 packs, 3 used");
        assert!(!shelf.is_narrowed());

        shelf.search("CRYPT deep ");
        assert_eq!(names(&shelf), ["brew.crypt"]);
        assert_eq!((shelf.text(), shelf.is_narrowed()), ("CRYPT deep ", true));
        assert_eq!(shelf.summary(), "1 of 5 packs, 1 used");
        shelf.search("pack.home");
        assert_eq!(names(&shelf), ["pack.home"]);
        shelf.search("ann");
        assert!(names(&shelf).is_empty());
        shelf.widen();
        assert_eq!(shelf.shown().len(), 5);
    }

    #[test]
    fn a_few_packs_need_no_search() {
        let mut shelf = shelf();
        assert!(!shelf.is_long());
        let mut packs = shelf.packs().clone();
        packs.packs.extend(packs.packs.clone());
        let few = shelf.packs().clone();
        shelf.fill(packs);
        assert!(shelf.is_long());

        // What was looked for can be taken back when most of them are gone.
        shelf.search("crypt");
        shelf.fill(few);
        assert!(shelf.is_long());
    }

    #[test]
    fn every_filter_offers_what_the_packs_have() {
        let shelf = shelf();
        assert_eq!(shelf.facets(), PackFacet::ALL);
        let offered = |facet| {
            let options = shelf.options(facet).into_iter();
            let options = options.map(|(text, count)| format!("{text} {count}"));
            options.collect::<Vec<_>>().join(", ")
        };
        let expected = [
            "Core rules 1, Supplement 1, Adventure 1, Homebrew 1",
            "2014 2, 2024 1",
            "2025 1, 2016 2",
            "CC-BY-4.0 1, not stated 2",
            "Ann 2, Ben 1, Cid 1, Dee 1, Eve 1",
            "Open book 1, Converted 2, Written by hand 1",
            "Spells 2, Items 1, Monsters 1, Classes 1",
            "Used 3, Off 1, Broken 1",
        ];
        assert_eq!(PackFacet::ALL.map(offered), expected);
    }

    #[test]
    fn filters_and_the_search_work_together() {
        let mut shelf = shelf();
        shelf.set_pick(PackFacet::By, "Ann");
        assert_eq!(names(&shelf), ["brew.new", "brew.crypt"]);
        shelf.search("new");
        assert_eq!(names(&shelf), ["brew.new"]);
        assert_eq!(
            shelf.options(PackFacet::Kind),
            [("Supplement".to_owned(), 1)]
        );
        assert_eq!(shelf.pick(PackFacet::By), "Ann");
        shelf.widen();
        assert_eq!(shelf.pick(PackFacet::By), "");
    }

    #[test]
    fn packs_are_sorted_with_the_unknown_last() {
        let mut shelf = shelf();
        let mut sorted = |value: &str| {
            shelf.set_sort(value);
            assert_eq!(shelf.sort().value(), value);
            names(&shelf).join(" ")
        };
        assert_eq!(sorted("name"), "/gone brew.new pack.home srd brew.crypt");
        assert_eq!(sorted("newest"), "brew.new brew.crypt srd /gone pack.home");
        assert_eq!(sorted("entries"), "srd brew.crypt brew.new /gone pack.home");
        assert_eq!(sorted("kind"), "srd brew.new brew.crypt pack.home /gone");
        assert_eq!(sorted("edition"), "srd brew.crypt brew.new /gone pack.home");
        assert_eq!(sorted("license"), "srd brew.new brew.crypt /gone pack.home");
        assert_eq!(sorted("source"), "srd brew.new brew.crypt pack.home /gone");
        shelf.set_sort("nonsense");
        assert_eq!(shelf.sort(), PackSort::Name);
    }

    #[test]
    fn whatever_is_found_is_switched_at_once() {
        let mut shelf = shelf();
        let off = |choice: Option<PackChoiceDto>| choice.map(|choice| Vec::from_iter(choice.off));
        shelf.set_pick(PackFacet::Source, "Converted");
        assert_eq!(off(shelf.switched(true)), Some(Vec::new()));
        let both = vec!["brew.crypt".to_owned(), "brew.new".to_owned()];
        assert_eq!(off(shelf.switched(false)), Some(both));

        // What is not found stays as it is, and what is broken cannot be used.
        shelf.set_pick(PackFacet::Source, "Open book");
        assert_eq!(shelf.switched(true), None);
        shelf.widen();
        let folders = shelf.switched(false).map(|choice| choice.folders);
        assert_eq!(folders, Some(vec!["/gone".to_owned()]));
        assert_eq!(off(shelf.switched(false)).map(|off| off.len()), Some(4));
    }

    #[test]
    fn a_row_says_what_is_known() {
        let shelf = shelf();
        let pack = |name: &str| {
            let mut packs = shelf.packs().packs.iter();
            packs.find(|pack| pack.name == name).expect("it is there")
        };
        let crypt = pack("brew.crypt");
        assert_eq!(
            description(&crypt.about),
            "Adventure, 2014 rules, March 2016, by Ann, Ben, Cid and 2 more"
        );
        assert_eq!(contents(crypt), "1 item, 12 monsters");
        assert_eq!(license(crypt), "license not stated");
        assert_eq!(license(pack("srd")), "CC-BY-4.0");
        assert_eq!(
            description(&pack("srd").about),
            "Core rules, 2014 rules, 2016"
        );
        assert_eq!(title(pack("srd")), "Reference");
        assert_eq!(title(pack("pack.home")), "pack.home");
        assert_eq!(description(&pack("/gone").about), "");
        assert_eq!(contents(pack("/gone")), "");
    }

    #[test]
    fn names_of_filters_and_sorts_differ() {
        let labels: BTreeSet<_> = PackSort::ALL
            .map(|sort| (sort.label(), sort.value()))
            .into();
        assert_eq!(labels.len(), PackSort::ALL.len());
        let labels: BTreeSet<_> = PackFacet::ALL
            .map(|facet| (facet.label(), facet.value()))
            .into();
        assert_eq!(labels.len(), PackFacet::ALL.len());
    }
}
