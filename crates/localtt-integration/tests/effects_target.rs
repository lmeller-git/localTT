//! Target test for effects on targets (RFC-0007), as a client uses them.
//!
//! A player says what hits whom, everyone gives the rolls they owe, and nothing
//! happens to anybody until the DM applies it. The engine rolls only when it is
//! told to. Targets are always a list of creatures, so a map can fill it in
//! later.

use std::collections::{BTreeSet, VecDeque};

use localtt_adapter::store::memory::MemoryStore;
use localtt_core::{
    builders::literal::{dice_pool, stat},
    types::{
        Ability,
        AclEntry,
        AclLevel,
        AmountKind,
        AnyEntity,
        AttackKind,
        AttackQuality,
        D20Result,
        DamageType,
        Defence,
        Defences,
        DiceExpr,
        DiceResult,
        Effect,
        EffectAmount,
        EffectCheck,
        EffectId,
        EffectStep,
        EffectTargetId,
        EntityId,
        FeedPayload,
        InitiativeEntry,
        OverrideValue,
        PlayerId,
        RolledAmount,
        StatblockEntity,
        TurnUse,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    commands::{Command, CommandEnv, Event, StatblockEdit},
    content::{EmptyReference, ReferenceSource},
    dice::{self, RollPlan},
    effects::{AmountRoll, CheckRoll, EffectAnswer, EffectView, HpResult, RollView, Verdict},
    error::EngineError,
    ports::{
        rng::Rng,
        store::{CampaignStore, StatePatch},
    },
    services,
    state::LoadedCampaign,
    testing::BoundExecutor,
};
use localtt_integration::fixtures::{self, Party};

/// Dice that fall as the test says. A test without a script proves that the
/// engine rolled nothing.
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

/// Who plays.
struct Cast {
    dm: PlayerId,
    player: PlayerId,
    aria: EntityId,
}

/// Aria against two goblins that she sees and one that hides.
struct Fight {
    cast: Cast,
    seen: [EntityId; 2],
    hidden: EntityId,
    store: MemoryStore,
}

impl Fight {
    fn new() -> Self {
        let mut party: Party = fixtures::party();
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
                turn: TurnUse::default(),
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
                ..StatePatch::default()
            })
            .expect("a fresh store accepts the seed");
        let cast = Cast {
            dm: party.dm,
            player: party.player,
            aria: party.pc.id,
        };
        Self {
            cast,
            seen: [first, second],
            hidden,
            store,
        }
    }

    /// Who plays, the goblins, and the table with dice that fall as `script` says.
    fn start(&mut self, script: &[u32]) -> (&Cast, [EntityId; 2], EntityId, Table<'_>) {
        let state = LoadedCampaign::from_snapshot(self.store.load().expect("it was just seeded"));
        let env = ScriptedEnv {
            script: script.iter().copied().collect(),
        };
        let table = Table(BoundExecutor::new(
            Box::new(state),
            &mut self.store,
            Box::new(env),
        ));
        (&self.cast, self.seen, self.hidden, table)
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

    fn answer(&mut self, actor: PlayerId, effect: EffectId, answers: Vec<EffectAnswer>) {
        self.act(actor, Command::AnswerEffect { effect, answers })
            .expect("the actor owes these rolls");
    }

    /// The fireball at `targets`: 28 damage, and the saves in the same order.
    fn burn(&mut self, cast: &Cast, targets: &[EntityId], saves: &[i32]) -> EffectId {
        self.act(cast.player, propose(Some(cast.aria), fireball(), targets))
            .expect("she sees them");
        let view = self.only(cast.dm);
        self.answer(cast.player, view.id, vec![shared(28)]);
        let saves = view
            .targets
            .iter()
            .zip(saves)
            .map(|(target, save)| check(target.id, *save))
            .collect();
        self.answer(cast.dm, view.id, saves);
        view.id
    }

    fn hp(&self, id: EntityId) -> i32 {
        let entity = self.0.state().entity(id).expect("the store answers");
        let Some(AnyEntity::Statblock(creature)) = entity else {
            panic!("{id} is a creature");
        };
        creature.body.hp.current
    }
}

fn amount(dice: DiceExpr, kind: DamageType) -> EffectAmount {
    EffectAmount {
        kind: AmountKind::Damage,
        damage_type: Some(kind),
        dice,
    }
}

fn one_step(name: &str, check: EffectCheck, amounts: Vec<EffectAmount>) -> Effect {
    Effect {
        name: name.to_owned(),
        qualities: BTreeSet::new(),
        steps: vec![EffectStep::new(check, amounts)],
    }
}

/// 8d6 fire, half after a Dexterity save against 15.
fn fireball() -> Effect {
    let check = EffectCheck::Save {
        ability: Ability::Dexterity,
        dc: 15,
        half: true,
    };
    one_step(
        "Fireball",
        check,
        vec![amount(dice_pool(8, 6), DamageType::Fire)],
    )
}

fn attack(bonus: i32) -> EffectCheck {
    EffectCheck::Attack {
        kind: AttackKind::Spell,
        bonus,
        ammunition: None,
    }
}

