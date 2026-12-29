//! What the 2014 classes let a player choose.
//!
//! How many there are and from which level is written in sentences of every
//! shape, so that is a table here. The options come from the text.

use localtt_engine::content::{ChoiceOption, ClassChoice, ClassChoiceKind, SubclassSpells};

use crate::reference::class_table::{MAX_LEVEL, named_level};

/// One choice: the class or subclass, the feature, what is chosen, and how many
/// there are in all from a level on.
type Choice = (
    &'static str,
    &'static str,
    ClassChoiceKind,
    &'static [(u8, u8)],
);

/// The choices of the classes. The invocations of the warlock are missing,
/// because the class table counts them.
const CLASSES: &[Choice] = &[
    (
        "Bard",
        "Expertise",
        ClassChoiceKind::Expertise,
        &[(3, 2), (10, 4)],
    ),
    (
        "Bard",
        "Magical Secrets",
        ClassChoiceKind::AnyClass,
        &[(10, 2), (14, 4), (18, 6)],
    ),
    (
        "Fighter",
        "Fighting Style",
        ClassChoiceKind::Option,
        &[(1, 1)],
    ),
    (
        "Paladin",
        "Fighting Style",
        ClassChoiceKind::Option,
        &[(2, 1)],
    ),
    (
        "Ranger",
        "Favored Enemy",
        ClassChoiceKind::Option,
        &[(1, 1), (6, 2), (14, 3)],
    ),
    (
        "Ranger",
        "Natural Explorer",
        ClassChoiceKind::Option,
        &[(1, 1), (6, 2), (10, 3)],
    ),
    (
        "Ranger",
        "Fighting Style",
        ClassChoiceKind::Option,
        &[(2, 1)],
    ),
    (
        "Rogue",
        "Expertise",
        ClassChoiceKind::Expertise,
        &[(1, 2), (6, 4)],
    ),
    (
        "Sorcerer",
        "Metamagic",
        ClassChoiceKind::Option,
        &[(3, 2), (10, 3), (17, 4)],
    ),
    ("Warlock", "Pact Boon", ClassChoiceKind::Option, &[(3, 1)]),
    (
        "Warlock",
        "Mystic Arcanum",
        ClassChoiceKind::Spell,
        &[(11, 1), (13, 2), (15, 3), (17, 4)],
    ),
];

/// The choices of the subclasses.
const SUBCLASSES: &[Choice] = &[
    // The options are those of the fighter.
    (
        "Champion",
        "Fighting Style",
        ClassChoiceKind::Option,
        &[(10, 1)],
    ),
    (
        "Circle of the Land",
        "Bonus Cantrip",
        ClassChoiceKind::Cantrip,
        &[(2, 1)],
    ),
    (
        "Circle of the Land",
        "Circle Spells",
        ClassChoiceKind::Option,
        &[(3, 1)],
    ),
    (
        "College of Lore",
        "Bonus Proficiencies",
        ClassChoiceKind::Skill,
        &[(3, 3)],
    ),
    (
        "College of Lore",
        "Additional Magical Secrets",
        ClassChoiceKind::Spell,
        &[(6, 2)],
    ),
    (
        "College of Lore",
        "Additional Magical Secrets",
        ClassChoiceKind::AnyClass,
        &[(6, 2)],
    ),
    (
        "Draconic Bloodline",
        "Dragon Ancestor",
        ClassChoiceKind::Option,
        &[(1, 1)],
    ),
    (
        "Hunter",
        "Hunter's Prey",
        ClassChoiceKind::Option,
        &[(3, 1)],
    ),
    (
        "Hunter",
        "Defensive Tactics",
        ClassChoiceKind::Option,
        &[(7, 1)],
    ),
    ("Hunter", "Multiattack", ClassChoiceKind::Option, &[(11, 1)]),
    (
        "Hunter",
        "Superior Hunter's Defense",
        ClassChoiceKind::Option,
        &[(15, 1)],
    ),
];

/// The feature whose number of options stands in a column of the class table.
const INVOCATIONS: &str = "Eldritch Invocations";

/// The choices of a class. `invocations` is the column of its table with that
/// name, empty for a class without one.
pub(super) fn class_choices(class: &str, text: &str, invocations: Vec<u8>) -> Vec<ClassChoice> {
    let mut choices = listed(CLASSES, class, text);
    if !invocations.is_empty() {
        choices.insert(
            0,
            ClassChoice {
                feature: INVOCATIONS.to_owned(),
                kind: ClassChoiceKind::Option,
                counts: invocations,
                from: options(text, INVOCATIONS),
            },
        );
    }
    choices
}

