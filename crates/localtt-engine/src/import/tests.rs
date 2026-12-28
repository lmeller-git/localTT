use localtt_core::types::RefId;

use super::*;
use crate::{content::test_classes::TestClasses, rules::Finding};

/// The official form with these boxes filled and these circles ticked.
fn form(text: &[(&str, &str)], ticked: &[&str]) -> FormFields {
    let mut fields = FormFields::default();
    for field in [
        "CharacterName",
        "ClassLevel",
        "CHamod",
        "ProficienciesLang",
        "SpellSaveDC  2",
    ] {
        fields.set_text(field, "");
    }
    for (field, value) in text {
        fields.set_text(field, value);
    }
    for circle in ticked {
        fields.check(circle);
    }
    fields
}

fn read(text: &[(&str, &str)], ticked: &[&str]) -> ImportedSheet {
    read_sheet(form(text, ticked), PlayerId::new(), &TestClasses)
        .expect("the test source answers")
        .expect("this is the official form")
}

/// The texts listed under `label`.
fn listed<'a>(imported: &'a ImportedSheet, label: &str) -> Vec<&'a str> {
    imported
        .unread
        .iter()
        .filter(|unread| unread.label == label)
        .map(|unread| unread.text.as_str())
        .collect()
}

#[test]
fn another_form_is_not_read() {
    let mut other = FormFields::default();
    other.set_text("CharacterName", "Aria");

    let read = read_sheet(other, PlayerId::new(), &TestClasses);

    assert!(matches!(read, Ok(None)));
}

#[test]
fn an_empty_form_gives_a_sheet_that_says_what_is_missing() {
    let imported = read(&[], &[]);

    assert_eq!(imported.sheet.name, "Unnamed");
    for missing in ["Character name", "Maximum hit points", "Strength"] {
        assert_eq!(listed(&imported, missing), [""], "{missing}");
    }
}

#[test]
fn a_name_no_document_can_have_is_listed() {
    let novel = "Aria ".repeat(50);

    let imported = read(&[("CharacterName", &novel), ("XP", "-5")], &[]);

    assert_eq!(imported.sheet.name, "Unnamed");
    assert_eq!(listed(&imported, "Character name"), [novel.trim()]);
    assert_eq!(imported.sheet.body.identity.experience, None);
    assert_eq!(listed(&imported, "Experience points"), ["-5"]);
}

#[test]
fn score_and_modifier_may_be_in_either_box() {
    let imported = read(
        &[
            ("STR", "16"),
            ("STRmod", "+3"),
            ("DEX", "+2"),
            ("DEXmod ", "15"),
            ("CON", "14"),
            ("INT", "+1"),
            ("WIS", "abc"),
            ("WISmod", "9"),
            ("CHA", "+5"),
            ("CHamod", "18"),
        ],
        &[],
    );

    assert_eq!(
        imported.sheet.body.abilities,
        Abilities {
            strength: 16,
            dexterity: 15,
            constitution: 14,
            intelligence: 12,
            wisdom: 9,
            charisma: 18,
        }
    );
    assert_eq!(listed(&imported, "Intelligence score"), [""]);
    assert_eq!(listed(&imported, "Wisdom"), ["abc"]);
    assert_eq!(
        imported.check.findings,
        [Finding::Value {
            stat: StatKey::Known(KnownStat::AbilityModifier(Ability::Charisma)),
            written: 5,
            calculated: 4,
        }]
    );
}

#[test]
fn an_impossible_score_is_listed() {
    let imported = read(&[("STR", "160"), ("STRmod", "+3")], &[]);

    assert_eq!(imported.sheet.body.abilities.strength, 10);
    assert_eq!(listed(&imported, "Strength score"), ["160"]);
}

