//! How an agent makes a character and levels it up, with the free rules.

use localtt_adapter::reference::{IndexedSources, SHIPPED_DATA_ROOT};
use localtt_engine::authz::{EntityView, EntityViewBody, StatblockView};

use super::*;

impl Table {
    async fn with_free_rules() -> Self {
        let rules = IndexedSources::from_dirs(&[SHIPPED_DATA_ROOT.into()]);
        Self::with(true, Arc::new(rules.expect("the rules load"))).await
    }

    /// The creature called `name`, as the DM sees it.
    async fn sheet_of(&self, name: &str) -> Option<(EntityView, StatblockView)> {
        let all = self.session.app().list_entities(self.session.actor()).await;
        let mut all = all.expect("the DM sees everything").into_iter();
        let found = all.find(|thing| thing.name.as_deref() == Some(name))?;
        let Some(EntityViewBody::Statblock(sheet)) = found.body.clone() else {
            panic!("it has a sheet");
        };
        Some((found, sheet))
    }
}

/// The lines of a list in one text.
fn all(list: &Value) -> String {
    let lines = list
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter();
    let lines: Vec<_> = lines.map(|line| line.as_str().expect("a line")).collect();
    lines.join("\n")
}

/// `base` with other choices on top.
fn with(base: &Value, more: &Value) -> Value {
    let mut all = base.clone();
    let fields = all.as_object_mut().expect("arguments");
    fields.extend(more.as_object().expect("arguments").clone());
    all
}

/// Everything that an elf needs to become a wizard.
fn elf() -> Value {
    json!({
        "name": "Liam", "race": "high elf", "class": "wizard", "background": "acolyte",
        "skills": ["arcana", "Investigation"],
        "languages": ["Draconic", "Sylvan", "Orc"],
        "spells": [
            "Light", "Mage Hand", "Ray of Frost", "Fire Bolt",
            "Magic Missile", "Shield", "Sleep", "Detect Magic", "Identify", "Mage Armor"
        ],
        "equipment": [
            {"from": "class", "line": 1, "option": 1},
            {"from": "class", "line": 2, "option": 2, "items": ["Orb"]},
            {"from": "class", "line": 3, "option": 1},
            {"from": "background", "line": 1, "option": 1},
            {"from": "background", "line": 2, "option": 1, "items": ["Emblem"]}
        ]
    })
}

#[tokio::test]
async fn an_agent_creates_its_character_step_by_step() {
    // Arrange
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let create = async |arguments| agent.call("create_character", arguments).await;

    // Without choices it hears what there is.
    let blank = create(json!({})).await.expect("a plan");
    assert_eq!(
        (&blank["done"], &blank["becomes"]),
        (&json!(false), &json!("nobody yet"))
    );
    for offer in ["name", "Half-Orc", "Acolyte", "Wizard"] {
        assert!(all(&blank["open"]).contains(offer), "{blank}");
    }
    let elf = elf();
    let origins =
        json!({"race": "Elf", "class": "Wizard", "background": "Acolyte", "name": "Liam"});
    let some = create(origins.clone()).await.expect("a plan");
    for offer in [
        "race (which kind of Elf): High Elf",
        "1) Quarterstaff; 2) Dagger",
        "any arcane focus",
        "\"items\" of line 2 from the background, option 1): 1 more of any holy symbol: Amulet",
        "spells: 3 more cantrips from the Wizard list, level 0",
        "skills: 2 more of arcana",
    ] {
        assert!(all(&some["open"]).contains(offer), "{offer}: {some}");
    }
    let early = create(with(&origins, &json!({"confirm": true}))).await;
    assert!(early.expect_err("it is not ready").contains("leave_open"));
    assert!(table.sheet_of("Liam").await.is_none());

    // With everything it is a character of the agent.
    let plan = create(elf.clone()).await.expect("a plan");
    assert_eq!(plan.get("open"), None, "{plan}");
    assert_eq!(plan.get("wrong"), None, "{plan}");
    assert!(plan["next"].to_string().contains("confirm"), "{plan}");
    let made = create(with(&elf, &json!({"confirm": true}))).await;
    let made = made.expect("it is complete");
    assert!(made.get("next").is_none(), "{made}");
    assert_eq!(
        (&made["done"], &made["becomes"]),
        (&json!(true), &json!("High Elf Wizard 1"))
    );

    // Assert
    let (liam, sheet) = table.sheet_of("Liam").await.expect("it is there");
    assert_eq!((liam.owner, liam.kind), (table.agent, EntityKind::Pc));
    let scores = sheet.abilities.expect("the DM sees them");
    assert_eq!(
        (scores.intelligence, scores.dexterity),
        (16, 14),
        "the elf adds to both"
    );
    let blocks = sheet.spellcasting.expect("a wizard has a book");
    let spells = || blocks.iter().flat_map(|block| &block.spells);
    assert_eq!(spells().filter(|spell| spell.level == Some(0)).count(), 4);
    assert_eq!(
        spells().filter(|spell| spell.prepared).count(),
        4,
        "only the cantrips"
    );
    let carries = sheet.inventory.expect("the DM sees it");
    for item in ["Orb", "Emblem", "Quarterstaff", "Spellbook"] {
        assert!(
            carries.iter().any(|entry| entry.known_name() == item),
            "{item}"
        );
    }
}

