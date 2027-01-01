//! What an agent does with the sheet of its creature: checks, things that get
//! less, hit points and gifts.

use localtt_core::types::{
    Coins,
    DeathSaves,
    Defences,
    Ext,
    FeatureCategory,
    FeatureEntry,
    FeatureEntryId,
    Formula,
    Recharge,
    Resource,
    ResourceId,
    ResourceKind,
};
use localtt_engine::{authz::EntityViewBody, commands::StatblockEdit};

use super::*;

impl Table {
    async fn gets(&self, entity: EntityId, item: &str, qty: i32) {
        let command = Command::AddInventoryItem {
            entity,
            item: Box::new(inline_item(item)),
            qty,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            expected_rev: None,
        };
        self.run(self.session.actor(), command).await;
    }

    async fn tracks(&self, entity: EntityId, name: &str, kind: ResourceKind, max: i32) {
        let command = Command::AddResource {
            entity,
            name: name.to_owned(),
            kind,
            max: Formula::Const(max),
            current: None,
            recharge: Recharge::Long,
            expected_rev: None,
        };
        self.run(self.session.actor(), command).await;
    }

    async fn edits(&self, entity: EntityId, edit: StatblockEdit) {
        let edit = Box::new(edit);
        let expected_rev = None;
        let command = Command::EditStatblock {
            entity,
            edit,
            expected_rev,
        };
        self.run(self.session.actor(), command).await;
    }

    /// The items and the coins that a sheet has, as the DM sees it.
    async fn has(&self, entity: EntityId) -> (Vec<(String, i32)>, Coins) {
        let view = self.session.app().get_entity(self.session.actor(), entity);
        let Some(EntityViewBody::Statblock(sheet)) = view.await.expect("it is there").body else {
            panic!("it has a sheet");
        };
        let lines = sheet.inventory.expect("the DM sees it").into_iter();
        let lines = lines.map(|entry| (entry.known_name().to_owned(), entry.qty));
        (lines.collect(), sheet.coins.expect("the DM sees them"))
    }
}

#[tokio::test]
async fn an_agent_rolls_with_the_numbers_of_its_sheet() {
    let table = Table::set(true).await;
    let dm = table.session.actor();
    let agent = table.agent(AGENT).await;
    let strong = Abilities {
        strength: 30,
        ..Abilities::all(10)
    };
    let edit = StatblockEdit {
        abilities: Some(strong),
        ..StatblockEdit::default()
    };
    table.edits(table.grim, edit).await;

    let climb = json!({"what": "athletics", "dc": 11});
    let climb = agent.call("check", climb).await.expect("its own creature");
    let die = climb["dice"][0].as_i64().expect("a die");
    assert_eq!(climb["total"], die + 10);
    assert_eq!(climb["success"], true);
    assert!(climb.get("changed").is_none(), "{climb}");

    // Initiative goes into the order once the DM took the creature into it.
    let early = agent.call("check", json!({"what": "initiative"})).await;
    let early = early.expect("it may roll early");
    assert!(
        early["notes"][0]
            .as_str()
            .expect("a note")
            .contains("Tell the DM")
    );
    let join = Command::SetInitiative {
        entity: table.grim,
        value: -5,
        hidden: None,
    };
    table.run(dm, join).await;
    let rolled = agent.call("check", json!({"what": "initiative"})).await;
    let campaign = table.session.app().campaign(dm).await.expect("the DM");
    assert_eq!(
        rolled.expect("it is in the battle")["total"],
        campaign.initiative.entries[0].value
    );

    for wrong in [
        json!({"what": "dancing"}),
        json!({"what": "stealth", "creature": "Aria"}),
        json!({"what": "death save"}),
    ] {
        assert!(agent.call("check", wrong).await.is_err());
    }
    assert!(
        table
            .agent(BEA)
            .await
            .call("check", json!({"what": "stealth"}))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_dying_character_rolls_its_death_saves() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let hero = table.creature(table.agent, EntityKind::Pc, "Hero").await;
    let down = StatblockEdit {
        hp_current: Some(0),
        ..StatblockEdit::default()
    };
    table.edits(hero, down).await;

    let save = json!({"what": "death save", "creature": "Hero"});
    let save = agent.call("check", save).await.expect("it is dying");

    let view = table.session.app().get_entity(table.agent, hero).await;
    let Some(EntityViewBody::Statblock(sheet)) = view.expect("its own").body else {
        panic!("it has a sheet");
    };
    let saves = |successes, failures| DeathSaves {
        successes,
        failures,
    };
    let (tally, hp) = match save["total"].as_i64().expect("a die") {
        1 => (saves(0, 2), 0),
        20 => (saves(0, 0), 1),
        2..=9 => (saves(0, 1), 0),
        _ => (saves(1, 0), 0),
    };
    assert_eq!(sheet.death_saves, Some(tally));
    assert_eq!(sheet.hp.expect("its own").current, hp);
}

#[tokio::test]
async fn an_agent_uses_what_its_creature_has() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.gets(table.grim, "Potion", 1).await;
    table.gets(table.grim, "Wand", 1).await;
    table
        .tracks(table.grim, "Wand", ResourceKind::Item, 3)
        .await;
    let die = ResourceKind::HitDie { sides: 6 };
    table.tracks(table.grim, "Hit dice (d6)", die, 1).await;
    agent.call("look", json!({})).await.expect("the overview");

    let potion = agent.call("use", json!({"what": "potion"})).await;
    let potion = potion.expect("there is one").to_string();
    assert!(potion.contains("Grim no longer has: Potion"), "{potion}");
    let wand = agent
        .call("use", json!({"what": "Wand", "amount": 2}))
        .await;
    let wand = wand.expect("it has charges").to_string();
    assert!(wand.contains("1 left of Wand"), "{wand}");

    let hurt = json!({"kind": "damage", "amount": 7});
    let hurt = agent.call("change_hp", hurt).await.expect("its own");
    assert!(
        hurt["changed"][0]
            .as_str()
            .expect("a line")
            .contains("1 of 8")
    );
    let rest = agent.call("use", json!({"what": "hit die"})).await;
    let rest = rest.expect("there is one");
    assert!(
        rest["changed"].to_string().contains("of 8 hit points"),
        "{rest}"
    );

    for (tool, wrong) in [
        ("use", json!({"what": "potion"})),
        ("use", json!({"what": "wand", "amount": 2})),
        ("use", json!({"what": "wand", "amount": 0})),
        ("use", json!({"what": "hit die"})),
        ("change_hp", json!({"kind": "damage", "amount": -3})),
        ("change_hp", json!({"kind": "poison", "amount": 3})),
        (
            "change_hp",
            json!({"kind": "damage", "amount": 3, "creature": "Aria"}),
        ),
    ] {
        assert!(agent.call(tool, wrong.clone()).await.is_err(), "{wrong}");
    }
    for (kind, text) in [("healing", "8 of 8"), ("temporary", "5 temporary")] {
        let more = json!({"kind": kind, "amount": if kind == "healing" { 8 } else { 5 }});
        let more = agent.call("change_hp", more).await.expect("its own");
        // The hit die can have healed everything already.
        assert!(
            more.to_string().contains(text) || kind == "healing",
            "{more}"
        );
    }

    // What it did itself is no news, and it was told each time.
    assert_eq!(agent.wait(1).await["news"], json!([]));
}

