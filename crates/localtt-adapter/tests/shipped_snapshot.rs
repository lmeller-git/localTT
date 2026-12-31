//! The committed `srd2014` snapshot carries the converter's typed payloads.
//!
//! These assertions guard the generated payloads themselves: the importer
//! tests build their own records, so without this suite a stale snapshot would
//! still load and every other test would stay green.

use std::{collections::BTreeMap, fs, path::PathBuf};

use localtt_adapter::reference::{IndexedSources, SHIPPED_DATA_ROOT};
use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        AreaShape,
        ArmorProperties,
        AttackQuality,
        CampaignTime,
        ContentRef,
        DamageType,
        DiceExpr,
        EntityId,
        EntityKind,
        Ext,
        FeatureCategory,
        FeatureEntry,
        FeatureEntryId,
        InlineItem,
        InventoryEntry,
        InventoryEntryId,
        InventoryItem,
        ItemKind,
        ItemProperties,
        ItemState,
        Namespace,
        PlayerId,
        RefId,
        RefOrText,
        ShieldProperties,
        Size,
        StatblockEntity,
        WeaponCategory,
        WeaponProperties,
        WeaponTag,
    },
};
use localtt_engine::{
    content::{
        ClassChoice,
        ClassChoiceKind,
        ClassData,
        ClassFeatureKind,
        ContentData,
        ContentEntry,
        ContentKind,
        EntryFacts,
        EquipmentLine,
        MonsterData,
        ReferenceSource,
        SubclassData,
        item_named,
    },
    dice,
    error::WarningCode,
    rules::{DerivedSheet, PactSlots, RulesContext, derive},
};

/// The shipped data root with the committed `srd2014` namespace.
fn shipped() -> IndexedSources {
    IndexedSources::from_dirs(&[PathBuf::from(SHIPPED_DATA_ROOT)])
        .expect("the shipped snapshot loads")
}

/// One item payload from the shipped snapshot.
fn item(source: &IndexedSources, raw: &str) -> InlineItem {
    let id = RefId::parse(raw).expect("a literal reference");
    match source
        .get(&id)
        .expect("a lookup")
        .unwrap_or_else(|| panic!("{raw} is in the shipped snapshot"))
        .data
    {
        ContentData::Item(item) => item,
        other => panic!("{raw} carries an item payload, got {other:?}"),
    }
}

#[test]
fn every_class_finds_its_subclass() {
    let source = shipped();
    for (class, subclass) in [
        ("Paladin", "Oath of Devotion"),
        (" fighter ", "Champion"),
        ("Wizard", "School of Evocation"),
    ] {
        let known: Vec<String> = source
            .subclasses(class)
            .expect("the source works")
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(known, [subclass], "{class}");
    }
    let none = source.subclasses("Gunslinger").expect("the source works");
    assert_eq!(none, []);
}

#[test]
fn the_shipped_longsword_carries_weapon_properties() {
    let source = shipped();
    let sword = item(&source, "srd2014:item/longsword");

    assert_eq!(sword.kind, ItemKind::Weapon);
    assert_eq!(
        sword.properties,
        Some(ItemProperties::Weapon(WeaponProperties {
            category: Some(WeaponCategory::Martial),
            damage: Some(DiceExpr::Roll {
                count: 1,
                sides: 8,
                keep: None,
            }),
            damage_type: Some(DamageType::Slashing),
            range_ft: None,
            versatile_damage: Some(DiceExpr::Roll {
                count: 1,
                sides: 10,
                keep: None,
            }),
            tags: vec![WeaponTag::Versatile],
            bonus: 0,
        }))
    );
}

#[test]
fn the_shipped_armor_and_shield_carry_ac_properties() {
    let source = shipped();

    assert_eq!(
        item(&source, "srd2014:item/chain-mail").properties,
        Some(ItemProperties::Armor(ArmorProperties {
            base_ac: 16,
            max_dex_bonus: Some(0),
            stealth_disadvantage: true,
            strength_requirement: Some(13),
        }))
    );
    assert_eq!(
        item(&source, "srd2014:item/breastplate").properties,
        Some(ItemProperties::Armor(ArmorProperties {
            base_ac: 14,
            max_dex_bonus: Some(2),
            stealth_disadvantage: false,
            strength_requirement: None,
        }))
    );
    assert_eq!(
        item(&source, "srd2014:item/leather").properties,
        Some(ItemProperties::Armor(ArmorProperties {
            base_ac: 11,
            max_dex_bonus: None,
            stealth_disadvantage: false,
            strength_requirement: None,
        }))
    );
    assert_eq!(
        item(&source, "srd2014:item/shield").properties,
        Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 2 }))
    );
}

