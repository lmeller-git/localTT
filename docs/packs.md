# Homebrew packs

A pack adds your own classes and items beside the SRD, or puts them in its place. It is a
folder of text files in `<data>/reference`. The folder's name is its namespace, such as
`pack.home`. The files are read when the server starts, so restart it after a change.

[`examples/pack.home`](examples/pack.home) is a working pack to copy.

```
pack.home/
├── pack.toml                    # who made it
├── classes/gunslinger.md        # becomes pack.home:class/gunslinger
└── items/ring-of-protection.md  # becomes pack.home:item/ring-of-protection
```

- One file per entry. The folder gives the kind and the file name the id, so neither is
  written twice. Renaming a file changes its id. File names use lower-case letters, digits
  and dashes; a `README.md` is ignored.
- The facts the app computes with are TOML between two `+++` lines. Everything below is the
  description, in Markdown.
- Only `name` is required. A class or item without the rest is text you can look up.
- A file with a mistake is left out, and the server says at startup which file and why. The
  rest of the pack still loads.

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
| `unidentified` | item | the plain `name` and `text` to suggest while nobody knows the item |
| `bonus` | item | one block per bonus: `to`, `add`, and `when` (see Conditions) |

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

## Entries only the DM can see

`dm_only = true` keeps an entry out of players' searches, and its page is "not found" to
them. Once one of their own sheets links to it, they can read it.

It keeps a surprise, not a secret from someone determined: a player who guesses the exact id
can add it to their sheet.

## Items nobody has identified

Whether an item is known belongs to the copy on a sheet, not to the pack: one character may
know the ring while another does not. It works for SRD items and items typed by hand too.

The DM ticks "Not identified" when adding an item to a sheet. The form starts from the
`unidentified` table, or the DM types a name and a look. Until the DM presses "Identify":

- The player sees that name and text. The real item is not sent to their browser at all.
- They can equip, attune, use, give away or drop it like any other item. Whoever gets it
  does not know it either.
- Its bonuses count, under the name the player knows. Rolls that everyone sees use that
  name too, also when the DM rolls.
- Nothing says that something is hidden. A `dm_only` entry stays closed to the player.

Mark the item when you add it: a player who has already seen its name knows it. An item in a
handout is always known.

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
