# localtt-core: the domain data model

| | |
|---|---|
| **Status** | Implemented. This document supersedes the former `RFC-0002-core-types.md` (removed). |
| **Scope** | `crates/localtt-core/`: `src/types/` (the versioned wire contract), `src/builders/` (ergonomic constructors) and `src/dice/` (the dice notation parser). |
| **Read with** | `RFC-0001-localtt.md` (product intent and invariants, still current), `docs/architecture.md` (crate map), `docs/decisions.md` (decision log). |

## 1. What core is

Core is the I/O-free domain layer of localtt, and it is the D&D 5e (2014) model on
purpose: abilities, skills, challenge ratings, spell slots, the statblock shape and
the maskable sheet sections are fixed types, not data. There is no plan for a
second data model; a different ruleset would be a different core. It owns the serialized shape of everything the
campaign file stores -- campaign, players, ACLs, entities and bodies, statblocks,
items, resources, statuses, spellcasting, the dice AST, rolls, feed, clock and
schema versions -- plus the validation that keeps those documents well-formed.

It stores what is *typed in*; it never computes derived values, enforces rules, or
touches file or network I/O. "Warn, never block" is an engine property: core just makes the states
representable (over-spent resources, negative HP, over-attunement, more than one
concentration status).

Dependencies are `serde`, `serde_json` (for `ext` payloads), `uuid` (v7) and
`thiserror`. Nothing else, so the crate compiles fast and can later be extracted
as a plugin-facing crate.

Two dependencies are visible in the public API on purpose. `serde_json::Value` is
re-exported as `types::Json` and is the payload type of `Ext`. `uuid::Uuid` is
re-exported as `types::Uuid` so the engine's `CommandEnv::new_uuid` (the id
source every command handler draws from) can name the type without a second
`uuid` dependency. `Id::new()` (and
`Default` for ids) mints a UUIDv7, which reads the system clock and the operating
system's randomness: it is the one place core touches its environment, and it is
why a WASM build needs `uuid`'s `js` feature. `Id::from_uuid` is the injected path.

## 2. Module layout

- `src/types/` -- the versioned wire contract. The submodules are private and
  every public item is re-exported from `types/mod.rs`, so a type is always named
  `localtt_core::types::Name` whichever file defines it. One submodule per
  area of section 3:

  | Submodule | Contents |
  |---|---|
  | `ids` | `Id<T>` and its aliases, `FeedEntryId`, `ChatMessageId` |
  | `time` | `CampaignTime`, `TimeOfDay`, `UnixTime`, calendar constants |
  | `version` | `SchemaVersion` |
  | `refs` | `RulesetId`, `Namespace`, `RefId`, `ContentRef`, `RefOrText`, `Ext`, `Json` |
  | `stats` | `Ability`, `Skill`, `KnownStat`, `StatKey`, `CustomStatKey` |
  | `campaign` | `Campaign`, `Player`, `Role`, `TokenHash`, clock, settings, initiative |
  | `acl` | `AclEntry`, `AclLevel`, `FieldMask`, `ViewField` |
  | `entity` | `Entity<B>`, `AnyEntity`, `EntityHeader`, `Body`, note and handout bodies |
  | `statblock` | `StatblockBody` and its leaf sections |
  | `items` | inventory entries, inline items, item properties |
  | `features` | attacks, features, spellcasting |
  | `modifiers` | `Modifier`, `Formula`, `Condition` |
  | `resources` | `Resource`, `Status` |
  | `dice` | `DiceExpr`, `Roll` and its result records |
  | `feed` | `Audience`, `FeedEntry`, `FeedPayload` |
  | `chat` | `ChatMessage`, `Speaker`, `Recipients` |
  | `error` | the construction and parse errors |

- `src/builders/` -- `CampaignBuilder`, `StatblockBuilder` and constructor sugar
  (section 8), with `builders::literal` for the literal helpers. Kept out of
  `types/` so the wire contract stays separate from the convenience layer.
- `src/dice/` -- the dice notation lexer, parser and cap validator over
  `DiceExpr` (`parse`, `validate`, `DiceError`); see section 3.10. It lives in
  core so clients share the grammar without the engine (ARCH-32).

## 3. Data model

Field-level detail lives in the doc comments; this is the shape and the reasoning.

### 3.1 Identifiers

