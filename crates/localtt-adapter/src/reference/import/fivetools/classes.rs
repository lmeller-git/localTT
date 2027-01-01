//! Classes and subclasses with their features, choices and spells.

use std::collections::BTreeMap;

use localtt_core::types::{Ability, CasterProgression};
use localtt_engine::content::{
    ChoiceOption,
    ClassChoice,
    ClassChoiceKind,
    ClassData,
    ClassFeature,
    ClassFeatureKind,
    ClassSpellcasting,
    ContentData,
    ContentKind,
    ItemFacts,
    Multiclass,
    ScoreRequirement,
    SkillChoice,
    SubclassData,
    SubclassSpells,
    Training,
};
use serde_json::{Map, Value};

use crate::reference::{
    class_table::{ABILITY_SCORES, MAX_LEVEL, class_features},
    import::{
        fivetools::{
            library::{Library, field, level_of},
            origins::{
                armor,
                equipment,
                equipment_in,
                learn,
                option,
                option_text,
                skill_list,
                split,
                weapons,
            },
            tags::{ability, plain},
            text::{Writer, joined, markdown_table, ordinal},
        },
        open5e::{Mapped, ability_named, slugify},
        origins::{subclass_hit_points, subclass_training, tool_choice},
    },
};

/// Words that names of spells have in small letters.
const SMALL_WORDS: [&str; 11] = [
    "a", "and", "by", "from", "in", "into", "of", "on", "the", "to", "with",
];

/// The codes for options that the rules have, such as `FS:F` for the fighting
/// styles of a fighter.
const OF_THE_RULES: [&str; 9] = ["AI", "AS", "ED", "EI", "FS", "MM", "MV", "PB", "RN"];

/// The feature that doubles the bonus for some skills.
const EXPERTISE: &str = "Expertise";

/// One feature on its way into the text of a class.
struct Feature {
    level: u8,
    name: String,
    text: String,
    /// The options it offers for good, with how many of them.
    options: Option<(u8, Vec<ChoiceOption>)>,
}

/// A class.
///
/// # Errors
///
/// Returns why it cannot be used.
pub(super) fn class(library: &Library, record: &Value) -> Result<Mapped, String> {
    let name = field(record, "name");
    let hit_die = record["hd"]["faces"]
        .as_u64()
        .and_then(|faces| u8::try_from(faces).ok())
        .filter(|faces| *faces > 0)
        .ok_or("it has no hit die")?;
    let mut notes = Vec::new();
    let (features, subclass_levels) = features_of(library, record, &mut notes);
    let mut text = Vec::new();
    let mut choices = Vec::new();
    for feature in &features {
        write(feature, &mut text);
        choices.extend(choice_in(feature));
    }
    choices.extend(expertise(&features));
    let levels = listed(&features, &subclass_levels, &text.join("\n\n"));
    progressions(library, record, &mut text, &mut choices);
    text.push(level_table(library, record));
    text.push(spell_list(library, record));

    let proficient = &record["startingProficiencies"];
    let mut training = trained(proficient);
    let skills = proficient["skills"]
        .as_array()
        .and_then(|ways| ways.first());
    let skills = skills
        .and_then(Value::as_object)
        .and_then(|skills| skill_list(skills).1);
    training.skill_choice = None;
    let kit = &record["startingEquipment"];
    let lines = if kit["defaultData"].is_array() {
        equipment(library, &kit["defaultData"]).0
    } else {
        equipment_in(library, &kit["default"])
    };
    let saves = record["proficiency"].as_array().into_iter().flatten();
    Ok(Mapped {
        name: name.to_owned(),
        kind: ContentKind::Class,
        description: joined(text.into_iter(), "\n\n"),
        data: ContentData::Class(ClassData {
            hit_die,
            saves: saves
                .filter_map(|code| ability_named(&ability(code.as_str()?)))
                .collect(),
            skills,
            spellcasting: spellcasting(record, &mut notes),
            features: levels,
            choices,
            multiclass: multiclass(&record["multiclassing"], &mut notes),
            training,
            equipment: lines,
        }),
        item: ItemFacts::default(),
        notes,
    })
}

/// The features of a class with their texts, and the levels that bring one of
/// the subclass, with what the table calls it.
fn features_of(
    library: &Library,
    class: &Value,
    notes: &mut Vec<String>,
) -> (Vec<Feature>, Vec<(u8, String)>) {
    let writer = Writer::new(library);
    let mut features: Vec<Feature> = Vec::new();
    let mut of_subclass = Vec::new();
    for entry in class["classFeatures"].as_array().into_iter().flatten() {
        let reference = entry.as_str().unwrap_or(field(entry, "classFeature"));
        let name = reference.split('|').next().unwrap_or_default().trim();
        let Some(level) = level_of(reference, 3).filter(|level| (1..=MAX_LEVEL).contains(level))
        else {
            notes.push(format!(
                "a feature without a level was left out: {reference}"
            ));
            continue;
        };
        let record = library.class_feature(reference);
        if record.is_none() {
            notes.push(format!("the text of {name} is not in these files"));
        }
        let entries = record.map_or(&Value::Null, |record| &record["entries"]);
        let mut feature = Feature {
            level,
            name: plain(name),
            text: writer.text(entries, 4),
            options: options_in(library, entries),
        };
        if entry["gainSubclassFeature"] == true {
            of_subclass.push((level, feature.name.clone()));
        }
        if let Some(earlier) = features.iter().find(|other| other.name == feature.name) {
            let is_said = entry["gainSubclassFeature"] == true
                || feature.name.eq_ignore_ascii_case(ABILITY_SCORES)
                || earlier.text == feature.text;
            if is_said {
                feature.text = String::new();
            } else if !feature.text.is_empty() {
                feature.name = format!("{} ({} level)", feature.name, ordinal(level.into()));
            }
        }
        features.push(feature);
    }
    (features, of_subclass)
}