#[test]
fn a_filled_box_never_disappears() {
    let imported = read(
        &[
            ("PlayerName", "Somebody"),
            ("CharacterPortrait", "a sketch"),
            ("HPTemp", "8/8"),
            ("HDTotal", "all"),
            ("HD", "avail"),
            ("SlotsTotal 19", "3p | 2w"),
            ("SlotsRemaining 19", "0 | 1"),
            ("SlotsTotal 21", "2"),
            ("SlotsRemaining 22", "1"),
            ("HPMax", "76?"),
            ("STR", "strong"),
            ("Speed", "30, fly 60"),
            ("XP", "milestone"),
        ],
        &[],
    );

    for (label, text) in [
        ("CharacterPortrait", "a sketch"),
        ("Temporary hit points", "8/8"),
        ("Hit dice in total", "all"),
        ("Hit dice left", "avail"),
        ("Level 1 slots", "3p | 2w"),
        ("Level 1 slots left", "0 | 1"),
        ("Level 3 slots", "2"),
        ("Level 4 slots left", "1"),
        ("Maximum hit points", "76?"),
        ("Strength", "strong"),
        ("Speed", "30, fly 60"),
        ("Experience points", "milestone"),
    ] {
        assert_eq!(listed(&imported, label), [text], "{label}");
    }
    assert!(
        !imported
            .unread
            .iter()
            .any(|unread| unread.text == "Somebody"),
        "the player is known already"
    );
}

#[test]
fn classes_are_linked_and_a_missing_level_is_asked_for() {
    let class = |id: &str, name: &str| {
        RefOrText::Ref(ContentRef {
            id: RefId::parse(id).expect("a literal reference"),
            name: name.to_owned(),
        })
    };

    let imported = read(&[("ClassLevel", "champion fighter 3 / Gunslinger 2")], &[]);
    let [fighter, gunslinger] = &imported.sheet.body.levels[..] else {
        panic!("two classes: {:?}", imported.sheet.body.levels);
    };
    assert_eq!(fighter.class, class("test:class/fighter", "Fighter"));
    assert_eq!(
        fighter.subclass,
        Some(class("test:subclass/champion", "Champion"))
    );
    assert_eq!((fighter.level, gunslinger.level), (3, 2));
    assert_eq!(gunslinger.class, RefOrText::Text("Gunslinger".to_owned()));
    assert_eq!(imported.check.unknown_classes, ["Gunslinger"]);
    assert_eq!(listed(&imported, "Class & level"), Vec::<&str>::new());

    for text in ["Fighter", "Fighter 30", ""] {
        assert_eq!(
            listed(&read(&[("ClassLevel", text)], &[]), "Class & level"),
            [text]
        );
    }
}

#[test]
fn features_come_from_the_class_and_the_boxes_stay_one_text_each() {
    let imported = read(
        &[
            ("ClassLevel", "Fighter 1"),
            ("Features and Traits", "Darkvision\r\rsneaky"),
        ],
        &[],
    );

    let features: Vec<_> = imported
        .sheet
        .body
        .features
        .iter()
        .map(|entry| (entry.name.as_str(), entry.text.as_deref()))
        .collect();
    assert_eq!(
        features,
        [
            ("Second Wind", None),
            ("Features & traits", Some("Darkvision\n\nsneaky")),
        ]
    );
}

/// The saves and skills of a level 1 fighter with 16 in Dexterity.
fn trained(text: &[(&str, &str)], ticked: &[&str]) -> Proficiencies {
    let mut boxes = vec![("ClassLevel", "Fighter 1"), ("DEX", "16")];
    boxes.extend_from_slice(text);
    read(&boxes, ticked).sheet.body.proficiencies
}

