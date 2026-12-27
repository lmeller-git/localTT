//! Makes new characters with the shipped reference: every race with every
//! class, and a few with choices of their own.

mod choices;

use std::collections::BTreeSet;

use choices::{ALL_SKILLS, complete, level_in, shipped};
use localtt_adapter::reference::IndexedSources;
use localtt_core::types::{
    Abilities,
    Ability,
    CampaignTime,
    InventoryItem,
    ItemState,
    KnownStat,
    PlayerId,
    RefOrText,
    Skill,
    StatKey,
};
use localtt_engine::{
    commands::NewSpell,
    content::{ReferenceSource, TrainingKind},
    creation::{
        CharacterDraft,
        EquipmentPick,
        NewCharacter,
        Origin,
        StartingEquipment,
        TrainingPick,
        Undecided,
        create,
    },
    level_up::OptionPick,
    rules::{Finding, WrittenNumbers},
    services::check_draft,
};

const CLASSES: [&str; 12] = [
    "Barbarian",
    "Bard",
    "Cleric",
    "Druid",
    "Fighter",
    "Monk",
    "Paladin",
    "Ranger",
    "Rogue",
    "Sorcerer",
    "Warlock",
    "Wizard",
];

/// The races and subraces that leave no other kind open.
const RACES: [&str; 9] = [
    "Dragonborn",
    "Half-Elf",
    "Half-Orc",
    "High Elf",
    "Hill Dwarf",
    "Human",
    "Lightfoot",
    "Rock Gnome",
    "Tiefling",
];

fn text(name: &str) -> Option<RefOrText> {
    Some(RefOrText::Text(name.to_owned()))
}

fn draft(choices: &NewCharacter, source: &IndexedSources) -> CharacterDraft {
    create(choices, PlayerId::new(), false, source).expect("the draft is made")
}

fn character(race: &str, class: &str) -> NewCharacter {
    NewCharacter {
        name: "Tester".to_owned(),
        scores: Abilities::all(14),
        race: text(race),
        class: Some(level_in(class)),
        background: text("Acolyte"),
        ..NewCharacter::default()
    }
}

/// Makes the first choice that is left for everything the draft asks for.
fn choose(choices: &mut NewCharacter, draft: &CharacterDraft, source: &IndexedSources) {
    let plan = &draft.plan;
    if let (Some(level), Some(class)) = (&choices.class, &plan.class) {
        let level = complete(&draft.sheet, class, source, level.clone());
        choices.class = Some(level);
        if !class.missing.is_empty() {
            return;
        }
    }
    for missing in &plan.missing {
        match missing {
            Undecided::Abilities(count) => {
                let open = [Ability::Strength, Ability::Dexterity, Ability::Wisdom];
                choices.race_abilities.extend(open.iter().take(*count));
            }
            Undecided::TraitOption(name) => {
                let options = &plan.race.options;
                let option = options.iter().find(|option| option.name == *name);
                choices.race_options.push(OptionPick {
                    feature: name.clone(),
                    name: option.expect("it is offered").from[0].clone(),
                });
            }
            Undecided::RaceCantrips(count) => {
                let spells = source.spells().expect("the source works");
                let cantrips = spells.into_iter().filter(|spell| {
                    spell.data.level == 0
                        && spell.data.classes.iter().any(|class| class == "Wizard")
                });
                choices
                    .race_cantrips
                    .extend(cantrips.take(*count).map(|spell| NewSpell {
                        name: spell.name,
                        reference: Some(spell.id),
                        level: Some(0),
                        prepared: true,
                    }));
            }
            Undecided::Skills(count) => {
                let known = &draft.sheet.body.proficiencies.skills;
                let open = ALL_SKILLS.iter().filter(|skill| !known.contains_key(skill));
                choices.skills.extend(open.take(*count));
            }
            Undecided::Training {
                origin,
                kind,
                count,
            } => {
                let mut offers = plan.training.iter();
                let offer = offers.find(|offer| offer.origin == *origin && offer.kind == *kind);
                let offer = offer.expect("it is offered");
                let picks = |names: &[String], picked: &[TrainingPick]| {
                    let open = names
                        .iter()
                        .filter(|name| picked.iter().all(|pick| pick.name != **name));
                    let origin = *origin;
                    open.take(*count)
                        .map(|name| TrainingPick {
                            origin,
                            name: name.clone(),
                        })
                        .collect::<Vec<_>>()
                };
                if *kind == TrainingKind::Language {
                    let new = picks(&offer.languages, &choices.languages);
                    choices.languages.extend(new);
                } else {
                    let new = picks(&offer.tools, &choices.tools);
                    choices.tools.extend(new);
                }
            }
            Undecided::Equipment { origin, line } => {
                let offers = plan.equipment.iter();
                let mut offers = offers.filter(|offer| offer.origin == *origin);
                let offer = offers.find(|offer| offer.line == *line);
                let option = &offer.expect("it is offered").options[0];
                let items = option.items.iter().filter(|supply| supply.any);
                let items = items.flat_map(|supply| {
                    let item = &plan.groups[&supply.name][0];
                    (0..supply.count).map(|_| text(&item.name))
                });
                pick(choices, *origin, *line, items.collect());
            }
            Undecided::Item { .. } => {
                // Lines with one option have no choice to make but this one.
                for offer in plan
                    .equipment
                    .iter()
                    .filter(|offer| offer.options.len() == 1)
                {
                    let items = offer.options[0].items.iter().filter(|supply| supply.any);
                    let items = items.map(|supply| text(&plan.groups[&supply.name][0].name));
                    pick(choices, offer.origin, offer.line, items.collect());
                }
            }
            other => panic!("nothing else is open: {other:?}"),
        }
    }
}

