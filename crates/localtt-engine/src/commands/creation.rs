//! The `CreateEntity` command (F3, milestone M2) and `ImportCharacter`.
//!
//! Creation is deliberately strict: the header is client-supplied, but revision
//! and timestamps are engine-stamped, the owner must be a roster member, and a
//! player cannot create a document for someone else or grant extra access.

use localtt_core::types::{
    AnyEntity,
    EntityKind,
    FeatureEntryId,
    PlayerId,
    Role,
    SchemaVersion,
    StatblockEntity,
    UnixTime,
};

use super::{
    CommandEnv,
    Transition,
    editing::validate_name,
    inventory,
    one_upsert,
    sharing::validate_grantees,
};
use crate::{
    authz,
    content::materialize_content,
    error::EngineError,
    rules,
    state::WorkingSet,
    transfer,
};

/// Creates one entity from a draft document. A new sheet gets what its class
/// lines decide and the draft leaves open. A chest belongs to the DM, whoever makes
/// it, and there is only one.
///
/// # Errors
///
/// [`EngineError::AlreadyExists`] for a colliding id, [`EngineError::Unauthorized`]
/// for a non-member, another actor's owner, a non-DM ACL, or an unreadable
/// parent, [`EngineError::Malformed`] for an invalid draft header, and
/// [`EngineError::Content`] when the classes cannot be looked up.
pub(super) fn create_entity_command(
    state: &dyn WorkingSet,
    mut entity: AnyEntity,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    check_draft_header(state, &entity, actor)?;
    if let AnyEntity::Statblock(sheet) = &mut entity
        && sheet.kind() == EntityKind::Chest
    {
        // It belongs to nobody in particular, so its owner is who runs the game.
        sheet.owner = only_chest(state)?;
    } else if let AnyEntity::Statblock(sheet) = &mut entity {
        let content = materialize_content(sheet, env.reference())?;
        rules::fill_from_classes(&mut sheet.body, &content, &mut || {
            FeatureEntryId::from_uuid(env.new_uuid())
        });
    }
    stamp_create(&mut entity, env.now());
    Ok(one_upsert(entity, Vec::new()))
}

/// Refuses a second chest, and gives the DM who holds the first.
fn only_chest(state: &dyn WorkingSet) -> Result<PlayerId, EngineError> {
    let mut headers = state.headers().into_iter();
    if let Some(chest) = headers.find(|header| header.kind == EntityKind::Chest) {
        return Err(EngineError::Malformed {
            reason: format!("the party has a chest already: `{}`", chest.name),
        });
    }
    let mut players = state.campaign().players.iter();
    let dm = players.find(|player| player.role == Role::Dm);
    dm.map(|dm| dm.id).ok_or_else(|| EngineError::Malformed {
        reason: "the campaign has no DM".to_owned(),
    })
}

/// Adds a character from a file as it is, without what belongs to another
/// campaign.
///
/// # Errors
///
/// As [`create_entity_command`], and [`EngineError::Malformed`] for anything but
/// a player character.
pub(super) fn import_character_command(
    state: &dyn WorkingSet,
    character: StatblockEntity,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    transfer::require_character(&character)?;
    let now = state.campaign().clock.now_s;
    let mut entity = AnyEntity::from(transfer::portable(character, now));
    check_draft_header(state, &entity, actor)?;
    stamp_create(&mut entity, env.now());
    Ok(one_upsert(entity, Vec::new()))
}

