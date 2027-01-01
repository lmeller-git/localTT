# localtt architecture

High-level map of how the project is put together. For product intent and
invariants, [`RFC-0001-localtt.md`](../RFC-0001-localtt.md) remains the source of
truth. Engine behaviour is in [`engine.md`](engine.md), the data model and test
suite in the crate docs linked in section 10, and the decision rationale in
[`decisions.md`](decisions.md).

## 1. What this is

A locally hosted web app that digitizes the D&D 5e character sheet and adds light
bookkeeping automation for an in-person or voice-call party. The DM runs a server
on their own machine; players join from a browser on the same LAN. It is a
note-taking and bookkeeping aid, not a virtual tabletop and not a rules referee:
computed values are suggestions, and nothing blocks on rules (warnings, not
errors).

## 2. Crate map

```
                 +-------------------------------+
  browser -----> | localtt-web (driving, WASM)   |
  (static)       | Leptos forms + event stream   |
                 +---------------+---------------+
                                 | REST / WS
                 +---------------v---------------+
                 | localtt-server  (driving)     |
  HTTP --------->| routing, join flow, static,   |
  WS clients     | event fan-out, composition    |
                 +---------------+---------------+
                                 | protocol DTOs
                 +---------------v---------------+
                 | localtt-protocol (contract)   |
                 +---------------+---------------+
                                 | depends on
                 +---------------v---------------+
                 | localtt-engine (application)  |
                 | rules, commands, dice, clock, |
                 | authz/view_of, services,      |
                 | ports (traits)                |
                 +---------------+---------------+
                                 | depends on
                 +---------------v---------------+
                 | localtt-core (domain)         |
                 | types (data, serde), builders;|
                 | ids, errors                   |
                 +---------------^---------------+
                                 | implements engine ports
                 +---------------+---------------+
                 | localtt-adapter (driven)      |
                 | sqlite store, reference data, |
                 | content packs, PDF            |
                 +-------------------------------+
```

Dependency direction, enforced by convention and reviewed:

- `core` has **no file or network I/O** (only `serde`, `serde_json`, `uuid`,
  `thiserror`; `Id::new` reads the clock and OS randomness through UUIDv7). It can
  later be extracted as a plugin-facing crate.
- `engine` depends on `core` only; it is pure logic plus orchestration through
  its own port traits (`engine::ports`, `engine::content`) and the
  `CommandEnv` it is driven with (clock, content, dice, ids).
- `adapter` depends on `engine` and `core`, implementing the engine's ports; the
  engine never depends on it.
- `protocol` depends on `core`, and on `engine` only behind its `engine` feature
  (the conversions in `convert/`, enabled by the server and the integration
  suite; ARCH-33). It owns the transport DTOs shared
  by the server and clients: commands, errors, and a `*Dto` mirror of every
  engine output shape (views, sheet, content, warnings, events). Core value
  types appear unchanged inside those DTOs, so core's serde shape is part of the
  transport contract (ARCH-31). It has no HTTP, runtime or store dependency. The
  actor's own projected values (`CommandOutcome`, `FeedPage`, `StreamEvent`,
  `ActorStats`) are server types (`server::projection`, re-exported from `app`)
  and are converted into DTOs at the HTTP/WebSocket edge (ARCH-30).
- `server` depends on `protocol`, `engine`, `adapter` and `core`; composition
  (wiring adapters into the engine) lives in `server`'s `compose` module, and the
  `localtt` binary only parses the CLI and prints (ENG-5, ARCH-38).
- `web` is a nested Cargo workspace that depends on `protocol` (without its
  `engine` feature) and `core`; it links neither the engine, the server nor its
  runtime (`cargo tree --target wasm32-unknown-unknown -e normal` in `web/` shows
  no `localtt-engine`). The browser reaches the actor through
  REST and the WebSocket.

`localtt-integration` is a leaf consumer: dev-only, depended on by nobody in
production, and the home of the end-to-end scenario suite.

### 2.1 Module map

- **engine**: `executor` (`Executor`, `Plan`), `commands/` (`command`, `env`,
  `transition`, `dispatch`, `support`, one module per handler area), `state`,
  `clock`, `rules/`, `dice/`, `authz/`, `services`, `content`, `error`,
  `ports/`, and the feature-gated `testing`. The behaviour contract is in
  [`engine.md`](engine.md).
