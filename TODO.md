# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back. The TUI is frozen (`ARCH-41`): new features are browser-only.

## Next, in order

1. A character builder without a campaign, and a PDF that carries the character:
   [`RFC-0006-character-builder.md`](RFC-0006-character-builder.md), in the order of its
   section 5.
2. The private rulebook pack from the list below.

## Later

| Item | Pick it up when |
|---|---|
| Attack and cast flow on the turn card: pick targets, roll to hit or ask for saves, apply damage, spend the slot, start concentration. One flow, not separate buttons; needs its own spec. | rolling from an attack line has been used in play |
| A private pack with the rest of the base rulebook: its subclasses, feats, backgrounds and subraces, written by hand or imported. That text is not under an open licence, so it lives in `<data>/reference` of whoever owns the book and never in this repository. Open5e has more subclasses, feats and backgrounds under open licences, which the converter could read as further namespaces. | the new-character and level-up forms have been used; packs can describe all of these (`CONTENT-25`) |
| Unpacking an equipment pack that is on a sheet into its contents; the reference knows them (`CONTENT-24`) | somebody buys one during play |
| Browser cast dialog that picks a spell and slot level | part of that flow |
| Spell data beyond level, school, concentration and ritual (upcast text, damage) | that flow needs it |
| Homebrew item editor for weapon and armor properties | manual attack lines and overrides prove insufficient |
| Trackers that calculate their maximum from the sheet (`CHA`, proficiency bonus, level) in the tracker form; the engine refills them (`ENG-85`) | adjusting a tracker after a level or a new score is forgotten |
| Swapping an invocation or a prepared spell while leveling up; now by hand on the sheet | somebody misses it in the form |
| Handwritten sheets: show each box as a picture, type the numbers by hand; no text recognition | there is an exported example with ink |
| Editing campaign settings (default roll audience, feed capacity, dawn hour) | the defaults get in the way |
| QR codes for join links | players join on phones; links are enough on tablets and laptops |
| History and undo: keep the old version of a document in a table when a command changes it. Needs a short RFC first: how long versions stay, who sees them, what deleting a document or a secret means, and what one undo takes back when a command changed several documents (`STORE-20`; kept whole, 2000 changes to a sheet are 17 MB) | somebody misses a change they cannot take back; a PDF update already keeps the sheet before it |
| Remove the TUI | it gets in the way of a change (`ARCH-41`) |
