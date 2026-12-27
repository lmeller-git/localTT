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
    level_up::{LevelIn, LevelUp, LevelUpPlan, Missing},
    ports::store::{CampaignStore, StatePatch},
    rules::{Finding, WrittenNumbers},
    services::{check_draft, level_up_draft, level_up_plan},
    state::LoadedCampaign,
    testing::BoundExecutor,
};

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

/// A character at level 1 with the features and saves a new sheet gets.
fn beginner(class: &str, owner: PlayerId) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder
        .abilities(Abilities::all(14))
        .hp(10, 10)
        .class_level(RefOrText::Text(class.to_owned()), 1, None);
    builder
        .build_entity(EntityKind::Pc, EntityId::new(), class, owner)
        .expect("a valid character")
}

/// Runs `next` on the character until it has no more choices, and gives every
/// plan on the way with the sheet at the end.
fn play(
    class: &str,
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
        spells: Vec::new(),
        release: BTreeSet::new(),
    }
}

/// Takes the first known subclass and learns what the plan asks for.
fn complete(plan: &LevelUpPlan, choices: LevelUp) -> LevelUp {
    let count = |of: fn(&Missing) -> usize| plan.missing.iter().map(of).sum::<usize>();
    let spells = |level: u8, count: usize| {
        (0..count).map(move |_| NewSpell {
            name: "Spell".to_owned(),
            reference: None,
            level: Some(level),
            prepared: false,
        })
    };
    let cantrips = count(|missing| match missing {
        Missing::Cantrips(count) => *count,
        _ => 0,
    });
    let learned = count(|missing| match missing {
        Missing::Spells(count) => *count,
        _ => 0,
    });
    LevelUp {
        subclass: plan.offers.subclass.as_ref().map(|offer| {
            let known = offer.known.first().expect("the source has a subclass");
            RefOrText::Text(known.name.clone())
        }),
        feat: (plan.offers.ability_points > 0).then(|| RefOrText::Text("Grappler".to_owned())),
        spells: spells(0, cantrips).chain(spells(1, learned)).collect(),
        ..choices
    }
}

#[test]
fn every_class_reaches_level_20_one_level_at_a_time() {
    for (class, subclass_level) in CLASSES {
        let (sheet, plans) = play(class, |sheet| {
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
    for (class, _) in CLASSES {
        let source = shipped();
        let (sheet, plans) = play(class, |sheet| {
            if sheet.body.levels[0].level >= 20 {
                return None;
            }
            // The plan without choices says what the level asks for.
            let plan = level_up_draft(
                sheet,
                &level_in(class),
                &source,
                CampaignTime::from_seconds(0),
            )
            .expect("the plan is made");
            Some(complete(&plan, level_in(class)))
        });

        assert_eq!(plans.len(), 19, "{class}");
        for plan in &plans {
            assert_eq!(plan.missing, [], "{class} {}", plan.class_level);
        }
        assert!(sheet.body.levels[0].subclass.is_some(), "{class}");
        let check = check_draft(
            &sheet,
            &WrittenNumbers::default(),
            &source,
            CampaignTime::from_seconds(0),
        )
        .expect("the source answers");
        assert_eq!(check.unknown_classes, Vec::<String>::new());
        let names: BTreeSet<&str> = sheet
            .body
            .features
            .iter()
            .map(|feature| feature.name.as_str())
            .collect();
        assert!(names.len() >= 10, "{class}: {names:?}");
        // Level 1 was not taken here, so its skills and spells are missing.
        for finding in &check.findings {
            let (Finding::Skills(count) | Finding::Cantrips(count) | Finding::Spells(count)) =
                finding
            else {
                panic!("{class}: {finding:?}");
            };
            assert!(count.written < count.lowest, "{class}: {finding:?}");
        }
    }
}

#[test]
fn a_fighter_who_becomes_a_wizard_is_told_what_it_takes() {
    let order = ["Fighter", "Wizard", "Wizard", "Fighter"];
    let mut taken = 0;

    let (sheet, plans) = play("Fighter", |_| {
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
    assert_eq!(plans[1].missing, [Missing::Cantrips(3)]);
    assert!(plans[2].requirements.is_empty() && plans[3].requirements.is_empty());
    // 10 at level 1, then 6 and 4 on average, each with 2 for Constitution.
    assert_eq!(sheet.body.hp.max, 10 + 8 + 6 + 6 + 8);
}