/// The proficiency that covers an armor is the group the equipment table puts it in.
#[test]
fn every_shipped_armor_is_covered_by_its_own_proficiency() {
    let source = shipped();
    let kinds = ["light armor", "medium armor", "heavy armor", "shield"];
    let armors = [
        "breastplate",
        "chain-mail",
        "chain-shirt",
        "half-plate",
        "hide",
        "leather",
        "padded",
        "plate-mail",
        "ring-mail",
        "scale-mail",
        "shield",
        "splint",
        "studded-leather",
    ];
    for name in armors {
        let id = RefId::parse(&format!("srd2014:item/{name}")).expect("a literal reference");
        let entry = source.get(&id).expect("the source answers");
        let entry = entry.expect("the armor is shipped");
        let group = entry.item.group.as_str();
        assert!(kinds.contains(&group), "{name} is {group}");
        for written in kinds {
            let mut builder = StatblockBuilder::character();
            builder.abilities(Abilities::all(16)).hp(10, 10);
            let worn = InventoryItem::Ref(ContentRef {
                id: entry.id.clone(),
                name: entry.name.clone(),
            });
            builder.item(worn, 1, ItemState::Equipped, false);
            let mut wearer = builder
                .build_entity(EntityKind::Pc, EntityId::new(), "Ada", PlayerId::new())
                .expect("a valid character");
            wearer.body.proficiencies.armor = written.to_owned();
            let content = BTreeMap::from([(entry.id.clone(), entry.clone())]);
            let now = CampaignTime::from_seconds(0);

            let sheet = derive(
                &wearer,
                &RulesContext {
                    now,
                    content: &content,
                },
            );

            let missing = sheet.warnings.iter();
            let missing = missing
                .filter(|warning| warning.code == WarningCode::ArmorProficiency)
                .count();
            assert_eq!(
                missing,
                usize::from(written != group),
                "{name} with {written}"
            );
        }
    }
}

/// The regular slots one class table row prints: `1st` to `9th` columns, with
/// `-` for none. Pact Magic prints a count and a slot level instead.
fn printed_slots(table: &str, level: usize) -> (BTreeMap<u8, i32>, Option<PactSlots>) {
    let cells = |line: &str| -> Vec<String> {
        line.split('|').map(|cell| cell.trim().to_owned()).collect()
    };
    let mut lines = table.lines();
    let header = cells(lines.next().expect("a header"));
    let row = cells(lines.nth(level).expect("a row per level"));
    let cell = |name: &str| {
        header
            .iter()
            .position(|column| column == name)
            .map(|index| row[index].as_str())
    };
    let spell = [
        "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th",
    ]
    .iter()
    .zip(1..)
    .filter_map(|(name, spell_level)| Some((spell_level, cell(name)?.parse().ok()?)))
    .collect();
    let pact = cell("Slot Level").map(|slot_level| PactSlots {
        level: slot_level[..1].parse().expect("an ordinal"),
        count: cell("Spell Slots")
            .and_then(|count| count.parse().ok())
            .expect("a slot count"),
    });
    (spell, pact)
}

#[test]
fn every_shipped_class_derives_the_slots_its_table_prints() {
    let source = shipped();
    let ext_key = Namespace::parse("src.open5e").expect("a literal namespace");
    for (class, hit_die) in [
        ("barbarian", 12),
        ("bard", 8),
        ("cleric", 8),
        ("druid", 8),
        ("fighter", 10),
        ("monk", 8),
        ("paladin", 10),
        ("ranger", 10),
        ("rogue", 8),
        ("sorcerer", 6),
        ("warlock", 8),
        ("wizard", 6),
    ] {
        let id = RefId::parse(&format!("srd2014:class/{class}")).expect("a literal reference");
        let entry = source
            .get(&id)
            .expect("a lookup")
            .unwrap_or_else(|| panic!("{class} is in the shipped snapshot"));
        let ContentData::Class(data) = &entry.data else {
            panic!("{class} carries class data");
        };
        assert_eq!(data.saves.len(), 2, "{class}");
        let record = serde_json::to_value(&entry.ext[&ext_key]).expect("the source record");
        let table = record["features"]["table"]
            .as_str()
            .expect("a class table")
            .to_owned();
        let name = entry.name.clone();
        let content = BTreeMap::from([(id, entry)]);

        for level in 1..=20 {
            let mut builder = StatblockBuilder::character();
            builder.abilities(Abilities::all(10)).hp(10, 10);
            let typed = RefOrText::Text(name.clone());
            builder.class_level(typed, i32::try_from(level).expect("a small level"), None);
            let hero = builder
                .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
                .expect("a valid character");

            let sheet = derive(
                &hero,
                &RulesContext {
                    now: CampaignTime::from_seconds(0),
                    content: &content,
                },
            );

            let (spell, pact) = printed_slots(&table, level);
            assert_eq!(sheet.slots.spell, spell, "{class} {level}");
            assert_eq!(sheet.slots.pact, pact, "{class} {level}");
            assert_eq!(
                sheet.hit_dice,
                BTreeMap::from([(hit_die, i32::try_from(level).expect("a small level"))])
            );
        }
    }
}

/// The twelve SRD classes by name, with the text that describes them.
fn classes(source: &IndexedSources) -> Vec<(String, String, ClassData)> {
    [
        "barbarian",
        "bard",
        "cleric",
        "druid",
        "fighter",
        "monk",
        "paladin",
        "ranger",
        "rogue",
        "sorcerer",
        "warlock",
        "wizard",
    ]
    .into_iter()
    .map(|slug| {
        let id = RefId::parse(&format!("srd2014:class/{slug}")).expect("a literal reference");
        let entry = source.get(&id).expect("a lookup").expect("the class ships");
        let ContentData::Class(data) = entry.data else {
            panic!("{slug} carries a class payload");
        };
        (entry.name, entry.description, data)
    })
    .collect()
}

