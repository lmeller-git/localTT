use std::collections::BTreeMap;

use localtt_core::{
    builders::{
        CampaignBuilder,
        StatblockBuilder,
        literal::{dice_pool, stat},
    },
    types::{
        Abilities,
        Ability,
        AnyEntity,
        Audience,
        Campaign,
        CampaignTime,
        CasterProgression,
        ClassLevel,
        ClassLevelId,
        ContentRef,
        DeathSaves,
        DiceExpr,
        DiceResult,
        DieResult,
        EffectCheck,
        Entity,
        EntityId,
        EntityKind,
        FeedEntry,
        FeedEntryId,
        FeedPayload,
        Formula,
        FormulaExpr,
        InventoryEntry,
        InventoryEntryId,
        InventoryItem,
        ItemState,
        Keep,
        Modifier,
        ModifierOp,
        Namespace,
        NoteBody,
        PendingEffect,
        PlayerId,
        Recharge,
        RefId,
        RefOrText,
        Resource,
        ResourceId,
        ResourceKind,
        RestKind,
        RollContext,
        RollKind,
        SpellEntry,
        SpellEntryId,
        SpellcastingBlock,
        SpellcastingBlockId,
        StatblockEntity,
        Status,
        StatusDuration,
        StatusId,
        StatusKind,
        UnixTime,
        Uuid,
    },
};

use super::{
    Command,
    CommandEnv,
    Event,
    NewSpell,
    RollSpec,
    SpellPlacement,
    StatblockEdit,
    StatusSpec,
    Transition,
    apply,
    apply_as,
    cap_feed,
};
use crate::{
    casting::CastSlot,
    content::{
        ContentData,
        ContentEntry,
        ContentFault,
        ContentKind,
        ContentSummary,
        EmptyReference,
        ItemFacts,
        Provenance,
        ReferenceSource,
        SearchQuery,
        SpellComponents,
        SpellData,
        SpellMaterial,
        materialize_content,
    },
    dice::RollPlan,
    error::{ElementRef, EngineError, Warning, WarningCode},
    ports::store::CampaignSnapshot,
    state::{LoadedCampaign, WorkingSet, WorkingSetMut},
};

pub(super) const FIXED_TIME: i64 = 1_750_000_000;

pub(super) struct FixedEnv;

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

fn wizard(id: EntityId, max: i32, current: i32, temp: i32) -> AnyEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(max, current);
    let mut body = builder.build().expect("abilities and hp are set");
    body.hp.temp = temp;
    AnyEntity::from(
        Entity::builder(EntityKind::Pc, id, "Aria", PlayerId::new(), body)
            .build()
            .expect("a character kind pairs with a statblock body"),
    )
}

fn plain(kind: EntityKind, id: EntityId) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(8, 8);
    builder
        .build_entity(kind, id, "Ada", PlayerId::new())
        .expect("abilities and hp are set")
}

/// The hints that a transition adds to the feed.
fn hints(transition: &Transition) -> Vec<String> {
    let payloads = transition.feed_appends.iter().map(|entry| &entry.payload);
    payloads
        .filter_map(|payload| match payload {
            FeedPayload::Hint { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn wizard_with_statuses(id: EntityId, statuses: Vec<Status>) -> AnyEntity {
    let mut document = wizard(id, 32, 32, 0);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.statuses = statuses;
    document
}

fn resource(
    id: ResourceId,
    name: &str,
    max: Formula,
    current: i32,
    recharge: Recharge,
) -> Resource {
    Resource {
        id,
        name: name.to_owned(),
        kind: ResourceKind::Feature,
        max,
        current,
        recharge,
    }
}

fn hit_die(id: ResourceId, sides: i32, max: i32, current: i32) -> Resource {
    hit_die_with_recharge(id, sides, max, current, Recharge::Long)
}

fn hit_die_with_recharge(
    id: ResourceId,
    sides: i32,
    max: i32,
    current: i32,
    recharge: Recharge,
) -> Resource {
    Resource {
        id,
        name: format!("Hit Dice (d{sides})"),
        kind: ResourceKind::HitDie { sides },
        max: Formula::Const(max),
        current,
        recharge,
    }
}

fn wizard_with_resources(id: EntityId, resources: Vec<Resource>) -> AnyEntity {
    let mut document = wizard(id, 32, 32, 0);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.resources = resources;
    document
}

fn timed_status(expires_at: i64) -> Status {
    Status {
        id: StatusId::new(),
        kind: StatusKind::Condition,
        name: "Bleeding".to_owned(),
        reference: None,
        text: None,
        started_at: CampaignTime::from_seconds(0),
        duration: StatusDuration::Timed {
            expires_at: CampaignTime::from_seconds(expires_at),
        },
        source: None,
        modifiers: Vec::new(),
    }
}

fn until_rest_status(name: &str, rest: RestKind) -> Status {
    Status {
        id: StatusId::new(),
        kind: StatusKind::Effect,
        name: name.to_owned(),
        reference: None,
        text: None,
        started_at: CampaignTime::from_seconds(0),
        duration: StatusDuration::UntilRest { rest },
        source: None,
        modifiers: Vec::new(),
    }
}

fn feed(id: u64) -> FeedEntry {
    FeedEntry {
        id: FeedEntryId::new(id),
        ts: UnixTime::from_seconds(FIXED_TIME),
        clock_s: CampaignTime::from_seconds(0),
        actor: None,
        entity: None,
        audience: Audience::Public,
        payload: FeedPayload::Hint {
            text: format!("hint {id}"),
        },
    }
}

fn concentration_status(expires_at: i64) -> Status {
    Status {
        id: StatusId::new(),
        kind: StatusKind::Concentration,
        name: "Hex".to_owned(),
        reference: None,
        text: None,
        started_at: CampaignTime::from_seconds(0),
        duration: StatusDuration::Timed {
            expires_at: CampaignTime::from_seconds(expires_at),
        },
        source: None,
        modifiers: Vec::new(),
    }
}

fn state_with(entities: Vec<AnyEntity>) -> LoadedCampaign {
    LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign: CampaignBuilder::new("Curse of the Vault").build(),
        entities,
        feed: Vec::new(),
        chat: Vec::new(),
    })
}

fn campaign_with(feed_capacity: u32, dawn_hour: u8, clock_s: i64) -> Campaign {
    let mut campaign = CampaignBuilder::new("Curse of the Vault").build();
    campaign.clock.now_s = CampaignTime::from_seconds(clock_s);
    campaign.settings.feed_capacity = feed_capacity;
    campaign.settings.dawn_hour = dawn_hour;
    campaign
}

fn state_with_campaign(campaign: Campaign, entities: Vec<AnyEntity>) -> LoadedCampaign {
    LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign,
        entities,
        feed: Vec::new(),
        chat: Vec::new(),
    })
}

fn with_owner(mut document: AnyEntity, owner: PlayerId) -> AnyEntity {
    match &mut document {
        AnyEntity::Statblock(statblock) => statblock.owner = owner,
        other => panic!("the fixture is a statblock, got {other:?}"),
    }
    document
}

#[test]
fn damage_consumes_temp_hp_first_and_stamps_the_copy() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 5)]);

    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 12,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("damage is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![Event::EntityChanged {
            id,
            rev: 1,
            kind: EntityKind::Pc,
        }]
    );
    assert_eq!(transition.upserts.len(), 1);
    let updated = &transition.upserts[0];
    assert_eq!(updated.id(), id);
    assert_eq!(updated.rev(), 1);
    assert_eq!(updated.updated_at(), UnixTime::from_seconds(FIXED_TIME));
    match updated {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.hp.temp, 0);
            assert_eq!(document.body.hp.current, 25);
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
    assert_eq!(
        state
            .entity(id)
            .expect("the load-all view never fails")
            .expect("the entity exists")
            .rev(),
        0,
        "apply itself leaves the working set untouched"
    );
    let patch = transition.patch();
    assert!(patch.campaign.is_none());
    assert_eq!(patch.upserts.len(), 1);
    assert!(patch.removals.is_empty());
    assert!(patch.feed_appends.is_empty());
    assert!(patch.feed_keep_from.is_none());
}

#[test]
fn a_revision_at_the_ceiling_saturates_on_the_next_write() {
    let id = EntityId::new();
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(32, 32);
    let entity = AnyEntity::from(
        Entity::builder(
            EntityKind::Pc,
            id,
            "Aria",
            PlayerId::new(),
            builder.build().expect("abilities and hp are set"),
        )
        .rev(u64::MAX)
        .build()
        .expect("a character kind pairs with a statblock body"),
    );
    let state = state_with(vec![entity]);

    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("damage is bookkeeping");

    assert_eq!(
        transition.upserts[0].rev(),
        u64::MAX,
        "the exhausted revision counter saturates; the executor fails fast on it"
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.hp.current, 31),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn more_damage_than_hit_points_warns_and_stops_at_zero() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 5, 0)]);

    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 9,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("too much damage is warned, never blocked");

    assert_eq!(transition.warnings.len(), 1);
    let warning = &transition.warnings[0];
    assert_eq!(warning.code, WarningCode::NegativeHp);
    assert_eq!(warning.entity, Some(id));
    assert!(warning.element.is_none());
    assert!(!warning.message.is_empty());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.hp.current, 0),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_negative_amount_is_malformed() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let result = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: -1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn damage_to_a_concentrating_entity_suggests_the_save() {
    let id = EntityId::new();
    let document = wizard_with_statuses(id, vec![concentration_status(3_600)]);
    let AnyEntity::Statblock(statblock) = &document else {
        panic!("the wizard is a statblock");
    };
    let owner = statblock.owner;
    let state = state_with(vec![document]);

    // 24 damage asks for DC 12.
    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 24,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("damage is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![
            Event::EntityChanged {
                id,
                rev: 1,
                kind: EntityKind::Pc,
            },
            Event::FeedAppended {
                ids: vec![FeedEntryId::new(1)],
            },
        ]
    );
    let entry = &transition.feed_appends[0];
    assert_eq!(entry.id, FeedEntryId::new(state.next_feed_id()));
    assert_eq!(entry.ts, UnixTime::from_seconds(FIXED_TIME));
    assert_eq!(entry.clock_s, CampaignTime::from_seconds(0));
    assert_eq!(entry.actor, Some(owner));
    assert_eq!(entry.entity, Some(id));
    assert_eq!(entry.audience, Audience::RollerAndDm);
    assert_eq!(
        entry.payload,
        FeedPayload::Hint {
            text: "Concentration: CON save DC 12".to_owned(),
        }
    );

    // 5 damage asks for the DC 10 floor.
    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 5,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("damage is bookkeeping");
    assert_eq!(
        transition.feed_appends[0].payload,
        FeedPayload::Hint {
            text: "Concentration: CON save DC 10".to_owned(),
        }
    );
}

#[test]
fn dropping_to_zero_ends_concentration_without_a_save() {
    let id = EntityId::new();
    let state = state_with(vec![wizard_with_statuses(
        id,
        vec![concentration_status(3_600)],
    )]);

    let transition = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 10_000,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("damage is bookkeeping");

    let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert!(statblock.body.statuses.is_empty());
    assert_eq!(transition.feed_appends.len(), 1);
    assert!(matches!(
        transition.feed_appends[0].payload,
        FeedPayload::ConcentrationEnded { .. }
    ));
}

#[test]
fn damage_without_an_unexpired_concentration_appends_no_hint() {
    let expired = EntityId::new();
    let plain = EntityId::new();
    let state = state_with(vec![
        wizard_with_statuses(expired, vec![concentration_status(0)]),
        wizard(plain, 32, 32, 0),
    ]);

    for (entity, amount) in [(expired, 24), (plain, 24), (expired, 0)] {
        let transition = apply(
            &state,
            &Command::ApplyDamage {
                entity,
                amount,
                expected_rev: None,
            },
            &mut FixedEnv,
        )
        .expect("damage is bookkeeping");

        assert!(
            transition.feed_appends.is_empty(),
            "entity {entity:?} took {amount} damage: no hint expected"
        );
        assert_eq!(
            transition.events,
            vec![Event::EntityChanged {
                id: entity,
                rev: 1,
                kind: EntityKind::Pc,
            }]
        );
    }
}

#[test]
fn an_unknown_target_is_not_found() {
    let ghost = EntityId::new();
    let state = state_with(vec![wizard(EntityId::new(), 32, 32, 0)]);

    let result = apply(
        &state,
        &Command::ApplyDamage {
            entity: ghost,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: None,
        }) if entity == ghost
    ));
}

#[test]
fn a_non_statblock_target_is_malformed() {
    let id = EntityId::new();
    let note = AnyEntity::from(
        Entity::builder(
            EntityKind::Note,
            id,
            "Session 4",
            PlayerId::new(),
            NoteBody {
                text: "The party opened the vault.".to_owned(),
            },
        )
        .build()
        .expect("a note kind pairs with a note body"),
    );
    let state = state_with(vec![note]);

    let result = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn a_stale_revision_conflicts_before_any_effect() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let result = apply(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 1,
            expected_rev: Some(4),
        },
        &mut FixedEnv,
    );

    match result {
        Err(EngineError::Conflict {
            entity,
            expected,
            actual,
        }) => {
            assert_eq!(entity, id);
            assert_eq!(expected, 4);
            assert_eq!(actual, 0);
        }
        other => panic!("a stale revision must conflict, got {other:?}"),
    }
}

