//! Packs written by hand, loaded from disk over the shipped SRD.

use std::{fs, path::Path};

use localtt_adapter::reference::{
    IndexedSources,
    LayeredSources,
    PackSelection,
    SHIPPED_DATA_ROOT,
};
use localtt_core::types::{
    Ability,
    ArmorProperties,
    CasterProgression,
    Coins,
    Condition,
    DamageType,
    Formula,
    InlineItem,
    ItemKind,
    ItemProperties,
    ModifierOp,
    PackKind,
    PackOrigin,
    PublicationDate,
    RefId,
    RulesEdition,
    ShieldProperties,
    WeaponCategory,
    WeaponTag,
};
use localtt_engine::content::{
    ClassChoiceKind,
    ClassFeatureKind,
    ContentData,
    ContentEntry,
    ContentKind,
    ReferenceSource,
    SearchQuery,
    SpellAttack,
    TrainingKind,
};
use tempfile::TempDir;

const SRD_RING: &str = "srd2014:item/ring-of-protection";

fn id(raw: &str) -> RefId {
    RefId::parse(raw).expect("a literal id")
}

fn load(user: &Path) -> LayeredSources {
    IndexedSources::layered(Path::new(SHIPPED_DATA_ROOT), user)
}

/// Writes `files` (path, text) under a fresh user root.
fn user_root(files: &[(&str, &str)]) -> TempDir {
    let root = TempDir::new().expect("a temp dir");
    for (path, text) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the folders");
        fs::write(path, text).expect("the file");
    }
    root
}

fn get(source: &IndexedSources, raw: &str) -> Option<ContentEntry> {
    source.get(&id(raw)).expect("a lookup")
}

fn item(source: &IndexedSources, raw: &str) -> InlineItem {
    match get(source, raw).expect("the entry").data {
        ContentData::Item(item) => item,
        other => panic!("an item, got {other:?}"),
    }
}

fn hits(source: &IndexedSources, text: &str) -> Vec<String> {
    source
        .search(&SearchQuery {
            text,
            kinds: &[],
            limit: 50,
        })
        .expect("a search")
        .into_iter()
        .map(|hit| hit.id.to_string())
        .collect()
}

/// The one message about a pack with this single item file.
fn fault(facts: &str) -> String {
    let text = format!("+++\nname = \"Thing\"\n{facts}\n+++\n");
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        ("pack.home/items/thing.md", &text),
        ("pack.home/items/good.md", "+++\nname = \"Good\"\n+++\n"),
    ]);
    let loaded = load(root.path());
    assert_eq!(loaded.skipped.len(), 1, "{facts}: {:?}", loaded.skipped);
    assert!(loaded.skipped[0].path.ends_with("items/thing.md"));
    assert!(
        get(&loaded.source, "pack.home:item/good").is_some(),
        "the rest of the pack loads"
    );
    loaded.skipped[0].fault.to_string()
}

