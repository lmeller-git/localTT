# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back.

## Next, in order

1. Agents at the table, one step after the other:
   - More tools for the MCP server (`localtt --mcp`), so far for looking, talking, rolling and
     the reference: [`RFC-0009-agents.md`](RFC-0009-agents.md). The next one that acts needs a way to wait for
     changes, such as one's own turn. An agent that is the DM has the rights of a DM and only
     light protection against what players write to it: the people at the table trust each
     other.
   - A command to rename a seat, which an agent with a placeholder name asks for.
   - `localtt agent`, which runs a model on that server, a local Ollama first.
   - Adding, watching and pausing an agent in the browser.
   - Advisers who only read, a co-DM, and NPCs that belong to a player. These need new roles,
     because there is one DM seat.
2. A map document: a picture with a scale, sub-maps through its parent, and marks for where
   the groups are, shared like any other document. The region map comes first; a battlemap
   with a grid, tokens and areas is separate work on the same document, so agree on its shape
   with whoever builds that before starting. A battlemap fills the list of targets of
   `ENG-106`. The area of a spell, which `content::facts` reads from the text for the
   filters of the reference (`CONTENT-34`), is an addition to `SpellEffect` that belongs to
   it. Later, a distance can suggest the hours of a journey (`ENG-102`).
3. Items with two sides: a picture and a text on the back. An inventory line has no files of
   its own, so the picture has to move along when the item does (`ENG-104`).

## Later

| Item | Pick it up when |
|---|---|
| Schema 2.0: store spent slots and hit dice, class choices and proficiency lists, and drop 1.x. Findings and plan are in [`docs/schema-2.md`](docs/schema-2.md) (`VER-5`) | a feature needs another workaround for one of these shapes, or before a first release |
| Unpacking an equipment pack that is on a sheet into its contents; the reference knows them (`CONTENT-24`) | somebody buys one during play |
| Homebrew item editor for weapon and armor properties | manual attack lines and overrides prove insufficient |
| Swapping an invocation or a prepared spell while leveling up; now by hand on the sheet | somebody misses it in the form |
| Handwritten sheets: show each box as a picture, type the numbers by hand; no text recognition | there is an exported example with ink |
| Editing campaign settings (default roll audience, feed capacity, dawn hour) | the defaults get in the way |
| QR codes for join links | players join on phones; links are enough on tablets and laptops |
| History and undo: keep the old version of a document in a table when a command changes it. Needs a short RFC first: how long versions stay, who sees them, what deleting a document or a secret means, and what one undo takes back when a command changed several documents (`STORE-20`; kept whole, 2000 changes to a sheet are 17 MB) | somebody misses a change they cannot take back; a PDF update already keeps the sheet before it |
