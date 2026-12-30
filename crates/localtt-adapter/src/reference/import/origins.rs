//! What races, backgrounds and first classes give, out of their sentences.

use localtt_core::types::{Coins, Size, Skill};
use localtt_engine::content::{
    BackgroundData,
    Characteristics,
    EquipmentLine,
    EquipmentOption,
    RaceCantrip,
    RaceData,
    SkillChoice,
    Training,
    TrainingChoice,
    TrainingKind,
    TraitOptions,
};
use serde_json::Value;

use crate::reference::import::{
    choices::rows,
    open5e::{ability_named, optional_text},
    supplies::{Names, without_remarks},
};

/// Languages that a class teaches in one of its features.
const CLASS_LANGUAGES: [(&str, &str); 2] =
    [("Druidic", "Druidic"), ("Thieves' Cant", "Thieves' Cant")];

/// The parts of a race record in the order the rules print them. Those with
/// `true` are traits that belong on the sheet.
const RACE_PARTS: [(&str, bool); 8] = [
    ("asi-desc", false),
    ("age", false),
    ("alignment", false),
    ("size", false),
    ("speed-desc", false),
    ("languages", false),
    ("vision", true),
    ("traits", true),
];

/// One trait: its name and its text.
type Trait = (String, String);

/// The data of a race, or of a subrace of `parent`.
pub(super) fn race_data(record: &Value, parent: Option<&str>) -> RaceData {
    let part = |key: &str| optional_text(record, key).unwrap_or_default();
    let mut race = RaceData {
        of: parent.map(str::to_owned),
        size: size(&part("size")),
        speed_ft: record["speed"]["walk"]
            .as_i64()
            .and_then(|feet| i32::try_from(feet).ok()),
        senses: number_before(&part("vision"), " feet")
            .map(|feet| format!("darkvision {feet} ft."))
            .unwrap_or_default(),
        ..RaceData::default()
    };
    for increase in record["asi"].as_array().into_iter().flatten() {
        let points = increase["value"]
            .as_u64()
            .and_then(|points| u8::try_from(points).ok())
            .unwrap_or(1);
        for name in increase["attributes"].as_array().into_iter().flatten() {
            match name.as_str().and_then(ability_named) {
                Some(ability) => {
                    race.abilities.insert(ability, points);
                }
                None => race.free_abilities += 1,
            }
        }
    }
    let spoken = part("languages");
    learn_languages(&spoken, &mut race.training);
    for (name, text) in RACE_PARTS
        .iter()
        .filter(|(_, listed)| *listed)
        .flat_map(|(key, _)| traits(&part(key)))
    {
        learn(&text, &mut race.training);
        race.hit_points += hit_points(&text);
        race.cantrips.extend(cantrip(&text));
        let options: Vec<String> = if text.contains("Choose one") {
            rows(&text)
                .into_iter()
                .map(|(name, kind)| format!("{name} ({})", kind.to_lowercase()))
                .collect()
        } else {
            Vec::new()
        };
        if !options.is_empty() {
            race.options.push(TraitOptions {
                name: name.clone(),
                from: options,
            });
        }
        race.traits.push(name);
    }
    race
}

/// The text of a race, with a heading for each trait so that it can be found.
pub(super) fn race_text(desc: &str, record: &Value) -> String {
    let mut text = desc.trim_end().to_owned();
    for (key, _) in RACE_PARTS {
        let part = optional_text(record, key).unwrap_or_default();
        let named = traits(&part);
        // A part without names stays as it is.
        if named.is_empty() && !part.trim().is_empty() {
            text.push_str(&format!("\n\n{}", part.trim()));
        }
        for (name, body) in named {
            text.push_str(&format!("\n\n### {name}\n\n{body}"));
        }
    }
    text
}

