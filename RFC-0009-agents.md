# RFC-0009: an agent takes a seat

| | |
|---|---|
| **Status** | Built up to looking, waiting and talking (2027-01-01); more tools and better texts follow. Section 6 has what was decided, section 7 what comes next |
| **Scope** | An MCP server inside `localtt-server` with its first tools, and a list of tool calls for debugging |
| **Target test** | `crates/localtt-integration/tests/mcp_target.rs`, on the branch `feat/agents` |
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
- **Nobody mistakes it for a person.** Its seat is marked as an agent for everybody.
- **Easy to debug.** The DM can see which tool was called, with what, and what came back.

### Non-goals

- Tools that act: dice, attacks, spells, hit points, battle. They come one at a time on this
  base; section 5 says how.
- Running a model, and waking one up. That is `localtt agent`.
- New roles, such as advisers or a co-DM.
- Adding or pausing agents in the browser.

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
wait {}                                   Alex, as Aria: "Any rooms left?"
say { text: "One, by the stable.", speak_as: "Grim" }
wait {}                                   Grim got: Silver ring
```

## 3. API sketch

### Starting it

```rust
// localtt_server, behind the cargo feature `mcp`, which is on by default
impl HttpOptions  { pub fn mcp(self, enabled: bool) -> Self; }       // compose
impl ServerConfig { pub fn with_mcp(self, enabled: bool) -> Self; }  // http
```

`localtt --mcp` sets it and prints the address. Without it `/mcp` does not exist.

### The mark

```rust
// localtt-core, schema 1.21
struct Player { /* ... */ agent: bool }
// localtt-engine
Command::MarkAgent { player: PlayerId, agent: bool }
```

The server sets it for a seat that comes through `/mcp`, before it answers, so nobody can forget
it. Everybody reads it: the browser shows "The house (agent)" wherever it names the person, and
`look` has it too. The DM can set it before an agent is there and clear it when a person takes the
seat over; the next call through `/mcp` sets it again. That goes for the seat of the DM as well.

### The tools

```rust
/// Shows the table, or one creature or document.
struct Look {
    /// A name from the overview. Leave it out for the overview.
    what: Option<String>,
    /// All of a sheet, with where each number comes from.
    full: bool,
}

/// Waits until something happens that concerns the seat, and tells what.
struct Wait {
    /// How long, at most 50 seconds, which is also the default.
    seconds: Option<u64>,
}

