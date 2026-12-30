use localtt_core::types::{Namespace, RefId};
use localtt_engine::content::{
    ContentData,
    ContentEntry,
    MonsterAttack,
    ReferenceSource as _,
    TrainingKind,
};
use tempfile::TempDir;

use super::*;
use crate::reference::{HandPack, IndexedSources};

/// The draft of a text, and the entry that it becomes in a pack.
fn kept(kind: ContentKind, text: &str) -> (String, ContentEntry) {
    let file = draft(kind, text).expect("packs have this kind");
    let dir = TempDir::new().expect("a temporary directory");
    let namespace = Namespace::parse("pack.home").expect("a literal namespace");
    let folder = dir.path().join("pack.home");
    let id = HandPack::new(&folder, &namespace)
        .write(kind, &file, None)
        .unwrap_or_else(|error| panic!("{error}\n{file}"));
    let loaded = IndexedSources::layered(&dir.path().join("none"), dir.path());
    let entry = loaded.source.get(&id).expect("the source works");
    (file, entry.expect("the entry is there"))
}

const IMP: &str = "\
Tiny Fiend, Lawful Evil
AC 13 Initiative +3 (13)
HP 21 (6d4 + 6)
Speed 20 ft., Fly 40 ft.
MOD SAVE MOD SAVE MOD SAVE
STR 6 \u{2212}2 \u{2212}2 DEX 17 +3 +3 CON 13 +1 +1
INT 11 +0 +0 WIS 12 +1 +1 CHA 14 +2 +2
Resistances Cold
CR 1/2 (XP 100; PB +2)
Traits
Magic Resistance. The imp has Advantage on saves.
Actions
Sting. Melee Attack Roll: +5, reach 5 ft. Hit: 6 (1d6 + 3) Piercing damage plus 7 (2d6) Poison damage.";

#[test]
fn a_stat_block_becomes_a_creature() {
    let (file, entry) = kept(ContentKind::Monster, &format!("SOOT IMP\n{IMP}"));

    assert!(
        file.starts_with(
            "+++\nname = \"Soot Imp\"\nac = 13\nhp = 21\ncr = \"1/2\"\nabilities = { str = 6, dex = \
             17, con = 13, int = 11, wis = 12, cha = 14 }\n+++\n\n*Tiny Fiend, Lawful Evil*\n\n**AC** 13"
        ),
        "{file}"
    );
    assert!(!file.contains("STR") && !file.contains("MOD"), "{file}");
    assert!(
        file.contains("### Traits\n\n**Magic Resistance.** The imp"),
        "{file}"
    );
    let ContentData::Monster(imp) = entry.data else {
        panic!("a creature with data");
    };
    assert_eq!(
        imp.attacks,
        [MonsterAttack {
            name: "Sting".to_owned(),
            bonus: 5,
            damage: "1d6 + 3 piercing plus 2d6 poison".to_owned(),
        }]
    );
}

#[test]
fn the_scores_are_found_in_every_form() {
    let row = "STR DEX CON INT WIS CHA\n1 (-5) 2 (-4) 3 (-4) 4 (-3) 5 (-3) 6 (-2)";
    let column = "Str\n1 (-5)\nDex\n2 (-4)\nCon\n3 (-4)\nInt\n4 (-3)\nWis\n5 (-3)\nCha\n6 (-2)";
    for form in [row, column] {
        let text = format!("Rat\nTiny beast\nArmor Class 9\nHit Points 1\n{form}\nSenses none");
        let (file, _) = kept(ContentKind::Monster, &text);
        assert!(
            file.contains("{ str = 1, dex = 2, con = 3, int = 4, wis = 5, cha = 6 }"),
            "{file}"
        );
        assert!(
            file.contains("**Hit Points** 1\n\n**Senses** none\n"),
            "{file}"
        );
    }
    for form in [
        "STR DEX CON",
        "STR DEX CON INT WIS CHA\nnothing",
        "Str 1 Dex two",
        "Str 1 of 2",
    ] {
        let file = draft(ContentKind::Monster, &format!("Rat\nTiny beast\n{form}"));
        assert!(file.expect("a draft").contains("# abilities"), "{form}");
    }
}

