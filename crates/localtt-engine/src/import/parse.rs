//! Reading what players write into the boxes.

use localtt_core::types::Ability;

/// The largest number a box can hold.
const LARGEST: i32 = 9_999_999;

/// Words that only announce a level.
const LEVEL_WORDS: [&str; 4] = ["levels", "level", "lvl", "lv"];

/// Languages of the 2014 rules.
const LANGUAGES: [&str; 18] = [
    "abyssal",
    "celestial",
    "common",
    "deep speech",
    "draconic",
    "druidic",
    "dwarvish",
    "elvish",
    "giant",
    "gnomish",
    "goblin",
    "halfling",
    "infernal",
    "orc",
    "primordial",
    "sylvan",
    "thieves' cant",
    "undercommon",
];

/// Reads a whole number with an optional sign, such as `+3` or `1,200`.
pub(super) fn number(text: &str) -> Option<i32> {
    let text = text.trim().replace(['\u{2212}', '\u{2013}'], "-");
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, text.strip_prefix('+').unwrap_or(&text)),
    };
    let digits = digits.trim_start();
    let digits = if digits.split(',').skip(1).all(|group| group.len() == 3) {
        digits.replace(',', "")
    } else {
        digits.to_owned()
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: i32 = digits.parse().ok().filter(|value| *value <= LARGEST)?;
    Some(sign * value)
}

/// Reads a distance in feet, with or without the unit.
pub(super) fn feet(text: &str) -> Option<i32> {
    let text = text.trim().to_lowercase();
    let digits = ["ft.", "ft", "feet", "'"]
        .into_iter()
        .find_map(|unit| text.strip_suffix(unit))
        .unwrap_or(&text);
    number(digits).filter(|feet| *feet >= 0)
}

/// Reads pools of dice such as `5d10 + 2d8` as counts and sides.
pub(super) fn dice(text: &str) -> Option<Vec<(i32, u8)>> {
    text.to_lowercase()
        .split(['+', ',', '/', '|'])
        .map(|part| {
            let (count, sides) = part.trim().split_once('d')?;
            let count = if count.is_empty() { 1 } else { number(count)? };
            Some((count, u8::try_from(number(sides)?).ok()?))
        })
        .collect()
}

/// Reads an ability by its first three letters.
pub(super) fn ability(text: &str) -> Option<Ability> {
    let start: String = text.trim().to_lowercase().chars().take(3).collect();
    Some(match start.as_str() {
        "str" => Ability::Strength,
        "dex" => Ability::Dexterity,
        "con" => Ability::Constitution,
        "int" => Ability::Intelligence,
        "wis" => Ability::Wisdom,
        "cha" => Ability::Charisma,
        _ => return None,
    })
}

/// One class with its level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ClassPart {
    /// The class, maybe with its subclass in front.
    pub(super) name: String,
    /// The words after the level or in parentheses.
    pub(super) subclass: Option<String>,
    /// The level, when there is a number.
    pub(super) level: Option<i32>,
}

/// Splits a class line: `Paladin 5 | Warlock 2`, `5th level Wizard`,
/// `Fighter (Champion) 3`.
pub(super) fn class_parts(text: &str) -> Vec<ClassPart> {
    text.split(['|', '/', ',', ';', '+', '&', '\n'])
        .flat_map(piece_parts)
        .collect()
}

/// The classes in a piece without separators, such as `Paladin 5 Warlock 2`.
fn piece_parts(piece: &str) -> Vec<ClassPart> {
    let (piece, inside) = split_parentheses(piece);
    let mut parts: Vec<ClassPart> = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    let mut level = None;
    for word in piece.split_whitespace() {
        let word = word.trim_matches(|letter: char| !letter.is_alphanumeric());
        if word.is_empty() || LEVEL_WORDS.contains(&word.to_lowercase().as_str()) {
            continue;
        }
        let Some(number) = level_number(word) else {
            words.push(word);
            continue;
        };
        if words.is_empty() {
            level = Some(number);
            continue;
        }
        // A number ends a class; where the level comes first, it starts the next.
        parts.push(ClassPart {
            name: std::mem::take(&mut words).join(" "),
            subclass: None,
            level: level.or(Some(number)),
        });
        level = level.map(|_| number);
    }
    let rest = words.join(" ");
    match parts.last_mut() {
        _ if rest.is_empty() => {}
        Some(last) if level.is_none() => last.subclass = Some(rest),
        _ => parts.push(ClassPart {
            name: rest,
            subclass: None,
            level,
        }),
    }
    if let (Some(inside), Some(last)) = (inside, parts.last_mut()) {
        last.subclass = Some(inside);
    }
    parts
}

/// Takes the text in parentheses out of `text`.
fn split_parentheses(text: &str) -> (String, Option<String>) {
    let parts = text.split_once('(').and_then(|(before, rest)| {
        let (inside, after) = rest.split_once(')')?;
        Some((format!("{before} {after}"), inside.trim().to_owned()))
    });
    match parts {
        Some((outside, inside)) if !inside.is_empty() => (outside, Some(inside)),
        Some((outside, _)) => (outside, None),
        None => (text.to_owned(), None),
    }
}

/// Reads `5`, `5th` or `lvl5`.
fn level_number(word: &str) -> Option<i32> {
    let word = word.to_lowercase();
    let word = LEVEL_WORDS
        .into_iter()
        .find_map(|prefix| word.strip_prefix(prefix))
        .unwrap_or(&word);
    let digits = ["st", "nd", "rd", "th"]
        .into_iter()
        .find_map(|suffix| word.strip_suffix(suffix))
        .unwrap_or(word);
    number(digits)
}

