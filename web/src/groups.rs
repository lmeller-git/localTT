//! A split party: who waits with which group, and how far apart they are.

use localtt_core::types::{CampaignTime, EntityId, GroupId, SECONDS_PER_ROUND};
use localtt_protocol::{CampaignViewDto, CommandDto, GroupViewDto};

use crate::format;

/// The group that is played, while the party is split.
#[must_use]
pub fn playing(campaign: &CampaignViewDto) -> Option<&GroupViewDto> {
    campaign.groups.iter().find(|group| group.playing)
}

/// The groups that are not played at the moment.
pub fn paused(campaign: &CampaignViewDto) -> impl Iterator<Item = &GroupViewDto> {
    campaign.groups.iter().filter(|group| !group.playing)
}

/// The paused group that `entity` waits with.
#[must_use]
pub fn paused_with(campaign: &CampaignViewDto, entity: EntityId) -> Option<&GroupViewDto> {
    paused(campaign).find(|group| group.holds(entity))
}

/// The time it is for `entity`.
#[must_use]
pub fn time_of(campaign: &CampaignViewDto, entity: EntityId) -> CampaignTime {
    let running = playing(campaign).map_or(campaign.clock, |group| group.clock);
    paused_with(campaign, entity).map_or(running, |group| group.clock)
}

/// The viewer's own group when it is not the one that is played.
#[must_use]
pub fn waiting(campaign: &CampaignViewDto) -> Option<&GroupViewDto> {
    paused(campaign).find(|group| Some(group.id) == campaign.group)
}

/// The clock of the viewer's group, with its name while the party is split.
#[must_use]
pub fn clock_label(campaign: &CampaignViewDto) -> String {
    let clock = format::clock(campaign.clock);
    let own = campaign
        .groups
        .iter()
        .find(|group| Some(group.id) == campaign.group);
    match own {
        None => clock,
        Some(group) if group.playing => format!("{}: {clock}", group.name),
        Some(group) => format!("{}: {clock}, paused", group.name),
    }
}

/// What happens when a paused group meets the one that is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meeting {
    /// It is the same time for both.
    Now,
    /// The paused group is this many seconds behind and catches up.
    Follows(i64),
    /// The group that is played is this many seconds behind and catches up.
    Waits(i64),
    /// The paused group is behind and first has to fight for this many seconds.
    FightsThere(i64),
    /// The group that is played is behind and first has to fight for this many
    /// seconds.
    FightsHere(i64),
}

impl Meeting {
    /// Compares `group` with the one that is played.
    #[must_use]
    pub fn of(campaign: &CampaignViewDto, group: &GroupViewDto) -> Self {
        let here = campaign.clock.seconds();
        let ahead = group.clock.seconds().saturating_sub(here);
        let fights = |entries: usize| entries > 0;
        let there = group
            .initiative
            .as_ref()
            .map_or(0, |battle| battle.entries.len());
        match ahead {
            0 => Self::Now,
            ..0 if fights(there) => Self::FightsThere(-ahead),
            ..0 => Self::Follows(-ahead),
            1.. if fights(campaign.initiative.entries.len()) => Self::FightsHere(ahead),
            1.. => Self::Waits(ahead),
        }
    }

    /// Whether they can meet now.
    #[must_use]
    pub const fn is_possible(self) -> bool {
        match self {
            Self::Now | Self::Follows(_) | Self::Waits(_) => true,
            Self::FightsThere(_) | Self::FightsHere(_) => false,
        }
    }

    /// How far the paused group is from the one that is played, and what that
    /// means for a meeting.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Now => "It is the same time for them.".to_owned(),
            Self::Follows(gap) => {
                format!("{} behind. They catch up when you meet.", span(gap))
            }
            Self::Waits(gap) => format!("{} ahead. You catch up when you meet.", span(gap)),
            Self::FightsThere(gap) => {
                format!("{} behind and in a battle. Play them first.", span(gap))
            }
            Self::FightsHere(gap) => format!("Arrive in {}.", span(gap)),
        }
    }
}

/// What the DM of a battle hears about a paused group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BattleNews {
    /// The paused group.
    pub group: GroupId,
    /// Its name.
    pub name: String,
    /// Where it is, seen from the battle that is played.
    pub text: String,
    /// Whether it can join the battle now.
    pub can_join: bool,
    /// Whether it is its turn: it is behind and fights, so both battles are
    /// even again once it has played.
    pub is_due: bool,
}