#[test]
fn add_status_mints_started_at_and_appends() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let transition = apply(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Condition,
                name: "Prone".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("statuses are bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![Event::EntityChanged {
            id,
            rev: 1,
            kind: EntityKind::Pc,
        }]
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.statuses.len(), 1);
            let status = &document.body.statuses[0];
            assert_eq!(status.name, "Prone");
            assert_eq!(status.started_at, CampaignTime::from_seconds(0));
            assert_eq!(status.duration, StatusDuration::Indefinite);
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn started_at_comes_from_a_non_zero_campaign_clock() {
    let id = EntityId::new();
    let state = state_with_campaign(campaign_with(200, 6, 7_200), vec![wizard(id, 32, 32, 0)]);

    let transition = apply(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Condition,
                name: "Prone".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("statuses are bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(
            document.body.statuses[0].started_at,
            CampaignTime::from_seconds(7_200),
            "the campaign clock, not zero, stamps the start"
        ),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_second_concentration_appends_and_warns() {
    let id = EntityId::new();
    let state = state_with(vec![wizard_with_statuses(
        id,
        vec![concentration_status(3_600)],
    )]);

    let transition = apply(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Concentration,
                name: "Hunter's Mark".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("concentration overlaps are warned, never blocked");

    assert_eq!(transition.warnings.len(), 1);
    let warning = &transition.warnings[0];
    assert_eq!(warning.code, WarningCode::MultipleConcentration);
    assert_eq!(warning.entity, Some(id));
    assert!(warning.element.is_none());
    assert!(!warning.message.is_empty());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.statuses.len(), 2, "both concentrations stay");
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_status_on_an_immune_creature_is_warned_about_and_stays() {
    let mut golem = plain(EntityKind::Monster, EntityId::new());
    golem.body.defences.conditions = "charmed, poisoned".to_owned();
    let id = golem.id;
    let state = state_with(vec![golem.into()]);
    let put = |name: &str| {
        let command = Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Condition,
                name: name.to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        };
        apply(&state, &command, &mut FixedEnv).expect("a warning blocks nothing")
    };

    let poisoned = put("Poisoned");
    let prone = put("Prone");

    let warning = &poisoned.warnings[0];
    assert_eq!(warning.code, WarningCode::Immune);
    assert_eq!(warning.message, "Ada is immune: Poisoned");
    assert_eq!(warning.entity, Some(id));
    let AnyEntity::Statblock(golem) = &poisoned.upserts[0] else {
        panic!("the golem is a creature");
    };
    assert_eq!(golem.body.statuses.len(), 1);
    assert!(prone.warnings.is_empty());
}

#[test]
fn an_expired_concentration_does_not_block_a_new_one() {
    let id = EntityId::new();
    let state = state_with(vec![wizard_with_statuses(
        id,
        vec![concentration_status(0)],
    )]);

    let transition = apply(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Concentration,
                name: "Hunter's Mark".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("statuses are bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
}

#[test]
fn remove_status_takes_it_out() {
    let id = EntityId::new();
    let status = concentration_status(3_600);
    let state = state_with(vec![wizard_with_statuses(id, vec![status.clone()])]);

    let transition = apply(
        &state,
        &Command::RemoveStatus {
            entity: id,
            status: status.id,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("removing an existing status is bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert!(document.body.statuses.is_empty()),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn removing_an_unknown_status_is_not_found() {
    let id = EntityId::new();
    let ghost = StatusId::new();
    let state = state_with(vec![wizard_with_statuses(id, Vec::new())]);

    let result = apply(
        &state,
        &Command::RemoveStatus {
            entity: id,
            status: ghost,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Status(status)),
        }) if entity == id && status == ghost
    ));
}

#[test]
fn edit_status_duration_replaces_it() {
    let id = EntityId::new();
    let status = concentration_status(3_600);
    let state = state_with(vec![wizard_with_statuses(id, vec![status.clone()])]);

    let transition = apply(
        &state,
        &Command::EditStatusDuration {
            entity: id,
            status: status.id,
            duration: StatusDuration::Indefinite,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("editing an existing status is bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            let status = &document.body.statuses[0];
            assert_eq!(status.duration, StatusDuration::Indefinite);
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn editing_an_unknown_status_is_not_found() {
    let id = EntityId::new();
    let ghost = StatusId::new();
    let state = state_with(vec![wizard_with_statuses(id, Vec::new())]);

    let result = apply(
        &state,
        &Command::EditStatusDuration {
            entity: id,
            status: ghost,
            duration: StatusDuration::Indefinite,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Status(status)),
        }) if entity == id && status == ghost
    ));
}

#[test]
fn heal_clamps_at_max_and_leaves_temp_alone() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 30, 5)]);

    let transition = apply(
        &state,
        &Command::Heal {
            entity: id,
            amount: 5,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("healing more than the missing hit points is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.hp.current, 32);
            assert_eq!(document.body.hp.temp, 5, "healing is not temp HP");
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn healing_a_negative_amount_is_malformed() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 30, 0)]);

    let result = apply(
        &state,
        &Command::Heal {
            entity: id,
            amount: -1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn set_temp_hp_keeps_the_higher_value() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 5)]);

    let lower = apply(
        &state,
        &Command::SetTempHp {
            entity: id,
            amount: 3,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("temp HP non-stacking is bookkeeping");
    match &lower.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.hp.temp, 5),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }

    let higher = apply(
        &state,
        &Command::SetTempHp {
            entity: id,
            amount: 9,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("temp HP non-stacking is bookkeeping");
    match &higher.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.hp.temp, 9),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn setting_negative_temp_hp_is_malformed() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let result = apply(
        &state,
        &Command::SetTempHp {
            entity: id,
            amount: -1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn set_death_saves_replaces_the_tally() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 0, 0)]);
    let value = DeathSaves {
        successes: 2,
        failures: 1,
    };

    let transition = apply(
        &state,
        &Command::SetDeathSaves {
            entity: id,
            value,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("death saves are bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.death_saves, value),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn death_saves_above_three_are_malformed() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 0, 0)]);

    let result = apply(
        &state,
        &Command::SetDeathSaves {
            entity: id,
            value: DeathSaves {
                successes: 0,
                failures: 4,
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn spending_a_resource_takes_it_down() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Spell Slots (1st)",
            Formula::Const(3),
            3,
            Recharge::Long,
        )],
    )]);

    let transition = apply(
        &state,
        &Command::SpendResource {
            entity: id,
            resource: slot,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("spending a tracked resource is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 2),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn overspending_warns_and_stays_on_the_sheet() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Pact Magic",
            Formula::Const(2),
            0,
            Recharge::Short,
        )],
    )]);

    let transition = apply(
        &state,
        &Command::SpendResource {
            entity: id,
            resource: slot,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("overspending is warned, never blocked");

    assert_eq!(transition.warnings.len(), 1);
    let warning = &transition.warnings[0];
    assert_eq!(warning.code, WarningCode::ResourceOverspent);
    assert_eq!(warning.entity, Some(id));
    assert_eq!(warning.element, Some(ElementRef::Resource(slot)));
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, -1),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn spending_a_negative_amount_is_malformed() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Pact Magic",
            Formula::Const(2),
            2,
            Recharge::Short,
        )],
    )]);

    let result = apply(
        &state,
        &Command::SpendResource {
            entity: id,
            resource: slot,
            amount: -1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn spending_an_unknown_resource_is_not_found() {
    let id = EntityId::new();
    let ghost = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            ResourceId::new(),
            "Pact Magic",
            Formula::Const(2),
            2,
            Recharge::Short,
        )],
    )]);

    let result = apply(
        &state,
        &Command::SpendResource {
            entity: id,
            resource: ghost,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Resource(resource)),
        }) if entity == id && resource == ghost
    ));
}

#[test]
fn spending_a_hit_die_rolls_heals_and_deducts() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let die = ResourceId::new();
    let mut document = wizard_with_resources(id, vec![hit_die(die, 6, 5, 5)]);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.abilities.constitution = 14;
    statblock.body.hp.current = 20;
    let state = state_with(vec![document]);
    let mut env = RollingEnv {
        rng: crate::dice::tests::ScriptedRng::new(&[5]),
    };

    let transition = apply_as(
        &state,
        &Command::SpendHitDie {
            entity: id,
            resource: die,
            expected_rev: None,
            roll: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("spending a hit die is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![
            Event::EntityChanged {
                id,
                rev: 1,
                kind: EntityKind::Pc,
            },
            Event::FeedAppended {
                ids: vec![FeedEntryId::new(1)],
            },
        ]
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.resources[0].current, 4);
            assert_eq!(document.body.hp.current, 27, "5 on the die plus the +2 CON");
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
    let entry = &transition.feed_appends[0];
    assert_eq!(entry.id, FeedEntryId::new(state.next_feed_id()));
    assert_eq!(entry.ts, UnixTime::from_seconds(FIXED_TIME));
    assert_eq!(entry.clock_s, CampaignTime::from_seconds(0));
    assert_eq!(entry.actor, Some(actor));
    assert_eq!(entry.entity, Some(id));
    assert_eq!(
        entry.audience,
        state.campaign().settings.player_roll_audience_default
    );
    let FeedPayload::Roll { roll } = &entry.payload else {
        panic!("the entry is a roll, got {:?}", entry.payload);
    };
    assert_eq!(roll.roller, actor);
    assert_eq!(roll.entity, Some(id));
    assert_eq!(
        roll.expr,
        DiceExpr::Add {
            lhs: Box::new(DiceExpr::Roll {
                count: 1,
                sides: 6,
                keep: None,
            }),
            rhs: Box::new(DiceExpr::Const { value: 2 }),
        }
    );
    assert_eq!(roll.result.total, 7);
    assert_eq!(
        roll.context,
        Some(RollContext {
            kind: RollKind::Other,
            stat: None,
            target_dc: None,
        })
    );
}

#[test]
fn a_hit_die_that_a_person_rolled_heals_by_what_it_shows() {
    let id = EntityId::new();
    let die = ResourceId::new();
    let mut document = wizard_with_resources(id, vec![hit_die(die, 6, 5, 5)]);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.abilities.constitution = 14;
    statblock.body.hp.current = 20;
    let state = state_with(vec![document]);
    let spend = |shown| {
        let command = Command::SpendHitDie {
            entity: id,
            resource: die,
            expected_rev: None,
            roll: Some(shown),
        };
        // The dice of the engine have nothing to show.
        let mut env = RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        };
        apply_as(&state, &command, &mut env, Some(PlayerId::new()))
    };

    let transition = spend(6).expect("a d6 shows 6");

    let AnyEntity::Statblock(healed) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(healed.body.resources[0].current, 4);
    assert_eq!(healed.body.hp.current, 28, "6 on the die plus the +2 CON");
    let FeedPayload::Roll { roll } = &transition.feed_appends[0].payload else {
        panic!("the feed tells the roll");
    };
    assert_eq!(roll.result.terms[0].dice[0].value, 6);
    assert_eq!(roll.result.total, 8);
    for shown in [-1, 0, 7] {
        assert!(matches!(spend(shown), Err(EngineError::Malformed { .. })));
    }
}

#[test]
fn hit_die_overspending_warns_and_bad_requests_fail() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let die = ResourceId::new();
    let feature = ResourceId::new();
    let mut document = wizard_with_resources(
        id,
        vec![
            hit_die(die, 6, 5, 0),
            resource(
                feature,
                "Arcane Recovery",
                Formula::Const(1),
                1,
                Recharge::Long,
            ),
        ],
    );
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    // A -5 Constitution floors the heal at zero.
    statblock.body.abilities.constitution = 1;
    statblock.body.hp.current = 20;
    let state = state_with(vec![document]);
    let command = Command::SpendHitDie {
        entity: id,
        resource: die,
        expected_rev: None,
        roll: None,
    };

    let transition = apply_as(
        &state,
        &command,
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[1]),
        },
        Some(actor),
    )
    .expect("overspending is warned, never blocked");
    assert_eq!(transition.warnings.len(), 1);
    assert_eq!(transition.warnings[0].code, WarningCode::ResourceOverspent);
    assert_eq!(transition.warnings[0].entity, Some(id));
    assert_eq!(
        transition.warnings[0].element,
        Some(ElementRef::Resource(die))
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.resources[0].current, -1);
            assert_eq!(
                document.body.hp.current, 20,
                "a negative total heals nothing"
            );
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }

    // A resource that is not a hit die cannot be spent as one.
    let result = apply_as(
        &state,
        &Command::SpendHitDie {
            entity: id,
            resource: feature,
            expected_rev: None,
            roll: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(result, Err(EngineError::Malformed { .. })));

    // An unknown resource is missing, not malformed.
    let ghost = ResourceId::new();
    let result = apply_as(
        &state,
        &Command::SpendHitDie {
            entity: id,
            resource: ghost,
            expected_rev: None,
            roll: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Resource(resource)),
        }) if entity == id && resource == ghost
    ));

    // The trusted path carries no actor.
    let result = apply(&state, &command, &mut FixedEnv);
    assert!(matches!(result, Err(EngineError::Malformed { .. })));

    // A broken content source fails the command before any roll.
    let mut document = wizard_with_resources(id, vec![hit_die(die, 6, 5, 5)]);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.inventory = vec![inventory_entry(
        InventoryEntryId::new(),
        "test:item/ring",
        "Ring",
    )];
    let state = state_with(vec![document]);
    let result = apply_as(
        &state,
        &command,
        &mut ContentEnv {
            reference: MapReference {
                entries: BTreeMap::new(),
                broken: true,
            },
        },
        Some(actor),
    );
    assert!(matches!(result, Err(EngineError::Content(_))));
}

#[test]
fn spending_a_hit_die_refuses_sides_outside_the_caps() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let zero = ResourceId::new();
    let one = ResourceId::new();
    let negative = ResourceId::new();
    let oversized = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![
            hit_die(zero, 0, 3, 3),
            hit_die(one, 1, 3, 3),
            hit_die(negative, -3, 3, 3),
            hit_die(oversized, 1001, 3, 3),
        ],
    )]);

    // The empty script would panic on any draw: the caps must refuse the
    // persisted sides before the port is touched.
    for resource in [zero, one, negative] {
        let result = apply_as(
            &state,
            &Command::SpendHitDie {
                entity: id,
                resource,
                expected_rev: None,
                roll: None,
            },
            &mut RollingEnv {
                rng: crate::dice::tests::ScriptedRng::new(&[]),
            },
            Some(actor),
        );
        assert!(
            matches!(result, Err(EngineError::Malformed { .. })),
            "sides of resource {resource:?} must be malformed"
        );
    }
    let result = apply_as(
        &state,
        &Command::SpendHitDie {
            entity: id,
            resource: oversized,
            expected_rev: None,
            roll: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(
        result,
        Err(EngineError::TooLarge {
            what: "dice sides",
            limit: 1000
        })
    ));
}

#[test]
fn restoring_clamps_to_a_constant_maximum() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Pact Magic",
            Formula::Const(2),
            1,
            Recharge::Short,
        )],
    )]);

    let transition = apply(
        &state,
        &Command::RestoreResource {
            entity: id,
            resource: slot,
            amount: 10,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("clamping to the maximum is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 2),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

/// A maximum nobody can calculate.
fn no_value() -> Formula {
    Formula::Expr(FormulaExpr::FloorDiv {
        lhs: Box::new(Formula::Const(1)),
        rhs: Box::new(Formula::Const(0)),
    })
}

/// A wizard with one resource that has its proficiency bonus, 2, as maximum.
fn wizard_with_a_calculated(
    kind: ResourceKind,
    current: i32,
    recharge: Recharge,
) -> (EntityId, ResourceId, LoadedCampaign) {
    let (id, tracker) = (EntityId::new(), ResourceId::new());
    let tracked = Resource {
        kind,
        ..resource(
            tracker,
            "Channel",
            Formula::Expr(FormulaExpr::ProficiencyBonus),
            current,
            recharge,
        )
    };
    let wizard = wizard_with_resources(id, vec![tracked]);
    (
        id,
        tracker,
        state_with_campaign(campaign_with(200, 6, 0), vec![wizard]),
    )
}

/// What the first resource holds after `command`, which must not warn.
fn left_after(state: &LoadedCampaign, command: &Command) -> i32 {
    let transition = apply(state, command, &mut FixedEnv).expect("the command applies");
    assert_eq!(transition.warnings, []);
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            let resources = &document.body.resources;
            resources.last().expect("a resource").current
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_calculated_maximum_refills_like_a_written_one() {
    let long_rest = |entity| Command::LongRest {
        entity,
        advance_seconds: None,
        expected_rev: None,
    };
    let (id, _, state) = wizard_with_a_calculated(ResourceKind::Feature, 0, Recharge::Long);
    assert_eq!(left_after(&state, &long_rest(id)), 2);

    let (id, _, state) = wizard_with_a_calculated(ResourceKind::Feature, 0, Recharge::Short);
    let short_rest = Command::ShortRest {
        entity: id,
        advance_seconds: Some(3600),
        expected_rev: None,
    };
    assert_eq!(left_after(&state, &short_rest), 2);

    let (_, _, state) = wizard_with_a_calculated(ResourceKind::Feature, 0, Recharge::Dawn);
    let dawn = Command::AdvanceClock { by_seconds: 30_000 };
    assert_eq!(left_after(&state, &dawn), 2);

    let kind = ResourceKind::HitDie { sides: 6 };
    let (id, _, state) = wizard_with_a_calculated(kind, 0, Recharge::Long);
    assert_eq!(left_after(&state, &long_rest(id)), 1, "half of the dice");
}

#[test]
fn a_calculated_maximum_limits_what_is_restored_and_written() {
    let (id, tracker, state) = wizard_with_a_calculated(ResourceKind::Feature, 1, Recharge::Long);
    let restore = Command::RestoreResource {
        entity: id,
        resource: tracker,
        amount: 5,
        expected_rev: None,
    };
    assert_eq!(left_after(&state, &restore), 2);

    let add = Command::AddResource {
        entity: id,
        name: "Second".to_owned(),
        kind: ResourceKind::Feature,
        max: Formula::Expr(FormulaExpr::ProficiencyBonus),
        current: None,
        recharge: Recharge::Long,
        expected_rev: None,
    };
    assert_eq!(left_after(&state, &add), 2, "a new one starts full");

    let (id, tracker, state) = wizard_with_a_calculated(ResourceKind::Feature, 9, Recharge::Long);
    let edit = |max, current| Command::EditResource {
        entity: id,
        resource: tracker,
        name: None,
        max: Some(max),
        current,
        recharge: None,
        expected_rev: None,
    };
    let bonus = Formula::Expr(FormulaExpr::ProficiencyBonus);
    assert_eq!(left_after(&state, &edit(bonus.clone(), None)), 2);
    assert_eq!(left_after(&state, &edit(bonus, Some(7))), 7);
    assert_eq!(left_after(&state, &edit(no_value(), None)), 9);
    let negative = Formula::Expr(FormulaExpr::Sub {
        lhs: Box::new(Formula::Const(1)),
        rhs: Box::new(Formula::Const(3)),
    });
    assert_eq!(left_after(&state, &edit(negative, None)), 0);
}

#[test]
fn restoring_without_a_maximum_is_unclamped_and_warns() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Arcane Recovery",
            no_value(),
            1,
            Recharge::Long,
        )],
    )]);

    let transition = apply(
        &state,
        &Command::RestoreResource {
            entity: id,
            resource: slot,
            amount: 5,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("unclamped restores are warned, never blocked");

    assert_eq!(transition.warnings.len(), 1);
    let warning = &transition.warnings[0];
    assert_eq!(warning.code, WarningCode::FormulaUnevaluated);
    assert_eq!(warning.entity, Some(id));
    assert_eq!(warning.element, Some(ElementRef::Resource(slot)));
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 6),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn restoring_a_negative_amount_is_malformed() {
    let id = EntityId::new();
    let slot = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![resource(
            slot,
            "Pact Magic",
            Formula::Const(2),
            1,
            Recharge::Short,
        )],
    )]);

    let result = apply(
        &state,
        &Command::RestoreResource {
            entity: id,
            resource: slot,
            amount: -1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn restoring_an_unknown_resource_is_not_found() {
    let id = EntityId::new();
    let ghost = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(id, Vec::new())]);

    let result = apply(
        &state,
        &Command::RestoreResource {
            entity: id,
            resource: ghost,
            amount: 1,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Resource(resource)),
        }) if entity == id && resource == ghost
    ));
}

