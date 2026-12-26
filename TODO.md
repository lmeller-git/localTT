# TODO

What is worth building, in order, and what waits for a trigger. An item earns its
place if a paper sheet would have it or its absence hurts at the table (RFC-0001
section 1.2). Ideas considered and dropped are in
[`docs/decisions.md`](docs/decisions.md) (`PROC-8`); check there before adding one
back. The TUI is frozen (`ARCH-41`): new features are browser-only.

## Next, in order

1. **Class picker** (`CONTENT-17`)
   - Link a class line to its entry; set hit die and slot progression by hand for a
     homebrew class or a casting subclass.
2. **Layered sources**
   - Load packs beside the shipped SRD instead of replacing it; one broken pack must
     not take the rest down.
3. **Homebrew packs** (`CONTENT-8`)
   - Settle the file format first. Classes and items, replacing an SRD entry (the Ring
     of Protection with its bonus), and entries only the DM can see.

## Later

| Item | Pick it up when |
|---|---|
| Doubled dice for a critical hit | rolling damage twice gets in the way |
| Attack and cast flow on the turn card: pick targets, roll to hit or ask for saves, apply damage, spend the slot, start concentration. One flow, not separate buttons; needs its own spec. | rolling from an attack line has been used in play |
| Browser cast dialog that picks a spell and slot level | part of that flow |
| Spell data beyond level, school, concentration and ritual (upcast text, damage) | that flow needs it |
| Monster attacks from `ext["src.open5e"]` as prefilled manual attack lines | manual attack lines exist |
| Weapon proficiency and magic weapon bonuses in derived attacks | manual attack lines prove insufficient |
| Homebrew item editor for weapon and armor properties | manual attack lines and overrides prove insufficient |
| Refill, restore and clamp for non-constant `Resource::max` (they warn and skip today) | a client can create such a resource |
| Convert a character to and from the printed sheet as a fillable PDF | the sheet has every printed box |
| Editing campaign settings (default roll audience, feed capacity, dawn hour) | the defaults get in the way |
| QR codes for join links | players join on phones; links are enough on tablets and laptops |
| Browser tests for accessibility and narrow layouts | the steps above settle the layout |
| Replace the Trunk inline-loader CSP allowance with a hash or nonce | the steps above are done |
| Ship `crates/localtt-adapter/data/` with an installed binary; `SHIPPED_DATA_ROOT` is a build-time path | it is distributed outside Docker |
| Remove the TUI | it gets in the way of a change (`ARCH-41`) |
