//! Creatures of a pack.

use localtt_core::types::{Abilities, ChallengeRating, Defences};
use localtt_engine::content::{ContentData, MonsterData};
use serde::Deserialize;

use crate::reference::{
    monster_attacks::attacks_in,
    monster_text::complete,
    pack::{Common, common},
};

/// The facts of a creature file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MonsterFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    ac: Option<i32>,
    hp: Option<i32>,
    abilities: Option<Abilities>,
    cr: Option<RatingFacts>,
}

/// A challenge rating: `5` or `"1/4"`.
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "a challenge rating is a number, or a text such as \"1/4\""
)]
enum RatingFacts {
    Whole(u8),
    Text(String),
}

/// Reads a creature. Its attacks and defences are read from the text.
pub(super) fn monster(facts: &str, description: &str) -> Result<(Common, ContentData), String> {
    let facts: MonsterFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    let common = common(facts.name, facts.replaces, facts.dm_only)?;
    let data = match (facts.ac, facts.hp, facts.abilities, facts.cr) {
        (None, None, None, None) => ContentData::Text,
        (Some(armor_class), Some(hit_points), Some(abilities), cr) => {
            let creature = MonsterData {
                abilities,
                challenge_rating: rating(cr)?,
                armor_class,
                hit_points,
                attacks: attacks_in(description),
                defences: Defences::default(),
            };
            ContentData::Monster(complete(creature, description))
        }
        _ => {
            return Err(
                "a creature with more than a name and a text needs ac, hp and abilities".to_owned(),
            );
        }
    };
    Ok((common, data))
}

/// Zero when nothing is said.
fn rating(facts: Option<RatingFacts>) -> Result<ChallengeRating, String> {
    let raw = match facts {
        Some(RatingFacts::Whole(number)) => number.to_string(),
        Some(RatingFacts::Text(text)) => text,
        None => "0".to_owned(),
    };
    ChallengeRating::parse(raw.trim()).map_err(|_| format!("cr: {raw:?} is no challenge rating"))
}