#[test]
fn ticks_or_else_the_bonuses_tell_the_proficiencies() {
    let numbers = [
        ("ST Dexterity", "+5"),
        ("Acrobatics", "+5"),
        ("Stealth ", "+7"),
        ("SleightofHand", "+3"),
    ];

    let guessed = trained(&numbers, &[]);
    assert!(guessed.saves.contains(&Ability::Dexterity));
    assert_eq!(
        guessed.skills.into_iter().collect::<Vec<_>>(),
        [
            (Skill::Acrobatics, SkillProficiency::Proficient),
            (Skill::Stealth, SkillProficiency::Expertise),
        ]
    );

    // Check Box 18 is the Dexterity save, 38 Sleight of Hand.
    let ticked = trained(&numbers, &["Check Box 18", "Check Box 38"]);
    assert_eq!(
        ticked.skills.into_iter().collect::<Vec<_>>(),
        [
            (Skill::SleightOfHand, SkillProficiency::Proficient),
            (Skill::Stealth, SkillProficiency::Expertise),
        ]
    );
}

#[test]
fn spent_dice_and_slots_get_a_tracker() {
    let imported = read(
        &[
            ("ClassLevel", "Wizard 3"),
            ("HDTotal", "3d6"),
            ("HD", "1"),
            ("SlotsTotal 19", "3"),
            ("SlotsRemaining 19", "2"),
            ("SlotsTotal 20", "2"),
            ("SlotsRemaining 20", "2"),
        ],
        &[],
    );

    let trackers: Vec<_> = imported
        .sheet
        .body
        .resources
        .iter()
        .map(|tracker| (tracker.kind, tracker.max.clone(), tracker.current))
        .collect();
    assert_eq!(
        trackers,
        [
            (ResourceKind::HitDie { sides: 6 }, Formula::Const(3), 1),
            (ResourceKind::SpellSlot { level: 1 }, Formula::Const(4), 2),
        ],
        "the maximum is the calculated one"
    );
    assert!(
        imported.check.findings.contains(&Finding::Tracker {
            kind: ResourceKind::SpellSlot { level: 1 },
            written: 3,
            calculated: 4,
        }),
        "{:?}",
        imported.check.findings
    );
}

#[test]
fn a_warlock_writes_pact_slots_into_the_same_boxes() {
    let imported = read(
        &[
            ("ClassLevel", "Warlock 3"),
            ("SlotsTotal 20", "2"),
            ("SlotsRemaining 20", "1"),
        ],
        &[],
    );

    let [tracker] = &imported.sheet.body.resources[..] else {
        panic!("one tracker: {:?}", imported.sheet.body.resources);
    };
    assert_eq!(tracker.kind, ResourceKind::PactSlot);
    assert_eq!(tracker.recharge, Recharge::Short);
}

#[test]
fn spells_keep_their_level_and_their_circle() {
    let imported = read(
        &[
            ("ClassLevel", "Wizard 3"),
            ("SpellcastingAbility 2", "INT"),
            ("Spells 1014", "Light"),
            ("Spells 1015", "Shield"),
            ("Spells 1023", "Sleep"),
            ("Spells 1046", "Web"),
        ],
        &["Check Box 309"],
    );

    let [block] = &imported.sheet.body.spellcasting[..] else {
        panic!("one block: {:?}", imported.sheet.body.spellcasting);
    };
    assert_eq!(block.ability, Ability::Intelligence);
    let spells: Vec<_> = block
        .spells
        .iter()
        .map(|spell| (spell.name.as_str(), spell.level, spell.prepared))
        .collect();
    assert_eq!(
        spells,
        [
            ("Light", Some(0), true),
            ("Shield", Some(1), false),
            ("Sleep", Some(1), true),
            ("Web", Some(2), false),
        ]
    );
}

#[test]
fn magic_without_a_known_class_asks_for_the_ability() {
    let imported = read(&[("Spells 1014", "Light")], &[]);

    assert_eq!(imported.sheet.body.spellcasting.len(), 1);
    assert_eq!(listed(&imported, "Spellcasting ability"), [""]);
    assert!(
        read(&[("ClassLevel", "Fighter 1")], &[])
            .sheet
            .body
            .spellcasting
            .is_empty()
    );
}

