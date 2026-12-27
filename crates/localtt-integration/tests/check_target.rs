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
    rules::{Finding, SheetCheck, WrittenNumbers},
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
        builder.class_level(RefOrText::Text((*class).to_owned()), *level, None);
    }
    builder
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