#[test]
fn every_shipped_class_feature_has_its_text() {
    for (class, text, data) in classes(&shipped()) {
        let features = || {
            data.features
                .iter()
                .filter(|feature| feature.kind == ClassFeatureKind::Feature)
        };
        assert!(features().any(|feature| feature.level == 1), "{class}");
        for feature in features() {
            let heading = format!("### {}", feature.name);
            assert!(
                text.lines().any(|line| line.trim_end() == heading),
                "{class}: no text for {feature:?}"
            );
        }
        let choices = |kind| {
            data.features
                .iter()
                .filter(move |feature| feature.kind == kind)
                .count()
        };
        assert!(choices(ClassFeatureKind::AbilityScores) >= 5, "{class}");
        assert!(choices(ClassFeatureKind::Subclass) >= 3, "{class}");
        assert!(
            data.features.is_sorted_by_key(|feature| feature.level),
            "{class}"
        );
    }
}

#[test]
fn every_shipped_class_has_its_skill_choice_and_known_spells() {
    for (class, _, data) in classes(&shipped()) {
        let (choose, from) = match class.as_str() {
            "Bard" => (3, 0),
            "Druid" => (2, 8),
            "Fighter" | "Ranger" => (if class == "Ranger" { 3 } else { 2 }, 8),
            "Rogue" => (4, 11),
            "Warlock" => (2, 7),
            "Cleric" => (2, 5),
            _ => (2, 6),
        };
        let skills = data.skills.expect("every class chooses skills");
        assert_eq!(
            (skills.choose, skills.from.len()),
            (choose, from),
            "{class}: {skills:?}"
        );

        // Levels 1 and 20; `None` where the class has no such column.
        let ends = |counts: &[u8]| {
            assert!(counts.is_empty() || counts.len() == 20, "{class}");
            Some((*counts.first()?, *counts.last()?))
        };
        let known = data
            .spellcasting
            .map(|casting| (ends(&casting.cantrips), ends(&casting.spells)));
        let expected = match class.as_str() {
            "Bard" => Some((Some((2, 4)), Some((4, 22)))),
            "Cleric" | "Wizard" => Some((Some((3, 5)), None)),
            "Druid" => Some((Some((2, 4)), None)),
            "Paladin" => Some((None, None)),
            "Ranger" => Some((None, Some((0, 11)))),
            "Sorcerer" => Some((Some((4, 6)), Some((2, 15)))),
            "Warlock" => Some((Some((2, 4)), Some((2, 15)))),
            _ => None,
        };
        assert_eq!(known, expected, "{class}");
    }
}

#[test]
fn every_shipped_class_says_what_a_second_class_needs() {
    for (class, _, data) in classes(&shipped()) {
        let multiclass = data.multiclass.expect("the rule lists every class");
        let abilities: Vec<usize> = multiclass
            .requires
            .iter()
            .map(|score| score.any_of.len())
            .collect();
        let expected: &[usize] = match class.as_str() {
            "Fighter" => &[2],
            "Monk" | "Paladin" | "Ranger" => &[1, 1],
            _ => &[1],
        };
        assert_eq!(abilities, expected, "{class}");
        assert!(
            multiclass.requires.iter().all(|score| score.minimum == 13),
            "{class}"
        );
        let skills = multiclass
            .skills
            .map(|skills| (skills.choose, skills.from.len()));
        let expected = match class.as_str() {
            "Bard" => Some((1, 0)),
            "Ranger" => Some((1, 8)),
            "Rogue" => Some((1, 11)),
            _ => None,
        };
        assert_eq!(skills, expected, "{class}");
        assert_eq!(
            multiclass.tools.len(),
            usize::from(class == "Bard" || class == "Rogue")
        );
        let trained = !multiclass.armor.is_empty() || !multiclass.weapons.is_empty();
        assert_eq!(trained, class != "Sorcerer" && class != "Wizard", "{class}");
    }
}

#[test]
fn every_shipped_monster_attack_rolls_all_its_dice() {
    let path = PathBuf::from(SHIPPED_DATA_ROOT).join("srd2014/entries.jsonl");
    let monsters: Vec<(String, MonsterData)> = fs::read_to_string(path)
        .expect("the snapshot reads")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("a line parses"))
        .filter(|entry| entry["kind"] == "monster")
        .map(|entry| {
            let data = serde_json::from_value(entry["data"].clone()).expect("a monster parses");
            (entry["name"].as_str().expect("a name").to_owned(), data)
        })
        .collect();
    assert_eq!(monsters.len(), 322);
    let mut without = Vec::new();
    for (name, monster) in &monsters {
        if monster.attacks.is_empty() {
            without.push(name.as_str());
        }
        for attack in &monster.attacks {
            for part in attack
                .damage
                .split(" plus ")
                .filter(|part| !part.is_empty())
            {
                let words: Vec<_> = part.split(' ').collect();
                let kind = words
                    .iter()
                    .position(|word| word.chars().all(|c| c.is_ascii_lowercase()))
                    .unwrap_or_else(|| panic!("{name}: {part:?} has no damage type"));
                dice::parse(&words[..kind].join(" "))
                    .unwrap_or_else(|error| panic!("{name}: {part:?}: {error}"));
            }
        }
    }
    assert_eq!(without, ["Frog", "Sea Horse", "Shrieker"]);
}