#[test]
fn the_example_pack_loads_and_replaces_the_srd_ring() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");

    let LayeredSources {
        source,
        skipped,
        notes,
        ..
    } = load(&examples);

    assert!(
        skipped.is_empty() && notes.is_empty(),
        "{skipped:?} {notes:?}"
    );
    let ContentData::Class(class) = get(&source, "pack.home:class/gunslinger")
        .expect("the class")
        .data
    else {
        panic!("a class with data");
    };
    assert_eq!(class.hit_die, 10);
    assert_eq!(class.saves, [Ability::Dexterity, Ability::Charisma]);
    let skills = class.skills.expect("it chooses skills");
    assert_eq!((skills.choose, skills.from.len()), (2, 4));
    let features: Vec<_> = class
        .features
        .iter()
        .map(|feature| (feature.level, feature.name.as_str(), feature.kind))
        .collect();
    assert_eq!(
        features,
        [
            (1, "Quick Draw", ClassFeatureKind::Feature),
            (2, "Trick Shot", ClassFeatureKind::Feature),
            (2, "Shooting Stance", ClassFeatureKind::Feature),
            (3, "Gun Order", ClassFeatureKind::Subclass),
            (
                4,
                "Ability Score Improvement",
                ClassFeatureKind::AbilityScores
            ),
            (7, "Gun Order feature", ClassFeatureKind::Subclass),
        ]
    );
    let [stance] = class.choices.as_slice() else {
        panic!("one choice, got {:?}", class.choices);
    };
    assert_eq!(stance.feature, "Shooting Stance");
    assert_eq!(stance.kind, ClassChoiceKind::Option);
    assert_eq!(
        [1, 2, 9, 10].map(|level| stance.count_at(level)),
        [0, 1, 1, 2]
    );
    let options: Vec<_> = stance
        .from
        .iter()
        .map(|option| (option.name.as_str(), option.level, option.needs.as_deref()))
        .collect();
    assert_eq!(
        options,
        [
            ("Hip Fire", None, None),
            ("Long Watch", Some(10), Some("a rifle"))
        ]
    );
    let multiclass = class.multiclass.expect("it can be a second class");
    assert_eq!(multiclass.requires.len(), 1);
    assert_eq!(multiclass.requires[0].any_of, [Ability::Dexterity]);
    assert_eq!(multiclass.requires[0].minimum, 13);
    assert_eq!(multiclass.weapons, ["firearms"]);
    assert_eq!(class.training.tools, ["tinker's tools"]);
    assert_eq!(class.equipment.len(), 3);
    assert_eq!(class.equipment[0].options[0].items[1].count, 20);
    let casting = class.spellcasting.expect("it casts");
    assert!(casting.cantrips.is_empty());
    assert_eq!(casting.spells[..5], [0, 2, 3, 3, 4]);
    assert_eq!(casting.spells.len(), 20);
    assert_eq!(casting.progression, CasterProgression::Half);

    let ContentData::Subclass(order) = get(&source, "pack.home:subclass/deadeye")
        .expect("the subclass")
        .data
    else {
        panic!("a subclass with data");
    };
    assert_eq!(order.class, "Gunslinger");
    assert_eq!(order.hit_points, 1);
    let gained: Vec<_> = order
        .features
        .iter()
        .map(|feature| (feature.level, feature.name.as_str()))
        .collect();
    assert_eq!(gained, [(3, "Steady Aim"), (7, "Ricochet")]);
    assert_eq!(order.spells.len(), 1);
    assert_eq!(order.spells[0].level, 3);
    assert_eq!(order.spells[0].spells, ["True Strike"]);

    let extra = get(&source, SRD_RING).expect("the ring").ext;
    let look = extra
        .values()
        .find_map(|facts| facts.get("unidentified"))
        .expect("the suggested look");
    assert_eq!(look["name"], "Plain silver ring");

    let dagger = item(&source, "pack.home:item/frost-dagger");
    let Some(ItemProperties::Weapon(weapon)) = dagger.properties else {
        panic!("a weapon, got {:?}", dagger.properties);
    };
    assert_eq!(weapon.bonus, 1);

    let ring = item(&source, SRD_RING);
    assert!(ring.requires_attunement);
    assert_eq!(ring.modifiers.len(), 2);
    assert_eq!(
        ring.modifiers[0].op,
        ModifierOp::Add {
            value: Formula::Const(1)
        }
    );
    assert_eq!(
        ring.modifiers[0].when,
        Some(Condition::All {
            of: vec![Condition::Attuned, Condition::Equipped]
        })
    );
    assert_eq!(
        hits(&source, "ring of protection"),
        // The chapter mentions the ring; the ring of the rules is replaced.
        [
            "pack.home:item/ring-of-protection",
            "srd2014:rule/magic-items"
        ]
    );
}

#[test]
fn a_pack_can_bring_races_backgrounds_and_feats() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");
    let source = load(&examples).source;

    let ContentData::Race(race) = get(&source, "pack.home:race/ridge-dwarf")
        .expect("the race")
        .data
    else {
        panic!("a race with data");
    };
    assert_eq!(race.of.as_deref(), Some("Dwarf"));
    assert_eq!(race.abilities.get(&Ability::Dexterity), Some(&1));
    assert_eq!(race.hit_points, 1);
    assert_eq!(race.traits, ["Sure Footing", "Clan Mark"]);
    assert_eq!(race.options[0].from, ["Eagle", "Goat"]);
    assert_eq!(race.cantrips[0].class.as_deref(), Some("Druid"));
    assert_eq!(race.training.weapons, ["slings"]);
    assert_eq!(race.training.choices[0].kind, TrainingKind::Language);
    assert_eq!(race.training.choices[0].choose, 1);

    let ContentData::Background(background) = get(&source, "pack.home:background/ferry-keeper")
        .expect("the background")
        .data
    else {
        panic!("a background with data");
    };
    assert_eq!(background.feature, "Known at Every Landing");
    assert_eq!(background.coins.gp, 12);
    assert_eq!(background.training.skills.len(), 2);
    assert_eq!(background.characteristics.flaws.len(), 1);
    let [fixed, choice] = &background.equipment[..] else {
        panic!("two lines, got {:?}", background.equipment);
    };
    let items = &fixed.options[0].items;
    assert_eq!(items.len(), 3);
    assert_eq!((items[2].name.as_str(), items[2].count), ("sacks", 2));
    assert_eq!(choice.options.len(), 2);
    assert!(choice.options[1].items[0].any);

    let feat = get(&source, "pack.home:feat/steady-hands").expect("the feat");
    assert_eq!(feat.data, ContentData::Text);
    assert_eq!(feat.name, "Steady Hands");
}

