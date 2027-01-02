//! Target test for what a turn costs, as a client uses it.
//!
//! Attacks, spells and trackers count by themselves, everything can be put
//! right by hand, and nothing is ever refused because of it.

use localtt_adapter::store::memory::MemoryStore;
use localtt_core::{
    builders::literal::stat,
    types::{
        AnyEntity,
        AttackKind,
        CampaignTime,
        DiceResult,
        Effect,
        EffectCheck,
        EffectStep,
        EntityId,
        Formula,
        InitiativeEntry,
        OverrideValue,
        PlayerId,
        Recharge,
        Resource,
        ResourceId,
        ResourceKind,
        Tally,
        TurnPart,
        TurnUse,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    commands::{Command, CommandEnv},
    content::{EmptyReference, ReferenceSource},
    dice::RollPlan,
    error::{EngineError, WarningCode},
    executor::Executor,
    ports::store::{CampaignStore, StatePatch},
    services,
    state::LoadedCampaign,
};
use localtt_integration::fixtures;

struct Quiet;

impl CommandEnv for Quiet {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(1_750_000_000)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &EmptyReference
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "nobody rolls here".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Aria, who attacks twice and has an Action Surge, against a goblin.
struct Fight {
    dm: PlayerId,
    player: PlayerId,
    aria: EntityId,
    goblin: EntityId,
    surge: ResourceId,
    store: MemoryStore,
    table: Executor,
}

impl Fight {
    fn new() -> Self {
        let mut party = fixtures::party();
        let goblin = fixtures::goblin(party.dm);
        let surge = ResourceId::new();
        party.pc.body.resources.push(Resource {
            id: surge,
            name: "Action Surge".to_owned(),
            kind: ResourceKind::Feature,
            current: 1,
            max: Formula::Const(1),
            recharge: Recharge::Short,
        });
        party
            .pc
            .body
            .overrides
            .insert(stat("turn.attacks").expect("a stat"), OverrideValue::Int(2));
        party.campaign.initiative.entries = [(&party.pc, 15), (&goblin, 5)]
            .map(|(creature, value)| InitiativeEntry {
                entity: creature.id,
                name: creature.name.clone(),
                owner: creature.owner,
                value,
                hidden: false,
                turn: TurnUse::default(),
            })
            .into();
        let (dm, player, aria, goblin_id) = (party.dm, party.player, party.pc.id, goblin.id);
        let mut entities = party.entities();
        entities.retain(|entity| entity.id() != goblin_id);
        entities.push(AnyEntity::from(goblin));
        entities.sort_by_key(AnyEntity::id);
        let mut store = MemoryStore::new();
        store
            .apply(&StatePatch {
                campaign: Some(&party.campaign),
                upserts: entities.iter().collect(),
                ..StatePatch::default()
            })
            .expect("a fresh store accepts the seed");
        let state = LoadedCampaign::from_snapshot(store.load().expect("it was just seeded"));
        Self {
            dm,
            player,
            aria,
            goblin: goblin_id,
            surge,
            store,
            table: Executor::new(Box::new(state), Box::new(Quiet)),
        }
    }

    /// Runs a command and returns what the rules have against it.
    fn run(&mut self, actor: PlayerId, command: Command) -> Result<Vec<String>, EngineError> {
        let done = self.table.execute_as(&mut self.store, actor, &command)?;
        let warnings = done.warnings.into_iter();
        Ok(warnings
            .filter(|warning| warning.code == WarningCode::TurnOverspent)
            .map(|warning| warning.message)
            .collect())
    }

    fn next(&mut self) {
        self.run(self.dm, Command::AdvanceInitiative)
            .expect("the DM goes on");
    }

    /// An attack of Aria on the goblin, `times` at once.
    fn attacks(&mut self, times: usize, spends: Option<TurnPart>) -> Vec<String> {
        let check = EffectCheck::Attack {
            kind: AttackKind::Melee,
            bonus: 5,
            ammunition: None,
        };
        let attack = Command::ProposeEffect {
            entity: Some(self.aria),
            effect: Effect {
                name: "Longsword".to_owned(),
                qualities: [].into(),
                steps: vec![EffectStep::new(check, Vec::new())],
            },
            targets: vec![self.goblin; times],
            audience: None,
            spends,
        };
        self.run(self.player, attack).expect("nothing stops her")
    }

    /// What `who` used and has: attacks, actions, bonus actions, reactions.
    fn turn(&self, who: EntityId) -> [(u8, u8); 4] {
        let order = &self.table.state().campaign().initiative;
        let mut entries = order.entries.iter();
        let entry = entries.find(|entry| entry.entity == who).expect("a row");
        TurnPart::EVERY.map(|part| {
            let Tally { used, of } = entry.turn.of(part);
            (used, of)
        })
    }
}

const ATTACK: Option<TurnPart> = Some(TurnPart::Attack);

#[test]
fn two_attacks_are_one_action_and_a_surge_brings_two_more() {
    let mut fight = Fight::new();
    assert!(fight.attacks(1, ATTACK).is_empty());
    assert_eq!(fight.turn(fight.aria)[1], (0, 1), "it has not begun");

    fight.next();
    assert!(fight.attacks(1, ATTACK).is_empty());
    assert_eq!(fight.turn(fight.aria), [(1, 2), (1, 1), (0, 1), (0, 1)]);
    assert!(fight.attacks(1, ATTACK).is_empty(), "the second of two");
    assert_eq!(fight.turn(fight.aria), [(2, 2), (1, 1), (0, 1), (0, 1)]);
    assert_eq!(fight.attacks(1, ATTACK), ["Aria has no attack left"]);

    let surge = Command::SpendResource {
        entity: fight.aria,
        resource: fight.surge,
        amount: 1,
        expected_rev: None,
    };
    fight.run(fight.player, surge).expect("her own");
    assert_eq!(fight.turn(fight.aria)[1], (1, 2));
    assert!(fight.attacks(2, ATTACK).is_empty(), "both at once");
    assert_eq!(fight.turn(fight.aria), [(2, 2), (2, 2), (0, 1), (0, 1)]);

    fight.next();
    fight.next();
    assert_eq!(
        fight.turn(fight.aria),
        [(0, 2), (0, 1), (0, 1), (0, 1)],
        "the surge is not for every turn"
    );
}

#[test]
fn what_is_done_in_the_turn_of_others_is_a_reaction() {
    let mut fight = Fight::new();
    fight.next();
    fight.next();

    assert!(fight.attacks(1, ATTACK).is_empty());
    assert_eq!(fight.turn(fight.aria), [(0, 2), (0, 1), (0, 1), (1, 1)]);
    assert_eq!(fight.attacks(1, ATTACK), ["Aria has no reaction left"]);
    let surge = Command::SpendResource {
        entity: fight.aria,
        resource: fight.surge,
        amount: 1,
        expected_rev: None,
    };
    fight.run(fight.player, surge).expect("her own");
    assert_eq!(fight.turn(fight.aria)[1], (0, 1), "it is not her turn");

    fight.next();
    assert_eq!(fight.turn(fight.aria)[3], (0, 1), "it is back");
    assert!(fight.attacks(1, Some(TurnPart::BonusAction)).is_empty());
    assert!(fight.attacks(3, None).is_empty(), "these take nothing");
    assert_eq!(fight.turn(fight.aria), [(0, 2), (0, 1), (1, 1), (0, 1)]);
}

#[test]
fn a_spell_takes_what_its_casting_time_says_or_what_the_caster_says() {
    let mut fight = Fight::new();
    fight.next();
    let sheet = fight.table.state().entity(fight.aria).expect("the store");
    let Some(AnyEntity::Statblock(sheet)) = sheet else {
        panic!("Aria has a sheet");
    };
    let spell = sheet.body.spellcasting[0].spells[0].id;
    let cast = |spends| Command::CastSpell {
        entity: sheet.id,
        spell,
        slot: None,
        upcast_slots: None,
        material: None,
        concentrate: false,
        spends,
        expected_rev: None,
    };

    let quickened = fight.run(fight.player, cast(Some(TurnPart::BonusAction)));
    assert!(quickened.expect("her own").is_empty());
    let plain = fight.run(fight.player, cast(None)).expect("her own");
    assert!(plain.is_empty());
    assert_eq!(fight.turn(fight.aria), [(0, 2), (1, 1), (1, 1), (0, 1)]);
    let third = fight.run(fight.player, cast(None)).expect("her own");
    assert_eq!(third, ["Aria has no action left"]);
}

#[test]
fn the_boxes_are_ticked_by_hand_by_whoever_plays_the_creature() {
    let mut fight = Fight::new();
    fight.next();
    let set = |entity, used, of| Command::SetTurnUse {
        entity,
        part: TurnPart::Action,
        tally: Tally { used, of },
    };
    let (aria, goblin, player, dm) = (fight.aria, fight.goblin, fight.player, fight.dm);

    fight.run(player, set(aria, 1, 2)).expect("her own");
    assert_eq!(fight.turn(aria)[1], (1, 2));
    fight.run(dm, set(aria, 0, 1)).expect("the DM may");
    assert_eq!(fight.turn(aria)[1], (0, 1));
    let again = fight
        .table
        .execute_as(&mut fight.store, dm, &set(aria, 0, 1));
    assert!(again.expect("no change").events.is_empty());

    assert!(matches!(
        fight.run(player, set(goblin, 1, 1)),
        Err(EngineError::Unauthorized { .. })
    ));
    for (used, of) in [(2, 1), (0, 21)] {
        let wrong = fight.run(dm, set(aria, used, of));
        assert!(matches!(wrong, Err(EngineError::Malformed { .. })));
    }
    fight
        .run(dm, Command::RemoveInitiative { entity: aria })
        .expect("the DM may");
    let gone = fight.run(dm, set(aria, 0, 1));
    assert!(matches!(gone, Err(EngineError::Malformed { .. })));
}

#[test]
fn only_the_owner_and_the_dm_see_what_is_left() {
    let fight = Fight::new();
    let seen = |viewer| {
        let view = services::campaign_view(fight.table.state(), viewer).expect("a member");
        let entries = view.initiative.entries.into_iter();
        entries
            .map(|entry| entry.turn.is_some())
            .collect::<Vec<_>>()
    };

    assert_eq!(seen(fight.dm), [true, true]);
    assert_eq!(seen(fight.player), [true, false]);
}

#[test]
fn a_turn_that_begins_by_other_means_begins_fresh() {
    let mut fight = Fight::new();
    let (aria, goblin, dm) = (fight.aria, fight.goblin, fight.dm);
    fight.next();
    fight.attacks(2, ATTACK);
    let turn = |entity| Command::SetInitiativeTurn { entity };
    fight.run(dm, turn(goblin)).expect("the DM may");
    fight.run(dm, turn(aria)).expect("the DM may");
    assert_eq!(fight.turn(aria), [(0, 2), (0, 1), (0, 1), (0, 1)]);

    fight.attacks(2, ATTACK);
    fight.run(dm, turn(goblin)).expect("the DM may");
    let gone = Command::RemoveInitiative { entity: goblin };
    fight.run(dm, gone).expect("the DM may");
    assert_eq!(fight.turn(aria), [(0, 2), (0, 1), (0, 1), (0, 1)]);

    let clock = fight.table.state().campaign().clock.now_s;
    fight.next();
    let later = fight.table.state().campaign().clock.now_s;
    assert!(later > clock && clock >= CampaignTime::from_seconds(0));
}
