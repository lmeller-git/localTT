//! What the classes on a sheet let the player choose, and what of it is there.
//!
//! A sheet has no box for "which fighting style", so a choice is found by its
//! name among the features: in an entry of its own, or in the text of the
//! feature it belongs to.

use std::collections::BTreeMap;

use localtt_core::types::{
    Ability,
    CasterProgression,
    ClassLevel,
    FeatureEntry,
    KnownStat,
    RefId,
    StatblockBody,
};

use super::{
    DerivedSheet,
    stat_value,
    tables::{class_data, highest_spell_level, subclass_data},
};
use crate::content::{
    ChoiceOption,
    ClassChoice,
    ClassChoiceKind,
    ClassFeatureKind,
    ClassSpellcasting,
    ContentEntry,
    count_at,
};

/// A choice of named options that the classes on a sheet give.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionPool {
    /// The feature it belongs to, such as `Fighting Style`.
    pub feature: String,
    /// The class or subclass whose text describes the options.
    pub source: RefId,
    /// How many the class levels give in all.
    pub total: usize,
    /// Those on the sheet.
    pub chosen: Vec<String>,
    /// The others that the class levels allow.
    pub open: Vec<ChoiceOption>,
}

impl OptionPool {
    /// How many are still to choose.
    #[must_use]
    #[inline]
    pub fn missing(&self) -> usize {
        self.total.saturating_sub(self.chosen.len())
    }
}

/// How many spells one class line has in all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellTotals {
    /// The spellcasting ability.
    pub ability: Ability,
    /// Cantrips.
    pub cantrips: usize,
    /// Spells it knows; `None` for a class that prepares them.
    pub known: Option<usize>,
    /// Spells it has written into its book by itself; `None` without a book.
    pub spellbook: Option<usize>,
    /// Spells it can prepare; `None` for a class that knows them.
    pub prepared: Option<usize>,
    /// How many of them may come from the list of another class.
    pub any_class: usize,
    /// Names of the spells that its subclass has always prepared, beyond the
    /// others.
    pub always: Vec<String>,
    /// The highest spell level it can take; 0 before it has any.
    pub highest_level: u8,
}

/// The choices of named options on a sheet, in the order of its class lines.
///
/// Two classes that give the same choice share one pool, because nobody can
/// take the same option twice. A subclass without options of its own gives one
/// more from the class.
pub(crate) fn option_pools(
    body: &StatblockBody,
    content: &BTreeMap<RefId, ContentEntry>,
) -> Vec<OptionPool> {
    let mut pools: Vec<(OptionPool, Vec<&ChoiceOption>)> = Vec::new();
    for line in &body.levels {
        for (source, choice) in choices(line, content) {
            let count = choice.count_at(line.level);
            if choice.kind != ClassChoiceKind::Option || count == 0 {
                continue;
            }
            let at = pools
                .iter()
                .position(|(pool, _)| pool.feature == choice.feature)
                .unwrap_or_else(|| {
                    let pool = OptionPool {
                        feature: choice.feature.clone(),
                        source: source.clone(),
                        total: 0,
                        chosen: Vec::new(),
                        open: Vec::new(),
                    };
                    pools.push((pool, Vec::new()));
                    pools.len() - 1
                });
            let (pool, all) = &mut pools[at];
            pool.total += count;
            for option in &choice.from {
                all.push(option);
                let allowed = option
                    .level
                    .is_none_or(|level| i32::from(level) <= line.level);
                if allowed && pool.open.iter().all(|known| known.name != option.name) {
                    pool.open.push(option.clone());
                }
            }
        }
    }
    pools
        .into_iter()
        .map(|(mut pool, all)| {
            pool.chosen = chosen(&pool.feature, &all, &body.features);
            let chosen = &pool.chosen;
            pool.open
                .retain(|option| !chosen.iter().any(|name| same(name, &option.name)));
            pool
        })
        .collect()
}

/// How many of a `kind` the class and the subclass of a line give in all.
pub(crate) fn given(
    line: &ClassLevel,
    content: &BTreeMap<RefId, ContentEntry>,
    kind: ClassChoiceKind,
) -> usize {
    choices(line, content)
        .filter(|(_, choice)| choice.kind == kind)
        .map(|(_, choice)| choice.count_at(line.level))
        .sum()
}