/// What to say about the paused groups while anybody fights.
#[must_use]
pub fn battle_news(campaign: &CampaignViewDto) -> Vec<BattleNews> {
    let is_battle = |entries: usize| entries > 0;
    let here = is_battle(campaign.initiative.entries.len());
    paused(campaign)
        .filter_map(|group| {
            let battle = group.initiative.as_ref();
            let there = battle.is_some_and(|battle| is_battle(battle.entries.len()));
            (here || there).then(|| {
                let meeting = Meeting::of(campaign, group);
                BattleNews {
                    group: group.id,
                    name: group.name.clone(),
                    text: news_text(&group.name, meeting, there),
                    can_join: meeting.is_possible(),
                    is_due: matches!(meeting, Meeting::FightsThere(_)),
                }
            })
        })
        .collect()
}

fn news_text(name: &str, meeting: Meeting, fights: bool) -> String {
    let battle = if fights { ", in another battle" } else { "" };
    match meeting {
        Meeting::Now if fights => format!("{name}: at the same time, in another battle."),
        Meeting::Now => format!("{name}: can join now."),
        Meeting::Follows(gap) => format!("{name}: {} behind.", span(gap)),
        Meeting::Waits(gap) => format!("{name}: {} ahead{battle}.", span(gap)),
        Meeting::FightsThere(gap) => format!("{name}: {} behind{battle}.", span(gap)),
        Meeting::FightsHere(gap) if fights => {
            format!("{name}: {} ahead, in another battle.", span(gap))
        }
        Meeting::FightsHere(gap) => format!("{name}: can join in {}.", span(gap)),
    }
}

/// A length of time in the unit people would use.
#[must_use]
pub fn span(seconds: i64) -> String {
    let (unit, name) = match seconds {
        ..=600 => (SECONDS_PER_ROUND, "round"),
        601..=7_200 => (60, "minute"),
        7_201..=172_800 => (3_600, "hour"),
        172_801.. => (86_400, "day"),
    };
    let count = seconds.saturating_add(unit - 1) / unit;
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {name}{plural}")
}

/// Splits `members` off as the group `name`.
///
/// # Errors
///
/// A display message without a name or members.
pub fn split_command(name: &str, members: Vec<EntityId>) -> Result<CommandDto, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("give the group a name".to_owned());
    }
    if members.is_empty() {
        return Err("pick who splits off".to_owned());
    }
    Ok(CommandDto::SplitParty {
        name: name.to_owned(),
        members,
    })
}

/// Plays another group.
#[must_use]
pub const fn switch_command(group: GroupId) -> CommandDto {
    CommandDto::SwitchGroup { group }
}

