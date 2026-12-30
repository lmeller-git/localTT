//! What protects a creature from damage and conditions, and what an attack is
//! made of.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The four boxes of a stat block about damage and conditions.
///
/// They are text as a book prints it, such as `"cold; bludgeoning, piercing,
/// and slashing from nonmagical attacks"`. The engine reads them; what it cannot
/// read stays for people.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Defences {
    /// Damage that hurts twice as much.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vulnerabilities: String,
    /// Damage that hurts half as much.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub resistances: String,
    /// Damage that does not hurt.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub immunities: String,
    /// Conditions that do nothing, and `"disease"`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub conditions: String,
}

impl Defences {
    /// Whether nothing is written.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.boxes().into_iter().all(|(_, text)| text.is_empty())
    }

    /// Every box with its text, in the order of a stat block.
    #[must_use]
    #[inline]
    pub fn boxes(&self) -> [(DefenceKind, &str); 4] {
        DefenceKind::EVERY.map(|kind| (kind, self.text(kind)))
    }

    /// The text of one box.
    #[must_use]
    #[inline]
    pub fn text(&self, kind: DefenceKind) -> &str {
        match kind {
            DefenceKind::Vulnerability => &self.vulnerabilities,
            DefenceKind::Resistance => &self.resistances,
            DefenceKind::Immunity => &self.immunities,
            DefenceKind::Condition => &self.conditions,
        }
    }

    /// The text of one box, to write it.
    #[inline]
    pub fn text_mut(&mut self, kind: DefenceKind) -> &mut String {
        match kind {
            DefenceKind::Vulnerability => &mut self.vulnerabilities,
            DefenceKind::Resistance => &mut self.resistances,
            DefenceKind::Immunity => &mut self.immunities,
            DefenceKind::Condition => &mut self.conditions,
        }
    }
}

/// One of the boxes of [`Defences`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefenceKind {
    /// Damage vulnerabilities.
    Vulnerability,
    /// Damage resistances.
    Resistance,
    /// Damage immunities.
    Immunity,
    /// Condition immunities.
    Condition,
}

impl DefenceKind {
    /// Every box, in the order of a stat block.
    pub const EVERY: [Self; 4] = [
        Self::Vulnerability,
        Self::Resistance,
        Self::Immunity,
        Self::Condition,
    ];

    /// The label of the box, as a stat block prints it.
    #[must_use]
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Vulnerability => "Damage vulnerabilities",
            Self::Resistance => "Damage resistances",
            Self::Immunity => "Damage immunities",
            Self::Condition => "Condition immunities",
        }
    }
}

/// What a creature has against damage of one type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Defence {
    /// It takes nothing.
    Immune,
    /// It takes half, rounded down.
    Resistant,
    /// It takes twice as much.
    Vulnerable,
}

impl Defence {
    /// Every defence, from the least damage to the most.
    pub const EVERY: [Self; 3] = [Self::Immune, Self::Resistant, Self::Vulnerable];

    /// What is left of `damage`. A resistance counts before a vulnerability, and
    /// each of them once.
    #[must_use]
    #[inline]
    pub fn apply(defences: &BTreeSet<Self>, damage: i32) -> i32 {
        defences.iter().fold(damage, |left, defence| match defence {
            Self::Immune => 0,
            Self::Resistant => left / 2,
            Self::Vulnerable => left.saturating_mul(2),
        })
    }
}

/// What an attack or a spell is, beyond the damage it deals.
///
/// Many creatures resist a weapon only while it is none of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackQuality {
    /// It counts as magical.
    Magical,
    /// The weapon is silvered.
    Silvered,
    /// The weapon is made of adamantine.
    Adamantine,
}

impl AttackQuality {
    /// Every quality.
    pub const EVERY: [Self; 3] = [Self::Magical, Self::Silvered, Self::Adamantine];

