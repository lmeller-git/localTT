//! A command's owned effect and the events it produces.

use localtt_core::types::{
    AnyEntity,
    Campaign,
    ChatMessage,
    ChatMessageId,
    EntityId,
    EntityKind,
    FeedEntry,
    FeedEntryId,
};

use super::{cap_feed, support::set_rev};
use crate::{error::Warning, ports::store::StatePatch};

/// One command's owned effect: the durable delta plus the delivery hints.
///
/// Fields are crate-private; clients see warnings and events through
/// [`Executed`](crate::executor::Executed) only. `Debug` prints the owned
/// documents, for test failures and diagnostics.
#[derive(Debug)]
pub struct Transition {
    /// The new campaign document, when the command changed it.
    pub(crate) campaign: Option<Campaign>,
    /// Full new revisions of touched entities (ascending id).
    pub(crate) upserts: Vec<AnyEntity>,
    /// Entity ids to remove.
    pub(crate) removals: Vec<EntityId>,
    /// Feed entries to append, ascending id, capped to the ring (5.6).
    pub(crate) feed_appends: Vec<FeedEntry>,
    /// When set, drop stored feed entries with `id < keep_from` (5.6).
    pub(crate) feed_keep_from: Option<FeedEntryId>,
    /// Chat messages to append, ascending id.
    pub(crate) chat_appends: Vec<ChatMessage>,
    /// When set, drop stored messages with `id < keep_from`.
    pub(crate) chat_keep_from: Option<ChatMessageId>,
    /// Non-blocking rule outcomes, in the order the rules produced them.
    pub(crate) warnings: Vec<Warning>,
    /// The ordered delivery hint for U7 (5.7).
    pub(crate) events: Vec<Event>,
}

impl Transition {
    /// Borrows the owned documents into the patch the store takes.
    #[must_use]
    #[inline]
    pub fn patch(&self) -> StatePatch<'_> {
        StatePatch {
            campaign: self.campaign.as_ref(),
            upserts: self.upserts.iter().collect(),
            removals: self.removals.clone(),
            feed_appends: self.feed_appends.iter().collect(),
            feed_keep_from: self.feed_keep_from,
            chat_appends: self.chat_appends.iter().collect(),
            chat_keep_from: self.chat_keep_from,
        }
    }

    /// This transition with `more`, which was computed on top of it.
    ///
    /// A document that both touch keeps the revision it got first: it is written
    /// once. `capacity` is that of the feed.
    pub(super) fn then(mut self, more: Self, capacity: u32) -> Self {
        for mut document in more.upserts {
            let id = document.id();
            match self.upserts.binary_search_by_key(&id, AnyEntity::id) {
                Ok(index) => {
                    set_rev(&mut document, self.upserts[index].rev());
                    self.upserts[index] = document;
                }
                Err(index) => self.upserts.insert(index, document),
            }
        }
        self.removals.extend(more.removals);
        self.campaign = more.campaign.or(self.campaign);
        self.chat_appends.extend(more.chat_appends);
        self.chat_keep_from = more.chat_keep_from.or(self.chat_keep_from);
        self.warnings.extend(more.warnings);

        self.feed_appends.extend(more.feed_appends);
        let (feed, keep_from) = cap_feed(capacity, self.feed_appends);
        self.feed_appends = feed;
        self.feed_keep_from = keep_from.or(self.feed_keep_from);

        for event in more.events {
            let known = match &event {
                Event::EntityChanged { id, .. } => self.events.iter().any(
                    |known| matches!(known, Event::EntityChanged { id: known, .. } if known == id),
                ),
                Event::CampaignChanged => self.events.contains(&event),
                Event::FeedAppended { .. } => true,
                Event::EntityRemoved { .. } | Event::ChatAppended { .. } => false,
            };
            if !known {
                self.events.push(event);
            }
        }
        self.events
            .retain(|event| !matches!(event, Event::FeedAppended { .. }));
        if !self.feed_appends.is_empty() {
            let ids = self.feed_appends.iter().map(|entry| entry.id).collect();
            self.events.push(Event::FeedAppended { ids });
        }
        self
    }

    /// An empty transition (5.2): no documents, no events, no warnings.
    pub(super) fn empty() -> Self {
        Self {
            campaign: None,
            upserts: Vec::new(),
            removals: Vec::new(),
            feed_appends: Vec::new(),
            feed_keep_from: None,
            chat_appends: Vec::new(),
            chat_keep_from: None,
            warnings: Vec::new(),
            events: Vec::new(),
        }
    }
}

/// Delivery hints for the server (U7); events carry ids, not documents.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// One entity's document was replaced; `rev` is the new revision.
    EntityChanged {
        /// The entity.
        id: EntityId,
        /// The new revision.
        rev: u64,
        /// The entity kind, for client routing.
        kind: EntityKind,
    },
    /// An entity was deleted.
    EntityRemoved {
        /// The removed entity.
        id: EntityId,
    },
    /// The campaign document changed (clock, settings, players).
    CampaignChanged,
    /// Feed entries were appended; ascending ids, never empty.
    FeedAppended {
        /// The kept appends, ascending (5.6).
        ids: Vec<FeedEntryId>,
    },
    /// Somebody said something; for whom is up to the message.
    ChatAppended {
        /// The message.
        id: ChatMessageId,
    },
}
