//! Inventory: the item commands and the handout conversion (milestone M3).
//!
//! Quantities are non-negative on add and edit; the derivation layer warns
//! about zero. A handout copy leaves the handout document untouched.

use localtt_core::types::{
    AnyEntity,
    EntityId,
    HandoutContent,
    HandoutEntity,
    InventoryEntry,
    InventoryEntryId,
    InventoryItem,
    ItemLook,
    ItemState,
    StatblockEntity,
};

use super::{
    CommandEnv,
    Transition,
    editing::delete_entity_command,
    files,
    load_statblock,
    load_target,
    one_upsert,
    stamp,
    two_upserts,
};
use crate::{error::EngineError, state::WorkingSet};

/// Puts what a handout holds into an inventory: a [`HandoutContent::Item`] or
/// [`HandoutContent::Loot`] becomes an entry owned by the recipient, whose id is
/// returned. The handout has to go afterwards, because the item exists once.
///
/// A [`HandoutContent::Text`] handout has no inventory effect (the client just
/// shows the text), so it returns `None`.
#[must_use]
#[cfg(any(test, feature = "testing"))]
#[inline]
pub fn give_handout(
    handout: &HandoutEntity,
    recipient: &mut StatblockEntity,
) -> Option<InventoryEntryId> {
    give_handout_as(handout, recipient, InventoryEntryId::new())
}

/// [`give_handout`] with the new entry's id supplied by the caller, so the
/// command path takes it from the environment.
fn give_handout_as(
    handout: &HandoutEntity,
    recipient: &mut StatblockEntity,
    id: InventoryEntryId,
) -> Option<InventoryEntryId> {
    let (item, qty, unidentified) = match &handout.body.content {
        HandoutContent::Text { .. } => return None,
        HandoutContent::Item { item } => (InventoryItem::Inline(item.clone()), 1, None),
        HandoutContent::Loot {
            item,
            qty,
            unidentified,
        } => (item.clone(), *qty, unidentified.clone()),
    };
    let entry = InventoryEntry {
        id,
        item,
        qty,
        state: ItemState::Carried,
        attuned: false,
        notes: String::new(),
        unidentified,
        shot: 0,
    };
    Some(receive(&mut recipient.body.inventory, entry))
}

/// Puts an item with the others: more of the same go on the line that is there.
/// Returns the id of the line.
///
/// What players cannot tell apart yet stays on its own line, and so does anything
/// in use.
pub(super) fn receive(
    inventory: &mut Vec<InventoryEntry>,
    entry: InventoryEntry,
) -> InventoryEntryId {
    let same = inventory.iter_mut().find(|known| {
        known.item == entry.item
            && known.notes == entry.notes
            && known.state == entry.state
            && known.attuned == entry.attuned
            && known.shot == entry.shot
            && known.unidentified.is_none()
            && entry.unidentified.is_none()
    });
    if let Some(known) = same
        && let Some(qty) = known.qty.checked_add(entry.qty)
    {
        known.qty = qty;
        return known.id;
    }
    let id = entry.id;
    inventory.push(entry);
    id
}

/// Checks the treasure of a new handout, so that giving it cannot fail later.
pub(super) fn validate_loot(content: &HandoutContent) -> Result<(), EngineError> {
    let HandoutContent::Loot {
        item,
        qty,
        unidentified,
    } = content
    else {
        return Ok(());
    };
    if *qty < 1 {
        return Err(EngineError::Malformed {
            reason: format!("a handout must give at least one item, not {qty}"),
        });
    }
    validate_item(item)?;
    unidentified.as_ref().map_or(Ok(()), validate_look)
}

/// The fields of one [`super::Command::AddInventoryItem`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NewItem {
    pub(super) item: InventoryItem,
    pub(super) qty: i32,
    pub(super) state: ItemState,
    pub(super) attuned: bool,
    pub(super) notes: String,
    pub(super) unidentified: Option<ItemLook>,
}

