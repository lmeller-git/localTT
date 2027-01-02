# Decision log

The load-bearing decisions behind the current code. Product-level decisions
(target ruleset, one campaign per run, invite-slot identity, ...) live in
`RFC-0001-localtt.md` section 9 and are not repeated here. This log records the
architecture and data decisions made while building, plus the items deliberately
deferred. Format: **decision -- why -- status** (Accepted unless noted).

Entries are historical: where one says an item is deferred or "in `TODO.md`",
PROC-8 has the current verdict. RFCs with a higher number than 0001 are finished and
removed; what they led to is in `docs/`.

## Architecture and boundaries

- **ARCH-54: the TUI is gone.** -- Nobody used it, and it still cost a match arm and a test
  for every new command and item state. The browser is the only client; `localtt` without a
  subcommand serves. A tool for managing campaigns, should one be needed, is a CLI
  subcommand over `compose` and not a second client. Replaces ARCH-10 and ARCH-41, and the
  part of ARCH-40 about the TUI. -- Accepted (2026-12-28).
- **ARCH-53: the backup of an update also holds what was merged.** -- Compared with the first
  import, a character from the builder that levels up twice raised a question about each new
  level. The merged version is the right one to compare with, but only for a file made from
  it: a PDF from another device would look as if it took the changes back. So a file lists
  the times of the files before it, which is what a commit does with its parents. In the
  backup the note is part of the same revision and needs no field in the sheet. It counts
  only in the attached file it was written for, so a sheet restored from the backup does not
  take the update for its own. -- Accepted (2026-12-28).
- **ARCH-52: an update from a PDF is planned on the server and confirmed in one request.**
  -- The import answers with the character it could update and the shared version; the
  client sends them back, as it does with an imported sheet, so nothing waits on the server.
  A file from the builder holds no shared version, so the server looks for the PDF of the
  first import, which is attached anyway. It must have the same character id and be no newer
  than the file, or a change would look like its opposite. The update has a route of its own:
  it makes the PDF of the old version, and a client may not name a file. Without that PDF
  there is no update, since the app has no undo. The form is in both views, like the import
  it belongs to. -- Accepted (2026-12-28).
- **ARCH-51: the character builder is one HTML file.** -- A browser opens a folder from disk
  as an empty page, because it refuses to load a program from there. `web/examples/single_file.rs`
  therefore puts styles, fonts and the compressed program into one page of 6 MB, the same for
  GitHub Pages and the tarball. The page forbids itself every connection, so what a player types
  cannot leave it. It is published by hand (`pages.yml`), or players would save PDFs that
  their DM's older server cannot read. -- Accepted (2026-12-28).
- **ARCH-50: the character builder is the campaign client with its answers inside the page.**
  -- The screens must stay the same without a copy, so the switch sits below them: every
  request goes through `send` in `web/src/http.rs`, and with the feature `builder` the page
  answers it with the same JSON on the same routes. Behind it runs the engine on a hidden
  campaign with one player, not the DM, so the limits are those of a player. A feature
  instead of a choice at run time keeps the rules (4 MB) out of the campaign client. What a
  command changed for its viewer moved from the server into `services::outcome`, so both use
  it. Characters are kept in the local storage of the browser, one text each: it is simple,
  a failed write refuses the command, and of the usual 5 MB a character takes some
  kilobytes. A character
  keeps the file it came from, so its next PDF still holds the version its campaign knows.
  Addresses are in the fragment, because the page can lie in any folder. -- Accepted
  (2026-12-28).
- **ARCH-49: the adapter builds for the browser without its `sqlite` feature, and `srd` puts
  the free rules inside the program.** -- The builder page (RFC-0006) needs the reference data
  and the PDF code, but SQLite needs a C compiler and a file system. A feature is smaller
  than a crate of its own: nothing moves, and the server keeps `sqlite` as a default. A page
  has no folder to read, and the single file for players must not load anything, so
  `IndexedSources::built_in` reads the same snapshot files from memory, with the same checks.
  The page chooses where random numbers come from (`web/Cargo.toml`), because a library
  should not decide that for every WASM host. A test in Firefox calculates a character,
  writes its PDF and reads it back. -- Accepted (2026-12-28).
- **ARCH-48: the pages of the PDF have a layout of our own, drawn with `krilla` in
  Alegreya.** -- The official sheet cannot be passed on, and a layout of our own can grow:
  long text flows on instead of being cut off. The first page has what a fight needs,
  spells start in a column of their own after it. A box to tick is empty while a use is left, because
  that is how people mark paper; on screen a filled box is one that is left. The pages show
  what the sheet shows, so a feature without a text of its own is only a name, and nothing
  from the rulebook has to be credited there. Letters that the font lacks print as "?";
  the attached data keeps them. `krilla` shares its code with Typst, makes subsets of fonts
  and compiles for the browser; 0.7 is the last version for our MSRV. Alegreya is under the
  OFL, which allows embedding, and already lends the client its digits. "Save as PDF" is in
  both views, since everybody can take a paper sheet home. -- Accepted (2026-12-28).
- **ARCH-47: a new character is made in a popover, one page for each source.** -- Race, class,
  scores, background, equipment and person each have a page with everything that source
  leaves to choose, in the order of the rulebook. The pages can be opened in any order and
  each tab says how much is open there. Beside them stands the character so far, which the
  server works out again after every choice (`ENG-87`), with a list of what is open;
  creating is possible at any time. The class page is made of the steps of the level-up,
  which now read what the character has from signals instead of a sheet, so both forms ask
  the same way. A character starts at level 1, and "Level up" on the sheet does the rest;
  the short form and the PDF stay for a character that already has a higher level. The form
  is in both views (`PROC-11`). -- Accepted (2026-12-28).
- **ARCH-46: a critical hit is a switch on the attack line.** -- A natural 20 sets it and the
  next damage roll, which rolls every die twice, clears it. The person can press it too: a
  Champion hits critically on 19, and a sleeping target takes one from close by, which the
  app does not know. It only changes the dice that are sent, so the engine stays out of it.
  Takes "critical hits" off the dropped list of PROC-8, because rolling damage twice by
  hand came up. -- Accepted (2026-12-27).
- **ARCH-1: Hexagonal layout across four crates** (`core`, `engine`, `adapter`,
  `server`), with `localtt-integration` as a leaf consumer. -- Keeps the domain
  pure and testable without I/O; lets storage, rules, reference data and transport
  evolve independently. -- Accepted.
- **ARCH-2: `core` depends on nothing but `serde`/`serde_json`/`uuid`/`thiserror`
  and contains no file or network I/O.** -- Fast compiles, and it can later be
  extracted as the plugin-facing crate. `Id::new` reads the clock and OS randomness
  through UUIDv7 (ARCH-29). -- Accepted, reworded.
- **ARCH-3: the dependency direction is one-way** (`server -> engine`, `adapter`, `core`;
  `adapter -> engine`, `core`; `engine -> core`; never `engine -> adapter`). -- Classic
  hexagonal: the application owns its ports and driven adapters implement them, so the
  engine never depends on storage while adapters may depend on the engine. Revised
  2026-10-17: the earlier wording ("`adapter -> core`, never `engine`") was a false
  constraint; `server` composes engine + adapters + core. -- Accepted, revised.
- **ARCH-4: builders live in core (`localtt_core::builders`), not in `types.rs`
  and not in the integration crate.** -- Keeps the wire contract separate from the convenience layer,
  gives every consumer (engine, PDF import, packs) the same constructor sugar, and
  avoids a second public path for the same item. -- Accepted (supersedes the
  earlier "builders in the integration crate" proposal).
- **ARCH-5: the command surface started as provisional `&mut self` functions in
  `localtt_engine::commands`.** -- The real engine was expected to become
  `(state, command) -> result`; keeping the names stable made the rewrite
  mechanical. -- Superseded by ENG-2 and ENG-21: the production surface is the
  `Command` enum plus the executor, and the original helpers remain only as a
  compatibility contract.
- **ARCH-6: the schema-gated loader (`load_checked`) is adapter logic** and lives
  in `localtt_adapter::load`. -- "Load a persisted document behind a version gate"
  is store work, and relocating it also lets it peek the version without a full
  parse. -- Accepted.
- **ARCH-7: no `localtt-testkit` yet.** -- Extracting the fixtures is deferred
  until a second consumer exists, to avoid a dev-dependency cycle. -- Deferred.
- **ARCH-8: the server core is one actor owning the store, working set and
  environment; frontends are driving adapters and the TUI is first.** -- The sync
  `Executor` borrows the store and is not `Sync`; an actor thread gives a single
  writer, isolates blocking SQLite from the runtime, and keeps the core free of a
  renderer/backend trait. HTTP/WS later call the same `AppHandle`. -- Accepted
  (server RFC review, 2026-10-20).
- **ARCH-9: projected events are per-viewer ids plus refetch; `StreamEvent::
  Forgotten` covers both deletion and ACL narrowing.** -- A removed document cannot
  be projected after the commit, so the dispatcher keeps a per-subscriber known
  set and compares it with post-commit readability; ids keep the payload out of
  the core and `Lagged` forces a full resync. -- Accepted (server RFC review,
  2026-10-20).
- **ARCH-10: the TUI is a pure reducer plus pure renderer; the terminal task owns
  input and effect futures.** -- `update(&mut state, TuiMsg) -> Vec<Effect>` is
  testable without a terminal, and rendering over `&TuiState` is a pure function.
  The task reads keys on a dedicated thread and runs effects in a `JoinSet`, so
  slow saves and actor calls never block drawing or input; results return as
  messages. -- Accepted (M1 implementation, 2026-10-20).

## Data model

- **DATA-1: entity type-state `Entity<B: Body>` with a sealed `Body` trait**, plus
  `AnyEntity` as the runtime-tagged enum. -- Compile-time kind/body pairing with no
  dead variants, while storage, iteration and redaction still work with a runtime
  tag. A per-kind `Entity<Pc>`/`Entity<Monster>` design was rejected: the statblock
  method set is identical, and the marker zoo would leak into storage. -- Accepted.
- **DATA-2: one generic `Id<T>` with a `PhantomData<fn() -> T>` domain tag.** --
  ID domain separation with no per-type boilerplate; `EntityId = Id<AnyEntity>`.
  Trait impls are hand-written without a `T` bound. -- Accepted.
- **DATA-3: hybrid `StatKey::Known | Custom`.** -- The engine understands a fixed
  set of stats, but homebrew stats must be storable; custom keys are validated and
  round-trip byte-identically. Promotion of a custom key to `Known` is a
  major-version event. -- Accepted.
- **DATA-4: no floats anywhere.** -- Deterministic bytes, `Eq`, and no NaN
  questions. `ChallengeRating` is stored in eighths; weight is integer ounces;
  sheet numerics are `i32` (signed so "warn but succeed" states are
  representable). -- Accepted.
- **DATA-5: `BTreeMap`/`BTreeSet` in serialized positions.** -- Stable, diffable
  document bytes across runs and platforms. -- Accepted.
- **DATA-6: enum tagging is part of the public contract** (internally tagged
  payload enums; untagged `Formula`/`RefOrText`/`OverrideValue`; transparent
  newtypes). Unknown object fields are ignored, but unknown enum tags are a parse
  **error** -- no silent reinterpretation. -- Accepted.
- **DATA-7: external references are namespaced plus a name snapshot.** -- A
  missing pack or a rename degrades to text instead of a broken sheet. -- Accepted.
- **DATA-8: statuses are the carrier for timed effect modifiers**, with group
  targets and a dice leaf, so effects like Bless are data rather than a separate
  channel. -- Accepted.
- **DATA-9: `FieldMask` is default-deny and section-level.**
  `None` means full read; `Write`, owners and the DM ignore masks. -- Accepted;
  finer granularity is deferred.
- **DATA-10: no `Default` for `Abilities`/`StatblockBody`/`CampaignSettings`.**
  -- A silent `10` in every ability (or invented policy settings) corrupts a sheet;
  the empty-able leaf sections do get `Default` so an importer can build a
  statblock field by field. -- Accepted.
- **DATA-11: column choices that follow from "mirror the paper sheet":** `senses`
  is free text (nothing computes it) while `speed` is structured (modifiers
  target it); `tools`/`languages` are single text fields, not id-carrying lists.
  -- Accepted; both are revisitable if a feature needs more structure.
- **DATA-12: the in-game calendar is derived, not stored.** -- `CampaignTime` is
  seconds since a campaign-relative origin; day, week and time of day are pure
  functions of it, so there is no calendar field to migrate and the calendar can
  never disagree with the clock. A week is Faerûn's ten-day *tenday*
  (`DAYS_PER_WEEK = 10`). Named months/eras/weekdays and a second, absolute
  "world" clock are deferred and additive. -- Accepted.
- **DATA-13: a spell entry carries an optional level snapshot.** --
  `SpellEntry.level` is `Some(0)` for cantrips, `Some(1..=9)` for leveled
  spells, and `None` for an unknown or legacy level. The list groups without
  resolving content, and `None` stays distinct from a cantrip so a legacy or
  homebrew entry never silently becomes one. The field is additive in schema
  `1.2`. -- Accepted (spell list, 2026-11-11).
- **DATA-14: item references and weapon attacks add no persisted schema change.**
  -- `InventoryItem::Ref`/`Inline` and `ItemProperties` already stored the
  reference and the weapon/armor payload; the attack line is a pure derivation
  over equipped inventory and is never stored. `SchemaVersion::CURRENT` stays
  `1.2`. -- Accepted (item links and attacks, 2026-11-17).
- **DATA-28: schema `1.23` adds `automatic_effects` to the settings of a campaign.** -- Left out
  while it is off. An older build ignores it and asks the DM again. -- Accepted (2027-01-02).
- **DATA-27: schema `1.22` counts what is used of a turn.** -- `InitiativeEntry` gets `turn`,
  left out while nothing differs from one of each. An older build ignores the field and drops it
  when it writes the campaign, which costs the ticks of one turn. -- Accepted (2027-01-02).
- **DATA-26: schema `1.21` marks the seat that an agent plays.** -- `Player` gets `agent`, left
  out when it is false, and everybody reads it with the roster. The name of the seat alone would
  do only as long as nobody forgets to choose a telling one. `MarkAgent` is for the DM, and a
  seat may set its own mark but not clear it: a server that lets agents in marks them itself,
  and an agent cannot pass for a person. An older build ignores the field and drops it when it
  writes the campaign. -- Accepted (2026-12-31).
- **DATA-25: schema `1.20` adds the chat, in a table of its own.** -- `ChatMessage` is a new
  document, so nothing older changes and an old bundle has an empty chat. The table is the
  second DDL version: an older build refuses the file, because it would otherwise go on
  without the messages and number new ones from the start. The price is that the way back is a
  backup from before, and five starts replace those. A message keeps the name of its speaker,
  because creatures are renamed and deleted. -- Accepted (2026-12-31).
- **DATA-24: schema `1.19` adds `portrait` to the sheet, which names an attached file.** -- The
  picture is an ordinary attached file, so storing, serving, limits and cleanup exist already
  (`STORE-18`), and the mark is one id. Finding the picture by a name such as `portrait.png`
  needed no field, but files are renamed on a clash and nobody could guess the rule. Who does
  not see the files does not see the portrait: a picture for the players of a creature whose
  notes stay secret is a letter of its own. The mark stays behind, like the files, when a
  character leaves the campaign. An older build ignores the field and drops it when it writes
  the sheet; the picture stays. -- Accepted (2026-12-30).
- **DATA-23: schema `1.18` adds `exhaustion` and `everybody` to a step of an effect.** -- See
  `ENG-108`. Both are left out when they say nothing. An older build opens the campaign and
  takes a march that waits for saves without a consequence, so apply or discard it before
  going back to one. -- Accepted (2026-12-30).
- **DATA-22: schema `1.17` adds `defences` to the sheet and `qualities` to effects.** -- See
  `ENG-107`. Both are left out when empty. An older build ignores them. Creatures that were
  added before have empty boxes; the DM fills them in under "Edit" or adds the creature
  again. -- Accepted (2026-12-30).
- **DATA-21: schema `1.16` adds `effects` to the campaign.** -- See `ENG-106`. It is written only
  while something waits. An older build opens the campaign and forgets what waits, so apply
  or discard it before going back to one. -- Accepted (2026-12-30).
- **DATA-20: schema `1.15` adds the entity kind `chest`.** -- See `ENG-105`. An older build
  does not know the kind and cannot read a campaign with a chest, so take the things out and
  delete it before going back to one. -- Accepted (2026-12-29).
- **DATA-19: schema `1.14` adds `split` to the campaign.** -- See `ENG-103`. It is written only
  while the party is split. An older build opens the campaign and forgets the groups that
  wait, with their clocks and battles, so meet again before going back to one.
  -- Accepted (2026-12-29).
- **DATA-18: schema `1.13` adds `shot` to an inventory entry.** -- See `ENG-97`. It is
  written only when it is not zero, so other sheets look as before. An item that changes
  hands starts at zero. -- Accepted (2026-12-28).
- **DATA-17: schema `1.12` adds the item state `both_hands`.** -- See `ENG-95`. An older
  build refuses a sheet that uses it, as with the conditions of `1.6`; one that does not
  use it still opens. -- Accepted (2026-12-28).
- **DATA-16: a document can name the one it was copied from (schema `1.11`).** -- A player
  tries things on a copy, and a campaign has to recognize whose copy it is. `origin` is a
  field of the header and not `ext`, because the engine reads it. It is the direct source;
  that one may be in another campaign or gone. -- Accepted (2026-12-28).

## Versioning and persistence

- **VER-1: `schema_version` on every entity and on the campaign, from day one.**
  -- Schema evolution is the long-term cost center; versioning early is cheap. --
  Accepted.
- **VER-2: a loader accepts same-or-older major, refuses a newer major, accepts a
  newer minor (dropping its unknown fields), and re-stamps the loaded document at
  `CURRENT`.** -- Refusing beats partial loading; re-stamping is honest once the
  newer minor's fields are dropped. Applies to both `Entity` and `Campaign`. --
  Accepted.
- **VER-3: one SQLite file per campaign, JSON documents in rows, only queried
  columns extracted.** -- Trivial backup and "restore next session"; the document
  structure is still moving. -- Accepted.
- **VER-4: `SchemaVersion::CURRENT` is `1.2`.** -- The spell-entry level is an
  additive minor: `1.1` documents load with `level: None` and are re-stamped at
  `1.2`. -- Accepted (spell list, 2026-11-11).