/// The choices of a subclass.
pub(super) fn subclass_choices(subclass: &str, text: &str) -> Vec<ClassChoice> {
    listed(SUBCLASSES, subclass, text)
}

fn listed(table: &[Choice], owner: &str, text: &str) -> Vec<ClassChoice> {
    table
        .iter()
        .filter(|(name, ..)| *name == owner)
        .map(|(_, feature, kind, steps)| ClassChoice {
            feature: (*feature).to_owned(),
            kind: *kind,
            counts: (1..=MAX_LEVEL)
                .map(|level| {
                    let step = steps.iter().rev().find(|(from, _)| *from <= level);
                    step.map_or(0, |(_, count)| *count)
                })
                .collect(),
            from: if *kind == ClassChoiceKind::Option {
                options(text, feature)
            } else {
                Vec::new()
            },
        })
        .collect()
}

/// The options in the section of `feature`: its smaller headings, else the
/// names in slanted bold that start a paragraph, else the names of its tables
/// when there are several, else the first column of its table, else what its
/// text lists after a colon.
fn options(text: &str, feature: &str) -> Vec<ChoiceOption> {
    let sections: Vec<&str> = sections(text, feature).collect();
    // The warlock has two sections for the invocations, the rule and the list.
    let readers: [fn(&str) -> Vec<ChoiceOption>; 5] = [
        from_headings,
        from_paragraphs,
        from_tables,
        from_rows,
        from_sentence,
    ];
    readers
        .into_iter()
        .flat_map(|read| sections.iter().map(move |section| read(section)))
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The text under each heading with this name, up to the next one that is not
/// smaller.
fn sections<'a>(text: &'a str, heading: &'a str) -> impl Iterator<Item = &'a str> {
    let depth = |line: &str| line.bytes().take_while(|byte| *byte == b'#').count();
    let starts = lines(text)
        .filter(move |(_, line)| depth(line) > 0 && line.trim_start_matches('#').trim() == heading);
    starts.map(move |(start, line)| {
        let body = &text[start + line.len()..];
        let end = lines(body)
            .find(|(_, next)| (1..=depth(line)).contains(&depth(next)))
            .map_or(body.len(), |(end, _)| end);
        &body[..end]
    })
}

/// The lines of a text with where they start.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_inclusive('\n').scan(0, |at, line| {
        let start = *at;
        *at += line.len();
        Some((start, line))
    })
}

fn from_headings(section: &str) -> Vec<ChoiceOption> {
    let mut found: Vec<ChoiceOption> = Vec::new();
    for line in section.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            found.push(option(line.trim_start_matches('#').trim()));
        } else if let Some(needs) = line.strip_prefix("*Prerequisite:")
            && let Some(last) = found.last_mut()
        {
            let needs = needs.replace('*', "");
            last.level = named_level(&needs);
            let rest: Vec<&str> = needs
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty() && named_level(part).is_none())
                .collect();
            last.needs = (!rest.is_empty()).then(|| rest.join(", "));
        }
    }
    found
}

fn from_paragraphs(section: &str) -> Vec<ChoiceOption> {
    section
        .lines()
        .filter_map(|line| {
            let (name, _) = line.trim().strip_prefix("**_")?.split_once("._**")?;
            Some(option(name))
        })
        .collect()
}

/// The name in a line such as `**Arctic (table)**`.
fn table_name(line: &str) -> Option<&str> {
    line.trim().strip_prefix("**")?.strip_suffix(" (table)**")
}

fn from_tables(section: &str) -> Vec<ChoiceOption> {
    let names: Vec<ChoiceOption> = section.lines().filter_map(table_name).map(option).collect();
    if names.len() > 1 { names } else { Vec::new() }
}

fn from_rows(section: &str) -> Vec<ChoiceOption> {
    rows(section)
        .into_iter()
        .map(|(name, _)| option(name))
        .collect()
}

fn from_sentence(section: &str) -> Vec<ChoiceOption> {
    let Some((_, list)) = section.split_once(": ") else {
        return Vec::new();
    };
    let list = list.split('.').next().unwrap_or_default();
    list.split(',')
        .map(|name| {
            let name = name.trim();
            option(name.strip_prefix("or ").unwrap_or(name))
        })
        .collect()
}

