//! How an agent fights: attacks and spells that the DM judges, and the rolls that
//! everybody owes.

use localtt_core::types::{
    Ability,
    AttackEntry,
    AttackEntryId,
    ContentRef,
    Effect,
    EffectCheck,
    EffectId,
    EffectStep,
    EffectTargetId,
    Formula,
    Recharge,
    RefId,
    RefOrText,
    ResourceKind,
};
use localtt_engine::{
    commands::{NewSpell, SpellPlacement, StatblockEdit},
    effects::{HpResult, Verdict},
};

use super::*;

impl Table {
    async fn wields(&self, entity: EntityId, slug: &str, name: &str) {
        let item = InventoryItem::Ref(content(&format!("item/{slug}"), name));
        self.holds(entity, item, 1, ItemState::Equipped).await;
    }

    async fn holds(&self, entity: EntityId, item: InventoryItem, qty: i32, state: ItemState) {
        let command = Command::AddInventoryItem {
            entity,
            item: Box::new(item),
            qty,
            state,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            expected_rev: None,
        };
        self.run(self.session.actor(), command).await;
    }

    /// Teaches Grim a wizard's spell.
    async fn learns(&self, slug: &str, name: &str, level: u8, prepared: bool) {
        let command = Command::AddSpell {
            entity: self.grim,
            placement: SpellPlacement::New {
                source: RefOrText::Text("Wizard".to_owned()),
                ability: Ability::Intelligence,
            },
            spell: NewSpell {
                name: name.to_owned(),
                reference: Some(id(&format!("spell/{slug}"))),
                level: Some(level),
                prepared,
            },
            expected_rev: None,
        };
        self.run(self.session.actor(), command).await;
    }

    async fn has_slots(&self, level: i32, max: i32) {
        let command = Command::AddResource {
            entity: self.grim,
            name: format!("Level {level} slots"),
            kind: ResourceKind::SpellSlot { level },
            max: Formula::Const(max),
            current: None,
            recharge: Recharge::Long,
            expected_rev: None,
        };
        self.run(self.session.actor(), command).await;
    }

    /// The DM says that the latest effect reaches everybody.
    async fn lands(&self) -> EffectId {
        let dm = self.session.actor();
        let effects = self.session.app().effects(dm).await.expect("the DM");
        let effect = effects.last().expect("one waits");
        let verdict = |target: EffectTargetId| Verdict {
            target,
            landed: true,
        };
        let verdicts = effect.targets.iter().map(|target| verdict(target.id));
        let command = Command::JudgeEffect {
            effect: effect.id,
            verdicts: verdicts.collect(),
        };
        self.run(dm, command).await;
        effect.id
    }

    async fn gives_initiative(&self, order: &[(EntityId, i32)]) {
        for &(entity, value) in order {
            let hidden = Some(false);
            let command = Command::SetInitiative {
                entity,
                value,
                hidden,
            };
            self.run(self.session.actor(), command).await;
        }
    }

    async fn waiting(&self) -> usize {
        let effects = self.session.app().effects(self.session.actor()).await;
        effects.expect("the DM").len()
    }
}

fn id(path: &str) -> RefId {
    RefId::parse(&format!("fixture:{path}")).expect("an id")
}

fn content(path: &str, name: &str) -> ContentRef {
    ContentRef {
        id: id(path),
        name: name.to_owned(),
    }
}

fn lines(list: &Value) -> Vec<&str> {
    let lines = list.as_array().expect("a list").iter();
    lines.map(|line| line.as_str().expect("a line")).collect()
}

fn text(answer: &Value, field: &str) -> String {
    answer[field].to_string()
}

