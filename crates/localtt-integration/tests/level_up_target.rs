//! Levels characters up with the shipped class tables, one level at a time.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use localtt_adapter::{
    reference::{IndexedSources, SHIPPED_DATA_ROOT},
    store::MemoryStore,
};
use localtt_core::{
    builders::{CampaignBuilder, StatblockBuilder},
    types::{
        Abilities,
        Ability,
        AnyEntity,
        CampaignTime,
        DiceResult,
        EntityId,
        EntityKind,
        PlayerId,
        RefOrText,
        Skill,
        SkillProficiency,
        StatblockEntity,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    commands::{Command, CommandEnv, NewSpell},
    content::ReferenceSource,
    dice::RollPlan,
    error::EngineError,
    level_up::{Learns, LevelIn, LevelUp, LevelUpPlan, Missing, OptionPick},
    ports::store::{CampaignStore, StatePatch},
    rules::WrittenNumbers,
    services::{check_draft, level_up_draft, level_up_plan},
    state::LoadedCampaign,
    testing::BoundExecutor,
};

/// The skills of the background of every tester.
const BACKGROUND: [Skill; 2] = [Skill::SleightOfHand, Skill::Medicine];

const ALL_SKILLS: [Skill; 18] = [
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

/// The classes of the source, with the level at which each chooses a subclass.
const CLASSES: [(&str, i32); 12] = [
    ("Barbarian", 3),
    ("Bard", 3),
    ("Cleric", 1),
    ("Druid", 2),
    ("Fighter", 3),
    ("Monk", 3),
    ("Paladin", 3),
    ("Ranger", 3),
    ("Rogue", 3),
    ("Sorcerer", 1),
    ("Warlock", 1),
    ("Wizard", 2),
];

fn shipped() -> IndexedSources {
    IndexedSources::from_dirs(&[PathBuf::from(SHIPPED_DATA_ROOT)])
        .expect("the shipped snapshot loads")
}

struct Env(IndexedSources);

impl CommandEnv for Env {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(1_750_000_000)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &self.0
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "a level needs no dice".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// A character at level 1 with the features and saves a new sheet gets, or with
/// no class yet. The background gives two skills.
fn beginner(class: Option<&str>, owner: PlayerId) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(14));
    for skill in BACKGROUND {
        builder.skill(skill, SkillProficiency::Proficient);
    }
    match class {
        Some(class) => {
            builder
                .hp(10, 10)
                .class_level(RefOrText::Text(class.to_owned()), 1, None);
        }
        None => {
            builder.hp(0, 0);
        }
    }
    builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Tester", owner)
        .expect("a valid character")
}

/// Runs `next` on the character until it has no more choices, and gives every
/// plan on the way with the sheet at the end.
fn play(
    class: Option<&str>,
    mut next: impl FnMut(&StatblockEntity) -> Option<LevelUp>,
) -> (StatblockEntity, Vec<LevelUpPlan>) {
    let source = shipped();
    let mut campaign = CampaignBuilder::new("Levels");
    let dm = campaign.dm("Dungeon Master");
    let campaign = campaign.build();
    let mut store = MemoryStore::new();
    store
        .apply(&StatePatch {
            campaign: Some(&campaign),
            upserts: Vec::new(),
            removals: Vec::new(),
            feed_appends: Vec::new(),
            feed_keep_from: None,
        })
        .expect("a fresh store accepts the campaign");
    let state = LoadedCampaign::from_snapshot(store.load().expect("it was just committed"));
    let mut executor = BoundExecutor::new(Box::new(state), &mut store, Box::new(Env(shipped())));
    let sheet = beginner(class, dm);
    let id = sheet.id;
    executor
        .execute_as(
            dm,
            &Command::CreateEntity {
                entity: Box::new(AnyEntity::from(sheet)),
            },
        )
        .expect("the character is created");
    let mut plans = Vec::new();
    loop {
        let AnyEntity::Statblock(sheet) = executor
            .state()
            .entity(id)
            .expect("the store works")
            .expect("the character is there")
        else {
            panic!("a character is a statblock");
        };
        let Some(choices) = next(&sheet) else {
            return (sheet, plans);
        };
        let plan =
            level_up_plan(executor.state(), &source, id, &choices, dm).expect("the plan is made");
        executor
            .execute(&Command::LevelUp {
                entity: id,
                choices: Box::new(choices),
                expected_rev: Some(sheet.rev),
            })
            .expect("the level is added");
        plans.push(plan);
    }
}

fn level_in(class: &str) -> LevelUp {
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
fn complete(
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

/// Fills in a level until nothing is left to choose.
fn finish(sheet: &StatblockEntity, class: &str, source: &IndexedSources) -> LevelUp {
    let mut choices = level_in(class);
    // A subclass brings choices of its own, and one of them can bring spells.
    for _ in 0..4 {
        let plan = level_up_draft(sheet, &choices, source, CampaignTime::from_seconds(0))
            .expect("the plan is made");
        if plan.missing.is_empty() {
            break;
        }
        choices = complete(sheet, &plan, source, choices);
    }
    choices
}

#[test]
fn every_class_reaches_level_20_one_level_at_a_time() {
    for (class, subclass_level) in CLASSES {
        let (sheet, plans) = play(Some(class), |sheet| {
            (sheet.body.levels[0].level < 20).then(|| level_in(class))
        });

        assert_eq!(plans.len(), 19, "{class}");
        assert_eq!(sheet.body.levels.len(), 1, "{class}");
        assert!(plans.iter().all(|plan| plan.requirements.is_empty()));
        for (plan, level) in plans.iter().zip(2..) {
            assert_eq!((plan.class_level, plan.total_level), (level, level));
            let due = level >= subclass_level;
            assert_eq!(plan.offers.subclass.is_some(), due, "{class} {level}");
        }
        let bonus: Vec<i32> = plans
            .iter()
            .filter(|plan| {
                plan.numbers
                    .iter()
                    .any(|change| change.stat.to_string() == "proficiency_bonus")
            })
            .map(|plan| plan.total_level)
            .collect();
        assert_eq!(bonus, [5, 9, 13, 17], "{class}");
        let average = sheet.body.hp.max;
        assert_eq!(plans[18].hit_points.maximum, average, "{class}");
        assert_eq!(sheet.body.hp.current, average, "{class}");
    }
}

#[test]
fn a_character_that_makes_every_choice_passes_the_check() {
    let source = shipped();
    for (class, _) in CLASSES {
        let (sheet, plans) = play(None, |sheet| {
            let level = sheet.body.levels.first().map_or(0, |line| line.level);
            (level < 20).then(|| finish(sheet, class, &source))
        });

        assert_eq!(plans.len(), 20, "{class}");
        for plan in &plans {
            assert_eq!(plan.missing, [], "{class} {}", plan.class_level);
        }
        let check = check_draft(
            &sheet,
            &WrittenNumbers::default(),
            &source,
            CampaignTime::from_seconds(0),
        )
        .expect("the source answers");
        assert_eq!(check.unknown_classes, Vec::<String>::new());
        assert_eq!(check.findings, [], "{class}");
        let names: BTreeSet<&str> = sheet
            .body
            .features
            .iter()
            .map(|feature| feature.name.as_str())
            .collect();
        assert!(names.len() >= 10, "{class}: {names:?}");
    }
}

#[test]
fn a_paladin_is_asked_for_every_choice_up_to_level_7() {
    let mut open = Vec::new();
    let source = shipped();

    let (sheet, plans) = play(Some("Paladin"), |sheet| {
        let level = sheet.body.levels[0].level;
        let mut choices = level_in("Paladin");
        if level == 2 {
            choices.subclass = Some(RefOrText::Text("Oath of Devotion".to_owned()));
        }
        (level < 7).then_some(choices)
    });

    for plan in &plans {
        let offer = plan.spells.as_ref().expect("a paladin casts");
        assert_eq!(offer.cantrips.total, 0, "paladins have no cantrips");
        open.push((
            plan.class_level,
            offer.spells.missing(),
            offer.highest_level,
        ));
    }
    // Half the level and two for Charisma.
    assert_eq!(
        open,
        [
            (2, 3, 1),
            (3, 3, 1),
            (4, 4, 1),
            (5, 4, 2),
            (6, 5, 2),
            (7, 5, 2)
        ]
    );
    let style = Missing::Options {
        feature: "Fighting Style".to_owned(),
        count: 1,
    };
    assert!(plans.iter().all(|plan| plan.missing.contains(&style)));
    // The spells of the oath come by themselves and stay out of the count.
    let always = |level: usize| {
        plans[level - 2]
            .spells
            .as_ref()
            .map(|spells| &spells.always)
    };
    let first = ["Protection from Evil and Good", "Sanctuary"].map(str::to_owned);
    assert_eq!(always(3), Some(&first.to_vec()));
    assert_eq!(always(4), Some(&Vec::new()));
    let written = &sheet.body.spellcasting[0].spells;
    let names: Vec<&str> = written.iter().map(|spell| spell.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Protection from Evil and Good",
            "Sanctuary",
            "Lesser Restoration",
            "Zone of Truth"
        ]
    );
    let all = source.spells().expect("the source works");
    assert!(written.iter().all(|spell| {
        let entry = all.iter().find(|entry| entry.name == spell.name);
        spell.prepared
            && spell.reference.as_ref() == entry.map(|entry| &entry.id)
            && spell.level == entry.map(|entry| entry.data.level)
    }));
}

#[test]
fn a_new_character_chooses_skills_from_the_list_of_the_class() {
    let source = shipped();
    let rogue = |class: Option<&str>| {
        let sheet = beginner(class, PlayerId::new());
        let plan = level_up_draft(
            &sheet,
            &level_in("Rogue"),
            &source,
            CampaignTime::from_seconds(0),
        );
        plan.expect("the plan is made").offers
    };

    let first = rogue(None);
    let second = rogue(Some("Fighter"));

    let list = first.skills.expect("a first class gives skills");
    assert_eq!((list.choose, list.from.len()), (4, 11));
    assert!(list.from.contains(&Skill::Stealth) && !list.from.contains(&Skill::Arcana));
    let list = second.skills.expect("a rogue also gives one later");
    assert_eq!((list.choose, list.from.len()), (1, 11));
    assert_eq!((first.expertise, second.expertise), (2, 2));
}

#[test]
fn a_fighter_who_becomes_a_wizard_is_told_what_it_takes() {
    let order = ["Fighter", "Wizard", "Wizard", "Fighter"];
    let mut taken = 0;

    let (sheet, plans) = play(Some("Fighter"), |_| {
        let class = order.get(taken)?;
        taken += 1;
        Some(level_in(class))
    });

    let levels: Vec<i32> = sheet.body.levels.iter().map(|line| line.level).collect();
    assert_eq!(levels, [3, 2]);
    let needed: Vec<_> = plans[1]
        .requirements
        .iter()
        .map(|need| (need.class.as_str(), need.any_of.clone(), need.met()))
        .collect();
    assert_eq!(
        needed,
        [
            ("Fighter", vec![Ability::Strength, Ability::Dexterity], true),
            ("Wizard", vec![Ability::Intelligence], true),
        ]
    );
    assert_eq!(
        plans[1].missing,
        [Missing::Cantrips(3), Missing::Spells(6)],
        "the fighter's style is not a choice of the wizard"
    );
    assert!(plans[2].requirements.is_empty() && plans[3].requirements.is_empty());
    // 10 at level 1, then 6 and 4 on average, each with 2 for Constitution.
    assert_eq!(sheet.body.hp.max, 10 + 8 + 6 + 6 + 8);
}