- **VER-5: no rebuild of the schema; a targeted 2.0 waits.** -- Compatibility is about 1% of
  the lines that the last 11 minor versions added, and none needed a migration. What costs
  is a few stored shapes, listed with a plan in [`docs/schema-2.md`](schema-2.md). Until
  then `1.x` grows by minor versions as before. -- Deferred (2026-12-28).

## Engine

Design and rationale: the approved engine design (2026-10-17); the
behavioural contract is in [`docs/engine.md`](engine.md).

- **ENG-113: the DM can let effects go on by themselves, and the engine does it.** -- Confirming
  each hit is right at a table that wants the last word, and a chore with agents or many
  monsters. It is a choice for the campaign and off at first. The browser of the DM could have
  pressed the buttons, as it does for rolls; then nothing would happen without an open browser,
  and two windows would press twice. So the engine makes the same commands itself, in the
  transition of the command that came before: nobody sees a half-done step, and a failed write
  leaves nothing behind. Turning it on counts as asking for the saves of the DM's creatures
  (`PROC-14`); attacks and damage stay with people, who may have something to add. What the
  rules cannot judge waits as before rather than being guessed. The numbers go to the log for
  the DM, who saw no card. There is no way back from a result yet; that is a feature of its own.
  -- Accepted (2027-01-02).
- **ENG-112: a turn has counters, not checkboxes, and they stop nobody.** -- One box each for
  action, bonus action and reaction is wrong for a fighter with three attacks, for Haste and for
  Action Surge. How many there are is therefore a derived stat that features and statuses change
  like any other, and how many are used stands in the order. A limit would be wrong whenever the
  table knows something that the sheet does not, so there is only a warning. The client says what
  an attack takes, because nobody can tell a second weapon from an Attack action by looking at
  the attack. Only Action Surge is known by name; a list of all such features would never be
  complete, and one press adds a box. -- Accepted (2027-01-02).
- **ENG-111: everybody sees how hurt a creature in the battle looks, and never the numbers.** --
  Players asked the DM for it at every turn, and an agent could not ask well. Most tables say
  "bloodied" anyway. It is part of the order and not of the sheet, so the access to a document
  stays as it is, and a hidden row says nothing. The server compares the order that each viewer
  was last told, so only a visible change sends an event, and not every scratch. Temporary hit
  points do not count, and a creature without a maximum shows nothing. No switch for it until a
  table misses one. -- Accepted (2027-01-01).
- **ENG-110: whoever plays a creature ends its turn, and the command names it.** -- The DM
  clicked on after everybody, which with three agents was most of the work. `EndTurn` names the
  creature, so nothing happens when the turn is over already: otherwise the DM and a player who
  press at the same moment would skip somebody, which is why "Next turn" sends it too. When a
  hidden creature comes next, the order of the others stays where it was (section 5.2 of the
  engine contract), and a second press does nothing and says nothing. Whoever ended the turn
  can still guess that somebody hides, as at a table where the DM pauses. The browser and the
  MCP server remember by themselves that the turn was ended, so that nobody acts twice.
  -- Accepted (2027-01-01).
- **ENG-109: a chat beside the log, and whispers that the DM does not read.** -- An agent has to
  hear the table and answer it, and notes were a detour. Levels of detail in the log would not
  help: an `Audience` cannot name a person, and the ring drops talk whenever many dice roll.
  Whispers go to people only. A creature that is worth whispering to belongs to somebody or is
  played by an agent, which has a seat, and who may read an old whisper would otherwise change
  when a creature changes hands. The DM reads what others whisper only in the debug panel of a
  server with `--diagnostics`, to find out what agents and tools tell each other. "Talk" says
  so on such a server, to everybody. This is an exception to `PROC-7` for the diagnostics
  route; logs and counters still hold no text. Typed names are for the DM, because a joke in
  the name of the king would mislead an agent. -- Accepted (2026-12-31).
- **ENG-108: the saves of a forced march wait like a spell (schema `1.18`).** -- `Travel` rolled
  them for everybody, which `PROC-14` forbids. They now are an effect of `ENG-106`: each
  player gives the save on their own screen, the DM those of the others, and "Rolls" in the
  menu works for them without new code. One step for each hour keeps the order, because a
  level of exhaustion can hinder the next save. The clock moves at once, and the levels follow
  when the DM applies them. A form in which the DM types every save was the alternative; it
  would leave the DM to collect up to a dozen numbers. Replaces the part of ENG-102 about who
  rolls. -- Accepted (2026-12-30).
- **ENG-107: resistances are the text of the stat block, and the engine reads it (schema
  `1.17`).** -- A sheet and a book print "bludgeoning, piercing, and slashing from nonmagical
  attacks that aren't silvered", so the box holds just that, like the proficiencies
  (`ENG-84`), and 160 SRD monsters and every pack fill it without a new format. Features,
  items and statuses already carry their text as well, so a dwarf, a ring of warmth or a
  Stoneskin typed as a status counts without marking it anywhere. The text is read when the
  sheet is derived and never stored as numbers: whoever corrects it sees the result at once.
  A modifier for it was the alternative; it would need a stat key per damage type and quality,
  and somebody to write it for every item. What does not read is never guessed but shown to
  the DM. The result fills in the switches of `ENG-106`, which the DM can still turn. An
  immunity to a condition warns and never blocks. Players do not learn what a target
  resists. -- Accepted (2026-12-30).
- **ENG-106: a spell or an attack on targets waits in the campaign until the DM applies it
  (schema `1.16`).** -- A cast rolled its dice and stopped there, and the DM did the saves,
  the halving and the typing. Players still never change a monster: they say what hits whom
  and roll, and one press of the DM applies all of it. An attack goes as in the book, with
  the verdict of the DM between the two rolls, and the targets stay through every step. The
  engine suggests the result and the DM can send any other. A resistance is a switch for one
  damage type, applied after the save as in the book. The type stands beside the dice, in a
  list of typed amounts, and not inside `DiceExpr`: a check has none, and typed parts under a
  sum or a "keep highest" would have no meaning. The amounts are the seam where resistances
  from the stat block can fill in the switches later.
  Healing goes the same way. What waits is stored, or a restart would lose the damage of a
  paid spell. Targets are a list of creatures and never an area: a battlemap or an agent
  fills the same list. The feed gets one line without totals. Applying is one command,
  because one press must not stop halfway; that and the doubled dice of a critical hit take
  "atomic multi-target damage" and "critical hits" off the dropped list of PROC-8. The
  switch of ARCH-46 stays for rolls without a target. -- Accepted (2026-12-30).
- **ENG-105: the party chest is a kind of entity that every member may write to (schema `1.15`).**
  -- Tents and shared treasure sat on somebody's sheet or on an NPC called "Chest" that the
  DM had to share with everyone. The chest reuses the statblock body, so items, coins, files
  and transfers work without new code; what only a creature can do refuses it. Write access
  comes from the kind and not from grants, so a player who joins later has it too. The DM's
  seat owns it, so only the DM can delete it, and there is one, so no command has to say
  which. Nobody eats from it by themselves: rations have to be taken out first. Picks up
  "shared chests and wallets" and, for the chest alone, "player-chosen destinations" from
  PROC-8. -- Accepted (2026-12-29).
- **ENG-104: an item is a thing and moves, writing can be copied.** -- Giving a handout left it
  behind, so one ring could be given to everyone. Now the item leaves the handout, a part of
  it if wanted, and the empty handout is removed. More of the same joins one inventory line,
  or giving arrows one by one would leave a line for each. Notes and letters stay shared
  documents, because at a table one can copy the words down; a reader does that with one
  press and gets a note of their own. "Give an item" for several selected people still makes
  one for each, because that is new treasure. Replaces the part of ENG-33 about handouts.
  -- Accepted (2026-12-29).
- **ENG-103: a split party has one clock that runs and others that stand still.** -- Half the
  party fights while the other half climbs a wall, and the DM plays them in turns. Every
  command that lets time pass already works on one clock and one battle, so the group that is
  played keeps those, and the rest is set aside with its own. Switching moves two fields and no
  creature. A clock for each creature was considered: every rest, round and dawn would have to
  say whose. So were temporary campaigns: a sheet would be in two files. A group catches up
  when it meets the others, not while it waits, because until then the DM can still say what it
  did with the hours. The rounds of a fight are never skipped. Players follow their own group
  and are told that it waits. -- Accepted (2026-12-29).
- **ENG-102: travel is hours and saves, not a map.** -- Mounts, terrain, climbing, flying and
  Natural Explorer mostly change how far a party gets, which no sheet holds and the DM decides
  with the map. What travel does to a character is small: time, food and the saves of a
  forced march. So the DM gives hours and who walks, the engine does the rest, and the number
  of saves can be written over for what the rules do not cover. The hours count up in a status
  that a long rest ends, as in ENG-101, so splitting a day does not avoid a save. A scripting
  language for such rules was considered and rejected: it would need the same facts typed in,
  and the RFC asks for a second ruleset first. -- Accepted (2026-12-29).
- **ENG-101: days without food are a status that counts.** -- The book allows three days and the
  Constitution modifier, then each day is a level of exhaustion. The count is the name of an
  ordinary status: everyone sees why, the DM ends it like any other, and the schema does not
  change. A day is a long rest that asked for a ration and got none, so the count and the
  rations agree; the hours on the clock would not, because nobody sleeps every 24 hours. Half
  rations and water stay out, as in ENG-96. -- Accepted (2026-12-29).
- **ENG-100: the hit point maximum of the moment is calculated, and the written one stays.** --
  Exhaustion halves it, a wight takes some of it until a long rest, Aid adds some. Writing
  the new number into the sheet would need somebody to remember the old one. So a reduction
  is a status with a modifier on `hp.max`, which was a valid custom key before and is a known
  one now: it has a duration, a name and an end, and the schema does not change. Items are
  left out because views have no reference, and a second number there would be worse than
  none; a feature can do the same. One rule after every command lets the current hit points
  follow, instead of one in each command. -- Accepted (2026-12-28).
- **ENG-99: the levels of exhaustion count.** -- They were a number that nobody looked up. The
  effects go through the pipeline that armor uses, so rolls, passive scores and breakdowns
  need nothing new. Going without food on a long rest keeps the level, as the book says, but
  only when the DM counts food (ENG-96). The sixth level warns and does not kill: a wrong
  number in a small box must not end a character. The rules are those of 2014. -- Accepted
  (2026-12-28).
- **ENG-98: a cast shows what there is to roll, and nobody is picked for it.** -- The dice,
  the DC and the text for a higher slot were a look into the book for every cast. The plan
  has them for each slot, so the browser calculates nothing. The rolls are ordinary rolls and
  not part of `CastSpell`: some come turns later, and a table may use its own dice. Several
  darts are one roll each, because they can go to different creatures. Applying the result
  to somebody needs targets and stays with the turn card. The save DC and the attack of the
  second block on a sheet are calculated with its own ability here; the sheet itself still
  shows those of the first. Ends "what a spell does stays manual" of ENG-90 for the dice.
  -- Accepted (2026-12-28).
- **ENG-97: a shot takes an arrow, and half of them can be collected.** -- The roll to hit
  and the arrow are one command, so neither happens without the other. What a bow shoots
  is a guess by name, like the training with a weapon: magic ammunition only when it is
  equipped, and nothing at all when the sheet lists no arrows, for tables that do not
  count. No arrow left never stops a roll. The sheet counts the shots, because the book
  gives half back after a fight and nobody remembers how many there were. Thrown weapons
  stay manual: most are picked up again. -- Accepted (2026-12-28).
- **ENG-96: what is used up is crossed off with one press, and a night takes a ration.** --
  `UseItem` is one command and no kind of item, since names on a sheet are free text and
  packs know their own things: the page puts the button where the name looks like a
  consumable, and every item has it under "Edit". What burns is a timed status, so the
  clock puts it out and nobody counts hours. Food is a switch of the rest, on unless the
  DM says otherwise, for an inn or a table that ignores food; having none is only said.
  Water is left out: a day takes two waterskins, which nobody counts. What a potion does
  stays manual, as for spells (ENG-90). -- Accepted (2026-12-28).
- **ENG-95: "both hands" is a state of the item, not a guess.** -- What is equipped does
  not say how a longsword is held, so the player says it: the attack line then shows the
  larger dice, and two light weapons beside it are on the belt. It is a fourth `ItemState`
  and not a flag, because a stowed weapon has no grip. It does not stand in the way of a
  spell: a hand can let go of the weapon to cast. Nobody has to set it, since the
  versatile damage stays a roll of its own on an equipped weapon. -- Accepted
  (2026-12-28).
- **ENG-94: passive scores and speed follow what is worn.** -- Disadvantage on a skill is
  -5 on its passive score, and armor that is too heavy costs 10 feet, both as the book
  says. A warning alone was not enough: the numbers are read out by the DM, who does not
  see the player's warnings. Dwarves are known by the word in the name of the race, so a
  homebrew subrace counts too. -- Accepted (2026-12-28).
- **ENG-93: whether a hand is free is a guess from what is equipped.** -- Equipped weapons
  are the ones with an attack line, not the ones in hand, so a warning for every sword
  beside a bow would be ignored soon. A shield stays on the arm: with any weapon beside it
  both hands count as full. Without one, only two light melee weapons do, because nobody
  equips such a pair for another reason. A two-handed weapon leaves a hand free between
  attacks. Attacks only get a note, since the player may drop the shield. A focus does for
  the classes of its kind; the four kinds and their classes are named in the engine, which
  ENG-90 avoided, because telling a bard that a lute is no focus was worse.
  -- Accepted (2026-12-28).
- **ENG-92: what is worn is checked against the proficiencies, and a guess leans to
  "yes".** -- Proficiencies are text, and nobody keeps the inventory exact, so only a clear
  "no" counts, as for weapons (ENG-84). It then does what the book says, disadvantage and a
  warning, because a rule that is only mentioned is forgotten; writing the proficiency on
  the sheet takes it back. An empty armor box beside filled weapons means none: that is how
  a wizard's sheet looks. The kind of armor is read from its Dexterity cap instead of a new
  field, which would be missing on every sheet there is. The simple view shows the
  disadvantage and names the item, since both affect play; warnings stay expanded.
  -- Accepted (2026-12-28).
- **ENG-91: what a rest refills is given back by hand on the edit page only.** -- Slots,
  hit dice, other trackers and inspiration. An empty box that refilled on a click was too
  easy to press during play, and the rests of the clock already refill them. The sheet
  spends, the edit form sets what is left, also for a box ticked by mistake or a tracker
  that no rest refills. Death saves keep their boxes, because nothing else unticks them.
  The commands stay as they are: this is about the page, not about what a client may do.
  -- Accepted (2026-12-28).
- **ENG-90: a cast checks slot and components, and never refuses for what is missing.** --
  The plan before the cast and the command share one check, so the form cannot promise
  something else. A missing diamond, an empty slot or a stunned caster warns, because
  a scroll, a feat or the DM can explain it. A material without a price is covered by any
  pouch or focus: the engine knows no class by name, so it cannot tell whose focus it is.
  A material with a price, or one that is used up, is picked by the player, since names on
  a sheet are free text; the line with most words in common is suggested, and one is
  removed only if the spell says so. What a spell does stays manual: the reference has it
  only as text. The cast is a `Hint` in the feed, so the schema stays. Extends ENG-50 and
  ends what ENG-59 deferred. ENG-93 later named the classes of a focus. -- Accepted
  (2026-12-28).
- **ENG-1: ports live in `localtt-engine` (`engine::ports`); the adapter implements them.**
  -- With `adapter -> engine` allowed (ARCH-3) the application can own its ports and `core`
  stays pure data, gaining nothing: `StatePatch`, `CampaignSnapshot`, `StoreFault`, the
  content model and `ExportBundle` live in the engine outside the wire contract. Replaces
  the earlier `core::ports` placement, which rested on the false dependency rule. -- Accepted,
  revised 2026-10-17.
- **ENG-2: the command model is `(state, command) -> Transition`, and the executor
  persists the patch before publishing it.** -- Commands stay pure and testable; durable
  before visible removes rollback handling; a patch is exactly one transaction. --
  Accepted.
- **ENG-3: all reads go through `WorkingSet`; the default implementation is load-all;
  lazy/LRU is an implementation swap.** -- Party scale makes load-all trivial; the trait
  keeps the door open for attachments and large campaigns; reads return owned values so a
  lazy implementation is possible without borrow fights. -- Accepted.
- **ENG-4: `rev` is checked in the engine against in-memory state; the store is a dumb
  single writer.** -- One writer, one authority; SQL compare-and-swap would be dead code;
  the server maps conflicts to 409. -- Accepted.
- **ENG-5: the composition root is `localtt-server`'s `[[bin]]`, named `localtt`.** -- No
  fifth crate whose only content is wiring; the library stays testable; a future headless
  CLI can reuse `build_app`. -- Accepted (composition root; see
  [`docs/architecture.md`](architecture.md)). *Revised by ARCH-38:* the wiring
  moved into the library as `compose::{open_session, start_http}` (what `build_app`
  was meant to be) and the binary keeps only CLI parsing and printing.
- **ENG-6: the expiry index is a `BTreeMap<CampaignTime, Vec<(EntityId, StatusId)>>`;
  timing wheels are rejected.** -- A party holds tens of statuses at discrete command
  points, so `O(log n)` is plenty; rewind is first-class and one range query answers
  "what is in `(old, new]`?"; soft expiry makes the index a candidate enumerator, not the
  truth. The wire keeps the absolute `expires_at`. Revisit only if a benchmark
  proves otherwise. -- Accepted.
- **ENG-7: no `EventSink` port in v1; commands return events.** -- One synchronous egress
  model; a second publish path would compete with `view_of` and fan-out tests. Revisit
  only for timer-driven events that no command produces. -- Accepted.
- **ENG-8: `view_of` produces engine-owned view types, never redacted clones.** -- Core
  has no `Default` for critical sections (DATA-10); zeros would be ambiguous. View types
  carry `hidden` sections and a `writable` flag. -- Accepted.
- **ENG-9: the engine consumes the core calendar functions (DATA-12); crossing arithmetic
  is exact integer seconds plus `dawn_hour`.** -- No runtime state in core; no persisted
  calendar fields; the calendar cannot disagree with the clock. -- Accepted.
- **ENG-10: `Executed` drops the design's `reverted` field.** -- There is no rollback path
  and the field would always be false; a command either commits with warnings and events or
  returns an error before publish (ENG-2). -- Accepted (U3 engine, 2026-10-18).