#[tokio::test]
async fn an_agent_attacks_and_rolls_the_damage_of_a_hit() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    agent.wait(0).await;

    // Act: a swing, and the DM says that it hits.
    let swing = json!({
        "with": "longsword", "targets": ["The assassin"], "two_handed": true, "mode": "advantage"
    });
    let swing = agent.call("attack", swing).await.expect("it is armed");
    let rolled = swing["rolled"][0].as_str().expect("a roll");
    assert!(
        rolled.starts_with("Longsword: the attack on The assassin: "),
        "{rolled}"
    );
    assert!(text(&swing, "notes").contains("`wait`"));
    assert!(
        agent.call("answer", json!({})).await.is_err(),
        "the DM is asked first"
    );
    table.lands().await;
    let damage = agent.wait(5).await;
    assert_eq!(
        lines(&damage["to_roll"]),
        ["Longsword: the amount for The assassin"]
    );

    // Act: a smite that does not read costs nothing, and then one that does.
    let wrong = json!({"extra_damage": "a lot"});
    assert!(agent.call("answer", wrong).await.is_err());
    let wrong = json!({"extra_dice": "1d4"});
    let wrong = agent.call("answer", wrong).await;
    assert!(wrong.expect_err("that is damage").contains("extra_damage"));
    let wrong = json!({"what": "Fireball"});
    assert!(agent.call("answer", wrong).await.is_err());
    let smite = json!({"what": "longsword", "extra_damage": "2d8 radiant"});
    let smite = agent.call("answer", smite).await.expect("it is open");

    // Assert
    let rolled = smite["rolled"][0].as_str().expect("a roll");
    assert!(
        rolled.contains(" slashing and ") && rolled.ends_with(" radiant"),
        "{rolled}"
    );
    assert!(
        agent.call("answer", json!({})).await.is_err(),
        "nothing is left"
    );
}

#[tokio::test]
async fn extra_damage_belongs_to_one_hit() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "shortbow", "Shortbow").await;
    let arrows = inline_item("Arrow");
    table.holds(table.grim, arrows, 1, ItemState::Carried).await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;

    let shots = json!({"with": "Shortbow", "targets": ["the assassin", "the assassin"]});
    let shots = agent.call("attack", shots).await.expect("it has a bow");
    assert_eq!(shots["rolled"].as_array().expect("a list").len(), 2);
    table.lands().await;
    let sneak = json!({"extra_damage": "1d6"});
    let sneak = agent.call("answer", sneak).await;
    assert!(sneak.expect_err("which one").contains("what"));
    let both = agent.call("answer", json!({})).await.expect("both hit");
    assert_eq!(both["rolled"].as_array().expect("a list").len(), 2);

    for wrong in [
        json!({"with": "Shortbow", "targets": []}),
        json!({"with": "Longsword", "targets": ["The assassin"]}),
        json!({"with": "Shortbow", "targets": ["Nobody"]}),
        json!({"with": "Shortbow", "targets": ["The assassin"], "creature": "Aria"}),
    ] {
        assert!(
            agent.call("attack", wrong.clone()).await.is_err(),
            "{wrong}"
        );
    }
}

#[tokio::test]
async fn a_written_attack_is_used_as_it_is_written() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let claws = |name: &str, bonus, damage: &str| AttackEntry {
        id: AttackEntryId::new(),
        name: name.to_owned(),
        bonus,
        damage_text: damage.to_owned(),
        from_inventory: None,
    };
    let edit = StatblockEdit {
        attacks: Some(vec![
            claws("Claws", Some(4), "1d6+2 slashing"),
            claws("Gaze", Some(4), "see the text"),
            claws("Roar", None, ""),
        ]),
        ..StatblockEdit::default()
    };
    let command = Command::EditStatblock {
        entity: table.grim,
        edit: Box::new(edit),
        expected_rev: None,
    };
    table.run(table.session.actor(), command).await;

    // Without a battle everybody in sight can be a target.
    let attack = |with| json!({"with": with, "targets": ["Grim"]});
    let claws = agent
        .call("attack", attack("claws"))
        .await
        .expect("written");
    assert!(!text(&claws, "notes").contains("no dice"));
    let gaze = agent.call("attack", attack("gaze")).await.expect("written");
    assert!(text(&gaze, "notes").contains("no dice"));
    assert!(agent.call("attack", attack("roar")).await.is_err());
}