#[test]
fn every_shipped_subclass_brings_features_at_the_levels_of_its_class() {
    let source = shipped();
    let classes = classes(&source);
    for (slug, class) in [
        ("champion", "Fighter"),
        ("circle-of-the-land", "Druid"),
        ("college-of-lore", "Bard"),
        ("draconic-bloodline", "Sorcerer"),
        ("hunter", "Ranger"),
        ("life-domain", "Cleric"),
        // The source calls it "Oaths", which still leads here.
        ("oaths", "Paladin"),
        ("path-of-the-berserker", "Barbarian"),
        ("school-of-evocation", "Wizard"),
        ("the-fiend", "Warlock"),
        ("thief", "Rogue"),
        ("way-of-the-open-hand", "Monk"),
    ] {
        let id = RefId::parse(&format!("srd2014:subclass/{slug}")).expect("a literal reference");
        let entry = source.get(&id).expect("a lookup").expect("it ships");
        let ContentData::Subclass(data) = entry.data else {
            panic!("{slug} carries a subclass payload");
        };
        assert_eq!(data.class, class);
        let (_, _, class_data) = classes
            .iter()
            .find(|(name, _, _)| name == class)
            .expect("its class ships");
        let mut announced: Vec<u8> = class_data
            .features
            .iter()
            .filter(|feature| feature.kind == ClassFeatureKind::Subclass)
            .map(|feature| feature.level)
            .collect();
        if slug == "circle-of-the-land" {
            // Its spells start one level later, which the table leaves out.
            announced.insert(1, 3);
        }
        let mut brought: Vec<u8> = data.features.iter().map(|feature| feature.level).collect();
        brought.dedup();
        assert_eq!(brought, announced, "{slug}");
        for feature in &data.features {
            let heading = format!("##### {}", feature.name);
            assert!(
                entry
                    .description
                    .lines()
                    .any(|line| line.trim_end() == heading),
                "{slug}: no text for {feature:?}"
            );
        }
    }
}

fn class_payload(source: &IndexedSources, raw: &str) -> ClassData {
    let id = RefId::parse(raw).expect("a literal reference");
    match source.get(&id).expect("a lookup").map(|entry| entry.data) {
        Some(ContentData::Class(class)) => class,
        other => panic!("{raw} carries a class payload, got {other:?}"),
    }
}

fn subclass_payload(source: &IndexedSources, raw: &str) -> SubclassData {
    let id = RefId::parse(raw).expect("a literal reference");
    match source.get(&id).expect("a lookup").map(|entry| entry.data) {
        Some(ContentData::Subclass(subclass)) => subclass,
        other => panic!("{raw} carries a subclass payload, got {other:?}"),
    }
}

/// Each choice with how many options it has, and the count at the levels.
fn choices(choices: &[ClassChoice], levels: [i32; 4]) -> Vec<(&str, usize, [usize; 4])> {
    choices
        .iter()
        .map(|choice| {
            let counts = levels.map(|level| choice.count_at(level));
            (choice.feature.as_str(), choice.from.len(), counts)
        })
        .collect()
}

#[test]
fn every_choice_has_its_options() {
    let source = shipped();
    let expected = [
        ("fighter", vec![("Fighting Style", 6, [1, 1, 1, 1])]),
        ("paladin", vec![("Fighting Style", 4, [0, 1, 1, 1])]),
        (
            "ranger",
            vec![
                ("Favored Enemy", 13, [1, 1, 2, 3]),
                ("Natural Explorer", 7, [1, 1, 2, 3]),
                ("Fighting Style", 4, [0, 1, 1, 1]),
            ],
        ),
        ("sorcerer", vec![("Metamagic", 8, [0, 0, 2, 4])]),
        (
            "warlock",
            vec![
                ("Eldritch Invocations", 32, [0, 2, 3, 7]),
                ("Pact Boon", 3, [0, 0, 1, 1]),
                ("Mystic Arcanum", 0, [0, 0, 0, 4]),
            ],
        ),
        ("rogue", vec![("Expertise", 0, [2, 2, 4, 4])]),
        ("cleric", Vec::new()),
    ];
    for (class, expected) in expected {
        let data = class_payload(&source, &format!("srd2014:class/{class}"));
        assert_eq!(choices(&data.choices, [1, 2, 6, 17]), expected, "{class}");
    }
    let expected = [
        ("champion", vec![("Fighting Style", 0, [0, 0, 1, 1])]),
        (
            "circle-of-the-land",
            vec![
                ("Bonus Cantrip", 0, [1, 1, 1, 1]),
                ("Circle Spells", 7, [1, 1, 1, 1]),
            ],
        ),
        ("draconic-bloodline", vec![("Dragon Ancestor", 10, [1; 4])]),
        (
            "hunter",
            vec![
                ("Hunter's Prey", 3, [1, 1, 1, 1]),
                ("Defensive Tactics", 3, [0, 1, 1, 1]),
                ("Multiattack", 2, [0, 0, 1, 1]),
                ("Superior Hunter's Defense", 3, [0, 0, 0, 1]),
            ],
        ),
    ];
    for (subclass, expected) in expected {
        let data = subclass_payload(&source, &format!("srd2014:subclass/{subclass}"));
        assert_eq!(
            choices(&data.choices, [3, 7, 11, 15]),
            expected,
            "{subclass}"
        );
    }
}

