//! `read_entry`: one entry of the reference in full.

use localtt_core::types::{RefId, Role};
use localtt_engine::content::{ContentData, ContentEntry, ContentKind, ItemFacts, Provenance};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use crate::{
    app::ContentQuery,
    mcp::{Answer, Mistake, Reply, Seat, Table},
};

/// What to read.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RefEntry {
    /// The id of an entry, such as "srd2014:spell/shield", from search_ref or
    /// from a sheet. A name such as "Fire Bolt" works too and gives the best
    /// match.
    raw: String,
}

#[derive(Serialize)]
struct RefBody {
    id: RefId,
    kind: ContentKind,
    /// The text as Markdown.
    description: String,
    /// What the rules compute with, by kind.
    data: ContentData,
    /// What is known about an item beyond its data; empty for other kinds.
    item: ItemFacts,
    /// The book it is from, and its licence.
    provenance: Provenance,
}

#[tool_router(router = read_entry_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Reads one entry of the reference in full, such as a spell, an item, a
    /// creature, a condition or a rule. "description" is its text, and "data"
    /// has the numbers. Names can be shared, as by the spell and the item
    /// Shield, so use the id if you have it, and after a name check in "id" and
    /// "kind" that you got what you meant. If you do not know what it is called,
    /// use search_ref.
    #[tool(annotations(open_world_hint = false, read_only_hint = true))]
    async fn read_entry(
        &self,
        seat: Seat,
        Parameters(RefEntry { raw }): Parameters<RefEntry>,
    ) -> Reply<RefBody> {
        let id = match RefId::parse(raw.trim()) {
            Ok(id) => self.may_read(&seat, &id).await?.then_some(id),
            Err(_) => self.best_match(&seat, raw).await?,
        };
        let entry = match id {
            Some(id) => self.app.content_entry(&id).await?,
            None => None,
        };
        let entry = entry.ok_or_else(|| {
            Mistake(
                "The requested content is not in the reference. Look for it with search_ref."
                    .to_owned(),
            )
        })?;
        Ok(Answer(entry.into()))
    }
}

impl Table {
    /// Whether the seat may read the entry with this id. A player may not read
    /// what is hidden, unless their own sheet or a handout links to it.
    async fn may_read(&self, seat: &Seat, id: &RefId) -> Result<bool, Mistake> {
        Ok(match seat.role {
            Role::Dm => true,
            Role::Player => self.app.player_may_read(seat.id, id).await?,
        })
    }

    /// The entry that fits `name` best among those the seat can find.
    async fn best_match(&self, seat: &Seat, name: String) -> Result<Option<RefId>, Mistake> {
        let query = ContentQuery {
            text: name,
            kinds: Vec::new(),
            limit: 1,
            dm_only: seat.role == Role::Dm,
        };
        let hits = self.app.search_content(query).await?;
        Ok(hits.into_iter().next().map(|hit| hit.id))
    }
}

impl From<ContentEntry> for RefBody {
    fn from(value: ContentEntry) -> Self {
        Self {
            id: value.id,
            kind: value.kind,
            description: value.description,
            data: value.data,
            item: value.item,
            provenance: value.provenance,
        }
    }
}