- **adapter**: `pdf` (form fields and attached files), `character` (one character as a
  PDF), `pages` (the pages of that PDF), `store/` (SQLite, the `StoreBackup` capability, the
  `ExportBundle` envelope and its decoder; `MemoryStore` under the `testing`
  feature), `load` (the one document pipeline: schema gate, migrations, parse),
  `reference/` (snapshot reader, index, aliases; `FixtureSource` under `testing`
  and the Open5e converter under `convert`), `rng` (`ChaChaRng`).
- **protocol**: `command`, `chat`, `effect`, `event`, `outcome`, `content`, `sheet`, `view`, `health`,
  `diagnostics`, `roster`, `error`, `endpoint` (the typed route table); DTOs,
  plus `play/` (from a sheet to an attack or a spell on targets, for the browser and for agents)
  and `convert/` (the engine conversions, behind the `engine` feature).
- **server**: `app` (actor and `AppHandle`), `compose` (`open_session`,
  `start_http`, `ServerEnv`, runtime content loading), `identity` (tokens, auth
  index and `Registry`, DM key, invites), `net` (LAN access), `http/` (router,
  routes, WebSocket, auth, request ids) and `error`. `session`
  (campaign bootstrap) and `config` (data root, lock) are private. The
  `src/bin/localtt.rs` binary is CLI parsing and printing.
- **web**: `app` (session and UI state), `http` (typed helpers over
  `protocol::endpoint`), `commands`, `format`, `url` (join links and tokens);
  pure command, format and join-link helpers compile natively.

## 3. Responsibilities per crate

- **core** (`crates/localtt-core`) -- the serializable domain data model and its
  validation: campaigns, players, ACLs, entities and bodies, statblocks, items,
  resources, statuses, spellcasting, dice AST, rolls, feed, clock, schema
  versions. Plus ergonomic builders (`src/builders/`). See
  `crates/localtt-core/DESIGN.md`. Its serde shape is both the storage contract and,
  because commands and views embed core types, part of the HTTP contract.
- **engine** (`crates/localtt-engine`) -- rules (modifier pipeline, formulas,
  derived stats, warnings), commands, dice, clock arithmetic, `authz`/`view_of`,
  application services, and the ports the adapter implements (`ports/`,
  `content`). The command executor (`error`, `state`, `executor`, `clock`,
  `commands/`) and the rules, dice and authorization modules are built; their
  contract is in [`engine.md`](engine.md).
- **adapter** (`crates/localtt-adapter`) -- driven adapters implementing the
  engine's ports: the SQLite store and reference data (SRD snapshot, packs), and reading
  and writing PDFs. It holds the campaign store (`store`: SQLite, the
  `StoreBackup` capability, the `ExportBundle` envelope and its import/decode),
  the document pipeline `load`, and the content reference (`reference/`: snapshot
  format, index). Test doubles (`MemoryStore`, `FixtureSource`) are behind the
  `testing` feature and the Open5e converter behind `convert`, so the shipped
  server binary links neither (ARCH-39). The SQLite store is behind `sqlite`, a default
  feature; without it the crate builds for the browser (ARCH-49). The snapshot pipeline is
  described in section 8.
- **protocol** (`crates/localtt-protocol`) -- transport contract shared by the
  server and clients: command, event, warning, content, sheet, health,
  diagnostics, response and safe error DTOs. It depends on `core`; the engine
  conversions sit behind the `engine` feature, so a WASM client consumes it without
  pulling in the engine, axum or tokio.
- **web, feature `builder`** (`web/src/builder/`) -- the same client without a server
  (`ARCH-50`). `answer` takes the requests, `shelf` keeps the hidden campaign in the
  browser, `page` connects both to this page.
- **web** (`web/`) -- the Leptos 0.8 CSR browser client: token entry, join-link
  consumption and the `SignedOut`/`Connecting`/`Ready` session lifecycle, REST
  reads (health, campaign, entity/sheet, feed, reference), `/ws` resync, the core
  command forms (creation, inventory/handouts, HP/rest, dice, clock, save), the
  DM overview and battle tracker (cached sheets for every combatant, statuses,
  concentration saves, death saves, one amount on several targets), the
  DM roster panel (create, one-time invite, reissue, revoke, two-step removal)
  and a debug panel over the gated diagnostics route with a bounded local
  event/error ring. Pure command, combat, formatting and join-link helpers compile natively
  for tests; the UI is gated to `wasm32` and Trunk builds `web/dist`. It depends
  on `protocol` and `core`, not `server`.