#[test]
fn every_option_opens_at_a_heading_or_a_bold_name() {
    let source = shipped();
    for class in ["fighter", "paladin", "ranger", "sorcerer", "warlock"] {
        let raw = format!("srd2014:class/{class}");
        let id = RefId::parse(&raw).expect("a literal reference");
        let text = source
            .get(&id)
            .expect("a lookup")
            .expect("a class")
            .description;
        for choice in class_payload(&source, &raw).choices {
            // The ranger's enemies and terrains are words in a sentence.
            let sentence = ["Favored Enemy", "Natural Explorer"].contains(&choice.feature.as_str());
            for option in choice.from.iter().filter(|_| !sentence) {
                let heading = format!("#### {}", option.name);
                assert!(
                    text.lines().any(|line| line.trim() == heading),
                    "{class}: {heading}"
                );
            }
        }
    }
}

#[test]
fn every_shipped_spell_knows_its_components() {
    let source = shipped();
    let spells = source.spells().expect("the spells");
    let of = |name: &str| {
        let spell = spells.iter().find(|spell| spell.name == name);
        let data = &spell.expect("a spell of the rules").data;
        data.components.clone().expect("it has components")
    };
    let materials: Vec<_> = spells
        .iter()
        .map(|spell| spell.data.components.as_ref().expect("it has components"))
        .filter_map(|components| components.material.as_ref())
        .collect();

    assert_eq!(materials.len(), 184);
    let unnamed = materials.iter().filter(|material| material.text.is_empty());
    assert_eq!(
        unnamed.count(),
        1,
        "the source leaves it out for Water Walk"
    );
    let priced = materials.iter().filter(|it| it.price_gp.is_some());
    assert_eq!(priced.count(), 52);
    assert_eq!(materials.iter().filter(|it| it.consumed).count(), 29);
    let guano = of("Fireball").material.expect("it takes a material");
    assert!(!guano.needs_item());
    let diamond = of("Revivify").material.expect("it takes a material");
    assert_eq!((diamond.price_gp, diamond.consumed), (Some(300), true));
    let word = of("Healing Word");
    assert!(word.verbal && !word.somatic && word.material.is_none());
}

#[test]
fn the_catalogue_says_what_every_entry_is() {
    let source = shipped();
    let catalog = source.catalog().expect("the catalogue");
    let facts = |id: &str| {
        let entry = catalog.iter().find(|entry| entry.id.as_str() == id);
        entry.expect("an entry of the rules").facts.clone()
    };
    let area = |spell: &str| match facts(&format!("srd2014:spell/{spell}")) {
        EntryFacts::Spell(traits) => traits.area.map(|area| (area.shape, area.feet)),
        other => panic!("{spell} is no spell: {other:?}"),
    };

    for (spell, expected) in [
        ("fireball", Some((AreaShape::Sphere, 20))),
        ("burning-hands", Some((AreaShape::Cone, 15))),
        ("lightning-bolt", Some((AreaShape::Line, 100))),
        ("thunderwave", Some((AreaShape::Cube, 15))),
        ("flame-strike", Some((AreaShape::Cylinder, 10))),
        ("spirit-guardians", Some((AreaShape::Circle, 15))),
        ("light", None),
        ("magic-missile", None),
        ("cure-wounds", None),
    ] {
        assert_eq!(area(spell), expected, "{spell}");
    }
    let EntryFacts::Spell(fireball) = facts("srd2014:spell/fireball") else {
        panic!("it is a spell");
    };
    assert!(fireball.damage && fireball.in_area && !fireball.healing);
    assert_eq!(fireball.damage_types, [DamageType::Fire]);
    let EntryFacts::Monster(goblin) = facts("srd2014:monster/goblin") else {
        panic!("it is a creature");
    };
    assert_eq!(goblin.creature_type.as_deref(), Some("humanoid"));
    assert_eq!(goblin.size, Some(Size::Small));

    for entry in &catalog {
        match &entry.facts {
            EntryFacts::Monster(traits) => {
                assert!(traits.creature_type.is_some(), "{}", entry.id);
                assert!(traits.size.is_some(), "{}", entry.id);
            }
            EntryFacts::Subclass { class } => assert!(!class.is_empty(), "{}", entry.id),
            EntryFacts::Spell(_)
            | EntryFacts::Item(_)
            | EntryFacts::Subrace { .. }
            | EntryFacts::Plain => {}
        }
    }
    let with_area = catalog
        .iter()
        .filter(|entry| matches!(&entry.facts, EntryFacts::Spell(traits) if traits.in_area));
    assert!(with_area.count() > 70);
}