#[test]
fn an_advance_expires_a_status_softly_and_appends_the_owner_entry() {
    let owner = PlayerId::new();
    let id = EntityId::new();
    let status = timed_status(3_600);
    let state = state_with(vec![with_owner(
        wizard_with_statuses(id, vec![status.clone()]),
        owner,
    )]);

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![
            Event::CampaignChanged,
            Event::FeedAppended {
                ids: vec![FeedEntryId::new(1)],
            },
        ]
    );
    let patch = transition.patch();
    assert_eq!(
        patch.campaign.expect("the campaign moved").clock.now_s,
        CampaignTime::from_seconds(3_600)
    );
    assert!(patch.upserts.is_empty(), "soft expiry rewrites nothing");
    assert_eq!(transition.feed_appends.len(), 1);
    let entry = &transition.feed_appends[0];
    assert_eq!(entry.id, FeedEntryId::new(1));
    assert_eq!(entry.ts, UnixTime::from_seconds(FIXED_TIME));
    assert_eq!(entry.clock_s, CampaignTime::from_seconds(3_600));
    assert_eq!(entry.actor, Some(owner));
    assert_eq!(entry.entity, Some(id));
    assert_eq!(entry.audience, Audience::RollerAndDm);
    assert_eq!(
        entry.payload,
        FeedPayload::StatusExpired {
            status: status.id,
            name: "Bleeding".to_owned(),
        }
    );
    assert!(transition.feed_keep_from.is_none());
}

#[test]
fn a_zero_advance_is_an_empty_transition() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 0 },
        &mut FixedEnv,
    )
    .expect("a zero move is legal");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(transition.events, Vec::new());
    let patch = transition.patch();
    assert!(
        patch.campaign.is_none(),
        "even the campaign document stays untouched"
    );
    assert!(patch.upserts.is_empty());
    assert!(patch.removals.is_empty());
    assert!(patch.feed_appends.is_empty());
    assert!(patch.feed_keep_from.is_none());
}

#[test]
fn an_added_timed_status_is_swept_by_a_crossing() {
    let id = EntityId::new();
    let mut state = state_with(vec![wizard(id, 32, 32, 0)]);

    let added = apply(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Condition,
                name: "Bleeding".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Timed {
                    expires_at: CampaignTime::from_seconds(3_600),
                },
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("statuses are bookkeeping");
    state.apply(&added.patch());

    let moved = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");

    assert_eq!(
        moved.feed_appends.len(),
        1,
        "the added status was indexed by the upsert"
    );
    assert!(matches!(
        moved.feed_appends[0].payload,
        FeedPayload::StatusExpired { .. }
    ));
}

#[test]
fn an_edited_timed_status_moves_its_expiry() {
    let id = EntityId::new();
    let status = timed_status(3_600);
    let mut state = state_with(vec![wizard_with_statuses(id, vec![status.clone()])]);

    let edited = apply(
        &state,
        &Command::EditStatusDuration {
            entity: id,
            status: status.id,
            duration: StatusDuration::Timed {
                expires_at: CampaignTime::from_seconds(7_200),
            },
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("editing a status is bookkeeping");
    state.apply(&edited.patch());

    let old_instant = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");
    assert!(
        old_instant.feed_appends.is_empty(),
        "the old expiry no longer fires"
    );
    state.apply(&old_instant.patch());

    let new_instant = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");
    assert_eq!(new_instant.feed_appends.len(), 1, "the new expiry fires");
}

#[test]
fn a_removed_timed_status_leaves_no_candidate() {
    let id = EntityId::new();
    let status = timed_status(3_600);
    let mut state = state_with(vec![wizard_with_statuses(id, vec![status.clone()])]);

    let removed = apply(
        &state,
        &Command::RemoveStatus {
            entity: id,
            status: status.id,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("removing a status is bookkeeping");
    state.apply(&removed.patch());

    let moved = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");
    assert!(
        moved.feed_appends.is_empty(),
        "a removed status is no longer a candidate"
    );
}

#[test]
fn an_advance_overflow_is_malformed() {
    let state = state_with_campaign(campaign_with(200, 6, 1), Vec::new());

    let result = apply(
        &state,
        &Command::AdvanceClock {
            by_seconds: i64::MAX,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn an_expiry_at_the_window_start_is_not_new() {
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 3_600),
        vec![wizard_with_statuses(id, vec![timed_status(3_600)])],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");

    assert!(
        transition.feed_appends.is_empty(),
        "the window excludes `old`"
    );
    assert_eq!(transition.events, vec![Event::CampaignChanged]);
}

#[test]
fn a_rewind_warns_dawn_and_never_reverses_the_refill() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 30_000),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                2,
                Recharge::Dawn,
            )],
        )],
    );

    let rewind = apply(
        &state,
        &Command::SetClock {
            to: CampaignTime::from_seconds(0),
        },
        &mut FixedEnv,
    )
    .expect("a rewind is legal");

    assert_eq!(rewind.warnings.len(), 1);
    let warning = &rewind.warnings[0];
    assert_eq!(warning.code, WarningCode::DawnRewind);
    assert_eq!(warning.entity, None, "the warning is campaign-scoped");
    assert_eq!(rewind.events, vec![Event::CampaignChanged]);
    let patch = rewind.patch();
    assert!(patch.upserts.is_empty(), "recharges are not reversed");
    assert_eq!(
        patch.campaign.expect("the campaign moved").clock.now_s,
        CampaignTime::from_seconds(0)
    );
}

#[test]
fn a_rewind_to_the_time_domain_floor_warns_and_never_refills() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 30_000),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                1,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::SetClock {
            to: CampaignTime::from_seconds(i64::MIN),
        },
        &mut FixedEnv,
    )
    .expect("a rewind to the domain floor is legal");

    assert_eq!(transition.warnings.len(), 1);
    assert_eq!(transition.warnings[0].code, WarningCode::DawnRewind);
    assert!(
        transition.upserts.is_empty(),
        "a backwards crossing never refills, even at the domain floor"
    );
    assert_eq!(
        transition
            .patch()
            .campaign
            .expect("the campaign moved")
            .clock
            .now_s,
        CampaignTime::from_seconds(i64::MIN)
    );
    assert_eq!(transition.events, vec![Event::CampaignChanged]);
}

#[test]
fn an_advance_to_the_time_domain_ceiling_still_refills() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                0,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock {
            by_seconds: i64::MAX,
        },
        &mut FixedEnv,
    )
    .expect("advancing to the domain ceiling is legal from zero");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(transition.upserts.len(), 1, "the crossing refills once");
    assert_eq!(
        transition
            .patch()
            .campaign
            .expect("the campaign moved")
            .clock
            .now_s,
        CampaignTime::from_seconds(i64::MAX)
    );
}

#[test]
fn a_dawn_maximum_without_a_value_warns_without_rewriting() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                no_value(),
                0,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 30_000 },
        &mut FixedEnv,
    )
    .expect("crossing dawn is bookkeeping");

    assert_eq!(transition.warnings.len(), 1);
    let warning = &transition.warnings[0];
    assert_eq!(warning.code, WarningCode::FormulaUnevaluated);
    assert_eq!(warning.entity, Some(id));
    assert_eq!(warning.element, Some(ElementRef::Resource(dawn)));
    assert!(
        transition.upserts.is_empty(),
        "a skipped refill writes nothing"
    );
    assert_eq!(transition.events, vec![Event::CampaignChanged]);
}

#[test]
fn an_already_full_dawn_resource_causes_no_write() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                2,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 30_000 },
        &mut FixedEnv,
    )
    .expect("crossing dawn is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert!(
        transition.upserts.is_empty(),
        "a full resource is not rewritten"
    );
    assert_eq!(transition.events, vec![Event::CampaignChanged]);
}

#[test]
fn a_dawn_refill_stamps_updated_at() {
    let dawn = ResourceId::new();
    let id = EntityId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                0,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 30_000 },
        &mut FixedEnv,
    )
    .expect("crossing dawn is bookkeeping");

    assert_eq!(transition.upserts.len(), 1);
    assert_eq!(transition.upserts[0].rev(), 1);
    assert_eq!(
        transition.upserts[0].updated_at(),
        UnixTime::from_seconds(FIXED_TIME),
        "a refill is stamped with the environment clock"
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 2),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn the_feed_cap_keeps_the_newest_entries() {
    let (kept, keep_from) = cap_feed(2, vec![feed(1), feed(2), feed(3)]);
    assert_eq!(
        kept.iter().map(|entry| entry.id).collect::<Vec<_>>(),
        vec![FeedEntryId::new(2), FeedEntryId::new(3)]
    );
    assert_eq!(keep_from, Some(FeedEntryId::new(2)));

    let (kept, keep_from) = cap_feed(0, vec![feed(1)]);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        keep_from,
        Some(FeedEntryId::new(1)),
        "capacity zero keeps exactly the latest entry"
    );

    let (kept, keep_from) = cap_feed(5, Vec::new());
    assert!(kept.is_empty());
    assert_eq!(keep_from, None);
}

#[test]
fn the_feed_cap_is_exact_at_the_position_ceiling() {
    let (kept, keep_from) = cap_feed(2, vec![feed(u64::MAX - 1), feed(u64::MAX)]);
    assert_eq!(kept.len(), 2);
    assert_eq!(
        keep_from,
        Some(FeedEntryId::new(u64::MAX - 1)),
        "the cutoff never forms `last + 1`"
    );

    let (kept, keep_from) = cap_feed(1, vec![feed(u64::MAX)]);
    assert_eq!(kept.len(), 1);
    assert_eq!(keep_from, Some(FeedEntryId::new(u64::MAX)));
}

#[test]
fn minting_at_the_position_ceiling_saturates_without_wrapping() {
    let id = EntityId::new();
    let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign: campaign_with(2, 6, 0),
        entities: vec![wizard_with_statuses(
            id,
            vec![timed_status(3_600), timed_status(3_600)],
        )],
        feed: vec![feed(u64::MAX - 1)],
        chat: Vec::new(),
    });

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move at the position ceiling is bookkeeping");

    assert_eq!(transition.feed_appends.len(), 2);
    assert!(
        transition
            .feed_appends
            .iter()
            .all(|entry| entry.id == FeedEntryId::new(u64::MAX)),
        "an exhausted position domain saturates instead of wrapping to zero"
    );
    assert_eq!(
        transition.feed_keep_from,
        Some(FeedEntryId::new(u64::MAX - 1)),
        "the cutoff is exact at the ceiling"
    );
}

#[test]
fn a_transition_at_capacity_zero_keeps_the_latest_entry() {
    let first = EntityId::new();
    let second = EntityId::new();
    let state = state_with_campaign(
        campaign_with(0, 6, 0),
        vec![
            wizard_with_statuses(first, vec![timed_status(3_600)]),
            wizard_with_statuses(second, vec![timed_status(3_600)]),
        ],
    );

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 3_600 },
        &mut FixedEnv,
    )
    .expect("a clock move is bookkeeping");

    assert_eq!(transition.feed_appends.len(), 1);
    assert_eq!(
        transition.feed_appends[0].id,
        FeedEntryId::new(2),
        "the newest minted entry survives the ring"
    );
    assert_eq!(transition.feed_keep_from, Some(FeedEntryId::new(2)));
    assert_eq!(
        transition.events,
        vec![
            Event::CampaignChanged,
            Event::FeedAppended {
                ids: vec![FeedEntryId::new(2)],
            },
        ]
    );
}

