# Crate: `localtt-core`

Unit-level concerns (reusability across engines, identity in the domain) are
in [`unit-core.md`](unit-core.md). This file covers module structure and API
shape inside the crate.

## Module map

| Module | Size | Contents |
|---|---|---|
| `types` | ~3.5k lines, one file | 12 sections: ids, primitives, campaign, ACL, entities, statblock, items, attacks/features/spells, modifiers/formulas, resources/statuses, dice/feed, errors |
| `builders` | ~1k lines | `CampaignBuilder`, `StatblockBuilder`, `BuildError`, literal helpers (`stat`, `ref_id`, `content_ref`, `dice_pool`) |

## Findings

### 1. `types.rs` as a single 3.5k-line module (Medium)

DESIGN.md section 2 keeps the wire contract in one file on purpose. It
promises that a later split into `types/` submodules will re-export, so that
no public path changes. Good. But the file already has twelve clearly
separated sections with little cross-coupling, and three of them form
natural sub-domains with their own consumers:

- ids + primitives (`Id<T>`, times, `SchemaVersion`, `RefId`, `Namespace`,
  `StatKey`), used by every crate;
- ACL (`AclEntry`, `FieldMask`, `ViewField`), used only by engine authz;
- dice/roll/feed (`DiceExpr`, `Roll`, `FeedEntry`), used by engine dice and
  protocol.

As one module, every type is in one namespace (`localtt_core::types::*`).
This is a big reason why the crates' `use` lists are 30 to 60 names long.
It also makes the kernel/ruleset split discussed in
[`unit-core.md`](unit-core.md) harder to see.

**Recommendation:** split into `types/{ids, time, refs, stats, campaign, acl,
entity, statblock, items, spells, effects, dice, feed, error}.rs` with
`pub use` in `types/mod.rs`. Public paths stay the same, as promised. Do it
before the module grows further. Each sub-module could then carry its own
serde notes, now centralized in DESIGN.md section 4.

### 2. Two entity representations, both public (Low, justified)

`Entity<B: Body>` (type-state, compile-time body family) and `AnyEntity`
(runtime-tagged) are both public, with `From` impls one way and
`as_statblock`/`as_note`/`as_handout` the other. DESIGN.md section 3.4
explains why: storage and iteration need the erased form. The split is
sound. One observation: `AnyEntity` repeats every header accessor
(`id`, `kind`, `name`, `owner`, `parent`, `acl`, `rev`, `schema_version`,
`ruleset`, `ext`, `created_at`, `updated_at`) as a 3-way match. The engine
also defines its own `state::EntityHeader` with almost the same fields.
A public `EntityHeader` type in core, held by `Entity<B>` as
`header: EntityHeader` with `AnyEntity::header() -> &EntityHeader`, would
remove both the accessor fan-out and the engine copy. That changes the serde
shape only if the header is not `#[serde(flatten)]`ed, so flatten it.

### 3. Validation is split between parse-time and nowhere (Low)

Type-level validation is good: validated string newtypes, kind/body pairing
enforced in the builder, on deserialize and in `set_kind`. Document-level
invariants (DESIGN.md section 7) are enforced nowhere in core. Some are in
engine commands and some are in nothing (for example, duplicate element ids
in a hand-edited file). The adapter's load path runs only the schema gate
and serde. Consider a `Campaign::validate`/`StatblockBody::validate`
returning a list of violations, called by the adapter on load. It is pure
data checking, so it belongs in core, and it gives other engines the same
guarantees.

### 4. Builders: two idioms (Low, documented)

`EntityBuilder` is consuming, while `CampaignBuilder` and `StatblockBuilder`
are `&mut self` and return products mid-chain. DESIGN.md section 8 justifies
this. It is fine. One placement note: `builders` is production API used by
the server (`session::start`), the engine tests and the integration fixtures,
which is correct per ARCH-4. But literal helpers such as `stat("save.wis")`
and `ref_id(..)` are test ergonomics in the public API. They are harmless,
but could sit behind a `builders::literal` sub-module so the main builder API
is not diluted.

### 5. `Json` re-export and `Ext` (Low)

`pub use serde_json::Value as Json` makes `serde_json` part of core's public
API, and with it every crate's semver surface. That is acceptable (the ext
slot is JSON by definition), but it should be listed as a deliberate public
dependency in DESIGN.md section 1.