/// What the class calls the choice of a subclass, when the line has the level
/// for it and none is chosen.
pub(crate) fn open_subclass<'a>(
    line: &ClassLevel,
    content: &'a BTreeMap<RefId, ContentEntry>,
) -> Option<&'a str> {
    if line.subclass.is_some() {
        return None;
    }
    let (_, data) = class_data(&line.class, content).ok()?;
    data.features
        .iter()
        .find(|feature| feature.kind == ClassFeatureKind::Subclass)
        .filter(|feature| i32::from(feature.level) <= line.level)
        .map(|feature| feature.name.as_str())
}

/// How many spells the class of a line has; `None` when it casts none.
pub(crate) fn spell_totals(
    line: &ClassLevel,
    body: &StatblockBody,
    content: &BTreeMap<RefId, ContentEntry>,
    sheet: &DerivedSheet,
) -> Option<SpellTotals> {
    let (_, class) = class_data(&line.class, content).ok()?;
    let casting = class.spellcasting.as_ref()?;
    let more = |kind| given(line, content, kind);
    let knows = !casting.spells.is_empty();
    let slots = highest_spell_level(casting.progression, line.level);
    // Pact slots stop at level 5, and each spell beyond is one level higher.
    let beyond = if casting.progression == CasterProgression::Pact {
        let own = class.choices.iter();
        own.filter(|choice| choice.kind == ClassChoiceKind::Spell)
            .map(|choice| choice.count_at(line.level))
            .sum()
    } else {
        0
    };
    Some(SpellTotals {
        ability: casting.ability,
        cantrips: count_at(&casting.cantrips, line.level) + more(ClassChoiceKind::Cantrip),
        known: knows.then(|| count_at(&casting.spells, line.level) + more(ClassChoiceKind::Spell)),
        spellbook: (!casting.spellbook.is_empty())
            .then(|| count_at(&casting.spellbook, line.level)),
        prepared: (!knows)
            .then(|| prepared_spells(line.level, casting, sheet) + more(ClassChoiceKind::Spell)),
        any_class: more(ClassChoiceKind::AnyClass),
        always: always_prepared(line, body, content),
        highest_level: slots
            .saturating_add(u8::try_from(beyond).unwrap_or(u8::MAX))
            .min(9),
    })
}

/// How many spells a class that prepares them can have ready.
fn prepared_spells(level: i32, casting: &ClassSpellcasting, sheet: &DerivedSheet) -> usize {
    let levels = match casting.progression {
        CasterProgression::Full | CasterProgression::Pact => level,
        CasterProgression::Half => level / 2,
        CasterProgression::Third => level / 3,
    };
    // A half caster has no spells at level 1, and any caster has at least one.
    if levels <= 0 {
        return 0;
    }
    let modifier = stat_value(sheet, KnownStat::AbilityModifier(casting.ability));
    usize::try_from(levels.saturating_add(modifier))
        .unwrap_or(0)
        .max(1)
}

/// The spells that the subclass of a line has always prepared at its level.
/// Those that hang on an option count once it is chosen.
fn always_prepared(
    line: &ClassLevel,
    body: &StatblockBody,
    content: &BTreeMap<RefId, ContentEntry>,
) -> Vec<String> {
    let Some((_, subclass)) = subclass_data(line, content) else {
        return Vec::new();
    };
    let options: Vec<String> = subclass
        .choices
        .iter()
        .filter(|choice| choice.kind == ClassChoiceKind::Option)
        .flat_map(|choice| {
            let from: Vec<&ChoiceOption> = choice.from.iter().collect();
            chosen(&choice.feature, &from, &body.features)
        })
        .collect();
    subclass
        .spells
        .iter()
        .filter(|spells| i32::from(spells.level) <= line.level)
        .filter(|spells| {
            let option = spells.option.as_deref();
            option.is_none_or(|option| options.iter().any(|name| same(name, option)))
        })
        .flat_map(|spells| spells.spells.iter().cloned())
        .collect()
}

/// The choices of the class and the subclass of a line, with where they come
/// from.
fn choices<'a>(
    line: &ClassLevel,
    content: &'a BTreeMap<RefId, ContentEntry>,
) -> impl Iterator<Item = (&'a RefId, &'a ClassChoice)> {
    let class = class_data(&line.class, content)
        .ok()
        .map(|(id, data)| (id, &data.choices));
    let subclass = subclass_data(line, content).map(|(id, data)| (id, &data.choices));
    class
        .into_iter()
        .chain(subclass)
        .flat_map(|(id, choices)| choices.iter().map(move |choice| (id, choice)))
}

