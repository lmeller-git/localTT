//! A character outside its campaign (see `docs/engine.md` section 6.3).
//!
//! A character that travels in a file holds what its player may see, and nothing
//! that only has a meaning in the campaign it comes from. The same cleaning runs
//! on the way in, because a file can say anything.

use std::collections::BTreeSet;

use localtt_core::types::{
    CampaignId,
    CampaignTime,
    EntityId,
    EntityKind,
    PlayerId,
    StatblockEntity,
    StatusDuration,
    StatusId,
};

use crate::{authz, error::EngineError, services::whole_statblock, state::WorkingSet};

/// A character as it leaves a campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterExport {
    /// The campaign it comes from.
    pub campaign: CampaignId,
    /// The character, as its player knows it.
    pub character: StatblockEntity,
    /// What stays behind.
    pub left_out: LeftOut,
}

/// What an export does not contain, by name.
///
/// Rolls and handouts never travel, so they are not listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// The attached files.
    pub files: Vec<String>,
    /// The companions, summons and familiars.
    pub companions: Vec<String>,
    /// The statuses that end at a time of the campaign clock.
    pub effects: Vec<String>,
}

/// Takes a character out of the campaign for `viewer`.
///
/// The viewer must be able to read the whole sheet. Even the DM gets what the
/// player knows: an unidentified item stays unidentified.
///
/// # Errors
///
/// [`EngineError::NotFound`] for a missing id, [`EngineError::Unauthorized`] for
/// a viewer who cannot read all of it, and [`EngineError::Malformed`] for
/// anything but a player character.
#[inline]
pub fn export_character(
    state: &dyn WorkingSet,
    id: EntityId,
    viewer: PlayerId,
) -> Result<CharacterExport, EngineError> {
    let character = whole_statblock(state, id, viewer)?;
    require_character(&character)?;
    let campaign = state.campaign();
    let mut companions = Vec::new();
    for header in state.headers() {
        let creature = header.kind.is_creature();
        if creature
            && header.parent == Some(id)
            && let Some(entity) = state.entity(header.id)?
            && authz::can_read(campaign, &entity, viewer)
        {
            companions.push(header.name);
        }
    }
    let effects = character.body.statuses.iter();
    let left_out = LeftOut {
        files: character
            .files
            .iter()
            .map(|file| file.name.clone())
            .collect(),
        companions,
        effects: effects
            .filter(|status| is_timed(&status.duration))
            .map(|status| status.name.clone())
            .collect(),
    };
    Ok(CharacterExport {
        campaign: campaign.id,
        character: portable(character, CampaignTime::from_seconds(0)),
        left_out,
    })
}

/// Refuses every kind but a player character.
pub(crate) fn require_character(sheet: &StatblockEntity) -> Result<(), EngineError> {
    match sheet.kind() {
        EntityKind::Pc => Ok(()),
        EntityKind::Companion
        | EntityKind::Summon
        | EntityKind::Familiar
        | EntityKind::Npc
        | EntityKind::Monster
        | EntityKind::Chest
        | EntityKind::Note
        | EntityKind::Handout => Err(EngineError::Malformed {
            reason: "only a player character travels in a file".to_owned(),
        }),
    }
}

/// The character without what belongs to one campaign, at the clock time `now`
/// of the place it goes to.
///
/// Hidden details, files, access and links to other documents are dropped, and
/// so are effects that end at a time of the clock it leaves.
pub(crate) fn portable(mut character: StatblockEntity, now: CampaignTime) -> StatblockEntity {
    character.parent = None;
    character.acl = Vec::new();
    character.files = Vec::new();
    character.body.portrait = None;
    character.rev = 0;
    for entry in &mut character.body.inventory {
        *entry = authz::known_to_players(entry);
    }
    let id = character.id;
    let statuses = &mut character.body.statuses;
    statuses.retain(|status| !is_timed(&status.duration));
    let kept: BTreeSet<StatusId> = statuses.iter().map(|status| status.id).collect();
    for status in statuses {
        status.started_at = now;
        status.source.take_if(|source| {
            source.entity.is_some_and(|entity| entity != id)
                || source.status.is_some_and(|status| !kept.contains(&status))
        });
    }
    character
}

