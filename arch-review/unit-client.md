# Unit: client (`web/` + `localtt-protocol`)

The browser client is a nested Leptos CSR workspace that consumes protocol
(and core) and talks to the backend through REST and one WebSocket. This
file covers the client/protocol/backend boundary. Web internals are in
[`crate-web.md`](crate-web.md), and protocol internals in
[`crate-protocol.md`](crate-protocol.md).

## Shape

```
web (wasm32)                              backend
 app.rs  --api_get::<T>(url::*_path())-->  axum routes (string literals)
         --api_post(CommandDto)--------->  POST /api/v1/commands
         <--------- WS StreamEventDto ---  /ws?token=
 commands.rs : drafts -> CommandDto
 format.rs   : EntityView / SheetViewDto -> text
 url.rs      : path builders, token parsing
       |
       v
 localtt-protocol --> localtt-engine --> localtt-core
            \________________________________/
                  all linked into the WASM bundle
```

## Findings

### 1. The client links the application layer (High)

See [`00-overall.md`](00-overall.md#2-the-client-links-the-engine-high). From
the client's side: the bundle contains the engine's executor, commands,
rules, authz and services. The client actually uses `EntityView` and
friends (engine `authz`), `ContentKind`/`ContentData` (engine `content`) and
`parse_dice` (engine `dice`). This costs bundle size (the release profile is
`opt-level = "s"` with LTO, which removes some of it), and it means a change
to engine internals rebuilds and re-tests the client. More importantly, the
client's compile-time contract is "whatever the engine's public types are",
not a deliberate API.

### 2. No typed endpoint contract (High)

The HTTP surface is defined three times, by convention:

- server: route strings in `crates/localtt-server/src/http/routes.rs`, with
  handler signatures giving request and response types;
- client: path builders in `web/src/url.rs` (`entity_path`, `sheet_path`,
  `feed_path`, `roster_path`, `invite_path`, ...) plus the response type
  picked at each call site (`api_get::<SheetViewDto>(&sheet_path(id), ..)`);
- docs: the route table in `docs/architecture.md` section 6.

Nothing ties a path to its method, query parameters and response type.
Renaming a route, changing a response DTO, or changing a query parameter
(`kind=` vs `kinds=`) compiles on both sides and fails at runtime, where only
the browser E2E suite can catch it. RFC-0001 section 6 plans "generated
OpenAPI/JSON Schema, plus generated TypeScript types". None of that exists.

**Recommendation:** add an endpoint description to protocol. For example a
trait per endpoint, or a module of `const`s plus typed request/response
pairs:

```rust
pub trait Endpoint { const METHOD: Method; type Path; type Query; type Response; fn path(&Self::Path) -> String; }
pub struct GetSheet;  impl Endpoint for GetSheet { type Response = SheetViewDto; /* ... */ }
```

The server's router and the web client's `api_*` helpers both take
`Endpoint`s, so path/response drift becomes a compile error. Generating
OpenAPI later (for third-party clients) then has a single source.

### 3. Event stream is id-only, so every event costs a refetch round trip (Medium, by design)

`StreamEventDto` carries ids (ARCH-9/15). On `EntityChanged` the client
refetches the entity, and on `CampaignChanged` the campaign. The design is
correct for redaction: each viewer refetches through its own authorization.
The cost is one REST round trip per event per client, plus a full resync on
`Lagged` or reconnect. ARCH-15 notes "payload pushes remain a later
optimization". The architectural consequence today: the client has no local
store keyed by id with revisions. `AppState` holds `entities: Vec<EntityView>`
and replaces it wholesale on `refresh_entities` (see
[`crate-web.md`](crate-web.md)). A per-id cache with `rev` would enable both
targeted refetches and, later, payload pushes without restructuring.

### 4. Command construction is duplicated across clients (Medium)

`web::commands` (drafts to `CommandDto`, native-compilable, tested) and
`server::tui::command` / `tui::state` forms (drafts to engine `Command`)
implement the same input parsing (amounts, quantities, clock units, dice
strings, item state) for two vocabularies. See
[`unit-backend.md`](unit-backend.md#4-two-command-input-paths-two-client-vocabularies-medium).
A `localtt-client` crate (depending on protocol only) holding
`commands`, `format` and `url` would serve both frontends and any future one.
`web/src/lib.rs` already separates exactly these modules as
"pure, compile natively".

### 5. Client-minted ids and full documents on create (Medium)

Because `CreateEntity` takes a full `AnyEntity`, the browser mints UUIDv7
entity and element ids (needs `uuid/js`) and fills storage fields such as
`schema_version` and timestamps, which the engine then overwrites. See
[`00-overall.md`](00-overall.md#4-commands-mix-intents-with-whole-document-writes-medium).

### 6. Version skew between `web/dist` and the server is unguarded (Low)

`web/dist` is built separately (Trunk, gitignored) and served from disk with
`--web-dir`. A server rebuilt without rebuilding `dist`, or pointed at an
older build directory, serves a client compiled against a different
protocol. `HealthDto`
has a version, but the client does not compare it. Embed a protocol version
constant in protocol, return it in health, and have the client refuse or
warn on mismatch at sign-in.

## Doc drift

- `docs/architecture.md` section 2: "`web` ... depends on `protocol` and
  `core` only". It also depends, transitively, on the engine.
- RFC-0001 section 6 "Other frontends": a generated schema and types are
  planned, but none exists, and nothing in `TODO.md` tracks it (worth adding).