- **ENG-11: U3 rev semantics: clock commands take no `expected_rev`, every U3 entity
  command takes `expected_rev: Option<u64>` as a uniform CAS.** -- The frozen core
  `Campaign` has no `rev`; campaign CAS returns with the server (U7) as a separate versioned
  core proposal if real concurrent clients make it worth a wire change (OQ-1/A). Deviation
  from the original engine design, which reserved the CAS for whole-document
  commands. This is the U3 slice only; later units add their own rev surface (transfers
  carry one revision per side, `CreateEntity` and `Roll` carry none) as documented in
  [`docs/engine.md`](engine.md) section 2. -- Accepted
  (2026-10-18).
- **ENG-12: `clock::crossed_dawns` returns `i64`, signed.** -- One call represents forward
  and backward crossings; the original design sketch's `u32` could not express a
  rewind. --
  Accepted (2026-10-18).
- **ENG-13: the warning surface is pinned: `Warning { code, message, entity, element }`,
  a `WarningCode` enum (five variants at U3, fourteen today), and a two-variant
  `ElementRef` (five today); both enums are `#[non_exhaustive]`.** -- Design 7.3/7.4
  named both without shapes; additive growth stays possible. -- Accepted (2026-10-18).
- **ENG-14: `CommandEnv` started U3-minimal (`now()` only) and `Send`.** *Superseded by ENG-63.* --
  `reference()` and `roll()` were added with U4/U5 as defaulted methods, so
  existing environment doubles keep compiling; `Send` keeps `Executor` `Send`. --
  Accepted (2026-10-18; extended 2026-10-18).
- **ENG-15: `WorkingSet` gains `next_feed_id()`.** -- The design's transition sketch
  assigned feed ids without a source for them; the counter must come from the working set
  so trimming never rewinds it. -- Accepted (2026-10-18).
- **ENG-16: `WorkingSet`/`WorkingSetMut` are `Send` and `WorkingSetMut::apply` is
  infallible.** -- `Send` carries the executor's claim; an infallible apply removes a
  divergence path after the store commit (5.1). -- Accepted (2026-10-18).
- **ENG-17: `LoadedCampaign::from_snapshot` and `Executor::state()` are pinned.** -- The
  design sketched the struct and loop without the load seam or a read-back accessor; the
  target test drives both. -- Accepted (2026-10-18).
- **ENG-18: feed and event shapes are pinned:** expiry entries (5.2), event order (5.7),
  ring trim and the append cap (5.6), id allocation order, and the capacity-0 stance
  (OQ-3/A). -- Pins of the original design sketches. -- Accepted (2026-10-18).
- **ENG-19: rest scope is pinned to RFC-0001 5.3 bookkeeping plus the optional clock
  move.** -- Recovery arithmetic (HP, death saves, exhaustion, hit dice) is OQ-5, deferred
  to U4+; the rest target is always rewritten as a checkpoint and a target that is also
  dawn-refilled stays one revision. -- Accepted (2026-10-18).
- **ENG-20: non-const `Formula` maxima degrade loudly (`FormulaUnevaluated`, no silent
  skip).** *Narrowed by ENG-85 to maxima without a value.* -- `Formula::Const` evaluates in
  U3: refills skip and warn, `RestoreResource` applies unclamped and warns (OQ-2/A). --
  Accepted (2026-10-18).
- **ENG-21: the provisional helper paths (`apply_damage`, `heal`, `set_temp_hp`,
  `spend_resource`, `begin_concentration`, `level_up`, `summon_from_template`,
  `give_handout`) are a compatibility contract after the `commands/` split.** *Superseded by ENG-64.* -- The frozen
  scenario suite keeps its import paths; the command effects reuse the same arithmetic, so
  command semantics cannot drift (6.4). -- Accepted (2026-10-18).
- **ENG-22: `clock::transitions` is absorbed by `commands::apply`; `clock` keeps only
  `crossed_dawns`.** -- The sweep produces feed entries and document deltas the transition
  owns; keeping `clock` pure arithmetic avoids a second owner of transition data.
  Deviation from the original design. -- Accepted (2026-10-18).
- **ENG-23: `Transition` fields are crate-private.** -- Clients see outcomes only through
  `Executed` after the commit (5.1), so a transition can be neither read nor built outside
  the engine. Deviation from the original design. -- Accepted (2026-10-18).
- **ENG-24: the rev-monotonicity check is an executor assertion.** -- Design 5.5 promised
  the check without a mechanism: the executor asserts `new.rev == old.rev + 1` per upsert
  before persisting and fails fast on violation (engine bug, never a client error; 5.1). --
  Accepted (2026-10-18).
- **ENG-25: the U3 spike folded its spec edits into the now-closed U3 spec in the
  same commit as the code; recorded here for auditability.** -- `Transition` derives
  `Debug` (4.3), a statblock-only command on another entity kind is `Malformed` (5.4), the
  6.2 `next_feed_id` wording is tightened and 10 notes the create-path assertion. All
  match the tree. -- Accepted (2026-10-18).
- **ENG-26: the review fold pins exact and saturating domain edges (S1/S2).** --
  `clock::crossed_dawns` computes over `i128`, exact and panic-free across the whole `i64`
  time domain; the band below `i64::MIN + dawn_offset` previously overflowed in debug and
  wrapped in release, turning a rewind into a refill. Feed positions saturate at
  `u64::MAX` on load, in `cap_feed` (cutoff spelled `last - (c - 1)`) and when minting,
  and `stamp` saturates the entity revision, so a stored ceiling value never panics or
  wraps; an exhausted feed's duplicate append is refused loudly by the store's append
  validation. -- Accepted (2026-10-18).
- **ENG-27: the review fold pins one clock reading per transition and executor
  patch-shape assertions (N1-N3).** -- `finish` takes a single `env.now()` and stamps
  every document and feed entry with it; the executor pre-asserts the engine-built patch
  shape (upserts strictly ascending, feed appends strictly ascending and never below the
  trim cutoff) so an engine invariant break fails locally instead of surfacing as a store
  `InvalidPatch`; 6.1 now lists the private `commands/clock.rs` the implement phase added.
  -- Accepted (2026-10-18).
- **ENG-28: `Executor::into_parts` is additive and lets the server actor own the
  working set and environment between requests.** *Superseded by ENG-62.* -- `into_parts(self)` returns the
  owned `Box<dyn WorkingSetMut>` and `Box<dyn CommandEnv>` and drops the store borrow,
  so `StoreBackup::sync` is callable with no executor alive. Keeping `Executor::new`
  unchanged avoids a call-site sweep across the frozen target suite; the alternative
  (borrowing the state) is rejected for that reason. -- Accepted (server RFC review,
  2026-10-20).
- **ENG-29: the async engine surface is additive; the sync path stays.** *Superseded by ENG-62 and ARCH-37.* -- B2 adds
  `AsyncCampaignStore` plus an async `AsyncExecutor` and the adapter's
  `spawn_blocking` wrapper; `commands::apply` stays sync, `ReferenceSource` stays
  local/blocking (CONTENT-12), and `WorkingSet` stays `Send` (no `Sync` until a
  shared async read path exists). This keeps the frozen target suite compiling and
  avoids forcing the whole engine async for a remote content feature that CONTENT-12
  deliberately keeps behind a later dispatcher. -- Accepted (server RFC review,
  2026-10-20).
- **ENG-30: the campaign view is member-only and its roster exposes only id,
  display name and role.** -- A non-member is `Unauthorized`; every member sees the
  same roster, the campaign name/clock/settings and the default ruleset. The join
  token hash and last-seen stamp never enter the view, so the server cannot leak
  them by forwarding it. -- Accepted (F1, 2026-10-20).
- **ENG-31: entity creation is an actor-scoped `CreateEntity` command; the engine
  owns identity stamping and the access rules.** -- The draft may carry the id and
  body, but a nonzero revision is malformed; the engine sets `rev = 1`, both
  timestamps and the current schema version. A player may create only documents
  they own and may set no ACL grants; the DM may create for any roster member and
  set grants. Id collisions are `EngineError::AlreadyExists`; the executor's
  revision assertion now accepts a missing prior document only at `rev = 1`. The
  command payload is boxed to keep `Command` small. Delete/field/ACL commands
  remain deferred. -- Accepted (M2, 2026-10-20).
- **ENG-32: the derived sheet is a read service that requires full field
  visibility.** -- `services::derived_sheet` resolves inventory references through
  the caller's `ReferenceSource` and derives with the campaign clock, returning
  the whole `DerivedSheet`. A masked reader gets `Unauthorized`: the derivation
  recomputes from sections the mask hides, so a partial sheet would leak. Notes,
  handouts and missing ids are refused before derivation; the actor serves it on
  the same thread as every other read. Caching waits for a measurement (M4). --
  Accepted (M3 sheet slice, 2026-10-20).
- **ENG-33: inventory edits are narrow commands and giving a handout copies the
  item without consuming the handout.** -- `AddInventoryItem` mints the entry id
  and rejects a negative quantity or empty name; `EditInventoryItem` patches any
  of qty/state/attunement/notes and refuses a no-op; `RemoveInventoryItem`
  removes one entry. All three pre-check `Write` on the target statblock.
  `GiveHandout` is DM-only and copies a handout's item into a recipient with a
  fresh entry id; the handout document keeps its revision, so every give adds a
  copy and a text handout is `Malformed`. Field/ACL/delete commands remain
  deferred. -- Accepted (M3 inventory/handout slice, 2026-10-20).
- **ARCH-11: reference reads bypass the actor through a handle-owned source.**
  `AppHandle` holds the same `Arc<dyn ReferenceSource>` as the command
  environment; `search_content`, `content_entry` and `content_sources` run on the
  blocking pool instead of the single-writer queue, because content is immutable
  per process and the source is `Send + Sync`. A failed blocking join maps to
  `AppError::ContentTask`; the engine command/error types stayed DTO-free until
  B3 (ARCH-13). The TUI `/` browser uses the same reads. -- Accepted (M3
  reference slice, 2026-10-20).
- **ENG-34: `AsyncCampaignStore` is the additive async twin of `CampaignStore`,
  and `AsyncExecutor` mirrors the sync loop.** *Superseded by ARCH-37.* -- `apply` takes the same borrowed
  `StatePatch`; the trait is `Send + Sync` so the `&self` load future is `Send`.
  `AsyncExecutor` owns the working set/environment between commands and borrows the
  store for one call, exactly like `Executor`; `assert_upserts` and the patch-shape
  check are shared, and `commands::apply` stays sync. -- Accepted (B2, 2026-10-21).
- **ENG-35: M5 roster commands pin token shape, self-reissue, caps and reassign
  errors.** -- `TokenHash` stays length-agnostic in core so a later algorithm can
  reuse the type; the engine requires `TokenHash::is_sha256()` (64 lowercase hex)
  before writing a hash, so a short legacy value cannot enter through a command.
  Re-setting the target seat's own hash is idempotent; only another seat's hash
  is `PlayerTokenInUse`. `MAX_PLAYERS` (64) counts player seats only and
  `MAX_DISPLAY_NAME` (80) is measured in characters after trimming; both are
  public in `localtt_engine::commands` for route validation. Removing a player
  with a missing `reassign_to` is `PlayerNotFound`; an existing non-DM target is
  `Malformed`. `RemovePlayer` visits each entity document once and stamps only
  changed documents. -- Accepted (M5 slice 1, 2026-10-28).
- **ENG-36: trading is one-way transfer, not a bilateral swap.** --
  `TransferItems` and `TransferEntity` move an asset immediately; the recipient
  can move it back. No pending-offer document, acceptance command, expiry or
  notification exists in this slice. -- Accepted (trading slice, 2026-11-04).
- **ENG-37: an item transfer is an atomic batch of fresh destination entries.**
  -- `moves` must be non-empty, distinct and positive; a full move removes the
  source entry and a partial move decrements it; the destination entry is always
  `Carried`, unattuned, keeps the notes and gets a fresh entry id; a nested
  inline-item `ResourceId` is regenerated, including on a whole-entry move.
  Source and destination stamp one revision each in one transition, and an
  optional revision guards each side. -- Accepted (trading slice, 2026-11-04).
- **ENG-38: entity ownership transfer is owner-or-DM and does not rewrite ACLs
  or cascade.** -- A write grantee cannot move the entity; explicit grants
  survive; children keep their own owner and parent. A non-DM may address only
  a `Role::Player` recipient, and the target may not already own the entity. --
  Accepted (trading slice, 2026-11-04).
- **ENG-39: coin trading is a one-way, exact-denomination purse transfer, not a
  currency exchange.** -- `TransferCoins` moves non-negative per-denomination
  amounts from one statblock to another; no conversion, change-making, rounding,
  minting or destruction. The recipient can transfer the coins back. -- Accepted
  (coin trading slice, 2026-11-07).
- **ENG-40: a coin transfer is atomic across two statblocks and validates the
  whole purse before mutating.** -- At least one denomination is positive; every
  field is non-negative; the source must hold each moved amount; the destination
  addition is checked for `i32` overflow; source and destination each stamp one
  revision in one transition; optional revisions guard each side. -- Accepted
  (coin trading slice, 2026-11-07).
- **ENG-41: coin transfer authorization is write-on-source with the
  item-transfer recipient rules.** -- A write grantee can move coins off a shared
  sheet; a non-DM may address only a `Role::Player` recipient and may not pick a
  destination; the DM may pick a destination owned by the recipient; the
  destination defaults to the recipient's primary character. -- Accepted (coin
  trading slice, 2026-11-07).

### Rules, dice and authorization (U4-U6)

The U4-U6 specs were closed with implementation. These entries fold their
deviation tables and resolved open questions into the log; the behavioural
contract now lives in `docs/engine.md`.

- **ENG-42: the derived sheet keeps computed, override and effective values
  separate, and group keys are expanded rather than stored.** -- `effective` is
  the override when present; `computed` is never replaced, so drift stays
  visible. `DerivedSheet` also carries resources, slots and hit dice, and
  `DerivedValue.hint` carries advantage/disadvantage to `roll_parts` instead of
  re-deriving rows. Group keys (`Save`, `Check`, `Attack`) expand into their
  members and never become values themselves. -- Accepted (U4, 2026-10-18;
  folded 2026-11-07).
- **ENG-43: overrides and warning scopes are additive and warn-never-block.** --
  `StaleOverride` is dropped because nothing tracks a previous computed value;
  both values are already returned. Over-attunement still contributes to
  derivation and only warns; `ZeroQuantity` is emitted only for entries that
  could otherwise contribute. -- Accepted (U4, 2026-10-18; folded 2026-11-07).
- **ENG-44: static class tables model only the four classes the golden catalog
  proves.** -- Wizard, Cleric, Fighter and Warlock drive slots and hit dice;
  every other class warns `UnmodeledClass` and contributes no table data while
  its levels still count toward total level and proficiency bonus. A
  content-driven ruleset bundle replaces this later. -- Accepted (U4 OQ-2 A,
  2026-10-18; folded 2026-11-07). Superseded by `CONTENT-17`.
- **ENG-45: `RulesContext` takes a materialized content map, and `roll_parts` is
  fallible.** -- Keeping `RulesContext` free of the `ReferenceSource` trait avoids
  a port dependency and a public lifetime; the caller materializes the map. A
  text or boolean override, a missing value, or a dice leaf under `Mul`,
  `FloorDiv`, `Min` or `Max` is `Malformed` rather than a silent wrong roll. --
  Accepted (U4 D8, D9/OQ-3 A, 2026-10-18; folded 2026-11-07).
- **ENG-46: long-rest recovery lands in `commands::rests`; formula activation
  stays scoped to `rules`.** -- Long rest restores HP, death saves and one
  exhaustion level in the same transition as the rest. U3's rest/dawn refill
  paths keep their existing `Formula::Const` behavior and are not rewritten by
  U4; the follow-up remains a separate decision. -- Accepted (U4 D7/OQ-1 A,
  2026-10-18; folded 2026-11-07).
- **ENG-47: the first spellcasting block drives `spell.dc` and `attack.spell`.** --
  Multiple blocks are normal for a multiclass sheet; per-block keys are deferred
  to the content-driven progression unit rather than inventing a combined
  ability. -- Accepted (U4 OQ-5 A, 2026-10-18; folded 2026-11-07).
- **ENG-48: the U5 command surface composes over `RollParts` and keeps the actor
  on `execute_as`.** -- `CommandEnv::roll` takes a `RollPlan` so per-term
  attribution survives; `Command::Roll` carries a `RollSpec`
  (`Expression`/`Check`); `dice::compose` folds the U4 seam instead of
  re-inlining contributions; `CommandEnv` keeps defaulted `reference`/`roll`
  methods with fail-closed defaults; `Executor::execute_as` is the single actor
  seam. -- Accepted (U5 D1-D4, D6/OQ-1 A, 2026-10-18; folded 2026-11-07).
- **ENG-49: environment and content failures are distinct engine errors.** --
  `EngineError::{Environment, Content}` are neither input errors nor rules
  outcomes, and the server maps them separately. -- Accepted (U5 D5, 2026-10-18;
  folded 2026-11-07).
- **ENG-50: casting and hit-die semantics are pinned by the target test.** --
  Unresolved spell references cast with `UnresolvedReference`; cantrips refuse a
  slot spend; upcasting follows slot arithmetic; pact slots skip the level
  comparison; overspending is allowed and warns. `SpendHitDie` reads CON through
  `rules::derive`, heals `max(0, total)`, allows overspending with a warning,
  and long rest regains `max(1, max / 2)` per pool. -- Accepted (U5 D7, D8, D10
  and OQ-3/4/5 A, 2026-10-18; folded 2026-11-07).
- **ENG-51: roller arithmetic saturates, and the damage hint uses the damage
  operand.** -- Nested capped pools cannot overflow into a panic. `ApplyDamage`
  appends a concentration hint with DC `max(10, damage / 2)` only for an
  unexpired concentration; temporary-HP absorption does not change the DC. --
  Accepted (U5 D9/OQ-2, OQ-6, OQ-7 A, 2026-10-18; folded 2026-11-07).