fn pick(choices: &mut NewCharacter, origin: Origin, line: usize, items: Vec<Option<RefOrText>>) {
    let StartingEquipment::Items(picks) = &mut choices.equipment else {
        panic!("the tester takes the equipment");
    };
    picks.push(EquipmentPick {
        origin,
        line,
        option: 0,
        items,
    });
}

/// Fills in a character until nothing is left to choose.
fn finish(mut choices: NewCharacter, source: &IndexedSources) -> CharacterDraft {
    for _ in 0..8 {
        let draft = draft(&choices, source);
        let open = draft
            .plan
            .class
            .as_ref()
            .map_or(0, |plan| plan.missing.len());
        if open == 0 && draft.plan.missing.is_empty() {
            return draft;
        }
        choose(&mut choices, &draft, source);
    }
    draft(&choices, source)
}

fn stat(draft: &CharacterDraft, stat: KnownStat) -> i32 {
    draft.derived.values[&StatKey::Known(stat)]
        .computed
        .expect("it is a number")
}

/// How many of each item the character has.
fn carried(draft: &CharacterDraft) -> Vec<(String, i32, ItemState)> {
    let entries = draft.sheet.body.inventory.iter();
    entries
        .map(|entry| {
            let name = match &entry.item {
                InventoryItem::Ref(link) => link.name.clone(),
                InventoryItem::Inline(item) => format!("{} by hand", item.name),
            };
            (name, entry.qty, entry.state)
        })
        .collect()
}

#[test]
fn every_race_with_every_class_passes_the_check() {
    let source = shipped();
    let mut unknown = BTreeSet::new();
    for race in RACES {
        for class in CLASSES {
            let draft = finish(character(race, class), &source);

            assert_eq!(draft.plan.missing, [], "{race} {class}");
            let plan = draft.plan.class.as_ref().expect("the class is known");
            assert_eq!(plan.missing, [], "{race} {class}");
            let check = check_draft(
                &draft.sheet,
                &WrittenNumbers::default(),
                &source,
                CampaignTime::from_seconds(0),
            )
            .expect("the source answers");
            assert_eq!(check.unknown_classes, Vec::<String>::new());
            assert_eq!(check.findings, [], "{race} {class}");
            assert_eq!(draft.derived.warnings, [], "{race} {class}");
            let bag = carried(&draft);
            assert!(bag.iter().all(|(_, count, _)| *count > 0), "{class}");
            unknown.extend(bag.into_iter().map(|(name, _, _)| name));
        }
    }
    // The source names these in the background and the packs, and describes none
    // of them.
    unknown.retain(|name| name.ends_with("by hand"));
    let unknown: Vec<&str> = unknown.iter().map(String::as_str).collect();
    assert_eq!(
        unknown,
        [
            "10 feet of string by hand",
            "Alms box by hand",
            "Block of incense by hand",
            "Censer by hand",
            "Little bag of sand by hand",
            "Small knife by hand",
            "Stick of incense by hand",
            "Vestments by hand",
        ]
    );
}

