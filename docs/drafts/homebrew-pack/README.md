# Draft: what packs do not do yet

The format that works today is in [`docs/packs.md`](../../packs.md). These two parts are
agreed but not built.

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