/// The same character under the id `copy`, which remembers where it came from.
#[must_use]
#[inline]
pub fn copy_of(mut character: StatblockEntity, copy: EntityId) -> StatblockEntity {
    let original = character.id;
    character.id = copy;
    character.origin = Some(original);
    let sources = character.body.statuses.iter_mut();
    for source in sources.filter_map(|status| status.source.as_mut()) {
        if source.entity == Some(original) {
            source.entity = Some(copy);
        }
    }
    character
}

fn is_timed(duration: &StatusDuration) -> bool {
    match duration {
        StatusDuration::Timed { .. } => true,
        StatusDuration::UntilRest { .. }
        | StatusDuration::Indefinite
        | StatusDuration::Manual { .. } => false,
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
            Ext,
            FieldMask,
            FileId,
            InlineItem,
            InventoryItem,
            ItemKind,
            ItemLook,
            ItemState,
            Status,
            StatusKind,
            StatusSource,
            ViewField,
        },
    };

    use super::*;
    use crate::{ports::store::CampaignSnapshot, state::LoadedCampaign};

    fn sheet(kind: EntityKind, name: &str, owner: PlayerId) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 7);
        builder
            .build_entity(kind, EntityId::new(), name, owner)
            .expect("abilities and hp are set")
    }

    fn status(name: &str, duration: StatusDuration, source: Option<StatusSource>) -> Status {
        Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: name.to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(500),
            duration,
            source,
            modifiers: Vec::new(),
        }
    }

    fn timed() -> StatusDuration {
        StatusDuration::Timed {
            expires_at: CampaignTime::from_seconds(900),
        }
    }

    fn campaign() -> (Campaign, PlayerId, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Vault");
        let dm = builder.dm("DM");
        let owner = builder.player("Owner");
        let reader = builder.player("Reader");
        (builder.build(), dm, owner, reader)
    }

    fn loaded(campaign: Campaign, sheets: Vec<StatblockEntity>) -> LoadedCampaign {
        LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign,
            entities: sheets.into_iter().map(AnyEntity::from).collect(),
            feed: Vec::new(),
            chat: Vec::new(),
        })
    }

    /// A character with a ring that nobody has identified.
    fn ring_bearer(owner: PlayerId) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 12);
        builder.item(
            InventoryItem::Inline(InlineItem {
                name: "Ring of Doom".to_owned(),
                description: "Cursed.".to_owned(),
                kind: ItemKind::Wondrous,
                requires_attunement: true,
                weight_oz: None,
                value: None,
                properties: None,
                modifiers: Vec::new(),
                resource: None,
                ext: Ext::default(),
            }),
            1,
            ItemState::Equipped,
            true,
        );
        let mut character = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
            .expect("abilities and hp are set");
        character.body.inventory[0].unidentified = Some(ItemLook {
            name: "Plain ring".to_owned(),
            text: "It is cold.".to_owned(),
        });
        character
    }

    #[test]
    fn even_the_dm_exports_what_the_player_knows() {
        // Arrange
        let (campaign, dm, owner, _) = campaign();
        let character = ring_bearer(owner);
        let entry = character.body.inventory[0].id;
        let id = character.id;
        let state = loaded(campaign, vec![character]);

        for viewer in [dm, owner] {
            // Act
            let export = export_character(&state, id, viewer).expect("both may read all of it");

            // Assert
            let text = format!("{export:?}");
            assert!(!text.contains("Doom") && !text.contains("Cursed"), "{text}");
            let item = &export.character.body.inventory[0];
            assert_eq!((item.id, item.known_name()), (entry, "Plain ring"));
            assert!(item.attuned);
            assert_eq!(item.unidentified, None);
        }
    }

    #[test]
    fn what_belongs_to_the_campaign_stays_there_and_is_listed() {
        // Arrange
        let (campaign, _, owner, reader) = campaign();
        let campaign_id = campaign.id;
        let mut character = sheet(EntityKind::Pc, "Aria", owner);
        character.rev = 9;
        character.files = vec![AttachedFile {
            id: FileId::new(),
            name: "portrait.png".to_owned(),
            size: 3,
        }];
        character.body.portrait = Some(character.files[0].id);
        character.acl = vec![AclEntry {
            player: reader,
            level: AclLevel::Read,
            field_mask: None,
        }];
        character.body.statuses = vec![
            status("Bless", timed(), None),
            status("Poisoned", StatusDuration::Indefinite, None),
        ];
        let id = character.id;
        let mut wolf = sheet(EntityKind::Companion, "Fang", owner);
        wolf.parent = Some(id);
        let stranger = sheet(EntityKind::Pc, "Borin", owner);
        let state = loaded(campaign, vec![character.clone(), wolf, stranger]);

        // Act
        let export = export_character(&state, id, owner).expect("the owner exports");

        // Assert
        assert_eq!(export.campaign, campaign_id);
        assert_eq!(
            export.left_out,
            LeftOut {
                files: vec!["portrait.png".to_owned()],
                companions: vec!["Fang".to_owned()],
                effects: vec!["Bless".to_owned()],
            }
        );
        character.rev = 0;
        character.files.clear();
        character.body.portrait = None;
        character.acl.clear();
        character.body.statuses.remove(0);
        character.body.statuses[0].started_at = CampaignTime::from_seconds(0);
        assert_eq!(export.character, character);
    }

    #[test]
    fn only_whole_player_characters_are_exported() {
        // Arrange
        let (campaign, dm, owner, reader) = campaign();
        let mut character = sheet(EntityKind::Pc, "Aria", owner);
        let mut mask = FieldMask::default();
        mask.insert(ViewField::Hp);
        character.acl = vec![AclEntry {
            player: reader,
            level: AclLevel::Read,
            field_mask: Some(mask),
        }];
        let npc = sheet(EntityKind::Npc, "Innkeeper", dm);
        let (id, npc_id) = (character.id, npc.id);
        let state = loaded(campaign, vec![character, npc]);

        // Act and assert
        assert!(matches!(
            export_character(&state, id, reader),
            Err(EngineError::Unauthorized { .. })
        ));
        assert!(matches!(
            export_character(&state, npc_id, dm),
            Err(EngineError::Malformed { .. })
        ));
        assert!(matches!(
            export_character(&state, EntityId::new(), dm),
            Err(EngineError::NotFound { .. })
        ));
    }

    #[test]
    fn a_status_keeps_a_source_only_on_the_sheet_itself() {
        // Arrange
        let mut character = sheet(EntityKind::Pc, "Aria", PlayerId::new());
        let id = character.id;
        let source = |entity, status| Some(StatusSource { entity, status });
        let rage = status("Rage", StatusDuration::Indefinite, None);
        let bless = status("Bless", timed(), None);
        let own = source(Some(id), Some(rage.id));
        character.body.statuses = vec![
            status("Bonus", StatusDuration::Indefinite, own.clone()),
            status(
                "Marked",
                StatusDuration::Indefinite,
                source(Some(EntityId::new()), None),
            ),
            status(
                "Blessed",
                StatusDuration::Indefinite,
                source(None, Some(bless.id)),
            ),
            rage,
            bless,
        ];

        // Act
        let now = CampaignTime::from_seconds(70);
        let travelled = portable(character, now);

        // Assert
        let statuses = &travelled.body.statuses;
        let sources: Vec<_> = statuses
            .iter()
            .map(|status| status.source.clone())
            .collect();
        assert_eq!(sources, [own, None, None, None]);
        assert!(statuses.iter().all(|status| status.started_at == now));
    }

    #[test]
    fn a_copy_remembers_where_it_came_from() {
        // Arrange
        let mut character = sheet(EntityKind::Pc, "Aria", PlayerId::new());
        let original = character.id;
        let source = Some(StatusSource {
            entity: Some(original),
            status: None,
        });
        character.body.statuses = vec![status("Rage", StatusDuration::Indefinite, source)];

        // Act
        let id = EntityId::new();
        let copy = copy_of(character.clone(), id);

        // Assert
        assert_eq!((copy.id, copy.origin), (id, Some(original)));
        let source = copy.body.statuses[0].source.as_ref().expect("a source");
        assert_eq!(source.entity, Some(id));
        assert_eq!(copy.body.abilities, character.body.abilities);
    }
}
