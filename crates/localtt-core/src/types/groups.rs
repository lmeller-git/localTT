//! A split party: groups that each have a clock and a battle of their own.
//!
//! One group is played at a time, and the campaign's clock and initiative are
//! its own. The others are paused and keep theirs until they are played again.

use std::{collections::BTreeSet, iter};

use serde::{Deserialize, Serialize};

use crate::types::{Campaign, CampaignTime, Clock, EntityId, GroupId, Initiative};

/// Some creatures that stay together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayGroup {
    /// Group id.
    pub id: GroupId,
    /// Display name.
    pub name: String,
    /// Who belongs to it. Nobody is in two groups.
    pub members: BTreeSet<EntityId>,
}

/// A group that is not played at the moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PausedGroup {
    /// Who it is.
    pub group: PlayGroup,
    /// The time it stopped at.
    pub clock: Clock,
    /// Its battle, stopped where it was.
    #[serde(default)]
    pub initiative: Initiative,
}

impl PausedGroup {
    /// Whether `entity` waits with this group: a member, or someone in its
    /// battle.
    #[must_use]
    #[inline]
    pub fn holds(&self, entity: EntityId) -> bool {
        let mut fighters = self.initiative.entries.iter();
        self.group.members.contains(&entity) || fighters.any(|entry| entry.entity == entity)
    }
}

/// How the party is split.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    /// The group that is played; the campaign has its clock and its battle.
    pub playing: PlayGroup,
    /// The others, at least one.
    pub paused: Vec<PausedGroup>,
}

impl Campaign {
    /// The paused group that `entity` waits with; `None` for everyone who
    /// follows the campaign clock.
    #[must_use]
    #[inline]
    pub fn paused_with(&self, entity: EntityId) -> Option<&PausedGroup> {
        let mut paused = self.split.iter().flat_map(|split| &split.paused);
        paused.find(|group| group.holds(entity))
    }

    /// The time it is for `entity`: that of its paused group, or else of the
    /// campaign.
    #[must_use]
    #[inline]
    pub fn time_of(&self, entity: EntityId) -> CampaignTime {
        self.paused_with(entity)
            .map_or(self.clock.now_s, |group| group.clock.now_s)
    }

    /// Every battle: the running one and those of the paused groups.
    #[inline]
    pub fn battles_mut(&mut self) -> impl Iterator<Item = &mut Initiative> {
        let paused = self.split.iter_mut().flat_map(|split| &mut split.paused);
        iter::once(&mut self.initiative).chain(paused.map(|group| &mut group.initiative))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        builders::CampaignBuilder,
        types::{InitiativeEntry, PlayerId, TurnUse},
    };

    fn at(seconds: i64) -> CampaignTime {
        CampaignTime::from_seconds(seconds)
    }

    fn group(name: &str, members: &[EntityId]) -> PlayGroup {
        PlayGroup {
            id: GroupId::new(),
            name: name.to_owned(),
            members: members.iter().copied().collect(),
        }
    }

    /// A campaign at 100 seconds whose scout and a goblin they fight wait at 40.
    fn split(party: EntityId, scout: EntityId, goblin: EntityId) -> Campaign {
        let mut campaign = CampaignBuilder::new("The Vault").build();
        campaign.clock.now_s = at(100);
        let fight = Initiative {
            entries: vec![InitiativeEntry {
                entity: goblin,
                name: "Goblin".to_owned(),
                owner: PlayerId::new(),
                value: 12,
                hidden: false,
                turn: TurnUse::default(),
            }],
            current: Some(goblin),
            round: 2,
        };
        campaign.split = Some(Split {
            playing: group("Party", &[party]),
            paused: vec![PausedGroup {
                group: group("Scouts", &[scout]),
                clock: Clock { now_s: at(40) },
                initiative: fight,
            }],
        });
        campaign
    }

    #[test]
    fn a_paused_group_keeps_its_time_and_its_foes() {
        let [party, scout, goblin, stranger] = [(); 4].map(|()| EntityId::new());

        let mut campaign = split(party, scout, goblin);

        let times = [party, scout, goblin, stranger].map(|entity| campaign.time_of(entity));
        assert_eq!(times, [at(100), at(40), at(40), at(100)]);
        assert!(campaign.paused_with(party).is_none());
        let rounds: Vec<_> = campaign.battles_mut().map(|battle| battle.round).collect();
        assert_eq!(rounds, [0, 2]);
    }

    #[test]
    fn a_split_round_trips_and_a_whole_party_writes_none() {
        let [party, scout, goblin] = [(); 3].map(|()| EntityId::new());
        let campaign = split(party, scout, goblin);

        let json = serde_json::to_value(&campaign).expect("it serializes");
        let read: Campaign = serde_json::from_value(json).expect("it parses");
        assert_eq!(read, campaign);

        let whole = CampaignBuilder::new("The Vault").build();
        let json = serde_json::to_value(&whole).expect("it serializes");
        assert!(json.get("split").is_none());
    }
}
