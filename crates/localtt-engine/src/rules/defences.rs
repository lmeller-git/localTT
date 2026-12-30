//! Resistances, vulnerabilities and immunities (`docs/engine.md`, section 3.15).
//!
//! A sheet has them as text, like its proficiencies, and so do the features,
//! items and statuses that give more of them. This module reads that text. What
//! it cannot read is left to people and never guessed.

use std::collections::BTreeSet;

use localtt_core::types::{
    AttackQuality,
    DamageType,
    Defence,
    DefenceKind,
    FeatureEntry,
    StatblockEntity,
    Status,
};

use super::{ContributionSource, RulesContext, collect};
use crate::content::{ContentEntry, ContentKind};

/// One line about what protects a creature, or what hurts it more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedDefence {
    /// The box of a stat block it belongs in.
    pub kind: DefenceKind,
    /// The text, such as `"cold, fire"`.
    pub text: String,
    /// Where it comes from.
    pub source: ContributionSource,
    /// The feature, item or status that gives it; `None` for the box on the
    /// sheet itself.
    pub label: Option<String>,
}

impl DerivedDefence {
    /// What this line does to damage of one type from an attack with
    /// `qualities`; `None` when it does nothing.
    #[must_use]
    #[inline]
    pub fn against(
        &self,
        damage_type: Option<DamageType>,
        qualities: &BTreeSet<AttackQuality>,
    ) -> Option<Defence> {
        let defence = match self.kind {
            DefenceKind::Vulnerability => Defence::Vulnerable,
            DefenceKind::Resistance => Defence::Resistant,
            DefenceKind::Immunity => Defence::Immune,
            DefenceKind::Condition => return None,
        };
        let (guards, _) = read(&self.text);
        guards
            .iter()
            .any(|guard| guard.covers(damage_type) && guard.unless.is_disjoint(qualities))
            .then_some(defence)
    }

    /// The parts about damage that only a person can judge, such as `"damage
    /// from spells"`.
    #[must_use]
    #[inline]
    pub fn unread(&self) -> Vec<String> {
        match self.kind {
            DefenceKind::Vulnerability | DefenceKind::Resistance | DefenceKind::Immunity => {
                read(&self.text).1
            }
            DefenceKind::Condition => Vec::new(),
        }
    }

    /// Whether this line keeps a condition or a disease with this name away.
    #[must_use]
    #[inline]
    pub fn wards_off(&self, status: &str) -> bool {
        self.kind == DefenceKind::Condition && !afflictions(&self.text).is_disjoint(&named(status))
    }
}

/// Damage that a defence covers, and what gets through it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Guard {
    /// The damage type; `None` for all damage.
    damage_type: Option<DamageType>,
    /// An attack that is any of these ignores the defence.
    unless: BTreeSet<AttackQuality>,
}

impl Guard {
    fn covers(&self, damage_type: Option<DamageType>) -> bool {
        self.damage_type.is_none() || self.damage_type == damage_type
    }
}

const DAMAGE_TYPES: [DamageType; 13] = [
    DamageType::Acid,
    DamageType::Bludgeoning,
    DamageType::Cold,
    DamageType::Fire,
    DamageType::Force,
    DamageType::Lightning,
    DamageType::Necrotic,
    DamageType::Piercing,
    DamageType::Poison,
    DamageType::Psychic,
    DamageType::Radiant,
    DamageType::Slashing,
    DamageType::Thunder,
];

fn damage_type(word: &str) -> Option<DamageType> {
    DAMAGE_TYPES.into_iter().find(|kind| kind.as_str() == word)
}

fn is_type(word: &str) -> bool {
    damage_type(word).is_some()
}

/// The damage that weapons deal, which is what `nonmagical` is said about.
const fn is_physical(kind: DamageType) -> bool {
    matches!(
        kind,
        DamageType::Bludgeoning | DamageType::Piercing | DamageType::Slashing
    )
}

/// Words that say nothing on their own in a list of damage types.
const FILLERS: [&str; 26] = [
    "damage", "and", "or", "from", "attack", "attacks", "weapon", "weapons", "that", "are", "is",
    "not", "aren't", "isn't", "made", "with", "by", "the", "of", "any", "dealt", "type", "types",
    "against", "to", "than",
];