/// The options of `feature` that the entries name.
///
/// An option counts as an entry of its own, or in the name or text of an entry
/// that also names the feature. One that nobody listed, such as a style from
/// another book, counts when it follows the name of the feature.
fn chosen(feature: &str, options: &[&ChoiceOption], entries: &[FeatureEntry]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !found.iter().any(|known| same(known, name)) {
            found.push(name.to_owned());
        }
    };
    for entry in entries {
        if let Some(option) = options
            .iter()
            .find(|option| same(&option.name, &entry.name))
        {
            add(&option.name);
            continue;
        }
        let text = entry.text.as_deref().unwrap_or_default().trim();
        let whole = format!("{}\n{text}", entry.name);
        if !mentions(&whole, feature) {
            continue;
        }
        let mut named = false;
        for option in options
            .iter()
            .filter(|option| mentions(&whole, &option.name))
        {
            named = true;
            add(&option.name);
        }
        if named {
            continue;
        }
        match after(&entry.name, feature) {
            Some("") => text.lines().next().into_iter().for_each(&mut add),
            Some(own) => add(own),
            None => {}
        }
    }
    found
}

/// What follows `feature` in a name such as `Fighting Style: Blind Fighting`;
/// `None` for the name of something else, such as `Multiattack Defense` for
/// `Multiattack`.
fn after<'a>(name: &'a str, feature: &str) -> Option<&'a str> {
    let name = name.trim();
    let start = name.get(..feature.len())?;
    let rest = name[start.len()..].trim();
    let own = rest.trim_matches(|end: char| !end.is_alphanumeric());
    (same(start, feature) && (rest.is_empty() || !rest.starts_with(own))).then_some(own)
}

fn same(left: &str, right: &str) -> bool {
    left.trim().eq_ignore_ascii_case(right.trim())
}