- **ENG-52: the RNG distribution check lives in the adapter.** -- The engine
  cannot host it without inverting the crate graph; `localtt_adapter::rng`
  covers seeded face coverage and the integration suite stays exact and offline.
  -- Accepted (U5 OQ-8 A', 2026-10-18; folded 2026-11-07).
- **ENG-53: authorization is one `execute_as` pre-check, and views are
  engine-owned mirrors.** -- Commands stay authz-free; the pre-check rejects
  before any command work. `EntityView.body` is `Option<EntityViewBody>` so notes
  and handouts have a home, `ext` is gated by `ViewField::Ext`, and views carry
  no derived values yet. `Unauthorized` carries `entity: None` for DM-only and
  free-roll refusals and `Some(id)` otherwise. Auth predicates take the campaign
  so membership gates every check. -- Accepted (U6 D1-D4, D11, D12, 2026-10-18;
  folded 2026-11-07).
- **ENG-54: the mask vocabulary stays section-level; riders remain visible.** --
  `ViewField::Identity` gates seven sections, exhaustion and inspiration are
  always visible beside a visible body, and `ViewField::Ac` is maskable but has
  no carrier until the derived-values unit. New variants or finer granularity
  need a versioned core proposal, DATA entry and fixture policy. -- Accepted
  (U6 D5-D7 and OQ-1/2/7 A, 2026-10-18; folded 2026-11-07).
- **ENG-55: read services are flat working-set functions and feed pages ascend
  with an exclusive cursor.** -- Services need neither store nor executor;
  `list_entities` is infallible and skips an unresolvable header. The feed view
  never carries `audience`; paging mirrors storage order. -- Accepted (U6 D8-D10
  and OQ-6 A, 2026-10-18; folded 2026-11-07).
- **ENG-56: ACL grants combine permissively, and masks are honored on every
  entity.** -- Duplicate grants, several reads and a write resolve by level max,
  mask union and write dominance; nothing subtracts. A mask on a player-owned
  share is not ignored. New `ViewField` variants are versioned rather than
  silently reinterpreted. -- Accepted (U6 OQ-4/5/8 A, 2026-10-18; folded
  2026-11-07).
- **ENG-57: removing a player transfers ownership and scrubs that player from
  every ACL.** -- `RemovePlayer` reassigns every owned entity to `reassign_to`,
  removes ACL entries naming the removed seat, and stamps only changed
  documents; feed entries keep the historical actor id. DM seats are protected.
  -- Accepted (M5 removal, 2026-10-28).

- **ENG-58: initiative is a plain campaign-document queue, not a turn engine.**
  -- `Campaign.initiative` stores entries (`entity`, `name`/`owner` snapshots,
  `value`), the current entity and a round counter. `SetInitiative` is
  `Owner(entity)`: the DM may add or update any statblock, a player may only
  change an already-queued row they own. The other initiative commands are
  DM-only. `AdvanceInitiative` starts on the first entry without moving the
  clock, moves through later entries without a clock tick, and moves the clock
  by `SECONDS_PER_ROUND` (6 seconds) when the order wraps back to the first
  entry. Entries sort descending by value with a stable
  tie order. No action economy or surprise automation is implied. -- Accepted
  (browser initiative queue, 2026-11-09).

- **ENG-59: spell and resource CRUD are narrow commands, and casting falls back
  to the stored spell level.** -- `AddSpell`/`EditSpell`/`RemoveSpell` manage the
  sheet list; `EditSpell` replaces every client-editable field rather than using
  a tri-state `Option<Option<T>>`. `AddResource`/`EditResource`/`RemoveResource`
  manage trackers, keep the kind immutable and clamp `current` when a constant
  maximum drops. `CastSpell` uses the resolved content level, otherwise the
  stored `SpellEntry.level`, so homebrew and unresolved spells still validate
  against a slot. Auto-provisioning class-table slots and a browser cast dialog
  are deferred. -- Accepted (spell list phase 1, 2026-11-11).

- **ARCH-12: the actor thread drives the async store through a current-thread
  runtime; SQLite stays synchronous behind `AsyncSqliteStore`.** *Superseded by ARCH-37.* -- `AppHandle`
  still sends typed requests to one dedicated thread, which now runs a
  current-thread Tokio runtime and builds an `AsyncExecutor` per command.
  `AsyncSqliteStore` owns `Arc<std::sync::Mutex<SqliteStore>>` and moves each
  operation plus an `OwnedStatePatch` into `spawn_blocking`; no mutex guard crosses
  an await, and poisoning/join failure is `StoreFault::Backend`. `StoreBackup`
  stays synchronous on the actor thread. The sync store/executor path remains for
  startup and the frozen suite. -- Accepted (B2, 2026-10-21).
- **ARCH-13: the wire contract is a shared DTO crate, and errors cross it only as
  safe structured projections.** -- `localtt-protocol` owns a `type`-tagged
  `CommandDto` covering every client-executable engine command, an unknown input
  fallback, output DTOs for events/warnings/elements, content DTOs,
  `RosterAdminEntry`/`CreateRosterEntryRequest`/`InviteDto`, and
  `CommandOutcomeDto`/`FeedPageDto`/`StreamEventDto`. Roster identity commands
  (`AddPlayer`, `SetPlayerToken`, `RotateDmKey`, `RemovePlayer`) stay
  server-only and their tags deserialize to `CommandDto::Unknown`; a test pins
  the excluded set. The engine command, event and error types stay serde-free;
  existing per-viewer views and core value types keep their shape.
  `ErrorResponse` carries an `HttpStatus` plus an `ErrorBody` with a stable code
  and only client-useful fields; diagnostic strings are never copied. Engine
  `Unauthorized` and `PlayerProtected` are 403, `PlayerNotFound` is 404,
  `PlayerExists` and `PlayerTokenInUse` are 409, logical `TooLarge` is 400, store
  version/format refusals are 409 (not 426, which is for a protocol upgrade), and
  unavailable dependencies are 503. Golden JSON and mapping tests pin the
  contract. -- Accepted (B3, 2026-10-21; M5 roster routes 2026-10-28). Refined by
  ARCH-30 to ARCH-35.
- **ARCH-14: the REST adapter authenticates every route and keeps transport
  policy outside the actor.** -- `http` wraps `AppHandle` with a per-run 256-bit
  bearer token, an origin allowlist (loopback plus explicit `--origin` values), CORS
  for those origins, a 1 MiB body cap, and a fixed-window auth-failure limit. CORS
  preflight is the only unauthenticated request and is origin-checked; browser
  WebSocket clients may use `?token=`. Since M5 the token resolves through the
  roster auth index, failures are counted per client IP, and `--no-dm-key-file`
  replaces `--no-token-file` (ARCH-22). The token is printed once and, before
  M5, was written owner-only by default (`0600` on Unix).
  `SheetViewDto` and `HealthDto` keep the engine sheet serde-free. The TUI,
  `tui --serve` and headless `serve` share the actor. Roster admin routes are
  DM-only, mint player invites server-side, return the raw token only in that
  response, and resolve the invite base from an allowed non-loopback request
  `Origin`/`Host`, then the bound loopback address; `--lan-host` joins that order
  in the LAN slice. -- Accepted (M4a, 2026-10-21; M5 auth and roster routes
  2026-10-28).
- **ARCH-15: the WebSocket adapter forwards the projected event stream, not
  documents.** -- `/ws` is a GET upgrade on the shared router and reuses the token,
  origin and auth-rate-limit middleware; only `/ws` also accepts `?token=` because
  the browser WebSocket API cannot set headers. The handler subscribes the viewer
  before completing the upgrade, then sends each `StreamEvent` as a
  `StreamEventDto` text frame. A client close ends the task; a lagged subscriber
  gets `Lagged` and performs a full REST resync. A reconnecting client resyncs
  for the same reason: events committed while it was offline were never
  delivered, so a resumed socket alone cannot rebuild state. Since M5 each
  subscriber also stores the hash of the token that opened it; `subscribe`
  revalidates that hash before registering, and a campaign change revalidates it
  against the rebuilt auth index, sends `Revoked`, drops the subscriber and
  closes the socket with policy code 1008. A hash revoked between middleware
  authentication and the actor's subscribe is refused with 401. The browser
  clears its stored token and stops reconnecting. Payload pushes remain a later
  optimization. -- Accepted (M4b, 2026-10-22; reconnect resync 2026-10-26;
  M5 revocation 2026-10-30; subscribe validation 2026-10-31).
- **ARCH-16: `localtt-protocol` is a separate workspace crate re-exported by the
  server.** -- Extracting the DTOs and projected values keeps the browser free of
  axum/tokio and gives the wire contract one owner; the server's
  `localtt_server::protocol` path remains for existing callers. The browser also
  path-depends on `core` for value types. -- Accepted (M4c extraction,
  2026-10-22).
- **ARCH-17: the read-only browser shell is a nested Leptos 0.8 CSR workspace
  built by Trunk, with `web/dist` served from disk.** -- Leptos keeps the client
  in Rust, the nested workspace keeps root `cargo test --workspace` and the
  server's dependency graph unchanged, and Trunk gives hashed assets without a
  Node toolchain. The token lives in `localStorage`; REST uses a bearer header
  and `/ws` uses `?token=`. Native tests cover pure command/formatting/URL logic
  and headless WASM tests mount the login shell and cover the auth, session-reset
  and roster-state helpers. Embedding assets in the
  binary is deferred; command forms were added in M4d. -- Accepted (M4c,
  2026-10-22).
- **ARCH-18: static assets are public; the API and WebSocket remain guarded; the
  SPA fallback is scoped away from `/api`.** -- The shell contains no secrets and
  must load before the user pastes a token. `ServeDir` plus `index.html` serves
  SPA routes, while `/api` and `/api/{*rest}` answer authenticated
  JSON 404s so clients never parse HTML as an API response. Static responses get
  no-store, `nosniff`, `DENY`, `no-referrer` and a CSP allowing the Trunk inline
  loader (by its hash since 2026-12-27, computed from `index.html` per page load so that
  a client rebuilt under a running server still starts), WebAssembly and loopback
  WebSockets. -- Accepted (M4c, 2026-10-22).
- **ARCH-19: `CampaignView` carries the authenticated viewer, and the browser
  derives its owner from it.** -- The view is already projected per roster
  member, so adding `viewer: PlayerId` is additive and avoids a second session
  endpoint or guessing a DM from the roster when several exist. Browser-created
  characters and handouts use that id as `owner`; the field is wire-visible and
  covered by protocol/server tests. Command forms use one `POST /commands`
  endpoint and a shared `web::commands` builder layer; the protocol crate exposes
  the engine's dice parser for client-side validation. -- Accepted (M4d,
  2026-10-23).

- **ARCH-20: the browser owns one credential session and signs out on every
  rejected token.** -- `AppState` carries `Session::{SignedOut, Connecting,
  Ready}` and the shell only mounts when `Ready`. A submitted token is written
  to `localStorage` only after the first load succeeds, so a wrong token never
  survives a reload, and the event stream opens only after that first read so a
  rejected credential cannot retry the socket into the auth-failure limit. Every
  authenticated call routes `401`/`429` through one handler that clears the
  token and credential-owned state and shows the notice on the login form;
  other failures keep the shell and set a dismissible banner. The first socket
  open after a failed initial load resyncs over REST, and stream state writes
  are guarded by the active token so a dead session cannot write into a new
  one. -- Accepted (browser error paths, 2026-10-27).
- **ARCH-21: authentication resolves a SHA-256 token hash through one
  roster-derived `AuthIndex`, and the actor republishes it after every commit.**
  -- `localtt_server::identity` maps each full 64-hex `Player.token_hash` to
  exactly one `Viewer { id, role }`; short/legacy hashes are skipped with a
  warning and can never authenticate. `session::start` fails closed on duplicate
  seat ids or full hashes (`StartError::Roster`). `AppHandle` owns the shared
  index, rebuilds it from the committed roster after each successful command,
  and exposes it without an actor round-trip. The previous index is retained if
  a rebuild ever fails, so a buggy write cannot admit a duplicate; the actor is
  also marked degraded until a rebuild succeeds, which revokes token-bound
  streams and refuses new token-bound subscriptions. Raw tokens are never
  stored; `ServerToken::hash` is the bridge. The middleware cutover and DM-key
  startup build on this (ARCH-22). -- Accepted (M5 slice 2a, 2026-10-28;
  degraded rebuild 2026-10-31).
- **ARCH-22: middleware resolves the roster token into a `Viewer`, and the DM
  key file owns the DM credential.** -- `ApiState` and `ServerConfig` no longer
  carry an actor or a single token; `serve` takes only the app and config. The
  middleware hashes the bearer token, looks it up in the actor-owned
  `AuthIndex`, inserts `Viewer` and the token digest as `Credential` into request
  extensions, and counts failures per `ConnectInfo` client IP (with a sentinel
  for router tests and a bounded tracking map). 401 means no matching token, 403
  means a valid non-DM on a DM-only route (`diagnostics`, `save`, and the roster
  and invite endpoints), and 429 carries `Retry-After`. Startup uses
  `<campaign>.dm.key`: a matching file is reused, a missing file with a seat
  hash or a mismatch fails closed, `--rotate-dm-key` replaces both, and
  `--no-dm-key-file` mints a throwaway key each start. New keys are staged in a
  same-directory `0600` temporary file, committed through `RotateDmKey`, then
  fsynced and renamed (config `StagedSecret`); a pre-M5 `<data>/server.token`
  is adopted once and moved to `server.token.migrated`. `session::start` now
  rejects an explicit non-DM actor. The CLI flag `--no-token-file` is replaced
  by `--no-dm-key-file`. -- Accepted (M5 slice 2b, 2026-10-28).
- **ARCH-23: `--lan` is the only way to bind a non-loopback address and widen the
  browser security surface.** -- `--bind` is now optional: without `--lan` it
  defaults to `127.0.0.1:8787` and rejects a non-loopback value; `--lan` alone
  binds `0.0.0.0:8787` and rejects an explicit loopback value. The CLI enumerates
  non-loopback IPv4 and non-link-local IPv6 interface addresses, adds their
  `http://ip:port` origins to the allowlist, and generates the static CSP with a
  matching `ws://ip:*` entry. `--lan-host` is normalized to `host:port`, requires
  `--lan`, adds its origin/CSP entry, and takes first place in invite bases ahead
  of a request `Origin`/`Host`, the first detected LAN address, then loopback.
  The banner prints the DM link plus every candidate player URL only when
  `--web-dir` is set, and warns that LAN traffic is cleartext. -- Accepted (M5
  slice 4, 2026-10-28).
- **ARCH-24: the browser consumes join links and owns the DM roster panel.** --
  On load and on `hashchange`, a `#token=` fragment is read only from the hash,
  never from the query string. With no stored token it starts the session
  directly; with a stored token it raises a confirmation that replaces the
  current credential only when the user asks. The fragment is removed with
  `history.replaceState` either way. Pasted input accepts a raw token or a join
  URL; an unrelated URL is rejected instead of being sent as a token. Roster,
  save and diagnostics controls render only when the campaign viewer's roster
  entry is `Role::Dm`, while the server still enforces the DM-only routes. The
  panel lists `has_invite`, creates seats, shows the one-time link with a
  clipboard copy and a readonly fallback, reissues and revokes invites, and
  removes a player only after a second confirmation click. The seat-name draft
  lives in `AppState`, so a roster refresh does not discard it; creating or
  reissuing another seat waits until the shown link is dismissed, and revoking
  or removing a different seat leaves that link on screen. A join link replaces
  an attempt that is still connecting instead of being dropped. Outside a
  secure context `navigator.clipboard` is absent, so the copy control points at
  the readonly field rather than throwing. -- Accepted (M5 browser roster,
  2026-11-01).
- **ARCH-25: loopback stays the default, but a machine-local invite is never
  presented as shareable.** -- Binding `0.0.0.0` by default would expose every
  campaign to the network without consent, so `--lan` remains the opt-in
  (ARCH-23). The default does mean invite links contain `127.0.0.1`, which only
  works on the DM's machine. The startup banner now says that when no LAN address
  is available, and the roster panel marks a loopback invite and names `--lan`
  and `--lan-host`. Detected LAN addresses are ordered with the default-route
  interface first (and a specific `--bind` address ahead of both) because lexical
  order otherwise picks a container bridge (`172.17.0.1`) that players cannot
  reach. -- Accepted (2026-11-02).
- **ARCH-26: trading reuses the generic command route and `EntityChanged`
  events; it adds no feed entry or stream event.** -- `POST /api/v1/commands`
  carries both new DTO variants through the existing conversion, and clients
  re-read the transferred entities. The source inventory entry is an element,
  not an entity, so no `EntityRemoved` is produced. The browser and TUI forms
  submit the same commands; their E2E journey is client work, not a new
  transport. -- Accepted (trading slice, 2026-11-04).
- **ARCH-27: coin trading reuses the generic command route and `EntityChanged`
  events; it adds no feed entry or stream event.** -- `POST /api/v1/commands`
  carries the new DTO variant through the existing conversion; clients re-read
  the touched statblocks. -- Accepted (coin trading slice, 2026-11-07).
- **ENG-60: weapon attacks are one derived line per qualifying equipped item,
  using the item's own ability choice and the ordinary attack staging.** --
  `DerivedSheet.attacks` follows inventory order and requires equipped + usable +
  resolved `ItemProperties::Weapon` + damage; quantity gates the line rather than
  repeating it. Ammunition weapons use Dexterity, other melee weapons use
  Strength, and a finesse weapon keeps the higher of the two (Strength on a tie).
  The bonus stages the ability modifier plus proficiency against
  `attack.melee`/`attack.ranged`, so overrides, groups and advantage hints apply.
  Damage bonus is the same modifier; versatile dice, damage type and range are
  copied for display. `AddInventoryItem` accepts a reference only when its
  `RefId` kind is `item`; unresolved entries warn during derivation instead of
  blocking. -- Accepted (item links and attacks, 2026-11-17).
- **ARCH-28: the browser adds item search and reference selection to the add
  form, and the attack panel links back through inventory.** -- `ItemDraft`
  carries an optional `RefId`; a picked hit fills the name and reference, a
  source line clears it, and submitting builds a `ContentRef` while a plain name
  stays inline gear. Search is `kind=item` and runs only on the button or Enter.
  The read-only attack panel and referenced inventory rows open the content
  drawer; the line joins to its inventory entry through `entry` because the DTO
  does not duplicate the reference. The snapshot scenario links and equips a
  longsword and records attack rows beside the screenshots. -- Accepted (item
  links and attacks, 2026-11-17).
- **ARCH-29: core's `types` module is a private submodule tree with a flat
  re-export, and `EntityHeader` lives in core.** -- `types.rs` had grown to 3.5k
  lines with sixteen separable areas; it is now `types/{ids, time, version, refs,
  stats, campaign, acl, entity, statblock, items, features, modifiers, resources,
  dice, feed, error}.rs` and `types/mod.rs` re-exports every public item, so no
  public path changed and the serde shape is byte-identical. The engine's private
  header projection became `AnyEntity::header` / `Entity::header` returning core's
  `EntityHeader` (re-exported as `engine::state::EntityHeader`), which removes a
  second copy of the header field list. The literal helpers (`stat`, `ref_id`,
  `content_ref`, `dice_pool`) moved to `builders::literal`. Core stays the 5e
  (2014) model on purpose; the review's ruleset-neutrality finding is not pursued.
  Reviewed and declined for now, each because it changes logic or a wire shape:
  moving `TokenHash`/`token_hash` out of `Player` (changes the campaign document
  and the roster commands), nesting a header struct inside `Entity<B>` (touches
  every `entity.id` in the workspace and the hand-written serde), feature-gating
  `Id::new` (no consumer could turn it off; the real fix is an engine-side id
  source), and wiring a document `validate()` into the load path (would refuse
  files that load today). These are in `TODO.md`. -- Accepted (core architecture
  review, 2026-11-23).
