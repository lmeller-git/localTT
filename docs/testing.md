# Browser testing

The browser client has these test layers:

| Layer | Command | What it covers |
|---|---|---|
| Native | `just web-test` | Pure command builders, formatting and join-link helpers; with the feature `builder` also the answers and the storage of the character builder. |
| WASM smoke | `just web-test` | Mounts the login shell in headless Firefox; covers the auth-stale classifier and credential-state reset. |
| WASM builder | `just web-test` | The client with the feature `builder`: makes a character without a server, and runs the rules and the PDF code (`web/tests/rules.rs`) in headless Firefox. |
| Browser E2E | `just e2e` | Real HTTP and WebSocket server, built Trunk assets, and a headless Firefox session through geckodriver. |
| Builder E2E | `just e2e` | The character builder as one HTML file, opened from disk: keeps, saves, copies and opens characters without a server, and fits a phone. |
| UI snapshots | `just ui-shot` | A representative browser journey captured at desktop and narrow viewports with a semantic report. |

Tests read the free rules, which `just content` builds; the recipes call it when needed.

`just test` runs the native and WASM layers. Browser tests are ignored by
default so `just test` stays free of Firefox and geckodriver requirements.

The protocol crate's golden and mapping tests need its `engine` feature (they
build engine values and convert them); `just test` runs `--all-features`, so
they run there, while a bare `cargo test -p localtt-protocol` runs only the
endpoint tests.

## Prerequisites

- Firefox and `geckodriver` on `PATH`; set `GECKODRIVER` to use a different
  binary.
- Trunk and the `wasm32-unknown-unknown` target, as described in
  [`web/README.md`](../web/README.md).

`just e2e` and `just ui-shot` rebuild `web/dist` before running; `just e2e` also rebuilds the
character builder in `web/dist-page`.

## Harness

`crates/localtt-integration/tests/browser_e2e.rs` is the E2E suite entry point.
`crates/localtt-integration/tests/ui_snapshots.rs` is the snapshot-loop entry
point. Both share `tests/support/server.rs`, which starts a real server
in-process on an ephemeral loopback port with:

- a temporary SQLite campaign opened through `compose::open_session`, the
  production composition with a fixture content source, a seeded die source and
  a fixed DM key;
- the `FixtureSource` (adapter `testing` feature) for reference data;
- a fixed-seed `ChaChaRng` passed through `SessionOptions::rng`, so dice are
  deterministic;
- `web/dist` from the repository, served through `--web-dir`.

`tests/support/browser.rs` starts geckodriver on a free port, opens headless
Firefox, logs in with the test token and exposes small wait, input, scroll and
screenshot helpers. `tests/support/journey.rs` owns one server and one browser
per test, captures a failure artifact and always tears both down in order.
`tests/support/flows.rs` holds the steps more than one journey repeats, such as
`Character` and `create_character`.

`TestServer::restart` reopens the same store and rebinds the same loopback port,
so the browser keeps its origin and token. Commands passed to it are applied
after the actor loads the campaign and before the listener binds again, which
means a reconnecting client can only learn them by resyncing.
`TestServer::stop` returns a `StoppedServer` that keeps the port, data and token;
`Journey::stop`/`resume` do the same for an outage, and `restart_with_token`
rotates the bearer token so the browser's stored credential is rejected. Each
server owns its token, so journeys that rotate it do not share state.

Every journey has a server, a campaign and a geckodriver of its own, so `just e2e` and CI run
four at a time (`PROC-16`). A journey may launch a second browser for a player while the DM
browser stays open. `just ui-shot` drives one scenario and stays at one.

## Journeys

`just e2e` runs forty journeys, each against its own fresh campaign:

