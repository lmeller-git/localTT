//! New characters and new levels: choices in, and back comes what is still open.
//!
//! Nothing is written down until the agent confirms, so it can look first and
//! choose with the offers in front of it.

mod create_character;
mod level_up;
mod picks;

use localtt_core::types::{Ability, ContentRef, RefOrText, Role, Skill};
use localtt_engine::{
    content::{CatalogEntry, ContentKind, ContentSummary, SkillChoice},
    level_up::{LevelUpPlan, Missing},
};
use serde::Serialize;

use crate::{
    app::ContentQuery,
    mcp::{Mistake, Seat, Table, acting::Done, tools::short::skill_name},
};

/// The most names that one offer lists.
const LISTED: usize = 40;

/// What a level or a new character brings, done or only planned.
#[derive(Debug, Serialize)]
struct Growth {
    /// Whether it is written down; otherwise it is only a plan.
    done: bool,
    /// Who the character then is.
    becomes: String,
    /// What it brings.
    brings: Vec<String>,
    /// What is still to choose, with the argument that takes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    open: Vec<String>,
    /// What does not fit the rules and has to change.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    wrong: Vec<String>,
    /// What to do now, as long as it is only a plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<&'static str>,
    #[serde(flatten)]
    told: Done,
}

impl Growth {
    /// Says what to do now with a plan.
    fn with_next(mut self) -> Self {
        self.next = Some(if !self.wrong.is_empty() {
            "Nothing is written down. Change what is under \"wrong\" and call it again."
        } else if self.open.is_empty() {
            "All is chosen, and nothing is written down yet. Call it again with the same choices \
             and \"confirm\": true."
        } else {
            "Nothing is written down. Choose what is under \"open\" and call it again with all \
             your choices."
        });
        self
    }

    /// Whether to write it down now.
    ///
    /// # Errors
    ///
    /// When the agent confirms although something is wrong or open.
    fn go(&self, confirm: bool, leave_open: bool) -> Result<bool, Mistake> {
        if !confirm {
            return Ok(false);
        }
        if !self.wrong.is_empty() {
            return Err(Mistake(format!(
                "Nothing is written down. This does not fit: {}",
                self.wrong.join(" ")
            )));
        }
        if !self.open.is_empty() && !leave_open {
            return Err(Mistake(format!(
                "Nothing is written down. Choose first, or set \"leave_open\": {}",
                self.open.join(" ")
            )));
        }
        Ok(true)
    }
}

impl Table {
    /// The entry of the reference with this name. Without one the name stays as
    /// it is and `unknown` says so.
    async fn link(
        &self,
        seat: &Seat,
        kind: ContentKind,
        name: Option<&str>,
        unknown: &mut Vec<String>,
    ) -> Result<Option<RefOrText>, Mistake> {
        let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
            return Ok(None);
        };
        let query = ContentQuery {
            text: String::new(),
            kinds: vec![kind],
            limit: usize::MAX,
            dm_only: seat.role == Role::Dm,
        };
        let entries = self.app.browse_content(query).await?;
        let is_meant =
            |entry: &CatalogEntry| same(&entry.name, name) || entry.id.to_string() == name;
        // `Lightfoot Halfling` is what one book calls `Halfling (Lightfoot)`.
        let found = entries.iter().find(|entry| is_meant(entry));
        let found = found.or_else(|| entries.iter().find(|entry| alike(&entry.name, name)));
        Ok(Some(match found {
            Some(entry) => RefOrText::Ref(ContentRef {
                id: entry.id.clone(),
                name: entry.name.clone(),
            }),
            None => {
                unknown.push(format!("The reference has no {} {name:?}.", kind.as_str()));
                RefOrText::Text(name.to_owned())
            }
        }))
    }
}

