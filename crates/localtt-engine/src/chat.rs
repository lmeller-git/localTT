//! The chat: what a reader gets, page by page (see `docs/engine.md` section 4.12).

use localtt_core::types::{
    CampaignTime,
    ChatMessage,
    ChatMessageId,
    PlayerId,
    Recipients,
    Speaker,
    UnixTime,
};

/// The longest message, in characters.
pub const MAX_MESSAGE: usize = 4_000;

/// How many messages a campaign keeps, whispers included.
pub const MESSAGES_KEPT: usize = 2_000;

/// Which messages a page has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatCursor {
    /// The newest.
    Latest,
    /// Those that follow a message.
    After(ChatMessageId),
    /// Those just before a message.
    Before(ChatMessageId),
}

/// Some messages, oldest first for every cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatPage {
    /// The messages.
    pub messages: Vec<ChatMessageView>,
    /// Whether the limit left some out: newer ones after a cursor, else older ones.
    pub more: bool,
}

/// One message as its readers get it. All of them see the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessageView {
    /// Position in the chat.
    pub id: ChatMessageId,
    /// Wall-clock time.
    pub ts: UnixTime,
    /// Campaign-clock time.
    pub clock_s: CampaignTime,
    /// Whose seat it came from.
    pub by: PlayerId,
    /// Who speaks in the game; `None` when people talk as themselves.
    pub speaker: Option<Speaker>,
    /// Who gets it, besides the author.
    pub to: Recipients,
    /// What was said, as plain text.
    pub text: String,
}

impl From<&ChatMessage> for ChatMessageView {
    #[inline]
    fn from(message: &ChatMessage) -> Self {
        Self {
            id: message.id,
            ts: message.ts,
            clock_s: message.clock_s,
            by: message.by,
            speaker: message.speaker.clone(),
            to: message.to.clone(),
            text: message.text.clone(),
        }
    }
}

/// The page of `messages`, which are ascending, that `cursor` asks for.
pub(crate) fn page<'a>(
    messages: impl DoubleEndedIterator<Item = &'a ChatMessage>,
    cursor: ChatCursor,
    limit: usize,
) -> ChatPage {
    // One more than the limit tells whether there is more.
    let some = limit.saturating_add(1);
    let mut found: Vec<&ChatMessage> = match cursor {
        ChatCursor::After(id) => messages.filter(|found| found.id > id).take(some).collect(),
        ChatCursor::Latest => messages.rev().take(some).collect(),
        ChatCursor::Before(id) => {
            let earlier = messages.rev().filter(|found| found.id < id);
            earlier.take(some).collect()
        }
    };
    let more = found.len() > limit;
    found.truncate(limit);
    if !matches!(cursor, ChatCursor::After(_)) {
        found.reverse();
    }
    ChatPage {
        messages: found.into_iter().map(ChatMessageView::from).collect(),
        more,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(ids: impl IntoIterator<Item = u64>) -> Vec<ChatMessage> {
        ids.into_iter()
            .map(|id| ChatMessage {
                id: ChatMessageId::new(id),
                ts: UnixTime::from_seconds(0),
                clock_s: CampaignTime::from_seconds(0),
                by: PlayerId::new(),
                speaker: None,
                to: Recipients::Table,
                text: id.to_string(),
            })
            .collect()
    }

    /// The numbers on the page, and whether there is more.
    fn read(messages: &[ChatMessage], cursor: ChatCursor, limit: usize) -> (Vec<u64>, bool) {
        let page = page(messages.iter(), cursor, limit);
        let ids = page.messages.iter().map(|message| message.id.get());
        (ids.collect(), page.more)
    }

    #[test]
    fn a_page_is_ascending_and_says_whether_there_is_more() {
        let messages = messages([3, 5, 8, 9]);
        let after = |id| ChatCursor::After(ChatMessageId::new(id));
        let before = |id| ChatCursor::Before(ChatMessageId::new(id));

        assert_eq!(read(&messages, ChatCursor::Latest, 2), (vec![8, 9], true));
        assert_eq!(
            read(&messages, ChatCursor::Latest, 4),
            (vec![3, 5, 8, 9], false)
        );
        assert_eq!(read(&messages, after(3), 2), (vec![5, 8], true));
        assert_eq!(read(&messages, after(5), 2), (vec![8, 9], false));
        assert_eq!(read(&messages, before(9), 2), (vec![5, 8], true));
        assert_eq!(read(&messages, before(8), 2), (vec![3, 5], false));
        // A cursor may name a message that is gone or that the reader cannot see.
        assert_eq!(read(&messages, after(1), 1), (vec![3], true));
        assert_eq!(read(&messages, before(7), 9), (vec![3, 5], false));
    }

    #[test]
    fn a_page_without_room_only_says_whether_there_is_something() {
        assert_eq!(
            read(&messages([1]), ChatCursor::Latest, 0),
            (Vec::new(), true)
        );
        assert_eq!(read(&[], ChatCursor::Latest, 0), (Vec::new(), false));
        assert_eq!(
            read(&messages([1]), ChatCursor::Latest, usize::MAX),
            (vec![1], false)
        );
    }
}