| Test | Covers |
|---|---|
| `browser_login_create_and_save` | login, empty roster, character creation, campaign save, diagnostics panel, debug ring and a rejected roll |
| `browser_hp_temp_and_long_rest` | damage, temporary hit points absorbing damage first, healing, a torch used up and burning, a lowered maximum that says why and ends with the rest, a long rest moving the clock, taking a ration and restoring everyone but the fallen, the page light following the game time, two legs of travel counted as one day, a save typed for each hour past the eighth and the failed one exhausting, and a night without food counted |
| `browser_screens_follow_the_address` | an address for every screen, sheet and entry, a reload opening the same entry, Back returning to a sheet with half-typed text still in it, and the "New..." list |
| `browser_fits_a_phone_and_names_its_controls` | every screen, form and popover in a window 360 pixels wide, with everything unfolded: nothing scrolls sideways, every control has a name of its own beside its placeholder, and every id is unique and found by what points at it |
| `browser_handout_give` | an item prepared from a searched weapon, a magic bonus and a look, giving it to the only statblock, the recipient inventory, and the item listed under its holder and no longer to give |
| `browser_gives_items_and_coins` | the DM making a player the owner of a sheet, giving part of an item line and some coins to it, and that player taking the rest from a shared sheet in a second browser; then the party chest: one per party, the player putting a rope and coins in and taking the rope out again |
| `browser_picks_and_writes_a_class` | a typed class name counting on its own with its features and saves, a feature unfolding to its text, picking a class for its hit dice, slots and features in place of the old ones, and a homebrew class with both set by hand, in the simple view; checking the sheet finds the saves of the old class and names a class without data |
| `browser_hides_an_ambush` | a goblin hidden as it joins, a player in a second browser seeing neither its row, its name nor its turn, and both appearing without a reload once it is shown |
| `browser_talks_and_whispers` | the DM speaking under a typed name, the message showing on a player's sheet with a count on the tab and not again once read, a whisper that names nobody refused, one between two players that the DM finds only in the debug panel, one to the DM announced without its text, "Answer" going back to its author alone, and everything still there and read after a reload |
| `browser_splits_the_party` | a character splitting off, its player in a second browser reading that the group waits, a round of the party that does not move the scouts, the DM playing the scouts in a battle of their own, a meeting refused until the fight has caught up, both battles becoming one, and in between the battle panel counting the rounds until the others can join and offering the group whose round is next |
| `browser_initiative_queue` | adding a participant, starting the encounter without a clock tick, advancing through the first turn, wrapping into the next round, and clearing the order |
| `browser_dm_runs_a_battle` | a player with a paper sheet entered with a few numbers, typed initiative, two goblins from the reference rolled in, damage and healing from a row, one amount on several rows with half for a save, a maximum lowered for whoever failed it, a timed status running out after a round, the concentration save typed into its prompt, a player going from dying to stable and back, and a sheet opening beside the tracker with an attack from the reference that rolls |
| `browser_acts_from_the_overview` | damage and healing written on a card without opening its sheet, two selected characters damaged at once without a battle, both given a linked longsword from one search, and a pasted web address in a page becoming a link |
| `browser_shares_a_handout` | a letter shared with one player, readable in a second browser, copied into a note of their own, and gone once the DM withdraws it while the copy stays |
| `browser_keeps_an_item_unidentified` | a wand nobody has identified, used by its player in a second browser under its plain name until the DM reveals it |
| `browser_shows_formatted_text_and_pictures` | headings, tables, links and pictures of a reference entry and of a page |
| `browser_filters_and_sorts_the_rules` | every spell listed without a text, those that do damage in an area by level, the filters kept while another screen shows and cleared, a subclass naming its class and its pack in the list and in its head, and a text finding the best match first |
| `browser_attaches_files` | a picture, a Markdown file and a PDF added to a letter, the PDF opening in its own tab, the picture moving into the text once the text names it, and a player in a second browser seeing both but no way to change them, then losing one as the DM removes it |
| `browser_fills_a_character_from_a_pdf` | a player in the simple view: another PDF refused with a reason, a made-up sheet becoming an open character with its PDF attached, a box that was not understood listed with its text, a written initiative and slot count kept in place of the calculated ones, and the list staying while the sheet is edited until it is dismissed |
| `browser_saves_a_character_and_opens_it_again` | a player in the simple view saving a character as a PDF, the list naming the attached file it leaves out, the saved file carrying the character, and the same file added as a second character beside the first |
| `browser_updates_a_character_from_a_pdf` | a character changed in the campaign and in its PDF: what only the PDF changed is taken, the coins that both changed are asked about, the answer counts, and the old sheet stays among the files; the same file again offers nothing until everything is taken |
| `browser_levels_a_character_up` | a fighter taking level 4 with the average hit points filled in and a skipped subclass, a fighting style and two ability points listed as missing, all chosen with the hit points following Constitution, a style replaced by another after reading its text, a roll taken back; then a first wizard level whose Intelligence is too low, named but not refused, with cantrips and book spells counted apart, spells of other classes on request and one typed by hand; then a paladin without cantrips, whose style adds to that of the fighter |
| `browser_creates_a_character_step_by_step` | a hill dwarf cleric with every choice made: race and kind, a tool, subclass, skills, cantrips and prepared spells, fixed numbers changing places, languages, equipment with its open items and a pack, and an idea for a flaw, all of it on the finished sheet; then a half-elf bard with rolled scores, a background of the player's own and coins, created with choices still open |
| `browser_edits_and_deletes_documents` | unsaved note text surviving a switch to another document, a renamed and rewritten note, a changed AC and maximum on a sheet, then in the simple view: one box from every part of the sheet form (class line, identity with a linked race, a skill, languages, story), hit points, coins, exhaustion (the fourth level halving the maximum) and inspiration written on the sheet itself, checks and an attack rolled from the sheet, each with a visible result, a hit die healing by the number typed for it, hit dice spent and gained with a level, an attack and a feature written on it, deletion asking first, and clearing fallen monsters once they are out of the battle |
| `browser_simple_view_is_enough_to_play` | a new browser starting in the simple view, every paper-sheet box and the resistances on an open sheet, a portrait that is added, shown whole on the back and unmarked, a battle run in it without any expanded control, an initiative asked for and not rolled, a death save ticked, facts such as dying and a status still showing, switching both ways mid-battle, the remembered choice, and the forms for a level-up and a new character opening there |
| `browser_reconnects_and_resyncs` | a server restart on the same origin, a command applied while no client is subscribed, and the reconnect resyncing the sheet over REST |
| `browser_restart_keeps_the_campaign` | save, restart on the same data directory, page reload with the stored token, and the campaign, character and hit points intact |
| `browser_rejects_a_wrong_token` | an empty submission, a rejected token explained on the login form with no shell and nothing stored, then the correct token loading the campaign |
| `browser_expires_the_session` | a token rotated server-side, the next command rejected, the login form with the notice, the stored token cleared and the campaign intact after re-login |
| `browser_keeps_the_sheet_after_a_rejected_form` | a rejected character form showing a dismissible banner, the sheet staying usable, and a corrected retry clearing the error |
| `browser_recovers_from_an_outage` | a stopped server leaving the shell in place with a stream `reconnecting` status and a command error, then a resumed server restoring `live`, clearing the banner and keeping the sheet |
| `browser_roster_invite_and_revoke` | a DM-created seat and machine-local one-time link with its `--lan` warning, a typed seat name surviving a roster refresh, the DM row naming the DM key, the same-session confirmation prompt and fragment stripping, a second browser joining with the link and seeing no admin controls, revocation signing that browser out, and a two-step removal |
| `browser_roster_keeps_the_displayed_invite` | seat creation and reissue blocked while another seat's one-time link is on screen, revoking one seat leaving another seat's link visible, and reissuing after dismissal minting a different link |
| `browser_roster_copy_falls_back_over_plain_http` | the server on a non-loopback origin, where `navigator.clipboard` is unavailable, showing no machine-local warning and the readonly copy fallback instead of throwing |
| `browser_spell_list` | grouped cantrips and leveled spells, spell-only search hiding the shield item, adding from a hit with its source line, the prepared toggle, add/edit/remove forms, slot boxes ticked in the simple view, a tracker set by hand, and one whose maximum follows the proficiency bonus and then a class level |
| `browser_casts_from_the_sheet` | a wizard in the simple view: a cantrip without a slot, the attack and damage rolled after the cast, the lowest and a higher slot, more dice for the higher one, a missing diamond named and cast anyway, the diamond used up, a shield that is not covered giving disadvantage and standing in the way, and full hands |
| `browser_casts_at_targets` | two browsers in the simple view: a player casting at two goblins, the DM typing both saves and the player the damage, a resistance that the DM ticks, one press applying it; an attack roll, the DM's verdict and the damage for the same target, a poison save added as a further step for whoever was hit, taking an effect back, the goblins' saves rolling by themselves only after "Rolls" was changed, and a goblin attacking from its sheet with a magical blade and poison, of which the sheet of its target resists only the poison, and a march of nine hours that asks the player for a save on their own screen |
| `browser_item_search_and_attack` | item-only search hiding a spell, linking and equipping a longsword with its attack and versatile damage, opened from the inventory row, changing it to carried dropping the attack, and a linked gear item adding no attack line, a critical hit doubling the dice of the next damage roll, weapon proficiencies that do not cover the longsword taking its bonus, and a shortbow that shoots an arrow with each roll to hit, down to none, half of which are collected |

