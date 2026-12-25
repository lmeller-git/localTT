# Crate: `localtt-integration` (dev-only)

Reviewed mainly for how it couples to the production crates.

## Shape

- `src/` (production-compiled, depends only on `core`): `fixtures` (golden
  characters, `party()`), `roundtrip` (`to_json`/`from_json`), private `ids`.
- `tests/`, with `engine`, `adapter` and `server` (no default features) as
  dev-dependencies:
  - engine contract suites: `engine_target`, `rules_target`, `dice_target`,
    `authz_target`, `trading_target`, `coin_trading_target`, `content_target`,
    `identity_target`, `store_target`, `properties`;
  - whole-stack: `scenarios`, `session_e2e`, `creation_e2e`, `inventory_e2e`;
  - browser: `browser_e2e`, `ui_snapshots` (ignored; geckodriver + built
    `web/dist`);
  - `support/`: in-process server, WebDriver harness, journey/scenario DSL.

## Findings

### 1. The crate has three jobs (Medium)

1. **Test kit**: golden fixtures in `src/fixtures.rs`, in production
   compilation so that the tests can import them.
2. **Engine contract suite**: the `*_target.rs` files are the "frozen target
   suite" that several engine decisions are shaped around (ENG-28/29: "avoids
   a call-site sweep across the frozen target suite"). They test one crate
   (the engine) from outside it.
3. **System and browser E2E**: full server plus browser.

Mixing them has two architectural effects:

- The engine's public API is held in place by tests in another crate. The
  executor shape, the public `commands::apply` and the ENG-21 helpers are
  public partly *because* this crate calls them (see
  [`crate-engine.md`](crate-engine.md#1-executor-lifetime-shaped-by-the-frozen-suite-medium)).
  Contract tests that pin behaviour are valuable. Contract tests that pin
  *call shapes* turn test convenience into public API.
- The fixtures cannot be used by the engine's or adapter's own unit tests
  (that would be a dev-dependency cycle, ARCH-7). So `engine/src/**` has its
  own `wizard()`, `campaign()`, `statblock()` helpers in at least eight
  modules, plus more in the server.

**Recommendation:**
- Move `fixtures` + `roundtrip` (and the id helpers) into a
  `localtt-testkit` crate that depends on `core` only. Engine, adapter,
  server and integration tests can all dev-depend on it without a cycle,
  because testkit depends only on core. ARCH-7 was waiting for "a second
  consumer"; there are now several.
- Move the pure engine contract suites (`*_target.rs` that only use
  engine + memory store) into `crates/localtt-engine/tests/`, next to
  `properties.rs`. Keep the cross-crate and browser suites here.

### 2. The test harness re-composes the server by hand (Medium)

`tests/support/server.rs` builds `SqliteStore` -> `AsyncSqliteStore` ->
`ServerEnv::with_rng` -> `AppHandle::start` -> `serve` itself, and skips the
binary's lock, DM-key and LAN handling. The browser suites therefore test a
composition that is *similar to* production, not the production one. This
follows from [`crate-server.md`](crate-server.md#2-composition-logic-is-in-the-binary-medium).
A library `compose` module would let the harness call the same code with
test parameters (temporary paths, a fixed seed, no DM-key file).

### 3. Browser tests depend on a build artefact outside Cargo (Low)

`browser_e2e` and `ui_snapshots` need `web/dist` built by Trunk from the
nested workspace. The dependency is expressed only in `justfile` recipes
(`just e2e`, `just ui-shot`), not in the crate. That is acceptable for
ignored tests. But the crate is effectively the integration point between
the two Cargo workspaces, so its DESIGN.md should state the build
prerequisite.

## Doc drift

- DESIGN.md section 1: "it adds no rules and no I/O". The test suites run
  servers, open SQLite files and drive a browser. The statement is true for
  `src/` only.
- `src/lib.rs`: "(and, as they land, `localtt-engine` and `localtt-adapter`)".
  They have landed.