- **ARCH-30: the actor's projected values are server types, not protocol types.**
  -- `CommandOutcome`, `FeedPage` and `StreamEvent` hold engine values
  (`Executed`, `EntityView`) and are produced and consumed only by the actor, the
  REST/WS adapters and the TUI; the protocol crate hosted them only so the server
  could re-export them, which tied the client contract to `engine::executor`. They
  now live in `server::projection` (re-exported from `server::app`), with
  `From<..>` impls into the `*Dto` shapes, and the actor counts requests in its
  own `ActorStats` converted into `ActorStatsDto`. No wire shape changed.
  -- Accepted (protocol architecture review, 2026-11-23).
- **ARCH-31: protocol is the one serde boundary for engine output shapes.** --
  The per-viewer views (`EntityView`, `CampaignView`, `FeedEntryView`, the roster
  views) were engine types that derived serde and were re-exported by protocol, so
  an engine refactor silently changed the HTTP API, and `ContentEntryDto.data`
  embedded the engine's `ContentData`. Protocol now owns a `*Dto` mirror of every
  one (`EntityViewDto`, `CampaignViewDto`, ..., `ContentKindDto`, `ContentDataDto`),
  built by `From`, with every `skip_serializing_if`, tag and rename reproduced; the
  engine views lost their serde derives and the web client names the DTOs.
  Golden tests are unchanged, and new parity tests pin `ContentKindDto` and
  `ContentDataDto` against the engine's serde spelling. The engine's content
  payload types keep serde because the adapter persists them in snapshots
  (`EntryRecord`, `ImportReport`): that is the snapshot format, not the wire
  contract. The redaction marker sweeps moved onto the DTO JSON. Core value types
  (`Hp`, `Resource`, `InventoryEntry`, ...) still appear unchanged inside DTOs, so
  core's serde shape is also API; that is intentional and now stated in
  `crates/localtt-core/DESIGN.md`. Refines ARCH-13 and ARCH-16. -- Accepted
  (protocol architecture review, 2026-11-23).
- **ARCH-32: the dice notation parser and cap validator live in core.** -- The
  grammar and caps are a function of the `DiceExpr` AST that core already owns and
  are what a browser needs to reject bad input before sending it, but they sat in
  `engine::dice`, so the only way for a client to parse dice was to link the whole
  engine. `lexer`, `parser` and `validate` moved to `localtt_core::dice` unchanged
  apart from a core `DiceError` (same two variants, same display strings as the
  `EngineError` they replace); `engine::dice::{parse, validate}` stay as thin
  wrappers using `From<DiceError> for EngineError`, so every engine caller and the
  `TooLarge { what, limit }` payloads are unchanged. Composition and the roller
  stay in the engine. -- Accepted (protocol architecture review, 2026-11-23).
- **ARCH-33: protocol's engine conversions sit behind an off-by-default `engine`
  feature.** -- `web -> protocol -> engine` meant the WASM bundle linked the
  executor, rules, authz and services only to name view types, so "web depends on
  protocol and core only" was true of the manifest and false of the bundle. After
  ARCH-30, ARCH-31 and ARCH-32 nothing in the DTOs themselves needs the engine, so
  every `From`/`TryFrom`/`ErrorResponse::from_engine` that names an engine type
  moved to `protocol::convert` behind `engine = ["dep:localtt-engine"]`. The
  server and the integration suite enable it; the browser does not, and the
  protocol tests that exercise conversions are gated with it (`just test` runs
  `--all-features`). The check is `cargo tree --target wasm32-unknown-unknown -e
  normal` in `web/`, which no longer lists `localtt-engine`, and `web/Cargo.lock`
  lost the edge. Refines ARCH-16. -- Accepted (protocol architecture review,
  2026-11-23).
- **ARCH-34: the server reports a protocol version and the browser warns on a
  mismatch.** -- `web/dist` is built separately from the server, so a bundle and a
  server from different checkouts could disagree on a shape and fail field by
  field. `protocol::PROTOCOL_VERSION` (a `u32`, starting at 1) is bumped when a
  shape changes in a way an older client cannot read, and `HealthDto` carries it
  as an additive `protocol_version` (`#[serde(default)]`, so a server without it
  reads as `0`). The browser compares it at sign-in and shows the existing
  dismissible banner; it deliberately does not refuse the session, since a
  mismatch is often harmless and a hard refusal would be new behaviour. Enforcing
  it is a follow-up in `TODO.md`. -- Accepted (protocol architecture review,
  2026-11-23).
- **ARCH-35: the REST surface is a typed route table in protocol.** -- Routes were
  string literals in the server router, string builders in `web::url` and a table
  in the docs, with the response type picked at each `api_get::<T>` call, so
  nothing tied a path to its method, request and response; the RFC's generated
  schema never materialized. `protocol::endpoint` now has one marker type per route
  implementing `Endpoint` (`METHOD`, `ROUTE` in the router's own `{id}`/`{*id}`
  syntax, `Request`, `Response`) plus `path` builders for parameterised routes and
  `websocket_url`. The server mounts `Endpoint::ROUTE`; `web::http` has typed
  `get`/`post`/`post_empty`/`post_action`/`delete` over the markers, and
  `web::url` keeps only join-link and token parsing. Pinned by a protocol test
  (every `path` builder against its template, query spellings) and a server test
  (every endpoint is mounted under its method). Protocol has its own `Method`
  rather than depending on an HTTP crate. Generating OpenAPI from the table is
  now possible and stays in `TODO.md`. -- Accepted (protocol architecture review,
  2026-11-23).
- **ARCH-36: protocol architecture review, items reviewed and declined for now.**
  -- Each would change a wire shape or engine logic, or belongs to another unit's
  refactor: an `EntityDraft`/`NewEntity` input for `CreateEntity` (the engine would
  mint ids, revision and timestamps; changes the command's wire shape and the
  browser's id minting), a macro generating the mirror enums (the explicit `From`
  impls are the readable contract and the duplication is the accepted price),
  moving the TUI onto `CommandDto` and the `*Dto` outputs (a server-unit decision
  that also needs a shared `localtt-client` crate), stripping serde from the
  engine's content payload types (the adapter persists them in snapshots), and
  replacing `server::http::ErrorResponse`'s constructors with `From` calls
  (the wrapper exists for the orphan rule; ~40 call sites for no behaviour gain).
  Core types that travel inside DTOs (`AnyEntity` in `CreateEntity`,
  `InventoryItem`, `Resource`, ...) are already pinned by the command and view
  golden tests. These are in `TODO.md`. -- Accepted (protocol architecture
  review, 2026-11-23).

- **ENG-61: `commands/mod.rs` is split by role, and content resolution lives in
  `content`.** -- The 5.4k-line module held the `Command` enum and its specs,
  `CommandEnv`, dispatch, `Transition`/`Event`, the shared handler helpers and
  4k lines of tests. It is now `command`, `env`, `dispatch`, `transition` and
  `support` beside the handler modules, with the tests in a sibling `tests.rs`;
  every public path is unchanged. `materialize_item_content` (the content
  resolution step of derivation) moved to `engine::content`, so the read
  services no longer import the command module, and one public
  `content::EmptyReference` replaces three private copies (the commands default,
  the services tests, `server::content::EmptySource`, which is removed).
  `StatePatch::validate` holds the patch-shape rules the engine asserted
  (`assert_patch_shape`) and the adapter re-checked (`validate_shape`): no entity
  upserted twice, none both upserted and removed, feed appends ascending and not
  below the cutoff. The engine keeps its stronger "upserts ascending by id"
  assertion and its revision assertion; the adapter tightens nothing. Tests stay
  in one `tests.rs` because they share fixtures; moving them next to each handler
  is declined (ENG-66). -- Accepted (engine architecture review, 2026-11-23).
- **ENG-62: one `Executor` owns the working set and the environment, and a `Plan`
  separates deciding from persisting.** -- `Executor<'a>` borrowed the store and
  `AsyncExecutor` duplicated it, so the actor rebuilt one per command and took it
  apart with `into_parts` (ENG-28) to reach the store for `StoreBackup`; the shape
  had been kept to spare the frozen target suite a call-site sweep. Now
  `Executor::new(state, env)` takes no store. `plan_as(actor, command)` runs the
  pre-check, the handler and the revision and patch-shape assertions and returns
  a `Plan` that borrows the executor mutably: `Plan::patch()` is what the caller
  writes to its store and `Plan::commit()` publishes it to the working set. A
  dropped plan or a failed store write leaves the working set untouched, and a
  second command cannot be planned meanwhile, so a stale revision cannot slip
  through. `execute_as(store, actor, command)` runs the sequence against a
  `CampaignStore`. `AsyncExecutor` and `into_parts` are removed;
  `Executor::reference()` replaces the actor's direct environment access. The
  contract suites keep their short call shape through `testing::BoundExecutor`
  (an executor plus a store, no behaviour of its own), which is test support, not
  a second production executor. -- Accepted (engine architecture review,
  2026-11-23).
- **ENG-63: every `CommandEnv` method is required, and ids come from the
  environment.** -- `reference` and `roll` had default bodies so the frozen U3
  environments compiled unchanged, which meant a forgotten override failed at run
  time; and handlers minted element ids with `Id::new()` (system clock and OS
  RNG) although time and dice were injected, so replaying a command gave
  different documents. `CommandEnv` now has `now`, `reference`, `roll` and
  `new_uuid`, all required. An environment with no dice answers `roll` with
  `EngineError::Environment` itself (ENG-49 is unchanged); one with no content
  returns `EmptyReference`. `<dyn CommandEnv>::new_id::<T>()` wraps `new_uuid`
  into a typed `Id`, and the handlers that create elements (status, resource,
  spell, inventory entry, handout copy, item transfer, cast, roll, hit die) use
  it. `ServerEnv` returns UUID v7, so ids keep their time order; a test
  environment may return an ascending sequence. `localtt_core::types::Uuid` is
  re-exported so an environment can name the type. Entity ids stay client-minted
  (`CreateEntity`, ARCH-36). The helper functions that predate the command layer
  (`give_handout`, `summon_from_template`) keep their signatures and still mint
  ambiently; they are off the command path. Splitting the trait into separate
  clock, id, dice and content parameters is declined (ENG-66). -- Accepted
  (engine architecture review, 2026-11-23).
- **ENG-64: the unauthenticated entry points exist only behind a `testing`
  feature.** -- "Every client mutation must use `execute_as`" held by convention
  only: `Executor::execute`, `commands::apply` and the ENG-21 helpers were public.
  Nothing in production used them (the server's every command, including the DM
  key rotation at startup, goes through the actor's `plan_as`). They now compile
  only for the engine's own tests and with `--features testing`, which the
  integration and server dev-dependencies enable (the engine enables it for its
  own tests through a self dev-dependency). Breaking changes for external
  callers: `Executor::plan`/`execute`, `commands::apply`, `level_up`,
  `summon_from_template`, `give_handout` and `begin_concentration` are
  feature-gated; `apply_damage`, `heal`, `set_temp_hp` and `spend_resource` stay
  crate internals and move to `localtt_engine::testing`. The feature is named
  `testing` because clippy rejects a `-support` suffix. -- Accepted (engine
  architecture review, 2026-11-23).
- **ENG-65: the export envelope and the backup capability belong to the
  adapter.** -- `ExportBundle` is a file format with a version header, and
  `StoreBackup` is a capability the engine never called, so both moved from
  `engine` to `adapter::store` (`export::ExportBundle`, re-exported from `store`;
  `backup::StoreBackup`, re-exported from `store`), next to `decode_bundle` and
  the SQLite implementation. The decisions STORE-7 and STORE-9 stand with the new
  location. The engine keeps `CampaignStore`, `StatePatch` and `StoreFault`.
  -- Accepted (engine architecture review, 2026-11-23).
- **ARCH-37: the actor calls the sync store inline; the async store port is
  removed.** -- ENG-34 and ARCH-12 added `AsyncCampaignStore` and
  `AsyncSqliteStore` (`Arc<Mutex<SqliteStore>>` plus an owned patch copy per
  write, moved to `spawn_blocking`) so the actor could `await` SQLite. The
  actor's current-thread runtime drives only the request loop: nothing is spawned
  or timed on it, the `spawn_blocking` calls are on `AppHandle`'s side, and the
  actor already waited for each write before taking the next request. Calling the
  sync store inline therefore blocks nothing that was not already serialized.
  `AsyncCampaignStore`, `AsyncSqliteStore`, `OwnedStatePatch`,
  `MemoryStore`'s async impl and the `async-trait` dependency (and `tokio` in the
  engine and adapter) are removed; the actor holds `S: CampaignStore +
  StoreBackup` and the bin and the integration harness pass the `SqliteStore`
  directly. One failure mode changes: a panic inside a store write used to
  come back from `spawn_blocking` as a `JoinError` and reach that request as
  `StoreFault::Backend` (a poisoned connection mutex then failed every later
  write while reads kept working); the actor never special-cased it. Now the
  write runs on the actor thread, so a store panic unwinds out of the request
  loop and ends the actor, and every later request, reads included, answers
  `AppError::ActorGone`. That fails closed on a store invariant violation instead
  of continuing over a connection that may be mid-transaction, and the engine's own
  invariant asserts already ended the actor the same way. Ordinary store errors
  are unchanged `StoreFault`s. Reference reads still bypass the actor (ARCH-11); a
  derived-sheet read still runs on it. -- Accepted
  (engine architecture review, 2026-11-23).
- **ENG-66: engine architecture review, items reviewed and declined for now.** --
  Each would change logic, a wire or error shape, or another unit's contract:
  paging and iterator methods on `WorkingSet` (the load-all views clone the feed
  and every document per read; the trait change touches the working set, the
  services and the actor), a `CommandError`/`ReadError` split of `EngineError`
  (the protocol error mapping and the actor's `AppError` both match it), a
  `Derived<'a>` value that shares one derivation between a command's reads (a
  performance change, tracked with the cached derivation path), a ruleset seam in
  derivation (core stays the 5e model, ARCH-29), an `Engine` façade that folds
  the read services into the executor (the services stay flat functions over a
  `WorkingSet`, ENG-55), a `CommandEnv` split into separate clock, id, dice and
  content parameters (it would rewrite every handler signature for no behaviour
  change; the trait is now fully required, ENG-63), moving the command tests next
  to each handler (they share fixtures), and an `EntityDraft` for `CreateEntity`
  (still declined, ARCH-36). These are in `TODO.md`. -- Accepted (engine
  architecture review, 2026-11-23).
- **ENG-67: editing is five narrow commands, and deletion is the owner's or the
  DM's.** -- `RenameEntity`, `EditText`, `EditStatblock`, `SetOverride` and
  `DeleteEntity` extend the intent model instead of adding a whole-document
  replacement, so an edit form open beside a running battle cannot write back old
  hit points. `EditStatblock` takes a struct of optional fields rather than one
  command per field, which keeps one save one revision. Text edits accept
  `expected_rev`, and the browser sends it for notes and handouts, where a lost
  update would lose prose. A write grant is not enough to delete, because a
  deletion cannot be undone. `EventDto::EntityRemoved` already existed, and new
  command tags do not break an older client, so `PROTOCOL_VERSION` stays at 1. --
  Accepted (frontend overhaul phase 3, 2026-12-25).
- **ENG-68: a creature's life state is derived in core and the commands keep it
  consistent.** -- The tracker showed death-save boxes that nothing read: three
  marks changed nothing, healing left old marks behind, and turns stopped on the
  dead. `LifeState` is computed from kind, hit points and tally, damage and healing
  maintain the tally, and the turn order reads the state. A control that implies
  state must have the engine behind it, or be labelled as a plain tally; weapon
  attacks and spell effects stay out until they can be done whole (`TODO.md`).
  Refines ENG-19. -- Accepted (2026-12-25).
- **ENG-69: `SetAcl` replaces the whole grant list, and only the owner and the DM
  see or change it.** -- One command shares and withdraws, and the revision guard
  keeps two people from overwriting each other's change. Write access stops short of
  sharing, as it does for deletion. The grants travel in the entity view instead of a
  second read, hidden from grantees. The browser offers read or write without field
  masks; masks from elsewhere survive until that player's access is changed.
  -- Accepted (2026-12-26).
- **ARCH-38: identity and composition live in the server library, not the
  binary.** -- The rule "a raw token never leaves its minting site and only its
  hash is stored" was spread over `core`, the engine roster commands,
  `http::auth`, `config` and the `localtt` binary, and the invite-base order was
  written twice (`http::routes` and the binary's banner). `server::identity` now
  owns `ServerToken` and `hash_token`, `AuthIndex`/`Viewer`, a `Registry`, the DM
  key lifecycle (`plan_dm_key`, the staged secret file, legacy token adoption)
  and invite minting with one base resolver (`InviteSite`); `server::net::LanAccess`
  owns interface detection and the bases that origins, the CSP and the banner are
  built from. HTTP keeps "extract the bearer, ask the registry, rate-limit". The
  engine keeps the roster commands. The actor now holds the `Registry` and
  refreshes it only when a command emitted `CampaignChanged` (every roster and
  token command does, and the actor already revoked subscribers on exactly that
  event) or while a previous refresh left it degraded, instead of after every
  command. `compose::{open_session, start_http}` carry what the binary did (data
  root, lock, store, backup policy, content, actor, DM key, LAN access, listener),
  return notices instead of printing, and are what the integration harness calls
  with a fixed content source, seed and DM key. `session::start` returns a
  `VerifiedSnapshot` (a roster that built an `AuthIndex`), so `AppHandle::start`
  takes it and can no longer panic on a duplicate seat. `session`, `config`,
  `ServerEnv`'s module and the TUI internals are private; `ServerEnv` takes a
  `Box<dyn Rng>`. Runtime behaviour is unchanged apart from one message: a key
  file that cannot be published after the hash is committed now reports one
  error (`DmKeyError::Unpublished`) that carries the rerun hint instead of
  printing it. The library's public API changes (the binary and the integration
  suite are its only consumers): `session`, `config`, `env` and `content` are no
  longer public modules (`compose` re-exports `CreateCampaign`, `StartError`,
  `ConfigError` and `ServerEnv`); `http::ServerToken` moved to
  `identity::ServerToken`; `identity::hash_token` is crate-private;
  `AppHandle::start` takes a `VerifiedSnapshot`; `ServerEnv::with_rng` takes a
  `Box<dyn Rng>`; `ServerConfig` holds a `LanAccess` instead of `lan_host` and
  `lan_ips`; `ConfigError`'s DM-key variants moved to `DmKeyError`;
  `tui::{command, render, state}` are private. Known and unchanged from before:
  `--rotate-dm-key` still adopts a leftover `<data>/server.token` instead of
  minting, if an earlier adoption could not rename it. The HTTP `ErrorResponse` keeps only its
  conversions; handlers call protocol's constructors (`forbidden` and
  `not_found` were added). -- Accepted (backend architecture review,
  2026-11-24).
