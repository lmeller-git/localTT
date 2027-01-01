//! `give`: items and coins for somebody else, or out of the party chest.

use std::{collections::BTreeMap, fmt};

use localtt_core::types::{Coins, EntityId, EntityKind, InventoryEntry, PlayerId, Role};
use localtt_engine::{
    authz::{CampaignView, EntityView},
    commands::{Command, ItemMove},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use super::look::things_by_name;
use crate::mcp::{
    Answer,
    Mistake,
    Reply,
    Seat,
    Table,
    acting::{Done, is_chest, plays, sheet_of},
    names::Names,
};

/// What goes to whom.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Give {
    /// Who gets it: a player, a player's character or the party chest, by name.
    /// To take something out of the chest, name yourself.
    to: String,
    /// What the inventory calls the item. Leave it out to give coins.
    item: Option<String>,
    /// How many of the item; 1 if you leave it out.
    quantity: Option<i32>,
    /// Coins to give instead of an item, such as {"gp": 5}.
    coins: Option<Purse>,
    /// Which of your creatures gives it, or the party chest. Leave it out if you
    /// play only one.
    from: Option<String>,
}

/// Coins of each sort.
#[derive(Clone, Copy, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(inline)]
struct Purse {
    cp: i32,
    sp: i32,
    ep: i32,
    gp: i32,
    pp: i32,
}

impl From<Purse> for Coins {
    #[inline]
    fn from(Purse { cp, sp, ep, gp, pp }: Purse) -> Self {
        Self { cp, sp, ep, gp, pp }
    }
}

/// Who can get something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Receiver {
    Player(PlayerId),
    Sheet(EntityId),
}

impl fmt::Display for Receiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player(id) => id.fmt(f),
            Self::Sheet(id) => id.fmt(f),
        }
    }
}

#[tool_router(router = give_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Gives an item or coins of your creature to another player or into the
    /// party chest, or takes something out of the chest. A player gets it on the
    /// sheet of their character. It happens at once, so agree on it first. To pay
    /// somebody the DM plays, tell the DM in the chat.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn give(&self, seat: Seat, Parameters(gift): Parameters<Give>) -> Reply<Done> {
        let things = self.things(&seat).await?;
        let campaign = self.app.campaign(seat.id).await?;
        let source = match &gift.from {
            Some(from) => {
                let givers = things
                    .values()
                    .filter(|it| is_chest(it) || plays(&seat, it));
                let givers: Vec<_> = givers.cloned().collect();
                let id = things_by_name(&givers).find(from)?;
                let giver = givers.into_iter().find(|it| it.id == id);
                giver.ok_or_else(|| Mistake("That creature is gone.".to_owned()))?
            }
            None => self.creature(&seat, None).await?,
        };
        let receivers = receivers(&seat, &campaign, &things, source.id);
        let to = receivers.find(&gift.to)?;
        let name = receivers.of(to).unwrap_or_default();
        let (recipient, destination) = match to {
            Receiver::Player(id) => (id, None),
            Receiver::Sheet(id) => {
                let sheet = things.get(&id);
                let sheet = sheet.ok_or_else(|| Mistake("That sheet is gone.".to_owned()))?;
                // Only the DM picks one of several sheets of a player.
                let exact = seat.role == Role::Dm || is_chest(sheet);
                (sheet.owner, exact.then_some(id))
            }
        };
        let (what, command) = match (&gift.item, gift.coins) {
            (Some(item), None) => {
                let (entry, qty) = line(&source, item, gift.quantity.unwrap_or(1))?;
                let command = Command::TransferItems {
                    source: source.id,
                    moves: vec![ItemMove {
                        entry: entry.id,
                        qty,
                    }],
                    recipient,
                    destination,
                    expected_source_rev: None,
                    expected_destination_rev: None,
                };
                (format!("{qty} x {}", entry.known_name()), command)
            }
            (None, Some(coins)) => {
                let command = Command::TransferCoins {
                    source: source.id,
                    amount: coins.into(),
                    recipient,
                    destination,
                    expected_source_rev: None,
                    expected_destination_rev: None,
                };
                ("The coins".to_owned(), command)
            }
            _ => {
                return Err(Mistake(
                    "Name an item or coins, and only one of them at a time.".to_owned(),
                ));
            }
        };
        let mut done = self.act(&seat, command).await?.done;
        done.notes.insert(0, format!("{what} went to {name}."));
        Ok(Answer(done))
    }
}

/// Who can get something from `source`: players, their characters that the seat
/// knows, and the chest. The DM can give to every sheet.
fn receivers(
    seat: &Seat,
    campaign: &CampaignView,
    things: &BTreeMap<EntityId, EntityView>,
    source: EntityId,
) -> Names<Receiver> {
    let is_dm = seat.role == Role::Dm;
    let players = campaign
        .roster
        .iter()
        .filter(|other| other.role == Role::Player);
    let seats: Vec<_> = players.collect();
    let sheets = things.values().filter(|it| {
        let character = it.kind == EntityKind::Pc && seats.iter().any(|other| other.id == it.owner);
        it.id != source && (is_chest(it) || character || (is_dm && it.kind.is_creature()))
    });
    let sheets = sheets.map(|it| (Receiver::Sheet(it.id), it.name.clone()));
    let seats = seats.iter().map(|other| {
        let name = other.display_name.clone();
        (Receiver::Player(other.id), Some(name))
    });
    Names::new(seats.chain(sheets))
}

/// The inventory line called `item`, if it has `qty` of it.
fn line<'a>(
    source: &'a EntityView,
    item: &str,
    qty: i32,
) -> Result<(&'a InventoryEntry, i32), Mistake> {
    let inventory = sheet_of(source)?.inventory.as_deref().unwrap_or_default();
    let names = inventory
        .iter()
        .map(|entry| (entry.id, Some(entry.known_name().to_owned())));
    let id = Names::new(names).find(item)?;
    let entry = inventory.iter().find(|entry| entry.id == id);
    let entry = entry.ok_or_else(|| Mistake("That item is gone.".to_owned()))?;
    if qty < 1 || qty > entry.qty {
        return Err(Mistake(format!(
            "There are {} of {}, so give from 1 to {}.",
            entry.qty,
            entry.known_name(),
            entry.qty
        )));
    }
    Ok((entry, qty))
}
