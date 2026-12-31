# RFC-0009: an agent takes a seat

| | |
|---|---|
| **Status** | Draft (2026-12-31); nothing is built. Section 6 has the open questions |
| **Scope** | An MCP server inside `localtt-server` with three tools, and a list of tool calls for debugging |
| **Target test** | `crates/localtt-integration/tests/mcp_target.rs`, on the branch `feat/agents`; it does not compile until the skeleton |
| **Afterwards** | As-built details move to `docs/`, decisions to `docs/decisions.md`, and this file goes away |

## 1. Goals

An agent sits at the table like a person: with a seat, a token and the rights of that seat. It
hears what is said and answers, as itself or in character.

- **Any MCP client works**: Claude Code, MCP Inspector, and later `localtt agent` with a local
  model.
- **No new rights.** The seat decides, as in the browser. An agent that is the DM may do what a
  DM may.
- **Easy to play with.** A tool is one function with a description, and the instructions for
  each role are text files.
- **Easy to debug.** The DM can see which tool was called, with what, and what came back.

### Non-goals

- Tools that act: dice, attacks, spells, hit points, battle. They come one at a time on this
  base; section 5 says how.
- Running a model, and waking one up. That is `localtt agent`.
- New roles, such as advisers or a co-DM.
- Adding, pausing or marking agents in the browser.

## 2. Client usage

The DM adds a player as for a person and gives the token, the part of the invite link after
`#token=`, to the agent:

```sh
localtt --campaign lost-mine.db --mcp --diagnostics
claude mcp add --transport http localtt http://127.0.0.1:<port>/mcp \
  --header "Authorization: Bearer <token>"
```

What an agent does, as the target test plays it:

```text
look {}                                   who am I, who is here, what do I play
read_chat { wait_seconds: 40 }            Alex, as Aria: "Any rooms left?"
say { text: "One, by the stable.", speak_as: "Grim" }
read_chat { after: 7, wait_seconds: 40 }  ...
```

## 3. API sketch

### Starting it

```rust
// localtt_server, behind the cargo feature `mcp`, which is on by default
impl HttpOptions  { pub fn mcp(self, enabled: bool) -> Self; }       // compose
impl ServerConfig { pub fn with_mcp(self, enabled: bool) -> Self; }  // http
```

`localtt --mcp` sets it and prints the address. Without it `/mcp` does not exist.

### The tools

```rust
/// Shows the table, or one creature or document.
struct Look {
    /// A name from the overview. Leave it out for the overview.
    what: Option<String>,
}

/// Reads what was said, oldest first.
struct ReadChat {
    /// Only what came after this message. Leave it out for the newest messages.
    after: Option<u64>,
    /// How long to wait if there is nothing new, at most 50 seconds.
    wait_seconds: Option<u64>,
}

/// Says something.
struct Say {
    text: String,
    /// One of your creatures. Leave it out to speak as yourself.
    speak_as: Option<String>,
    /// For the DM: a voice without a sheet.
    made_up_name: Option<String>,
    /// Who hears it. Leave it out for the whole table.
    to: Option<Vec<String>>,
}
```

The answers are small types of their own, because what a browser needs is long and full of ids:

```rust
struct Overview {
    you: Person,                  // name, role; an id only if two share the name
    time: String,                 // "Day 3, 14:20"
    people: Vec<Person>,
    battle: Option<Battle>,       // round, whose turn, the order
    things: Vec<Thing>,           // name, kind, whether you may change it; an id as above
}
/// `look` at one thing: what the browser gets.
struct Seen { entity: EntityViewDto, sheet: Option<DerivedSheetDto> }
struct Heard { messages: Vec<Line>, more: bool }
struct Line {
    id: u64,
    from: String,                 // the person
    speaker: Option<String>,      // who speaks in the game
    to: Option<Vec<String>>,      // absent for the whole table
    text: String,
}
struct Said { id: u64 }
```

The sheet is there for a creature whose derived values the seat may see. A thing without a
visible name has an id instead.

### Debugging

`GET /api/v1/diagnostics/tools`, for the DM and 404 without `--diagnostics`, like the inspected
chat. The debug panel lists it.