- **server** (`crates/localtt-server`) -- driving adapter: async `AppHandle`,
  the single-writer actor (`app`), the actor's projected values (`projection`),
  the server failure type (`error`), the transport contract re-exported from
  `protocol`, and the HTTP/WS adapter (`http`: axum router, origin/CORS, body cap,
  auth rate limit, request-id tracing, REST handlers, diagnostic endpoint,
  WebSocket stream). `mcp`, behind the cargo feature of that name, is the MCP server for
  agents: its tools ask `AppHandle` as the routes do, with the seat that the login check
  found. It remembers in memory what every seat was told, so that `wait` tells only what is new. `identity` owns every credential concern (token minting and
  hashing, the auth index and the `Registry` the actor refreshes when the campaign
  changes, the DM key file lifecycle, invite minting and the one invite-base
  resolver); `net` owns LAN interface detection and the bases origins, the CSP and
  invites are built from. `compose` is the composition root: `open_session`
  (data root, campaign lock, store, content, actor) and `start_http` (DM key, LAN
  access, listener) return values rather than printing, so the binary, the
  integration harness and embedders share one wiring. Campaign bootstrap
  (`session`, which returns a roster-verified snapshot) and data root/lock policy
  (`config`) are private to the crate. `src/bin/localtt.rs` parses the CLI, prints
  and serves. Optional `--web-dir` serves built browser assets through
  `ServeDir` with an SPA fallback and security headers, while `/api` and `/ws`
  stay guarded. Roster identity, invites, the DM key, stream revocation and the
  browser roster panel are built. The HTTP surface is documented in section 6;
  the browser test harness is in [`testing.md`](testing.md).
- **integration** (`crates/localtt-integration`) -- the end-to-end scenario suite
  and API playground. See `crates/localtt-integration/DESIGN.md`.

## 4. The domain model at a glance

- **One entity model, many kinds.** PCs, companions, summons, familiars, NPCs,
  monsters, the party chest, notes and handouts are all `Entity<B>` with an owner and an
  ACL. Seven kinds share one statblock body; the body family is checked at build and parse
  time.
- **Store base data, derive the rest.** Derived values are never persisted; a
  displayed value is `override ?? computed`, and the engine always returns both
  the value and a breakdown with sources.
- **Items link to content; attacks are derived.** An inventory entry is either a
  namespaced reference with a name snapshot or an inline item. Equipped weapon
  properties feed a display-only attack line on every derived sheet; neither the
  line nor its resolved properties are stored.
- **Content is data.** Items and features can be pure text or carry mechanics;
  official and homebrew content share one shape. References are namespaced
  (`<source>:<kind>/<slug>`) and always stored with a name snapshot so a missing
  pack degrades to text.
- **One running clock.** Campaign time is a DM-controlled integer (seconds). Status
  durations are absolute expiry times on it; rounds and the in-game calendar
  (day, ten-day week, time of day) are derived, never stored. There is no turn
  engine, only a plain initiative queue, run by the DM and by whoever ends their own turn. It moves
  the clock by one round (`SECONDS_PER_ROUND`, 6 seconds) each time the order
  wraps back to the first participant. The groups of a split party that are not
  played have their own clock and queue, which stand still (`ENG-103`). An absolute in-world clock and history
  is a planned additive layer.
- **One egress point.** `view_of(entity, viewer)` in the engine is the only
  function that produces viewer-facing representations; REST and WebSocket output
  both pass through it, converted into the protocol's `*ViewDto` mirrors at the
  edge. Core provides only the `AclEntry`/`FieldMask`/`ViewField` data.
- **Audience, not secrecy by cryptography.** Rolls and feed entries carry an
  audience (`Public`, `RollerAndDm`, `RollerOnly`); "secret" means hidden from
  other players, and the DM can read the file. A whisper in the chat names its readers and
  leaves out the DM unless they are one of them; privacy among friends, not from whoever has
  the file or an export (`ENG-109`).

## 5. Command and runtime model

- Writes are **intents** (`SpendResource`, `ApplyDamage`, ...), not
  whole-document replacement, so simultaneous edits do not clobber each other.
  Lists are addressed by stable element id, never by index. `EditStatblock`
  carries only the fields that change.
- Commands are serialized through a single writer; each is one atomic transaction
  returning the new `rev`, any warnings, and the events it produced. At party
  scale this removes whole classes of races.
- Ports (engine-owned) the engine needs from outside: `CampaignStore`
  (implemented by the adapter), `ReferenceSource` and `Rng`, plus the
  `CommandEnv` the composition root implements (clock, content, dice, ids).
  `StoreBackup` is an adapter
  capability the composition root uses, not an engine port. The command and dice
  layers sit behind `Rng` and the id source for determinism. There is no
  `EventSink` port in v1 (`ENG-7`): commands return their events.
