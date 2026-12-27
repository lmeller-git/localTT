use localtt_core::types::{
    ClassLevelId,
    ContentRef,
    FeatureCategory,
    InlineItem,
    InventoryItem,
    ItemKind,
    ItemState,
    KnownStat,
    RefId,
    SkillProficiency,
    StatKey,
};

use super::*;
use crate::{
    content::{
        BackgroundData,
        ContentData,
        ContentEntry,
        ContentFault,
        ContentKind,
        EquipmentLine,
        ItemFacts,
        ItemSummary,
        Provenance,
        RaceData,
        SearchQuery,
        Supply,
        Training,
        TrainingChoice,
        test_classes::choosing,
    },
    level_up::Missing,
};

/// A small source: dwarves, elves and a fairy, two backgrounds and the classes
/// of the other tests.
struct Village;

impl Village {
    fn entries(&self) -> Vec<ContentEntry> {
        let mut classes = choosing();
        let any = classes.values().next().expect("there are classes").clone();
        let entry = |kind: ContentKind, name: &str, data: ContentData| ContentEntry {
            id: id(kind, name),
            kind,
            name: name.to_owned(),
            data,
            ..any.clone()
        };
        let race = |name: &str, data| entry(ContentKind::Race, name, ContentData::Race(data));
        let background =
            |name: &str, data| entry(ContentKind::Background, name, ContentData::Background(data));
        for class in classes.values_mut() {
            if class.name == "Fighter"
                && let ContentData::Class(data) = &mut class.data
            {
                data.equipment = fighter_equipment();
                data.training = Training {
                    armor: vec!["all armor".to_owned()],
                    tools: vec!["smith's tools".to_owned()],
                    ..Training::default()
                };
            }
        }
        let mut entries = vec![
            race("Dwarf", dwarf()),
            race("Hill Dwarf", hill_dwarf()),
            race("Fairy", fairy()),
            background("Guard", guard()),
            background("Spy", BackgroundData::default()),
            entry(ContentKind::Feat, "Tough", ContentData::Text),
        ];
        entries.extend(classes.into_values());
        entries
    }

    fn found(&self, keep: impl Fn(&ContentEntry) -> bool) -> Vec<ContentSummary> {
        let entries = self.entries().into_iter();
        let found = entries.filter(|entry| keep(entry));
        found
            .map(|entry| ContentSummary {
                id: entry.id,
                kind: entry.kind,
                name: entry.name,
            })
            .collect()
    }
}

impl ReferenceSource for Village {
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        Ok(self.entries().into_iter().find(|entry| entry.id == *id))
    }

    fn is_dm_only(&self, id: &RefId) -> bool {
        ["Spy", "Net"].iter().any(|name| {
            *id == self::id(ContentKind::Background, name)
                || *id == self::id(ContentKind::Item, name)
        })
    }

    fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        self.autocomplete(query)
    }

    fn autocomplete(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        let text = query.text.to_lowercase();
        Ok(self.found(|entry| {
            query.kinds.contains(&entry.kind) && entry.name.to_lowercase().starts_with(&text)
        }))
    }

    fn list(&self, kind: ContentKind) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(self.found(|entry| entry.kind == kind))
    }

    fn items(&self) -> Result<Vec<ItemSummary>, ContentFault> {
        let item = |name: &str, kind, group: &str, contents: Vec<Supply>| {
            let facts = ItemFacts {
                group: group.to_owned(),
                contents,
            };
            let item = InlineItem {
                name: name.to_owned(),
                description: String::new(),
                kind,
                requires_attunement: false,
                weight_oz: None,
                value: None,
                properties: None,
                modifiers: Vec::new(),
                resource: None,
                ext: localtt_core::types::Ext::new(),
            };
            ItemSummary::new(id(ContentKind::Item, name), item, facts)
        };
        let kit = vec![supply("Torch", 10), supply("Kit", 1), supply("Bell", 1)];
        Ok(vec![
            item("Axe", ItemKind::Weapon, "martial weapon", Vec::new()),
            item("Chain", ItemKind::Armor, "", Vec::new()),
            item("Drum", ItemKind::Gear, "musical instrument", Vec::new()),
            item("Kit", ItemKind::Gear, "", kit),
            item("Leather", ItemKind::Armor, "", Vec::new()),
            item("Net", ItemKind::Weapon, "martial weapon", Vec::new()),
            item("Shield", ItemKind::Shield, "", Vec::new()),
            item("Torch", ItemKind::Gear, "", Vec::new()),
        ])
    }

    fn sources(&self) -> Vec<Provenance> {
        Vec::new()
    }
}

