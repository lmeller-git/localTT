# Browser client style: a page from the rulebook

The browser client looks like a 5e rulebook: grained pages, small-cap headings, stat blocks, torn note boxes. What a player fills in is still handwritten. This document is the reference for every new panel. The tokens live at the top of [`web/style.css`](../web/style.css).

## Who made this mark?

The typeface tells the reader where a value came from. Pick the class by origin, not by looks.

| Mark | Class | Face | Use for |
|---|---|---|---|
| Printed | none | Mr Eaves (headings, entity titles), Scaly Sans (labels, tables, controls), Bookinsanity (running text) | labels, boxes, buttons, page titles, anything the app itself says |
| Written | `.written` | Patrick Hand, pen blue | what a person entered: ability scores, items, spells, notes, overrides |
| Pencilled | `.pencil` | Scaly Sans, grey | what the rules engine computed |

An override is written beside its struck-through pencilled value. Never show an override without the computed value next to it.

## Colour

- Use the tokens (`--paper`, `--ink`, `--pen`, ...); no literal colours outside the two theme blocks and `web/art/`.
- **Bright red (`--red`) means damage, danger or the current turn.** Never use it for links, hover or focus. The dark `--title` colour is for headings, rules and button hover.
- Amber is for warnings that do not block.
- Both themes, `daylight` and `candlelight`, define every token. Text tokens keep at least 4.5:1 contrast on `--paper`, `--paper-2`, `--field`, `--block` and `--note`, including under the grain and the `--row` shading.
- Colour is never the only signal; pair it with text, weight or a border.

## Page elements

| Element | Class | Looks like | Use for |
|---|---|---|---|
| Page | `.panel`, `.topbar`, `.login`, `.roster`, `.debug` | grained paper, stained towards the edges | every top-level area |
| Stat block | `.stat-block` | paler card between two gold bars | combat values and the actions on them |
| Note box | `.note-box`; `.warnings`, `.notice` and `.invite` share the look | green scrap with torn edges | reference entries, notes, asides, notices |
| Read-aloud box | `.paper-letter` | pale box, dark side lines, pinned corners | handout text |
| Ruled lines | `.paper-note` | writing on lines; combine with `.note-box` | notes a person wrote |
| Write-in box | `.write-box`, `.pip` | pale field, thin frame, pen | a value that is changed right here; a proficiency (`.mark`) or score has no box |
| Table | rows such as `.line`, `.inventory-row`, `.initiative-row` | every other row shaded | any list; do not box single rows |

- A section heading has a gold rule under it. A page or stat block header ends in a tapered rule.
- A stat block or note box sits on a page. Do not nest either in another one.
- **Trackers** (slots, death saves, hit dice) are square boxes that fill with ink. A proficiency is a dot of ink, not a box, because play never changes it; expertise adds an outline. A filled box is available, and clicking it spends one. A rest gives it back; by hand only the edit form does (`ENG-91`), so an empty box has no pale field. Slots and hit dice come from the class, or from what the class line sets by hand, and are full until the first box is spent, so they need no setup. Other uses, such as Bardic Inspiration, are set up under "Resources" in the expanded view, where the maximum can follow a value of the sheet (`PROC-13`).
- `web/art/` holds the grain and the torn edge, one file per theme. They were drawn for this project; never copy art from a published book. The torn edge cannot read CSS tokens, so update its fill when `--note` changes.

## The two views

- **One screen at a time.** The top bar (at the bottom on phones) switches between home, Reference, Things, Talk and Log. Never add a standing side panel; a new area is a screen or part of one.
- **DM home (`/dm`):** an overview built for a laptop: a running battle, the party and the cast. One open sheet sits *beside* it on wide screens, so hit points stay visible, and covers it below 1100px.
- **Player home (`/play`):** the sheet, and nothing else. Tabs above it appear only when there is more than one.
- **Every screen has an address**, down to the open document or entry, and Back returns. The address is written from the state (`app/screens.rs`), so a new screen needs a `Screen` variant in `url.rs` and no code of its own for history.
- **Home, Reference and Talk stay mounted** while hidden, so half-typed text survives a look at the rules.
- **Popovers** (`app/popover.rs`) hold what is needed rarely or from everywhere: "New...", dice, the clock and the packs. One at a time; Escape or a press outside closes it and keeps what was typed. A form closes itself when the server accepts it.
- **"Things" says who has what**, in both views: items under their holder (not handed out yet, the party chest, each player, what the DM runs), then papers with their owner and readers. An item shows in one place only; a card leads to the sheet that holds it. A reader sees who a paper is from, not who else reads it.
- Making things starts at "New...". Do not put another create form on a screen.
- **More than eight packs can be searched by name, filtered and sorted** (`shelf.rs`,
  `CONTENT-35`), with the drop-downs of the reference (`app/filters.rs`). Buttons that switch
  all of them show only while the list is narrowed.