- The engine is synchronous throughout. The server (`localtt-server`) runs it on
  a dedicated actor thread that owns one `Executor` (working set and
  `CommandEnv`) and the sync store, runs a current-thread Tokio runtime that
  drives only the request loop, and receives `AppHandle` requests over a Tokio
  channel with `oneshot` replies. Per command the actor calls
  `Executor::execute_as(&mut store, actor, command)` (plan, store write, commit),
  then builds the acting client's view; a SQLite write blocks only the actor,
  which already serializes every request. Subscribers receive id-only
  `StreamEvent`s from a per-viewer broadcast and refetch through their own
  authorization. This is ARCH-8/ARCH-9/ARCH-12.
  `AppHandle` also holds an `Arc<dyn ReferenceSource>`; content search and entry
  reads bypass the actor on the blocking pool, so search and entry reads never
  queue behind SQLite writes (ARCH-11). A derived-sheet read still runs on the
  actor, because it derives over the working set.
- The composition root resolves the data root, takes the campaign lock, opens the
  SQLite store (with the backup policy) and bootstraps the actor.
- The REST adapter (`http`) is a driving adapter over the same `AppHandle`: it
  binds loopback by default, requires a roster token on every `/api` and `/ws`
  route except an origin-checked CORS preflight, resolves it to a `Viewer`, checks
  `Origin`, reflects allowed CORS origins, caps bodies at 1 MiB and rate-limits
  failed auth per client IP (ARCH-22). The DM token is printed at startup and kept
  owner-only in `<campaign>.dm.key` (`0600` on Unix); `--rotate-dm-key` replaces it
  and `--no-dm-key-file` opts out. `--lan` is the only way to bind a non-loopback
  address; it adds detected interface origins and matching `ws://` CSP entries,
  while `--lan-host` pins the invite base and its origin. DM-only roster routes
  create seats, mint or revoke player invites, and remove seats; the raw invite
  token is returned once as a `#token=` fragment and only its hash is stored. Sheet, health, view and content DTOs live
  in `protocol`, so the engine's `DerivedSheet` and views stay serde-free
  (ARCH-14, ARCH-31).
  `/ws` uses the same router and middleware, subscribes the viewer before the
  upgrade, and serializes the projected `StreamEvent`s as `StreamEventDto` text
  frames; a lagged client resyncs over REST (ARCH-15). The stream records the
  token hash and revalidates it at subscribe; when a campaign change no longer
  resolves that hash to the viewer, the actor sends `Revoked`, drops the
  subscriber and the socket closes with policy code 1008.
  The browser does the same after a dropped socket, since events committed while
  it was offline were never delivered. It keeps one credential session
  (`SignedOut`/`Connecting`/`Ready`), persists the token only after the first
  read succeeds, and signs out with the login form's notice on a `401`, `429` or
  a `Revoked` stream while other failures keep the shell and set a dismissible
  banner (ARCH-20).
  API responses carry a generated `x-request-id` and trace method, path, status
  and latency. `--diagnostics` gates an authenticated diagnostics route exposing
  actor counters, subscriber count and queue state; it is off by default.
  `--web-dir` adds the public SPA/assets with `ServeDir`; API catch-alls remain
  authenticated JSON so unknown API paths never return HTML. Static responses
  carry no-store, `nosniff`, `DENY`, `no-referrer` and a generated CSP that
  permits the Trunk loader, WebAssembly and every enabled loopback/LAN `ws://`
  origin (ARCH-18, ARCH-23).

## 6. HTTP and WebSocket surface

The route table below is also code: `localtt_protocol::endpoint` has one marker
type per route (method, route template, request and response types, and a `path`
builder where the route has parameters). The server mounts its router from the
templates and the browser calls through `web::http::{get, post, ...}` with the
same markers, so a renamed path or a changed response type fails to compile on
both sides (ARCH-35). A server test requests every endpoint under its method.

Every API request and WebSocket upgrade requires `Authorization: Bearer
<roster token>`. `/ws` may instead use `?token=` because the browser WebSocket
API cannot set headers. A CORS preflight is origin-checked and unauthenticated.
The default bind is loopback; `Origin` must be in the allowlist; bodies are
capped at 1 MiB; failed authentication is rate-limited per client IP (8 failures
per 60-second window). Responses carry a generated `x-request-id`, including
auth failures and unknown API paths.