- `Id<T>`: opaque UUIDv7 with a `PhantomData<fn() -> T>` domain tag. One generic
  type aliased per domain (`CampaignId`, `PlayerId`, `EntityId`, `StatusId`,
  `ResourceId`, `SpellcastingBlockId`, `SpellEntryId`, `ClassLevelId`,
  `InventoryEntryId`, `AttackEntryId`, `FeatureEntryId`, `RollId`, ...).
  `EntityId = Id<AnyEntity>` (an id of an entity of whichever body) avoids a
  marker type.
- `FeedEntryId`, `ChatMessageId`: per-campaign `u64` counters, not UUIDs.
- All trait impls (`Clone`/`Copy`/`Hash`/`Ord`/`Display`/serde) are written by
  hand without a `T: Trait` bound; `Id<T>` is always `Copy`, `Send + Sync`.

### 3.2 Primitives

- `CampaignTime` (i64 seconds on the DM clock) and `UnixTime` (i64 wall seconds,
  audit/display only). Two newtypes so campaign and wall time cannot be mixed.
- The in-game calendar is *derived* from `CampaignTime`, never stored: the
  campaign start is the origin (day 0, 00:00), a day is `SECONDS_PER_DAY`
  (86 400 s) and a week is `DAYS_PER_WEEK` (10 **days**: a Faerûnian tenday, not
  seven). `days_since_start`/`weeks_since_start`/`day_of_week` and a `TimeOfDay`
  view (`HH:MM:SS`) are pure functions of `now_s`. There are no stored or named
  months, eras or weekdays yet (section 9).
- `SchemaVersion { major: u16, minor: u16 }` with `const CURRENT` and
  `const fn accepts(self, file)` (same or older major). See section 5.
- Validated string newtypes: `RulesetId` (`[a-z0-9-]`, <= 32), `Namespace`
  (lowercase dotted segments), `RefId`, `CustomStatKey`.
- `RefId`: canonical `<namespace>:<kind>/<slug>`, e.g. `srd2014:spell/fireball`,
  `pack.mytome:item/foo`. Segments are non-empty `[a-z0-9_-]` runs; the namespace
  is dot-separated segments. Stored as one `String` plus two `u32` segment
  boundaries (one allocation, no re-parse).
- `ContentRef { id: RefId, name: String }`; `RefOrText::{Ref(ContentRef), Text}`
  (untagged). Every external reference stores a name snapshot so a missing pack
  degrades to text instead of a broken sheet.
- `Ext = BTreeMap<Namespace, Json>`; `Json` is re-exported `serde_json::Value`.
- `Ability`, `Skill` (18), `KnownStat`, `StatGroup { Check, Save, Attack }`,
  `AttackKind`.
- `StatKey::Known(KnownStat) | Custom(CustomStatKey)`: the hybrid. Canonical wire
  strings are pinned by tests; anything else that is validly shaped stays `Custom`
  with its original spelling and round-trips byte-identically.

### 3.3 Campaign and players

- `Campaign`: `id`, `name`, `schema_version`, `default_ruleset`, `clock`,
  `settings`, `initiative`, `split`, `effects`, `players: Vec<Player>`, `ext`. The player
  roster lives on the campaign document.
- `Split { playing: PlayGroup, paused: Vec<PausedGroup> }` (schema `1.14`, absent = together)
  holds the groups of a split party. `clock` and `initiative` belong to the one that is
  played; a `PausedGroup` has its own. `Campaign::time_of` answers for one creature.
- `Initiative { entries: Vec<InitiativeEntry>, current: Option<EntityId>, round }`
  is the plain DM-run order. An entry snapshots the participating entity, its
  name and owner, plus the entered value
  and whether it is `hidden` from the players (schema `1.4`, absent = shown); `round` is `0` before the encounter
  starts. `SECONDS_PER_ROUND` (6) is the clock step used by the engine when the
  order wraps back to the first entry. The queue carries no automation. The
  field was added in schema `1.1`; older `1.0` documents load with an empty
  queue.
- `InitiativeEntry.turn: TurnUse` (schema `1.22`, absent = one of each and nothing used) counts
  attacks, actions, bonus actions and reactions as `Tally { used, of }`.
