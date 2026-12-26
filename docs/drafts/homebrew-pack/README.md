# Draft: homebrew pack format

A proposal to react to (`CONTENT-8`). Nothing reads these files yet.

A pack is a folder in `<data>/reference`. Its name is its namespace:

```
pack.home/
├── pack.toml                    # who made it
├── classes/gunslinger.md        # becomes pack.home:class/gunslinger
└── items/
    ├── ring-of-protection.md    # becomes pack.home:item/ring-of-protection
    └── ring-of-protection.png   # a picture that file links to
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
| `bonus` | item | one block per bonus: `to`, `add`, and `when` (see Conditions) |
| `image` | all | the main picture, a file in the pack |
| `unidentified` | item | what a player sees before they know the item: `name` and `text` |

`to` takes the names the engine uses: `ac`, `save`, `save.wis`, `check`, `skill.stealth`,
`attack`, `attack.ranged`, `spell.dc`, `initiative`, `speed` and so on.

## Conditions

`when` says when a bonus counts. Without it the bonus always counts.

| Written as | Counts when |
|---|---|
| `"attuned"` or `"equipped"` | that one is true |
| `{ status = "Raging" }` | that status is on the sheet |
| `["attuned", "equipped"]` | all of them are true; short for `{ all = [...] }` |
| `{ any = ["attuned", { status = "Raging" }] }` | at least one is true |
| `{ not = "equipped" }` | it is not true |

They nest: `{ all = ["equipped", { not = { status = "Raging" } }] }`.

OR needs its own form. Two bonus blocks would add up when both are true.

## Pictures and other files

- Any file that is not `.md` or `.toml` can sit beside the entries. Link to it as usual in
  Markdown, relative to the file: `![The ring](ring-of-protection.png)`.
- PNG, JPEG and WebP show on the page. Anything else, such as a PDF map, is a link to
  open. No SVG, because it can carry scripts.
- A link must stay inside the pack, and a missing file is reported at startup.
- Links to websites stay links. The app never loads pictures from the internet, so a game
  works offline.
- A file is as secret as the entries that link to it.

This needs descriptions to be shown as formatted Markdown; today they are plain text.

## Items nobody has identified

Whether an item is known belongs to the copy on a sheet, not to the pack: one character
may know the ring while another does not. It works for SRD items and items typed by hand
too.

When the DM gives an item, they can mark it "not identified". The form starts from the
`unidentified` block, or the DM types a name and a look. Until the DM reveals it:

- The player sees that name and text. The real name, description, picture and link are not
  sent to their browser at all.
- They can equip, attune, use, give away or drop it like any other item.
- Its bonuses count, and the number shows them under the name the player knows: "Plain
  silver ring +1".
- The item carries no mark that something is hidden. The DM sees both names.
- Whoever gets it next does not know it either.

`dm_only` is separate: it keeps an entry out of players' searches. Once an identified item
is on their sheet, they can read it.

## Replacing entries

`replaces` points links to one entry at another. A sheet that links to the SRD ring then
uses the pack's ring, and searches show that one. Removing the pack brings the SRD's back,
because the sheet itself never changes. Entries are swapped whole, never merged.

When several entries replace the same one:

- **In different packs:** the pack listed first in `<data>/reference/order.toml` wins:
  `order = ["pack.home", "pack.tome"]`. Packs that are not listed come after, by folder
  name. An overlap the list does not settle is reported at startup, naming both packs and
  the winner.
- **In one pack:** that is a mistake. It is reported, and neither replaces anything.
- **One after the other:** if `pack.tome` replaces the SRD ring and `pack.home` replaces
  `pack.tome`'s, the last one counts. A circle is reported, and none of it applies.

The entries that lose stay usable under their own id: searches show them with the name of
their pack, and a sheet that links to one directly keeps it.

## Decided

- One file per entry.
- A player can read a `dm_only` item they own, once it is identified.
- Only the DM identifies an item, with one click.

## Open question

- Are the rules for several replacements right?