#[test]
fn equipment_is_a_list_unless_someone_wrote_sentences() {
    let list = read(&[("Equipment", "rope, 50 ft of chain\n2 torches")], &[]);
    let names: Vec<_> = list
        .sheet
        .body
        .inventory
        .iter()
        .map(|entry| (entry.known_name(), entry.qty))
        .collect();
    assert_eq!(
        names,
        [("rope", 1), ("50 ft of chain", 1), ("2 torches", 1)]
    );

    let prose =
        "I carry a very old sword that my grandmother found in a cave near the northern sea";
    let story = read(&[("Equipment", prose), ("Treasure", "a ruby")], &[]);
    assert!(story.sheet.body.inventory.is_empty());
    assert_eq!(
        story.sheet.body.notes,
        format!("### Equipment\n\n{prose}\n\n### Treasure\n\na ruby")
    );
}

#[test]
fn hit_dice_of_another_class_are_listed() {
    let imported = read(&[("ClassLevel", "Fighter 3"), ("HDTotal", "3d12")], &[]);

    assert_eq!(listed(&imported, "Hit dice in total"), ["3d12"]);
}

#[test]
fn endless_boxes_are_not_searched() {
    let words = "Fighter ".repeat(100);
    let items = "rope,".repeat(MOST_ITEMS + 1);

    let imported = read(&[("ClassLevel", &words), ("Equipment", &items)], &[]);

    assert!(imported.sheet.body.levels.is_empty());
    assert_eq!(listed(&imported, "Class & level"), [words.trim()]);
    assert!(imported.sheet.body.inventory.is_empty());
    assert!(imported.sheet.body.notes.contains("rope,rope"));
}

#[test]
fn armor_class_and_attacks_stay_as_written() {
    let imported = read(
        &[
            ("AC", "18"),
            ("Wpn Name 2", "Longbow"),
            ("Wpn2 AtkBonus ", "+7"),
            ("Wpn2 Damage ", "1d8 + 5"),
        ],
        &[],
    );

    assert_eq!(
        imported.sheet.body.overrides,
        [(StatKey::Known(KnownStat::Ac), OverrideValue::Int(18))].into()
    );
    let [attack] = &imported.sheet.body.attacks[..] else {
        panic!("one attack: {:?}", imported.sheet.body.attacks);
    };
    assert_eq!(
        (
            attack.name.as_str(),
            attack.bonus,
            attack.damage_text.as_str()
        ),
        ("Longbow", Some(7), "1d8 + 5")
    );
}

/// Aria, a fighter without a listed feature.
fn carried_character(kind: EntityKind) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(12)).hp(12, 7).class_level(
        RefOrText::Text("Fighter".to_owned()),
        2,
        None,
    );
    builder
        .build_entity(kind, EntityId::new(), "Aria", PlayerId::new())
        .expect("abilities and hp are set")
}

#[test]
fn a_carried_character_changes_only_its_owner() {
    let character = carried_character(EntityKind::Pc);
    let owner = PlayerId::new();
    let carried = Carried { newer: true };

    let imported = take_character(character.clone(), carried, owner, None, &TestClasses)
        .expect("it is a player character");

    let mut expected = character;
    expected.owner = owner;
    assert_eq!(imported.sheet, expected);
    assert_eq!((imported.unread, imported.carried), (vec![], Some(carried)));
}

#[test]
fn a_carried_character_whose_id_is_taken_becomes_a_copy() {
    let character = carried_character(EntityKind::Pc);
    let carried = Carried { newer: false };
    let copy = EntityId::new();

    let imported = take_character(
        character.clone(),
        carried,
        PlayerId::new(),
        Some(copy),
        &TestClasses,
    )
    .expect("it is a player character");

    let sheet = imported.sheet;
    assert_eq!((sheet.id, sheet.origin), (copy, Some(character.id)));
    assert_eq!(sheet.body, character.body);
}

#[test]
fn only_player_characters_are_taken_from_a_file() {
    let creature = carried_character(EntityKind::Monster);
    let carried = Carried { newer: false };

    let refused = take_character(creature, carried, PlayerId::new(), None, &TestClasses);

    assert!(matches!(refused, Err(EngineError::Malformed { .. })));
}
