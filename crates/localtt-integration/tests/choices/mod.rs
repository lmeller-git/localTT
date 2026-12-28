//! Makes the choices that a plan leaves open, with the shipped reference.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use localtt_adapter::reference::{IndexedSources, SHIPPED_DATA_ROOT};
use localtt_core::types::{RefOrText, Skill, SkillProficiency, StatblockEntity};
use localtt_engine::{
    commands::NewSpell,
    content::ReferenceSource,
    level_up::{Learns, LevelIn, LevelUp, LevelUpPlan, Missing, OptionPick},
};

pub(crate) const ALL_SKILLS: [Skill; 18] = [
    Skill::Acrobatics,
    Skill::AnimalHandling,
    Skill::Arcana,
    Skill::Athletics,
    Skill::Deception,
    Skill::History,
    Skill::Insight,
    Skill::Intimidation,
    Skill::Investigation,
    Skill::Medicine,
    Skill::Nature,
    Skill::Perception,
    Skill::Performance,
    Skill::Persuasion,
    Skill::Religion,
    Skill::SleightOfHand,
    Skill::Stealth,
    Skill::Survival,
];

pub(crate) fn shipped() -> IndexedSources {
    IndexedSources::from_dirs(&[PathBuf::from(SHIPPED_DATA_ROOT)])
        .expect("the shipped snapshot loads")
}

pub(crate) fn level_in(class: &str) -> LevelUp {
    LevelUp {
        class: LevelIn::Class {
            class: RefOrText::Text(class.to_owned()),
            hit_die: None,
        },
        hit_die_roll: None,
        subclass: None,
        abilities: BTreeMap::new(),
        feat: None,
        skills: BTreeSet::new(),
        expertise: BTreeSet::new(),
        options: Vec::new(),
        spells: Vec::new(),
        forget: None,
        release: BTreeSet::new(),
    }
}

/// Makes the first choice that is left for everything the plan asks for.
pub(crate) fn complete(
    sheet: &StatblockEntity,
    plan: &LevelUpPlan,
    source: &IndexedSources,
    mut choices: LevelUp,
) -> LevelUp {
    if let Some(offer) = &plan.offers.subclass {
        let known = offer.known.first().expect("the source has a subclass");
        let name = RefOrText::Text(known.name.clone());
        choices.subclass = Some(name);
    }
    if let Some(feat) = plan.offers.feats.first() {
        choices.feat = Some(RefOrText::Text(feat.name.clone()));
    }
    let known = &sheet.body.proficiencies.skills;
    for missing in &plan.missing {
        match missing {
            Missing::Skills(count) => {
                let offer = plan.offers.skills.as_ref().expect("skills are offered");
                let from = if offer.from.is_empty() {
                    ALL_SKILLS.to_vec()
                } else {
                    offer.from.clone()
                };
                let taken = choices.skills.clone();
                let open = from
                    .into_iter()
                    .filter(|skill| !known.contains_key(skill) && !taken.contains(skill));
                choices.skills.extend(open.take(*count));
            }
            Missing::Expertise(count) => {
                let open = known
                    .iter()
                    .filter(|(_, level)| **level == SkillProficiency::Proficient)
                    .map(|(skill, _)| *skill)
                    .chain(choices.skills.clone());
                choices.expertise.extend(open.take(*count));
            }
            Missing::Options { feature, count } => {
                let mut pools = plan.offers.options.iter();
                let pool = pools
                    .find(|pool| pool.feature == *feature)
                    .expect("the options are offered");
                let picked = pool.open.iter().take(*count).map(|option| OptionPick {
                    feature: feature.clone(),
                    name: option.name.clone(),
                });
                choices.options.extend(picked);
            }
            Missing::Cantrips(count) => {
                let new = pick_spells(sheet, plan, source, &choices, (true, *count));
                choices.spells.extend(new);
            }
            Missing::Spells(count) | Missing::Prepared(count) => {
                let new = pick_spells(sheet, plan, source, &choices, (false, *count));
                choices.spells.extend(new);
            }
            Missing::HitPoints
            | Missing::Subclass(_)
            | Missing::SubclassFeature(_)
            | Missing::AbilityPoints(_) => {}
        }
    }
    choices
}

/// Spells from the list of the class that are not on the sheet yet.
fn pick_spells(
    sheet: &StatblockEntity,
    plan: &LevelUpPlan,
    source: &IndexedSources,
    choices: &LevelUp,
    (cantrips, count): (bool, usize),
) -> Vec<NewSpell> {
    let offer = plan.spells.as_ref().expect("the class casts");
    let written = sheet.body.spellcasting.iter();
    let known: BTreeSet<&str> = written
        .flat_map(|block| &block.spells)
        .map(|spell| spell.name.as_str())
        .chain(choices.spells.iter().map(|spell| spell.name.as_str()))
        .chain(offer.always.iter().map(String::as_str))
        .collect();
    source
        .spells()
        .expect("the source works")
        .into_iter()
        .filter(|spell| spell.data.classes.contains(&offer.class))
        .filter(|spell| (spell.data.level == 0) == cantrips)
        .filter(|spell| spell.data.level <= offer.highest_level)
        .filter(|spell| !known.contains(spell.name.as_str()))
        .take(count)
        .map(|spell| NewSpell {
            name: spell.name,
            reference: Some(spell.id),
            level: Some(spell.data.level),
            prepared: offer.learns != Learns::Spellbook,
        })
        .collect()
}
