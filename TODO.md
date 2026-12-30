# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back.

## Next, in order

1. Rolls that still happen by themselves ask for the number first (`PROC-14`): the saves of a
   forced march, hit dice, and what else a pass over all forms finds. They follow
   the setting "Rolls" in the menu (`PROC-15`).
2. Resistances, immunities and vulnerabilities on the stat block, one per damage type and
   with "only from nonmagical attacks" as a flag, so that they set the switches on the DM's
   card (`ENG-106`). The reference has them as text for all 322 SRD monsters. An attack
   then has to say whether it is magical. Needs a schema version.
3. A portrait on the character sheet: mark one of the attached pictures, show it small on the
   front, and turn the sheet around to see it whole. The paper sheet has a box for it, so it
   is in the simple view.
4. A map document: a picture with a scale, sub-maps through its parent, and marks for where
   the groups are, shared like any other document. The region map comes first; a battlemap
   with a grid, tokens and areas is separate work on the same document, so agree on its shape
   with whoever builds that before starting. A battlemap fills the list of targets of
   `ENG-106`. The area of a spell, which about 80 SRD spells name in their text, is an
   addition to `SpellEffect` that belongs to it. Later, a distance can suggest the hours of a
   journey (`ENG-102`).
5. Items with two sides: a picture and a text on the back. An inventory line has no files of
   its own, so the picture has to move along when the item does (`ENG-104`).
6. An MCP server, so that an agent can play, advise or help the DM. With a seat of its own an
   agent can be a player or an NPC today. A co-DM and an adviser who only reads need new
   roles, because there is one DM seat. Needs a short RFC: notes that players wrote must not
   be able to talk a DM's agent into telling secrets.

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