| Method and path | Purpose |
|---|---|
| `GET /api/v1/health` | version, `protocol_version`, campaign id/name, clock summary |
| `GET /api/v1/diagnostics` | opt-in via `--diagnostics`; campaign summary, uptime and `ActorStatsDto`; 404 when disabled |
| `GET /api/v1/campaign` | `CampaignView` with the authenticated viewer and a roster without token hashes |
| `POST /api/v1/campaign/save` | `StoreBackup::sync` (WAL checkpoint); DM-only |
| `GET /api/v1/roster` | DM-only `RosterAdminEntry` list; `has_invite` is a hash-presence flag |
| `POST /api/v1/roster` | DM-only; create a player seat and its first invite, 201 with `InviteDto` |
| `POST /api/v1/roster/{id}/invite` | DM-only reissue; replace the hash and return the new `InviteDto` |
| `DELETE /api/v1/roster/{id}/invite` | DM-only revoke; clear the hash |
| `DELETE /api/v1/roster/{id}` | DM-only removal; transfer entities to the calling DM |
| `GET /api/v1/entities?kind=` | `list_entities` for the viewer |
| `GET /api/v1/entities/{id}` | `get_entity` view |
| `GET /api/v1/entities/{id}/sheet` | derived sheet |
| `GET /api/v1/entities/{id}/check` | `SheetCheckDto`: how a character compares with the rules; the access of the derived sheet |
| `POST /api/v1/entities/{id}/cast/plan` | `CastDto`; answers `CastPlanDto`: what casting a spell takes and what the sheet has for it; stores nothing; the access of the derived sheet |
| `GET /api/v1/effects` | `EffectViewDto` list: the effects on targets that wait and concern the viewer, as they may see them |
| `POST /api/v1/entities/{id}/level-up` | `LevelUpDto`; answers `LevelUpPlanDto`: what one more level with these choices would change and what is still to choose; stores nothing; the access of the derived sheet |
| `POST /api/v1/entities/{id}/update/plan` | `CharacterUpdateDto`, up to 5 MB; answers `MergePlanDto`: what a character from a file would change and what is to decide; stores nothing |
| `POST /api/v1/entities/{id}/update` | `UpdateCharacterRequest`, up to 5 MB; updates the character and attaches the version before as `Before the update.pdf` |
| `POST /api/v1/characters/draft` | `NewCharacterDto`; answers `CharacterDraftDto`: the sheet of a new character with these choices, its numbers and what is still to choose; stores nothing |
| `POST /api/v1/entities/{id}/files?name=` | attaches the body as a file, up to 20 MB; the document must be writable, which is checked before the body is read; returns `CommandOutcomeDto` |
| `GET /api/v1/entities/{id}/files/{file}` | the bytes of an attached file, for viewers who may read the document's notes; pictures inline, the rest as a download |
| `GET /api/v1/entities/{id}/export` | `LeftOutDto`: what the PDF of a character would leave out; the access of the derived sheet |
| `GET /api/v1/entities/{id}/export/pdf` | the PDF of a character, which carries it whole; the same access |
| `POST /api/v1/import/sheet` | reads the PDF in the body, up to 20 MB: a character it carries, or else the filled-in 2014 character sheet; answers `ImportedSheetDto`, or `null` for another file; stores nothing |
| `POST /api/v1/commands` | tagged `CommandDto`; returns `CommandOutcomeDto` |
| `GET /api/v1/feed?after=&limit=` | `FeedPageDto` with `trimmed_before`, ascending; without `after` the newest entries; default limit 100, capped at 500 |
| `GET /api/v1/chat?after=&before=&limit=` | `ChatPageDto`: the messages for the viewer, oldest first; without a cursor the newest, and both at once are malformed; default limit 100, capped at 500. `more` says that the limit left some out, `inspected` that the server runs with `--diagnostics` |
| `GET /api/v1/diagnostics/chat?after=&before=&limit=` | the same with everybody's messages, whispers included; DM only, and 404 without `--diagnostics` |
| `GET /api/v1/diagnostics/tools` | the latest 200 tool calls of agents as `ToolCallDto`, oldest first; DM only, and 404 without `--diagnostics` or `--mcp` |
| `POST /mcp` | the MCP server for agents, only with `--mcp`; the token is that of a seat, which gets marked as an agent's |
| `GET /api/v1/reference/search?q=&kind=&limit=` | content summaries; comma-separated kinds, default limit 20, capped at 100 |
| `GET /api/v1/reference/browse?q=&kind=` | `CatalogEntryDto` list: every entry of the comma-separated kinds with the facts it can be filtered and sorted by; with a text only what it finds, best match first; without the `dm_only` ones for a player |
| `GET /api/v1/reference/{*id}` | `ContentEntryDto`; the ref id may contain `/` |
| `GET /api/v1/reference/files/{*path}` | the bytes of a file that a pack entry links to, for viewers who may read such an entry; pictures inline, the rest as a download |
| `GET /api/v1/reference/spells` | every spell with its level, school and classes, by name; without the `dm_only` ones for a player |
| `GET /api/v1/reference/sources` | `SourceInfoDto` list |
| `GET`, `POST /api/v1/packs` | DM only: `PacksDto`, every pack that is there with its kind, edition, date and number of entries (`CONTENT-35`); the POST takes a `PackChoiceDto`, reads the packs again and uses them at once |
| `POST /api/v1/packs/draft` | DM only: the file of a pack entry, made from a pasted text; stores nothing |
| `POST /api/v1/packs/entries` | DM only: keeps such a file in a pack that is written by hand, or in a new `pack.*`, and uses it at once; answers with the id, or with what is wrong |
| `GET /api/v1/packs/entries/{*id}` | DM only: the file of an entry of such a pack |
| `GET /ws` | per-viewer `StreamEventDto` text frames |
| `GET /` and static paths | built browser assets when `--web-dir` is set; public, with SPA fallback and security headers |

