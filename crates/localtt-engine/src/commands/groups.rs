//! A split party (see `docs/engine.md` section 3.14): splitting off, switching
//! to another group and meeting again.

use std::{collections::BTreeSet, mem};

use localtt_core::types::{
    AnyEntity,
    Campaign,
    EntityId,
    EntityKind,
    GroupId,
    Initiative,
    PausedGroup,
    PlayGroup,
    Role,
    Split,
};

use super::{
    CommandEnv,
    Transition,
    campaign_change,
    clock::{self, ClockMove, Passed},
    editing::validate_name,
    initiative,
    load_creature,
};
use crate::{error::EngineError, state::WorkingSet};

/// What the first group is called.
const PARTY: &str = "Party";

/// Refuses what only the group that is played can do.
///
/// # Errors
///
/// [`EngineError::Malformed`] when `entity` waits with a paused group.
pub(super) fn require_playing(campaign: &Campaign, entity: EntityId) -> Result<(), EngineError> {
    match campaign.paused_with(entity) {
        None => Ok(()),
        Some(paused) => {
            let name = &paused.group.name;
            Err(malformed(format!(
                "entity {entity} is with the paused group `{name}`"
            )))
        }
    }
}

/// The `SplitParty` command: the members leave the group that is played, and
/// its battle, and wait where they are.
pub(super) fn split_command(
    state: &dyn WorkingSet,
    name: &str,
    members: &[EntityId],
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let name = validate_name(name)?.to_owned();
    let members: BTreeSet<EntityId> = members.iter().copied().collect();
    if members.is_empty() {
        return Err(malformed("somebody has to leave".to_owned()));
    }
    for &member in &members {
        load_creature(state, member, None)?;
        require_playing(state.campaign(), member)?;
    }
    let mut campaign = state.campaign().clone();
    let mut split = match campaign.split.take() {
        Some(split) => split,
        None => Split {
            playing: PlayGroup {
                id: env.new_id(),
                name: PARTY.to_owned(),
                members: party(state)?,
            },
            paused: Vec::new(),
        },
    };
    split.playing.members.retain(|it| !members.contains(it));
    if split.playing.members.is_empty() {
        return Err(malformed("somebody has to stay".to_owned()));
    }
    for &member in &members {
        initiative::remove_entry(&mut campaign.initiative, member);
    }
    split.paused.push(PausedGroup {
        group: PlayGroup {
            id: env.new_id(),
            name,
            members,
        },
        clock: campaign.clock,
        initiative: Initiative::default(),
    });
    campaign.split = Some(split);
    Ok(campaign_change(campaign))
}

/// Everyone who is in the party before it splits: the characters, and what
/// else belongs to a player.
fn party(state: &dyn WorkingSet) -> Result<BTreeSet<EntityId>, EngineError> {
    let campaign = state.campaign();
    let mut party = BTreeSet::new();
    for header in state.headers() {
        let seat = campaign.player(header.owner);
        let of_a_player = seat.is_some_and(|seat| seat.role == Role::Player);
        if header.kind != EntityKind::Pc && !of_a_player {
            continue;
        }
        if let Some(AnyEntity::Statblock(_)) = state.entity(header.id)? {
            party.insert(header.id);
        }
    }
    Ok(party)
}

/// The `SwitchGroup` command: swaps the clock and the battle of the campaign
/// with those of a paused group. No time passes for anyone.
pub(super) fn switch_command(
    state: &dyn WorkingSet,
    group: GroupId,
) -> Result<Transition, EngineError> {
    let mut campaign = state.campaign().clone();
    let mut split = campaign.split.take().ok_or_else(|| unknown(group))?;
    let target = split
        .paused
        .iter_mut()
        .find(|paused| paused.group.id == group)
        .ok_or_else(|| unknown(group))?;
    mem::swap(&mut split.playing, &mut target.group);
    mem::swap(&mut campaign.clock, &mut target.clock);
    mem::swap(&mut campaign.initiative, &mut target.initiative);
    campaign.split = Some(split);
    Ok(campaign_change(campaign))
}

