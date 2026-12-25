# Overall architecture

## As built

```
                       web (WASM, nested workspace)
                        |            \
                        v             v
   integration  --> server ------> protocol ---> engine ---> core
   (dev only)        |   \                         ^          ^
                     |    `-----> adapter ---------'----------'
                     `----------------------------------------^
```

Effective dependency edges (from the manifests):

| Crate | Depends on | Transitively pulls in |
|---|---|---|
| core | serde, serde_json, uuid(v7), thiserror | - |
| engine | core, serde, async-trait, thiserror | core |
| protocol | engine, core, serde | engine, core |
| adapter | engine, core, rusqlite, tokio(rt), rand_chacha, getrandom | engine, core |
| server | protocol, engine, adapter, core, axum, tokio, ratatui (opt) | everything |
| web | protocol, core (+ leptos, gloo on wasm32) | **engine**, core |
| integration | core (+ dev: engine, adapter, server) | everything |

The layering is a clean hexagon *on the write path*: the server drives the
engine, the engine owns its ports, and the adapter implements them. The *read
and transport path* is less clean, and that is where most of the structural
findings below come from.

## Data flow

**Write:** client -> `CommandDto` (protocol) -> `TryFrom` -> `Command` (engine)
-> `AppHandle::execute` (server) -> actor -> `AsyncExecutor::execute_as` ->
authz pre-check -> `commands::apply_as` -> `Transition` -> `StatePatch` ->
`AsyncCampaignStore::apply` (adapter, spawn_blocking) -> `WorkingSetMut::apply`
-> `Executed { warnings, events }` -> actor projects `CommandOutcome` for the
actor and an id-only `StreamEvent` per subscriber -> `CommandOutcomeDto` /
`StreamEventDto` (protocol) -> wire.

**Read:** client -> REST -> `AppHandle::{list_entities, get_entity, sheet, feed_after, ...}`
-> actor -> `engine::services::*` over `&dyn WorkingSet` -> `authz::view_of`
-> `EntityView` (engine type, serde) -> wire.

**Content:** client -> REST -> `AppHandle::search_content` -> shared
`Arc<dyn ReferenceSource>` on the blocking pool (bypasses the actor) ->
`ContentSummary`/`ContentEntry` (engine types) -> `*Dto` (protocol, partly
wrapping engine types) -> wire.

## Findings

### 1. Wire contract ownership is split across three crates (High)

ARCH-13/16 says `localtt-protocol` "gives the wire contract one owner". In
practice the JSON that crosses HTTP is defined in three places:

- **core**: every core type is serialized as-is. `CommandDto::CreateEntity`
  carries a full `Box<AnyEntity>`
  (`crates/localtt-protocol/src/command.rs:157`), and inventory commands carry
  `InventoryItem`. Core's serde shape is versioned for *storage* (schema
  versions, migrations), but nothing versions it for *transport*.
- **engine**: `authz::view` types (`EntityView`, `StatblockView`,
  `CampaignView`, `FeedEntryView`, roster views) derive `Serialize`/`Deserialize`
  in the engine (`crates/localtt-engine/src/authz/view.rs:53` onward) and are
  re-exported unchanged by protocol (`crates/localtt-protocol/src/lib.rs`).
  `ContentEntryDto.data` is the engine's `ContentData`
  (`crates/localtt-protocol/src/content.rs:68`), even though the comment on
  `SpellDataDto` says the point is "without coupling to the engine payload".
- **protocol**: hand-written DTOs for commands, warnings, events, errors, the
  derived sheet and content summaries.

So the rule "engine types stay serde-free, protocol mirrors them" is applied
to the sheet, events, warnings and commands, but not to views or content. The
consequences:

- A refactor inside `engine::authz` is an HTTP API change. Nothing in the type
  system flags it, only protocol's golden tests.
- The engine needs `serde` for transport reasons, and `web` has to link the
  engine to get those types (finding 2).
