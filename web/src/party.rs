//! Who sits at the table: creatures sorted by the player they belong to, and
//! who takes part in a rest or in travel.

use localtt_core::{
    tally::Tally,
    types::{EntityId, EntityKind, PlayerId, Role},
};
use localtt_protocol::{CampaignViewDto, EntityViewBodyDto, EntityViewDto};

use crate::{format, groups};

/// The creatures of one player, or those of the party without one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The player; absent for party members the DM looks after.
    pub player: Option<PlayerId>,
    /// The heading.
    pub name: String,
    /// The creatures, characters first.
    pub members: Vec<EntityId>,
}

/// Every creature of the campaign, sorted for the DM's overview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// One group per player in roster order, then the party members without one.
    pub party: Vec<Group>,
    /// The monsters and NPCs the DM runs.
    pub cast: Vec<EntityId>,
}

/// Where a kind stands in its group; `None` for what is no creature.
const fn rank(kind: EntityKind) -> Option<u8> {
    match kind {
        EntityKind::Pc => Some(0),
        EntityKind::Companion => Some(1),
        EntityKind::Familiar => Some(2),
        EntityKind::Summon => Some(3),
        EntityKind::Npc => Some(4),
        EntityKind::Monster => Some(5),
        EntityKind::Chest | EntityKind::Note | EntityKind::Handout => None,
    }
}

/// Sorts the creatures by the player they belong to.
///
/// Whatever a player owns is theirs, a tamed monster too. A player without a
/// creature still gets a group, so an empty seat shows.
#[must_use]
pub fn table(campaign: &CampaignViewDto, entities: &[EntityViewDto]) -> Table {
    let mut creatures = entities
        .iter()
        .filter_map(|entity| Some((rank(entity.kind)?, entity)))
        .collect::<Vec<_>>();
    creatures.sort_by_key(|(rank, _)| *rank);
    let ids = |keep: &dyn Fn(&EntityViewDto) -> bool| {
        creatures
            .iter()
            .filter(|(_, entity)| keep(entity))
            .map(|(_, entity)| entity.id)
            .collect::<Vec<_>>()
    };
    let seats = campaign
        .roster
        .iter()
        .filter(|seat| seat.role == Role::Player);
    let has_player = |entity: &EntityViewDto| seats.clone().any(|seat| seat.id == entity.owner);
    let is_cast =
        |entity: &EntityViewDto| matches!(entity.kind, EntityKind::Npc | EntityKind::Monster);

    let mut party = seats
        .clone()
        .map(|seat| Group {
            player: Some(seat.id),
            name: seat.display_name.clone(),
            members: ids(&|entity| entity.owner == seat.id),
        })
        .collect::<Vec<_>>();
    let unclaimed = ids(&|entity| !has_player(entity) && !is_cast(entity));
    if !unclaimed.is_empty() {
        party.push(Group {
            player: None,
            name: "Without a player".to_owned(),
            members: unclaimed,
        });
    }
    Table {
        party,
        cast: ids(&|entity| !has_player(entity) && is_cast(entity)),
    }
}

/// One creature that could take a rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rester {
    /// The creature.
    pub id: EntityId,
    /// Its name.
    pub name: String,
    /// Whether it rests unless the DM says otherwise. Someone without hit
    /// points gets nothing from a rest, and a dead goblin should stay dead.
    pub able: bool,
    /// Hours travelled since the last long rest.
    pub travelled: u32,
}

