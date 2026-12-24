# Unit: domain (`localtt-core`)

Core is its own encapsulation unit. The stated intent (maintainer, plus
ARCH-2 and RFC-0001 section 6 "Plugins / scripting") is that it should be
usable by different kinds of engines, not just `localtt-engine`. This file
reviews the unit's contract with the outside world against that goal. The
crate internals are in [`crate-core.md`](crate-core.md).

## Contract today

Core exports two modules, `types` (the serialized data model and its
validation) and `builders` (assembly sugar). Its consumers are:

| Consumer | What it uses core for |
|---|---|
| engine | the data it reads and writes; ids; `DiceExpr` AST; ACL data |
| adapter | storage serialization; `SchemaVersion` gate |
| protocol | value types embedded in DTOs |
| web | value types for forms and rendering; id minting |
| server | ids, `TokenHash`, `CampaignBuilder` (session bootstrap) |
| integration | builders, golden fixtures, round-trips |

The unit boundary is clean in one direction: core depends on nothing in the
workspace and does no file or network I/O. The question is whether its
*vocabulary* is engine-neutral.

## Findings

### 1. Core encodes one ruleset, so it cannot serve "different kinds of engines" (High)

Much of core is D&D 5e 2014 rules vocabulary as closed enums and fixed
struct shapes, not data:

- `KnownStat` (`src/types.rs:677`): `Ac`, `Initiative`, `ProficiencyBonus`,
  `AbilityScore(Ability)`, `Save(Ability)`, `Skill(Skill)`,
  `PassiveScore(Skill)`, `SpellDc`.
- `Ability` (6), `Skill` (18), `StatGroup`, `AttackKind`.
- `StatblockBody` (`src/types.rs:1893`) has fixed 5e sections: `abilities`,
  `levels: Vec<ClassLevel>`, `cr: Option<ChallengeRating>`, `death_saves`,
  `exhaustion: u8`, `inspiration`, `coins` (cp/sp/ep/gp/pp), `spellcasting`.
- `ResourceKind::{SpellSlot, PactSlot, HitDie}`, `Recharge::{Short, Long, Dawn}`,
  `RestKind`.
- `ChallengeRating` accepts only 5e ratings.
- `WeaponTag`, `DamageType`, `ArmorProperties { max_dex_bonus, strength_req }`.
- `ViewField` (closed, 20 variants) names 5e sheet sections (`Saves`,
  `Skills`, `DeathSaves`, `Spells`). The access model is therefore tied to
  the 5e sheet layout.
- `FeedPayload::ConcentrationEnded`, `StatusKind::Concentration`.
- `SECONDS_PER_ROUND = 6` and the ten-day week.

An engine for another system (or for 5e 2024 with different subclass and
weapon-mastery data) cannot reuse core without forking it. Unknown enum tags
fail deserialization by design (DESIGN.md section 4 rule 7), so extension
means a major schema bump, not additive data. The `Ext` slot and
`StatKey::Custom` are the only real extension points, and they are untyped.

Neither direction is wrong, but the stated goal and the built crate disagree.
Pick one:

- **Option A: core is "the localtt 5e domain".** Then say so in ARCH-2 and
  DESIGN.md, and drop the "usable by different engines" goal. Other engines
  for *5e* can still reuse it. This is the cheapest option, and the current
  code already fits it.
- **Option B: split core in two.** A system-neutral kernel (`Id<T>`,
  `CampaignTime`/`UnixTime`, `SchemaVersion`, `Namespace`/`RefId`/`ContentRef`,
  `Entity<B>` header + `Body` trait, ACL + a field-mask type parameterized or
  keyed by string, `DiceExpr`/`Roll`/`FeedEntry` envelope, `Ext`). Then a
  `localtt-5e` (or `localtt-core-5e`) crate with `StatblockBody`, stats,
  skills, items, resources and statuses. `Body` would need to stop being
  sealed (or become sealed per ruleset crate), and `AnyEntity` would become
  ruleset-generic or move to the ruleset crate.

Option B is a large change. It pays off only if a second ruleset or a
plugin-supplied body is actually planned. If it is, the cheapest time to
split is before the HTTP API (which embeds these types, see
[`00-overall.md`](00-overall.md#1-wire-contract-ownership-is-split-across-three-crates-high))
gets external consumers.

### 2. Identity and transport concerns live in the domain (Medium)

Core holds `Player { token_hash, last_seen }`, `TokenHash` (with an
`is_sha256` check), and `Role`. The *roster* is domain data, and so are
membership and roles. A credential hash is a server/auth concern stored next
to it. It is in core because the roster lives on the campaign document and
the document is persisted as one blob. Every other engine built on core
inherits a specific bearer-token scheme.

**Recommendation:** keep `Player`/`Role` in core. Consider moving credentials
to a separate store-level record keyed by `PlayerId` (the adapter already
projects columns), or at least make the field an opaque
`Option<CredentialRef>` so the hash algorithm is not part of the domain type.

### 3. Engine-specific state in the campaign document (Low)

`Campaign.initiative` (with `round` and `current`) is the localtt engine's
initiative queue, persisted in core's campaign type. The same applies to
`CampaignSettings { feed_capacity, dawn_hour }`. This is fine for Option A
above. Under Option B it belongs in the 5e/engine layer or in `ext`.

### 4. Id minting is ambient (Low, but crosses the unit boundary)

`Id::<T>::new()` (`src/types.rs:48`) calls `Uuid::now_v7()`, which reads the
system clock and OS randomness. This is the one place core touches the
environment. It leaks into every consumer: the engine mints element ids
ambiently (see [`crate-engine.md`](crate-engine.md)), and the WASM client
needs `uuid/js` to make it link. For a domain crate meant to be reusable, and
an engine that otherwise injects all nondeterminism, `Id::new()` should be
either behind a default-on feature or replaced by an injected id source.
`Id::from_uuid` already exists for the injected path.

### 5. The data model is a public wire format with public fields (Low, by design)

Every struct field is `pub`, except `Entity::kind`. For a serialized data
model that is a deliberate and reasonable choice. But it means core offers no
encapsulation of the invariants listed in DESIGN.md section 7 (element id
uniqueness, one DM, owners exist). Any consumer, including a third-party
engine, can build documents the localtt engine would reject. That is
acceptable if it is documented as "core is data; the engine is the validator".
DESIGN.md section 7 says roughly that already. Under Option B, the kernel
should carry the generic invariants (for example, element ids unique within a
list) as a `validate()` that every engine can call.

## Doc drift

- ARCH-2 / DESIGN.md section 1: "can later be extracted as a plugin-facing
  crate". As built, the crate is already separate but is not plugin-facing in
  the sense of finding 1.
- DESIGN.md section 1 "no I/O": see finding 4.