Each journey asserts visible UI state, not the wire format, and ends by checking
that the shell reports no error. A failure writes its screenshot, page source
and URL under `target/ui/failure/` with the journey name.

`Browser::audit` runs `tests/support/audit.js` in the page and lists what sticks
out sideways or has no name. The phone journey calls it on every screen, and the
snapshot loop on every capture.

## UI snapshot loop

`just ui-shot` is the manual review loop for visual and responsive changes. It
runs one scenario against a fresh campaign:

1. capture the login screen at desktop and narrow widths;
2. log in, create a character and select it;
3. add three inventory items, including a linked longsword, roll dice and
   advance the clock from their popovers;
4. capture the populated desktop sheet;
5. capture the narrow layout from the top and again with the detail pane
   scrolled into view;
6. capture the attack panel and an unfolded class feature at desktop and narrow widths, and
   the check of the sheet;
7. follow a link into the reference, write a letter, prepare an unidentified magic item
   and capture each with the "New..." list, the papers and the log;
8. open the debug panel and capture the diagnostics snapshot on desktop;
9. add two quick players and capture the DM overview;
10. run a battle with four goblins and capture the tracker, the form that gives an item
   and the selection bar at narrow width, then the tracker with a sheet
   open beside it at desktop and narrow widths;
11. capture the battle in the candlelight theme.

