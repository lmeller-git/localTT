//! Target test for effects on targets (RFC-0007), as a client uses them.
//!
//! A player says what hits whom, the engine rolls, and nothing happens to
//! anybody until the DM applies it. Targets are always a list of creatures, so
//! a map can fill it in later.

use std::collections::VecDeque;

use localtt_adapter::store::memory::MemoryStore;
use localtt_core::{
    builders::literal::{dice_pool, stat},
    types::{
        Ability,
        AmountKind,
        AnyEntity,
        AttackKind,
        DamageType,
        DiceExpr,
        DiceResult,
        Effect,
        EffectAmount,
        EffectCheck,
        EffectId,
        EntityId,
        InitiativeEntry,
        OverrideValue,
        PlayerId,
        RollMode,
        StatblockEntity,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    commands::{Command, CommandEnv, HpResult},
    content::{EmptyReference, ReferenceSource},
    dice::{self, RollPlan},
    error::EngineError,
    ports::{
        rng::Rng,
        store::{CampaignStore, StatePatch},
    },
    services::{self, EffectView, SaveView},
    state::LoadedCampaign,
    testing::BoundExecutor,
};
use localtt_integration::fixtures::{self, Party};

/// Dice that fall as the test says. The order is part of the contract: what
/// everyone shares first, then target by target.
struct ScriptedEnv {
    script: VecDeque<u32>,
}

impl Rng for ScriptedEnv {
    fn roll_die(&mut self, sides: u32) -> u32 {
        let value = self
            .script
            .pop_front()
            .expect("the script has a value left");
        assert!((1..=sides).contains(&value), "{value} is not on a d{sides}");
        value
    }
}

impl CommandEnv for ScriptedEnv {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(1_750_000_000)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &EmptyReference
    }

    fn roll(&mut self, plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Ok(dice::roll(plan, self))
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Aria against two goblins that she sees and one that hides.
struct Fight {
    party: Party,
    seen: [EntityId; 2],
    hidden: EntityId,
    store: MemoryStore,
}

impl Fight {
    fn new() -> Self {
        let mut party = fixtures::party();
        let goblins = [("Goblin 1", false), ("Goblin 2", false), ("Lurker", true)]
            .map(|(name, hidden)| (goblin(party.dm, name), hidden));
        party.campaign.initiative.entries = goblins
            .iter()
            .map(|(goblin, hidden)| InitiativeEntry {
                entity: goblin.id,
                name: goblin.name.clone(),
                owner: party.dm,
                value: 10,
                hidden: *hidden,
            })
            .collect();
        let [first, second, hidden] = goblins.each_ref().map(|(goblin, _)| goblin.id);

        let mut entities = party.entities();
        entities.extend(goblins.map(|(goblin, _)| AnyEntity::from(goblin)));
        entities.sort_by_key(AnyEntity::id);
        let mut store = MemoryStore::new();
        store
            .apply(&StatePatch {
                campaign: Some(&party.campaign),
                upserts: entities.iter().collect(),
                removals: Vec::new(),
                feed_appends: Vec::new(),
                feed_keep_from: None,
            })
            .expect("a fresh store accepts the seed");
        Self {
            party,
            seen: [first, second],
            hidden,
            store,
        }
    }

    /// The table, with dice that fall as `script` says.
    fn table(&mut self, script: &[u32]) -> Table<'_> {
        let state = LoadedCampaign::from_snapshot(self.store.load().expect("it was just seeded"));
        let env = ScriptedEnv {
            script: script.iter().copied().collect(),
        };
        Table(BoundExecutor::new(
            Box::new(state),
            &mut self.store,
            Box::new(env),
        ))
    }
}

/// A goblin with 40 hit points, armor class 15 and +2 on Dexterity saves.
fn goblin(owner: PlayerId, name: &str) -> StatblockEntity {
    let mut goblin = fixtures::goblin(owner);
    goblin.id = EntityId::new();
    goblin.name = name.to_owned();
    goblin.body.hp.max = 40;
    goblin.body.hp.current = 40;
    goblin
        .body
        .overrides
        .insert(stat("ac").expect("a stat"), OverrideValue::Int(15));
    goblin
}

struct Table<'a>(BoundExecutor<'a>);