fn write(feature: &Feature, text: &mut Vec<String>) {
    if !feature.text.is_empty() {
        text.push(format!("### {}\n\n{}", feature.name, feature.text));
    }
}

/// What the table of the class lists at each level.
fn listed(features: &[Feature], of_subclass: &[(u8, String)], text: &str) -> Vec<ClassFeature> {
    let is_of_subclass = |feature: &Feature| {
        let mut all = of_subclass.iter();
        all.any(|(level, name)| *level == feature.level && *name == feature.name)
    };
    let rows = features
        .iter()
        .filter(|feature| !is_of_subclass(feature))
        .map(|feature| (feature.level, feature.name.as_str()));
    let mut listed = class_features(rows, text);
    listed.extend(of_subclass.iter().map(|(level, name)| ClassFeature {
        level: *level,
        name: name.clone(),
        kind: ClassFeatureKind::Subclass,
    }));
    listed.sort_by_key(|feature| feature.level);
    listed
}

/// The options that a feature lets somebody take for good: a list with how many
/// to choose.
fn options_in(library: &Library, entries: &Value) -> Option<(u8, Vec<ChoiceOption>)> {
    for entry in entries.as_array().into_iter().flatten() {
        if field(entry, "type") != "options" {
            if let Some(found) = options_in(library, &entry["entries"]) {
                return Some(found);
            }
            continue;
        }
        let Some(count) = entry["count"]
            .as_u64()
            .and_then(|count| u8::try_from(count).ok())
        else {
            continue;
        };
        let options = entry["entries"].as_array().into_iter().flatten();
        let options: Vec<ChoiceOption> = options
            .filter_map(|one| {
                let references = [
                    "optionalfeature",
                    "classFeature",
                    "subclassFeature",
                    "feat",
                    "name",
                ];
                let reference = references.iter().find_map(|key| one[*key].as_str())?;
                if let Some(record) = library.known_as("optionalfeature", reference) {
                    return Some(option(library, record));
                }
                let name = reference.split('|').next().unwrap_or_default();
                Some(ChoiceOption {
                    name: plain(name),
                    level: None,
                    needs: None,
                })
            })
            .collect();
        if !options.is_empty() {
            return Some((count, options));
        }
    }
    None
}

fn choice_in(feature: &Feature) -> Option<ClassChoice> {
    let (count, from) = feature.options.clone()?;
    Some(ClassChoice {
        feature: feature.name.clone(),
        kind: ClassChoiceKind::Option,
        counts: from_level(feature.level, count),
        from,
    })
}

/// The skills that count twice. Books write in a sentence how many each level
/// brings, and mark them in no other way.
fn expertise(features: &[Feature]) -> Option<ClassChoice> {
    let gains: Vec<(u8, u8)> = features
        .iter()
        // A later one is called `Expertise (6th level)`.
        .filter(|feature| feature.name.split(" (").next() == Some(EXPERTISE))
        .map(|feature| (feature.level, number_in(&feature.text).unwrap_or(2)))
        .collect();
    if gains.is_empty() {
        return None;
    }
    let total = |level: u8| {
        let reached = gains.iter().filter(|(from, _)| *from <= level);
        reached.map(|(_, count)| count).sum()
    };
    Some(ClassChoice {
        feature: EXPERTISE.to_owned(),
        kind: ClassChoiceKind::Expertise,
        counts: (1..=MAX_LEVEL).map(total).collect(),
        from: Vec::new(),
    })
}

/// The first number that a text writes as a word.
fn number_in(text: &str) -> Option<u8> {
    let mut words = text.split(|letter: char| !letter.is_alphabetic());
    words.find_map(|word| {
        let mut numbers = (1..).zip(["one", "two", "three", "four"]);
        let (number, _) = numbers.find(|(_, name)| word.eq_ignore_ascii_case(name))?;
        Some(number)
    })
}

/// None before a level, then `count`.
fn from_level(first: u8, count: u8) -> Vec<u8> {
    let levels = 1..=MAX_LEVEL;
    levels
        .map(|level| if level < first { 0 } else { count })
        .collect()
}

/// Adds the options of which somebody has more and more, such as invocations:
/// the choice, and the texts of the options that are in the files.
fn progressions(
    library: &Library,
    record: &Value,
    text: &mut Vec<String>,
    choices: &mut Vec<ClassChoice>,
) {
    let lists = record["optionalfeatureProgression"].as_array();
    for list in lists.into_iter().flatten() {
        let name = plain(field(list, "name"));
        let counts = counts(&list["progression"]);
        let kinds = list["featureType"].as_array().into_iter().flatten();
        let kinds: Vec<&str> = kinds.filter_map(Value::as_str).collect();
        let options: Vec<&Value> = library
            .all("optionalfeature")
            .iter()
            .filter(|one| {
                let own = one["featureType"].as_array().into_iter().flatten();
                let mut own = own.filter_map(Value::as_str);
                own.any(|own| kinds.contains(&own))
            })
            .collect();
        // Without the options, only those of the rules can be chosen elsewhere;
        // others are no list at all, such as the number of a kind of dice.
        let is_of_rules = |kind: &&str| {
            let code = kind.split(':').next().unwrap_or_default();
            OF_THE_RULES.contains(&code)
        };
        let is_choice = !options.is_empty() || kinds.iter().any(is_of_rules);
        if name.is_empty() || counts.is_empty() || !is_choice {
            continue;
        }
        let mut texts = vec![format!("### {name}")];
        texts.extend(options.iter().map(|one| {
            let title = plain(field(one, "name"));
            format!("#### {title}\n\n{}", option_text(library, one, 5))
        }));
        choices.retain(|choice| !choice.feature.eq_ignore_ascii_case(&name));
        choices.push(ClassChoice {
            feature: name.clone(),
            kind: ClassChoiceKind::Option,
            counts,
            from: options.iter().map(|one| option(library, one)).collect(),
        });
        if options.is_empty() {
            continue;
        }
        let title = format!("### {name}\n\n");
        match text.iter_mut().find(|part| part.starts_with(&title)) {
            // The feature has a text already, which the options follow.
            Some(part) => {
                texts.remove(0);
                part.push_str("\n\n");
                part.push_str(&texts.join("\n\n"));
            }
            None => text.push(texts.join("\n\n")),
        }
    }
}