Roster routes mint a 256-bit token server-side. The raw token appears once in
`invite_url` as `#token=<raw>`; the store keeps only its SHA-256 hash. Invite
bases are chosen in this order (`identity::InviteSite`): `--lan-host`, an allowed
non-loopback request `Origin`/`Host`, the first detected LAN address
(default-route interface first), then loopback. A loopback invite is flagged in the banner and the roster panel
because it only works on the DM's machine.

A new message sends `{"type":"chat_appended","id":7}` to those who may read it, and they fetch
it with `after`. Ids count for everybody, so a gap shows that others whispered.

The WebSocket handler subscribes the viewer before completing the upgrade and
sends projected `StreamEventDto` frames. A lagged client gets `Lagged` and
resyncs over REST. Each subscriber stores the token hash that opened it; after a
campaign change the actor revalidates that hash, sends `Revoked`, drops the
subscriber and closes with policy code 1008. The browser clears its stored token
and stops reconnecting on `Revoked`, `401` or `429`.

Static assets are public; `/api` and `/ws` stay guarded. `--web-dir` enables the
SPA and assets through `ServeDir`; API catch-alls return authenticated JSON so
unknown API paths never return HTML. Static responses carry no-store, `nosniff`,
`DENY`, `no-referrer` and a generated CSP that permits the Trunk loader by its hash,
WebAssembly and every enabled loopback/LAN `ws://` origin.

The DM key is
stored owner-only in `<campaign file>.dm.key` (`0600` on Unix); a matching file
is reused, a mismatch or a missing file with an existing seat hash fails closed,
`--rotate-dm-key` replaces both, and `--no-dm-key-file` mints a throwaway key
each start. `--lan` is the only way to bind a non-loopback address.

## 7. Persistence and versioning

- **One SQLite file per campaign**; entity documents are JSON in `doc` columns,
  with only the queried columns (`id`, `kind`, `body_kind`, `owner`, `parent`,
  `name`, `rev`, `schema_version_major`, `schema_version_minor`) extracted. ACL
  entries are not projected in v1 (no query needs them).
- **Two DDL versions.** The second adds the table `chat` when a file is opened, after the
  startup backup. An older build refuses the file from then on instead of losing the chat, so
  the way back is a backup from before, of which only the last five starts are kept.
- **Schema versioning from day one**: every entity and the campaign carry a
  `SchemaVersion`. A loader refuses a newer major rather than partially loading
  it; a newer minor is accepted and its unknown fields dropped; a loaded document
  is re-stamped at the build's version. Migrations are pure functions over the
  JSON.
- **Attached files** lie in `<campaign file>.files/`, named by id and owner-only; the
  document holds only id, name and size (`STORE-18`). All of a campaign's files may
  take 1 GiB. Every start deletes the ones no document has used for 30 days, so a
  startup backup that names one keeps working. An export bundle lists files but does
  not contain them.
- Reference data (SRD and packs) lives outside the campaign file, and which packs a campaign
  uses in `<campaign file>.packs.json` beside it. Export/import to
  plain JSON is the escape hatch.
