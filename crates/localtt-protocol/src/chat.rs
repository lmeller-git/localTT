//! Chat DTOs (`docs/architecture.md` section 6).

use localtt_core::types::{
    CampaignTime,
    ChatMessageId,
    EntityId,
    PlayerId,
    Recipients,
    Speaker,
    UnixTime,
};
use serde::{Deserialize, Serialize};

/// Who speaks in a `say` command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VoiceDto {
    /// The person.
    Own,
    /// A creature that the actor may write to.
    Creature {
        /// The creature.
        entity: EntityId,
    },
    /// Somebody without a sheet; for the DM.
    Name {
        /// The name.
        name: String,
    },
}

/// Which messages a chat page has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatCursorDto {
    /// The newest.
    Latest,
    /// Those that follow a message.
    After(ChatMessageId),
    /// Those just before a message.
    Before(ChatMessageId),
}

/// One message as its readers get it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessageDto {
    /// Position in the chat.
    pub id: ChatMessageId,
    /// Wall-clock time.
    pub ts: UnixTime,
    /// Campaign-clock time.
    pub clock_s: CampaignTime,
    /// Whose seat it came from.
    pub by: PlayerId,
    /// Who speaks in the game; absent when people talk as themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<Speaker>,
    /// Who gets it, besides the author.
    pub to: Recipients,
    /// What was said, as plain text.
    pub text: String,
}

/// Some messages, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatPageDto {
    /// The messages.
    pub messages: Vec<ChatMessageDto>,
    /// Whether the limit left some out: newer ones after a cursor, else older ones.
    pub more: bool,
    /// Whether the DM can read whispers on this server, because it runs with
    /// `--diagnostics`.
    pub inspected: bool,
}