#[test]
fn a_short_rest_clears_only_short_until_rest_statuses() {
    let id = EntityId::new();
    let state = state_with(vec![wizard_with_statuses(
        id,
        vec![
            until_rest_status("Winded", RestKind::Short),
            until_rest_status("Exhausted", RestKind::Long),
            timed_status(3_600),
        ],
    )]);

    let transition = apply(
        &state,
        &Command::ShortRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a rest is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    assert_eq!(
        transition.events,
        vec![Event::EntityChanged {
            id,
            rev: 1,
            kind: EntityKind::Pc,
        }]
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            let names: Vec<&str> = document
                .body
                .statuses
                .iter()
                .map(|status| status.name.as_str())
                .collect();
            assert_eq!(names, vec!["Exhausted", "Bleeding"]);
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
    assert!(
        transition.patch().campaign.is_none(),
        "no advance, no campaign write"
    );
}

#[test]
fn a_rest_with_nothing_to_change_still_rewrites_the_target() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let transition = apply(
        &state,
        &Command::ShortRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a rest is bookkeeping");

    assert_eq!(
        transition.events,
        vec![Event::EntityChanged {
            id,
            rev: 1,
            kind: EntityKind::Pc,
        }],
        "a rest is an explicit checkpoint, even with nothing to change"
    );
    assert_eq!(transition.upserts.len(), 1);
    assert_eq!(transition.upserts[0].rev(), 1);
    assert_eq!(
        transition.upserts[0].updated_at(),
        UnixTime::from_seconds(FIXED_TIME)
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.hp.current, 32);
            assert!(document.body.statuses.is_empty());
            assert!(document.body.resources.is_empty());
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_long_rest_refills_long_resources_and_clears_both_rest_statuses() {
    let id = EntityId::new();
    let long_slot = ResourceId::new();
    let short_slot = ResourceId::new();
    let mut document = wizard_with_resources(
        id,
        vec![
            resource(
                short_slot,
                "Second Wind",
                Formula::Const(2),
                0,
                Recharge::Short,
            ),
            resource(
                long_slot,
                "Spell Slots (1st)",
                Formula::Const(3),
                0,
                Recharge::Long,
            ),
        ],
    );
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.statuses = vec![
        until_rest_status("Winded", RestKind::Short),
        until_rest_status("Exhausted", RestKind::Long),
        timed_status(3_600),
    ];
    let state = state_with(vec![document]);

    let transition = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: Some(0),
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a long rest is bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.resources[0].current, 2);
            assert_eq!(document.body.resources[1].current, 3);
            let names: Vec<&str> = document
                .body
                .statuses
                .iter()
                .map(|status| status.name.as_str())
                .collect();
            assert_eq!(
                names,
                vec!["Bleeding"],
                "a timed status is not a rest status"
            );
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
    assert!(
        transition.patch().campaign.is_none(),
        "advance zero is no move"
    );
}

#[test]
fn a_long_rest_regains_half_the_hit_dice() {
    let id = EntityId::new();
    let partly = ResourceId::new();
    let spent = ResourceId::new();
    let minimum = ResourceId::new();
    let feature = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![
            hit_die(partly, 6, 5, 3),
            hit_die(spent, 8, 5, 0),
            hit_die(minimum, 4, 1, 0),
            resource(
                feature,
                "Arcane Recovery",
                Formula::Const(2),
                0,
                Recharge::Long,
            ),
        ],
    )]);

    let transition = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a long rest is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(
                document.body.resources[0].current, 5,
                "3 dice plus half of 5 is clamped at 5"
            );
            assert_eq!(document.body.resources[1].current, 2, "half of 5");
            assert_eq!(
                document.body.resources[2].current, 1,
                "a maximum of 1 still regains one die"
            );
            assert_eq!(
                document.body.resources[3].current, 2,
                "a Long feature still refills to full"
            );
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_long_rest_skips_unevaluated_hit_dice_and_warns() {
    let id = EntityId::new();
    let die = ResourceId::new();
    let mut document = wizard(id, 32, 32, 0);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.resources = vec![Resource {
        id: die,
        name: "Hit Dice (d6)".to_owned(),
        kind: ResourceKind::HitDie { sides: 6 },
        max: no_value(),
        current: 1,
        recharge: Recharge::Long,
    }];
    let state = state_with(vec![document]);

    let transition = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a long rest is bookkeeping");

    assert_eq!(
        transition.warnings,
        vec![Warning {
            code: WarningCode::FormulaUnevaluated,
            message: "Hit Dice (d6) regained nothing: its maximum cannot be calculated".to_owned(),
            entity: Some(id),
            element: Some(ElementRef::Resource(die)),
        }],
        "an unevaluated hit-die maximum regains nothing and warns exactly once"
    );
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 1),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_long_rest_regains_manual_hit_dice_and_refills_short_ones() {
    let id = EntityId::new();
    let manual = ResourceId::new();
    let short = ResourceId::new();
    let state = state_with(vec![wizard_with_resources(
        id,
        vec![
            hit_die_with_recharge(manual, 6, 5, 0, Recharge::Manual),
            hit_die_with_recharge(short, 6, 5, 1, Recharge::Short),
        ],
    )]);

    let transition = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a long rest is bookkeeping");

    assert_eq!(transition.warnings, Vec::new());
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(
                document.body.resources[0].current, 2,
                "a Manual pool is untouched by refills and regains half"
            );
            assert_eq!(
                document.body.resources[1].current, 5,
                "a Short pool is refilled by the short pass before the half-regain clamps"
            );
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_long_rest_recovers_hp_death_saves_and_exhaustion() {
    let id = EntityId::new();
    let mut document = wizard(id, 32, 11, 5);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.death_saves = DeathSaves {
        successes: 2,
        failures: 1,
    };
    statblock.body.exhaustion = 2;
    let state = state_with(vec![document]);

    let transition = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a long rest is bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.hp.current, 32, "hit points recover fully");
            assert_eq!(
                document.body.hp.temp, 5,
                "temporary hit points are untouched"
            );
            assert_eq!(document.body.death_saves, DeathSaves::default());
            assert_eq!(document.body.exhaustion, 1, "one level is shed");
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

/// A status that changes the hit point maximum by `value`.
fn changed_maximum(value: i32, duration: StatusDuration) -> Status {
    let key = stat("hp.max").expect("a literal key");
    Status {
        duration,
        modifiers: vec![Modifier::add(key, Formula::Const(value))],
        ..until_rest_status("Life drain", RestKind::Long)
    }
}

/// Runs `command` on `state` and gives the statblock it changes.
fn changed_by(state: &LoadedCampaign, command: &Command) -> StatblockEntity {
    let mut transition = apply(state, command, &mut FixedEnv).expect("the command is valid");
    match transition.upserts.remove(0) {
        AnyEntity::Statblock(statblock) => statblock,
        other => panic!("expected a statblock, got {other:?}"),
    }
}

/// A wizard with a maximum of 32, `current` hit points left and `statuses`.
fn hurt_wizard(id: EntityId, current: i32, statuses: Vec<Status>) -> StatblockEntity {
    let AnyEntity::Statblock(mut wizard) = wizard_with_statuses(id, statuses) else {
        panic!("the wizard is a statblock");
    };
    wizard.body.hp.current = current;
    wizard
}

#[test]
fn a_lowered_maximum_takes_the_hit_points_with_it_until_a_long_rest() {
    let id = EntityId::new();
    let until_rest = StatusDuration::UntilRest {
        rest: RestKind::Long,
    };
    let drain = changed_maximum(-12, until_rest);
    let state = state_with(vec![wizard_with_statuses(id, Vec::new())]);
    let drained = changed_by(
        &state,
        &Command::AddStatus {
            entity: id,
            status: StatusSpec {
                kind: drain.kind,
                name: drain.name.clone(),
                reference: None,
                text: None,
                duration: drain.duration.clone(),
                source: None,
                modifiers: drain.modifiers.clone(),
            },
            expected_rev: None,
        },
    );
    assert_eq!((drained.body.hp.max, drained.body.hp.current), (32, 20));

    let state = state_with(vec![AnyEntity::from(hurt_wizard(id, 15, vec![drain]))]);
    let healed = changed_by(
        &state,
        &Command::Heal {
            entity: id,
            amount: 30,
            expected_rev: None,
        },
    );
    let rested = changed_by(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
    );
    assert_eq!(healed.body.hp.current, 20, "no healing above it");
    assert_eq!(rested.body.hp.current, 32, "the rest ends it first");
    assert_eq!(rested.body.statuses, Vec::new());
}

#[test]
fn an_overflow_of_the_lowered_maximum_kills() {
    let id = EntityId::new();
    let drain = changed_maximum(-12, StatusDuration::Indefinite);
    let state = state_with(vec![AnyEntity::from(hurt_wizard(id, 5, vec![drain]))]);

    let struck = changed_by(
        &state,
        &Command::ApplyDamage {
            entity: id,
            amount: 25,
            expected_rev: None,
        },
    );

    assert_eq!(struck.body.death_saves.failures, 3);
}

#[test]
fn the_hit_points_follow_when_a_status_runs_out() {
    let timed = |seconds| StatusDuration::Timed {
        expires_at: CampaignTime::from_seconds(seconds),
    };
    let (aided, drained) = (EntityId::new(), EntityId::new());
    let state = state_with(vec![
        AnyEntity::from(hurt_wizard(aided, 37, vec![changed_maximum(5, timed(60))])),
        AnyEntity::from(hurt_wizard(
            drained,
            20,
            vec![changed_maximum(-12, timed(60))],
        )),
    ]);

    let transition = apply(
        &state,
        &Command::AdvanceClock { by_seconds: 60 },
        &mut FixedEnv,
    )
    .expect("the clock moves");

    let current: BTreeMap<_, _> = transition
        .upserts
        .iter()
        .map(|document| match document {
            AnyEntity::Statblock(statblock) => (statblock.id, statblock.body.hp.current),
            other => panic!("expected a statblock, got {other:?}"),
        })
        .collect();
    assert_eq!(current, BTreeMap::from([(aided, 32), (drained, 20)]));
}

#[test]
fn exhaustion_halves_the_maximum_and_gives_it_back() {
    let id = EntityId::new();
    let state_of = |statblock: StatblockEntity| state_with(vec![AnyEntity::from(statblock)]);
    let edit = |edit: StatblockEdit| Command::EditStatblock {
        entity: id,
        edit: Box::new(edit),
        expected_rev: None,
    };
    let level = |level| {
        edit(StatblockEdit {
            exhaustion: Some(level),
            ..StatblockEdit::default()
        })
    };

    let tired = changed_by(&state_of(hurt_wizard(id, 30, Vec::new())), &level(4));
    assert_eq!((tired.body.hp.max, tired.body.hp.current), (32, 16));

    let state = state_of(tired.clone());
    let better = changed_by(&state, &level(3));
    assert_eq!(better.body.hp.current, 16, "nobody is healed by it");

    let too_many = edit(StatblockEdit {
        hp_current: Some(17),
        ..StatblockEdit::default()
    });
    let refused = apply(&state, &too_many, &mut FixedEnv);
    assert!(matches!(refused, Err(EngineError::Malformed { .. })));

    let tougher = edit(StatblockEdit {
        hp_max: Some(40),
        ..StatblockEdit::default()
    });
    let tougher = changed_by(&state, &tougher);
    assert_eq!(tougher.body.hp.current, 20, "an unhurt one stays unhurt");
}

#[test]
fn hit_points_above_the_maximum_stay_where_somebody_wrote_them() {
    let id = EntityId::new();
    let state = state_with(vec![AnyEntity::from(hurt_wizard(id, 40, Vec::new()))]);

    let renamed = changed_by(
        &state,
        &Command::RenameEntity {
            entity: id,
            name: "Aria the Tall".to_owned(),
            expected_rev: None,
        },
    );

    assert_eq!(renamed.body.hp.current, 40);
}

#[test]
fn going_without_food_keeps_the_exhaustion() {
    let id = EntityId::new();
    let mut tired = hurt_wizard(id, 32, Vec::new());
    tired.body.exhaustion = 2;
    let state = state_with(vec![AnyEntity::from(tired)]);
    let night = |rations| Command::Rest {
        rest: RestKind::Long,
        entities: vec![id],
        advance_seconds: 28_800,
        rations,
    };

    let hungry = apply(&state, &night(true), &mut FixedEnv).expect("the night passes");
    let ignored = changed_by(&state, &night(false));

    assert_eq!(
        hints(&hungry),
        ["Aria has no rations to eat and stays exhausted: 1 day without food, 3 bearable"]
    );
    let AnyEntity::Statblock(hungry) = &hungry.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(hungry.body.exhaustion, 2);
    assert_eq!(ignored.body.exhaustion, 1, "the DM lets food be");
}

#[test]
fn a_short_rest_leaves_hp_death_saves_and_exhaustion_alone() {
    let id = EntityId::new();
    let mut document = wizard(id, 32, 11, 0);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.death_saves = DeathSaves {
        successes: 0,
        failures: 2,
    };
    statblock.body.exhaustion = 3;
    let state = state_with(vec![document]);

    let transition = apply(
        &state,
        &Command::ShortRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a short rest is bookkeeping");

    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.hp.current, 11);
            assert_eq!(
                document.body.death_saves,
                DeathSaves {
                    successes: 0,
                    failures: 2,
                }
            );
            assert_eq!(
                document.body.exhaustion, 3,
                "exhaustion survives a short rest"
            );
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_rest_on_a_non_statblock_is_malformed() {
    let id = EntityId::new();
    let note = AnyEntity::from(
        Entity::builder(
            EntityKind::Note,
            id,
            "Session 4",
            PlayerId::new(),
            NoteBody {
                text: "The party opened the vault.".to_owned(),
            },
        )
        .build()
        .expect("a note kind pairs with a note body"),
    );
    let state = state_with(vec![note]);

    let result = apply(
        &state,
        &Command::LongRest {
            entity: id,
            advance_seconds: None,
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn a_negative_rest_advance_is_malformed() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let result = apply(
        &state,
        &Command::ShortRest {
            entity: id,
            advance_seconds: Some(-60),
            expected_rev: None,
        },
        &mut FixedEnv,
    );

    assert!(matches!(result, Err(EngineError::Malformed { .. })));
}

#[test]
fn a_rest_target_that_is_also_dawn_refilled_is_one_revision() {
    let id = EntityId::new();
    let dawn = ResourceId::new();
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![wizard_with_resources(
            id,
            vec![resource(
                dawn,
                "Dawn Crystal",
                Formula::Const(2),
                0,
                Recharge::Dawn,
            )],
        )],
    );

    let transition = apply(
        &state,
        &Command::ShortRest {
            entity: id,
            advance_seconds: Some(30_000),
            expected_rev: None,
        },
        &mut FixedEnv,
    )
    .expect("a rest across dawn");

    assert_eq!(
        transition.events.len(),
        2,
        "a campaign change plus one entity change"
    );
    let Some(Event::EntityChanged {
        id: changed,
        rev,
        kind,
    }) = transition.events.get(1)
    else {
        panic!(
            "the second event is the entity change, got {:?}",
            transition.events
        );
    };
    assert_eq!(*changed, id);
    assert_eq!(*kind, EntityKind::Pc);
    assert_eq!(*rev, 1, "dawn refill and rest stamp one revision");
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => assert_eq!(document.body.resources[0].current, 2),
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_table_rest_moves_the_clock_once_and_rests_only_those_named() {
    let (first, second, awake) = (EntityId::new(), EntityId::new(), EntityId::new());
    let state = state_with_campaign(
        campaign_with(200, 6, 0),
        vec![
            wizard(first, 32, 5, 0),
            wizard(second, 20, 1, 3),
            wizard(awake, 10, 4, 0),
        ],
    );

    let transition = apply(
        &state,
        &Command::Rest {
            rest: RestKind::Long,
            entities: vec![second, first, second],
            advance_seconds: 28_800,
            rations: false,
        },
        &mut FixedEnv,
    )
    .expect("the table rests");

    let campaign = transition.campaign.expect("the clock moved");
    assert_eq!(campaign.clock.now_s, CampaignTime::from_seconds(28_800));
    let mut rested = transition
        .upserts
        .iter()
        .map(|document| match document {
            AnyEntity::Statblock(document) => (document.id, document.body.hp.current, document.rev),
            other => panic!("only statblocks rest, got {other:?}"),
        })
        .collect::<Vec<_>>();
    rested.sort_unstable();
    let mut expected = vec![(first, 32, 1), (second, 20, 1)];
    expected.sort_unstable();
    assert_eq!(rested, expected, "one revision each, and no one else");
}

#[test]
fn a_long_rest_uses_up_rations_if_asked_to() {
    let (fed, hungry, helper) = (EntityId::new(), EntityId::new(), EntityId::new());
    let mut ada = plain(EntityKind::Pc, fed);
    let mut rations = inventory_entry(InventoryEntryId::new(), "test:item/rations", "Rations");
    rations.qty = 2;
    ada.body.inventory = vec![rations];
    let bo = plain(EntityKind::Pc, hungry);
    let guide = plain(EntityKind::Npc, helper);
    let state = state_with(vec![ada.into(), bo.into(), guide.into()]);
    let rest = |rest, rations| {
        let command = Command::Rest {
            rest,
            entities: vec![fed, hungry, helper],
            advance_seconds: 28_800,
            rations,
        };
        let transition = apply(&state, &command, &mut FixedEnv).expect("the table rests");
        let left = transition.upserts.iter().find_map(|document| {
            let AnyEntity::Statblock(document) = document else {
                return None;
            };
            Some(document.body.inventory.first()?.qty)
        });
        let mut lines = hints(&transition);
        lines.sort();
        (left, lines)
    };

    let (left, lines) = rest(RestKind::Long, true);

    assert_eq!(left, Some(1));
    assert_eq!(lines.len(), 2, "an NPC needs none: {lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.ends_with("eats Rations (1 left)"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("has no rations to eat: 1 day without food"))
    );
    assert_eq!(rest(RestKind::Long, false), (Some(2), Vec::new()));
    assert_eq!(rest(RestKind::Short, true), (Some(2), Vec::new()));
}

/// Someone after a leg of travel.
fn after_leg(
    traveller: StatblockEntity,
    (hours, saves): (u32, Option<u32>),
) -> (StatblockEntity, Transition) {
    let command = Command::Travel {
        entities: vec![traveller.id, traveller.id],
        hours,
        saves,
    };
    let state = state_with(vec![traveller.into()]);
    let actor = Some(PlayerId::new());
    let transition =
        apply_as(&state, &command, &mut FixedEnv, actor).expect("the leg is travelled");
    match &transition.upserts[0] {
        AnyEntity::Statblock(traveller) => (traveller.clone(), transition),
        other => panic!("expected a statblock, got {other:?}"),
    }
}

/// The effects that a transition leaves waiting.
fn waiting(transition: &Transition) -> &[PendingEffect] {
    let campaign = transition.campaign.as_ref();
    &campaign.expect("the clock moved").effects
}

/// The DCs of the saves that a transition leaves waiting, and for how many.
fn saves_of(transition: &Transition) -> Vec<(i32, usize)> {
    let effects = waiting(transition).iter();
    effects
        .flat_map(|effect| {
            let steps = [&effect.step].into_iter().chain(&effect.further);
            steps.map(|step| {
                assert!(step.everybody, "whoever saved walks on");
                assert_eq!(step.exhaustion, 1);
                match step.check {
                    EffectCheck::Save {
                        ability: Ability::Constitution,
                        dc,
                        half: false,
                    } => (dc, effect.targets.len()),
                    other => panic!("expected a Constitution save, got {other:?}"),
                }
            })
        })
        .collect()
}

#[test]
fn eight_hours_of_travel_only_pass_the_time() {
    let ada = plain(EntityKind::Pc, EntityId::new());

    let (ada, transition) = after_leg(ada, (8, None));

    let clock = transition.campaign.as_ref().expect("the clock moved").clock;
    assert_eq!(clock.now_s, CampaignTime::from_seconds(28_800));
    assert_eq!(ada.body.exhaustion, 0);
    assert_eq!(ada.body.statuses[0].name, "Travelled: 8 hours");
    assert!(transition.feed_appends.is_empty());
    assert_eq!(waiting(&transition), []);
}

#[test]
fn every_hour_past_the_eighth_asks_for_a_harder_save() {
    let ada = plain(EntityKind::Pc, EntityId::new());

    let (ada, first) = after_leg(ada, (6, None));
    assert_eq!(saves_of(&first), []);
    let (ada, second) = after_leg(ada, (4, None));

    assert_eq!(saves_of(&second), [(11, 1), (12, 1)]);
    assert_eq!(waiting(&second)[0].name, "Forced march");
    assert!(second.feed_appends.is_empty(), "nobody rolled yet");
    assert_eq!(ada.body.exhaustion, 0, "the saves are still open");
    let (ada, third) = after_leg(ada, (1, None));
    assert_eq!(saves_of(&third), [(13, 1)]);
    assert_eq!(ada.body.statuses.len(), 1, "one status counts the hours");
    assert_eq!(ada.body.statuses[0].name, "Travelled: 11 hours");

    let (rested, _) = after_night(ada, false);
    assert_eq!(rested.body.statuses, Vec::new());
}

#[test]
fn whoever_walked_as_far_saves_together() {
    // Ada and Cid walk from the start, Bo joins them after a long morning.
    let [ada, bo, cid] = [(); 3].map(|()| plain(EntityKind::Pc, EntityId::new()));
    let (bo, _) = after_leg(bo, (9, None));
    let entities = vec![ada.id, bo.id, cid.id];
    let state = state_with(vec![ada.into(), bo.into(), cid.into()]);
    let command = Command::Travel {
        entities,
        hours: 9,
        saves: Some(1),
    };

    let actor = Some(PlayerId::new());
    let transition = apply_as(&state, &command, &mut FixedEnv, actor).expect("they travel");

    assert_eq!(saves_of(&transition), [(11, 2), (12, 1)]);
}

#[test]
fn nobody_saves_after_the_last_level_of_exhaustion() {
    let mut worn = plain(EntityKind::Pc, EntityId::new());
    worn.body.exhaustion = 6;

    let (worn, transition) = after_leg(worn, (10, None));

    assert_eq!(waiting(&transition), []);
    assert_eq!(worn.body.statuses[0].name, "Travelled: 10 hours");
}

#[test]
fn the_dm_decides_how_many_saves_a_leg_takes() {
    let ada = plain(EntityKind::Pc, EntityId::new());

    let (swum, swim) = after_leg(ada.clone(), (3, Some(1)));
    let (ridden, ride) = after_leg(ada, (12, Some(0)));

    assert_eq!(saves_of(&swim), [(11, 1)]);
    assert_eq!(swum.body.statuses[0].name, "Travelled: 3 hours");
    assert_eq!(waiting(&ride), []);
    assert_eq!(ridden.body.statuses, Vec::new(), "nobody walked");
}

#[test]
fn travel_refuses_hours_and_creatures_that_make_no_sense() {
    let id = EntityId::new();
    let state = state_with(vec![plain(EntityKind::Pc, id).into()]);
    let travel = |entities, hours, saves| {
        let command = Command::Travel {
            entities,
            hours,
            saves,
        };
        apply(&state, &command, &mut FixedEnv)
    };

    for (hours, saves) in [(0, None), (25, None), (2, Some(3))] {
        let refused = travel(vec![id], hours, saves);
        assert!(matches!(refused, Err(EngineError::Malformed { .. })));
    }
    let unknown = travel(vec![id, EntityId::new()], 2, None);
    assert!(matches!(unknown, Err(EngineError::NotFound { .. })));
    let nobody = travel(Vec::new(), 2, None).expect("everyone may ride");
    assert!(nobody.upserts.is_empty());
    let by_nobody = travel(vec![id], 9, None);
    assert!(matches!(by_nobody, Err(EngineError::Malformed { .. })));
}

/// Someone after a night, which is either with rations or not counted.
fn after_night(sleeper: StatblockEntity, rations: bool) -> (StatblockEntity, Vec<String>) {
    let command = Command::Rest {
        rest: RestKind::Long,
        entities: vec![sleeper.id],
        advance_seconds: 28_800,
        rations,
    };
    let state = state_with(vec![sleeper.into()]);
    let mut transition = apply(&state, &command, &mut FixedEnv).expect("the night passes");
    let said = hints(&transition);
    match transition.upserts.remove(0) {
        AnyEntity::Statblock(sleeper) => (sleeper, said),
        other => panic!("expected a statblock, got {other:?}"),
    }
}

#[test]
fn too_many_days_without_food_exhaust() {
    // Constitution 12 makes four days bearable, 1 still leaves one.
    for (constitution, bearable) in [(12, 4), (10, 3), (1, 1)] {
        let mut sleeper = plain(EntityKind::Pc, EntityId::new());
        sleeper.body.abilities.constitution = constitution;
        let mut levels = Vec::new();
        for _ in 0..bearable + 2 {
            (sleeper, _) = after_night(sleeper, true);
            levels.push(sleeper.body.exhaustion);
        }

        let mut expected = vec![0; bearable];
        expected.extend([1, 2]);
        assert_eq!(levels, expected, "constitution {constitution}");
        assert_eq!(sleeper.body.statuses.len(), 1, "one status counts the days");
        assert_eq!(
            sleeper.body.statuses[0].name,
            format!("Without food: {} days", bearable + 2)
        );
    }
}

#[test]
fn starving_is_said_and_ends_with_the_worst_level() {
    let mut sleeper = plain(EntityKind::Pc, EntityId::new());
    let mut days = until_rest_status("Without food: 9 days", RestKind::Long);
    days.duration = StatusDuration::Indefinite;
    sleeper.body.statuses = vec![days];
    sleeper.body.exhaustion = 5;

    let (dying, said) = after_night(sleeper, true);
    assert_eq!(
        said,
        ["Ada starves: 10 days without food, now exhaustion 6"]
    );
    let (dead, _) = after_night(dying, true);

    assert_eq!(dead.body.exhaustion, 6);
    assert_eq!(dead.body.hp.current, 4, "half of 8");
}

#[test]
fn whoever_cannot_be_exhausted_neither_starves_nor_tires() {
    let mut golem = plain(EntityKind::Pc, EntityId::new());
    golem.body.defences.conditions = "exhaustion".to_owned();
    let mut days = until_rest_status("Without food: 9 days", RestKind::Long);
    days.duration = StatusDuration::Indefinite;
    let mut unfed = golem.clone();
    unfed.body.statuses = vec![days];

    let (unfed, said) = after_night(unfed, true);
    let (marched, transition) = after_leg(golem, (12, None));

    assert_eq!(
        said,
        ["Ada has no rations to eat: 10 days without food, cannot be exhausted"]
    );
    assert_eq!(unfed.body.exhaustion, 0);
    assert!(saves_of(&transition).is_empty());
    assert_eq!(marched.body.exhaustion, 0);
}

#[test]
fn food_ends_the_days_without_it() {
    let (hungry, _) = after_night(plain(EntityKind::Pc, EntityId::new()), true);
    assert_eq!(hungry.body.statuses[0].name, "Without food: 1 day");
    let entry = InventoryEntryId::new();
    let mut fed = hungry.clone();
    let mut rations = inventory_entry(entry, "test:item/rations", "Rations");
    rations.qty = 3;
    fed.body.inventory = vec![rations];

    let by_hand = changed_by(
        &state_with(vec![fed.clone().into()]),
        &Command::UseItem {
            entity: fed.id,
            entry,
            expected_rev: None,
        },
    );
    let (supper, _) = after_night(fed, true);
    let (inn, said) = after_night(hungry, false);

    for eater in [by_hand, supper, inn] {
        assert_eq!(eater.body.statuses, Vec::new());
    }
    assert_eq!(said, Vec::<String>::new());
}

#[test]
fn a_torch_is_used_up_and_burns_on_the_clock() {
    let (id, torches) = (EntityId::new(), InventoryEntryId::new());
    let mut ada = plain(EntityKind::Pc, id);
    let mut entry = inventory_entry(torches, "test:item/torch", "Torch");
    entry.qty = 2;
    ada.body.inventory = vec![entry];
    let command = Command::UseItem {
        entity: id,
        entry: torches,
        expected_rev: None,
    };

    let first = apply(&state_with(vec![ada.into()]), &command, &mut FixedEnv).expect("one is lit");
    let AnyEntity::Statblock(after) = &first.upserts[0] else {
        panic!("a character stays a statblock");
    };
    let second = apply(
        &state_with(vec![after.clone().into()]),
        &command,
        &mut FixedEnv,
    )
    .expect("the last one is lit");

    assert_eq!(after.body.inventory[0].qty, 1);
    let light = &after.body.statuses[0];
    assert_eq!(light.name, "Lit torch");
    let expires_at = CampaignTime::from_seconds(light.started_at.seconds() + 3600);
    assert_eq!(light.duration, StatusDuration::Timed { expires_at });
    let line = &hints(&first)[0];
    assert!(
        line.ends_with("uses Torch (1 left), which burns for 1 hour"),
        "{line}"
    );
    let AnyEntity::Statblock(last) = &second.upserts[0] else {
        panic!("a character stays a statblock");
    };
    assert!(last.body.inventory.is_empty());
}

#[test]
fn a_shot_takes_an_arrow_and_half_of_them_come_back() {
    let (id, arrows) = (EntityId::new(), InventoryEntryId::new());
    let mut ada = plain(EntityKind::Pc, id);
    let mut entry = inventory_entry(arrows, "test:item/arrow", "Arrows");
    entry.qty = 3;
    ada.body.inventory = vec![entry];
    let player = ada.owner;
    let shoot = Command::Roll {
        entity: Some(id),
        spec: RollSpec::Expression {
            expr: DiceExpr::Const { value: 1 },
            target: None,
        },
        audience: None,
        ammunition: Some(arrows),
    };
    let collect = Command::CollectAmmunition {
        entity: id,
        entry: arrows,
        expected_rev: None,
    };
    let run = |ada: &StatblockEntity, command: &Command| {
        let state = state_with(vec![ada.clone().into()]);
        let mut env = RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        };
        apply_as(&state, command, &mut env, Some(player))
    };
    let after = |transition: &Transition| match transition.upserts.as_slice() {
        [AnyEntity::Statblock(after)] => after.clone(),
        other => panic!("one character changes, got {other:?}"),
    };
    let left = |ada: &StatblockEntity| {
        let entry = &ada.body.inventory[0];
        (entry.qty, entry.shot)
    };

    assert!(run(&ada, &collect).is_err(), "nothing was shot yet");
    for expected in [(2, 1), (1, 2), (0, 3)] {
        let transition = run(&ada, &shoot).expect("an arrow flies");
        assert_eq!(transition.feed_appends.len(), 1);
        ada = after(&transition);
        assert_eq!(left(&ada), expected);
    }
    let empty = run(&ada, &shoot).expect("the roll does not need an arrow");
    assert!(empty.upserts.is_empty());
    assert_eq!(empty.feed_appends.len(), 1);

    let found = run(&ada, &collect).expect("the field is searched");
    assert_eq!(hints(&found), ["Ada finds 1 of 3 shot: Arrows"]);
    assert_eq!(left(&after(&found)), (1, 0));

    let mut single = after(&found);
    single.body.inventory[0].qty = 0;
    single.body.inventory[0].shot = 1;
    let none = run(&single, &collect).expect("the field is searched");
    assert!(
        after(&none).body.inventory.is_empty(),
        "the last one is lost"
    );
}

#[test]
fn a_shot_needs_a_line_of_ammunition_on_the_sheet() {
    let id = EntityId::new();
    let ada = plain(EntityKind::Pc, id);
    let player = ada.owner;
    let state = state_with(vec![ada.into()]);
    let run = |command: &Command| {
        let mut env = RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        };
        apply_as(&state, command, &mut env, Some(player)).expect_err("nothing to shoot")
    };
    let shoot = |entity| Command::Roll {
        entity,
        spec: RollSpec::Expression {
            expr: DiceExpr::Const { value: 1 },
            target: None,
        },
        audience: None,
        ammunition: Some(InventoryEntryId::new()),
    };

    assert!(matches!(run(&shoot(None)), EngineError::Malformed { .. }));
    assert!(matches!(
        run(&shoot(Some(id))),
        EngineError::NotFound { .. }
    ));
    let collect = Command::CollectAmmunition {
        entity: id,
        entry: InventoryEntryId::new(),
        expected_rev: None,
    };
    assert!(matches!(run(&collect), EngineError::NotFound { .. }));
}

#[test]
fn nothing_is_used_that_is_not_there() {
    let (id, gone) = (EntityId::new(), InventoryEntryId::new());
    let mut ada = plain(EntityKind::Pc, id);
    let mut entry = inventory_entry(gone, "test:item/torch", "Torch");
    entry.qty = 0;
    ada.body.inventory = vec![entry];
    let state = state_with(vec![ada.into()]);
    let used = |entry| {
        let command = Command::UseItem {
            entity: id,
            entry,
            expected_rev: None,
        };
        apply(&state, &command, &mut FixedEnv).expect_err("nothing to use")
    };

    assert!(matches!(used(gone), EngineError::Malformed { .. }));
    let unknown = used(InventoryEntryId::new());
    assert!(matches!(unknown, EngineError::NotFound { .. }));
}

#[test]
fn a_table_rest_runs_out_timed_statuses_and_refills_at_dawn_once() {
    let id = EntityId::new();
    let mut document = wizard_with_resources(
        id,
        vec![resource(
            ResourceId::new(),
            "Dawn Crystal",
            Formula::Const(2),
            0,
            Recharge::Dawn,
        )],
    );
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    let mut bless = until_rest_status("Bless", RestKind::Long);
    bless.duration = StatusDuration::Timed {
        expires_at: CampaignTime::from_seconds(60),
    };
    statblock.body.statuses = vec![bless];
    let state = state_with_campaign(campaign_with(200, 6, 0), vec![document]);

    let transition = apply(
        &state,
        &Command::Rest {
            rest: RestKind::Short,
            entities: vec![id],
            advance_seconds: 30_000,
            rations: false,
        },
        &mut FixedEnv,
    )
    .expect("a rest across dawn");

    assert_eq!(transition.feed_appends.len(), 1, "the status ran out");
    assert_eq!(transition.upserts.len(), 1);
    match &transition.upserts[0] {
        AnyEntity::Statblock(document) => {
            assert_eq!(document.body.resources[0].current, 2);
            assert_eq!(document.rev, 1);
        }
        other => panic!("the wizard is a statblock, got {other:?}"),
    }
}

#[test]
fn a_table_rest_needs_time_and_creatures_that_exist() {
    let id = EntityId::new();
    let state = state_with_campaign(campaign_with(200, 6, 0), vec![wizard(id, 32, 5, 0)]);
    let rest = |entities: Vec<EntityId>, advance_seconds: i64| {
        apply(
            &state,
            &Command::Rest {
                rest: RestKind::Long,
                entities,
                advance_seconds,
                rations: false,
            },
            &mut FixedEnv,
        )
    };

    for seconds in [0, -60] {
        assert!(matches!(
            rest(vec![id], seconds),
            Err(EngineError::Malformed { .. })
        ));
    }
    assert!(
        rest(vec![id, EntityId::new()], 60).is_err(),
        "an unknown creature stops the whole rest"
    );
    let nobody = rest(Vec::new(), 60).expect("time may pass with nobody resting");
    assert!(nobody.upserts.is_empty());
}

/// A `CommandEnv` with a scripted die source, for roll commands.
struct RollingEnv {
    rng: crate::dice::tests::ScriptedRng,
}

impl CommandEnv for RollingEnv {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(FIXED_TIME)
    }

    fn roll(&mut self, plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Ok(crate::dice::roll(plan, &mut self.rng))
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &EmptyReference
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

#[test]
fn an_expression_roll_is_attributed_and_fed_once() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 12, 12, 0)]);
    let target = stat("save.wis").expect("a literal stat key");
    let command = Command::Roll {
        entity: Some(id),
        spec: RollSpec::Expression {
            expr: crate::dice::parse("1d20+3").expect("a literal expression"),
            target: Some(target.clone()),
        },
        audience: None,
        ammunition: None,
    };
    let mut env = RollingEnv {
        rng: crate::dice::tests::ScriptedRng::new(&[17]),
    };

    let transition =
        apply_as(&state, &command, &mut env, Some(actor)).expect("a roll is bookkeeping");

    assert!(transition.upserts.is_empty(), "a roll mutates nothing");
    assert!(transition.removals.is_empty());
    assert!(transition.campaign.is_none());
    assert!(transition.warnings.is_empty());
    assert_eq!(transition.feed_appends.len(), 1);
    let entry = &transition.feed_appends[0];
    assert_eq!(entry.id, FeedEntryId::new(state.next_feed_id()));
    assert_eq!(entry.ts, UnixTime::from_seconds(FIXED_TIME));
    assert_eq!(entry.clock_s, CampaignTime::from_seconds(0));
    assert_eq!(entry.actor, Some(actor));
    assert_eq!(entry.entity, Some(id));
    assert_eq!(
        entry.audience,
        state.campaign().settings.player_roll_audience_default
    );
    assert_eq!(
        transition.events,
        vec![Event::FeedAppended {
            ids: vec![entry.id],
        }]
    );
    let FeedPayload::Roll { roll } = &entry.payload else {
        panic!("the entry is a roll, got {:?}", entry.payload);
    };
    assert_eq!(roll.roller, actor);
    assert_eq!(roll.entity, Some(id));
    assert_eq!(roll.ts, UnixTime::from_seconds(FIXED_TIME));
    assert_eq!(
        roll.expr,
        crate::dice::parse("1d20+3").expect("a literal expression")
    );
    assert_eq!(roll.result.total, 20, "a scripted 17 plus the flat 3");
    assert_eq!(
        roll.result.terms[0].dice,
        vec![DieResult {
            value: 17,
            kept: true
        }]
    );
    assert_eq!(
        roll.context,
        Some(RollContext {
            kind: RollKind::Save,
            stat: Some(target),
            target_dc: None,
        })
    );
}

