//! Who has what: the items of everyone, sorted by holder, and who can read a paper.

use localtt_core::types::{EntityId, EntityKind, HandoutContent, InventoryEntryId, PlayerId, Role};
use localtt_protocol::{CampaignViewDto, EntityViewBodyDto, EntityViewDto};

use crate::{commands::shared_level, editing, format, party};

/// One line of what somebody carries.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Held {
    /// The inventory line.
    pub id: InventoryEntryId,
    /// What it is, and how many.
    pub text: String,
}

/// A creature, or the party chest, with what it carries.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Holder {
    /// The sheet or the chest.
    pub id: EntityId,
    /// Its name.
    pub name: String,
    /// Its items.
    pub items: Vec<Held>,
    /// Its coins in words, empty without any.
    pub coins: String,
}

/// The holders that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holders {
    /// Whose they are.
    pub name: String,
    /// The creatures that carry something.
    pub holders: Vec<Holder>,
}

/// The party chest, once there is one.
#[must_use]
pub fn chest(entities: &[EntityViewDto]) -> Option<&EntityViewDto> {
    entities
        .iter()
        .find(|entity| entity.kind == EntityKind::Chest)
}

/// What the document carries; `None` while its inventory is hidden, or for a paper.
#[must_use]
pub fn holder(entity: &EntityViewDto) -> Option<Holder> {
    let Some(EntityViewBodyDto::Statblock(stats)) = &entity.body else {
        return None;
    };
    let items = stats.inventory.as_ref()?.iter().map(|entry| {
        let mut text = amount(format::item_name(&entry.item), entry.qty);
        if let Some(look) = &entry.unidentified {
            text = format!("{text} (players see: {})", look.name);
        }
        Held { id: entry.id, text }
    });
    let coins = stats.coins.as_ref().map(|coins| {
        let amounts = editing::COINS.into_iter().zip(editing::amounts(coins));
        amounts
            .filter(|(_, amount)| *amount != 0)
            .map(|(label, amount)| format!("{amount} {label}"))
            .collect::<Vec<_>>()
            .join(", ")
    });
    Some(Holder {
        id: entity.id,
        name: format::entity_name(entity),
        items: items.collect(),
        coins: coins.unwrap_or_default(),
    })
}

/// Everyone who carries something: a group per player, then what the DM runs.
/// The chest is not in it.
#[must_use]
pub fn holders(campaign: &CampaignViewDto, entities: &[EntityViewDto]) -> Vec<Holders> {
    let table = party::table(campaign, entities);
    let carrying = |ids: Vec<EntityId>| {
        ids.into_iter()
            .filter_map(|id| entities.iter().find(|entity| entity.id == id))
            .filter_map(holder)
            .filter(|holder| !holder.items.is_empty() || !holder.coins.is_empty())
            .collect::<Vec<_>>()
    };
    table
        .party
        .into_iter()
        .map(|group| (group.name, group.members))
        .chain([("Monsters and NPCs".to_owned(), table.cast)])
        .map(|(name, members)| Holders {
            name,
            holders: carrying(members),
        })
        .filter(|group| !group.holders.is_empty())
        .collect()
}

/// What is prepared to be given, and how many; `None` for a paper.
#[must_use]
pub fn loot(entity: &EntityViewDto) -> Option<String> {
    let Some(EntityViewBodyDto::Handout(handout)) = &entity.body else {
        return None;
    };
    match &handout.content {
        HandoutContent::Text { .. } => None,
        HandoutContent::Item { item } => Some(item.name.clone()),
        HandoutContent::Loot { item, qty, .. } => Some(amount(format::item_name(item), *qty)),
    }
}

fn amount(name: String, qty: i32) -> String {
    if qty == 1 {
        name
    } else {
        format!("{name} x{qty}")
    }
}