/// +7 to hit for 1d10 fire.
fn fire_bolt() -> Effect {
    let fire = amount(dice_pool(1, 10), DamageType::Fire);
    one_step("Fire Bolt", attack(7), vec![fire])
}

fn propose(entity: Option<EntityId>, effect: Effect, targets: &[EntityId]) -> Command {
    Command::ProposeEffect {
        entity,
        effect,
        targets: targets.to_vec(),
        audience: None,
        spends: None,
    }
}

/// A total that somebody rolled at the table.
fn check(target: EffectTargetId, total: i32) -> EffectAnswer {
    let natural = None;
    let roll = CheckRoll::Typed(D20Result { total, natural });
    EffectAnswer::Check { target, roll }
}

fn dealt(total: i32) -> RolledAmount {
    RolledAmount {
        kind: AmountKind::Damage,
        damage_type: Some(DamageType::Fire),
        total,
    }
}

/// Damage that somebody rolled at the table for everybody.
fn shared(total: i32) -> EffectAnswer {
    EffectAnswer::Amounts {
        target: None,
        roll: AmountRoll::Typed(vec![dealt(total)]),
    }
}

/// Damage that somebody rolled at the table for one hit.
fn hit_for(target: EffectTargetId, total: i32) -> EffectAnswer {
    EffectAnswer::Amounts {
        target: Some(target),
        roll: AmountRoll::Typed(vec![dealt(total)]),
    }
}

/// The verdicts that the rolls suggest.
fn as_suggested(view: &EffectView) -> Command {
    let verdicts = view
        .targets
        .iter()
        .filter_map(|target| {
            target.suggested.map(|landed| Verdict {
                target: target.id,
                landed,
            })
        })
        .collect();
    Command::JudgeEffect {
        effect: view.id,
        verdicts,
    }
}

/// Applies what the DM sees, and goes on with `next`.
fn apply_as_shown(view: &EffectView, next: &[EntityId]) -> Command {
    Command::SettleEffect {
        effect: view.id,
        results: results(view).into_iter().flatten().collect(),
        next: next.to_vec(),
    }
}

fn results(view: &EffectView) -> Vec<Option<HpResult>> {
    view.targets.iter().map(|target| target.result).collect()
}

fn hurt(entity: EntityId, damage: i32) -> HpResult {
    HpResult {
        entity,
        damage,
        healing: 0,
        temp_hp: 0,
        exhaustion: 0,
    }
}

#[test]
fn a_fireball_asks_for_its_rolls_and_hits_everyone_at_once() {
    // Arrange: no script, because the engine may not roll by itself.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);

    // Act
    table
        .act(
            cast.player,
            propose(Some(cast.aria), fireball(), &[first, second]),
        )
        .expect("she sees both");

    // Assert: she owes one roll for everybody, and the DM a save for each.
    let hers = table.only(cast.player);
    assert_eq!(hers.asks.len(), 1);
    assert_eq!(hers.asks[0].target, None);
    let view = table.only(cast.dm);
    let rolls: Vec<_> = view.targets.iter().map(|target| target.roll).collect();
    assert_eq!(rolls, [Some(RollView::Open), Some(RollView::Open)]);
    assert_eq!(results(&view), [None, None]);

    // Act: the numbers come in any order, and nobody is hurt by them.
    let saves = vec![check(view.targets[0].id, 7), check(view.targets[1].id, 20)];
    table.answer(cast.dm, view.id, saves);
    table.answer(cast.player, view.id, vec![shared(29)]);
    let view = table.only(cast.dm);
    assert_eq!(
        results(&view),
        [Some(hurt(first, 29)), Some(hurt(second, 14))]
    );
    assert_eq!((table.hp(first), table.hp(second)), (40, 40));

    // Act / Assert: one command changes everybody.
    table
        .act(cast.dm, apply_as_shown(&view, &[]))
        .expect("the DM may");
    assert_eq!((table.hp(first), table.hp(second)), (11, 26));
    assert!(table.waiting(cast.dm).is_empty());
}