#[test]
fn spells_know_the_classes_that_can_learn_them() {
    let source = shipped();
    let spells = source.spells().expect("the spells");
    let count = |class: &str| {
        let on_list = spells
            .iter()
            .filter(|spell| spell.data.classes.iter().any(|name| name == class));
        on_list.count()
    };

    assert_eq!(spells.len(), 319);
    assert!(spells.is_sorted_by(|left, right| left.name <= right.name));
    let classes = [
        "Bard", "Cleric", "Druid", "Paladin", "Ranger", "Sorcerer", "Warlock", "Wizard",
    ];
    assert_eq!(classes.map(count), [112, 104, 103, 31, 37, 120, 64, 204]);
    let on = |name: &str| {
        let spell = spells.iter().find(|spell| spell.name == name);
        spell.expect("a spell of the rules").data.classes.clone()
    };
    assert_eq!(
        on("Cure Wounds"),
        ["Bard", "Cleric", "Druid", "Paladin", "Ranger"]
    );
    assert_eq!(on("Fireball"), ["Sorcerer", "Wizard"], "not the Fiend's");
    let known: Vec<&str> = spells.iter().map(|spell| spell.name.as_str()).collect();
    for subclass in [
        "life-domain",
        "oath-of-devotion",
        "circle-of-the-land",
        "the-fiend",
    ] {
        let data = subclass_payload(&source, &format!("srd2014:subclass/{subclass}"));
        let names = data.spells.iter().flat_map(|spells| &spells.spells);
        let names: Vec<_> = names.chain(&data.spell_list).collect();
        assert!(names.len() >= 10, "{subclass}");
        for name in names {
            assert!(known.contains(&name.as_str()), "{subclass}: {name}");
        }
    }
}

#[test]
fn only_the_wizard_has_a_spellbook_and_the_bard_borrows_spells() {
    let source = shipped();
    let book = |class: &str| {
        let casting = class_payload(&source, &format!("srd2014:class/{class}")).spellcasting;
        casting.expect("it casts").spellbook
    };
    let wizard = book("wizard");
    assert_eq!(
        (wizard.len(), wizard[0], wizard[1], wizard[19]),
        (20, 6, 8, 44)
    );
    assert!(book("cleric").is_empty() && book("sorcerer").is_empty());

    let kinds = |choices: Vec<ClassChoice>| {
        let kinds = choices
            .into_iter()
            .map(|choice| (choice.kind, choice.count_at(10)));
        kinds.collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(class_payload(&source, "srd2014:class/bard").choices),
        [
            (ClassChoiceKind::Expertise, 4),
            (ClassChoiceKind::AnyClass, 2)
        ]
    );
    assert_eq!(
        kinds(subclass_payload(&source, "srd2014:subclass/college-of-lore").choices),
        [
            (ClassChoiceKind::Skill, 3),
            (ClassChoiceKind::Spell, 2),
            (ClassChoiceKind::AnyClass, 2)
        ]
    );
}

#[test]
fn every_pack_holds_items_that_are_known() {
    let items = shipped().items().expect("the source works");
    let packs: Vec<_> = items
        .iter()
        .filter(|item| item.is_any("equipment pack"))
        .collect();
    assert_eq!(packs.len(), 7);

    let mut unknown = Vec::new();
    for pack in packs {
        assert!(pack.facts.contents.len() > 5, "{}", pack.name);
        for supply in &pack.facts.contents {
            if item_named(&items, &supply.name).is_none() {
                unknown.push(supply.name.as_str());
            }
        }
    }
    // The gear table of the source has no entry for these.
    assert_eq!(
        unknown,
        [
            "10 feet of string",
            "Alms box",
            "Block of incense",
            "Censer",
            "Vestments",
            "Little bag of sand",
            "Small knife",
        ]
    );
}

#[test]
fn a_group_finds_its_items() {
    let items = shipped().items().expect("the source works");
    let count = |group| items.iter().filter(|item| item.is_any(group)).count();

    for (group, expected) in [
        ("simple weapon", 14),
        ("simple melee weapon", 10),
        ("martial weapon", 23),
        ("martial melee weapon", 18),
        ("musical instrument", 10),
        ("artisan's tools", 17),
        ("holy symbol", 3),
        ("arcane focus", 5),
        ("druidic focus", 4),
        ("light armor", 3),
    ] {
        assert_eq!(count(group), expected, "{group}");
    }
}

#[test]
fn the_shipped_gear_has_a_price_and_a_weight() {
    let source = shipped();
    let rope = item(&source, "srd2014:item/rope-hempen-50-feet");

    assert_eq!(rope.kind, ItemKind::Gear);
    assert_eq!(rope.weight_oz, Some(160));
    assert_eq!(rope.value.map(|value| value.gp), Some(1));
    assert!(rope.description.contains("2 hit points"));
}

/// Every line of starting equipment that a class or background offers.
fn equipment(source: &IndexedSources) -> Vec<(String, Vec<EquipmentLine>)> {
    let mut found = Vec::new();
    for kind in [ContentKind::Class, ContentKind::Background] {
        for summary in source.list(kind).expect("the source works") {
            let entry = source.get(&summary.id).expect("a lookup").expect("it is");
            let lines = match entry.data {
                ContentData::Class(data) => data.equipment,
                ContentData::Background(data) => data.equipment,
                other => panic!("{} has data, got {other:?}", summary.name),
            };
            found.push((summary.name, lines));
        }
    }
    found
}

#[test]
fn every_class_starts_with_equipment_that_is_known() {
    let source = shipped();
    let items = source.items().expect("the source works");
    let lines = equipment(&source);
    assert_eq!(lines.len(), 13);

    let mut unknown = Vec::new();
    for (name, lines) in &lines {
        assert!(lines.len() >= 2, "{name} has {} lines", lines.len());
        for supply in lines
            .iter()
            .flat_map(|line| &line.options)
            .flat_map(|option| &option.items)
        {
            let known = if supply.any {
                items.iter().any(|item| item.is_any(&supply.name))
            } else {
                item_named(&items, &supply.name).is_some()
            };
            if !known {
                unknown.push(supply.name.as_str());
            }
        }
    }
    assert_eq!(unknown, ["Prayer wheel", "Stick of incense", "Vestments"]);
}

