use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        ContentRef,
        EntityId,
        EntityKind,
        Formula,
        PlayerId,
        Recharge,
        RefId,
        Resource,
        ResourceId,
    },
};

use super::*;
use crate::content::test_classes::TestClasses;

/// Every score is 14, so every modifier is 2.
fn character(lines: &[(&str, i32)]) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(14)).hp(20, 15);
    for (class, level) in lines {
        builder.class_level(text(class), *level, None);
    }
    let mut sheet = builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Ada", PlayerId::new())
        .expect("a valid character");
    let content = materialize_content(&sheet, &TestClasses).expect("the source works");
    rules::fill_from_classes(&mut sheet.body, &content, &mut FeatureEntryId::new);
    sheet
}

fn text(name: &str) -> RefOrText {
    RefOrText::Text(name.to_owned())
}

fn link(id: &str, name: &str) -> RefOrText {
    RefOrText::Ref(ContentRef {
        id: RefId::parse(id).expect("a literal reference"),
        name: name.to_owned(),
    })
}

fn another(class: LevelIn) -> LevelUp {
    LevelUp {
        class,
        hit_die_roll: None,
        subclass: None,
        abilities: BTreeMap::new(),
        feat: None,
        skills: BTreeSet::new(),
        spells: Vec::new(),
        release: BTreeSet::new(),
    }
}

/// One more level in the first class.
fn next(sheet: &StatblockEntity) -> LevelUp {
    another(LevelIn::Line(sheet.body.levels[0].id))
}

fn new_class(name: &str) -> LevelUp {
    another(LevelIn::Class {
        class: text(name),
        hit_die: None,
    })
}

fn level(sheet: &StatblockEntity, choices: &LevelUp) -> (StatblockEntity, LevelUpPlan) {
    let mut env = PreviewEnv {
        reference: &TestClasses,
    };
    apply(sheet, choices, CampaignTime::from_seconds(0), &mut env).expect("the level applies")
}

