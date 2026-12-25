# Crate: `localtt-web` (`web/`)

Boundary concerns (engine linkage, no typed endpoints, duplicated command
builders) are in [`unit-client.md`](unit-client.md).

## Module map

| Module | Target | Role |
|---|---|---|
| `commands` | native + wasm | form drafts (`CharacterDraft`, `ItemDraft`, `SpellDraft`, `SlotDraft`, ...) to `CommandDto`; input parsers |
| `format` | native + wasm | view/DTO to display strings |
| `url` | native + wasm | API path builders, WS URL, token/fragment parsing |
| `http` | wasm | `api_get`/`api_post`/`api_delete` over gloo; `WebError` |
| `app` | wasm | everything else: `AppState`, session lifecycle, all components, all async loaders, the stream watcher |

The pure/impure split is the right one: anything testable without a browser
lives outside `app` and compiles natively. The problem is that `app` is the
rest of the application.

## Findings

### 1. `app.rs` is a 4.5k-line monolith (High)

`app.rs` holds about 80 top-level items: the session state machine, the
whole `AppState`, every component (login, shell, entity list, sheet, HP,
inventory, spells, resources, initiative, clock, dice, feed, content
browser, roster panel, debug panel), every loader (`load_initial`,
`load_detail`, `refresh_entities`, `refresh_campaign`, `refresh_feed`,
`load_roster`, `create_roster_entry`, ...) and the WebSocket loop
(`watch_stream`). There is no module boundary between data access, state
transitions and views.

**Recommendation:** split by layer, then by feature.

```
app/
  mod.rs        start(), root component, router-less shell
  session.rs    Session state machine, token persistence, sign-out policy (ARCH-20)
  store.rs      client-side cache: entities by id, campaign, feed cursor, sheet
  sync.rs       watch_stream, resync, event -> refetch mapping
  api.rs        typed loaders (one fn per endpoint, see unit-client finding 2)
  views/{entities, sheet, inventory, spells, resources, initiative, clock,
         dice, feed, content, roster, debug}.rs
```

Each view module then depends on `store` and `api`, not on raw `AppState`
fields.

### 2. One `RwSignal<AppState>` holds everything (Medium)

`AppState` is a single struct of about 40 fields. It mixes:

- credentials and session (`token`, `session`);
- server data cache (`campaign`, `entities`, `selected_view`, `sheet`,
  `feed`, `sources`, `search_results`, `content`, `roster`, `diagnostics`);
- UI state (`selected`, `show_roster`, `show_debug`, `busy`, `roster_busy`,
  `pending_removal`, `invite_copy_failed`);
- form drafts (`roster_draft`);
- sequencing counters (`roster_seq`, `roster_revision`, `debug_seq`);
- the debug ring.

Everything sits behind one `RwSignal<AppState>`, and loaders take
`state: RwSignal<AppState>, token: String`. So:

- any write notifies every reader. Leptos's fine-grained reactivity is
  reduced to "rerun every `state.with(..)` closure". Fine today, but it scales
  with the number of panels;
- the token is threaded by value through every async function instead of
  being owned by a session/api object;
- out-of-order response handling depends on ad-hoc counters per feature
  (`roster_seq`, `roster_revision`) rather than one mechanism.

**Recommendation:** split into separate signals or stores by concern
(session, server cache, per-panel UI state). Leptos 0.8 `Store`/`provide_context`
fits this. Put the token inside an `ApiClient` provided by context, and
derive panels with `Memo`s over the cache.

### 3. Server data is held as lists, not keyed by id (Medium)

`entities: Vec<EntityView>` plus a separate `selected_view` and `sheet` means
an `EntityChanged(id)` event triggers `refresh_entities`, which refetches
the whole list, and `load_detail` when the entity is selected
(`handle_stream_event`, `web/src/app.rs:4192`). It does not update one keyed
entry. The same handler reads `state.get()`, which clones the whole
`AppState`, just to compare `selected`. Since every
view carries `rev`, an id-keyed cache (`BTreeMap<EntityId, EntityView>`)
could drop stale responses by revision and remove the need for per-feature
sequence counters. See [`unit-client.md`](unit-client.md#3-event-stream-is-id-only-so-every-event-costs-a-refetch-round-trip-medium-by-design).

### 4. `http` is generic over response type but not over endpoint (Low)

`api_get<T: DeserializeOwned>(path, token)` and its siblings are thin and
correct. Combined with `url.rs` they are a stringly-typed API client. This
is the client-side half of [`unit-client.md`](unit-client.md#2-no-typed-endpoint-contract-high).

### 5. `commands`, `format` and `url` are reusable but `pub` in a binary crate (Low)

`web` has a `lib` and a `bin`. `commands`, `format` and `url` are `pub` so
that native tests and the `bin` can reach them. They are exactly the
candidates for a shared `localtt-client` crate (see
[`unit-client.md`](unit-client.md#4-command-construction-is-duplicated-across-clients-medium)).
Until then, `pub(crate)` plus in-crate tests would keep the API surface
honest.