#[test]
fn an_attack_has_two_parts_and_keeps_its_targets() {
    // Arrange: three rays, two of them at the same goblin.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    table
        .act(
            cast.player,
            propose(Some(cast.aria), fire_bolt(), &[first, second, first]),
        )
        .expect("she sees both");
    let hers = table.only(cast.player);
    assert!(hers.asks.is_empty(), "no damage before a hit");
    let [one, two, three] = [0, 1, 2].map(|index| hers.targets[index].id);
    let early = Command::AnswerEffect {
        effect: hers.id,
        answers: vec![hit_for(one, 6)],
    };
    assert!(matches!(
        table.act(cast.player, early),
        Err(EngineError::Malformed { .. })
    ));

    // Act: 15 meets the armor class, 14 does not, and the last is a natural 20.
    let critical = CheckRoll::Typed(D20Result {
        total: 27,
        natural: Some(20),
    });
    let rolls = vec![
        check(one, 15),
        check(two, 14),
        EffectAnswer::Check {
            target: three,
            roll: critical,
        },
    ];
    table.answer(cast.player, hers.id, rolls);
    let view = table.only(cast.dm);
    let suggested: Vec<_> = view.targets.iter().map(|target| target.suggested).collect();
    assert_eq!(suggested, [Some(true), Some(false), Some(true)]);
    table.act(cast.dm, as_suggested(&view)).expect("the DM may");

    // Assert: she is asked for the two hits, the second with twice the dice.
    let hers = table.only(cast.player);
    let asked: Vec<_> = hers
        .asks
        .iter()
        .map(|ask| (ask.target, ask.dice[0].dice.clone()))
        .collect();
    assert_eq!(
        asked,
        [
            (Some(one), dice_pool(1, 10)),
            (Some(three), dice_pool(2, 10))
        ]
    );

    // Act / Assert
    table.answer(
        cast.player,
        hers.id,
        vec![hit_for(one, 6), hit_for(three, 9)],
    );
    let view = table.only(cast.dm);
    assert_eq!(
        results(&view),
        [
            Some(hurt(first, 6)),
            Some(hurt(second, 0)),
            Some(hurt(first, 9)),
        ]
    );
    table
        .act(cast.dm, apply_as_shown(&view, &[]))
        .expect("the DM may");
    assert_eq!((table.hp(first), table.hp(second)), (25, 40));
}

#[test]
fn a_further_step_goes_on_with_some_of_the_targets() {
    // Arrange: a bite, and a save against poison for whoever is bitten.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    let poison = EffectStep {
        check: EffectCheck::Save {
            ability: Ability::Constitution,
            dc: 11,
            half: true,
        },
        amounts: vec![amount(dice_pool(2, 6), DamageType::Poison)],
        exhaustion: 0,
        everybody: false,
    };
    let mut bite = one_step(
        "Bite",
        attack(4),
        vec![amount(dice_pool(1, 6), DamageType::Piercing)],
    );
    bite.steps.push(poison);
    table
        .act(
            cast.player,
            propose(Some(cast.aria), bite, &[first, second]),
        )
        .expect("she sees both");
    let view = table.only(cast.dm);
    let [one, two] = [0, 1].map(|index| view.targets[index].id);
    table.answer(cast.player, view.id, vec![check(one, 16), check(two, 9)]);
    let view = table.only(cast.dm);
    table.act(cast.dm, as_suggested(&view)).expect("the DM may");
    table.answer(cast.player, view.id, vec![hit_for(one, 4)]);

    // Act: applied by two windows, which must not skip a step.
    let bitten = table.only(cast.dm);
    table
        .act(cast.dm, apply_as_shown(&bitten, &[first]))
        .expect("the first counts");
    let again = table.act(cast.dm, apply_as_shown(&bitten, &[first]));

    // Assert
    assert!(matches!(
        again,
        Err(EngineError::EffectNotFound { effect, .. }) if effect == bitten.id
    ));
    let poisoned = table.only(cast.dm);
    assert_eq!((poisoned.by, poisoned.name.as_str()), (cast.player, "Bite"));
    assert_eq!(poisoned.targets.len(), 1);
    assert_eq!(poisoned.targets[0].entity, first);
    let failed = vec![check(poisoned.targets[0].id, 10), shared(7)];
    table.answer(cast.dm, poisoned.id, failed);
    let poisoned = table.only(cast.dm);
    table
        .act(cast.dm, apply_as_shown(&poisoned, &[]))
        .expect("the DM may");
    assert_eq!((table.hp(first), table.hp(second)), (29, 40));
    assert!(table.waiting(cast.dm).is_empty());
}

#[test]
fn a_step_can_be_added_while_the_effect_waits() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    let effect = table.burn(cast, &[first, second], &[7, 7]);
    let push = EffectStep {
        check: EffectCheck::Save {
            ability: Ability::Strength,
            dc: 15,
            half: false,
        },
        amounts: Vec::new(),
        exhaustion: 0,
        everybody: false,
    };

    // Act
    table
        .act(cast.player, Command::ExtendEffect { effect, step: push })
        .expect("it is hers");
    let view = table.only(cast.dm);
    table
        .act(cast.dm, apply_as_shown(&view, &[second]))
        .expect("the DM may");

    // Assert
    let pushed = table.only(cast.dm);
    assert_eq!(pushed.targets.len(), 1);
    assert_eq!(pushed.targets[0].entity, second);
    assert!(pushed.asks.is_empty(), "there is only a save");
}