#[tokio::test]
async fn what_does_not_fit_makes_no_character() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let elf = elf();

    for (change, why) in [
        (json!({"skills": ["arcana", "athletics"]}), "athletics"),
        (
            json!({"skills": ["religion", "arcana"]}),
            "religion already",
        ),
        (json!({"languages": ["Draconic", "Klingon"]}), "Klingon"),
        (json!({"tools": ["drum"]}), "drum"),
        (json!({"expertise": ["arcana"]}), "no expertise"),
        (json!({"race_abilities": ["strength"]}), "free points"),
        (json!({"feat": "Grappler"}), "no feat"),
        (json!({"subclass": "School of Evocation"}), "no subclass"),
        (json!({"spells": ["Fireball"]}), "too low for Fireball"),
        (json!({"spells": ["Cure Wounds"]}), "Not on the Wizard list"),
        (
            json!({"scores": {"str": 18, "dex": 18, "con": 18, "int": 18, "wis": 18, "cha": 18}}),
            "27 points",
        ),
    ] {
        let forced = json!({"confirm": true, "leave_open": true});
        let refused = agent
            .call("create_character", with(&with(&elf, &change), &forced))
            .await;
        let refused = refused.expect_err("it does not fit");
        assert!(refused.contains(why), "{change}: {refused}");
    }
    for (change, why) in [
        (json!({"options": ["Defense"]}), "nothing"),
        (json!({"scores": {"str": 12}}), "all six"),
        (json!({"skills": ["cooking"]}), "cooking"),
        (json!({"race_abilities": ["luck"]}), "luck"),
        (
            json!({"equipment": [{"from": "class", "line": 9, "option": 1}]}),
            "line 9",
        ),
        (
            json!({"equipment": [{"from": "class", "line": 1, "option": 3}]}),
            "2) Dagger",
        ),
        (
            json!({"equipment": [{"from": "class", "line": 1, "option": 1, "items": ["Orb"]}]}),
            "0 items",
        ),
        (
            json!({"equipment": [{"from": "class", "line": 2, "option": 2, "items": ["Spoon"]}]}),
            "Orb",
        ),
    ] {
        let refused = agent.call("create_character", with(&elf, &change)).await;
        let refused = refused.expect_err("it means nothing");
        assert!(refused.contains(why), "{change}: {refused}");
    }

    // The DM may write down any score.
    let scores = json!({"str": 18, "dex": 18, "con": 18, "int": 18, "wis": 18, "cha": 18});
    let strong = with(&elf, &json!({"scores": scores, "confirm": true}));
    let master = table.agent(DM).await;
    master
        .call("create_character", strong)
        .await
        .expect("the DM may");
}

