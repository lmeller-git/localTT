# Homebrew packs

A pack adds your own classes, subclasses, races, backgrounds, feats, spells, items and
creatures beside the SRD, or puts them in its place. It is a folder of text files in `<data>/reference`. The folder's name is its namespace, such as
`pack.home`. The files are read when the server starts. After a change, open "Books and packs"
in the menu (expanded view) and press "Look again". There the DM also switches packs off and on
for this campaign, and adds a pack that lies in another folder by its path.

You need not write the files by hand. In the expanded view the DM presses "New...", "Entry for
the reference", and pastes or types what the book says. The app sorts it into the format below,
the DM corrects it, and "Save" puts the file into the pack, or into a new `pack.home`, and uses
it at once. "Edit" on an entry in Reference opens its file again. A fact that was not found is
an example behind a `#`. The text stays on your server.

[`examples/pack.home`](examples/pack.home) is a working pack to copy. Open books need none of
this: `localtt packs` builds them, and it converts homebrew in the format of 5etools
([`content-sources.md`](content-sources.md)).

```
pack.home/
├── pack.toml                    # who made it
├── classes/gunslinger.md        # becomes pack.home:class/gunslinger
├── subclasses/deadeye.md        # becomes pack.home:subclass/deadeye
├── races/ridge-dwarf.md         # becomes pack.home:race/ridge-dwarf
├── backgrounds/ferry-keeper.md  # becomes pack.home:background/ferry-keeper
├── feats/steady-hands.md        # becomes pack.home:feat/steady-hands
├── spells/ember-lash.md         # becomes pack.home:spell/ember-lash
├── items/ring-of-protection.md  # becomes pack.home:item/ring-of-protection
└── monsters/ash-hound.md        # becomes pack.home:monster/ash-hound
```

- One file per entry. The folder gives the kind and the file name the id, so neither is
  written twice. Renaming a file changes its id. File names use lower-case letters, digits
  and dashes; a `README.md` is ignored.
- The facts the app computes with are TOML between two `+++` lines. Everything below is the
  description, in Markdown.
- Only `name` is required, and `class` for a subclass. An entry without the rest is text you
  can look up. A feat never has more: write what it asks for into the text.
- A file with a mistake is left out, and the server says at startup which file and why. The
  rest of the pack still loads.

`pack.toml` needs only `name`. `author` and `license` are texts. The rest sorts the pack into
a long list:

```toml
name = "The Deep Crypt"
author = "Ann, Ben"
license = "CC-BY-4.0"
kind = "adventure"          # core, supplement, setting, adventure or homebrew (without it)
edition = "2014"            # or 2024
published = "2026-03"       # a year, a month or a day
```

## Fields