/// How many there are at each level, out of a list or of the levels at which
/// the number changes.
fn counts(progression: &Value) -> Vec<u8> {
    let number = |value: &Value| value.as_u64().and_then(|count| u8::try_from(count).ok());
    if let Some(all) = progression.as_array() {
        return all.iter().map(|count| number(count).unwrap_or(0)).collect();
    }
    let Some(steps) = progression.as_object() else {
        return Vec::new();
    };
    let steps: BTreeMap<u8, u8> = steps
        .iter()
        .filter_map(|(level, count)| Some((level.parse().unwrap_or(1), number(count)?)))
        .collect();
    (1..=MAX_LEVEL)
        .map(|level| {
            steps
                .range(..=level)
                .next_back()
                .map_or(0, |(_, count)| *count)
        })
        .collect()
}

/// The columns that only this class has, by level.
fn level_table(library: &Library, record: &Value) -> String {
    let writer = Writer::new(library);
    let mut head = vec!["Level".to_owned()];
    let mut rows: Vec<Vec<String>> = (1..=MAX_LEVEL)
        .map(|level| vec![ordinal(level.into())])
        .collect();
    let groups = record["classTableGroups"].as_array().into_iter().flatten();
    // The entry has the spell slots as a progression.
    for group in groups.filter(|group| !field(group, "title").contains("Slots")) {
        let labels = group["colLabels"].as_array().into_iter().flatten();
        let labels: Vec<String> = labels.map(|label| writer.line(label)).collect();
        for (row, cells) in rows
            .iter_mut()
            .zip(group["rows"].as_array().into_iter().flatten())
        {
            let cells = cells.as_array().map_or(&[][..], Vec::as_slice);
            row.extend((0..labels.len()).map(|at| {
                let cell = cells.get(at).map(|cell| writer.cell(cell));
                cell.unwrap_or_default()
            }));
        }
        head.extend(labels);
    }
    if head.len() == 1 {
        return String::new();
    }
    let title = field(record, "name");
    format!("### {title} by level\n\n{}", markdown_table(&head, &rows))
}

/// The spells of the class that it names itself; those of these files name
/// their classes.
fn spell_list(library: &Library, record: &Value) -> String {
    let spells = spell_names(library, &record["classSpells"], false);
    if spells.is_empty() {
        return String::new();
    }
    let title = field(record, "name");
    format!("### {title} spells\n\n{}", spells.join(", "))
}

/// The proficiencies that a class starts with, or that it gives to somebody who
/// has another.
fn trained(proficient: &Value) -> Training {
    let names = |key: &str, named: fn(&str) -> String| {
        let names = proficient[key].as_array().into_iter().flatten();
        let names = names.filter_map(|name| match name.as_str() {
            Some(name) => Some(named(name)),
            None => Some(named(name["proficiency"].as_str()?)),
        });
        names.filter(|name| !name.is_empty()).collect::<Vec<_>>()
    };
    let mut training = Training {
        armor: names("armor", armor),
        weapons: names("weapons", weapons),
        ..Training::default()
    };
    if proficient["toolProficiencies"].is_array() {
        let mut lists = Map::new();
        lists.insert(
            "toolProficiencies".to_owned(),
            proficient["toolProficiencies"].clone(),
        );
        learn(&Value::Object(lists), &mut training);
        return training;
    }
    for tools in names("tools", |name| plain(name).trim().to_owned()) {
        let choice = tool_choice(&tools).filter(|choice| {
            let mut from = choice.from.iter();
            from.all(|name| !name.contains(','))
        });
        match choice {
            Some(choice) => training.choices.push(choice),
            None => training.tools.push(tools.to_lowercase()),
        }
    }
    training
}

fn multiclass(record: &Value, notes: &mut Vec<String>) -> Option<Multiclass> {
    let needs = record["requirements"].as_object()?;
    let score = |(code, score): (&String, &Value)| {
        let minimum = u8::try_from(score.as_u64()?).ok()?;
        Some((ability_named(&ability(code))?, minimum))
    };
    let mut requires: Vec<ScoreRequirement> = needs
        .iter()
        .filter_map(score)
        .map(|(ability, minimum)| ScoreRequirement {
            any_of: vec![ability],
            minimum,
        })
        .collect();
    for any in needs
        .get("or")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let scores = any.as_object().into_iter().flatten().filter_map(score);
        let scores: Vec<(Ability, u8)> = scores.collect();
        if let Some((_, minimum)) = scores.first() {
            requires.push(ScoreRequirement {
                minimum: *minimum,
                any_of: scores.iter().map(|(ability, _)| *ability).collect(),
            });
        }
    }
    if needs.contains_key("entries") {
        notes.push("its rule for multiclassing has more in its text".to_owned());
    }
    let gained = &record["proficienciesGained"];
    let training = trained(gained);
    let skills = gained["skills"].as_array().and_then(|ways| ways.first());
    let skills = skills.and_then(Value::as_object).map(skill_list);
    let skills = skills.and_then(|(known, choice)| {
        let given = (!known.is_empty()).then(|| SkillChoice {
            choose: u8::try_from(known.len()).unwrap_or(1),
            from: known,
        });
        choice.or(given)
    });
    Some(Multiclass {
        requires,
        armor: training.armor,
        weapons: training.weapons,
        tools: training.tools,
        skills,
    })
}