#[tokio::test]
async fn choices_go_where_there_is_room_for_them() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let create = async |arguments| agent.call("create_character", arguments).await;

    // A half-elf has points and skills of its own, and a fighter an option.
    let fighter = json!({
        "race": "Half-Elf", "class": "Fighter", "background": "Acolyte",
        "race_abilities": ["strength", "constitution"],
        "skills": ["athletics", "perception", "stealth", "arcana"],
        "options": ["defense"],
        "scores": {"str": 15, "dex": 14, "con": 13, "int": 8, "wis": 10, "cha": 12}
    });
    let fighter = create(fighter).await.expect("a plan");
    assert_eq!(fighter.get("wrong"), None, "{fighter}");
    let open = all(&fighter["open"]);
    assert!(
        !open.contains("skills") && !open.contains("options"),
        "{open}"
    );
    assert!(
        all(&fighter["brings"]).contains("STR 16, DEX 14, CON 14"),
        "{fighter}"
    );

    // A dragonborn rogue from somewhere else.
    let rogue = json!({
        "race": "Dragonborn", "class": "Rogue", "background": "Sailor",
        "background_feature": "Ship's Passage", "options": ["Red"],
        "skills": ["stealth", "acrobatics", "deception", "insight", "athletics", "perception"],
        "expertise": ["stealth", "athletics"],
        "tools": ["navigator's tools"], "languages": ["Giant"]
    });
    let rogue = create(rogue).await.expect("a plan");
    assert_eq!(rogue.get("wrong"), None, "{rogue}");
    let open = all(&rogue["open"]);
    assert!(open.contains("no background \"Sailor\""), "{open}");
    for done in [
        "skills:",
        "expertise:",
        "options",
        "tools",
        "background_feature",
    ] {
        assert!(!open.contains(done), "{done}: {open}");
    }

    let dwarf = json!({"race": "Dwarf", "class": "Cleric", "tools": ["Smith's tools"]});
    let dwarf = create(dwarf).await.expect("a plan");
    assert!(!all(&dwarf["open"]).contains("tools:"), "{dwarf}");
    assert!(all(&dwarf["open"]).contains("Life Domain"), "{dwarf}");
}

#[tokio::test]
async fn an_agent_levels_up_its_character() {
    // Arrange: a wizard who reaches level 2.
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let elf = with(&elf(), &json!({"confirm": true}));
    agent.call("create_character", elf).await.expect("a wizard");
    let level = async |arguments: Value| {
        let arguments = with(&json!({"creature": "Liam"}), &arguments);
        agent.call("level_up", arguments).await
    };

    // Act: look, choose, confirm.
    let plan = level(json!({})).await.expect("a plan");
    assert_eq!(plan["becomes"], "Wizard 2 (level 2 in all)");
    let open = all(&plan["open"]);
    assert!(open.contains("subclass (Arcane Tradition): "), "{open}");
    assert!(
        open.contains("spells: 2 more to learn from the Wizard list, level 1"),
        "{open}"
    );
    let early = level(json!({"confirm": true})).await;
    assert!(early.expect_err("something is open").contains("subclass"));
    let choices = json!({
        "subclass": "School of Evocation", "spells": ["Burning Hands", "Feather Fall"],
        "roll_hit_die": true, "confirm": true
    });
    let done = level(choices).await.expect("all is chosen");

    // Assert
    assert_eq!(done["done"], true, "{done}");
    let die = done["rolled"][0].as_str().expect("a roll");
    let die: i32 = die
        .rsplit(' ')
        .next()
        .and_then(|die| die.parse().ok())
        .expect("a number");
    assert!((1..=6).contains(&die));
    let (_, sheet) = table.sheet_of("Liam").await.expect("it is there");
    assert_eq!(sheet.levels.expect("the DM sees them")[0].level, 2);
    let constitution = (sheet.abilities.expect("the DM sees them").constitution - 10) / 2;
    assert_eq!(
        sheet.hp.expect("the DM sees them").max,
        6 + die + 2 * constitution
    );

    for (wrong, why) in [
        (json!({"subclass": "Champion"}), "no subclass"),
        (json!({"abilities": {"intelligence": 2}}), "0 points"),
        (json!({"feat": "Grappler"}), "no feat"),
        (json!({"skills": ["stealth"]}), "no skills"),
        (json!({"expertise": ["arcana"]}), "no expertise"),
        (json!({"forget": "Sleep"}), "trade"),
        (json!({"spells": ["Wish"]}), "too low for Wish"),
        (
            json!({"spells": ["Web", "Blur", "Invisibility"]}),
            "these would be",
        ),
        (json!({"class": "Barbarian"}), "needs 13 in STR"),
        (
            json!({"class": "Barbarian", "spells": ["Light"]}),
            "no spells",
        ),
    ] {
        let forced = with(&wrong, &json!({"confirm": true, "leave_open": true}));
        let refused = level(forced).await.expect_err("it does not fit");
        assert!(refused.contains(why), "{wrong}: {refused}");
    }
    let unknown = level(json!({"class": "Artificer"})).await.expect("a plan");
    assert!(
        all(&unknown["open"]).contains("no class \"Artificer\""),
        "{unknown}"
    );
    let unknown = level(json!({"spells": ["Zap"]})).await.expect("a plan");
    assert!(
        all(&unknown["open"]).contains("no spell \"Zap\""),
        "{unknown}"
    );
    assert!(level(json!({"forget": "Zap"})).await.is_err());
}

