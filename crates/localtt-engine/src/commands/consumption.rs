//! Using things up (see `docs/engine.md` section 4.6): one item at a time, and
//! the food of a long rest.

use std::{fmt, iter};

use localtt_core::types::{
    CampaignTime,
    EntityId,
    EntityKind,
    FeedPayload,
    InventoryEntry,
    InventoryEntryId,
    ItemState,
    StatblockEntity,
    Status,
    StatusDuration,
    StatusKind,
};

use super::{CommandEnv, Transition, cap_feed, load_statblock, notes_of, stamped_with_feed};
use crate::{
    error::{ElementRef, EngineError},
    state::WorkingSet,
};

const HOUR: i64 = 3600;

/// The `UseItem` command: takes one of an entry, and removes the entry with the
/// last one. A torch, a candle or the oil of a lamp burns as a timed status.
pub(super) fn use_item_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    entry: InventoryEntryId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let inventory = &statblock.body.inventory;
    let Some(index) = inventory.iter().position(|stored| stored.id == entry) else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Item(entry)),
        });
    };
    if inventory[index].qty < 1 {
        return Err(EngineError::Malformed {
            reason: format!("no `{}` is left", inventory[index].known_name()),
        });
    }
    let light = Light::of(&inventory[index], inventory);
    let used = take_one(&mut statblock, index);
    let mut text = format!("{} uses {used}", statblock.name);
    if let Some(light) = light {
        let now = state.campaign().clock.now_s;
        text = format!("{text}, which burns for {}", light.time());
        statblock.body.statuses.push(light.status(now, env)?);
    }

    let now = env.now();
    let minted = notes_of(
        state,
        &statblock,
        now,
        iter::once(FeedPayload::Hint { text }),
    );
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, minted);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        Vec::new(),
    ))
}

/// The `CollectAmmunition` command: half of what was shot, rounded down, is
/// there again, the rest is lost.
pub(super) fn collect_ammunition_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    entry: InventoryEntryId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    let inventory = &mut statblock.body.inventory;
    let Some(index) = inventory.iter().position(|stored| stored.id == entry) else {
        return Err(EngineError::NotFound {
            entity,
            element: Some(ElementRef::Item(entry)),
        });
    };
    let stored = &mut inventory[index];
    let name = stored.known_name().to_owned();
    if stored.shot < 1 {
        return Err(EngineError::Malformed {
            reason: format!("no `{name}` was shot"),
        });
    }
    let (shot, found) = (stored.shot, stored.shot / 2);
    stored.shot = 0;
    stored.qty = stored.qty.saturating_add(found);
    if stored.qty < 1 {
        inventory.remove(index);
    }
    let text = format!("{} finds {found} of {shot} shot: {name}", statblock.name);
    let now = env.now();
    let minted = notes_of(
        state,
        &statblock,
        now,
        iter::once(FeedPayload::Hint { text }),
    );
    let (feed_appends, feed_keep_from) = cap_feed(state.campaign().settings.feed_capacity, minted);
    Ok(stamped_with_feed(
        statblock,
        now,
        feed_appends,
        feed_keep_from,
        Vec::new(),
    ))
}

/// One of an entry that is gone now.
pub(super) struct Taken {
    /// What it was.
    pub(super) name: String,
    /// How many are left.
    left: i32,
}

impl fmt::Display for Taken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, left } = self;
        if *left < 1 {
            write!(f, "{name} (the last one)")
        } else {
            write!(f, "{name} ({left} left)")
        }
    }
}

/// Takes one of the entry at `index`, and removes the entry with the last one,
/// unless some of it can still be collected.
pub(super) fn take_one(statblock: &mut StatblockEntity, index: usize) -> Taken {
    let inventory = &mut statblock.body.inventory;
    let name = inventory[index].known_name().to_owned();
    inventory[index].qty -= 1;
    let left = inventory[index].qty;
    if left < 1 && inventory[index].shot < 1 {
        inventory.remove(index);
    }
    Taken { name, left }
}

/// What a character had to eat on a long rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Meal {
    /// One ration; the text says which, and how many are left.
    Ration(String),
    /// There was none.
    Nothing,
}

impl Meal {
    /// The line for the feed. It is written before the rest changes `eater`.
    pub(super) fn text(&self, eater: &StatblockEntity) -> String {
        let name = &eater.name;
        match self {
            Self::Ration(eaten) => format!("{name} eats {eaten}"),
            Self::Nothing if eater.body.exhaustion > 0 => {
                format!("{name} has no rations to eat and stays exhausted")
            }
            Self::Nothing => format!("{name} has no rations to eat"),
        }
    }
}

/// Lets a character eat one ration. Nobody else needs to carry food.
pub(super) fn eat(statblock: &mut StatblockEntity) -> Option<Meal> {
    if statblock.kind() != EntityKind::Pc {
        return None;
    }
    let mut inventory = statblock.body.inventory.iter();
    let ration = inventory.position(|entry| {
        let mut words = words(entry);
        entry.qty > 0 && words.any(|word| word == "ration")
    });
    Some(match ration {
        Some(index) => Meal::Ration(take_one(statblock, index).to_string()),
        None => Meal::Nothing,
    })
}

/// Something that burns for a while.
struct Light {
    name: &'static str,
    hours: i64,
    text: &'static str,
}