/// The `MeetGroup` command: whoever is behind lives through the time that is
/// missing, and then both are one group with one battle.
pub(super) fn meet_command(
    state: &dyn WorkingSet,
    group: GroupId,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut campaign = state.campaign().clone();
    let mut split = campaign.split.take().ok_or_else(|| unknown(group))?;
    let index = split
        .paused
        .iter()
        .position(|paused| paused.group.id == group)
        .ok_or_else(|| unknown(group))?;
    let joining = split.paused.remove(index);
    let (here, there) = (campaign.clock.now_s, joining.clock.now_s);

    let fights = |battle: &Initiative| !battle.is_empty();
    let late = if there < here && fights(&joining.initiative) {
        Some(&joining.group.name)
    } else if here < there && fights(&campaign.initiative) {
        Some(&split.playing.name)
    } else {
        None
    };
    if let Some(name) = late {
        return Err(malformed(format!(
            "`{name}` still has to fight until the others are there"
        )));
    }

    let Passed {
        touched,
        warnings,
        expired,
    } = if there < here {
        let joins = |entity| joining.holds(entity);
        clock::pass_time(state, (there, here), &joins, env.reference())?
    } else {
        let running = |entity| state.campaign().paused_with(entity).is_none();
        clock::pass_time(state, (here, there), &running, env.reference())?
    };

    campaign.clock.now_s = here.max(there);
    join_battle(&mut campaign.initiative, joining.initiative);
    split.playing.members.extend(joining.group.members);
    campaign.split = (!split.paused.is_empty()).then_some(split);
    let moved = ClockMove {
        campaign,
        touched,
        warnings,
        expired,
        notes: Vec::new(),
    };
    Ok(clock::finish(state, moved, env))
}

/// Makes one order out of two. The battle that is played keeps its turn and its
/// round.
fn join_battle(battle: &mut Initiative, joining: Initiative) {
    if battle.is_empty() {
        *battle = joining;
        return;
    }
    if battle.current.is_none() {
        battle.current = joining.current;
        battle.round = joining.round;
    }
    battle.entries.extend(joining.entries);
    initiative::sort_entries(&mut battle.entries);
}

/// Takes a deleted entity out of its group and returns whether it was in one.
pub(super) fn forget(campaign: &mut Campaign, entity: EntityId) -> bool {
    let Some(split) = &mut campaign.split else {
        return false;
    };
    let paused = split.paused.iter_mut().map(|paused| &mut paused.group);
    let groups = paused.chain([&mut split.playing]);
    let mut found = false;
    for group in groups {
        found |= group.members.remove(&entity);
    }
    found
}

fn unknown(group: GroupId) -> EngineError {
    malformed(format!("no paused group {group}"))
}