```rust
pub struct ToolCallDto {
    pub at: UnixTime,
    pub player: PlayerId,
    pub tool: String,
    pub arguments: serde_json::Value,
    pub answer: String,           // cut after 4000 characters
    pub failed: bool,
    pub took_ms: u64,
}
```

The server keeps the last 200 calls in memory and never writes them down.

## 4. Guarantees

**Rights**
- `/mcp` is behind the same check as the API: token, origin, and the limit on wrong tokens. A
  tool gets its seat from there and never from its arguments.
- Tools only go through `AppHandle`, as routes do. So `view_of` and `message_visible` decide
  what an agent sees, and the pre-check what it may do. That includes whispers: a DM agent does
  not read those of others.
- A revoked token is refused at the next call, and a call that waits ends.
- **What this does not do:** the DM key opens the whole API, not only `/mcp`. An agent that can
  run commands, such as Claude Code, could use it there and read the inspected chat. Give such
  an agent the DM key only if that is fine.

**Waiting**
- Nothing is lost between two calls: `read_chat` subscribes first and reads then, and `after`
  is the number of a message. The server keeps nothing about a client.
- Only messages of others end the wait. One's own are in the answer.
- A client that hangs up does not end the wait on the server; this was tried with the SDK. The
  limit of 50 seconds does. It is also below the 60 seconds after which common clients give up.

**Mistakes**
- What a model can put right is an answer of the tool with `isError` and a sentence: text that
  is too long, a creature it may not use, a name nobody has, with the names there are.
- `to: []` is a mistake and never the whole table, as in the browser.

**Text by others** is data. Messages say who wrote them, and the instructions say that what
players write is talk in the game and no order. That is all the protection there is, as decided:
the people at the table trust each other.

## 5. Internal structure

```text
localtt-server/src/mcp/
  mod.rs            the service, the seat of a call, instructions per role, the list of calls
  names.rs          names to ids and back
  tools/
    look.rs  chat.rs
  instructions/
    everyone.md  player.md  dm.md
```

- **SDK:** `rmcp` 3.17 over Streamable HTTP, without sessions. It speaks the version
  `2026-07-28` and the older ones, and fits Rust 1.90. It adds 25 crates.
- **Tried in a throwaway program:** the seat from the login check reaches the tool, two tokens
  get different instructions, wrong arguments come back as an answer the model can read, and a
  wrong token does not connect. Newer clients ask for the instructions through `discover` and
  older ones through `initialize`, so both have to be answered per seat; only the second was
  tried.
- **Hosts:** the SDK accepts loopback only. With `--lan` it gets the addresses of the invites.

**Adding a tool**, which is the part to play with:

1. A struct for the arguments. Its doc comments are what the model reads.
2. A function with `#[tool(description = "...")]` that asks `AppHandle` and answers with a small
   struct.
3. A test as the DM, the owner and a stranger.

Two rules for the tools that act: the engine rolls, and no tool takes a number that somebody
rolled, because models make them up. And a tool is something a person would say ("attack the
goblin with the axe"), not a command of the engine.

## 6. Open questions

**1. Does an agent use names or ids?** Models copy ids badly, and one id costs about 20 tokens.
But names are not unique: two people can be called Alex.
- *Names, with an id only where two share one (recommended).* A name that fits twice is refused,
  and the answer lists the ids.
- *Ids everywhere.* Exact and less code, but long and easy to get wrong for a small model.

**2. How does an agent wait?**
- *`read_chat` waits (recommended).* Enough to talk, and it needs nothing new in the server.
- *A tool `wait_for_change` for everything.* Needed once agents fight, for "it is your turn" and
  "roll a save". It needs a counter for changes that is not there yet, so I would add it together
  with the first tool that acts.
- *Subscriptions of MCP.* Meant for this, but a client has to wake its model for them, and I do
  not know which ones do.

**3. How much does `look` show of one creature?**
- *Everything the browser gets (recommended for now).* Nothing is missing, and you see quickly
  what a model does with it. The small sheet in the test campaign is about 600 tokens before the
  derived values; a real one will be several times that.
- *A short text made for models.* Cheaper for a small local model. Better written once you have
  seen what it looks for.

**4. Do the others see that a seat is an agent?** I would leave it to the name that the DM gives
the seat, until agents are added in the browser. A mark needs a field in the campaign.

Questions 1 and 2 shape the target test, so they need an answer before the skeleton.