| Field | On | Meaning |
|---|---|---|
| `name` | all | the name on the sheet |
| `replaces` | all | the entry this one takes the place of, such as an SRD id |
| `dm_only` | all | `true` hides the entry from players' searches |
| `hit_die` | class | such as `"d10"` |
| `saves` | class | two of `str dex con int wis cha` |
| `skills` | class | how many to `choose`, and `from` which; without `from` any skill |
| `spellcasting` | class | `ability`, and `slots`: `full`, `half`, `third` or `pact`; `cantrips` and `spells` say how many are known from a level on, such as `{ 1 = 2, 4 = 3 }`; `spellbook` counts the same way what a wizard writes down by themselves |
| `features` | class, subclass | what each level brings (see Class features) |
| `choices` | class, subclass | what the player chooses on the way (see Choices) |
| `spells` | subclass | spells that are always prepared, by class level, such as `{ 3 = ["Bless"] }` |
| `spell_list` | subclass | names of spells that count as being on the list of the class |
| `multiclass` | class | what it takes and gives as a second class (see Multiclassing) |
| `training` | class, subclass, race, background | proficiencies and languages (see Training) |
| `equipment` | class, background | what a new character starts with (see Starting equipment) |
| `coins` | background | the money in the pouch, such as `"15 gp"` |
| `feature` | background | the name of its feature |
| `personality`, `ideals`, `bonds`, `flaws` | background | suggestions for these boxes, a list each |
| `race` | race | the race this is a kind of, such as `"Dwarf"`; everything that one gives counts too |
| `abilities`, `free_abilities` | race | points on scores, such as `{ dex = 2 }`, and how many other scores the player raises by one |
| `size`, `speed`, `senses` | race | such as `"small"`, `25` and `"darkvision 60 ft."` |
| `traits` | race | the names that go onto the sheet; `choices` gives one of them options, such as `"Clan Mark" = ["Eagle", "Goat"]` |
| `cantrips` | race | each with the `ability` it is cast with, and a `name`, or a `class` whose list the player chooses from |
| `hit_points` | race, subclass | how many come with every level, on top of the hit die |
| `feat` | race | `true` when the player also takes a feat |
| `class` | subclass | the name of its class; every subclass needs it |
| `level`, `school` | spell | `0` is a cantrip (see Spells and creatures) |
| `classes` | spell | the classes that have it on their list |
| `casting_time`, `range`, `components`, `duration` | spell | as a book writes them |
| `ritual` | spell | `true` when it can be cast as one |
| `ac`, `hp`, `abilities` | creature | such as `13`, `22` and `{ str = 14, dex = 15, con = 12, int = 3, wis = 12, cha = 6 }`; all three or none |
| `cr` | creature | such as `5` or `"1/4"`; `0` without it |
| `kind` | item | `weapon armor shield wondrous gear other` |
| `attunement` | item | `true` when it needs attunement |
| `weight`, `cost` | item | such as `"3 lb"` and `"15 gp"` |
| `weapon` | item | `category` (`simple` or `martial`, for the proficiency), `damage`, `type`, `versatile`, `range`, `tags`, and `bonus`: what a +1 weapon adds to its own attack and damage |
| `armor`, `shield` | item | `ac`, `max_dex`, `strength`, `stealth_disadvantage`; a shield's `ac` is its bonus |
| `group` | item | what rules ask for that this item is one of, such as `"musical instrument"` or `"holy symbol"`; an ordinary weapon with a `category` needs none |
| `contents` | item | what is in a pack, such as `["backpack", "10 torches", "any holy symbol"]` |
| `unidentified` | item | the plain `name` and `text` to suggest while nobody knows the item |
| `bonus` | item | one block per bonus: `to`, `add`, and `when` (see Conditions) |

`to` takes the names the engine uses: `ac`, `save`, `save.wis`, `check`, `skill.stealth`,
`attack`, `attack.ranged`, `spell.dc`, `initiative`, `speed`,
`turn.attacks`, `turn.actions`, `turn.bonus_actions`, `turn.reactions` and so on. An item cannot
change `hp.max`, and a pack that tries is refused.

## Spells and creatures

```toml
name = "Ember Lash"
level = 1
school = "Evocation"
classes = ["Sorcerer", "Wizard"]
casting_time = "1 action"
range = "30 feet"
components = "V, S, M (a scorched leather cord)"
duration = "Concentration, up to 1 minute"
```

- Do not repeat these lines in the text; the app puts them above it. `duration` also says
  whether the spell takes concentration.
- What a spell rolls is read from its text, if that is worded like a book: `Make a melee
  spell attack`, `a Dexterity saving throw`, `takes 1d10 fire damage`. What a higher slot
  adds is the paragraph that starts with `**At Higher Levels.**`.
- The attacks of a creature are read from its text too. Each is a paragraph such as
  `**Bite.** Melee Weapon Attack: +4 to hit, reach 5 ft., one target. Hit: 6 (1d8 + 2)
  piercing damage.`
- So are its defences, from lines such as `**Damage Resistances** cold; slashing from
  nonmagical attacks`, `**Damage Vulnerabilities**`, `**Damage Immunities**` and `**Condition
  Immunities**`. If the text says that its weapon attacks are magical, they are.
- Speed, senses and everything else stay text.
- The text of an item, a race, a class or a subclass counts too, if it is worded like a book:
  `You have resistance to cold damage`, `You are immune to disease`.

## Class features

```toml
[features]
1 = ["Quick Draw"]
2 = ["Trick Shot", "Gun Order"]
4 = ["Ability Score Improvement"]
7 = ["Gun Order feature"]
9 = ["Quick Draw (two targets)"]
```

- A feature goes onto the sheet when a character reaches its level. Give its text a heading
  with the same name, such as `### Quick Draw`, and it opens from the sheet.