- `effects: Vec<PendingEffect>` (schema `1.16`, absent = none) are spells and attacks that
  wait for rolls or for the DM. Each holds its author, the step that is played with its
  targets and rolls, and the `further` steps. The rules are in the engine (`docs/engine.md`
  section 4.11).
- `Clock { now_s: CampaignTime }`. Rounds, and the in-game calendar (day, week,
  time of day), are derived from `now_s`, never stored.
- `CampaignSettings { player_roll_audience_default, feed_capacity, dawn_hour, automatic_effects }`;
  the last one (schema `1.23`, absent = off) lets effects go on without the DM.
- `Player { id, display_name, role, agent, token_hash, created_at, last_seen }`;
  `agent` (schema `1.21`) says that an AI agent plays the seat; `Role::{Dm, Player}`; `TokenHash` is a hex digest, never the token.

### 3.4 Entities, bodies, ACL

- `EntityKind`: Pc, Companion, Summon, Familiar, Npc, Monster, Chest (schema
  `1.15`), Note, Handout. `BodyKind`: Statblock, Note, Handout. Seven kinds share the
  statblock body; `is_creature` tells the six that can fight and rest from the chest.
- `Entity<B: Body>` is type-stated: the header (`kind`, `id`, `ruleset`, `name`,
  `owner`, `parent`, `acl`, `rev`, `schema_version`, `ext`, `created_at`,
  `updated_at`, since schema `1.9` `files: Vec<AttachedFile>`, and since `1.11`
  `origin`, the entity this one was copied from; both absent when empty) plus a
  statically known `body: B`. Aliases `StatblockEntity`, `NoteEntity`,
  `HandoutEntity`.
- `Body` is sealed (only the three body types implement it) and carries
  `const BODY_KIND`.
- `EntityBuilder<B>` is the consuming header builder; `build()` checks that
  `kind.body_kind() == B::BODY_KIND` and returns `EntityError::KindBodyMismatch`
  otherwise.
- `AnyEntity` is the runtime-tagged enum (`Statblock`/`Note`/`Handout`) with
  header accessors (`id`, `kind`, `owner`, `parent`, `acl`, `rev`, ...) and
  `as_statblock`/`as_note`/`as_handout`, plus three concrete `From` impls. It
  exists so the type-state does not leak into storage, iteration and redaction
  code.
- `EntityHeader` is the owned, body-less copy of an entity's header (`id`, `kind`,
  `name`, `owner`, `parent`, `acl`, `rev`, `created_at`, `updated_at`), produced by
  `Entity::header` and `AnyEntity::header`. Listings and indexes use it instead of
  cloning documents; the engine re-exports it as `engine::state::EntityHeader`.
- ACL: `AclLevel::{Read, Write}`; `AclEntry { player, level, field_mask }`;
  `FieldMask(BTreeSet<ViewField>)` with `contains`/`insert`/`is_empty`/`iter`;
  `ViewField` is the closed set of redactable sheet sections plus a single `Ext`
  bucket. Semantics (core stores, engine enforces): a mask on the effective
  `Read` hides everything not listed and defaults to deny; `None` means full read;
  `Write`, owners and the DM ignore masks.

### 3.5 Statblock body

- `StatblockBody`: `profile` (Character/Creature), `identity`, `abilities`,
  `levels`, `cr`, `creature_type`, `size`, `senses`, `defences` (four boxes of text, schema
  `1.17`), `proficiencies`, `hp`,
  `speed`, `death_saves`, `exhaustion`, `inspiration`, `coins`, `overrides`,
  `resources`, `spellcasting`, `inventory`, `attacks`, `features`, `statuses`,
  `notes`, `biography`. Character-only and creature-only sections are optional data, not
  separate types.
- `Abilities` has named `i32` fields serialized as `str`/`dex`/... and no
  `Default` (section 9); `Identity { race, background, alignment, experience }` (class
  identity lives in `levels`); `ClassLevel { id, class: RefOrText, level,
  subclass }`; `Profile`, `Size`.
- `ChallengeRating` is stored in eighths (`i32`) so every official value is exact
  with no floats; the wire form stays the conventional string (`"1/8"`, `"5"`).
  Both `parse` and `from_eighths` accept only 5e ratings, so the string form
  always re-parses to an equal value.
