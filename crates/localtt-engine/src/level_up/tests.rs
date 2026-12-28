use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        ContentRef,
        EntityId,
        EntityKind,
        Formula,
        Id,
        PlayerId,
        Recharge,
        RefId,
        Resource,
        ResourceId,
        SpellEntry,
        SpellcastingBlock,
    },
};

use super::*;
use crate::content::{
    ContentData,
    ContentFault,
    Provenance,
    SearchQuery,
    test_classes::{Choosing, TestClasses},
};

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
        expertise: BTreeSet::new(),
        options: Vec::new(),
        spells: Vec::new(),
        forget: None,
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
    level_with(&TestClasses, sheet, choices)
}

fn level_with(
    reference: &dyn ReferenceSource,
    sheet: &StatblockEntity,
    choices: &LevelUp,
) -> (StatblockEntity, LevelUpPlan) {
    let mut env = PreviewEnv { reference };
    apply(sheet, choices, CampaignTime::from_seconds(0), &mut env).expect("the level applies")
}

fn refusal(sheet: &StatblockEntity, choices: &LevelUp) -> String {
    match plan(sheet, choices, &Choosing, CampaignTime::from_seconds(0)) {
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
            traits: 0,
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
            "is not of the kind feat",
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
    // This warlock has none of the spells of the levels before either.
    assert_eq!(
        open.spells,
        Some(SpellOffer {
            ability: Ability::Charisma,
            class: "Warlock".to_owned(),
            also: Vec::new(),
            highest_level: 2,
            cantrips: SpellPool { have: 0, total: 2 },
            spells: SpellPool { have: 0, total: 4 },
            learns: Learns::Known,
            prepared: None,
            any_class: 0,
            always: Vec::new(),
            trade: false,
        })
    );
    assert_eq!(open.missing, [Missing::Cantrips(2), Missing::Spells(4)]);
    assert_eq!(plan.missing, [Missing::Cantrips(2), Missing::Spells(3)]);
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
    assert_eq!(fourth.missing, [Missing::Cantrips(2), Missing::Spells(4)]);
    assert_eq!(learned.body.spellcasting.len(), 1);
    assert_eq!(learned.body.spellcasting[0].spells.len(), 2);
}

#[test]
fn a_preparing_caster_is_told_how_many() {
    let sheet = character(&[("Paladin", 1)]);

    let (_, plan) = level(&sheet, &next(&sheet));

    let spells = plan.spells.expect("a paladin casts");
    assert_eq!((spells.prepared, spells.highest_level), (Some(3), 1));
    assert_eq!(spells.learns, Learns::Prepared);
    assert_eq!(plan.missing, [Missing::Prepared(3)]);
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

/// Writes the block of a class with these spells; the third part says whether
/// they are prepared.
fn cast(sheet: &mut StatblockEntity, class: &str, spells: &[(&str, u8, bool)]) {
    let entries = spells
        .iter()
        .map(|(name, level, prepared)| {
            SpellEntry::new(*name)
                .with_level(*level)
                .with_prepared(*prepared)
        })
        .collect();
    let block = SpellcastingBlock {
        id: Id::new(),
        source: text(class),
        ability: Ability::Charisma,
        spells: entries,
    };
    sheet.body.spellcasting.push(block);
}

fn pick(feature: &str, name: &str) -> OptionPick {
    OptionPick {
        feature: feature.to_owned(),
        name: name.to_owned(),
    }
}

fn feature_names(sheet: &StatblockEntity) -> Vec<&str> {
    let features = sheet.body.features.iter();
    features.map(|feature| feature.name.as_str()).collect()
}

#[test]
fn an_option_is_offered_until_it_is_chosen() {
    let sheet = character(&[("Paladin", 1)]);
    let choices = LevelUp {
        options: vec![pick("fighting style", " Defense ")],
        ..next(&sheet)
    };

    let (_, open) = level_with(&Choosing, &sheet, &next(&sheet));
    let (after, plan) = level_with(&Choosing, &sheet, &choices);

    let [pool] = &open.offers.options[..] else {
        panic!("one choice: {:?}", open.offers.options);
    };
    assert_eq!((pool.feature.as_str(), pool.total), ("Fighting Style", 1));
    let style = |count| Missing::Options {
        feature: "Fighting Style".to_owned(),
        count,
    };
    assert_eq!(open.missing, [style(1), Missing::Prepared(3)]);
    assert_eq!(
        plan.offers.options, open.offers.options,
        "it can be changed"
    );
    assert_eq!(plan.missing, [Missing::Prepared(3)]);
    assert_eq!(feature_names(&after), ["Fighting Style: Defense"]);
    let class = RefId::parse("test:class/paladin").expect("a literal reference");
    assert_eq!(after.body.features[0].reference, Some(class));

    let (_, third) = level_with(&Choosing, &after, &next(&after));
    assert_eq!(third.offers.options, []);
    let second = LevelUp {
        options: vec![pick("Fighting Style", "Dueling")],
        ..next(&after)
    };
    assert!(refusal(&after, &second).contains("nothing to choose for `Fighting Style`"));
    let unnamed = LevelUp {
        options: vec![pick("Fighting Style", " ")],
        ..next(&sheet)
    };
    assert!(refusal(&sheet, &unnamed).contains("needs a name"));
}

#[test]
fn a_single_option_takes_the_place_of_the_plain_feature() {
    let mut sheet = character(&[("Paladin", 1)]);
    let source = RefId::parse("test:class/paladin").expect("a literal reference");
    sheet.body.features = vec![FeatureEntry {
        id: FeatureEntryId::new(),
        category: FeatureCategory::Class,
        name: "Fighting Style".to_owned(),
        reference: Some(source),
        text: None,
        resource_id: None,
        modifiers: Vec::new(),
        ext: Ext::default(),
    }];
    let choices = LevelUp {
        options: vec![pick("Fighting Style", "Brawling")],
        ..next(&sheet)
    };

    let (after, _) = level_with(&Choosing, &sheet, &choices);
    sheet.body.features[0].reference = None;
    let (written, _) = level_with(&Choosing, &sheet, &choices);

    assert_eq!(feature_names(&after), ["Fighting Style: Brawling"]);
    assert_eq!(
        feature_names(&written),
        ["Fighting Style", "Fighting Style: Brawling"],
        "an entry somebody wrote stays"
    );
}

#[test]
fn a_level_asks_only_for_the_options_of_its_class() {
    let sheet = character(&[("Fighter", 1), ("Warlock", 1)]);
    let warlock = another(LevelIn::Line(sheet.body.levels[1].id));

    let (_, plan) = level_with(&Choosing, &sheet, &warlock);

    let asked: Vec<_> = plan
        .offers
        .options
        .iter()
        .map(|pool| &pool.feature)
        .collect();
    assert_eq!(asked, ["Invocations"]);
}

#[test]
fn a_second_class_offers_its_own_options_of_a_shared_choice() {
    let sheet = character(&[("Fighter", 1), ("Paladin", 1)]);
    let paladin = another(LevelIn::Line(sheet.body.levels[1].id));

    let (_, plan) = level_with(&Choosing, &sheet, &paladin);

    let [pool] = &plan.offers.options[..] else {
        panic!("one choice: {:?}", plan.offers.options);
    };
    let open: Vec<_> = pool
        .open
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    assert_eq!((pool.total, open), (2, vec!["Defense", "Dueling"]));
    assert_eq!(pool.source.as_str(), "test:class/paladin");
}

#[test]
fn the_first_level_offers_the_skills_of_the_class() {
    let offer = |lines: &[(&str, i32)]| {
        let sheet = character(lines);
        let (_, plan) = level_with(&Choosing, &sheet, &new_class("Cleric"));
        plan.offers.skills
    };
    let list = vec![Skill::Insight, Skill::Religion];

    assert_eq!(
        offer(&[]),
        Some(SkillChoice {
            choose: 2,
            from: list
        })
    );
    assert_eq!(offer(&[("Fighter", 1)]), None);
}

#[test]
fn a_subclass_can_add_skills_and_expertise() {
    let sheet = character(&[("Fighter", 2)]);
    let choices = LevelUp {
        subclass: Some(text("Champion")),
        skills: [Skill::Stealth].into(),
        expertise: [Skill::Stealth].into(),
        ..next(&sheet)
    };

    let (after, plan) = level_with(&Choosing, &sheet, &choices);

    let free = SkillChoice {
        choose: 3,
        from: Vec::new(),
    };
    assert_eq!(plan.offers.skills, Some(free));
    assert_eq!(plan.offers.expertise, 2);
    assert!(plan.missing.contains(&Missing::Skills(2)));
    assert!(plan.missing.contains(&Missing::Expertise(1)));
    assert_eq!(
        after.body.proficiencies.skills[&Skill::Stealth],
        SkillProficiency::Expertise
    );
    let (_, later) = level_with(&Choosing, &after, &next(&after));
    assert_eq!((later.offers.skills, later.offers.expertise), (None, 0));
}

#[test]
fn feats_are_listed_with_the_points() {
    let sheet = character(&[("Fighter", 3)]);

    let (after, fourth) = level_with(&Choosing, &sheet, &next(&sheet));
    let (_, fifth) = level_with(&Choosing, &after, &next(&after));

    let feats: Vec<_> = fourth
        .offers
        .feats
        .iter()
        .map(|feat| feat.name.as_str())
        .collect();
    assert_eq!((fourth.offers.ability_points, feats), (2, vec!["Grappler"]));
    assert_eq!(
        (fifth.offers.ability_points, fifth.offers.feats),
        (0, vec![])
    );
}

#[test]
fn a_known_spell_can_be_traded() {
    let mut sheet = character(&[("Warlock", 2)]);
    cast(
        &mut sheet,
        "warlock",
        &[("Light", 0, true), ("Hex", 1, true), ("Sleep", 1, true)],
    );
    let sleep = sheet.body.spellcasting[0].spells[2].id;
    let choices = LevelUp {
        forget: Some(sleep),
        spells: vec![spell("Web", 2)],
        ..next(&sheet)
    };

    let (after, plan) = level(&sheet, &choices);

    let names: Vec<_> = after.body.spellcasting[0]
        .spells
        .iter()
        .map(|spell| spell.name.as_str())
        .collect();
    assert_eq!(names, ["Light", "Hex", "Web"]);
    let offer = plan.spells.expect("a warlock casts");
    assert!(offer.trade);
    assert_eq!(offer.spells, SpellPool { have: 2, total: 4 });
    assert_eq!(offer.cantrips, SpellPool { have: 1, total: 2 });
    let unknown = LevelUp {
        forget: Some(SpellEntryId::new()),
        ..next(&sheet)
    };
    assert!(refusal(&sheet, &unknown).contains("not on the sheet"));
}

#[test]
fn spells_from_elsewhere_do_not_use_up_a_level() {
    // One more than a warlock knows at level 2.
    let mut sheet = character(&[("Warlock", 2)]);
    let spells = ["Hex", "Sleep", "Bane", "Bless"].map(|name| (name, 1, true));
    cast(&mut sheet, "Spells", &spells);

    let (_, plan) = level(&sheet, &next(&sheet));

    let offer = plan.spells.expect("a warlock casts");
    assert_eq!(offer.spells, SpellPool { have: 4, total: 5 });
}

#[test]
fn a_wizard_fills_the_book_and_a_paladin_prepares() {
    let mut wizard = character(&[("Wizard", 1)]);
    let book = ["Shield", "Sleep", "Web", "Jump", "Light Step", "Fog"];
    cast(&mut wizard, "Wizard", &book.map(|name| (name, 1, false)));
    let mut paladin = character(&[("Paladin", 1)]);
    let spells = [("Bless", 1, true), ("Heroism", 1, false)];
    cast(&mut paladin, "Paladin", &spells);

    let (_, second) = level_with(&Choosing, &wizard, &next(&wizard));
    let (_, ready) = level_with(&Choosing, &paladin, &next(&paladin));

    let offer = second.spells.expect("a wizard casts");
    assert_eq!(offer.learns, Learns::Spellbook);
    assert_eq!(offer.spells, SpellPool { have: 6, total: 8 });
    assert_eq!((offer.prepared, offer.trade), (Some(4), false));
    assert_eq!(second.missing, [Missing::Cantrips(3), Missing::Spells(2)]);
    let offer = ready.spells.expect("a paladin casts");
    assert_eq!(offer.spells, SpellPool { have: 1, total: 3 });
    assert!(ready.missing.contains(&Missing::Prepared(2)));
}

#[test]
fn a_spell_that_is_noted_down_is_prepared_and_not_doubled() {
    let mut paladin = character(&[("Paladin", 1)]);
    let noted = [("Bless", 1, true), ("Heroism", 1, false)];
    cast(&mut paladin, "Paladin", &noted);
    let ready = |name| NewSpell {
        prepared: true,
        ..spell(name, 1)
    };
    let choices = LevelUp {
        spells: vec![ready("heroism"), ready("Aid")],
        ..next(&paladin)
    };

    let (after, plan) = level_with(&Choosing, &paladin, &choices);

    let spells = after.body.spellcasting[0].spells.iter();
    let spells: Vec<_> = spells
        .map(|spell| (spell.name.as_str(), spell.prepared))
        .collect();
    assert_eq!(spells, [("Bless", true), ("Heroism", true), ("Aid", true)]);
    let offer = plan.spells.expect("a paladin casts");
    assert_eq!(offer.spells, SpellPool { have: 3, total: 3 });
}

#[test]
fn the_cantrips_of_a_race_are_not_those_of_the_class() {
    let mut wizard = character(&[("Wizard", 1)]);
    wizard.body.identity.race = Some(text("Fairy"));
    cast(&mut wizard, "Fairy", &[("Light", 0, true)]);
    let choices = LevelUp {
        spells: vec![spell("Mending", 0)],
        ..next(&wizard)
    };

    let (after, plan) = level_with(&Choosing, &wizard, &choices);

    let offer = plan.spells.expect("a wizard casts");
    assert_eq!(offer.cantrips, SpellPool { have: 1, total: 3 });
    let blocks: Vec<(String, usize)> = after
        .body
        .spellcasting
        .iter()
        .map(|block| (rules::class_name(&block.source), block.spells.len()))
        .collect();
    assert_eq!(blocks, [("Fairy".to_owned(), 1), ("Wizard".to_owned(), 1)]);
}

#[test]
fn a_box_gets_only_the_names_it_does_not_have() {
    let names =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
    let mut tools = "Flute".to_owned();
    assert_eq!(gain(&mut tools, &names(&["lute", "flute"])), ["lute"]);
    assert_eq!(tools, "Flute, lute");

    // The singular and the plural are the same thing.
    let mut weapons = "longsword, light crossbow".to_owned();
    let class = names(&["longswords", "light crossbows", "hand crossbows"]);
    assert_eq!(gain(&mut weapons, &class), ["hand crossbows"]);

    let mut all = "All armor, simple weapons".to_owned();
    let new = gain(
        &mut all,
        &names(&["heavy armor", "shields", "martial weapons"]),
    );
    assert_eq!(new, ["shields", "martial weapons"]);
    assert!(!mentions("", ""));
}

#[test]
fn a_subclass_brings_its_training_and_hit_points_for_all_its_levels() {
    /// The fighter with a champion that hill dwarves would envy.
    struct Tough;

    impl ReferenceSource for Tough {
        fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
            let mut entry = TestClasses.get(id)?;
            if let Some(entry) = &mut entry
                && let ContentData::Subclass(data) = &mut entry.data
            {
                data.hit_points = 1;
                data.training = Training {
                    skills: vec![Skill::Stealth],
                    armor: vec!["heavy armor".to_owned()],
                    languages: vec!["Draconic".to_owned()],
                    ..Training::default()
                };
            }
            Ok(entry)
        }

        fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
            TestClasses.search(query)
        }

        fn autocomplete(
            &self,
            query: &SearchQuery<'_>,
        ) -> Result<Vec<ContentSummary>, ContentFault> {
            TestClasses.autocomplete(query)
        }

        fn sources(&self) -> Vec<Provenance> {
            Vec::new()
        }
    }

    let fighter = character(&[("Fighter", 2)]);
    let choices = LevelUp {
        subclass: Some(text("Champion")),
        ..next(&fighter)
    };
    let (after, plan) = level_with(&Tough, &fighter, &choices);

    assert_eq!(plan.proficiencies, ["heavy armor", "Draconic"]);
    let boxes = &after.body.proficiencies;
    assert_eq!(boxes.languages, "Draconic");
    assert!(boxes.skills.contains_key(&Skill::Stealth));
    // Six and Constitution, and one for each of three levels.
    assert_eq!((plan.hit_points.traits, plan.hit_points.gained), (3, 11));

    let (_, plan) = level_with(&Tough, &after, &next(&after));
    assert_eq!((plan.hit_points.traits, plan.hit_points.gained), (1, 9));
    assert_eq!(plan.proficiencies, [] as [String; 0]);
}