/// The optional fields of one [`super::Command::EditInventoryItem`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ItemEdit {
    pub(super) qty: Option<i32>,
    pub(super) state: Option<ItemState>,
    pub(super) attuned: Option<bool>,
    pub(super) notes: Option<String>,
}

/// The `AddInventoryItem` command: mints one entry and stamps the statblock.
pub(super) fn add_inventory_item_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    new_item: NewItem,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    if new_item.qty < 0 {
        return Err(EngineError::Malformed {
            reason: format!("inventory quantity {} is negative", new_item.qty),
        });
    }
    validate_item(&new_item.item)?;
    if let Some(look) = &new_item.unidentified {
        validate_look(look)?;
    }
    statblock.body.inventory.push(InventoryEntry {
        id: env.new_id(),
        item: new_item.item,
        qty: new_item.qty,
        state: new_item.state,
        attuned: new_item.attuned,
        notes: new_item.notes,
        unidentified: new_item.unidentified,
        shot: 0,
    });
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `IdentifyItem` command: an entry players already know is refused.
pub(super) fn identify_item_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    entry: InventoryEntryId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let Some(stored) = statblock
        .body
        .inventory
        .iter_mut()
        .find(|stored| stored.id == entry)
    else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(crate::error::ElementRef::Item(entry)),
        });
    };
    if stored.unidentified.take().is_none() {
        return Err(EngineError::Malformed {
            reason: format!("entry {entry} is already identified"),
        });
    }
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `EditInventoryItem` command: at least one field must be set.
pub(super) fn edit_inventory_item_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    entry: InventoryEntryId,
    edit: ItemEdit,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let Some(stored) = statblock
        .body
        .inventory
        .iter_mut()
        .find(|stored| stored.id == entry)
    else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(crate::error::ElementRef::Item(entry)),
        });
    };
    if edit.qty.is_none() && edit.state.is_none() && edit.attuned.is_none() && edit.notes.is_none()
    {
        return Err(EngineError::Malformed {
            reason: "editing an inventory entry needs at least one field".to_owned(),
        });
    }
    if let Some(qty) = edit.qty
        && qty < 0
    {
        return Err(EngineError::Malformed {
            reason: format!("inventory quantity {qty} is negative"),
        });
    }
    if let Some(qty) = edit.qty {
        stored.qty = qty;
    }
    if let Some(item_state) = edit.state {
        stored.state = item_state;
    }
    if let Some(attuned) = edit.attuned {
        stored.attuned = attuned;
    }
    if let Some(notes) = edit.notes {
        stored.notes = notes;
    }
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `RemoveInventoryItem` command.
pub(super) fn remove_inventory_item_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    entry: InventoryEntryId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let Some(index) = statblock
        .body
        .inventory
        .iter()
        .position(|stored| stored.id == entry)
    else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(crate::error::ElementRef::Item(entry)),
        });
    };
    statblock.body.inventory.remove(index);
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `GiveHandout` command: moves a handout's item into a recipient. With the
/// last one the handout goes, and its files go along.
pub(super) fn give_handout_command(
    state: &dyn WorkingSet,
    gift: &Gift,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let document = load_target(state, gift.handout, None)?;
    let AnyEntity::Handout(mut handout) = document else {
        return Err(EngineError::Malformed {
            reason: format!("entity {} is not a handout", gift.handout),
        });
    };
    let mut statblock = load_statblock(state, gift.recipient, gift.expected_rev)?;
    let left = take_from(&mut handout, gift.qty)?;
    if give_handout_as(&handout, &mut statblock, env.new_id()).is_none() {
        return Err(EngineError::Malformed {
            reason: format!("handout {} has no item to give", gift.handout),
        });
    }
    let now = env.now();
    let Some(left) = left else {
        for file in &handout.files {
            files::attach(&mut statblock.files, file)?;
        }
        statblock.parent = statblock.parent.filter(|parent| *parent != gift.handout);
        let mut gone = delete_entity_command(state, gift.handout, None, env)?;
        let mut recipient = AnyEntity::from(statblock);
        stamp(&mut recipient, now);
        let given = one_upsert(recipient, Vec::new());
        gone.upserts.retain(|child| child.id() != gift.recipient);
        gone.upserts.extend(given.upserts);
        gone.upserts.sort_by_key(AnyEntity::id);
        gone.events.splice(0..0, given.events);
        return Ok(gone);
    };
    if let HandoutContent::Loot { qty, .. } = &mut handout.body.content {
        *qty = left;
    }
    Ok(two_upserts(
        AnyEntity::from(handout),
        AnyEntity::from(statblock),
        now,
        Vec::new(),
    ))
}