/// Whether `text` has `name` as whole words, ignoring case.
fn mentions(text: &str, name: &str) -> bool {
    let (text, name) = (text.to_lowercase(), name.trim().to_lowercase());
    let word = |letter: Option<char>| letter.is_some_and(char::is_alphanumeric);
    !name.is_empty()
        && text.match_indices(&name).any(|(at, _)| {
            !word(text[..at].chars().next_back()) && !word(text[at + name.len()..].chars().next())
        })
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            Abilities,
            CampaignTime,
            EntityId,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntryId,
            PlayerId,
            RefOrText,
            StatblockEntity,
        },
    };

    use super::*;
    use crate::{
        content::{ContentData, SubclassSpells, test_classes},
        rules::{RulesContext, derive},
    };

    fn option(name: &str, level: Option<u8>) -> ChoiceOption {
        ChoiceOption {
            name: name.to_owned(),
            level,
            needs: None,
        }
    }

    fn choice(
        feature: &str,
        kind: ClassChoiceKind,
        counts: &[u8],
        from: &[(&str, Option<u8>)],
    ) -> ClassChoice {
        ClassChoice {
            feature: feature.to_owned(),
            kind,
            counts: counts.to_vec(),
            from: from
                .iter()
                .map(|(name, level)| option(name, *level))
                .collect(),
        }
    }

    /// The test classes with choices like the real ones.
    fn content() -> BTreeMap<RefId, ContentEntry> {
        use ClassChoiceKind::{AnyClass, Cantrip, Option, Spell};

        const STYLE: &str = "Fighting Style";
        let mut entries = test_classes::entries();
        for entry in entries.values_mut() {
            match &mut entry.data {
                ContentData::Class(class) => {
                    class.choices = match entry.name.as_str() {
                        "Fighter" => vec![choice(
                            STYLE,
                            Option,
                            &[1],
                            &[("Archery", None), ("Defense", None)],
                        )],
                        "Paladin" => vec![choice(
                            STYLE,
                            Option,
                            &[0, 1],
                            &[("Defense", None), ("Dueling", None)],
                        )],
                        "Warlock" => vec![
                            choice(
                                "Invocations",
                                Option,
                                &[0, 2],
                                &[("Sight", None), ("Leap", Some(9))],
                            ),
                            choice(
                                "Arcanum",
                                Spell,
                                &[[0; 10].as_slice(), &[1, 1, 2]].concat(),
                                &[],
                            ),
                        ],
                        "Cleric" => vec![
                            choice("Extra", Cantrip, &[1], &[]),
                            choice("Extra", Spell, &[2], &[]),
                            choice("Extra", AnyClass, &[2], &[]),
                        ],
                        _ => Vec::new(),
                    };
                    if let Some(casting) = &mut class.spellcasting {
                        (casting.cantrips, casting.spells, casting.spellbook) =
                            match entry.name.as_str() {
                                "Warlock" => (vec![2], vec![2, 3, 4], Vec::new()),
                                "Wizard" => (vec![3], Vec::new(), vec![6, 8]),
                                _ => Default::default(),
                            };
                    }
                }
                ContentData::Subclass(subclass) => {
                    subclass.choices = vec![
                        choice(STYLE, Option, &[&[0; 9][..], &[1]].concat(), &[]),
                        choice(
                            "Land",
                            Option,
                            &[0, 0, 1],
                            &[("Arctic", None), ("Coast", None)],
                        ),
                    ];
                    let spells =
                        |level, name: &str, option: std::option::Option<&str>| SubclassSpells {
                            level,
                            spells: vec![name.to_owned()],
                            option: option.map(str::to_owned),
                        };
                    subclass.spells = vec![
                        spells(3, "Bless", None),
                        spells(3, "Blur", Some("Coast")),
                        spells(5, "Aid", None),
                    ];
                }
                _ => {}
            }
        }
        entries
    }

    /// A character with these class lines and features.
    fn hero(lines: &[(&str, i32, Option<&str>)], features: &[(&str, &str)]) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(14)).hp(9, 9);
        for (class, level, subclass) in lines {
            builder.class_level(
                RefOrText::Text((*class).to_owned()),
                *level,
                subclass.map(|name| RefOrText::Text(name.to_owned())),
            );
        }
        let mut entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
            .expect("a valid character");
        entity.body.features = features
            .iter()
            .map(|(name, text)| FeatureEntry {
                id: FeatureEntryId::new(),
                category: FeatureCategory::Class,
                name: (*name).to_owned(),
                reference: None,
                text: (!text.is_empty()).then(|| (*text).to_owned()),
                resource_id: None,
                modifiers: Vec::new(),
                ext: Ext::default(),
            })
            .collect();
        entity
    }

    /// Each pool with how many it has in all, those chosen and those open.
    fn pools(
        lines: &[(&str, i32, Option<&str>)],
        features: &[(&str, &str)],
    ) -> Vec<(String, usize, Vec<String>, Vec<String>)> {
        option_pools(&hero(lines, features).body, &content())
            .into_iter()
            .map(|pool| {
                let open = pool.open.into_iter().map(|option| option.name).collect();
                (pool.feature, pool.total, pool.chosen, open)
            })
            .collect()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn style(lines: &[(&str, i32, Option<&str>)], features: &[(&str, &str)]) -> Vec<String> {
        let pools = pools(lines, features);
        let found = pools.into_iter().find(|pool| pool.0 == "Fighting Style");
        found.expect("the pool").2
    }

    #[test]
    fn two_classes_share_a_choice_and_a_subclass_adds_to_it() {
        assert_eq!(pools(&[("Paladin", 1, None)], &[]), []);
        assert_eq!(
            pools(&[("Paladin", 2, None), ("Fighter", 1, None)], &[]),
            [(
                "Fighting Style".to_owned(),
                2,
                Vec::new(),
                names(&["Defense", "Dueling", "Archery"])
            )]
        );
        let champion = pools(
            &[("Fighter", 10, Some("champion"))],
            &[("Fighting Style: Archery", "")],
        );
        assert_eq!(
            champion[0],
            (
                "Fighting Style".to_owned(),
                2,
                names(&["Archery"]),
                names(&["Defense"])
            )
        );
        assert_eq!(champion[1].0, "Land");
    }

    #[test]
    fn an_option_is_open_from_its_level_on() {
        let at = |level| {
            let pools = pools(&[("Warlock", level, None)], &[]);
            pools.into_iter().next().map(|pool| pool.3)
        };

        assert_eq!(at(1), None);
        assert_eq!(at(8), Some(names(&["Sight"])));
        assert_eq!(at(9), Some(names(&["Sight", "Leap"])));
    }

    #[test]
    fn a_chosen_option_is_found_however_it_is_written() {
        let fighter = [("Fighter", 1, None)];
        for features in [
            [("defense", "")],
            [("Fighting Style: Defense", "")],
            [("Fighting style (Defense)", "")],
            [("Fighting Style", "Defense: +1 to AC.")],
            [(
                "Features",
                "Second Wind, fighting style defense, Action Surge",
            )],
        ] {
            assert_eq!(style(&fighter, &features), ["Defense"], "{features:?}");
        }
        for (features, own) in [
            (("Fighting Style: Blind Fighting", ""), "Blind Fighting"),
            (("Fighting Style", "Brawling\nHit hard."), "Brawling"),
        ] {
            assert_eq!(style(&fighter, &[features]), [own]);
        }
    }

    #[test]
    fn other_features_are_not_taken_for_an_option() {
        let fighter = [("Fighter", 1, None)];
        for feature in [
            ("Fighting Style", ""),
            ("Fighting Style Master", ""),
            ("Fighting Styles", "Defense"),
            ("Additional Fighting Style", ""),
            ("Defensive Duelist", "Defense in a duel."),
            ("", ""),
        ] {
            assert_eq!(style(&fighter, &[feature]), Vec::<String>::new());
        }
        let twice = [("Defense", ""), ("Fighting Style: Defense", "")];
        assert_eq!(style(&fighter, &twice), ["Defense"]);
    }

    fn totals(line: (&str, i32, Option<&str>), features: &[(&str, &str)]) -> Option<SpellTotals> {
        let hero = hero(&[line], features);
        let content = content();
        let sheet = derive(
            &hero,
            &RulesContext {
                now: CampaignTime::from_seconds(0),
                content: &content,
            },
        );
        spell_totals(&hero.body.levels[0], &hero.body, &content, &sheet)
    }

    #[test]
    fn each_way_of_casting_has_its_own_totals() {
        assert_eq!(totals(("Fighter", 5, None), &[]), None);
        assert_eq!(totals(("Gunslinger", 5, None), &[]), None);

        let wizard = totals(("Wizard", 2, None), &[]).expect("it casts");
        assert_eq!(
            (
                wizard.cantrips,
                wizard.known,
                wizard.spellbook,
                wizard.prepared
            ),
            (3, None, Some(8), Some(4))
        );
        let paladin = |level| totals(("Paladin", level, None), &[]).expect("it casts");
        let ready = [1, 2, 7].map(|level| {
            let paladin = paladin(level);
            (paladin.prepared, paladin.highest_level)
        });
        assert_eq!(ready, [(Some(0), 0), (Some(3), 1), (Some(5), 2)]);

        let cleric = totals(("Cleric", 1, None), &[]).expect("it casts");
        assert_eq!(
            (cleric.cantrips, cleric.prepared, cleric.any_class),
            (1, Some(5), 2)
        );
        let warlock = |level| {
            let totals = totals(("Warlock", level, None), &[]).expect("it casts");
            (totals.known, totals.highest_level)
        };
        assert_eq!(warlock(10), (Some(4), 5));
        assert_eq!(warlock(11), (Some(5), 6));
        assert_eq!(warlock(13), (Some(6), 7));
    }

    #[test]
    fn a_subclass_prepares_its_spells_by_level_and_option() {
        let always = |level, features: &[(&str, &str)]| {
            let hero = hero(&[("Fighter", level, Some("Champion"))], features);
            always_prepared(&hero.body.levels[0], &hero.body, &content())
        };

        assert_eq!(always(2, &[]), Vec::<String>::new());
        assert_eq!(always(3, &[]), ["Bless"]);
        assert_eq!(always(5, &[("Land: Coast", "")]), ["Bless", "Blur", "Aid"]);
    }

    #[test]
    fn a_subclass_is_open_once_the_class_has_the_level() {
        let open = |level, subclass| {
            let hero = hero(&[("Fighter", level, subclass)], &[]);
            open_subclass(&hero.body.levels[0], &content()).map(str::to_owned)
        };

        assert_eq!(open(2, None), None);
        assert_eq!(open(3, None).as_deref(), Some("Martial Archetype"));
        assert_eq!(open(3, Some("Homebrew")), None);
    }
}
