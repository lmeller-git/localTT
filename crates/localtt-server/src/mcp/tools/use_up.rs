//! `use`: takes one of something that a sheet counts.

use std::fmt;

use localtt_core::types::{InventoryEntryId, ResourceId, ResourceKind};
use localtt_engine::{
    authz::{EntityView, StatblockView},
    commands::Command,
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::mcp::{
    Answer,
    Mistake,
    Reply,
    Seat,
    Table,
    acting::{Done, sheet_of},
    names::Names,
};

/// What to use up.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Use {
    /// What the sheet calls it, such as "Potion of Healing", "Second Wind" or
    /// "hit die".
    what: String,
    /// How many uses, charges or points; 1 if you leave it out.
    amount: Option<i32>,
    /// Which of your creatures; leave it out if you play only one.
    creature: Option<String>,
}

/// Something that gets less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Supply {
    Item(InventoryEntryId),
    Uses(ResourceId),
    HitDie(ResourceId),
}

impl fmt::Display for Supply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Item(id) => id.fmt(f),
            Self::Uses(id) | Self::HitDie(id) => id.fmt(f),
        }
    }
}

#[tool_router(router = use_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Uses up an item, a feature, charges or a hit die of your creature. A hit
    /// die heals at once. Anything else is only counted down: read what it does
    /// with `read_entry` or `look`, and do that too, such as with `roll` and
    /// `change_hp` for a potion of healing. To cast a spell use `cast`.
    #[tool(
        name = "use",
        annotations(destructive_hint = false, open_world_hint = false)
    )]
    async fn use_up(
        &self,
        seat: Seat,
        Parameters(Use {
            what,
            amount,
            creature,
        }): Parameters<Use>,
    ) -> Reply<Done> {
        let creature = self.creature(&seat, creature.as_deref()).await?;
        let sheet = sheet_of(&creature)?;
        let supply = Names::new(supplies(sheet)).find(&what)?;
        let command = take(&creature, sheet, supply, amount.unwrap_or(1))?;
        let mut done = self.act(&seat, command).await?.done;
        if let Supply::Uses(_) = supply {
            done.notes
                .extend(self.what_is_left(&seat, creature.id).await?);
        }
        Ok(Answer(done))
    }
}

/// Everything that can be used up. A wand with charges is used by a charge.
fn supplies(sheet: &StatblockView) -> Vec<(Supply, Option<String>)> {
    let trackers = sheet.resources.iter().flatten();
    let mut known: Vec<_> = trackers
        .clone()
        .map(|tracker| {
            let supply = match tracker.kind {
                ResourceKind::HitDie { .. } => Supply::HitDie(tracker.id),
                _ => Supply::Uses(tracker.id),
            };
            (supply, tracker.name.clone())
        })
        .collect();
    let hit_dice = trackers.filter(|it| matches!(it.kind, ResourceKind::HitDie { .. }));
    known.extend(hit_dice.map(|it| (Supply::HitDie(it.id), "hit die".to_owned())));
    for feature in sheet.features.iter().flatten() {
        let uses = feature.resource_id.map(Supply::Uses);
        add(&mut known, uses, &feature.name);
    }
    for entry in sheet
        .inventory
        .iter()
        .flatten()
        .filter(|entry| entry.qty > 0)
    {
        add(&mut known, Some(Supply::Item(entry.id)), entry.known_name());
    }
    known
        .into_iter()
        .map(|(supply, name)| (supply, Some(name)))
        .collect()
}

/// Adds a supply, unless something else that is not an item has its name.
fn add(known: &mut Vec<(Supply, String)>, supply: Option<Supply>, name: &str) {
    let taken = known.iter().any(|(other, taken)| {
        !matches!(other, Supply::Item(_)) && taken.to_lowercase() == name.to_lowercase()
    });
    if !taken && let Some(supply) = supply {
        known.push((supply, name.to_owned()));
    }
}

fn take(
    creature: &EntityView,
    sheet: &StatblockView,
    supply: Supply,
    amount: i32,
) -> Result<Command, Mistake> {
    let entity = creature.id;
    let expected_rev = None;
    if amount < 1 {
        return Err(Mistake("Use at least one.".to_owned()));
    }
    if let Supply::Uses(id) | Supply::HitDie(id) = supply {
        let mut trackers = sheet.resources.iter().flatten();
        let left = trackers.find(|it| it.id == id).map_or(0, |it| it.current);
        if left < amount {
            return Err(Mistake(format!("Only {} left.", left.max(0))));
        }
    }
    match supply {
        Supply::Uses(resource) => Ok(Command::SpendResource {
            entity,
            resource,
            amount,
            expected_rev,
        }),
        Supply::Item(_) | Supply::HitDie(_) if amount > 1 => {
            Err(Mistake("Use them one at a time.".to_owned()))
        }
        Supply::Item(entry) => Ok(Command::UseItem {
            entity,
            entry,
            expected_rev,
        }),
        Supply::HitDie(resource) => Ok(Command::SpendHitDie {
            entity,
            resource,
            expected_rev,
            roll: None,
        }),
    }
}