- **One character travels as a PDF** (`adapter::character`, `STORE-19`). The PDF has an
  attached file `localtt-character.json` with a `CharacterFile`: format and version, the
  time of the export, the character, and the last version that a campaign shared with the
  holder of the file, with the id of that campaign. Reading takes only this data, at most
  4 MiB, and runs each document through the schema gate. It finds the data also in merged
  files; two different characters in one file are refused. A newer minor version is read
  and reported, a newer major is refused. Programs that write the pages anew, as some "print
  to PDF" functions do, lose the data; such a file is read like any other PDF.
- **A character that is there already can be updated** (`ARCH-52`). `POST /import/sheet`
  then names it in `update`, with the last version that both had. That is the first of:
  the last version an update merged, if the file was made from it; the one in the file; the
  one in the oldest attached PDF with the same character id that is not newer than the file
  and that this campaign did not write itself. The client sends both back for the plan and
  for the update, so the server keeps nothing in between.
- **An update is remembered in its backup** (`ARCH-53`). `Before the update.pdf` also holds
  the version that was merged, the time its file was written and the id of the attached
  file. A `CharacterFile` lists in `earlier` when the files were written that it was made
  from. Whoever deletes the backup is asked more at the next update.
- **Its pages** (`adapter::pages`, `ARCH-48`) are drawn with `krilla` and the fonts in
  `crates/localtt-adapter/fonts/`. `canvas` holds fonts and marks, `flow` breaks text into
  columns and pages, `mod` says what a sheet shows and in which order. The marks of all
  pages are collected before anything is written, so tests read them directly.

## 8. Content pipeline

Content is runtime data, not embedded in the server. Only a browser page without a server
has the free rules inside (`IndexedSources::built_in`, feature `srd`, `ARCH-49`). They are
not in the repository (`CONTENT-31`): `localtt packs build srd2014` puts them into
`<data>/reference`, and `just content` into `crates/localtt-adapter/data/` of a checkout. At
startup the server layers the namespaces in `<data>/reference` over that directory, or over
`../share/localtt/reference` beside an installed binary (`CONTENT-9`, `CONTENT-18`):

- Namespaces sit side by side. One in `<data>/reference` named like a shipped one takes
  its place as a whole; the two are not merged.
- A source that does not load is left out with a warning on the console, and the rest
  keep working. If it would have replaced a shipped source, the shipped one stays.
- Every entry in `<data>/reference` is read once at startup, so a damaged one is found
  then and cannot fail a later search.
- A namespace directory with a `pack.toml` is a pack written by hand
  ([`packs.md`](packs.md), `CONTENT-19`). A file in it that does not parse is left out
  alone. `replaces` redirects reads of one id to another entry and takes the replaced
  one out of searches; `order.toml` ranks packs that claim the same id.
- DM-only entries are left out of a player's search, and reading one answers
  `not_found` until a sheet the player owns links to it.

The strict loader (`IndexedSources::from_dirs`) refuses the whole set instead; tests use
it.

- One namespace directory per source: `index.json` (version, provenance,
  name/offset rows), `entries.jsonl` (bodies read lazily by byte offset),
  optional `aliases.json` and `report.json`.
- `index.json` is written last and acts as the completeness marker. Writes are
  deterministic: sorted entries, temporary file plus rename.
- A namespace directory name must equal its `provenance.namespace`. Non-namespace
  names and backup names (`*.bak`, `*.tmp`, `*.old`) are pruned; layering reports a
  misnamed directory. A missing or invalid `index.json` or `entries.jsonl` is a source
  error.
- Reads are strict: a body that fails to parse fails lookup and search alike.
  `Ok(None)` means "no such entry"; `Err` means the source is broken.
- Aliases are namespace-scoped, one-hop and live-first. A foreign-namespace
  alias, a live-id collision, a chain or a cross-namespace target is `Corrupt`.
- Autocomplete is an in-memory ranked prefix index: exact, prefix, word-prefix,
  then substring, with deterministic integer/string ordering. FTS5, fuzzy and
  trigram search are deferred behind the same port.
- The Open5e converter is `localtt-content-convert` in `localtt-adapter`. The
  snapshot format and conversion mapping are documented in the converter module;
  regeneration and licence terms are in
  [`crates/localtt-adapter/data/README.md`](../crates/localtt-adapter/data/README.md).
- Weapons and armor/shields map into `WeaponProperties` and `ArmorProperties`:
  damage dice, versatile dice, damage type, range and tags; AC bonus, max Dex and
  Strength requirement. A damage value of `"1"` becomes a constant one, `"0"`
  becomes no damage, and a malformed or unknown shape keeps a review note rather
  than failing the import.