- A future non-Rust client (the RFC's "generated OpenAPI / TypeScript types")
  has no single crate to generate from.

**Recommendation:** choose one policy and apply it everywhere. The cheaper,
consistent option is to make protocol the *only* serde boundary for transport.
Move the view shapes into protocol as DTOs with `From<engine view>` impls, as
is already done for `DerivedSheet`. Then drop serde from the engine's view and
content types. Core types may still appear inside DTOs as value types, but
state explicitly that their serde shape is then also an API contract, and pin
it in protocol's golden tests. If views stay engine-owned, document that the
engine's `authz::view` module is wire contract (it is today, de facto).

### 2. The client links the engine (High)

`web` depends on protocol and core only directly, but protocol depends on the
engine, so the WASM bundle compiles in the executor, commands, rules, dice,
authz and services. The client needs only:

- view types (finding 1);
- `parse_dice` (`crates/localtt-protocol/src/lib.rs`, a thin wrapper over
  `engine::dice::parse`);
- `ContentKind`/`ContentData` from `engine::content`.

`docs/architecture.md` section 2 ("depends on `protocol` and `core` only; it
never links the server or its runtime") is literally true but misleading. The
real boundary, "the client does not depend on the application layer", is
violated.

**Recommendation:** once protocol owns its DTOs, it no longer needs the engine
at runtime. Put the `From<engine::X>` conversions behind a protocol feature
(for example `engine`, enabled by the server, disabled by web), or move them
into the server. If clients should share the dice grammar, move the
parser/validator into core (the AST already lives there) or into a small
`localtt-dice` crate.

### 3. Three "contract" layers, each versioned differently (Medium)

| Contract | Owner | Versioning |
|---|---|---|
| Persisted documents | core types | `SchemaVersion` + adapter migrations |
| Export bundle | engine `export::ExportBundle` | `format_version` |
| HTTP/WS | protocol (+ core + engine, see 1) | `/api/v1` path prefix only |
| Content snapshots | adapter `reference::snapshot` | `CURRENT_SNAPSHOT_VERSION` |

Every one of these makes sense locally. What is missing is a stated relation
between them. Core's serde shape belongs to both the storage contract and the
transport contract. A minor schema bump that adds a storage field therefore
also changes the API, and the API has no version negotiation. Health exposes
a version, but nothing checks it.

**Recommendation:** document, in `docs/architecture.md`, which contract each
core type belongs to. Add a protocol version to `HealthDto` that the client
checks at sign-in. That is cheap insurance for the "web/dist built from an
older checkout" failure mode.

### 4. Commands mix intents with whole-document writes (Medium)

RFC-0001 2 and architecture section 5: "Writes are intents, not whole-document
replacement". `CreateEntity` is the exception. The client sends a full
persisted `AnyEntity` document with a client-minted id, `schema_version`,
`created_at`, `updated_at`, `rev` and `acl`. The engine then validates and
re-stamps it (`crates/localtt-engine/src/commands/creation.rs`). As a result:

- the persisted type is the input type, so every storage-only field is client
  surface;
- clients must mint UUIDv7 ids (this is why `web` needs `uuid/js`);
- validation is "reject what the client should not have set" rather than "the
  input type cannot express it".

**Recommendation:** add a `NewEntity`/`EntityDraft` input type (kind, name,
owner, parent, body) and let the engine mint the id. This also gives the
command DTO layer an input type that is independent of the storage schema.

### 5. Composition is spread between library and binary (Medium)

ENG-5 places the composition root in `src/bin/localtt.rs` (944 lines). Beyond
wiring, the binary contains LAN interface detection, invite-URL selection
(`player_urls`), DM-key lifecycle planning (`plan_dm_key`, `commit_dm_hash`)
and banner rendering. The library meanwhile exposes its whole internal surface
as `pub`: `config`, `session`, `env`, `content`, `identity`, `tui::state`,
`tui::render`, `tui::command`. Its only consumers are the binary and the
integration tests.

The result is backwards. Policy that should be testable library code sits in
the binary, and modules that should be internal are public API. ENG-5 also
mentions a reusable `build_app`, which does not exist. See
[`crate-server.md`](crate-server.md) and [`unit-backend.md`](unit-backend.md).

### 6. Cross-cutting concerns without a single owner (Medium)

- **Identity / credentials**: see [`unit-backend.md`](unit-backend.md#2-identity-is-spread-over-five-places-high).
- **Determinism**: `CommandEnv` injects wall time and dice, but ids are minted
  ambiently. See [`crate-engine.md`](crate-engine.md).
- **Patch validation**: the engine asserts patch shape (`assert_patch_shape`,
  panicking) and the adapter re-validates it (`store::validate_shape`,
  returning `InvalidPatch`). This is defensible as defense in depth, but the
  rule set is written twice and can drift. Put the predicate on `StatePatch`
  in the engine (`StatePatch::validate() -> Result`) and call it from both
  sides.
- **Empty reference source**: two copies, `engine::commands::EmptyReference`
  (private) and `server::content::EmptySource` (public).

### 7. Ruleset extensibility exists only as a stored tag (Medium)

`RulesetId` sits on every entity and on the campaign. The RFC future-proofing
table lists "2024 edition: ruleset ID on every entity, ruleset data bundles,
minimal hooks interface". No engine code reads the ruleset: `rules::derive`,
`rules::tables` and the class tables are hard-coded 5e 2014. There is no seam
(trait or module boundary) where a second ruleset would plug in. Combined with
core's 5e-specific types (see [`unit-core.md`](unit-core.md)), adding a second
ruleset today means changing core, engine and protocol at once. Not urgent,
but the stored tag gives a false impression of readiness.

### 8. Doc drift (overall)

- `docs/architecture.md` section 2 lists `engine::export` among the ports. It
  is a serde data type (`ExportBundle`), not a port. `SheetExporter`/
  `SheetImporter` do not exist yet.
- `docs/architecture.md` section 2 says protocol has "no HTTP ... dependency".
  True for crates, but protocol defines `HttpStatus` and maps engine errors to
  HTTP status codes, so it is HTTP-shaped. That is fine, but say so.
- `docs/architecture.md` section 2 says web depends on protocol and core only
  (see finding 2).
- ENG-5 references a `build_app` that does not exist.
- `crates/localtt-server/src/lib.rs` doc: "The browser client is the next
  layer". It has shipped.
- `crates/localtt-core/DESIGN.md` section 1 and ARCH-2 say "no I/O", but
  `Id::new()` reads the system clock and OS randomness (UUIDv7). This is minor
  in practice, but it is why the WASM build needs `uuid/js`. See
  [`crate-core.md`](crate-core.md).