#[test]
fn somebody_adds_a_die_to_one_roll() {
    // Arrange: a d20 and a d4 for the first, a d20 for the second.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[8, 3, 13]);
    table
        .act(
            cast.player,
            propose(Some(cast.aria), fire_bolt(), &[first, second]),
        )
        .expect("she sees both");
    let view = table.only(cast.player);
    let [one, two] = [0, 1].map(|index| view.targets[index].id);
    let engine = |target, extra| EffectAnswer::Check {
        target,
        roll: CheckRoll::Engine { mode: None, extra },
    };

    // Act
    let answers = vec![engine(one, Some(dice_pool(1, 4))), engine(two, None)];
    table.answer(cast.player, view.id, answers);

    // Assert: the bonus of +7 counts in both, and the d20 is still the d20.
    let rolls = table.only(cast.player).targets;
    let rolls: Vec<_> = rolls.iter().map(|target| target.roll).collect();
    let rolled = |total, natural| {
        Some(RollView::Rolled(D20Result {
            total,
            natural: Some(natural),
        }))
    };
    assert_eq!(rolls, [rolled(18, 8), rolled(20, 13)]);

    // Act and assert: dice beyond all limits are refused.
    let many = CheckRoll::Engine {
        mode: None,
        extra: Some(dice_pool(1_000_000, 4)),
    };
    let more = table.act(cast.player, propose(Some(cast.aria), fire_bolt(), &[first]));
    more.expect("another bolt");
    let bolt = table.waiting(cast.player).pop().expect("the new one");
    let wrong = Command::AnswerEffect {
        effect: bolt.id,
        answers: vec![EffectAnswer::Check {
            target: bolt.targets[0].id,
            roll: many,
        }],
    };
    assert!(table.act(cast.player, wrong).is_err());
}

#[test]
fn the_engine_rolls_what_is_open_when_it_is_told_to() {
    // Arrange: two attacks, then fire and a smite for one and fire for the other.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[8, 13, 6, 5, 4]);
    table
        .act(
            cast.player,
            propose(Some(cast.aria), fire_bolt(), &[first, second]),
        )
        .expect("she sees both");
    let view = table.only(cast.player);
    let [one, two] = [0, 1].map(|index| view.targets[index].id);
    let engine = |target| EffectAnswer::Check {
        target,
        roll: CheckRoll::Engine {
            mode: None,
            extra: None,
        },
    };

    // Act: the second time one of them is answered, and keeps its number.
    table.answer(cast.player, view.id, vec![engine(one)]);
    table.answer(cast.player, view.id, vec![engine(one), engine(two)]);

    // Assert
    let view = table.only(cast.dm);
    let rolled = |natural: i32| {
        Some(RollView::Rolled(D20Result {
            total: natural + 7,
            natural: Some(natural),
        }))
    };
    let rolls: Vec<_> = view.targets.iter().map(|target| target.roll).collect();
    assert_eq!(rolls, [rolled(8), rolled(13)]);

    // Act: both are hit, and only one of them is smitten.
    table.act(cast.dm, as_suggested(&view)).expect("the DM may");
    let smite = amount(dice_pool(1, 8), DamageType::Radiant);
    let damage = |target, extra| EffectAnswer::Amounts {
        target: Some(target),
        roll: AmountRoll::Engine { extra },
    };
    table.answer(
        cast.player,
        view.id,
        vec![damage(one, vec![smite]), damage(two, Vec::new())],
    );

    // Assert
    let view = table.only(cast.dm);
    assert_eq!(
        results(&view),
        [Some(hurt(first, 11)), Some(hurt(second, 4))]
    );
}

#[test]
fn an_attack_is_compared_with_the_armor_class_of_the_moment() {
    // Arrange: 15 hits.
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);
    table
        .act(cast.player, propose(Some(cast.aria), fire_bolt(), &[first]))
        .expect("she sees it");
    let view = table.only(cast.player);
    table.answer(cast.player, view.id, vec![check(view.targets[0].id, 15)]);
    assert_eq!(table.only(cast.dm).targets[0].suggested, Some(true));

    // Act: the goblin raises a shield before the DM decides.
    let raise = Command::SetOverride {
        entity: first,
        stat: stat("ac").expect("a stat"),
        value: Some(OverrideValue::Int(20)),
        expected_rev: None,
    };
    table.act(cast.dm, raise).expect("the DM may");

    // Assert
    assert_eq!(table.only(cast.dm).targets[0].suggested, Some(false));
}

#[test]
fn the_dm_has_the_last_word_on_every_number() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    let effect = table.burn(cast, &[first, second], &[7, 7]);

    // Act: the first resists fire, and the second was out of reach after all.
    let settle = Command::SettleEffect {
        effect,
        results: vec![hurt(first, 14)],
        next: Vec::new(),
    };
    table.act(cast.dm, settle).expect("any amount is fine");

    // Assert
    assert_eq!((table.hp(first), table.hp(second)), (26, 40));
}

#[test]
fn applying_twice_hurts_once() {
    // Arrange: the DM has two windows open, and both show the fireball.
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);
    table.burn(cast, &[first], &[7]);
    let (left, right) = (table.only(cast.dm), table.only(cast.dm));

    // Act
    table
        .act(cast.dm, apply_as_shown(&left, &[]))
        .expect("the first counts");
    let again = table.act(cast.dm, apply_as_shown(&right, &[]));

    // Assert
    assert!(matches!(
        again,
        Err(EngineError::EffectNotFound { effect, .. }) if effect == right.id
    ));
    assert_eq!(table.hp(first), 12);
}