#[test]
fn a_mistake_in_a_race_or_background_is_reported() {
    for (file, facts, expected) in [
        ("races/a.md", "abilities = { luck = 1 }", "luck"),
        ("races/a.md", "choices = { Mark = [] }", "Mark"),
        (
            "races/a.md",
            "cantrips = [{ ability = \"wis\" }]",
            "cantrips",
        ),
        ("races/a.md", "size = \"roomy\"", "roomy"),
        ("backgrounds/a.md", "coins = \"rich\"", "coins"),
        ("backgrounds/a.md", "equipment = [[]]", "no options"),
        (
            "backgrounds/a.md",
            "equipment = [[\"0 sacks\"]]",
            "equipment",
        ),
        ("backgrounds/a.md", "training = { luck = 1 }", "luck"),
        ("feats/a.md", "level = 4", "level"),
    ] {
        let text = format!("+++\nname = \"Thing\"\n{facts}\n+++\n");
        let path = format!("pack.home/{file}");
        let root = user_root(&[("pack.home/pack.toml", "name = \"Home\"\n"), (&path, &text)]);
        let skipped = load(root.path()).skipped;
        assert_eq!(skipped.len(), 1, "{facts}");
        let message = skipped[0].fault.to_string();
        assert!(message.contains(expected), "{facts}: {message}");
    }
}

#[test]
fn an_item_can_belong_to_a_group_and_hold_others() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");
    let items = load(&examples).source.items().expect("the source works");
    let named = |name: &str| {
        items
            .iter()
            .find(|item| item.name == name)
            .unwrap_or_else(|| panic!("{name} is an item"))
    };

    let kit = named("Tinker's Travel Kit");
    assert!(kit.is_any("artisan's tools"));
    let contents: Vec<_> = kit
        .facts
        .contents
        .iter()
        .map(|supply| (supply.count, supply.name.as_str(), supply.any))
        .collect();
    assert_eq!(
        contents,
        [
            (1, "tinker's tools", false),
            (10, "iron spikes", false),
            (1, "sack", false),
        ]
    );
    assert!(
        !named("Frost Dagger").is_any("simple weapon"),
        "it is magic"
    );
    // The pack's ring stands in for the one of the SRD.
    let rings = items
        .iter()
        .filter(|item| item.name == "Ring of Protection");
    assert_eq!(rings.count(), 1);
}

#[test]
fn a_weapon_reads_its_measures_and_table() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/items/pistol.md",
            "+++\r\nname = \"Pistol\"\r\nweight = \"1/2 lb\"\r\ncost = \"50 gp\"\r\n\
             [weapon]\r\ncategory = \"martial\"\r\ndamage = \"1d10\"\r\ntype = \"piercing\"\r\nrange = [30, 90]\r\n\
             tags = [\"light\", \"loading\"]\r\n+++\r\nLoud.\r\n",
        ),
    ]);
    let loaded = load(root.path());
    assert!(loaded.skipped.is_empty(), "{:?}", loaded.skipped);

    let pistol = item(&loaded.source, "pack.home:item/pistol");

    assert_eq!(pistol.kind, ItemKind::Weapon);
    assert_eq!(pistol.description, "Loud.");
    assert_eq!(pistol.weight_oz, Some(8));
    assert_eq!(
        pistol.value,
        Some(Coins {
            gp: 50,
            ..Coins::default()
        })
    );
    let Some(ItemProperties::Weapon(weapon)) = pistol.properties else {
        panic!("weapon properties");
    };
    assert_eq!(weapon.category, Some(WeaponCategory::Martial));
    assert_eq!(weapon.damage_type, Some(DamageType::Piercing));
    assert_eq!(weapon.range_ft, Some((30, 90)));
    assert_eq!(weapon.tags, [WeaponTag::Light, WeaponTag::Loading]);
}

#[test]
fn armor_shields_and_plain_items_take_their_kind_from_the_facts() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/items/scales.md",
            "+++\nname = \"Scales\"\n[armor]\nac = 14\nmax_dex = 2\nstrength = 13\n\
             stealth_disadvantage = true\n+++\n",
        ),
        (
            "pack.home/items/buckler.md",
            "+++\nname = \"Buckler\"\nshield = { ac = 1 }\n+++\n",
        ),
        (
            "pack.home/items/feather.md",
            "+++\nname = \"Feather\"\nkind = \"gear\"\n+++\n",
        ),
        ("pack.home/items/thing.md", "+++\nname = \"Thing\"\n+++\n"),
        ("pack.home/classes/sage.md", "+++\nname = \"Sage\"\n+++\n"),
    ]);
    let loaded = load(root.path());
    assert!(loaded.skipped.is_empty(), "{:?}", loaded.skipped);

    let scales = item(&loaded.source, "pack.home:item/scales");
    assert_eq!(scales.kind, ItemKind::Armor);
    assert_eq!(
        scales.properties,
        Some(ItemProperties::Armor(ArmorProperties {
            base_ac: 14,
            max_dex_bonus: Some(2),
            stealth_disadvantage: true,
            strength_requirement: Some(13),
        }))
    );
    let buckler = item(&loaded.source, "pack.home:item/buckler");
    assert_eq!(buckler.kind, ItemKind::Shield);
    assert_eq!(
        buckler.properties,
        Some(ItemProperties::Shield(ShieldProperties { ac_bonus: 1 }))
    );
    assert_eq!(
        item(&loaded.source, "pack.home:item/feather").kind,
        ItemKind::Gear
    );
    assert_eq!(
        item(&loaded.source, "pack.home:item/thing").kind,
        ItemKind::Other
    );
    assert_eq!(
        get(&loaded.source, "pack.home:class/sage")
            .expect("the class")
            .data,
        ContentData::Text,
        "a class without a hit die is text"
    );
}

