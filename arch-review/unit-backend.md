# Unit: backend (`localtt-server` + `localtt-adapter` + `localtt-protocol`)

The backend is the deployable: one `localtt` binary that composes the engine
with driven adapters (SQLite, content snapshots, RNG) and driving adapters
(HTTP/WS, TUI), and speaks the protocol. This file covers how the three crates
interact. Crate internals are in [`crate-server.md`](crate-server.md),
[`crate-adapter.md`](crate-adapter.md) and [`crate-protocol.md`](crate-protocol.md).

## Shape

```
         bin/localtt.rs (composition root)
           |  resolves DataPaths, CampaignLock, DM key, LAN origins
           |  opens SqliteStore (sync) -> session::start (sync CampaignStore)
           |  wraps AsyncSqliteStore -> AppHandle::start(store, snapshot, ServerEnv, content)
           v
  +------------------ server -------------------+
  |  http (axum)  --CommandDto-->  TryFrom  --.  |
  |  tui (ratatui) ---- engine Command -------+--> AppHandle --mpsc--> Actor thread
  |  identity::AuthIndex <-- rebuilt by actor |  |                     |  AsyncExecutor
  +-------------------------------------------+  |                     |  services, authz
                                                 |  content reads -----+--> Arc<dyn ReferenceSource>
  adapter: SqliteStore / AsyncSqliteStore, IndexedSources, ChaChaRng
  protocol: DTOs, ErrorResponse mapping, CommandOutcome/StreamEvent
```

## Findings

### 1. Protocol is two things: a client contract and server internals (High)

`localtt-protocol` contains:

- **client-facing transport DTOs**: `CommandDto`, `*Dto` outputs,
  `ErrorResponse`, `HealthDto`, `InviteDto`, `StreamEventDto`;