#[test]
fn a_player_sees_their_rolls_but_neither_saves_nor_results() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);

    // Act
    table.burn(cast, &[first], &[7]);

    // Assert
    let seen = table.only(cast.player);
    assert_eq!(seen.name, "Fireball");
    assert_eq!(seen.targets[0].name, "Goblin 1");
    assert_eq!(seen.targets[0].amounts, [dealt(28)]);
    assert_eq!(seen.targets[0].roll, Some(RollView::Secret));
    assert_eq!(seen.targets[0].suggested, None);
    assert_eq!(seen.targets[0].result, None);
}

#[test]
fn only_the_dm_applies_and_a_player_can_take_back_their_own() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);
    let effect = table.burn(cast, &[first], &[7]);

    // Act / Assert
    let settle = Command::SettleEffect {
        effect,
        results: vec![hurt(first, 28)],
        next: Vec::new(),
    };
    let refused = table.act(cast.player, settle);
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    table
        .act(cast.player, Command::WithdrawEffect { effect })
        .expect("it is hers");
    assert!(table.waiting(cast.dm).is_empty());
    assert_eq!(table.hp(first), 40);
}

#[test]
fn a_creature_that_the_player_cannot_see_is_not_there() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, _], hidden, mut table) = fight.start(&[]);

    // Act: a hidden goblin and one that never was get the same answer.
    let nobody = EntityId::new();
    let hiding = propose(Some(cast.aria), fireball(), &[first, hidden]);
    let hiding = table.act(cast.player, hiding);
    let missing = propose(Some(cast.aria), fireball(), &[first, nobody]);
    let missing = table.act(cast.player, missing);

    // Assert
    assert!(matches!(hiding, Err(EngineError::NotFound { entity, .. }) if entity == hidden));
    assert!(matches!(missing, Err(EngineError::NotFound { entity, .. }) if entity == nobody));
    assert!(table.waiting(cast.dm).is_empty());
}

#[test]
fn the_dm_adds_a_hidden_creature_without_telling() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], hidden, mut table) = fight.start(&[]);
    let effect = table.burn(cast, &[first, second], &[7, 20]);

    // Act: the second was not in the fire, the hidden one was.
    let targets = vec![first, hidden];
    table
        .act(cast.dm, Command::AimEffect { effect, targets })
        .expect("the DM may");

    // Assert: the rolls that were given stay, and one more save is owed.
    let view = table.only(cast.dm);
    assert_eq!(results(&view), [Some(hurt(first, 28)), None]);
    table.answer(cast.dm, effect, vec![check(view.targets[1].id, 6)]);
    let view = table.only(cast.dm);
    assert_eq!(
        results(&view),
        [Some(hurt(first, 28)), Some(hurt(hidden, 28))]
    );
    let seen = table.only(cast.player);
    assert_eq!(seen.targets.len(), 1);
    assert_eq!(seen.targets[0].entity, first);
}

#[test]
fn darts_need_no_roll_to_hit_and_each_has_its_own_damage() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    let darts = one_step(
        "Magic Missile",
        EffectCheck::None { each: true },
        vec![amount(dice_pool(1, 4), DamageType::Force)],
    );

    // Act
    table
        .act(
            cast.player,
            propose(Some(cast.aria), darts, &[first, first, second]),
        )
        .expect("she sees both");
    let hers = table.only(cast.player);
    let answers = hers
        .asks
        .iter()
        .zip([4, 1, 2])
        .map(|(ask, total)| hit_for(ask.target.expect("one roll for each"), total))
        .collect();
    table.answer(cast.player, hers.id, answers);
    let view = table.only(cast.dm);
    table
        .act(cast.dm, apply_as_shown(&view, &[]))
        .expect("the DM may");

    // Assert
    assert_eq!((table.hp(first), table.hp(second)), (35, 38));
}

#[test]
fn a_player_rolls_the_save_of_their_own_character() {
    // Arrange: falling rocks belong to nobody, so only the DM can propose them.
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);
    let rocks = Effect {
        name: "Falling rocks".to_owned(),
        ..fireball()
    };
    let refused = table.act(cast.player, propose(None, rocks.clone(), &[cast.aria]));
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    table
        .act(cast.dm, propose(None, rocks, &[cast.aria, first]))
        .expect("the DM may");
    let hers = table.only(cast.player);
    assert_eq!(hers.targets.len(), 1, "the goblin is not her business");
    assert_eq!(hers.targets[0].roll, Some(RollView::Open));
    assert!(hers.asks.is_empty());

    // Act
    let goblins = table.only(cast.dm).targets[1].id;
    let meddling = Command::AnswerEffect {
        effect: hers.id,
        answers: vec![check(goblins, 1)],
    };
    let refused = table.act(cast.player, meddling);
    table.answer(cast.player, hers.id, vec![check(hers.targets[0].id, 16)]);
    table.answer(cast.dm, hers.id, vec![shared(11)]);

    // Assert: half of 11, rounded down.
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    let view = table.only(cast.dm);
    assert_eq!(results(&view), [Some(hurt(cast.aria, 5)), None]);
}

#[test]
fn a_roll_for_everybody_reaches_nobody_twice() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[]);

    // Act
    let twice = propose(Some(cast.aria), fireball(), &[first, first]);
    let twice = table.act(cast.player, twice);
    let nobody = table.act(cast.player, propose(Some(cast.aria), fireball(), &[]));

    // Assert
    assert!(matches!(twice, Err(EngineError::Malformed { .. })));
    assert!(matches!(nobody, Err(EngineError::Malformed { .. })));
}