#[test]
fn a_mistake_leaves_out_one_file_and_says_what_is_wrong() {
    for (facts, expected) in [
        ("weigth = \"3 lb\"", "weigth"),
        ("weigth = \"3 lb\"", "line 3"),
        ("weight = \"heavy\"", "weight"),
        ("name = \"Again\"", "duplicate"),
        (
            "weapon = { damage = \"1d6\", versatile = \"x\" }",
            "versatile",
        ),
        ("cost = \"free\"", "cost"),
        ("[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = 3", "when"),
        (
            "[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = { all = 1 }",
            "when",
        ),
        ("replaces = \"the ring\"", "not an id"),
        ("replaces = \"srd2014:class/wizard\"", "not of kind item"),
        ("replaces = \"pack.home:item/thing\"", "itself"),
        (
            "unidentified = { name = \"Ring\", look = \"dull\" }",
            "look",
        ),
        ("unidentified = { name = \"\" }", "unidentified"),
        ("kind = \"armor\"\nshield = { ac = 2 }", "kind"),
        ("armor = { ac = 12 }\nshield = { ac = 2 }", "not several"),
        ("weapon = { damage = \"lots\" }", "damage"),
        ("[[bonus]]\nto = \"acc\"\nadd = 1", "acc"),
        (
            "[[bonus]]\nto = \"hp.max\"\nadd = 5",
            "cannot be changed by an item",
        ),
        ("contents = [\"0 torches\"]", "contents"),
        ("contents = [\"any \"]", "contents"),
        ("[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = \"worn\"", "worn"),
        ("[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = []", "empty"),
        (
            "[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = { any = [\"attuned\"], not = \"equipped\" }",
            "when",
        ),
    ] {
        let message = fault(facts);
        assert!(message.contains(expected), "{facts}: {message}");
    }
}

#[test]
fn every_way_to_write_a_condition_is_read() {
    let status = || Condition::StatusActive {
        name: "Raging".to_owned(),
    };
    for (written, expected) in [
        ("\"attuned\"", Condition::Attuned),
        ("{ status = \"Raging\" }", status()),
        (
            "{ any = [\"attuned\", { status = \"Raging\" }] }",
            Condition::Any {
                of: vec![Condition::Attuned, status()],
            },
        ),
        (
            "{ all = [\"equipped\", { not = { status = \"Raging\" } }] }",
            Condition::All {
                of: vec![
                    Condition::Equipped,
                    Condition::Not {
                        of: Box::new(status()),
                    },
                ],
            },
        ),
    ] {
        let text = format!(
            "+++\nname = \"Ring\"\n[[bonus]]\nto = \"ac\"\nadd = 1\nwhen = {written}\n+++\n"
        );
        let root = user_root(&[
            ("pack.home/pack.toml", "name = \"Home\""),
            ("pack.home/items/ring.md", &text),
        ]);
        let ring = item(&load(root.path()).source, "pack.home:item/ring");
        assert_eq!(ring.modifiers[0].when, Some(expected), "{written}");
    }
}

#[test]
fn files_outside_the_known_folders_and_without_facts_are_reported() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        ("pack.home/README.md", "About this pack."),
        ("pack.home/items/ring.png", "a picture"),
        ("pack.home/vehicles/zap.md", "+++\nname = \"Zap\"\n+++\n"),
        ("pack.home/items/plain.md", "Just text."),
        ("pack.home/items/Big Ring.md", "+++\nname = \"Big\"\n+++\n"),
        ("pack.home/items/open.md", "+++\nname = \"Open\"\n"),
        ("pack.home/items/void.md", "+++\nname = \" \"\n+++\n"),
        (
            "pack.home/classes/bard.md",
            "+++\nname = \"Bard\"\nhit_die = \"d7\"\n+++\n",
        ),
        (
            "pack.home/classes/scout.md",
            "+++\nname = \"Scout\"\nhit_die = \"d8\"\nfeatures = { 21 = [\"Late\"] }\n+++\n",
        ),
        (
            "pack.home/classes/monk.md",
            "+++\nname = \"Monk\"\nsaves = [\"str\"]\n+++\n",
        ),
        (
            "pack.home/classes/adept.md",
            "+++\nname = \"Adept\"\nhit_die = \"d8\"\n[choices.Path]\ncount = {}\n+++\n",
        ),
        (
            "pack.home/classes/brute.md",
            "+++\nname = \"Brute\"\nhit_die = \"d8\"\n[choices.Knack]\ncount = { 1 = 1 }\n\
             kind = \"skill\"\nfrom = [\"Axes\"]\n+++\n",
        ),
        (
            "pack.home/classes/thug.md",
            "+++\nname = \"Thug\"\nhit_die = \"d8\"\n[choices.Knack]\ncount = { 1 = 1 }\n\
             from = [{ name = \"Axes\", lvl = 3 }]\n+++\n",
        ),
    ]);

    let skipped = load(root.path()).skipped;

    let typo = skipped.iter().find(|one| one.path.ends_with("thug.md"));
    let typo = typo.expect("a report").fault.to_string();
    assert!(typo.contains("{ name, level, needs }"), "{typo}");
    let names: Vec<_> = skipped
        .iter()
        .filter_map(|skipped| skipped.path.file_name()?.to_str())
        .collect();
    assert_eq!(
        names,
        [
            "adept.md",
            "bard.md",
            "brute.md",
            "monk.md",
            "scout.md",
            "thug.md",
            "Big Ring.md",
            "open.md",
            "plain.md",
            "void.md",
            "zap.md"
        ]
    );
}