impl Light {
    /// The light that using `entry` makes. Oil only burns with a lamp at hand,
    /// else it is thrown.
    fn of(entry: &InventoryEntry, inventory: &[InventoryEntry]) -> Option<Self> {
        let named: Vec<String> = words(entry).collect();
        let is = |name: &str| named == [name];
        let is_oil = named.iter().any(|word| word == "oil")
            && named
                .iter()
                .all(|word| ["oil", "lamp", "flask", "of"].contains(&word.as_str()));
        if is("torch") {
            return Some(Self {
                name: "Lit torch",
                hours: 1,
                text: "Bright light for 20 feet and dim light for 20 more.",
            });
        }
        if is("candle") {
            return Some(Self {
                name: "Lit candle",
                hours: 1,
                text: "Bright light for 5 feet and dim light for 5 more.",
            });
        }
        let is_lamp = |entry: &InventoryEntry| {
            let named: Vec<String> = words(entry).collect();
            entry.qty > 0
                && entry.state != ItemState::Stowed
                && named.iter().any(|word| word == "lamp" || word == "lantern")
                && !named.iter().any(|word| word == "oil")
        };
        (is_oil && inventory.iter().any(is_lamp)).then_some(Self {
            name: "Lit lamp",
            hours: 6,
            text: "How far it shines depends on the lamp.",
        })
    }

    fn time(&self) -> String {
        if self.hours == 1 {
            "1 hour".to_owned()
        } else {
            format!("{} hours", self.hours)
        }
    }

    fn status(&self, now: CampaignTime, env: &mut dyn CommandEnv) -> Result<Status, EngineError> {
        let end = now.seconds().checked_add(self.hours * HOUR);
        let expires_at = end.map(CampaignTime::from_seconds).ok_or_else(|| {
            let reason = "the light burns longer than the campaign time goes".to_owned();
            EngineError::Malformed { reason }
        })?;
        Ok(Status {
            id: env.new_id(),
            kind: StatusKind::Effect,
            name: self.name.to_owned(),
            reference: None,
            text: Some(self.text.to_owned()),
            started_at: now,
            duration: StatusDuration::Timed { expires_at },
            source: None,
            modifiers: Vec::new(),
        })
    }
}

/// The words of what the players call an item, in lower case and in the singular.
fn words(entry: &InventoryEntry) -> impl Iterator<Item = String> + '_ {
    entry
        .known_name()
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = word.to_lowercase();
            match word.as_str() {
                "torches" => "torch".to_owned(),
                _ => word.strip_suffix('s').unwrap_or(&word).to_owned(),
            }
        })
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{Abilities, ItemKind, PlayerId},
    };

    use super::*;

    /// A character with the items, one of each unless said otherwise.
    fn carrying(kind: EntityKind, items: &[(&str, i32)]) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(8, 8);
        for (name, _) in items {
            builder.item_inline(*name, ItemKind::Gear, ItemState::Carried, false, false);
        }
        let mut statblock = builder
            .build_entity(kind, EntityId::new(), "Ada", PlayerId::new())
            .expect("a valid character");
        for (entry, (_, qty)) in statblock.body.inventory.iter_mut().zip(items) {
            entry.qty = *qty;
        }
        statblock
    }

    fn light_of(items: &[(&str, i32)]) -> Option<(&'static str, i64)> {
        let inventory = carrying(EntityKind::Pc, items).body.inventory;
        Light::of(&inventory[0], &inventory).map(|light| (light.name, light.hours))
    }

    #[test]
    fn only_what_burns_makes_light() {
        assert_eq!(light_of(&[("Torches", 3)]), Some(("Lit torch", 1)));
        assert_eq!(light_of(&[("Candle", 1)]), Some(("Lit candle", 1)));
        assert_eq!(light_of(&[("Candle of Invocation", 1)]), None);
        assert_eq!(light_of(&[("Rope", 1)]), None);
        let oil = "Lamp Oil (flask)";
        assert_eq!(light_of(&[(oil, 1)]), None, "without a lamp it is thrown");
        let lantern = ("Lantern, Hooded", 1);
        assert_eq!(light_of(&[(oil, 1), lantern]), Some(("Lit lamp", 6)));
        assert_eq!(light_of(&[("Oil of Sharpness", 1), lantern]), None);
    }

    #[test]
    fn a_character_eats_one_ration_or_has_none() {
        let mut ada = carrying(EntityKind::Pc, &[("Rope", 1), ("Rations (1 day)", 2)]);

        let meals = [eat(&mut ada), eat(&mut ada), eat(&mut ada)];

        let said = meals.map(|meal| meal.map(|meal| meal.text(&ada)));
        assert_eq!(
            said,
            [
                Some("Ada eats Rations (1 day) (1 left)".to_owned()),
                Some("Ada eats Rations (1 day) (the last one)".to_owned()),
                Some("Ada has no rations to eat".to_owned()),
            ]
        );
        ada.body.exhaustion = 1;
        assert_eq!(
            Meal::Nothing.text(&ada),
            "Ada has no rations to eat and stays exhausted"
        );
        assert_eq!(ada.body.inventory.len(), 1);
        assert_eq!(eat(&mut carrying(EntityKind::Npc, &[])), None);
    }
}