#[test]
fn a_spell_of_either_edition_reads() {
    let (file, entry) = kept(
        ContentKind::Spell,
        "Cinder Coat\nLevel 2 Abjuration (Druid, Ranger)\nCasting Time: Action or Ritual\n\
         Range: Self\nComponents: V, S, M (soot worth 5+ GP, which the spell\nconsumes)\n\
         Duration: Concentration, up to 10 minutes\nSoot covers you.\n\
         Using a Higher-Level Spell Slot. It is thicker.",
    );

    assert!(
        file.starts_with(
            "+++\nname = \"Cinder Coat\"\nlevel = 2\nschool = \"Abjuration\"\nclasses = [\"Druid\", \
             \"Ranger\"]\nritual = true\ncasting_time = \"Action\"\nrange = \"Self\"\n"
        ),
        "{file}"
    );
    let ContentData::Spell(spell) = entry.data else {
        panic!("a spell with data");
    };
    assert!(spell.concentration && spell.ritual);
    let material = spell.components.and_then(|parts| parts.material);
    let material = material.expect("a material");
    assert_eq!((material.price_gp, material.consumed), (Some(5), true));
    assert_eq!(spell.higher_levels.as_deref(), Some("It is thicker."));

    let file = draft(
        ContentKind::Spell,
        "Spark\nA line that says nothing.\nCasting Time: 1 action\n\nIt sparks.\n\
         Spell Lists. Bard, Wizard",
    );
    let file = file.expect("a draft");
    assert!(file.contains("# level = 1\n# school"), "{file}");
    assert!(file.contains("classes = [\"Bard\", \"Wizard\"]"), "{file}");
    assert!(
        file.ends_with("+++\n\nA line that says nothing.\n\nIt sparks.\n"),
        "{file}"
    );
    let ritual = draft(
        ContentKind::Spell,
        "Hum\n1st-level divination (ritual)\nClasses: Bard",
    );
    let ritual = ritual.expect("a draft");
    assert!(
        ritual.contains("level = 1\nschool = \"Divination\"\nclasses = [\"Bard\"]\nritual = true")
    );
}

#[test]
fn a_race_has_its_traits_under_headings() {
    let (file, entry) = kept(
        ContentKind::Race,
        "Ashling Traits\nAbility Score Increase. Your Dexterity score increases by 2, and one other \
         ability score of your choice increases by 1.\nSize. Ashlings are thin. Your size is Small.\n\
         Speed. Your base walking speed is 25 feet.\nDarkvision. You see in the dark within 60 feet.\n\
         Toughness. Your hit point maximum increases by 1, and it increases by 1 every time you gain \
         a level.\nCraft. You gain proficiency in two skills of your choice.\nLanguages. You can \
         speak, read, and write Common and one extra language of your choice.",
    );

    let ContentData::Race(race) = entry.data else {
        panic!("a race with data");
    };
    assert_eq!(entry.name, "Ashling");
    assert_eq!((race.abilities.len(), race.free_abilities), (1, 1));
    assert_eq!(
        (race.speed_ft, &*race.senses),
        (Some(25), "darkvision 60 ft.")
    );
    assert!(file.contains("size = \"small\""), "{file}");
    assert_eq!(race.traits, ["Darkvision", "Toughness", "Craft"]);
    assert_eq!(race.hit_points, 1);
    assert_eq!(race.training.languages, ["Common"]);
    assert_eq!(race.training.choices[0].kind, TrainingKind::Language);
    assert_eq!(
        race.training.skill_choice.map(|choice| choice.choose),
        Some(2)
    );
    assert!(file.contains("### Craft\n\nYou gain"), "{file}");

    let every = draft(
        ContentKind::Race,
        "Folk\nAbility Score Increase. Your ability scores each increase by 1.",
    );
    assert!(every.expect("a draft").contains("wis = 1"));
}

