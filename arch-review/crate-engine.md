# Crate: `localtt-engine`

Unit-level concerns (ports, entry points, serde ownership) are in
[`unit-engine.md`](unit-engine.md). This file covers module structure and the
internal type and data flow.

## Module map and internal flow

```
            Command ---------------------------.
               |                               v
executor --pre_check--> authz (access)    commands/{clock, hp, inventory, trading,
   |                                        casting, spells, resources, rests,
   |                                        statuses, initiative, players,
   |   commands::apply_as  <-------------   creation, entities, dice_cmd}
   |        |                                   |  uses
   |        v                                   v
   |   Transition --patch()--> StatePatch   rules/{collect, formula, armor,
   |                               |          weapons, tables}, dice/{lexer,
   v                               v          parser, validate, roller}, clock,
 ports::store.apply  -->  state::WorkingSetMut.apply      content (ReferenceSource)
   |
   v
 Executed { warnings, events }

services::* (reads) --> state::WorkingSet + authz::view_of + rules::derive
```

| Module | Role | Notes |
|---|---|---|
| `executor` | sync + async write loop | ~400 non-test lines, duplicated |
| `commands/` | `Command` enum, dispatch, 14 handler modules | `mod.rs` holds the enum (~470 lines) + dispatch + shared helpers; 4k lines of tests |
| `state` | `WorkingSet`/`WorkingSetMut`/`LoadedCampaign`/expiry index | |
| `rules/` | derivation pipeline | pure |
| `dice/` | lexer, parser, validator, roller | pure; client-relevant |
| `authz/` | access predicates, views | pure |
| `services` | read façade | flat functions |
| `content` | content model + `ReferenceSource` port | |
| `export` | `ExportBundle` | file format |
| `clock` | campaign time arithmetic | |
| `error` | `EngineError`, `Warning` | |
| `ports/` | store, rng | |

The split by concern is good. `rules`, `dice` and `authz` are pure modules
with narrow inputs, which is what makes the engine so testable. The findings
are about the seams between modules.

## Findings

### 1. Executor lifetime shaped by the frozen suite (Medium)

`Executor<'a>` owns `Box<dyn WorkingSetMut>` and `Box<dyn CommandEnv>` but
*borrows* `&'a mut dyn CampaignStore`. The production caller (the server
actor) needs the store between commands for `StoreBackup::sync`. So it
builds an executor per command and splits it again with `into_parts`
(ENG-28). ENG-28 and ENG-29 explicitly kept this shape to avoid a call-site
sweep of the frozen target suite.

The costs are already visible:

- `Executor` and `AsyncExecutor` duplicate `new`/`execute`/`execute_as`/
  `state`/`into_parts`/`commit`. Only the store call differs.
- The ownership dance leaks into the server
  (`Option<Box<dyn WorkingSetMut>>` held across awaits).
- The unauthenticated `execute` sits next to `execute_as` (see
  [`unit-engine.md`](unit-engine.md#1-the-inbound-surface-has-no-front-door-everything-is-public-high)).

**Recommendation:** one `Engine` (or `Executor`) that owns state and env,
with the store passed per call: `fn execute_as(&mut self, store: &mut dyn CampaignStore, actor, cmd)`.
`Transition` computation (`commands::apply_as`) and the post-commit
`state.apply` are both sync, so an async caller can also do
`let t = engine.plan_as(actor, cmd)?; store.apply(&t.patch()).await?; engine.commit(t)`.
That removes the async twin and keeps durable-before-visible, because the
commit is a separate step that runs only after the store succeeds.

### 2. `commands/mod.rs` is the hub for everything command-shaped (Medium)

`commands/mod.rs` holds the `Command` enum (40 variants), `RollSpec`,
`ItemMove`, `SpellPlacement`, `NewSpell`, `StatusSpec`, `CommandEnv` and the
`EmptyReference` default, `apply`/`apply_as` dispatch, `Transition`, `Event`,
shared helpers (`load_target`, `load_statblock`, `materialize_item_content`),
roster caps (`MAX_PLAYERS`, `MAX_DISPLAY_NAME`) and about 4k lines of tests.
`services` imports `materialize_item_content` from it, so a read path depends
on the command module.

**Recommendation:** split into `commands/{command.rs (enum + specs), env.rs, transition.rs (Transition, Event), dispatch.rs}`.
Move `materialize_item_content` to `content` or `rules`, because it is the
content-resolution step of derivation and both services and commands use it.
Move the tests next to the handlers they cover.

### 3. `WorkingSet` returns owned copies of everything (Low, documented)

`entity()` returns an owned `AnyEntity`, while `headers()` and `feed()`
return owned `Vec`s (ENG-3: "owned values so a lazy implementation is
possible"). `services::feed_after` therefore clones the whole feed ring to
return one page, and `list_entities` clones every document. At party scale
this does not matter, and the reason is recorded. But the API now forbids
the efficient implementation of the in-memory set that actually exists, for
a lazy one that does not exist. Consider adding paging and iterators to the
trait (`feed_after(cursor, limit)`, `for_each_header`) so that both
implementations can be efficient.

`entity()` returning `Result<_, EngineError>` for an in-memory lookup is
likewise future-proofing. It forces `?` noise through every handler.

### 4. Derived values are computed in two places with one owner (Low)

`rules::derive` produces the `DerivedSheet`, and `rules::roll_parts` derives
it again to extract dice terms. Commands such as `SpendHitDie` and
`RollSpec::Check` also call `derive` to read a single modifier. The flow is
correct and pure. The design note is that derivation runs per call, with no
cache and no "derived view of an entity" object. Callers that need several
derived facts in one command re-derive. engine.md section 7 already lists a
cached/incremental path as deferred. Note it here as the main architectural
lever for performance later. Introducing a `Derived<'a>` value with
`sheet()` and `roll_parts(stat)` methods would make the reuse explicit
without a cache.

### 5. Error type mixes layers (Low)

`EngineError` carries domain refusals (`Unauthorized`, `NotFound`,
`Conflict`, `Malformed`, ...), infrastructure (`Store(StoreFault)`,
`Content(ContentFault)`, `Environment`) and roster-specific variants
(`PlayerExists`, `PlayerProtected`, `PlayerTokenInUse`). Read services return
it too, even though they can fail only with `NotFound`/`Unauthorized`/
`Content`. Callers (protocol's `ErrorResponse` mapping) must handle every
variant for every operation. Consider `CommandError` vs `ReadError`, or at
least documenting per function which variants can occur. Most functions
already document this in `# Errors`.

### 6. `dice` is a client concern living in the engine (Low)

Protocol re-exports `dice::parse` so that the web client can validate input.
That is one of the reasons `web` links the engine (see
[`00-overall.md`](00-overall.md#2-the-client-links-the-engine-high)). The
grammar, the caps and the AST (already in core) form a self-contained
sub-domain. Moving `lexer`/`parser`/`validate` into core (or into a tiny
`localtt-dice` crate) while keeping `compose`/`roll` in the engine would let
clients share the grammar without the engine.