/// The fields of one [`super::Command::GiveHandout`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Gift {
    pub(super) handout: EntityId,
    pub(super) recipient: EntityId,
    pub(super) qty: Option<i32>,
    pub(super) expected_rev: Option<u64>,
}

/// Leaves only what is given in the handout, and says how many stay behind.
fn take_from(handout: &mut HandoutEntity, wanted: Option<i32>) -> Result<Option<i32>, EngineError> {
    let mut single = 1;
    let there = match &mut handout.body.content {
        HandoutContent::Loot { qty, .. } => qty,
        HandoutContent::Item { .. } | HandoutContent::Text { .. } => &mut single,
    };
    let given = wanted.unwrap_or(*there);
    if given < 1 || given > *there {
        return Err(EngineError::Malformed {
            reason: format!("there are {there} to give, not {given}"),
        });
    }
    let left = *there - given;
    *there = given;
    Ok((left > 0).then_some(left))
}

fn validate_item(item: &InventoryItem) -> Result<(), EngineError> {
    validate_item_reference(item)?;
    let name = match item {
        InventoryItem::Ref(reference) => &reference.name,
        InventoryItem::Inline(item) => &item.name,
    };
    validate_name(name)
}

/// The longest text of an unidentified item, in characters.
const MAX_LOOK_TEXT: usize = 2_000;