    /// The word for it, as it is written to files, such as `silvered`.
    #[must_use]
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Magical => "magical",
            Self::Silvered => "silvered",
            Self::Adamantine => "adamantine",
        }
    }

    /// The qualities that a text names, such as `"1d8+3 slashing (magical)"`.
    /// `nonmagical` names none.
    #[must_use]
    #[inline]
    pub fn named_in(text: &str) -> BTreeSet<Self> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|word| {
                let is = |known: &str| word.eq_ignore_ascii_case(known);
                Self::EVERY
                    .into_iter()
                    .find(|quality| is(quality.as_str()))
                    .or_else(|| is("magic").then_some(Self::Magical))
                    .or_else(|| is("silver").then_some(Self::Silvered))
            })
            .collect()
    }
}

/// The damage that arrives, from the total of each damage type and what the
/// creature has against it.
///
/// A save that halves comes first, as in the book. Types without a defence are
/// halved together, and every other one is rounded for itself.
#[must_use]
#[inline]
pub fn damage_taken<'a>(
    parts: impl IntoIterator<Item = (i32, Option<&'a BTreeSet<Defence>>)>,
    halved: bool,
) -> i32 {
    let arrives = |damage: i32| if halved { damage / 2 } else { damage };
    let mut bare = 0_i32;
    let mut defended = 0_i32;
    for (total, defences) in parts {
        match defences.filter(|defences| !defences.is_empty()) {
            Some(defences) => {
                let taken = Defence::apply(defences, arrives(total));
                defended = defended.saturating_add(taken);
            }
            None => bare = bare.saturating_add(total),
        }
    }
    defended.saturating_add(arrives(bare))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boxes_come_in_the_order_of_a_stat_block() {
        let mut defences = Defences::default();
        assert!(defences.is_empty());

        for kind in DefenceKind::EVERY {
            defences.text_mut(kind).push_str(kind.label());
        }

        assert!(!defences.is_empty());
        assert_eq!(defences.resistances, "Damage resistances");
        assert_eq!(
            defences.boxes().map(|(kind, text)| (kind.label(), text)),
            DefenceKind::EVERY.map(|kind| (kind.label(), kind.label()))
        );
    }

    #[test]
    fn empty_boxes_are_not_written() {
        let defences = Defences {
            conditions: "poisoned".to_owned(),
            ..Defences::default()
        };

        let written = serde_json::to_string(&defences).expect("it serializes");

        assert_eq!(written, r#"{"conditions":"poisoned"}"#);
        assert_eq!(
            serde_json::from_str::<Defences>(&written).ok(),
            Some(defences)
        );
    }

    #[test]
    fn a_resistance_counts_before_a_vulnerability_and_an_immunity_beats_both() {
        let after = |defences: &[Defence]| Defence::apply(&defences.iter().copied().collect(), 25);

        assert_eq!(after(&[]), 25);
        assert_eq!(after(&[Defence::Resistant, Defence::Resistant]), 12);
        assert_eq!(after(&[Defence::Vulnerable]), 50);
        assert_eq!(after(&[Defence::Vulnerable, Defence::Resistant]), 24);
        assert_eq!(after(&Defence::EVERY), 0);
    }

    #[test]
    fn a_save_halves_first_and_what_is_not_defended_together() {
        let resistant = BTreeSet::from([Defence::Resistant]);
        let none = BTreeSet::new();
        let parts = [(9, Some(&resistant)), (5, None), (4, Some(&none))];

        assert_eq!(damage_taken(parts, false), 4 + 9);
        assert_eq!(damage_taken(parts, true), 2 + 4);
        assert_eq!(damage_taken([], true), 0);
    }

    #[test]
    fn a_text_names_its_qualities() {
        let named = |text| Vec::from_iter(AttackQuality::named_in(text));

        assert_eq!(named("2d6 slashing (Magical)"), [AttackQuality::Magical]);
        assert_eq!(
            named("silver-tipped, adamantine"),
            [AttackQuality::Silvered, AttackQuality::Adamantine]
        );
        assert!(named("nonmagical iron").is_empty());
        for quality in AttackQuality::EVERY {
            let wire = serde_json::to_value(quality).expect("it serializes");
            assert_eq!(wire, quality.as_str());
        }
    }
}