fn spellcasting(record: &Value, notes: &mut Vec<String>) -> Option<ClassSpellcasting> {
    let progression = match field(record, "casterProgression") {
        "full" => CasterProgression::Full,
        "1/2" | "artificer" => CasterProgression::Half,
        "1/3" => CasterProgression::Third,
        "pact" => CasterProgression::Pact,
        _ => {
            if !field(record, "spellcastingAbility").is_empty() {
                notes.push("it casts spells without the usual slots".to_owned());
            }
            return None;
        }
    };
    let Some(ability) = ability_named(&ability(field(record, "spellcastingAbility"))) else {
        notes.push("it casts spells, but not with which ability".to_owned());
        return None;
    };
    let mut spells = counts(&record["spellsKnownProgression"]);
    if spells.is_empty() {
        spells = counts(&record["preparedSpellsProgression"]);
    }
    let mut book = counts(&record["spellsKnownProgressionFixed"]);
    // That list says how many are new at each level.
    for at in 1..book.len() {
        book[at] = book[at].saturating_add(book[at - 1]);
    }
    Some(ClassSpellcasting {
        ability,
        progression,
        cantrips: counts(&record["cantripProgression"]),
        spells,
        spellbook: book,
    })
}

/// A subclass.
pub(super) fn subclass(library: &Library, record: &Value) -> Mapped {
    let class = field(record, "className");
    let name = field(record, "name");
    let mut notes = Vec::new();
    let mut intro = Vec::new();
    let mut features = Vec::new();
    for reference in record["subclassFeatures"].as_array().into_iter().flatten() {
        let reference = reference
            .as_str()
            .unwrap_or(field(reference, "subclassFeature"));
        let mut unfold = Unfold {
            library,
            own: [name, field(record, "shortName")],
            intro: &mut intro,
            features: &mut features,
            notes: &mut notes,
        };
        unfold.feature(reference, 0);
    }
    features.sort_by_key(|feature| feature.level);
    let first = features.first().map_or(1, |feature| feature.level);
    let mut text = intro;
    let mut choices = Vec::new();
    for feature in &features {
        text.push(format!("### {}\n\n{}", feature.name, feature.text));
        choices.extend(choice_in(feature));
    }
    progressions(library, record, &mut text, &mut choices);
    let (spells, options) = always_prepared(library, &record["additionalSpells"], first);
    if !options.is_empty() {
        let feature = features.first().map_or(name, |feature| &feature.name);
        add_options(&mut choices, feature, first, options);
    }
    let mut spell_names_added = spell_names(library, &record["subclassSpells"], false);
    for group in record["additionalSpells"].as_array().into_iter().flatten() {
        for spell in spell_names(library, &group["expanded"], false) {
            if !spell_names_added.contains(&spell) {
                spell_names_added.push(spell);
            }
        }
    }
    if !field(record, "casterProgression").is_empty() {
        notes.push(format!(
            "it gives {class} spell slots, which have to be set up by hand"
        ));
    }
    let description = joined(text.into_iter(), "\n\n");
    let mut training = subclass_training(&description);
    for feature in library.all("subclassFeature").iter().filter(|feature| {
        field(feature, "className") == class
            && field(feature, "subclassShortName") == field(record, "shortName")
            && field(feature, "subclassSource") == field(record, "source")
    }) {
        // The text says what is a choice, so only what is certain is added.
        let mut given = Training::default();
        learn(feature, &mut given);
        for (list, more) in [
            (&mut training.armor, given.armor),
            (&mut training.weapons, given.weapons),
            (&mut training.tools, given.tools),
            (&mut training.languages, given.languages),
        ] {
            for name in more {
                if !list.contains(&name) {
                    list.push(name);
                }
            }
        }
        if let Some(choice) = given.skill_choice {
            let level = feature["level"]
                .as_u64()
                .and_then(|level| u8::try_from(level).ok());
            choices.push(ClassChoice {
                feature: plain(field(feature, "name")),
                kind: ClassChoiceKind::Skill,
                counts: from_level(level.unwrap_or(first), choice.choose),
                from: Vec::new(),
            });
        }
    }
    Mapped {
        name: name.to_owned(),
        kind: ContentKind::Subclass,
        data: ContentData::Subclass(SubclassData {
            class: class.to_owned(),
            features: features
                .into_iter()
                .map(|feature| ClassFeature {
                    level: feature.level,
                    name: feature.name,
                    kind: ClassFeatureKind::Feature,
                })
                .collect(),
            choices,
            spells,
            spell_list: spell_names_added,
            training,
            hit_points: subclass_hit_points(&description),
        }),
        description,
        item: ItemFacts::default(),
        notes,
    }
}

/// Adds the names by which the spells are chosen, unless a choice has them.
fn add_options(choices: &mut Vec<ClassChoice>, feature: &str, first: u8, names: Vec<String>) {
    let has_all = |choice: &ClassChoice| {
        let mut names = names.iter();
        names.all(|name| choice.from.iter().any(|option| option.name == *name))
    };
    if choices.iter().any(has_all) {
        return;
    }
    choices.push(ClassChoice {
        feature: feature.to_owned(),
        kind: ClassChoiceKind::Option,
        counts: from_level(first, 1),
        from: names
            .into_iter()
            .map(|name| ChoiceOption {
                name,
                level: None,
                needs: None,
            })
            .collect(),
    });
}