- `Proficiencies`: `saves: BTreeSet<Ability>`, `skills: BTreeMap<Skill,
  SkillProficiency>` (sparse: absent = none), free-text `armor`, `weapons`, `tools` and `languages`.
- `Biography`: one free-text field per personality, appearance and story box of
  the printed sheet, so a sheet can be converted to and from it. Empty boxes are
  not serialized. `biography`, `experience`, `armor` and `weapons` were added in
  schema `1.3`; older documents load with them empty. Views gate the biography
  with `ViewField::Notes`.
- `portrait: Option<FileId>` (schema `1.19`) names one of the entity's files; it counts only
  while that file is attached.
- `Hp { max, current, temp }` (all inputs, `current` may go negative);
  `Speed { walk_ft, fly_ft, ..., hover }`; `DeathSaves { successes, failures }`;
  `Coins { cp, sp, ep, gp, pp }`; `OverrideValue::{Int, Bool, Text}` (untagged).
- `NoteBody { text }` and `HandoutBody { content }` with
  `HandoutContent::{Text { text }, Item { item }, Loot { item, qty, unidentified }}` (internally tagged `type`).
  "Give" means the item lands in the recipient's inventory as their own inline
  copy; read-only sharing stays an ACL concern.

### 3.6 Items and inventory

- `InventoryEntry { id, item, qty, state, attuned, notes, unidentified: Option<ItemLook>, shot }`;
  `ItemState::{Carried, Equipped, BothHands, Stowed}`; `is_equipped` covers both
  equipped ones.
- `InventoryItem::{Ref(ContentRef), Inline(InlineItem)}` (tagged `type`).
- `InlineItem { name, description, kind, requires_attunement, weight_oz, value,
  properties, modifiers, resource, ext }`; `ItemKind`.
- `ItemProperties::{Weapon, Armor, Shield}` with `WeaponProperties`,
  `ArmorProperties`, `ShieldProperties`; `WeaponTag`, `DamageType`.
- Decisions: weight is integer ounces (exact, no floats; display converts);
  magic `+1` bonuses belong to the modifier pipeline, except a weapon's own
  `WeaponProperties::bonus`, which counts for that weapon only (`ENG-76`).

### 3.7 Attacks, features, spellcasting

- `AttackEntry { id, name, bonus: Option<i32>, damage_text, from_inventory }`;
  `damage_text` is free text, `from_inventory` links equip state.
- `FeatureEntry { id, category, name, reference, text, resource_id, modifiers,
  ext }`; `FeatureCategory::{Class, Race, Feat, Trait, Action, Reaction,
  Legendary, Other}`. Monster actions use the same shape as class features.
- `SpellcastingBlock { id, source: RefOrText, ability, spells }`;
  `SpellEntry { id, name, reference, level, prepared }`. `level` is an optional
  sheet snapshot: `Some(0)` is a cantrip, `Some(1..=9)` a leveled spell, and
  `None` an unknown or legacy level. The field was added in schema `1.2`; older
  documents load with `None`, which is deliberately distinct from a cantrip.

### 3.8 Resources and statuses

- `Resource { id, name, kind, max: Formula, current, recharge }`;
  `ResourceKind::{SpellSlot { level }, PactSlot, HitDie { sides }, Feature, Item,
  Other}`; `Recharge::{Short, Long, Dawn, Manual, Never}`. Spell slots, pact
  slots, hit dice, Channel Divinity, item charges and legendary actions are all
  resources; recharge-by-roll is `Manual` for now.
- `Status { id, kind, name, reference, text, started_at, duration, source,
  modifiers }`; `StatusKind::{Condition, Effect, Concentration, Custom}`;
  `StatusDuration::{Timed { expires_at }, UntilRest { rest }, Indefinite, Manual
  { text }}`; `StatusSource { entity, status }`. Durations are absolute expiry on
  the campaign clock (`expired = now >= expires_at`), so advancing the clock is
  one write and correcting it backwards correctly un-expires.

### 3.9 Modifiers, formulas, conditions

- `Modifier { target: StatKey, op: ModifierOp (flattened), when: Option<Condition>,
  note: Option<String> }`; `ModifierOp::{Add, Set, Min, Max, Advantage,
  Disadvantage}`, each numeric op carrying its `Formula`.
