# Crate: `localtt-adapter`

The packaging concerns (runtime vs tooling vs test doubles in one crate) are
in [`unit-backend.md`](unit-backend.md#5-the-adapter-crate-bundles-runtime-and-offline-tooling-medium).

## Module map

| Module | Public surface | Implements |
|---|---|---|
| `store::sqlite` | `SqliteStore`, `SqliteOptions` | `CampaignStore`, `StoreBackup` |
| `store::async_sqlite` | `AsyncSqliteStore` | `AsyncCampaignStore`, `StoreBackup` |
| `store::memory` | `MemoryStore` | `CampaignStore`, `AsyncCampaignStore` |
| `store::export` | `decode_bundle`, `import_into` | - |
| `store::{schema, doc_migrations, backup}` | crate-private | DDL migrations, document migrations, startup backup |
| `store` (mod) | crate-private `parse_document`, `parse_value`, `to_document`, `validate_shape` | the document pipeline |
| `load` | `load_checked`, `LoadError`, `check_version`, `value_version` | schema gate |
| `reference::snapshot` | `SourceSnapshot`, `write_source`, `CURRENT_SNAPSHOT_VERSION` | on-disk format |
| `reference::source` | `SnapshotReader` trait (+ private `DirSnapshot`) | - |
| `reference::index` | `IndexedSources` | `ReferenceSource` |
| `reference::fixture` | `FixtureSource` | `ReferenceSource` |
| `reference::aliases` | crate-private | - |
| `reference::import` | `Importer`, `ImportReport`, `ImportError`, `Open5eImporter` | - |
| `rng` | `ChaChaRng` | `Rng` |
| `bin/localtt-content-convert` | CLI | - |

The internal layering is good. The store's document pipeline (gate, then
migrate, then parse) is centralized in `store/mod.rs`, so `memory` and
`sqlite` cannot diverge. `SnapshotReader` is a sensible inner port that lets
`IndexedSources` work over directory and in-memory snapshots alike.

## Findings

### 1. The schema gate exists twice (Medium)

`load::load_checked` is the public schema-gated loader (ARCH-6). The stores
do not use it. They run `store::parse_value_with`, which calls
`load::check_version`/`value_version` and then the document migrations.
`load_checked` itself is used only by the integration suite. So the
documented gate (ARCH-6, core DESIGN.md section 5: "the schema gate itself
... lives in `localtt_adapter::load` (`load_checked` + `LoadError`)") is not
the gate that production uses, and it skips migrations.

**Recommendation:** make `load_checked` the single entry point, including
migrations, and have the stores call it. Or delete it and document
`store::parse_value` as the gate. In both cases `LoadError` and `StoreFault`
should not be two error types for the same failure (`store_fault()` converts
one into the other).

### 2. `MemoryStore` and `FixtureSource` are production API (Medium)

Both are public and always compiled. `MemoryStore` implements both store
traits, and `FixtureSource` has an alias constructor and a
`catalog()` used by the server's TUI tests. They are test doubles that other
crates' tests consume. Since ARCH-7 defers a testkit crate, a `test-support`
feature on the adapter is the low-cost way to keep them out of the shipped
binary and out of the documented API. See also
[`unit-backend.md`](unit-backend.md#5-the-adapter-crate-bundles-runtime-and-offline-tooling-medium).

### 3. `AsyncSqliteStore` is a concurrency wrapper around a single-writer store (Medium)

`AsyncSqliteStore { inner: Arc<Mutex<SqliteStore>> }` plus an owned
`OwnedStatePatch` copy per command exist only to satisfy the async port
across `spawn_blocking`. The store is single-writer by contract, and its one
user is a dedicated actor thread. So the `Arc<Mutex<_>>` guards against
concurrency that cannot happen, and the owned patch doubles the
serialization input per write. This follows from the engine port design;
see [`unit-engine.md`](unit-engine.md#2-ports-are-inconsistent-in-shape-medium).
If the async port stays, the wrapper is correct. If not, it disappears.

### 4. Export: format in engine, codec in adapter (Low)

`ExportBundle` (envelope with `format` and `format_version`) is an engine
type. `decode_bundle` (envelope check, version refusal, document gate) and
`import_into` are adapter functions. Encoding is `serde_json::to_string` on
the engine type wherever it happens. The file format has two owners. Move
`ExportBundle` into `adapter::store::export` next to its codec. The engine
only needs `CampaignSnapshot`.

### 5. `reference::import` is a separate application inside the crate (Low)

The Open5e importer (`import/open5e.rs`, 2.2k lines) and its `Importer`
trait are an offline ETL tool. Their only runtime artefact is a
`SourceSnapshot` written with `write_source`. They share the snapshot
format with the reader, which is the only reason to keep them in the same
crate. Feature-gating (`convert`) is the minimal fix. A dedicated
`localtt-content-convert` crate depending on the adapter's snapshot module
is the clean one.

### 6. Content model ownership (Low)

`ContentEntry`, `ContentData`, `Provenance` and `ContentKind` are engine
types (`engine::content`) that the adapter persists as-is. Snapshot entries
go through a private `EntryRecord` mirror, which is good. But
`ImportReport.counts: BTreeMap<ContentKind, usize>` and the alias rows use
engine types directly in an on-disk format. The snapshot format is therefore
only as stable as the engine's content enums. This is acceptable while
content is engine-owned. Mention it in the snapshot format docs.