/// Splits paragraphs that start like `**_Darkvision._** `. What stands before
/// the first of them, a table, goes to the trait it is called after.
fn traits(text: &str) -> Vec<Trait> {
    let mut parts = text.split("**_");
    let before = parts.next().unwrap_or_default().trim();
    let mut found: Vec<Trait> = parts
        .filter_map(|part| {
            let (name, body) = part.split_once("_**")?;
            let name = name.trim().trim_end_matches('.');
            Some((name.to_owned(), body.trim().to_owned()))
        })
        .collect();
    if let Some((title, table)) = before
        .strip_prefix("**")
        .and_then(|rest| rest.split_once("**"))
        && let Some((_, body)) = found.iter_mut().find(|(name, _)| name == title.trim())
    {
        body.push_str("\n\n");
        body.push_str(table.trim());
    }
    found
}

fn size(text: &str) -> Option<Size> {
    let name = text.rsplit("ize is ").next()?.trim().trim_end_matches('.');
    serde_json::from_value(Value::String(name.to_lowercase())).ok()
}

/// The number right before `unit`.
fn number_before(text: &str, unit: &str) -> Option<i32> {
    let before = text.split_once(unit)?.0;
    before.rsplit(' ').next()?.parse().ok()
}

/// The text between `start` and the end of its sentence.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = text.split_once(start)?.1;
    Some(rest.split_once('.').map_or(rest, |(sentence, _)| sentence))
}