#[test]
fn a_pack_without_a_readable_manifest_is_left_out() {
    let root = user_root(&[
        ("pack.home/pack.toml", "title = \"Home\""),
        ("pack.home/items/good.md", "+++\nname = \"Good\"\n+++\n"),
    ]);

    let loaded = load(root.path());

    assert_eq!(loaded.skipped.len(), 1);
    assert!(get(&loaded.source, "pack.home:item/good").is_none());
    assert!(get(&loaded.source, SRD_RING).is_some());
}

/// Two packs that each replace the SRD ring.
const RIVALS: [(&str, &str); 4] = [
    ("pack.home/pack.toml", "name = \"Home\""),
    (
        "pack.home/items/ring.md",
        "+++\nname = \"Home Ring\"\nreplaces = \"srd2014:item/ring-of-protection\"\n+++\n",
    ),
    ("pack.tome/pack.toml", "name = \"Tome\""),
    (
        "pack.tome/items/ring.md",
        "+++\nname = \"Tome Ring\"\nreplaces = \"srd2014:item/ring-of-protection\"\n\
         dm_only = true\n+++\n",
    ),
];

#[test]
fn the_order_file_settles_rival_packs_and_the_loser_stays() {
    let root = user_root(&RIVALS);
    let loaded = load(root.path());
    let name = |source: &IndexedSources| get(source, SRD_RING).expect("the ring").name;
    assert_eq!(name(&loaded.source), "Home Ring");
    assert_eq!(loaded.notes.len(), 1, "{:?}", loaded.notes);
    assert!(!loaded.source.is_dm_only(&id(SRD_RING)));

    fs::write(
        root.path().join("order.toml"),
        "order = [\"pack.tome\", \"pack.gone\"]",
    )
    .expect("the order");
    let loaded = load(root.path());
    assert_eq!(name(&loaded.source), "Tome Ring");
    assert_eq!(loaded.notes.len(), 1, "{:?}", loaded.notes);
    assert!(loaded.notes[0].contains("pack.gone"));
    assert!(
        loaded.source.is_dm_only(&id(SRD_RING)),
        "a replaced id is as hidden as what stands in for it"
    );
    let found = hits(&loaded.source, "ring");
    assert!(found.contains(&"pack.home:item/ring".to_owned()));
    assert!(!found.contains(&SRD_RING.to_owned()));
    assert_eq!(
        get(&loaded.source, "pack.home:item/ring")
            .expect("the loser")
            .name,
        "Home Ring"
    );
}

#[test]
fn a_broken_order_file_and_a_missing_target_are_reported() {
    let root = user_root(&[
        ("order.toml", "packs = []"),
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/items/ring.md",
            "+++\nname = \"Ring\"\nreplaces = \"srd2014:item/rnig\"\n+++\n",
        ),
    ]);

    let loaded = load(root.path());

    assert_eq!(loaded.skipped.len(), 1);
    assert!(loaded.skipped[0].path.ends_with("order.toml"));
    assert_eq!(loaded.notes.len(), 1);
    assert!(loaded.notes[0].contains("srd2014:item/rnig"));
    assert!(get(&loaded.source, "pack.home:item/ring").is_some());
}

#[test]
fn an_entry_brings_the_files_it_links_to() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/items/idol.md",
            "+++\nname = \"Idol\"\n+++\n![Idol](idol.png) [Map](../maps/old%20crypt.pdf)",
        ),
        (
            "pack.home/items/copy.md",
            "+++\nname = \"Copy\"\n+++\n![Idol](idol.png)",
        ),
        ("pack.home/items/idol.png", "pixels"),
        ("pack.home/maps/old crypt.pdf", "paper"),
        ("pack.home/items/unused.png", "nobody links here"),
    ]);
    let loaded = load(root.path());
    assert!(loaded.skipped.is_empty(), "{:?}", loaded.skipped);
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
    let read = |path| loaded.source.read_file(path).expect("a readable file");

    let picture = "pack.home/items/idol.png";
    let map = "pack.home/maps/old crypt.pdf";
    assert_eq!(read(picture).as_deref(), Some(&b"pixels"[..]));
    assert_eq!(read(map).as_deref(), Some(&b"paper"[..]));
    assert_eq!(
        loaded.source.file_users(picture),
        [id("pack.home:item/copy"), id("pack.home:item/idol")]
    );
    for closed in [
        "pack.home/items/unused.png",
        "pack.home/pack.toml",
        "pack.home/items/../items/idol.png",
    ] {
        assert!(read(closed).is_none(), "{closed} is not served");
        assert!(loaded.source.file_users(closed).is_empty());
    }

    let entry = get(&loaded.source, "pack.home:item/idol").expect("the entry");
    let (_, facts) = entry.ext.iter().next().expect("the pack facts");
    assert_eq!(facts["files"]["idol.png"], picture);
    assert_eq!(facts["files"]["../maps/old%20crypt.pdf"], map);

    fs::remove_file(root.path().join(picture)).expect("the file goes away");
    assert!(loaded.source.read_file(picture).is_err());
}