impl Table<'_> {
    fn act(&mut self, actor: PlayerId, command: Command) -> Result<(), EngineError> {
        self.0.execute_as(actor, &command).map(|_| ())
    }

    fn waiting(&self, viewer: PlayerId) -> Vec<EffectView> {
        services::effects(self.0.state(), &EmptyReference, viewer).expect("a member may ask")
    }

    /// The one effect that `viewer` sees.
    fn only(&self, viewer: PlayerId) -> EffectView {
        let mut waiting = self.waiting(viewer);
        assert_eq!(waiting.len(), 1);
        waiting.remove(0)
    }

    fn hp(&self, id: EntityId) -> i32 {
        let entity = self.0.state().entity(id).expect("the store answers");
        let Some(AnyEntity::Statblock(creature)) = entity else {
            panic!("{id} is a creature");
        };
        creature.body.hp.current
    }
}

fn damage(dice: DiceExpr, kind: DamageType) -> EffectAmount {
    EffectAmount {
        kind: AmountKind::Damage,
        damage_type: Some(kind),
        dice,
    }
}

/// 8d6 fire, half after a Dexterity save against 15.
fn fireball() -> Effect {
    Effect {
        name: "Fireball".to_owned(),
        check: EffectCheck::Save {
            ability: Ability::Dexterity,
            dc: 15,
            half: true,
        },
        amounts: vec![damage(dice_pool(8, 6), DamageType::Fire)],
    }
}

/// The dice of a fireball that deals 28.
const FIRE_28: [u32; 8] = [6, 5, 4, 3, 3, 3, 2, 2];

/// +7 to hit for 1d10 fire.
fn fire_bolt() -> Effect {
    Effect {
        name: "Fire Bolt".to_owned(),
        check: EffectCheck::Attack {
            kind: AttackKind::Spell,
            bonus: 7,
            mode: RollMode::Normal,
            ammunition: None,
        },
        amounts: vec![damage(dice_pool(1, 10), DamageType::Fire)],
    }
}

fn propose(entity: Option<EntityId>, effect: Effect, targets: &[EntityId]) -> Command {
    Command::ProposeEffect {
        entity,
        effect,
        targets: targets.to_vec(),
        audience: None,
    }
}

/// Applies what the DM sees, unchanged.
fn apply_as_shown(view: &EffectView) -> Command {
    Command::SettleEffect {
        effect: view.id,
        results: view
            .targets
            .iter()
            .filter_map(|target| target.result)
            .collect(),
    }
}

fn hurt(entity: EntityId, damage: i32) -> HpResult {
    HpResult {
        entity,
        damage,
        healing: 0,
        temp_hp: 0,
    }
}

#[test]
fn a_fireball_waits_for_the_dm_and_then_hits_everyone_at_once() {
    // Arrange
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, second] = fight.seen;
    // One roll for the damage, then a failed and a successful save.
    let script = [&FIRE_28[..], &[5, 18]].concat();
    let mut table = fight.table(&script);

    // Act
    table
        .act(player, propose(Some(aria), fireball(), &[first, second]))
        .expect("she sees both");

    // Assert: nothing has happened yet, and the DM sees what would.
    assert_eq!((table.hp(first), table.hp(second)), (40, 40));
    let seen = table.only(dm);
    let results: Vec<_> = seen.targets.iter().map(|target| target.result).collect();
    assert_eq!(results, [Some(hurt(first, 28)), Some(hurt(second, 14))]);

    // Act / Assert: one command changes everybody.
    table.act(dm, apply_as_shown(&seen)).expect("the DM may");
    assert_eq!((table.hp(first), table.hp(second)), (12, 26));
    assert!(table.waiting(dm).is_empty());
}

#[test]
fn the_dm_has_the_last_word_on_every_number() {
    // Arrange
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, second] = fight.seen;
    let script = [&FIRE_28[..], &[5, 5]].concat();
    let mut table = fight.table(&script);
    table
        .act(player, propose(Some(aria), fireball(), &[first, second]))
        .expect("she sees both");
    let effect = table.only(dm).id;

    // Act: the first resists fire, and the second was out of reach after all.
    let results = vec![hurt(first, 14)];
    table
        .act(dm, Command::SettleEffect { effect, results })
        .expect("any amount is fine");

    // Assert
    assert_eq!((table.hp(first), table.hp(second)), (26, 40));
}

#[test]
fn applying_twice_hurts_once() {
    // Arrange: the DM has two windows open, and both show the fireball.
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, _] = fight.seen;
    let script = [&FIRE_28[..], &[5]].concat();
    let mut table = fight.table(&script);
    table
        .act(player, propose(Some(aria), fireball(), &[first]))
        .expect("she sees it");
    let (left, right) = (table.only(dm), table.only(dm));

    // Act
    table
        .act(dm, apply_as_shown(&left))
        .expect("the first counts");
    let again = table.act(dm, apply_as_shown(&right));

    // Assert
    assert!(matches!(again, Err(EngineError::EffectNotFound { effect }) if effect == right.id));
    assert_eq!(table.hp(first), 12);
}