- `Formula::{Const(i32), Expr(FormulaExpr)}` (untagged, so a bare number is the
  shorthand). `FormulaExpr` is a small closed language: `ProficiencyBonus`,
  `AbilityMod`, `Level`, `ClassLevel`, `Add`/`Sub`/`Mul`/`Min`/`Max`/`FloorDiv`,
  and a `Dice { expr }` leaf so timed effects like Bless ("+1d4 to saves") are one
  modifier value.
- `Condition::{Equipped, Attuned, StatusActive { name }, Custom { name }, All { of },
  Any { of }, Not { of }}`; the last three nest.
- Statuses are the carrier for timed effect modifiers. They are scanned when the
  engine composes a value; a target matches either the concrete stat
  (`save.wis`) or a group (`save`, `check`, `attack`). Two evaluation contexts:
  **static** (derived stats -- `Formula` must evaluate to `i32`; dice leaves warn
  and use the flat part) and **roll** (dice leaves expand into terms attributed
  to the source). Which concrete rolls belong to a group, and arithmetic over
  dice, are engine policy.
- Source attribution stays implicit in the container (item, feature, status); core
  adds no `source` field to `Modifier`.

### 3.10 Dice, rolls, feed

- `DiceExpr` AST: `Const`, `Roll { count, sides, keep }`, `Advantage`,
  `Disadvantage`, `Add`, `Sub`, `Mul`; `Keep::{Highest, Lowest}`. The AST lives in
  core because it is part of the serialized `Roll`. The notation parser and the cap
  validator (`localtt_core::dice`, returning `DiceError`) live beside it so clients
  share the grammar without the engine (ARCH-32); composition and the roller live
  in `engine::dice`.
- `Roll { id, roller, entity, ts, expr, result, context, audience }`;
  `DiceResult { terms, total }`; `TermResult { dice, total, source }`;
  `DieResult { value, kept }`; `RollContext { kind, stat, target_dc }`;
  `Audience::{Public, RollerAndDm, RollerOnly}`.
- `FeedEntry { id, ts, clock_s, actor, entity, audience, payload }`;
  `FeedPayload::{Roll { roll }, StatusExpired { status, name }, ConcentrationEnded
  { name }, Hint { text }}`. The feed is a persisted ring buffer
  (`feed_capacity`), not an audit log.
- `ChatMessage { id, ts, clock_s, by, speaker, to, text }` (schema `1.20`);
  `Speaker { entity, name }` with the name at that time; `Recipients::{Table, People {
  players }}`. A stored `People` names somebody and never the author.
- `TermResult::source` is a label snapshot (not an id): the source may be gone by
  the time the entry is read. `Roll.expr` stores the composed expression actually
  rolled, so a persisted roll is self-contained.

### 3.11 Errors

Construction/parse errors (`RefIdError`, `StatKeyError`, `RulesetIdError`,
`NamespaceError`, `ChallengeRatingError`, `TokenHashError`) are plain enums with
`Display` + `Error`. `EntityError::KindBodyMismatch { kind, body_kind }` is the
document validation error, surfaced through serde. Rules-like conditions are not
errors at any layer (section 1).

## 4. Serde contract

Core's serde shape serves two contracts at once. It is the **storage** contract
(campaign and entity documents, versioned by `SchemaVersion` and migrated by the
adapter) and, because commands and views embed core types as-is, part of the
**transport** contract of the HTTP/WebSocket API (`localtt-protocol`, versioned only
by the `/api/v1` prefix). A schema change to a type that crosses the wire is
therefore also an API change, including an additive minor bump. The protocol golden
tests and `tests/types.rs` pin both.

Tagging is part of the public contract:

| Shape | Representation |
|---|---|
| Structs | flat object, `snake_case` fields |
| Plain enums | `snake_case` string |
| Payload enums | internally tagged, key `"type"` (`"op"` for `ModifierOp`) |
| `Formula`, `RefOrText`, `OverrideValue` | untagged (bare number/string/bool is the shorthand; objects are unambiguous) |
| `Id<T>`, `RefId`, `RulesetId`, `Namespace`, `TokenHash`, `CampaignTime`, `UnixTime`, `FeedEntryId`, `ChatMessageId` | transparent (string or number) |
| `SchemaVersion` | object `{"major","minor"}` |
| `FieldMask` | transparent, sorted array of section strings in `ViewField` order |
| Entity documents | flat header + `"body"` object, top-level `"kind"` |

