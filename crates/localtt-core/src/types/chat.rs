//! The chat: messages from people and from the characters they play.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::types::{CampaignTime, ChatMessageId, EntityId, PlayerId, UnixTime};

/// One message, as it is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Position in the chat.
    pub id: ChatMessageId,
    /// Wall-clock time.
    pub ts: UnixTime,
    /// Campaign-clock time; for a creature that of its group.
    pub clock_s: CampaignTime,
    /// Whose seat it came from.
    pub by: PlayerId,
    /// Who speaks in the game; `None` when people talk as themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<Speaker>,
    /// Who gets it, besides the author.
    pub to: Recipients,
    /// What was said, as plain text.
    pub text: String,
}

/// Somebody who speaks in the game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speaker {
    /// The creature; `None` for a voice without a sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityId>,
    /// The name at that time. The creature may be renamed or gone.
    pub name: String,
}

/// Who gets a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Recipients {
    /// Everyone at the table.
    Table,
    /// Nobody but these people and the author.
    People {
        /// Whom; a stored message names somebody and leaves out the author.
        players: BTreeSet<PlayerId>,
    },
}
