//! Checks two sheets against the shipped class tables.
//!
//! Both follow the usual slips of a sheet that a player keeps by hand: a bonus
//! that was not updated, and numbers that only look wrong.

use std::path::PathBuf;

use localtt_adapter::reference::{IndexedSources, SHIPPED_DATA_ROOT};
use localtt_core::{
    builders::{StatblockBuilder, literal::stat},
    types::{
        Abilities,
        Ability,
        CampaignTime,
        EntityId,
        EntityKind,
        Ext,
        FeatureCategory,
        FeatureEntry,
        FeatureEntryId,
        PlayerId,
        RefOrText,
        ResourceKind,
        Skill,
        SkillProficiency,
        SpellEntry,
        StatKey,
    },
};
use localtt_engine::{
    rules::{Count, Finding, SheetCheck, WrittenNumbers},
    services::check_draft,
};

fn shipped() -> IndexedSources {
    IndexedSources::from_dirs(&[PathBuf::from(SHIPPED_DATA_ROOT)])
        .expect("the shipped snapshot loads")
}

fn check(builder: StatblockBuilder, written: &WrittenNumbers) -> SheetCheck {
    let draft = builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
        .expect("a valid character");
    check_draft(&draft, written, &shipped(), CampaignTime::from_seconds(0))
        .expect("the shipped source answers")
}

fn hero(lines: &[(&str, i32)], scores: [i32; 6], hp: i32) -> StatblockBuilder {
    let [
        strength,
        dexterity,
        constitution,
        intelligence,
        wisdom,
        charisma,
    ] = scores;
    let mut builder = StatblockBuilder::character();
    builder
        .abilities(Abilities {
            strength,
            dexterity,
            constitution,
            intelligence,
            wisdom,
            charisma,
        })
        .hp(hp, hp);
    for (class, level) in lines {
        let subclass = match *class {
            "Bard" => "College of Lore",
            "Paladin" => "Oath of Devotion",
            "Ranger" => "Hunter",
            "Warlock" => "The Fiend",
            _ => "Champion",
        };
        builder.class_level(
            RefOrText::Text((*class).to_owned()),
            *level,
            Some(RefOrText::Text(subclass.to_owned())),
        );
    }
    builder
}

/// Adds features that a player wrote down.
fn features(builder: &mut StatblockBuilder, names: &[&str]) {
    for name in names {
        builder.feature(FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Class,
            name: (*name).to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        });
    }
}

#[test]
fn a_paladin_with_warlock_levels_is_checked_against_both_classes() {
    // Arrange
    let mut builder = hero(
        &[("Paladin", 5), ("Warlock", 2)],
        [15, 15, 18, 12, 14, 20],
        76,
    );
    builder
        .save_proficiency(Ability::Wisdom)
        .save_proficiency(Ability::Charisma);
    for skill in [
        Skill::Athletics,
        Skill::Insight,
        Skill::Intimidation,
        Skill::Persuasion,
    ] {
        builder.skill(skill, SkillProficiency::Proficient);
    }
    features(
        &mut builder,
        &[
            "Fighting Style: Defense",
            "Devil's Sight",
            "Agonizing Blast",
        ],
    );
    let spells = [(0, 2), (1, 9), (2, 4)]
        .into_iter()
        .flat_map(|(level, count)| {
            (0..count).map(move |_| SpellEntry::new("Spell").with_level(level))
        })
        .collect();
    builder.spellcasting_block(
        RefOrText::Text("Paladin".to_owned()),
        Ability::Charisma,
        spells,
    );
    let written = WrittenNumbers {
        stats: [
            ("initiative", 3),
            ("proficiency_bonus", 3),
            ("spell.dc", 16),
            ("skill.persuasion", 8),
        ]
        .into_iter()
        .map(|(key, value)| {
            let stat = stat(key).expect("a literal stat");
            assert!(matches!(stat, StatKey::Known(_)), "{key} is a known stat");
            (stat, value)
        })
        .collect(),
        trackers: vec![
            (ResourceKind::SpellSlot { level: 1 }, 3),
            (ResourceKind::SpellSlot { level: 2 }, 2),
            (ResourceKind::PactSlot, 2),
        ],
    };

    // Act
    let check = check(builder, &written);

    // Assert
    assert_eq!(check.unknown_classes, Vec::<String>::new());
    assert_eq!(
        check.findings,
        [
            Finding::Value {
                stat: stat("initiative").expect("a literal stat"),
                written: 3,
                calculated: 2,
            },
            Finding::Tracker {
                kind: ResourceKind::SpellSlot { level: 1 },
                written: 3,
                calculated: 4,
            },
        ]
    );
}

#[test]
fn an_attack_is_compared_with_the_weapon_of_its_name() {
    // Arrange
    let mut builder = hero(&[("fighter", 3)], [14, 20, 18, 8, 13, 12], 30);
    builder
        .save_proficiency(Ability::Strength)
        .save_proficiency(Ability::Constitution);
    for skill in [
        Skill::Acrobatics,
        Skill::Athletics,
        Skill::History,
        Skill::Perception,
        Skill::Stealth,
    ] {
        builder.skill(skill, SkillProficiency::Proficient);
    }
    features(&mut builder, &["Fighting Style (Archery)"]);
    builder
        .attack("Longbow", Some(4), "1d8 + 5", None)
        .attack("rapier", Some(7), "1d8 + 7", None)
        .attack("Longbow +1", Some(8), "1d8 + 6", None)
        .attack("Grandfather's axe", Some(1), "1d8", None);

    // Act
    let check = check(builder, &WrittenNumbers::default());

    // Assert
    let [
        Finding::Attack {
            name,
            written: 4,
            calculated: 7,
            ..
        },
    ] = &check.findings[..]
    else {
        panic!("only the first longbow stands out: {:?}", check.findings);
    };
    assert_eq!(name, "Longbow");
}