#[test]
fn a_link_that_leads_nowhere_is_reported_and_the_entry_stays() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        ("pack.home/items/drawing.svg", "<svg/>"),
        ("pack.home/maps/map.pdf", "paper"),
        ("secret.txt", "outside the pack"),
        (
            "pack.home/items/idol.md",
            "+++\nname = \"Idol\"\n+++\n![a](gone.png) ![b](drawing.svg) [c](../../secret.txt) \
             [d](../pack.toml) [e](../maps) [f](https://example.com)",
        ),
    ]);
    let loaded = load(root.path());

    assert!(get(&loaded.source, "pack.home:item/idol").is_some());
    let notes = loaded.notes.join("\n");
    for said in [
        "gone.png: it is not in the pack",
        "drawing.svg: a picture must be PNG, JPEG or WebP",
        "../../secret.txt: it leaves the pack",
        "../pack.toml: text files of the pack are not served",
        "../maps: it is not in the pack",
    ] {
        assert!(notes.contains(said), "{said} in {notes}");
    }
    assert_eq!(loaded.notes.len(), 5, "{notes}");
}

#[cfg(unix)]
#[test]
fn a_file_link_on_disk_cannot_lead_out_of_the_pack() {
    let root = user_root(&[
        ("secret.png", "outside"),
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/items/idol.md",
            "+++\nname = \"Idol\"\n+++\n![a](idol.png)",
        ),
    ]);
    std::os::unix::fs::symlink(
        root.path().join("secret.png"),
        root.path().join("pack.home/items/idol.png"),
    )
    .expect("a link");

    let loaded = load(root.path());

    assert!(loaded.notes[0].contains("it leaves the pack"));
    assert!(
        loaded
            .source
            .read_file("pack.home/items/idol.png")
            .expect("a lookup")
            .is_none()
    );
}

#[test]
fn a_spell_reads_like_one_of_the_rules() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");

    let entry = get(&load(&examples).source, "pack.home:spell/ember-lash").expect("the spell");

    let ContentData::Spell(spell) = entry.data else {
        panic!("a spell with data");
    };
    assert_eq!((spell.level, spell.school.as_str()), (1, "Evocation"));
    assert!(spell.concentration && !spell.ritual);
    assert_eq!(spell.duration.as_deref(), Some("Up to 1 minute"));
    assert_eq!(spell.classes, ["Sorcerer", "Wizard"]);
    let material = spell.components.and_then(|parts| parts.material);
    assert_eq!(
        material.expect("a material").text,
        "a scorched leather cord"
    );
    let higher = spell.higher_levels.expect("more with a higher slot");
    assert!(higher.starts_with("When you cast this spell"), "{higher}");
    let effect = spell.effect.expect("something to roll");
    assert_eq!(effect.attack, Some(SpellAttack::Melee));
    assert!(effect.rolls[0].growth.is_some());
    assert!(
        entry.description.starts_with(
            "*1st-level Evocation*\n\n**Casting Time:** 1 action  \n**Range:** 30 feet  \n"
        ),
        "{}",
        entry.description
    );
    assert!(
        entry
            .description
            .contains("**Duration:** Concentration, up to 1 minute\n\nA cord")
    );
    assert!(entry.description.contains("**At Higher Levels.** When"));
}

#[test]
fn a_creature_has_its_numbers_and_the_attacks_of_its_text() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");

    let entry = get(&load(&examples).source, "pack.home:monster/ash-hound").expect("the hound");

    let ContentData::Monster(hound) = entry.data else {
        panic!("a creature with data");
    };
    assert_eq!((hound.armor_class, hound.hit_points), (13, 22));
    assert_eq!(hound.challenge_rating.to_string(), "1/2");
    assert_eq!(hound.abilities.dexterity, 15);
    let attacks: Vec<_> = hound
        .attacks
        .iter()
        .map(|attack| (attack.name.as_str(), attack.bonus, attack.damage.as_str()))
        .collect();
    assert_eq!(attacks, [("Bite", 4, "1d8 + 2 piercing plus 1d6 fire")]);
    assert_eq!(hound.defences.immunities, "fire");
}