#[tokio::test]
async fn an_agent_casts_what_it_can_pay_for() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.learns("cinder-fan", "Cinder Fan", 1, true).await;
    table.learns("fire-bolt", "Fire Bolt", 0, true).await;
    table.learns("shield", "Shield", 1, false).await;
    table.learns("recall", "Recall", 3, true).await;
    table.has_slots(1, 2).await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    agent.wait(0).await;
    let cast = async |arguments| agent.call("cast", arguments).await;

    // What would go wrong is told before anything is paid.
    for (wrong, why) in [
        (json!({"spell": "Cinder Fan"}), "targets"),
        (
            json!({"spell": "Cinder Fan", "targets": ["Nobody"]}),
            "Nobody",
        ),
        (
            json!({"spell": "Cinder Fan", "targets": [], "slot_level": 2}),
            "left: 1",
        ),
        (
            json!({"spell": "Cinder Fan", "targets": [], "ritual": true}),
            "ritual",
        ),
        (json!({"spell": "Recall"}), "no slot"),
        (
            json!({"spell": "Recall", "material": "Diamond", "anyway": true}),
            "Diamond",
        ),
        (json!({"spell": "Wish"}), "Wish"),
        (
            json!({"spell": "Cinder Fan", "targets": ["The assassin"], "extra_dice": "1d4"}),
            "no attack",
        ),
    ] {
        let refused = cast(wrong.clone()).await.expect_err("it is refused");
        assert!(refused.contains(why), "{wrong}: {refused}");
    }

    // Act: fire at somebody, who counts once.
    let fan = json!({"spell": "cinder fan", "targets": ["The assassin", "The assassin"]});
    let fan = cast(fan).await.expect("there is a slot");
    let rolled = fan["rolled"][0].as_str().expect("the damage");
    assert!(
        rolled.starts_with("Cinder Fan: the amount for everybody: "),
        "{rolled}"
    );
    assert!(rolled.ends_with(" fire"), "{rolled}");
    assert!(
        text(&fan, "changed").contains("1 left of Level 1 slots"),
        "{fan}"
    );
    assert_eq!(table.waiting().await, 1);

    let bolt = json!({
        "spell": "Fire Bolt", "targets": ["The assassin"], "mode": "disadvantage",
        "extra_dice": "1d4", "takes": "bonus_action"
    });
    let bolt = cast(bolt).await.expect("a cantrip is free");
    assert!(
        text(&bolt, "rolled").contains("the attack on The assassin"),
        "{bolt}"
    );
    assert!(bolt.get("changed").is_none(), "{bolt}");

    // A spell without rolls, one at nobody, and one against all reason.
    let shield = cast(json!({"spell": "Shield", "slot_level": 1})).await;
    let shield = text(&shield.expect("the last slot"), "notes");
    assert!(
        shield.contains("prepared") && shield.contains("text"),
        "{shield}"
    );
    let spent = cast(json!({"spell": "Cinder Fan", "targets": []})).await;
    assert!(spent.expect_err("no slot").contains("No slot"));
    let forced = json!({"spell": "Cinder Fan", "targets": [], "anyway": true});
    assert!(
        cast(forced)
            .await
            .expect("it insists")
            .get("rolled")
            .is_none()
    );
    assert_eq!(table.waiting().await, 2);
}