The run clears and rewrites `target/ui/latest` (under the Cargo target
directory):

- `report.md` embeds each screenshot and the semantic UI state read beside it:
  campaign, clock, stream, busy/error flags, entity count, selected name, HP,
  temp HP, AC, inventory rows, attack rows, feed lines and reference hits.
- `manifest.json` is the same data in machine-readable form.
- `NN-label-viewport.png` are the screenshots.

The report records both the requested viewport and the CSS-pixel viewport
Firefox actually provided. Headless Firefox clamps the outer window width and
includes browser chrome in the height, so the narrow capture is currently
`500x844` rather than the requested `390x930`.

`tests/support/scenario.rs` owns viewport resizing, scrolling, screenshot
writing and report generation. Add journey steps and `Scenario::capture` calls
in `ui_snapshots.rs`; keep each capture label short and stable because it is
part of the artifact filename.

## Selectors and state

The browser UI exposes stable hooks for tests:

- `data-testid` on panels, forms, inputs, buttons, feed lines and inventory rows.
- `data-state="ready"` on the top bar once the campaign view has loaded.
- `data-screen` on the top bar: `home`, `reference`, `papers` or `log`.
- `data-view` on the top bar: `dm` or `play`, matching the `/dm` or `/play`
  address the client moves to after sign-in.
- `data-detail` on the top bar: `simple` or `expanded`; `detail-button` switches.
  `Browser::enter_campaign` turns the expanded view on, `enter_simple_campaign`
  does not.
- `theme-button` toggles `data-theme` on `<html>` between `daylight` and
  `candlelight`.
- `data-busy` on the top bar while a command or save is in flight.
- `data-error` on the top bar when the current error banner is populated.
- `data-ws-state` on the top bar with the projected stream status:
  `connecting`, `live`, `reconnecting`, or `stream offline: ...` when the
  WebSocket constructor fails.