/// An attack with a weapon that hits `target` for 9 slashing and 5 fire.
fn slash(table: &mut Table<'_>, cast: &Cast, target: EntityId, qualities: &[AttackQuality]) {
    let check = EffectCheck::Attack {
        kind: AttackKind::Melee,
        bonus: 5,
        ammunition: None,
    };
    let amounts = vec![
        amount(dice_pool(2, 6), DamageType::Slashing),
        amount(dice_pool(1, 6), DamageType::Fire),
    ];
    let effect = Effect {
        qualities: qualities.iter().copied().collect(),
        ..one_step("Sword", check, amounts)
    };
    table
        .act(cast.player, propose(Some(cast.aria), effect, &[target]))
        .expect("she sees it");
    let view = table.only(cast.dm);
    let entry = view.targets[0].id;
    let verdicts = vec![Verdict {
        target: entry,
        landed: true,
    }];
    table
        .act(
            cast.dm,
            Command::JudgeEffect {
                effect: view.id,
                verdicts,
            },
        )
        .expect("the DM judges");
    let rolled =
        [(DamageType::Slashing, 9), (DamageType::Fire, 5)].map(|(kind, total)| RolledAmount {
            kind: AmountKind::Damage,
            damage_type: Some(kind),
            total,
        });
    let answer = EffectAnswer::Amounts {
        target: Some(entry),
        roll: AmountRoll::Typed(rolled.to_vec()),
    };
    table.answer(cast.player, view.id, vec![answer]);
}

#[test]
fn a_creature_resists_what_its_sheet_says_and_a_magical_sword_gets_through() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [goblin, _], _, mut table) = fight.start(&[]);
    let defences = Defences {
        resistances: "bludgeoning, piercing, and slashing from nonmagical attacks".to_owned(),
        vulnerabilities: "fire; moonlight".to_owned(),
        ..Defences::default()
    };
    let edit = StatblockEdit {
        defences: Some(defences),
        ..StatblockEdit::default()
    };
    table
        .act(
            cast.dm,
            Command::EditStatblock {
                entity: goblin,
                edit: Box::new(edit),
                expected_rev: None,
            },
        )
        .expect("the DM writes on the goblin");

    // Act: with plain steel
    slash(&mut table, cast, goblin, &[]);

    // Assert
    let view = table.only(cast.dm);
    let target = &view.targets[0];
    let known: Vec<_> = target
        .defences
        .iter()
        .map(|known| (known.damage_type, Vec::from_iter(known.defences.clone())))
        .collect();
    assert_eq!(
        known,
        [
            (Some(DamageType::Fire), vec![Defence::Vulnerable]),
            (Some(DamageType::Slashing), vec![Defence::Resistant]),
        ]
    );
    assert_eq!(target.remarks, ["Damage vulnerabilities: moonlight"]);
    assert_eq!(target.result.map(|result| result.damage), Some(4 + 10));
    let shown = table.only(cast.player);
    assert!(
        shown.targets[0].defences.is_empty(),
        "players do not learn it"
    );
    assert!(shown.targets[0].remarks.is_empty());

    // Act: with a magical one
    let effect = view.id;
    table
        .act(cast.dm, Command::WithdrawEffect { effect })
        .expect("the DM takes it back");
    slash(&mut table, cast, goblin, &[AttackQuality::Magical]);

    // Assert
    let view = table.only(cast.dm);
    let result = view.targets[0].result.expect("nothing is open");
    assert_eq!(result.damage, 9 + 10);
}

const AUTOMATIC: Command = Command::SetAutomaticEffects { on: true };

/// The hints in the log that `viewer` reads, oldest first.
fn hints(table: &Table<'_>, viewer: PlayerId) -> Vec<String> {
    let feed = services::feed_after(table.0.state(), viewer, None, 100);
    feed.into_iter()
        .filter_map(|entry| match entry.payload {
            FeedPayload::Hint { text } => Some(text),
            _ => None,
        })
        .collect()
}

/// Writes onto the sheet of a creature.
fn edit(table: &mut Table<'_>, cast: &Cast, entity: EntityId, edit: StatblockEdit) {
    let command = Command::EditStatblock {
        entity,
        edit: Box::new(edit),
        expected_rev: None,
    };
    table.act(cast.dm, command).expect("the DM may");
}