#[test]
fn a_background_has_its_kit_and_feature() {
    let (_, entry) = kept(
        ContentKind::Background,
        "Ash Sweeper\nYou swept chimneys as a child.\nSkill Proficiencies: Acrobatics, Stealth\n\
         Tool Proficiencies: One type of artisan\u{2019}s tools\nLanguages: Two of your choice\n\
         Equipment: A mace or a club, two brooms, any musical instrument, and a pouch containing 10 \
         gp\nFeature: Over the Roofs\nYou know the way.",
    );

    let ContentData::Background(sweeper) = entry.data else {
        panic!("a background with data");
    };
    assert_eq!(
        (&*sweeper.feature, sweeper.coins.gp),
        ("Over the Roofs", 10)
    );
    assert_eq!(sweeper.training.skills.len(), 2);
    let choices = sweeper.training.choices.iter();
    let choices: Vec<_> = choices.map(|choice| (choice.kind, choice.choose)).collect();
    assert!(choices.contains(&(TrainingKind::Tool, 1)), "{choices:?}");
    assert!(
        choices.contains(&(TrainingKind::Language, 2)),
        "{choices:?}"
    );
    assert_eq!(sweeper.equipment[0].options.len(), 2);
    assert_eq!(sweeper.equipment[1].options[0].items[0].count, 2);
    assert_eq!(
        entry.description,
        "You swept chimneys as a child.\n\n### Over the Roofs\n\nYou know the way."
    );
}

#[test]
fn a_subclass_has_its_features_by_level() {
    let (file, entry) = kept(
        ContentKind::Subclass,
        "Path of Cinders\nBarbarians on this path carry a coal.\nCinder Spells\nBarbarian Level Spells\n\
         3rd burning hands, protection from fire\nEmber Heart\nStarting when you choose this path at \
         3rd level, you\ngain proficiency with heavy armor.\nAshen Stride\nAt 6th level, you walk \
         through fire.",
    );

    let ContentData::Subclass(path) = entry.data else {
        panic!("a subclass with data");
    };
    assert_eq!(path.class, "Barbarian");
    let features = path.features.iter();
    let features: Vec<_> = features.map(|one| (one.level, one.name.as_str())).collect();
    assert_eq!(features, [(3, "Ember Heart"), (6, "Ashen Stride")]);
    assert_eq!(
        path.spells[0].spells,
        ["Burning Hands", "Protection from Fire"]
    );
    assert_eq!(path.training.armor, ["heavy armor"]);
    assert!(!file.contains("### Cinder Spells"), "{file}");

    let later = "Order of Glass\n\nLevel 3: Clear Mind\nIt is clear.\n\nLevel 7: Shard Step\n\
                 As a Fighter, you step.\n\nYour hit point maximum increases by 1, and it increases by 1 \
                 again whenever you gain a level.";
    let (file, _) = kept(ContentKind::Subclass, later);
    assert!(file.contains("class = \"Fighter\""), "{file}");
    assert!(
        file.contains("3 = [\"Clear Mind\"]\n7 = [\"Shard Step\"]"),
        "{file}"
    );
    assert!(file.contains("### Shard Step\n"), "{file}");
}

#[test]
fn a_class_has_its_numbers_and_levels() {
    let (_, entry) = kept(
        ContentKind::Class,
        "WARDEN\nWardens guard the woods.\nHit Dice: 1d10 per warden level\nArmor: Light armor, shields\n\
         Weapons: Simple weapons\nTools: Herbalism kit\nSaving Throws: Strength, Wisdom\n\
         Skills: Choose two from Animal Handling, Athletics,\nand Survival\nRooted Stance\nYou stand \
         firm.\nGreen Grasp\nStarting at 2nd level, vines help you.",
    );

    let ContentData::Class(warden) = entry.data else {
        panic!("a class with data");
    };
    assert_eq!((entry.name.as_str(), warden.hit_die), ("Warden", 10));
    assert_eq!(warden.saves.len(), 2);
    let skills = warden.skills.expect("a choice");
    assert_eq!((skills.choose, skills.from.len()), (2, 3));
    assert_eq!(warden.training.armor, ["light armor", "shields"]);
    let levels: Vec<u8> = warden
        .features
        .iter()
        .map(|feature| feature.level)
        .collect();
    assert_eq!(levels, [1, 2]);
}