- **ARCH-39: the adapter ships its runtime surface only; the converter and the
  test doubles are opt-in, and there is one document pipeline.** -- The server
  binary linked the 2.2k-line Open5e converter, `MemoryStore` and
  `FixtureSource`. `reference::import` and `localtt-content-convert` are behind
  `convert`; `MemoryStore` and `FixtureSource` behind `testing` (the engine's
  name for the same idea). The adapter's own suites get both through a self
  dev-dependency, and the server and integration crates enable `testing` in
  their dev-dependencies. `ImportReport` moved next to `SourceSnapshot`, which
  stores it, so the writer does not need the converter. The schema gate existed
  twice (`load::load_checked` for the integration suite, `store::parse_value`
  for the stores, only the latter migrating). It is one pipeline in `load` (gate,
  migrate, re-gate, parse) used by both stores, the export importer and
  `load_checked`; `LoadError` gained `Migration` and converts into `StoreFault`.
  No migration is registered, so nothing observable changes. Splitting the
  adapter into crates stays deferred (`TODO.md`). The snapshot format stores the
  engine's content enums as-is, so changing one is a snapshot-format decision
  (stated in `reference`'s module docs). -- Accepted (backend architecture review,
  2026-11-24).
- **ARCH-40: backend architecture review, decisions and items declined.** -- The
  TUI is an in-process privileged client: it keeps building engine `Command`s and
  reading engine views, and does not go through `CommandDto` or the HTTP edge.
  Making it a protocol client would force a DTO round-trip for a frontend that
  shares the process, and a shared `localtt-client` crate is only worth it once
  the browser and TUI need the same form logic; it is in `TODO.md`. Reads stay on
  the actor (ARCH-8) and content reads bypass it (ARCH-11), so ARCH-11's "never
  queue behind SQLite writes" holds for search and entry reads but not for sheet
  derivation, which calls `ReferenceSource` on the actor thread; publishing an
  `Arc` snapshot of the working set for off-actor reads is deferred until it
  matters. Splitting `tui/state.rs` into `forms.rs` and a `localtt-store-sqlite`
  / `localtt-content` / `localtt-content-convert` crate split are deferred. --
  Accepted (backend architecture review, 2026-11-24).
- **ARCH-41: the TUI is frozen and may be removed.** -- The browser is the client
  people play with, and keeping a second one at parity doubles the cost of every
  feature. The TUI must keep compiling and passing its tests, but gets no new
  features. Removal has no date; it is in `TODO.md`. Refines ARCH-8 and ARCH-40.
  -- Accepted (2026-12-26).

## Storage

Design and rationale: the approved storage design; the as-built persistence
model is in [`docs/architecture.md`](architecture.md) section 7.

- **STORE-1: storage format is the wire document verbatim in a `doc` column; extracted
  columns are the projection `id/kind/body_kind/owner/parent/name/rev/schema_version`,
  no ACL table in v1.** -- VER-3 plus a justification per column; ACL and other
  projections arrive only when a query needs them. -- Accepted.
- **STORE-2: DDL version in `PRAGMA user_version`, hand-rolled ordered migration steps;
  document migrations are pure `Value -> Value` functions in the adapter; fixtures per
  version committed under `fixtures/campaigns/` (deferred, see [`TODO.md`](../TODO.md)).** --
  Same philosophy as ARCH-6 and
  VER-2; the registry exists now (empty) so v1 has a migration home. -- Accepted.
- **STORE-3: WAL + `synchronous=NORMAL` + `busy_timeout`; one process per campaign file,
  documented; automatic online backup on startup before migrations, rotate 5.** -- Safe
  against corruption and copy-while-running (`RFC-0001-localtt.md` section 5.9 and
  [`docs/architecture.md`](architecture.md) section 7); losing the last committed
  command on power loss is acceptable for a game log. -- Accepted.
- **STORE-4: one transaction per command, `apply(patch)`, `BEGIN IMMEDIATE`; the file is
  the only truth and the engine state is rebuilt from it at startup.** -- Matches the
  single-writer executor; crash recovery is restart. -- Accepted.
- **STORE-5: export/import is a versioned `ExportBundle`; import targets an empty store
  and is all-or-nothing; sharing supports both the `.sqlite` file and the bundle.** --
  The bundle is the escape hatch (RFC-0001 5.9); the file is the normal sharing path. --
  Accepted.
- **STORE-6: byte-for-byte document fidelity is a contract-test promise for documents
  applied through `apply` at `CURRENT`, not a promise about stored bytes.** -- Determinism
  guarantees (DATA-4/5) make canonical round-trips meaningful; hand-edited or older-minor
  documents are canonicalized on load (S14). -- Accepted, revised (adversarial review
  2026-10-17).
- **STORE-7: backup and `sync` are a capability trait (`StoreBackup`) the engine owns and
  never calls.** *Superseded by ENG-65.* -- The engine's store dataflow stays `load` + `apply`; the composition root
  and tests use the capability, and file-backed implementations provide the mechanism
  (`SqliteStore` via `rusqlite::backup`) behind a backend-neutral contract, so neither the
  engine nor `core` contains backend concepts. The contract suite tests the trait against
  file-backed implementations only; startup policy and `--no-backup` stay
  composition-root concerns (U7). -- Accepted (review 2026-10-17).
- **STORE-8: `StoreFault` keeps failure classes distinct: document vs DDL migration,
  `InvalidPatch` (engine bug) vs `StoreNotEmpty` (user refusal), `FormatRefused` vs
  `Corrupt`; `user_version` fields are `i32`.** -- Resolves the adversarial review B1/B2/S2
  and keeps the U7 status mapping (409/500/upgrade) possible; every fault stays typed
  instead of overloading `Backend`. -- Accepted (adversarial review 2026-10-17).
- **STORE-9: `ExportBundle` derives `Serialize` only; `decode_bundle` parses an
  adapter-private wire type.** *Superseded by ENG-65.* -- Removes the un-gated `Deserialize` path; writing bundles
  is plain serialization, reading is the single gated entry point (storage review S1/S2). -- Accepted
  (adversarial review 2026-10-17).
- **STORE-10: the store contract suite lives in `localtt-adapter/tests` with
  builder-made fixtures; the migration hook is a `#[cfg(test)]` unit test in
  `doc_migrations`; the "in-memory implementation + contract suite" rule is scoped to
  engine-consumed ports.** -- No dev-dependency cycle with the integration crate, no
  test-only public seam, and `StoreBackup` is capability-tested against file-backed
  stores (storage review S3/S4/S6). -- Accepted (adversarial review 2026-10-17).
- **STORE-11: the composition root owns the concrete store; the executor borrows
  `&mut dyn CampaignStore`.** *Superseded by ENG-62.* -- Keeps `backup`/`sync` callable for policy after the
  store stops being boxed, and preserves single-writer ergonomics (storage review S5). -- Accepted
  (adversarial review 2026-10-17).
- **STORE-12: SQLite files carry an `application_id` magic; startup backups are
  `.tmp` + rename and rotation counts only complete files.** -- A foreign valid database
  is `Corrupt` instead of silently adopted, and a crash mid-backup cannot evict a good
  backup (storage review S9/S10). -- Accepted (adversarial review 2026-10-17).
- **STORE-13: the `apply` preconditions are closed as listed in the approved
  storage spec (campaign singleton explicit, entities require a campaign, feed appends never collide
  and never fall below `feed_keep_from`); trimming runs before appends.** -- Violations
  are engine bugs in a single-writer system; fail fast, write nothing (review
  S11-S13). -- Accepted (adversarial review 2026-10-17).
- **STORE-14: the post-implementation adversarial review hardened atomicity and fault
  classification without changing any public signature.** -- `apply` validates inside its
  `BEGIN IMMEDIATE` transaction, so the preconditions and the write are atomic and a
  second handle cannot interleave a conflicting patch; `load` reads its three queries in
  one read transaction; `sync` reports a blocked checkpoint as `Unavailable` instead of
  success; a magic-carrying file whose tables do not match its `user_version` is
  `Corrupt`, not `Unavailable` or `DdlMigration`; backup rotation is best-effort, so an
  unprunable entry does not fail the open. -- Each closes a silent-failure path the
  approved storage spec left open (the apply precondition and migration sections). -- Accepted
  (adversarial review 2026-10-17).
- **STORE-15: the composition root takes an exclusive `<campaign>.lock` and enables
  the startup backup by default.** -- STORE-3's one-process rule was documentation
  only; two writers would keep divergent in-memory working sets even with SQLite
  serializing writes. `--no-backup` opts out, and a failed startup backup aborts the
  open rather than risking an unmigrated file. -- Accepted (server RFC review,
  2026-10-20).
- **STORE-16: one campaign bundle per schema version is committed, starting at
  `1.2`.** -- The current one must match what the build writes byte for byte, so the
  stored shape cannot change unnoticed; older ones are never rewritten and must keep
  loading. `1.0` and `1.1` have none: their writers are gone, and a bundle made now
  would not be evidence. Closes the open clause of STORE-2. -- Accepted (2026-12-26).
- **STORE-17: a backup has the campaign file's mode.** -- SQLite creates files other
  users can read, so backing up a private campaign exposed it. The copy is owner-only
  while it is written. Unix only. -- Accepted (2026-12-26).
- **STORE-18: attached files lie in a directory next to the campaign file.** -- In
  SQLite every startup backup would copy them, five times over. Bytes are written
  before the document names them, and deleted only at startup, 30 days after a start
  last used them, so an older backup still opens with its files. The price: the
  directory has to be copied along with the campaign, and the JSON export leaves the
  bytes out. -- Accepted (2026-12-27).
- **STORE-20: a campaign stays in SQLite, not in a git repository.** -- Measured with `gix`
  0.90. Git would keep the history and say which version two sides share, but not merge a
  sheet: its line merge turned "Rogue 1 here, Wizard 6 there" into a level 7 character
  without a conflict, and left links to removed items. The rules of `ENG-89` stay necessary.
  It costs 71 more crates, does not build for the browser as it is, and has neither push nor
  delta compression yet. One table of old versions gives the same history (`TODO.md`). Worth
  another look when several people edit copies of a whole campaign apart from each other.
  -- Accepted (2026-12-28).
- **STORE-19: a character file is JSON attached to a PDF, with the version a campaign
  knows.** -- One file serves for reading, printing and saving. The attachment is found by
  its name anywhere in the PDF, because merging programs lose the list of attachments. The
  shared version is what a later merge compares with, and carries the id of its campaign:
  a version shared with another one would make a changed value look unchanged. It is left
  out while it equals the character in the file. -- Accepted (2026-12-28).

## Content and reference data

Design and rationale: the approved content design; the as-built pipeline is in
[`docs/architecture.md`](architecture.md) section 8.

- **CONTENT-1: vendor SRD 5.1 as an Open5e `wotc-srd` snapshot, pinned by commit and
  SHA-256, redistributed under WotC's CC-BY-4.0 with attribution surfaced in the app.**
  -- Verified scale (1,016 records) and field coverage; the alternatives are OGL-murky
  (dnd5eapi, archived) or a brittle PDF parser. Re-pinning is a review event. -- Accepted.
- **CONTENT-2: ingestion and serving are separate, provider-neutral layers; importers
  emit a common snapshot format and hand-authored packs normalize into the same model
  (CONTENT-8); `ReferenceSource` is the only read port.** -- PDF, web, other databases
  and custom formats are future `Importer`s, not engine changes; `ext` carries unmapped
  fields verbatim. -- Accepted.
- **CONTENT-3: namespaces are source-scoped (`srd2014`, `pack.<id>`); slugs come from the
  source where stable, collisions are converter errors, and renames go through an
  `aliases.json` one-hop table; campaigns are never rewritten automatically.** -- Refs are
  the join key forever; alias resolution keeps old sheets working. -- Accepted.
- **CONTENT-4: campaign files keep refs + name snapshots; unresolved refs warn and freeze
  is explicit.** -- RFC-0001 DATA-7 plus a real escape hatch; silent mechanics loss is
  prevented by the warning. -- Accepted (closed; see RFC-0001 section 9.3).
- **CONTENT-5: autocomplete is an in-memory ranked prefix index with deterministic tiers;
  FTS5, fuzzy and trigram search are deferred behind the port.** -- 1,016 entries,
  microsecond lookups, integer/string ranking only; description search ships as substring
  with the same budget; `just bench` guards the 10,000-entry, 10 ms budget. -- Accepted.
- **CONTENT-6: (superseded by CONTENT-9) the snapshot is embedded in the binary,
  parsed once; packs are files loaded at startup; no runtime network.** -- Single
  binary, offline play, no cache invalidation. -- Superseded 2026-10-17: runtime
  source directories replace embedding (CONTENT-9); offline play is kept because
  local sources are always sufficient.
- **CONTENT-7: lossiness is explicit: `needs_review` + `review_notes` per entry, a
  committed import report, and unmapped fields under `ext`.** -- Fidelity is auditable
  and re-minable when the mapping improves. -- Accepted.
- **CONTENT-8: hand-authored packs are TOML + frontmatter; importers emit snapshot JSON;
  the loader normalizes both into `ContentEntry`.** -- Maintainer decision (2026-10-17):
  packs are written and read by hand, so they get the human-friendlier format; the two
  formats meet in one in-memory model, so the port and the engine cannot tell them apart.
  Exact file layout is pinned in the packs unit. -- Accepted.
- **CONTENT-9: runtime sources replace embedding.** The app loads converted snapshot
  directories at startup, configured by CLI paths with a filesystem default; nothing is
  compiled in (`include_bytes!`/`OnceLock` from CONTENT-6 are out). The repository still
  commits the SRD snapshot as data under `crates/localtt-adapter/data/srd2014/` (fixture
  terms in its `README.md`), and `SHIPPED_DATA_ROOT` names the in-checkout root for tests
  and the workspace default; the `--data` flag and platform data directory are the
  runtime root. An installed server reads the shipped snapshot from
  `../share/localtt/reference` beside its own directory (2026-12-27), as the container
  image has it, and the checkout otherwise. -- Data is
  user-supplied and can be swapped or re-pinned without a rebuild; the single-binary story
  is consciously relaxed to "binary + user-configured data sources". -- Accepted (the
  now-closed content spec; pre-spec decision 2026-10-17; source model corrected 2026-10-18).
- **CONTENT-10: snapshots are an index + lazy JSONL directory.** One namespace directory
  per source: `index.json` (version, provenance, name/offset rows, written last as the
  completeness marker), `entries.jsonl` (bodies read lazily by offset), optional
  `aliases.json` and `report.json`; writes are deterministic (sorted entries, temp +
  rename). -- "Read lazily from disk at runtime once a link is followed" (maintainer);
  names and aliases are small enough to hold eagerly. -- Accepted (the approved
  content spec).
- **CONTENT-11: `ReferenceSource` is fallible; `Ok(None)` stays distinct from failure.**
  All read methods return `Result<_, ContentFault>`: `Ok(None)` is "no such entry" (a
  warning later, CONTENT-4), `Err` is a broken source. Reads are strict: a body that
  fails to parse fails `get` and `search`/`autocomplete` alike; skip-and-diagnose is
  deferred. -- A lazy disk source can fail mid-read; the engine must not conflate
  user-visible absence with infrastructure failure. -- Accepted (the approved
  content spec; review 2026-10-17 pinned the strict-reads half).
- **CONTENT-12: direct async REST is in scope; the unit port stays local and blocking.**
  At runtime an async backend dispatcher (`load_link_from_ref`-style) routes a link load
  by namespace to the correct backend, and a backend may be a live RESTful server. The
  local snapshot source (CONTENT-9/10) is one backend behind the blocking
  `ReferenceSource`; the dispatcher, a REST backend and any remote search are later
  units, and `SnapshotReader` is the local reader seam, not a remote one. -- The runtime
  needs live sources without forcing offline play through the network; the frozen U2
  target test pins the blocking local API. -- Accepted (maintainer note, review
  2026-10-17).
- **CONTENT-13: payload evolution is serde-additive.** The engine payload types are the
  content wire contract: added struct fields must be `Option<T>` + `#[serde(default)]`
  (or carry a documented `Default`) and need no version bump; new enum variants,
  renames, removals and changed field types are incompatible (DATA-6: unknown enum tags
  are errors) and bump `CURRENT_SNAPSHOT_VERSION`, so the gate refuses the mismatch at
  open instead of a lazy `Corrupt` on `get`. Snapshots are read-only at runtime, so an
  ignored unknown field never loses data. -- Resolves the "widening is additive" vs
  "version bumps on shape change" contradiction (review S2). -- Accepted (adversarial
  review 2026-10-17).
- **CONTENT-14: data-root discovery policy.** At least one root is required
  (`Unavailable` otherwise); a namespace directory's name must equal its
  `provenance.namespace` (`Corrupt` otherwise); non-namespace names and backup names
  (`*.bak`, `*.tmp`, `*.old`) are pruned silently; a namespace directory missing
  `index.json`/`entries.jsonl` is fatal `Unavailable`; `index.json` is gated before
  `entries.jsonl` presence is checked; sources are immutable per process, so swapping or
  re-pinning data requires a restart. -- Directory scanning is the weak point of a
  copy-able data directory: a stray backup must never load or block startup, a genuine
  mismatch must fail loudly, and a live rewrite must not be observed as a torn pair
  (review S3/N2/N7). -- Accepted (adversarial review 2026-10-17).
- **CONTENT-15: aliases are namespace-scoped and live-first.** An alias must be in its
  snapshot's own namespace (a foreign-namespace alias is `Corrupt`), the existing
  validation rules stay (no live-id collision, no duplicate, live target in the same
  snapshot, no chains), and `get` checks the live id before the alias. -- A user-supplied
  source must not be able to shadow another namespace's ids through its alias table
  (review S4). -- Accepted (adversarial review 2026-10-17).