#[test]
fn a_fireball_goes_off_without_the_dm() {
    // Arrange: the dice are those of the saves of the goblins, +2 each.
    let mut fight = Fight::new();
    let (cast, goblins, _, mut table) = fight.start(&[7, 18]);
    let refused = table.act(cast.player, AUTOMATIC);
    assert!(matches!(refused, Err(EngineError::Unauthorized { .. })));
    table.act(cast.dm, AUTOMATIC).expect("the DM may");

    // Act: the saves are rolled at once, and her dice end it.
    table
        .act(cast.player, propose(Some(cast.aria), fireball(), &goblins))
        .expect("she sees both");
    let hers = table.only(cast.player);
    assert!(
        hers.targets
            .iter()
            .all(|target| target.roll == Some(RollView::Secret)),
        "she does not learn what the goblins roll"
    );
    table.answer(cast.player, hers.id, vec![shared(29)]);

    // Assert
    assert_eq!(goblins.map(|goblin| table.hp(goblin)), [11, 26]);
    assert!(table.waiting(cast.dm).is_empty());
    let public = "Aria: Fireball. Failed: Goblin 1. Saved: Goblin 2.";
    assert_eq!(hints(&table, cast.player), [public]);
    assert_eq!(
        hints(&table, cast.dm),
        [public, "Fireball: 29 damage", "Fireball: 14 damage"]
    );
    let rolls = |viewer| {
        let feed = services::feed_after(table.0.state(), viewer, None, 100);
        let rolls = feed.into_iter();
        rolls
            .filter(|entry| matches!(entry.payload, FeedPayload::Roll { .. }))
            .count()
    };
    assert_eq!((rolls(cast.dm), rolls(cast.player)), (2, 0));
}

#[test]
fn a_hit_asks_for_its_damage_and_goes_on_with_the_next_step() {
    // Arrange: a bite with poison, and a goblin that fails its save with a 3.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[3]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let poison = EffectCheck::Save {
        ability: Ability::Constitution,
        dc: 15,
        half: true,
    };
    let mut bite = fire_bolt();
    let poison = one_step(
        "",
        poison,
        vec![amount(dice_pool(2, 6), DamageType::Poison)],
    );
    bite.steps.extend(poison.steps);

    // Act: 15 meets the armor class and 14 does not.
    let bite = propose(Some(cast.aria), bite, &[first, second]);
    table.act(cast.player, bite).expect("she sees both");
    let view = table.only(cast.player);
    let [one, two] = [0, 1].map(|index| view.targets[index].id);
    table.answer(cast.player, view.id, vec![check(one, 15), check(two, 14)]);

    // Assert: nobody had to say that it hits.
    let view = table.only(cast.player);
    let landed: Vec<_> = view.targets.iter().map(|target| target.landed).collect();
    assert_eq!(landed, [Some(true), Some(false)]);
    assert_eq!(view.asks.len(), 1, "only the hit has damage");
    assert_eq!(table.hp(first), 40);

    // Act
    table.answer(cast.player, view.id, vec![hit_for(one, 4)]);

    // Assert: the poison is for the one that was bitten, and its save is rolled.
    assert_eq!((table.hp(first), table.hp(second)), (36, 40));
    let poison = table.only(cast.player);
    assert_eq!(poison.targets.len(), 1);
    assert_eq!(poison.targets[0].entity, first);
    table.answer(cast.player, poison.id, vec![shared(7)]);
    assert_eq!(table.hp(first), 29);
    assert!(table.waiting(cast.dm).is_empty());
}

#[test]
fn what_waits_goes_on_when_the_dm_turns_it_on() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    table.burn(cast, &[first, second], &[3, 15]);
    assert_eq!(table.hp(first), 40, "the DM did not apply it");

    // Act
    table.act(cast.dm, AUTOMATIC).expect("the DM may");

    // Assert
    assert_eq!((table.hp(first), table.hp(second)), (12, 26));
    let view = services::campaign_view(table.0.state(), cast.player).expect("a member");
    assert!(view.settings.automatic_effects, "the players know of it");

    // Act / Assert: off again, the next one waits.
    let off = Command::SetAutomaticEffects { on: false };
    table.act(cast.dm, off).expect("the DM may");
    table.burn(cast, &[first], &[3]);
    assert_eq!(table.hp(first), 12);
    assert_eq!(table.waiting(cast.dm).len(), 1);
}