- **The reference is browsed by kind** (`catalog.rs`, `CONTENT-34`), in both views: picking "Spells" lists them all, and a filter shows only if it tells the entries of the list apart. A choice says how many entries it leaves. An entry names its book in the list and in its head; a subclass names its class.
- **An entry for the reference is written as its file** (`app/entry_form.rs`, `CONTENT-33`): paste, "Next", correct, "Save". "Edit" on an entry of an own pack opens the same page. It is expanded; reading the entry is in both views.
- A battle shows on every other screen as the turn line. A player opens it for the whole order. In the turn of their own creature "End turn" stands beside it, in both views, because the others wait for it. After that the line never names a hidden creature: it says "Your turn is over". Each row of the order says how hurt the creature looks, red from "bloodied" on.
- **"Hits and saves" in the menu of the DM** (`AutomaticButton`, `ENG-113`) lets effects go on by themselves. It is offered in the expanded view; while it is on it stands in the simple view as well, because it affects play. A card that still waits says that the rules do not decide it.
- **The boxes of a turn are expanded** (`TurnBoxes`, `ENG-112`): one per attack, action, bonus action and reaction, ticked when used, and "+" adds one until the next turn. The person whose turn it is sees all of them, in the turn of others the reaction alone. Nothing is greyed out when they are used up.
- **A pale box can be written in, and nothing else has one**, apart from the read-aloud text of a letter. `--field` with a border means "change it here": hit points, coins, slots that are left, death saves. Scores, bonuses and proficiency are ink on the page; a number that rolls gets a dotted line instead.
- **What changes in play is written on the sheet itself** (`WriteBox`): `12` replaces the number, `-5` and `+5` change it. For hit points a sign is real damage or healing, a plain number is a correction.
- **A level-up is prefilled and asks for the rest.** "Level up" opens above the sheet, in both views. The server plans it on every change, so nothing is calculated in the browser. Only what the level offers is shown, one step for each choice, and one list says what is still missing. It never blocks: unmet scores and open choices are named, and the level can be added.
- **Casting opens under the spell** (`app/cast.rs`). The lowest slot that is left and the likely
  material are chosen already, so a spell takes two presses. What is missing is listed in
  amber, and the button then says "anyway"; it never blocks.
- **Whom it hits is a list to tick** (`TargetPicker` in `app/effects.rs`): in the cast form,
  under "Attack..." on an attack line, and when the DM changes the targets. It holds ids and
  knows nothing of where they come from. Without a tick everything works as before.
- **Whoever owes a roll gets a line for it** (`OwedRoll`): the number box and "Enter" first,
  "Roll" after it. Players find it under the turn line on every screen. For the DM the panel
  sits above the battle with one line per target; elsewhere, and when a sheet covers the
  overview, a line leads there.
- **What the dice suggest is dashed, what the DM said is filled.** "Apply" says in amber how
  many targets are open and becomes "Apply anyway". It is the only filled button of the card,
  after "Hits and misses as rolled".
- **Each damage type has its own "Immune", "Resistant" and "Vulnerable"**, because a creature
  can resist the fire of a burning sword and not the blade. They count for every hit on that
  creature and for the further steps. A number typed in the box beats them. The sheet of the
  target presses them already, and a line below says why. What nobody can work out ends with
  "(yours to judge)".
- **"magical", "silvered" and "adamantine" beside "Send"** are pressed as the weapon says. The
  player changes them for a reason that is not on the sheet, such as a spell on the blade.
- **"Rolls" in the menu** chooses what the browser leaves to the server: nothing, the saves and
  the initiative of the DM's creatures, or everything one is asked for. A new form with a roll
  follows it.
- **A form that needs a roll has a box and a button "Roll"** (`PROC-14`). An empty box is never
  rolled silently: "Add to battle" names who has no number, and "Roll the missing" fills in.
  A number that rolls when clicked needs no box.
