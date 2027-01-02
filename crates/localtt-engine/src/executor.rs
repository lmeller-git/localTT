//! The single-writer command loop (see `docs/engine.md` section 2).

use localtt_core::types::{EntityId, PlayerId};

use crate::{
    commands::{Command, CommandEnv, Event, Transition, Voice},
    content::ReferenceSource,
    error::{EngineError, Warning},
    ports::store::{CampaignStore, StatePatch},
    state::{WorkingSet, WorkingSetMut},
};

/// The single-writer command loop.
///
/// The executor owns the campaign's working set and the command environment;
/// the store is passed to each call, so one executor serves the whole process
/// and a caller can run `StoreBackup` between commands without taking the
/// executor apart. It is `Send`, deliberately not `Sync`: the server serializes
/// access with one actor.
///
/// Every command runs `plan -> persist -> commit`: [`Executor::plan_as`]
/// computes the [`Plan`], the caller writes [`Plan::patch`] to its store, and
/// [`Plan::commit`] publishes it to the working set. Durable before visible
/// (ENG-2): a plan that is dropped, or whose store write failed, leaves the
/// working set untouched. [`Executor::execute_as`] runs the whole sequence
/// against a synchronous [`CampaignStore`]; an asynchronous caller drives the
/// three steps itself and awaits its store between them.
pub struct Executor {
    state: Box<dyn WorkingSetMut>,
    env: Box<dyn CommandEnv>,
}

impl Executor {
    /// Creates an executor over a working set and an environment.
    #[must_use]
    #[inline]
    pub fn new(state: Box<dyn WorkingSetMut>, env: Box<dyn CommandEnv>) -> Self {
        Self { state, env }
    }

    /// The visible state, for services (7.8) and tests.
    #[must_use]
    #[inline]
    pub fn state(&self) -> &dyn WorkingSet {
        self.state.as_ref()
    }

    /// The mutable working set, bypassing the store.
    ///
    /// Test support only: applying a patch here skips persistence, so it breaks
    /// durable-before-visible. Tests use it to stage a state a command could not
    /// produce.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    #[inline]
    pub fn state_mut(&mut self) -> &mut dyn WorkingSetMut {
        self.state.as_mut()
    }

    /// The environment's content source, for read services that resolve
    /// references (`services::derived_sheet`).
    #[must_use]
    #[inline]
    pub fn reference(&self) -> &dyn ReferenceSource {
        self.env.reference()
    }

    /// Computes the effect of one command attributed to `actor` without
    /// persisting or publishing anything.
    ///
    /// The authorization pre-check runs before any command work (see
    /// `docs/engine.md` section 5); the actor is then recorded for roll
    /// attribution and the audit trail. Every client mutation must come
    /// through here or [`Executor::execute_as`].
    ///
    /// # Errors
    ///
    /// [`EngineError::Unauthorized`] when the pre-check refuses the actor, and
    /// whatever the command's own validation refuses. A refused command
    /// changes nothing.
    ///
    /// # Panics
    ///
    /// Panics when the command builds a patch that breaks an engine
    /// invariant (a revision that does not advance by one, an unordered
    /// patch): an engine bug, not a client error.
    #[inline]
    pub fn plan_as(&mut self, actor: PlayerId, command: &Command) -> Result<Plan<'_>, EngineError> {
        pre_check(self.state.as_ref(), actor, command)?;
        let transition = crate::commands::apply_as(
            self.state.as_ref(),
            command,
            self.env.as_mut(),
            Some(actor),
        )?;
        Plan::new(self, transition)
    }

    /// Plans, persists and commits one command attributed to `actor`.
    ///
    /// # Errors
    ///
    /// Everything [`Executor::plan_as`] refuses, and [`EngineError::Store`]
    /// when the store write fails; in that case the working set is untouched.
    #[inline]
    pub fn execute_as(
        &mut self,
        store: &mut dyn CampaignStore,
        actor: PlayerId,
        command: &Command,
    ) -> Result<Executed, EngineError> {
        let plan = self.plan_as(actor, command)?;
        store.apply(&plan.patch())?;
        Ok(plan.commit())
    }

    /// [`Executor::plan_as`] with no actor and no authorization pre-check.
    /// Actor-requiring commands are refused as `Malformed`.
    ///
    /// Test support only: production code must come through
    /// [`Executor::plan_as`].
    ///
    /// # Errors
    ///
    /// Whatever the command's own validation refuses.
    ///
    /// # Panics
    ///
    /// As [`Executor::plan_as`].
    #[cfg(any(test, feature = "testing"))]
    #[inline]
    pub fn plan(&mut self, command: &Command) -> Result<Plan<'_>, EngineError> {
        let transition = crate::commands::apply(self.state.as_ref(), command, self.env.as_mut())?;
        Plan::new(self, transition)
    }

    /// [`Executor::execute_as`] with no actor and no authorization pre-check.
    ///
    /// Test support only: production code must come through
    /// [`Executor::execute_as`].
    ///
    /// # Errors
    ///
    /// As [`Executor::execute_as`], minus the authorization refusal.
    #[cfg(any(test, feature = "testing"))]
    #[inline]
    pub fn execute(
        &mut self,
        store: &mut dyn CampaignStore,
        command: &Command,
    ) -> Result<Executed, EngineError> {
        let plan = self.plan(command)?;
        store.apply(&plan.patch())?;
        Ok(plan.commit())
    }
}

