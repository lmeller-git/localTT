//! Document sharing: the write path for access grants (see `docs/engine.md`
//! section 4.9).

use localtt_core::types::{AclEntry, AnyEntity, Campaign, EntityId};

use super::{CommandEnv, Transition, load_target, one_upsert, stamp};
use crate::{authz, error::EngineError, state::WorkingSet};

/// Rejects a grant for someone who is not on the roster.
pub(super) fn validate_grantees(campaign: &Campaign, acl: &[AclEntry]) -> Result<(), EngineError> {
    match acl
        .iter()
        .find(|grant| !authz::member(campaign, grant.player))
    {
        Some(grant) => Err(EngineError::Malformed {
            reason: format!("ACL grantee {} is not on the campaign roster", grant.player),
        }),
        None => Ok(()),
    }
}

/// The `SetAcl` command: replaces a document's grants. The same grants again
/// are an empty transition.
pub(super) fn set_acl_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    acl: &[AclEntry],
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut document = load_target(state, entity, expected_rev)?;
    validate_grantees(state.campaign(), acl)?;
    if document.acl() == acl {
        return Ok(Transition::empty());
    }
    match &mut document {
        AnyEntity::Statblock(document) => document.acl = acl.to_vec(),
        AnyEntity::Note(document) => document.acl = acl.to_vec(),
        AnyEntity::Handout(document) => document.acl = acl.to_vec(),
    }
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AclLevel,
            DiceResult,
            Entity,
            EntityKind,
            HandoutBody,
            HandoutContent,
            NoteBody,
            PlayerId,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{Command, Event, apply},
        content::{EmptyReference, ReferenceSource},
        dice::RollPlan,
        ports::store::CampaignSnapshot,
        state::LoadedCampaign,
    };

    struct FixedEnv;

    impl CommandEnv for FixedEnv {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(1_750_000_000)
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

    fn read(player: PlayerId) -> AclEntry {
        AclEntry {
            player,
            level: AclLevel::Read,
            field_mask: None,
        }
    }

    /// One document of each family, owned by the DM, and a player's seat.
    fn scenario() -> (LoadedCampaign, Vec<EntityId>, PlayerId) {
        let mut builder = CampaignBuilder::new("Vault");
        let dm = builder.dm("Dungeon Master");
        let player = builder.player("Alex");
        let mut sheet = StatblockBuilder::character();
        sheet.abilities(Abilities::all(10)).hp(20, 20);
        let text = "Beware the vault.".to_owned();
        let entities = vec![
            AnyEntity::from(
                sheet
                    .build_entity(EntityKind::Npc, EntityId::new(), "Guard", dm)
                    .expect("abilities and hp are set"),
            ),
            AnyEntity::from(
                Entity::builder(
                    EntityKind::Note,
                    EntityId::new(),
                    "Plot",
                    dm,
                    NoteBody { text: text.clone() },
                )
                .build()
                .expect("a note body fits its kind"),
            ),
            AnyEntity::from(
                Entity::builder(
                    EntityKind::Handout,
                    EntityId::new(),
                    "Letter",
                    dm,
                    HandoutBody {
                        content: HandoutContent::Text { text },
                    },
                )
                .build()
                .expect("a handout body fits its kind"),
            ),
        ];
        let ids = entities.iter().map(AnyEntity::id).collect();
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: builder.build(),
            entities,
            feed: Vec::new(),
            chat: Vec::new(),
        });
        (state, ids, player)
    }

    fn share(
        state: &LoadedCampaign,
        entity: EntityId,
        acl: Vec<AclEntry>,
        expected_rev: Option<u64>,
    ) -> Result<Transition, EngineError> {
        apply(
            state,
            &Command::SetAcl {
                entity,
                acl,
                expected_rev,
            },
            &mut FixedEnv,
        )
    }

    #[test]
    fn every_document_family_can_be_shared_and_unshared() {
        let (mut state, ids, player) = scenario();

        for id in ids {
            let shared =
                share(&state, id, vec![read(player)], Some(0)).expect("the grant is accepted");

            assert_eq!(shared.upserts[0].acl(), [read(player)]);
            assert_eq!(shared.upserts[0].rev(), 1);
            assert!(matches!(
                shared.events.as_slice(),
                [Event::EntityChanged { id: changed, rev: 1, .. }] if *changed == id
            ));

            crate::state::WorkingSetMut::apply(&mut state, &shared.patch());
            let unshared = share(&state, id, Vec::new(), Some(1)).expect("the grant is withdrawn");
            assert!(unshared.upserts[0].acl().is_empty());
        }
    }

    #[test]
    fn the_same_grants_change_nothing() {
        let (state, ids, _) = scenario();

        let unchanged = share(&state, ids[0], Vec::new(), None).expect("nothing to do");

        assert!(unchanged.upserts.is_empty());
        assert!(unchanged.events.is_empty());
    }

    #[test]
    fn strangers_stale_revisions_and_missing_documents_are_refused() {
        let (state, ids, player) = scenario();

        assert!(matches!(
            share(
                &state,
                ids[0],
                vec![read(player), read(PlayerId::new())],
                None
            ),
            Err(EngineError::Malformed { .. })
        ));
        assert!(matches!(
            share(&state, ids[0], vec![read(player)], Some(4)),
            Err(EngineError::Conflict {
                expected: 4,
                actual: 0,
                ..
            })
        ));
        assert!(matches!(
            share(&state, EntityId::new(), Vec::new(), None),
            Err(EngineError::NotFound { .. })
        ));
    }
}