#[test]
fn an_item_shows_the_facts_its_kind_can_have() {
    let (file, entry) = kept(
        ContentKind::Item,
        "Cinder Blade\nWeapon (longsword), rare (requires attunement by a\nfighter)\nThis blade glows.\n\
         Weight: 3 lbs. Price: 15 gp",
    );

    assert!(
        file.contains("kind = \"weapon\"\nattunement = true\nweight = \"3 lb\"\ncost = \"15 gp\"")
    );
    assert!(file.contains("# [weapon]\n# category"), "{file}");
    assert!(
        entry
            .description
            .starts_with("*Weapon (longsword), rare (requires attunement by a fighter)*"),
        "{}",
        entry.description
    );
    for (line, kind) in [
        ("Armor (plate), rare", "kind = \"armor\""),
        ("Armor (shield), rare", "kind = \"shield\""),
        ("Ring, rare", "kind = \"wondrous\""),
        ("Adventuring gear", "kind = \"gear\""),
        ("It is made of clay.", "# kind = "),
    ] {
        let (file, _) = kept(ContentKind::Item, &format!("Thing\n{line}\nMore."));
        assert!(file.contains(kind), "{line}\n{file}");
        assert!(file.contains(line), "{file}");
    }
}

#[test]
fn a_feat_keeps_what_it_asks_for() {
    let (_, entry) = kept(
        ContentKind::Feat,
        "Ash Eater\nPrerequisite: Constitution 13\nYou eat ash.\n\u{2022} It feeds you.\n\u{2022} It warms you.",
    );

    assert_eq!(
        entry.description,
        "*Prerequisite: Constitution 13*\n\nYou eat ash.\n\n- It feeds you.\n- It warms you."
    );
}

#[test]
fn an_empty_text_gives_a_form_that_needs_only_a_name() {
    for kind in [
        ContentKind::Class,
        ContentKind::Race,
        ContentKind::Background,
        ContentKind::Feat,
        ContentKind::Spell,
        ContentKind::Item,
        ContentKind::Monster,
    ] {
        let (file, entry) = kept(kind, "Thing");
        assert_eq!(entry.name, "Thing", "{file}");
        let form = draft(kind, "").expect("packs have this kind");
        assert!(form.starts_with("+++\nname = \"\"\n"), "{form}");
    }
    let file = "\n+++\nname = \"Thing\"\n+++\n";
    assert_eq!(draft(ContentKind::Spell, file).as_deref(), Some(file));
    assert_eq!(draft(ContentKind::Rule, "Thing"), None);
}

#[test]
fn every_example_in_a_form_is_right() {
    for kind in [
        ContentKind::Race,
        ContentKind::Background,
        ContentKind::Spell,
        ContentKind::Item,
        ContentKind::Monster,
        ContentKind::Class,
        ContentKind::Subclass,
    ] {
        let form = draft(kind, "Thing").expect("packs have this kind");
        let filled = form
            .replace("\n# ", "\n")
            .replace("class = \"\"", "class = \"Bard\"");
        let dir = TempDir::new().expect("a temporary directory");
        let namespace = Namespace::parse("pack.home").expect("a literal namespace");
        let written = HandPack::new(dir.path(), &namespace).write(kind, &filled, None);
        let id = written.unwrap_or_else(|error| panic!("{error}\n{filled}"));
        let expected = format!("pack.home:{}/thing", kind.as_str());
        assert_eq!(Ok(id), RefId::parse(&expected));
    }
}