/// One planned command: a computed transition that is not yet durable or
/// visible.
///
/// A plan borrows its [`Executor`] mutably, so no second command can be planned
/// against the same state until this one is committed or dropped. Dropping it
/// discards the transition and changes nothing.
#[must_use = "a plan does nothing until it is persisted and committed"]
pub struct Plan<'a> {
    executor: &'a mut Executor,
    transition: Transition,
}

impl<'a> Plan<'a> {
    /// Asserts the engine's own invariants on the transition before anything
    /// can write it: every upsert advances its revision by exactly one and the
    /// patch shape holds.
    fn new(executor: &'a mut Executor, transition: Transition) -> Result<Self, EngineError> {
        assert_upserts(executor.state.as_ref(), &transition)?;
        assert_patch_shape(&transition.patch());
        Ok(Self {
            executor,
            transition,
        })
    }

    /// The patch the store must apply, in one transaction, before
    /// [`Plan::commit`].
    #[must_use]
    #[inline]
    pub fn patch(&self) -> StatePatch<'_> {
        self.transition.patch()
    }

    /// Publishes the persisted patch to the working set and returns the
    /// command's warnings and events.
    ///
    /// Call this only after the store applied [`Plan::patch`]; publishing a
    /// patch the store never saw breaks durable-before-visible.
    #[must_use]
    #[inline]
    pub fn commit(self) -> Executed {
        let Self {
            executor,
            transition,
        } = self;
        executor.state.apply(&transition.patch());
        Executed {
            warnings: transition.warnings,
            events: transition.events,
        }
    }
}

/// The U6 pre-check: classifies `command` and rejects a disallowed actor before
/// any command work runs (see `docs/engine.md` section 5). An absent target entity defers
/// to the command's own `NotFound`.
fn pre_check(
    state: &dyn WorkingSet,
    actor: PlayerId,
    command: &Command,
) -> Result<(), EngineError> {
    match classify(command) {
        Requirement::Dm => {
            if crate::authz::dm(state.campaign(), actor) {
                Ok(())
            } else {
                Err(EngineError::Unauthorized {
                    actor,
                    entity: None,
                })
            }
        }
        Requirement::Member => {
            if crate::authz::member(state.campaign(), actor) {
                Ok(())
            } else {
                Err(EngineError::Unauthorized {
                    actor,
                    entity: None,
                })
            }
        }
        Requirement::Read(id) => {
            let Some(entity) = state.entity(id)? else {
                return Ok(());
            };
            if crate::authz::can_read(state.campaign(), &entity, actor) {
                Ok(())
            } else {
                Err(EngineError::Unauthorized {
                    actor,
                    entity: Some(id),
                })
            }
        }
        Requirement::Write(id) => {
            let Some(entity) = state.entity(id)? else {
                return Ok(());
            };
            if crate::authz::can_write(state.campaign(), &entity, actor) {
                Ok(())
            } else {
                Err(EngineError::Unauthorized {
                    actor,
                    entity: Some(id),
                })
            }
        }
        Requirement::Owner(id) => owner_or_dm(state, actor, id),
    }
}

/// Accepts the campaign DM or the entity's current owner.
fn owner_or_dm(
    state: &dyn WorkingSet,
    actor: PlayerId,
    entity: EntityId,
) -> Result<(), EngineError> {
    let Some(document) = state.entity(entity)? else {
        return Ok(());
    };
    if crate::authz::dm(state.campaign(), actor) || document.owner() == actor {
        Ok(())
    } else {
        Err(EngineError::Unauthorized {
            actor,
            entity: Some(entity),
        })
    }
}

/// Fails fast when an upsert does not advance the stored revision by exactly
/// one (or start a created entity at revision 1).
fn assert_upserts(state: &dyn WorkingSet, transition: &Transition) -> Result<(), EngineError> {
    for upsert in &transition.upserts {
        let id = upsert.id();
        match state.entity(id)? {
            Some(previous) => match previous.rev().checked_add(1) {
                Some(expected) => assert!(
                    upsert.rev() == expected,
                    "engine bug: the upsert for {id} must stamp revision {expected}, got {}",
                    upsert.rev()
                ),
                None => {
                    panic!("entity {id} is at the revision ceiling: no next revision exists")
                }
            },
            None => assert!(
                upsert.rev() == 1,
                "engine bug: a created entity must start at revision 1, got {}",
                upsert.rev()
            ),
        }
    }
    Ok(())
}

/// What a command needs from the actor before any command work runs
/// (see `docs/engine.md` section 5).
#[derive(Debug, PartialEq, Eq)]
enum Requirement {
    /// The actor must be this campaign's DM (`AdvanceClock`, `SetClock`).
    Dm,
    /// The actor must be a roster member; no entity is involved.
    Member,
    /// The actor must be able to read the entity.
    Read(EntityId),
    /// The actor must be able to write the entity.
    Write(EntityId),
    /// The actor must be the entity's owner or the campaign DM.
    Owner(EntityId),
}