/// Lets a paused group join the one that is played.
#[must_use]
pub const fn meet_command(group: GroupId) -> CommandDto {
    CommandDto::MeetGroup { group }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::PlayerId;

    use super::*;

    /// The party at 60 seconds, and the scouts with `scout` at `clock`. The
    /// battles have as many fighters as `fighters` says, first the party's.
    fn split(scout: EntityId, clock: i64, fighters: [usize; 2]) -> CampaignViewDto {
        let order = |count: usize| {
            let entry = |_| {
                serde_json::json!({
                    "entity": EntityId::new(),
                    "name": "Goblin",
                    "owner": PlayerId::new(),
                    "value": 9,
                })
            };
            let entries: Vec<_> = (0..count).map(entry).collect();
            serde_json::json!({ "entries": entries, "round": 1 })
        };
        let [party, scouts] = [(); 2].map(|()| GroupId::new());
        serde_json::from_value(serde_json::json!({
            "viewer": PlayerId::new(),
            "id": EntityId::new(),
            "name": "The Vault",
            "default_ruleset": "5e-2014",
            "clock": 60,
            "settings": {
                "player_roll_audience_default": "roller_and_dm",
                "feed_capacity": 100,
                "dawn_hour": 6,
            },
            "initiative": order(fighters[0]),
            "roster": [],
            "group": party,
            "groups": [
                { "id": party, "name": "Party", "members": [], "clock": 60, "playing": true },
                {
                    "id": scouts,
                    "name": "Scouts",
                    "members": [scout],
                    "clock": clock,
                    "playing": false,
                    "initiative": order(fighters[1]),
                },
            ],
        }))
        .expect("the view parses")
    }

    fn meeting(clock: i64, fighters: [usize; 2]) -> Meeting {
        let campaign = split(EntityId::new(), clock, fighters);
        Meeting::of(&campaign, &campaign.groups[1])
    }

    #[test]
    fn everyone_has_the_time_of_their_group() {
        let scout = EntityId::new();
        let campaign = split(scout, 12, [0, 1]);
        let goblin = campaign.groups[1]
            .initiative
            .as_ref()
            .expect("a battle")
            .entries[0]
            .entity;

        let times = [scout, goblin, EntityId::new()].map(|id| time_of(&campaign, id).seconds());

        assert_eq!(times, [12, 12, 60]);
        assert_eq!(
            playing(&campaign).map(|group| group.name.as_str()),
            Some("Party")
        );
        let waits = paused_with(&campaign, scout).map(|group| group.name.as_str());
        assert_eq!(waits, Some("Scouts"));
    }

    #[test]
    fn the_clock_names_the_group_and_says_when_it_waits() {
        let mut campaign = split(EntityId::new(), 12, [0, 0]);
        assert_eq!(clock_label(&campaign), "Party: Day 0 00:01:00");
        assert!(waiting(&campaign).is_none());

        campaign.group = Some(campaign.groups[1].id);
        campaign.clock = campaign.groups[1].clock;
        assert_eq!(clock_label(&campaign), "Scouts: Day 0 00:00:12, paused");
        assert!(waiting(&campaign).is_some());
        assert_eq!(time_of(&campaign, EntityId::new()).seconds(), 60);

        campaign.group = None;
        campaign.groups.clear();
        assert_eq!(clock_label(&campaign), "Day 0 00:00:12");
    }

    #[test]
    fn whoever_is_behind_catches_up_unless_they_fight() {
        assert_eq!(meeting(60, [1, 1]), Meeting::Now);
        assert_eq!(meeting(48, [1, 0]), Meeting::Follows(12));
        assert_eq!(meeting(48, [0, 1]), Meeting::FightsThere(12));
        assert_eq!(meeting(72, [0, 1]), Meeting::Waits(12));
        assert_eq!(meeting(72, [1, 0]), Meeting::FightsHere(12));

        assert!(Meeting::Follows(12).is_possible());
        assert!(!Meeting::FightsHere(12).is_possible());
        assert_eq!(Meeting::FightsHere(12).text(), "Arrive in 2 rounds.");
    }

    #[test]
    fn a_battle_tells_about_the_other_groups() {
        let news = |clock, fighters| {
            let campaign = split(EntityId::new(), clock, fighters);
            let mut news = battle_news(&campaign);
            news.pop().map(|it| (it.text, it.can_join, it.is_due))
        };
        let says = |text: &str, can_join, is_due| Some((text.to_owned(), can_join, is_due));

        assert_eq!(news(72, [0, 0]), None);
        for (clock, fighters, expected) in [
            (
                72,
                [1, 0],
                says("Scouts: can join in 2 rounds.", false, false),
            ),
            (60, [1, 0], says("Scouts: can join now.", true, false)),
            (54, [1, 0], says("Scouts: 1 round behind.", true, false)),
            (
                54,
                [1, 1],
                says("Scouts: 1 round behind, in another battle.", false, true),
            ),
            (
                60,
                [1, 1],
                says("Scouts: at the same time, in another battle.", true, false),
            ),
            (
                66,
                [1, 1],
                says("Scouts: 1 round ahead, in another battle.", false, false),
            ),
            (
                66,
                [0, 1],
                says("Scouts: 1 round ahead, in another battle.", true, false),
            ),
        ] {
            assert_eq!(news(clock, fighters), expected);
        }
    }

    #[test]
    fn a_span_uses_the_unit_that_people_would() {
        for (seconds, text) in [
            (6, "1 round"),
            (13, "3 rounds"),
            (900, "15 minutes"),
            (21_600, "6 hours"),
            (259_200, "3 days"),
        ] {
            assert_eq!(span(seconds), text);
        }
    }

    #[test]
    fn a_split_needs_a_name_and_somebody() {
        let scout = EntityId::new();
        assert!(split_command(" ", vec![scout]).is_err());
        assert!(split_command("Scouts", Vec::new()).is_err());
        assert_eq!(
            split_command(" Scouts ", vec![scout]),
            Ok(CommandDto::SplitParty {
                name: "Scouts".to_owned(),
                members: vec![scout],
            })
        );
    }
}
