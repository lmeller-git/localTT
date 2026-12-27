//! What class lines put on a sheet besides numbers: features and saves.

use std::collections::BTreeMap;

use localtt_core::types::{
    ClassLevel,
    Ext,
    FeatureCategory,
    FeatureEntry,
    FeatureEntryId,
    RefId,
    StatblockBody,
};

use super::tables::{class_data, subclass_data};
use crate::content::{ClassFeatureKind, ContentEntry};

/// A feature that a class line grants, from its class or its subclass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Granted<'a> {
    /// The class or subclass.
    source: &'a RefId,
    name: &'a str,
}

impl Granted<'_> {
    /// Whether `entry` is this feature as it was put on the sheet, with nothing
    /// written or attached since.
    fn untouched(&self, entry: &FeatureEntry) -> bool {
        entry.reference.as_ref() == Some(self.source)
            && entry.name == self.name
            && entry.text.is_none()
            && entry.resource_id.is_none()
            && entry.modifiers.is_empty()
            && entry.ext.is_empty()
    }

    fn entry(&self, id: FeatureEntryId) -> FeatureEntry {
        FeatureEntry {
            id,
            category: FeatureCategory::Class,
            name: self.name.to_owned(),
            reference: Some(self.source.clone()),
            text: None,
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        }
    }
}

/// The features `lines` grant, line by line: those of the class in level order,
/// then those of its subclass.
///
/// The choice of a subclass, better ability scores and improvements of an
/// earlier feature are left out: the first two are choices, and the last is
/// part of a feature that is there already.
fn granted<'a>(
    lines: &[ClassLevel],
    content: &'a BTreeMap<RefId, ContentEntry>,
) -> Vec<Granted<'a>> {
    lines
        .iter()
        .flat_map(|line| {
            let class = class_data(&line.class, content)
                .ok()
                .map(|(id, data)| (line.level, id, &data.features));
            let subclass =
                subclass_data(line, content).map(|(id, data)| (line.level, id, &data.features));
            class.into_iter().chain(subclass)
        })
        .flat_map(|(level, source, features)| {
            features
                .iter()
                .filter(move |feature| {
                    feature.kind == ClassFeatureKind::Feature && i32::from(feature.level) <= level
                })
                .map(move |feature| Granted {
                    source,
                    name: &feature.name,
                })
        })
        .collect()
}

/// Brings the features of a sheet in line with a change of its class lines
/// from `before` to those in `body`.
///
/// Only the difference counts: a feature that was removed by hand does not come
/// back with the next level. One that is no longer granted goes, unless someone
/// has written on it. A name that is on the sheet already is not added again,
/// which also covers a feature that two classes share. `new_id` names the
/// entries that are added.
pub(crate) fn follow_class_features(
    before: &[ClassLevel],
    content_before: &BTreeMap<RefId, ContentEntry>,
    body: &mut StatblockBody,
    content_after: &BTreeMap<RefId, ContentEntry>,
    new_id: &mut dyn FnMut() -> FeatureEntryId,
) {
    let old = granted(before, content_before);
    let new = granted(&body.levels, content_after);
    let mut dropped = Vec::new();
    body.features.retain(|entry| {
        let gone = old
            .iter()
            .any(|granted| granted.untouched(entry) && !new.contains(granted));
        if gone {
            dropped.push(entry.name.clone());
        }
        !gone
    });
    for granted in new {
        let known = old.contains(&granted) && !dropped.iter().any(|name| name == granted.name);
        let named = body
            .features
            .iter()
            .any(|entry| entry.name.trim().eq_ignore_ascii_case(granted.name));
        if !known && !named {
            body.features.push(granted.entry(new_id()));
        }
    }
}