#[test]
fn a_player_sees_their_rolls_but_neither_saves_nor_results() {
    // Arrange
    let mut fight = Fight::new();
    let (player, aria) = (fight.party.player, fight.party.pc.id);
    let [first, _] = fight.seen;
    let script = [&FIRE_28[..], &[5]].concat();
    let mut table = fight.table(&script);

    // Act
    table
        .act(player, propose(Some(aria), fireball(), &[first]))
        .expect("she sees it");

    // Assert
    let seen = table.only(player);
    assert_eq!(seen.name, "Fireball");
    assert_eq!(seen.targets[0].name, "Goblin 1");
    assert_eq!(seen.targets[0].amounts[0].total, 28);
    assert_eq!(seen.targets[0].save, Some(SaveView::Secret));
    assert_eq!(seen.targets[0].result, None);
    let feed = services::feed_after(table.0.state(), player, None, 10);
    assert_eq!(feed.len(), 1, "the damage, and not the save");
}

#[test]
fn only_the_dm_applies_and_a_player_can_take_back_their_own() {
    // Arrange
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, _] = fight.seen;
    let script = [&FIRE_28[..], &[5]].concat();
    let mut table = fight.table(&script);
    table
        .act(player, propose(Some(aria), fireball(), &[first]))
        .expect("she sees it");
    let effect = table.only(player).id;

    // Act / Assert
    let results = vec![hurt(first, 28)];
    let refused = table.act(player, Command::SettleEffect { effect, results });
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    table
        .act(player, Command::WithdrawEffect { effect })
        .expect("it is hers");
    assert!(table.waiting(dm).is_empty());
    assert_eq!(table.hp(first), 40);
}

#[test]
fn a_creature_that_the_player_cannot_see_is_not_there() {
    // Arrange: no dice, because nothing may be rolled.
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let ([first, _], hidden) = (fight.seen, fight.hidden);
    let mut table = fight.table(&[]);

    // Act: a hidden goblin and one that never was get the same answer.
    let nobody = EntityId::new();
    let hiding = table.act(player, propose(Some(aria), fireball(), &[first, hidden]));
    let missing = table.act(player, propose(Some(aria), fireball(), &[first, nobody]));

    // Assert
    assert!(matches!(hiding, Err(EngineError::NotFound { entity, .. }) if entity == hidden));
    assert!(matches!(missing, Err(EngineError::NotFound { entity, .. }) if entity == nobody));
    assert!(table.waiting(dm).is_empty());
}

#[test]
fn the_dm_adds_a_hidden_creature_without_telling() {
    // Arrange
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let ([first, second], hidden) = (fight.seen, fight.hidden);
    // Two saves for the player's targets, then one for the creature that is new.
    let script = [&FIRE_28[..], &[5, 18, 4]].concat();
    let mut table = fight.table(&script);
    table
        .act(player, propose(Some(aria), fireball(), &[first, second]))
        .expect("she sees both");
    let effect = table.only(dm).id;

    // Act: the second was not in the fire, the hidden one was.
    let targets = vec![first, hidden];
    table
        .act(dm, Command::AimEffect { effect, targets })
        .expect("the DM may");

    // Assert: the damage and the save that were rolled stay.
    let results: Vec<_> = table
        .only(dm)
        .targets
        .iter()
        .map(|target| target.result)
        .collect();
    assert_eq!(results, [Some(hurt(first, 28)), Some(hurt(hidden, 28))]);
    let seen = table.only(player);
    assert_eq!(seen.targets.len(), 1);
    assert_eq!(seen.targets[0].entity, first);
}

#[test]
fn every_attack_rolls_for_itself() {
    // Arrange: three rays, two of them at the same goblin.
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, second] = fight.seen;
    // 8 + 7 meets the armor class, 7 + 7 does not, and a 20 rolls two dice.
    let mut table = fight.table(&[8, 6, 7, 9, 20, 5, 4]);

    // Act
    table
        .act(
            player,
            propose(Some(aria), fire_bolt(), &[first, second, first]),
        )
        .expect("she sees both");

    // Assert
    let seen = table.only(dm);
    let results: Vec<_> = seen.targets.iter().map(|target| target.result).collect();
    assert_eq!(
        results,
        [
            Some(hurt(first, 6)),
            Some(hurt(second, 0)),
            Some(hurt(first, 9)),
        ]
    );
    table.act(dm, apply_as_shown(&seen)).expect("the DM may");
    assert_eq!((table.hp(first), table.hp(second)), (25, 40));
}