#[test]
fn every_class_says_what_it_is_trained_in() {
    let source = shipped();
    let training = |name: &str| class_payload(&source, name).training;

    for class in source.list(ContentKind::Class).expect("the source works") {
        let training = class_payload(&source, &class.id.to_string()).training;
        assert!(!training.weapons.is_empty(), "{}", class.name);
    }
    let monk = training("srd2014:class/monk");
    assert_eq!(
        monk.choices[0].from,
        ["artisan's tools", "musical instrument"]
    );
    assert_eq!(training("srd2014:class/rogue").languages, ["Thieves' Cant"]);
    let life = subclass_payload(&source, "srd2014:subclass/life-domain");
    assert_eq!(life.training.armor, ["heavy armor"]);
    let dragon = subclass_payload(&source, "srd2014:subclass/draconic-bloodline");
    assert_eq!(dragon.hit_points, 1);
}

#[test]
fn every_race_has_scores_languages_and_traits_with_a_text() {
    let source = shipped();
    let races = source.list(ContentKind::Race).expect("the source works");
    assert_eq!(races.len(), 13);

    for summary in &races {
        let entry = source.get(&summary.id).expect("a lookup").expect("it is");
        let ContentData::Race(race) = entry.data else {
            panic!("{} has data", summary.name);
        };
        assert!(!race.abilities.is_empty(), "{}", summary.name);
        for name in &race.traits {
            let heading = format!("### {name}\n");
            assert!(entry.description.contains(&heading), "{name}");
        }
        match &race.of {
            Some(parent) => assert!(races.iter().any(|race| race.name == *parent)),
            None => {
                assert!(race.size.is_some() && race.speed_ft.is_some());
                assert_eq!(race.training.languages[0], "Common", "{}", summary.name);
            }
        }
    }
}

#[test]
fn a_magic_weapon_or_armor_can_do_what_its_base_can() {
    let source = shipped();
    let weapon = |id: &str| match item(&source, id).properties {
        Some(ItemProperties::Weapon(weapon)) => weapon,
        other => panic!("{id} is no weapon: {other:?}"),
    };

    let plain = weapon("srd2014:item/longsword");
    for (id, bonus) in [
        ("srd2014:item/longsword-1", 1),
        ("srd2014:item/longsword-3", 3),
        ("srd2014:item/holy-avenger-longsword", 3),
        ("srd2014:item/vicious-weapon-longsword", 0),
    ] {
        let mut expected = plain.clone();
        expected.bonus = bonus;
        assert_eq!(weapon(id), expected, "{id}");
    }

    let Some(ItemProperties::Armor(mithral)) =
        item(&source, "srd2014:item/mithral-armor-chain-mail").properties
    else {
        panic!("mithral armor is an armor");
    };
    assert_eq!(mithral.base_ac, 16);
    assert!(!mithral.stealth_disadvantage);
    assert_eq!(mithral.strength_requirement, None);
}

#[test]
fn the_snapshot_has_every_chapter_of_the_rules() {
    let source = shipped();
    for chapter in [
        "actions-in-combat",
        "attacking",
        "cover",
        "damage-and-healing",
        "movement-and-position",
        "resting",
        "underwater-combat",
    ] {
        let id = RefId::parse(&format!("srd2014:rule/{chapter}")).expect("a literal reference");
        let entry = source.get(&id).expect("the source works");
        let entry = entry.unwrap_or_else(|| panic!("{chapter} is missing"));
        assert!(entry.description.len() > 500, "{chapter}");
    }
}

/// Every entry of one kind.
fn all_of(source: &IndexedSources, kind: ContentKind) -> Vec<ContentEntry> {
    let list = source.list(kind).expect("the source lists");
    list.iter()
        .map(|summary| {
            let entry = source.get(&summary.id).expect("a lookup");
            entry.expect("a listed entry is there")
        })
        .collect()
}

fn unarmed(kind: EntityKind) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(10, 10);
    builder
        .build_entity(kind, EntityId::new(), "Tester", PlayerId::new())
        .expect("the sheet builds")
}

/// What `sheet` has with the entries it refers to.
fn derived(sheet: &StatblockEntity, entries: &[&ContentEntry]) -> DerivedSheet {
    let entries = entries.iter();
    let content = entries.map(|entry| (entry.id.clone(), (*entry).clone()));
    let context = RulesContext {
        now: CampaignTime::from_seconds(0),
        content: &content.collect(),
    };
    derive(sheet, &context)
}

/// The defences of a sheet as `kind: text`.
fn defences(sheet: &DerivedSheet) -> String {
    let lines = sheet.defences.iter();
    let lines = lines.map(|line| format!("{:?}: {}", line.kind, line.text));
    lines.collect::<Vec<_>>().join("; ")
}

