//! Handing items and coins from one sheet to another.

use localtt_core::types::{EntityId, EntityKind, InventoryEntryId, PlayerId, Role};
use localtt_protocol::{
    CampaignViewDto,
    CommandDto,
    EntityViewBodyDto,
    EntityViewDto,
    ItemMoveDto,
};

use crate::{commands::parse_quantity, editing, format};

/// Someone who can receive what a sheet gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    /// The receiving player.
    pub player: PlayerId,
    /// The receiving sheet. Only the DM picks one; for anyone else it is the
    /// player's own character, which the giver may not even see.
    pub sheet: Option<EntityId>,
    /// The name to show.
    pub name: String,
}

impl Recipient {
    /// The value that names this recipient in a list.
    #[must_use]
    pub fn key(&self) -> String {
        self.sheet
            .map_or_else(|| self.player.to_string(), |sheet| sheet.to_string())
    }
}

/// Who can receive something from `source`: every other sheet for the DM,
/// characters first, and the players other than its owner for anyone else.
#[must_use]
pub fn recipients(
    campaign: &CampaignViewDto,
    entities: &[EntityViewDto],
    source: EntityId,
) -> Vec<Recipient> {
    let viewer = campaign.viewer;
    let is_dm = campaign
        .roster
        .iter()
        .any(|seat| seat.id == viewer && seat.role == Role::Dm);
    if is_dm {
        let mut sheets = entities
            .iter()
            .filter(|entity| {
                entity.id != source && matches!(entity.body, Some(EntityViewBodyDto::Statblock(_)))
            })
            .collect::<Vec<_>>();
        sheets.sort_by_key(|entity| entity.kind != EntityKind::Pc);
        return sheets
            .into_iter()
            .map(|entity| Recipient {
                player: entity.owner,
                sheet: Some(entity.id),
                name: format::entity_name(entity),
            })
            .collect();
    }
    let owner = entities
        .iter()
        .find(|entity| entity.id == source)
        .map(|entity| entity.owner);
    campaign
        .roster
        .iter()
        .filter(|seat| seat.role == Role::Player && Some(seat.id) != owner)
        .map(|seat| Recipient {
            player: seat.id,
            sheet: None,
            name: if seat.id == viewer {
                format!("{} (you)", seat.display_name)
            } else {
                seat.display_name.clone()
            },
        })
        .collect()
}

/// The recipient chosen by `key`; the only one needs no choice.
///
/// # Errors
///
/// A display message when nobody is chosen, or the choice is gone.
pub fn chosen<'a>(recipients: &'a [Recipient], key: &str) -> Result<&'a Recipient, String> {
    match recipients {
        [only] => Ok(only),
        _ => recipients
            .iter()
            .find(|recipient| recipient.key() == key)
            .ok_or_else(|| "pick who receives it".to_owned()),
    }
}

/// Builds the command that gives `qty` of one inventory line.
///
/// # Errors
///
/// A display message when the quantity is not a positive whole number.
pub fn give_item(
    source: EntityId,
    entry: InventoryEntryId,
    qty: &str,
    to: &Recipient,
) -> Result<CommandDto, String> {
    let qty = parse_quantity(qty)?;
    if qty == 0 {
        return Err("give at least one".to_owned());
    }
    Ok(CommandDto::TransferItems {
        source,
        moves: vec![ItemMoveDto { entry, qty }],
        recipient: to.player,
        destination: to.sheet,
        expected_source_rev: None,
        expected_destination_rev: None,
    })
}

/// Builds the command that gives coins, entered in [`editing::COINS`] order.
///
/// # Errors
///
/// A display message when an amount is not a whole number or all are empty.
pub fn give_coins(
    source: EntityId,
    coins: &[String; 5],
    to: &Recipient,
) -> Result<CommandDto, String> {
    let amount = editing::purse(coins)?;
    if amount == Default::default() {
        return Err("enter how many coins to give".to_owned());
    }
    Ok(CommandDto::TransferCoins {
        source,
        amount,
        recipient: to.player,
        destination: to.sheet,
        expected_source_rev: None,
        expected_destination_rev: None,
    })
}

