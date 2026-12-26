# Draft: homebrew pack format

A proposal to react to (`CONTENT-8`). Nothing reads these files yet.

A pack is a folder in `<data>/reference`. Its name is its namespace:

```
pack.home/
├── pack.toml                    # who made it
├── classes/gunslinger.md        # becomes pack.home:class/gunslinger
└── items/ring-of-protection.md  # becomes pack.home:item/ring-of-protection
```

- One file per entry. The folder gives the kind and the file name the id, so neither is
  written twice. Renaming a file changes its id.
- The facts the app computes with are TOML between two `+++` lines. Everything below is the
  description, in Markdown.
- Only `name` is required. A class or item without the rest is text you can look up.
- A misspelled field is an error that names the file, not a silent loss.

## Fields

| Field | On | Meaning |
|---|---|---|
| `name` | all | the name on the sheet |
| `replaces` | all | the entry this one takes the place of, such as an SRD id |
| `dm_only` | all | `true` hides the entry from players' searches |
| `hit_die` | class | such as `"d10"` |
| `saves` | class | two of `str dex con int wis cha` |
| `spellcasting` | class | `ability`, and `slots`: `full`, `half`, `third` or `pact` |
| `kind` | item | `weapon armor shield wondrous gear other` |
| `attunement` | item | `true` when it needs attunement |
| `weight`, `cost` | item | such as `"3 lb"` and `"15 gp"` |
| `weapon` | item | `damage`, `type`, `versatile`, `range`, `tags` |
| `armor`, `shield` | item | `ac`, `max_dex`, `strength`, `stealth_disadvantage`; a shield's `ac` is its bonus |
| `bonus` | item | one block per bonus: `to`, `add`, and `when`: `equipped` or `attuned` |

`to` takes the names the engine uses: `ac`, `save`, `save.wis`, `check`, `skill.stealth`,
`attack`, `attack.ranged`, `spell.dc`, `initiative`, `speed` and so on.

## Open questions

1. **One file per entry, or one file for many?** Proposed: one each. Long descriptions stay
   readable, and an entry is easy to share.
2. **What does `replaces` do to existing sheets?** Proposed: a sheet that links to the SRD
   ring uses the pack's version, and searches show only that one. Removing the pack brings
   the SRD's back.
3. **What does a player see of a `dm_only` item they own?** Proposed: once it is on their
   sheet they can read it, but they cannot find it by searching.
