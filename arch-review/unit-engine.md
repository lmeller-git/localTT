# Unit: application (`localtt-engine`)

A single-crate unit. This file covers the engine's contract with its
neighbours: the ports it owns, the surface it offers drivers, and what leaks
across. The internal module structure is in
[`crate-engine.md`](crate-engine.md).

## Contract today

**Inbound (driving) surface**, used by server, protocol and TUI:

- `executor::{Executor, AsyncExecutor, Executed}`: the write path.
- `commands::{Command, RollSpec, StatusSpec, ..., CommandEnv, Event, Transition, apply}`
  and five free "compatibility" helpers (`apply_damage`, `heal`, ...; ENG-21).
- `services::{list_entities, get_entity, campaign_view, admin_roster, derived_sheet, feed_after}`:
  the read path over `&dyn WorkingSet`.
- `authz::{can_read, can_write, view_of, view_of_campaign, entry_visible, ...}`
  and the view types.
- `rules::{derive, roll_parts, DerivedSheet, ...}` and `dice::{parse, validate, compose, roll}`.
- `state::{WorkingSet, WorkingSetMut, LoadedCampaign, EntityHeader}`.
- `export::ExportBundle`, `error::{EngineError, Warning, WarningCode, ElementRef}`.

**Outbound (driven) ports**, implemented by the adapter:

- `ports::store::{CampaignStore, AsyncCampaignStore, StoreBackup}` +
  `CampaignSnapshot`, `StatePatch`, `StoreFault`.
- `content::ReferenceSource` (+ the content model).
- `ports::rng::Rng`.
- `commands::CommandEnv` (implemented by the server, wrapping the adapter's RNG
  and reference source).

## Findings

### 1. The inbound surface has no "front door"; everything is public (High)

Every module is `pub` (`src/lib.rs`), and so the engine has several
equivalent entry points with different guarantees:

| Path | Authorization | Persists | Notes |
|---|---|---|---|
| `Executor::execute_as` | yes | yes | the intended client path |
| `Executor::execute` | **no** | yes | "trusted system path" |
| `commands::apply` | **no** | no | returns a `Transition`, which can be turned into a `StatePatch` |
| `commands::apply_damage`, `heal`, ... | **no** | no | ENG-21 compatibility helpers |
| `AsyncExecutor::*` | as above | yes | duplicate of `Executor` |

engine.md section 2 says "every client mutation must use `execute_as`".
That is enforced by convention only. Today the only driver (the actor) does
the right thing. But the HTTP roster routes construct engine `Command`s
directly (`crates/localtt-server/src/http/routes.rs:302`), and so does the
TUI (`tui/state.rs` `CreateForm::command`). Any future driver could pick the
wrong door.

**Recommendation:** make the unauthenticated paths explicit. Either put them
behind a capability type (`SystemActor` token constructible only by the
composition root, passed to `execute_system`), or gate them behind
`#[doc(hidden)]`/a `test-support` feature. Make `commands::apply` and the
ENG-21 helpers `pub(crate)` or feature-gated. They exist for the frozen target
suite, which can enable the feature.

### 2. Ports are inconsistent in shape (Medium)

- `CampaignStore` and `AsyncCampaignStore` duplicate each other. The async
  one exists only because the server's actor wants to `await` a
  `spawn_blocking` store. Everything else in the engine is sync.
- `ReferenceSource` stays sync by decision (CONTENT-12), and `Rng` is sync.
- `CommandEnv` is a port-of-ports: wall clock + `&dyn ReferenceSource` +
  `roll(&RollPlan)`, with default methods that "fail closed". A forgotten
  override therefore compiles and fails at runtime, by design for tests.
- `StoreBackup` is a port the engine never calls (its own doc says so). It is
  an adapter capability that the composition root uses, and it lives in the
  engine only because it is shaped like the store.

**Recommendation:**
- Keep one store port. The actor already runs on its own thread with its own
  runtime, and the single writer is the actor. A sync `CampaignStore` called
  via `spawn_blocking` from the actor (or simply called inline, since the
  actor thread *is* a dedicated blocking thread) removes `AsyncCampaignStore`,
  `AsyncExecutor`, `AsyncSqliteStore`, `OwnedStatePatch` and the
  `async-trait` dependency. ARCH-12 says the motivation is to keep SQLite off
  runtime workers. A current-thread runtime on a dedicated thread has no
  other workers to protect, except for the content and read work that
  already bypasses it.
- Move `StoreBackup` to the adapter (or to the server), where its only callers
  are.
- Split `CommandEnv` into its parts (`Clock`, `&dyn ReferenceSource`,
  `&mut dyn Rng`), passed as a small struct by reference. Drop the default
  methods, so a missing capability is a compile error. Tests can build an
  env with explicit fakes.

### 3. The engine owns transport-ish formats (Medium)

The engine has `serde` as a dependency for three reasons, none of them
domain logic:

- `authz::view` types derive serde and are the HTTP shape (see
  [`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high));
- `content::{ContentEntry, ContentData, ...}` derive serde, and adapter
  snapshots plus protocol DTOs reuse them;
- `export::ExportBundle` is a file format with a `format` and
  `format_version` envelope, while decoding it is in the adapter
  (`store::export::decode_bundle`).

The engine is "pure logic plus orchestration" (lib doc). File and wire
formats are adapter and protocol concerns. Moving the export envelope to the
adapter and the view serde to protocol would make the engine serde-free
except through core's types.

### 4. Ambient nondeterminism crosses the port boundary (Medium)

`CommandEnv::now()` exists so that commands are deterministic given an env.
ENG-27 even pins "one clock reading per transition". But handlers mint
element ids with `StatusId::new()`, `SpellEntryId::new()` and so on (for
example `commands/casting.rs:195`, `commands/spells.rs:40`), which read the
OS clock and RNG through `uuid`. Replaying the same command log against the
same env therefore yields different documents. This matters for the
"event log / undo" item in RFC-0001 section 6, and it already weakens
golden-output tests.

**Recommendation:** add `fn mint_id(&mut self) -> Uuid` (or an `IdSource`
port) to the command environment and route every handler through it. See
also [`unit-core.md`](unit-core.md#4-id-minting-is-ambient-low-but-crosses-the-unit-boundary).

### 5. Read services and writes take different state handles (Low)

Reads take `&dyn WorkingSet` (flat functions, ENG-55). Writes take an
`Executor` that owns `Box<dyn WorkingSetMut>`. The server therefore reaches
into `Executor::state()` or holds the boxed state between commands
(`into_parts`). This is fine, but it explains why the server's actor has to
juggle `Option<Box<dyn WorkingSetMut>>`. A single `Engine` façade that owns
the state and env and exposes `execute_as(&mut store, ..)` plus the read
services as methods would give drivers one object to hold. See
[`crate-engine.md`](crate-engine.md#1-executor-lifetime-shaped-by-the-frozen-suite-medium).

## Doc drift

- `docs/architecture.md` section 2 lists `engine::export` as a port; it is a
  data type.
- engine.md section 1 says "Ports are object-safe traits owned by the engine
  and implemented by `localtt-adapter`". `CommandEnv` is implemented by the
  server, and `StoreBackup` is never consumed by the engine.
