//! Spells and creatures.

use localtt_core::types::{Abilities, ChallengeRating, Defences};
use localtt_engine::content::{ContentData, ContentKind, ItemFacts, MonsterData};
use serde_json::{Map, Value, json};

use crate::reference::{
    import::{
        fivetools::{
            library::field,
            tags::{ability, plain},
            text::{Writer, joined, run_in, spellcasting},
        },
        open5e::{Mapped, mapped_spell},
    },
    monster_attacks,
    monster_text,
    spell_text::HIGHER_LEVELS,
};

const FILE: &str = "spell";

const SCHOOLS: [(&str, &str); 9] = [
    ("A", "Abjuration"),
    ("C", "Conjuration"),
    ("D", "Divination"),
    ("E", "Enchantment"),
    ("I", "Illusion"),
    ("N", "Necromancy"),
    ("P", "Psionic"),
    ("T", "Transmutation"),
    ("V", "Evocation"),
];

/// A spell. `schools` are the ones that the file adds, by their code.
///
/// # Errors
///
/// Returns what is missing.
pub(super) fn spell(
    writer: Writer<'_>,
    schools: &Map<String, Value>,
    record: &Value,
) -> Result<Mapped, String> {
    let code = field(record, "school");
    let school = SCHOOLS
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
        .or_else(|| schools.get(code)?["full"].as_str())
        .unwrap_or(code);
    let durations: Vec<&Value> = record["duration"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let is = |value: bool| if value { "yes" } else { "no" };
    let concentrates = durations.iter().any(|one| one["concentration"] == true);
    let (letters, material) = components(&record["components"]);
    let renamed = json!({
        "name": field(record, "name"),
        "level_int": record["level"],
        "school": school,
        "concentration": is(concentrates),
        "ritual": is(record["meta"]["ritual"] == true),
        "casting_time": casting_time(&record["time"]),
        "range": range(&record["range"]),
        "components": letters,
        "material": material,
        "duration": or_unknown(joined(durations.into_iter().map(duration), " or ")),
        "desc": writer.text(&record["entries"], 5),
        "higher_level": higher(writer, &record["entriesHigherLevel"]),
        "class": classes(&record["classes"]).join(", "),
    });
    mapped_spell(FILE, &renamed).map_err(|error| error.to_string())
}

fn or_unknown(text: String) -> String {
    if text.is_empty() {
        "Unknown".to_owned()
    } else {
        text
    }
}

/// The text about higher slots, without the names that say only that.
fn higher(writer: Writer<'_>, entries: &Value) -> String {
    let entries = entries.as_array().into_iter().flatten();
    let texts = entries.map(|entry| {
        let name = field(entry, "name").trim_end_matches('.').to_lowercase();
        if HIGHER_LEVELS.contains(&name.as_str()) {
            writer.text(&entry["entries"], 7)
        } else {
            writer.text(entry, 7)
        }
    });
    joined(texts, "\n\n")
}

fn classes(classes: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for list in ["fromClassList", "fromClassListVariant"] {
        for class in classes[list].as_array().into_iter().flatten() {
            // Some lists tell two editions of a class apart in its name.
            let name = field(class, "name").split(" (").next().unwrap_or_default();
            if !name.is_empty() && !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

fn casting_time(times: &Value) -> String {
    let times = times.as_array().into_iter().flatten().map(|time| {
        let count = time["number"].as_u64().unwrap_or(1);
        let unit = match field(time, "unit") {
            "bonus" => "bonus action",
            other => other,
        };
        let plural = if count == 1 { "" } else { "s" };
        let when = plain(field(time, "condition"));
        let when = if when.is_empty() {
            when
        } else {
            format!(", {when}")
        };
        format!("{count} {unit}{plural}{when}")
    });
    or_unknown(joined(times, " or "))
}

/// `60 feet`, `Touch` or `Self (15-foot cone)`.
fn range(range: &Value) -> String {
    let distance = &range["distance"];
    let unit = field(distance, "type");
    let amount = distance["amount"].as_u64().unwrap_or(0);
    match (field(range, "type"), unit) {
        ("special", _) => "Special".to_owned(),
        ("point", "self" | "touch" | "sight" | "unlimited" | "special") => capitalized(unit),
        ("point", "miles") if amount == 1 => "1 mile".to_owned(),
        ("point", _) if amount == 0 => or_unknown(unit.to_owned()),
        ("point", _) => format!("{amount} {unit}"),
        ("", _) => or_unknown(String::new()),
        (shape, _) => {
            let unit = match unit {
                "feet" => "foot",
                "miles" => "mile",
                other => other,
            };
            let shape = match shape {
                "hemisphere" => "radius hemisphere",
                "sphere" => "radius sphere",
                other => other,
            };
            format!("Self ({amount}-{unit} {shape})")
        }
    }
}

fn duration(duration: &Value) -> String {
    match field(duration, "type") {
        "instant" => "Instantaneous".to_owned(),
        "timed" => {
            let time = &duration["duration"];
            let amount = time["amount"].as_u64().unwrap_or(1);
            let plural = if amount == 1 { "" } else { "s" };
            let up_to = time["upTo"] == true || duration["concentration"] == true;
            let up_to = if up_to { "Up to " } else { "" };
            format!("{up_to}{amount} {}{plural}", field(time, "type"))
        }
        "permanent" => {
            let ends = duration["ends"].as_array().into_iter().flatten();
            let ends = ends.filter_map(Value::as_str).map(|end| match end {
                "dispel" => "dispelled".to_owned(),
                "trigger" => "triggered".to_owned(),
                "discharge" => "discharged".to_owned(),
                other => other.to_owned(),
            });
            let ends = joined(ends, " or ");
            if ends.is_empty() {
                "Permanent".to_owned()
            } else {
                format!("Until {ends}")
            }
        }
        other => capitalized(other),
    }
}

/// The letters, and the text of the material with its price and whether the
/// spell uses it up.
fn components(components: &Value) -> (String, String) {
    let has = |key: &str| !matches!(components[key], Value::Null | Value::Bool(false));
    let letters = [("v", "V"), ("s", "S"), ("m", "M")]
        .into_iter()
        .filter(|(key, _)| has(key))
        .map(|(_, letter)| letter.to_owned());
    let letters = joined(letters, ", ");
    let material = &components["m"];
    let mut text = plain(material.as_str().unwrap_or(field(material, "text")));
    let price = material["cost"].as_u64().map(|copper| copper / 100);
    if let Some(price) = price.filter(|price| *price > 0)
        && !text.contains("gp")
        && !text.contains("GP")
    {
        text.push_str(&format!(" worth {price} gp"));
    }
    let used_up = matches!(material["consume"], Value::Bool(true) | Value::String(_));
    if used_up && !text.contains("consume") {
        text.push_str(", which the spell consumes");
    }
    (letters, text)
}

/// The first letter in upper case.
pub(super) fn capitalized(text: &str) -> String {
    let mut letters = text.trim().chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// A creature.
pub(super) fn monster(writer: Writer<'_>, record: &Value) -> Mapped {
    let mut notes = Vec::new();
    let score = |key: &str, notes: &mut Vec<String>| {
        let score = record[key]
            .as_i64()
            .and_then(|score| i32::try_from(score).ok());
        score.unwrap_or_else(|| {
            notes.push(format!("{} is no number; 10 was taken", ability(key)));
            10
        })
    };
    let abilities = Abilities {
        strength: score("str", &mut notes),
        dexterity: score("dex", &mut notes),
        constitution: score("con", &mut notes),
        intelligence: score("int", &mut notes),
        wisdom: score("wis", &mut notes),
        charisma: score("cha", &mut notes),
    };
    let rating = &record["cr"];
    let rating = rating.as_str().unwrap_or(field(rating, "cr"));
    let challenge_rating = ChallengeRating::parse(rating).unwrap_or_else(|_| {
        notes.push(format!("{rating:?} is no challenge rating; 0 was taken"));
        ChallengeRating::parse("0").expect("zero is a challenge rating")
    });
    let armor = armor_class(writer, &record["ac"]);
    let armor_class = first_number(&armor).unwrap_or_else(|| {
        notes.push(format!("armor class {armor:?} has no number; 10 was taken"));
        10
    });
    let health = hit_points(&record["hp"]);
    let hit_points = first_number(&health).unwrap_or_else(|| {
        notes.push(format!("hit points {health:?} have no number; 1 was taken"));
        1
    });
    if record["hp"]["special"].is_string() {
        notes.push(format!("its hit points are {health:?}"));
    }

    let mut attacks = Vec::new();
    let mut parts = vec![summary(writer, record, &armor, &health)];
    for (key, title) in [
        ("trait", ""),
        ("action", "Actions"),
        ("bonus", "Bonus Actions"),
        ("reaction", "Reactions"),
        ("legendary", "Legendary Actions"),
        ("mythic", "Mythic Actions"),
    ] {
        let mut lines = Vec::new();
        for one in record[key].as_array().into_iter().flatten() {
            let name = plain(field(one, "name"));
            let text = writer.text(&one["entries"], 7);
            attacks.extend(monster_attacks::attacks(&name, &text));
            lines.push(run_in(&name, &text));
        }
        let blocks = record["spellcasting"].as_array().into_iter().flatten();
        for block in blocks.filter(|block| shown_as(block) == key) {
            let name = plain(field(block, "name"));
            lines.push(run_in(&name, &spellcasting(writer, block)));
        }
        if lines.is_empty() {
            continue;
        }
        if !title.is_empty() {
            parts.push(format!("### {title}"));
        }
        parts.append(&mut lines);
    }

    let description = joined(parts.into_iter(), "\n\n");
    Mapped {
        name: field(record, "name").to_owned(),
        kind: ContentKind::Monster,
        data: ContentData::Monster(monster_text::complete(
            MonsterData {
                abilities,
                challenge_rating,
                armor_class,
                hit_points,
                attacks,
                defences: Defences::default(),
            },
            &description,
        )),
        description,
        item: ItemFacts::default(),
        notes,
    }
}

/// Among which of its texts a creature has its spells.
fn shown_as(spells: &Value) -> &str {
    match field(spells, "displayAs") {
        "" => "trait",
        other => other,
    }
}

/// The first whole number in a text.
fn first_number(text: &str) -> Option<i32> {
    text.split(|sign: char| !sign.is_ascii_digit())
        .find(|digits| !digits.is_empty())?
        .parse()
        .ok()
}

fn armor_class(writer: Writer<'_>, armor: &Value) -> String {
    let armor = armor.as_array().into_iter().flatten().map(|armor| {
        if let Some(number) = armor.as_i64() {
            return number.to_string();
        }
        if armor["special"].is_string() {
            return plain(field(armor, "special"));
        }
        let from = armor["from"].as_array().into_iter().flatten();
        let from = joined(from.map(|one| writer.line(one)), ", ");
        let number = armor["ac"].as_i64().unwrap_or(10);
        let when = plain(field(armor, "condition"));
        let from = if from.is_empty() {
            from
        } else {
            format!("({from})")
        };
        joined([number.to_string(), from, when].into_iter(), " ")
    });
    joined(armor, ", ")
}

fn hit_points(health: &Value) -> String {
    let special = health["special"].as_i64().map(|number| number.to_string());
    if let Some(special) = special.or(health["special"].as_str().map(plain)) {
        return special;
    }
    let average = health["average"].as_i64().unwrap_or(1);
    match field(health, "formula") {
        "" => average.to_string(),
        formula => format!("{average} ({formula})"),
    }
}

/// The lines at the top of a stat block, without the numbers that the entry
/// keeps on their own.
fn summary(writer: Writer<'_>, record: &Value, armor: &str, health: &str) -> String {
    let list = |value: &Value| {
        let list = value.as_array().into_iter().flatten();
        joined(list.map(|one| resistance(writer, one)), ", ")
    };
    let bonuses = |value: &Value, named: fn(&str) -> String| {
        let bonuses = value.as_object().into_iter().flatten();
        let bonuses = bonuses.filter_map(|(key, bonus)| {
            let bonus = bonus.as_str()?;
            Some(format!("{} {}", named(key), plain(bonus)))
        });
        joined(bonuses, ", ")
    };
    let kind = [kind(writer, record), alignment(&record["alignment"])];
    let head = joined(kind.into_iter(), ", ");
    let senses = record["senses"].as_array().map_or_else(
        || plain(field(record, "senses")),
        |senses| joined(senses.iter().map(|sense| writer.line(sense)), ", "),
    );
    let languages = record["languages"].as_array().map_or_else(
        || plain(field(record, "languages")),
        |languages| joined(languages.iter().map(|one| writer.line(one)), ", "),
    );
    let lines = [
        ("Armor Class", armor.to_owned()),
        ("Hit Points", health.to_owned()),
        ("Speed", speed(&record["speed"])),
        ("Saving Throws", bonuses(&record["save"], ability)),
        ("Skills", bonuses(&record["skill"], capitalized)),
        ("Damage Vulnerabilities", list(&record["vulnerable"])),
        ("Damage Resistances", list(&record["resist"])),
        ("Damage Immunities", list(&record["immune"])),
        ("Condition Immunities", list(&record["conditionImmune"])),
        ("Senses", senses),
        ("Languages", languages),
    ];
    let lines = lines
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("**{name}** {value}"));
    let head = if head.is_empty() {
        head
    } else {
        format!("*{head}*")
    };
    joined([head, joined(lines, "\n")].into_iter(), "\n\n")
}

/// The word for the letter of a size.
pub(super) fn size_named(code: &str) -> &str {
    match code {
        "T" => "Tiny",
        "S" => "Small",
        "M" => "Medium",
        "L" => "Large",
        "H" => "Huge",
        "G" => "Gargantuan",
        other => other,
    }
}

fn kind(writer: Writer<'_>, record: &Value) -> String {
    let sizes = match &record["size"] {
        Value::String(size) => size_named(size).to_owned(),
        sizes => {
            let sizes = sizes.as_array().into_iter().flatten();
            let sizes = sizes.filter_map(Value::as_str).map(size_named);
            joined(sizes.map(str::to_owned), " or ")
        }
    };
    let kind = &record["type"];
    let choice = kind["type"]["choose"]
        .as_array()
        .or(kind["choose"].as_array());
    let name = match choice {
        Some(kinds) => joined(kinds.iter().map(|kind| writer.line(kind)), " or "),
        None => kind.as_str().unwrap_or(field(kind, "type")).to_owned(),
    };
    let tags = kind["tags"].as_array().into_iter().flatten().map(|tag| {
        let prefix = field(tag, "prefix");
        let tag = tag.as_str().unwrap_or(field(tag, "tag"));
        format!("{prefix} {tag}").trim().to_owned()
    });
    let tags = joined(tags, ", ");
    let tags = if tags.is_empty() {
        tags
    } else {
        format!("({tags})")
    };
    let swarm = match field(kind, "swarmSize") {
        "" => name,
        size => format!("swarm of {} {name}s", size_named(size)),
    };
    joined([sizes, swarm, tags].into_iter(), " ")
}

fn alignment(alignment: &Value) -> String {
    let codes: Vec<&str> = alignment
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let word = |code: &str| match code {
        "L" => "lawful",
        "C" => "chaotic",
        "N" | "NX" | "NY" => "neutral",
        "G" => "good",
        "E" => "evil",
        "U" => "unaligned",
        "A" => "any alignment",
        _ => "",
    };
    // Some lists name every alignment that is possible.
    if codes.len() > 2 {
        return "any of several alignments".to_owned();
    }
    joined(codes.into_iter().map(|code| word(code).to_owned()), " ")
}

/// `30 ft., fly 60 ft. (hover)`.
pub(super) fn speed(speed: &Value) -> String {
    if let Some(feet) = speed.as_i64() {
        return format!("{feet} ft.");
    }
    let feet = |value: &Value| {
        let number = value.as_i64().or(value["number"].as_i64());
        let when = plain(field(value, "condition"));
        number.map(|number| format!("{number} ft. {when}").trim().to_owned())
    };
    let walk = feet(&speed["walk"]);
    let walk = walk.or_else(|| (!speed.is_object()).then(String::new));
    let others = ["burrow", "climb", "fly", "swim"]
        .iter()
        .filter_map(|kind| match &speed[*kind] {
            Value::Bool(true) => Some(format!("{kind} equal to the walking speed")),
            value => Some(format!("{kind} {}", feet(value)?)),
        });
    joined(walk.into_iter().chain(others), ", ")
}

/// `cold` or `bludgeoning, piercing from nonmagical attacks`.
fn resistance(writer: Writer<'_>, value: &Value) -> String {
    if value.is_string() {
        return writer.line(value);
    }
    let special = plain(field(value, "special"));
    if !special.is_empty() {
        return special;
    }
    let kinds = ["resist", "immune", "vulnerable", "conditionImmune"]
        .iter()
        .filter_map(|key| value[*key].as_array())
        .flatten();
    let kinds = joined(kinds.map(|kind| resistance(writer, kind)), ", ");
    let parts = [
        plain(field(value, "preNote")),
        kinds,
        plain(field(value, "note")),
    ];
    joined(parts.into_iter(), " ")
}

#[cfg(test)]
mod tests {
    use localtt_core::types::Ability;
    use localtt_engine::content::SpellData;

    use super::*;
    use crate::reference::import::fivetools::library::Library;

    fn read(record: Value) -> (SpellData, String) {
        let library = Library::default();
        let mut schools = Map::new();
        schools.insert("Chr".to_owned(), json!({ "full": "Chronomancy" }));
        let entry = spell(Writer::new(&library), &schools, &record).expect("a spell");
        let ContentData::Spell(data) = entry.data else {
            panic!("{:?} is no spell", entry.data);
        };
        (data, entry.description)
    }

    #[test]
    fn a_spell_has_its_numbers_and_its_text() {
        let (data, text) = read(json!({
            "name": "Ash Ball", "source": "X", "level": 3, "school": "V",
            "time": [{ "number": 1, "unit": "action" }],
            "range": { "type": "point", "distance": { "type": "feet", "amount": 60 } },
            "components": { "v": true, "s": true, "m": { "text": "a coal", "cost": 5000, "consume": true } },
            "duration": [{ "type": "timed", "concentration": true, "duration": { "type": "minute", "amount": 1 } }],
            "meta": { "ritual": true },
            "entries": ["Each creature must make a {@dc 15} Dexterity saving throw.",
                "It makes a Dexterity saving throw and takes {@damage 8d6} fire damage, or half as much damage."],
            "entriesHigherLevel": [{ "type": "entries", "name": "At Higher Levels", "entries": [
                "The damage increases by {@scaledamage 8d6|3-9|1d6} for each slot level above 3rd.",
            ] }],
            "classes": { "fromClassList": [
                { "name": "Wizard" }, { "name": "Wizard" }, { "name": "Magus (new)" },
            ] },
        }));

        assert_eq!((data.level, &*data.school), (3, "Evocation"));
        assert!(data.concentration && data.ritual);
        assert_eq!(data.classes, ["Wizard", "Magus"]);
        assert_eq!(data.casting_time.as_deref(), Some("1 action"));
        assert_eq!(data.range.as_deref(), Some("60 feet"));
        assert_eq!(data.duration.as_deref(), Some("Up to 1 minute"));
        let material = data.components.and_then(|parts| parts.material);
        let material = material.expect("a material");
        assert_eq!((material.price_gp, material.consumed), (Some(50), true));
        let effect = data.effect.expect("an effect");
        assert_eq!(effect.saves, [Ability::Dexterity]);
        assert!(effect.rolls[0].growth.is_some(), "{effect:?}");
        assert!(text.contains("**At Higher Levels.** The damage increases by 1d6"));
    }

    #[test]
    fn times_ranges_and_durations_read_like_the_rules() {
        let point =
            |kind: &str| json!({ "type": "point", "distance": { "type": kind, "amount": 1 } });
        for (value, read) in [
            (point("touch"), "Touch"),
            (point("miles"), "1 mile"),
            (json!({ "type": "special" }), "Special"),
            (
                json!({ "type": "cone", "distance": { "type": "feet", "amount": 15 } }),
                "Self (15-foot cone)",
            ),
            (
                json!({ "type": "sphere", "distance": { "type": "miles", "amount": 5 } }),
                "Self (5-mile radius sphere)",
            ),
            (
                json!({ "type": "hemisphere", "distance": { "type": "yards", "amount": 5 } }),
                "Self (5-yards radius hemisphere)",
            ),
            (
                json!({ "type": "point", "distance": { "type": "5 feet" } }),
                "5 feet",
            ),
            (json!(null), "Unknown"),
        ] {
            assert_eq!(range(&value), read);
        }
        for (value, read) in [
            (json!({ "type": "instant" }), "Instantaneous"),
            (json!({ "type": "special" }), "Special"),
            (json!({ "type": "permanent" }), "Permanent"),
            (
                json!({ "type": "permanent", "ends": ["dispel", "trigger"] }),
                "Until dispelled or triggered",
            ),
            (
                json!({ "type": "permanent", "ends": ["discharge", "x"] }),
                "Until discharged or x",
            ),
            (
                json!({ "type": "timed", "duration": { "type": "hour", "amount": 8 } }),
                "8 hours",
            ),
        ] {
            assert_eq!(duration(&value), read);
        }
        assert_eq!(
            casting_time(&json!([
                { "number": 1, "unit": "bonus" },
                { "number": 1, "unit": "reaction", "condition": "which you take when hit" },
                { "number": 10, "unit": "minute" },
            ])),
            "1 bonus action or 1 reaction, which you take when hit or 10 minutes"
        );
        assert_eq!(casting_time(&json!(null)), "Unknown");
    }

    #[test]
    fn a_school_of_the_file_has_its_name() {
        let base = |school: &str| {
            json!({ "name": "Now", "level": 0, "school": school, "entries": [],
                "components": { "m": true },
                "entriesHigherLevel": [{ "name": "Later", "entries": ["More."] }] })
        };

        let (data, _) = read(base("Chr"));

        assert_eq!(data.school, "Chronomancy");
        assert_eq!(data.higher_levels.as_deref(), Some("**Later.** More."));
        assert_eq!(read(base("Odd")).0.school, "Odd");
    }

    #[test]
    fn a_spell_without_a_level_says_so() {
        let library = Library::default();
        let record = json!({ "name": "Broken" });

        let wrong = spell(Writer::new(&library), &Map::new(), &record);

        assert!(wrong.is_err_and(|why| why.contains("level")));
    }

    #[test]
    fn a_creature_has_its_stat_block() {
        let library = Library::default();
        let entry = monster(
            Writer::new(&library),
            &json!({
                "name": "Ash Hound", "size": ["M"], "alignment": ["N", "E"],
                "type": { "type": "fiend", "tags": ["demon", { "tag": "wolf", "prefix": "Ash" }] },
                "ac": [{ "ac": 14, "from": ["natural armor"] }, { "ac": 16, "condition": "in fire" }],
                "hp": { "average": 22, "formula": "4d8 + 4" },
                "speed": { "walk": 40, "fly": { "number": 60, "condition": "(hover)" }, "swim": true },
                "str": 15, "dex": 12, "con": 12, "int": 3, "wis": 12, "cha": 6,
                "save": { "dex": "+3" }, "skill": { "perception": "+3" },
                "immune": ["fire"],
                "resist": ["cold", { "resist": ["piercing"], "note": "from {@b dull} weapons" }, { "special": "luck" }],
                "senses": ["darkvision 60 ft."], "languages": ["understands Abyssal"],
                "cr": { "cr": "1/2", "lair": "1" },
                "trait": [{ "name": "Smell", "entries": ["It smells."] }],
                "action": [
                    { "name": "Bite", "entries": ["{@atk mw} {@hit 4} to hit, reach 5 ft., one target. {@h}7 ({@damage 1d10 + 2}) fire damage."] },
                    { "name": "Paw", "entries": ["{@atkr m} {@hit 4}, reach 5 ft. {@h}4 ({@damage 1d4 + 2}) fire damage."] },
                ],
                "spellcasting": [
                    { "name": "Magic", "will": ["light"] },
                    { "name": "More Magic", "displayAs": "action", "will": ["fly"] },
                ],
            }),
        );

        assert_eq!(entry.notes, Vec::<String>::new());
        let ContentData::Monster(data) = &entry.data else {
            panic!("{:?} is no creature", entry.data);
        };
        assert_eq!((data.armor_class, data.hit_points), (14, 22));
        assert_eq!(data.challenge_rating.to_string(), "1/2");
        let attacks: Vec<(&str, i32, &str)> = data
            .attacks
            .iter()
            .map(|attack| (&*attack.name, attack.bonus, &*attack.damage))
            .collect();
        assert_eq!(
            attacks,
            [("Bite", 4, "1d10 + 2 fire"), ("Paw", 4, "1d4 + 2 fire")]
        );
        assert_eq!(
            entry.description,
            "*Medium fiend (demon, Ash wolf), neutral evil*\n\n\
             **Armor Class** 14 (natural armor), 16 in fire\n**Hit Points** 22 (4d8 + 4)\n\
             **Speed** 40 ft., fly 60 ft. (hover), swim equal to the walking speed\n\
             **Saving Throws** Dexterity +3\n**Skills** Perception +3\n\
             **Damage Resistances** cold, piercing from dull weapons, luck\n\
             **Damage Immunities** fire\n**Senses** darkvision 60 ft.\n\
             **Languages** understands Abyssal\n\n\
             **Smell.** It smells.\n\n**Magic.**\n\n- At will: light\n\n### Actions\n\n\
             **Bite.** Melee Weapon Attack: +4 to hit, reach 5 ft., one target. Hit: 7 (1d10 + 2) fire damage.\n\n\
             **Paw.** Melee Attack Roll: +4, reach 5 ft. Hit: 4 (1d4 + 2) fire damage.\n\n\
             **More Magic.**\n\n- At will: fly"
        );
    }

    #[test]
    fn a_creature_with_words_for_numbers_gets_notes() {
        let library = Library::default();
        let record = json!({
            "name": "Friend", "size": "S", "alignment": ["L", "N", "C"],
            "type": { "type": "beast", "swarmSize": "T" }, "str": { "special": "yours" },
            "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
            "ac": [{ "special": "your spell save DC" }],
            "hp": { "special": "5 + five times your level" }, "speed": 30,
        });

        let entry = monster(Writer::new(&library), &record);

        let ContentData::Monster(data) = &entry.data else {
            panic!("{:?} is no creature", entry.data);
        };
        assert_eq!((data.armor_class, data.hit_points), (10, 5));
        assert_eq!(data.abilities.strength, 10);
        assert_eq!(entry.notes.len(), 4, "{:?}", entry.notes);
        assert!(
            entry
                .description
                .starts_with("*Small swarm of Tiny beasts, any of several alignments*"),
            "{}",
            entry.description
        );
        assert_eq!(hit_points(&json!({ "special": 7 })), "7");
        assert_eq!(speed(&json!(null)), "");
    }
}