/// Lower-case words, with `nonmagical` in one piece.
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let text = text
        .replace("non-", "non")
        .replace("non magical", "nonmagical");
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Reads a box about damage: what it covers, and the parts that do not read.
fn read(text: &str) -> (Vec<Guard>, Vec<String>) {
    let mut guards = Vec::new();
    let mut unread = Vec::new();
    for part in text.split([';', '\n']).map(str::trim) {
        // The later rules write damage and conditions into one line.
        let only_conditions = words(part).iter().all(|word| affliction(word).is_some());
        if only_conditions && damage_type(part).is_none() {
            continue;
        }
        match read_part(part) {
            Some(read) => guards.extend(read),
            None => unread.push(part.to_owned()),
        }
    }
    (guards, unread)
}

/// Reads one part, such as `"bludgeoning and piercing from nonmagical attacks
/// not made with silvered weapons"`. `None` when any of its words is unknown.
fn read_part(part: &str) -> Option<Vec<Guard>> {
    // Such as "(from stoneskin)", which only says why.
    let part = match part.split_once("(from ") {
        Some((before, rest)) => format!("{before} {}", rest.split_once(')')?.1),
        None => part.to_owned(),
    };
    let words = words(&part);
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(&word.as_str()));
    let nonmagical = has(&["nonmagical", "mundane"]);
    let excepts = nonmagical || has(&["not", "aren't", "isn't"]);

    let mut covered = Vec::new();
    let mut left_out = Vec::new();
    let mut unless = BTreeSet::new();
    let mut everything = false;
    let mut excluding = false;
    for word in &words {
        match word.as_str() {
            "all" => everything = true,
            "nonmagical" | "mundane" => {
                unless.insert(AttackQuality::Magical);
            }
            "nonsilver" | "nonsilvered" => {
                unless.insert(AttackQuality::Silvered);
            }
            "nonadamantine" => {
                unless.insert(AttackQuality::Adamantine);
            }
            "silver" | "silvered" if excepts => {
                unless.insert(AttackQuality::Silvered);
            }
            "adamantine" if excepts => {
                unless.insert(AttackQuality::Adamantine);
            }
            "except" | "but" | "excluding" | "other" => excluding = true,
            word => match damage_type(word) {
                Some(kind) if excluding => left_out.push(kind),
                Some(kind) => covered.push(kind),
                None if FILLERS.contains(&word) => {}
                None => return None,
            },
        }
    }
    if excluding && left_out.is_empty() {
        return None;
    }
    if covered.is_empty() {
        if !everything && !nonmagical {
            return None;
        }
        if left_out.is_empty() {
            return Some(vec![Guard {
                damage_type: None,
                unless,
            }]);
        }
        covered.extend(
            DAMAGE_TYPES
                .into_iter()
                .filter(|kind| !left_out.contains(kind)),
        );
    } else if everything {
        return None;
    }
    // Some lists put "cold" and "slashing from nonmagical attacks" together.
    let mixed = covered.iter().copied().any(is_physical);
    let guard = |kind: DamageType| Guard {
        damage_type: Some(kind),
        unless: if mixed && !is_physical(kind) {
            BTreeSet::new()
        } else {
            unless.clone()
        },
    };
    Some(covered.into_iter().map(guard).collect())
}

/// The conditions, and what else a creature can be immune to like one, each
/// with the words for it.
const AFFLICTIONS: [(&str, &[&str]); 16] = [
    ("blinded", &[]),
    ("charmed", &[]),
    ("deafened", &[]),
    ("disease", &["diseases", "diseased"]),
    ("exhaustion", &["exhausted"]),
    ("frightened", &[]),
    ("grappled", &[]),
    ("incapacitated", &[]),
    ("invisible", &[]),
    ("paralyzed", &["paralysed"]),
    ("petrified", &[]),
    ("poisoned", &["poison", "poisons"]),
    ("prone", &[]),
    ("restrained", &[]),
    ("stunned", &[]),
    ("unconscious", &["sleep", "asleep"]),
];

/// The diseases that have a name in the rules.
const DISEASES: [&str; 3] = ["cackle fever", "sewer plague", "sight rot"];

fn affliction(word: &str) -> Option<&'static str> {
    AFFLICTIONS
        .into_iter()
        .find(|(name, others)| *name == word || others.contains(&word))
        .map(|(name, _)| name)
}