#[test]
fn a_roll_needs_an_actor_a_real_entity_and_a_port() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let ghost = EntityId::new();
    let state = state_with(vec![wizard(id, 12, 12, 0)]);
    let expression = || RollSpec::Expression {
        expr: crate::dice::parse("1d20").expect("a literal expression"),
        target: None,
    };

    // The trusted path carries no actor.
    let result = apply(
        &state,
        &Command::Roll {
            entity: Some(id),
            spec: expression(),
            audience: None,
            ammunition: None,
        },
        &mut FixedEnv,
    );
    assert!(matches!(result, Err(EngineError::Malformed { .. })));

    // An addressed entity must exist, before any spec work.
    let result = apply_as(
        &state,
        &Command::Roll {
            entity: Some(ghost),
            spec: expression(),
            audience: None,
            ammunition: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: None,
        }) if entity == ghost
    ));

    // A check needs an entity to derive from.
    let result = apply_as(
        &state,
        &Command::Roll {
            entity: None,
            spec: RollSpec::Check {
                stat: stat("save.wis").expect("a literal stat key"),
                target_dc: None,
                bonus: None,
            },
            audience: None,
            ammunition: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(result, Err(EngineError::Malformed { .. })));

    // A wire AST meets the caps before any draw happens: the empty script
    // would panic on a draw.
    let result = apply_as(
        &state,
        &Command::Roll {
            entity: Some(id),
            spec: RollSpec::Expression {
                expr: DiceExpr::Roll {
                    count: 101,
                    sides: 6,
                    keep: None,
                },
                target: None,
            },
            audience: None,
            ammunition: None,
        },
        &mut RollingEnv {
            rng: crate::dice::tests::ScriptedRng::new(&[]),
        },
        Some(actor),
    );
    assert!(matches!(
        result,
        Err(EngineError::TooLarge {
            what: "dice count",
            limit: 100
        })
    ));

    // An environment without dice fails closed instead of conjuring a die source.
    let result = apply_as(
        &state,
        &Command::Roll {
            entity: Some(id),
            spec: expression(),
            audience: None,
            ammunition: None,
        },
        &mut FixedEnv,
        Some(actor),
    );
    assert!(matches!(result, Err(EngineError::Environment { .. })));
}