/// Whether two names mean the same.
fn same(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

/// Whether two names have the same words in any order.
fn alike(one: &str, other: &str) -> bool {
    let words = |name: &str| {
        let name = name.to_lowercase();
        let words = name.split(|letter: char| !letter.is_alphanumeric());
        let mut words: Vec<_> = words
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        words.sort_unstable();
        words
    };
    words(one) == words(other)
}

/// Names in one line, as many as somebody reads.
fn listed<T: AsRef<str>>(names: impl IntoIterator<Item = T>) -> String {
    let names: Vec<_> = names.into_iter().collect();
    let shown: Vec<_> = names.iter().take(LISTED).map(AsRef::as_ref).collect();
    let more = names.len() - shown.len();
    match (shown.len(), more) {
        (0, _) => "any".to_owned(),
        (_, 0) => shown.join(", "),
        _ => format!("{} and {more} more", shown.join(", ")),
    }
}

fn names_of(entries: &[ContentSummary]) -> String {
    // Two books can have the same. An id is understood as well as a name.
    let shared = |entry: &ContentSummary| {
        let others = entries.iter().filter(|other| other.id != entry.id);
        others.clone().any(|other| same(&other.name, &entry.name))
    };
    listed(entries.iter().map(|entry| match shared(entry) {
        true => entry.id.to_string(),
        false => entry.name.clone(),
    }))
}

fn skills_of(choice: Option<&SkillChoice>) -> String {
    let from = choice.iter().flat_map(|choice| &choice.from);
    listed(from.copied().map(skill_name))
}

/// What a level brings by itself.
fn brought(plan: &LevelUpPlan) -> Vec<String> {
    let gain = &plan.hit_points;
    let mut lines = vec![format!(
        "{} hit points, so the maximum is {}",
        gain.gained, gain.maximum
    )];
    lines.extend(plan.features.iter().cloned());
    lines.extend(
        plan.improvements
            .iter()
            .map(|name| format!("better: {name}")),
    );
    if !plan.proficiencies.is_empty() {
        lines.push(format!("proficient with {}", plan.proficiencies.join(", ")));
    }
    let magic = plan.spells.iter().flat_map(|offer| &offer.always);
    lines.extend(magic.map(|name| format!("always prepared: {name}")));
    lines.extend(plan.missing.iter().filter_map(|missing| match missing {
        Missing::SubclassFeature(name) => Some(format!(
            "{name}: the reference does not know it, so ask the DM to write it on the sheet"
        )),
        _ => None,
    }));
    lines
}

/// What a level leaves to choose, with the argument that takes it.
fn open(plan: &LevelUpPlan) -> Vec<String> {
    let offers = &plan.offers;
    let texts = plan.missing.iter().filter_map(|missing| {
        Some(match missing {
            // Nobody can choose it: see `brought`.
            Missing::SubclassFeature(_) => return None,
            Missing::HitPoints => "class: nothing is known about its hit die.".to_owned(),
            Missing::Subclass(name) => {
                let known = offers.subclass.as_ref().map(|offer| offer.known.as_slice());
                format!(
                    "subclass ({name}): {}.",
                    names_of(known.unwrap_or_default())
                )
            }
            Missing::AbilityPoints(count) => format!(
                "abilities: {count} points, or feat: {}.",
                names_of(&offers.feats)
            ),
            Missing::Skills(count) => {
                format!(
                    "skills: {count} more of {}.",
                    skills_of(offers.skills.as_ref())
                )
            }
            Missing::Expertise(count) => {
                format!("expertise: {count} more skills that the character is proficient in.")
            }
            Missing::Options { feature, count } => {
                let pool = offers
                    .options
                    .iter()
                    .find(|pool| same(&pool.feature, feature));
                let names = pool.iter().flat_map(|pool| &pool.open);
                let names = listed(names.map(|option| option.name.as_str()));
                format!("options ({feature}): {count} more of {names}.")
            }
            Missing::Cantrips(count) => {
                format!("spells: {count} more cantrips{}.", spell_list(plan, true))
            }
            Missing::Spells(count) => {
                format!("spells: {count} more to learn{}.", spell_list(plan, false))
            }
            Missing::Prepared(count) => {
                format!(
                    "spells: {count} more to prepare{}.",
                    spell_list(plan, false)
                )
            }
        })
    });
    texts.collect()
}

/// Where the spells come from, in the words of `search_ref`.
fn spell_list(plan: &LevelUpPlan, cantrips: bool) -> String {
    let Some(offer) = &plan.spells else {
        return String::new();
    };
    let level = match offer.highest_level {
        _ if cantrips => "0".to_owned(),
        1 => "1".to_owned(),
        highest => format!("1 to {highest}"),
    };
    format!(
        " from the {} list, level {level}; `search_ref` lists them",
        offer.class
    )
}

/// Reads abilities as somebody names them.
fn ability(name: &str) -> Result<Ability, Mistake> {
    let found = super::check::ability(&name.trim().to_lowercase());
    found.ok_or_else(|| Mistake(format!("{name:?} is no ability such as \"strength\".")))
}

/// Reads skills as somebody names them.
fn skills<C: FromIterator<Skill>>(names: &[String]) -> Result<C, Mistake> {
    let read = |name: &String| {
        let known = super::check::skill(&name.trim().to_lowercase().replace(['_', '-'], " "));
        known.ok_or_else(|| Mistake(format!("{name:?} is no skill such as \"stealth\".")))
    };
    names.iter().map(read).collect()
}
