//! Conversions between the engine's chat types and their DTOs.

use localtt_engine::{
    chat::{ChatCursor, ChatMessageView, ChatPage},
    commands::Voice,
};

use super::all;
use crate::{ChatCursorDto, ChatMessageDto, ChatPageDto, VoiceDto};

impl From<VoiceDto> for Voice {
    #[inline]
    fn from(voice: VoiceDto) -> Self {
        match voice {
            VoiceDto::Own => Self::Own,
            VoiceDto::Creature { entity } => Self::Creature { entity },
            VoiceDto::Name { name } => Self::Name { name },
        }
    }
}

impl From<ChatCursorDto> for ChatCursor {
    #[inline]
    fn from(cursor: ChatCursorDto) -> Self {
        match cursor {
            ChatCursorDto::Latest => Self::Latest,
            ChatCursorDto::After(id) => Self::After(id),
            ChatCursorDto::Before(id) => Self::Before(id),
        }
    }
}

impl From<ChatMessageView> for ChatMessageDto {
    #[inline]
    fn from(view: ChatMessageView) -> Self {
        Self {
            id: view.id,
            ts: view.ts,
            clock_s: view.clock_s,
            by: view.by,
            speaker: view.speaker,
            to: view.to,
            text: view.text,
        }
    }
}

impl ChatPageDto {
    /// The page as a server sends it that lets the DM inspect the chat, or not.
    #[must_use]
    #[inline]
    pub fn new(page: ChatPage, inspected: bool) -> Self {
        Self {
            messages: all(page.messages),
            more: page.more,
            inspected,
        }
    }
}