/// The conditions that a text names.
fn afflictions(text: &str) -> BTreeSet<&'static str> {
    words(text)
        .iter()
        .filter_map(|word| affliction(word))
        .collect()
}

/// The conditions that the name of a status stands for.
fn named(status: &str) -> BTreeSet<&'static str> {
    let mut found = afflictions(status);
    let status = status.to_lowercase();
    if DISEASES.into_iter().any(|disease| status.contains(disease)) {
        found.insert("disease");
    }
    found
}

/// Everything that protects `entity` or hurts it more: its own boxes, then what
/// its features, the items it uses and its statuses say.
pub(super) fn derive(
    entity: &StatblockEntity,
    items: &[collect::ItemSource<'_>],
    ctx: &RulesContext<'_>,
) -> Vec<DerivedDefence> {
    let own = entity
        .body
        .defences
        .boxes()
        .into_iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .map(|(kind, text)| DerivedDefence {
            kind,
            text: text.trim().to_owned(),
            source: ContributionSource::Base,
            label: None,
        });
    own.chain(of_features(&entity.body.features, ctx))
        .chain(items.iter().flat_map(of_item))
        .chain(
            entity
                .body
                .statuses
                .iter()
                .filter(|status| !collect::is_expired(&status.duration, ctx.now))
                .flat_map(of_status),
        )
        .collect()
}

/// Adds the source to what a text grants.
fn attributed(
    grants: Vec<Grant>,
    source: ContributionSource,
    label: &str,
) -> impl Iterator<Item = DerivedDefence> {
    let label = label.to_owned();
    grants.into_iter().map(move |(kind, text)| DerivedDefence {
        kind,
        text,
        source,
        label: Some(label.clone()),
    })
}

fn of_features<'a>(
    features: &'a [FeatureEntry],
    ctx: &RulesContext<'a>,
) -> impl Iterator<Item = DerivedDefence> + 'a {
    let sections: Vec<_> = ctx
        .content
        .iter()
        .filter(|(_, entry)| {
            matches!(
                entry.kind,
                ContentKind::Race | ContentKind::Class | ContentKind::Subclass
            )
        })
        .flat_map(|(id, entry)| telling_sections(entry).map(move |section| (id, section)))
        .collect();
    features.iter().flat_map(move |feature| {
        let written = feature.text.as_deref();
        let text = written.or_else(|| {
            let name = feature_name(&feature.name);
            let mut sections = sections.iter().filter(|(id, _)| {
                let reference = feature.reference.as_ref();
                reference.is_none_or(|reference| reference == *id)
            });
            let (_, (_, text)) =
                sections.find(|(_, (title, _))| title.eq_ignore_ascii_case(name))?;
            Some(*text)
        });
        let choice = |of: &str| {
            let taken = features
                .iter()
                .find(|other| other.name.to_lowercase().starts_with(of));
            taken.map(|other| other.name.clone())
        };
        let grants = text.map(|text| {
            granted(
                text,
                &Reading {
                    of_item: false,
                    chosen: &format!("{} {}", feature.name, written.unwrap_or_default()),
                    choice: &choice,
                },
            )
        });
        attributed(
            grants.unwrap_or_default(),
            ContributionSource::Feature(feature.id),
            &feature.name,
        )
    })
}

/// The feature without the option that was taken, which stands after a colon.
fn feature_name(name: &str) -> &str {
    name.split(':').next().unwrap_or(name).trim()
}

/// The sections of an entry that say something about defences, with their
/// titles.
fn telling_sections(entry: &ContentEntry) -> impl Iterator<Item = (&str, &str)> {
    let text = entry.description.as_str();
    let heads = text.match_indices("\n#").map(|(at, _)| at + 1);
    let heads: Vec<usize> = text
        .starts_with('#')
        .then_some(0)
        .into_iter()
        .chain(heads)
        .collect();
    let ends = heads.clone().into_iter().skip(1).chain([text.len()]);
    heads.into_iter().zip(ends).filter_map(move |(start, end)| {
        let (title, body) = text[start..end].split_once('\n')?;
        let tells = ["resistance ", "immun", "vulnerab"];
        tells
            .into_iter()
            .any(|word| body.contains(word))
            .then_some((title.trim_matches(['#', ' ', '\r']), body))
    })
}

