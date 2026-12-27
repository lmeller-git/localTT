//! Reading what the levels of a class bring, for the converter and for packs.

use localtt_engine::content::{ClassFeature, ClassFeatureKind};

/// Ability score increases go by this name in every 2014 class table.
const ABILITY_SCORES: &str = "ability score improvement";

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
