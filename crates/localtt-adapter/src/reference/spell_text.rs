//! The lines above the text of a spell, for the converters and for packs.

use localtt_engine::content::{SpellComponents, SpellData, SpellMaterial};

/// What a book calls the part about higher slots, or about higher levels for a
/// cantrip.
pub(crate) const HIGHER_LEVELS: [&str; 3] = [
    "at higher levels",
    "using a higher-level spell slot",
    "cantrip upgrade",
];

/// The text of a spell without the part about higher slots, and that part
/// without its name.
///
/// The part is a paragraph that starts with its name, or everything after a
/// heading.
pub(crate) fn split_higher_levels(text: &str) -> (String, Option<String>) {
    let mut before: Vec<&str> = Vec::new();
    let mut paragraphs = text.split("\n\n");
    while let Some(paragraph) = paragraphs.next() {
        let Some(rest) = after_name(paragraph) else {
            before.push(paragraph);
            continue;
        };
        let higher = if rest.is_empty() {
            paragraphs.collect::<Vec<_>>().join("\n\n")
        } else {
            before.extend(paragraphs);
            rest.to_owned()
        };
        let higher = Some(higher).filter(|higher| !higher.trim().is_empty());
        return (before.join("\n\n"), higher);
    }
    (text.to_owned(), None)
}

/// What follows the name of the part in a paragraph that starts with it.
fn after_name(paragraph: &str) -> Option<&str> {
    let is_mark = |c: char| matches!(c, '*' | '_' | '#' | ' ' | '.' | ':' | '\n');
    let text = paragraph.trim_start_matches(is_mark);
    HIGHER_LEVELS.iter().find_map(|name| {
        let (first, rest) = text.split_at_checked(name.len())?;
        let is_name = first.eq_ignore_ascii_case(name) && !rest.starts_with(char::is_alphanumeric);
        is_name.then(|| rest.trim_start_matches(is_mark).trim_end())
    })
}

/// The lines that every spell has above its text, from its facts, each ended by
/// `line_break`.
///
/// What the facts do not say has no line.
pub(crate) fn spell_head(data: &SpellData, line_break: &str) -> String {
    let duration = data.duration.as_ref().map(|duration| {
        if data.concentration {
            format!("Concentration, {}", lowercase_first(duration))
        } else {
            duration.clone()
        }
    });
    let lines: Vec<String> = [
        ("Casting Time", data.casting_time.clone()),
        ("Range", data.range.clone()),
        ("Components", data.components.as_ref().map(components_line)),
        ("Duration", duration),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some(format!("**{name}:** {}", value?)))
    .collect();
    let kind = format!("{} {}", level_label(data.level), data.school);
    let mut head = format!("*{}*", kind.trim_end());
    if !lines.is_empty() {
        head.push_str("\n\n");
        head.push_str(&lines.join(line_break));
    }
    head.push_str("\n\n");
    head
}

/// Such as `V, S, M (a pinch of ash)`.
fn components_line(components: &SpellComponents) -> String {
    let letters = [
        ("V", components.verbal),
        ("S", components.somatic),
        ("M", components.material.is_some()),
    ];
    let letters: Vec<&str> = letters
        .into_iter()
        .filter_map(|(letter, needed)| needed.then_some(letter))
        .collect();
    let material = components.material.as_ref();
    match material.filter(|material| !material.text.is_empty()) {
        Some(material) => format!("{} ({})", letters.join(", "), material.text),
        None => letters.join(", "),
    }
}

/// Reads `V, S, M` and the text of the material.
pub(crate) fn spell_components(letters: &str, material: Option<String>) -> SpellComponents {
    let has = |letter| letters.split(',').any(|part| part.trim() == letter);
    SpellComponents {
        verbal: has("V"),
        somatic: has("S"),
        material: has("M").then(|| {
            let text = material.unwrap_or_default();
            SpellMaterial {
                price_gp: gold_price(&text),
                consumed: text.contains("consume"),
                text,
            }
        }),
    }
}

/// The first price in a text, such as 1000 in `worth at least 1,000gp`.
fn gold_price(text: &str) -> Option<u32> {
    let text = text.replace([',', '+'], "").to_lowercase();
    text.match_indices("gp").find_map(|(end, _)| {
        let before = text[..end].trim_end();
        let digits = before.rfind(|c: char| !c.is_ascii_digit());
        before[digits.map_or(0, |at| at + 1)..].parse().ok()
    })
}