#[cfg(test)]
mod tests {
    use localtt_core::types::Coins;

    use super::*;

    fn campaign(viewer: PlayerId, seats: &[(PlayerId, &str, &str)]) -> CampaignViewDto {
        let roster = seats
            .iter()
            .map(|(id, name, role)| {
                serde_json::json!({ "id": id, "display_name": name, "role": role })
            })
            .collect::<Vec<_>>();
        serde_json::from_value(serde_json::json!({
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
            "roster": roster,
        }))
        .expect("the campaign parses")
    }

    fn sheet(owner: PlayerId, kind: &str, name: &str) -> EntityViewDto {
        serde_json::from_value(serde_json::json!({
            "id": EntityId::new(),
            "kind": kind,
            "owner": owner,
            "parent": null,
            "rev": 1,
            "writable": true,
            "hidden": [],
            "name": name,
            "body": { "type": "statblock", "exhaustion": 0, "inspiration": false },
        }))
        .expect("the view parses")
    }

    fn names(recipients: &[Recipient]) -> Vec<&str> {
        recipients
            .iter()
            .map(|recipient| recipient.name.as_str())
            .collect()
    }

    #[test]
    fn the_dm_picks_a_sheet_and_a_player_picks_a_player() {
        let (dm, bea, cas) = (PlayerId::new(), PlayerId::new(), PlayerId::new());
        let seats = [
            (dm, "DM", "dm"),
            (bea, "Bea", "player"),
            (cas, "Cas", "player"),
        ];
        let chest = sheet(dm, "npc", "Chest");
        let aria = sheet(bea, "pc", "Aria");
        let entities = [chest.clone(), sheet(dm, "monster", "Goblin"), aria.clone()];

        let from_dm = recipients(&campaign(dm, &seats), &entities, chest.id);
        assert_eq!(names(&from_dm), ["Aria", "Goblin"]);
        assert_eq!((from_dm[0].player, from_dm[0].sheet), (bea, Some(aria.id)));

        let as_bea = campaign(bea, &seats);
        let from_own = recipients(&as_bea, &entities, aria.id);
        assert_eq!(names(&from_own), ["Cas"], "neither the DM nor the giver");
        assert_eq!(from_own[0].sheet, None);
        // A shared chest can be emptied into one's own bag.
        assert_eq!(
            names(&recipients(&as_bea, &entities, chest.id)),
            ["Bea (you)", "Cas"]
        );
    }

    #[test]
    fn a_choice_is_needed_only_between_several() {
        let to = |name: &str| Recipient {
            player: PlayerId::new(),
            sheet: None,
            name: name.to_owned(),
        };
        let both = [to("Bea"), to("Cas")];
        assert!(chosen(&both, "").is_err());
        assert_eq!(chosen(&both, &both[1].key()), Ok(&both[1]));
        assert_eq!(chosen(&both[..1], ""), Ok(&both[0]));
        assert!(chosen(&[], "").is_err());
    }

    #[test]
    fn gifts_need_an_amount() {
        let to = Recipient {
            player: PlayerId::new(),
            sheet: Some(EntityId::new()),
            name: "Aria".to_owned(),
        };
        let source = EntityId::new();
        let entry = InventoryEntryId::new();
        assert!(give_item(source, entry, "0", &to).is_err());
        assert!(give_item(source, entry, "-1", &to).is_err());
        assert!(matches!(
            give_item(source, entry, "2", &to),
            Ok(CommandDto::TransferItems { moves, destination, .. })
                if moves == [ItemMoveDto { entry, qty: 2 }] && destination == to.sheet
        ));

        let mut coins = <[String; 5]>::default();
        assert!(give_coins(source, &coins, &to).is_err());
        coins[3] = "5".to_owned();
        assert!(matches!(
            give_coins(source, &coins, &to),
            Ok(CommandDto::TransferCoins { amount, .. })
                if amount == Coins { gp: 5, ..Coins::default() }
        ));
        coins[0] = "-5".to_owned();
        assert!(give_coins(source, &coins, &to).is_err());
    }
}