#[tokio::test]
async fn an_agent_saves_against_the_dm() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let master = table.agent(DM).await;
    table.learns("cinder-fan", "Cinder Fan", 1, true).await;
    let spell = json!({
        "spell": "Cinder Fan", "creature": "Grim", "targets": ["Grim"], "anyway": true
    });
    assert!(
        master.call("cast", spell).await.is_err(),
        "the DM does not play Grim"
    );
    let blast = Effect {
        name: "Blast".to_owned(),
        qualities: BTreeSet::new(),
        steps: vec![EffectStep::new(
            EffectCheck::Save {
                ability: Ability::Dexterity,
                dc: 13,
                half: true,
            },
            Vec::new(),
        )],
    };
    let blast = Command::ProposeEffect {
        entity: None,
        effect: blast,
        targets: vec![table.grim],
        audience: None,
        spends: None,
    };
    table.run(table.session.actor(), blast.clone()).await;

    let save = agent.wait(5).await;
    assert_eq!(lines(&save["to_roll"]), ["Grim: DEX save, DC 13 (Blast)"]);
    let extra = json!({"extra_damage": "1d6"});
    assert!(
        agent.call("answer", extra).await.is_err(),
        "a save has no damage"
    );
    let unread = json!({"extra_dice": "a d4 or so"});
    let unread = agent.call("answer", unread).await;
    assert!(unread.expect_err("no dice").contains("extra_dice"));
    let save = json!({"what": "blast", "mode": "normal", "extra_dice": "1d4"});
    let save = agent.call("answer", save).await;
    let save = save.expect("its own creature");

    let rolled = save["rolled"][0].as_str().expect("a roll");
    assert!(
        rolled.starts_with("Grim: DEX save, DC 13 (Blast): "),
        "{rolled}"
    );
    assert_eq!(agent.wait(0).await.get("to_roll"), None);

    // One die is for one of two saves.
    for _ in 0..2 {
        table.run(table.session.actor(), blast.clone()).await;
    }
    let die = agent.call("answer", json!({"extra_dice": "1d4"})).await;
    assert!(die.expect_err("which one").contains("what"));
}

#[tokio::test]
async fn creatures_with_the_same_name_can_be_told_apart() {
    let table = Table::set(true).await;
    let dm = table.session.actor();
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    let one = table.creature(dm, EntityKind::Npc, "Goblin").await;
    let other = table.creature(dm, EntityKind::Npc, "Goblin").await;
    table
        .gives_initiative(&[(one, 9), (other, 8), (table.grim, 2)])
        .await;

    let around = agent.call("look", json!({})).await.expect("the overview");
    let order = around["battle"]["order"].as_array().expect("a list");
    let order: Vec<_> = order.iter().map(|it| it["name"].as_str()).collect();
    let second = order[1].expect("a name");
    assert_eq!(second, format!("Goblin ({other})"));
    let attack = |target: &str| json!({"with": "Longsword", "targets": [target]});

    assert!(agent.call("attack", attack("Goblin")).await.is_err());
    agent
        .call("attack", attack(second))
        .await
        .expect("that one");

    let effects = table.session.app().effects(dm).await.expect("the DM");
    assert_eq!(effects[0].targets[0].entity, other);
}

#[tokio::test]
async fn an_agent_hears_how_its_attack_ended() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    agent.wait(0).await;
    let attack = json!({"with": "Longsword", "targets": ["The assassin"]});
    agent.call("attack", attack).await.expect("it is armed");
    assert_eq!(agent.wait(0).await["news"], json!([]), "it knows its roll");

    // Act: the DM lets it miss.
    let dm = table.session.actor();
    let effects = table.session.app().effects(dm).await.expect("the DM");
    let effect = effects.last().expect("one waits");
    let verdicts = effect.targets.iter().map(|target| Verdict {
        target: target.id,
        landed: false,
    });
    let judge = Command::JudgeEffect {
        effect: effect.id,
        verdicts: verdicts.collect(),
    };
    table.run(dm, judge).await;
    let settle = Command::SettleEffect {
        effect: effect.id,
        results: vec![HpResult {
            entity: table.assassin,
            damage: 0,
            healing: 0,
            temp_hp: 0,
            exhaustion: 0,
        }],
        next: Vec::new(),
    };
    table.run(dm, settle).await;
    let happened = agent.wait(20).await;

    // Assert
    let news = lines(&happened["news"]);
    assert_eq!(news, ["Grim: Longsword. Missed: The assassin."]);
}