/// Takes the features of a subclass apart. The first one has the name of the
/// subclass, says what it is about and refers to the others.
struct Unfold<'a, 'out> {
    library: &'a Library,
    own: [&'a str; 2],
    intro: &'out mut Vec<String>,
    features: &'out mut Vec<Feature>,
    notes: &'out mut Vec<String>,
}

impl Unfold<'_, '_> {
    fn feature(&mut self, reference: &str, depth: usize) {
        let name = reference.split('|').next().unwrap_or_default().trim();
        let level = level_of(reference, 5).unwrap_or(1).clamp(1, MAX_LEVEL);
        let Some(record) = self.library.subclass_feature(reference) else {
            self.notes
                .push(format!("the text of {name} is not in these files"));
            self.add(level, name, String::new(), None);
            return;
        };
        let is_own = self.own.iter().any(|own| {
            let own = slugify(own);
            !own.is_empty() && slugify(name) == own
        });
        let own_names: &[&str] = if is_own { &self.own } else { &[] };
        let (before, named) = split(&record["entries"], own_names);
        // References to features at the top are features of their own.
        let is_reference = |entry: &&Value| field(entry, "type") == "refSubclassFeature";
        let (references, before): (Vec<&Value>, Vec<&Value>) =
            before.into_iter().partition(is_reference);
        let writer = Writer::new(self.library);
        let own_text = writer.text(&before.into_iter().cloned().collect(), 4);
        if is_own {
            self.intro.push(own_text);
            for (name, entry) in named {
                let text = writer.text(&entry["entries"], 4);
                let options = options_in(self.library, &entry["entries"]);
                self.add(level, name, text, options);
            }
        } else {
            let named = named.into_iter().map(|(_, entry)| entry.clone());
            let text = joined(
                [own_text, writer.text(&named.collect(), 4)].into_iter(),
                "\n\n",
            );
            if !text.is_empty() || references.is_empty() {
                let options = options_in(self.library, &record["entries"]);
                self.add(level, name, text, options);
            }
        }
        // More steps than there are levels are a circle.
        if depth < usize::from(MAX_LEVEL) {
            for reference in references {
                self.feature(field(reference, "subclassFeature"), depth + 1);
            }
        }
    }