- **CONTENT-16: Open5e weapons and armor map into the existing item properties,
  with lossy shapes kept as review notes.** -- Weapon records carry damage,
  versatile dice, damage type, normal/long range and tags; `"1"` damage becomes a
  constant one and `"0"` becomes no damage. Armor records map base AC, max Dex
  (including `Some(0)`) and a Strength requirement; shields map `ac_bonus`.
  Class features, spells and "No Armor" records keep `properties: None`.
  Malformed dice, ranges, versatile suffixes or unknown damage types add a review
  note rather than failing the import. -- Accepted (item links and attacks,
  2026-11-17).
- **CONTENT-17: classes are content, and the engine names none (snapshot version 2).**
  -- `ContentData::Class` holds the hit die, the saves and the spellcasting ability with
  a progression: full, half, third or pact. The engine keeps only the rules that turn
  levels into slots, so a homebrew class works like an SRD one. The converter reads the
  progression from the columns of the Open5e class table; Open5e itself is never edited,
  and a test compares every class at every level with its printed table. A linked class
  resolves by id only: matching it by name could silently swap a homebrew class for the
  SRD's. A class that is not loaded keeps its spent boxes and warns. -- Accepted
  (2026-12-26).
- **CONTENT-18: `<data>/reference` is layered over the shipped SRD, and a source that
  does not load is left out.** -- It used to replace the SRD, so a homebrew pack meant
  copying the SRD in too, and one bad directory left the table without content. A user
  namespace still replaces the shipped one of the same name, which is how to re-pin the
  SRD. Leaving a source out is safe because it is announced and its references warn on
  the sheets (`CONTENT-4`). User entries are all read at startup: search reads every
  description, so one damaged body would fail it for all sources. Running without the
  SRD is no longer possible; nobody asked for it. Amends `CONTENT-14`, which still holds
  for the strict loader. -- Accepted (2026-12-26).
- **CONTENT-20: the browser turns Markdown into elements, and a pack's files are served
  only through the entries that link to them.** -- The client builds a small tree from the
  text and page elements from that, never markup, so there is nothing to sanitize and HTML
  shows as typed. The loader resolves every link once and keeps the list; the route looks
  paths up in it and never touches the disk with a path from a request. A file follows the
  `dm_only` rule of its entries. The browser fetches files with its token and shows them
  from memory, which needs `blob:` in the picture policy. Line breaks join in packs, whose
  files wrap, and stay breaks everywhere else. -- Accepted (2026-12-26).
- **CONTENT-19: packs are folders of Markdown files with TOML facts, and `replaces` is
  settled when they load.** -- The layout `CONTENT-8` left open; see
  [`packs.md`](packs.md). A broken file is left out alone, because one typo should not
  take a whole pack off the sheets. A replacement redirects the id and never rewrites a
  sheet, so removing the pack undoes it. Two packs that replace the same entry are ranked
  by `order.toml`, else by name with a startup warning; entries are never merged.
  `dm_only` hides an entry from players until one of their sheets links to it. It does
  not stop a player who guesses the id from adding it; the DM would see that on the
  sheet. -- Accepted (2026-12-26).

## Builders and test ergonomics

- **BLD-1: `StatblockBuilder::build` is fallible and requires `abilities` + `hp`.**
  -- It is the mechanism that enforces DATA-10. -- Accepted.
- **BLD-2: `build_entity` finishes header + body in one call; `entity_builder`
  returns the core `EntityBuilder` for header control.** -- A one-expression
  common path, with an escape hatch for `parent`/`acl`/`rev`/timestamps without
  duplicating the header setters. -- Accepted.
- **BLD-3: `*_with_id` builder variants exist for deterministic element ids.** --
  Fixtures must serialize byte-for-byte, so element ids are supplied explicitly
  rather than reseeded after the fact. -- Accepted.
- **BLD-4: fixtures use fixed UUIDs and fixed times.** -- Makes snapshot tests and
  round-trip diffing possible; fresh ids only where determinism does not matter. --
  Accepted.
- **BLD-5: `give_handout` returns `Option<InventoryEntryId>`.** -- A text handout
  genuinely has no inventory effect; returning an invented unused id was a lie. --
  Accepted.

## Process and tooling

- **PROC-1: `just` is the task runner; `just test`/`just lint`/`just check` are
  the gate, and `cargo` is not invoked directly for those.** -- One place to know
  the full matrix (loom and shuttle currently; the miri step is parked). -- Accepted.
- **PROC-2: no mutation testing yet; no `insta` snapshot tests yet.** -- The repo
  has no mutation-testing recipe, and exact path asserts are still enough that
  snapshots are not worth diffing yet. -- Deferred.
- **PROC-3: miri is parked and would cover `localtt-core` and `localtt-engine`
  only.** -- The recipe is commented out in the `justfile` for now; `rusqlite` is
  C FFI and file-backed store tests need a real filesystem, so the SQLite store
  and its tests stay covered by the normal, sanitizer and coverage runs instead. --
  Accepted (parked; the `justfile` keeps the commented recipe).
- **PROC-4: loom covers `localtt-core` and `localtt-engine` only.** -- The
  server's axum/tokio-net stack does not compile under `--cfg loom` (tokio removes
  its `net` module), and the adapters need SQLite FFI. The server and adapters stay
  covered by the normal, sanitizer and coverage runs; the loom gate keeps its
  original purpose for the pure crates. -- Accepted (M4a, 2026-10-21).
- **PROC-5: browser E2E is a Rust WebDriver harness, ignored by default and run
  by `just e2e`.** -- Keeps the suite in Rust, reuses the real HTTP/WebSocket
  server and Trunk assets, and avoids a second test runtime; Firefox and
  geckodriver remain optional for `just test`. One geckodriver session at a time (until
  `PROC-16`).
  -- Accepted (browser testability slice 1, 2026-10-24).
- **PROC-6: UI snapshots are a Rust scenario over the same browser harness and
  write a stable `target/ui/latest` report.** -- The scenario drives the real
  browser and server, captures login and populated-sheet states at desktop and
  narrow viewports, and records the semantic UI state beside each
  PNG. `report.md` and `manifest.json` make visual review diffable without a
  JavaScript snapshot tool. The report records requested and actual CSS
  viewports because headless Firefox clamps window width. The loop stays manual
  rather than a CI gate. -- Accepted (browser testability slice 2, 2026-10-24).
- **PROC-7: telemetry is request-id tracing plus an opt-in authenticated
  diagnostics route; command payloads never enter logs or counters.** -- Every
  API response can be correlated through `x-request-id` without a third-party
  APM, and the actor exposes only counts, subscribers and queue state. The route
  is off by default and returns 404 after auth when disabled, so local play does
  not widen its surface. The browser keeps a bounded client-side ring so errors
  and stream transitions are inspectable without developer tools. -- Accepted
  (browser testability slice 3, 2026-10-25).

- **PROC-8: the backlog holds only what the table needs; everything else is dropped
  here, not deferred.** -- `TODO.md` had grown to 93 items, most of them ideas
  carried over from reviews. Each was checked against the code and RFC-0001 section
  1.2; the survivors are ordered or have a trigger. Dropped, reopen only with a new
  reason:
  - *Core:* boxing the large enum variants, a typed `Entity::validate` mismatch, a
    `#[non_exhaustive]` pass, `weight_oz` sugar, `Campaign::validate`, moving
    `Player.token_hash` out of the document, feature-gating `Id::new`, a nested
    header struct. No user effect, or a format change without a payoff.
  - *Rules automation:* Extra Attack, two-weapon, thrown and unarmed lines,
    ammunition, critical hits, resistance, encumbrance, subclasses and third casters,
    unarmored defense, `StaleOverride`, extra speed keys, a `ClassLevel` warning
    element, recharge by roll, prepared-count validation, slotless cantrip casting,
    moving a spell between blocks or changing a resource's kind, surprise and action
    economy, double failures from a critical hit, death saves for NPCs. RFC-0001
    avoids these, or a manual edit covers them.
  - *Engine structure:* a class ruleset bundle, cross-entity derivation, cached
    derivation, atomic multi-target damage (the tracker already handles a partial
    refusal), a seam for the revision assertion, routing the test-only helpers
    through an id source, a separate `types` crate, and the ENG-66 and ARCH-40
    lists. No second ruleset, need
    or profile asks for them.
  - *Dice, views and lifecycle:* roll telemetry, history and seeding; derived values
    in `EntityView`, header-only lists, reverse feed paging, campaign CAS, `Audience`
    as a set, `StatusActive` by reference, finer `ViewField`s. Precision and scale one
    party does not need. Undo for `DeleteEntity`: it asks first, and startup backups
    exist.
  - *Content:* `FreezeReference`, remote backends and search, skip-and-diagnose
    search, the description-search bench (CONTENT-5's `just bench` guard was never
    built), body caching, snapshot hashes, non-ASCII slug folding, a common-gear pack.
    About a thousand local entries do not justify them, and plain item names work.
  - *Storage:* aligning `MemoryStore` with SQLite's `i64` bound (unreachable), and a
    configurable backup retention (five is fine).
  - *Trading:* bilateral offers, feed entries, owner-callable handout copies, shared
    chests and wallets, player-chosen destinations, an active-character setting,
    cascading transfers, currency exchange, rate limits. No client sends a transfer
    yet.
  - *Identity and network:* co-DMs, invite expiry and claim state, TUI invites, TLS,
    hash algorithm tags. Beyond a trusted home group.
  - *Clients:* OpenAPI and TypeScript generation, `EntityDraft`, a shared
    `localtt-client` crate, refusing a protocol mismatch. There is no second client.
  - *Tooling:* mutation and `insta` tests, `localtt-testkit`, memoizing
    `Party::entities()`, a standing item for more UI snapshots (extend them with each
    feature).

  Supersedes the "deferred" status of these items in earlier entries, including
  ARCH-7 and PROC-2. -- Accepted (2026-12-26).
- **PROC-9: four open product questions are settled as the current behaviour.** --
  Players may create entities without DM approval; an entity uses the campaign's
  ruleset, with no mixing; maximum hit points are typed in, not computed; a rest
  moves the clock only when asked. -- Accepted (2026-12-26).
- **PROC-18: turns get help, and still no engine.** -- The first battle with agents had the DM
  clicking on after every turn and every hit. RFC-0001 rules out a turn engine, and that stays
  for the rules: nothing is refused because an action is spent. What may come (`TODO.md`) is
  ending one's own turn, a switch that settles hits and saves as the rules suggest, and an
  action, a bonus action and a reaction to tick off. All of it can be left alone at a table
  with people. A strict mode would be for agents that play by themselves, and is a new
  decision. -- Accepted (2027-01-01).
- **PROC-17: "Talk" is in both views, and a whisper is announced without its text.** -- A player
  must not miss somebody who speaks to them because of the view they chose. The notice on
  another screen names who whispers and no more, because somebody may look over the shoulder.
  The browser remembers what was read, as it does with papers; the server does not know.
  -- Accepted (2026-12-31).
- **PROC-16: CI tests the client and the builder side by side, and pull requests skip LTO.** --
  One job did everything for the web in 21 minutes, most of it compiling. The client and the
  builder are the same crate with other features and share next to nothing, so each has a job
  for its unit tests and one for its journeys. Measured on the runners, whose processors differ
  by a third: 39 journeys took 344 s one at a time and about 180 to 220 s four at a time, which
  is safe because each has its own server and browser. Optimizing across crates took about 230 s
  for the client instead of 145 s and made the journeys no faster, so pull requests leave it out
  and a push to `main` tests the page as it is released; a fault that only LTO brings out shows
  there. Not worth it: nextest (all 1,490 native tests run in 11 s, with it in 7 s, and the rest
  is compiling) and a cache of dependencies (170 s and more of each release build is the page
  itself). -- Accepted (2026-12-31).
- **PROC-15: targets and the rolls they ask for are in both views.** -- Naming whom one hits and
  rolling is what a table does anyway. The list is optional: without it a cast or an attack
  works as before. A roll that somebody owes also shows in the simple view, although a flow
  that asks must not start there, because another person waits for it. "Rolls" in the menu
  belongs to the browser, as the view does; the server rolls only what a browser asks for.
  It starts with asking for every number (`PROC-14`). Widens PROC-12 to attacks.
  -- Accepted (2026-12-30).
- **PROC-14: a roll is asked for, and the app rolls only when a person chose that.** -- People
  bring dice to the table and want to use them. Every form that needs a roll therefore has a
  box for the number and a button that rolls instead; a setting can press that button for
  those who want it. A click on a number of the sheet, or on "Roll" in the dice box, is that
  choice. A march, a hit die, initiative and the save for concentration ask as well; the
  setting covers them, the last two for the DM's creatures. Nothing new may roll by itself.
  -- Accepted (2026-12-30).
- **PROC-13: a tracker can count from the sheet, and slots stay with the class table.** --
  The maximum of a tracker is a number, or an ability modifier, the proficiency bonus, the
  character level or the level in a class, times a number plus a number. That covers Bardic
  Inspiration, Lay on Hands and Divine Sense without a formula language to learn. An ability
  gives at least one use, as the book says for nearly every such feature; the form writes
  that into the formula. It stores the `Formula` that the engine already refills (ENG-85), so
  a new score or level needs no visit to the tracker. A formula that the form cannot show in
  full stays as it is, and only its recharge can be edited. The form is under "Resources" and
  not with the spells, where only casters would find it. -- Accepted (2026-12-28).
- **PROC-12: casting a spell is in the simple view too.** -- On paper it is one act:
  the player crosses out a slot, looks for the diamond and writes down what they
  concentrate on. The app does that bookkeeping in two presses, and players who never
  switch views need it most. Ticking a slot by hand stays, for whoever plays like on paper.
  Brings back slotless cantrips from PROC-8, because a cantrip can take concentration or a
  material and belongs in the log. Refines PROC-10. -- Accepted (2026-12-28).
- **PROC-11: the guided forms are in the simple view too.** -- Making a character and
  leveling up is bookkeeping, which PROC-10 puts in the expanded view. But new players
  profit from it most, and they are the ones who never switch. Both forms start with a
  press on a button and never ask by themselves, so the simple view stays as calm as it
  was. Also for the DM, so that there is one rule. Refines PROC-10 and replaces the last part
  of ARCH-45. -- Accepted (2026-12-28).
- **PROC-10: the paper sheet decides between the simple and the expanded view.** --
  If it is on a paper sheet, it is in the simple view; if the app does bookkeeping for
  the person, it is in the expanded view. Spell slots, hit dice and death saves move to
  the simple view as boxes to tick, because the printed sheet has them; overrides,
  warnings, custom resources, timed statuses, concentration and the clock stay in the
  expanded one. The sheet should convert to and from the printed form one day, so every
  box of that form gets its own field instead of sharing the notes. The rule is in
  `AGENTS.md` and a browser journey checks it. -- Accepted (2026-12-26).
- **ENG-70: trackers follow the class lines, and are stored on first use.** --
  The sheet draws slots and hit dice from the class table; a resource is stored when the
  first box is spent. Storing them when a class is written would have needed a rule for
  every way a class line changes, and a sheet that never spends a slot would carry
  them. A stored maximum is a constant, so changing the class lines moves it, unless the
  person set another number. -- Accepted (2026-12-26).
- **ENG-71: a hidden initiative entry leaves no gap in what players see (schema `1.4`).** --
  Dropping only the name would still announce an ambush: the turn marker would point at
  nobody and the round would tick early. So the view keeps the turn on the last visible
  entry. The browser sends the initiative roll of a hidden creature to the DM only.
  The clock is shared and still moves when the round wraps; delaying it for players
  would show wrong status times. -- Accepted (2026-12-26).
- **ENG-73: a class line can carry its own hit die and slot progression (schema `1.5`).**
  -- A homebrew class works without a pack, and an Eldritch Knight is a fighter with a
  third of the slots. A stored value wins over the class, and an empty one means "from
  the class", so a corrected class entry still reaches every sheet. The form offers
  matching classes while typing but never requires one: a known name counts either way.
  -- Accepted (2026-12-26).
- **ENG-75: an inventory entry can hide what it is from players (schema `1.7`).** --
  The entry keeps the real item and a look (name and text). Every view but the DM's gets
  the look as a plain item, so the browser has nothing to leak and no mark to notice. The
  rules label with the look for everyone, because rolls land in a shared feed, and drop
  the modifier notes of such an item. Setting a look and `IdentifyItem` are for the DM.
  Trading keeps the look. An older client's edits only touch quantity, state, attunement
  and notes, so they cannot overwrite the hidden item. -- Accepted (2026-12-26).
- **ARCH-42: the browser shows one screen at a time, each with an address.** -- Every pane
  at once made each of them small, and rare controls took the same room as constant ones.
  Home, Reference, Papers and Log are now full screens; dice, the clock and "New..." open on
  top. The state decides what shows and the address follows it, so Back, reload and a second
  tab work without a router dependency. An open sheet still sits beside the DM's overview:
  comparing it with the battle is the one case where two things are needed at once. Notes
  and text handouts are one "Page" form, because they differ only in looks. Rests are
  hidden from players, who experience them as the DM saying so; the engine still accepts
  a player's rest. -- Accepted (2026-12-26).
- **ARCH-44: text kept in other documents is linked or attached, not converted.** --
  Backstories and notes often live in a PDF or an online document, in formats that
  cannot be foreseen. A bare web address in any written text is a link (`file:` is not:
  browsers refuse to open it from a page), and any file can be attached to a document.
  Pictures and Markdown show in place, a PDF opens in its own tab, the rest downloads.
  -- Accepted (2026-12-27).
- **ARCH-43: a sheet is written on in play, and Edit keeps its layout.** --
  Read-only numbers sat in the same pale boxes as real fields, and the edit form was a
  separate web form above the sheet. Now a box means it can be changed. What moves during
  a session is written in place; names, scores, classes and story stay behind Edit, so a
  stray press cannot change them. `EditStatblock` gained `hp_current` and `hp_temp`,
  which overwrite without counting as damage or healing: a correction must not trigger a
  concentration save. Race and background link to the reference as classes do.
  -- Accepted (2026-12-27).
- **ENG-89: an update from a file compares three versions, and an open question keeps the
  campaign's side.** -- With the last shared version most differences have one obvious
  answer, and only a real contradiction reaches the player. The preview and the command
  share one function and the same choices, as for a level-up (ENG-83), so the screen cannot
  promise something else. The plan names parts and holds both sides as an export shows them,
  because a merged sheet would give away an unidentified item.
  Two different levels are one question, because hit points of one and spells of the other
  make no character. Both sides may add the same spell under different ids, so entries are
  also recognized by reference or name. Implements RFC-0006 section 4. -- Accepted
  (2026-12-28).
