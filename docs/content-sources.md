# Where the content comes from

`localtt packs` lists the packs that can be built and `localtt packs build <name>...` builds
them into `<data>/reference` (`CONTENT-29`). This is what was checked about the right to do so,
on 2026-12-29, with the pages to read for yourself. It is not legal advice.

The files are downloaded from [Open5e](https://github.com/open5e/open5e-api) at fixed commits
and compared with a checksum. Open5e's own licence labels are not always right (it lists one
document as ORC in one place and as CC-BY in another), so each source was checked with its
publisher where that was possible.

## Packs

| Pack | Source | Licence | Shown by |
|---|---|---|---|
| `srd2014` | System Reference Document 5.1, Wizards of the Coast | CC-BY-4.0 | [the document, page 1](https://media.wizards.com/2023/downloads/dnd/SRD_CC_v5.1.pdf), [announcement](https://www.dndbeyond.com/posts/1439-ogl-1-0a-creative-commons) |
| `a5e` | Level Up: Advanced 5th Edition, with the Monstrous Menagerie, EN Publishing | CC-BY-4.0 | [A5E SRD, "Legal Information"](https://a5esrd.com/a5esrd) |
| `stds` | Spells That Don't Suck, with spells of Kibbles' Casting Compendium | CC-BY-4.0 | [the document](https://www.somanyrobots.com/s/Spells-That-Dont-Suck-compressed.pdf), [KibblesTasty](https://www.kthomebrew.com/krd) |
| `tob1`, `tob2`, `tob3` | Tome of Beasts 1 to 3, Kobold Press | OGL 1.0a, in part | lists for [1](https://kpogl.wikidot.com/publication:tome-of-beasts), [2](https://kpogl.wikidot.com/publication:tome-of-beasts-2), [3](https://kpogl.wikidot.com/publication:tome-of-beasts-3); [preview of 3](https://koboldpress.s3.us-east-2.amazonaws.com/tob3-preview.pdf) |
| `codex` | Creature Codex, Kobold Press | OGL 1.0a, in part | [list](https://kpogl.wikidot.com/publication:creature-codex) |
| `heroes` | Tome of Heroes, Kobold Press | OGL 1.0a, in part | [list](https://kpogl.wikidot.com/publication:tome-of-heroes) |
| `vault` | Vault of Magic, Kobold Press | OGL 1.0a, in part | [list](https://kpogl.wikidot.com/publication:vault-of-magic) |

**CC-BY-4.0** allows copying and changing, with the attribution. It stands in every entry, in
the app and in the `LICENSE.txt` of the pack.

**OGL 1.0a** covers only what a book declares as Open Game Content. The declaration is printed
in the book, and the Kobold Press books are not free to read. So this rests on the KPOGL wiki,
which quotes the declarations and lists what they cover. It is made by a fan and says itself
that Kobold Press does not endorse it. What Kobold Press publishes itself is the
[licence](https://koboldpress.com/open-game-license-version-1-0a/) and, in the preview of Tome
of Beasts 3, a declaration for that preview. If you own one of the books, compare the page with
the licence.

The licence also asks for a copy of itself, the copyright notices and a mark on what is open.
All are in the `LICENSE.txt` of the pack. The notices are those that Open5e and the preview
give; the page in the book may name more.

## What is left out

`leave_out` in
[`recipes.toml`](../crates/localtt-adapter/src/reference/build/recipes.toml) names it.

- **Records that the list of the book does not have:** 58 creatures of Tome of Beasts, 27 of
  the second, 41 of the third, 65 of the Creature Codex, 15 items of the Vault of Magic, and 4
  subclasses and a race of the Tome of Heroes. Named characters (demon lords, Baba Yaga's
  horsemen), the "Fabled" items and the "Specialty Consumables" are not open, and generic
  people from the appendices are doubtful. Some of the others may only be spelled differently;
  they stay out as well.
- **Weapons, armor and backgrounds of the Tome of Heroes:** the declaration does not name them.
- **Books that nobody could confirm:** Deep Magic, Deep Magic Extended, the Kobold Press
  Compilation, the Warlock zines, Tome of Beasts 2023, Tal'Dorei and Open5e's own additions.
- **The Black Flag creatures:** the current document is
  [CC-BY and ORC](https://koboldpress.com/kobold-press-releases-the-black-flag-reference-document-bfrd-in-creative-commons-updated-with-new-material-for-gms/),
  but Open5e has an older version, and 260 of its 360 creatures are those of the SRD again.

## Other official books

The Player's Handbook, Monster Manual, Dungeon Master's Guide, Tasha's, Mordenkainen's and the
others are not under an open licence beyond what the SRD has. No recipe can fetch them:

- D&D Beyond's [terms](https://www.dndbeyond.com/terms-conditions) forbid tools that extract
  its content.
- The [Fan Content Policy](https://company.wizards.com/en/legal/fancontentpolicy) forbids
  copying the books word for word.
- Wizards had copies of the data of 5etools
  [taken down](https://github.com/github/dmca/blob/master/2024/08/2024-08-07-wizards-of-the-coast.md).

What you type in from a book you own is a [pack of your own](packs.md). Keep it on your
machine.

## Homebrew files

`localtt packs convert FILE...` turns files in the JSON format of 5etools into the pack
`brew.<name>` (`CONTENT-32`). Much homebrew is passed around in it. The converter downloads
nothing, and no recipe has such files, because they rarely say what may be done with them:

- The [collection](https://github.com/TheGiddyLimit/homebrew) most of them come from has no
  licence, and some of its files are products that are sold.
- The command prints the source and the authors that a file names, and the `LICENSE.txt` of
  the pack repeats them. Ask the authors before you pass a pack on.

The list of packs shows the kind, the edition and the date of the book when the files have a
record `adventure` or `book`, or a date in the one about the source.

Which files you convert is up to you. What it reads and leaves out:

- Classes, subclasses, races, backgrounds, feats, spells, creatures, items, class options,
  conditions and rules. Books, adventures, vehicles, gods and pictures are left out, and the
  command says what.
- An entry can be a changed copy of another one, such as a wolf of the core book with one more
  attack. Name the file that has the original with `--using core.json`: things are looked up
  in it, and it does not get into the pack. Repeat it for more files. Files that are given
  without it become one pack together. Copies of an entry that is in none of them are left out.
- What was not understood stays in the text, and the entry has a note. `report.json` in the
  pack lists them all.

## Your own sources

`localtt packs build <name> --from recipes.toml` reads more recipes. They have the form of the
known ones; `from` can also be a path, starting at the recipes. The files have to be in the
form of Open5e (`data/v1` or the spells of `data/v2`).

```toml
[[pack]]
namespace = "mine"
title = "My Book"
about = "feats"
format = "open5e-book"
revision = "1"
license = "CC-BY-4.0"
attribution = "By me."
files = [{ name = "Feat", from = "feats.json" }]
```
