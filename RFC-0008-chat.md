# RFC-0008: a chat for people and agents

| | |
|---|---|
| **Status** | Draft (2026-12-31); nothing is built. Section 6 has the open questions |
| **Scope** | Core types, one engine command, two reads, a table in the store, the "Talk" screen, the debug panel |
| **Target test** | `crates/localtt-integration/tests/chat_target.rs`, on the branch `feat/chat`; it does not compile until the skeleton |
| **Afterwards** | As-built details move to `docs/`, decisions to `docs/decisions.md`, and this file goes away |

## 1. Goals

An agent that plays a character, an NPC or the DM (`TODO.md`) has to hear the table and
answer it. Today it could only write notes and share them. The chat comes before the MCP
server, because without it nobody can tell an agent what is going on.

- People and agents talk in the app, **as themselves or in character**.
- A message goes **to the table or to chosen people**.
- **Whispers stay between those they name.** The DM sees the others only in the debug panel.
- Reading works the same for a browser and an agent: the newest page, then what is new.
- It is separate from the log. Rolls would push talk out of the log, talk would bury the
  rolls, and an `Audience` cannot name a person.

### Non-goals

- Replacing the voices at the table. Nobody has to type, and agents know only what is typed.
- Speech to text, pictures, reactions, threads, typing indicators.
- Editing or deleting a message. Send another one.
- Marking the seats of agents, and waking an agent up. That is `RFC-0009`.
- Splitting the table while the party is split. Whoever wants that picks the people.

## 2. Client usage

The target test plays this through. In short:

```rust
// Alex, as Aria, to everybody.
Command::Say { voice: Voice::Creature { entity: aria }, to: Recipients::Table, text }

// The DM, as somebody without a sheet, to Alex alone.
Command::Say { voice: Voice::Name { name: "A hooded stranger".into() }, to: Recipients::People { players }, text }

// What is new since the last message this client has.
services::chat_page(state, viewer, ChatCursor::After(last), 100)
```

On the screen:

1. **"Talk" is a screen** beside "Log", in both views, because a player must not miss an NPC
   that speaks to them. The builder leaves it out.
2. The box to write in has two drop-downs: who speaks (oneself, or one's creatures; for the DM
   also a name to type) and to whom (the table, or people to tick). Both keep their choice.
   "Answer" on a whisper picks the same people.
3. A line shows the character first and the person in small print, so nobody passes for
   somebody else. A whisper says whom it is for, in words and not by colour alone.
4. On other screens a new message shows for a few seconds, like the slip of a roll, and "Talk"
   has the number of unread ones. The browser remembers what was read.
5. With `--diagnostics` the debug panel lists every message with its people, and the "Talk"
   screen tells everyone that whispers can be read.

## 3. Public API sketch

### `localtt_core::types` (stored)

```rust
/// Counts up within a campaign, like `FeedEntryId`, and is never used twice.
pub struct ChatMessageId(u64);

pub struct ChatMessage {
    pub id: ChatMessageId,
    pub ts: UnixTime,
    /// The time in the game; for a creature that of its group.
    pub clock_s: CampaignTime,
    /// Whose seat it came from.
    pub by: PlayerId,
    /// Who speaks in the game; `None` when people talk as themselves.
    pub speaker: Option<Speaker>,
    pub to: Recipients,
    pub text: String,
}

/// The name as it was. The creature may be renamed or gone.
pub struct Speaker { pub entity: Option<EntityId>, pub name: String }

pub enum Recipients {
    Table,
    /// Never empty and without the author.
    People { players: BTreeSet<PlayerId> },
}
```

### `localtt_engine`

```rust
pub enum Command {
    /// Says something; for every member.
    Say { voice: Voice, to: Recipients, text: String },
}

pub enum Voice {
    Own,
    /// Needs write access to the creature.
    Creature { entity: EntityId },
    /// For the DM: a voice without a sheet, or one that should not be recognized.
    Name { name: String },
}

pub enum Event { ChatAppended { id: ChatMessageId } }

// engine::chat
pub const MAX_MESSAGE: usize = 4_000;     // characters
pub const MESSAGES_KEPT: usize = 2_000;

pub enum ChatCursor { Latest, After(ChatMessageId), Before(ChatMessageId) }

pub struct ChatPage {
    /// Oldest first, for every cursor.
    pub messages: Vec<ChatMessageView>,
    /// Whether the same question has more: newer ones for `After`, else older ones.
    pub more: bool,
}

/// Field for field a `ChatMessage`, as with the other views.
pub struct ChatMessageView { /* ... */ }

// engine::services
pub fn chat_page(state: &dyn WorkingSet, viewer: PlayerId, cursor: ChatCursor, limit: usize) -> ChatPage;
/// Every message, whoever it was for. For the DM, to debug.
pub fn inspect_chat(state: &dyn WorkingSet, viewer: PlayerId, cursor: ChatCursor, limit: usize)
    -> Result<ChatPage, EngineError>;
```