#[test]
fn worn_items_give_the_defences_in_their_text() {
    let source = shipped();
    let mut found = BTreeMap::new();
    for item in all_of(&source, ContentKind::Item) {
        let mut wearer = unarmed(EntityKind::Pc);
        wearer.body.inventory.push(InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Ref(ContentRef {
                id: item.id.clone(),
                name: item.name.clone(),
            }),
            qty: 1,
            state: ItemState::Equipped,
            attuned: true,
            notes: "fire".to_owned(),
            unidentified: None,
            shot: 0,
        });
        let given = defences(&derived(&wearer, &[&item]));
        if !given.is_empty() {
            let name = item.name.split(" (").next().unwrap_or_default();
            found.insert(name.to_owned(), given);
        }
    }

    // "fire" is what the notes choose where the text leaves the type open.
    let expected = [
        ("Armor of Invulnerability", "Resistance: nonmagical damage"),
        ("Armor of Resistance", "Resistance: fire"),
        ("Armor of Vulnerability", "Resistance: fire"),
        ("Boots of the Winterlands", "Resistance: cold"),
        ("Brooch of Shielding", "Resistance: force"),
        ("Cloak of Arachnida", "Resistance: poison"),
        ("Dragon Scale Mail", "Resistance: fire"),
        ("Frost Brand", "Resistance: fire"),
        ("Periapt of Health", "Condition: disease"),
        (
            "Periapt of Proof against Poison",
            "Condition: poisoned; Immunity: poison",
        ),
        ("Ring of Resistance", "Resistance: fire"),
        ("Ring of Warmth", "Resistance: cold"),
        ("Staff of Fire", "Resistance: fire"),
        ("Staff of Frost", "Resistance: cold"),
    ];
    let expected = expected.map(|(name, given)| (name.to_owned(), given.to_owned()));
    assert_eq!(found, BTreeMap::from(expected));
}

#[test]
fn features_give_the_defences_in_their_text() {
    let source = shipped();
    let mut found = Vec::new();
    for kind in [ContentKind::Race, ContentKind::Class, ContentKind::Subclass] {
        for entry in all_of(&source, kind) {
            let names: Vec<String> = match &entry.data {
                ContentData::Race(race) => race.traits.clone(),
                ContentData::Class(ClassData { features, .. })
                | ContentData::Subclass(SubclassData { features, .. }) => features
                    .iter()
                    .map(|feature| feature.name.clone())
                    .collect(),
                other => panic!("{} is {other:?}", entry.name),
            };
            let mut sheet = unarmed(EntityKind::Pc);
            sheet.body.features = names
                .into_iter()
                .map(|name| FeatureEntry {
                    id: FeatureEntryId::new(),
                    category: FeatureCategory::Class,
                    name: if name == "Draconic Ancestry" {
                        "Draconic Ancestry: Silver (cold)".to_owned()
                    } else {
                        name
                    },
                    reference: Some(entry.id.clone()),
                    text: None,
                    resource_id: None,
                    modifiers: Vec::new(),
                    ext: Ext::default(),
                })
                .collect();
            for line in derived(&sheet, &[&entry]).defences {
                let label = line.label.expect("a feature gave it");
                found.push(format!("{label} | {:?}: {}", line.kind, line.text));
            }
        }
    }

    found.sort();
    let expected = [
        "Damage Resistance | Resistance: cold",
        "Divine Health | Condition: disease",
        "Dwarven Resilience | Resistance: poison",
        "Hellish Resistance | Resistance: fire",
        "Nature's Ward | Condition: disease, poisoned",
        "Nature's Ward | Immunity: poison",
        "Purity of Body | Condition: disease, poisoned",
        "Purity of Body | Immunity: poison",
    ];
    assert_eq!(found, expected);
}

#[test]
fn every_shipped_monster_defence_reads_but_for_two() {
    let source = shipped();
    let mut unread = Vec::new();
    let mut defended = 0;
    let mut magical = 0;
    for entry in all_of(&source, ContentKind::Monster) {
        let ContentData::Monster(monster) = &entry.data else {
            panic!("{} is a monster", entry.name);
        };
        defended += usize::from(!monster.defences.is_empty());
        let mut attacks = monster.attacks.iter();
        magical += usize::from(attacks.any(|attack| attack.damage.ends_with(" (magical)")));
        let mut sheet = unarmed(EntityKind::Monster);
        sheet.body.defences = monster.defences.clone();
        for line in derived(&sheet, &[]).defences {
            let texts = line.unread().into_iter();
            unread.extend(texts.map(|text| format!("{}: {text}", entry.name)));
        }
    }

    unread.sort();
    let expected = [
        "Archmage: damage from spells",
        "Rakshasa: piercing from magic weapons wielded by good creatures",
    ];
    assert_eq!(unread, expected);
    assert_eq!((defended, magical), (160, 16));
}

#[test]
fn magic_weapons_are_magical_and_others_are_not() {
    let source = shipped();
    let mut wrong = Vec::new();
    for item in all_of(&source, ContentKind::Item) {
        let ContentData::Item(InlineItem {
            properties: Some(ItemProperties::Weapon(_)),
            ..
        }) = &item.data
        else {
            continue;
        };
        let mut sheet = unarmed(EntityKind::Pc);
        sheet.body.inventory.push(InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Ref(ContentRef {
                id: item.id.clone(),
                name: item.name.clone(),
            }),
            qty: 1,
            state: ItemState::Equipped,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        });
        for attack in derived(&sheet, &[&item]).attacks {
            let magical = attack.qualities.contains(&AttackQuality::Magical);
            let ordinary = item.item.group.ends_with(" weapon");
            if magical == ordinary {
                wrong.push(format!("{} {magical} {}", item.name, item.item.group));
            }
        }
    }

    assert!(wrong.is_empty(), "{wrong:#?}");
}