fn id(kind: ContentKind, name: &str) -> RefId {
    let kind = format!("{kind:?}").to_lowercase();
    let name = name.to_lowercase().replace(' ', "-");
    RefId::parse(&format!("test:{kind}/{name}")).expect("a literal reference")
}

fn supply(name: &str, count: u16) -> Supply {
    Supply {
        name: name.to_owned(),
        count,
        any: false,
    }
}

fn any(group: &str, count: u16) -> Supply {
    Supply {
        any: true,
        ..supply(group, count)
    }
}

fn line(options: Vec<Vec<Supply>>) -> EquipmentLine {
    let option = |items| EquipmentOption {
        items,
        if_proficient: false,
    };
    EquipmentLine {
        options: options.into_iter().map(option).collect(),
    }
}

/// Two choices and a pack with a torch.
fn fighter_equipment() -> Vec<EquipmentLine> {
    vec![
        line(vec![
            vec![supply("Chain", 1), supply("Leather", 1)],
            vec![supply("Leather", 1)],
        ]),
        line(vec![
            vec![any("martial weapon", 1), supply("Shield", 1)],
            vec![any("martial weapon", 2)],
        ]),
        line(vec![vec![supply("Kit", 1), supply("Torch", 2)]]),
    ]
}

fn dwarf() -> RaceData {
    RaceData {
        abilities: BTreeMap::from([(Ability::Constitution, 2)]),
        speed_ft: Some(25),
        senses: "darkvision 60 ft.".to_owned(),
        traits: vec!["Darkvision".to_owned(), "Tool Proficiency".to_owned()],
        training: Training {
            skills: vec![Skill::History],
            weapons: vec!["battleaxe".to_owned()],
            languages: vec!["Common".to_owned(), "Dwarvish".to_owned()],
            choices: vec![TrainingChoice {
                kind: TrainingKind::Tool,
                choose: 1,
                from: vec!["smith's tools".to_owned(), "musical instrument".to_owned()],
            }],
            ..Training::default()
        },
        ..RaceData::default()
    }
}

fn hill_dwarf() -> RaceData {
    RaceData {
        of: Some("Dwarf".to_owned()),
        abilities: BTreeMap::from([(Ability::Wisdom, 1)]),
        traits: vec!["Toughness".to_owned()],
        hit_points: 1,
        ..RaceData::default()
    }
}

/// A race that leaves everything open that a race can.
fn fairy() -> RaceData {
    RaceData {
        free_abilities: 2,
        traits: vec!["Court".to_owned()],
        options: vec![TraitOptions {
            name: "Court".to_owned(),
            from: vec!["Summer".to_owned(), "Winter".to_owned()],
        }],
        training: Training {
            skill_choice: Some(SkillChoice {
                choose: 1,
                from: vec![Skill::Arcana, Skill::Nature],
            }),
            ..Training::default()
        },
        cantrips: vec![
            RaceCantrip {
                name: Some("Light".to_owned()),
                class: None,
                ability: Ability::Wisdom,
            },
            RaceCantrip {
                name: None,
                class: Some("Wizard".to_owned()),
                ability: Ability::Wisdom,
            },
        ],
        feat: true,
        ..RaceData::default()
    }
}

/// Gives a skill that dwarves have and a tool that fighters have.
fn guard() -> BackgroundData {
    BackgroundData {
        training: Training {
            skills: vec![Skill::History, Skill::Perception],
            tools: vec!["smith's tools".to_owned()],
            choices: vec![TrainingChoice {
                kind: TrainingKind::Language,
                choose: 1,
                from: Vec::new(),
            }],
            ..Training::default()
        },
        feature: "Night Watch".to_owned(),
        equipment: vec![line(vec![vec![supply("Torch", 1), supply("Whistle", 1)]])],
        coins: Coins {
            gp: 10,
            ..Coins::default()
        },
        characteristics: Characteristics {
            bonds: vec!["The gate must hold.".to_owned()],
            ..Characteristics::default()
        },
    }
}