- `login`, `token-input`, `connect-button` and `login-error` on the login form;
  `error` and `error-dismiss` on the shell's error banner.
- `data-entity-id`, `data-writable` and `data-entry-id` on rendered rows and
  detail views.
- `roster-button`, `roster-panel` (with `data-roster-revision`), `roster-row`
  (with `data-role` and `data-player-id`), `roster-name`, `roster-create`,
  `roster-refresh`, `roster-list`, `roster-empty`, `invite-link`, `invite-url`,
  `invite-state`, `invite-local-warning`, `copy-invite`, `copy-fallback`,
  `dismiss-invite`,
  `reissue-invite`, `revoke-invite`, `remove-seat` and `cancel-remove` on the DM
  roster panel; `join-prompt`, `join-use` and `join-dismiss` on a same-session
  invite confirmation.

When adding or renaming a control that a browser test drives, keep its
`data-testid` stable. Prefer asserting the visible outcome (entity name, HP,
status) over internal state.

Forms are not rebuilt by a command: the HP amount keeps its value, and the add
forms reset only after the server accepted them. Inventory, slot and spell rows
are rebuilt when their own entry changes, which folds their edit form away.

The test server enables `--diagnostics`, so the smoke opens the debug panel,
waits for the diagnostics snapshot and checks that the local ring records both a
save event and a rejected command. `data-testid='diagnostics-requests'` exposes
the actor request count; `data-testid='debug-entry'` carries
`data-level="info"` or `data-level="error"`.

## Request correlation and telemetry

`localtt` initialises `tracing-subscriber` from `RUST_LOG` and defaults to
`localtt_server=info`. API requests are logged with method, path, status and
latency, and every API response carries a generated `x-request-id` header. The
browser HTTP client attaches the id to status and decode errors, so a failure in
the debug ring can be matched to the server log line.

The WebSocket client reconnects after a drop and performs a full REST resync
before reading new events, so anything committed while it was offline is
reflected. A `lagged` stream event takes the same path. The debug ring records
`stream live`, `stream resynced` and `stream reconnecting`. A `401` or `429` on
any authenticated call, or a `revoked` stream event, ends the session: the stored
token is cleared, credential state is dropped and the notice appears on the
login form. Other failures keep the shell and set the dismissible banner.

`--diagnostics` gates `GET /api/v1/diagnostics`. The route stays authenticated
and returns 404 after auth when the flag is absent. Its `ActorStatsDto` reports
request/error/command/read/save counts, live subscribers and actor queue
depth/capacity; it never includes command payloads, tokens or filesystem paths.
The flag also opens `GET /api/v1/diagnostics/chat`, which has every whisper (`ENG-109`),
and with `--mcp` also `GET /api/v1/diagnostics/tools`, the latest tool calls of agents.
Native router tests cover the gate, counters, request-id uniqueness and the
header on auth failures.

## Failure artifacts

On failure the E2E harness writes a screenshot, page source and URL to
`target/ui/failure/` under the Cargo target directory. CI uploads that directory
as the artifact `browser-failure-client` or `browser-failure-builder`.

A failed `just ui-shot` run writes the same `ui-snapshot.png`, `.html` and
`.url` files. If the scenario had started, `target/ui/latest/report.md` is still
written with the captures completed so far and a run-error section.

## Scope

The E2E journeys cover login, campaign load, character creation, campaign save,
hit points with temporary hit points and rests, item handouts, sharing with a second
browser signed in as a player, the initiative queue, the DM battle tracker, the spell list (grouped spells, source links, the prepared toggle,
add/edit/remove forms and slot trackers), item search and content links with
derived weapon attacks, reconnect resync, restart persistence,
wrong-token rejection, an expired session, a rejected form, an outage and
recovery, the diagnostics panel, the debug ring and a rejected command. The
snapshot scenario exercises inventory add, a linked equipped weapon and its
attack panel, dice, clock advance, the spell list and the debug panel on the
same observed path. Native core, engine and protocol
tests plus web unit tests cover spell-level grouping, labels and the add/edit
command builders. Contrast and keyboard-only use have no assertions.
