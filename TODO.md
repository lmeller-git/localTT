# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back. The TUI is frozen (`ARCH-41`): new features are browser-only.

## Next, in order

1. **Check a sheet against the rules.** Works on any character, not only an imported one.
   A finding asks whether a difference is on purpose; it is never an error.
   - Firm: ability modifiers, proficiency bonus, saves, skills, initiative, passive
     perception, spell save DC, slots, to-hit bonus, and whether the maximum hit points are
     possible.
   - Loose, because species, feats and subclasses add some: how many skills and spells.
   - Not: damage (fighting styles change it) and classes without data. Say what was not
     checked.
2. **Fill a new character from the official 2014 form-fillable PDF.** Best effort: fill
   what can be read, list the rest once above the form, keep the PDF attached.
   - Players put score and modifier in either box; the pair tells which is which.
   - Where a number differs, the calculated one counts, with a button to keep the written
     one as an override. AC and attacks are kept as written.
   - The features box stays one text entry. Equipment is split at commas and linked by
     exact name only.
   - Any other PDF is only attached.

## Later

| Item | Pick it up when |
|---|---|
| Doubled dice for a critical hit | rolling damage twice gets in the way |
| Attack and cast flow on the turn card: pick targets, roll to hit or ask for saves, apply damage, spend the slot, start concentration. One flow, not separate buttons; needs its own spec. | rolling from an attack line has been used in play |
| Browser cast dialog that picks a spell and slot level | part of that flow |
| Spell data beyond level, school, concentration and ritual (upcast text, damage) | that flow needs it |
| Monster attacks from `ext["src.open5e"]` as prefilled manual attack lines | manual attack lines exist |
| Weapon proficiency in derived attacks | manual attack lines prove insufficient |
| Homebrew item editor for weapon and armor properties | manual attack lines and overrides prove insufficient |
| Refill, restore and clamp for non-constant `Resource::max` (they warn and skip today) | a client can create such a resource |
| Level-up screen: new features, subclass, ability scores, hit points, spells. The class data already says what each level brings (`ENG-79`) | the import is done |
| Handwritten sheets: show each box as a picture, type the numbers by hand; no text recognition | there is an exported example with ink |
| Write a character into the printed sheet as a PDF | someone wants to print one |
| Editing campaign settings (default roll audience, feed capacity, dawn hour) | the defaults get in the way |
| QR codes for join links | players join on phones; links are enough on tablets and laptops |
| Browser tests for accessibility and narrow layouts | the steps above settle the layout |
| Replace the Trunk inline-loader CSP allowance with a hash or nonce | the steps above are done |
| Ship `crates/localtt-adapter/data/` with an installed binary; `SHIPPED_DATA_ROOT` is a build-time path | it is distributed outside Docker |
| Remove the TUI | it gets in the way of a change (`ARCH-41`) |
