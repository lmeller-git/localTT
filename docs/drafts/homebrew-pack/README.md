# Draft: pictures and files in packs

The format that works today is in [`docs/packs.md`](../../packs.md). This part is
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