/// Checks everything about a new document but its body: who may create it, for
/// whom, under which id and below which parent.
fn check_draft_header(
    state: &dyn WorkingSet,
    entity: &AnyEntity,
    actor: Option<PlayerId>,
) -> Result<(), EngineError> {
    let Some(actor) = actor else {
        return Err(EngineError::Malformed {
            reason: "creating an entity requires an actor".to_owned(),
        });
    };
    let campaign = state.campaign();
    if !authz::member(campaign, actor) {
        return Err(EngineError::Unauthorized {
            actor,
            entity: None,
        });
    }

    let id = entity.id();
    if state.entity(id)?.is_some() {
        return Err(EngineError::AlreadyExists { entity: id });
    }
    if entity.rev() != 0 {
        return Err(EngineError::Malformed {
            reason: format!(
                "a new entity must start at revision 0, got {}",
                entity.rev()
            ),
        });
    }
    // The draft comes from a client, and naming a file id would open that file.
    if !entity.files().is_empty() {
        return Err(EngineError::Malformed {
            reason: "a new entity has no files; they are uploaded to it".to_owned(),
        });
    }
    validate_name(entity.name())?;
    if let AnyEntity::Handout(handout) = entity {
        inventory::validate_loot(&handout.body.content)?;
    }

    let owner = entity.owner();
    if !campaign.players.iter().any(|player| player.id == owner) {
        return Err(EngineError::Malformed {
            reason: format!("owner {owner} is not on the campaign roster"),
        });
    }
    let dm = authz::dm(campaign, actor);
    if !dm && owner != actor {
        return Err(EngineError::Unauthorized {
            actor,
            entity: Some(id),
        });
    }
    if !dm && !entity.acl().is_empty() {
        return Err(EngineError::Unauthorized {
            actor,
            entity: Some(id),
        });
    }
    validate_grantees(campaign, entity.acl())?;
    if let Some(parent) = entity.parent() {
        if parent == id {
            return Err(EngineError::Malformed {
                reason: "an entity cannot be its own parent".to_owned(),
            });
        }
        let Some(parent_entity) = state.entity(parent)? else {
            return Err(EngineError::NotFound {
                entity: parent,
                element: None,
            });
        };
        if !authz::can_read(campaign, &parent_entity, actor) {
            return Err(EngineError::Unauthorized {
                actor,
                entity: Some(parent),
            });
        }
    }
    Ok(())
}