#[test]
fn spells_and_creatures_can_be_only_a_text_and_say_what_is_wrong() {
    let scores = "abilities = { str = 1, dex = 1, con = 1, int = 1, wis = 1, cha = 1 }";
    let whole = format!("name = \"B\"\nac = 9\nhp = 1\ncr = 2\n{scores}");
    let plain = format!("name = \"C\"\nac = 9\nhp = 1\n{scores}");
    let bad_rating = format!("name = \"D\"\nac = 9\nhp = 1\ncr = \"1/3\"\n{scores}");
    let files = [
        ("spells/a.md", "name = \"A\"", None),
        ("monsters/a.md", "name = \"A\"", None),
        ("monsters/b.md", &*whole, None),
        ("monsters/c.md", &*plain, None),
        (
            "spells/b.md",
            "name = \"B\"\nlevel = 0\ncomponents = \"V\"\nduration = \"1 day\"",
            None,
        ),
        (
            "spells/c.md",
            "name = \"C\"\nschool = \"Evocation\"",
            Some("needs a level"),
        ),
        ("spells/d.md", "name = \"D\"\nlevel = 10", Some("over 9")),
        (
            "spells/e.md",
            "name = \"E\"\nlevel = 1\ncomponents = \"verbal\"",
            Some("V, S, M"),
        ),
        (
            "spells/f.md",
            "name = \"F\"\nlevel = \"one\"",
            Some("level"),
        ),
        ("monsters/d.md", &*bad_rating, Some("1/3")),
        (
            "monsters/e.md",
            "name = \"E\"\nac = 9",
            Some("needs ac, hp and abilities"),
        ),
        (
            "monsters/f.md",
            "name = \"F\"\ncr = []",
            Some("a challenge rating is"),
        ),
    ];
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|(path, facts, _)| {
            (
                format!("pack.home/{path}"),
                format!("+++\n{facts}\n+++\nIt is.\n"),
            )
        })
        .chain([(
            "pack.home/pack.toml".to_owned(),
            "name = \"Home\"".to_owned(),
        )])
        .collect();
    let texts: Vec<(&str, &str)> = texts
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let root = user_root(&texts);

    let loaded = load(root.path());

    for (path, facts, wrong) in files {
        let fault = loaded.skipped.iter().find(|one| one.path.ends_with(path));
        let fault = fault.map(|one| one.fault.to_string());
        match wrong {
            Some(said) => assert!(fault.expect(facts).contains(said), "{facts}"),
            None => assert_eq!(fault, None, "{facts}"),
        }
    }
    let text = get(&loaded.source, "pack.home:spell/a").expect("the text");
    assert_eq!(
        (text.data, &*text.description),
        (ContentData::Text, "It is.")
    );
    let ContentData::Spell(cantrip) = get(&loaded.source, "pack.home:spell/b").expect("it").data
    else {
        panic!("a spell with data");
    };
    assert!(!cantrip.concentration && cantrip.effect.is_none());
    assert_eq!(cantrip.duration.as_deref(), Some("1 day"));
    let ratings = ["b", "c"].map(|slug| {
        let id = format!("pack.home:monster/{slug}");
        match get(&loaded.source, &id).expect("the creature").data {
            ContentData::Monster(data) => data.challenge_rating.to_string(),
            other => panic!("{other:?} is no creature"),
        }
    });
    assert_eq!(ratings, ["2", "0"]);
}

#[test]
fn a_multiclass_rule_may_ask_for_any_of_two_scores() {
    let class = |facts: &str| {
        let text = format!("+++\nname = \"Duelist\"\nhit_die = \"d8\"\n{facts}\n+++\n");
        let root = user_root(&[
            ("pack.home/pack.toml", "name = \"Home\""),
            ("pack.home/classes/duelist.md", &text),
        ]);
        let entry = get(&load(root.path()).source, "pack.home:class/duelist").expect("the class");
        let ContentData::Class(class) = entry.data else {
            panic!("a class with data");
        };
        class
            .multiclass
            .expect("the rule")
            .requires
            .into_iter()
            .map(|score| (score.any_of, score.minimum))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        class("[multiclass]\nrequires = [\"str\", \"dex\"]\nany = true\nminimum = 15"),
        [(vec![Ability::Strength, Ability::Dexterity], 15)]
    );
    assert_eq!(
        class("[multiclass]\nrequires = [\"str\", \"dex\"]"),
        [
            (vec![Ability::Strength], 13),
            (vec![Ability::Dexterity], 13)
        ]
    );
    assert_eq!(class("[multiclass]\narmor = [\"light armor\"]"), []);
}

#[test]
fn a_subclass_needs_its_class() {
    let root = user_root(&[
        ("pack.home/pack.toml", "name = \"Home\""),
        (
            "pack.home/subclasses/lost.md",
            "+++\nname = \"Lost\"\n+++\n",
        ),
        (
            "pack.home/subclasses/blank.md",
            "+++\nname = \"Blank\"\nclass = \" \"\n+++\n",
        ),
    ]);

    let loaded = load(root.path());

    assert_eq!(loaded.skipped.len(), 2, "{:?}", loaded.skipped);
    assert!(get(&loaded.source, "pack.home:subclass/lost").is_none());
}

/// The packs of a load as name, used, and whether there is a problem.
fn states(loaded: &LayeredSources) -> Vec<(&str, bool, bool)> {
    loaded
        .packs
        .iter()
        .map(|pack| (pack.name.as_str(), pack.used, pack.problem.is_some()))
        .collect()
}