/// Classifies `command` into the pre-check [`Requirement`] it must satisfy
/// (see `docs/engine.md` section 5). Matched exhaustively: a new command variant must
/// choose a requirement here.
fn classify(command: &Command) -> Requirement {
    match command {
        Command::AdvanceClock { .. }
        | Command::SetClock { .. }
        | Command::Rest { .. }
        | Command::Travel { .. }
        | Command::SplitParty { .. }
        | Command::SwitchGroup { .. }
        | Command::MeetGroup { .. } => Requirement::Dm,
        Command::AdvanceInitiative
        | Command::ClearInitiative
        | Command::RemoveInitiative { .. }
        | Command::SetInitiativeTurn { .. } => Requirement::Dm,
        Command::SetInitiative { entity, .. }
        | Command::EndTurn { entity }
        | Command::SetTurnUse { entity, .. } => Requirement::Owner(*entity),
        Command::AddPlayer { .. }
        | Command::SetPlayerToken { .. }
        | Command::RotateDmKey { .. }
        | Command::RemovePlayer { .. } => Requirement::Dm,
        Command::CreateEntity { .. } | Command::ImportCharacter { .. } => Requirement::Member,
        Command::GiveHandout { .. }
        | Command::IdentifyItem { .. }
        | Command::AddInventoryItem {
            unidentified: Some(_),
            ..
        } => Requirement::Dm,
        Command::TransferItems { source, .. } => Requirement::Write(*source),
        Command::TransferCoins { source, .. } => Requirement::Write(*source),
        Command::TransferEntity { entity, .. }
        | Command::SetAcl { entity, .. }
        | Command::DeleteEntity { entity, .. } => Requirement::Owner(*entity),
        Command::Roll {
            entity: Some(id),
            ammunition: Some(_),
            ..
        } => Requirement::Write(*id),
        Command::Roll {
            entity: Some(id), ..
        } => Requirement::Read(*id),
        Command::Roll { entity: None, .. } => Requirement::Member,
        Command::Say { voice, .. } => match voice {
            Voice::Own => Requirement::Member,
            Voice::Creature { entity } => Requirement::Write(*entity),
            Voice::Name { .. } => Requirement::Dm,
        },
        Command::ProposeEffect {
            entity: Some(id), ..
        } => Requirement::Write(*id),
        Command::ProposeEffect { entity: None, .. }
        | Command::JudgeEffect { .. }
        | Command::SetAutomaticEffects { .. }
        | Command::AimEffect { .. }
        | Command::SettleEffect { .. } => Requirement::Dm,
        // Who owes which roll, whose effect it is, and who says of a seat that
        // an agent plays it, is up to the command.
        Command::AnswerEffect { .. }
        | Command::MarkAgent { .. }
        | Command::ExtendEffect { .. }
        | Command::WithdrawEffect { .. } => Requirement::Member,
        Command::RenameEntity { entity, .. }
        | Command::AttachFile { entity, .. }
        | Command::RemoveFile { entity, .. }
        | Command::SetPortrait { entity, .. }
        | Command::EditText { entity, .. }
        | Command::EditStatblock { entity, .. }
        | Command::LevelUp { entity, .. }
        | Command::UpdateCharacter { entity, .. }
        | Command::SetOverride { entity, .. }
        | Command::AddStatus { entity, .. }
        | Command::RemoveStatus { entity, .. }
        | Command::EditStatusDuration { entity, .. }
        | Command::AddInventoryItem { entity, .. }
        | Command::EditInventoryItem { entity, .. }
        | Command::UseItem { entity, .. }
        | Command::CollectAmmunition { entity, .. }
        | Command::RemoveInventoryItem { entity, .. }
        | Command::ApplyDamage { entity, .. }
        | Command::Heal { entity, .. }
        | Command::SetTempHp { entity, .. }
        | Command::SetDeathSaves { entity, .. }
        | Command::SpendResource { entity, .. }
        | Command::RestoreResource { entity, .. }
        | Command::ShortRest { entity, .. }
        | Command::LongRest { entity, .. }
        | Command::CastSpell { entity, .. }
        | Command::AddSpell { entity, .. }
        | Command::EditSpell { entity, .. }
        | Command::RemoveSpell { entity, .. }
        | Command::AddResource { entity, .. }
        | Command::EditResource { entity, .. }
        | Command::RemoveResource { entity, .. }
        | Command::BeginConcentration { entity, .. }
        | Command::EndConcentration { entity, .. }
        | Command::SpendHitDie { entity, .. } => Requirement::Write(*entity),
    }
}

/// Fails fast when an engine-built patch violates the store's shape
/// preconditions (5.1, `StatePatch`): upserts strictly ascending by id (no
/// duplicate revisions) plus everything [`StatePatch::validate`] checks. The
/// store re-checks these and would answer `InvalidPatch`; asserting here keeps
/// an engine bug local, with the command context, instead of indistinguishable
/// from a store fault.
fn assert_patch_shape(patch: &StatePatch<'_>) {
    assert!(
        patch
            .upserts
            .windows(2)
            .all(|pair| pair[0].id() < pair[1].id()),
        "engine bug: upserts are not strictly ascending by id"
    );
    if let Err(fault) = patch.validate() {
        panic!("engine bug: {fault}");
    }
}