fn refusal(sheet: &StatblockEntity, choices: &LevelUp) -> String {
    match plan(sheet, choices, &TestClasses, CampaignTime::from_seconds(0)) {
        Err(EngineError::Malformed { reason }) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn spell(name: &str, level: u8) -> NewSpell {
    NewSpell {
        name: name.to_owned(),
        reference: None,
        level: Some(level),
        prepared: false,
    }
}

fn stat(name: &str) -> StatKey {
    StatKey::parse(name).expect("a literal stat")
}

#[test]
fn a_level_adds_the_average_and_the_features() {
    let sheet = character(&[("Fighter", 1)]);

    let (after, plan) = level(&sheet, &next(&sheet));

    assert_eq!((after.body.levels[0].level, plan.class_level), (2, 2));
    assert_eq!((plan.class.as_str(), plan.total_level), ("Fighter", 2));
    assert_eq!(plan.features, ["Action Surge"]);
    assert_eq!(after.body.features.len(), 2);
    assert_eq!(
        plan.hit_points,
        HitPointGain {
            die: Some(10),
            first: false,
            constitution: 2,
            earlier_levels: 0,
            average: Some(6),
            rolled: Some(6),
            gained: 8,
            maximum: 28,
        }
    );
    assert_eq!((after.body.hp.max, after.body.hp.current), (28, 23));
    assert_eq!(
        plan.trackers,
        [TrackerChange {
            kind: ResourceKind::HitDie { sides: 10 },
            before: 1,
            after: 2,
        }]
    );
    assert_eq!(plan.missing, []);
    assert_eq!(plan.requirements, []);
}

#[test]
fn a_roll_replaces_the_average_and_has_to_fit_the_die() {
    let sheet = character(&[("Fighter", 1)]);
    let rolled = |roll| LevelUp {
        hit_die_roll: Some(roll),
        ..next(&sheet)
    };

    let (after, plan) = level(&sheet, &rolled(1));

    assert_eq!(
        (plan.hit_points.average, plan.hit_points.gained),
        (Some(6), 3)
    );
    assert_eq!(after.body.hp.max, 23);
    assert_eq!(
        refusal(&sheet, &rolled(11)),
        "a hit die with 10 sides cannot show 11"
    );
    assert!(refusal(&sheet, &rolled(0)).contains("cannot show 0"));
}

#[test]
fn a_level_adds_at_least_one_hit_point() {
    let mut sheet = character(&[("Fighter", 1)]);
    sheet.body.abilities.constitution = 1;

    let (_, plan) = level(
        &sheet,
        &LevelUp {
            hit_die_roll: Some(2),
            ..next(&sheet)
        },
    );

    assert_eq!(
        (plan.hit_points.constitution, plan.hit_points.gained),
        (-5, 1)
    );
}

#[test]
fn somebody_at_zero_hit_points_stays_down() {
    let mut sheet = character(&[("Fighter", 1)]);
    sheet.body.hp.current = 0;

    let (after, _) = level(&sheet, &next(&sheet));

    assert_eq!((after.body.hp.max, after.body.hp.current), (28, 0));
}

#[test]
fn a_higher_constitution_counts_for_every_level() {
    let sheet = character(&[("Fighter", 3)]);
    let choices = LevelUp {
        abilities: [(Ability::Constitution, 2)].into(),
        ..next(&sheet)
    };

    let (after, plan) = level(&sheet, &choices);

    assert_eq!(after.body.abilities.constitution, 16);
    assert_eq!(
        (plan.hit_points.constitution, plan.hit_points.earlier_levels),
        (3, 3)
    );
    assert_eq!(plan.hit_points.gained, 6 + 3 + 3);
    let scores: Vec<_> = plan
        .numbers
        .iter()
        .filter(|change| change.stat == stat("ability_mod.con"))
        .map(|change| (change.before, change.after))
        .collect();
    assert_eq!(scores, [(2, 3)]);
}

#[test]
fn the_choices_of_a_level_are_offered_and_missed() {
    let sheet = character(&[("Fighter", 2)]);

    let (_, third) = level(&sheet, &next(&sheet));

    let offer = third.offers.subclass.expect("a fighter chooses at level 3");
    assert_eq!(offer.name, "Martial Archetype");
    let known: Vec<_> = offer
        .known
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(known, ["Champion"]);
    assert_eq!(
        third.missing,
        [Missing::Subclass("Martial Archetype".to_owned())]
    );

    let (after, chosen) = level(
        &sheet,
        &LevelUp {
            subclass: Some(link("test:subclass/champion", "Champion")),
            ..next(&sheet)
        },
    );
    assert_eq!(chosen.features, ["Improved Critical"]);
    assert_eq!(chosen.missing, []);

    let (_, fourth) = level(&after, &next(&after));
    assert_eq!(fourth.offers.subclass, None);
    assert_eq!(fourth.offers.ability_points, 2);
    assert_eq!(fourth.missing, [Missing::AbilityPoints(2)]);
}

#[test]
fn a_subclass_that_was_skipped_is_still_open_later() {
    let sheet = character(&[("Fighter", 4)]);

    let (_, plan) = level(&sheet, &next(&sheet));

    assert!(plan.offers.subclass.is_some());
    assert_eq!(
        plan.missing,
        [Missing::Subclass("Martial Archetype".to_owned())]
    );
}

#[test]
fn a_subclass_without_data_brings_its_features_by_hand() {
    let sheet = character(&[("Fighter", 2)]);
    let choices = LevelUp {
        subclass: Some(text("Gravewalker")),
        ..next(&sheet)
    };

    let (after, plan) = level(&sheet, &choices);

    assert_eq!(after.body.levels[0].subclass, Some(text("Gravewalker")));
    assert_eq!(
        plan.missing,
        [Missing::SubclassFeature("Martial Archetype".to_owned())]
    );
}

#[test]
fn points_can_be_split_or_traded_for_a_feat() {
    let sheet = character(&[("Fighter", 3)]);
    let with = |abilities: &[(Ability, u8)], feat: Option<RefOrText>| LevelUp {
        abilities: abilities.iter().copied().collect(),
        feat,
        subclass: Some(text("Champion")),
        ..next(&sheet)
    };

    let (_, one) = level(&sheet, &with(&[(Ability::Strength, 1)], None));
    let (split, two) = level(
        &sheet,
        &with(&[(Ability::Strength, 1), (Ability::Wisdom, 1)], None),
    );
    let (trained, feat) = level(&sheet, &with(&[], Some(text(" Grappler "))));

    assert_eq!(one.missing, [Missing::AbilityPoints(1)]);
    assert_eq!(two.missing, []);
    assert_eq!(
        (split.body.abilities.strength, split.body.abilities.wisdom),
        (15, 15)
    );
    assert_eq!(feat.missing, []);
    let entry = trained.body.features.last().expect("a feat was added");
    assert_eq!(
        (entry.name.as_str(), entry.category),
        ("Grappler", FeatureCategory::Feat)
    );
}

#[test]
fn impossible_choices_are_refused() {
    let mut sheet = character(&[("Fighter", 3)]);
    sheet.body.abilities.strength = 19;
    let base = next(&sheet);
    let three = [(Ability::Strength, 1), (Ability::Wisdom, 2)].into();
    let too_high = [(Ability::Strength, 2)].into();

    for (choices, reason) in [
        (
            LevelUp {
                abilities: three,
                ..base.clone()
            },
            "at most 2 points",
        ),
        (
            LevelUp {
                abilities: too_high,
                ..base.clone()
            },
            "above 20",
        ),
        (
            LevelUp {
                feat: Some(link("test:class/fighter", "Fighter")),
                ..base.clone()
            },
            "is not a feat",
        ),
        (
            LevelUp {
                subclass: Some(text(" ")),
                ..base.clone()
            },
            "the subclass needs a name",
        ),
        (
            another(LevelIn::Line(ClassLevelId::new())),
            "not on the sheet",
        ),
        (
            another(LevelIn::Class {
                class: text("Gunslinger"),
                hit_die: Some(1),
            }),
            "2 to 20 sides",
        ),
        (
            LevelUp {
                spells: vec![spell("Light", 0)],
                ..base
            },
            "no spellcasting ability",
        ),
    ] {
        let refused = refusal(&sheet, &choices);
        assert!(refused.contains(reason), "{refused}");
    }

    let full = character(&[("Fighter", 12), ("Wizard", 8)]);
    assert!(refusal(&full, &next(&full)).contains("at most 20 levels"));
    let mut monster = sheet;
    monster.body.profile = Profile::Creature;
    assert!(refusal(&monster, &next(&monster)).contains("only a character"));
}

#[test]
fn a_second_class_names_the_scores_it_needs() {
    let mut sheet = character(&[("Fighter", 1)]);
    sheet.body.abilities.wisdom = 10;
    sheet.body.proficiencies.armor = "All armor, shields".to_owned();
    sheet.body.proficiencies.weapons = "Simple weapons".to_owned();

    let (after, plan) = level(&sheet, &new_class("ranger"));

    assert_eq!(after.body.levels.len(), 2);
    assert_eq!((plan.class_level, plan.total_level), (1, 2));
    let needed: Vec<_> = plan
        .requirements
        .iter()
        .map(|need| {
            (
                need.class.as_str(),
                need.any_of.len(),
                need.score,
                need.met(),
            )
        })
        .collect();
    assert_eq!(
        needed,
        [
            ("Fighter", 2, 14, true),
            ("ranger", 1, 14, true),
            ("ranger", 1, 10, false),
        ]
    );
    assert_eq!(plan.proficiencies, ["martial weapons"]);
    assert_eq!(after.body.proficiencies.armor, "All armor, shields");
    assert_eq!(
        after.body.proficiencies.weapons,
        "Simple weapons, martial weapons"
    );
    assert_eq!(plan.missing, [Missing::Skills(1)]);
    assert_eq!(
        after.body.proficiencies.saves,
        sheet.body.proficiencies.saves
    );

    // The next level in it asks for nothing again.
    let again = level(&after, &new_class("Ranger")).1;
    assert_eq!((again.class_level, again.requirements.len()), (2, 0));
    assert_eq!(again.offers.skills, None);
}

#[test]
fn chosen_skills_do_not_take_away_expertise() {
    let mut sheet = character(&[("Fighter", 1)]);
    let skills = &mut sheet.body.proficiencies.skills;
    skills.insert(Skill::Stealth, SkillProficiency::Expertise);
    let choices = LevelUp {
        skills: [Skill::Stealth, Skill::Nature].into(),
        ..new_class("Ranger")
    };

    let (after, plan) = level(&sheet, &choices);

    let skills = &after.body.proficiencies.skills;
    assert_eq!(skills[&Skill::Stealth], SkillProficiency::Expertise);
    assert_eq!(skills[&Skill::Nature], SkillProficiency::Proficient);
    assert_eq!(plan.missing, []);
}

#[test]
fn the_first_level_takes_the_whole_die_and_the_saves() {
    let mut sheet = character(&[]);
    sheet.body.hp = localtt_core::types::Hp::default();
    sheet.body.hp.max = 1;
    sheet.body.hp.current = 1;

    let (after, plan) = level(&sheet, &new_class("Fighter"));

    assert!(plan.hit_points.first);
    assert_eq!(plan.hit_points.rolled, Some(10));
    assert_eq!(
        after.body.proficiencies.saves,
        [Ability::Wisdom].into_iter().collect()
    );
    assert_eq!(plan.requirements, []);
}

#[test]
fn a_class_without_data_needs_its_hit_die() {
    let sheet = character(&[("Fighter", 1)]);
    let gunslinger = |hit_die| {
        another(LevelIn::Class {
            class: text("Gunslinger"),
            hit_die,
        })
    };

    let (_, unknown) = level(&sheet, &gunslinger(None));
    let (after, known) = level(&sheet, &gunslinger(Some(8)));

    assert_eq!(unknown.missing, [Missing::HitPoints]);
    assert_eq!(
        (unknown.hit_points.rolled, unknown.hit_points.gained),
        (None, 0)
    );
    assert_eq!(known.missing, []);
    assert_eq!(known.hit_points.gained, 7);
    assert_eq!(after.body.levels[1].hit_die, Some(8));
}

#[test]
fn a_caster_learns_spells_and_gets_better_slots() {
    let mut sheet = character(&[("Warlock", 2)]);
    sheet.body.resources = vec![Resource {
        id: ResourceId::new(),
        name: "Pact slots".to_owned(),
        kind: ResourceKind::HitDie { sides: 8 },
        max: Formula::Const(2),
        current: 1,
        recharge: Recharge::Long,
    }];

    let (_, open) = level(&sheet, &next(&sheet));
    let (after, plan) = level(
        &sheet,
        &LevelUp {
            spells: vec![spell("Hex", 1)],
            ..next(&sheet)
        },
    );

    assert_eq!(open.pact_level, Some(2));
    assert_eq!(
        open.spells,
        Some(SpellCounts {
            ability: Ability::Charisma,
            cantrips: 0,
            learned: 1,
            prepared: None,
            highest_level: 2,
        })
    );
    assert_eq!(open.missing, [Missing::Spells(1)]);
    assert_eq!(plan.missing, []);
    let [block] = &after.body.spellcasting[..] else {
        panic!("one block: {:?}", after.body.spellcasting);
    };
    assert_eq!((block.ability, block.spells.len()), (Ability::Charisma, 1));
    // The spent die stays spent.
    assert_eq!(after.body.resources[0].current, 2);

    let (learned, fourth) = level(
        &after,
        &LevelUp {
            spells: vec![spell("Light", 0)],
            ..next(&after)
        },
    );
    assert_eq!(fourth.missing, [Missing::Spells(1)]);
    assert_eq!(learned.body.spellcasting.len(), 1);
    assert_eq!(learned.body.spellcasting[0].spells.len(), 2);
}

#[test]
fn a_preparing_caster_is_told_how_many() {
    let sheet = character(&[("Paladin", 1)]);

    let (_, plan) = level(&sheet, &next(&sheet));

    let spells = plan.spells.expect("a paladin casts");
    assert_eq!((spells.prepared, spells.highest_level), (Some(3), 1));
    assert_eq!(
        plan.trackers.last(),
        Some(&TrackerChange {
            kind: ResourceKind::SpellSlot { level: 1 },
            before: 0,
            after: 2,
        })
    );
}

#[test]
fn numbers_written_by_hand_are_kept_until_released() {
    let mut sheet = character(&[("Fighter", 4)]);
    let bonus = stat("proficiency_bonus");
    sheet
        .body
        .overrides
        .insert(bonus.clone(), OverrideValue::Int(4));
    let subclass = Some(text("Champion"));
    let keep = LevelUp {
        subclass,
        ..next(&sheet)
    };

    let (kept, plan) = level(&sheet, &keep);
    let (released, after) = level(
        &sheet,
        &LevelUp {
            release: [bonus.clone()].into(),
            ..keep
        },
    );

    assert_eq!(
        plan.kept,
        [KeptNumber {
            stat: bonus.clone(),
            written: 4,
            calculated: 3,
        }]
    );
    assert!(plan.numbers.iter().all(|change| change.stat != bonus));
    assert!(kept.body.overrides.contains_key(&bonus));
    assert!(released.body.overrides.is_empty());
    assert_eq!(after.kept, []);
    assert_eq!(
        after.numbers.iter().find(|change| change.stat == bonus),
        Some(&NumberChange {
            stat: bonus,
            before: 4,
            after: 3,
        })
    );
}

#[test]
fn an_improvement_is_named_but_not_added() {
    let mut sheet = character(&[("Fighter", 10)]);
    sheet.body.levels[0].subclass = Some(text("Champion"));

    let (after, plan) = level(&sheet, &next(&sheet));

    assert_eq!(plan.improvements, ["Extra Attack (2)"]);
    assert_eq!(after.body.features.len(), sheet.body.features.len());
}