    fn add(
        &mut self,
        level: u8,
        name: &str,
        text: String,
        options: Option<(u8, Vec<ChoiceOption>)>,
    ) {
        let name = plain(name).trim().trim_end_matches(['.', ':']).to_owned();
        let is_known = |feature: &Feature| feature.name == name && feature.level == level;
        if !self.features.iter().any(is_known) {
            self.features.push(Feature {
                level,
                name,
                text,
                options,
            });
        }
    }
}

/// The spells a subclass always has, by the level that brings them, and the
/// names among which the player chooses one group of them.
fn always_prepared(
    library: &Library,
    groups: &Value,
    first: u8,
) -> (Vec<SubclassSpells>, Vec<String>) {
    let groups = groups.as_array().map_or(&[][..], Vec::as_slice);
    let mut found: Vec<SubclassSpells> = Vec::new();
    let mut names = Vec::new();
    for group in groups {
        let name = plain(field(group, "name"));
        let name = (groups.len() > 1 && !name.is_empty()).then_some(name);
        for kind in ["prepared", "known", "innate"] {
            for (level, list) in group[kind].as_object().into_iter().flatten() {
                let level = level.parse().unwrap_or(first);
                for spell in spell_names(library, list, false) {
                    let line = found
                        .iter_mut()
                        .find(|line| line.level == level && line.option == name);
                    match line {
                        Some(line) if line.spells.contains(&spell) => {}
                        Some(line) => line.spells.push(spell),
                        None => found.push(SubclassSpells {
                            level,
                            spells: vec![spell],
                            option: name.clone(),
                        }),
                    }
                }
            }
        }
        names.extend(name);
    }
    found.sort_by_key(|line| line.level);
    names.retain(|name| found.iter().any(|line| line.option.as_ref() == Some(name)));
    (found, names)
}

/// The names of the spells in a list, whatever it says about how often each can
/// be cast. Choices of spells are left out. With `cantrips`, only those that
/// are marked as one.
pub(super) fn spell_names(library: &Library, list: &Value, cantrips: bool) -> Vec<String> {
    match list {
        Value::String(written) => {
            let is_cantrip = written.contains("#c");
            let reference = written.split('#').next().unwrap_or_default();
            if cantrips && !is_cantrip {
                return Vec::new();
            }
            let own = library.named("spell", reference);
            let name = own.map_or_else(|| title(reference), |own| field(own, "name").to_owned());
            vec![name]
        }
        Value::Array(list) => list
            .iter()
            .flat_map(|one| spell_names(library, one, cantrips))
            .collect(),
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, value)| !matches!(key.as_str(), "choose" | "count") || value.is_array())
            .flat_map(|(_, one)| spell_names(library, one, cantrips))
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

/// `protection from energy|phb` as `Protection from Energy`.
fn title(reference: &str) -> String {
    let name = reference.split('|').next().unwrap_or_default().trim();
    let words = name.split(' ').enumerate().map(|(at, word)| {
        if at > 0 && SMALL_WORDS.contains(&word) {
            return word.to_owned();
        }
        // As in `Blindness/Deafness`.
        let mut starts = true;
        word.chars()
            .map(|letter| {
                let first = std::mem::replace(&mut starts, matches!(letter, '/' | '-'));
                if first {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                }
            })
            .collect()
    });
    words.collect::<Vec<String>>().join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A class with one subclass, and options for both.
    fn library() -> Library {
        let of_class = |name: &str, level: u8, entries: Value| {
            json!({ "name": name, "source": "X", "className": "Brute", "classSource": "X",
                "level": level, "entries": entries })
        };
        let of_subclass = |name: &str, level: u8, entries: Value| {
            json!({ "name": name, "source": "X", "className": "Brute", "classSource": "X",
                "subclassShortName": "Lion", "subclassSource": "X", "level": level, "entries": entries,
                "armorProficiencies": [{ "heavy": name == "Mane" }] })
        };
        let file = json!({
            "classFeature": [
                of_class("Rage", 1, json!(["You rage."])),
                of_class("Path", 3, json!(["Choose one."])),
                of_class("Path Feature", 6, json!(["More."])),
                of_class("Ability Score Improvement", 4, json!(["At 4th level."])),
                of_class("Ability Score Improvement", 8, json!(["At 8th level."])),
                of_class("Rage", 5, json!(["You rage more."])),
                of_class("Rage", 7, json!(["You rage."])),
                of_class("Tricks", 2, json!([
                    "Learn some.",
                    { "type": "entries", "entries": [
                        { "type": "options", "entries": ["no count"] },
                        { "type": "options", "count": 1, "entries": [
                            { "type": "refOptionalfeature", "optionalfeature": "Growl|X" },
                            { "type": "refClassFeature", "classFeature": "Rage|Brute|X|1" },
                            { "type": "entries", "name": "Stare", "entries": ["You stare."] },
                            "nothing",
                        ] },
                    ] },
                ])),
            ],
            "subclassFeature": [
                of_subclass("Path of the Lion", 3, json!([
                    "Lions roar.",
                    { "name": "Mane", "type": "entries", "entries": ["It is long."] },
                    { "type": "refSubclassFeature", "subclassFeature": "Roar|Brute|X|Lion|X|3" },
                    { "type": "refSubclassFeature", "subclassFeature": "Lost|Brute|X|Lion|X|3" },
                ])),
                of_subclass("Mane", 3, json!(["It is long."])),
                of_subclass("Roar", 3, json!([
                    "Loud.", { "name": "Louder", "entries": ["Very."] },
                    { "type": "refSubclassFeature", "subclassFeature": "Roar|Brute|X|Lion|X|3" },
                ])),
                of_subclass("Later", 6, json!([
                    { "type": "refSubclassFeature", "subclassFeature": "Bite|Brute|X|Lion|X|6" },
                ])),
                json!({ "name": "Bite", "source": "X", "className": "Brute", "classSource": "X",
                    "subclassShortName": "Lion", "subclassSource": "X", "level": 6, "entries": ["Sharp."],
                    "languageProficiencies": [{ "giant": true }],
                    "skillProficiencies": [{ "choose": { "from": ["arcana"], "count": 1 } }] }),
            ],
            "optionalfeature": [
                { "name": "Growl", "source": "X", "featureType": ["B:T"], "entries": ["Grr."],
                  "prerequisite": [{ "level": 5 }] },
                { "name": "Howl", "source": "X", "featureType": ["B:T"], "entries": ["Woo."] },
                { "name": "Snarl", "source": "X", "featureType": ["B:M"], "entries": ["Rrr."] },
            ],
            "spell": [{ "name": "Lion's Roar", "source": "X" }],
        });
        let mut library = Library::default();
        library.add(file.as_object().expect("a file").clone());
        library
    }

    fn brute() -> Value {
        json!({
            "name": "Brute", "source": "X", "hd": { "number": 1, "faces": 12 }, "proficiency": ["str", "con"],
            "classFeatures": [
                "Rage|Brute|X|1", "Tricks|Brute|X|2",
                { "classFeature": "Path|Brute|X|3", "gainSubclassFeature": true },
                "Ability Score Improvement|Brute|X|4", "Rage|Brute|X|5",
                { "classFeature": "Path Feature|Brute|X|6", "gainSubclassFeature": true },
                "Rage|Brute|X|7", "Ability Score Improvement|Brute|X|8",
                "Gone|Brute|X|9", "Broken|Brute|X",
            ],
            "optionalfeatureProgression": [
                { "name": "Tricks", "featureType": ["B:T"], "progression": { "2": 1, "9": 2 } },
                { "name": "Moods", "featureType": ["B:M"], "progression": [0, 1] },
                { "name": "Dice", "featureType": ["B:D"], "progression": [3] },
                { "name": "Fighting Style", "featureType": ["FS:F"], "progression": { "*": 1 } },
            ],
            "classTableGroups": [
                { "colLabels": ["{@b Dice}", "Luck"], "rows": [[{ "type": "dice", "toRoll": [{ "number": 1, "faces": 6 }] }, 1], [2]] },
                { "title": "Spell Slots per Spell Level", "colLabels": ["1st"], "rows": [[2]] },
            ],
            "classSpells": ["bless|phb", "blindness/deafness", "lion's roar|x"],
            "startingProficiencies": {
                "armor": ["light", { "proficiency": "medium", "optional": true }, "{@item shield|phb|shields}"],
                "weapons": ["simple", "{@item net|phb|nets}"],
                "tools": ["Choose one type of artisan's tools", "thieves' tools", "one of a, b of your choice"],
                "skills": [{ "choose": { "from": ["athletics"], "count": 2 } }],
            },
            "startingEquipment": { "default": ["a {@item torch|phb}"] },
            "multiclassing": {
                "requirements": { "str": 13, "or": [{ "dex": 13, "wis": 13 }], "entries": ["more"] },
                "proficienciesGained": { "armor": ["light"], "skills": [{ "medicine": true }] },
            },
            "casterProgression": "1/2", "spellcastingAbility": "wis",
            "cantripProgression": [2], "preparedSpellsProgression": [2, 3], "spellsKnownProgressionFixed": [6, 2, 2],
        })
    }

    #[test]
    fn a_class_has_its_levels_choices_and_numbers() {
        let entry = class(&library(), &brute()).expect("a class");

        let ContentData::Class(data) = &entry.data else {
            panic!("{:?} is no class", entry.data);
        };
        assert_eq!(
            (data.hit_die, &*data.saves),
            (12, &[Ability::Strength, Ability::Constitution][..])
        );
        let features: Vec<(u8, &str, ClassFeatureKind)> = data
            .features
            .iter()
            .map(|feature| (feature.level, &*feature.name, feature.kind))
            .collect();
        assert_eq!(
            features,
            [
                (1, "Rage", ClassFeatureKind::Feature),
                (2, "Tricks", ClassFeatureKind::Feature),
                (3, "Path", ClassFeatureKind::Subclass),
                (
                    4,
                    "Ability Score Improvement",
                    ClassFeatureKind::AbilityScores
                ),
                (5, "Rage (5th level)", ClassFeatureKind::Improvement),
                (6, "Path Feature", ClassFeatureKind::Subclass),
                (7, "Rage", ClassFeatureKind::Improvement),
                (
                    8,
                    "Ability Score Improvement",
                    ClassFeatureKind::AbilityScores
                ),
                (9, "Gone", ClassFeatureKind::Feature),
            ]
        );
        let choices: Vec<(&str, usize, usize, Vec<&str>)> = data
            .choices
            .iter()
            .map(|choice| {
                let names = choice.from.iter().map(|option| &*option.name).collect();
                (
                    &*choice.feature,
                    choice.count_at(1),
                    choice.count_at(20),
                    names,
                )
            })
            .collect();
        assert_eq!(
            choices,
            [
                ("Tricks", 0, 2, vec!["Growl", "Howl"]),
                ("Moods", 0, 1, vec!["Snarl"]),
                ("Fighting Style", 1, 1, vec![]),
            ]
        );
        assert_eq!(
            data.training.armor,
            ["light armor", "medium armor", "shields"]
        );
        assert_eq!(data.training.weapons, ["simple weapons", "nets"]);
        assert_eq!(data.training.tools.len(), 2);
        assert_eq!(data.training.choices[0].from, ["artisan's tools"]);
        assert_eq!(data.skills.as_ref().map(|skills| skills.choose), Some(2));
        assert_eq!(data.equipment[0].options[0].items[0].name, "Torch");
        let multiclass = data.multiclass.as_ref().expect("a rule");
        assert_eq!(multiclass.requires.len(), 2);
        assert_eq!(
            multiclass.requires[1].any_of,
            [Ability::Dexterity, Ability::Wisdom]
        );
        assert_eq!(
            multiclass.skills.as_ref().map(|skills| skills.from.len()),
            Some(1)
        );
        let magic = data.spellcasting.as_ref().expect("spells");
        assert_eq!(magic.progression, CasterProgression::Half);
        assert_eq!(
            (&*magic.spells, &*magic.spellbook),
            (&[2, 3][..], &[6, 8, 10][..])
        );
        assert_eq!(entry.notes.len(), 3, "{:?}", entry.notes);
    }

    #[test]
    fn expertise_adds_up_over_the_levels() {
        // Arrange
        let feature = |name: &str, level: u8, text: &str| {
            json!({ "name": name, "source": "X", "className": "Sneak", "classSource": "X",
                "level": level, "entries": [text] })
        };
        let file = json!({ "classFeature": [
            feature("Expertise", 1, "At 1st level, choose two of your skills, or one and a tool."),
            feature("Expertise", 6, "At 6th level, you can choose two more."),
            feature("Expertise", 9, "You gain it in three more skills."),
            feature("Expertise", 12, "ONE more skill counts twice."),
            feature("Expertise", 3, "Some skills count twice."),
            feature("Tool Expertise", 2, "Choose one of your tools."),
        ] });
        let mut library = Library::default();
        library.add(file.as_object().expect("a file").clone());
        let choices = |features: Value| {
            let record = json!({ "name": "Sneak", "source": "X", "hd": { "faces": 8 },
                "classFeatures": features });
            let ContentData::Class(data) = class(&library, &record).expect("a class").data else {
                panic!("it is a class");
            };
            data.choices
        };

        // Act
        let sneak = choices(json!([
            "Expertise|Sneak|X|1",
            "Tool Expertise|Sneak|X|2",
            "Expertise|Sneak|X|6",
            "Expertise|Sneak|X|9",
            "Expertise|Sneak|X|12",
        ]));
        let silent = choices(json!(["Expertise|Sneak|X|3"]));
        let without = choices(json!(["Tool Expertise|Sneak|X|2"]));

        // Assert
        assert_eq!(sneak.len(), 1, "{sneak:?}");
        let choice = &sneak[0];
        assert_eq!(choice.kind, ClassChoiceKind::Expertise);
        let counts = [1, 5, 6, 8, 9, 20].map(|level| choice.count_at(level));
        assert_eq!(counts, [2, 2, 4, 4, 7, 8]);
        assert_eq!([2, 3].map(|level| silent[0].count_at(level)), [0, 2]);
        assert!(without.is_empty());
    }

    #[test]
    fn the_text_of_a_class_has_a_heading_for_each_feature_and_option() {
        let text = class(&library(), &brute()).expect("a class").description;

        for part in [
            "### Rage\n\nYou rage.\n\n### Tricks\n\nLearn some.",
            "#### Growl\n\n*Prerequisite: 5th level*\n\nGrr.",
            "#### Howl\n\nWoo.\n\n### Path\n\nChoose one.\n\n### Ability Score Improvement\n\nAt 4th level.\n\n### Rage (5th level)",
            "### Moods\n\n#### Snarl\n\nRrr.",
            "### Brute by level\n\n| Level | Dice | Luck |\n|---|---|---|\n| 1st | 1d6 | 1 |\n| 2nd | 2 |  |\n| 3rd |  |  |",
            "### Brute spells\n\nBless, Blindness/Deafness, Lion's Roar",
        ] {
            assert!(text.contains(part), "{part}\n\nis not in\n\n{text}");
        }
        assert!(!text.contains("At 8th level."), "{text}");
    }

    #[test]
    fn a_class_without_a_hit_die_is_none() {
        let wrong = class(&Library::default(), &json!({ "name": "Pet" }));

        assert!(wrong.is_err_and(|why| why.contains("hit die")));
    }

    #[test]
    fn spellcasting_needs_an_ability_and_slots() {
        let cast = |progression: &str, ability: &str| {
            let mut notes = Vec::new();
            let record = json!({
                "casterProgression": progression, "spellcastingAbility": ability,
                "spellsKnownProgression": [1],
            });
            (
                spellcasting(&record, &mut notes).map(|magic| magic.progression),
                notes.len(),
            )
        };

        assert_eq!(cast("full", "int"), (Some(CasterProgression::Full), 0));
        assert_eq!(cast("1/3", "int"), (Some(CasterProgression::Third), 0));
        assert_eq!(cast("pact", "cha"), (Some(CasterProgression::Pact), 0));
        assert_eq!(cast("artificer", "int"), (Some(CasterProgression::Half), 0));
        assert_eq!(cast("full", ""), (None, 1));
        assert_eq!(cast("", "int"), (None, 1));
        assert_eq!(cast("", ""), (None, 0));
    }

    #[test]
    fn a_subclass_is_taken_apart_into_its_features() {
        let entry = subclass(
            &library(),
            &json!({
                "name": "Path of the Lion", "shortName": "Lion", "source": "X",
                "className": "Brute", "classSource": "X",
                "subclassFeatures": ["Path of the Lion|Brute|X|Lion|X|3", "Later|Brute|X|Lion|X|6"],
                "subclassSpells": ["bless|phb"], "casterProgression": "1/3",
                "additionalSpells": [
                    { "name": "Sun", "prepared": { "3": ["light#c", { "daily": { "1": ["light#c", "fly"] } }] },
                      "expanded": { "s1": ["bless", "shield"] } },
                    { "name": "Moon", "known": { "_": ["darkness", { "choose": "level=0", "count": 1 }] } },
                    { "name": "Star", "expanded": { "s1": ["sleep"] } },
                ],
            }),
        );

        let ContentData::Subclass(data) = &entry.data else {
            panic!("{:?} is no subclass", entry.data);
        };
        let features: Vec<(u8, &str)> = data
            .features
            .iter()
            .map(|feature| (feature.level, &*feature.name))
            .collect();
        assert_eq!(
            features,
            [(3, "Mane"), (3, "Roar"), (3, "Lost"), (6, "Bite")]
        );
        assert_eq!(
            entry.description,
            "Lions roar.\n\n### Mane\n\nIt is long.\n\n### Roar\n\nLoud.\n\n#### Louder\n\nVery.\n\n\
             ### Lost\n\n\n\n### Bite\n\nSharp."
        );
        let spells: Vec<(u8, Option<&str>, &[String])> = data
            .spells
            .iter()
            .map(|line| (line.level, line.option.as_deref(), &*line.spells))
            .collect();
        assert_eq!(
            spells,
            [
                (3, Some("Sun"), &["Light".to_owned(), "Fly".to_owned()][..]),
                (3, Some("Moon"), &["Darkness".to_owned()][..]),
            ]
        );
        assert_eq!(data.spell_list, ["Bless", "Shield", "Sleep"]);
        assert_eq!(data.training.armor, ["heavy armor"]);
        assert_eq!(data.training.languages, ["Giant"]);
        let choices: Vec<(&str, ClassChoiceKind, usize)> = data
            .choices
            .iter()
            .map(|choice| (&*choice.feature, choice.kind, choice.count_at(6)))
            .collect();
        assert_eq!(
            choices,
            [
                ("Mane", ClassChoiceKind::Option, 1),
                ("Bite", ClassChoiceKind::Skill, 1)
            ]
        );
        assert_eq!(entry.notes.len(), 2, "{:?}", entry.notes);
    }

    #[test]
    fn names_that_a_choice_has_are_not_added_again() {
        let option = |name: &str| ChoiceOption {
            name: name.to_owned(),
            level: None,
            needs: None,
        };
        let mut choices = vec![ClassChoice {
            feature: "Coven".to_owned(),
            kind: ClassChoiceKind::Option,
            counts: vec![1],
            from: vec![option("Black"), option("White")],
        }];

        add_options(&mut choices, "Other", 1, vec!["White".to_owned()]);

        assert_eq!(choices.len(), 1);
    }

    #[test]
    fn spells_have_their_printed_names() {
        let library = library();
        let names = |list: Value, cantrips| spell_names(&library, &list, cantrips);

        assert_eq!(
            names(
                json!(["protection from energy|phb", "green-flame blade#c", 5]),
                false
            ),
            ["Protection from Energy", "Green-Flame Blade"]
        );
        assert_eq!(names(json!(["bless", "light#c|phb"]), true), ["Light"]);
    }
}