/// Splits a list at commas and line ends, but not inside parentheses.
pub(super) fn list(text: &str) -> Vec<&str> {
    let mut depth = 0_u32;
    text.split(|letter| {
        match letter {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        letter == '\n' || (letter == ',' && depth == 0)
    })
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect()
}

/// Splits `20 arrows`, `20x arrows` or `arrows x20` into count and name.
pub(super) fn counted(text: &str) -> Option<(i32, &str)> {
    let (first, rest) = text.split_once(' ')?;
    let count = |word: &str| {
        let word = word.trim_matches(['x', 'X', '(', ')']);
        number(word).filter(|count| *count > 0)
    };
    if let Some(count) = count(first) {
        return Some((count, rest.trim()));
    }
    let (name, last) = text.rsplit_once(' ')?;
    Some((count(last)?, name.trim()))
}

/// The box for proficiencies and languages, sorted into the four lines of the
/// app's sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Sorted {
    pub(super) armor: String,
    pub(super) weapons: String,
    pub(super) tools: String,
    pub(super) languages: String,
}

/// Sorts proficiencies by what they name. Whatever is no armor, weapon or
/// language counts as a tool.
pub(super) fn proficiencies(text: &str) -> Sorted {
    let mut sorted = Sorted::default();
    for part in list(text) {
        let part = part
            .split_once(':')
            .map_or(part, |(_, rest)| rest.trim())
            .trim_end_matches('.');
        if part.is_empty() {
            continue;
        }
        let lower = part.to_lowercase();
        let named = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        let line = if named(&["armor", "armour", "shield"]) {
            &mut sorted.armor
        } else if named(&["weapon"]) {
            &mut sorted.weapons
        } else if LANGUAGES
            .iter()
            .any(|language| lower.split(" and ").any(|word| word.trim() == *language))
        {
            &mut sorted.languages
        } else {
            &mut sorted.tools
        };
        if !line.is_empty() {
            line.push_str(", ");
        }
        line.push_str(part);
    }
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_whole_or_nothing() {
        for (text, expected) in [
            ("+3", Some(3)),
            (" 15 ", Some(15)),
            ("-1", Some(-1)),
            ("\u{2212}1", Some(-1)),
            ("+ 3", Some(3)),
            ("1,200", Some(1200)),
            ("1,2", None),
            ("8/8", None),
            ("avail", None),
            ("", None),
            ("+", None),
            ("99999999999", None),
            ("--3", None),
        ] {
            assert_eq!(number(text), expected, "{text:?}");
        }
        assert_eq!(feet("30 ft."), Some(30));
        assert_eq!(feet("30"), Some(30));
        assert_eq!(feet("30, fly 60"), None);
        assert_eq!(dice("5d10 + 2d8"), Some(vec![(5, 10), (2, 8)]));
        assert_eq!(dice("5"), None);
        assert_eq!(dice("1d999"), None);
        assert_eq!(ability("Charisma"), Some(Ability::Charisma));
        assert_eq!(ability("spells"), None);
    }

    #[test]
    fn class_lines_come_in_many_ways() {
        let part = |name: &str, subclass: Option<&str>, level| ClassPart {
            name: name.to_owned(),
            subclass: subclass.map(str::to_owned),
            level,
        };
        let split = [
            part("Paladin", None, Some(5)),
            part("Warlock", None, Some(2)),
        ];
        for text in [
            "Paladin 5 | Warlock 2",
            "Paladin 5/Warlock 2",
            "Paladin 5 Warlock 2",
            "5 Paladin 2 Warlock",
            "Paladin lvl5, Level 2 Warlock",
        ] {
            assert_eq!(class_parts(text), split, "{text}");
        }
        let champion = [part("Fighter", Some("Champion"), Some(3))];
        for text in [
            "Fighter (Champion) 3",
            "Fighter 3 (Champion)",
            "Fighter 3 Champion",
        ] {
            assert_eq!(class_parts(text), champion, "{text}");
        }
        assert_eq!(
            class_parts("5th level Blood Hunter"),
            [part("Blood Hunter", None, Some(5))]
        );
        assert_eq!(class_parts("Bard"), [part("Bard", None, None)]);
        assert_eq!(class_parts(" 5 "), []);
    }

    #[test]
    fn lists_keep_parentheses_together() {
        assert_eq!(
            list("rope, pack (torch, food),\n5 spears,\n"),
            ["rope", "pack (torch, food)", "5 spears"]
        );
        assert_eq!(counted("20 arrows"), Some((20, "arrows")));
        assert_eq!(counted("20x arrows"), Some((20, "arrows")));
        assert_eq!(counted("arrows (20)"), Some((20, "arrows")));
        assert_eq!(counted("holy symbol"), None);
        assert_eq!(counted("rope"), None);
    }

    #[test]
    fn proficiencies_are_sorted_by_what_they_name() {
        let text = "all armors, shields, simple + martial weapons\n\nlanguages: Orc, Common\ncards";
        assert_eq!(
            proficiencies(text),
            Sorted {
                armor: "all armors, shields".to_owned(),
                weapons: "simple + martial weapons".to_owned(),
                tools: "cards".to_owned(),
                languages: "Orc, Common".to_owned(),
            }
        );
    }
}
