# Crate: `localtt-protocol`

The split between client contract and server internals is covered in
[`unit-backend.md`](unit-backend.md#1-protocol-is-two-things-a-client-contract-and-server-internals-high),
and the ownership of the wire contract in
[`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high).

## Module map

| Module | Contents | Direction |
|---|---|---|
| `command` | `CommandDto` (+ specs), `TryFrom<CommandDto> for Command`, `UnsupportedCommand` | client -> server |
| `event` | `WarningDto`, `WarningCodeDto`, `ElementRefDto`, `EventDto` | server -> client |
| `outcome` | `CommandOutcomeDto`, `ExecutedDto`, `FeedPageDto`, `StreamEventDto` | server -> client |
| `sheet` | `SheetViewDto`, `DerivedSheetDto`, ... | server -> client |
| `content` | `ContentSummaryDto`, `ContentEntryDto`, `SourceInfoDto`, `SpellDataDto` | server -> client |
| `error` | `HttpStatus`, `ErrorCode`, `ErrorBody`, `ErrorResponse` + engine error mapping | server -> client |
| `roster` | `CreateRosterEntryRequest`, `InviteDto` | both |
| `health`, `diagnostics` | `HealthDto`, `DiagnosticsDto`, `ActorStatsDto` | server -> client |
| `model` | `CommandOutcome`, `FeedPage`, `StreamEvent` | **server internal** |
| crate root | re-exports of engine `authz` view types; `parse_dice` | mixed |

All modules are private with a flat re-export at the root, so the public
API is one namespace. That is good for consumers.

## Findings

### 1. DTO conversions are one-way but DTOs are two-way (Medium)

Output DTOs derive both `Serialize` and `Deserialize` (the web client
deserializes them), and have `From<engine type>`. Input DTOs have
`TryFrom<Dto> for engine type`. All conversions therefore need the engine,
and the crate cannot be used without it.

**Recommendation:** put every `From`/`TryFrom` involving engine types behind
a default-off `engine` feature (enabled by the server). Then protocol's
always-on dependencies are `core` + `serde`, and `web` stops linking the
engine. This requires the engine view types to become protocol-owned DTOs
first (see [`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high)).

### 2. Mirror enums duplicate engine enums 1:1 (Low, accepted cost)

`WarningCodeDto`, `ElementRefDto`, `EventDto`, `ContributionOpDto`,
`RollHintDto`, `WeaponAttackKindDto` and others are hand-written mirrors
with exhaustive `From` impls, plus an `Unknown` fallback on the input side.
That is the correct pattern for a stable wire contract (engine variants are
`#[non_exhaustive]`). The cost is that every engine enum addition touches
two crates and the golden tests. This is the reason to apply the pattern
*consistently* (finding 1 in 00-overall) rather than half the time. If the
duplication becomes painful, a declarative macro can generate the mirror
enum and its `From` impl from one variant list, still in protocol.

### 3. `CommandDto` mirrors the whole `Command` enum, minus roster commands (Low)

`CommandDto` (~40 variants) and `TryFrom` (~350 lines) are an exact
structural mirror of `engine::commands::Command`, with roster commands mapped
to `Unknown` (ARCH-13). Since engine `Command` variants carry core types
directly, the DTO adds a stable tag and an exclusion list, but no shape
independence: `CreateEntity` still carries `Box<AnyEntity>` (see
[`00-overall.md`](00-overall.md#4-commands-mix-intents-with-whole-document-writes-medium)).
The mirror is worth keeping for the tag, the exclusion and the forward
fallback. Just note that it does not insulate the API from core changes.

### 4. `parse_dice` is a behaviour export in a DTO crate (Low)

`parse_dice` (`src/lib.rs`) is the one function in protocol that is not a
DTO, a conversion or an error mapping. It exists so that the web client can
validate dice notation. It is reasonable as a convenience, but it forces the
engine dependency. See [`crate-engine.md`](crate-engine.md#6-dice-is-a-client-concern-living-in-the-engine-low).

### 5. `ContentEntryDto` embeds engine `ContentData` (Low)

`ContentEntryDto.data: ContentData` is the engine's content payload enum,
while `SpellDataDto` plus `ContentEntryDto::spell()` re-project one variant
"without coupling to the engine payload". The full payload is still on the
wire in engine shape, so clients are coupled anyway. Either mirror
`ContentData` fully as a DTO, or drop `SpellDataDto` and document
`ContentData` as wire contract.

## Doc drift

- Crate doc says it owns "the dice parser shared with clients". It owns a
  wrapper; the parser is in the engine.
- `docs/architecture.md` section 3: "It depends only on `core` and `engine`,
  so a WASM client can consume it without pulling in axum or tokio". True,
  but the WASM client then pulls in the engine.