Rules, all tested:

1. Unknown object fields are ignored on deserialize and not re-emitted (forward
   tolerance inside a major version).
2. `Option` fields are omitted when `None`; `null` from older or hand-edited files
   still deserializes as `None`.
3. No floats anywhere; no `deny_unknown_fields` (incompatible with `flatten`, and
   forward tolerance is wanted).
4. Deserializing `Entity<B>` validates `kind.body_kind() == B::BODY_KIND` and
   fails the parse on mismatch. The same predicate guards the builder
   (`EntityBuilder::build`) and the wire path (`into_entity`, which `AnyEntity`
   also uses), so the concretely-typed and runtime-tagged paths cannot disagree.
5. `StatKey` round-trips byte-identically (known spellings become `Known`,
   anything else valid stays `Custom`).
6. `Formula` nodes serialize as bare numbers when constant.
7. Unknown enum tags (a `"type"`/`"op"` string this build does not know) are a
   deserialization **error**, unlike unknown object fields. Payload-enum additions
   therefore need a major bump or an explicit fallback variant. This is
   deliberate: no silent reinterpretation.

## 5. Version policy

- `SchemaVersion::CURRENT` is the version this build writes.
- A loader accepts a document whose **major** is equal or lower; a newer major is
  refused rather than partially loaded. A newer **minor** within the same major is
  accepted and its unknown fields are dropped.
- A document that loads is **re-stamped at `CURRENT`** on deserialize, for both
  `Entity` and `Campaign` (the latter through a private `CampaignWire`). Keeping
  the file's own value would be a lie once the newer minor's unknown fields are
  dropped.
- The schema gate itself is store logic and lives in `localtt_adapter::load`
  (`load_checked` + `LoadError`), not here.

## 6. Guarantees

- **Safety:** no `unsafe`, no `unwrap`/`expect` outside tests. Every fallible path
  returns a `Result`. The default ruleset id is built from a validated constant,
  not re-parsed, so it needs no `expect`.
- **Threading:** every public type is `Send + Sync`; no lifetimes, trait objects,
  interior mutability or shared-ownership pointers (`Rc`/`Arc`). `Box` appears
  only for the recursive `FormulaExpr`/`DiceExpr` nodes. `Body: Send + Sync`
  makes `Entity<B>` so for every body. The test asserts this statically; there is
  no concurrency behaviour to test in core.
- **Determinism:** no floats, and `BTreeMap`/`BTreeSet` in `ext`, `overrides`
  and `skills`, so serialized bytes are stable for a given value. Explicit `Vec`
  order is meaningful (lists are ordered and addressed by element id).
- **Progress:** not applicable -- synchronous, allocation-only data.

## 7. Invariants that are not type-level

Recorded so nobody assumes the type system enforces them: uniqueness of element
ids inside a list, exactly-one-DM, owner-must-exist, referenced ids resolving, ACL
masks being honoured, formula-context rules (dice leaves are roll-only; other
contexts use the flat part), and group-target expansion.

Type-level invariants are only: the body family (the `B` parameter of
`Entity<B>`), id domain separation, campaign-vs-wall time separation, and
validated key/ref/namespace shapes. The kind/body pairing is enforced whenever
an entity is built or parsed (`EntityBuilder::build`, `Entity::deserialize`,
`into_entity`) and cannot be desynced afterwards: `Entity::kind` is private and
only readable via `Entity::kind`, and the sole mutator `Entity::set_kind`
re-runs the same body-family check.

## 8. Builders (`builders/`)

Pure data assembly; no rules, no I/O. Used by the integration suite and intended
for any consumer (PDF import, content packs) that has to assemble a document.

- **Two idioms, deliberately.** `EntityBuilder` is consuming (`fn ruleset(self) ->
  Self`) and never yields anything but `Self` until `build`.
  `CampaignBuilder`/`StatblockBuilder` take `&mut self` because some methods must
  also hand back a product mid-chain (`CampaignBuilder::dm` returns a `PlayerId`,
  `StatblockBuilder::item` returns an `InventoryEntryId`). A consuming chain
  cannot stay fluent and yield that product without tuple gymnastics.
