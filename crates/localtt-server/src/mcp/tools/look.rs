//! `look`: what the seat sees.

use localtt_core::types::{CampaignTime, EntityId, EntityKind, Health, PlayerId, Role};
use localtt_engine::authz::{
    CampaignView,
    EntityView,
    EntityViewBody,
    InitiativeView,
    RosterEntryView,
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    mcp::{Answer, Reply, Seat, Table, names::Names, tools::short::Short},
    protocol::{DerivedSheetDto, EntityViewDto, SheetViewDto},
};

/// What to look at.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Look {
    /// The name of a creature or paper from the overview. Leave it out for the
    /// overview.
    what: Option<String>,
    /// Whether to show everything about it, with where each number comes from.
    /// That is long, and for playing the short form is enough.
    #[serde(default)]
    full: bool,
}

/// The overview, or one creature or paper.
#[derive(Serialize)]
#[serde(untagged)]
enum Sight {
    Overview(Overview),
    Short(Box<Short>),
    Seen(Box<Seen>),
}

#[derive(Serialize)]
struct Overview {
    you: Option<Person>,
    time: String,
    people: Vec<Person>,
    #[serde(skip_serializing_if = "Option::is_none")]
    battle: Option<Battle>,
    things: Vec<Thing>,
}

#[derive(Clone, Serialize)]
struct Person {
    name: String,
    role: Role,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    agent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Serialize)]
struct Battle {
    round: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn: Option<String>,
    order: Vec<Fighter>,
}

/// Somebody in the order of a battle.
#[derive(Serialize)]
struct Fighter {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    health: Option<Health>,
}

#[derive(Serialize)]
struct Thing {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    kind: EntityKind,
    /// Whether the seat plays or keeps it.
    yours: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Serialize)]
struct Seen {
    entity: EntityViewDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    sheet: Option<DerivedSheetDto>,
}

#[tool_router(router = look_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Shows the table: who you are, who else is here, the time in the game, a
    /// battle if there is one, and the creatures and papers you know of, with
    /// "yours" on those you play. With a name it shows that one: the sheet of a
    /// creature in short, or the text of a paper.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn look(
        &self,
        seat: Seat,
        Parameters(Look { what, full }): Parameters<Look>,
    ) -> Reply<Sight> {
        let things = self.app.list_entities(seat.id).await?;
        let Some(what) = what else {
            let campaign = self.app.campaign(seat.id).await?;
            return Ok(Answer(Sight::Overview(overview(&seat, &campaign, things))));
        };
        let id = things_by_name(&things).find(&what)?;
        let entity = self.app.get_entity(seat.id, id).await?;
        let sheet = match self.app.sheet(seat.id, id).await {
            Ok(sheet) => Some(SheetViewDto::from(sheet).sheet),
            // A paper has no sheet, and that of a stranger's creature is closed.
            Err(AppError::Engine(_)) => None,
            Err(error) => return Err(error.into()),
        };
        if let (false, Some(EntityViewBody::Statblock(body))) = (full, &entity.body) {
            let yours = is_yours(&seat, &entity);
            let short = Short::of(&entity, body, sheet.as_ref(), yours);
            return Ok(Answer(Sight::Short(Box::new(short))));
        }
        Ok(Answer(Sight::Seen(Box::new(Seen {
            entity: entity.into(),
            sheet,
        }))))
    }
}

/// The people at the table by name.
pub(in crate::mcp) fn people_by_name(campaign: &CampaignView) -> Names<PlayerId> {
    let seats = campaign.roster.iter();
    Names::new(seats.map(|seat| (seat.id, Some(seat.display_name.clone()))))
}

/// Creatures and papers by name.
pub(in crate::mcp) fn things_by_name(things: &[EntityView]) -> Names<EntityId> {
    Names::new(things.iter().map(|thing| (thing.id, thing.name.clone())))
}

/// Whether the seat plays or keeps something. It can write on more than that,
/// such as the chest of the party.
fn is_yours(seat: &Seat, thing: &EntityView) -> bool {
    thing.writable && thing.owner == seat.id
}

fn overview(seat: &Seat, campaign: &CampaignView, things: Vec<EntityView>) -> Overview {
    let names = people_by_name(campaign);
    let person = |seat: &RosterEntryView| Person {
        name: seat.display_name.clone(),
        role: seat.role,
        agent: seat.agent,
        id: names.id_if_needed(seat.id, Some(&seat.display_name)),
    };
    let known = things_by_name(&things);
    let things = things.into_iter().map(|thing| Thing {
        yours: is_yours(seat, &thing),
        id: known.id_if_needed(thing.id, thing.name.as_deref()),
        name: thing.name,
        kind: thing.kind,
    });
    let mut roster = campaign.roster.iter();
    Overview {
        you: roster.clone().find(|other| other.id == seat.id).map(person),
        time: clock(campaign.clock),
        people: roster.by_ref().map(person).collect(),
        battle: battle(&campaign.initiative),
        things: things.collect(),
    }
}

/// The time in the game, such as `Day 3, 14:20`.
pub(in crate::mcp) fn clock(time: CampaignTime) -> String {
    let now = time.time_of_day();
    let day = time.days_since_start();
    format!("Day {day}, {:02}:{:02}", now.hour, now.minute)
}

fn battle(order: &InitiativeView) -> Option<Battle> {
    let entries = order.entries.iter();
    let rows = entries.clone();
    let names = Names::new(rows.map(|entry| (entry.entity, Some(entry.name.clone()))));
    (!order.entries.is_empty()).then(|| Battle {
        round: order.round,
        turn: order.current.and_then(|entity| names.of(entity)),
        order: entries
            .filter_map(|entry| {
                Some(Fighter {
                    name: names.of(entry.entity)?,
                    health: entry.health,
                })
            })
            .collect(),
    })
}
