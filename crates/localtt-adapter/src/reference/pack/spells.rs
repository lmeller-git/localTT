//! Spells of a pack.

use localtt_engine::content::{ContentData, SpellComponents, SpellData};
use serde::Deserialize;

use crate::reference::{
    pack::{Common, common},
    spell_effect,
    spell_text::{spell_components, spell_head, split_higher_levels},
};

/// The highest level of a spell.
const HIGHEST: u8 = 9;

/// The word before a duration that lasts while its caster concentrates.
const CONCENTRATION: &str = "concentration";

/// The facts of a spell file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpellFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    /// Zero for a cantrip.
    level: Option<u8>,
    #[serde(default)]
    school: String,
    /// The classes that have it on their list.
    #[serde(default)]
    classes: Vec<String>,
    #[serde(default)]
    ritual: bool,
    casting_time: Option<String>,
    range: Option<String>,
    /// As in a book, such as `V, S, M (a pinch of ash)`.
    components: Option<String>,
    /// As in a book, such as `Concentration, up to 1 minute`.
    duration: Option<String>,
}

/// Reads a spell. The text gets the usual lines above it, made from the facts, so
/// that nobody writes them twice.
pub(super) fn spell(
    facts: &str,
    description: &mut String,
) -> Result<(Common, ContentData), String> {
    let facts: SpellFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    let common = common(facts.name, facts.replaces, facts.dm_only)?;
    let Some(level) = facts.level else {
        let says_more = facts.ritual
            || !facts.school.is_empty()
            || !facts.classes.is_empty()
            || facts.casting_time.is_some()
            || facts.range.is_some()
            || facts.components.is_some()
            || facts.duration.is_some();
        return if says_more {
            Err("a spell with more than a name and a text also needs a level".to_owned())
        } else {
            Ok((common, ContentData::Text))
        };
    };
    if level > HIGHEST {
        return Err(format!("level: {level} is over {HIGHEST}"));
    }
    let (concentration, duration) = facts.duration.map_or((false, None), |raw| {
        let (concentration, duration) = duration(&raw);
        (concentration, Some(duration))
    });
    let (text, higher_levels) = split_higher_levels(description);
    let data = SpellData {
        level,
        school: facts.school,
        concentration,
        ritual: facts.ritual,
        classes: facts.classes,
        components: facts.components.as_deref().map(components).transpose()?,
        casting_time: facts.casting_time,
        range: facts.range,
        duration,
        effect: spell_effect::effect(&common.name, &text, higher_levels.as_deref()),
        higher_levels,
    };
    description.insert_str(0, &spell_head(&data, "  \n"));
    Ok((common, ContentData::Spell(data)))
}

/// Whether it takes concentration, and how long it lasts at most.
fn duration(raw: &str) -> (bool, String) {
    let raw = raw.trim();
    let Some((first, rest)) = raw.split_at_checked(CONCENTRATION.len()) else {
        return (false, raw.to_owned());
    };
    if !first.eq_ignore_ascii_case(CONCENTRATION) {
        return (false, raw.to_owned());
    }
    let rest = rest.trim_start_matches([',', ' ']);
    let mut letters = rest.chars();
    let rest = letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    });
    (true, rest)
}

fn components(raw: &str) -> Result<SpellComponents, String> {
    let (letters, material) = match raw.split_once('(') {
        Some((letters, material)) => (letters, Some(material.trim_end().trim_end_matches(')'))),
        None => (raw, None),
    };
    let known = |letter: &str| matches!(letter.trim(), "V" | "S" | "M");
    if !letters.split(',').all(known) {
        return Err(format!(
            "components: {raw:?} is not written like \"V, S, M (a pinch of ash)\""
        ));
    }
    Ok(spell_components(
        letters,
        material.map(|material| material.trim().to_owned()),
    ))
}