/// What a paper is and whose, when it is somebody else's.
#[must_use]
pub fn origin(campaign: &CampaignViewDto, entity: &EntityViewDto) -> String {
    let kind = if loot(entity).is_some() {
        "Item"
    } else {
        format::kind_label(entity.kind)
    };
    if entity.owner == campaign.viewer {
        return kind.to_owned();
    }
    let owner = format::player_name(entity.owner, &campaign.roster);
    format!("{kind} from {owner}")
}

/// [`origin`], and who can read the paper as far as the viewer may know.
#[must_use]
pub fn access(campaign: &CampaignViewDto, entity: &EntityViewDto) -> String {
    let origin = origin(campaign, entity);
    let Some(acl) = entity.acl.as_deref() else {
        return format!("{origin}, shared with you");
    };
    // The DM reads everything, so only players are worth a word.
    let readers = campaign
        .roster
        .iter()
        .filter(|seat| seat.role == Role::Player && seat.id != entity.owner)
        .filter(|seat| shared_level(acl, seat.id).is_some())
        .map(|seat| seat.display_name.as_str())
        .collect::<Vec<_>>();
    if readers.is_empty() {
        format!("{origin}, private")
    } else {
        format!("{origin}, shared with {}", readers.join(", "))
    }
}

/// The title and the text of somebody else's paper, for a player who may copy it
/// into their own notes. An item cannot be copied.
#[must_use]
pub fn copyable(entity: &EntityViewDto, viewer: PlayerId) -> Option<(String, String)> {
    if entity.owner == viewer {
        return None;
    }
    let text = match entity.body.as_ref()? {
        EntityViewBodyDto::Note(note) => &note.text,
        EntityViewBodyDto::Handout(handout) => match &handout.content {
            HandoutContent::Text { text } => text,
            HandoutContent::Item { .. } | HandoutContent::Loot { .. } => return None,
        },
        EntityViewBodyDto::Statblock(_) => return None,
    };
    (!text.trim().is_empty()).then(|| (format::entity_name(entity), text.clone()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    struct Table {
        dm: PlayerId,
        bea: PlayerId,
        cas: PlayerId,
    }

    impl Table {
        fn new() -> Self {
            Self {
                dm: PlayerId::new(),
                bea: PlayerId::new(),
                cas: PlayerId::new(),
            }
        }

        fn seen_by(&self, viewer: PlayerId) -> CampaignViewDto {
            serde_json::from_value(json!({
                "viewer": viewer,
                "id": EntityId::new(),
                "name": "The Vault",
                "default_ruleset": "5e-2014",
                "clock": 0,
                "settings": {
                    "player_roll_audience_default": "roller_and_dm",
                    "feed_capacity": 1000,
                    "dawn_hour": 6,
                },
                "initiative": { "entries": [], "round": 0 },
                "roster": [
                    { "id": self.dm, "display_name": "Mira", "role": "dm" },
                    { "id": self.bea, "display_name": "Bea", "role": "player" },
                    { "id": self.cas, "display_name": "Cas", "role": "player" },
                ],
            }))
            .expect("the campaign parses")
        }
    }

    fn document(owner: PlayerId, kind: &str, name: &str, acl: Value, body: Value) -> EntityViewDto {
        serde_json::from_value(json!({
            "id": EntityId::new(),
            "kind": kind,
            "owner": owner,
            "parent": null,
            "rev": 1,
            "writable": true,
            "acl": acl,
            "hidden": [],
            "name": name,
            "body": body,
        }))
        .expect("the view parses")
    }

    fn carrier(owner: PlayerId, kind: &str, name: &str, items: &[(&str, i32)]) -> EntityViewDto {
        let inventory = items
            .iter()
            .map(|(name, qty)| {
                json!({
                    "id": InventoryEntryId::new(),
                    "item": { "type": "inline", "name": name, "description": "", "kind": "gear", "requires_attunement": false, "modifiers": [], "ext": {} },
                    "qty": qty,
                    "state": "carried",
                    "attuned": false,
                    "notes": "",
                })
            })
            .collect::<Vec<_>>();
        let body = json!({
            "type": "statblock",
            "exhaustion": 0,
            "inspiration": false,
            "inventory": inventory,
            "coins": { "cp": 0, "sp": 3, "ep": 0, "gp": if items.is_empty() { 0 } else { 12 }, "pp": 0 },
        });
        document(owner, kind, name, json!([]), body)
    }

    #[test]
    fn what_is_carried_is_sorted_by_player() {
        let table = Table::new();
        let mut empty = carrier(table.cas, "pc", "Borin", &[]);
        if let Some(EntityViewBodyDto::Statblock(stats)) = &mut empty.body {
            stats.coins = None;
        }
        let entities = [
            carrier(table.dm, "monster", "Goblin", &[("Scimitar", 1)]),
            carrier(table.bea, "pc", "Aria", &[("Rope", 1), ("Torch", 5)]),
            carrier(table.dm, "chest", "Party chest", &[("Tent", 1)]),
            empty,
        ];

        let groups = holders(&table.seen_by(table.dm), &entities);

        let names = groups.iter().map(|group| group.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["Bea", "Monsters and NPCs"]);
        let aria = &groups[0].holders[0];
        let items = aria.items.iter().map(|item| item.text.as_str());
        assert_eq!(items.collect::<Vec<_>>(), ["Rope", "Torch x5"]);
        assert_eq!(aria.coins, "3 SP, 12 GP");
        assert_eq!(chest(&entities).map(|chest| chest.id), Some(entities[2].id));
    }

    #[test]
    fn a_hidden_inventory_and_a_paper_hold_nothing() {
        let table = Table::new();
        let hidden = document(
            table.bea,
            "pc",
            "Aria",
            Value::Null,
            json!({ "type": "statblock", "exhaustion": 0, "inspiration": false }),
        );
        let note = document(
            table.bea,
            "note",
            "Plan",
            Value::Null,
            json!({ "type": "note", "text": "Hide." }),
        );
        assert_eq!(holder(&hidden), None);
        assert_eq!(holder(&note), None);
    }

    #[test]
    fn a_paper_says_whose_it_is_and_who_reads_it() {
        let table = Table::new();
        let body = json!({ "type": "note", "text": "Meet at dawn." });
        let read_by = |player: PlayerId| json!([{ "player": player, "level": "read" }]);
        let private = document(table.bea, "note", "Plan", json!([]), body.clone());
        let shared = document(table.bea, "note", "Plan", read_by(table.cas), body.clone());
        let received = document(table.bea, "note", "Plan", Value::Null, body);

        let bea = table.seen_by(table.bea);
        assert_eq!(access(&bea, &private), "Note, private");
        assert_eq!(access(&bea, &shared), "Note, shared with Cas");
        assert_eq!(
            access(&table.seen_by(table.dm), &shared),
            "Note from Bea, shared with Cas"
        );
        assert_eq!(
            access(&table.seen_by(table.cas), &received),
            "Note from Bea, shared with you"
        );
    }

    #[test]
    fn writing_can_be_copied_and_an_item_cannot() {
        let table = Table::new();
        let letter = document(
            table.dm,
            "handout",
            "Letter",
            Value::Null,
            json!({ "type": "handout", "content": { "type": "text", "text": "Come alone." } }),
        );
        let ring = document(
            table.dm,
            "handout",
            "Ring",
            Value::Null,
            json!({ "type": "handout", "content": {
                "type": "loot",
                "item": { "type": "inline", "name": "Ring", "description": "", "kind": "gear", "requires_attunement": false, "modifiers": [], "ext": {} },
                "qty": 2,
            } }),
        );

        assert_eq!(super::loot(&ring), Some("Ring x2".to_owned()));
        assert_eq!(super::loot(&letter), None);
        assert_eq!(origin(&table.seen_by(table.bea), &ring), "Item from Mira");
        assert_eq!(
            copyable(&letter, table.bea),
            Some(("Letter".to_owned(), "Come alone.".to_owned()))
        );
        assert_eq!(copyable(&letter, table.dm), None, "it is theirs already");
        assert_eq!(copyable(&ring, table.bea), None);
    }
}