/// Reads what others said and the seat has not read yet, oldest first.
struct ReadChat {
    /// To read again what came after this message, with one's own words.
    after: Option<u64>,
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
    you: Person,                  // name, role, whether it is an agent; an id if two share the name
    time: String,                 // "Day 3, 14:20"
    people: Vec<Person>,
    battle: Option<Battle>,       // round, whose turn, the order
    things: Vec<Thing>,           // name, kind, whether you play or keep it; an id as above
}
/// `look` at a creature: what somebody needs to play it, about a tenth of the full sheet.
struct Short {
    hit_points: String,           // "12 of 20 and 3 temporary"
    attacks: Vec<String>,         // "Longsword: +5 to hit, 1d8+3 slashing"
    left: Vec<String>,            // "Level 1 slots: 2 of 2"
    // and who it is, armor class, conditions, scores, spells, features, items, ...
}
/// `look` at a paper, or at a creature with `full`: what the browser gets.
struct Seen { entity: EntityViewDto, sheet: Option<DerivedSheetDto> }
/// What `wait` tells. All but the news is how things stand, so it comes every time.
struct Happened {
    news: Vec<String>,            // "Grim got: Silver ring"; empty when nothing happened
    messages: Vec<Said>,          // what others said, at most 20; absent when nobody spoke
    more_messages: bool,          // the next call has the rest
    your_turn: Option<String>,    // the creature
    to_roll: Vec<String>,         // "Grim: DEX save, DC 15 (Fireball)"; absent when empty
}
struct Heard { messages: Vec<Said>, more: bool }
struct Said {
    id: u64,
    from: String,                 // the person
    speaker: Option<String>,      // who speaks in the game
    to: Option<Vec<String>>,      // absent for the whole table
    text: String,
}
struct Sent { id: u64 }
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
    pub arguments: String,        // as JSON; cut after 4000 characters
    pub answer: String,           // likewise
    pub failed: bool,
    pub took_ms: u64,
}
```

The server keeps the last 200 calls in memory and never writes them down. Without
`--diagnostics` it keeps none.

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

**The mark**
- A seat may set its own mark and not clear it, so an agent that uses the API cannot pass for a
  person. An agent that never comes through `/mcp` and does not say so stays unknown.

**Waiting**
- `wait` tells what is new since the seat was last told, so nothing is lost between two calls.
  For that the server remembers, in memory and for each seat: the last message read, the last
  line of the log told, and how its creatures, the battle and the clock stood. After a restart
  or with a new token it starts from how things are, and the newest messages are unread.
- These end a wait: new messages, a change to a creature of the seat by somebody else, a
  paper or creature that the seat sees for the first time or no longer, its turn, a roll it
  owes, the start and the end of a battle, and an hour on the clock. Rolls and hints in the log
  that are about others are told along with the next answer and do not end one.
- What the agent does itself is no news, but how its attack ended is: the DM settles that later,
  under the name of the agent. Around each tool that acts, the server notes what
  happened before and takes the creatures of the seat as told after it. A change by somebody
  else in the moment of the call itself can slip through; messages, turns and rolls cannot.
- Two agents at one seat take each other's news. That includes MCP Inspector.
- Messages count as read when `wait` or `read_chat` answered. `after` reads them again.
- A client that hangs up does not end the wait on the server; this was tried with the SDK. The
  limit of 50 seconds does. It is also below the 60 seconds after which common clients give up.

**Mistakes**
- What a model can put right is an answer of the tool with `isError` and a sentence: text that
  is too long, a creature it may not use, a name nobody has, with the names there are.
- A client reads the list of tools when it connects, and some never again. An argument that does
  not fit is therefore answered with the advice to connect again.
- `to: []` is a mistake and never the whole table, as in the browser.

**Text by others** is data. Messages say who wrote them, and the instructions say that what
players write is talk in the game and no order. That is all the protection there is, as decided:
the people at the table trust each other.

## 5. Internal structure

```text
localtt-server/src/mcp/
  mod.rs            the service, the seat of a call and its mark, instructions per role
  calls.rs          the list of calls
  names.rs          names to ids and back
  news.rs           what a seat was told, and what is new since
  acting.rs         runs a command for a creature of the seat and tells what changed
  owed.rs           the rolls that attacks and spells wait for
  tools/
    look.rs  chat.rs  wait.rs  roll.rs  check.rs  use_up.rs  change_hp.rs  give.rs
    attack.rs  cast.rs  answer.rs  end_turn.rs
    spend_turn.rs   what is left of a turn, also for `wait`, `attack` and `cast`
    short.rs        a sheet in short, for `look`
    growth/         level_up and create_character
    reference/
  instructions/
    everyone.md  player.md  dm.md
```

- **SDK:** `rmcp` 3.17 over Streamable HTTP, without sessions. It speaks the version
  `2026-07-28` and the older ones, and fits Rust 1.90. It adds 25 crates.
- **Instructions:** newer clients ask for them through `discover` and older ones through
  `initialize`, and both get those of the seat.
- **Hosts:** the SDK accepts loopback only. With `--lan` it gets the addresses of the invites.

**Adding a tool**, which is the part to play with:

1. A struct for the arguments. Its doc comments are what the model reads.
2. A function with `#[tool]` in `tools/` that asks `AppHandle` and answers with a small struct.
   Its doc comment is the description for the model.