fn stamp_create(entity: &mut AnyEntity, now: UnixTime) {
    match entity {
        AnyEntity::Statblock(document) => {
            document.rev = 1;
            document.schema_version = SchemaVersion::CURRENT;
            document.created_at = now;
            document.updated_at = now;
        }
        AnyEntity::Note(document) => {
            document.rev = 1;
            document.schema_version = SchemaVersion::CURRENT;
            document.created_at = now;
            document.updated_at = now;
        }
        AnyEntity::Handout(document) => {
            document.rev = 1;
            document.schema_version = SchemaVersion::CURRENT;
            document.created_at = now;
            document.updated_at = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AclEntry,
            AclLevel,
            AnyEntity,
            AttachedFile,
            Campaign,
            ClassLevel,
            ClassLevelId,
            DiceResult,
            EntityId,
            EntityKind,
            FileId,
            InventoryEntryId,
            PlayerId,
            RefOrText,
            RestKind,
            SchemaVersion,
            StatblockEntity,
            UnixTime,
            Uuid,
        },
    };

    use super::{create_entity_command, import_character_command};
    use crate::{
        commands::{Command, CommandEnv, Event, apply},
        content::{ReferenceSource, test_classes::TestClasses},
        dice::RollPlan,
        error::EngineError,
        ports::store::CampaignSnapshot,
        state::LoadedCampaign,
    };

    const NOW: i64 = 1_750_000_000;

    struct FixedEnv;

    impl CommandEnv for FixedEnv {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(NOW)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &TestClasses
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

    fn campaign() -> (Campaign, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Creation");
        let dm = builder.dm("DM");
        let player = builder.player("Player");
        (builder.build(), dm, player)
    }

    fn state_with(campaign: Campaign, entities: Vec<AnyEntity>) -> LoadedCampaign {
        LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign,
            entities,
            feed: Vec::new(),
            chat: Vec::new(),
        })
    }

    fn draft(owner: PlayerId) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 12);
        AnyEntity::from(
            builder
                .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
                .expect("abilities and hp are set"),
        )
    }

    #[test]
    fn a_player_creates_an_owned_document_at_revision_one() {
        let (campaign, _dm, player) = campaign();
        let state = state_with(campaign, Vec::new());
        let entity = draft(player);

        let transition = create_entity_command(&state, entity.clone(), Some(player), &mut FixedEnv)
            .expect("a player may create their own character");

        assert_eq!(transition.upserts.len(), 1);
        let created = &transition.upserts[0];
        assert_eq!(created.id(), entity.id());
        assert_eq!(created.rev(), 1);
        assert_eq!(created.owner(), player);
        assert_eq!(created.created_at(), UnixTime::from_seconds(NOW));
        assert_eq!(created.updated_at(), UnixTime::from_seconds(NOW));
        assert_eq!(created.schema_version(), SchemaVersion::CURRENT);
        assert_eq!(
            transition.events,
            vec![Event::EntityChanged {
                id: entity.id(),
                rev: 1,
                kind: EntityKind::Pc,
            }]
        );
    }

    #[test]
    fn a_new_sheet_gets_the_features_of_its_classes() {
        let (campaign, _dm, player) = campaign();
        let state = state_with(campaign, Vec::new());
        let mut entity = draft(player);
        let AnyEntity::Statblock(sheet) = &mut entity else {
            panic!("the draft is a sheet");
        };
        sheet.body.levels = vec![ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text("Fighter".to_owned()),
            level: 2,
            subclass: None,
            hit_die: None,
            caster: None,
        }];

        let transition = create_entity_command(&state, entity, Some(player), &mut FixedEnv)
            .expect("a player may create their own character");

        let sheet = transition.upserts[0].as_statblock().expect("a sheet");
        let names = sheet.body.features.iter().map(|entry| entry.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["Second Wind", "Action Surge"]);
        assert!(!sheet.body.proficiencies.saves.is_empty());
    }

    /// Lyra, a fighter whose sheet lists no features and who carries what only
    /// means something in the campaign she comes from.
    fn traveller(owner: PlayerId) -> StatblockEntity {
        let AnyEntity::Statblock(mut sheet) = draft(owner) else {
            panic!("the draft is a sheet");
        };
        sheet.rev = 7;
        sheet.files = vec![AttachedFile {
            id: FileId::new(),
            name: "someone-elses.png".to_owned(),
            size: 1,
        }];
        sheet.acl = vec![AclEntry {
            player: PlayerId::new(),
            level: AclLevel::Write,
            field_mask: None,
        }];
        sheet.body.levels = vec![ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text("Fighter".to_owned()),
            level: 2,
            subclass: None,
            hit_die: None,
            caster: None,
        }];
        sheet
    }

    #[test]
    fn a_character_from_a_file_is_taken_as_it_is() {
        // Arrange
        let (campaign, _dm, player) = campaign();
        let state = state_with(campaign, Vec::new());
        let traveller = traveller(player);

        // Act
        let transition =
            import_character_command(&state, traveller.clone(), Some(player), &mut FixedEnv)
                .expect("a player may bring their own character");

        // Assert
        let added = transition.upserts[0].as_statblock().expect("a sheet");
        assert_eq!((added.id, added.rev), (traveller.id, 1));
        assert_eq!(added.body, traveller.body, "no features are filled in");
        assert!(added.files.is_empty() && added.acl.is_empty());
        assert_eq!(added.created_at, UnixTime::from_seconds(NOW));
    }

    #[test]
    fn an_import_needs_a_character_of_ones_own_under_a_free_id() {
        let (campaign, dm, player) = campaign();
        let taken = traveller(player);
        let state = state_with(campaign, vec![AnyEntity::from(taken.clone())]);
        let import = |character: StatblockEntity, actor| {
            import_character_command(&state, character, actor, &mut FixedEnv)
        };

        assert!(matches!(
            import(taken, Some(player)),
            Err(EngineError::AlreadyExists { .. })
        ));
        assert!(matches!(
            import(traveller(dm), Some(player)),
            Err(EngineError::Unauthorized { .. })
        ));
        assert!(matches!(
            import(traveller(player), None),
            Err(EngineError::Malformed { .. })
        ));
        let mut creature = traveller(player);
        creature
            .set_kind(EntityKind::Npc)
            .expect("the body family is the same");
        assert!(matches!(
            import(creature, Some(player)),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn a_new_document_cannot_bring_files() {
        let (campaign, dm, _player) = campaign();
        let state = state_with(campaign, Vec::new());
        let mut entity = draft(dm);
        entity.files_mut().push(AttachedFile {
            id: FileId::new(),
            name: "someone-elses.png".to_owned(),
            size: 1,
        });

        let refused = create_entity_command(&state, entity, Some(dm), &mut FixedEnv);

        assert!(matches!(refused, Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn a_dm_may_create_for_another_roster_member() {
        let (campaign, dm, player) = campaign();
        let state = state_with(campaign, Vec::new());

        let transition = create_entity_command(&state, draft(player), Some(dm), &mut FixedEnv)
            .expect("the DM may seed a player's character");

        assert_eq!(transition.upserts[0].owner(), player);
    }

    #[test]
    fn a_player_cannot_create_for_another_owner_or_grant_access() {
        let (campaign, _dm, player) = campaign();
        let other = PlayerId::new();
        let state = state_with(campaign, Vec::new());
        let entity = draft(player);

        let result = create_entity_command(&state, entity.clone(), Some(other), &mut FixedEnv);
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized { actor, entity: None }) if actor == other
        ));

        let mut builder = CampaignBuilder::new("Creation");
        let player = builder.player("Player");
        let other = builder.player("Other");
        let state = state_with(builder.build(), Vec::new());
        let mut entity = draft(player);
        match &mut entity {
            AnyEntity::Statblock(document) => {
                document.acl = vec![AclEntry {
                    player: other,
                    level: AclLevel::Read,
                    field_mask: None,
                }];
            }
            other => panic!("the draft is a statblock, got {other:?}"),
        }

        let result = create_entity_command(&state, entity, Some(player), &mut FixedEnv);
        assert!(matches!(
            result,
            Err(EngineError::Unauthorized {
                actor,
                entity: Some(_)
            }) if actor == player
        ));
    }

    #[test]
    fn duplicate_ids_and_nonzero_revisions_are_refused() {
        let (campaign, dm, player) = campaign();
        let existing = draft(player);
        let state = state_with(campaign.clone(), vec![existing.clone()]);

        let result = create_entity_command(&state, existing.clone(), Some(dm), &mut FixedEnv);
        assert!(matches!(
            result,
            Err(EngineError::AlreadyExists { entity }) if entity == existing.id()
        ));

        let mut revised = draft(player);
        match &mut revised {
            AnyEntity::Statblock(document) => document.rev = 4,
            other => panic!("the draft is a statblock, got {other:?}"),
        }
        let state = state_with(campaign, Vec::new());
        assert!(matches!(
            create_entity_command(&state, revised, Some(dm), &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn creation_requires_an_actor() {
        let (campaign, _dm, player) = campaign();
        let state = state_with(campaign, Vec::new());
        assert!(matches!(
            create_entity_command(&state, draft(player), None, &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
    }

    fn chest(owner: PlayerId) -> AnyEntity {
        let mut body = StatblockBuilder::character();
        body.abilities(Abilities::all(10)).hp(1, 1);
        AnyEntity::from(
            body.entity_builder(EntityKind::Chest, EntityId::new(), "Party chest", owner)
                .expect("abilities and hp are set")
                .build()
                .expect("a chest has a statblock body"),
        )
    }

    #[test]
    fn a_party_has_one_chest_and_the_dm_holds_it() {
        let mut builder = CampaignBuilder::new("Chest");
        let dm = builder.dm("DM");
        let player = builder.player("Aria");
        let campaign = builder.build();
        let state = state_with(campaign.clone(), Vec::new());

        let made = create_entity_command(&state, chest(player), Some(player), &mut FixedEnv)
            .expect("a player makes the chest");
        let state = state_with(campaign, made.upserts.clone());
        let second = create_entity_command(&state, chest(dm), Some(dm), &mut FixedEnv);

        assert_eq!(made.upserts[0].owner(), dm);
        assert!(matches!(second, Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn a_chest_is_no_creature() {
        let mut builder = CampaignBuilder::new("Chest");
        let dm = builder.dm("DM");
        let chest = chest(dm);
        let id = chest.id();
        let state = state_with(builder.build(), vec![chest]);

        for command in [
            Command::SetInitiative {
                entity: id,
                value: 12,
                hidden: None,
            },
            Command::ApplyDamage {
                entity: id,
                amount: 1,
                expected_rev: None,
            },
            Command::UseItem {
                entity: id,
                entry: InventoryEntryId::new(),
                expected_rev: None,
            },
            Command::Rest {
                rest: RestKind::Long,
                entities: vec![id],
                advance_seconds: 28_800,
                rations: true,
            },
            Command::Travel {
                entities: vec![id],
                hours: 4,
                saves: None,
            },
        ] {
            let refused = apply(&state, &command, &mut FixedEnv);
            assert!(
                matches!(refused, Err(EngineError::Malformed { .. })),
                "{command:?}"
            );
        }
    }

    #[test]
    fn a_chest_needs_a_dm_to_hold_it() {
        let mut builder = CampaignBuilder::new("Chest");
        let player = builder.player("Aria");
        let state = state_with(builder.build(), Vec::new());

        assert!(matches!(
            create_entity_command(&state, chest(player), Some(player), &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
    }
}