#[test]
fn packs_can_be_switched_off_and_stay_in_the_list() {
    let shipped = Path::new(SHIPPED_DATA_ROOT);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");

    let all = IndexedSources::layered(shipped, &examples);
    assert_eq!(
        states(&all),
        [("pack.home", true, false), ("srd2014", true, false)]
    );

    let mut selection = PackSelection::default();
    selection.off.insert("pack.home".to_owned());
    let without = IndexedSources::selected(shipped, &examples, &selection);
    assert_eq!(
        states(&without),
        [("pack.home", false, false), ("srd2014", true, false)]
    );
    let title = |loaded: &LayeredSources| {
        let provenance = loaded.packs[0].provenance.clone();
        provenance.expect("the title can be read").source
    };
    assert_eq!(title(&without), title(&all));
    assert_eq!(hits(&without.source, "ring of protection")[0], SRD_RING);
    let facts = |loaded: &LayeredSources| {
        let packs = loaded.packs.iter();
        let facts = packs.map(|pack| (pack.about.clone(), pack.origin, pack.counts.clone()));
        facts.collect::<Vec<_>>()
    };
    assert_eq!(facts(&without), facts(&all), "a list says the same of both");

    selection.off.insert("srd2014".to_owned());
    let nothing = IndexedSources::selected(shipped, &examples, &selection);
    assert!(nothing.source.sources().is_empty() && nothing.skipped.is_empty());
    assert_eq!(nothing.packs.len(), 2);
    assert_eq!(facts(&nothing), facts(&all));
}

#[test]
fn a_pack_says_what_sort_of_book_it_is() {
    let user = TempDir::new().expect("a temporary directory");
    let packs = [
        ("pack.plain", "name = \"Plain\""),
        (
            "pack.tale",
            "name = \"Tale\"\nauthor = \"Ann\"\nkind = \"adventure\"\nedition = \"2024\"\npublished = \"2025-02\"",
        ),
        ("pack.wrong", "name = \"Wrong\"\npublished = \"soon\""),
    ];
    for (name, manifest) in packs {
        let items = user.path().join(name).join("items");
        fs::create_dir_all(&items).expect("the folder");
        fs::write(items.join("hat.md"), "+++\nname = \"Hat\"\n+++\nA hat.\n").expect("the item");
        fs::write(items.with_file_name("pack.toml"), manifest).expect("the manifest");
    }

    let loaded = load(user.path());

    let pack = |name: &str| {
        let mut packs = loaded.packs.iter();
        packs.find(|pack| pack.name == name).expect("it is listed")
    };
    let plain = pack("pack.plain");
    assert_eq!(plain.about.kind, Some(PackKind::Homebrew));
    assert_eq!(plain.counts, [(ContentKind::Item, 1)].into());
    let tale = &pack("pack.tale").about;
    assert_eq!(tale.kind, Some(PackKind::Adventure));
    assert_eq!(tale.edition, Some(RulesEdition::Of2024));
    let published = tale.published.as_ref().map(PublicationDate::as_str);
    assert_eq!((published, tale.by.as_str()), (Some("2025-02"), "Ann"));
    let wrong = pack("pack.wrong").problem.as_deref();
    assert!(
        wrong.is_some_and(|why| why.contains("write a year")),
        "{wrong:?}"
    );
    assert_eq!(pack("srd2014").about.kind, Some(PackKind::Core));
    assert_eq!(pack("srd2014").origin, Some(PackOrigin::Built));
}

#[test]
fn a_folder_elsewhere_is_a_pack_too() {
    let user = TempDir::new().expect("a temporary directory");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/pack.home");
    let example = example.canonicalize().expect("the example is there");
    let load = |folders: &[&Path]| {
        let selection = PackSelection {
            folders: folders.iter().map(|path| path.to_path_buf()).collect(),
            ..PackSelection::default()
        };
        IndexedSources::selected(Path::new(SHIPPED_DATA_ROOT), user.path(), &selection)
    };

    let one = load(&[&example]);
    assert_eq!(states(&one)[0], ("pack.home", true, false));
    assert_eq!(one.packs[0].folder.as_deref(), Some(example.as_path()));

    let twice = load(&[&example, &example]);
    assert_eq!(
        states(&twice)[..2],
        [("pack.home", true, false), ("pack.home", false, true)]
    );

    let elsewhere = TempDir::new().expect("a temporary directory");
    let no_name = elsewhere.path().join("No Name");
    fs::create_dir_all(&no_name).expect("the folder");
    fs::write(no_name.join("pack.toml"), "name = \"Home\"").expect("the manifest");
    for (wrong, said) in [
        (user.path(), "there is no pack"),
        (no_name.as_path(), "is not a namespace"),
        (Path::new("docs/examples/pack.home"), "a full one"),
    ] {
        let loaded = load(&[wrong]);
        let refused = loaded.packs.iter().find(|pack| pack.problem.is_some());
        let refused = refused.expect("it is in the list");
        assert!(!refused.used);
        assert!(
            refused
                .problem
                .as_deref()
                .is_some_and(|text| text.contains(said))
        );
        assert_eq!(loaded.source.sources().len(), 1);
    }
}