/// A committed command's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Executed {
    /// Non-blocking rule outcomes, in the order the rules produced them.
    pub warnings: Vec<Warning>,
    /// The ordered delivery hint for U7 (5.7).
    pub events: Vec<Event>,
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
    };

    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AclEntry,
            AclLevel,
            AnyEntity,
            AttachedFile,
            Campaign,
            CampaignTime,
            Coins,
            DeathSaves,
            DiceExpr,
            DiceResult,
            EntityId,
            EntityKind,
            Ext,
            FeedEntry,
            FileId,
            Formula,
            GroupId,
            InlineItem,
            InventoryEntryId,
            InventoryItem,
            ItemKind,
            ItemLook,
            ItemState,
            KnownStat,
            PlayerId,
            Recharge,
            ResourceId,
            ResourceKind,
            RestKind,
            SpellEntryId,
            SpellcastingBlockId,
            StatKey,
            StatblockEntity,
            StatusDuration,
            StatusId,
            StatusKind,
            Tally,
            TokenHash,
            TurnPart,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{ItemMove, NewSpell, RollSpec, SpellPlacement, StatusSpec},
        content::{EmptyReference, ReferenceSource},
        dice::RollPlan,
        ports::store::{CampaignSnapshot, StatePatch, StoreFault},
        state::LoadedCampaign,
    };

    const FIXED_TIME: i64 = 1_750_000_000;

    struct FixedEnv;

    impl CommandEnv for FixedEnv {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(FIXED_TIME)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Err(EngineError::Environment {
                reason: "no dice source is configured".to_owned(),
            })
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    /// A clock with observable continuity: every reading advances the stamp.
    struct CountingEnv {
        tick: Arc<AtomicU64>,
    }

    impl CommandEnv for CountingEnv {
        fn now(&self) -> UnixTime {
            let tick = self.tick.fetch_add(1, Ordering::SeqCst);
            UnixTime::from_seconds(
                FIXED_TIME + i64::try_from(tick).expect("the test stays in i64 range"),
            )
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &EmptyReference
        }

        fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Err(EngineError::Environment {
                reason: "no dice source is configured".to_owned(),
            })
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    /// A store double: keeps the applied documents as its snapshot, and can be
    /// switched to failing writes.
    struct RecordingStore {
        campaign: Option<Campaign>,
        entities: BTreeMap<EntityId, AnyEntity>,
        feed: Vec<FeedEntry>,
        fail_writes: bool,
    }

    impl RecordingStore {
        fn seeded(campaign: Campaign, entities: Vec<AnyEntity>) -> Self {
            Self {
                campaign: Some(campaign),
                entities: entities
                    .into_iter()
                    .map(|entity| (entity.id(), entity))
                    .collect(),
                feed: Vec::new(),
                fail_writes: false,
            }
        }
    }

    impl CampaignStore for RecordingStore {
        fn load(&self) -> Result<CampaignSnapshot, StoreFault> {
            let campaign = self.campaign.clone().ok_or(StoreFault::NoCampaign)?;
            Ok(CampaignSnapshot {
                campaign,
                entities: self.entities.values().cloned().collect(),
                feed: self.feed.clone(),
                chat: Vec::new(),
            })
        }

        fn apply(&mut self, patch: &StatePatch<'_>) -> Result<(), StoreFault> {
            if self.fail_writes {
                return Err(StoreFault::Unavailable {
                    message: "the disk is full".to_owned(),
                });
            }
            if let Some(campaign) = patch.campaign {
                self.campaign = Some(campaign.clone());
            }
            for entity in &patch.upserts {
                self.entities.insert(entity.id(), (*entity).clone());
            }
            for id in &patch.removals {
                self.entities.remove(id);
            }
            if let Some(keep_from) = patch.feed_keep_from {
                self.feed.retain(|entry| entry.id >= keep_from);
            }
            for entry in &patch.feed_appends {
                self.feed.push((*entry).clone());
            }
            Ok(())
        }
    }

    fn item() -> InventoryItem {
        InventoryItem::Inline(InlineItem {
            name: "Longsword".to_owned(),
            description: String::new(),
            kind: ItemKind::Weapon,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::new(),
        })
    }

    fn wizard(id: EntityId, max: i32, current: i32) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(max, current);
        AnyEntity::from(
            builder
                .build_entity(EntityKind::Pc, id, "Aria", PlayerId::new())
                .expect("abilities and hp are set"),
        )
    }

    fn statblock_of(state: &dyn WorkingSet, id: EntityId) -> StatblockEntity {
        match state
            .entity(id)
            .expect("the load-all view never fails")
            .expect("the entity exists")
        {
            AnyEntity::Statblock(document) => document,
            other => panic!("{id} is a statblock, got {other:?}"),
        }
    }

    #[test]
    fn execute_creates_a_document_and_reloads_it() {
        let mut builder = CampaignBuilder::new("Creation");
        let dm = builder.dm("DM");
        let player = builder.player("Player");
        let campaign = builder.build();
        let mut store = RecordingStore::seeded(campaign, Vec::new());
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 12);
        let entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", player)
            .expect("abilities and hp are set");
        let id = entity.id;

        let executed = executor
            .execute_as(
                &mut store,
                dm,
                &Command::CreateEntity {
                    entity: Box::new(AnyEntity::from(entity)),
                },
            )
            .expect("the DM creates a character");

        assert_eq!(
            executed.events,
            vec![Event::EntityChanged {
                id,
                rev: 1,
                kind: EntityKind::Pc,
            }]
        );
        let working = statblock_of(executor.state(), id);
        assert_eq!(working.owner, player);
        assert_eq!(working.rev, 1);
        assert_eq!(working.created_at, UnixTime::from_seconds(FIXED_TIME));

        let reloaded = CampaignStore::load(&store).expect("the creation was committed");
        assert_eq!(reloaded.entities.len(), 1);
        assert_eq!(reloaded.entities[0].id(), id);
        assert_eq!(reloaded.entities[0].rev(), 1);
    }

    #[test]
    fn execute_persists_then_publishes() {
        let id = EntityId::new();
        let campaign = CampaignBuilder::new("Curse of the Vault").build();
        let mut store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        let executed = executor
            .execute(
                &mut store,
                &Command::ApplyDamage {
                    entity: id,
                    amount: 12,
                    expected_rev: None,
                },
            )
            .expect("damage is bookkeeping");

        assert_eq!(
            executed.events,
            vec![Event::EntityChanged {
                id,
                rev: 1,
                kind: EntityKind::Pc,
            }]
        );
        let working = statblock_of(executor.state(), id);
        assert_eq!(working.body.hp.current, 20);
        assert_eq!(working.rev, 1);
        assert_eq!(working.updated_at, UnixTime::from_seconds(FIXED_TIME));

        let loaded = CampaignStore::load(&store).expect("the write went through");
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entities[0].rev(), 1);
        match &loaded.entities[0] {
            AnyEntity::Statblock(document) => assert_eq!(document.body.hp.current, 20),
            other => panic!("the wizard is a statblock, got {other:?}"),
        }
    }

    fn assert_send<T: Send>() {}

    #[test]
    fn the_executor_and_its_plan_move_to_the_actor_thread() {
        assert_send::<Executor>();
        assert_send::<Plan<'static>>();
    }

    fn damage(id: EntityId, amount: i32) -> Command {
        Command::ApplyDamage {
            entity: id,
            amount,
            expected_rev: None,
        }
    }

    #[test]
    fn a_dropped_plan_leaves_the_working_set_untouched() {
        let id = EntityId::new();
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let actor = builder.dm("DM");
        let campaign = builder.build();
        let store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        let plan = executor
            .plan_as(actor, &damage(id, 12))
            .expect("damage is bookkeeping");
        assert_eq!(plan.patch().upserts.len(), 1);
        drop(plan);

        let working = statblock_of(executor.state(), id);
        assert_eq!(working.body.hp.current, 32);
        assert_eq!(working.rev, 0);
    }

    #[test]
    fn a_committed_plan_publishes_exactly_its_patch() {
        let id = EntityId::new();
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let actor = builder.dm("DM");
        let campaign = builder.build();
        let store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        let plan = executor
            .plan_as(actor, &damage(id, 12))
            .expect("damage is bookkeeping");
        let planned_rev = plan.patch().upserts[0].rev();
        let executed = plan.commit();

        assert_eq!(executed.events.len(), 1);
        let working = statblock_of(executor.state(), id);
        assert_eq!(working.body.hp.current, 20);
        assert_eq!(working.rev, planned_rev);
    }

    #[test]
    fn one_executor_serves_successive_commands() {
        let id = EntityId::new();
        let campaign = CampaignBuilder::new("Curse of the Vault").build();
        let mut store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let tick = Arc::new(AtomicU64::new(0));
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(CountingEnv {
                tick: Arc::clone(&tick),
            }),
        );

        executor
            .execute(&mut store, &damage(id, 12))
            .expect("damage is bookkeeping");
        executor
            .execute(
                &mut store,
                &Command::ApplyDamage {
                    entity: id,
                    amount: 5,
                    expected_rev: Some(1),
                },
            )
            .expect("the state carries rev 1");

        let working = statblock_of(executor.state(), id);
        assert_eq!(working.body.hp.current, 15);
        assert_eq!(working.rev, 2);
        assert_eq!(
            working.updated_at,
            UnixTime::from_seconds(FIXED_TIME + 1),
            "the environment supplies the second clock reading"
        );
        assert_eq!(tick.load(Ordering::SeqCst), 2);

        let loaded = CampaignStore::load(&store).expect("the writes went through");
        let persisted = loaded
            .entities
            .into_iter()
            .find(|entity| entity.id() == id)
            .expect("the entity was persisted");
        match persisted {
            AnyEntity::Statblock(document) => {
                assert_eq!(document.body.hp.current, 15);
                assert_eq!(document.rev, 2);
            }
            other => panic!("the wizard is a statblock, got {other:?}"),
        }
    }

    #[test]
    fn a_store_fault_leaves_both_copies_untouched() {
        let id = EntityId::new();
        let campaign = CampaignBuilder::new("Curse of the Vault").build();
        let mut store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        store.fail_writes = true;
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        let result = executor.execute(
            &mut store,
            &Command::ApplyDamage {
                entity: id,
                amount: 12,
                expected_rev: None,
            },
        );

        assert!(matches!(
            result,
            Err(EngineError::Store(StoreFault::Unavailable { .. }))
        ));
        let working = statblock_of(executor.state(), id);
        assert_eq!(working.body.hp.current, 32, "the publish never ran");
        assert_eq!(working.rev, 0);

        let loaded = CampaignStore::load(&store).expect("the failed write left the store readable");
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entities[0].rev(), 0);
    }

    #[test]
    fn a_refused_command_changes_neither_copy() {
        let id = EntityId::new();
        let campaign = CampaignBuilder::new("Curse of the Vault").build();
        let mut store = RecordingStore::seeded(campaign, vec![wizard(id, 32, 32)]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        let result = executor.execute(
            &mut store,
            &Command::ApplyDamage {
                entity: id,
                amount: 12,
                expected_rev: Some(7),
            },
        );

        match result {
            Err(EngineError::Conflict {
                entity,
                expected,
                actual,
            }) => {
                assert_eq!(entity, id);
                assert_eq!(expected, 7);
                assert_eq!(actual, 0);
            }
            other => panic!("a stale revision must conflict, got {other:?}"),
        }
        assert_eq!(statblock_of(executor.state(), id).body.hp.current, 32);

        let loaded = CampaignStore::load(&store).expect("the refused command wrote nothing");
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entities[0].rev(), 0);
    }

    /// A pc owned by `owner` and carrying `acl`.
    fn owned_wizard(id: EntityId, owner: PlayerId, acl: Vec<AclEntry>) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(32, 32);
        let mut entity = builder
            .build_entity(EntityKind::Pc, id, "Aria", owner)
            .expect("abilities and hp are set");
        entity.acl = acl;
        AnyEntity::from(entity)
    }

    #[test]
    fn execute_as_refuses_an_unauthorized_writer() {
        let id = EntityId::new();
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let owner = builder.player("Owner");
        let stranger = builder.player("Stranger");
        let writer = builder.player("Writer");
        let campaign = builder.build();
        let mut store = RecordingStore::seeded(
            campaign,
            vec![owned_wizard(
                id,
                owner,
                vec![AclEntry {
                    player: writer,
                    level: AclLevel::Write,
                    field_mask: None,
                }],
            )],
        );
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );
        let damage = Command::ApplyDamage {
            entity: id,
            amount: 5,
            expected_rev: None,
        };

        let result = executor.execute_as(&mut store, stranger, &damage);
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized { actor, entity: Some(target) })
                if actor == stranger && target == id
        ));
        assert_eq!(
            statblock_of(executor.state(), id).body.hp.current,
            32,
            "the denial leaves the working set untouched"
        );

        executor
            .execute_as(&mut store, writer, &damage)
            .expect("the write grant permits damage");
        assert_eq!(statblock_of(executor.state(), id).body.hp.current, 27);
        executor
            .execute_as(&mut store, owner, &damage)
            .expect("the owner permits damage");
        assert_eq!(statblock_of(executor.state(), id).body.hp.current, 22);
        executor
            .execute_as(&mut store, dm, &damage)
            .expect("the DM permits damage");
        assert_eq!(statblock_of(executor.state(), id).body.hp.current, 17);
    }

    #[test]
    fn owner_or_dm_accepts_only_the_owner_or_the_campaign_dm() {
        let id = EntityId::new();
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let owner = builder.player("Owner");
        let writer = builder.player("Writer");
        let stranger = builder.player("Stranger");
        let campaign = builder.build();
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign,
            entities: vec![owned_wizard(
                id,
                owner,
                vec![AclEntry {
                    player: writer,
                    level: AclLevel::Write,
                    field_mask: None,
                }],
            )],
            feed: Vec::new(),
            chat: Vec::new(),
        });

        owner_or_dm(&state, owner, id).expect("the owner passes");
        owner_or_dm(&state, dm, id).expect("the DM passes");
        for actor in [writer, stranger] {
            assert!(matches!(
                owner_or_dm(&state, actor, id),
                Err(EngineError::Unauthorized {
                    actor: denied,
                    entity: Some(target),
                }) if denied == actor && target == id
            ));
        }
        let ghost = EntityId::new();
        owner_or_dm(&state, stranger, ghost)
            .expect("an absent entity defers to the command's NotFound");
    }

    #[test]
    fn the_pre_check_defers_absent_targets_and_guards_levels() {
        let id = EntityId::new();
        let mut builder = CampaignBuilder::new("Curse of the Vault");
        let dm = builder.dm("Dungeon Master");
        let owner = builder.player("Owner");
        let stranger = builder.player("Stranger");
        let outsider = PlayerId::new();
        let campaign = builder.build();
        let mut store = RecordingStore::seeded(campaign, vec![owned_wizard(id, owner, Vec::new())]);
        let snapshot = CampaignStore::load(&store).expect("the double was just seeded");
        let mut executor = Executor::new(
            Box::new(LoadedCampaign::from_snapshot(snapshot)),
            Box::new(FixedEnv),
        );

        // An absent target defers to the command's own NotFound, for any actor.
        let ghost = EntityId::new();
        let result = executor.execute_as(
            &mut store,
            stranger,
            &Command::ApplyDamage {
                entity: ghost,
                amount: 1,
                expected_rev: None,
            },
        );
        assert!(matches!(
            result,
            Err(EngineError::NotFound { entity, element: None }) if entity == ghost
        ));

        // The clock is DM-only.
        let result = executor.execute_as(
            &mut store,
            stranger,
            &Command::AdvanceClock { by_seconds: 60 },
        );
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized { actor, entity: None }) if actor == stranger
        ));
        executor
            .execute_as(&mut store, dm, &Command::AdvanceClock { by_seconds: 60 })
            .expect("the DM moves the clock");
        assert_eq!(
            executor.state().campaign().clock.now_s,
            CampaignTime::from_seconds(60)
        );

        // A targeted roll needs a read; a free roll, membership alone.
        let targeted = Command::Roll {
            entity: Some(id),
            spec: RollSpec::Expression {
                expr: DiceExpr::Const { value: 1 },
                target: None,
            },
            audience: None,
            ammunition: None,
        };
        let result = executor.execute_as(&mut store, stranger, &targeted);
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized { actor, entity: Some(target) })
                if actor == stranger && target == id
        ));
        let free = Command::Roll {
            entity: None,
            spec: RollSpec::Expression {
                expr: DiceExpr::Const { value: 1 },
                target: None,
            },
            audience: None,
            ammunition: None,
        };
        let result = executor.execute_as(&mut store, outsider, &free);
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized { actor, entity: None }) if actor == outsider
        ));
        let result = executor.execute_as(&mut store, stranger, &free);
        assert!(
            matches!(result, Err(EngineError::Environment { .. })),
            "membership passed; only the dice port is missing"
        );
    }

    /// One status spec for the sweep; nothing about it is under test here.
    fn status_spec() -> StatusSpec {
        StatusSpec {
            kind: StatusKind::Effect,
            name: "Stunned".to_owned(),
            reference: None,
            text: None,
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        }
    }

    #[test]
    fn classify_names_a_requirement_for_every_variant() {
        let id = EntityId::new();
        let roll = RollSpec::Expression {
            expr: DiceExpr::Const { value: 1 },
            target: None,
        };
        let cases = [
            (Command::AdvanceClock { by_seconds: 60 }, Requirement::Dm),
            (
                Command::Rest {
                    rest: RestKind::Long,
                    entities: vec![id],
                    advance_seconds: 60,
                    rations: false,
                },
                Requirement::Dm,
            ),
            (
                Command::Travel {
                    entities: vec![id],
                    hours: 8,
                    saves: None,
                },
                Requirement::Dm,
            ),
            (
                Command::SplitParty {
                    name: "Scouts".to_owned(),
                    members: vec![id],
                },
                Requirement::Dm,
            ),
            (
                Command::SwitchGroup {
                    group: GroupId::new(),
                },
                Requirement::Dm,
            ),
            (
                Command::MeetGroup {
                    group: GroupId::new(),
                },
                Requirement::Dm,
            ),
            (
                Command::SetClock {
                    to: CampaignTime::from_seconds(0),
                },
                Requirement::Dm,
            ),
            (
                Command::SetInitiative {
                    entity: id,
                    value: 12,
                    hidden: None,
                },
                Requirement::Owner(id),
            ),
            (Command::RemoveInitiative { entity: id }, Requirement::Dm),
            (Command::ClearInitiative, Requirement::Dm),
            (Command::AdvanceInitiative, Requirement::Dm),
            (Command::SetInitiativeTurn { entity: id }, Requirement::Dm),
            (Command::EndTurn { entity: id }, Requirement::Owner(id)),
            (
                Command::SetTurnUse {
                    entity: id,
                    part: TurnPart::Reaction,
                    tally: Tally::fresh(1),
                },
                Requirement::Owner(id),
            ),
            (
                Command::CreateEntity {
                    entity: Box::new(wizard(EntityId::new(), 1, 1)),
                },
                Requirement::Member,
            ),
            (
                Command::RenameEntity {
                    entity: id,
                    name: "Renamed".to_owned(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EditText {
                    entity: id,
                    text: "New text".to_owned(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EditStatblock {
                    entity: id,
                    edit: Box::default(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SetOverride {
                    entity: id,
                    stat: StatKey::Known(KnownStat::Ac),
                    value: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SetAcl {
                    entity: id,
                    acl: Vec::new(),
                    expected_rev: None,
                },
                Requirement::Owner(id),
            ),
            (
                Command::AttachFile {
                    entity: id,
                    file: AttachedFile {
                        id: FileId::new(),
                        name: "map.png".to_owned(),
                        size: 1,
                    },
                },
                Requirement::Write(id),
            ),
            (
                Command::RemoveFile {
                    entity: id,
                    file: FileId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SetPortrait {
                    entity: id,
                    file: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::DeleteEntity {
                    entity: id,
                    expected_rev: None,
                },
                Requirement::Owner(id),
            ),
            (
                Command::AddInventoryItem {
                    entity: id,
                    item: Box::new(item()),
                    qty: 1,
                    state: ItemState::Carried,
                    attuned: false,
                    notes: String::new(),
                    expected_rev: None,
                    unidentified: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::AddInventoryItem {
                    entity: id,
                    item: Box::new(item()),
                    qty: 1,
                    state: ItemState::Carried,
                    attuned: false,
                    notes: String::new(),
                    unidentified: Some(ItemLook {
                        name: "Plain ring".to_owned(),
                        text: String::new(),
                    }),
                    expected_rev: None,
                },
                Requirement::Dm,
            ),
            (
                Command::IdentifyItem {
                    entity: id,
                    entry: InventoryEntryId::new(),
                    expected_rev: None,
                },
                Requirement::Dm,
            ),
            (
                Command::EditInventoryItem {
                    entity: id,
                    entry: InventoryEntryId::new(),
                    qty: Some(2),
                    state: None,
                    attuned: None,
                    notes: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::UseItem {
                    entity: id,
                    entry: InventoryEntryId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::CollectAmmunition {
                    entity: id,
                    entry: InventoryEntryId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::RemoveInventoryItem {
                    entity: id,
                    entry: InventoryEntryId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::GiveHandout {
                    handout: EntityId::new(),
                    recipient: id,
                    qty: None,
                    expected_rev: None,
                },
                Requirement::Dm,
            ),
            (
                Command::AddStatus {
                    entity: id,
                    status: status_spec(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::RemoveStatus {
                    entity: id,
                    status: StatusId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EditStatusDuration {
                    entity: id,
                    status: StatusId::new(),
                    duration: StatusDuration::Indefinite,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::ApplyDamage {
                    entity: id,
                    amount: 1,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::Heal {
                    entity: id,
                    amount: 1,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SetTempHp {
                    entity: id,
                    amount: 1,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SetDeathSaves {
                    entity: id,
                    value: DeathSaves::default(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SpendResource {
                    entity: id,
                    resource: ResourceId::new(),
                    amount: 1,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::RestoreResource {
                    entity: id,
                    resource: ResourceId::new(),
                    amount: 1,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::ShortRest {
                    entity: id,
                    advance_seconds: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::LongRest {
                    entity: id,
                    advance_seconds: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::Roll {
                    entity: None,
                    spec: roll.clone(),
                    audience: None,
                    ammunition: None,
                },
                Requirement::Member,
            ),
            (
                Command::Roll {
                    entity: Some(id),
                    spec: roll.clone(),
                    audience: None,
                    ammunition: None,
                },
                Requirement::Read(id),
            ),
            (
                Command::Roll {
                    entity: Some(id),
                    spec: roll,
                    audience: None,
                    ammunition: Some(InventoryEntryId::new()),
                },
                Requirement::Write(id),
            ),
            (
                Command::CastSpell {
                    entity: id,
                    spell: SpellEntryId::new(),
                    slot: Some(ResourceId::new().into()),
                    upcast_slots: Some(0),
                    material: None,
                    concentrate: false,
                    spends: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::AddSpell {
                    entity: id,
                    placement: SpellPlacement::Existing(SpellcastingBlockId::new()),
                    spell: NewSpell {
                        name: "Fireball".to_owned(),
                        reference: None,
                        level: Some(3),
                        prepared: true,
                    },
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EditSpell {
                    entity: id,
                    spell: SpellEntryId::new(),
                    name: "Fireball".to_owned(),
                    reference: None,
                    level: Some(3),
                    prepared: true,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::RemoveSpell {
                    entity: id,
                    spell: SpellEntryId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::AddResource {
                    entity: id,
                    name: "Spell Slots (1st)".to_owned(),
                    kind: ResourceKind::SpellSlot { level: 1 },
                    max: Formula::Const(4),
                    current: None,
                    recharge: Recharge::Long,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EditResource {
                    entity: id,
                    resource: ResourceId::new(),
                    name: None,
                    max: Some(Formula::Const(4)),
                    current: None,
                    recharge: None,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::RemoveResource {
                    entity: id,
                    resource: ResourceId::new(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::BeginConcentration {
                    entity: id,
                    status: status_spec(),
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::EndConcentration {
                    entity: id,
                    expected_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::SpendHitDie {
                    entity: id,
                    resource: ResourceId::new(),
                    expected_rev: None,
                    roll: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::TransferItems {
                    source: id,
                    moves: vec![ItemMove {
                        entry: InventoryEntryId::new(),
                        qty: 1,
                    }],
                    recipient: PlayerId::new(),
                    destination: None,
                    expected_source_rev: None,
                    expected_destination_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::TransferCoins {
                    source: id,
                    amount: Coins::default(),
                    recipient: PlayerId::new(),
                    destination: None,
                    expected_source_rev: None,
                    expected_destination_rev: None,
                },
                Requirement::Write(id),
            ),
            (
                Command::TransferEntity {
                    entity: id,
                    recipient: PlayerId::new(),
                    expected_rev: None,
                },
                Requirement::Owner(id),
            ),
            (
                Command::AddPlayer {
                    id: PlayerId::new(),
                    display_name: "Player".to_owned(),
                    token_hash: None,
                },
                Requirement::Dm,
            ),
            (
                Command::SetPlayerToken {
                    player: PlayerId::new(),
                    token_hash: None,
                },
                Requirement::Dm,
            ),
            (
                Command::MarkAgent {
                    player: PlayerId::new(),
                    agent: true,
                },
                Requirement::Member,
            ),
            (Command::SetAutomaticEffects { on: true }, Requirement::Dm),
            (
                Command::RotateDmKey {
                    player: PlayerId::new(),
                    token_hash: TokenHash::parse("ab").expect("a lowercase-hex digest"),
                },
                Requirement::Dm,
            ),
            (
                Command::RemovePlayer {
                    player: PlayerId::new(),
                    reassign_to: PlayerId::new(),
                },
                Requirement::Dm,
            ),
        ];
        assert_eq!(
            cases.len(),
            65,
            "one case per variant, plus the other spellings of Roll and AddInventoryItem"
        );

        for (command, expected) in cases {
            assert_eq!(classify(&command), expected, "{command:?}");
        }
    }
}