#[tokio::test]
async fn a_level_can_raise_scores_or_bring_a_feat() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let level = async |arguments: Value| {
        let arguments = with(&json!({"confirm": true}), &arguments);
        agent.call("level_up", arguments).await
    };

    // Grim has no class yet, so the first level names one.
    assert!(
        level(json!({}))
            .await
            .expect_err("which class")
            .contains("class")
    );
    let first = json!({
        "class": "Fighter", "skills": ["athletics", "survival"], "options": ["Archery"]
    });
    level(first).await.expect("a fighter");
    level(json!({})).await.expect("nothing to choose");
    level(json!({"subclass": "Champion"}))
        .await
        .expect("an archetype");
    let fourth = level(json!({"abilities": {"strength": 1}})).await;
    assert!(
        fourth
            .expect_err("one more")
            .contains("abilities: 1 points, or feat: Grappler")
    );
    let both = json!({"abilities": {"strength": 2}, "feat": "Grappler"});
    assert!(
        level(both)
            .await
            .expect_err("not both")
            .contains("1 points")
    );
    level(json!({"abilities": {"strength": 2}}))
        .await
        .expect("stronger");

    let (_, sheet) = table.sheet_of("Grim").await.expect("it is there");
    assert_eq!(sheet.levels.expect("the DM sees them")[0].level, 4);
    assert_eq!(sheet.abilities.expect("the DM sees them").strength, 12);
}

#[tokio::test]
async fn the_offers_name_what_there_is() {
    // Arrange
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let create = async |arguments| agent.call("create_character", arguments).await;
    let fighter = json!({
        "race": "Half-Elf", "class": "Fighter", "background": "Acolyte",
        "skills": ["athletics", "history"]
    });
    let rogue = json!({"race": "Dragonborn", "class": "Rogue", "background": "Sailor"});

    // What is open says which argument takes it, and what fits there.
    for (choices, offers) in [
        (
            &fighter,
            [
                "race_abilities: 2 more",
                "skills: 2 more from race and background, of any",
                "options (Fighting Style): 1 more of Archery",
                "2 x any martial weapon",
            ],
        ),
        (
            &rogue,
            [
                "options (Draconic Ancestry): one of Black",
                "expertise: 2 more",
                "background_feature: ",
                "tools or languages: 2 more from the background",
            ],
        ),
    ] {
        let plan = create(choices.clone()).await.expect("a plan");
        let open = all(&plan["open"]);
        for offer in offers {
            assert!(open.contains(offer), "{offer}: {open}");
        }
    }

    // An option of the table's own needs its feature.
    let unknown = create(with(&fighter, &json!({"options": ["Mariner"]}))).await;
    let unknown = unknown.expect_err("whose option is it");
    assert!(unknown.contains("Fighting Style: Archery"), "{unknown}");
    let own = json!({"options": ["fighting style: Mariner"]});
    let own = create(with(&fighter, &own)).await.expect("a plan");
    assert!(!all(&own["open"]).contains("options"), "{own}");

    let light = create(with(&fighter, &json!({"spells": ["Light"]}))).await;
    let light = light.expect("a plan");
    assert!(all(&light["wrong"]).contains("room for Light"), "{light}");
}