/// The names in `smith's tools, brewer's supplies, or mason's tools`.
fn listed(text: &str) -> Vec<String> {
    text.replace(" and ", ", ")
        .replace(" or ", ", ")
        .split(',')
        .map(|name| name.trim().trim_start_matches("the "))
        .map(|name| {
            name.strip_prefix("and ")
                .or_else(|| name.strip_prefix("or "))
                .unwrap_or(name)
                .trim()
                .to_owned()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

fn number(word: &str) -> Option<u8> {
    match word.to_lowercase().as_str() {
        "a" | "an" | "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        digits => digits.parse().ok(),
    }
}

/// Adds the languages of `You can speak, read, and write Common and one extra
/// language of your choice.`
fn learn_languages(text: &str, training: &mut Training) {
    let Some(names) = after(text, "speak, read, and write ") else {
        return;
    };
    for name in listed(names) {
        if name.contains("of your choice") {
            training.choices.push(TrainingChoice {
                kind: TrainingKind::Language,
                choose: name.split(' ').next().and_then(number).unwrap_or(1),
                from: Vec::new(),
            });
        } else {
            training.languages.push(name);
        }
    }
}

/// Adds the proficiencies and languages that the text of a trait gives.
fn learn(text: &str, training: &mut Training) {
    learn_languages(text, training);
    if let Some((name, _)) =
        after(text, "proficiency in the ").and_then(|text| text.split_once(" skill"))
    {
        let skill = Value::String(name.to_lowercase().replace(' ', "_"));
        training
            .skills
            .extend(serde_json::from_value::<Skill>(skill));
    }
    if let Some(choose) = after(text, "proficiency in ")
        .filter(|text| text.contains("skills of your choice"))
        .and_then(|text| number(text.split(' ').next()?))
    {
        training.skill_choice = Some(SkillChoice {
            choose,
            from: Vec::new(),
        });
    }
    let Some(names) = after(text, "proficiency with ") else {
        return;
    };
    if let Some((_, names)) = names.split_once("tools of your choice: ") {
        training.choices.push(TrainingChoice {
            kind: TrainingKind::Tool,
            choose: 1,
            from: listed(names),
        });
        return;
    }
    // "Artisan's tools (tinker's tools)" means those in parentheses.
    let names = names
        .split_once('(')
        .map_or(names, |(_, inside)| inside.trim_end_matches(')'));
    for name in listed(names) {
        if name.contains(" of your choice") {
            continue;
        } else if name.ends_with("armor") || name == "shields" {
            training.armor.push(name);
        } else if ["tools", "kit", "supplies"]
            .iter()
            .any(|tool| name.ends_with(tool))
        {
            training.tools.push(name);
        } else {
            training.weapons.push(name);
        }
    }
}

/// How much the hit point maximum grows with every level.
fn hit_points(text: &str) -> u8 {
    let every_level =
        text.contains("every time you gain a level") || text.contains("whenever you gain a level");
    after(text, "hit point maximum increases by ")
        .filter(|_| every_level)
        .and_then(|text| number(text.split([' ', ',']).next()?))
        .unwrap_or(0)
}

/// The cantrip of `You know one cantrip of your choice from the wizard spell
/// list` or `You know the *thaumaturgy* cantrip`.
fn cantrip(text: &str) -> Option<RaceCantrip> {
    let known = after(text, "You know ")?;
    let ability = text
        .split_once(" is your spellcasting ability")
        .and_then(|(before, _)| ability_named(before.rsplit([' ', '\n']).next()?))?;
    let class = known
        .split_once("from the ")
        .and_then(|(_, list)| list.split_once(" spell list"))
        .map(|(class, _)| title(class));
    let name = known
        .strip_suffix(" cantrip")
        .and_then(|name| name.strip_prefix("the "))
        .map(|name| title(name.trim_matches('*')));
    (class.is_some() || name.is_some()).then_some(RaceCantrip {
        name,
        class,
        ability,
    })
}

/// Capitalizes the first letter.
fn title(name: &str) -> String {
    let mut characters = name.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// What a subclass trains besides skills, which are one of its choices.
pub(super) fn subclass_training(text: &str) -> Training {
    let mut training = Training::default();
    learn_languages(text, &mut training);
    let mut found = Training::default();
    learn(text, &mut found);
    Training {
        armor: found.armor,
        languages: training.languages,
        ..Training::default()
    }
}

/// How much a subclass adds to the hit points of every level.
pub(super) fn subclass_hit_points(text: &str) -> u8 {
    hit_points(text)
}

/// The proficiencies of a class, from its lists `Light armor, shields` and
/// `Three musical instruments of your choice`.
pub(super) fn class_training(features: &Value) -> Training {
    let list = |key: &str| {
        let text = without_remarks(&optional_text(features, key).unwrap_or_default());
        listed(&text.to_lowercase())
            .into_iter()
            .filter(|name| name != "none")
            .collect::<Vec<String>>()
    };
    let desc = optional_text(features, "desc").unwrap_or_default();
    let mut training = Training {
        armor: list("prof-armor"),
        weapons: list("prof-weapons"),
        tools: Vec::new(),
        languages: CLASS_LANGUAGES
            .iter()
            .filter(|(feature, _)| desc.contains(&format!("### {feature}")))
            .map(|(_, language)| (*language).to_owned())
            .collect(),
        ..Training::default()
    };
    let tools = optional_text(features, "prof-tools").unwrap_or_default();
    match tool_choice(&tools) {
        Some(choice) => training.choices.push(choice),
        None => training.tools = list("prof-tools"),
    }
    training
}

/// Reads `Three musical instruments of your choice` and `Choose one type of
/// artisan's tools or one musical instrument`.
pub(super) fn tool_choice(text: &str) -> Option<TrainingChoice> {
    let lower = text.to_lowercase();
    let list = lower
        .strip_suffix(" of your choice")
        .or_else(|| lower.strip_prefix("choose "))?;
    let mut choose = 0;
    let from = list
        .split(" or ")
        .map(|group| {
            let (count, group) = group.split_once(' ').unwrap_or(("one", group));
            choose = number(count).unwrap_or(1);
            let group = group.trim_start_matches("type of ");
            group
                .strip_suffix("instruments")
                .map_or_else(|| group.to_owned(), |kind| format!("{kind}instrument"))
        })
        .collect();
    Some(TrainingChoice {
        kind: TrainingKind::Tool,
        choose,
        from,
    })
}

/// The lines of the starting equipment of a class, such as `* (*a*) a mace or
/// (*b*) a warhammer (if proficient)`.
pub(super) fn class_equipment(text: &str, names: &Names) -> Vec<EquipmentLine> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("* "))
        .map(|line| {
            let line = line.replace('*', "");
            // The letters only count the options off.
            let options = ["(a)", "(b)", "(c)", "(d)"]
                .iter()
                .fold(line, |line, letter| line.replace(letter, "\n"));
            let options = options
                .lines()
                .map(|option| {
                    let option = option.trim().trim_end_matches(" or");
                    option.trim_end_matches(',')
                })
                .filter(|option| !option.is_empty())
                .map(|option| EquipmentOption {
                    items: names.list(option),
                    if_proficient: option.contains("(if proficient)"),
                })
                .collect();
            EquipmentLine { options }
        })
        .collect()
}

/// The data of a background.
pub(super) fn background_data(record: &Value, names: &Names) -> BackgroundData {
    let part = |key: &str| optional_text(record, key).unwrap_or_default();
    let skills = part("skill-proficiencies");
    // What follows is the player's choice and only stands in the text.
    let certain = skills.split("either ").next().unwrap_or_default();
    let mut training = Training {
        skills: listed(certain)
            .iter()
            .filter_map(|name| {
                let name = name.to_lowercase().replace(' ', "_");
                serde_json::from_value(Value::String(name)).ok()
            })
            .collect(),
        ..Training::default()
    };
    let tools = part("tool-proficiencies").to_lowercase();
    match tool_choice(&tools) {
        Some(choice) => training.choices.push(choice),
        None => training.tools = listed(&tools),
    }
    let languages = part("languages");
    match languages.strip_suffix(" of your choice") {
        Some(count) => training.choices.push(TrainingChoice {
            kind: TrainingKind::Language,
            choose: count.split(' ').next().and_then(number).unwrap_or(1),
            from: Vec::new(),
        }),
        None => training.languages = listed(&languages),
    }
    let equipment = without_remarks(&part("equipment"));
    let mut coins = Coins::default();
    let mut fixed = Vec::new();
    let mut lines = Vec::new();
    for item in equipment.split(", ") {
        let item = item.trim_start_matches("and ");
        let item = match item.split_once(" containing ") {
            Some((pouch, money)) => {
                coins.gp = number_before(money, " gp").unwrap_or(0);
                pouch
            }
            None => item,
        };
        if item.contains(" or ") {
            let options = item.split(" or ").map(|option| EquipmentOption {
                items: names.list(option),
                if_proficient: false,
            });
            lines.push(EquipmentLine {
                options: options.collect(),
            });
        } else {
            fixed.extend(names.list(item));
        }
    }
    if !fixed.is_empty() {
        let options = vec![EquipmentOption {
            items: fixed,
            if_proficient: false,
        }];
        lines.push(EquipmentLine { options });
    }
    BackgroundData {
        training,
        feature: part("feature-name"),
        equipment: lines,
        coins,
        characteristics: characteristics(&part("suggested-characteristics")),
    }
}

/// The suggestions in the tables of a background, by the head of their second
/// column.
fn characteristics(text: &str) -> Characteristics {
    let mut found = Characteristics::default();
    for table in text.split("\n\n").map(str::trim) {
        let Some(head) = table.lines().next().and_then(|row| row.split('|').nth(2)) else {
            continue;
        };
        let suggestions = match head.trim() {
            "Personality Trait" => &mut found.personality,
            "Ideal" => &mut found.ideals,
            "Bond" => &mut found.bonds,
            "Flaw" => &mut found.flaws,
            _ => continue,
        };
        suggestions.extend(
            rows(table)
                .into_iter()
                .map(|(_, text)| text.replace('*', "")),
        );
    }
    found
}

/// The text of a background with its feature and its tables under headings.
pub(super) fn background_text(record: &Value) -> String {
    let part = |key: &str| optional_text(record, key).filter(|text| !text.trim().is_empty());
    let mut text = part("desc").unwrap_or_default().trim_end().to_owned();
    let facts: Vec<String> = [
        ("Skill proficiencies", "skill-proficiencies"),
        ("Tool proficiencies", "tool-proficiencies"),
        ("Languages", "languages"),
        ("Equipment", "equipment"),
    ]
    .iter()
    .filter_map(|(title, key)| Some(format!("- **{title}:** {}", part(key)?)))
    .collect();
    if !facts.is_empty() {
        text.push_str("\n\n");
        text.push_str(&facts.join("\n"));
    }
    if let (Some(name), Some(feature)) = (part("feature-name"), part("feature-desc")) {
        text.push_str(&format!("\n\n### {name}\n\n{}", feature.trim_end()));
    }
    if let Some(tables) = part("suggested-characteristics") {
        text.push_str(&format!(
            "\n\n### Suggested Characteristics\n\n{}",
            tables.trim_end()
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use localtt_core::types::Ability;
    use serde_json::json;

    use super::*;
    use crate::reference::import::supplies::tests::entries;

    fn names() -> Names {
        Names::new(&entries(&[
            ("Amulet", "holy symbol"),
            ("Book", ""),
            ("Clothes, Common", ""),
            ("Longsword", "martial melee weapon"),
            ("Mace", "simple melee weapon"),
            ("Pouch", ""),
            ("Shield", "shield"),
        ]))
    }

    /// The options of each line, as `2 any martial weapon + 1 Shield`.
    fn written(lines: &[EquipmentLine]) -> Vec<Vec<String>> {
        let option = |option: &EquipmentOption| {
            let items = option.items.iter().map(|item| {
                let any = if item.any { "any " } else { "" };
                format!("{} {any}{}", item.count, item.name)
            });
            items.collect::<Vec<_>>().join(" + ")
        };
        lines
            .iter()
            .map(|line| line.options.iter().map(option).collect())
            .collect()
    }

    #[test]
    fn a_race_gives_what_its_sentences_say() {
        let record = json!({
            "name": "Half-Dwarf",
            "asi-desc": "**_Ability Score Increase._** Your scores increase.",
            "asi": [
                { "attributes": ["Constitution"], "value": 2 },
                { "attributes": ["Other"], "value": 1 },
                { "attributes": ["Other"], "value": 1 },
            ],
            "size": "**_Size._** You are stout. Regardless of that, your size is Medium.",
            "speed": { "walk": 25 },
            "languages": "**_Languages._** You can speak, read, and write Common, Dwarvish, and \
                          one extra language of your choice. Dwarvish is hard.",
            "vision": "**_Darkvision._** You can see in dim light within 60 feet of you.",
            "traits": "**_Keen Senses._** You have proficiency in the Perception skill.\n\n\
                       **_Versatility._** You gain proficiency in two skills of your choice.\n\n\
                       **_Training._** You have proficiency with the battleaxe, and warhammer.\n\n\
                       **_Tool Proficiency._** You gain proficiency with the artisan's tools of \
                       your choice: smith's tools, or mason's tools.\n\n\
                       **_Tinker._** You have proficiency with artisan's tools (tinker's tools). \
                       Using them takes an hour.\n\n\
                       **_Lore._** You are considered proficient in the History skill.\n\n\
                       **_Toughness._** Your hit point maximum increases by 1, and it increases \
                       by 1 every time you gain a level.",
        });

        let race = race_data(&record, None);

        assert_eq!(race.of, None);
        assert_eq!(race.abilities, BTreeMap::from([(Ability::Constitution, 2)]));
        assert_eq!(race.free_abilities, 2);
        assert_eq!((race.size, race.speed_ft), (Some(Size::Medium), Some(25)));
        assert_eq!(race.senses, "darkvision 60 ft.");
        assert_eq!(race.hit_points, 1);
        assert_eq!(
            race.traits,
            [
                "Darkvision",
                "Keen Senses",
                "Versatility",
                "Training",
                "Tool Proficiency",
                "Tinker",
                "Lore",
                "Toughness",
            ]
        );
        let training = race.training;
        assert_eq!(training.skills, [Skill::Perception]);
        assert_eq!(training.skill_choice.map(|choice| choice.choose), Some(2));
        assert_eq!(training.weapons, ["battleaxe", "warhammer"]);
        assert_eq!(training.tools, ["tinker's tools"]);
        assert_eq!(training.languages, ["Common", "Dwarvish"]);
        assert_eq!(
            training.choices,
            [
                TrainingChoice {
                    kind: TrainingKind::Language,
                    choose: 1,
                    from: Vec::new(),
                },
                TrainingChoice {
                    kind: TrainingKind::Tool,
                    choose: 1,
                    from: vec!["smith's tools".to_owned(), "mason's tools".to_owned()],
                },
            ]
        );
    }

    #[test]
    fn a_skill_can_have_several_words() {
        let mut training = Training::default();
        learn(
            "You have proficiency in the Sleight of Hand skill.",
            &mut training,
        );
        assert_eq!(training.skills, [Skill::SleightOfHand]);
    }

    #[test]
    fn a_table_before_the_traits_gives_the_options_of_its_trait() {
        let record = json!({
            "traits": "**Draconic Ancestry** \n\n| Dragon | Type | Breath |\n|---|---|---|\n\
                       | Black | Acid | line |\n| Gold | Fire | cone |\n\n\n\
                       **_Draconic Ancestry._** Choose one type of dragon from the table.\n\n\
                       **_Breath Weapon._** You can exhale.",
        });

        let race = race_data(&record, Some("Dragonborn"));

        assert_eq!(race.of.as_deref(), Some("Dragonborn"));
        assert_eq!(race.traits, ["Draconic Ancestry", "Breath Weapon"]);
        assert_eq!(
            race.options,
            [TraitOptions {
                name: "Draconic Ancestry".to_owned(),
                from: vec!["Black (acid)".to_owned(), "Gold (fire)".to_owned()],
            }]
        );
        let text = race_text("Proud.\n", &record);
        assert!(
            text.starts_with("Proud.\n\n### Draconic Ancestry\n\nChoose one"),
            "{text}"
        );
        assert!(text.contains("| Black | Acid | line |"), "{text}");
        assert!(
            text.ends_with("### Breath Weapon\n\nYou can exhale."),
            "{text}"
        );
    }

    #[test]
    fn a_race_can_know_a_cantrip() {
        assert_eq!(
            cantrip(
                "You know one cantrip of your choice from the wizard spell list. Intelligence \
                 is your spellcasting ability for it."
            ),
            Some(RaceCantrip {
                name: None,
                class: Some("Wizard".to_owned()),
                ability: Ability::Intelligence,
            })
        );
        assert_eq!(
            cantrip(
                "You know the *thaumaturgy* cantrip. Later you cast more. Charisma is your \
                 spellcasting ability for these spells."
            ),
            Some(RaceCantrip {
                name: Some("Thaumaturgy".to_owned()),
                class: None,
                ability: Ability::Charisma,
            })
        );
        assert_eq!(cantrip("You know the way home."), None);
    }

    #[test]
    fn a_class_starts_with_its_training() {
        let training = class_training(&json!({
            "prof-armor": "Light armor, shields (but not made of metal)",
            "prof-weapons": "None",
            "prof-tools": "Three musical instruments of your choice",
            "desc": "### Druidic \n \nYou know it.",
        }));
        assert_eq!(training.armor, ["light armor", "shields"]);
        assert_eq!(training.weapons, Vec::<String>::new());
        assert_eq!(training.languages, ["Druidic"]);
        assert_eq!(training.choices[0].choose, 3);
        assert_eq!(training.choices[0].from, ["musical instrument"]);

        let choice = tool_choice("Choose one type of artisan's tools or one musical instrument")
            .expect("a choice");
        assert_eq!(choice.choose, 1);
        assert_eq!(choice.from, ["artisan's tools", "musical instrument"]);
        assert_eq!(tool_choice("Thieves' tools"), None);
    }

    #[test]
    fn a_line_of_equipment_has_its_options() {
        let lines = class_equipment(
            "You start with the following equipment: \n \n\
             * (*a*) a martial weapon and a shield or (*b*) two martial weapons \n\
             * *(a)* a mace, (*b*) a longsword (if proficient), or (*c*) any simple weapon\n\
             * A shield and a holy symbol",
            &names(),
        );

        assert_eq!(
            written(&lines),
            [
                vec!["1 any martial weapon + 1 Shield", "2 any martial weapon"],
                vec!["1 Mace", "1 Longsword", "1 any simple weapon"],
                vec!["1 Shield + 1 any holy symbol"],
            ]
        );
        let needs: Vec<bool> = lines[1]
            .options
            .iter()
            .map(|option| option.if_proficient)
            .collect();
        assert_eq!(needs, [false, true, false]);
    }

    #[test]
    fn a_background_brings_things_coins_and_suggestions() {
        let record = json!({
            "desc": "You served a temple.\n",
            "skill-proficiencies": "Insight, Animal Handling",
            "tool-proficiencies": "One type of artisan's tools of your choice",
            "languages": "Two of your choice",
            "equipment": "A holy symbol (a gift), a prayer book or prayer wheel, 5 sticks of \
                          incense, and a pouch containing 15 gp",
            "feature-name": "Shelter",
            "feature-desc": "You are welcome.",
            "suggested-characteristics": "Acolytes are shaped by it.\n\n\
                | d8 | Personality Trait |\n|---|---|\n| 1 | I see omens. |\n\n\
                | d6 | Ideal |\n|---|---|\n| 1 | **Faith.** I trust. |\n\n\
                | d6 | Bond |\n|---|---|\n| 1 | My temple. |\n\n\
                | d6 | Flaw |\n|---|---|\n| 1 | I judge. |",
        });

        let data = background_data(&record, &names());

        assert_eq!(
            data.training.skills,
            [Skill::Insight, Skill::AnimalHandling]
        );
        assert_eq!(data.training.choices.len(), 2);
        assert_eq!(data.training.choices[1].choose, 2);
        assert_eq!(data.coins.gp, 15);
        assert_eq!(data.feature, "Shelter");
        assert_eq!(
            written(&data.equipment),
            [
                vec!["1 Book", "1 Prayer wheel"],
                vec!["1 any holy symbol + 5 Stick of incense + 1 Pouch"],
            ]
        );
        assert_eq!(data.characteristics.personality, ["I see omens."]);
        assert_eq!(data.characteristics.ideals, ["Faith. I trust."]);
        assert_eq!(data.characteristics.bonds, ["My temple."]);
        assert_eq!(data.characteristics.flaws, ["I judge."]);
        let text = background_text(&record);
        assert!(
            text.contains("- **Languages:** Two of your choice"),
            "{text}"
        );
        assert!(text.contains("### Shelter\n\nYou are welcome."), "{text}");
        assert!(
            text.contains("### Suggested Characteristics\n\nAcolytes"),
            "{text}"
        );
        assert_eq!(background_text(&json!({ "desc": "Plain." })), "Plain.");
    }

    #[test]
    fn a_subclass_can_train_and_toughen() {
        let life = subclass_training("You gain proficiency with heavy armor.");
        assert_eq!(life.armor, ["heavy armor"]);

        let text = "You can speak, read, and write Draconic. Your hit point maximum increases by \
                    1 and increases by 1 again whenever you gain a level in this class.";
        assert_eq!(subclass_training(text).languages, ["Draconic"]);
        assert_eq!(subclass_hit_points(text), 1);
        assert_eq!(
            subclass_hit_points("Your hit point maximum increases by 5."),
            0
        );
        assert!(
            subclass_training("You gain proficiency with three skills of your choice.").is_empty()
        );
    }
}