/// Everyone who could rest, in the order of the overview. Time does not pass for
/// a paused group.
#[must_use]
pub fn resters(campaign: &CampaignViewDto, entities: &[EntityViewDto]) -> Vec<Rester> {
    let Table { party, cast } = table(campaign, entities);
    party
        .into_iter()
        .flat_map(|group| group.members)
        .chain(cast)
        .filter(|id| groups::paused_with(campaign, *id).is_none())
        .filter_map(|id| {
            let entity = entities.iter().find(|entity| entity.id == id)?;
            let Some(EntityViewBodyDto::Statblock(stats)) = &entity.body else {
                return None;
            };
            Some(Rester {
                id,
                name: format::entity_name(entity),
                able: stats.hp.is_some_and(|hp| hp.current > 0),
                travelled: stats
                    .statuses
                    .as_deref()
                    .map_or(0, |statuses| Tally::Travelled.of(statuses)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn campaign(seats: &[(PlayerId, &str, &str)]) -> CampaignViewDto {
        let roster = seats
            .iter()
            .map(|(id, name, role)| {
                serde_json::json!({ "id": id, "display_name": name, "role": role })
            })
            .collect::<Vec<_>>();
        serde_json::from_value(serde_json::json!({
            "viewer": seats[0].0,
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

    fn creature(owner: PlayerId, kind: &str, name: &str, hp: i32) -> EntityViewDto {
        serde_json::from_value(serde_json::json!({
            "id": EntityId::new(),
            "kind": kind,
            "owner": owner,
            "parent": null,
            "rev": 1,
            "writable": true,
            "hidden": [],
            "name": name,
            "body": {
                "type": "statblock",
                "exhaustion": 0,
                "inspiration": false,
                "hp": { "max": 10, "current": hp, "temp": 0 },
            },
        }))
        .expect("the view parses")
    }

    #[test]
    fn creatures_are_sorted_by_player_and_characters_come_first() {
        let (dm, bea, cas) = (PlayerId::new(), PlayerId::new(), PlayerId::new());
        let campaign = campaign(&[
            (dm, "DM", "dm"),
            (bea, "Bea", "player"),
            (cas, "Cas", "player"),
        ]);
        let wolf = creature(bea, "monster", "Tamed wolf", 5);
        let owl = creature(bea, "familiar", "Owl", 1);
        let aria = creature(bea, "pc", "Aria", 9);
        let borin = creature(dm, "pc", "Borin", 9);
        let goblin = creature(dm, "monster", "Goblin", 7);
        let entities = [
            wolf.clone(),
            owl.clone(),
            goblin.clone(),
            aria.clone(),
            borin.clone(),
        ];

        let table = table(&campaign, &entities);

        let party = table
            .party
            .iter()
            .map(|group| (group.name.as_str(), group.members.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            party,
            [
                ("Bea", vec![aria.id, owl.id, wolf.id]),
                ("Cas", Vec::new()),
                ("Without a player", vec![borin.id]),
            ]
        );
        assert_eq!(table.cast, [goblin.id]);
    }

    #[test]
    fn papers_and_a_missing_group_stay_out() {
        let dm = PlayerId::new();
        let campaign = campaign(&[(dm, "DM", "dm")]);
        let mut letter = creature(dm, "handout", "Letter", 1);
        letter.body = None;

        assert_eq!(table(&campaign, &[letter]), Table::default());
    }

    #[test]
    fn whoever_is_down_does_not_rest_by_default() {
        let dm = PlayerId::new();
        let campaign = campaign(&[(dm, "DM", "dm")]);
        let entities = [
            creature(dm, "monster", "Goblin", 0),
            creature(dm, "pc", "Aria", 1),
        ];

        let resters = resters(&campaign, &entities)
            .into_iter()
            .map(|rester| (rester.name, rester.able))
            .collect::<Vec<_>>();

        assert_eq!(
            resters,
            [("Aria".to_owned(), true), ("Goblin".to_owned(), false)]
        );
    }

    #[test]
    fn the_hours_travelled_come_from_the_sheet() {
        let dm = PlayerId::new();
        let campaign = campaign(&[(dm, "DM", "dm")]);
        let mut walker = creature(dm, "pc", "Aria", 1);
        let Some(EntityViewBodyDto::Statblock(stats)) = &mut walker.body else {
            panic!("a character is a statblock");
        };
        stats.statuses = serde_json::from_value(serde_json::json!([{
            "id": EntityId::new(),
            "kind": "effect",
            "name": Tally::Travelled.name(6),
            "started_at": 0,
            "duration": { "type": "until_rest", "rest": "long" },
            "modifiers": [],
        }]))
        .expect("the status parses");

        let entities = [walker, creature(dm, "pc", "Borin", 1)];
        let hours = resters(&campaign, &entities).into_iter();
        let mut hours: Vec<_> = hours.map(|rester| rester.travelled).collect();
        hours.sort_unstable();

        assert_eq!(hours, [0, 6]);
    }
}