/// Marks proficiency in these saves and skills.
fn proficient(builder: &mut StatblockBuilder, saves: [Ability; 2], skills: &[Skill]) {
    for save in saves {
        builder.save_proficiency(save);
    }
    for skill in skills {
        builder.skill(*skill, SkillProficiency::Proficient);
    }
}

fn prepared(builder: &mut StatblockBuilder, class: &str, ability: Ability, names: &[&str]) {
    let spells = names
        .iter()
        .map(|name| SpellEntry::new(*name).with_prepared(true))
        .collect();
    builder.spellcasting_block(RefOrText::Text(class.to_owned()), ability, spells);
}

#[test]
fn an_unfinished_sheet_is_told_what_is_still_to_choose() {
    // Arrange: a paladin whose player only filled in the numbers.
    let mut builder = StatblockBuilder::character();
    builder
        .abilities(Abilities::all(14))
        .hp(60, 60)
        .class_level(RefOrText::Text("Paladin".to_owned()), 7, None);
    proficient(
        &mut builder,
        [Ability::Wisdom, Ability::Charisma],
        &[
            Skill::Athletics,
            Skill::Acrobatics,
            Skill::Arcana,
            Skill::Stealth,
        ],
    );
    prepared(
        &mut builder,
        "Paladin",
        Ability::Charisma,
        &["Bless", "Fireball", "Thaumaturgy", "Aunt Hilda's Porridge"],
    );

    // Act
    let check = check(builder, &WrittenNumbers::default());

    // Assert
    assert_eq!(
        check.findings,
        [
            Finding::ClassSkills {
                class: "Paladin".to_owned(),
                written: 1,
                given: 2,
                from: vec![
                    Skill::Athletics,
                    Skill::Insight,
                    Skill::Intimidation,
                    Skill::Medicine,
                    Skill::Persuasion,
                    Skill::Religion,
                ],
            },
            Finding::Subclass {
                class: "Paladin".to_owned(),
                choice: "Sacred Oath".to_owned(),
            },
            Finding::Choice {
                feature: "Fighting Style".to_owned(),
                written: 0,
                given: 1,
            },
            // Three for half the level and two for Charisma. The porridge has
            // no known level, so it may be one of them.
            Finding::Spells(Count {
                written: 2,
                lowest: 4,
                highest: 9,
            }),
            Finding::SpellLevel {
                name: "Fireball".to_owned(),
                level: 3,
                highest: 2,
            },
            Finding::OtherSpells {
                spells: vec!["Fireball".to_owned(), "Thaumaturgy".to_owned()],
                classes: vec!["Paladin".to_owned()],
            },
        ]
    );
}

#[test]
fn finished_sheets_raise_no_question() {
    let nothing = WrittenNumbers::default();

    // A bard of the College of Lore has more skills than other bards, and two
    // spells from anywhere.
    let mut bard = hero(&[("Bard", 6)], [10, 14, 12, 10, 10, 16], 39);
    proficient(
        &mut bard,
        [Ability::Dexterity, Ability::Charisma],
        &[
            Skill::Acrobatics,
            Skill::Arcana,
            Skill::Deception,
            Skill::History,
            Skill::Insight,
            Skill::Medicine,
        ],
    );
    for skill in [Skill::Performance, Skill::Persuasion] {
        bard.skill(skill, SkillProficiency::Expertise);
    }
    prepared(
        &mut bard,
        "Bard",
        Ability::Charisma,
        &[
            "Light",
            "Vicious Mockery",
            "Mage Hand",
            "Healing Word",
            "Charm Person",
            "Faerie Fire",
            "Sleep",
            "Thunderwave",
            "Invisibility",
            "Suggestion",
            "Hypnotic Pattern",
            "Dispel Magic",
            "Fireball",
            "Revivify",
        ],
    );
    assert_eq!(check(bard, &nothing).findings, []);

    let mut ranger = hero(&[("Ranger", 3)], [12, 16, 14, 10, 14, 8], 28);
    proficient(
        &mut ranger,
        [Ability::Strength, Ability::Dexterity],
        &[
            Skill::AnimalHandling,
            Skill::Nature,
            Skill::Perception,
            Skill::Stealth,
            Skill::Survival,
        ],
    );
    features(
        &mut ranger,
        &[
            "Favored Enemy (undead)",
            "Natural Explorer: Forest",
            "Archery",
            "Hunter's Prey - Colossus Slayer",
        ],
    );
    prepared(
        &mut ranger,
        "Ranger",
        Ability::Wisdom,
        &["Hunter's Mark", "Goodberry", "Fog Cloud"],
    );
    assert_eq!(check(ranger, &nothing).findings, []);
}
