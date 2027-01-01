//! The choices of one level: where names belong, and whether they fit.

use std::collections::BTreeSet;

use localtt_core::types::{RefOrText, Skill};
use localtt_engine::{
    commands::NewSpell,
    content::SpellSummary,
    level_up::{Learns, LevelUp, LevelUpPlan, OptionPick, SpellOffer},
};

use super::{listed, same, skills_of};
use crate::mcp::Mistake;

/// Something with named options, such as a fighting style.
pub(super) struct Pool<'a> {
    pub(super) feature: &'a str,
    pub(super) open: Vec<&'a str>,
}

impl<'a> Pool<'a> {
    /// The features of a level that have options.
    pub(super) fn of_level(plan: &'a LevelUpPlan) -> Vec<Self> {
        let pools = plan.offers.options.iter().map(|pool| Self {
            feature: &pool.feature,
            open: pool
                .open
                .iter()
                .map(|option| option.name.as_str())
                .collect(),
        });
        pools.collect()
    }

    /// Takes the option called `name`, or `Feature: name` for one that the
    /// source does not list.
    fn take(&self, name: &str) -> Option<OptionPick> {
        let pick = |name: &str| OptionPick {
            feature: self.feature.to_owned(),
            name: name.to_owned(),
        };
        // `Red` is enough for `Red (fire)`.
        let short = |known: &str| {
            known
                .split_once(" (")
                .is_some_and(|(known, _)| same(known, name))
        };
        let mut open = self.open.iter();
        if let Some(known) = open.find(|known| same(known, name) || short(known)) {
            return Some(pick(known));
        }
        let (feature, name) = name.split_once(':')?;
        let known = self.open.iter().find(|known| same(known, name));
        same(feature, self.feature).then(|| pick(known.map_or(name.trim(), |known| known)))
    }
}

/// Finds the feature that each option belongs to.
pub(super) fn options(pools: &[Pool<'_>], names: &[String]) -> Result<Vec<OptionPick>, Mistake> {
    let picks = names.iter().map(|name| {
        let found = pools.iter().find_map(|pool| pool.take(name));
        found.ok_or_else(|| {
            let known = pools.iter().flat_map(|pool| {
                let feature = pool.feature;
                pool.open
                    .iter()
                    .map(move |name| format!("{feature}: {name}"))
            });
            let known = if pools.is_empty() {
                "nothing".to_owned()
            } else {
                listed(known)
            };
            Mistake(format!("There is no option {name:?}. There is: {known}."))
        })
    });
    picks.collect()
}

/// Spells by name as a class learns them. What goes into a spellbook is not
/// prepared yet.
pub(super) fn spells(
    names: &[String],
    known: &[SpellSummary],
    learns: Learns,
    unknown: &mut Vec<String>,
) -> Vec<NewSpell> {
    let mut spells = Vec::new();
    for name in names {
        match known.iter().find(|spell| same(&spell.name, name)) {
            Some(spell) => spells.push(NewSpell {
                name: spell.name.clone(),
                reference: Some(spell.id.clone()),
                level: Some(spell.data.level),
                prepared: spell.data.level == 0 || learns != Learns::Spellbook,
            }),
            None => unknown.push(format!("The reference has no spell {name:?}.")),
        }
    }
    spells
}

/// What was chosen although the level does not offer it. `had` are the skills
/// from before.
pub(super) fn beyond(
    plan: &LevelUpPlan,
    choices: &LevelUp,
    had: &BTreeSet<Skill>,
    known: &[SpellSummary],
) -> Vec<String> {
    let offers = &plan.offers;
    let mut wrong = Vec::new();
    if choices.subclass.is_some() && offers.subclass.is_none() {
        wrong.push("This level brings no subclass.".to_owned());
    }
    let points: u32 = choices
        .abilities
        .values()
        .map(|points| u32::from(*points))
        .sum();
    let most = match (offers.ability_points, &choices.feat) {
        (0, Some(_)) => {
            wrong.push("This level brings no feat.".to_owned());
            0
        }
        // Some feats bring one point of their own.
        (_, Some(_)) => 1,
        (points, None) => u32::from(points),
    };
    if points > most {
        wrong.push(format!(
            "This level has {most} points for abilities, and {points} are spent."
        ));
    }
    let offer = offers.skills.as_ref();
    let room = offer.map_or(0, |offer| usize::from(offer.choose));
    let fits = |skill: &Skill| {
        !had.contains(skill)
            && offer.is_some_and(|offer| offer.from.is_empty() || offer.from.contains(skill))
    };
    if choices.skills.len() > room || !choices.skills.iter().all(fits) {
        wrong.push(if room == 0 {
            "This level brings no skills.".to_owned()
        } else {
            format!("Choose {room} new skills of: {}.", skills_of(offer))
        });
    }
    let trained = |skill: &Skill| had.contains(skill) || choices.skills.contains(skill);
    if choices.expertise.len() > offers.expertise || !choices.expertise.iter().all(trained) {
        wrong.push(match offers.expertise {
            0 => "This level brings no expertise.".to_owned(),
            count => {
                format!("Expertise is for {count} skills that the character is proficient in.")
            }
        });
    }
    if let Some(offer) = &plan.spells {
        wrong.extend(too_much_magic(offer, &choices.spells, known));
    }
    wrong
}

fn too_much_magic(offer: &SpellOffer, new: &[NewSpell], known: &[SpellSummary]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (cantrips, pool, what) in [
        (true, offer.cantrips, "cantrips"),
        (false, offer.spells, "spells"),
    ] {
        let some = new.iter().any(|spell| (spell.level == Some(0)) == cantrips);
        if some && pool.have > pool.total {
            wrong.push(format!(
                "The class has {} {what} at this level, and these would be {}.",
                pool.total, pool.have
            ));
        }
    }
    let high = new
        .iter()
        .filter(|spell| spell.level > Some(offer.highest_level));
    let high: Vec<_> = high.map(|spell| spell.name.as_str()).collect();
    if !high.is_empty() {
        wrong.push(format!(
            "The class casts up to level {}, which is too low for {}.",
            offer.highest_level,
            high.join(", ")
        ));
    }
    let has_list = known.iter().any(|spell| on_list(spell, offer));
    let others = new.iter().filter(|spell| {
        let entry = known
            .iter()
            .find(|entry| Some(&entry.id) == spell.reference.as_ref());
        !entry.is_some_and(|entry| on_list(entry, offer))
    });
    let others: Vec<_> = others.map(|spell| spell.name.as_str()).collect();
    if has_list && others.len() > offer.any_class {
        wrong.push(format!(
            "Not on the {} list: {}.",
            offer.class,
            others.join(", ")
        ));
    }
    wrong
}

/// Whether the class has the spell on its list, by itself or from the subclass.
pub(super) fn on_list(spell: &SpellSummary, offer: &SpellOffer) -> bool {
    spell
        .data
        .classes
        .iter()
        .any(|class| same(class, &offer.class))
        || offer.also.iter().any(|name| same(name, &spell.name))
}

/// The name behind a choice.
pub(super) fn name(choice: &RefOrText) -> &str {
    match choice {
        RefOrText::Ref(link) => &link.name,
        RefOrText::Text(name) => name,
    }
}
