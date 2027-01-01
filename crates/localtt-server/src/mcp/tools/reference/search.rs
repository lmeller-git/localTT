//! `search_ref`: finds entries of the reference.

use localtt_core::types::{RefId, Role};
use localtt_engine::content::{CatalogEntry, ContentKind};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::filters::Filters;
use crate::{
    app::ContentQuery,
    mcp::{Answer, Reply, Seat, Table},
    protocol::EntryFactsDto,
};

/// How many entries one answer has when the agent does not say.
const DEFAULT_BROWSED_ENTRIES: usize = 20;

/// The most entries that one answer has.
const MAX_BROWSED_ENTRIES: usize = 100;

/// What to find. Everything that is given has to fit.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct BrowseQuery {
    /// A part of a name or of a text, such as "fire" or "grappled". It is found
    /// only as written, so one word is better than a question. Leave it out to
    /// list everything that fits the kind and the filters.
    raw: Option<String>,
    /// Only entries of this kind: spell, item, monster, condition, class,
    /// subclass, race, background, feat, feature or rule. Leave it out for all
    /// kinds.
    #[schemars(with = "Option<String>")]
    kind: Option<ContentKind>,
    /// What the entries have to be like, such as {"class": "Wizard", "level": 3}
    /// or {"creature_type": "undead", "challenge_rating": "1/4"}. Leave it out
    /// for anything.
    filters: Option<Filters>,
    /// How many entries to list, at most 100. Leave it out for 20.
    limit: Option<usize>,
}

#[derive(Serialize)]
struct Found {
    /// How many entries fit, listed or not.
    found: usize,
    entries: Vec<FoundEntry>,
}

#[derive(Serialize)]
struct FoundEntry {
    /// Always there, because kinds share names: Shield is a spell and an item.
    id: RefId,
    name: String,
    kind: ContentKind,
    /// Absent for an entry that is only a name and a text.
    #[serde(skip_serializing_if = "Option::is_none")]
    facts: Option<EntryFactsDto>,
}

#[tool_router(router = search_ref_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Searches the reference of this campaign: rules, conditions, spells,
    /// items, creatures, classes and more, by text, by kind and by filters such
    /// as the level of a spell or the challenge rating of a creature. With a
    /// text the best match comes first, else it goes by name. "facts" has what
    /// can be filtered by. "found" counts all that fit: if that is more than you
    /// got, add a filter. To read an entry, pass its id to read_entry.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn search_ref(
        &self,
        seat: Seat,
        Parameters(BrowseQuery {
            raw,
            kind,
            filters,
            limit,
        }): Parameters<BrowseQuery>,
    ) -> Reply<Found> {
        let limit = limit.unwrap_or(DEFAULT_BROWSED_ENTRIES);
        let limit = limit.min(MAX_BROWSED_ENTRIES);
        let query = ContentQuery {
            text: raw.unwrap_or_default(),
            kinds: kind.into_iter().collect(),
            limit,
            dm_only: seat.role == Role::Dm,
        };
        let mut entries = self.app.browse_content(query).await?;
        if let Some(filters) = filters {
            entries.retain(|entry| filters.fit(entry));
        }
        Ok(Answer(Found {
            found: entries.len(),
            // Browsing does not count the limit.
            entries: entries.into_iter().take(limit).map(Into::into).collect(),
        }))
    }
}

impl From<CatalogEntry> for FoundEntry {
    fn from(entry: CatalogEntry) -> Self {
        let facts = EntryFactsDto::from(entry.facts);
        Self {
            id: entry.id,
            name: entry.name,
            kind: entry.kind,
            facts: (facts != EntryFactsDto::Plain).then_some(facts),
        }
    }
}