#[test]
fn a_check_roll_derives_its_plan_from_the_sheet() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 12, 12, 0)]);
    let target = stat("save.wis").expect("a literal stat key");
    let command = Command::Roll {
        entity: Some(id),
        spec: RollSpec::Check {
            stat: target.clone(),
            target_dc: Some(15),
            bonus: None,
        },
        audience: None,
        ammunition: None,
    };
    let mut env = RollingEnv {
        rng: crate::dice::tests::ScriptedRng::new(&[17]),
    };

    let transition =
        apply_as(&state, &command, &mut env, Some(actor)).expect("a check is bookkeeping");

    assert!(transition.upserts.is_empty(), "a check mutates nothing");
    let FeedPayload::Roll { roll } = &transition.feed_appends[0].payload else {
        panic!(
            "the entry is a roll, got {:?}",
            transition.feed_appends[0].payload
        );
    };
    assert_eq!(
        roll.expr,
        crate::dice::parse("1d20").expect("a literal expression"),
        "an untrained save on a 10 is a flat 0"
    );
    assert_eq!(roll.result.total, 17);
    assert_eq!(
        roll.context,
        Some(RollContext {
            kind: RollKind::Save,
            stat: Some(target),
            target_dc: Some(15),
        })
    );
}

#[test]
fn a_check_refuses_derived_pools_outside_the_caps() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let sheet_with_dice = |expr: DiceExpr| {
        let status = Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: "Overreach".to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: vec![Modifier {
                target: stat("save.wis").expect("a literal stat key"),
                op: ModifierOp::Add {
                    value: Formula::dice(expr),
                },
                when: None,
                note: None,
            }],
        };
        state_with(vec![wizard_with_statuses(id, vec![status])])
    };
    let check = || Command::Roll {
        entity: Some(id),
        spec: RollSpec::Check {
            stat: stat("save.wis").expect("a literal stat key"),
            target_dc: None,
            bonus: None,
        },
        audience: None,
        ammunition: None,
    };

    // The empty script would panic on any draw: the caps must refuse the
    // derived pool before the port is touched.
    for expr in [
        dice_pool(0, 6),
        dice_pool(1, 1),
        DiceExpr::Roll {
            count: 3,
            sides: 6,
            keep: Some(Keep::Highest { count: -1 }),
        },
    ] {
        let state = sheet_with_dice(expr.clone());
        let result = apply_as(
            &state,
            &check(),
            &mut RollingEnv {
                rng: crate::dice::tests::ScriptedRng::new(&[]),
            },
            Some(actor),
        );
        assert!(
            matches!(result, Err(EngineError::Malformed { .. })),
            "a derived {expr:?} must be malformed"
        );
    }

    for (expr, what, limit) in [
        (dice_pool(400, 6), "dice count", 100_u32),
        (dice_pool(1, 5000), "dice sides", 1000_u32),
    ] {
        let state = sheet_with_dice(expr.clone());
        let result = apply_as(
            &state,
            &check(),
            &mut RollingEnv {
                rng: crate::dice::tests::ScriptedRng::new(&[]),
            },
            Some(actor),
        );
        assert!(
            matches!(
                result,
                Err(EngineError::TooLarge {
                    what: seen,
                    limit: seen_limit
                }) if seen == what && seen_limit == limit
            ),
            "a derived {expr:?} must exceed {what} {limit}"
        );
    }
}

/// A content source over a literal map, optionally broken.
struct MapReference {
    entries: BTreeMap<RefId, ContentEntry>,
    broken: bool,
}

impl ReferenceSource for MapReference {
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        if self.broken {
            return Err(ContentFault::Unavailable {
                message: "the fixture source is down".to_owned(),
            });
        }
        Ok(self.entries.get(id).cloned())
    }

    fn search(&self, _query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    fn autocomplete(&self, _query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    fn sources(&self) -> Vec<Provenance> {
        Vec::new()
    }
}

/// One item-shaped `ContentEntry`, just enough for materialization.
fn item_entry(reference: &str, name: &str) -> ContentEntry {
    ContentEntry {
        id: RefId::parse(reference).expect("a literal reference"),
        kind: ContentKind::Item,
        name: name.to_owned(),
        description: String::new(),
        data: ContentData::Text,
        provenance: Provenance {
            namespace: Namespace::parse("test").expect("a literal namespace"),
            source: String::new(),
            source_revision: String::new(),
            license: String::new(),
            attribution: String::new(),
            url: None,
        },
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    }
}

/// One inventory entry holding an item reference.
fn inventory_entry(id: InventoryEntryId, reference: &str, name: &str) -> InventoryEntry {
    InventoryEntry {
        id,
        item: InventoryItem::Ref(ContentRef {
            id: RefId::parse(reference).expect("a literal reference"),
            name: name.to_owned(),
        }),
        qty: 1,
        state: ItemState::Carried,
        attuned: false,
        notes: String::new(),
        unidentified: None,
        shot: 0,
    }
}

#[test]
fn item_content_materializes_resolved_references_and_skips_missing_ones() {
    let id = EntityId::new();
    let resolved = RefId::parse("test:item/ring").expect("a literal reference");
    let missing = RefId::parse("test:item/ghost").expect("a literal reference");
    let mut document = wizard(id, 12, 12, 0);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.inventory = vec![
        inventory_entry(InventoryEntryId::new(), "test:item/ring", "Ring"),
        inventory_entry(InventoryEntryId::new(), "test:item/ghost", "Ghost"),
    ];
    let source = MapReference {
        entries: BTreeMap::from([(resolved.clone(), item_entry("test:item/ring", "Ring"))]),
        broken: false,
    };

    let content = materialize_content(statblock, &source).expect("the source answers");

    assert_eq!(content.len(), 1, "only the resolved entry is carried");
    assert_eq!(
        content.get(&resolved).map(|entry| entry.name.as_str()),
        Some("Ring")
    );
    assert!(!content.contains_key(&missing));

    // A source that fails while resolving is a content fault.
    let broken = MapReference {
        entries: BTreeMap::new(),
        broken: true,
    };
    let result = materialize_content(statblock, &broken);
    assert!(matches!(result, Err(EngineError::Content(_))));
}

/// A `CommandEnv` over a literal content source.
struct ContentEnv {
    reference: MapReference,
}

impl CommandEnv for ContentEnv {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(FIXED_TIME)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &self.reference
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

fn map_reference(entries: Vec<ContentEntry>) -> MapReference {
    MapReference {
        entries: entries
            .into_iter()
            .map(|entry| (entry.id.clone(), entry))
            .collect(),
        broken: false,
    }
}

fn named_concentration(name: &str) -> Status {
    Status {
        id: StatusId::new(),
        kind: StatusKind::Concentration,
        name: name.to_owned(),
        reference: None,
        text: None,
        started_at: CampaignTime::from_seconds(0),
        duration: StatusDuration::Indefinite,
        source: None,
        modifiers: Vec::new(),
    }
}

fn spell_entry(
    id: SpellEntryId,
    name: &str,
    reference: Option<&str>,
    level: Option<u8>,
) -> SpellEntry {
    SpellEntry {
        id,
        name: name.to_owned(),
        reference: reference.map(|raw| RefId::parse(raw).expect("a literal reference")),
        level,
        prepared: true,
    }
}

fn spell_slot(id: ResourceId, name: &str, level: i32, current: i32) -> Resource {
    Resource {
        id,
        name: name.to_owned(),
        kind: ResourceKind::SpellSlot { level },
        max: Formula::Const(4),
        current,
        recharge: Recharge::Long,
    }
}

fn pact_slot(id: ResourceId, current: i32) -> Resource {
    Resource {
        id,
        name: "Pact Magic".to_owned(),
        kind: ResourceKind::PactSlot,
        max: Formula::Const(2),
        current,
        recharge: Recharge::Short,
    }
}

fn spell_content(reference: &str, name: &str, level: u8, concentration: bool) -> ContentEntry {
    ContentEntry {
        id: RefId::parse(reference).expect("a literal reference"),
        kind: ContentKind::Spell,
        name: name.to_owned(),
        description: String::new(),
        data: ContentData::Spell(SpellData {
            level,
            school: "Evocation".to_owned(),
            concentration,
            ritual: false,
            classes: Vec::new(),
            components: None,
            ..SpellData::default()
        }),
        provenance: Provenance {
            namespace: Namespace::parse("test").expect("a literal namespace"),
            source: String::new(),
            source_revision: String::new(),
            license: String::new(),
            attribution: String::new(),
            url: None,
        },
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    }
}

fn caster(id: EntityId, resources: Vec<Resource>, spells: Vec<SpellEntry>) -> AnyEntity {
    let mut document = wizard_with_resources(id, resources);
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    statblock.body.spellcasting = vec![SpellcastingBlock {
        id: SpellcastingBlockId::new(),
        source: RefOrText::Text("Wizard".to_owned()),
        ability: Ability::Intelligence,
        spells,
    }];
    document
}

#[test]
fn casting_resolves_spends_and_replaces_concentration() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let slot = ResourceId::new();
    let hex = SpellEntryId::new();
    let mut document = caster(
        id,
        vec![spell_slot(slot, "Spell Slots (1st)", 1, 4)],
        vec![spell_entry(hex, "Hex", Some("test:spell/hex"), Some(1))],
    );
    let AnyEntity::Statblock(statblock) = &mut document else {
        panic!("the wizard is a statblock");
    };
    let owner = statblock.owner;
    statblock
        .body
        .statuses
        .push(named_concentration("Hunter's Mark"));
    let state = state_with(vec![document]);
    let mut env = ContentEnv {
        reference: map_reference(vec![spell_content("test:spell/hex", "Hex", 1, true)]),
    };

    let transition = apply_as(
        &state,
        &Command::CastSpell {
            entity: id,
            spell: hex,
            slot: Some(slot.into()),
            upcast_slots: Some(0),
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("casting a known spell is bookkeeping");

    assert!(transition.warnings.is_empty());
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.resources[0].current, 3);
    assert_eq!(stamped.body.statuses.len(), 1, "concentration is replaced");
    let status = &stamped.body.statuses[0];
    assert_eq!(status.kind, StatusKind::Concentration);
    assert_eq!(status.name, "Hex");
    assert_eq!(
        status.reference,
        Some(RefId::parse("test:spell/hex").expect("a literal reference"))
    );
    assert_eq!(status.started_at, state.campaign().clock.now_s);
    let payloads: Vec<_> = transition
        .feed_appends
        .iter()
        .map(|entry| entry.payload.clone())
        .collect();
    assert_eq!(
        payloads,
        [
            FeedPayload::Hint {
                text: "Aria casts Hex with a level 1 slot".to_owned()
            },
            FeedPayload::ConcentrationEnded {
                name: "Hunter's Mark".to_owned()
            },
        ]
    );
    for entry in &transition.feed_appends {
        assert_eq!(entry.actor, Some(owner));
        assert_eq!(entry.audience, Audience::RollerAndDm);
    }
    assert!(matches!(
        transition.events.as_slice(),
        [Event::EntityChanged { .. }, Event::FeedAppended { ids }] if ids.len() == 2
    ));
}

#[test]
fn casting_rejects_cantrips_bad_slots_and_upcasts() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let slot1 = ResourceId::new();
    let slot3 = ResourceId::new();
    let pact = ResourceId::new();
    let feature = ResourceId::new();
    let cantrip = SpellEntryId::new();
    let fireball = SpellEntryId::new();
    let hex = SpellEntryId::new();
    let unresolved = SpellEntryId::new();
    let ghost_spell = SpellEntryId::new();
    let ghost_slot = ResourceId::new();
    let document = caster(
        id,
        vec![
            spell_slot(slot1, "Spell Slots (1st)", 1, 4),
            spell_slot(slot3, "Spell Slots (3rd)", 3, 2),
            pact_slot(pact, 2),
            resource(
                feature,
                "Arcane Recovery",
                Formula::Const(1),
                1,
                Recharge::Long,
            ),
        ],
        vec![
            spell_entry(cantrip, "Spark", Some("test:spell/spark"), Some(0)),
            spell_entry(fireball, "Fireball", Some("test:spell/fireball"), Some(3)),
            spell_entry(hex, "Hex", Some("test:spell/hex"), Some(1)),
            spell_entry(unresolved, "Bolt", None, None),
        ],
    );
    let state = state_with(vec![document]);
    let mut env = ContentEnv {
        reference: map_reference(vec![
            spell_content("test:spell/spark", "Spark", 0, false),
            spell_content("test:spell/fireball", "Fireball", 3, false),
            spell_content("test:spell/hex", "Hex", 1, true),
        ]),
    };
    let mut try_cast = |spell: SpellEntryId, slot: ResourceId, upcast_slots: u32| {
        apply_as(
            &state,
            &Command::CastSpell {
                entity: id,
                spell,
                slot: Some(slot.into()),
                upcast_slots: Some(upcast_slots),
                material: None,
                concentrate: false,
                spends: None,
                expected_rev: None,
            },
            &mut env,
            Some(actor),
        )
    };

    // A cantrip is not cast with a slot.
    assert!(matches!(
        try_cast(cantrip, slot1, 0),
        Err(EngineError::Malformed { .. })
    ));
    // A spell needs a slot at least its level.
    assert!(matches!(
        try_cast(fireball, slot1, 0),
        Err(EngineError::Malformed { .. })
    ));
    // Upcasting must be declared: three minus three is zero, not one.
    assert!(matches!(
        try_cast(fireball, slot3, 1),
        Err(EngineError::Malformed { .. })
    ));
    // A pact slot's level lives in the class table: no level check, but
    // any declared upcast is still nonsense.
    assert!(matches!(
        try_cast(hex, pact, 1),
        Err(EngineError::Malformed { .. })
    ));
    // Only spell slots and pact slots pay for spells.
    assert!(matches!(
        try_cast(fireball, feature, 0),
        Err(EngineError::Malformed { .. })
    ));
    // Without a known spell level there is nothing to validate against.
    assert!(matches!(
        try_cast(unresolved, slot1, 1),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        try_cast(ghost_spell, slot1, 0),
        Err(EngineError::NotFound {
            element: Some(ElementRef::Spell(spell)),
            ..
        }) if spell == ghost_spell
    ));
    assert!(matches!(
        try_cast(fireball, ghost_slot, 0),
        Err(EngineError::NotFound {
            element: Some(ElementRef::Resource(resource)),
            ..
        }) if resource == ghost_slot
    ));
}

#[test]
fn casting_warns_for_unresolved_and_forced_concentration() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let slot3 = ResourceId::new();
    let fireball = SpellEntryId::new();
    let unresolved = SpellEntryId::new();
    let document = caster(
        id,
        vec![spell_slot(slot3, "Spell Slots (3rd)", 3, 2)],
        vec![
            spell_entry(fireball, "Fireball", Some("test:spell/fireball"), Some(3)),
            spell_entry(unresolved, "Bolt", None, None),
        ],
    );
    let state = state_with(vec![document]);
    let mut env = ContentEnv {
        reference: map_reference(vec![spell_content(
            "test:spell/fireball",
            "Fireball",
            3,
            false,
        )]),
    };
    let mut cast = |spell: SpellEntryId, concentrate: bool| {
        apply_as(
            &state,
            &Command::CastSpell {
                entity: id,
                spell,
                slot: Some(slot3.into()),
                upcast_slots: Some(0),
                material: None,
                concentrate,
                spends: None,
                expected_rev: None,
            },
            &mut env,
            Some(actor),
        )
    };

    // Resolved but not a concentration spell: warn, still concentrate.
    let forced = cast(fireball, true).expect("fireball is bookkeeping");
    assert_eq!(forced.warnings.len(), 1);
    assert_eq!(
        forced.warnings[0].code,
        WarningCode::ConcentrationUnsupported
    );
    assert_eq!(forced.warnings[0].entity, Some(id));
    assert_eq!(
        forced.warnings[0].element,
        Some(ElementRef::Spell(fireball))
    );
    let AnyEntity::Statblock(stamped) = &forced.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.statuses.len(), 1);
    assert_eq!(stamped.body.statuses[0].name, "Fireball");
    assert_eq!(forced.feed_appends.len(), 1);

    // Unresolved: warn and cast anyway; concentration starts from the
    // client's request with the name snapshot.
    let unresolved_roll = cast(unresolved, true).expect("bolt is bookkeeping");
    assert_eq!(unresolved_roll.warnings.len(), 1);
    assert_eq!(
        unresolved_roll.warnings[0].code,
        WarningCode::UnresolvedReference
    );
    assert_eq!(
        unresolved_roll.warnings[0].element,
        Some(ElementRef::Spell(unresolved))
    );
    let AnyEntity::Statblock(stamped) = &unresolved_roll.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.statuses.len(), 1);
    let status = &stamped.body.statuses[0];
    assert_eq!(status.name, "Bolt");
    assert_eq!(status.reference, None);
    assert_eq!(status.duration, StatusDuration::Indefinite);
}