#[tokio::test]
async fn a_subclass_of_the_tables_own_is_left_to_the_dm() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let level = async |arguments: Value| agent.call("level_up", arguments).await;
    for choices in [
        json!({
            "class": "Fighter", "skills": ["athletics", "survival"], "options": ["Archery"],
            "confirm": true
        }),
        json!({"confirm": true}),
    ] {
        level(choices).await.expect("a fighter");
    }

    let own = json!({"subclass": "Samurai"});
    let plan = level(own.clone()).await.expect("a plan");
    assert!(
        all(&plan["open"]).contains("no subclass \"Samurai\""),
        "{plan}"
    );
    assert!(all(&plan["brings"]).contains("ask the DM"), "{plan}");
    let done = with(&own, &json!({"confirm": true, "leave_open": true}));
    assert_eq!(level(done).await.expect("it insists")["done"], true);

    let skills = json!({"class": "Rogue", "skills": ["athletics"]});
    let skills = level(skills).await.expect("a plan");
    assert!(all(&skills["wrong"]).contains("new skills of"), "{skills}");
}

#[tokio::test]
async fn a_new_wizard_can_cast_and_is_warned() {
    // Arrange
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let book = json!({"confirm": true, "spells": [
        "Light", "Mage Hand", "Ray of Frost", "Fire Bolt",
        "Magic Missile", "Shield", "Sleep", "Detect Magic", "Fog Cloud", "Mage Armor"
    ]});
    let wizard = agent.call("create_character", with(&elf(), &book)).await;
    wizard.expect("a wizard");
    let cast = async |arguments: Value| {
        let arguments = with(&json!({"creature": "Liam"}), &arguments);
        agent.call("cast", arguments).await
    };

    // Three darts need three targets, one of them as often as it is hit.
    let dart = json!({"spell": "Magic Missile", "targets": ["Liam"]});
    let dart = cast(dart).await.expect_err("where do the others go");
    assert!(dart.contains("3 times, and 1 targets"), "{dart}");

    // A second concentration ends the first, but only on purpose.
    cast(json!({"spell": "Detect Magic"}))
        .await
        .expect("the first slot");
    let fog = cast(json!({"spell": "Fog Cloud"})).await;
    let fog = fog.expect_err("it would end the other");
    assert!(fog.contains("concentration on Detect Magic"), "{fog}");
    let fog = cast(json!({"spell": "Fog Cloud", "anyway": true})).await;
    let fog = fog.expect("the second slot").to_string();
    assert!(fog.contains("0 left of"), "{fog}");
}

#[tokio::test]
async fn a_name_is_understood_in_other_words() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    for (race, becomes) in [
        ("dwarf, hill", "Hill Dwarf"),
        ("srd2014:race/half-orc", "Half-Orc"),
        ("Elf High", "High Elf"),
    ] {
        let plan = agent.call("create_character", json!({"race": race})).await;
        let plan = plan.expect("a plan");
        assert_eq!(plan["becomes"], becomes);
        assert!(plan["next"].to_string().contains("open"), "{plan}");
    }

    let wrong = json!({"expertise": ["arcana"], "class": "Wizard"});
    let wrong = agent.call("create_character", wrong).await.expect("a plan");
    assert!(wrong["next"].to_string().contains("wrong"), "{wrong}");
}

#[tokio::test]
async fn a_wizard_reads_its_sheet_in_short() {
    let table = Table::with_free_rules().await;
    let agent = table.agent(AGENT).await;
    let elf = with(&elf(), &json!({"confirm": true}));
    agent.call("create_character", elf).await.expect("a wizard");

    let liam = agent.call("look", json!({"what": "Liam"})).await;
    let liam = liam.expect("its own");

    assert_eq!(liam["who"], "High Elf, Wizard 1");
    assert_eq!(liam["speed"], "30 ft");
    assert_eq!(liam["spell_save_dc"], 13);
    assert!(all(&liam["good_at"]).contains("int save +5"), "{liam}");
    assert!(all(&liam["good_at"]).contains("arcana +5"), "{liam}");
    let spells = all(&liam["spells"]);
    assert!(spells.contains("Light (cantrip)"), "{liam}");
    assert!(spells.contains("Sleep (level 1, not prepared)"), "{liam}");
}