- `localtt packs` builds packs from pinned sources: `reference::build` has the recipes, checks
  the files and writes the licence beside the entries, and the server brings the download
  (`CONTENT-29`, [`content-sources.md`](content-sources.md)). It can build `srd2014` too.
- `localtt packs convert` makes a `brew.*` source from files in the JSON format of 5etools
  (`import::fivetools`, `CONTENT-32`). `Library` reads all files and resolves copies first;
  then one module for each kind writes the text and the facts beside it.
- `import::draft` makes the file of a pack entry from pasted text (`CONTENT-33`): `lines`
  joins what a page divided and finds the name, headings and facts; then one module for each
  kind, which shares its readers with the converters. `HandPack` checks and writes the file.
- Variants of magic items and the chapters that the pinned dataset leaves out come from
  the later revision that has the gear (`CONTENT-28`).
- Classes map into `ClassData`: hit die, saves, the skill choice, what each level brings,
  how many cantrips and spells are known, and the spellcasting ability with its
  slot progression, read from the class table's columns (`CONTENT-17`).
- Spells map into `SpellData`. Attack, saves, dice and what a higher slot adds are read from
  the text (`CONTENT-27`).
- The DM chooses which packs a campaign uses and can add one by its path (`CONTENT-30`). The
  choice lies in `<campaign file>.packs.json`; `shelf` reads the packs again on every change
  and exchanges the source as a whole, so no restart is needed. Direct async REST backends and remote search are deferred; the local
  `ReferenceSource` stays blocking.

## 9. Testing

- `just test` is the gate: native tests (`--all-features` and
  `--no-default-features`, including doc tests), loom over the pure crates,
  shuttle, and the nested web workspace. Miri is currently commented out of the
  recipe; the pure-crate list is kept for when it returns. `just lint` and
  `just check` cover format/lints and docs plus a feature-powerset check. Web
  tests are four layers: native tests for pure formatting/URL logic; headless
  WASM tests that mount the login shell and cover session/auth behaviour; an
  ignored browser E2E suite run by `just e2e` through geckodriver against an
  in-process seeded server and the built `web/dist` assets; and the ignored
  `just ui-shot` scenario loop, which reuses that harness to write desktop/narrow
  screenshots plus `report.md` and `manifest.json` under `target/ui/latest`. The
  browser journeys cover login/creation/save, hit points with temporary hit
  points and rests, handouts, the spell list, item search with linked weapon
  attacks, reconnect resync, restart persistence, wrong-token rejection, an
  expired session, a rejected form, outage recovery and the DM roster
  invite/revoke/remove journey, the diagnostics panel, the debug/error ring
  and request-id correlation; native router tests pin the gate, counters and
  headers. `just web-build` runs Trunk. See [`docs/testing.md`](testing.md).
- Core's contract is pinned by `crates/localtt-core/tests/types.rs` (shape and
  serde) and the integration suite
  (`crates/localtt-integration/tests/scenarios.rs`) by whole-campaign round trips
  and the golden-character catalog.
- Concurrency is a static `Send + Sync` contract for the data types; there is no
  contention behaviour in core. The engine is synchronous and single-writer, so
  there is no engine concurrency surface; the server actor is covered by its own
  router and actor tests.
- Deliberately absent: mutation testing and snapshot (`insta`) tests. The repo has
  no recipe for the former; the latter is deferred until snapshots are worth
  diffing.

## 10. Documentation map

- [`RFC-0001-localtt.md`](../RFC-0001-localtt.md) - product intent, invariants
  and open product questions.
- [`docs/engine.md`](engine.md) - engine behaviour contract: rules, dice,
  authorization and read services.
- [`crates/localtt-core/DESIGN.md`](../crates/localtt-core/DESIGN.md) - the
  domain data model, serde contract, version policy and builders.
- [`crates/localtt-integration/DESIGN.md`](../crates/localtt-integration/DESIGN.md)
  - the scenario suite and golden-character catalog.
- [`docs/decisions.md`](decisions.md) - the decision log.
- [`docs/schema-2.md`](schema-2.md) - findings and plan for a schema 2.0; deferred.
- [`docs/testing.md`](testing.md) - native, WASM, browser E2E and UI snapshot
  layers, selectors and artifacts.
- [`TODO.md`](../TODO.md) - next steps and deferred work.
- [`AGENTS.md`](../AGENTS.md) - workflow, style and the commands to run.