#[test]
fn begin_and_end_concentration_replace_and_clear() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let state = state_with(vec![wizard_with_statuses(
        id,
        vec![named_concentration("Hunter's Mark")],
    )]);
    let mut env = FixedEnv;

    // A begin must actually be a concentration status.
    let result = apply_as(
        &state,
        &Command::BeginConcentration {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Effect,
                name: "Bless".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    );
    assert!(matches!(result, Err(EngineError::Malformed { .. })));

    // Replacing announces the end of the old status.
    let began = apply_as(
        &state,
        &Command::BeginConcentration {
            entity: id,
            status: StatusSpec {
                kind: StatusKind::Concentration,
                name: "Bless".to_owned(),
                reference: None,
                text: None,
                duration: StatusDuration::Indefinite,
                source: None,
                modifiers: Vec::new(),
            },
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("beginning concentration is bookkeeping");
    assert!(began.warnings.is_empty());
    assert_eq!(
        began.feed_appends[0].payload,
        FeedPayload::ConcentrationEnded {
            name: "Hunter's Mark".to_owned()
        }
    );
    let AnyEntity::Statblock(stamped) = &began.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(stamped.body.statuses.len(), 1);
    assert_eq!(stamped.body.statuses[0].name, "Bless");

    // Ending announces and clears every concentration status.
    let ended = apply_as(
        &state,
        &Command::EndConcentration {
            entity: id,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("ending concentration is bookkeeping");
    assert!(ended.warnings.is_empty());
    assert_eq!(
        ended.feed_appends[0].payload,
        FeedPayload::ConcentrationEnded {
            name: "Hunter's Mark".to_owned()
        }
    );
    let AnyEntity::Statblock(stamped) = &ended.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert!(stamped.body.statuses.is_empty());

    // Nothing left to end.
    let empty_state = state_with(vec![wizard(id, 32, 32, 0)]);
    let result = apply_as(
        &empty_state,
        &Command::EndConcentration {
            entity: id,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    );
    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            entity,
            element: None,
        }) if entity == id
    ));
}

#[test]
fn adding_a_spell_uses_an_existing_or_new_block() {
    let id = EntityId::new();
    let document = caster(id, Vec::new(), Vec::new());
    let AnyEntity::Statblock(statblock) = &document else {
        panic!("the caster is a statblock");
    };
    let block = statblock.body.spellcasting[0].id;
    let original_rev = statblock.rev;
    let state = state_with(vec![document]);
    let mut env = FixedEnv;

    let transition = apply(
        &state,
        &Command::AddSpell {
            entity: id,
            placement: SpellPlacement::Existing(block),
            spell: NewSpell {
                name: "  Fireball  ".to_owned(),
                reference: Some(RefId::parse("test:spell/fireball").expect("a literal reference")),
                level: Some(3),
                prepared: true,
            },
            expected_rev: None,
        },
        &mut env,
    )
    .expect("adding a spell is bookkeeping");

    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.rev, original_rev + 1);
    assert_eq!(stamped.body.spellcasting.len(), 1);
    let added = &stamped.body.spellcasting[0].spells[0];
    assert_eq!(added.name, "Fireball");
    assert_eq!(added.level, Some(3));
    assert_eq!(
        added.reference,
        Some(RefId::parse("test:spell/fireball").expect("a literal reference"))
    );
    assert!(added.prepared);

    let transition = apply(
        &state,
        &Command::AddSpell {
            entity: id,
            placement: SpellPlacement::New {
                source: RefOrText::Text("Cleric".to_owned()),
                ability: Ability::Wisdom,
            },
            spell: NewSpell {
                name: "Bless".to_owned(),
                reference: None,
                level: Some(1),
                prepared: false,
            },
            expected_rev: None,
        },
        &mut env,
    )
    .expect("adding a new block is bookkeeping");

    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.spellcasting.len(), 2);
    let block = &stamped.body.spellcasting[1];
    assert_eq!(block.source, RefOrText::Text("Cleric".to_owned()));
    assert_eq!(block.ability, Ability::Wisdom);
    assert_eq!(block.spells[0].name, "Bless");
    assert_eq!(block.spells[0].level, Some(1));
    assert!(!block.spells[0].prepared);
}