fn option(name: &str) -> ChoiceOption {
    let mut letters = name.chars();
    let name = letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    });
    ChoiceOption {
        name,
        level: None,
        needs: None,
    }
}

/// The first two columns of the first table in a text, without its head.
pub(super) fn rows(text: &str) -> Vec<(&str, &str)> {
    let table = text
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'));
    table
        .skip(2)
        .filter_map(|row| {
            let mut cells = row.split('|').skip(1).map(str::trim);
            Some((cells.next()?, cells.next()?))
        })
        .collect()
}

/// The spells that a subclass has always prepared, and those it adds to the
/// list of its class.
///
/// The first table with spells by class level gives the former, one with spells
/// by spell level the latter. With several tables each belongs to the option it
/// is named after. `spelled` gives the name of the entry for a spell.
pub(super) fn subclass_spells(
    text: &str,
    spelled: impl Fn(&str) -> String,
) -> (Vec<SubclassSpells>, Vec<String>) {
    let mut prepared = Vec::new();
    let mut list = Vec::new();
    let mut tables: Vec<(Option<&str>, &str)> = Vec::new();
    let mut name = None;
    let mut inside = false;
    for (start, line) in lines(text) {
        name = table_name(line).or(name);
        let row = line.trim_start().starts_with('|');
        if row && !inside {
            tables.push((name, &text[start..]));
        }
        inside = row;
    }
    let of_spells: Vec<_> = tables
        .into_iter()
        .filter_map(|(name, table)| {
            let head = table.lines().next()?;
            // How many cantrips and spells are known is another table.
            (head.contains("Spells") && !head.contains("Known"))
                .then(|| (name, head.contains("Spell Level"), table))
        })
        .collect();
    let several = of_spells.len() > 1;
    for (name, by_spell_level, table) in of_spells {
        for (level, names) in rows(table) {
            let names = names.split(',').map(|name| spelled(name.trim()));
            if by_spell_level {
                list.extend(names);
            } else if let Some(level) = named_level(&format!("{level} level")) {
                prepared.push(SubclassSpells {
                    level,
                    spells: names.collect(),
                    option: name.filter(|_| several).map(str::to_owned),
                });
            }
        }
    }
    prepared.sort_by_key(|spells| spells.level);
    (prepared, list)
}