#[tokio::test]
async fn an_agent_ends_its_turn() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let nobody = agent.call("end_turn", json!({})).await;
    assert!(nobody.expect_err("no battle").contains("nobody's turn"));
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    let dm = table.session.actor();
    table.run(dm, Command::AdvanceInitiative).await;
    assert_eq!(agent.wait(20).await["your_turn"], "Grim");

    // Act
    let ended = agent.call("end_turn", json!({})).await;
    let ended = ended.expect("it is its turn");

    // Assert
    let told = "The turn of Grim is over. Now it is the turn of The assassin.";
    assert_eq!(ended["notes"], json!([told]));
    assert!(agent.wait(0).await.get("your_turn").is_none());
    let again = agent.call("end_turn", json!({})).await;
    assert!(
        again
            .expect_err("the DM plays that one")
            .contains("The assassin")
    );
    let master = table.agent(DM).await;
    master
        .call("end_turn", json!({}))
        .await
        .expect("its creature");
    assert_eq!(agent.wait(20).await["your_turn"], "Grim", "round two");

    // A hidden creature comes next, and nothing says so.
    let hide = Command::SetInitiative {
        entity: table.assassin,
        value: 5,
        hidden: Some(true),
    };
    table.run(dm, hide).await;
    let ended = agent.call("end_turn", json!({})).await;
    let ended = ended.expect("it is its turn");
    assert_eq!(ended["notes"], json!(["The turn of Grim is over."]));
    assert!(agent.wait(0).await.get("your_turn").is_none(), "not twice");
    let again = agent.call("end_turn", json!({})).await;
    assert!(again.expect_err("once is enough").contains("already"));
    table.run(dm, Command::AdvanceInitiative).await;
    assert_eq!(agent.wait(20).await["your_turn"], "Grim", "round three");
}

#[tokio::test]
async fn an_agent_sees_how_its_opponents_are_doing() {
    // Arrange: the assassin has 8 hit points and a closed sheet.
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    agent.wait(0).await;
    let hurt = Command::ApplyDamage {
        entity: table.assassin,
        amount: 5,
        expected_rev: None,
    };

    // Act
    table.run(table.session.actor(), hurt).await;
    let happened = agent.wait(0).await;
    let around = agent.call("look", json!({})).await.expect("the overview");

    // Assert
    assert_eq!(happened["news"], json!(["The assassin is bloodied."]));
    let order = json!([
        {"name": "Grim", "health": "unhurt"},
        {"name": "The assassin", "health": "bloodied"},
    ]);
    assert_eq!(around["battle"]["order"], order);
    assert_eq!(agent.wait(0).await["news"], json!([]), "it is told once");
}

#[tokio::test]
async fn a_die_of_somebody_else_counts_for_the_roll_to_hit() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    let swing =
        |dice: &str| json!({"with": "Longsword", "targets": ["The assassin"], "extra_dice": dice});

    // Act and assert: dice that do not read attack nobody.
    let unread = agent.call("attack", swing("bardic")).await;
    assert!(unread.expect_err("no dice").contains("extra_dice"));
    assert_eq!(table.waiting().await, 0);

    // Act: a bonus that no die of the sheet could reach.
    let swing = agent
        .call("attack", swing("+1000"))
        .await
        .expect("it reads");

    // Assert
    let rolled = swing["rolled"][0].as_str().expect("a roll");
    let words = rolled.rsplit(": ").next().expect("the result");
    let total = words.split(' ').next().expect("a number");
    assert!(total.parse::<i32>().expect("a number") > 990, "{rolled}");
}

