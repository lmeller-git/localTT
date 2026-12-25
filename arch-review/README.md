# Architecture review: localtt

External architecture review, top-down, stopping at module level. Scope: the six
workspace crates plus the nested `web/` client. Implementation details are out
of scope. The review looks at crate and module splits, type and data flow, API
design, and the interactions within and between crates. Each finding is judged
on its own merits and, where relevant, against the documented design
(`RFC-0001`, `docs/*.md`, `crates/*/DESIGN.md`).

Reviewed at commit `2b4bd0e` (main), 2026-11-23.

## Files

| File | Scope |
|---|---|
| [`00-overall.md`](00-overall.md) | Whole-system architecture: layering, dependency graph, contract ownership, cross-cutting data flow |
| **Encapsulation units** | |
| [`unit-core.md`](unit-core.md) | Domain unit (`localtt-core` alone, meant to be reusable by different engines) |
| [`unit-engine.md`](unit-engine.md) | Application unit (`localtt-engine`) |
| [`unit-backend.md`](unit-backend.md) | Backend/server unit (`localtt-server` + `localtt-adapter` + `localtt-protocol`) |
| [`unit-client.md`](unit-client.md) | Client unit (`web/` + `localtt-protocol`) |
| **Crates** | |
| [`crate-core.md`](crate-core.md) | `localtt-core` internals |
| [`crate-engine.md`](crate-engine.md) | `localtt-engine` internals |
| [`crate-protocol.md`](crate-protocol.md) | `localtt-protocol` internals |
| [`crate-adapter.md`](crate-adapter.md) | `localtt-adapter` internals |
| [`crate-server.md`](crate-server.md) | `localtt-server` internals |
| [`crate-web.md`](crate-web.md) | `web/` (`localtt-web`) internals |
| [`crate-integration.md`](crate-integration.md) | `localtt-integration` (dev-only), mainly how it couples to the rest |

The unit files cover the boundaries between crates. The crate files cover the
module structure inside each crate. Core and engine are each a single-crate
unit, so their unit files are short and focus on the unit's contract with the
outside world.

## Severity scale

- **High**: a structural problem that already causes coupling or contract
  ambiguity, or that will make a planned feature (from the RFC or `TODO.md`)
  expensive to build.
- **Medium**: a design smell with concrete cost: duplication, a leaky
  abstraction, or an API that invites misuse.
- **Low**: a naming, placement or consistency issue that is cheap to fix.
- **Doc drift**: the documentation and the code disagree.

## Top findings (cross-file summary)

1. **Nobody owns the wire contract.** It is spread across three crates.
   Core's serde types travel as-is: commands embed full `AnyEntity` documents
   and inventory items. The engine's `authz` view types and `ContentData`
   derive serde and are re-exported by protocol as wire types. Protocol owns
   only the remaining DTOs. So a change inside the engine silently changes the
   HTTP API, and the DTO policy (ARCH-13/14) is applied to half the surface.
   See [`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high).
2. **Core is a D&D 5e (2014) model, not a ruleset-neutral domain.** The
   requirement that core be usable by different engines is not met. Stat keys,
   skills, CR, spell slots, the statblock shape, the closed `ViewField` set and
   5e feed payloads are all fixed enums in core. `RulesetId` is stored on every
   entity, but nothing dispatches on it. See [`unit-core.md`](unit-core.md).
3. **The client depends on the engine.** `web -> protocol -> engine`, so the
   WASM bundle links the whole rules/command engine, only to get view types
   and the dice parser. The documented rule ("web depends on protocol and core
   only") holds only for direct dependencies. See
   [`unit-client.md`](unit-client.md).
4. **The executor API was shaped by the frozen test suite, not by its one
   production caller.** The executor borrows the store, so the actor rebuilds
   it per command and recovers its state with `into_parts`. The sync and async
   executors duplicate each other, and the unauthenticated `execute`/`apply`
   paths are public. See [`crate-engine.md`](crate-engine.md).
5. **Identity is spread over five places.** These are `core::TokenHash`, the
   engine roster commands, `server::identity`, `server::http::auth::ServerToken`,
   and the DM-key planning in the `localtt` binary. See
   [`unit-backend.md`](unit-backend.md).
6. **Ambient nondeterminism in the engine.** Wall time and dice are injected
   through `CommandEnv`, but element ids are minted with `Id::new()` (UUIDv7
   from the system clock and OS RNG) inside command handlers. Entity ids are
   minted by clients. See [`crate-engine.md`](crate-engine.md).
7. **The client has no typed API contract.** Routes are string builders in
   `web::url`, the response type is chosen at each `api_get::<T>` call site,
   and the server's routes are separate string literals. The RFC's planned
   generated schema does not exist. See [`unit-client.md`](unit-client.md).

## What is good

Credit where due, so the findings are read in proportion:

- The hexagonal direction (engine owns ports, adapter implements them, server
  composes) is real and holds in the manifests.
- The command model is sound: typed intents to a pure `Transition`, then
  persist before publish. It makes the single-writer actor simple and gives
  the engine excellent testability.
- `view_of` as the only egress point, id-only stream events with a refetch
  through the viewer's own authorization, and "Forgotten" for ACL narrowing:
  this is the right shape for a redaction-heavy product.
- Schema versioning, document migrations and the load gate are designed in
  from day one and sit in the right layer (adapter).
- The decision log is unusually thorough. Most findings below are trade-offs
  that are already recorded there. This review argues that some of them have
  stopped paying off.