#[test]
fn an_attack_is_compared_with_the_armor_class_of_the_moment() {
    // Arrange: 8 + 7 hits 15.
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, _] = fight.seen;
    let mut table = fight.table(&[8, 6]);
    table
        .act(player, propose(Some(aria), fire_bolt(), &[first]))
        .expect("she sees it");
    assert_eq!(table.only(dm).targets[0].result, Some(hurt(first, 6)));

    // Act: the goblin raises a shield before the DM applies it.
    let raise = Command::SetOverride {
        entity: first,
        stat: stat("ac").expect("a stat"),
        value: Some(OverrideValue::Int(20)),
        expected_rev: None,
    };
    table.act(dm, raise).expect("the DM may");

    // Assert
    assert_eq!(table.only(dm).targets[0].result, Some(hurt(first, 0)));
}

#[test]
fn darts_need_no_roll_to_hit_and_each_has_its_own_damage() {
    // Arrange
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let [first, second] = fight.seen;
    let darts = Effect {
        name: "Magic Missile".to_owned(),
        check: EffectCheck::None { each: true },
        amounts: vec![damage(dice_pool(1, 4), DamageType::Force)],
    };
    let mut table = fight.table(&[4, 1, 2]);

    // Act
    table
        .act(player, propose(Some(aria), darts, &[first, first, second]))
        .expect("she sees both");
    let seen = table.only(dm);
    table.act(dm, apply_as_shown(&seen)).expect("the DM may");

    // Assert
    assert_eq!((table.hp(first), table.hp(second)), (35, 38));
}

#[test]
fn a_player_rolls_the_save_of_their_own_character() {
    // Arrange: falling rocks belong to nobody, so only the DM can propose them.
    let mut fight = Fight::new();
    let (dm, player, aria) = (fight.party.dm, fight.party.player, fight.party.pc.id);
    let rocks = Effect {
        name: "Falling rocks".to_owned(),
        amounts: vec![damage(dice_pool(2, 6), DamageType::Bludgeoning)],
        ..fireball()
    };
    let mut table = fight.table(&[5, 6]);
    let refused = table.act(player, propose(None, rocks.clone(), &[aria]));
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    table
        .act(dm, propose(None, rocks, &[aria]))
        .expect("the DM may");
    let waiting = table.only(player);
    assert_eq!(waiting.targets[0].save, Some(SaveView::Open));
    assert_eq!(table.only(dm).targets[0].result, None);

    // Act: she rolled a 16 at the table; without a number the engine rolls.
    table
        .act(
            player,
            Command::SaveAgainstEffect {
                effect: waiting.id,
                target: aria,
                total: Some(16),
            },
        )
        .expect("it is her character");

    // Assert: half of 11, rounded down.
    let seen = table.only(dm);
    assert_eq!(seen.targets[0].save, Some(SaveView::Rolled(16)));
    assert_eq!(seen.targets[0].result, Some(hurt(aria, 5)));
    let before = table.hp(aria);
    table.act(dm, apply_as_shown(&seen)).expect("the DM may");
    assert_eq!(table.hp(aria), before - 5);
}

#[test]
fn a_shared_roll_reaches_nobody_twice() {
    // Arrange
    let mut fight = Fight::new();
    let (player, aria) = (fight.party.player, fight.party.pc.id);
    let [first, _] = fight.seen;
    let mut table = fight.table(&[]);

    // Act
    let twice = table.act(player, propose(Some(aria), fireball(), &[first, first]));
    let nobody = table.act(player, propose(Some(aria), fireball(), &[]));

    // Assert
    assert!(matches!(twice, Err(EngineError::Malformed { .. })));
    assert!(matches!(nobody, Err(EngineError::Malformed { .. })));
}

#[test]
fn an_unknown_effect_cannot_be_applied() {
    // Arrange
    let mut fight = Fight::new();
    let dm = fight.party.dm;
    let effect = EffectId::new();
    let results = Vec::new();
    let mut table = fight.table(&[]);

    // Act
    let missing = table.act(dm, Command::SettleEffect { effect, results });

    // Assert
    assert!(matches!(missing, Err(EngineError::EffectNotFound { .. })));
}