fn of_item(source: &collect::ItemSource<'_>) -> Vec<DerivedDefence> {
    let Some(item) = source.item.filter(|_| source.is_worn()) else {
        return Vec::new();
    };
    if item.requires_attunement && !source.entry.attuned {
        return Vec::new();
    }
    let grants = granted(
        &item.description,
        &Reading {
            of_item: true,
            chosen: &source.entry.notes,
            choice: &|_| None,
        },
    );
    attributed(
        grants,
        ContributionSource::Item(source.entry.id),
        source.entry.known_name(),
    )
    .collect()
}

/// What a status does: the two of the rules by their names, and whatever its
/// text says. It is there, so there is no "for 1 hour" left to ask about.
fn of_status(status: &Status) -> Vec<DerivedDefence> {
    let name = status.name.trim().to_lowercase();
    let mut grants: Vec<Grant> = match name.as_str() {
        "petrified" => vec![
            (DefenceKind::Resistance, "all damage".to_owned()),
            (DefenceKind::Immunity, "poison".to_owned()),
            (DefenceKind::Condition, "poisoned, disease".to_owned()),
        ],
        "rage" | "raging" => vec![(
            DefenceKind::Resistance,
            "bludgeoning, piercing, slashing".to_owned(),
        )],
        _ => Vec::new(),
    };
    for sentence in status.text.iter().flat_map(|text| sentences(text)) {
        grants.extend(
            phrases(sentence)
                .filter_map(|(cue, phrase)| cue.grant(&phrase))
                .flatten(),
        );
    }
    attributed(grants, ContributionSource::Status(status.id), &status.name).collect()
}

/// A box, and the text for it.
type Grant = (DefenceKind, String);

/// How to read the text of one feature or item.
struct Reading<'a> {
    /// Whether it is an item. A paragraph with a title of its own is then about
    /// a curse or about one kind of the item.
    of_item: bool,
    /// Where a person wrote the damage type that the text leaves open.
    chosen: &'a str,
    /// The option that was taken for another feature, by its lower-case name.
    choice: &'a dyn Fn(&str) -> Option<String>,
}

/// What a text gives its owner all the time. Whatever has a condition or an end,
/// such as `"for 1 hour"`, is left out.
fn granted(text: &str, reading: &Reading<'_>) -> Vec<Grant> {
    let mut grants = Vec::new();
    // Points of a list are under the condition of the line before them.
    let mut lead = false;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let point = line
            .strip_prefix(['*', '-'])
            .filter(|rest| rest.starts_with(' '));
        if point.is_none() {
            lead = is_conditional(line);
        } else if lead {
            continue;
        }
        if reading.of_item && (line.starts_with("**") || line.starts_with("__")) {
            continue;
        }
        for sentence in sentences(point.unwrap_or(line)) {
            let sentence = sentence.replace("until you choose a different one", "");
            if is_conditional(&sentence) || !words(&sentence).iter().any(|word| word == "you") {
                continue;
            }
            for (cue, phrase) in phrases(&sentence) {
                let open = open_type(&phrase, reading);
                grants.extend(
                    cue.grant(open.as_ref().unwrap_or(&phrase))
                        .into_iter()
                        .flatten(),
                );
            }
        }
    }
    grants
}

/// The damage type of a phrase such as `"one damage type"`, as far as a person
/// said which. `None` when the phrase names its types.
fn open_type(phrase: &str, reading: &Reading<'_>) -> Option<String> {
    let written = |text: &str| {
        let types: Vec<_> = words(text)
            .into_iter()
            .filter(|word| is_type(word))
            .collect();
        types.join(", ")
    };
    if let Some((_, of)) = phrase.split_once("damage type associated with your ") {
        return Some((reading.choice)(of.trim()).map_or_else(String::new, |name| written(&name)));
    }
    let open = [
        "one damage type",
        "one type of damage",
        "one of the following",
        "that damage type",
    ];
    open.iter()
        .any(|words| phrase.contains(words))
        .then(|| written(reading.chosen))
}

fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split(". ")
        .flat_map(|part| part.split('\n'))
        .map(|sentence| sentence.trim().trim_end_matches('.'))
}