#[tokio::test]
async fn an_agent_gives_and_takes() {
    let table = Table::set(true).await;
    let dm = table.session.actor();
    let agent = table.agent(AGENT).await;
    let hero = table.creature(table.agent, EntityKind::Pc, "Hero").await;
    let chest = table.creature(dm, EntityKind::Chest, "Party chest").await;
    table.gets(table.grim, "Torch", 5).await;
    table.gets(chest, "Rope", 1).await;
    let coins = |gp| Coins {
        gp,
        ..Coins::default()
    };
    let purse = StatblockEdit {
        coins: Some(coins(10)),
        ..StatblockEdit::default()
    };
    table.edits(table.grim, purse).await;
    let give = async |arguments| agent.call("give", arguments).await;

    let gift = json!({"from": "Grim", "to": "Alex", "item": "torch", "quantity": 2});
    let gift = give(gift).await.expect("Alex has a character");
    assert_eq!(gift["notes"][0], "2 x Torch went to Alex.");
    let gift = json!({"from": "Grim", "to": "party chest", "coins": {"gp": 4}});
    give(gift).await.expect("everybody may use the chest");
    let gift = json!({"from": "Party chest", "to": "The house", "item": "rope"});
    let gift = give(gift).await.expect("and take from it");
    assert!(
        gift["changed"].to_string().contains("Hero got: Rope"),
        "{gift}"
    );

    let torches = |qty| ("Torch".to_owned(), qty);
    assert_eq!(table.has(table.grim).await, (vec![torches(3)], coins(6)));
    assert_eq!(table.has(chest).await, (Vec::new(), coins(4)));
    assert_eq!(table.has(hero).await.0, [("Rope".to_owned(), 1)]);

    for wrong in [
        json!({"from": "Grim", "to": "Alex", "item": "torch", "quantity": 4}),
        json!({"from": "Grim", "to": "Alex", "item": "sword"}),
        json!({"from": "Grim", "to": "Alex", "item": "torch", "coins": {"gp": 1}}),
        json!({"from": "Grim", "to": "Alex"}),
        json!({"from": "Grim", "to": "Alex", "coins": {"gp": 7}}),
        json!({"from": "Grim", "to": "Dana", "item": "torch"}),
        json!({"from": "Aria", "to": "The house", "item": "torch"}),
        json!({"to": "Alex", "item": "torch"}),
    ] {
        assert!(give(wrong.clone()).await.is_err(), "{wrong}");
    }

    // The DM gives to every sheet.
    let master = table.agent(DM).await;
    let knife = json!({"from": "The assassin", "to": "Grim", "coins": {"gp": 1}});
    assert!(master.call("give", knife).await.is_err(), "it has no coins");
    table.gets(table.assassin, "Knife", 1).await;
    let knife = json!({"from": "The assassin", "to": "Grim", "item": "Knife"});
    master.call("give", knife).await.expect("the DM may");
    assert_eq!(table.has(table.grim).await.0.len(), 2);
}