- **ENG-88: a character from a file is cleaned both ways and added as it is.** -- An export
  is what the player knows, whoever asks for it, so a file cannot give away an
  unidentified item. Times of the campaign clock mean nothing elsewhere, so effects that
  end at one stay behind; the export names them, with the files and companions. The same
  cleaning runs again on the way in, because a file can say anything. `ImportCharacter`
  is a command of its own: `CreateEntity` fills in class features where a sheet lists none,
  and would bring back what a player had removed. If the id is taken, the character becomes
  a copy that names its origin. Until updates can be merged, an import never changes a
  character that is there (RFC-0006). Refines ENG-81. -- Accepted (2026-12-28).
- **ENG-81: an imported sheet is a draft, read by the server.** --
  Players shorten and rearrange a sheet each in their own way, so the reader fills what it
  can and lists the rest instead of guessing. The server reads it because the content and
  the rules are there; it stores nothing, and the client sends the draft back as a normal
  `CreateEntity`, so there is one way to create a character. Only the official 2014 form
  is read: its fields have names, while any other layout would need its own mapping.
  `lopdf` reads the PDF; it is pure Rust, limits nesting and unpacking, and runs on the
  blocking pool where a fault cannot reach the actor. -- Accepted (2026-12-27).
- **ARCH-45: the level-up is one form above the sheet, prefilled and never blocking.** --
  A wizard with pages hides that Constitution changes the hit points and that a subclass
  changes the features; one form shows all of it, and most levels need one press. It asks
  only for what the level gives: a list of extras that a table may add to any level was
  tried and dropped, because editing the sheet does that. Points and a feat exclude each
  other in the form, although some feats bring one point; the engine takes both. Cantrips
  and spells are separate counts. Another class can always be picked and names the scores
  it asks for: rules are warnings here and never a reason to refuse, because the table
  decides. The form is only in the expanded view, because the app does the bookkeeping; in
  the simple view Edit does the same by hand, as on paper (both views since `PROC-11`). A
  choice that was left open is not listed on the sheet afterwards; "Check this sheet"
  finds it. -- Accepted (2026-12-27).
- **ENG-87: a new character is calculated by the server and created with the normal command.** --
  The choices for race, class, background and equipment depend on each other: a skill can
  come from two sides, and the race adds to scores that the hit points need. One function
  makes the sheet and says what is open; the first level is the level-up itself, so there
  is one rule for each. The client sends the finished sheet back as `CreateEntity`, as it
  does with a PDF sheet (ENG-81), so there is still one way to create a character. Choices
  left over from another race are ignored rather than refused, because switching back and
  forth is how people choose. Packs are written out, since a sheet lists rope and not a
  pack. The cantrips of a race stand in their own spell block, so that they neither use up
  those of the class nor look foreign to it. Every race with every class, all choices made,
  raises no question in the check; a scenario plays all 108. -- Accepted (2026-12-27).
- **ENG-83: a level-up is one command, and its preview is the same calculation.** --
  Editing the class level already moved features and trackers, but hit points, scores and
  choices were separate edits, each with a chance to forget one. One command adds all of
  it as one revision. The preview takes the same choices and returns the difference, so a
  client calculates nothing and shows what will happen. Following ENG-80, open choices,
  unmet multiclassing scores and kept overrides are named and do not stop the level: a
  table may play it differently, or decide next week. The client sends what the die shows
  and not the hit points, because the rest depends on the other choices. A character that
  makes every choice the plan asks for, from level 1 to 20 in any class, raises no question
  in the check; a scenario plays that for all twelve. -- Accepted (2026-12-27).
- **CONTENT-21: a subclass says what each level brings, and a class what multiclassing takes.** --
  A level-up has to offer both, and a sheet should list subclass features as it lists class
  features (ENG-79). The converter reads the level from the text under each heading, because
  the source has no table for subclasses, and the multiclassing tables from the rule of that
  name. The source calls the only paladin oath "Oaths"; it is imported as Oath of Devotion,
  and the old id is an alias. -- Accepted (2026-12-27).
- **ENG-85: a calculated maximum refills, clamps and starts like a written one.** -- The rules
  already evaluated it for the sheet, so a rest that skipped it with a warning contradicted
  the number on the page. Commands derive the sheet only when it has such a resource, so
  the usual rest costs nothing more. -- Accepted (2026-12-27).
- **ENG-86: a choice is found by its name among the features.** --
  The check asks for a missing subclass, fighting style or expertise and for spells of
  another class, all from CONTENT-23. A field for each chosen option would need a new
  schema and a second place to keep in step with what players write, so an option counts
  wherever the features name it, also one from another book. A species or feat can give a
  spell of another class; that is one line naming the spells, not one for each. The rule
  lives in `rules::choices`, so that a level-up asks for what the check would miss.
  -- Accepted (2026-12-27).
- **CONTENT-35: a pack says what sort of book it is, and the list of packs is browsed by it.** --
  Somebody who converts their shelf has a hundred packs, and a list of a hundred boxes is of no
  use. A pack can state its kind (core, supplement, setting, adventure, homebrew), the edition,
  the date and who made it, all optional, since most files do not say it. A pack written by hand
  has them in `pack.toml`; the converter writes `about.json` beside the index, so the format of
  the index stays as it is and older programs read the pack. For the books the program can build
  they are in the program, so a book that is built already needs nothing. Nothing is guessed from
  a title: a pack that says nothing is found by name and comes last when sorting. The one
  conclusion is that a file older than the rules of 2024 is for those of 2014. The browser gets
  all packs at once and filters them with the same code as the reference (`picks.rs`). Whatever
  the filters leave can be switched on or off with one press. -- Accepted (2026-12-31).
- **CONTENT-34: what entries are filtered by is read when they are listed, not stored.** --
  "Spells that do damage in an area, by level" needs facts that no snapshot has as fields: the
  area is in the text, the rarity of an item and the type of a creature in the record of the
  source. `content::facts` reads them from both, so a book that somebody built last month works
  without being built again, and a better reader helps every book at once. The list is made
  once for each set of packs; for 5,600 entries of nine books that took 0.3 s in a debug build.
  The browser gets a whole kind with its facts and filters it there, so the server knows
  nothing of filters and every choice can show how many entries it leaves. Agents are the
  exception: `search_ref` takes the same filters and applies them on the server
  (`mcp/tools/reference/filters.rs`), because a model pays for every entry it reads. An area
  is a guess about a text: a spell that names "the area" without a size counts as one of
  unknown shape, and nothing that is played depends on it. -- Accepted (2026-12-31).
- **CONTENT-33: pasted text becomes a file of a pack, and a person corrects it.** --
  Much of what a table plays with is in a book and in no open source, and the DM types it off
  anyway. `import::draft` does the tedious part: it reads the layouts of a book page and of a
  web page into the format of `packs.md`. The draft is that file itself and not a form with
  fields, so there is one format to learn, everything a pack can say can be written, and the
  same view changes an entry later. It guesses and does not refuse: a fact it does not find is a
  commented example. Saving is strict instead, because an entry that does not load would be
  missing without a word; it answers with the reason, and never writes over another entry.
  Only packs that are written by hand take entries, since a built one is replaced as a whole.
  A pasted copy of the free rules, 1,300 texts in two layouts, was compared with the built one:
  every draft loads, and all levels, scores, armour classes and hit points are right.
  -- Accepted (2026-12-29).
- **CONTENT-32: homebrew in the format of 5etools is converted, and never fetched.** --
  Most homebrew that can be had as data is in this format, so one converter opens all of it.
  Its files say who wrote them but not what is allowed, and the collection they come from has
  no licence. So there is no recipe and no address in the program: the user names the files,
  the pack carries the authors and "not stated" as its licence, and the notice says to keep it
  to the own table. The namespace is `brew.<name>`, which cannot collide with a built book and
  is not `pack.*`, whose text keeps its line breaks. Files given together are one pack, since
  copies and class features refer to each other across files. A copy of something that is in
  none of them is left out and named, because half an entry looks complete. Files named with
  `--using` are only there for such copies and references (2026-12-31); the notice of the pack
  names the books that something was copied from. No reader for PDF
  books: the few that may be read that way are not worth guessing at columns.
  -- Accepted (2026-12-29).
- **CONTENT-31: the free rules are built and not committed.** --
  The licence allows a copy in the repository, but 5 MB of generated records do not belong in
  its history, and the recipe with its checksums says the same in a few lines. `just content`
  builds them into the checkout byte for byte as before; tests, CI (with a cache) and the
  container image do the same. A server without them starts, and says which command brings
  them; it downloads nothing by itself. The price: the first build of a checkout needs the
  network, and Open5e has to stay reachable for whoever has no copy. Older commits still
  contain the files. Amends `CONTENT-1`, `CONTENT-9` and `CONTENT-18`.
  -- Accepted (2026-12-29).
- **CONTENT-30: the DM chooses the packs of a campaign while the server runs.** --
  With nine open books beside the rules, a search answers from books nobody plays with. The
  choice belongs to the campaign, so it lies beside it in `<campaign file>.packs.json` and not
  in the shared data root; it names what is off, so a new pack is on without a question, and
  the folders of packs that lie elsewhere. The campaign document stays free of paths on one
  machine. `compose` puts a source in front of the engine that is exchanged as a whole, which
  replaces "immutable per process": each read sees one state, and every client is told to load
  everything again. Sheets keep what was copied from a pack; a link into one that is off leads
  nowhere until it is on again. A path is read on the server and only for the DM. It is
  bookkeeping, so the menu entry is in the expanded view. Not done: downloading from the
  browser, because it would let a web page fill the disk of the host. -- Accepted (2026-12-29).
- **CONTENT-29: `localtt packs` builds packs from pinned sources on the machine of the user.** --
  More open books exist than a repository of ours should copy, and the Open Game License asks
  for its text and notices with every copy. So the program brings recipes and not content: an
  address and a SHA-256 for each file, the licence, the pages that show it, and the names the
  licence does not cover. The records of all books are renamed into the form of the pinned
  rules dataset, so one mapping reads all of them. What nobody could confirm to be open is left
  out ([`content-sources.md`](content-sources.md)). The adapter gets a `Fetch` port and stays
  without a network client; the server brings `ureq`, which is small and blocking, and links
  the converter for it (amends `ARCH-39`). Not done: a build while the server runs, since
  sources are read at its start. -- Accepted (2026-12-29).
- **CONTENT-28: item variants and the missing chapters come from the later revision too.** --
  The pinned dataset has one `Belt of Giant Strength` and one `Weapon, +1, +2, or +3`, and 21
  chapters of the rules are not in it, combat among them. The revision that has the gear
  has them all, so they are read from there and everything else stays as it was. A variant
  that names its weapon or armor gets the properties of that one, with the bonus its name or
  text says, so a `Longsword (+1)` rolls at once. All are in the group `magic item`, so none
  is offered as starting equipment. The groups keep their entries, because sheets may link
  to them. The chapters come from `RuleSet.json`, not from `Section.json`, whose text has
  lost spaces between words. -- Accepted (2026-12-29).
- **CONTENT-27: what a spell rolls is read from its text.** -- Attack, saves, damage, healing
  and what a higher slot adds. A later revision of the source has fields for some of it, but
  they leave out the ability modifier and every roll but the first; they served as a check,
  and the only spell they contradict is one they have wrong (Inflict Wounds). What does not
  read clearly has no number, such as the choice in Flame Strike, and the text about higher
  slots is kept beside it. Five spells whose dice are for a mishap have none, and the number
  of darts, rays and beams is a table of three spells. -- Accepted (2026-12-28).
- **CONTENT-26: a spell knows its components, and what a material costs is read from its text.** --
  Casting has to tell a pinch of sulfur, which any focus replaces, from a diamond worth
  300 gp. Only a price or being used up makes that difference, and both stand in the
  sentence about the material. The source has fields for them in a later revision, but they
  are wrong or missing in 16 spells, Revivify among them, so the converter reads the text.
  A spell from another source can leave the components out; then nobody claims to know
  them. -- Accepted (2026-12-28).
- **CONTENT-25: races, backgrounds and classes say what a new character starts with.** --
  All of it stood only in sentences. The converter reads ability scores, traits,
  proficiencies, languages, cantrips, hit points for each level and starting equipment into
  fields; what has no field stays a trait with its text. A subrace names its race instead of
  repeating it. Whatever a person decides is kept as a choice, with a count and names or a
  group. Packs can say all of this, and hold feats as text, because the SRD has one
  background and one feat and a table will want its own. Suggested personality traits and the
  like are kept as lists. -- Accepted (2026-12-27).
- **CONTENT-24: gear comes from a later revision of the source, and an item knows its group and contents.** --
  The pinned dataset has weapons and armor but no rope, no tools and no packs, so neither
  starting equipment nor a handout could link to them. A later revision lists them for the
  same document; its other records have another shape, so only the gear is read from it. The
  rules ask for "any simple weapon" or "a holy symbol": the group is kept with the entry, and
  whoever needs the items of a group asks the loaded sources, so that a homebrew weapon is
  among them. What is in a pack stands with the pack. Neither is on a sheet, so both are
  beside the item and not in it. -- Accepted (2026-12-27).
- **CONTENT-23: a class says what it lets a player choose, and a spell who can learn it.** --
  Fighting styles, invocations and the like stood only in the text, so a level-up could not
  ask for them and a check could not miss them. The converter reads the options from the
  text; how many there are is a table in the code, because the sentences that say it have
  no common shape. The source names a class for a spell also when only one of its
  subclasses gets it, so those are taken out again. Spells that a subclass has always
  prepared are listed with it. A client gets all spells in one list, about 319, and
  sorts and filters them itself. -- Accepted (2026-12-27).
- **CONTENT-22: a monster brings its attacks as written lines.** --
  The converter reads name, bonus and every part of the damage from the text of each action,
  since the fields of the source leave out damage types and further dice, and some bonuses
  are wrong. A creature made from the reference gets them as the attack lines that a person
  would write; nothing links them back. Damage with several parts rolls as one sum, and
  resistance to one of them stays with the DM. What follows a hit is in the notes, as text.
  -- Accepted (2026-12-27).
- **ENG-84: weapon proficiency is read from the text on the sheet (schema `1.10`).** --
  Weapons say whether they are simple or martial, and the box "weapon proficiencies" says
  who can use them, as on paper; no second list to keep. Only a clear answer drops the
  bonus: an empty box, homebrew names and phrases that nobody can parse count as proficient
  and say so. -- Accepted (2026-12-27).
- **ENG-82: the character exists at once, and one list stays on top of its sheet.** --
  What the reader missed is written in by hand, on the sheet, so the list belongs above
  the sheet and not in a preview before it. It holds the unread boxes and the differences;
  the calculated number counts, and a button turns the written one into an override or a
  tracker with a fixed maximum. It is part of the simple view, because it is how paper
  gets into the app. The list is kept by the browser until it is dismissed or the page
  reloads; the PDF stays attached to the character. -- Accepted (2026-12-27).
- **ENG-80: a check asks, it does not correct.** --
  Feats, items and a DM's word break the rules on purpose, so a finding names both
  numbers and changes nothing. Totals that species, feats and subclasses add to have
  room before they are reported: a check that nags about a correct sheet is ignored soon.
  What cannot be judged is left out, and the reader is told which class has no data. An
  override counts as deliberate. The check runs on demand, not with every read, because
  it is a look at the sheet and not part of play. -- Accepted (2026-12-27).
- **ENG-79: class features follow the class lines.** --
  A class entry says what each level brings, so a new sheet starts with its features and a
  new level adds its own. An entry on the sheet refers to the class and has no text of its
  own; the browser shows the part of the class description under the feature's name. That
  keeps sheets small and picks up corrections in a pack. Choices are left to the person:
  subclass features and ability score increases stay in the data for a later level-up
  screen. Saves are filled only on a new sheet, because a class changed later may be a
  second one, which grants none. The converter reads all of this from the Open5e class
  table and corrects the bard, whose columns for cantrips and spells are swapped there.
  Amends CONTENT-17. -- Accepted (2026-12-27).
- **ENG-78: a file belongs to one document and has its access (schema `1.9`).** --
  A shared library of files would need its own sharing rules, and a DM would have to
  remember them. Whoever reads the document's notes opens its files; whoever writes the
  document adds and removes them. Knowing a file's id must not be enough to read it, so
  no client command can name one that the document does not already have.
  -- Accepted (2026-12-27).
- **ENG-77: a rest is time passing for the table.** --
  The DM lets eight hours pass and whoever slept recovers, so `Rest` moves the clock once
  and applies to everyone named, in one transition. Resting sheet by sheet would move the
  clock once per sheet, or leave it to the DM to keep in step. The browser ticks everyone
  who has hit points; the DM can change that, for a night watch or a dying friend.
  `ShortRest` and `LongRest` stay for one creature, as the TUI uses them. Refines
  PROC-9. -- Accepted (2026-12-26).
- **ENG-76: a handout can hold prepared treasure, and a weapon its own bonus (schema `1.8`).**
  -- `HandoutContent::Loot` holds what an inventory entry holds: a linked or written item,
  a quantity and a look. `Item` stays for older campaigns; new handouts use `Loot`. It is
  checked when created, so giving it cannot fail at the table. A shared handout opens the
  entry it links to, because the DM showed it on purpose; a shared sheet still does not. A
  modifier on `attack` counts for every attack and never for damage, so a +1 sword needs a
  bonus on the weapon itself. The browser makes a quick +1 item by copying the picked
  weapon, armor or shield; anything richer belongs in a pack. -- Accepted (2026-12-26).
- **ENG-74: a bonus can combine conditions with all, any and not (schema `1.6`).** --
  A ring worn and attuned needs both, and two modifiers cannot stand in for "or"
  because their bonuses would add up. A `Custom` condition stays unknown inside a
  combination and only warns when the other parts leave the answer open. The snapshot
  version stays at 2: no converter writes these. -- Accepted (2026-12-26).
- **ENG-72: a gift between players goes to a character the recipient owns, and the DM can
  make a player the owner.** -- Players cannot see each other's sheets, so they pick a
  player and the engine picks the character (`ENG-36`). A sheet the DM made and shared
  for editing is not that player's, and guessing among editable sheets could put a gift
  on the wrong one. The share panel therefore offers "Make owner" to the DM, who keeps
  full access and can take the sheet back. -- Accepted (2026-12-26).
- **DATA-15: schema `1.3` gives every box of the printed sheet its own field.** --
  Experience joins `Identity`, armor and weapon proficiencies join `Proficiencies`, and
  `Biography` holds the personality, appearance and story boxes. All are additive and
  default to empty, so older campaigns load without a migration. The biography shares
  the `Notes` view field: a viewer who may not read the notes may not read a backstory
  either, and existing field masks keep their meaning. -- Accepted (2026-12-26).
