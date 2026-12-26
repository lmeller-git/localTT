# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back. The TUI is frozen (`ARCH-41`): new features are browser-only.

## Next, in order

1. **Sharing**
   - A `SetAcl` command for the owner or the DM, and a "Share with..." control on
     notes, handouts and sheets: read or write, no field masks. Today the browser
     creates every document without grants and nothing edits them, so a player
     cannot see a DM's text handout.
2. **Finish the paper sheet**
   - Edit coins, languages, tools, identity, size, creature type, challenge rating
     and features, and add or remove a class line. Editing coins is also how the DM
     corrects a purse.
   - Add, edit and remove manual `AttackEntry` lines, shown with the derived ones.
3. **Roll from an attack line**
   - Roll to hit and roll damage through the existing roll command. No targets, no
     applied damage, no spells.
4. **Hidden initiative entries**
   - A DM-only flag on an entry, filtered in the campaign view. Today every member
     reads every queued name, so an ambush gives itself away.
5. **Give items and coins**
   - A browser form over `TransferItems` and `TransferCoins`. The engine and wire
     commands exist, but no client sends them.
6. **All twelve classes**
   - Extend the static class table (four classes today) with the other casters'
     slots and hit dice; no subclasses.
   - A "fill slots from class" button that creates the spell-slot resources.

## Later

| Item | Pick it up when |
|---|---|
| Attack and cast flow on the turn card: pick targets, roll to hit or ask for saves, apply damage, spend the slot, start concentration. One flow, not separate buttons; needs its own spec. | rolling from an attack line has been used in play |
| Browser cast dialog that picks a spell and slot level | part of that flow |
| Spell data beyond level, school, concentration and ritual (upcast text, damage) | that flow needs it |
| Monster attacks from `ext["src.open5e"]` as prefilled manual attack lines | manual attack lines exist |
| Weapon proficiency and magic weapon bonuses in derived attacks | manual attack lines prove insufficient |
| Homebrew item editor for weapon and armor properties | manual attack lines and overrides prove insufficient |
| Refill, restore and clamp for non-constant `Resource::max` (they warn and skip today) | a client can create such a resource |
| Homebrew content pack loader (`CONTENT-8`) | there is homebrew to load |
| Player sheet export; print CSS may be enough | a player asks for it |
| Editing campaign settings (default roll audience, feed capacity, dawn hour) | the defaults get in the way |
| QR codes for join links | players join on phones; links are enough on tablets and laptops |
| Browser tests for accessibility and narrow layouts | the steps above settle the layout |
| Replace the Trunk inline-loader CSP allowance with a hash or nonce | the steps above are done |
| Ship `crates/localtt-adapter/data/` with an installed binary; `SHIPPED_DATA_ROOT` is a build-time path | it is distributed outside Docker |
| Remove the TUI | it gets in the way of a change (`ARCH-41`) |