fn malformed(reason: String) -> EngineError {
    EngineError::Malformed { reason }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            CampaignTime,
            FeedPayload,
            Formula,
            InitiativeEntry,
            PlayerId,
            Recharge,
            Resource,
            ResourceId,
            ResourceKind,
            RestKind,
            StatblockEntity,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
            TurnUse,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{Command, apply},
        content::{EmptyReference, ReferenceSource},
        dice::RollPlan,
        ports::store::CampaignSnapshot,
        state::{LoadedCampaign, WorkingSetMut},
    };

    struct Env;

    impl CommandEnv for Env {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(0)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(
            &mut self,
            _plan: &RollPlan,
        ) -> Result<localtt_core::types::DiceResult, EngineError> {
            Err(malformed("nobody rolls here".to_owned()))
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    fn at(seconds: i64) -> CampaignTime {
        CampaignTime::from_seconds(seconds)
    }

    /// Someone with a spell that runs out at `end` and an empty charge that
    /// comes back at dawn.
    fn creature(kind: EntityKind, name: &str, end: i64) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(8, 8);
        let mut creature = builder
            .build_entity(kind, EntityId::new(), name, PlayerId::new())
            .expect("a valid creature");
        creature.body.statuses.push(Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: "Light".to_owned(),
            reference: None,
            text: None,
            started_at: at(0),
            duration: StatusDuration::Timed {
                expires_at: at(end),
            },
            source: None,
            modifiers: Vec::new(),
        });
        creature.body.resources.push(Resource {
            id: ResourceId::new(),
            name: "Wand".to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::Const(1),
            current: 0,
            recharge: Recharge::Dawn,
        });
        creature
    }

    /// The table of these tests, with commands that must work.
    struct Table {
        state: LoadedCampaign,
        /// Ada, Bo, Cy and a goblin, in this order.
        ids: [EntityId; 4],
    }

    impl Table {
        fn new() -> Self {
            let cast = [
                creature(EntityKind::Pc, "Ada", 3_600),
                creature(EntityKind::Pc, "Bo", 3_600),
                creature(EntityKind::Pc, "Cy", 3_600),
                creature(EntityKind::Monster, "Goblin", 3_600),
            ];
            let ids = cast.each_ref().map(|creature| creature.id);
            let snapshot = CampaignSnapshot {
                campaign: CampaignBuilder::new("The Vault").build(),
                entities: cast.into_iter().map(AnyEntity::from).collect(),
                feed: Vec::new(),
                chat: Vec::new(),
            };
            Self {
                state: LoadedCampaign::from_snapshot(snapshot),
                ids,
            }
        }

        fn attempt(&mut self, command: &Command) -> Result<Transition, EngineError> {
            let transition = apply(&self.state, command, &mut Env)?;
            self.state.apply(&transition.patch());
            Ok(transition)
        }

        fn run(&mut self, command: &Command) -> Transition {
            self.attempt(command).expect("the command works")
        }

        /// Splits Bo off and gives the id of the new group.
        fn split_off_bo(&mut self) -> GroupId {
            self.run(&Command::SplitParty {
                name: " Scouts ".to_owned(),
                members: vec![self.ids[1]],
            });
            self.split().paused[0].group.id
        }

        fn split(&self) -> &Split {
            let split = self.state.campaign().split.as_ref();
            split.expect("the party is split")
        }

        fn wait(&mut self, by_seconds: i64) -> Transition {
            self.run(&Command::AdvanceClock { by_seconds })
        }

        /// Puts someone into the running battle and starts it.
        fn fight(&mut self, fighters: &[(EntityId, i32)]) {
            for &(entity, value) in fighters {
                self.run(&Command::SetInitiative {
                    entity,
                    value,
                    hidden: None,
                });
            }
            self.run(&Command::AdvanceInitiative);
        }

        /// Plays the running battle to the end of its round.
        fn round(&mut self) {
            for _ in 0..self.state.campaign().initiative.entries.len() {
                self.run(&Command::AdvanceInitiative);
            }
        }

        fn time_of(&self, index: usize) -> i64 {
            let campaign = self.state.campaign();
            campaign.time_of(self.ids[index]).seconds()
        }

        fn charge_of(&self, index: usize) -> i32 {
            match self.state.entity(self.ids[index]) {
                Ok(Some(AnyEntity::Statblock(creature))) => creature.body.resources[0].current,
                other => panic!("expected a statblock, got {other:?}"),
            }
        }
    }

    /// Whose light went out in `transition`.
    fn darkened(transition: &Transition) -> Vec<EntityId> {
        let entries = transition.feed_appends.iter();
        entries
            .filter(|entry| matches!(entry.payload, FeedPayload::StatusExpired { .. }))
            .filter_map(|entry| entry.entity)
            .collect()
    }

    #[test]
    fn whoever_splits_off_waits_while_the_others_play() {
        let mut table = Table::new();
        let [ada, bo, cy, _] = table.ids;
        table.split_off_bo();
        assert_eq!(table.split().paused[0].group.name, "Scouts");
        assert_eq!(table.split().playing.members, BTreeSet::from([ada, cy]));

        let transition = table.wait(36_000);

        assert_eq!([0, 1, 3].map(|it| table.time_of(it)), [36_000, 0, 36_000]);
        assert!(!darkened(&transition).contains(&bo));
        assert_eq!(darkened(&transition).len(), 3);
        assert_eq!([0, 1, 3].map(|it| table.charge_of(it)), [1, 0, 1]);
    }

    #[test]
    fn what_a_player_owns_is_part_of_the_party() {
        let mut builder = CampaignBuilder::new("The Vault");
        let dm = builder.dm("Dungeon Master");
        let player = builder.player("Bea");
        let cast = [
            (EntityKind::Pc, player),
            (EntityKind::Pc, player),
            (EntityKind::Familiar, player),
            (EntityKind::Npc, dm),
        ];
        let cast = cast.map(|(kind, owner)| {
            let mut creature = creature(kind, "Somebody", 60);
            creature.owner = owner;
            creature
        });
        let [ada, bo, owl, _] = cast.each_ref().map(|creature| creature.id);
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: builder.build(),
            entities: cast.into_iter().map(AnyEntity::from).collect(),
            feed: Vec::new(),
            chat: Vec::new(),
        });

        let transition = split_command(&state, "Scouts", &[bo], &mut Env).expect("Bo may leave");

        let split = transition.campaign.and_then(|campaign| campaign.split);
        let members = split.map(|split| split.playing.members);
        assert_eq!(members, Some(BTreeSet::from([ada, owl])));
    }

    #[test]
    fn a_deleted_creature_is_in_no_group() {
        let mut together = CampaignBuilder::new("The Vault").build();
        assert!(!forget(&mut together, EntityId::new()));

        let mut table = Table::new();
        let [ada, bo, _, goblin] = table.ids;
        table.split_off_bo();
        let mut campaign = table.state.campaign().clone();
        assert!(forget(&mut campaign, ada) && forget(&mut campaign, bo));
        assert!(!forget(&mut campaign, goblin));
    }

    #[test]
    fn switching_swaps_the_clocks_and_the_battles() {
        let mut table = Table::new();
        let [ada, bo, _, goblin] = table.ids;
        let scouts = table.split_off_bo();
        table.fight(&[(ada, 15), (goblin, 9)]);
        table.round();
        let fight = table.state.campaign().initiative.clone();

        let transition = table.run(&Command::SwitchGroup { group: scouts });

        assert!(transition.feed_appends.is_empty() && transition.upserts.is_empty());
        assert_eq!([0, 1, 3].map(|it| table.time_of(it)), [6, 0, 6]);
        assert!(table.state.campaign().initiative.is_empty());
        assert_eq!(table.split().playing.id, scouts);

        // The scouts have a fight of their own, and the first one stands still.
        table.fight(&[(bo, 3)]);
        table.round();
        table.round();
        assert_eq!([0, 1, 3].map(|it| table.time_of(it)), [6, 12, 6]);
        assert_eq!(table.split().paused[0].initiative, fight);

        let party = table.split().paused[0].group.id;
        table.run(&Command::SwitchGroup { group: party });
        assert_eq!(table.state.campaign().initiative, fight);
        assert_eq!(table.split().paused[0].initiative.round, 3);
    }

    #[test]
    fn a_group_that_is_behind_catches_up_when_they_meet() {
        let mut table = Table::new();
        let bo = table.ids[1];
        let scouts = table.split_off_bo();
        table.wait(36_000);

        let transition = table.run(&Command::MeetGroup { group: scouts });

        assert!(table.state.campaign().split.is_none());
        assert_eq!(table.time_of(1), 36_000);
        assert_eq!(darkened(&transition), [bo]);
        assert_eq!([0, 1, 2].map(|it| table.charge_of(it)), [1, 1, 1]);
    }

    #[test]
    fn the_group_that_is_played_catches_up_too() {
        let mut table = Table::new();
        let bo = table.ids[1];
        let scouts = table.split_off_bo();
        table.run(&Command::SwitchGroup { group: scouts });
        table.wait(36_000);
        let party = table.split().paused[0].group.id;
        table.run(&Command::SwitchGroup { group: party });

        let transition = table.run(&Command::MeetGroup { group: scouts });

        assert_eq!([0, 1, 3].map(|it| table.time_of(it)), [36_000; 3]);
        assert!(!darkened(&transition).contains(&bo), "it went out before");
        assert_eq!(darkened(&transition).len(), 3, "the goblin came with them");
    }

    #[test]
    fn nobody_skips_rounds_of_a_fight() {
        let mut table = Table::new();
        let [ada, bo, _, goblin] = table.ids;
        let scouts = table.split_off_bo();
        table.fight(&[(ada, 15), (goblin, 9)]);
        table.run(&Command::SwitchGroup { group: scouts });
        table.wait(12);
        let party = table.split().paused[0].group.id;
        let early = table.attempt(&Command::MeetGroup { group: party });
        assert!(matches!(early, Err(EngineError::Malformed { .. })));
        table.run(&Command::SwitchGroup { group: party });
        let early = table.attempt(&Command::MeetGroup { group: scouts });
        assert!(matches!(early, Err(EngineError::Malformed { .. })));

        table.round();
        table.round();
        table.run(&Command::MeetGroup { group: scouts });

        let campaign = table.state.campaign();
        assert_eq!((campaign.initiative.round, table.time_of(1)), (3, 12));
        assert_eq!(campaign.initiative.entries.len(), 2);
        table.fight(&[(bo, 11)]);
        assert_eq!(table.state.campaign().initiative.entries[1].entity, bo);
    }

    #[test]
    fn two_battles_become_one() {
        let mut table = Table::new();
        let [ada, bo, cy, goblin] = table.ids;
        let scouts = table.split_off_bo();
        table.fight(&[(ada, 15), (goblin, 9)]);
        table.run(&Command::SwitchGroup { group: scouts });
        table.fight(&[(bo, 11)]);
        let party = table.split().paused[0].group.id;

        table.run(&Command::MeetGroup { group: party });

        let campaign = table.state.campaign();
        let order: Vec<_> = campaign
            .initiative
            .entries
            .iter()
            .map(|it| it.entity)
            .collect();
        assert_eq!(order, [ada, bo, goblin]);
        assert_eq!(campaign.initiative.current, Some(bo), "it stays their turn");
        assert!(campaign.paused_with(cy).is_none());
    }

    #[test]
    fn whoever_leaves_a_fight_is_out_of_its_order() {
        let mut table = Table::new();
        let [ada, bo, _, goblin] = table.ids;
        table.fight(&[(bo, 20), (ada, 15), (goblin, 9)]);

        table.split_off_bo();

        let battle = &table.state.campaign().initiative;
        assert_eq!(battle.entries.len(), 2);
        assert_eq!(battle.current, Some(ada));
    }

    #[test]
    fn a_split_that_makes_no_sense_is_refused() {
        let mut table = Table::new();
        let [ada, bo, cy, _] = table.ids;
        let mut refused = |name: &str, members: Vec<EntityId>| {
            let name = name.to_owned();
            let split = Command::SplitParty { name, members };
            table.attempt(&split).is_err()
        };
        assert!(refused("Scouts", Vec::new()), "nobody leaves");
        assert!(refused("Scouts", vec![ada, bo, cy]), "nobody stays");
        assert!(refused(" ", vec![bo]), "no name");
        assert!(refused("Scouts", vec![EntityId::new()]), "a stranger");

        let scouts = table.split_off_bo();
        let gone = GroupId::new();
        for command in [
            Command::SwitchGroup { group: gone },
            Command::MeetGroup { group: gone },
            Command::SplitParty {
                name: "Others".to_owned(),
                members: vec![bo],
            },
        ] {
            assert!(table.attempt(&command).is_err(), "{command:?}");
        }
        assert_eq!(table.split().paused[0].group.id, scouts);
    }

    #[test]
    fn a_paused_creature_does_nothing_that_takes_time() {
        let mut table = Table::new();
        let bo = table.ids[1];
        table.split_off_bo();
        let rest = |advance_seconds| Command::LongRest {
            entity: bo,
            advance_seconds,
            expected_rev: None,
        };

        for command in [
            Command::Rest {
                rest: RestKind::Short,
                entities: vec![bo],
                advance_seconds: 3_600,
                rations: false,
            },
            Command::Travel {
                entities: vec![bo],
                hours: 1,
                saves: None,
            },
            Command::SetInitiative {
                entity: bo,
                value: 3,
                hidden: None,
            },
            rest(Some(60)),
        ] {
            assert!(table.attempt(&command).is_err(), "{command:?}");
        }
        table.run(&rest(None));
        assert_eq!(table.time_of(1), 0);
    }

    #[test]
    fn a_new_status_starts_at_the_time_of_its_group() {
        let mut table = Table::new();
        let bo = table.ids[1];
        table.split_off_bo();
        table.wait(600);

        let transition = table.run(&Command::AddStatus {
            entity: bo,
            status: crate::commands::StatusSpec {
                kind: StatusKind::Condition,
                name: "Prone".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        });

        let AnyEntity::Statblock(bo) = &transition.upserts[0] else {
            panic!("Bo is a statblock");
        };
        assert_eq!(bo.body.statuses[1].started_at, at(0));
    }

    #[test]
    fn a_renamed_or_deleted_creature_is_followed_into_a_paused_battle() {
        let mut table = Table::new();
        let [ada, _, _, goblin] = table.ids;
        let scouts = table.split_off_bo();
        table.fight(&[(ada, 15), (goblin, 9)]);
        table.run(&Command::SwitchGroup { group: scouts });

        table.run(&Command::RenameEntity {
            entity: goblin,
            name: "Snag".to_owned(),
            expected_rev: None,
        });
        table.run(&Command::DeleteEntity {
            entity: ada,
            expected_rev: None,
        });

        let paused = &table.split().paused[0];
        let names: Vec<_> = paused
            .initiative
            .entries
            .iter()
            .map(|it| &it.name)
            .collect();
        assert_eq!(names, ["Snag"]);
        assert!(!paused.group.members.contains(&ada));
    }

    #[test]
    fn a_battle_joins_an_empty_one_as_it_is() {
        let entry = |value| InitiativeEntry {
            entity: EntityId::new(),
            name: "Goblin".to_owned(),
            owner: PlayerId::new(),
            value,
            hidden: false,
            turn: TurnUse::default(),
        };
        let running = Initiative {
            entries: vec![entry(5)],
            current: None,
            round: 0,
        };
        let mut started = running.clone();
        started.entries[0].value = 9;
        started.current = Some(started.entries[0].entity);
        started.round = 4;

        let mut empty = Initiative::default();
        join_battle(&mut empty, started.clone());
        assert_eq!(empty, started);

        let mut waiting = running;
        join_battle(&mut waiting, started.clone());
        assert_eq!((waiting.current, waiting.round), (started.current, 4));
        let values: Vec<_> = waiting.entries.iter().map(|it| it.value).collect();
        assert_eq!(values, [9, 5]);
    }
}