/// Fills what the class lines of a new sheet decide and the draft leaves open:
/// the features, and the saving throws of the first class.
///
/// A draft that lists any feature, or any save, is taken as it is.
pub(crate) fn fill_from_classes(
    body: &mut StatblockBody,
    content: &BTreeMap<RefId, ContentEntry>,
    new_id: &mut dyn FnMut() -> FeatureEntryId,
) {
    if body.features.is_empty() {
        follow_class_features(&[], content, body, content, new_id);
    }
    if body.proficiencies.saves.is_empty()
        && let Some(first) = body.levels.first()
        && let Ok((_, class)) = class_data(&first.class, content)
    {
        body.proficiencies.saves = class.saves.iter().copied().collect();
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{Abilities, Ability, ClassLevelId, RefOrText},
    };

    use super::*;
    use crate::content::test_classes;

    fn line(class: &str, level: i32) -> ClassLevel {
        ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text(class.to_owned()),
            level,
            subclass: None,
            hit_die: None,
            caster: None,
        }
    }

    fn sheet(lines: Vec<ClassLevel>) -> StatblockBody {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(10, 10);
        let mut body = builder.build().expect("abilities and hp are set");
        body.levels = lines;
        fill_from_classes(
            &mut body,
            &test_classes::entries(),
            &mut FeatureEntryId::new,
        );
        body
    }

    fn change(body: &mut StatblockBody, lines: Vec<ClassLevel>) {
        let content = test_classes::entries();
        let before = std::mem::replace(&mut body.levels, lines);
        follow_class_features(&before, &content, body, &content, &mut FeatureEntryId::new);
    }

    fn names(body: &StatblockBody) -> Vec<&str> {
        body.features
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    #[test]
    fn a_new_sheet_gets_the_features_up_to_its_level_and_the_first_saves() {
        let body = sheet(vec![line("fighter", 4), line("Ranger", 1)]);

        assert_eq!(
            names(&body),
            ["Second Wind", "Action Surge", "Natural Explorer"]
        );
        assert!(body.features.iter().all(|entry| {
            entry.category == FeatureCategory::Class && entry.reference.is_some()
        }));
        assert_eq!(
            body.proficiencies.saves.into_iter().collect::<Vec<_>>(),
            [Ability::Wisdom]
        );
        assert!(sheet(vec![line("Gunslinger", 3)]).features.is_empty());
    }

    #[test]
    fn a_draft_with_its_own_features_and_saves_is_kept() {
        let mut body = sheet(vec![line("Fighter", 1)]);
        body.features.truncate(1);
        body.proficiencies.saves = [Ability::Strength].into();
        body.levels = vec![line("Fighter", 5)];
        let draft = body.clone();

        fill_from_classes(
            &mut body,
            &test_classes::entries(),
            &mut FeatureEntryId::new,
        );

        assert_eq!(body, draft);
    }

    #[test]
    fn levels_bring_features_and_a_corrected_level_takes_them_back() {
        let mut body = sheet(vec![line("Fighter", 1)]);

        change(&mut body, vec![line("Fighter", 5)]);
        assert_eq!(
            names(&body),
            ["Second Wind", "Action Surge", "Extra Attack"]
        );

        change(&mut body, vec![line("Fighter", 2)]);
        assert_eq!(names(&body), ["Second Wind", "Action Surge"]);
    }

    #[test]
    fn a_subclass_brings_its_features_and_takes_them_along() {
        let champion = |level| ClassLevel {
            subclass: Some(RefOrText::Text("champion".to_owned())),
            ..line("Fighter", level)
        };
        let mut body = sheet(vec![line("Fighter", 3)]);
        assert_eq!(names(&body), ["Second Wind", "Action Surge"]);

        change(&mut body, vec![champion(7)]);
        assert_eq!(
            names(&body),
            [
                "Second Wind",
                "Action Surge",
                "Extra Attack",
                "Improved Critical",
                "Remarkable Athlete"
            ]
        );
        let source = body.features[3].reference.as_ref().map(ToString::to_string);
        assert_eq!(source.as_deref(), Some("test:subclass/champion"));

        change(&mut body, vec![line("Fighter", 7)]);
        assert_eq!(
            names(&body),
            ["Second Wind", "Action Surge", "Extra Attack"]
        );
    }

    #[test]
    fn what_a_person_did_to_a_feature_stays() {
        let mut body = sheet(vec![line("Fighter", 2)]);
        body.features.remove(0);
        body.features[0].text = Some("spent".to_owned());

        change(&mut body, vec![line("Fighter", 5)]);
        assert_eq!(
            names(&body),
            ["Action Surge", "Extra Attack"],
            "a removed feature does not return"
        );

        change(&mut body, vec![line("Fighter", 1)]);
        assert_eq!(names(&body), ["Action Surge"], "a written one is kept");
    }

    #[test]
    fn a_feature_two_classes_share_is_listed_once_and_outlives_either() {
        let mut body = sheet(vec![line("Fighter", 5), line("Ranger", 5)]);
        let shared = |body: &StatblockBody| {
            names(body)
                .iter()
                .filter(|name| **name == "Extra Attack")
                .count()
        };
        assert_eq!(shared(&body), 1);

        change(&mut body, vec![line("Ranger", 5)]);

        assert_eq!(shared(&body), 1);
        assert_eq!(names(&body), ["Natural Explorer", "Extra Attack"]);
    }
}