/// Whether a sentence holds only sometimes. Wearing or holding the item is asked
/// of the sheet instead.
fn is_conditional(sentence: &str) -> bool {
    let words = words(sentence);
    words.iter().enumerate().any(|(at, word)| {
        let next = &words[at + 1..];
        let next = &next[..next.len().min(4)];
        let soon = |wanted: &[&str]| next.iter().any(|word| wanted.contains(&word.as_str()));
        match word.as_str() {
            "if" | "until" | "unless" | "during" | "can" | "may" | "spend" | "expend" | "hour"
            | "hours" | "minute" | "minutes" | "round" | "rounds" | "cursed" | "long" => true,
            "while" => !soon(&[
                "wear", "wearing", "worn", "hold", "holding", "wield", "wielding", "carry",
                "carrying", "attuned",
            ]),
            "when" => !soon(&["reach"]),
            _ => false,
        }
    })
}

/// The word that a phrase about defences starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    Vulnerability,
    Resistance,
    Immunity,
}

impl Cue {
    const EVERY: [(&'static str, Self); 6] = [
        ("vulnerability ", Self::Vulnerability),
        ("vulnerable ", Self::Vulnerability),
        ("resistance ", Self::Resistance),
        ("resistant ", Self::Resistance),
        ("immunity ", Self::Immunity),
        ("immune ", Self::Immunity),
    ];

    /// The boxes a phrase fills. `None` when not all of it reads.
    fn grant(self, phrase: &str) -> Option<Vec<Grant>> {
        let phrase = phrase.trim();
        let damage = |kind| {
            let (guards, unread) = read(phrase);
            // "Fire damage" is "fire" in a box, but "all damage" is not "all".
            let named = phrase.strip_suffix(" damage");
            let named = named.filter(|named| named.split(' ').next_back().is_some_and(is_type));
            let short = named.unwrap_or(phrase);
            (unread.is_empty() && !guards.is_empty()).then(|| vec![(kind, short.to_owned())])
        };
        match self {
            Self::Vulnerability => damage(DefenceKind::Vulnerability),
            Self::Resistance => damage(DefenceKind::Resistance),
            Self::Immunity => damage(DefenceKind::Immunity)
                .filter(|_| phrase.contains("damage"))
                .or_else(|| immunity(phrase)),
        }
    }
}

/// An immunity without the word damage, such as `"poison and disease"`. Poison
/// is both: the damage and the condition.
fn immunity(phrase: &str) -> Option<Vec<Grant>> {
    let fillers = [
        "the",
        "condition",
        "conditions",
        "contracting",
        "any",
        "being",
        "and",
        "or",
    ];
    let words = words(phrase);
    let all_known = words.iter().all(|word| {
        fillers.contains(&word.as_str()) || is_type(word) || affliction(word).is_some()
    });
    if !all_known {
        return None;
    }
    let types: Vec<_> = words
        .iter()
        .filter_map(|word| damage_type(word))
        .map(DamageType::as_str)
        .collect();
    let conditions = Vec::from_iter(afflictions(phrase));
    let boxes = [
        (DefenceKind::Immunity, types.join(", ")),
        (DefenceKind::Condition, conditions.join(", ")),
    ];
    let filled: Vec<_> = boxes
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .collect();
    (!filled.is_empty()).then_some(filled)
}

/// What a sentence says after `resistance to` and the like, in lower case.
fn phrases(sentence: &str) -> impl Iterator<Item = (Cue, String)> {
    let plain = sentence.to_lowercase().replace(['*', '_'], "");
    let mut found: Vec<(usize, Cue, String)> = Vec::new();
    for (word, cue) in Cue::EVERY {
        for (at, _) in plain.match_indices(word) {
            let rest = &plain[at + word.len()..];
            let Some(rest) = rest
                .strip_prefix("to ")
                .or_else(|| rest.strip_prefix("against "))
            else {
                continue;
            };
            let ends = [
                " while ",
                " and you",
                ", and you",
                " and have ",
                " and are ",
                " and immun",
                " and resist",
                " and vulner",
                ", but ",
                ", although ",
                " determined by ",
            ];
            let end = ends.iter().filter_map(|end| rest.find(end)).min();
            let phrase = rest[..end.unwrap_or(rest.len())].trim_end_matches([',', '.', ':', ' ']);
            found.push((at, cue, phrase.to_owned()));
        }
    }
    found.sort_by_key(|(at, ..)| *at);
    found.into_iter().map(|(_, cue, phrase)| (cue, phrase))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [AttackQuality; 0] = [];

    fn line(kind: DefenceKind, text: &str) -> DerivedDefence {
        DerivedDefence {
            kind,
            text: text.to_owned(),
            source: ContributionSource::Base,
            label: None,
        }
    }

    /// Whether a resistance written as `text` counts.
    fn resists(text: &str, kind: DamageType, qualities: &[AttackQuality]) -> bool {
        line(DefenceKind::Resistance, text)
            .against(Some(kind), &qualities.iter().copied().collect())
            .is_some()
    }

    /// What a text gives, as `box: text`. The damage type `cold` is chosen.
    fn gives(text: &str, of_item: bool) -> Vec<String> {
        let reading = Reading {
            of_item,
            chosen: "cold",
            choice: &|of| {
                (of == "draconic ancestry").then(|| "Draconic Ancestry: Red (fire)".to_owned())
            },
        };
        granted(text, &reading)
            .into_iter()
            .map(|(kind, text)| format!("{kind:?}: {text}"))
            .collect()
    }

    #[test]
    fn a_list_covers_its_types_and_nothing_else() {
        let text = "acid, cold; fire";
        for kind in DAMAGE_TYPES {
            let covered = matches!(kind, DamageType::Acid | DamageType::Cold | DamageType::Fire);
            assert_eq!(resists(text, kind, &NONE), covered, "{kind:?}");
        }
        assert!(line(DefenceKind::Resistance, text).unread().is_empty());
    }

    #[test]
    fn a_magical_attack_gets_through_what_is_said_of_nonmagical_ones() {
        let magical = [AttackQuality::Magical];
        for text in [
            "cold; bludgeoning, piercing, and slashing from nonmagical attacks",
            "cold, bludgeoning, piercing, and slashing damage from nonmagical weapons",
            "cold; non magical bludgeoning, piercing, and slashing (from stoneskin)",
            "cold; bludgeoning, piercing, and slashing from mundane attacks",
        ] {
            assert!(resists(text, DamageType::Slashing, &NONE), "{text}");
            assert!(!resists(text, DamageType::Slashing, &magical), "{text}");
            assert!(resists(text, DamageType::Cold, &magical), "{text}");
        }
    }

    #[test]
    fn silver_and_adamantine_get_through_where_the_text_says_so() {
        let silver = [AttackQuality::Silvered];
        let adamantine = [AttackQuality::Adamantine];
        for text in [
            "slashing from nonmagical attacks not made with silvered weapons",
            "slashing from nonmagical/nonsilver weapons",
            "slashing from nonmagical attacks that aren\u{2019}t silvered",
        ] {
            assert!(resists(text, DamageType::Slashing, &NONE), "{text}");
            assert!(!resists(text, DamageType::Slashing, &silver), "{text}");
            assert!(resists(text, DamageType::Slashing, &adamantine), "{text}");
        }
        let golem = "slashing from nonmagical attacks not made with adamantine weapons";
        assert!(!resists(golem, DamageType::Slashing, &adamantine));
        assert!(resists(golem, DamageType::Slashing, &silver));
        let odd = "slashing from nonsilvered or nonadamantine weapons";
        assert!(!resists(odd, DamageType::Slashing, &silver));
        assert!(!resists(odd, DamageType::Slashing, &adamantine));
    }

    #[test]
    fn all_damage_can_have_an_exception() {
        assert!(resists("all damage", DamageType::Force, &NONE));
        assert!(!resists(
            "all damage but force damage",
            DamageType::Force,
            &NONE
        ));
        assert!(resists("all damage except force", DamageType::Fire, &NONE));
        let untyped = line(DefenceKind::Resistance, "all damage");
        assert_eq!(
            untyped.against(None, &BTreeSet::new()),
            Some(Defence::Resistant)
        );
        assert!(resists("nonmagical damage", DamageType::Fire, &NONE));
        assert!(!resists(
            "nonmagical damage",
            DamageType::Fire,
            &[AttackQuality::Magical]
        ));
    }

    #[test]
    fn what_does_not_read_is_named_and_counts_for_nothing() {
        for text in [
            "damage from spells",
            "piercing from magic weapons wielded by good creatures",
            "slashing from silvered weapons",
            "damage",
            "all other damage",
            "all fire",
        ] {
            let line = line(DefenceKind::Vulnerability, &format!("fire;{text}"));
            assert_eq!(line.unread(), [text]);
            let slashing = Some(DamageType::Slashing);
            assert_eq!(line.against(slashing, &BTreeSet::new()), None, "{text}");
            let fire = Some(DamageType::Fire);
            assert_eq!(
                line.against(fire, &BTreeSet::new()),
                Some(Defence::Vulnerable)
            );
        }
        assert!(
            line(DefenceKind::Condition, "damage from spells")
                .unread()
                .is_empty()
        );
        assert!(
            line(DefenceKind::Immunity, "fire; charmed, poisoned")
                .unread()
                .is_empty()
        );
    }

    #[test]
    fn a_condition_immunity_is_about_statuses_and_not_about_damage() {
        let undead = line(
            DefenceKind::Condition,
            "charmed, exhaustion, poisoned, disease",
        );

        assert!(undead.wards_off("Poisoned"));
        assert!(undead.wards_off("poison (dagger)"));
        assert!(undead.wards_off("Exhaustion"));
        assert!(undead.wards_off("Cackle Fever"));
        assert!(!undead.wards_off("Prone"));
        assert!(!undead.wards_off("Bless"));
        assert_eq!(
            undead.against(Some(DamageType::Poison), &BTreeSet::new()),
            None
        );
        assert!(!line(DefenceKind::Immunity, "poison").wards_off("Poisoned"));
    }

    #[test]
    fn a_text_gives_what_always_holds() {
        let cases: [(&str, &[&str]); 8] = [
            ("You have resistance to fire damage.", &["Resistance: fire"]),
            (
                "You have advantage on saving throws against poison, and you have resistance \
                 against poison damage.",
                &["Resistance: poison"],
            ),
            (
                "At 10th level, your mastery makes you immune to disease and poison.",
                &["Immunity: poison", "Condition: disease, poisoned"],
            ),
            (
                "When you reach 10th level, you can't be charmed or frightened by elementals or \
                 fey, and you are immune to poison and disease.",
                &["Immunity: poison", "Condition: disease, poisoned"],
            ),
            (
                "You have resistance to the damage type associated with your draconic ancestry.",
                &["Resistance: fire"],
            ),
            (
                "Choose one damage type. You gain resistance to that damage type until you choose \
                 a different one with this feature.",
                &["Resistance: cold"],
            ),
            (
                "You have resistance to damage from ranged weapon attacks.",
                &[],
            ),
            ("You are immune to magic that reads thoughts.", &[]),
        ];
        for (text, expected) in cases {
            assert_eq!(gives(text, false), expected, "{text}");
        }
    }

    #[test]
    fn a_text_does_not_give_what_holds_only_sometimes() {
        for text in [
            "When you drink this potion, you gain resistance to fire damage for 1 hour.",
            "During that time, you also have resistance to all damage but force damage.",
            "As long as the helm has at least one ruby, you have resistance to fire damage.",
            "While cursed, you have vulnerability to slashing damage.",
            "While raging, you gain these benefits:\n\n* You have resistance to slashing damage.",
            "In addition, the weapon ignores resistance to slashing damage.",
            "The stone has resistance to all damage.",
            "You can use an action to make yourself immune to nonmagical damage.",
        ] {
            assert!(gives(text, true).is_empty(), "{text}");
        }
    }

    #[test]
    fn an_item_gives_it_to_whoever_wears_it() {
        let cases: [(&str, &[&str]); 5] = [
            (
                "While you wear them, you gain these benefits:\n\n* You have resistance to cold \
                 damage.\n* You ignore ice.",
                &["Resistance: cold"],
            ),
            (
                "You are immune to the poisoned condition and have immunity to poison damage.",
                &["Condition: poisoned", "Immunity: poison"],
            ),
            (
                "You are immune to contracting any disease while you wear this pendant.",
                &["Condition: disease"],
            ),
            (
                "You have resistance to one type of damage while you wear this armor.",
                &["Resistance: cold"],
            ),
            ("**Curse.** You have vulnerability to fire damage.", &[]),
        ];
        for (text, expected) in cases {
            assert_eq!(gives(text, true), expected, "{text}");
        }
    }

    #[test]
    fn a_choice_that_nobody_wrote_down_gives_nothing() {
        let reading = Reading {
            of_item: true,
            chosen: "",
            choice: &|_| None,
        };

        assert!(granted("You have resistance to one damage type.", &reading).is_empty());
        let ancestry = "You have resistance to the damage type associated with your ancestry.";
        assert!(granted(ancestry, &reading).is_empty());
    }
}