- **What a spell rolls stands in the same form**, for the slot that is chosen: to hit, damage,
  healing, each a dotted number. It rolls before the cast too, for a spell that lasts, and
  after the cast the form stays with just these until "Done". The text about higher slots
  shows only when a higher slot pays.
- **A new character is made page by page.** The form asks like the level-up and shares its steps (`app/level_choices.rs`). A page belongs to what gives the choice, so tools from the race are on the race page and tools from the class on the class page. The tab says how many choices are open, the summary beside it names them, and each name leads to its page. Numbers are handed out where the class needs them until the player moves one.
- **A choice says how many and lists what there is.** `StepHead` shows "2 of 3" in amber until it fits. `PickRow` is a box to tick with a "Read" fold for the text, so nobody has to leave the form to decide. Say what an entry asks for next to its name, group spells by level, and show only what this class can take now, with a switch for the rest. Leave a box for a name from another book, and say when the free rules know only one.
- **A short list that is complete is a drop-down**, such as the martial weapons an equipment choice allows or the six numbers for the scores. Use it where nothing can be typed in and there is no text to read before deciding; otherwise use `PickRow`.
- **Edit is the same sheet with its other boxes open.** Keep every field where the sheet shows it, and do not repeat there what play already writes.
- **Hit points show the maximum that counts now**, everywhere, and the sheet says in amber why it is not the written one. The same place says what a level of exhaustion does. Both are facts of play, so they are in both views. "Lower max" keeps track of a loss until a long rest and is bookkeeping, so it is in the expanded view; on paper it is a new number in the box, with Edit.
- **Rests and travel are time passing.** They live with the clock, where the DM picks how long and who takes part; travel fills in the saves that the hours ask for, the DM can write another number, and each player gets theirs on their own screen (`ENG-108`); never on a sheet. Players only see their hit points and slots come back, and a ration go, or the days without one add up as a status.
- **A split party is handled with the clock** (`app/groups.rs`): who leaves, how far apart the groups are, play another one, meet. The clock names the group whose time it shows. A player reads "paused" beside the clock and the turn while others are played, in both views; the DM sees it on the cards, which fade. Rests, travel and new battles offer only who is there.
- **A battle says where the other groups are** (`BattleNewsList`): when one can join, and how many rounds a second battle is ahead or behind. The line is in both views; "Play" and "Join" are in the expanded one. "Play" is filled when that group is behind, because its round is next.
- The overview sorts the party by player. A group folds to one line that still has the hit points.
- **Cards and battle rows act alike.** Both have the box for damage (`8`) and healing (`+5`), and both share one `Selection`. What applies to several people goes in the selection bar, which sits at the bottom so that ticking someone moves nothing. The box on an overview holds a change, so it is empty; the box on a sheet holds the number itself.
- **Long text can point elsewhere.** A pasted web address becomes a link; put `LinkHint` under every box for long text.
- **"Save as PDF" sits beside "Edit" on a character**, in both views, for whoever reads the whole sheet. One click saves; a note box then lists what the file leaves out, if anything.
- **A PDF of a character that is here already asks first**: update it, or add a second one. The
  update opens above the sheet like the level-up. Only what both sides changed is a question,
  with one button per side that shows its value, and the campaign's is picked until the player
  picks. What comes from the PDF is listed. "Everything from the PDF" is the other way.
- **Files sit under the document they belong to.** Pictures and Markdown show in place. Anyone who may write the document can add one, in both views; the section is absent when there is nothing to see or do.
- **The portrait is small at the head of the sheet and whole on its back** (`app/portrait.rs`),
  in both views, because the paper sheet has a box for it. A click on it turns the sheet
  around. "Make it the portrait" is on every attached picture; "Add a portrait..." attaches
  and marks in one step. A sheet without one has no empty box.