#[tokio::test]
async fn an_agent_knows_what_is_left_of_its_turn() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    let nowhere = agent.call("spend_turn", json!({"what": "action"})).await;
    assert!(nowhere.expect_err("no battle").contains("no battle"));
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    let dm = table.session.actor();
    table.run(dm, Command::AdvanceInitiative).await;
    let turn = agent.wait(20).await;
    assert_eq!(turn["you_have"], "1 action, 1 bonus action and 1 reaction");

    // Act and assert: an attack, a dagger in the other hand, and one too many.
    let swing = json!({"with": "Longsword", "targets": ["The assassin"]});
    let first = agent.call("attack", swing.clone()).await.expect("armed");
    let left = "Until the next turn you have 1 bonus action and 1 reaction.";
    assert!(text(&first, "notes").contains(left), "{first}");
    let mut other = swing.clone();
    other["takes"] = json!("bonus_action");
    let other = agent.call("attack", other).await.expect("armed");
    assert!(text(&other, "notes").contains("you have 1 reaction."));
    let third = agent.call("attack", swing.clone()).await.expect("no wall");
    assert!(text(&third, "notes").contains("Grim has no attack left"));
    let mut free = swing.clone();
    free["takes"] = json!("nothing");
    let free = agent.call("attack", free).await.expect("armed");
    assert!(!text(&free, "notes").contains("no attack left"));

    let spend = async |what: &str, change: &str| {
        let what = json!({"what": what, "change": change});
        agent.call("spend_turn", what).await
    };
    let none = spend("action", "spend").await;
    assert!(none.expect_err("it is gone").contains("No action is left"));
    let more = spend("action", "gain").await.expect("a feature");
    assert!(text(&more, "notes").contains("1 action and 1 reaction"));
    let dash = spend("action", "spend").await.expect("there is one");
    assert!(text(&dash, "notes").contains("you have 1 reaction."));
    let back = spend("bonus_action", "give_back").await.expect("a slip");
    assert!(text(&back, "notes").contains("1 bonus action and 1 reaction"));

    // Act and assert: in the turn of somebody else it is the reaction.
    agent.call("end_turn", json!({})).await.expect("its turn");
    let mut ready = swing;
    ready["takes"] = json!("reaction");
    let ready = agent.call("attack", ready).await.expect("armed");
    assert!(text(&ready, "notes").contains("you have 1 bonus action."));
    assert!(agent.wait(0).await.get("you_have").is_none());
}

#[tokio::test]
async fn an_attack_goes_through_without_the_dm() {
    // Arrange
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.wields(table.grim, "longsword", "Longsword").await;
    let dm = table.session.actor();
    table
        .gives_initiative(&[(table.grim, 12), (table.assassin, 5)])
        .await;
    let automatic = Command::SetAutomaticEffects { on: true };
    table.run(dm, automatic).await;
    let armor = async |class: i32| {
        let command = Command::SetOverride {
            entity: table.assassin,
            stat: StatKey::Known(KnownStat::Ac),
            value: Some(OverrideValue::Int(class)),
            expected_rev: None,
        };
        table.run(dm, command).await;
    };
    // A natural 1 misses and a natural 20 hits whatever the armor class is.
    let strike = async |outcome: &str| {
        for _ in 0..50 {
            let swing = json!({"with": "Longsword", "targets": ["The assassin"]});
            let done = agent.call("attack", swing).await.expect("armed");
            if text(&done, "notes").contains(outcome) {
                return done;
            }
            let _ = agent.call("answer", json!({})).await;
        }
        panic!("no roll of 50 was {outcome:?}");
    };

    // Act
    armor(1).await;
    let hit = strike("To roll now with `answer`").await;

    // Assert: the damage is next, and the agent can add to it.
    let notes = text(&hit, "notes");
    assert!(notes.contains("extra_damage"), "{hit}");
    assert!(!notes.contains("The DM says"), "{hit}");
    assert!(text(&hit, "rolled").contains("the attack on The assassin"));
    assert_eq!(table.waiting().await, 1, "the damage is open");

    // Act
    let smite = json!({"extra_damage": "1d4 radiant"});
    let damage = agent.call("answer", smite).await.expect("it is owed");

    // Assert
    assert_eq!(table.waiting().await, 0, "it is applied");
    assert!(!text(&damage, "rolled").is_empty(), "{damage}");
    let notes = text(&damage, "notes");
    assert!(notes.contains("Hit: The assassin"), "{damage}");
    assert!(
        !notes.contains(" damage"),
        "what a monster loses is for the DM: {damage}"
    );

    // Act: a miss is over at once, and its roll is still told.
    armor(1000).await;
    let missed = strike("Missed: The assassin").await;

    // Assert
    assert!(!text(&missed, "rolled").is_empty(), "{missed}");
    let notes = text(&missed, "notes");
    assert!(!notes.contains("The DM says"), "{missed}");
    assert!(!notes.contains("To roll now"), "{missed}");
}
