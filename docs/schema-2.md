# Schema 2.0: findings and plan

Deferred (`VER-5`). This holds what was measured on 2026-12-28 at schema `1.13`, so that
the next look starts from it. The version rules that apply today are in
[`crates/localtt-core/DESIGN.md`](../crates/localtt-core/DESIGN.md) section 5.

## Verdict

No rebuild from the ground up. Backwards compatibility costs little; what costs is a few
stored shapes that the code has to work around. A 2.0 changes those and drops 1.x at the
same time.

## What compatibility costs

| | Measured |
|---|---|
| Migrations written for the minor versions up to `1.13` | none; `DOC_MIGRATIONS` is empty |
| Version type, gate, migrations and their tests, over the last 11 bumps | 147 of about 14,700 added lines |
| `serde(default)` attributes in the stored types | 27 |
| Old campaign fixtures | 12 files, 121 KB |

Dropping 1.x removes an estimated 400 to 600 of 149,000 lines. A rebuild touches the 236
Rust files that use the stored types: rules, commands, merge, PDF, packs and browser.

## What to change

### 1. Spell slots and hit dice: store what was spent

The class lines already give the maximum, but a `Resource` stores its own as well. This
code reconciles the two:

- `follow_class_lines` in `rules/tables.rs` and `tracker_changes` in `level_up/mod.rs`
- `slot_choices` and `CastSlot::{Tracked, Granted}` in `casting/mod.rs`, `payable` in
  `commands/casting.rs`
- `restore_spent` in `merge/mod.rs`
- `web/src/trackers.rs`

Instead: the number spent per slot level, for pact slots and per hit die, and an optional
maximum set by hand. Feature, item and other trackers stay as they are. This is the only
change that needs a new major.

### 2. Class choices: store them

"Fighting Style: Defense" is found by looking for names in features and their text
(`chosen` in `rules/choices.rs`, `mentions` and `choose_options` in `level_up/mod.rs`).
Instead: the feature entry says which choice it answers and with which option. The text
search stays for entries written by hand or imported.

### 3. Armor and weapon proficiencies: lists

They are free text, read by `rules/written.rs`, `weapon_proficiency.rs` and
`armor_proficiency.rs` (478 lines with tests). Instead: a list of categories and single
items, plus a line of free text. Reading text moves to the PDF import and does not go away.

### 4. Remove what nothing uses

- `AttackEntry.from_inventory`, `FeatureEntry.resource_id`, `Player.last_seen`: the app
  never fills them. The first two are only copied and repaired.
- The commands `ShortRest` and `LongRest` for a single creature. The TUI was their last
  user.

Changes 2 and 3 could also be made as minor versions, by adding fields beside the old
ones, if one of them is needed earlier.

## What goes with 1.x

- `SchemaVersion::accepts` takes every older major today. It has to refuse 1.x, and
  `VER-2` changes with it.
- The fixtures of every `1.x`; the first new one is `v2.0`. The rules in
  [`fixtures/campaigns/README.md`](../fixtures/campaigns/README.md) stay.
- Defaults that exist only for older documents, and the version notes in comments. The
  notes "Empty as of v1.2" in `store/doc_migrations.rs` are out of date already.
- The adoption of the old `server.token` file and the tolerance for short token hashes.
- The gate and the migration registry stay.

## What stops loading

Campaign files and their backups, export bundles, character PDFs and the characters in the
builder's browser storage. Whoever has some to keep needs a conversion from the last `1.x` to
`2.0`: one document migration for changes 1 to 4, tested against its fixture. With
it, the older fixtures can stay too, because they load as that version.

Homebrew packs and the reference snapshot have a version of their own, but share types with
the sheet. Check [`packs.md`](packs.md) and `examples/` if an item type changes.

## Before starting

1. Ask who has campaigns, PDFs or builder characters to keep.
2. Decide between refusing 1.x and the conversion.
3. Work in stacked changes, one per section above, and release them as one version: a
   half-finished 2.0 must not write files that somebody keeps.