- **server-internal projected values**: `CommandOutcome` (holding the
  engine's `Executed`), `FeedPage` and `StreamEvent`. Its own module doc
  (`src/model.rs`) says these "are not transport shapes: they are the owned
  results the actor produces";
- **diagnostics**: `ActorStatsDto` doubles as the actor's internal counter
  struct (`Actor.stats: ActorStatsDto`).

The internal values live in protocol only so that `server::app` can
re-export them (`crates/localtt-server/src/app.rs:35`). They pull
`engine::executor::Executed` into protocol, which is part of why protocol
depends on the engine and therefore why the web client links the engine (see
[`00-overall.md`](00-overall.md#2-the-client-links-the-engine-high)).

**Recommendation:** move `CommandOutcome`, `FeedPage` and `StreamEvent` into
`server::app`, where they are produced. Keep only `*Dto` types and their
conversions in protocol. Give the actor its own stats struct, with
`From<&ActorStats> for ActorStatsDto`.

### 2. Identity is spread over five places (High)

| Concern | Location |
|---|---|
| `TokenHash` type + SHA-256 shape check | core `types` |
| roster commands (`AddPlayer`, `SetPlayerToken`, `RotateDmKey`, `RemovePlayer`), caps, protected seats | engine `commands::players` |
| `hash_token`, `AuthIndex`, `Viewer` | server `identity` |
| `ServerToken` (256-bit token generation, `expose`, `hash`) | server `http::auth` |
| DM-key file lifecycle (`plan_dm_key`, `KeyPlan`, `commit_dm_hash`, `--rotate-dm-key`) | server `bin/localtt.rs` |
| DM key path, `StagedSecret`, `read_secret` | server `config` |
| invite minting, invite URL base selection | server `http::routes` + `bin` (`player_urls`) |
| subscriber revocation by token hash | server `app` (actor) |

The rule "the raw token never leaves the minting site, only its hash is
stored" is spread across all of these. The DM-key flow is in the binary,
which makes it the hardest part to test. The invite-URL base order
(`--lan-host`, allowed request origin, first LAN address, loopback) is
implemented in two places (`http::lan_origins`/routes and `bin::player_urls`).

**Recommendation:** one `server::identity` module, with sub-modules if
needed, that owns token minting (`ServerToken` moves here from
`http::auth`), hashing, the auth index, DM-key planning and persistence
(moved from the binary, with `config` keeping only the path policy), and
invite construction (one invite-base resolver used by both the banner and
the roster routes). The engine keeps the roster *commands*, which are domain
logic. HTTP keeps only "extract bearer, call `identity`, rate-limit".

### 3. Two store traits for one store, chosen by phase (Medium)

Startup uses the sync `CampaignStore` (`session::start<S: CampaignStore>`).
The composition root then wraps the same `SqliteStore` in `AsyncSqliteStore`
for the actor (`S: AsyncCampaignStore + StoreBackup`). `AsyncSqliteStore`
also implements `StoreBackup` by locking the inner mutex synchronously on the
actor thread. So the backend keeps three ways to talk to one SQLite
connection: sync, async via `spawn_blocking` plus `Arc<Mutex<_>>`, and sync
backup through the same mutex. See
[`unit-engine.md`](unit-engine.md#2-ports-are-inconsistent-in-shape-medium):
since the actor already has a dedicated OS thread, a single sync store
called on that thread is simpler and equally isolated.

### 4. Two command input paths, two client vocabularies (Medium)

- HTTP decodes `CommandDto`, converts it to `Command` with `TryFrom`, and
  calls `AppHandle::execute`.
- The TUI builds engine `Command`s directly (`tui::state::CreateForm::command`,
  `tui::command::parse`, `handout_command`).
- HTTP roster routes build engine `Command`s directly too.

The TUI therefore reads and writes engine types (`EntityView`, `SheetView`
with the serde-free `DerivedSheet`, `ContentSummary`), while the web client
reads and writes protocol DTOs. The two frontends cannot share form or
formatting logic (`web::commands` vs `tui::command`, `web::format` vs
`tui::render`). Each new command needs two separate client builders. This is
visible today: casting exists in the TUI and engine, but not in the browser.

**Recommendation:** decide whether the TUI is an in-process privileged
client (fine, but then say so and keep it on engine types) or "just another
client". In the second case it should speak `CommandDto` and the `*Dto`
outputs, so that the command builders in `web::commands` (already
native-compilable) can move into a shared `localtt-client` crate used by
both. The second option also makes the TUI a free regression test for the
protocol.

### 5. The adapter crate bundles runtime and offline tooling (Medium)

`localtt-adapter` ships to production with:

- the SQLite store (runtime, needed);
- `IndexedSources`/snapshot reader (runtime, needed);
- `ChaChaRng` (runtime, needed);
- `MemoryStore` and `FixtureSource` (test doubles, public, not gated);
- `reference::import::open5e` (2.2k lines; offline conversion used only by
  the `localtt-content-convert` binary);
- `tokio` (only for `spawn_blocking` in `AsyncSqliteStore`).

So the server binary links the Open5e converter and the test fixtures.
`TODO.md` already mentions a split of the adapter by concern.

**Recommendation:** feature-gate first, because it is cheap: `import` behind
`convert` (required by the converter `[[bin]]`), `MemoryStore`/
`FixtureSource` behind `test-support`, and `AsyncSqliteStore`/tokio behind
`async`. Split crates later, if at all (`localtt-store-sqlite`,
`localtt-content`, `localtt-content-convert`).

### 6. Read path runs on the write actor, partly (Low)

Entity, campaign, feed and sheet reads queue on the single actor behind
writes (ARCH-8). Content reads bypass it (ARCH-11). `services::derived_sheet`
calls `ReferenceSource::get` *on the actor thread*, so a sheet read does
blocking content I/O (lazy `entries.jsonl` reads) inside the serialized
actor. This is negligible at party scale and consistent with "the actor owns
reads". But it means ARCH-11's "reference reads never queue behind SQLite
writes" holds only for search and entry reads, not for derivation. If it
ever matters, the actor can publish an `Arc` snapshot of the working set
after each commit and let reads run off-actor (the `Arc<RwLock<Arc<AuthIndex>>>`
pattern already exists for auth).

### 7. Error mapping lives in protocol, wrapping lives in server (Low)

`protocol::ErrorResponse` maps `EngineError`/`StoreFault`/`ContentFault` to
`HttpStatus` + `ErrorBody`. `server::http::ErrorResponse` is a newtype
around it with the same constructor set (`malformed`, `payload_too_large`,
...) so that it can implement axum's `IntoResponse`
(`crates/localtt-server/src/http/mod.rs:53`). The duplication is the price of
the orphan rule. It is fine, but the duplicated constructors could be
replaced by `From<ProtocolErrorResponse>` plus calls to protocol's
constructors.

## Doc drift

- ARCH-16 calls protocol "the wire contract"; see finding 1 and
  [`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high).
- ARCH-11 "reference reads never queue behind SQLite writes": true for search
  and entry reads, not for sheet derivation (finding 6).