- **Fallible finish.** `StatblockBuilder::build()` returns `Result<_, BuildError>`
  and requires `abilities` + `hp` (the same `BuildError` covers
  `MissingAbilities`, `MissingHp`, and an inner `Entity` error). This is what
  enforces "no silent 10 in every ability".
  `build_entity(kind, id, name, owner)` finishes body plus header in one call;
  `entity_builder(...) -> Result<EntityBuilder<StatblockBody>, BuildError>` hands
  back the header builder so a caller can set `parent`/`acl`/`rev`/timestamps
  before `.build()`.
- **Deterministic element ids.** Builder-minted elements get fresh v7 ids; the
  `*_with_id` variants (`class_level_with_id`, `spellcasting_block_with_id`,
  `item_with_id`, `attack_with_id`) take a caller-supplied element id so a fixture
  can build the same body byte-for-byte on every run.
- **`item_inline(name, kind, state, attuned, requires_attunement)`** covers the
  bare "just carried it" case; `attuned` (the entry's state) and
  `requires_attunement` (a property of the item) are separate.
- **Literal helpers** (`builders::literal`) return `Result` instead of panicking, so
  they are safe in production core: `content_ref`, `stat`, `ref_id`, and the
  infallible `dice_pool`. They are kept in their own submodule so the builder API
  is not diluted by test-ergonomics sugar. Constructor sugar: `Abilities::all(score)`,
  `RulesetId::dnd5e_2014()`, `Formula::{proficiency_bonus, ability_mod, dice}`,
  `Modifier::{add, add_when}`.
- Known cost: `StatblockBuilder` mirrors `StatblockBody` field by field, so a new
  body field is added twice. A declarative setter macro is the escape hatch if the
  list keeps growing (section 9).

## 9. Known limits, deferred work, open questions

These are deliberate, not oversights. Each has a reason and a trigger.

- **`AnyEntity` and `InventoryItem::Inline` large variants** are unboxed, carrying
  an `#[expect(clippy::large_enum_variant)]`. Boxing changes the public shape and
  is deferred; acceptable at dozens of entities per campaign.
- **`Entity`/`EntityError` validate split.** The kind/body family check runs
  inside `Deserialize`, so the loader cannot surface a typed semantic error
  (`LoadError` has no `Entity` variant). The fix is an `Entity::validate` split;
  not needed until an import path wants to name the failure.
- **`#[non_exhaustive]`:** used on error, command, port and DTO types across the
  workspace (for example `BuildError` in core, `EngineError`, `WarningCode` and
  `ElementRef` in the engine). It is *not* yet on core's payload data enums
  (`FormulaExpr`, `DiceExpr`, `Condition`, `FeedPayload`, `ResourceKind`), so
  additions there are breaking for exhaustive matches. Plan: one deliberate
  `#[non_exhaustive]` + fallback-variant pass before 1.0 / crate extraction, while
  all consumers are in-workspace.
- **World clock / absolute calendar:** the only clock today is campaign-relative
  (`now_s` since the campaign start). A second, absolute in-world clock (what year
  it is, world history) plus named months/eras/weekdays is planned but additive:
  it needs new stored fields (a minor-version addition) and must not disturb the
  campaign-relative derivations.
- **`Audience` as a set:** `Public`/`RollerAndDm`/`RollerOnly` covers the discussed
  cases. "DM reveals to one player" needs an audience set and a feed-document
  migration (pure JSON over the ring).
- **`ViewField` granularity** is section-level ("show AC", not "show HP max but
  hide current"); split only if a real share scenario needs it (breaking).
- **`StatusActive { name }`** matches by name snapshot; widen to name + optional
  ref when packs start renaming conditions.
- **`weight_oz`** is unusual for pack authors; the loader can accept pounds as
  sugar later without changing the stored type.
- **`tools`/`languages`** are single free-text fields, not id-carrying lists; the
  stable-id rule bites only if the UI wants per-language checkboxes.
- **`ext`** is on campaign, entity, item and feature only; add per-type `ext` when
  a real plugin need appears (additive).
- **No string interning:** name snapshots are intentionally duplicated; interning
  is a later, additive optimization (but a breaking change to public field types).
- **`RefId` has no explicit length cap.** It stores the canonical string once plus
  two `u32` boundaries; the spans assume a reference fits in 4 GiB, which any sheet
  does. If a hard input cap is wanted, it belongs with input validation.
