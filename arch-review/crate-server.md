# Crate: `localtt-server`

Cross-crate concerns (identity spread, protocol split, two client
vocabularies, store traits) are in [`unit-backend.md`](unit-backend.md).

## Module map

| Module | Role | Public? |
|---|---|---|
| `app` | `AppHandle` (async façade), private `Actor`, `EventStream`, `ContentQuery` | pub |
| `session` | campaign bootstrap/load over sync `CampaignStore` (`start`, `CreateCampaign`, `StartError`) | pub |
| `env` | `ServerEnv: CommandEnv` (wall clock + `ChaChaRng` + `Arc<dyn ReferenceSource>`) | pub |
| `content` | runtime content loading (`load -> RuntimeContent`), `EmptySource` | pub |
| `config` | `DataPaths`, DM-key path, `StagedSecret`, `CampaignLock`, `ConfigError` | pub |
| `identity` | `AuthIndex`, `Viewer`, `hash_token` | pub |
| `error` | `AppError` | pub |
| `http` | `serve`, `ServerConfig`, `ServerHandle`, `ServerToken`; private router, routes, auth, ws, request id | pub (narrow) |
| `tui` | `run`, `install_panic_hook`, plus pub `state`, `render`, `command` | pub, feature `tui` |
| `protocol` | re-export of `localtt_protocol` | pub |
| `bin/localtt.rs` | CLI, composition, LAN detection, DM-key planning, banner | binary |

## Findings

### 1. The library's public API is its entire implementation (Medium)

Every module is `pub`, including `tui::state` (`TuiState`, `TuiMsg`,
`Effect`, the forms), `tui::render::draw`, `tui::command::parse`, `config`,
`session` and `env`. The consumers are the binary and the integration tests
(`localtt-integration`, `default-features = false`). The AGENTS.md rule ("no
`pub` on items that are not exported via the public API") is satisfied
formally, because they *are* exported. But the result is a large semver-
relevant surface that nobody outside the workspace uses.

`http` is the counter-example: a narrow public face (`serve`, `ServerConfig`,
`ServerHandle`, `ServerToken`) with private internals. Apply the same
discipline elsewhere: `tui` should expose `run` and `install_panic_hook`
(tests use the reducer through `#[cfg(test)]`), and `app` should expose
`AppHandle` and `EventStream`. A `pub mod compose` (see finding 2) would hold
what the binary needs.

### 2. Composition logic is in the binary (Medium)

`bin/localtt.rs` holds `open_session` (paths, lock, store, backup policy,
`session::start`, actor start), `start_http`, `resolve_dm_key`/`plan_dm_key`/
`commit_dm_hash`, LAN discovery (`lan_addresses`, `default_route_ip`,
`is_lan_ip`, `prefer_address`), `player_urls`, `normalize_lan_host` and the
banner. ENG-5 placed composition in the binary to avoid a wiring-only crate
"so a future headless CLI can reuse `build_app`". But `build_app` does not
exist, and the integration harness (`tests/support/server.rs`) has to
re-compose the server by hand.

**Recommendation:** move composition into a library module
(`compose::{open_session, Session, start_http}`), move DM-key planning into
`identity`, and move LAN discovery next to `http::lan_origins` (one
`net` module that owns interface detection, origins and invite bases). The
binary keeps CLI parsing and printing. The integration harness then uses the
same composition as production.

### 3. `AppHandle` mixes the application façade with auth transport (Medium)

`AppHandle` is the single seam over the actor: execute, reads, subscribe,
save, stats, shutdown. It also exposes `auth_index()` (an
`Arc<RwLock<Arc<AuthIndex>>>` snapshot rebuilt by the actor after *every*
committed command) and `subscribe_with_token` (token-hash-bound streams for
revocation). As a result:

- the actor knows about credentials: it rebuilds the auth index, tracks an
  `auth_degraded` flag, and revokes subscribers by token hash;
- HTTP middleware reads auth state from the app handle, not from an
  identity service.

Coupling revocation to the actor is justified (it must happen in commit
order, and the actor owns subscribers). Rebuilding the index on every
command is not: only roster commands change it, and `Executed.events`
already carries `CampaignChanged`. Consider an `identity::Registry` owned by
the actor, updated only on `CampaignChanged`, with `AppHandle::auth()`
returning it. That keeps credentials behind one type (see
[`unit-backend.md`](unit-backend.md#2-identity-is-spread-over-five-places-high)).

### 4. Startup is temporally coupled across `session` and `app` (Low)

`AppHandle::start` panics if the roster has duplicate seat ids or token
hashes, on the premise that `session::start` already validated the roster
("the caller passed a roster validated by `session::start`"). That is a
precondition enforced only by call order. Return `StartedCampaign` from
`session::start` as a validated newtype that only `session` can construct,
and make `AppHandle::start` take it. The panic then becomes impossible.

### 5. `env` and `content` are thin and depend on concrete adapters (Low)

`ServerEnv` hard-codes `ChaChaRng` (a concrete adapter type) next to an
`Arc<dyn ReferenceSource>`. `content::EmptySource` duplicates the engine's
private `EmptyReference`. Both modules are composition details. They would
sit naturally in the `compose` module from finding 2, with `ServerEnv` taking
`Box<dyn Rng>`.

### 6. HTTP adapter structure is sound (note)

`http::{mod, routes, auth, ws, request_id}` cleanly separates config and
lifecycle (`mod`), the route table and handlers (`routes`), policy
middleware (`auth`: origin, token, rate limit), streaming (`ws`) and tracing
(`request_id`). Handlers map DTOs to `AppHandle` calls and engine errors to
`ErrorResponse` through protocol. Nothing to change architecturally, except
that the roster routes contain invite-minting policy that belongs in
`identity` (see unit finding 2).

### 7. TUI structure is sound, but it speaks engine types (note)

The reducer/renderer/task split (ARCH-10) is clean and testable. Its
vocabulary is engine types rather than protocol DTOs; see
[`unit-backend.md`](unit-backend.md#4-two-command-input-paths-two-client-vocabularies-medium).
`tui/state.rs` (1.8k lines) holds the forms, modes, browser state and the
reducer. Splitting out `forms.rs` would mirror the `web::commands` module.

## Doc drift

- `src/lib.rs`: "The browser client is the next layer". It shipped (M4c).
- ENG-5: `build_app` does not exist.