/// The classes with a spell on their list.
///
/// The source also names every class that gets it through a subclass, and says
/// so in `archetype`, such as `Paladin: Vengeance`. `Ritual Caster` is a feat.
pub(super) fn spell_classes(classes: &str, archetype: &str) -> Vec<String> {
    let through_subclass: Vec<&str> = archetype
        .split(':')
        .filter_map(|part| part.rsplit(',').next())
        .map(str::trim)
        .collect();
    classes
        .split(',')
        .map(str::trim)
        .filter(|class| {
            !class.is_empty() && *class != "Ritual Caster" && !through_subclass.contains(class)
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(options: &[ChoiceOption]) -> Vec<&str> {
        options.iter().map(|option| option.name.as_str()).collect()
    }

    #[test]
    fn options_are_the_smaller_headings_of_the_feature() {
        let text = "### Fighting Style \n \nChoose one. \n \n#### Archery \n \nx\n\n\
                    #### Defense\n\ny\n\n### Second Wind\n\n#### Not Yours\n";

        assert_eq!(
            names(&options(text, "Fighting Style")),
            ["Archery", "Defense"]
        );
        assert_eq!(names(&options(text, "Missing")), Vec::<&str>::new());
    }

    #[test]
    fn a_later_section_can_hold_the_options_and_what_they_ask_for() {
        let text = "### Eldritch Invocations\n\nYou learn some.\n\n### Pact Boon\n\n\
                    ### Eldritch Invocations\n\n\
                    #### Agonizing Blast\n\n*Prerequisite:* eldritch blast *cantrip* \n\nx\n\n\
                    #### Ascendant Step\n\n*Prerequisite: 9th level* \n\n\
                    #### Chains\n\n*Prerequisite: 15th level, Pact of the Chain feature*\n\n\
                    #### Plain\n";

        let found = options(text, INVOCATIONS);

        let seen: Vec<_> = found
            .iter()
            .map(|option| (option.name.as_str(), option.level, option.needs.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                ("Agonizing Blast", None, Some("eldritch blast cantrip")),
                ("Ascendant Step", Some(9), None),
                ("Chains", Some(15), Some("Pact of the Chain feature")),
                ("Plain", None, None),
            ]
        );
    }

    #[test]
    fn options_can_be_paragraphs_tables_rows_or_a_sentence() {
        let paragraphs = "##### Prey\n\nOne of:\n\n**_Giant Killer._** x\n\n**_Horde Breaker._** y";
        assert_eq!(
            names(&options(paragraphs, "Prey")),
            ["Giant Killer", "Horde Breaker"]
        );

        let table = "| Druid Level | Circle Spells |\n|---|---|\n| 3rd | blur |\n";
        let tables =
            format!("##### Land\n\n**Arctic (table)** \n\n{table}\n**Coast (table)**\n\n{table}");
        assert_eq!(names(&options(&tables, "Land")), ["Arctic", "Coast"]);

        let rows = "##### Ancestor\n\n**Ancestry (table)**\n\n| Dragon | Damage |\n|---|---|\n\
                    | Black | Acid |\n| Blue | Lightning |\n";
        assert_eq!(names(&options(rows, "Ancestor")), ["Black", "Blue"]);

        let sentence = "### Terrain\n\nChoose one: arctic, coast, or swamp. Then: rest.";
        assert_eq!(
            names(&options(sentence, "Terrain")),
            ["Arctic", "Coast", "Swamp"]
        );
    }

    #[test]
    fn counts_hold_until_the_next_step() {
        let choices = class_choices(
            "Sorcerer",
            "### Metamagic\n\n#### Subtle Spell\n",
            Vec::new(),
        );

        let [metamagic] = choices.as_slice() else {
            panic!("a sorcerer chooses one thing, got {choices:?}");
        };
        let counts = [2, 3, 9, 10, 17, 20].map(|level| metamagic.count_at(level));
        assert_eq!(counts, [0, 2, 2, 3, 4, 4]);
        assert_eq!(names(&metamagic.from), ["Subtle Spell"]);
        assert_eq!(class_choices("Monk", "", Vec::new()), []);
    }

    #[test]
    fn invocations_are_counted_by_the_class_table() {
        let choices = class_choices("Warlock", "", vec![0, 2, 2, 2, 3]);

        assert_eq!(choices[0].feature, INVOCATIONS);
        assert_eq!(choices[0].count_at(5), 3);
        let others: Vec<_> = choices[1..].iter().map(|choice| choice.kind).collect();
        assert_eq!(others, [ClassChoiceKind::Option, ClassChoiceKind::Spell]);
    }

    #[test]
    fn subclass_spells_are_prepared_or_only_listed() {
        let by_class = "**Oath (table)**\n\n| Level | Paladin Spells |\n|---|---|\n\
                        | 3rd | sanctuary, bless |\n| 5th | aid |\n";
        let (prepared, list) = subclass_spells(by_class, str::to_uppercase);
        assert_eq!(list, Vec::<String>::new());
        let seen: Vec<_> = prepared
            .iter()
            .map(|spells| (spells.level, spells.spells.join("+"), spells.option.clone()))
            .collect();
        assert_eq!(
            seen,
            [
                (3, "SANCTUARY+BLESS".to_owned(), None),
                (5, "AID".to_owned(), None)
            ]
        );

        let by_spell = "| Spell Level | Spells |\n|---|---|\n| 1st | command |\n";
        let (prepared, list) = subclass_spells(by_spell, str::to_owned);
        assert_eq!((prepared, list), (Vec::new(), vec!["command".to_owned()]));

        let lands = "**Arctic (table)**\n\n| Druid Level | Circle Spells |\n|---|---|\n\
                     | 5th | slow |\n\n**Coast (table)**\n\n| Druid Level | Circle Spells |\n\
                     |---|---|\n| 3rd | blur |\n";
        let (prepared, _) = subclass_spells(lands, str::to_owned);
        let seen: Vec<_> = prepared
            .iter()
            .map(|spells| (spells.level, spells.option.as_deref()))
            .collect();
        assert_eq!(seen, [(3, Some("Coast")), (5, Some("Arctic"))]);
    }

    #[test]
    fn a_class_that_needs_a_subclass_for_a_spell_does_not_list_it() {
        assert_eq!(
            spell_classes(
                "Druid, Paladin, Sorcerer, Warlock, Wizard",
                "Druid: Coast, Paladin: Ancients, Vengeance"
            ),
            ["Sorcerer", "Warlock", "Wizard"]
        );
        assert_eq!(spell_classes("Cleric, Ritual Caster", ""), ["Cleric"]);
    }
}