fn text(name: &str) -> Option<RefOrText> {
    Some(RefOrText::Text(name.to_owned()))
}

fn first_level(class: &str) -> Option<LevelUp> {
    Some(LevelUp {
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
    })
}

fn dwarf_fighter() -> NewCharacter {
    NewCharacter {
        name: "Ada".to_owned(),
        race: text("Hill Dwarf"),
        class: first_level("Fighter"),
        background: text("Guard"),
        ..NewCharacter::default()
    }
}

fn made(choices: &NewCharacter) -> CharacterDraft {
    create(choices, PlayerId::new(), false, &Village).expect("the character is made")
}

fn refusal(choices: &NewCharacter) -> String {
    match create(choices, PlayerId::new(), false, &Village) {
        Err(EngineError::Malformed { reason }) => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn pick(origin: Origin, name: &str) -> TrainingPick {
    TrainingPick {
        origin,
        name: name.to_owned(),
    }
}

fn spell(name: &str) -> NewSpell {
    NewSpell {
        name: name.to_owned(),
        reference: None,
        level: None,
        prepared: false,
    }
}

fn bag(draft: &CharacterDraft) -> Vec<(&str, i32, ItemState)> {
    let entries = draft.sheet.body.inventory.iter();
    entries
        .map(|entry| {
            let name = match &entry.item {
                InventoryItem::Ref(link) => link.name.as_str(),
                InventoryItem::Inline(item) => item.name.as_str(),
            };
            (name, entry.qty, entry.state)
        })
        .collect()
}

#[test]
fn an_empty_form_is_a_sheet_with_everything_open() {
    let draft = made(&NewCharacter::default());

    assert_eq!(draft.sheet.name, "Unnamed");
    assert_eq!(
        (draft.sheet.body.hp.max, draft.sheet.body.hp.current),
        (1, 1)
    );
    assert_eq!(
        draft.plan.missing,
        [
            Undecided::Name,
            Undecided::Race,
            Undecided::Background,
            Undecided::Class,
        ]
    );
    let races: Vec<(&str, Option<&str>)> = draft
        .plan
        .races
        .iter()
        .map(|race| (race.entry.name.as_str(), race.of.as_deref()))
        .collect();
    assert_eq!(
        races,
        [
            ("Dwarf", None),
            ("Hill Dwarf", Some("Dwarf")),
            ("Fairy", None),
        ]
    );
    assert!(
        draft
            .plan
            .classes
            .iter()
            .any(|class| class.name == "Fighter")
    );
}

#[test]
fn a_subrace_has_what_its_race_has() {
    let draft = made(&dwarf_fighter());
    let body = &draft.sheet.body;

    assert_eq!(
        (body.abilities.constitution, body.abilities.wisdom),
        (12, 11)
    );
    // The die, Constitution and the toughness.
    assert_eq!((body.hp.max, body.hp.current), (12, 12));
    assert_eq!(body.speed.walk_ft, 25);
    assert_eq!(body.senses, "darkvision 60 ft.");
    assert_eq!(body.proficiencies.languages, "Common, Dwarvish");
    assert_eq!(body.proficiencies.armor, "all armor");
    let traits: Vec<_> = body
        .features
        .iter()
        .filter(|feature| feature.category == FeatureCategory::Race)
        .map(|feature| (feature.name.as_str(), feature.reference.clone()))
        .collect();
    let dwarf = Some(id(ContentKind::Race, "Dwarf"));
    let hill = Some(id(ContentKind::Race, "Hill Dwarf"));
    assert_eq!(
        traits,
        [
            ("Darkvision", dwarf.clone()),
            ("Tool Proficiency", dwarf),
            ("Toughness", hill),
        ]
    );
    assert_eq!(draft.plan.race.entries.len(), 2);
    let gain = draft.plan.class.as_ref().expect("a class").hit_points;
    assert_eq!((gain.constitution, gain.traits, gain.gained), (1, 1, 12));
}

#[test]
fn a_race_with_subraces_asks_for_the_kind() {
    let mut choices = dwarf_fighter();
    choices.race = text("Dwarf");
    let subrace = Undecided::Subrace("Dwarf".to_owned());

    assert!(made(&choices).plan.missing.contains(&subrace));
    assert!(!made(&dwarf_fighter()).plan.missing.contains(&subrace));
}

#[test]
fn what_two_sources_give_may_be_something_else() {
    let mut choices = dwarf_fighter();
    let draft = made(&choices);

    // History comes from the dwarf and from the guard.
    let any_skill = SkillChoice {
        choose: 1,
        from: Vec::new(),
    };
    assert_eq!(draft.plan.skills, Some(any_skill));
    assert!(draft.plan.missing.contains(&Undecided::Skills(1)));
    let fixed = BTreeSet::from([Skill::History, Skill::Perception]);
    assert_eq!(draft.plan.fixed_skills, fixed);
    // Smith's tools come from the fighter and from the guard.
    let training: Vec<_> = draft
        .plan
        .training
        .iter()
        .map(|offer| (offer.origin, offer.kind, offer.choose))
        .collect();
    assert_eq!(
        training,
        [
            (Origin::Race, TrainingKind::Tool, 1),
            (Origin::Background, TrainingKind::Language, 1),
            (Origin::Background, TrainingKind::Tool, 1),
        ]
    );
    // The dwarf cannot choose them any more.
    assert_eq!(draft.plan.training[0].tools, ["drum"]);
    let languages = &draft.plan.training[1].languages;
    assert!(!languages.contains(&"Common".to_owned()));
    assert!(languages.contains(&"Elvish".to_owned()));

    choices.skills = BTreeSet::from([Skill::Stealth]);
    choices.tools = vec![
        pick(Origin::Race, "drum"),
        pick(Origin::Background, "thieves' tools"),
    ];
    choices.languages = vec![pick(Origin::Background, "Elvish")];
    let draft = made(&choices);

    let open =
        |missing: &Undecided| matches!(missing, Undecided::Skills(_) | Undecided::Training { .. });
    assert!(!draft.plan.missing.iter().any(open), "{:?}", draft.plan);
    let boxes = &draft.sheet.body.proficiencies;
    assert_eq!(boxes.tools, "smith's tools, drum, thieves' tools");
    assert_eq!(boxes.languages, "Common, Dwarvish, Elvish");
    assert_eq!(boxes.skills.len(), 3);
    // What is picked in one place is off the list in the other.
    let tools = &draft.plan.training[2].tools;
    assert!(!tools.contains(&"drum".to_owned()), "{tools:?}");
    assert!(tools.contains(&"thieves' tools".to_owned()));
}

#[test]
fn scores_are_suggested_for_the_class() {
    let order = |class: Option<LevelUp>| {
        let choices = NewCharacter {
            class,
            ..NewCharacter::default()
        };
        made(&choices).plan.score_order
    };

    // The source asks a ranger for two scores and a fighter for one of two.
    assert_eq!(
        order(first_level("Ranger"))[..3],
        [Ability::Dexterity, Ability::Wisdom, Ability::Charisma]
    );
    assert_eq!(
        order(first_level("Fighter"))[..2],
        [Ability::Strength, Ability::Constitution]
    );
    let any = order(None);
    assert_eq!((any.len(), any[0]), (6, Ability::Constitution));
}

#[test]
fn a_language_that_is_there_already_does_not_count() {
    let mut choices = dwarf_fighter();
    choices.languages = vec![pick(Origin::Background, "dwarvish")];

    let missing = Undecided::Training {
        origin: Origin::Background,
        kind: TrainingKind::Language,
        count: 1,
    };
    assert!(made(&choices).plan.missing.contains(&missing));
}

#[test]
fn everything_a_race_leaves_open_is_asked_and_written() {
    let mut choices = NewCharacter {
        race: text("Fairy"),
        ..NewCharacter::default()
    };
    let draft = made(&choices);
    for missing in [
        Undecided::Abilities(2),
        Undecided::TraitOption("Court".to_owned()),
        Undecided::Feat,
        Undecided::Skills(1),
        Undecided::RaceCantrips(1),
    ] {
        assert!(draft.plan.missing.contains(&missing), "{missing:?}");
    }
    assert_eq!(draft.plan.race.feats.len(), 1);
    let from = draft.plan.skills.expect("a skill to choose").from;
    assert_eq!(from, [Skill::Arcana, Skill::Nature]);

    choices.race_abilities = BTreeSet::from([Ability::Dexterity, Ability::Charisma]);
    choices.race_options = vec![OptionPick {
        feature: "court".to_owned(),
        name: " Winter ".to_owned(),
    }];
    choices.feat = text("Tough");
    choices.skills = BTreeSet::from([Skill::Nature]);
    choices.race_cantrips = vec![spell("Mending")];
    let draft = made(&choices);

    let body = &draft.sheet.body;
    assert_eq!(
        (body.abilities.dexterity, body.abilities.charisma),
        (11, 11)
    );
    let names: Vec<&str> = body.features.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Court: Winter", "Tough"]);
    assert_eq!(body.spellcasting.len(), 1);
    let cantrips: Vec<_> = body.spellcasting[0]
        .spells
        .iter()
        .map(|spell| (spell.name.as_str(), spell.level))
        .collect();
    assert_eq!(cantrips, [("Light", Some(0)), ("Mending", Some(0))]);
    assert_eq!(draft.plan.missing.len(), 3, "{:?}", draft.plan.missing);
}

#[test]
fn a_spell_block_of_the_race_stands_behind_the_one_of_the_class() {
    let mut choices = NewCharacter {
        race: text("Fairy"),
        class: first_level("Wizard"),
        ..NewCharacter::default()
    };
    choices.scores.charisma = 16;
    let level = choices.class.as_mut().expect("a first level");
    level.spells = vec![NewSpell {
        level: Some(1),
        ..spell("Shield")
    }];
    let draft = made(&choices);

    let blocks: Vec<_> = draft
        .sheet
        .body
        .spellcasting
        .iter()
        .map(|block| block.ability)
        .collect();
    // The first block is the one the save DC counts with.
    assert_eq!(blocks, [Ability::Charisma, Ability::Wisdom]);
    let dc = &draft.derived.values[&StatKey::Known(KnownStat::SpellDc)];
    assert_eq!(dc.computed, Some(8 + 2 + 3));
}

#[test]
fn choices_that_are_not_offered_do_not_count() {
    let plain = made(&dwarf_fighter());
    let mut choices = dwarf_fighter();
    // All of this is left over from a fairy.
    choices.race_abilities = BTreeSet::from([Ability::Dexterity]);
    choices.race_options = vec![OptionPick {
        feature: "Court".to_owned(),
        name: "Summer".to_owned(),
    }];
    choices.feat = text("Tough");
    choices.race_cantrips = vec![spell("Mending")];
    choices.languages = vec![pick(Origin::Race, "Sylvan")];
    choices.background_feature = "Rumors".to_owned();
    choices.equipment = StartingEquipment::Items(vec![EquipmentPick {
        origin: Origin::Class,
        line: 0,
        option: 7,
        items: Vec::new(),
    }]);
    let draft = made(&choices);

    assert_eq!(draft.sheet.body.abilities, plain.sheet.body.abilities);
    assert_eq!(
        draft.sheet.body.features.len(),
        plain.sheet.body.features.len()
    );
    assert_eq!(
        draft.sheet.body.proficiencies,
        plain.sheet.body.proficiencies
    );
    assert_eq!(draft.sheet.body.spellcasting, []);
    assert_eq!(bag(&draft), bag(&plain));
    assert_eq!(draft.plan.missing, plain.plan.missing);
}

#[test]
fn a_background_of_the_players_own_gives_what_the_rules_say() {
    let mut choices = dwarf_fighter();
    choices.background = text("Lighthouse Keeper");
    let draft = made(&choices);

    assert!(draft.plan.missing.contains(&Undecided::BackgroundFeature));
    assert!(draft.plan.missing.contains(&Undecided::Skills(2)));
    let offer = draft.plan.training.last().expect("a choice of training");
    assert_eq!(
        (offer.origin, offer.kind, offer.choose),
        (Origin::Background, TrainingKind::ToolOrLanguage, 2)
    );
    assert!(offer.tools.contains(&"vehicles (water)".to_owned()));
    // Every dwarf speaks it.
    assert!(!offer.languages.contains(&"Common".to_owned()));

    choices.background_feature = "Nobody Drowns".to_owned();
    choices.skills = BTreeSet::from([Skill::Nature, Skill::Survival]);
    choices.tools = vec![
        pick(Origin::Race, "drum"),
        pick(Origin::Background, "vehicles (water)"),
    ];
    choices.languages = vec![pick(Origin::Background, "Aquan")];
    let draft = made(&choices);

    let feature = draft.sheet.body.features.iter();
    let mut feature = feature.filter(|feature| feature.category == FeatureCategory::Other);
    assert_eq!(feature.next().expect("a feature").name, "Nobody Drowns");
    let left: Vec<_> = draft
        .plan
        .missing
        .iter()
        .filter(|missing| !matches!(missing, Undecided::Equipment { .. }))
        .collect();
    assert_eq!(left, [] as [&Undecided; 0]);
}

#[test]
fn a_race_or_class_without_data_takes_what_is_written_in() {
    let mut choices = NewCharacter {
        race: text("Moon Moth"),
        class: first_level("Witch"),
        ..NewCharacter::default()
    };
    choices.skills = BTreeSet::from([Skill::Stealth]);
    choices.languages = vec![pick(Origin::Race, "Moth")];
    choices.tools = vec![pick(Origin::Class, "cauldron")];
    let draft = made(&choices);

    assert_eq!(draft.sheet.body.identity.race, text("Moon Moth"));
    let boxes = &draft.sheet.body.proficiencies;
    assert_eq!(
        (boxes.languages.as_str(), boxes.tools.as_str()),
        ("Moth", "cauldron")
    );
    assert_eq!(boxes.skills[&Skill::Stealth], SkillProficiency::Proficient);
    // Nobody knows how many there are, so nothing is missing.
    assert_eq!(draft.plan.missing, [Undecided::Name, Undecided::Background]);
    let class = draft.plan.class.expect("the class has a plan");
    assert_eq!(class.missing, [Missing::HitPoints]);
    assert_eq!(draft.sheet.body.hp.max, 1);
}

#[test]
fn a_skill_of_the_background_does_not_use_up_one_of_the_class() {
    let mut choices = NewCharacter {
        class: first_level("Cleric"),
        background: text("Lighthouse Keeper"),
        skills: BTreeSet::from([Skill::Insight, Skill::Nature]),
        ..NewCharacter::default()
    };
    let level = choices.class.as_mut().expect("a first level");
    level.skills = BTreeSet::from([Skill::Insight, Skill::Religion]);
    let class = made(&choices).plan.class.expect("the class has a plan");

    assert!(class.missing.contains(&Missing::Skills(1)));
}

#[test]
fn equipment_is_chosen_line_by_line() {
    let mut choices = dwarf_fighter();
    let draft = made(&choices);

    // One option needs no choice, and the kit is open. The kit in it is not.
    assert_eq!(
        bag(&draft),
        [
            ("Torch", 13, ItemState::Carried),
            ("Kit", 1, ItemState::Carried),
            ("Bell", 1, ItemState::Carried),
            ("Whistle", 1, ItemState::Carried),
        ]
    );
    let lines: Vec<_> = draft
        .plan
        .equipment
        .iter()
        .map(|offer| (offer.origin, offer.line, offer.chosen))
        .collect();
    assert_eq!(
        lines,
        [
            (Origin::Class, 0, None),
            (Origin::Class, 1, None),
            (Origin::Class, 2, Some(0)),
            (Origin::Background, 0, Some(0)),
        ]
    );
    let missing = Undecided::Equipment {
        origin: Origin::Class,
        line: 1,
    };
    assert!(draft.plan.missing.contains(&missing));
    // The net is a secret of the DM.
    let weapons = &draft.plan.groups["martial weapon"];
    assert_eq!(weapons.len(), 1);
    assert_eq!(draft.sheet.body.coins.gp, 10);

    let axe = RefOrText::Ref(ContentRef {
        id: id(ContentKind::Item, "Axe"),
        name: "Axe".to_owned(),
    });
    choices.equipment = StartingEquipment::Items(vec![
        EquipmentPick {
            origin: Origin::Class,
            line: 0,
            option: 0,
            items: Vec::new(),
        },
        EquipmentPick {
            origin: Origin::Class,
            line: 1,
            option: 1,
            items: vec![Some(axe)],
        },
    ]);
    let draft = made(&choices);

    // Nobody wears two armors.
    assert_eq!(
        bag(&draft)[..3],
        [
            ("Chain", 1, ItemState::Equipped),
            ("Leather", 1, ItemState::Carried),
            ("Axe", 1, ItemState::Equipped),
        ]
    );
    let missing = Undecided::Item {
        group: "martial weapon".to_owned(),
        count: 1,
    };
    assert!(draft.plan.missing.contains(&missing));
}

#[test]
fn an_item_can_be_written_in() {
    let mut choices = dwarf_fighter();
    let link = |name: &str| {
        RefOrText::Ref(ContentRef {
            id: id(ContentKind::Item, name),
            name: name.to_owned(),
        })
    };
    choices.equipment = StartingEquipment::Items(vec![EquipmentPick {
        origin: Origin::Class,
        line: 1,
        option: 1,
        items: vec![text("Grandfather's oar"), Some(link("Gone"))],
    }]);
    let draft = made(&choices);

    let bag = bag(&draft);
    assert_eq!(bag[0], ("Grandfather's oar", 1, ItemState::Carried));
    assert_eq!(bag[1], ("Gone", 1, ItemState::Carried));
}

#[test]
fn coins_take_the_place_of_the_equipment() {
    let mut choices = dwarf_fighter();
    let coins = Coins {
        gp: 125,
        ..Coins::default()
    };
    choices.equipment = StartingEquipment::Coins(coins);
    let draft = made(&choices);

    assert_eq!(draft.sheet.body.inventory, []);
    assert_eq!(draft.sheet.body.coins, coins);
    let equipment = |missing: &Undecided| matches!(missing, Undecided::Equipment { .. });
    assert!(!draft.plan.missing.iter().any(equipment));
}

#[test]
fn the_background_suggests_the_person() {
    let mut choices = dwarf_fighter();
    choices.person = Person {
        alignment: "Lawful good".to_owned(),
        bonds: "The gate must hold.".to_owned(),
        ..Person::default()
    };
    let draft = made(&choices);

    let background = &draft.plan.background;
    assert_eq!(background.characteristics.bonds, ["The gate must hold."]);
    assert_eq!(background.feature, "Night Watch");
    let body = &draft.sheet.body;
    assert_eq!(body.biography.bonds, "The gate must hold.");
    assert_eq!(body.identity.alignment, "Lawful good");
    assert_eq!(body.identity.background, text("Guard"));
}

#[test]
fn only_the_dm_is_offered_secret_entries() {
    let choices = dwarf_fighter();
    let names = |dm: bool| -> (usize, usize) {
        let draft = create(&choices, PlayerId::new(), dm, &Village).expect("it is made");
        let plan = draft.plan;
        (plan.backgrounds.len(), plan.groups["martial weapon"].len())
    };

    assert_eq!(names(false), (1, 1));
    assert_eq!(names(true), (2, 2));
}

#[test]
fn what_no_character_can_be_is_refused() {
    let mut choices = dwarf_fighter();
    choices.scores.wisdom = 31;
    assert!(refusal(&choices).contains("got 31"));

    let mut choices = dwarf_fighter();
    choices.race = Some(RefOrText::Ref(ContentRef {
        id: id(ContentKind::Item, "Axe"),
        name: "Axe".to_owned(),
    }));
    assert!(refusal(&choices).contains("not of the kind race"));

    let mut choices = dwarf_fighter();
    let level = choices.class.as_mut().expect("a first level");
    level.class = LevelIn::Line(ClassLevelId::new());
    assert!(refusal(&choices).contains("no class yet"));

    let mut choices = dwarf_fighter();
    choices.equipment = StartingEquipment::Items(vec![EquipmentPick {
        origin: Origin::Class,
        line: 1,
        option: 0,
        items: vec![text(" ")],
    }]);
    assert!(refusal(&choices).contains("item needs a name"));
}