#[tokio::test]
async fn a_look_at_a_sheet_is_short() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let dm = table.session.actor();
    table.creature(dm, EntityKind::Chest, "Party chest").await;
    table.gets(table.grim, "Torch", 5).await;
    table.gets(table.grim, "Rope", 1).await;
    let uses = ResourceKind::Feature;
    table.tracks(table.grim, "Second Wind", uses, 1).await;
    let hit_die = ResourceKind::HitDie { sides: 6 };
    table.tracks(table.grim, "Hit dice", hit_die, 2).await;
    let edit = StatblockEdit {
        hp_temp: Some(3),
        senses: Some("darkvision 60 ft".to_owned()),
        defences: Some(Defences {
            resistances: "poison".to_owned(),
            conditions: "charmed".to_owned(),
            ..Defences::default()
        }),
        ..StatblockEdit::default()
    };
    table.edits(table.grim, edit).await;

    // Act
    let around = agent.call("look", json!({})).await.expect("the overview");
    let short = agent.call("look", json!({"what": "Grim"})).await;
    let short = short.expect("its own");
    let full = json!({"what": "Grim", "full": true});
    let full = agent.call("look", full).await.expect("its own");

    // Assert
    let yours = around["things"].as_array().expect("a list").iter();
    let yours: Vec<_> = yours.map(|it| (&it["name"], &it["yours"])).collect();
    assert!(
        yours.contains(&(&json!("Party chest"), &json!(false))),
        "{around}"
    );
    assert!(yours.contains(&(&json!("Grim"), &json!(true))), "{around}");

    assert_eq!(short["hit_points"], "8 of 8 and 3 temporary", "{short}");
    assert_eq!(short["armor_class"], 10);
    assert_eq!(short["senses"], "darkvision 60 ft");
    assert_eq!(
        short["defences"],
        json!(["resists poison", "immune to charmed"])
    );
    assert_eq!(short["abilities"][0], "str 10 (+0)");
    assert_eq!(short["carries"], json!(["5 x Torch", "Rope"]));
    assert_eq!(
        short["left"],
        json!(["Second Wind: 1 of 1", "Hit dice (d6): 2 of 2"])
    );
    assert!(
        short.get("spells").is_none(),
        "nothing is said about nothing"
    );
    let (short, full) = (short.to_string().len(), full.to_string().len());
    assert!(short * 10 < full, "{short} against {full}");
}

#[tokio::test]
async fn a_feature_spends_the_uses_it_is_tied_to() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let uses = ResourceId::new();
    let mut monk = StatblockBuilder::character();
    monk.abilities(Abilities::all(10))
        .hp(8, 8)
        .resource(Resource {
            id: uses,
            name: "Ki points".to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::Const(2),
            current: 2,
            recharge: Recharge::Short,
        })
        .feature(FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Class,
            name: "Flurry of Blows".to_owned(),
            reference: None,
            text: None,
            resource_id: Some(uses),
            modifiers: Vec::new(),
            ext: Ext::default(),
        });
    let monk = monk.build_entity(EntityKind::Pc, EntityId::new(), "Lin", table.agent);
    let monk = AnyEntity::from(monk.expect("abilities and hit points are set"));
    let entity = Box::new(monk);
    table
        .run(table.agent, Command::CreateEntity { entity })
        .await;
    table.gets(table.grim, "Potion", 2).await;

    // Act
    let flurry = json!({"what": "flurry of blows", "creature": "Lin"});
    let flurry = agent.call("use", flurry).await.expect("it has uses");
    let potions = json!({"what": "potion", "amount": 2, "creature": "Grim"});
    let potions = agent.call("use", potions).await;
    let healed = json!({"kind": "healing", "amount": 3, "creature": "Lin"});
    let healed = agent.call("change_hp", healed).await.expect("its own");

    // Assert
    assert!(
        flurry.to_string().contains("1 left of Ki points"),
        "{flurry}"
    );
    assert!(
        potions
            .expect_err("each is a use of its own")
            .contains("one at a time")
    );
    assert!(
        healed["notes"].to_string().contains("stay as they were"),
        "{healed}"
    );
}