`StatePatch` gets the message and the number from which the store keeps them, and derives
`Default`. `ChatCursor::Latest` exists because `feed_after` without a cursor starts at the
oldest entry, which is wrong for a chat.

### HTTP and WebSocket

| | |
|---|---|
| `POST /api/v1/commands` | takes `say` |
| `GET /api/v1/chat?after=&before=&limit=` | `ChatPageDto`: the page, and `inspected`, which is true with `--diagnostics`. Without a cursor the newest; default 100, at most 500; both cursors at once are malformed |
| `GET /api/v1/diagnostics/chat?...` | the same for every message; for the DM, and 404 without `--diagnostics` |
| `/ws` | `{"type":"chat_appended","id":7}`, only to those who may read it |

## 4. Guarantees

**Who sees what**
- The author, and whoever is named; for the table every member. There is no exception for the
  DM. One function in `authz` decides it for pages and events.
- `inspect_chat` is the only other way to read messages. It asks for the DM, and the server
  offers it only with `--diagnostics`. The MCP server will not offer it at all.
- Whoever gets a whisper sees who else got it.
- `by` is always in the view. `Voice::Name` leaves out the creature, so it tells nobody that a
  stranger has a sheet.
- Numbers count for everybody, so a gap shows that somebody whispered, not who or what. The
  log is the same today.
- This is privacy among friends, as with private rolls (RFC-0001 section 2): the DM hosts the
  file and can open it, and an export contains the whispers.

**Errors**, in this order; a refused message stores nothing and wakes nobody:
- `NotFound` for a creature that does not exist, `Unauthorized` for a stranger, for a creature
  without write access and for `Voice::Name` from a player.
- `Malformed`: blank text, a blank name, no people, only oneself, or a paper or chest that
  speaks. `TooLarge`: too long a text, or a name over 80 characters.
- `PlayerNotFound` for somebody who is not on the roster.

**Order and life**
- Commands run one after another, so all readers see one order. The event follows the write.
- A client that lost its connection reads on with `After`. A message sent twice is there
  twice, like a roll.
- The newest 2000 stay, whispers included. That is a few hundred kilobytes in practice.
- When a player is removed, their messages stay and the browser says that they left. A new
  seat never sees the whispers of an old one.
- Text is plain. The browser shows it through `app/text.rs`, so web addresses become links.

**Stored form**
- Table `chat`, the second DDL version. An older build refuses such a file instead of dropping
  the chat, so there is no way back without the backup from the start.
- Schema `1.20` for the fixture. The bundle gets `chat`, empty when absent.

No new concurrency: the types are plain data and the campaign's actor does the work.

## 5. Internal structure

- `core/types/chat.rs` has the stored types. `engine/chat.rs` has the views and pages,
  `commands/chat.rs` the command.
- `WorkingSet` gets the messages and the next number, kept like the feed.
- The actor sends the event like `FeedAppended`, but asks the chat's own visibility rule.
- `PROC-7` keeps contents out of diagnostics. The inspection is a deliberate exception and
  gets an entry in the decision log.
- Browser: `chat.rs` for what compiles natively (unread count, the line, whom to answer),
  `app/talk.rs` for the screen.

Order: core and engine; store and fixture; protocol and server; the screen; the slip and the
unread count; the debug panel; a browser journey with two people and a whisper.

## 6. Open questions

Only question 1 blocks the skeleton, because it shapes what is stored.

**1. Can a whisper go to a creature instead of a person?**
- A: only to people. The browser also lists the creatures that somebody else plays, and
  picks their owner. An agent that plays three NPCs reads in the text who is meant.
- B: also to a creature. Whoever may write to it gets the message, and an agent knows which NPC
  is addressed. But who may read an old whisper then changes when an NPC changes hands.
- **Recommended: A.** `Recipients` can get another variant later.

**2. What does the brief notice of a whisper show on other screens?**
- A: "Bea whispers to you", without the text. Somebody may look over the shoulder.
- B: the text, as for the table.
- **Recommended: A.**

**3. Who may speak under a typed name?**
- A: the DM only, as in the plan. Players have their creatures.
- B: everybody. `by` still shows who it was, but a joke in the name of the king confuses an
  agent more than a person.
- **Recommended: A.**
