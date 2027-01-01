//! What the tools that act have in common: whose creature it is, and what the
//! agent is told afterwards.

use std::collections::BTreeMap;

use localtt_core::types::{EntityId, EntityKind, FeedPayload};
use localtt_engine::{
    authz::{EntityView, EntityViewBody, FeedEntryView, StatblockView},
    commands::Command,
};
use serde::Serialize;

use super::{
    Mistake,
    Seat,
    Table,
    news::{changes, log_line},
    tools::things_by_name,
};

/// What a tool did.
#[derive(Debug, Default, Serialize)]
pub(super) struct Done {
    /// The rolls that were made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) rolled: Vec<String>,
    /// What is different now for the creatures of the seat.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) changed: Vec<String>,
    /// What the table reads about it, and what the rules say against it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) notes: Vec<String>,
}

/// What a command left behind.
pub(super) struct Acted {
    pub(super) done: Done,
    pub(super) feed: Vec<FeedEntryView>,
}

impl Table {
    /// Runs a command and tells what it changed.
    pub(super) async fn act(&self, seat: &Seat, command: Command) -> Result<Acted, Mistake> {
        let before = self.things(seat).await?;
        let outcome = self.app.execute(seat.id, command).await?;
        self.memory.has_done(seat, &outcome.feed);
        let after = self.things(seat).await?;
        let (rolls, others): (Vec<_>, Vec<_>) = outcome
            .feed
            .iter()
            .partition(|entry| matches!(entry.payload, FeedPayload::Roll { .. }));
        Ok(Acted {
            done: Done {
                rolled: lines(&rolls, &after).collect(),
                changed: changes(seat.id, &before, &after),
                notes: lines(&others, &after)
                    .chain(
                        outcome
                            .executed
                            .warnings
                            .into_iter()
                            .map(|said| said.message),
                    )
                    .collect(),
            },
            feed: outcome.feed,
        })
    }

    /// The creature that a seat acts with: the one called `named`, or the only
    /// one it plays.
    pub(super) async fn creature(
        &self,
        seat: &Seat,
        named: Option<&str>,
    ) -> Result<EntityView, Mistake> {
        let things = self.things(seat).await?;
        let mut own: Vec<_> = things.into_values().filter(|it| plays(seat, it)).collect();
        let names = things_by_name(&own);
        let id = match (named, &own[..]) {
            (Some(named), _) => names.find(named)?,
            (None, [only]) => only.id,
            (None, []) => return Err(Mistake("You play no creature.".to_owned())),
            (None, _) => {
                let known: Vec<_> = own.iter().filter_map(|it| names.of(it.id)).collect();
                return Err(Mistake(format!(
                    "Say which of your creatures you mean: {}.",
                    known.join(", ")
                )));
            }
        };
        let index = own.iter().position(|it| it.id == id);
        let index = index.ok_or_else(|| Mistake("That creature is gone.".to_owned()))?;
        Ok(own.swap_remove(index))
    }
}

/// Whether the seat rolls for a creature.
pub(super) fn plays(seat: &Seat, thing: &EntityView) -> bool {
    thing.kind.is_creature() && thing.owner == seat.id && thing.writable
}

/// The sheet of a creature or a chest.
pub(super) fn sheet_of(thing: &EntityView) -> Result<&StatblockView, Mistake> {
    match &thing.body {
        Some(EntityViewBody::Statblock(sheet)) => Ok(sheet),
        Some(EntityViewBody::Note(_) | EntityViewBody::Handout(_)) | None => {
            Err(Mistake("You cannot see what it has.".to_owned()))
        }
    }
}

/// Whether others can put things into it.
pub(super) fn is_chest(thing: &EntityView) -> bool {
    thing.kind == EntityKind::Chest
}

fn lines(
    feed: &[&FeedEntryView],
    things: &BTreeMap<EntityId, EntityView>,
) -> impl Iterator<Item = String> {
    feed.iter().map(|entry| {
        let about = entry.entity.and_then(|id| things.get(&id));
        log_line(entry, Some("You"), about.and_then(|it| it.name.as_deref()))
    })
}