/// The spell stat line prefix: `Cantrip` or `3rd-level`.
fn level_label(level: u8) -> String {
    match level {
        0 => "Cantrip".to_owned(),
        other => format!("{other}{}-level", ordinal_suffix(other)),
    }
}

/// The English ordinal suffix: `1st`, `2nd`, `3rd`, `4th`, `11th`, `21st`.
pub(crate) fn ordinal_suffix(number: u8) -> &'static str {
    match number % 100 {
        11..=13 => "th",
        _ => match number % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    }
}

/// Lowercases the first character, for the `Concentration, up to ...` line.
fn lowercase_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => {
            let mut lowered: String = first.to_lowercase().collect();
            lowered.push_str(characters.as_str());
            lowered
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_has_a_line_for_each_fact() {
        let data = SpellData {
            level: 2,
            school: "Evocation".to_owned(),
            concentration: true,
            ritual: false,
            classes: Vec::new(),
            components: Some(spell_components("V, M", Some("a pinch of ash".to_owned()))),
            casting_time: Some("1 action".to_owned()),
            range: None,
            duration: Some("Up to 1 minute".to_owned()),
            higher_levels: None,
            effect: None,
        };

        assert_eq!(
            spell_head(&data, "\n"),
            "*2nd-level Evocation*\n\n**Casting Time:** 1 action\n**Components:** V, M (a pinch \
             of ash)\n**Duration:** Concentration, up to 1 minute\n\n"
        );
        let bare = SpellData {
            casting_time: None,
            components: None,
            duration: None,
            level: 0,
            ..data
        };
        assert_eq!(spell_head(&bare, "\n"), "*Cantrip Evocation*\n\n");
    }

    #[test]
    fn a_material_tells_its_price_and_whether_it_is_used_up() {
        for (text, price_gp, consumed) in [
            ("A bit of fleece.", None, false),
            (
                "Gold dust worth at least 25gp, which the spell consumes.",
                Some(25),
                true,
            ),
            (
                "A diamond worth at least 1,000 gp and a vessel worth 2,000 gp.",
                Some(1000),
                false,
            ),
            (
                "One 150 gp black onyx stone for each corpse.",
                Some(150),
                false,
            ),
            (
                "10 gp worth of charcoal that must be consumed by fire",
                Some(10),
                true,
            ),
            ("Holy water, which the spell consumes.", None, true),
        ] {
            let read = spell_components("S, M", Some(text.to_owned()));
            assert!(!read.verbal && read.somatic);
            let material = read.material.expect("it has one");
            assert_eq!(
                (material.price_gp, material.consumed),
                (price_gp, consumed),
                "{text}"
            );
            assert_eq!(material.needs_item(), price_gp.is_some() || consumed);
        }
        let spoken = spell_components("V", None);
        assert!(spoken.verbal && !spoken.somatic && spoken.material.is_none());
    }

    #[test]
    fn the_part_about_higher_slots_is_found_in_every_form() {
        for (text, before, higher) in [
            ("Boom.", "Boom.", None),
            (
                "Boom.\n\n**At Higher Levels.** More.\n\nEnd.",
                "Boom.\n\nEnd.",
                Some("More."),
            ),
            (
                "Boom.\n\n***At higher levels:*** More.",
                "Boom.",
                Some("More."),
            ),
            ("Boom.\n\nCantrip Upgrade. More.", "Boom.", Some("More.")),
            (
                "Boom.\n\n### At Higher Levels\n\nMore.\n\nMost.",
                "Boom.",
                Some("More.\n\nMost."),
            ),
            ("At higher levelsome.", "At higher levelsome.", None),
            ("Boom.\n\n**At Higher Levels.**", "Boom.", None),
        ] {
            let read = split_higher_levels(text);
            assert_eq!(
                read,
                (before.to_owned(), higher.map(str::to_owned)),
                "{text}"
            );
        }
    }

    #[test]
    fn level_labels_use_english_ordinals() {
        assert_eq!(level_label(0), "Cantrip");
        assert_eq!(level_label(1), "1st-level");
        assert_eq!(level_label(3), "3rd-level");
        assert_eq!(level_label(4), "4th-level");
        assert_eq!(level_label(9), "9th-level");
        assert_eq!(level_label(11), "11th-level");
        assert_eq!(level_label(21), "21st-level");
        assert_eq!(level_label(23), "23rd-level");
    }
}