#[test]
fn editing_and_removing_a_spell_replaces_fields_and_keeps_the_block() {
    let id = EntityId::new();
    let spell = SpellEntryId::new();
    let document = caster(
        id,
        Vec::new(),
        vec![spell_entry(
            spell,
            "Fireball",
            Some("test:spell/fireball"),
            Some(3),
        )],
    );
    let state = state_with(vec![document]);
    let mut env = FixedEnv;

    let transition = apply(
        &state,
        &Command::EditSpell {
            entity: id,
            spell,
            name: "  Fireball  ".to_owned(),
            reference: None,
            level: None,
            prepared: false,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("editing a spell is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    let edited = &stamped.body.spellcasting[0].spells[0];
    assert_eq!(edited.name, "Fireball");
    assert_eq!(edited.reference, None);
    assert_eq!(edited.level, None);
    assert!(!edited.prepared);

    let transition = apply(
        &state,
        &Command::RemoveSpell {
            entity: id,
            spell,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("removing a spell is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.spellcasting.len(), 1, "the block is kept");
    assert!(stamped.body.spellcasting[0].spells.is_empty());

    let emptied = state_with(vec![transition.upserts[0].clone()]);
    let result = apply(
        &emptied,
        &Command::RemoveSpell {
            entity: id,
            spell,
            expected_rev: None,
        },
        &mut env,
    );
    assert!(matches!(
        result,
        Err(EngineError::NotFound {
            element: Some(ElementRef::Spell(missing)),
            ..
        }) if missing == spell
    ));
}

#[test]
fn spell_validation_rejects_bad_names_levels_references_and_blocks() {
    let id = EntityId::new();
    let document = caster(id, Vec::new(), Vec::new());
    let state = state_with(vec![document]);
    let mut env = FixedEnv;
    let missing_block = SpellcastingBlockId::new();
    let mut add = |placement: SpellPlacement, spell: NewSpell| {
        apply(
            &state,
            &Command::AddSpell {
                entity: id,
                placement,
                spell,
                expected_rev: None,
            },
            &mut env,
        )
    };

    assert!(matches!(
        add(
            SpellPlacement::Existing(missing_block),
            NewSpell {
                name: "Fireball".to_owned(),
                reference: None,
                level: Some(3),
                prepared: true,
            },
        ),
        Err(EngineError::NotFound {
            element: Some(ElementRef::SpellcastingBlock(block)),
            ..
        }) if block == missing_block
    ));
    assert!(matches!(
        add(
            SpellPlacement::New {
                source: RefOrText::Text("Wizard".to_owned()),
                ability: Ability::Intelligence,
            },
            NewSpell {
                name: "   ".to_owned(),
                reference: None,
                level: Some(3),
                prepared: true,
            },
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        add(
            SpellPlacement::New {
                source: RefOrText::Text("Wizard".to_owned()),
                ability: Ability::Intelligence,
            },
            NewSpell {
                name: "Fireball".to_owned(),
                reference: None,
                level: Some(10),
                prepared: true,
            },
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        add(
            SpellPlacement::New {
                source: RefOrText::Text("Wizard".to_owned()),
                ability: Ability::Intelligence,
            },
            NewSpell {
                name: "Sword".to_owned(),
                reference: Some(RefId::parse("test:item/sword").expect("a literal reference")),
                level: Some(1),
                prepared: true,
            },
        ),
        Err(EngineError::Malformed { .. })
    ));
}

#[test]
fn resources_are_added_edited_and_removed() {
    let id = EntityId::new();
    let empty = state_with(vec![wizard(id, 32, 32, 0)]);
    let slot = ResourceId::new();
    let seeded = state_with(vec![wizard_with_resources(
        id,
        vec![spell_slot(slot, "Spell Slots (1st)", 1, 4)],
    )]);
    let mut env = FixedEnv;

    let transition = apply(
        &empty,
        &Command::AddResource {
            entity: id,
            name: "  Spell Slots (1st)  ".to_owned(),
            kind: ResourceKind::SpellSlot { level: 1 },
            max: Formula::Const(4),
            current: None,
            recharge: Recharge::Long,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("adding a resource is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(stamped.body.resources.len(), 1);
    assert_eq!(stamped.body.resources[0].name, "Spell Slots (1st)");
    assert_eq!(stamped.body.resources[0].current, 4);
    assert_eq!(
        stamped.body.resources[0].kind,
        ResourceKind::SpellSlot { level: 1 }
    );

    let transition = apply(
        &empty,
        &Command::AddResource {
            entity: id,
            name: "Pact Magic".to_owned(),
            kind: ResourceKind::PactSlot,
            max: Formula::Const(2),
            current: Some(1),
            recharge: Recharge::Short,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("adding a pact slot is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(stamped.body.resources[0].current, 1);
    assert_eq!(stamped.body.resources[0].recharge, Recharge::Short);

    let transition = apply(
        &empty,
        &Command::AddResource {
            entity: id,
            name: "Luck".to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::proficiency_bonus(),
            current: None,
            recharge: Recharge::Long,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("adding an expression resource is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(
        stamped.body.resources[0].current, 2,
        "the proficiency bonus of the sheet"
    );

    let transition = apply(
        &seeded,
        &Command::EditResource {
            entity: id,
            resource: slot,
            name: Some("Spell Slots".to_owned()),
            max: Some(Formula::Const(2)),
            current: None,
            recharge: None,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("editing a resource is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(stamped.body.resources[0].name, "Spell Slots");
    assert_eq!(stamped.body.resources[0].max, Formula::Const(2));
    assert_eq!(
        stamped.body.resources[0].current, 2,
        "clamped to the new max"
    );

    let transition = apply(
        &seeded,
        &Command::EditResource {
            entity: id,
            resource: slot,
            name: None,
            max: None,
            current: Some(1),
            recharge: Some(Recharge::Short),
            expected_rev: None,
        },
        &mut env,
    )
    .expect("editing a resource is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(stamped.body.resources[0].current, 1);
    assert_eq!(stamped.body.resources[0].recharge, Recharge::Short);

    let transition = apply(
        &seeded,
        &Command::RemoveResource {
            entity: id,
            resource: slot,
            expected_rev: None,
        },
        &mut env,
    )
    .expect("removing a resource is bookkeeping");
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert!(stamped.body.resources.iter().all(|entry| entry.id != slot));
}

#[test]
fn resource_validation_rejects_bad_names_kinds_and_maxima() {
    let id = EntityId::new();
    let state = state_with(vec![wizard(id, 32, 32, 0)]);
    let mut env = FixedEnv;
    let mut add = |name: &str, kind: ResourceKind, max: Formula| {
        apply(
            &state,
            &Command::AddResource {
                entity: id,
                name: name.to_owned(),
                kind,
                max,
                current: None,
                recharge: Recharge::Long,
                expected_rev: None,
            },
            &mut env,
        )
    };

    assert!(matches!(
        add(" ", ResourceKind::Feature, Formula::Const(1)),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        add(
            "Slot",
            ResourceKind::SpellSlot { level: 0 },
            Formula::Const(1)
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        add(
            "Hit Die",
            ResourceKind::HitDie { sides: 3 },
            Formula::Const(1)
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        add("Feature", ResourceKind::Feature, Formula::Const(-1)),
        Err(EngineError::Malformed { .. })
    ));

    let missing = ResourceId::new();
    assert!(matches!(
        apply(
            &state,
            &Command::EditResource {
                entity: id,
                resource: missing,
                name: None,
                max: None,
                current: None,
                recharge: None,
                expected_rev: None,
            },
            &mut env,
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        apply(
            &state,
            &Command::EditResource {
                entity: id,
                resource: missing,
                name: Some("Feature".to_owned()),
                max: None,
                current: None,
                recharge: None,
                expected_rev: None,
            },
            &mut env,
        ),
        Err(EngineError::NotFound {
            element: Some(ElementRef::Resource(resource)),
            ..
        }) if resource == missing
    ));
    assert!(matches!(
        apply(
            &state,
            &Command::RemoveResource {
                entity: id,
                resource: missing,
                expected_rev: None,
            },
            &mut env,
        ),
        Err(EngineError::NotFound {
            element: Some(ElementRef::Resource(resource)),
            ..
        }) if resource == missing
    ));
}

#[test]
fn casting_falls_back_to_the_stored_level() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let slot3 = ResourceId::new();
    let bolt = SpellEntryId::new();
    let cantrip = SpellEntryId::new();
    let missile = SpellEntryId::new();
    let document = caster(
        id,
        vec![spell_slot(slot3, "Spell Slots (3rd)", 3, 2)],
        vec![
            spell_entry(bolt, "Homebrew Bolt", None, Some(3)),
            spell_entry(cantrip, "Homebrew Spark", None, Some(0)),
            spell_entry(missile, "Homebrew Missile", None, Some(1)),
        ],
    );
    let state = state_with(vec![document]);
    let mut env = ContentEnv {
        reference: map_reference(Vec::new()),
    };

    let transition = apply_as(
        &state,
        &Command::CastSpell {
            entity: id,
            spell: bolt,
            slot: Some(slot3.into()),
            upcast_slots: Some(0),
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("the stored level validates the cast");
    assert_eq!(
        transition.warnings[0].code,
        WarningCode::UnresolvedReference
    );
    let AnyEntity::Statblock(stamped) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.resources[0].current, 1);

    assert!(matches!(
        apply_as(
            &state,
            &Command::CastSpell {
                entity: id,
                spell: cantrip,
                slot: Some(slot3.into()),
                upcast_slots: Some(0),
                material: None,
                concentrate: false,
                spends: None,
                expected_rev: None,
            },
            &mut env,
            Some(actor),
        ),
        Err(EngineError::Malformed { .. })
    ));
    assert!(matches!(
        apply_as(
            &state,
            &Command::CastSpell {
                entity: id,
                spell: bolt,
                slot: Some(slot3.into()),
                upcast_slots: Some(2),
                material: None,
                concentrate: false,
                spends: None,
                expected_rev: None,
            },
            &mut env,
            Some(actor),
        ),
        Err(EngineError::Malformed { .. })
    ));
    let upcast = apply_as(
        &state,
        &Command::CastSpell {
            entity: id,
            spell: missile,
            slot: Some(slot3.into()),
            upcast_slots: Some(2),
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("a stored level 1 spell upcasts into a level 3 slot");
    let AnyEntity::Statblock(stamped) = &upcast.upserts[0] else {
        panic!("the caster is a statblock");
    };
    assert_eq!(stamped.body.resources[0].current, 1);
}

#[test]
fn casting_prefers_the_resolved_content_level_over_the_stored_level() {
    let actor = PlayerId::new();
    let id = EntityId::new();
    let slot1 = ResourceId::new();
    let slot3 = ResourceId::new();
    let stored_low = SpellEntryId::new();
    let stored_high = SpellEntryId::new();
    let document = caster(
        id,
        vec![
            spell_slot(slot1, "Spell Slots (1st)", 1, 2),
            spell_slot(slot3, "Spell Slots (3rd)", 3, 2),
        ],
        vec![
            // The sheet says 1st, the source says 3rd.
            spell_entry(stored_low, "Fireball", Some("test:spell/fireball"), Some(1)),
            // The sheet says 3rd, the source says 1st.
            spell_entry(stored_high, "Hex", Some("test:spell/hex"), Some(3)),
        ],
    );
    let state = state_with(vec![document]);
    let mut env = ContentEnv {
        reference: map_reference(vec![
            spell_content("test:spell/fireball", "Fireball", 3, false),
            spell_content("test:spell/hex", "Hex", 1, true),
        ]),
    };

    let resolved_low = apply_as(
        &state,
        &Command::CastSpell {
            entity: id,
            spell: stored_low,
            slot: Some(slot3.into()),
            upcast_slots: Some(0),
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("the resolved 3rd level fits a 3rd-level slot");
    assert!(
        resolved_low
            .warnings
            .iter()
            .all(|warning| warning.code != WarningCode::UnresolvedReference)
    );

    apply_as(
        &state,
        &Command::CastSpell {
            entity: id,
            spell: stored_high,
            slot: Some(slot1.into()),
            upcast_slots: Some(0),
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        &mut env,
        Some(actor),
    )
    .expect("the resolved 1st level fits a 1st-level slot");
}

/// The spell of `spell_content` with a material.
fn with_material(mut entry: ContentEntry, price_gp: Option<u32>, consumed: bool) -> ContentEntry {
    let ContentData::Spell(data) = &mut entry.data else {
        panic!("the entry is a spell");
    };
    data.components = Some(SpellComponents {
        verbal: true,
        somatic: true,
        material: Some(SpellMaterial {
            text: "Diamond dust".to_owned(),
            price_gp,
            consumed,
        }),
    });
    entry
}

/// A level 5 caster who knows one level 1 spell, and has two of one item.
fn stocked_caster(spell: SpellEntryId, dust: InventoryEntryId) -> StatblockEntity {
    let known = spell_entry(spell, "Glyph", Some("test:spell/glyph"), Some(1));
    let AnyEntity::Statblock(mut caster) = caster(EntityId::new(), Vec::new(), vec![known]) else {
        panic!("the wizard is a statblock");
    };
    caster.body.levels = vec![ClassLevel {
        id: ClassLevelId::new(),
        class: RefOrText::Text("Wizard".to_owned()),
        level: 5,
        subclass: None,
        hit_die: None,
        caster: Some(CasterProgression::Full),
    }];
    let mut entry = inventory_entry(dust, "test:item/dust", "Dust");
    entry.qty = 2;
    caster.body.inventory = vec![entry];
    caster
}

fn cast_glyph(
    caster: &StatblockEntity,
    glyph: ContentEntry,
    slot: Option<CastSlot>,
    material: Option<InventoryEntryId>,
) -> Result<Transition, EngineError> {
    let state = state_with(vec![AnyEntity::from(caster.clone())]);
    let mut env = ContentEnv {
        reference: map_reference(vec![glyph]),
    };
    let command = Command::CastSpell {
        entity: caster.id,
        spell: caster.body.spellcasting[0].spells[0].id,
        slot,
        upcast_slots: None,
        material,
        concentrate: false,
        spends: None,
        expected_rev: None,
    };
    apply_as(&state, &command, &mut env, Some(PlayerId::new()))
}

fn upserted(transition: &Transition) -> &StatblockEntity {
    let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
        panic!("the caster is a statblock");
    };
    statblock
}

#[test]
fn casting_starts_the_tracker_of_a_slot_from_the_class() {
    let caster = stocked_caster(SpellEntryId::new(), InventoryEntryId::new());
    let glyph = spell_content("test:spell/glyph", "Glyph", 1, false);
    let third = CastSlot::Granted(ResourceKind::SpellSlot { level: 3 });

    let first = cast_glyph(&caster, glyph.clone(), Some(third), None).expect("a slot is there");
    let after = upserted(&first);
    let second = cast_glyph(after, glyph.clone(), Some(third), None).expect("one is left");
    let ninth = CastSlot::Granted(ResourceKind::SpellSlot { level: 9 });

    assert!(first.warnings.is_empty());
    assert_eq!(after.body.resources.len(), 1);
    assert_eq!(after.body.resources[0].name, "Level 3 slots");
    assert_eq!(after.body.resources[0].max, Formula::Const(2));
    assert_eq!(after.body.resources[0].current, 1);
    assert_eq!(after.body.resources[0].recharge, Recharge::Long);
    assert_eq!(upserted(&second).body.resources.len(), 1);
    assert_eq!(upserted(&second).body.resources[0].current, 0);
    assert_eq!(
        first.feed_appends[0].payload,
        FeedPayload::Hint {
            text: "Aria casts Glyph with a level 3 slot".to_owned()
        }
    );
    assert!(matches!(
        cast_glyph(&caster, glyph, Some(ninth), None),
        Err(EngineError::Malformed { .. })
    ));
}

#[test]
fn a_pact_slot_of_the_class_has_a_level_to_check() {
    let mut caster = stocked_caster(SpellEntryId::new(), InventoryEntryId::new());
    caster.body.levels[0].caster = Some(CasterProgression::Pact);
    let pact = Some(CastSlot::Granted(ResourceKind::PactSlot));
    let fits = spell_content("test:spell/glyph", "Glyph", 3, false);
    let too_high = spell_content("test:spell/glyph", "Glyph", 4, false);

    let cast = cast_glyph(&caster, fits, pact, None).expect("level 5 gives level 3 slots");

    let slots = &upserted(&cast).body.resources[0];
    assert_eq!((slots.name.as_str(), slots.current), ("Pact slots", 1));
    assert_eq!(slots.recharge, Recharge::Short);
    assert!(matches!(
        cast_glyph(&caster, too_high, pact, None),
        Err(EngineError::Malformed { .. })
    ));
}

#[test]
fn a_cantrip_or_ritual_is_cast_without_a_slot() {
    let caster = stocked_caster(SpellEntryId::new(), InventoryEntryId::new());
    for (level, text) in [
        (0, "Aria casts Glyph"),
        (1, "Aria casts Glyph without a slot"),
    ] {
        let glyph = spell_content("test:spell/glyph", "Glyph", level, false);

        let cast = cast_glyph(&caster, glyph, None, None).expect("no slot is needed");

        assert!(cast.warnings.is_empty());
        assert!(upserted(&cast).body.resources.is_empty());
        let text = text.to_owned();
        assert_eq!(cast.feed_appends[0].payload, FeedPayload::Hint { text });
    }
}

#[test]
fn a_material_is_used_up_only_when_the_spell_says_so() {
    let dust = InventoryEntryId::new();
    let caster = stocked_caster(SpellEntryId::new(), dust);
    let glyph = spell_content("test:spell/glyph", "Glyph", 1, false);
    let consumed = with_material(glyph.clone(), Some(200), true);
    let kept = with_material(glyph, Some(200), false);

    let first = cast_glyph(&caster, consumed.clone(), None, Some(dust)).expect("it casts");
    let last = cast_glyph(upserted(&first), consumed, None, Some(dust)).expect("it casts");
    let again = cast_glyph(&caster, kept, None, Some(dust)).expect("it casts");

    assert!(first.warnings.is_empty());
    assert_eq!(upserted(&first).body.inventory[0].qty, 1);
    assert_eq!(
        first.feed_appends[0].payload,
        FeedPayload::Hint {
            text: "Aria casts Glyph without a slot, using up Dust".to_owned()
        }
    );
    assert!(upserted(&last).body.inventory.is_empty());
    assert_eq!(upserted(&again).body.inventory[0].qty, 2);
    assert!(again.warnings.is_empty());
}

#[test]
fn a_missing_material_warns_and_does_not_block() {
    let dust = InventoryEntryId::new();
    let mut caster = stocked_caster(SpellEntryId::new(), dust);
    let glyph = spell_content("test:spell/glyph", "Glyph", 1, false);
    let dear = with_material(glyph.clone(), Some(200), true);
    let cheap = with_material(glyph, None, false);

    let without = cast_glyph(&caster, dear.clone(), None, None).expect("it casts");
    let bare_handed = cast_glyph(&caster, cheap.clone(), None, None).expect("it casts");
    let unknown = cast_glyph(&caster, dear.clone(), None, Some(InventoryEntryId::new()));
    caster.body.inventory[0].qty = 0;
    let none_left = cast_glyph(&caster, dear, None, Some(dust)).expect("it casts");
    let pouch = inventory_entry(InventoryEntryId::new(), "test:item/p", "Component Pouch");
    caster.body.inventory.push(pouch);
    let with_pouch = cast_glyph(&caster, cheap, None, None).expect("it casts");

    for cast in [without, bare_handed, none_left] {
        assert_eq!(cast.warnings.len(), 1);
        assert_eq!(cast.warnings[0].code, WarningCode::MissingMaterial);
        assert!(cast.warnings[0].message.contains("Diamond dust"));
    }
    assert!(with_pouch.warnings.is_empty());
    assert!(matches!(
        unknown,
        Err(EngineError::NotFound {
            element: Some(ElementRef::Item(_)),
            ..
        })
    ));
}

#[test]
fn a_condition_that_prevents_casting_warns() {
    let mut caster = stocked_caster(SpellEntryId::new(), InventoryEntryId::new());
    let mut stunned = named_concentration("Stunned");
    stunned.kind = StatusKind::Condition;
    caster.body.statuses.push(stunned);
    let glyph = spell_content("test:spell/glyph", "Glyph", 1, false);

    let cast = cast_glyph(&caster, glyph, None, None).expect("it warns and casts");

    assert_eq!(cast.warnings.len(), 1);
    assert_eq!(cast.warnings[0].code, WarningCode::CastHindered);
    assert!(cast.warnings[0].message.contains("Stunned"));
}

#[test]
fn an_upcast_without_a_slot_is_refused() {
    let caster = stocked_caster(SpellEntryId::new(), InventoryEntryId::new());
    let state = state_with(vec![AnyEntity::from(caster.clone())]);
    let mut env = ContentEnv {
        reference: map_reference(Vec::new()),
    };
    let command = Command::CastSpell {
        entity: caster.id,
        spell: caster.body.spellcasting[0].spells[0].id,
        slot: None,
        upcast_slots: Some(1),
        material: None,
        concentrate: false,
        spends: None,
        expected_rev: None,
    };

    let refused = apply_as(&state, &command, &mut env, Some(PlayerId::new()));

    assert!(matches!(refused, Err(EngineError::Malformed { .. })));
}

/// An environment that mints a replayable ascending id sequence.
struct SequentialEnv {
    next: u128,
}

impl SequentialEnv {
    fn starting_at(next: u128) -> Self {
        Self { next }
    }
}

impl CommandEnv for SequentialEnv {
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
        let uuid = Uuid::from_u128(self.next);
        self.next += 1;
        uuid
    }
}

fn prone() -> Command {
    Command::AddStatus {
        entity: EntityId::from_uuid(Uuid::from_u128(1)),
        status: StatusSpec {
            kind: StatusKind::Condition,
            name: "Prone".to_owned(),
            reference: None,
            text: None,
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        },
        expected_rev: None,
    }
}

#[test]
fn new_element_ids_come_from_the_environment() {
    let id = EntityId::from_uuid(Uuid::from_u128(1));
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let transition = apply(&state, &prone(), &mut SequentialEnv::starting_at(900))
        .expect("statuses are bookkeeping");

    let AnyEntity::Statblock(document) = &transition.upserts[0] else {
        panic!("the wizard is a statblock");
    };
    assert_eq!(
        document.body.statuses[0].id,
        StatusId::from_uuid(Uuid::from_u128(900))
    );
}

#[test]
fn a_command_replays_to_the_same_documents_over_the_same_environment() {
    let id = EntityId::from_uuid(Uuid::from_u128(1));
    let state = state_with(vec![wizard(id, 32, 32, 0)]);

    let first = apply(&state, &prone(), &mut SequentialEnv::starting_at(7)).expect("applies");
    let second = apply(&state, &prone(), &mut SequentialEnv::starting_at(7)).expect("applies");

    assert_eq!(first.upserts, second.upserts);
    assert_eq!(first.events, second.events);
}
