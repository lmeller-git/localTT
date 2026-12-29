//! Reading what the levels of a class bring, for the converter and for packs.

use localtt_engine::content::{ClassFeature, ClassFeatureKind};

/// Ability score increases go by this name in every 2014 class table.
pub(crate) const ABILITY_SCORES: &str = "ability score improvement";

/// The highest level of a class.
pub(crate) const MAX_LEVEL: u8 = 20;

/// Sorts the names a class table prints into features, improvements and
/// choices.
///
/// `rows` are level and name in level order. `text` is the class description:
/// a feature takes the spelling of its heading there, so that its text can be
/// found, since tables shorten some names.
pub(crate) fn class_features<'a>(
    rows: impl IntoIterator<Item = (u8, &'a str)>,
    text: &str,
) -> Vec<ClassFeature> {
    let headings = headings(text);
    let rows: Vec<(u8, &str, &str)> = rows
        .into_iter()
        .map(|(level, printed)| {
            let printed = printed.trim();
            let name = printed.split('(').next().unwrap_or_default().trim();
            (level, printed, name)
        })
        .filter(|(_, _, name)| !name.is_empty() && *name != "-")
        .collect();
    let mut features: Vec<ClassFeature> = Vec::with_capacity(rows.len());
    for &(level, printed, name) in &rows {
        let lower = name.to_lowercase();
        // "Primal Path" is a choice when later rows say "Primal Path feature",
        // or only "Path feature".
        let chosen = rows.iter().any(|(_, _, other)| {
            other
                .to_lowercase()
                .strip_suffix(" feature")
                .is_some_and(|choice| lower.ends_with(choice))
        });
        let kind = if lower == ABILITY_SCORES {
            ClassFeatureKind::AbilityScores
        } else if chosen || lower.ends_with(" feature") {
            ClassFeatureKind::Subclass
        } else if lower.ends_with(" improvement") || lower.ends_with(" improvements") {
            ClassFeatureKind::Improvement
        } else {
            ClassFeatureKind::Feature
        };
        let heading = headings
            .iter()
            .find(|heading| heading.eq_ignore_ascii_case(name))
            .or_else(|| {
                headings
                    .iter()
                    .find(|heading| heading.to_lowercase().starts_with(&lower))
            });
        let title = heading.map_or(name, |heading| heading);
        let again = features.iter().any(|earlier| {
            earlier.kind == ClassFeatureKind::Feature && earlier.name.eq_ignore_ascii_case(title)
        });
        let (name, kind) = match kind {
            ClassFeatureKind::Feature if again => (printed, ClassFeatureKind::Improvement),
            ClassFeatureKind::Feature => (title, kind),
            _ => (printed, kind),
        };
        features.push(ClassFeature {
            level,
            name: name.to_owned(),
            kind,
        });
    }
    features
}

/// Reads the features of a subclass from its text, which has one heading for
/// each and names the level under it, as in `Starting at 7th level`.
///
/// One that names no level comes with the choice of the subclass, at `first`.
#[cfg(feature = "convert")]
pub(crate) fn subclass_features(text: &str, first: u8) -> Vec<ClassFeature> {
    let mut features: Vec<ClassFeature> = Vec::new();
    let mut section: Option<(&str, String)> = None;
    let mut close = |section: &mut Option<(&str, String)>| {
        if let Some((name, body)) = section.take() {
            features.push(ClassFeature {
                level: named_level(&body).unwrap_or(first),
                name: name.to_owned(),
                kind: ClassFeatureKind::Feature,
            });
        }
    };
    for line in text.lines() {
        if line.starts_with('#') {
            close(&mut section);
            section = Some((line.trim_start_matches('#').trim(), String::new()));
        } else if let Some((_, body)) = &mut section {
            body.push_str(line);
            body.push('\n');
        }
    }
    close(&mut section);
    features.sort_by_key(|feature| feature.level);
    features
}

/// The first level a text names, such as 3 in `At 3rd, 5th and 7th level`.
#[cfg(feature = "convert")]
pub(crate) fn named_level(text: &str) -> Option<u8> {
    let mut first = None;
    for word in text.split_whitespace() {
        let word = word.trim_matches(|sign: char| !sign.is_alphanumeric());
        if let Some(level) = ordinal(word) {
            first = first.or(Some(level));
        } else if first.is_some() && word == "level" {
            return first;
        } else if word != "and" {
            first = None;
        }
    }
    None
}

/// The number in `1st`, `2nd` or `11th`, as far as it is a level.
#[cfg(feature = "convert")]
fn ordinal(word: &str) -> Option<u8> {
    let digits = ["st", "nd", "rd", "th"]
        .into_iter()
        .find_map(|ending| word.strip_suffix(ending))?;
    digits
        .parse()
        .ok()
        .filter(|level| (1..=MAX_LEVEL).contains(level))
}

/// The headings of a Markdown text, without their marks.
fn headings(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with('#'))
        .map(|line| line.trim_start_matches('#').trim())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "convert")]
    #[test]
    fn subclass_features_take_the_level_from_their_text() {
        let text = "A path.\n\n##### Tenets\n\nBe kind.\n\n\
                    ##### Survivor\n\nAt 18th level, you use a 5th level slot.\n\n\
                    ##### Circle Spells\n\nOf the 2nd kind. At 5th, 7th, and 9th level you gain spells.\n\n\
                    | 3rd | bless |\n\n\
                    ##### Far Off\n\nAt 30th level.";

        let features = subclass_features(text, 3);

        let seen: Vec<_> = features
            .iter()
            .map(|feature| (feature.level, feature.name.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (3, "Tenets"),
                (3, "Far Off"),
                (5, "Circle Spells"),
                (18, "Survivor"),
            ]
        );
    }

    #[test]
    fn rows_sort_into_features_improvements_and_choices() {
        let text = "### Rage\n\nx\n\n### Relentless Rage\n\n### Primal Path\n";
        let rows = [
            (1, "Rage"),
            (2, "-"),
            (3, "Primal Path"),
            (4, "Ability Score Improvement"),
            (5, "Fast Feet (10 ft)"),
            (6, "Path feature"),
            (9, "Fast Feet (20 ft)"),
            (11, "Relentless"),
            (18, "Rage improvements"),
        ];

        let features = class_features(rows, text);

        let seen: Vec<_> = features
            .iter()
            .map(|feature| (feature.level, feature.name.as_str(), feature.kind))
            .collect();
        assert_eq!(
            seen,
            [
                (1, "Rage", ClassFeatureKind::Feature),
                (3, "Primal Path", ClassFeatureKind::Subclass),
                (
                    4,
                    "Ability Score Improvement",
                    ClassFeatureKind::AbilityScores
                ),
                (5, "Fast Feet", ClassFeatureKind::Feature),
                (6, "Path feature", ClassFeatureKind::Subclass),
                (9, "Fast Feet (20 ft)", ClassFeatureKind::Improvement),
                (11, "Relentless Rage", ClassFeatureKind::Feature),
                (18, "Rage improvements", ClassFeatureKind::Improvement),
            ]
        );
    }
}