#[test]
fn a_person_still_rolls_for_their_own_creature() {
    // Arrange: Aria is a player's, and the goblin is lent to her.
    let mut fight = Fight::new();
    let (cast, [lent, other], _, mut table) = fight.start(&[20]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let acl = vec![AclEntry {
        player: cast.player,
        level: AclLevel::Write,
        field_mask: None,
    }];
    let lend = Command::SetAcl {
        entity: lent,
        acl,
        expected_rev: None,
    };
    table.act(cast.dm, lend).expect("the DM may");

    // Act
    let targets = [cast.aria, lent, other];
    table
        .act(cast.dm, propose(None, fireball(), &targets))
        .expect("the DM may");

    // Assert: only the save of the DM's own goblin is rolled.
    let view = table.only(cast.dm);
    let open = view
        .targets
        .iter()
        .map(|it| it.roll == Some(RollView::Open));
    assert_eq!(open.collect::<Vec<_>>(), [true, true, false]);
    table.answer(cast.dm, view.id, vec![shared(10)]);
    let before = table.hp(cast.aria);
    let hers = table.only(cast.player);
    let saves = hers.targets.iter().map(|target| check(target.id, 2));
    table.answer(cast.player, hers.id, saves.collect());
    assert_eq!(table.hp(cast.aria), before - 10);
    assert_eq!((table.hp(lent), table.hp(other)), (30, 35));
    let hers = hints(&table, cast.player);
    let told = hers.iter().filter(|hint| hint.ends_with("10 damage"));
    assert_eq!(told.count(), 1, "she reads what Aria loses: {hers:?}");
}

#[test]
fn what_the_rules_cannot_judge_waits_for_the_dm() {
    // Arrange: one goblin with a defence that nobody can read.
    let mut fight = Fight::new();
    let (cast, [odd, plain], _, mut table) = fight.start(&[2, 2, 2]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let odd_one = StatblockEdit {
        defences: Some(Defences {
            resistances: "damage from spells".to_owned(),
            ..Defences::default()
        }),
        ..StatblockEdit::default()
    };
    edit(&mut table, cast, odd, odd_one);

    // Act
    let burn = propose(Some(cast.aria), fireball(), &[odd, plain]);
    table.act(cast.player, burn).expect("she sees both");
    let view = table.only(cast.player);
    table.answer(cast.player, view.id, vec![shared(10)]);

    // Assert: nobody is hurt by half of it, and the DM applies it.
    assert_eq!((table.hp(odd), table.hp(plain)), (40, 40));
    let view = table.only(cast.dm);
    table
        .act(cast.dm, apply_as_shown(&view, &[]))
        .expect("the DM may");
    assert_eq!((table.hp(odd), table.hp(plain)), (30, 30));

    // Act / Assert: a hit without dice does something that only the DM knows.
    let shove = one_step("Shove", attack(3), Vec::new());
    let shove = propose(Some(cast.aria), shove, &[plain]);
    table.act(cast.player, shove).expect("she sees it");
    let view = table.only(cast.player);
    table.answer(cast.player, view.id, vec![check(view.targets[0].id, 19)]);
    let view = table.only(cast.dm);
    assert_eq!(view.targets[0].landed, Some(true));
    table
        .act(cast.dm, apply_as_shown(&view, &[]))
        .expect("the DM may");
}

#[test]
fn an_immunity_is_told_to_the_dm_alone() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, _], _, mut table) = fight.start(&[2]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let salamander = StatblockEdit {
        defences: Some(Defences {
            immunities: "fire".to_owned(),
            ..Defences::default()
        }),
        ..StatblockEdit::default()
    };
    edit(&mut table, cast, first, salamander);

    // Act
    let burn = propose(Some(cast.aria), fireball(), &[first]);
    table.act(cast.player, burn).expect("she sees it");
    let view = table.only(cast.player);
    table.answer(cast.player, view.id, vec![shared(30)]);

    // Assert
    assert_eq!(table.hp(first), 40);
    let told = "Fireball: no damage (Damage immunities: fire)";
    assert!(hints(&table, cast.dm).iter().any(|hint| hint == told));
    assert!(!hints(&table, cast.player).iter().any(|hint| hint == told));
}

#[test]
fn several_steps_in_one_command_write_a_creature_once() {
    // Arrange: two steps that only exhaust, so nothing is rolled.
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let tiring = EffectStep {
        check: EffectCheck::None { each: false },
        amounts: Vec::new(),
        exhaustion: 1,
        everybody: true,
    };
    let curse = Effect {
        name: "Curse".to_owned(),
        qualities: BTreeSet::new(),
        steps: vec![tiring.clone(), tiring],
    };
    let sheet = |table: &Table<'_>, id| match table.0.state().entity(id) {
        Ok(Some(AnyEntity::Statblock(creature))) => (creature.rev, creature.body.exhaustion),
        other => panic!("a creature, not {other:?}"),
    };
    let (rev, _) = sheet(&table, first);

    // Act
    let done = table
        .0
        .execute_as(cast.dm, &propose(None, curse, &[first, second]))
        .expect("the DM may");

    // Assert
    assert_eq!(sheet(&table, first), (rev + 1, 2));
    assert_eq!(sheet(&table, second).1, 2);
    let changed = done.events.iter().filter_map(|event| match event {
        Event::EntityChanged { id, rev, .. } => Some((*id, *rev)),
        _ => None,
    });
    let changed: Vec<_> = changed.collect();
    assert_eq!(changed.len(), 2, "one event for each: {changed:?}");
    assert!(changed.contains(&(first, rev + 1)));
    assert!(table.waiting(cast.dm).is_empty());
}

#[test]
fn a_player_is_not_warned_about_the_sheet_of_a_monster() {
    // Arrange
    let mut fight = Fight::new();
    let (cast, [first, second], _, mut table) = fight.start(&[2, 2]);
    table.act(cast.dm, AUTOMATIC).expect("the DM may");
    let mut overkill = |actor, target| {
        let burn = propose(Some(cast.aria), fireball(), &[target]);
        table.act(actor, burn).expect("it is in sight");
        let effect = table.only(actor).id;
        let answers = vec![shared(99)];
        let command = Command::AnswerEffect { effect, answers };
        let done = table.0.execute_as(actor, &command).expect("it is owed");
        done.warnings.len()
    };

    // Act / Assert: more damage than it has hit points.
    assert_eq!(overkill(cast.player, first), 0);
    assert_eq!(overkill(cast.dm, second), 1);
}