fn validate_look(look: &ItemLook) -> Result<(), EngineError> {
    validate_name(&look.name)?;
    if look.text.chars().count() > MAX_LOOK_TEXT {
        return Err(EngineError::Malformed {
            reason: format!("an item's look must be at most {MAX_LOOK_TEXT} characters"),
        });
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), EngineError> {
    if name.trim().is_empty() {
        return Err(EngineError::Malformed {
            reason: "an item name must not be empty".to_owned(),
        });
    }
    if name.chars().count() > 200 {
        return Err(EngineError::Malformed {
            reason: "an item name must be at most 200 characters".to_owned(),
        });
    }
    Ok(())
}

/// Rejects a reference whose kind segment is not `item`.
fn validate_item_reference(item: &InventoryItem) -> Result<(), EngineError> {
    let InventoryItem::Ref(reference) = item else {
        return Ok(());
    };
    if reference.id.kind() == "item" {
        return Ok(());
    }
    Err(EngineError::Malformed {
        reason: format!(
            "an inventory reference must name an item, got `{}`",
            reference.id.kind()
        ),
    })
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AttachedFile,
            Campaign,
            ContentRef,
            DiceResult,
            Entity,
            EntityKind,
            Ext,
            FileId,
            HandoutBody,
            InlineItem,
            ItemKind,
            PlayerId,
            RefId,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::Event,
        content::{EmptyReference, ReferenceSource},
        dice::RollPlan,
        error::ElementRef,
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

    fn campaign() -> (Campaign, PlayerId, PlayerId) {
        let mut builder = CampaignBuilder::new("Inventory");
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

    fn item(name: &str) -> InventoryItem {
        InventoryItem::Inline(InlineItem {
            name: name.to_owned(),
            description: String::new(),
            kind: ItemKind::Gear,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::new(),
        })
    }

    fn new_item(name: &str, qty: i32, state: ItemState) -> NewItem {
        NewItem {
            item: item(name),
            qty,
            state,
            attuned: false,
            notes: String::new(),
            unidentified: None,
        }
    }

    fn character(owner: PlayerId) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 12);
        AnyEntity::from(
            builder
                .build_entity(EntityKind::Pc, EntityId::new(), "Aria", owner)
                .expect("abilities and hp are set"),
        )
    }

    fn handout(owner: PlayerId, content: HandoutContent) -> AnyEntity {
        AnyEntity::from(
            Entity::builder(
                EntityKind::Handout,
                EntityId::new(),
                "Loot",
                owner,
                HandoutBody { content },
            )
            .build()
            .expect("a handout kind pairs with a handout body"),
        )
    }

    #[test]
    fn an_item_is_added_with_a_minted_id_and_a_stamped_revision() {
        let (campaign, _dm, player) = campaign();
        let entity = character(player);
        let id = entity.id();
        let state = state_with(campaign, vec![entity]);

        let transition = add_inventory_item_command(
            &state,
            id,
            NewItem {
                item: item("Rope"),
                qty: 2,
                state: ItemState::Carried,
                attuned: false,
                notes: "50 feet".to_owned(),
                unidentified: None,
            },
            None,
            &mut FixedEnv,
        )
        .expect("a player adds to their own sheet");

        assert_eq!(transition.upserts.len(), 1);
        let document = &transition.upserts[0];
        assert_eq!(document.rev(), 1);
        assert_eq!(document.updated_at(), UnixTime::from_seconds(NOW));
        assert_eq!(
            transition.events,
            vec![Event::EntityChanged {
                id,
                rev: 1,
                kind: EntityKind::Pc,
            }]
        );
        let inventory = match document {
            AnyEntity::Statblock(statblock) => &statblock.body.inventory,
            other => panic!("the target is a statblock, got {other:?}"),
        };
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].qty, 2);
        assert_eq!(inventory[0].state, ItemState::Carried);
        assert_eq!(inventory[0].notes, "50 feet");
    }

    #[test]
    fn negative_quantities_and_empty_names_are_refused() {
        let (campaign, _dm, player) = campaign();
        let entity = character(player);
        let id = entity.id();
        let state = state_with(campaign, vec![entity]);

        assert!(matches!(
            add_inventory_item_command(
                &state,
                id,
                NewItem {
                    item: item("Rope"),
                    qty: -1,
                    state: ItemState::Carried,
                    attuned: false,
                    notes: String::new(),
                    unidentified: None,
                },
                None,
                &mut FixedEnv,
            ),
            Err(EngineError::Malformed { .. })
        ));
        assert!(matches!(
            add_inventory_item_command(
                &state,
                id,
                NewItem {
                    item: item("   "),
                    qty: 1,
                    state: ItemState::Carried,
                    attuned: false,
                    notes: String::new(),
                    unidentified: None,
                },
                None,
                &mut FixedEnv,
            ),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn editing_requires_a_field_and_reports_a_missing_entry() {
        let (campaign, _dm, player) = campaign();
        let entity = character(player);
        let id = entity.id();
        let state = state_with(campaign, vec![entity]);
        let added = add_inventory_item_command(
            &state,
            id,
            new_item("Rope", 1, ItemState::Carried),
            None,
            &mut FixedEnv,
        )
        .expect("the item is added");
        let AnyEntity::Statblock(statblock) = &added.upserts[0] else {
            panic!("the target is a statblock");
        };
        let entry = statblock.body.inventory[0].id;
        let state = state_with(state.campaign().clone(), added.upserts.clone());

        assert!(matches!(
            edit_inventory_item_command(
                &state,
                id,
                entry,
                ItemEdit {
                    qty: None,
                    state: None,
                    attuned: None,
                    notes: None,
                },
                None,
                &mut FixedEnv,
            ),
            Err(EngineError::Malformed { .. })
        ));
        let missing = InventoryEntryId::new();
        assert!(matches!(
            edit_inventory_item_command(
                &state,
                id,
                missing,
                ItemEdit {
                    qty: Some(3),
                    state: None,
                    attuned: None,
                    notes: None,
                },
                None,
                &mut FixedEnv,
            ),
            Err(EngineError::NotFound {
                entity: missing_entity,
                element: Some(ElementRef::Item(element)),
            }) if missing_entity == id && element == missing
        ));

        let transition = edit_inventory_item_command(
            &state,
            id,
            entry,
            ItemEdit {
                qty: Some(3),
                state: Some(ItemState::Equipped),
                attuned: Some(true),
                notes: Some("strapped".to_owned()),
            },
            None,
            &mut FixedEnv,
        )
        .expect("the entry edits");
        let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
            panic!("the target is a statblock");
        };
        assert_eq!(statblock.body.inventory[0].qty, 3);
        assert_eq!(statblock.body.inventory[0].state, ItemState::Equipped);
        assert!(statblock.body.inventory[0].attuned);
        assert_eq!(statblock.body.inventory[0].notes, "strapped");
    }

    #[test]
    fn removing_one_entry_keeps_the_rest() {
        let (campaign, _dm, player) = campaign();
        let entity = character(player);
        let id = entity.id();
        let state = state_with(campaign, vec![entity]);
        let first = add_inventory_item_command(
            &state,
            id,
            new_item("Rope", 1, ItemState::Carried),
            None,
            &mut FixedEnv,
        )
        .expect("the first item is added");
        let state = state_with(state.campaign().clone(), first.upserts.clone());
        let second = add_inventory_item_command(
            &state,
            id,
            new_item("Torch", 5, ItemState::Stowed),
            None,
            &mut FixedEnv,
        )
        .expect("the second item is added");
        let AnyEntity::Statblock(statblock) = &second.upserts[0] else {
            panic!("the target is a statblock");
        };
        assert_eq!(statblock.body.inventory.len(), 2);
        let removed = statblock.body.inventory[0].id;
        let state = state_with(state.campaign().clone(), second.upserts.clone());

        let transition = remove_inventory_item_command(&state, id, removed, None, &mut FixedEnv)
            .expect("the entry removes");
        let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
            panic!("the target is a statblock");
        };
        assert_eq!(statblock.body.inventory.len(), 1);
        assert_eq!(statblock.body.inventory[0].qty, 5);
        let state = state_with(state.campaign().clone(), transition.upserts.clone());

        assert!(matches!(
            remove_inventory_item_command(&state, id, removed, None, &mut FixedEnv),
            Err(EngineError::NotFound { .. })
        ));
    }

    #[test]
    fn a_reference_whose_kind_is_not_item_is_refused() {
        let (campaign, _dm, player) = campaign();
        let entity = character(player);
        let id = entity.id();
        let state = state_with(campaign, vec![entity]);

        for (raw, name) in [
            ("srd2014:spell/fireball", "Fireball"),
            ("srd2014:monster/goblin", "Goblin"),
        ] {
            let item = InventoryItem::Ref(ContentRef {
                id: RefId::parse(raw).expect("a literal reference"),
                name: name.to_owned(),
            });
            assert!(
                matches!(
                    add_inventory_item_command(
                        &state,
                        id,
                        NewItem {
                            item,
                            qty: 1,
                            state: ItemState::Carried,
                            attuned: false,
                            notes: String::new(),
                            unidentified: None,
                        },
                        None,
                        &mut FixedEnv,
                    ),
                    Err(EngineError::Malformed { .. })
                ),
                "{raw} is not an item reference"
            );
        }

        let item = InventoryItem::Ref(ContentRef {
            id: RefId::parse("srd2014:item/longsword").expect("a literal reference"),
            name: "Longsword".to_owned(),
        });
        add_inventory_item_command(
            &state,
            id,
            NewItem {
                item,
                qty: 1,
                state: ItemState::Carried,
                attuned: false,
                notes: String::new(),
                unidentified: None,
            },
            None,
            &mut FixedEnv,
        )
        .expect("an item reference is accepted even when the source is absent");
    }

    #[test]
    fn loot_keeps_its_link_amount_and_look_when_given() {
        let (campaign, dm, player) = campaign();
        let recipient = character(player);
        let recipient_id = recipient.id();
        let linked = InventoryItem::Ref(ContentRef {
            id: RefId::parse("srd2014:item/ring-of-protection").expect("a literal id"),
            name: "Ring of Protection".to_owned(),
        });
        let look = ItemLook {
            name: "Plain ring".to_owned(),
            text: "It feels warm.".to_owned(),
        };
        let loot = handout(
            dm,
            HandoutContent::Loot {
                item: linked.clone(),
                qty: 3,
                unidentified: Some(look.clone()),
            },
        );
        let loot_id = loot.id();
        let state = state_with(campaign, vec![recipient, loot]);

        let transition = give_handout_command(&state, &all(loot_id, recipient_id), &mut FixedEnv)
            .expect("the DM gives the loot");

        let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
            panic!("the recipient is a statblock");
        };
        let entry = &statblock.body.inventory[0];
        assert_eq!((&entry.item, entry.qty), (&linked, 3));
        assert_eq!(entry.unidentified, Some(look));
    }

    fn all(handout: EntityId, recipient: EntityId) -> Gift {
        Gift {
            handout,
            recipient,
            qty: None,
            expected_rev: None,
        }
    }

    #[test]
    fn a_part_of_the_loot_can_be_given_and_the_rest_stays() {
        let (campaign, dm, player) = campaign();
        let recipient = character(player);
        let recipient_id = recipient.id();
        let loot = handout(
            dm,
            HandoutContent::Loot {
                item: item("Potion of Healing"),
                qty: 5,
                unidentified: None,
            },
        );
        let loot_id = loot.id();
        let state = state_with(campaign, vec![recipient, loot]);
        let gift = |qty| Gift {
            qty: Some(qty),
            ..all(loot_id, recipient_id)
        };

        for wrong in [0, -1, 6] {
            assert!(matches!(
                give_handout_command(&state, &gift(wrong), &mut FixedEnv),
                Err(EngineError::Malformed { .. })
            ));
        }
        let some =
            give_handout_command(&state, &gift(2), &mut FixedEnv).expect("two of five are given");
        let state = state_with(state.campaign().clone(), some.upserts.clone());
        let rest =
            give_handout_command(&state, &gift(3), &mut FixedEnv).expect("the rest is given");

        assert!(some.removals.is_empty());
        assert_eq!(some.upserts.len(), 2);
        assert_eq!(rest.removals, [loot_id]);
        let [AnyEntity::Statblock(statblock)] = rest.upserts.as_slice() else {
            panic!("only the recipient is left");
        };
        assert_eq!(statblock.body.inventory.len(), 1, "one line for all five");
        assert_eq!(statblock.body.inventory[0].qty, 5);
    }

    #[test]
    fn the_files_of_the_last_one_go_along() {
        let (campaign, dm, player) = campaign();
        let mut recipient = character(player);
        let recipient_id = recipient.id();
        let mut loot = handout(
            dm,
            HandoutContent::Loot {
                item: item("Map case"),
                qty: 1,
                unidentified: None,
            },
        );
        let file = AttachedFile {
            id: FileId::new(),
            name: "map.png".to_owned(),
            size: 7,
        };
        let AnyEntity::Handout(document) = &mut loot else {
            panic!("loot is a handout");
        };
        document.files.push(file.clone());
        let loot_id = loot.id();
        let AnyEntity::Statblock(sheet) = &mut recipient else {
            panic!("the recipient is a statblock");
        };
        sheet.parent = Some(loot_id);
        let state = state_with(campaign, vec![recipient, loot]);

        let given = give_handout_command(&state, &all(loot_id, recipient_id), &mut FixedEnv)
            .expect("the DM gives the loot");

        assert_eq!(given.upserts.len(), 1);
        assert_eq!(given.upserts[0].files(), [file]);
        assert_eq!(given.upserts[0].parent(), None);
    }

    #[test]
    fn only_the_same_thing_goes_on_one_line() {
        let entry = |name: &str, qty| InventoryEntry {
            id: InventoryEntryId::new(),
            item: item(name),
            qty,
            state: ItemState::Carried,
            attuned: false,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        };
        let known = entry("Torch", 2);
        let known_id = known.id;
        let mut inventory = vec![known];

        assert_eq!(receive(&mut inventory, entry("Torch", 3)), known_id);
        let mut noted = entry("Torch", 1);
        noted.notes = "from Mira".to_owned();
        let mut unknown = entry("Torch", 1);
        unknown.unidentified = Some(ItemLook {
            name: "Stick".to_owned(),
            text: String::new(),
        });
        let mut held = entry("Torch", 1);
        held.state = ItemState::Equipped;
        for other in [
            entry("Rope", 1),
            noted,
            unknown,
            held,
            entry("Torch", i32::MAX),
        ] {
            let id = other.id;
            assert_eq!(receive(&mut inventory, other), id);
        }

        assert_eq!(inventory[0].qty, 5);
        assert_eq!(inventory.len(), 6);
    }

    #[test]
    fn loot_is_checked_when_it_is_prepared() {
        let linked = |id: &str| {
            InventoryItem::Ref(ContentRef {
                id: RefId::parse(id).expect("a literal id"),
                name: "Thing".to_owned(),
            })
        };
        let loot = |item, qty, name: Option<&str>| HandoutContent::Loot {
            item,
            qty,
            unidentified: name.map(|name| ItemLook {
                name: name.to_owned(),
                text: String::new(),
            }),
        };
        let ring = "srd2014:item/ring-of-protection";

        assert!(validate_loot(&loot(linked(ring), 1, Some("Plain ring"))).is_ok());
        for bad in [
            loot(linked("srd2014:spell/shield"), 1, None),
            loot(linked(ring), 0, None),
            loot(linked(ring), 1, Some(" ")),
        ] {
            assert!(matches!(
                validate_loot(&bad),
                Err(EngineError::Malformed { .. })
            ));
        }
    }

    #[test]
    fn giving_a_handout_moves_the_item_and_the_handout_goes() {
        let (campaign, dm, player) = campaign();
        let recipient = character(player);
        let recipient_id = recipient.id();
        let handout_item = handout(
            dm,
            HandoutContent::Item {
                item: match item("Potion of Healing") {
                    InventoryItem::Inline(item) => item,
                    InventoryItem::Ref(_) => unreachable!("the fixture is inline"),
                },
            },
        );
        let handout_id = handout_item.id();
        let state = state_with(campaign, vec![recipient, handout_item]);

        let transition =
            give_handout_command(&state, &all(handout_id, recipient_id), &mut FixedEnv)
                .expect("the DM gives the item");
        let AnyEntity::Statblock(statblock) = &transition.upserts[0] else {
            panic!("the recipient is a statblock");
        };
        assert_eq!(statblock.body.inventory.len(), 1);
        assert_eq!(statblock.body.inventory[0].qty, 1);
        assert_eq!(statblock.body.inventory[0].item, item("Potion of Healing"));
        assert_eq!(transition.removals, [handout_id]);
        assert_eq!(transition.upserts.len(), 1);

        let text_handout = handout(
            dm,
            HandoutContent::Text {
                text: "A map".to_owned(),
            },
        );
        let text_id = text_handout.id();
        let other_recipient = character(player);
        let other_id = other_recipient.id();
        let state = state_with(
            state.campaign().clone(),
            vec![other_recipient, text_handout],
        );
        assert!(matches!(
            give_handout_command(&state, &all(text_id, other_id), &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
        assert!(matches!(
            give_handout_command(&state, &all(other_id, other_id), &mut FixedEnv),
            Err(EngineError::Malformed { .. })
        ));
    }
}