- Three kinds of names are not put on the sheet: `Ability Score Improvement`, a choice of
  subclass (`Gun Order`, because a later row says `Gun Order feature`), and a name that was
  there before, which stands for the same feature getting better.

A subclass has the same table with the class levels it brings something at. Every name in
it goes onto the sheet of a character with that subclass:

```toml
name = "Deadeye"
class = "Gunslinger"

[features]
3 = ["Steady Aim"]
7 = ["Ricochet"]
```

## Choices

A class can let the player choose something at a level, such as a fighting style:

```toml
[choices."Shooting Stance"]
count = { 2 = 1, 10 = 2 }
from = ["Hip Fire", { name = "Long Watch", level = 10, needs = "a rifle" }]
```

- The name is that of the feature. `count` says how many there are in all from a level on.
- An option is a name, or a name with the class `level` it takes and what else it `needs`,
  as text. Without `from` the player writes their own. Give each option a heading below that
  of the feature, such as `#### Hip Fire`, so that it opens from the sheet.
- `kind` is for choices that are not options: `skill`, `expertise`, `cantrip` and `spell`
  (each on top of what the class has), or `any_class`, which is how many of the spells may
  come from the list of another class. These have no `from`.
- A subclass that gives one more of a choice of its class uses the same name without `from`.
- The skills of a new character, the subclass and ability scores have their own fields above.

## Training

What somebody is proficient in, and the languages they speak:

```toml
[training]
skills = ["athletics", "insight"]
armor = ["light armor", "shields"]
weapons = ["simple weapons", "longswords"]
tools = ["water vehicles"]
languages = ["Dwarvish"]
choose = [{ kind = "tool", from = ["musical instrument", "gaming set"] }, { kind = "language", count = 2 }]
```

- `choose` is for tools and languages the player picks; `kind` is `tool`, `language` or
  `tool_or_language`. `from` lists names, and a `group` stands for all its items. Without
  `from` any will do.
- `choose_skills` takes a count and a list like the `skills` of a class. A class has its own
  field for them, and its saves.

## Starting equipment

A list for each choice, with its options. A choice with one option is given to everybody:

```toml
equipment = [
    ["chain mail", "leather armor + longbow + 20 arrows"],
    ["any martial weapon + shield", "2 any martial weapon"],
    ["explorer's pack"],
]
```

- An item is a name with a count before it. A name that the loaded sources know links to that
  entry; word order, plurals and what is in parentheses do not matter, so `hempen rope` finds
  "Rope, Hempen (50 feet)". Any other name is written onto the sheet as it is.
- `any` before a group lets the player pick one of its items.

## Multiclassing

```toml
[multiclass]
requires = ["dex"]
weapons = ["firearms"]
```

`requires` lists the abilities that need a score of 13. `any = true` asks for only one of
them, and `minimum` for another score. `armor`, `weapons`, `tools` and `skills` (as for the
class) are what somebody gains who takes this class as a second one.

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

## Text, pictures and files

The description is Markdown: headings, bold and slanted text, lists, quotes, tables and
links. An empty line starts a new paragraph. HTML shows as typed.

A picture or other file can sit anywhere in the pack. Link to it from the entry, relative to
the entry's file:

```
![A gold ring](ring-of-protection.png)
[Map of the crypt](../maps/crypt.pdf)
```

- PNG, JPEG and WebP show on the page. Any other file, such as a PDF, is a link that saves
  it. SVG cannot be shown as a picture, because it can carry scripts.
- A link must stay inside the pack, and a file may be at most 20 MB. The server says at
  startup which link leads nowhere; the entry still loads.
- Links to websites open in a new tab. The app never loads a picture from the internet, so
  a game works offline.
- A file is as secret as the entries that link to it: a player can open it once they can
  read one of them. A file that no entry links to is not served.

Notes, handouts, features and descriptions typed into the app are formatted the same way,
but there a single line break stays a line break, and they cannot show pictures. A web
address becomes a link by itself, for example to a shared PDF.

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

Mark the item when you add it: a player who has already seen its name knows it.

## Treasure prepared ahead

An item handout holds an item from the rules, from a pack, or written by hand, with a
quantity. It can be marked "Not identified" as above. It stays with the DM until they give
it, and it can be given more than once. A player the handout is shared with sees what they
would see on their sheet, and can open the entry it links to, also a `dm_only` one.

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
