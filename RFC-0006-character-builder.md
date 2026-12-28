# RFC-0006: a character builder without a campaign, and a PDF that carries the character

| | |
|---|---|
| **Status** | Direction agreed (2026-12-28); all steps of section 5 are built; the pages of step 2 are fine for now, step 5 is approved, step 7 waits for the maintainer to try it |
| **Scope** | Export and import of one character, a standalone browser page, merging into a campaign |
| **Afterwards** | As-built details move to `docs/`, decisions to `docs/decisions.md`, and this file goes away |

## 1. Goal

Players create characters, level them up and try things out on their own, without the DM's
server. The result travels as a PDF, which a campaign can import. The server keeps
everything it can do today.

Not part of this:

- Filling in the official character sheet. The PDF has a layout of our own.
- Typing into the PDF. This comes back together with handwritten sheets (`TODO.md`).
- Party, clock, battle, handouts and rolls in the builder.

## 2. The builder

- A static page. The rules run in the browser, and nothing a player types is uploaded.
- The same screens as the campaign client, not a copy: sheet, creation, level-up, check and
  reference. The client gets one switch: ask the server, or the rules inside the page.
- Behind that switch sits a hidden campaign with one person, so every edit works unchanged.
- It holds several characters. "Duplicate" makes a scrap copy with an id of its own that
  remembers where it came from.
- **The PDF is the save file.** The browser keeps work in progress, but Safari can delete
  it after a week without a visit. The page shows "not exported yet".
- Only the free rules are included. Text from the rest of the rulebook is not under an open
  licence and never goes into a build that is passed on. The page names the licences of the
  free rules and the fonts.

### Ways to hand it out

| Way | For whom | Notes |
|---|---|---|
| GitHub Pages of this repository, `lmeller-git.github.io/localTT` | everybody, also tablets | switched on once in the repository settings; published by hand, so it does not get ahead of the DMs' servers |
| A tarball | players on a computer, also without internet | holds the page as **one HTML file** to double-click; the same file for every system |
| The localtt server | players in a campaign | later, if somebody misses it |

The page in the tarball must be a single file with the program, styles and rules inside. In
a test with today's client, a normal Firefox showed an empty page for the usual folder
opened from disk, and the working client for the single file (7 MB, without the rules). Other
browsers are not tested. The page therefore must not depend on loading further files or on
the path in its address, which the subfolder on GitHub Pages needs too.

Work in progress belongs to the place the page was opened from: the public page and the
tarball do not see each other's characters. The PDF moves them.

## 3. The PDF

- Pages for reading and printing, with the displayed values (`override ?? computed`).
- The full character is attached inside the file as versioned data. Import reads only this.
- It also holds the character's id, its origin if it is a copy, the schema version, and the
  last version shared with a campaign (section 4).
- **Left out, and listed on export:** attached files, companions, timed effects, rolls and
  handouts. Homebrew travels as names only.
- An export contains what the player may see, also when the DM exports. An unidentified item
  stays unidentified.

**Main risk:** programs that rewrite the file can drop the data. In a test it survived
Ghostscript and merging two files, but not `pdftocairo`, which works like some "print to PDF"
functions. An import without data says so and asks for the original file.

## 4. Import into a campaign

The file is not trusted: the same limits and checks apply as for today's PDF import. A new
character keeps the id from the file, so that the campaign recognizes it later.

If the character or its origin is already there, the player chooses: update it, or add a
second one. An update merges three versions: the campaign's, the file's, and the last one
that both shared. The shared one comes from the file, or from the PDF attached at the first
import. If neither exists, every difference is a question.

| Situation | What happens |
|---|---|
| Changed on one side only | taken without a question |
| Changed on both sides | the player sees both and picks |
| A level-up on both sides | one question, because its choices belong together |
| Hit points, spent slots, conditions | always the campaign's |
| Hidden details of an item | untouched, and never shown to the player |

- "Take everything from the file" is available as well; hit points, spent slots, conditions
  and hidden details stay the campaign's even then.
- Nothing is saved before the player confirms. Then it is one change, refused if the sheet
  changed in the meantime.
- The app has no undo, so the old version is attached to the character as a PDF.
- The DM does not have to approve: players can already edit their own sheet.
- A file from a newer version gets a warning. Today unknown fields are dropped silently.

## 5. Order

One pull request each. The maintainer tries 2, 5 and 7 before they are final.

1. Data format, with the last shared version; export and import on the server. Every sample
   character survives a round trip.
2. The pages of the PDF.
3. Reference data and PDF code separated from the database code, so that they build for the
   browser.
4. The switch in the client.
5. The builder page, its publishing and the tarball.
6. The merge rules.
7. The merge screen.

## 6. Known so far

- The rules, the free reference data and the PDF code run in Firefox (`ARCH-49`): 2.9 MB
  compressed with the fonts and the test itself, next to 1.7 MB for today's client. Reading
  the rules takes about 1 ms, a sheet with its PDF about 5 ms. Uncompressed they are 13 MB,
  4 MB of it reference data. The single file holds them compressed and has 6.2 MB.
- `krilla` 0.8 needs a newer Rust than the workspace supports; 0.7 does not.
- The PDF uses Alegreya, which is under the OFL (`ARCH-48`). Its three files take 0.9 MB of
  the program.
- The merge rules are in the engine (`docs/engine.md` section 6.4, `ENG-89`), the update is
  `ARCH-52`.
- **Open:** a file from the builder is always compared with the first import. Whoever updates
  the campaign from the builder again and again is asked about each new level. A list of the
  earlier versions in the file would show which one is newer.