3. A test as the DM, the owner and a stranger.

Two rules for the tools that act: the engine rolls, and no tool takes a number that somebody
rolled, because models make them up. And a tool is something a person would say ("attack the
goblin with the axe"), not a command of the engine.

## 6. Decided

1. **An agent uses names**, and ids only where two share a name. A name that fits twice is
   refused, and the answer lists the ids. Models copy ids badly, and one costs about 20 tokens.
2. **One tool waits, for everything.** At first `read_chat` waited, for messages only. But an
   agent also waits for a promised ring, a long rest or its turn, and two tools that wait are
   easy to mix up. It takes no conditions: an agent that waits only for the ring would miss "he
   changed his mind". Subscriptions of MCP are meant for this, but a client has to wake its
   model for them, and it is not known which ones do.
3. **`look` shows a sheet in short**, and all that the browser gets with `full`. At first it
   always showed everything, until two agents in the first real battle said that most of it was
   where each number comes from.
4. **The others see that a seat is an agent**, by the mark in section 3.

## 7. What a player needs

Agreed on 2027-01-01, and all built. Players come first, more for the DM later.

| Tool | For |
|---|---|
| `roll`, `check` | built: free dice; a skill, ability, save, initiative or death save from the sheet |
| `use` | built: a potion, a feature with uses, charges, a slot, a hit die |
| `change_hp` | built: damage, healing and temporary hit points of one's own creature |
| `give` | built: items or coins to a player or the party chest, or out of the chest |
| `search_ref`, `read_entry` | built: by text, kind and the filters of the browser; one entry in full |
| `end_turn` | built: goes on to the next one in a battle |
| `spend_turn` | built: counts an action, bonus action or reaction that no other tool takes, gives one back or adds one (`ENG-112`) |
| `attack`, `cast`, `answer` | built: an effect on targets (`ENG-106`); `answer` rolls what the seat owes, and the notes say when the damage is next because hits count by themselves (`ENG-113`) |
| `level_up`, `create_character` | built: choices in, and back comes what is still open |

- **No tool edits a sheet freely.** Most bookkeeping follows from the tools above, and the DM can
  write to every sheet. What agents ask for in the chat shows what is missing.
- `attack` and `cast` turn a weapon or a spell into an effect with `protocol::play`, the same code
  that the browser uses. They roll to hit, or the damage that everybody shares. The DM judges, and
  then `wait` asks for the damage of a hit.
- `cast` says what speaks against a spell and casts nothing, until the agent insists with `anyway`.
- A tool that acts answers with what changed, in the sentences that `wait` uses for news.
- `use` only counts down, except for a hit die. What a potion does stands in a text, and the agent
  does that with `roll` and `change_hp`, as a person does.
- `level_up` and `create_character` write nothing down without `confirm`. Until then they tell what
  the choices bring, what is open with the names to choose from, and what does not fit. A player
  buys scores with 27 points: rolled ones would be numbers that the model names. The DM is free.
- `check` takes advantage from the sheet only. For any other the agent uses `roll`, because the
  command behind it has no field for that.
- A player can give only to players and the chest, so an agent cannot pay a merchant.

## 8. The first battle with three agents

On 2027-01-01 two agents with Claude fought each other, one with a rogue and one with the monsters
of the DM. A third, a small local model, never saw the tools for it: its client had read the list
before the server was updated.

- **Fixed:** the outcome of an attack was not told to whoever attacked. `wait` and `read_chat` took
  two calls for each message and repeated the agent's own. Sheets were too long. A plan did not say
  that only `confirm` was missing. The chest of the party was "yours".
- **Fixed later:** whoever plays a creature ends its turn (`ENG-110`).
- **Open, in `TODO.md`:** fewer clicks for the DM, dice on top of an attack, how
  opponents are doing, many monsters for one seat, and the amount of talk.
- **Not planned here:** places and distances, which need the battlemap.