#[test]
fn a_hill_dwarf_cleric_has_everything_from_the_book() {
    let source = shipped();
    let mut choices = character("Hill Dwarf", "Cleric");
    choices.scores = Abilities {
        strength: 14,
        dexterity: 8,
        constitution: 13,
        intelligence: 10,
        wisdom: 15,
        charisma: 12,
    };
    let draft = finish(choices, &source);
    let body = &draft.sheet.body;

    assert_eq!(
        (body.abilities.constitution, body.abilities.wisdom),
        (15, 16)
    );
    // The die, Constitution and the toughness of hill dwarves.
    assert_eq!((body.hp.max, body.hp.current), (8 + 2 + 1, 11));
    assert_eq!(body.speed.walk_ft, 25);
    assert_eq!(body.senses, "darkvision 60 ft.");
    assert_eq!(body.coins.gp, 15);
    assert_eq!(
        body.proficiencies.languages,
        "Common, Dwarvish, Elvish, Giant"
    );
    assert_eq!(body.proficiencies.tools, "smith's tools");
    assert_eq!(
        body.proficiencies.weapons,
        "battleaxe, handaxe, light hammer, warhammer, simple weapons"
    );
    let skills: Vec<Skill> = body.proficiencies.skills.keys().copied().collect();
    assert!(skills.contains(&Skill::Insight) && skills.contains(&Skill::Religion));
    assert_eq!(skills.len(), 4);

    // Scale mail, a shield and no Dexterity to speak of.
    assert_eq!(stat(&draft, KnownStat::Ac), 14 - 1 + 2);
    let bag = carried(&draft);
    let count = |name: &str| {
        let found = bag.iter().find(|(item, _, _)| item == name);
        found.map(|(_, count, state)| (*count, *state))
    };
    assert_eq!(count("Scale mail"), Some((1, ItemState::Equipped)));
    assert_eq!(count("Shield"), Some((1, ItemState::Equipped)));
    assert_eq!(count("Crossbow Bolt"), Some((20, ItemState::Carried)));
    // The priest's pack is open.
    assert_eq!(count("Priest's Pack"), None);
    assert!(count("Blanket").is_some(), "{bag:?}");
    let features: Vec<&str> = body.features.iter().map(|one| one.name.as_str()).collect();
    for name in [
        "Stonecunning",
        "Dwarven Toughness",
        "Shelter of the Faithful",
        "Channel Divinity",
    ] {
        assert_eq!(
            features.contains(&name),
            name != "Channel Divinity",
            "{features:?}"
        );
    }
}

#[test]
fn the_check_counts_the_hit_points_of_a_race() {
    let source = shipped();
    let mut draft = finish(character("Hill Dwarf", "Fighter"), &source);
    assert_eq!(draft.sheet.body.hp.max, 10 + 3 + 1);

    // The number of any other dwarf.
    draft.sheet.body.hp.max = 13;
    let check = check_draft(
        &draft.sheet,
        &WrittenNumbers::default(),
        &source,
        CampaignTime::from_seconds(0),
    )
    .expect("the source answers");

    let expected = Finding::HitPoints {
        written: 13,
        lowest: 14,
        highest: 14,
    };
    assert_eq!(check.findings, [expected]);
}

#[test]
fn a_half_elf_bard_chooses_from_every_side() {
    let source = shipped();
    let open = draft(&character("Half-Elf", "Bard"), &source);

    let offers: Vec<_> = open
        .plan
        .training
        .iter()
        .map(|offer| (offer.origin, offer.kind, offer.choose))
        .collect();
    assert_eq!(
        offers,
        [
            (Origin::Race, TrainingKind::Language, 1),
            (Origin::Class, TrainingKind::Tool, 3),
            (Origin::Background, TrainingKind::Language, 2),
        ]
    );
    assert_eq!(open.plan.training[1].tools.len(), 10);
    assert!(open.plan.training[1].tools.contains(&"lute".to_owned()));
    assert_eq!(
        open.plan.skills.as_ref().map(|choice| choice.choose),
        Some(2)
    );
    assert_eq!(open.plan.race.free_abilities, 2);
    assert_eq!(open.plan.groups["musical instrument"].len(), 10);

    let done = finish(character("Half-Elf", "Bard"), &source);
    // Two from the race, two from the background and three from the class.
    assert_eq!(done.sheet.body.proficiencies.skills.len(), 7);
    let suggestions = &done.plan.background.characteristics;
    assert_eq!(suggestions.personality.len(), 8);
}