- **What the rules hold against an item in use** ("not proficient", "not attuned") is on its row, in both views, and "dis." is beside every roll it changes. The list of warnings is expanded.
- **"Use" crosses one off.** It is on the row of whatever looks like a consumable by its name; every other item has "Use one up" under "Edit". Both views have it, because paper does.
- **Ammunition** is on the attack line with what is left, and a roll to hit takes one. "Collect half" is on its row once something was shot.
- **A critical hit** is a switch on the attack line: a natural 20 sets it, the next damage roll doubles the dice and clears it.
- **"Talk" is the chat** (`app/talk.rs`), in both views. The form is on top and the newest
  message right under it. Who speaks and to whom keep their choice, and the button says "Say"
  or "Whisper". Nobody ticked is a mistake and never the whole table. A line names the
  character first and the person in small print; a whisper says in words whom it is for, and
  "Answer" picks the same people. On other screens a new message shows for a few seconds at the
  top, a whisper without its text, and the tab counts what is unread (`PROC-17`).
- **A seat that an agent plays says so** wherever its name is, as "The house (agent)"
  (`format::seat_name`), in both views. Only the DM can take the mark away, in the roster.
- **Every roll shows its result on the page** in the roll slip, whatever screen is open. The log is for looking back.
- Light is day, candles, or game time, which follows the campaign clock and its dawn hour.
- **Simple or expanded:** each browser starts in the simple view and remembers its choice. If it is on a paper sheet, it is in the simple view; if the app does bookkeeping for the person, it goes inside `<ExpandedOnly>` (RFC-0001 section 1.2). The guided forms for a new character and a level-up (`PROC-11`) and casting a spell (`PROC-12`) are in both. Hide controls, never facts: if something already affects a creature, show it in both views. A flow that needs an answer (a prompt, a selection) must not start in the simple view, except a roll that another person waits for (`PROC-15`).
- **The character builder is the same client** (`ARCH-50`), so change a screen once for both. Where
  they differ, ask `BUILDER`; what only the builder shows is in `app/alone.rs`. It leaves out what
  needs a server or other people: papers, log, clock, sharing, attached files, signing out.
- Rarely used controls go in the top-bar menu. "Next turn" is the only filled (`.primary`) button in the battle header.
- Hit points are always a bar plus the number; the bar turns red at half. Statuses are chips: a dashed border means concentration, struck through means the time ran out.
- Editing happens in place: the form opens on the document itself. A note is replaced by its form; a sheet stays usable below it. Unsaved page text survives opening another document.
- **Rolling:** a number that rolls when clicked keeps its place and look and gets a dotted underline (`button.roll`); there is no separate dice button. The result lies on the page as a slip (`RollSlip`) with every die. The slip lets clicks through and fades after a few seconds; the feed keeps the roll. A person who may not write to a sheet sees the plain number.
- Giving sits where the thing is: under "Edit or give" on an inventory line and "Give coins" below the purse, only when someone can receive it. The DM picks a sheet, a player picks a player. It is in both views, because players do it on paper too.
- Sharing sits on the document itself, one row per player with the access spelled out. Only the owner and the DM see it.
- Deleting takes a second click on a question that names what goes. Offer bulk deletion only for creatures outside the battle.
- Every control has a name: a label, its own text, or `aria-label`. A placeholder is not one. Nothing scrolls the page sideways at 360 pixels. `just e2e` checks both.
- Do not show a control that implies state the engine does not keep. If the app only counts, label it as counting ("Spend 1", not "Cast"). "Cast" on a spell checks and spends what the spell takes; its effect stays with the table unless targets are ticked.
- Single-key shortcuts must not fire while a form control has focus. Name them in the button's `title`.

## Limits

- Combat numbers (HP, AC, initiative) are printed, large and in tabular lining figures. Never handwriting.
- Text that a person or an entry brings goes through `app/text.rs`. Never build it with `inner_html`.
- Handwriting is never smaller than 1.1rem and never used on a control.
- The grain is the only texture behind text. Keep it faint: check contrast against its darkest and lightest spots when it changes.
- Digits come from a cut-down Alegreya Sans, because the old-style zero of Scaly Sans reads as an "o". Mr Eaves has old-style figures too, so do not set values in it.
- Fonts are bundled in `web/fonts/`; [its README](../web/fonts/README.md) lists sources and licences. They are local because the CSP allows `font-src 'self'` only. It also blocks inline `style` attributes, so set dynamic sizes through Leptos `style:` bindings.

## Behaviour

- A command must not rebuild a form. Read state through a `Memo` of the slice a panel shows, and key lists by id with a `Memo` per row.
- A form keeps its input while a command runs and after a refusal; it resets in `execute_command_then` once the server accepts.
- Feedback must not move the layout: the status line sits in the top bar.
