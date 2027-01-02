//! Browser journeys through the real HTTP/WS server and Trunk assets.
//!
//! These tests need Firefox and geckodriver, so they are ignored by the normal
//! `just test` gate. Run them with `just e2e`.

mod support;

use std::path::Path;

use anyhow::{Context, ensure};
use localtt_adapter::{character::CharacterFile, pdf::PdfFile};
use localtt_core::types::{EntityId, UnixTime};
use localtt_engine::{commands::Command, content::EmptyReference};
use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    transport::{
        StreamableHttpClientTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use support::{
    browser::Browser,
    flows::{self, Character},
    journey::Journey,
};
use uuid::Uuid;

/// The WebDriver code of the Enter key.
const ENTER: char = '\u{E007}';

/// A picture 160 pixels wide.
const PICTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/examples/pack.home/items/ring-of-protection.png"
);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_login_create_and_save() {
    let mut journey = Journey::start("browser-smoke", "Browser E2E")
        .await
        .expect("the browser-test server and browser start");
    let outcome = session_smoke(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_hp_temp_and_long_rest() {
    let mut journey = Journey::start("browser-hp-rest", "Browser HP")
        .await
        .expect("the browser-test server and browser start");
    let outcome = hp_temp_and_rest(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_screens_follow_the_address() {
    let mut journey = Journey::start("browser-screens", "Browser Screens")
        .await
        .expect("the browser-test server and browser start");
    let outcome = screens(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_fits_a_phone_and_names_its_controls() {
    let mut journey = Journey::start_phone("browser-phone", "Browser Phone")
        .await
        .expect("the browser-test server and browser start");
    let outcome = phone(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_handout_give() {
    let mut journey = Journey::start("browser-handout", "Browser Handout")
        .await
        .expect("the browser-test server and browser start");
    let outcome = handout_give(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_shares_a_handout() {
    let mut journey = Journey::start("browser-sharing", "Browser Sharing")
        .await
        .expect("the browser-test server and browser start");
    let outcome = handout_sharing(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_gives_items_and_coins() {
    let mut journey = Journey::start("browser-giving", "Browser Giving")
        .await
        .expect("the browser-test server and browser start");
    let outcome = giving(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_keeps_an_item_unidentified() {
    let mut journey = Journey::start("browser-unidentified", "Browser Unidentified")
        .await
        .expect("the browser-test server and browser start");
    let outcome = unidentified(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_shows_formatted_text_and_pictures() {
    let mut journey = Journey::start_with_pack("browser-text", "Browser Text")
        .await
        .expect("the browser-test server and browser start");
    let outcome = formatted_text(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_chooses_the_packs() {
    let mut journey = Journey::start_with_pack("browser-packs", "Browser Packs")
        .await
        .expect("the browser-test server and browser start");
    let outcome = chooses_packs(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_filters_and_sorts_the_rules() {
    let mut journey = Journey::start_with_pack("browser-rules", "Browser Rules")
        .await
        .expect("the browser-test server and browser start");
    let outcome = filters_rules(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_writes_an_entry_for_a_pack() {
    let mut journey = Journey::start_with_pack("browser-entry", "Browser Entry")
        .await
        .expect("the browser-test server and browser start");
    let outcome = writes_entries(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_picks_and_writes_a_class() {
    let mut journey = Journey::start("browser-class", "Browser Class")
        .await
        .expect("the browser-test server and browser start");
    let outcome = classes(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_hides_an_ambush() {
    let mut journey = Journey::start("browser-ambush", "Browser Ambush")
        .await
        .expect("the browser-test server and browser start");
    let outcome = ambush(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_talks_and_whispers() {
    let mut journey = Journey::start("browser-talk", "Browser Talk")
        .await
        .expect("the browser-test server and browser start");
    let outcome = talk(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_talks_with_an_agent() {
    let mut journey = Journey::start("browser-agent", "Browser Agent")
        .await
        .expect("the agent journey starts");
    let outcome = talk_with_an_agent(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_splits_the_party() {
    let mut journey = Journey::start("browser-split", "Browser Split")
        .await
        .expect("the browser-test server and browser start");
    let outcome = split_party(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_initiative_queue() {
    let mut journey = Journey::start("browser-initiative", "Browser Initiative")
        .await
        .expect("the browser-test server and browser start");
    let outcome = initiative_queue(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_dm_runs_a_battle() {
    let mut journey = Journey::start("browser-battle", "Browser Battle")
        .await
        .expect("the browser-test server and browser start");
    let outcome = dm_battle(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_acts_from_the_overview() {
    let mut journey = Journey::start("browser-overview", "Browser Overview")
        .await
        .expect("the browser-test server and browser start");
    let outcome = overview_actions(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_attaches_files() {
    let mut journey = Journey::start("browser-files", "Browser Files")
        .await
        .expect("the browser-test server and browser start");
    let outcome = attached_files(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_fills_a_character_from_a_pdf() {
    let mut journey = Journey::start("browser-import", "Browser Import")
        .await
        .expect("the browser-test server and browser start");
    let outcome = filled_from_pdf(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_saves_a_character_and_opens_it_again() {
    let mut journey = Journey::start("browser-export", "Browser Export")
        .await
        .expect("the browser-test server and browser start");
    let outcome = saved_as_pdf(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_updates_a_character_from_a_pdf() {
    let mut journey = Journey::start("browser-update", "Browser Update")
        .await
        .expect("the browser-test server and browser start");
    let outcome = updated_from_pdf(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_edits_and_deletes_documents() {
    let mut journey = Journey::start("browser-editing", "Browser Editing")
        .await
        .expect("the browser-test server and browser start");
    let outcome = document_editing(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_levels_a_character_up() {
    let mut journey = Journey::start_with_pack("browser-level-up", "Browser Level Up")
        .await
        .expect("the browser-test server and browser start");
    let outcome = level_up(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_creates_a_character_step_by_step() {
    let mut journey =
        Journey::start_with_pack("browser-create-character", "Browser Create Character")
            .await
            .expect("the browser-test server and browser start");
    let outcome = create_step_by_step(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_counts_what_a_turn_costs() {
    let mut journey = Journey::start("browser-turns", "Browser Turns")
        .await
        .expect("the browser-test server and browser start");
    let outcome = count_a_turn(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_applies_a_hit_without_asking() {
    let mut journey = Journey::start("browser-automatic", "Browser Automatic")
        .await
        .expect("the browser-test server and browser start");
    let outcome = hit_by_itself(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_simple_view_is_enough_to_play() {
    let mut journey = Journey::start("browser-simple", "Browser Simple")
        .await
        .expect("the browser-test server and browser start");
    let outcome = simple_view(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_builds_characters_from_a_file() {
    let page = builder_page().expect("the page is built");
    let folder = tempfile::tempdir().expect("a folder for downloads");
    let browser = Browser::launch_saving_to(&page, folder.path())
        .await
        .expect("the browser starts");
    let outcome = builder(&browser, folder.path()).await;
    finish_alone(browser, "browser-builder", outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_builder_fits_a_phone() {
    let page = builder_page().expect("the page is built");
    let browser = Browser::launch_phone(&page)
        .await
        .expect("the browser starts");
    let outcome = builder_on_a_phone(&browser).await;
    finish_alone(browser, "browser-builder-phone", outcome).await;
}

/// Ends a journey that has no server.
async fn finish_alone(mut browser: Browser, name: &str, outcome: anyhow::Result<()>) {
    if outcome.is_err() {
        browser.capture_failure(name).await;
    }
    let shutdown = browser.shutdown().await;
    outcome.expect("the journey succeeds");
    shutdown.expect("the browser stops");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_reconnects_and_resyncs() {
    let mut journey = Journey::start("browser-resync", "Browser Resync")
        .await
        .expect("the browser-test server and browser start");
    let outcome = reconnect_resync(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_restart_keeps_the_campaign() {
    let mut journey = Journey::start("browser-restart", "Browser Restart")
        .await
        .expect("the browser-test server and browser start");
    let outcome = restart_persistence(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_rejects_a_wrong_token() {
    let mut journey = Journey::start("browser-wrong-token", "Browser Token")
        .await
        .expect("the browser-test server and browser start");
    let outcome = wrong_token(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_expires_the_session() {
    let mut journey = Journey::start("browser-session-expired", "Browser Expired")
        .await
        .expect("the browser-test server and browser start");
    let outcome = session_expiry(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_keeps_the_sheet_after_a_rejected_form() {
    let mut journey = Journey::start("browser-rejected-form", "Browser Rejected")
        .await
        .expect("the browser-test server and browser start");
    let outcome = rejected_form(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_recovers_from_an_outage() {
    let mut journey = Journey::start("browser-outage", "Browser Outage")
        .await
        .expect("the browser-test server and browser start");
    let outcome = outage_recovery(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_roster_invite_and_revoke() {
    let mut journey = Journey::start("browser-roster", "Browser Roster")
        .await
        .expect("the browser-test server and browser start");
    let outcome = roster_invite_and_revoke(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_roster_keeps_the_displayed_invite() {
    let mut journey = Journey::start("browser-roster-invites", "Browser Roster Links")
        .await
        .expect("the browser-test server and browser start");
    let outcome = roster_invite_lifecycle(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_roster_copy_falls_back_over_plain_http() {
    let mut journey = Journey::start_lan("browser-roster-copy", "Browser Roster Copy")
        .await
        .expect("the LAN browser-test server and browser start");
    let outcome = roster_copy_fallback(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_spell_list() {
    let mut journey = Journey::start("browser-spell-list", "Browser Spells")
        .await
        .expect("the browser-test server and browser start");
    let outcome = spell_list(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_casts_from_the_sheet() {
    let mut journey = Journey::start("browser-cast", "Browser Cast")
        .await
        .expect("the browser-test server and browser start");
    let outcome = cast_from_the_sheet(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_casts_at_targets() {
    let mut journey = Journey::start("browser-targets", "Browser Targets")
        .await
        .expect("the browser-test server and browser start");
    let outcome = effects_on_targets(&mut journey).await;
    journey.finish(outcome).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just e2e`"]
async fn browser_item_search_and_attack() {
    let mut journey = Journey::start("browser-item-attack", "Browser Item Attack")
        .await
        .expect("the browser-test server and browser start");
    let outcome = item_attack(&mut journey).await;
    journey.finish(outcome).await;
}

async fn session_smoke(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser
        .enter_campaign_with_join_link(journey.server().base_url(), journey.server().token())
        .await?;

    browser
        .wait_attr("[data-testid='shell']", "data-view", "dm")
        .await
        .context("the DM gets the DM view")?;
    let address = browser.current_url().await?;
    ensure!(
        address.ends_with("/dm"),
        "the DM view has its own address, got {address:?}"
    );

    let campaign = browser.text("[data-testid='campaign-name']").await?;
    ensure!(
        campaign.trim() == "Browser E2E",
        "unexpected campaign name {campaign:?}"
    );
    let entities = browser.text("[data-testid='entities-panel']").await?;
    ensure!(
        entities.contains("Nobody is here yet."),
        "a fresh campaign should have no entities: {entities:?}"
    );

    flows::create_character(
        browser,
        &Character::new("Aria Test")
            .class("Wizard")
            .level(3)
            .max_hp(21)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;

    browser
        .click_menu("save-button")
        .await
        .context("the save button is available")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='status']", "saved")
        .await
        .context("the save status is visible")?;

    browser
        .click_menu("debug-button")
        .await
        .context("the debug panel opens")?;
    browser
        .wait_for("[data-testid='diagnostics']")
        .await
        .context("the diagnostics endpoint answers")?;
    browser
        .wait_text("[data-testid='debug-ring']", "campaign saved")
        .await
        .context("the debug ring records browser events")?;

    browser.click("[data-testid='dice-button']").await?;
    browser
        .fill("[data-testid='roll-expression']", "not-dice")
        .await?;
    browser
        .click("[data-testid='roll-button']")
        .await
        .context("an invalid roll is rejected")?;
    browser
        .wait_attr(
            "[data-testid='debug-entry'][data-level='error']",
            "data-level",
            "error",
        )
        .await
        .context("the debug ring records errors")?;
    Ok(())
}

/// Opens every screen on a phone and collects what does not fit or has no name.
async fn phone(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    let mut found = Vec::new();
    let mut check = async |place: &str| {
        // What is folded away counts too.
        browser
            .wait_js(
                "window.unfolded = [...document.querySelectorAll('details:not([open])')]; \
                 window.unfolded.forEach((fold) => { fold.open = true; }); return true;",
            )
            .await?;
        let problems = browser.audit().await?;
        browser
            .wait_js("window.unfolded.forEach((fold) => { fold.open = false; }); return true;")
            .await?;
        found.extend(
            problems
                .into_iter()
                .map(|problem| format!("{place}: {problem}")),
        );
        anyhow::Ok(())
    };
    browser.wait_for("[data-testid='token-input']").await?;
    check("login").await?;
    browser.enter_campaign(journey.server().token()).await?;
    check("empty overview").await?;
    browser.click_menu("menu-new-button").await?;
    check("the list of new things").await?;
    browser.click("[data-testid='popover-close']").await?;

    let hero = Character::new("Aria of the Very Long Name")
        .class("Wizard")
        .level(5)
        .max_hp(27)
        .abilities("8,14,14,18,12,10");
    flows::create_character(browser, &hero).await?;
    check("a sheet").await?;
    browser.click("[data-testid='edit-button']").await?;
    check("editing a sheet").await?;
    browser.click("[data-testid='edit-cancel']").await?;
    browser.show_detail("expanded").await?;
    browser.click("[data-testid='level-up-button']").await?;
    browser
        .wait_for("[data-testid='level-up-spell-list']")
        .await?;
    browser.wait_idle().await?;
    check("a new level").await?;
    browser.click("[data-testid='level-up-cancel']").await?;
    browser.click_menu("menu-packs-button").await?;
    browser.wait_for("[data-testid='pack']").await?;
    check("the books and packs").await?;
    browser.click("[data-testid='popover-close']").await?;
    browser.show_detail("simple").await?;
    check("a sheet in the simple view").await?;
    add_spell(browser, "Revivify").await?;
    browser.click("[data-testid='spell-cast']").await?;
    browser.wait_for("[data-testid='cast-material']").await?;
    check("casting a spell").await?;
    browser.click("[data-testid='cast-cancel']").await?;
    browser.show_detail("expanded").await?;
    browser.click("[data-testid='detail-close']").await?;

    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    flows::add_goblins_to_battle(browser, "2").await?;
    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    browser.click("[data-testid='initiative-advance']").await?;
    browser.wait_idle().await?;
    check("a battle").await?;
    browser.scroll_to("[data-testid='initiative-open']").await?;
    browser.click("[data-testid='initiative-open']").await?;
    browser.click_dom("[data-testid='aim']").await?;
    browser.click_dom("[data-testid='target']").await?;
    check("choosing whom to attack").await?;
    browser.click_dom("[data-testid='aim-send']").await?;
    browser.wait_count("[data-testid='aim-form']", 0).await?;
    // The sheet covers the overview here, so a line leads back to it.
    browser
        .click("[data-testid='effects-open']")
        .await
        .context("the page says that an attack waits")?;
    browser
        .wait_count("[data-testid='detail-panel']", 0)
        .await?;
    browser.click("[data-testid='effect-then']").await?;
    browser.click("[data-testid='effect-aim']").await?;
    check("an attack that waits").await?;
    browser.click("[data-testid='effect-withdraw']").await?;
    browser
        .wait_count("[data-testid='effects-panel']", 0)
        .await?;
    browser.wait_idle().await?;
    browser
        .scroll_to("[data-testid='initiative-select']")
        .await?;
    browser.click("[data-testid='initiative-select']").await?;
    check("a selection").await?;

    browser.click("[data-testid='clock']").await?;
    check("the clock").await?;
    browser.click("[data-testid='popover-close']").await?;
    browser.click("[data-testid='dice-button']").await?;
    check("the dice").await?;
    browser.click("[data-testid='popover-close']").await?;
    for screen in ["reference", "papers", "log", "talk"] {
        flows::show_screen(browser, screen).await?;
        check(screen).await?;
    }
    browser
        .select_value("[data-testid='talk-voice']", "name")
        .await?;
    browser
        .select_value("[data-testid='talk-to']", "some")
        .await?;
    browser
        .fill("[data-testid='talk-name']", &"N".repeat(60))
        .await?;
    check("a whisper").await?;
    browser
        .select_value("[data-testid='talk-to']", "table")
        .await?;
    browser
        .fill("[data-testid='talk-text-box']", &"A".repeat(120))
        .await?;
    browser.click("[data-testid='talk-send']").await?;
    browser.wait_for("[data-testid='talk-line']").await?;
    check("a message").await?;
    flows::create_page(browser, "Letter", "A".repeat(80).as_str(), true).await?;
    check("a page").await?;
    for form in ["new-character", "new-creature", "new-item", "new-entry"] {
        flows::open_new(browser, form).await?;
        check(form).await?;
        browser.click("[data-testid='popover-close']").await?;
    }
    flows::open_new(browser, "new-character").await?;
    browser.click("[data-testid='character-guided']").await?;
    for page in [
        "Race",
        "Class",
        "Scores",
        "Background",
        "Equipment",
        "Person",
    ] {
        guide_page(browser, page).await?;
        browser.wait_idle().await?;
        check(page).await?;
    }
    browser.click("[data-testid='popover-close']").await?;
    ensure!(found.is_empty(), "{}", found.join("\n"));
    Ok(())
}

async fn hp_temp_and_rest(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(
        browser,
        &Character::new("Aria HP")
            .class("Wizard")
            .level(3)
            .max_hp(21)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;

    browser.fill("[data-testid='hp-amount']", "8").await?;
    browser.click("[data-testid='damage-button']").await?;
    browser
        .wait_text("[data-testid='hp-value']", "13/21")
        .await
        .context("damage is applied to current hit points")?;

    browser.fill("[data-testid='hp-amount']", "5").await?;
    browser.click("[data-testid='temp-hp-button']").await?;
    browser
        .wait_text("[data-testid='temp-hp-value']", "5")
        .await
        .context("temporary hit points are set")?;
    browser
        .wait_text("[data-testid='hp-value']", "13/21")
        .await
        .context("temporary hit points do not change current hit points")?;

    browser.fill("[data-testid='hp-amount']", "8").await?;
    browser.click("[data-testid='damage-button']").await?;
    browser
        .wait_text("[data-testid='temp-hp-value']", "0")
        .await
        .context("damage is absorbed by temporary hit points first")?;
    browser
        .wait_text("[data-testid='hp-value']", "10/21")
        .await
        .context("only the damage above the temporary pool reaches hit points")?;

    // The amount field is part of the sheet, which remounts after every update.
    browser.fill("[data-testid='hp-amount']", "8").await?;
    browser.click("[data-testid='heal-button']").await?;
    browser
        .wait_text("[data-testid='hp-value']", "18/21")
        .await
        .context("healing raises current hit points")?;

    // A torch burns on the clock, and a night takes a ration.
    for (item, qty) in [("Torch", "1"), ("Rations", "2")] {
        browser
            .fill("[data-testid='inventory-item-name']", item)
            .await?;
        browser
            .fill("[data-testid='inventory-item-qty']", qty)
            .await?;
        browser
            .click("[data-testid='inventory-add-button']")
            .await?;
        browser
            .wait_text("[data-testid='inventory-section']", item)
            .await?;
        browser.wait_idle().await?;
    }
    browser.click("[data-testid='inventory-use']").await?;
    browser
        .wait_count("[data-testid='inventory-row']", 1)
        .await
        .context("the only torch is used up")?;
    browser
        .wait_text("[data-testid='statuses']", "Lit torch")
        .await
        .context("the torch burns as a status")?;
    browser.wait_idle().await?;

    // Something drains the maximum, and the hit points with it.
    browser.fill("[data-testid='hp-amount']", "6").await?;
    browser.click("[data-testid='lower-max-button']").await?;
    browser
        .wait_text("[data-testid='hp-value']", "15/15")
        .await
        .context("a lowered maximum takes the hit points with it")?;
    browser
        .wait_text(
            "[data-testid='hp-changed']",
            "Maximum 15 instead of 21: Max HP -6",
        )
        .await
        .context("the sheet says why")?;
    browser.wait_idle().await?;

    // A rest is time passing: whoever sleeps through it recovers, and someone
    // without hit points does not.
    flows::add_paper_player(browser, "Fallen", "10", "9", "10").await?;
    browser
        .click_text("[data-testid='entity-row']", "Fallen")
        .await?;
    browser
        .wait_text("[data-testid='entity-name']", "Fallen")
        .await?;
    browser.fill("[data-testid='hp-amount']", "9").await?;
    browser.click("[data-testid='damage-button']").await?;
    browser.wait_text("[data-testid='hp-value']", "0/9").await?;
    browser.wait_idle().await?;
    browser.click("[data-testid='clock']").await?;
    browser
        .wait_text("[data-testid='rest-who']", "1 of 2 take part")
        .await
        .context("the one who is down sits the rest out")?;
    browser
        .click("[data-testid='long-rest-button']")
        .await
        .context("the rest is offered with the clock")?;
    browser
        .wait_text("[data-testid='clock']", "08:00:00")
        .await
        .context("a long rest takes eight hours")?;
    browser
        .wait_text("[data-testid='hp-value']", "0/9")
        .await
        .context("a rest does not raise the fallen")?;
    browser
        .click_text("[data-testid='entity-row']", "Aria HP")
        .await?;
    browser
        .wait_text("[data-testid='hp-value']", "21/21")
        .await
        .context("a long rest restores hit points to the written maximum")?;
    browser
        .wait_count("[data-testid='hp-changed']", 0)
        .await
        .context("the rest ends what lowered it")?;
    browser
        .wait_text("[data-testid='inventory-row']", "x1 / carried")
        .await
        .context("the night took one ration")?;

    // The page can follow the light in the game: eight in the morning is day,
    // twelve hours later it is not.
    let theme = async |expected: &str| browser.wait_attr("html", "data-theme", expected).await;
    browser.click_menu("theme-button").await?;
    theme("candlelight").await?;
    browser.click_menu("theme-button").await?;
    theme("daylight").await.context("the sun is up")?;
    browser.click("[data-testid='clock']").await?;
    browser.fill("[data-testid='clock-amount']", "12").await?;
    browser
        .select_value("[data-testid='clock-unit']", "hours")
        .await?;
    browser
        .click("[data-testid='clock-advance-button']")
        .await?;
    theme("candlelight").await.context("the sun has set")?;

    // Six hours on the road are easy. Four more are two too many.
    browser.click("[data-testid='clock']").await?;
    browser.fill("[data-testid='travel-hours']", "6").await?;
    ensure!(browser.input_value("[data-testid='travel-saves']").await? == "0");
    browser.click("[data-testid='travel-button']").await?;
    browser
        .wait_text("[data-testid='statuses']", "Travelled: 6 hours")
        .await
        .context("the sheet counts the hours")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='clock']").await?;
    browser.fill("[data-testid='travel-hours']", "4").await?;
    ensure!(
        browser.input_value("[data-testid='travel-saves']").await? == "2",
        "the form knows what was travelled before"
    );
    browser.click("[data-testid='travel-button']").await?;
    browser
        .wait_text("[data-testid='statuses']", "Travelled: 10 hours")
        .await
        .context("both legs are one day")?;

    // The hours past the eighth wait for the dice of whoever walked.
    browser
        .wait_text("[data-testid='effect-card']", "Constitution save, DC 11")
        .await
        .context("the ninth hour asks for a save")?;
    browser.wait_idle().await?;
    browser.fill("[data-testid='owed-number']", "10").await?;
    browser.click("[data-testid='owed-enter']").await?;
    browser
        .wait_text("[data-testid='target-exhaustion']", "1 level of exhaustion")
        .await
        .context("10 is too low")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='effect-apply']").await?;
    browser
        .wait_text("[data-testid='effect-step']", "DC 12")
        .await
        .context("the tenth hour follows for whoever walks on")?;
    browser.wait_idle().await?;
    browser.fill("[data-testid='owed-extra']", "1000").await?;
    browser.click("[data-testid='owed-roll']").await?;
    browser
        .wait_text("[data-testid='effect-target-roll']", "10")
        .await
        .context("the extra counts for the roll of the app")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='effect-apply']").await?;
    browser
        .wait_count("[data-testid='effect-card']", 0)
        .await
        .context("the march is over")?;
    browser
        .wait_for("[data-testid='exhaustion-text']")
        .await
        .context("one of two saves failed")?;

    // One ration is left for two nights.
    let sleep = async || -> anyhow::Result<()> {
        browser.wait_idle().await?;
        browser.click("[data-testid='clock']").await?;
        browser.click("[data-testid='long-rest-button']").await
    };
    sleep().await?;
    browser
        .wait_count("[data-testid='inventory-row']", 0)
        .await
        .context("the last ration is eaten")?;
    let statuses = browser.text("[data-testid='statuses']").await?;
    ensure!(
        !statuses.contains("Travelled"),
        "a night ends the day's march: {statuses}"
    );
    sleep().await?;
    browser
        .wait_text("[data-testid='statuses']", "Without food: 1 day")
        .await
        .context("the sheet counts the days without food")?;

    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the hit-point journey reports no errors")?;
    Ok(())
}

/// Each screen has an address, Back returns, and typed text survives the trip.
async fn screens(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    let shell = "[data-testid='shell']";
    let at = async |end: &str| -> anyhow::Result<()> {
        browser
            .wait_js(&format!("return location.pathname.endsWith('{end}');"))
            .await
            .with_context(|| format!("the address ends with {end}"))
    };
    browser.enter_campaign(journey.server().token()).await?;
    at("/dm").await?;
    flows::create_character(browser, &Character::new("Aria")).await?;
    let id = entity_id(browser).await?;
    at(&format!("/dm/sheet/{id}")).await?;

    browser
        .fill("[data-testid='inventory-item-name']", "Half-typed")
        .await?;
    flows::show_screen(browser, "reference").await?;
    at("/dm/reference").await?;
    browser
        .fill("[data-testid='reference-search']", "longsword")
        .await?;
    browser
        .select_value("[data-testid='reference-kind']", "item")
        .await?;
    browser
        .click_text("[data-testid='reference-hit']", "Longsword")
        .await?;
    browser
        .wait_text("[data-testid='reference-text']", "martial")
        .await?;
    at("/dm/reference/fixture:item/longsword").await?;

    // The entry survives a reload at its own address.
    let address = browser.current_url().await?;
    browser.open(&address).await?;
    browser
        .wait_text("[data-testid='reference-text']", "martial")
        .await
        .context("an address opens its entry")?;
    flows::show_screen(browser, "home").await?;
    at("/dm").await?;
    browser
        .click_text("[data-testid='entity-row']", "Aria")
        .await?;
    browser
        .fill("[data-testid='inventory-item-name']", "Half-typed")
        .await?;
    flows::show_screen(browser, "log").await?;
    at("/dm/log").await?;

    browser.wait_js("history.back(); return true;").await?;
    browser
        .wait_attr(shell, "data-screen", "home")
        .await
        .context("Back leaves the log")?;
    at(&format!("/dm/sheet/{id}")).await?;
    let kept = browser
        .input_value("[data-testid='inventory-item-name']")
        .await?;
    ensure!(kept == "Half-typed", "the typed name was lost: {kept:?}");

    browser.wait_js("history.back(); return true;").await?;
    at("/dm").await?;
    browser
        .wait_count("[data-testid='entity-detail']", 0)
        .await
        .context("Back closes the sheet")?;

    // Making something is out of the way, but one press from the overview.
    browser.click("[data-testid='new-button']").await?;
    browser.wait_for("[data-testid='popover-close']").await?;
    browser.click("[data-testid='new-page']").await?;
    browser
        .fill("[data-testid='page-name']", "Kept too")
        .await?;
    browser.wait_js("history.back(); return true;").await?;
    browser
        .wait_count("[data-testid='shade']", 0)
        .await
        .context("the form closes")?;
    browser
        .wait_attr(shell, "data-error", "false")
        .await
        .context("the screens journey reports no errors")?;
    Ok(())
}

async fn handout_give(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(browser, &Character::new("Borin").max_hp(24)).await?;

    flows::open_new(browser, "new-item").await?;
    let form = "[data-testid='item-form']";
    browser
        .fill("[data-testid='loot-name']", "From the chest")
        .await?;
    browser
        .fill(&format!("{form} [data-testid='item-search']"), "longsword")
        .await?;
    browser
        .click(&format!("{form} [data-testid='item-search-button']"))
        .await?;
    browser
        .click_text(&format!("{form} [data-testid='item-hit']"), "Longsword")
        .await
        .context("an item handout searches the rules")?;
    browser
        .select_value(&format!("{form} [data-testid='inventory-item-plus']"), "1")
        .await
        .context("a weapon can be made magic")?;
    browser
        .click(&format!(
            "{form} [data-testid='inventory-item-unidentified']"
        ))
        .await?;
    browser
        .fill(
            &format!("{form} [data-testid='inventory-look-name']"),
            "Old sword",
        )
        .await?;
    browser
        .click("[data-testid='create-item-button']")
        .await
        .context("the item is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='entity-name']", "From the chest")
        .await
        .context("the created handout is selected")?;
    browser
        .wait_text("[data-testid='loot']", "Longsword +1")
        .await?;
    browser
        .wait_text("[data-testid='loot-look']", "Players see: Old sword")
        .await?;

    browser
        .click("[data-testid='give-button']")
        .await
        .context("the handout is given to the only statblock")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='holder']", "Longsword +1")
        .await
        .context("the item is listed under who has it now")?;
    ensure!(
        browser
            .count("[data-testid='items'] [data-testid='entity-row']")
            .await?
            == 0,
        "what was given away is still there to give"
    );

    flows::show_screen(browser, "home").await?;
    browser
        .wait_text("[data-testid='entity-name']", "Borin")
        .await
        .context("the recipient sheet is selected")?;
    browser
        .wait_text("[data-testid='inventory-section']", "Longsword +1")
        .await
        .context("the given item reaches the recipient inventory")?;
    browser
        .wait_text(
            "[data-testid='inventory-unidentified']",
            "Players see: Old sword",
        )
        .await
        .context("the given item stays unidentified")?;

    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the handout journey reports no errors")?;
    Ok(())
}

/// Creates a seat for Bea and returns its join link.
async fn invite_bea(dm: &Browser) -> anyhow::Result<String> {
    dm.click_menu("roster-button").await?;
    dm.fill("[data-testid='roster-name']", "Bea").await?;
    dm.click("[data-testid='roster-create']").await?;
    dm.wait_for("[data-testid='invite-url']").await?;
    let invite_url = dm.input_value("[data-testid='invite-url']").await?;
    dm.click_menu("roster-button")
        .await
        .context("the roster panel closes")?;
    Ok(invite_url)
}

/// The DM hands loot to a character, and its player takes more from a shared
/// sheet in a second browser.
async fn giving(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = give_and_take(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-giving-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn give_and_take(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let item = "[data-testid='inventory-section']";
    let coins = "[data-testid='coins']";
    let open = async |browser: &Browser, name: &str| -> anyhow::Result<()> {
        browser
            .click_text("[data-testid='entity-row']", name)
            .await?;
        browser
            .wait_text("[data-testid='entity-name']", name)
            .await?;
        Ok(())
    };
    flows::add_paper_player(dm, "Aria", "12", "20", "11").await?;
    flows::add_paper_player(dm, "Chest", "10", "10", "10").await?;

    // Aria becomes Bea's own; the chest is only shared.
    open(dm, "Aria").await?;
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-make-owner']").await?;
    dm.wait_text("[data-testid='share-owner']", "Bea owns this")
        .await
        .context("the DM sees whose sheet it is")?;
    let aria = dm
        .optional_attr("[data-testid='entity-detail']", "data-entity-id")
        .await?
        .context("the sheet exposes its id")?;
    open(dm, "Chest").await?;
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-write']").await?;
    dm.wait_idle().await?;

    flows::write_box(dm, "coin-gp", "15").await?;
    dm.wait_text(coins, "15").await?;
    dm.wait_idle().await?;
    dm.fill("[data-testid='inventory-item-name']", "Silk Rope")
        .await?;
    dm.fill("[data-testid='inventory-item-qty']", "3").await?;
    dm.click("[data-testid='inventory-add-button']").await?;
    dm.wait_text(item, "x3").await?;
    dm.wait_idle().await?;

    // The DM names the sheet.
    dm.click("[data-testid='inventory-edit'] summary").await?;
    dm.fill("[data-testid='item-give-qty']", "2").await?;
    dm.select_value("[data-testid='item-give'] [data-testid='give-to']", &aria)
        .await?;
    dm.click("[data-testid='item-give-button']").await?;
    dm.wait_text(item, "x1")
        .await
        .context("the given ropes leave the chest")?;
    dm.wait_idle().await?;
    dm.click("[data-testid='coins-give'] summary").await?;
    dm.fill("[data-testid='give-gp']", "5").await?;
    dm.select_value("[data-testid='coins-give'] [data-testid='give-to']", &aria)
        .await?;
    dm.click("[data-testid='coins-give-button']").await?;
    dm.wait_text(coins, "10").await?;

    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    open(player, "Aria").await?;
    player
        .wait_text(item, "x2")
        .await
        .context("the ropes reach the character")?;
    player.wait_text(coins, "5").await?;
    ensure!(
        player.count("[data-testid='coins-give']").await? == 0,
        "a gift form shows without another player to give to"
    );

    // Bea takes the rest; it lands on the character Bea owns.
    open(player, "Chest").await?;
    player
        .click("[data-testid='inventory-edit'] summary")
        .await?;
    player
        .wait_text("[data-testid='item-give']", "Bea (you)")
        .await?;
    player.click("[data-testid='item-give-button']").await?;
    player
        .wait_count("[data-testid='inventory-row']", 0)
        .await
        .context("the last rope leaves the chest")?;
    player.wait_idle().await?;
    open(player, "Aria").await?;
    player
        .wait_text(item, "x3")
        .await
        .context("the rope joins the others on the player's character")?;
    use_the_party_chest(dm, player).await
}

/// The DM starts the chest; Bea puts a rope and coins in and takes one back out.
async fn use_the_party_chest(dm: &Browser, player: &Browser) -> anyhow::Result<()> {
    let coins = "[data-testid='coins']";
    // A sheet stays open behind this screen, with controls of the same names.
    let on_page = |part: &str| format!("[data-testid='paper-panel'] [data-testid='{part}']");
    let item = on_page("inventory-section");
    flows::open_new(dm, "new-chest").await?;
    dm.wait_text(&on_page("entity-name"), "Party chest")
        .await
        .context("the new chest opens")?;
    let chest = dm
        .optional_attr(&on_page("entity-detail"), "data-entity-id")
        .await?
        .context("the chest exposes its id")?;
    ensure!(
        dm.count(&on_page("edit-button")).await? == 0,
        "a chest has no sheet to edit"
    );
    dm.click_menu("menu-new-button").await?;
    dm.wait_count("[data-testid='new-chest']", 0)
        .await
        .context("a party has one chest")?;
    dm.click("[data-testid='popover-close']").await?;

    player
        .click("[data-testid='inventory-edit'] summary")
        .await?;
    player
        .wait_text("[data-testid='item-give']", "Party chest")
        .await
        .context("the player can give to the chest")?;
    player.click("[data-testid='item-give-button']").await?;
    player.wait_idle().await?;
    player.click("[data-testid='coins-give'] summary").await?;
    player.fill("[data-testid='give-gp']", "2").await?;
    player.click("[data-testid='coins-give-button']").await?;
    player.wait_text(coins, "3").await?;
    player.wait_idle().await?;

    dm.wait_text(&item, "Silk Rope")
        .await
        .context("the rope is in the chest")?;
    flows::show_screen(player, "papers").await?;
    player
        .click(&format!("[data-testid='holder'][data-entity-id='{chest}']"))
        .await?;
    player.wait_text(&item, "Silk Rope").await?;
    ensure!(
        player.count(&on_page("share")).await? == 0
            && player.count(&on_page("inventory-use")).await? == 0,
        "the chest offers what only a character can do"
    );
    player
        .click(&format!("{} summary", on_page("inventory-edit")))
        .await?;
    player.click(&on_page("item-give-button")).await?;
    player
        .wait_count(&on_page("inventory-row"), 0)
        .await
        .context("the rope comes out again, to the one who took it")?;
    player.wait_idle().await
}

/// The DM adds a wand nobody has identified; its player uses it in a second
/// browser under its plain name until the DM reveals it.
async fn unidentified(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = reveal_a_wand(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-unidentified-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn reveal_a_wand(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let items = "[data-testid='inventory-section']";
    flows::add_paper_player(dm, "Aria", "12", "20", "11").await?;
    dm.click_text("[data-testid='entity-row']", "Aria").await?;
    dm.wait_text("[data-testid='entity-name']", "Aria").await?;
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-make-owner']").await?;
    dm.wait_text("[data-testid='share-owner']", "Bea owns this")
        .await?;
    dm.wait_idle().await?;
    let group = "[data-testid='player-group']";
    dm.wait_text(group, "Bea")
        .await
        .context("the overview sorts the party by player")?;
    dm.click("[data-testid='player-group-name']").await?;
    dm.wait_text(group, "Aria 20/20")
        .await
        .context("a folded player still shows hit points")?;
    dm.click("[data-testid='player-group-name']").await?;

    dm.fill("[data-testid='item-search']", "wand of fire")
        .await?;
    dm.click("[data-testid='item-search-button']").await?;
    dm.click_text("[data-testid='item-hit']", "Wand of Fire")
        .await?;
    dm.click("[data-testid='inventory-item-unidentified']")
        .await?;
    dm.fill("[data-testid='inventory-look-name']", "Plain stick")
        .await?;
    dm.fill("[data-testid='inventory-look-text']", "It feels warm.")
        .await?;
    dm.click("[data-testid='inventory-add-button']").await?;
    dm.wait_text(items, "Players see: Plain stick")
        .await
        .context("the DM sees both names")?;
    dm.wait_text(items, "Wand of Fire").await?;
    dm.wait_idle().await?;

    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    player
        .wait_text(items, "Plain stick")
        .await
        .context("a player starts on their only sheet")?;
    player
        .wait_text(items, "It feels warm.")
        .await
        .context("the player sees how it looks")?;
    ensure!(
        !player.text("body").await?.contains("Wand of Fire"),
        "the real name shows"
    );
    for hidden in ["inventory-identify", "inventory-item-unidentified"] {
        ensure!(
            player.count(&format!("[data-testid='{hidden}']")).await? == 0,
            "a player has the control {hidden}"
        );
    }
    ensure!(
        player.count("[data-testid='rest-form']").await? == 0,
        "a rest is the DM's to give"
    );

    // Using it changes the entry and keeps the secret.
    player
        .click("[data-testid='inventory-edit'] summary")
        .await?;
    player
        .select_value("[data-testid='inventory-edit-state']", "equipped")
        .await?;
    player.click("[data-testid='inventory-edit-apply']").await?;
    player.wait_text(items, "x1 / equipped").await?;
    dm.wait_text(items, "x1 / equipped").await?;
    dm.wait_text(items, "Players see: Plain stick").await?;
    dm.wait_idle().await?;

    dm.click("[data-testid='inventory-identify']").await?;
    player
        .wait_text(items, "Wand of Fire")
        .await
        .context("the player learns what it is")?;
    dm.wait_count("[data-testid='inventory-unidentified']", 0)
        .await?;
    Ok(())
}

/// The DM hides goblins in the order; a player in a second browser sees none of
/// it until they are shown.
async fn ambush(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = spring_ambush(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-ambush-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn spring_ambush(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let rows = "[data-testid='initiative-row']";
    let round = "[data-testid='initiative-round']";
    flows::add_paper_player(dm, "Borin", "18", "30", "13").await?;
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;

    // Borin acts first, the goblin after him.
    dm.click("[data-testid='battle-setup'] summary").await?;
    dm.fill("[data-testid='initiative-add-value']", "40")
        .await?;
    dm.click("[data-testid='initiative-add']").await?;
    dm.wait_count(rows, 1).await?;
    dm.click("[data-testid='battle-hide']").await?;
    flows::add_goblins_to_battle(dm, "1").await?;
    dm.wait_count(rows, 2).await?;
    dm.wait_text("[data-testid='initiative-hidden']", "hidden")
        .await
        .context("the DM sees which row is hidden")?;
    let goblin = card_id(dm, "Goblin").await?;

    // Reaching Borin's turn proves that the earlier changes arrived.
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_idle().await?;
    player
        .wait_text("[data-testid='turn-text']", "Borin's turn")
        .await
        .context("a player sees whose turn it is")?;
    player.click("[data-testid='turn-line'] summary").await?;
    player
        .wait_text(round, "Round 1")
        .await
        .context("the player follows the battle")?;
    let unseen = async |when: &str| -> anyhow::Result<()> {
        ensure!(player.count(rows).await? == 1, "a hidden row shows {when}");
        let source = player.text("body").await?;
        ensure!(!source.contains("Goblin"), "the name shows {when}");
        Ok(())
    };
    unseen("at the start").await?;

    player
        .wait_count("[data-testid='turn-end']", 0)
        .await
        .context("Borin is not theirs to end")?;

    // On the goblin's turn the marker stays with Borin.
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_for(&row(&goblin, "initiative-current")).await?;
    dm.wait_idle().await?;
    player.click_menu("refresh-button").await?;
    player.wait_idle().await?;
    player
        .wait_text(rows, "current")
        .await
        .context("the turn does not point at a gap")?;
    player.wait_text(round, "Round 1").await?;
    unseen("on its turn").await?;

    dm.click(&format!("{} summary", row(&goblin, "initiative-more")))
        .await?;
    dm.click(&row(&goblin, "initiative-hide")).await?;
    player
        .wait_count(rows, 2)
        .await
        .context("the ambush springs without a reload")?;
    player
        .wait_text(&format!("{rows}[data-entity-id='{goblin}']"), "current")
        .await
        .context("it is the goblin's turn")?;

    // Its sheet stays closed, but everybody sees how hurt it looks.
    let health = format!("{rows}[data-entity-id='{goblin}'] [data-testid='initiative-health']");
    player.wait_text(&health, "unhurt").await?;
    dm.fill(&row(&goblin, "initiative-hp"), &format!("4{ENTER}"))
        .await?;
    player
        .wait_text(&health, "bloodied")
        .await
        .context("a player sees a wound as it happens")?;
    dm.wait_count("[data-testid='initiative-hidden']", 0)
        .await?;
    Ok(())
}

async fn talk(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    dm.click_menu("roster-button").await?;
    dm.click("[data-testid='dismiss-invite']").await?;
    dm.fill("[data-testid='roster-name']", "Cato").await?;
    dm.click("[data-testid='roster-create']").await?;
    dm.wait_for("[data-testid='invite-url']").await?;
    dm.click_menu("roster-button").await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = talk_and_whisper(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-talk-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn talk_and_whisper(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let line = "[data-testid='talk-line']";
    let text = "[data-testid='talk-text-box']";
    let slip = "[data-testid='talk-slip']";
    let unread = "[data-testid='talk-unread']";
    let whom = "[data-testid='talk-people'] label";
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    flows::create_character(player, &Character::new("Aria")).await?;

    // The DM speaks for a stranger while Bea looks at her sheet.
    flows::show_screen(dm, "talk").await?;
    dm.wait_for("[data-testid='talk-empty']").await?;
    dm.select_value("[data-testid='talk-voice']", "name")
        .await?;
    dm.fill("[data-testid='talk-name']", "A hooded stranger")
        .await?;
    dm.fill(text, &format!("Turn back.{ENTER}")).await?;
    player
        .wait_text(slip, "A hooded stranger: Turn back.")
        .await
        .context("a message shows on another screen")?;
    player.wait_text(unread, "1 new").await?;
    flows::show_screen(player, "talk").await?;
    player.wait_text(line, "A hooded stranger").await?;
    player
        .wait_text("[data-testid='talk-person']", "Test DM")
        .await
        .context("the person behind a name is in small print")?;
    player
        .wait_count(unread, 0)
        .await
        .context("what is on the screen is read")?;
    flows::show_screen(player, "home").await?;
    ensure!(
        player.count(slip).await? == 0,
        "a message that was read is pointed out again"
    );
    flows::show_screen(player, "talk").await?;
    player.wait_for("[data-testid='talk-inspected']").await?;
    ensure!(
        player
            .count("[data-testid='talk-voice'] option[value='name']")
            .await?
            == 0,
        "only the DM types a name"
    );

    // Nobody ticked is not everybody.
    player
        .select_value("[data-testid='talk-to']", "some")
        .await?;
    player
        .fill(text, "I know that voice. It is the baron.")
        .await?;
    player.click("[data-testid='talk-send']").await?;
    player
        .wait_text("[data-testid='error']", "Tick who hears it")
        .await?;
    player.click("[data-testid='error-dismiss']").await?;
    player.wait_count(line, 1).await?;

    // Bea whispers to Cato as Aria, and the DM hears nothing of it.
    let aria = player
        .wait_js(
            "const option = [...document.querySelectorAll(\"[data-testid='talk-voice'] option\")] \
                 .find((option) => option.textContent === 'Aria'); \
             if (!option) return false; \
             option.parentElement.value = option.value; \
             option.parentElement.dispatchEvent(new Event('change', { bubbles: true })); \
             return true;",
        )
        .await;
    aria.context("the player's character can speak")?;
    player.click_text(whom, "Cato").await?;
    player.click("[data-testid='talk-send']").await?;
    player.wait_count(line, 2).await?;
    player
        .wait_text("[data-testid='talk-whisper']", "whispers to Cato")
        .await?;
    ensure!(
        player.input_value(text).await?.is_empty(),
        "a message that is sent leaves the box"
    );

    // The same words to the DM show without them on another screen.
    flows::show_screen(dm, "home").await?;
    player.click_text(whom, "Cato").await?;
    player.click_text(whom, "Test DM").await?;
    player.fill(text, "I know that voice. Do I?").await?;
    player.click("[data-testid='talk-send']").await?;
    dm.wait_text(slip, "Aria whispers to you").await?;
    ensure!(
        !dm.text("body").await?.contains("that voice"),
        "a whisper lies open on another screen"
    );
    flows::show_screen(dm, "talk").await?;
    dm.wait_count(line, 2)
        .await
        .context("the DM reads the stranger and the whisper to them")?;
    ensure!(
        !dm.text("body").await?.contains("the baron"),
        "the DM reads a whisper between others"
    );

    // "Answer" goes back to Bea alone, still as the stranger.
    dm.click("[data-testid='talk-answer']").await?;
    dm.type_keys(text, &format!("You do.{ENTER}")).await?;
    player
        .wait_text(line, "You do.")
        .await
        .context("the answer arrives")?;
    player
        .wait_text("[data-testid='talk-whisper']", "whispers to you")
        .await?;
    dm.wait_idle().await?;

    // Only the debug panel has everything.
    dm.click_menu("debug-button").await?;
    dm.wait_text(
        "[data-testid='chat-inspection-line']",
        "Bea as Aria to Cato: I know that voice. It is the baron.",
    )
    .await
    .context("the DM can debug what is whispered")?;
    dm.wait_count("[data-testid='chat-inspection-line']", 4)
        .await?;

    // Read is remembered, and the messages come back after a reload.
    player.open(&player.current_url().await?).await?;
    player.wait_count(line, 4).await?;
    player.wait_count(unread, 0).await
}

/// An agent connects with the invite of a seat, listens and answers.
async fn talk_with_an_agent(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let (_, token) = invite_url.split_once("#token=").context("a token")?;
    let url = format!("{}/mcp", journey.server().base_url());
    let config = StreamableHttpClientTransportConfig::with_uri(url).auth_header(token);
    let agent = ().serve(StreamableHttpClientTransport::from_config(config)).await?;

    // The seat is marked as soon as the agent is there, without a reload.
    dm.click_menu("roster-button").await?;
    dm.wait_text("[data-testid='roster-row']", "played by an agent")
        .await
        .context("the roster knows it")?;
    dm.click("[data-testid='dismiss-invite']").await?;
    dm.click_menu("roster-button").await?;
    flows::show_screen(dm, "talk").await?;
    let look = agent.call_tool(CallToolRequestParams::new("look")).await?;
    ensure!(look.is_error != Some(true), "it may look around: {look:?}");
    let wait = CallToolRequestParams::new("wait").with_arguments(rmcp::object!({
        "seconds": 30
    }));
    let question = "Any rooms left?";
    let typed = format!("{question}{ENTER}");
    let text = "[data-testid='talk-text-box']";
    let (happened, asked) = tokio::join!(agent.call_tool(wait), dm.fill(text, &typed));
    asked?;
    let happened = happened?.structured_content.context("an answer")?;
    ensure!(
        happened["messages"][0]["text"] == question,
        "it heard {happened}"
    );
    let say = CallToolRequestParams::new("say").with_arguments(rmcp::object!({
        "text": "One, by the stable."
    }));
    agent.call_tool(say).await?;

    let line = "[data-testid='talk-line']";
    dm.wait_text(line, "One, by the stable.").await?;
    dm.wait_text(line, "Bea (agent)")
        .await
        .context("everybody sees that an agent talks")?;
    dm.click_menu("debug-button").await?;
    dm.wait_text("[data-testid='tool-call']", "Bea (agent): say")
        .await
        .context("the DM can see what the agent did")?;
    dm.wait_count("[data-testid='tool-call']", 3).await
}

async fn handout_sharing(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;

    flows::open_new(dm, "new-item").await?;
    dm.fill("[data-testid='loot-name']", "From the chest")
        .await?;
    dm.fill(
        "[data-testid='item-form'] [data-testid='inventory-item-name']",
        "Potion of Healing",
    )
    .await?;
    dm.click("[data-testid='create-item-button']").await?;
    dm.wait_text("[data-testid='entity-name']", "From the chest")
        .await?;
    dm.wait_idle().await?;
    flows::create_page(dm, "Sealed Letter", "Meet me at the old mill.", true).await?;

    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = share_and_withdraw(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-sharing-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn share_and_withdraw(
    dm: &Browser,
    player: &Browser,
    invite_url: &str,
) -> anyhow::Result<()> {
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    ensure!(
        player.count("[data-testid='papers-unread']").await? == 0,
        "nothing is shared yet"
    );

    // Reading: the letter arrives on its own, without the DM's controls.
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-read']").await?;
    dm.wait_text("[data-testid='share-summary']", "Shared with Bea")
        .await
        .context("the DM sees who has the letter")?;
    player
        .wait_text("[data-testid='papers-unread']", "1 new")
        .await
        .context("the letter reaches the player without a reload")?;
    flows::show_screen(player, "papers").await?;
    player
        .click_text("[data-testid='entity-row']", "Sealed Letter")
        .await?;
    player
        .wait_count("[data-testid='papers-unread']", 0)
        .await
        .context("an opened letter is no longer new")?;
    player
        .wait_text("[data-testid='entity-detail']", "Meet me at the old mill.")
        .await?;
    player
        .wait_attr("[data-testid='entity-detail']", "data-writable", "false")
        .await?;
    ensure!(
        player.count("[data-testid='share']").await? == 0,
        "a reader cannot share further"
    );

    // Editing: the open page becomes writable, still without sharing.
    dm.click("[data-testid='share-write']").await?;
    dm.wait_attr("[data-testid='share-write']", "aria-pressed", "true")
        .await?;
    player
        .wait_attr("[data-testid='entity-detail']", "data-writable", "true")
        .await
        .context("the open letter becomes editable")?;
    ensure!(
        player.count("[data-testid='share']").await? == 0,
        "an editor cannot share further"
    );

    // Words can be copied down, and the copy is the player's own.
    player.click("[data-testid='copy-paper']").await?;
    player
        .wait_text("[data-testid='share-summary']", "Share with...")
        .await
        .context("the copy opens as a private note of the player's own")?;
    ensure!(
        player.count("[data-testid='copy-paper']").await? == 0,
        "one's own note needs no copy"
    );
    flows::show_screen(player, "papers").await?;
    player
        .click_text("[data-testid='entity-row']", "Handout from")
        .await?;
    player
        .wait_text("[data-testid='entity-detail']", "shared with you")
        .await?;

    // Withdrawing: the letter leaves the player's screen.
    dm.click("[data-testid='share-none']").await?;
    dm.wait_text("[data-testid='share-summary']", "Share with...")
        .await?;
    player
        .wait_count("[data-testid='entity-row']", 1)
        .await
        .context("the letter leaves the player's list, and the copy stays")?;

    // An item handout can be shown without offering the DM's give form.
    flows::show_screen(dm, "papers").await?;
    dm.click_text("[data-testid='entity-row']", "From the chest")
        .await?;
    dm.wait_text("[data-testid='entity-name']", "From the chest")
        .await?;
    dm.wait_for("[data-testid='give-panel']").await?;
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-read']").await?;
    player
        .click_text("[data-testid='entity-row']", "From the chest")
        .await?;
    player
        .wait_text("[data-testid='entity-detail']", "Potion of Healing")
        .await?;
    ensure!(
        player.count("[data-testid='give-panel']").await? == 0,
        "only the DM gives items"
    );

    for browser in [dm, player] {
        browser
            .wait_attr("[data-testid='shell']", "data-error", "false")
            .await
            .context("the sharing journey reports no errors")?;
    }
    Ok(())
}

async fn initiative_queue(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(browser, &Character::new("Aria")).await?;
    let id = browser
        .optional_attr("[data-testid='entity-detail']", "data-entity-id")
        .await?
        .context("the selected character exposes its id")?;

    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    browser
        .fill(
            &format!(
                "[data-testid='initiative-candidate'][data-entity-id='{id}'] \
                 [data-testid='initiative-add-value']"
            ),
            "18",
        )
        .await?;
    browser.click("[data-testid='initiative-add']").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 1)
        .await
        .context("the participant is queued")?;
    browser
        .wait_text("[data-testid='initiative-row']", "Aria")
        .await
        .context("the row shows the participant name")?;
    browser
        .wait_text("[data-testid='initiative-row']", "18")
        .await
        .context("the row shows the entered value")?;
    browser
        .wait_text("[data-testid='initiative-round']", "Not started")
        .await
        .context("adding a participant does not start the encounter")?;

    browser.click("[data-testid='initiative-advance']").await?;
    browser
        .wait_text("[data-testid='initiative-round']", "Round 1")
        .await
        .context("starting the encounter opens the first round")?;
    browser
        .wait_text("[data-testid='initiative-current']", "current")
        .await
        .context("the first participant takes the turn")?;

    browser.click("[data-testid='initiative-advance']").await?;
    browser
        .wait_text("[data-testid='initiative-round']", "Round 2")
        .await
        .context("a solo participant wraps into the next round")?;

    browser
        .click("[data-testid='initiative-more'] summary")
        .await?;
    browser.click("[data-testid='initiative-remove']").await?;
    browser
        .wait_for("[data-testid='initiative-empty']")
        .await
        .context("removing the last participant empties the order")?;
    browser
        .wait_text("[data-testid='initiative-round']", "Not started")
        .await
        .context("the empty order resets the encounter")?;

    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the initiative journey reports no errors")?;
    Ok(())
}

/// The selector of a control inside one tracker row.
/// Two halves of a party in two battles, which meet again in one.
/// The DM switches a pack off and on, and adds one that lies elsewhere.
async fn chooses_packs(journey: &mut Journey) -> anyhow::Result<()> {
    let elsewhere = tempfile::TempDir::new()?;
    let far = elsewhere.path().join("pack.far");
    std::fs::create_dir_all(far.join("items"))?;
    std::fs::write(far.join("pack.toml"), "name = \"Far Lands\"\n")?;
    let hat = "+++\nname = \"Odd Hat\"\n+++\nIt is very odd.\n";
    std::fs::write(far.join("items/odd-hat.md"), hat)?;

    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    let text = "[data-testid='reference-text']";
    let row = |pack: &str, part: &str| format!("[data-pack='{pack}'] [data-testid='{part}']");
    let look_up = async |words: &str, name: &str| {
        dm.fill("[data-testid='reference-search']", words).await?;
        dm.click("[data-testid='reference-search-button']").await?;
        dm.click_text("[data-testid='reference-hit']", name).await
    };
    let change = async |press: &str| {
        dm.click(press).await?;
        dm.wait_attr("[data-testid='packs-form']", "aria-busy", "false")
            .await
    };

    flows::show_screen(dm, "reference").await?;
    look_up("ring of protection", "Ring of Protection").await?;
    dm.wait_attr("[data-testid='pack-picture']", "alt", "A gold ring")
        .await
        .context("the ring of the pack stands in for the one of the rules")?;

    dm.click_menu("menu-packs-button").await?;
    dm.wait_for(&row("srd2014", "pack-used")).await?;
    dm.wait_js("return document.querySelector(\"[data-pack='pack.home'] input\").checked;")
        .await?;
    let homebrew = "return Array.from(document.querySelectorAll(
        \"[data-testid='reference-hit-source']\")).some((book) => book.textContent === 'Our homebrew')";
    dm.wait_js(&format!("{homebrew};")).await?;
    change(&row("pack.home", "pack-used")).await?;
    dm.wait_js(&format!("{homebrew} === false;"))
        .await
        .context("the list behind the form follows the packs")?;
    dm.wait_js("return !document.querySelector(\"[data-pack='pack.home'] input\").checked;")
        .await
        .context("a pack that is off stays in the list")?;

    // A folder without a pack says so and can be taken out again.
    let nowhere = elsewhere.path().display().to_string();
    dm.fill("[data-testid='pack-folder']", &nowhere).await?;
    change("[data-testid='pack-add']").await?;
    dm.wait_text("[data-testid='pack-problem']", "there is no pack")
        .await?;
    change(&row(&nowhere, "pack-remove")).await?;
    dm.wait_count("[data-testid='pack-problem']", 0).await?;

    dm.fill("[data-testid='pack-folder']", &far.display().to_string())
        .await?;
    change("[data-testid='pack-add']").await?;
    dm.wait_for(&row("pack.far", "pack-remove")).await?;
    finds_packs(journey).await?;
    let dm = journey.browser();
    let problems = dm.audit().await?;
    ensure!(problems.is_empty(), "the form is usable: {problems:?}");

    dm.click("[data-testid='popover-close']").await?;
    look_up("odd hat", "Odd Hat").await?;
    dm.wait_text(text, "It is very odd.").await?;
    look_up("ring of protection", "Ring of Protection").await?;
    dm.wait_text(text, "while wearing this ring")
        .await
        .context("the rules have their own ring again")?;
    dm.wait_count("[data-testid='pack-picture']", 0).await?;
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await?;
    Ok(())
}

/// Many packs can be searched, filtered, sorted and switched together.
async fn finds_packs(journey: &Journey) -> anyhow::Result<()> {
    const ROW: &str = "[data-testid='pack']";
    const SEARCH: &str = "[data-testid='packs-search']";
    const COUNT: &str = "[data-testid='packs-count']";
    const CLEAR: &str = "[data-testid='packs-clear']";
    let dm = journey.browser();
    dm.wait_count(ROW, 3).await?;
    dm.wait_count(SEARCH, 0)
        .await
        .context("a short list has no search")?;
    for number in 1..=6 {
        let folder = journey
            .server()
            .pack_root()
            .join(format!("pack.tale-{number}"));
        std::fs::create_dir_all(&folder)?;
        let about = format!(
            "name = \"Tale {number}\"\nauthor = \"Ann\"\nkind = \"adventure\"\n\
             edition = \"2014\"\npublished = \"201{number}-03\"\n"
        );
        std::fs::write(folder.join("pack.toml"), about)?;
    }
    dm.click("[data-testid='packs-reload']").await?;
    dm.wait_text(COUNT, "9 packs, 8 used").await?;

    dm.fill(SEARCH, "tale 3").await?;
    dm.wait_count(ROW, 1).await?;
    dm.wait_text(
        "[data-testid='pack-about']",
        "Adventure, 2014 rules, March 2013, by Ann",
    )
    .await?;
    dm.click(CLEAR).await?;
    dm.wait_count(ROW, 9).await?;

    dm.select_value("[data-testid='packs-filter-kind']", "Adventure")
        .await?;
    dm.wait_text(COUNT, "6 of 9 packs, 6 used").await?;
    dm.select_value("[data-testid='packs-sort']", "newest")
        .await?;
    dm.wait_js(&format!(
        "return document.querySelector(\"{ROW}\").dataset.pack === 'pack.tale-6';"
    ))
    .await?;
    dm.click("[data-testid='packs-all-off']").await?;
    dm.wait_text(COUNT, "6 of 9 packs, 0 used").await?;
    dm.click(CLEAR).await?;
    dm.wait_text(COUNT, "9 packs, 2 used")
        .await
        .context("the packs that were not listed stay as they are")
        .map(|_| ())
}

/// A whole kind of entry is listed without a text, then filtered and sorted.
async fn filters_rules(journey: &mut Journey) -> anyhow::Result<()> {
    const KIND: &str = "[data-testid='reference-kind']";
    const SORT: &str = "[data-testid='reference-sort']";
    const HIT: &str = "[data-testid='reference-hit']";
    const COUNT: &str = "[data-testid='reference-count']";
    const HEADLINE: &str = "[data-testid='reference-headline']";
    const SOURCE: &str = "[data-testid='reference-source']";
    let filter = |name: &str| format!("[data-testid='reference-filter-{name}']");
    let first_is = |name: &str| {
        format!("return document.querySelector(\"{HIT} .hit-name\")?.textContent === {name:?};")
    };
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    flows::show_screen(dm, "reference").await?;
    dm.wait_count(HIT, 0).await?;

    // Every spell that does damage in an area, by level.
    dm.select_value(KIND, "spell").await?;
    dm.wait_text(COUNT, "320 found").await?;
    dm.wait_count(HIT, 100).await?;
    dm.click("[data-testid='reference-more']").await?;
    dm.wait_count(HIT, 200).await?;
    dm.select_value(&filter("effect"), "Damage").await?;
    dm.select_value(&filter("area"), "Any area").await?;
    dm.select_value(SORT, "level").await?;
    dm.wait_js(&first_is("Burning Hands"))
        .await
        .context("no cantrip of the rules covers an area")?;
    dm.select_value(&filter("level"), "3rd").await?;
    dm.select_value(&filter("area"), "Sphere").await?;
    dm.wait_js(&first_is("Fireball")).await?;
    dm.wait_text(HIT, "3rd-level evocation, 20 ft sphere")
        .await?;
    let problems = dm.audit().await?;
    ensure!(problems.is_empty(), "the filters are usable: {problems:?}");

    dm.click(HIT).await?;
    dm.wait_text(HEADLINE, "Spell / Sorcerer, Wizard").await?;
    dm.wait_text(SOURCE, "SRD 5.1").await?;

    // What was looked for is still there after a look at something else.
    flows::show_screen(dm, "log").await?;
    flows::show_screen(dm, "reference").await?;
    dm.wait_js(&first_is("Fireball")).await?;
    dm.click("[data-testid='reference-clear']").await?;
    dm.wait_text(COUNT, "320 found").await?;

    // Subclasses say whose they are and which book they are from.
    dm.select_value(KIND, "subclass").await?;
    dm.wait_js(&first_is("Champion")).await?;
    dm.select_value(&filter("source"), "Our homebrew").await?;
    dm.wait_count(HIT, 1).await?;
    dm.wait_text(HIT, "Gunslinger subclass").await?;
    dm.click(HIT).await?;
    dm.wait_text(HEADLINE, "Gunslinger subclass").await?;
    dm.wait_text(SOURCE, "Our homebrew").await?;

    // A text finds the best match first, and nothing is asked without one.
    dm.select_value(KIND, "monster").await?;
    dm.fill("[data-testid='reference-search']", "wolf").await?;
    dm.click("[data-testid='reference-search-button']").await?;
    dm.wait_js(&first_is("Wolf")).await?;
    dm.fill("[data-testid='reference-search']", "").await?;
    dm.select_value(KIND, "all").await?;
    dm.wait_count(HIT, 0).await?;
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await?;
    Ok(())
}

/// An entry is made from pasted text, corrected, kept, found and changed.
async fn writes_entries(journey: &mut Journey) -> anyhow::Result<()> {
    const SAVE: &str = "[data-testid='entry-save']";
    const FILE: &str = "[data-testid='entry-file']";
    const TEXT: &str = "[data-testid='reference-text']";
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    let holds =
        |part: &str| format!("return document.querySelector(\"{FILE}\").value.includes({part:?});");

    flows::open_new(dm, "new-entry").await?;
    let problems = dm.audit().await?;
    ensure!(
        problems.is_empty(),
        "the first page is usable: {problems:?}"
    );
    let pasted = "Cinder Coat\nCasting Time: 1 action\nRange: Self\n\
                  Components: V, S\nDuration: 1 minute\nSoot covers you.";
    dm.fill("[data-testid='entry-pasted']", pasted).await?;
    dm.click("[data-testid='entry-fill']").await?;
    dm.wait_for(FILE).await?;
    dm.wait_js(&holds("casting_time = \"1 action\"")).await?;
    let problems = dm.audit().await?;
    ensure!(
        problems.is_empty(),
        "the second page is usable: {problems:?}"
    );

    // The level is missing, so the entry is refused with a reason.
    dm.click(SAVE).await?;
    dm.wait_text("[data-testid='entry-problem']", "needs a level")
        .await?;
    dm.click("[data-testid='entry-back']").await?;
    let corrected = pasted.replace("Coat\n", "Coat\n3rd-level abjuration\n");
    dm.fill("[data-testid='entry-pasted']", &corrected).await?;
    dm.click("[data-testid='entry-fill']").await?;
    dm.wait_js(&holds("\nlevel = 3\n")).await?;
    dm.click(SAVE).await?;
    dm.wait_text(TEXT, "Soot covers you.")
        .await
        .context("the new entry opens")?;

    dm.click("[data-testid='reference-edit']").await?;
    dm.wait_js(
        "return document.querySelector(\"[data-testid='edit-file']\").value.includes('Soot');",
    )
    .await?;
    let changed =
        "+++\nname = \"Cinder Coat\"\nlevel = 4\nschool = \"abjuration\"\n+++\nAsh covers you.";
    dm.fill("[data-testid='edit-file']", changed).await?;
    dm.click("[data-testid='edit-save']").await?;
    dm.wait_text(TEXT, "Ash covers you.").await?;

    dm.fill("[data-testid='reference-search']", "cinder coat")
        .await?;
    dm.click("[data-testid='reference-search-button']").await?;
    dm.click_text("[data-testid='reference-hit']", "Cinder Coat")
        .await?;
    dm.wait_count("[data-testid='reference-hit']", 1).await?;
    dm.fill("[data-testid='reference-search']", "fire bolt")
        .await?;
    dm.click("[data-testid='reference-search-button']").await?;
    dm.click_text("[data-testid='reference-hit']", "Fire Bolt")
        .await?;
    dm.wait_count("[data-testid='reference-edit']", 0)
        .await
        .context("the rules themselves are not changed here")?;
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await?;
    Ok(())
}

async fn split_party(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = split_and_meet(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-split-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

/// Puts whoever the battle offers into it with a typed initiative and starts it.
async fn fight(browser: &Browser, initiative: &str) -> anyhow::Result<()> {
    let setup = "[data-testid='battle-setup']";
    if browser.optional_attr(setup, "open").await?.is_none() {
        browser.click(&format!("{setup} summary")).await?;
    }
    browser
        .wait_count("[data-testid='initiative-add-value']", 1)
        .await
        .context("the battle offers only who is there")?;
    browser
        .fill("[data-testid='initiative-add-value']", initiative)
        .await?;
    browser.click("[data-testid='initiative-add']").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 1)
        .await?;
    browser.wait_idle().await?;
    browser.click("[data-testid='initiative-advance']").await?;
    browser
        .wait_text("[data-testid='initiative-round']", "Round 1")
        .await?;
    browser.wait_idle().await
}

async fn split_and_meet(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let clock = "[data-testid='clock']";
    let gap = "[data-testid='group-gap']";
    flows::add_paper_player(dm, "Borin", "18", "30", "13").await?;
    flows::add_paper_player(dm, "Aria", "12", "20", "11").await?;
    dm.click_text("[data-testid='entity-row']", "Aria").await?;
    dm.wait_text("[data-testid='entity-name']", "Aria").await?;
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-make-owner']").await?;
    dm.wait_text("[data-testid='share-owner']", "Bea owns this")
        .await?;
    dm.wait_idle().await?;
    dm.click("[data-testid='detail-close']").await?;
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;

    dm.click(clock).await?;
    dm.click("[data-testid='split-form'] summary").await?;
    dm.fill("[data-testid='split-name']", "Scouts").await?;
    dm.click("[data-testid='split-member'][aria-label='Aria']")
        .await?;
    dm.click("[data-testid='split-button']").await?;
    dm.wait_text("[data-testid='paused-with']", "Scouts: paused")
        .await
        .context("the overview says who waits")?;
    dm.click("[data-testid='popover-close']").await?;
    player
        .wait_text(clock, "Scouts: Day 0 00:00:00, paused")
        .await
        .context("a player sees that their group waits")?;

    // The party fights a round while the scouts stand still.
    fight(dm, "15").await?;
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_text(clock, "Party: Day 0 00:00:06").await?;
    dm.wait_idle().await?;
    dm.click(clock).await?;
    dm.wait_text(gap, "1 round behind")
        .await
        .context("the DM sees how far apart they are")?;
    dm.click("[data-testid='group-switch']").await?;
    dm.wait_text(clock, "Scouts: Day 0 00:00:00").await?;
    dm.wait_count("[data-testid='initiative-row']", 0)
        .await
        .context("the scouts are not in that battle")?;

    // The scouts have a fight of their own, which their player follows.
    fight(dm, "9").await?;
    player
        .wait_text("[data-testid='turn-text']", "Your turn")
        .await
        .context("a player follows the battle of their group")?;
    let news = "[data-testid='battle-news']";
    dm.wait_text(news, "Party: 1 round ahead, in another battle")
        .await
        .context("the battle knows of the other one")?;
    dm.wait_count("[data-testid='battle-join']", 0).await?;
    dm.click("[data-testid='battle-switch']").await?;
    dm.wait_text(news, "Scouts: 1 round behind, in another battle")
        .await
        .context("the DM reads whose round is next")?;
    player
        .wait_count("[data-testid='turn-end']", 0)
        .await
        .context("a paused turn cannot end")?;
    dm.wait_idle().await?;
    dm.click("[data-testid='battle-switch']").await?;
    dm.wait_text(clock, "Scouts: Day 0 00:00:00").await?;
    dm.wait_idle().await?;
    dm.click(clock).await?;
    dm.wait_text(gap, "Arrive in 1 round").await?;
    dm.wait_attr("[data-testid='group-meet']", "disabled", "true")
        .await
        .context("nobody skips a round of a fight")?;
    dm.click("[data-testid='popover-close']").await?;
    player.show_detail("expanded").await?;
    let mine = "[data-testid='own-turn'] [data-testid='turn-box']";
    let reaction = format!("{mine}[data-part='reaction']");
    player
        .wait_count(mine, 4)
        .await
        .context("a player sees what is left of their turn")?;
    player.click(&reaction).await?;
    player.wait_attr(&reaction, "aria-pressed", "true").await?;
    player.wait_idle().await?;
    let end = "[data-testid='turn-end']";
    player
        .click(end)
        .await
        .context("a player ends their own turn")?;
    dm.wait_text(clock, "Scouts: Day 0 00:00:06").await?;
    dm.wait_idle().await?;
    player
        .wait_attr(&reaction, "aria-pressed", "false")
        .await
        .context("the next turn brings the reaction back")?;

    dm.wait_text(news, "Party: at the same time").await?;
    dm.click("[data-testid='battle-join']").await?;
    dm.wait_count("[data-testid='initiative-row']", 2)
        .await
        .context("two battles become one")?;
    dm.wait_count("[data-testid='paused-with']", 0).await?;
    player
        .wait_text(clock, "Day 0 00:00:06")
        .await
        .context("the player is back at the table")?;
    player
        .wait_text("[data-testid='turn-text']", "Your turn")
        .await?;
    let time = player.text(clock).await?;
    ensure!(!time.contains("Scouts"), "nobody is split any more: {time}");

    // Somebody in hiding comes next. The player learns only that they are done.
    dm.wait_idle().await?;
    let borin = card_id(dm, "Borin").await?;
    dm.click(&format!("{} summary", row(&borin, "initiative-more")))
        .await?;
    dm.click(&row(&borin, "initiative-hide")).await?;
    player
        .wait_count("[data-testid='initiative-row']", 1)
        .await?;
    player.click(end).await?;
    dm.wait_for(&row(&borin, "initiative-current")).await?;
    player
        .wait_text("[data-testid='turn-text']", "Your turn is over")
        .await
        .context("the turn is not theirs again")?;
    player.wait_count(end, 0).await?;
    dm.click("[data-testid='initiative-advance']").await?;
    player
        .wait_for(end)
        .await
        .context("their next turn comes")?;
    Ok(())
}

fn row(id: &str, testid: &str) -> String {
    format!("[data-testid='initiative-row'][data-entity-id='{id}'] [data-testid='{testid}']")
}

/// The id behind the desk card whose text contains `name`.
async fn card_id(browser: &Browser, name: &str) -> anyhow::Result<String> {
    browser
        .wait_text("[data-testid='entity-row']", name)
        .await?
        .attr("data-entity-id")
        .await?
        .with_context(|| format!("the card of {name} exposes its id"))
}

async fn filled_from_pdf(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = import_as_player(&player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-import-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

/// A player makes a character of a filled-in PDF, in the simple view.
async fn import_as_player(player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let import = async |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes)?;
        let path = path.to_str().context("the path is text")?;
        player.attach("[data-testid='import-sheet']", path).await
    };
    let notes = "[data-testid='import-notes']";
    let finding = "[data-testid='import-finding']";
    let keep = "[data-testid='keep-written']";
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    player.show_detail("simple").await?;

    flows::open_new(player, "new-character").await?;
    import("letter.pdf", b"%PDF-1.4").await?;
    player
        .wait_text("[data-testid='error']", "is not the official 2014 sheet")
        .await
        .context("another PDF is refused with a reason")?;
    player.click("[data-testid='error-dismiss']").await?;
    player.wait_idle().await?;

    import("mira.pdf", &flows::filled_in_sheet()).await?;
    player
        .wait_text(
            "[data-testid='entity-detail'] [data-testid='entity-name']",
            "Mira",
        )
        .await
        .context("the new character opens")?;
    player
        .wait_text("[data-testid='identity']", "Wizard 3")
        .await?;
    player
        .wait_text("[data-testid='unread']", "Level 1 slots: 3p | 2w")
        .await
        .context("a box that was not understood is listed with its text")?;
    player
        .wait_text("[data-testid='files']", "mira.pdf")
        .await
        .context("the PDF stays with the character")?;
    player.wait_idle().await?;

    // The calculated number counts until the written one is kept.
    let stats = "[data-testid='entity-detail'] .stat-row";
    let second = "[data-testid='slot-entry'][data-kind='spell-2']";
    player.wait_text(stats, "+2").await?;
    player.wait_text(second, "2/2").await?;
    // Two numbers are off, and two choices of the class are not on the sheet.
    player.wait_count(finding, 4).await?;
    for open in ["no subclass chosen", "0 spells known or prepared"] {
        player
            .wait_text(notes, open)
            .await
            .context("an open choice is listed")?;
    }
    player.click_text(keep, "Keep +3").await?;
    player
        .wait_text(stats, "+3")
        .await
        .context("the written initiative is on the sheet")?;
    player.wait_count(finding, 3).await?;
    player.wait_idle().await?;
    player.click_text(keep, "Keep 3").await?;
    player
        .wait_text(second, "3/3")
        .await
        .context("the written slots are on the sheet")?;
    player.wait_count(finding, 2).await?;
    player.wait_idle().await?;

    player.click("[data-testid='edit-button']").await?;
    player
        .wait_text(notes, "3p | 2w")
        .await
        .context("the list stays while the sheet is filled in")?;
    player.click("[data-testid='import-open']").await?;
    player
        .close_new_tab()
        .await
        .context("the PDF is one click away")?;
    player.click("[data-testid='edit-cancel']").await?;
    player.click("[data-testid='import-done']").await?;
    player.wait_count(notes, 0).await
}

async fn saved_as_pdf(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let folder = tempfile::tempdir()?;
    let mut player = Browser::launch_saving_to(journey.server().base_url(), folder.path()).await?;
    let result = save_and_open_again(&player, &invite_url, folder.path()).await;
    if result.is_err() {
        player.capture_failure("browser-export-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

async fn save_and_open_again(
    player: &Browser,
    invite_url: &str,
    folder: &Path,
) -> anyhow::Result<()> {
    let sheet = "[data-testid='entity-detail']";
    let import = async |path: &Path| {
        flows::open_new(player, "new-character").await?;
        let path = path.to_str().context("the path is text")?;
        player.attach("[data-testid='import-sheet']", path).await
    };
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    player.show_detail("simple").await?;
    let filled_in = folder.join("filled-in.pdf");
    std::fs::write(&filled_in, flows::filled_in_sheet())?;
    import(&filled_in).await?;
    player
        .wait_text("[data-testid='files']", "filled-in.pdf")
        .await?;
    player.wait_idle().await?;
    let mira = player
        .wait_attr_change(sheet, "data-entity-id", "")
        .await?
        .attr("data-entity-id")
        .await?
        .context("the sheet has an id")?;

    player.click("[data-testid='save-pdf']").await?;
    player
        .wait_text("[data-testid='left-out']", "filled-in.pdf")
        .await
        .context("the list says that the attached file is not in the PDF")?;
    let saved = folder.join("Mira.pdf");
    let pdf = flows::downloaded(&saved).await?;
    let read = CharacterFile::from_pdf(&PdfFile::read(&pdf)?)?;
    let character = read.context("the PDF carries the character")?.file;
    ensure!(character.character().name == "Mira", "it is another one");
    player.click("[data-testid='left-out-done']").await?;
    player.wait_count("[data-testid='left-out']", 0).await?;

    // Mira is still there, so the player says that this is a second one.
    import(&saved).await?;
    player
        .wait_text("[data-testid='already-here']", "Mira is already")
        .await?;
    player.click("[data-testid='import-second']").await?;
    player
        .wait_attr_change(sheet, "data-entity-id", &mira)
        .await
        .context("the character from the file opens")?;
    player
        .wait_text("[data-testid='identity']", "Wizard 3")
        .await?;
    player
        .wait_text("[data-testid='files']", "Mira.pdf")
        .await
        .context("the PDF stays with the character")?;
    player.wait_idle().await
}

/// A character changes in the campaign and in its PDF, and the player brings
/// the two together.
async fn updated_from_pdf(journey: &mut Journey) -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let base_url = journey.server().base_url();
    let mut browser = Browser::launch_saving_to(base_url, folder.path()).await?;
    let result = update(&browser, journey.server().token(), folder.path()).await;
    if result.is_err() {
        browser.capture_failure("browser-update-sheet").await;
    }
    let shutdown = browser.shutdown().await;
    result?;
    shutdown
}

async fn update(browser: &Browser, token: &str, folder: &Path) -> anyhow::Result<()> {
    let name = "[data-testid='entity-name']";
    let question = "[data-testid='update-question']";
    let taken = "[data-testid='update-taken']";
    let coins = "[data-testid='coins']";
    let confirm = "[data-testid='update-confirm']";
    let import = async |path: &Path| {
        flows::open_new(browser, "new-character").await?;
        let path = path.to_str().context("the path is text")?;
        browser.attach("[data-testid='import-sheet']", path).await?;
        browser.click("[data-testid='import-update']").await
    };
    browser.enter_simple_campaign(token).await?;
    flows::create_character(browser, &Character::new("Aria").class("Wizard").level(3)).await?;
    browser.click("[data-testid='save-pdf']").await?;
    let saved = folder.join("Aria.pdf");
    let pdf = flows::downloaded(&saved).await?;
    browser.wait_idle().await?;

    // Outside, Aria gets another name and some coins; here she gets others.
    let read = CharacterFile::from_pdf(&PdfFile::read(&pdf)?)?;
    let file = read.context("the PDF carries the character")?.file;
    let mut outside = file.character().clone();
    outside.name = "Aria the Bold".to_owned();
    outside.body.coins.gp = 7;
    let changed = file.changed(outside, UnixTime::from_seconds(4_000_000_000));
    let path = folder.join("Aria the Bold.pdf");
    std::fs::write(&path, changed.to_pdf(&EmptyReference)?)?;
    flows::write_box(browser, "coin-gp", "50").await?;
    browser.wait_text(coins, "50").await?;

    import(&path).await?;
    browser
        .wait_text(taken, "Name - Aria to Aria the Bold")
        .await
        .context("what only the PDF changed needs no question")?;
    browser.wait_count(taken, 1).await?;
    browser.wait_count(question, 1).await?;
    browser
        .wait_text("[data-testid='update-campaign']", "50 gp")
        .await?;
    browser
        .wait_attr("[data-testid='update-campaign']", "aria-pressed", "true")
        .await
        .context("the campaign's side stays until the player picks")?;
    browser
        .click_text("[data-testid='update-file']", "7 gp")
        .await?;
    browser.click(confirm).await?;
    browser.wait_text(name, "Aria the Bold").await?;
    browser.wait_count("[data-testid='update']", 0).await?;
    browser
        .wait_text("[data-testid='files']", "Before the update.pdf")
        .await
        .context("the old sheet is kept")?;
    browser.wait_idle().await?;
    browser.wait_text(coins, "7").await?;

    // The same file again brings nothing, unless everything is taken.
    flows::write_box(browser, "coin-gp", "9").await?;
    browser.wait_text(coins, "9").await?;
    import(&path).await?;
    browser.wait_for("[data-testid='update-nothing']").await?;
    browser.wait_attr(confirm, "disabled", "true").await?;
    browser.click("[data-testid='update-everything']").await?;
    browser.wait_text(taken, "Coins - 9 gp to 7 gp").await?;
    browser.wait_count(question, 0).await?;
    let findings = browser.audit().await?;
    ensure!(findings.is_empty(), "the form: {findings:?}");
    browser.click("[data-testid='update-cancel']").await?;
    browser.wait_count("[data-testid='update']", 0).await?;
    browser.wait_text(coins, "9").await?;
    browser.wait_idle().await
}

/// The page a player opens from disk; there is no server in this journey.
fn builder_page() -> anyhow::Result<String> {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist-page/index.html");
    let page = page
        .canonicalize()
        .context("the character builder is not built; run `just builder-build`")?;
    Ok(format!("file://{}", page.display()))
}

async fn builder(browser: &Browser, folder: &Path) -> anyhow::Result<()> {
    let name = "[data-testid='entity-name']";
    let unsaved = "[data-testid='unsaved']";
    let shell = "[data-testid='shell']";

    browser.click("[data-testid='first-character']").await?;
    browser.click("[data-testid='character-by-hand']").await?;
    let hero = Character::new("Aria")
        .class("Wizard")
        .level(3)
        .max_hp(17)
        .abilities("8,14,14,18,12,10");
    flows::fill_in_character(browser, &hero).await?;
    for absent in [
        "clock",
        "files",
        "screen-log",
        "screen-papers",
        "share",
        "sign-out-button",
    ] {
        ensure!(
            browser.count(&format!("[data-testid='{absent}']")).await? == 0,
            "the builder shows {absent}, which needs a server"
        );
    }
    browser
        .wait_for(unsaved)
        .await
        .context("a new character is in no PDF")?;

    browser.click("[data-testid='save-pdf']").await?;
    let saved = folder.join("Aria.pdf");
    let pdf = flows::downloaded(&saved).await?;
    let read = CharacterFile::from_pdf(&PdfFile::read(&pdf)?)?;
    let character = read.context("the PDF carries the character")?.file;
    ensure!(character.character().name == "Aria", "it is another one");
    browser
        .wait_count(unsaved, 0)
        .await
        .context("the PDF has the last changes")?;

    browser.click("[data-testid='duplicate-button']").await?;
    browser.wait_text(name, "Aria (copy)").await?;
    browser.wait_for(unsaved).await?;
    let address = browser.current_url().await?;
    ensure!(
        address.contains("#/play/sheet/"),
        "{address} names no sheet"
    );

    browser.open("about:blank").await?;
    browser.open(&address).await?;
    browser
        .wait_text(name, "Aria (copy)")
        .await
        .context("the characters and the address are there on the next visit")?;
    browser.wait_count("[data-testid='entity-row']", 2).await?;

    // Aria is still there, so the file makes a third one.
    browser
        .click("[data-testid='new-character-button']")
        .await?;
    let path = saved.to_str().context("the path is text")?;
    browser.attach("[data-testid='import-sheet']", path).await?;
    browser.wait_count("[data-testid='entity-row']", 3).await?;
    browser.wait_idle().await?;
    browser.wait_text(name, "Aria").await?;
    browser.wait_attr(shell, "data-error", "false").await?;

    browser.click("[data-testid='screen-reference']").await?;
    browser
        .fill("[data-testid='reference-search']", "fireball")
        .await?;
    browser
        .click("[data-testid='reference-search-button']")
        .await?;
    browser
        .click_text("[data-testid='reference-hit']", "Fireball")
        .await?;
    browser
        .wait_text("[data-testid='reference-text']", "8d6")
        .await
        .context("the rules are inside the page")?;
    browser.click("[data-testid='about'] summary").await?;
    browser
        .wait_text("[data-testid='about']", "Wizards of the Coast")
        .await
        .context("the page names whose rules these are")
        .map(drop)
}

async fn builder_on_a_phone(browser: &Browser) -> anyhow::Result<()> {
    browser.wait_for("[data-testid='first-character']").await?;
    let mut found = browser.audit().await?;
    browser.click("[data-testid='first-character']").await?;
    browser.click("[data-testid='character-by-hand']").await?;
    let hero = Character::new("Aria of the Very Long Name").class("Wizard");
    flows::fill_in_character(browser, &hero).await?;
    browser.show_detail("expanded").await?;
    browser.click("[data-testid='level-up-button']").await?;
    browser
        .wait_for("[data-testid='level-up-spell-list']")
        .await
        .context("the page plans a level")?;
    browser.wait_idle().await?;
    found.extend(browser.audit().await?);
    browser.click("[data-testid='level-up-cancel']").await?;

    browser
        .click("[data-testid='new-character-button']")
        .await?;
    browser.click("[data-testid='character-guided']").await?;
    for page in ["Race", "Class", "Scores", "Background", "Equipment"] {
        guide_page(browser, page).await?;
        browser.wait_idle().await?;
        found.extend(browser.audit().await?);
    }
    browser.click("[data-testid='popover-close']").await?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await?;
    browser.click("[data-testid='about'] summary").await?;
    found.extend(browser.audit().await?);
    ensure!(found.is_empty(), "{}", found.join("\n"));
    Ok(())
}

async fn attached_files(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = attach_and_share(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-files-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

/// The DM adds files to a letter and shares it; the player reads them.
async fn attach_and_share(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let picture_drawn = "const picture = document.querySelector(\"[data-testid='pack-picture']\"); \
                         return picture !== null && picture.naturalWidth === 160;";
    let pictures = "[data-testid='pack-picture']";
    let folder = tempfile::tempdir()?;
    let picture = std::fs::read(PICTURE)?;
    for (name, bytes) in [
        ("The map.png", picture.as_slice()),
        ("story.md", b"# Born at sea\n\n- one\n- two"),
        ("sheet.pdf", b"%PDF-1.4"),
    ] {
        std::fs::write(folder.path().join(name), bytes)?;
    }
    let add = async |name: &str| {
        let path = folder.path().join(name);
        let path = path.to_str().context("the path is text")?;
        dm.attach("[data-testid='file-input']", path).await?;
        dm.wait_text("[data-testid='files']", name)
            .await
            .with_context(|| format!("{name} is on the page"))?;
        dm.wait_idle().await
    };

    flows::create_page(dm, "Letter", "Dear Bea", true).await?;
    add("The map.png").await?;
    dm.wait_js(picture_drawn)
        .await
        .context("an attached picture shows under the text")?;
    add("story.md").await?;
    add("sheet.pdf").await?;
    dm.wait_count("[data-testid='file']", 3).await?;
    dm.click_text("[data-testid='file-open']", "sheet.pdf")
        .await?;
    dm.close_new_tab()
        .await
        .context("a PDF opens in its own tab")?;

    // The text can place the picture; it then shows there and only there.
    dm.click("[data-testid='edit-button']").await?;
    ensure!(
        dm.count("[data-testid='file-input']").await? == 0,
        "a file can be added while the page is edited"
    );
    let embed = dm.text("[data-testid='file-embed']").await?;
    dm.fill("[data-testid='edit-text']", &format!("Dear Bea {embed}"))
        .await?;
    dm.click("[data-testid='edit-save']").await?;
    dm.wait_for(&format!(
        "[data-testid='entity-detail'] .content-text {pictures}"
    ))
    .await
    .context("the text shows the picture")?;
    dm.wait_count(pictures, 1).await?;
    dm.wait_idle().await?;

    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-read']").await?;
    dm.wait_idle().await?;
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    flows::show_screen(player, "papers").await?;
    player
        .click_text("[data-testid='entity-row']", "Letter")
        .await?;
    player
        .wait_js(picture_drawn)
        .await
        .context("the player sees the picture")?;
    ensure!(
        player.count("[data-testid='file-input']").await? == 0
            && player.count("[data-testid='file-remove-button']").await? == 0,
        "a reader can change the files"
    );
    player.click("[data-testid='file-text'] summary").await?;
    player
        .wait_text("[data-testid='file-text'] h4", "Born at sea")
        .await
        .context("a text file opens in the page, with its formatting")?;

    // Files go one by one, after a question.
    dm.scroll_to("[data-testid='files']").await?;
    dm.click("[data-testid='file-remove-button']").await?;
    dm.wait_text("[data-testid='files']", "Delete The map.png for good?")
        .await?;
    dm.click("[data-testid='file-remove-confirm']").await?;
    dm.wait_count("[data-testid='file']", 2).await?;
    player
        .wait_count("[data-testid='file']", 2)
        .await
        .context("the file is gone for the player as well")
}

async fn overview_actions(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::add_paper_player(browser, "Aria", "12", "20", "11").await?;
    flows::add_paper_player(browser, "Borin", "18", "30", "13").await?;
    let aria = card_id(browser, "Aria").await?;
    let borin = card_id(browser, "Borin").await?;
    if browser.count("[data-testid='detail-close']").await? > 0 {
        browser.click("[data-testid='detail-close']").await?;
    }
    let card = |id: &str, part: &str| {
        format!("[data-testid='desk-card'][data-entity-id='{id}'] [data-testid='{part}']")
    };

    // One creature, straight from its card, which stays closed.
    browser
        .fill(&card(&aria, "card-hp"), &format!("5{ENTER}"))
        .await?;
    browser
        .wait_text(&card(&aria, "overview-hp"), "15/20")
        .await
        .context("a plain number on a card deals damage")?;
    browser
        .fill(&card(&aria, "card-hp"), &format!("+2{ENTER}"))
        .await?;
    browser
        .wait_text(&card(&aria, "overview-hp"), "17/20")
        .await
        .context("a plus on a card heals")?;
    ensure!(
        browser.count("[data-testid='detail-panel']").await? == 0,
        "writing on a card opens its sheet"
    );

    // Everyone who is selected, without a battle.
    browser.click(&card(&aria, "card-select")).await?;
    browser.click(&card(&borin, "card-select")).await?;
    browser
        .wait_text("[data-testid='selection-names']", "2 selected")
        .await?;
    browser
        .fill("[data-testid='selection-amount']", "4")
        .await?;
    browser.click("[data-testid='selection-damage']").await?;
    browser
        .wait_text(&card(&aria, "overview-hp"), "13/20")
        .await?;
    browser
        .wait_text(&card(&borin, "overview-hp"), "26/30")
        .await
        .context("the damage reaches everyone selected")?;
    browser.wait_idle().await?;

    // The same people get an item from the rules.
    let form = |part: &str| format!("[data-testid='give-form'] [data-testid='{part}']");
    browser.click("[data-testid='selection-give']").await?;
    let names = browser.wait_text(&form("give-names"), "Aria").await?;
    ensure!(
        names.text().await?.contains("Borin"),
        "the form names everyone who gets the item"
    );
    browser.fill(&form("item-search"), "longsword").await?;
    browser.click(&form("item-search-button")).await?;
    browser.click_text(&form("item-hit"), "Longsword").await?;
    browser
        .wait_text(&form("item-reference"), "item/longsword")
        .await?;
    browser.click(&form("give-button")).await?;
    browser
        .wait_count("[data-testid='shade']", 0)
        .await
        .context("the form closes once the item is given")?;
    browser.wait_idle().await?;
    for (id, name) in [(&aria, "Aria"), (&borin, "Borin")] {
        browser.click(&card(id, "entity-row")).await?;
        browser
            .wait_text("[data-testid='entity-name']", name)
            .await?;
        browser
            .wait_text("[data-testid='inventory-item-link']", "Longsword")
            .await
            .with_context(|| format!("{name} has the sword, linked to its entry"))?;
        browser
            .wait_count("[data-testid='inventory-row']", 1)
            .await
            .with_context(|| format!("{name} got one sword"))?;
    }
    browser.click("[data-testid='selection-none']").await?;
    browser
        .wait_count("[data-testid='selection-bar']", 0)
        .await?;

    // Text kept somewhere else is one press away.
    flows::create_page(
        browser,
        "Backstory",
        "Borin: https://example.com/borin_story.pdf.",
        false,
    )
    .await?;
    browser
        .wait_attr(
            "[data-testid='entity-detail'] .content-text a",
            "href",
            "https://example.com/borin_story.pdf",
        )
        .await
        .context("a pasted web address becomes a link")?;
    Ok(())
}

async fn document_editing(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;

    // A note keeps unsaved text while another document is open.
    flows::create_page(browser, "Plot", "The baron lies.", false).await?;
    browser.click("[data-testid='edit-button']").await?;
    browser
        .fill("[data-testid='edit-text']", "The baron is a doppelganger.")
        .await?;
    flows::add_paper_player(browser, "Borin", "18", "30", "13").await?;
    browser
        .click_text("[data-testid='entity-row']", "Borin")
        .await?;
    browser
        .wait_text("[data-testid='entity-name']", "Borin")
        .await?;
    flows::show_screen(browser, "papers").await?;
    browser
        .click_text("[data-testid='entity-row']", "Plot")
        .await?;
    browser
        .wait_text("[data-testid='entity-name']", "Plot")
        .await?;
    let kept = browser.input_value("[data-testid='edit-text']").await?;
    ensure!(
        kept == "The baron is a doppelganger.",
        "the unsaved text was lost: {kept}"
    );
    browser
        .fill("[data-testid='edit-name']", "Plot twist")
        .await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text("[data-testid='entity-name']", "Plot twist")
        .await
        .context("the note is renamed")?;
    browser
        .wait_text("[data-testid='entity-detail']", "doppelganger")
        .await
        .context("the note has its new text")?;

    // A sheet: only the changed fields are written, AC as an override.
    flows::show_screen(browser, "home").await?;
    browser
        .click_text("[data-testid='entity-row']", "Borin")
        .await?;
    browser
        .wait_text("[data-testid='ac-value']", "18")
        .await
        .context("the sheet shows the entered armor class")?;
    browser.click("[data-testid='edit-button']").await?;
    browser.fill("[data-testid='edit-ac']", "20").await?;
    browser.fill("[data-testid='edit-max-hp']", "38").await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text("[data-testid='ac-value']", "20")
        .await
        .context("the new armor class shows")?;
    browser
        .wait_text("[data-testid='hp-value']", "38/38")
        .await
        .context("an unhurt character stays unhurt")?;
    browser
        .wait_count("[data-testid='sheet-edit-form']", 0)
        .await
        .context("the form closes once it is saved")?;

    // The paper sheet needs no expanded control.
    browser.show_detail("simple").await?;
    fill_paper_boxes(browser).await?;
    browser.show_detail("expanded").await?;

    // Deleting asks first.
    browser.click("[data-testid='delete-button']").await?;
    browser.click("[data-testid='delete-keep']").await?;
    browser.click("[data-testid='delete-button']").await?;
    browser.click("[data-testid='delete-confirm']").await?;
    browser
        .wait_count("[data-testid='entity-detail']", 0)
        .await
        .context("a deleted document closes")?;
    browser
        .wait_count("[data-testid='entity-row']", 0)
        .await
        .context("nobody is left on the overview")?;

    // Fallen monsters are cleared once they are out of the battle.
    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    flows::add_goblins_to_battle(browser, "2").await?;
    let first = card_id(browser, "Goblin 1").await?;
    browser
        .fill(&row(&first, "initiative-hp"), &format!("9{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&first, "overview-hp"), "0/7")
        .await?;
    ensure!(
        browser.count("[data-testid='clear-fallen-button']").await? == 0,
        "a creature in the battle must not be offered for clearing"
    );
    browser.click("[data-testid='initiative-advance']").await?;
    browser.wait_idle().await?;
    browser.click("[data-testid='initiative-clear']").await?;
    browser.wait_idle().await?;
    browser
        .click("[data-testid='clear-fallen-button']")
        .await
        .context("the fallen goblin can be cleared")?;
    browser
        .click("[data-testid='clear-fallen-confirm']")
        .await?;
    browser
        .wait_count("[data-testid='entity-row']", 1)
        .await
        .context("the living goblin stays")?;
    Ok(())
}

/// Fills boxes from every part of the sheet form and reads them on the sheet.
async fn fill_paper_boxes(browser: &Browser) -> anyhow::Result<()> {
    browser.click("[data-testid='edit-button']").await?;
    browser.click("[data-testid='edit-class-add']").await?;
    browser
        .fill("[data-testid='edit-class']", "Fighter")
        .await?;
    browser.fill("[data-testid='edit-level']", "3").await?;
    browser.fill("[data-testid='edit-race']", "el").await?;
    browser
        .click_text("[data-testid='link-hit']", "Elf")
        .await
        .context("typing offers the matching race")?;
    browser
        .fill("[data-testid='edit-background']", "Sailor")
        .await?;
    browser.click("[data-testid='edit-skill-mark']").await?;
    browser
        .fill("[data-testid='edit-experience']", "900")
        .await?;
    browser
        .fill("[data-testid='edit-languages']", "Common, Dwarvish")
        .await?;
    browser
        .fill("[data-testid='edit-bonds']", "The clan forge")
        .await?;
    browser
        .fill(
            "[data-testid='edit-backstory']",
            "All of it: https://example.com/borin_story.pdf",
        )
        .await?;
    browser.click("[data-testid='edit-save']").await?;
    for (part, text) in [
        ("identity", "Fighter 3"),
        ("identity", "Elf"),
        ("identity", "Sailor"),
        ("identity", "900"),
        ("traits", "Common, Dwarvish"),
        ("story", "The clan forge"),
    ] {
        browser
            .wait_text(&format!("[data-testid='{part}']"), text)
            .await
            .with_context(|| format!("the sheet shows {text}"))?;
    }
    browser
        .wait_attr(
            "[data-testid='story'] a",
            "href",
            "https://example.com/borin_story.pdf",
        )
        .await
        .context("a web address in the backstory is a link")?;

    browser
        .wait_for("[data-stat='skill.acrobatics'] .mark.filled")
        .await
        .context("a pressed skill is proficient")?;
    browser
        .click_text("[data-testid='paper-link']", "Elf")
        .await
        .context("a picked race opens its entry")?;
    browser
        .wait_text("[data-testid='reference-text']", "otherworldly grace")
        .await?;
    flows::show_screen(browser, "home").await?;

    // What changes in play is written on the sheet itself, without Edit.
    for (place, written, shown) in [
        ("coin-gp", "15", "15"),
        ("coin-gp", "-4", "11"),
        ("hp-value", "20", "20/38"),
        ("hp-value", "-5", "15/38"),
        ("hp-value", "+3", "18/38"),
        ("temp-hp-value", "6", "6"),
        ("temp-hp-value", "2", "2"),
        ("exhaustion-value", "1", "1"),
        ("exhaustion-value", "0", "0"),
        ("temp-hp-value", "0", "0"),
        ("hp-value", "38", "38/38"),
    ] {
        flows::write_box(browser, place, written).await?;
        browser
            .wait_text(&format!("[data-testid='{place}']"), shown)
            .await
            .with_context(|| format!("{written} in {place} gives {shown}"))?;
    }
    // The fourth level of exhaustion counts, and is gone without a trace.
    flows::write_box(browser, "exhaustion-value", "4").await?;
    browser
        .wait_text("[data-testid='hp-value']", "19/19")
        .await
        .context("it halves the maximum")?;
    browser
        .wait_text(
            "[data-testid='exhaustion-text']",
            "half the hit point maximum",
        )
        .await
        .context("the sheet says what the level does")?;
    browser
        .wait_text("[data-testid='stat-row'] .hint", "DIS.")
        .await
        .context("initiative is a check")?;
    flows::write_box(browser, "exhaustion-value", "0").await?;
    browser
        .wait_text("[data-testid='hp-value']", "19/38")
        .await
        .context("the maximum is back and nobody is healed by it")?;
    browser
        .wait_count("[data-testid='exhaustion-text']", 0)
        .await?;
    ensure!(
        browser.count("[data-testid='lower-max-button']").await? == 0,
        "keeping track of a lowered maximum is for the expanded view"
    );
    // Inspiration is given with Edit and used up on the sheet.
    browser.click("[data-testid='edit-button']").await?;
    browser.click("[data-testid='edit-inspiration']").await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_attr("[data-testid='inspiration']", "aria-pressed", "true")
        .await
        .context("Edit gives inspiration")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='inspiration']").await?;
    browser
        .wait_attr("[data-testid='inspiration']", "aria-pressed", "false")
        .await
        .context("a click on the sheet uses it")?;
    browser.wait_idle().await?;
    ensure!(
        browser
            .optional_attr("[data-testid='inspiration']", "disabled")
            .await?
            .is_some(),
        "the sheet gives inspiration"
    );

    // The class brings its hit dice, and a level more brings one more.
    let dice = "[data-testid='slot-entry'][data-kind='hit-10']";
    browser.wait_text(dice, "3/3").await?;
    browser.click("[data-testid='hit-die-spend']").await?;
    browser.fill("[data-testid='hit-die-shown']", "7").await?;
    browser.click("[data-testid='hit-die-enter']").await?;
    browser
        .wait_text("[data-testid='roll-slip']", "Hit die d10")
        .await
        .context("the die that somebody rolled counts")?;
    browser
        .wait_text(dice, "2/3")
        .await
        .context("the rolled die is spent")?;
    browser.wait_idle().await?;
    browser
        .click(&format!("{dice} [data-testid='box-spend']"))
        .await?;
    browser.wait_text(dice, "1/3").await?;
    browser.wait_idle().await?;
    browser.click("[data-testid='edit-button']").await?;
    browser.fill("[data-testid='edit-level']", "4").await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text(dice, "2/4")
        .await
        .context("a new level adds a hit die and keeps the spent ones spent")?;
    browser.wait_idle().await?;

    // Every number of a check rolls it.
    for (button, slip) in [
        ("[data-stat='skill.stealth']", "Stealth"),
        ("[data-stat='save.dex']", "DEX save"),
        ("[data-testid='ability-roll']", "STR check"),
    ] {
        browser.click(button).await?;
        browser
            .wait_text("[data-testid='roll-slip']", slip)
            .await
            .with_context(|| format!("{slip} is rolled"))?;
        browser
            .wait_js(
                "const slip = document.querySelector(\"[data-testid='roll-slip']\");
                 return getComputedStyle(slip).visibility === 'visible';",
            )
            .await
            .with_context(|| format!("the result of {slip} shows"))?;
        // Skip to the end of its fading, as if the next roll came much later.
        browser
            .wait_js(
                "document.querySelector(\"[data-testid='roll-slip']\")
                     .getAnimations().forEach((fading) => fading.finish());
                 return true;",
            )
            .await?;
        browser.wait_idle().await?;
    }
    flows::show_screen(browser, "log").await?;
    browser
        .wait_text("[data-testid='feed-panel']", "Stealth")
        .await
        .context("the log names the skill")?;
    flows::show_screen(browser, "home").await?;

    // Attacks and features are written on the sheet itself.
    browser.click("[data-testid='attack-add'] summary").await?;
    browser
        .fill("[data-testid='attack-form-name']", "Handaxe")
        .await?;
    browser
        .fill("[data-testid='attack-form-bonus']", "5")
        .await?;
    browser
        .fill("[data-testid='attack-form-damage']", "1d6+3 slashing")
        .await?;
    browser.click("[data-testid='attack-form-save']").await?;
    browser
        .wait_text("[data-testid='manual-attack-row']", "+5")
        .await
        .context("the attack is on the sheet")?;
    browser.wait_idle().await?;
    for (button, slip) in [
        ("manual-attack-bonus", "Handaxe, to hit"),
        ("manual-attack-damage", "Handaxe, damage"),
    ] {
        browser.click(&format!("[data-testid='{button}']")).await?;
        browser
            .wait_text("[data-testid='roll-slip']", slip)
            .await
            .with_context(|| format!("{slip} is rolled"))?;
        browser.wait_idle().await?;
    }
    browser.click("[data-testid='feature-add'] summary").await?;
    browser
        .fill(
            "[data-testid='feature-add'] [data-testid='feature-form-name']",
            "Lucky",
        )
        .await?;
    browser
        .fill(
            "[data-testid='feature-add'] [data-testid='feature-form-text']",
            "Roll another d20 and choose.",
        )
        .await?;
    browser
        .click("[data-testid='feature-add'] [data-testid='feature-form-save']")
        .await?;
    browser
        .wait_text("[data-testid='feature-entry']", "Lucky")
        .await
        .context("the feature is on the sheet")?;
    browser.wait_idle().await?;
    let listed = browser.count("[data-testid='feature-entry']").await?;
    ensure!(listed > 1, "the features of the class are gone");
    browser
        .click("[data-testid='feature-edit'] summary")
        .await?;
    browser.click("[data-testid='feature-remove']").await?;
    browser
        .wait_count("[data-testid='feature-entry']", listed - 1)
        .await
        .context("a class feature can be removed")?;
    Ok(())
}

async fn simple_view(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser
        .enter_simple_campaign(journey.server().token())
        .await?;
    browser
        .wait_attr("[data-testid='shell']", "data-detail", "simple")
        .await
        .context("a new browser starts with the simple view")?;

    // A whole battle without the expanded view.
    flows::add_paper_player(browser, "Borin", "18", "30", "13").await?;
    let borin = card_id(browser, "Borin").await?;
    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    // The app does not roll unless it is told to.
    browser.click("[data-testid='initiative-pick']").await?;
    browser.click("[data-testid='initiative-add']").await?;
    browser
        .wait_text("[data-testid='error']", "type the initiative of Borin")
        .await
        .context("a missing number is asked for")?;
    browser.click("[data-testid='error-dismiss']").await?;
    browser
        .fill("[data-testid='initiative-add-value']", "40")
        .await?;
    browser.click("[data-testid='initiative-add']").await?;
    flows::add_goblins_to_battle(browser, "1").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 2)
        .await?;
    let goblin = card_id(browser, "Goblin").await?;
    browser.click("[data-testid='initiative-advance']").await?;
    browser
        .wait_for(&row(&borin, "initiative-current"))
        .await
        .context("the row shows whose turn it is")?;
    browser
        .fill(&row(&goblin, "initiative-hp"), &format!("3{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&goblin, "overview-hp"), "4/7")
        .await?;
    for hidden in [
        "turn-boxes",
        "initiative-select",
        "card-select",
        "give-form",
        "turn-card",
        "clock-form",
        "packs-form",
        "new-entry",
        "entry-text-form",
        "entry-file-form",
        "edit-file-form",
        "reference-edit",
    ] {
        ensure!(
            browser.count(&format!("[data-testid='{hidden}']")).await? == 0,
            "the simple view shows {hidden}"
        );
    }

    browser.click("[data-testid='new-button']").await?;
    browser.wait_for("[data-testid='new-page']").await?;
    ensure!(
        browser.count("[data-testid='new-entry']").await? == 0,
        "writing for a pack is for the expanded view"
    );
    browser.click("[data-testid='popover-close']").await?;

    // Death saves are on the paper sheet, so their boxes are here too.
    browser
        .fill(&row(&borin, "initiative-hp"), &format!("30{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&borin, "life-state"), "dying")
        .await
        .context("the simple view says that a player is down")?;
    browser.click(&row(&borin, "death-failure")).await?;
    browser
        .wait_attr(&row(&borin, "death-failure"), "aria-pressed", "true")
        .await
        .context("a death save can be ticked in the simple view")?;
    browser.wait_idle().await?;

    // Switching keeps the battle, and a status set there stays visible.
    browser.show_detail("expanded").await?;
    browser.click(&row(&goblin, "initiative-select")).await?;
    browser.fill("[data-testid='status-name']", "Prone").await?;
    browser.click("[data-testid='status-add']").await?;
    browser
        .wait_text(&row(&goblin, "status-chip"), "Prone")
        .await?;
    browser.wait_idle().await?;
    browser.show_detail("simple").await?;
    browser
        .wait_text(&row(&goblin, "status-chip"), "Prone")
        .await
        .context("a status in effect shows in the simple view")?;
    ensure!(
        browser.local_storage("localtt.detail").await?.as_deref() == Some("simple"),
        "the browser remembers the view"
    );

    // The expanded view was taller, and the row is now behind the top bar.
    browser.scroll_top().await?;
    browser.click(&row(&borin, "initiative-open")).await?;
    browser
        .wait_text("[data-testid='entity-name']", "Borin")
        .await?;
    browser
        .wait_for("[data-testid='edit-button']")
        .await
        .context("a sheet can be edited in the simple view")?;

    // What protects somebody is a fact that affects play.
    browser.click("[data-testid='edit-button']").await?;
    browser
        .fill("[data-testid='edit-resistances']", "poison")
        .await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text("[data-testid='traits']", "poison")
        .await
        .context("the simple view shows the resistances")?;
    browser.wait_idle().await?;

    // Every box of the paper sheet is there.
    browser
        .wait_count("[data-testid='saves'] [data-testid='check-row']", 6)
        .await
        .context("the simple view shows the saving throws")?;
    browser
        .wait_count("[data-testid='skills'] [data-testid='check-row']", 18)
        .await
        .context("the simple view shows the skills")?;
    browser
        .wait_text("[data-testid='passive-value']", "13")
        .await
        .context("the simple view shows the passive Perception")?;
    for paper in [
        "identity",
        "proficiency-value",
        "coins",
        "hit-dice",
        "attack-section",
        "inventory-section",
        "save-pdf",
    ] {
        browser
            .wait_for(&format!("[data-testid='{paper}']"))
            .await
            .with_context(|| format!("the simple view shows {paper}"))?;
    }
    browser
        .wait_for("[data-testid='detail-panel'] [data-testid='death-saves']")
        .await
        .context("the sheet shows the death saves")?;
    portrait(browser).await?;
    ensure!(
        browser.count("details.derived").await? == 0,
        "the simple view shows the derived values"
    );
    ensure!(
        browser.count("[data-testid='check-sheet']").await? == 0,
        "the simple view offers to check the sheet"
    );

    // New players need the two guided forms most, so they are here too.
    browser.click("[data-testid='level-up-button']").await?;
    browser
        .wait_for("[data-testid='level-up-class']")
        .await
        .context("a sheet without a class asks for one")?;
    browser.click("[data-testid='level-up-cancel']").await?;
    flows::open_new(browser, "new-character").await?;
    browser.click("[data-testid='character-guided']").await?;
    browser
        .wait_for("[data-testid='character-guide']")
        .await
        .context("a character is made step by step in the simple view")?;
    browser.click("[data-testid='popover-close']").await?;

    // Somebody who whispers is never missed for want of a view.
    flows::show_screen(browser, "talk").await?;
    browser
        .wait_for("[data-testid='talk-form']")
        .await
        .context("the simple view has the chat")?;
    flows::show_screen(browser, "home").await?;

    // The row is narrow now; its damage box must still be on the page.
    let inside = browser
        .fits_inside(
            &row(&goblin, "initiative-hp"),
            "[data-testid='initiative-panel']",
        )
        .await?;
    ensure!(inside, "the damage box leaves the narrow battle panel");
    Ok(())
}

/// A portrait goes on the open sheet, which then has a back.
async fn portrait(browser: &Browser) -> anyhow::Result<()> {
    let drawn = |place: &str| {
        format!(
            "const picture = document.querySelector(\"[data-testid='{place}'] img\"); \
             return picture !== null && picture.naturalWidth === 160;"
        )
    };
    let front = "[data-testid='detail-panel'] [data-testid='stat-row']";
    browser
        .attach("[data-testid='portrait-input']", PICTURE)
        .await?;
    browser
        .wait_js(&drawn("portrait"))
        .await
        .context("the picture shows small at the head of the sheet")?;
    browser.wait_idle().await?;
    ensure!(
        browser.count("[data-testid='portrait-input']").await? == 0
            && browser.count("[data-testid='pack-picture']").await? == 0,
        "the portrait shows once, and a second one is not asked for"
    );
    browser.click("[data-testid='portrait']").await?;
    browser
        .wait_js(&drawn("sheet-back"))
        .await
        .context("the back of the sheet has the whole picture")?;
    ensure!(
        browser.text(front).await?.is_empty(),
        "the front of the sheet shows beside its back"
    );
    browser.click("[data-testid='sheet-front']").await?;
    browser
        .wait_text(
            "[data-testid='detail-panel'] [data-testid='passive-value']",
            "13",
        )
        .await?;

    // The mark comes off, and the picture stays attached.
    browser.click("[data-testid='file-portrait']").await?;
    browser.wait_count("[data-testid='portrait']", 0).await?;
    browser
        .wait_for("[data-testid='files'] [data-testid='pack-picture']")
        .await
        .context("the picture stays among the files")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='file-portrait']").await?;
    browser
        .wait_for("[data-testid='portrait']")
        .await
        .context("an attached picture becomes the portrait")?;
    browser.wait_idle().await
}

async fn dm_battle(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;

    flows::add_paper_player(browser, "Borin", "18", "30", "13").await?;
    let borin = card_id(browser, "Borin").await?;
    browser
        .wait_text("[data-testid='entity-row']", "AC 18  PP 13")
        .await
        .context("the desk shows the values from the paper sheet")?;

    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    browser
        .fill("[data-testid='initiative-add-value']", "40")
        .await?;
    browser.click("[data-testid='initiative-add']").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 1)
        .await
        .context("the player joins with the number rolled at the table")?;
    flows::add_goblins_to_battle(browser, "2").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 3)
        .await
        .context("both goblins roll into the battle")?;
    let first = card_id(browser, "Goblin 1").await?;
    let second = card_id(browser, "Goblin 2").await?;

    browser.click("[data-testid='initiative-advance']").await?;
    browser
        .wait_text("[data-testid='turn-card']", "Borin")
        .await
        .context("the highest initiative acts first")?;

    // One creature, straight from its row.
    browser
        .fill(&row(&first, "initiative-hp"), &format!("3{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&first, "overview-hp"), "4/7")
        .await
        .context("a plain number deals damage")?;
    browser
        .fill(&row(&first, "initiative-hp"), &format!("+2{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&first, "overview-hp"), "6/7")
        .await
        .context("a plus heals")?;

    // Both goblins at once, one of them saved.
    browser.click(&row(&first, "initiative-select")).await?;
    browser.click(&row(&second, "initiative-select")).await?;
    browser.click(&row(&second, "initiative-saved")).await?;
    browser
        .fill("[data-testid='selection-amount']", "5")
        .await?;
    browser.click("[data-testid='selection-damage']").await?;
    browser
        .wait_text(&row(&first, "overview-hp"), "1/7")
        .await
        .context("a failed save takes the full amount")?;
    browser
        .wait_text(&row(&second, "overview-hp"), "5/7")
        .await
        .context("a successful save takes half, rounded down")?;

    // The same bite drains whoever failed the save.
    browser.click(&row(&second, "initiative-saved")).await?;
    browser
        .fill("[data-testid='selection-amount']", "2")
        .await?;
    browser.click("[data-testid='selection-lower']").await?;
    browser
        .wait_text(&row(&first, "overview-hp"), "1/5")
        .await
        .context("a failed save lowers the maximum")?;
    browser.wait_idle().await?;
    browser
        .wait_text(&row(&second, "overview-hp"), "5/7")
        .await
        .context("a successful save prevents it")?;

    browser.fill("[data-testid='status-name']", "Prone").await?;
    browser.fill("[data-testid='status-rounds']", "1").await?;
    browser.click("[data-testid='status-add']").await?;
    browser
        .wait_text(&row(&second, "status-chip"), "1 rd")
        .await
        .context("a status shows how long it lasts")?;

    // Concentration survives until the DM settles the save.
    browser.click(&row(&borin, "initiative-select")).await?;
    browser.fill("[data-testid='status-name']", "Bless").await?;
    browser
        .click("[data-testid='status-concentration']")
        .await?;
    browser.click("[data-testid='status-add']").await?;
    browser
        .wait_text(&row(&borin, "status-chip"), "Bless")
        .await
        .context("the concentration is on the row")?;
    browser
        .fill(&row(&borin, "initiative-hp"), &format!("24{ENTER}"))
        .await?;
    browser
        .wait_text("[data-testid='concentration-prompt']", "DC 12")
        .await
        .context("damage asks for a concentration save")?;
    browser
        .fill("[data-testid='concentration-total']", "9")
        .await?;
    browser.click("[data-testid='concentration-enter']").await?;
    browser
        .wait_text("[data-testid='concentration-prompt']", "9 against DC 12")
        .await
        .context("the save of the player counts against the DC")?;
    browser.click("[data-testid='concentration-end']").await?;
    browser
        .wait_count(&row(&borin, "status-chip"), 0)
        .await
        .context("ending concentration removes its status")?;

    browser
        .fill(&row(&borin, "initiative-hp"), &format!("10{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&borin, "life-state"), "dying")
        .await
        .context("a player without hit points is dying")?;
    browser.click(&row(&borin, "death-failure")).await?;
    browser
        .wait_attr(&row(&borin, "death-failure"), "aria-pressed", "true")
        .await
        .context("a downed player tracks death saves")?;
    let third = |testid: &str| format!("{}:nth-of-type(3)", row(&borin, testid));
    browser.click(&third("death-success")).await?;
    browser
        .wait_text(&row(&borin, "life-state"), "stable")
        .await
        .context("three successes stabilise")?;
    browser
        .fill(&row(&borin, "initiative-hp"), &format!("1{ENTER}"))
        .await?;
    browser
        .wait_text(&row(&borin, "life-state"), "dying")
        .await
        .context("a hit on a stable player starts the dying over")?;

    // A full round moves the clock and ends the one-round status.
    for name in ["Goblin", "Goblin", "Borin"] {
        let before = browser
            .optional_attr("[data-testid='turn-card']", "data-entity-id")
            .await?
            .context("the turn card names its creature")?;
        browser.click("[data-testid='initiative-advance']").await?;
        browser
            .wait_attr_change("[data-testid='turn-card']", "data-entity-id", &before)
            .await?;
        browser.wait_text("[data-testid='turn-card']", name).await?;
    }
    browser
        .wait_text("[data-testid='initiative-round']", "Round 2")
        .await?;
    browser
        .wait_text(&row(&second, "status-chip"), "ended")
        .await
        .context("the tracker marks a status that ran out")?;

    browser.click(&row(&first, "initiative-open")).await?;
    browser
        .wait_text("[data-testid='entity-name']", "Goblin 1")
        .await
        .context("a sheet opens beside the tracker")?;
    browser
        .click("[data-testid='manual-attack-damage']")
        .await?;
    browser
        .wait_text("[data-testid='roll-slip']", "Scimitar, damage")
        .await
        .context("a goblin from the reference rolls its own attack")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='detail-close']").await?;
    browser
        .wait_count("[data-testid='entity-detail']", 0)
        .await
        .context("the sheet closes again")?;

    browser.click("[data-testid='initiative-clear']").await?;
    browser
        .wait_for("[data-testid='initiative-empty']")
        .await
        .context("the battle ends")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the battle reports no errors")?;
    Ok(())
}

async fn reconnect_resync(journey: &mut Journey) -> anyhow::Result<()> {
    let entity = {
        let browser = journey.browser();
        browser.enter_campaign(journey.server().token()).await?;
        flows::create_character(browser, &Character::new("Aria Resync").max_hp(20)).await?;
        browser.fill("[data-testid='hp-amount']", "5").await?;
        browser.click("[data-testid='damage-button']").await?;
        browser
            .wait_text("[data-testid='hp-value']", "15/20")
            .await
            .context("the live stream applies the first damage")?;
        entity_id(browser).await?
    };

    // The damage lands while no client is subscribed, so only a resync can
    // show it after the socket comes back.
    journey
        .restart(&[Command::ApplyDamage {
            entity,
            amount: 5,
            expected_rev: None,
        }])
        .await?;

    let browser = journey.browser();
    browser
        .wait_attr("[data-testid='shell']", "data-ws-state", "live")
        .await
        .context("the browser reconnects to the restarted server")?;
    browser
        .wait_text("[data-testid='hp-value']", "10/20")
        .await
        .context("the reconnect resyncs the sheet over REST")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the resync reports no errors")?;
    Ok(())
}

async fn restart_persistence(journey: &mut Journey) -> anyhow::Result<()> {
    {
        let browser = journey.browser();
        browser.enter_campaign(journey.server().token()).await?;
        flows::create_character(browser, &Character::new("Aria Persist").max_hp(24)).await?;
        browser.fill("[data-testid='hp-amount']", "6").await?;
        browser.click("[data-testid='damage-button']").await?;
        browser
            .wait_text("[data-testid='hp-value']", "18/24")
            .await
            .context("the damage is visible before the restart")?;
        browser
            .click_menu("save-button")
            .await
            .context("the save button is available")?;
        browser
            .wait_text("[data-testid='status']", "saved")
            .await
            .context("the save completes")?;
    }

    journey.restart(&[]).await?;

    let browser = journey.browser();
    let base_url = journey.server().base_url().to_owned();
    browser
        .open(&base_url)
        .await
        .context("the browser reloads against the restarted server")?;
    browser
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the stored token reconnects without a second login")?;
    browser
        .wait_text("[data-testid='campaign-name']", "Browser Restart")
        .await
        .context("the campaign survives the restart")?;
    browser
        .click_text("[data-testid='entity-row']", "Aria Persist")
        .await
        .context("the character is back on the desk after the restart")?;
    browser
        .wait_text("[data-testid='entity-name']", "Aria Persist")
        .await
        .context("the character survives the restart")?;
    browser
        .wait_text("[data-testid='hp-value']", "18/24")
        .await
        .context("the hit points survive the restart")?;
    Ok(())
}

async fn wrong_token(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.wait_for("[data-testid='login']").await?;

    browser
        .click("[data-testid='connect-button']")
        .await
        .context("the empty form is submitted")?;
    browser
        .wait_text("[data-testid='login-error']", "Enter the bearer token")
        .await
        .context("an empty token is reported on the form")?;

    browser
        .fill("[data-testid='token-input']", "not-the-browser-token")
        .await?;
    browser
        .click("[data-testid='connect-button']")
        .await
        .context("the wrong token is submitted")?;
    browser
        .wait_text("[data-testid='login-error']", "rejected the token")
        .await
        .context("the rejected token is reported on the form")?;
    ensure!(
        browser
            .optional_attr("[data-testid='shell']", "data-state")
            .await?
            .is_none(),
        "a rejected token must not mount the shell"
    );
    ensure!(
        browser.local_storage("localtt.token").await?.is_none(),
        "a rejected token must not be persisted"
    );

    browser
        .fill("[data-testid='token-input']", journey.server().token())
        .await?;
    browser
        .click("[data-testid='connect-button']")
        .await
        .context("the correct token is submitted")?;
    browser
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the correct token opens the campaign")?;
    browser
        .wait_text("[data-testid='campaign-name']", "Browser Token")
        .await
        .context("the login recovery reaches the right campaign")?;
    ensure!(
        browser.local_storage("localtt.token").await?.as_deref() == Some(journey.server().token()),
        "the accepted token is persisted for the next reload"
    );
    Ok(())
}

async fn session_expiry(journey: &mut Journey) -> anyhow::Result<()> {
    {
        let browser = journey.browser();
        browser.enter_campaign(journey.server().token()).await?;
        flows::create_character(browser, &Character::new("Aria Expired").max_hp(20)).await?;
        browser.fill("[data-testid='hp-amount']", "4").await?;
        browser.click("[data-testid='damage-button']").await?;
        browser
            .wait_text("[data-testid='hp-value']", "16/20")
            .await
            .context("the damage is visible before the token rotates")?;
    }

    journey
        .restart_with_token(&[], "rotated-browser-token")
        .await?;

    let browser = journey.browser();
    browser
        .wait_attr("[data-testid='shell']", "data-ws-state", "reconnecting")
        .await
        .context("the stream notices the restarted server")?;

    // The next authenticated call carries the old credential and is rejected.
    browser.fill("[data-testid='hp-amount']", "1").await?;
    browser
        .click("[data-testid='damage-button']")
        .await
        .context("a command is sent with the expired token")?;
    browser
        .wait_text("[data-testid='login-error']", "rejected the token")
        .await
        .context("a rejected call returns to the login form")?;
    ensure!(
        browser
            .optional_attr("[data-testid='shell']", "data-state")
            .await?
            .is_none(),
        "an expired session must not leave the shell mounted"
    );
    ensure!(
        browser.local_storage("localtt.token").await?.is_none(),
        "an expired token must be cleared"
    );

    browser
        .fill("[data-testid='token-input']", "rotated-browser-token")
        .await?;
    browser
        .click("[data-testid='connect-button']")
        .await
        .context("the rotated token is submitted")?;
    browser
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the rotated token opens the campaign")?;
    browser
        .click_text("[data-testid='entity-row']", "Aria Expired")
        .await
        .context("the character is on the desk after signing in again")?;
    browser
        .wait_text("[data-testid='hp-value']", "16/20")
        .await
        .context("the campaign survived the token rotation")?;
    Ok(())
}

async fn rejected_form(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(browser, &Character::new("Aria Kept").max_hp(16)).await?;

    flows::open_character_by_hand(browser).await?;
    browser.fill("[data-testid='character-name']", "").await?;
    browser
        .click("[data-testid='create-character-button']")
        .await
        .context("an empty name is submitted")?;
    browser
        .wait_text("[data-testid='error']", "name is required")
        .await
        .context("the form explains what is missing")?;
    browser
        .wait_text("[data-testid='entity-name']", "Aria Kept")
        .await
        .context("the rejected form keeps the sheet on screen")?;
    browser
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the rejected form keeps the campaign loaded")?;

    browser
        .click("[data-testid='error-dismiss']")
        .await
        .context("the error banner can be dismissed")?;
    ensure!(
        browser
            .optional_text("[data-testid='error']")
            .await?
            .is_none(),
        "dismissing the banner clears it"
    );

    browser
        .click("[data-testid='create-character-button']")
        .await
        .context("the rejected form is submitted again")?;
    browser
        .wait_text("[data-testid='error']", "name is required")
        .await
        .context("the retry reports the same problem")?;

    browser
        .fill("[data-testid='character-name']", "Borin Kept")
        .await?;
    browser
        .click("[data-testid='create-character-button']")
        .await
        .context("the corrected form is submitted")?;
    browser
        .wait_text("[data-testid='entity-name']", "Borin Kept")
        .await
        .context("the corrected form creates the character")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("a successful retry clears the error")?;
    Ok(())
}

async fn outage_recovery(journey: &mut Journey) -> anyhow::Result<()> {
    {
        let browser = journey.browser();
        browser.enter_campaign(journey.server().token()).await?;
        flows::create_character(browser, &Character::new("Aria Outage").max_hp(24)).await?;
        browser.fill("[data-testid='hp-amount']", "6").await?;
        browser.click("[data-testid='damage-button']").await?;
        browser
            .wait_text("[data-testid='hp-value']", "18/24")
            .await
            .context("the damage is visible before the outage")?;
    }

    journey.stop().await?;

    let browser = journey.browser();
    browser
        .wait_attr("[data-testid='shell']", "data-ws-state", "reconnecting")
        .await
        .context("the client notices the stream is down")?;
    browser.fill("[data-testid='hp-amount']", "1").await?;
    browser
        .click("[data-testid='damage-button']")
        .await
        .context("a command is sent while the server is down")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "true")
        .await
        .context("the failed command reports an error")?;
    browser
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the outage keeps the sheet on screen")?;

    journey.resume(&[]).await?;

    let browser = journey.browser();
    browser
        .wait_attr_contains("[data-testid='shell']", "data-ws-state", "live")
        .await
        .context("the stream reconnects after the outage")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the reconnect resync clears the outage error")?;
    browser
        .wait_text("[data-testid='hp-value']", "18/24")
        .await
        .context("the sheet still shows the pre-outage hit points")?;
    Ok(())
}

async fn roster_invite_and_revoke(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    dm.wait_for("[data-testid='roster-button']")
        .await
        .context("the DM sees the roster control")?;
    dm.wait_for("[data-testid='save-button']")
        .await
        .context("the DM sees the save control")?;
    dm.wait_for("[data-testid='debug-button']")
        .await
        .context("the DM sees the diagnostics control")?;
    dm.click_menu("roster-button")
        .await
        .context("the roster panel opens")?;
    dm.wait_for("[data-testid='roster-panel']").await?;
    dm.wait_text(
        "[data-testid='roster-row'][data-role='dm'] [data-testid='invite-state']",
        "DM key",
    )
    .await
    .context("the DM row names the DM key instead of an invite")?;

    dm.fill("[data-testid='roster-name']", "Bea Player").await?;
    let revision = dm
        .optional_attr("[data-testid='roster-panel']", "data-roster-revision")
        .await?
        .context("the roster panel reports its applied revision")?;
    dm.click("[data-testid='roster-refresh']")
        .await
        .context("the roster refresh runs")?;
    dm.wait_attr_change(
        "[data-testid='roster-panel']",
        "data-roster-revision",
        &revision,
    )
    .await
    .context("the roster refresh completes")?;
    ensure!(
        dm.input_value("[data-testid='roster-name']").await? == "Bea Player",
        "the seat-name draft survives a roster refresh"
    );
    dm.click("[data-testid='roster-create']")
        .await
        .context("the new seat is created")?;
    dm.wait_text(
        "[data-testid='roster-row'][data-role='player'] [data-testid='invite-state']",
        "invite active",
    )
    .await
    .context("the new seat has an invite")?;
    let invite_url = dm.input_value("[data-testid='invite-url']").await?;
    ensure!(
        invite_url.contains("#token="),
        "the invite URL carries the token fragment: {invite_url:?}"
    );

    // Opening the link while a session is stored must ask before replacing it.
    dm.open(&invite_url).await?;
    dm.wait_for("[data-testid='join-prompt']")
        .await
        .context("an existing session prompts before the link is used")?;
    ensure!(
        !dm.current_url().await?.contains("#token="),
        "the fragment is stripped from the address bar"
    );
    dm.click("[data-testid='join-dismiss']")
        .await
        .context("the invite prompt is dismissed")?;
    dm.wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the existing session keeps running")?;

    if dm
        .optional_text("[data-testid='roster-panel']")
        .await?
        .is_none()
    {
        dm.click_menu("roster-button")
            .await
            .context("the roster panel reopens")?;
    }
    dm.wait_for("[data-testid='roster-panel']").await?;

    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = join_then_revoke(dm, &player, &invite_url).await;
    let shutdown = player.shutdown().await;
    result?;
    shutdown?;

    // Everybody reads which seats agents play, so the mark goes with the name.
    let row = "[data-testid='roster-row'][data-role='player']";
    let mark = format!("{row} [data-testid='mark-agent']");
    dm.click(&mark).await.context("the seat is marked")?;
    dm.wait_text(&mark, "Not an agent").await?;
    let who = format!("{row} .roster-who");
    let who = dm.optional_text(&who).await?.unwrap_or_default();
    ensure!(who.contains("played by an agent"), "the row says {who:?}");
    dm.click(&mark).await.context("a person takes over")?;
    dm.wait_text(&mark, "Mark as agent").await?;

    // Removal needs two clicks; the first only asks for confirmation.
    dm.click(&format!("{row} [data-testid='remove-seat']"))
        .await
        .context("the first remove click asks for confirmation")?;
    dm.wait_text(
        &format!("{row} [data-testid='remove-seat']"),
        "Confirm remove",
    )
    .await?;
    dm.click(&format!("{row} [data-testid='cancel-remove']"))
        .await
        .context("the removal can be cancelled")?;
    dm.wait_text(&format!("{row} [data-testid='remove-seat']"), "Remove")
        .await?;
    dm.click(&format!("{row} [data-testid='remove-seat']"))
        .await?;
    dm.click(&format!("{row} [data-testid='remove-seat']"))
        .await
        .context("the confirmed removal runs")?;
    dm.wait_count(row, 0)
        .await
        .context("the removed seat leaves the roster")?;
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the roster journey reports no errors")?;
    Ok(())
}

async fn roster_invite_lifecycle(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    dm.click_menu("roster-button")
        .await
        .context("the roster panel opens")?;
    dm.wait_for("[data-testid='roster-panel']").await?;

    dm.fill("[data-testid='roster-name']", "Ada").await?;
    dm.click("[data-testid='roster-create']")
        .await
        .context("the first seat is created")?;
    dm.wait_for("[data-testid='invite-link']").await?;
    dm.wait_for("[data-testid='invite-local-warning']")
        .await
        .context("a loopback invite warns that it is machine-local")?;
    let first_url = dm.input_value("[data-testid='invite-url']").await?;
    // The link shows before the list has been fetched again.
    dm.wait_for("[data-testid='roster-row'][data-role='player']")
        .await?;
    let first_id = dm
        .optional_attr(
            "[data-testid='roster-row'][data-role='player']",
            "data-player-id",
        )
        .await?
        .context("the new seat has an id")?;
    ensure!(
        dm.optional_attr("[data-testid='roster-create']", "disabled")
            .await?
            .is_some(),
        "creating another seat waits until the displayed invite is dismissed"
    );

    dm.click("[data-testid='dismiss-invite']")
        .await
        .context("the first invite is dismissed")?;
    dm.wait_count("[data-testid='invite-link']", 0).await?;
    ensure!(
        dm.optional_attr("[data-testid='roster-create']", "disabled")
            .await?
            .is_none(),
        "dismissing the invite reopens seat creation"
    );

    dm.fill("[data-testid='roster-name']", "Bea").await?;
    dm.click("[data-testid='roster-create']")
        .await
        .context("the second seat is created")?;
    dm.wait_for("[data-testid='invite-link']").await?;
    let second_url = dm.input_value("[data-testid='invite-url']").await?;
    ensure!(
        second_url != first_url,
        "each seat gets its own one-time link"
    );

    // Revoking one seat must not discard another seat's displayed link.
    let first_row = format!("[data-testid='roster-row'][data-player-id='{first_id}']");
    dm.click(&format!("{first_row} [data-testid='revoke-invite']"))
        .await
        .context("the first seat's invite is revoked")?;
    dm.wait_text(
        &format!("{first_row} [data-testid='invite-state']"),
        "no invite",
    )
    .await?;
    ensure!(
        dm.input_value("[data-testid='invite-url']").await? == second_url,
        "the second seat's invite stays on screen"
    );
    let reissue_first = format!("{first_row} [data-testid='reissue-invite']");
    ensure!(
        dm.optional_attr(&reissue_first, "disabled")
            .await?
            .is_some(),
        "another seat's link blocks reissuing until it is dismissed"
    );

    dm.click("[data-testid='dismiss-invite']")
        .await
        .context("the second invite is dismissed")?;
    dm.wait_count("[data-testid='invite-link']", 0).await?;
    dm.wait_attr_absent(&reissue_first, "disabled").await?;
    dm.click(&reissue_first)
        .await
        .context("the first seat gets a new link")?;
    dm.wait_text(
        &format!("{first_row} [data-testid='invite-state']"),
        "invite active",
    )
    .await?;
    let reissued = dm.input_value("[data-testid='invite-url']").await?;
    ensure!(
        reissued != first_url,
        "reissuing mints a different link: {reissued:?}"
    );

    dm.wait_text(
        "[data-testid='roster-row'][data-role='dm'] [data-testid='invite-state']",
        "DM key",
    )
    .await
    .context("the DM row names the DM key")?;
    ensure!(
        dm.optional_text("[data-testid='roster-row'][data-role='dm'] [data-testid='remove-seat']")
            .await?
            .is_none(),
        "the DM row has no removal control"
    );
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the invite journey reports no errors")?;
    Ok(())
}

async fn roster_copy_fallback(journey: &mut Journey) -> anyhow::Result<()> {
    let base_url = journey.server().base_url();
    ensure!(
        !base_url.contains("127.0.0.1") && !base_url.contains("localhost"),
        "the copy journey must run on a non-loopback origin: {base_url:?}"
    );
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    dm.click_menu("roster-button")
        .await
        .context("the roster panel opens")?;
    dm.wait_for("[data-testid='roster-panel']").await?;

    dm.fill("[data-testid='roster-name']", "Cleo").await?;
    dm.click("[data-testid='roster-create']")
        .await
        .context("the seat is created")?;
    dm.wait_for("[data-testid='invite-link']").await?;
    dm.wait_count("[data-testid='invite-local-warning']", 0)
        .await
        .context("a LAN invite does not warn about a machine-local link")?;
    dm.click("[data-testid='copy-invite']")
        .await
        .context("the copy control runs without throwing")?;
    dm.wait_for("[data-testid='copy-fallback']")
        .await
        .context("plain HTTP points at the readonly link instead of copying")?;
    dm.wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the copy fallback reports no error")?;
    Ok(())
}

async fn join_then_revoke(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await
        .context("the invite link opens the campaign")?;
    player
        .wait_text("[data-testid='campaign-name']", "Browser Roster")
        .await?;
    ensure!(
        !player.current_url().await?.contains("#token="),
        "the invite fragment is stripped after it is consumed"
    );
    player
        .wait_attr("[data-testid='shell']", "data-view", "play")
        .await
        .context("a player gets the player view")?;
    let address = player.current_url().await?;
    ensure!(
        address.ends_with("/play"),
        "the player view has its own address, got {address:?}"
    );
    ensure!(
        player
            .optional_text("[data-testid='roster-button']")
            .await?
            .is_none(),
        "a player must not see the roster control"
    );
    ensure!(
        player
            .optional_text("[data-testid='save-button']")
            .await?
            .is_none(),
        "a player must not see the save control"
    );
    ensure!(
        player
            .optional_text("[data-testid='debug-button']")
            .await?
            .is_none(),
        "a player must not see the diagnostics control"
    );

    dm.click("[data-testid='roster-row'][data-role='player'] [data-testid='revoke-invite']")
        .await
        .context("the DM revokes the player invite")?;
    player
        .wait_text("[data-testid='login-error']", "revoked this session")
        .await
        .context("the revoked stream returns the player to the login form")?;
    ensure!(
        player
            .optional_attr("[data-testid='shell']", "data-state")
            .await?
            .is_none(),
        "a revoked player must not keep the shell mounted"
    );
    ensure!(
        player.local_storage("localtt.token").await?.is_none(),
        "a revoked token is cleared from storage"
    );
    dm.wait_text(
        "[data-testid='roster-row'][data-role='player'] [data-testid='invite-state']",
        "no invite",
    )
    .await
    .context("the roster reports the revoked invite")?;
    Ok(())
}

/// Picks a class from the reference, then writes a homebrew one over it.
/// A third-level fighter takes a fourth level with every choice, then a first
/// level as a wizard with too little Intelligence.
async fn level_up(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(browser, &Character::new("Vex").level(3).max_hp(28)).await?;
    browser.show_detail("expanded").await?;
    level_up_the_fighter(browser).await?;
    level_up_as_a_wizard(browser).await?;
    level_up_as_a_paladin(browser).await
}

/// Ticks the box of a choice.
async fn tick(browser: &Browser, testid: &str, name: &str) -> anyhow::Result<()> {
    browser
        .click(&format!(
            "[data-testid='{testid}'][data-name='{name}'] input"
        ))
        .await
        .with_context(|| format!("{name} can be chosen"))
}

/// Shows one page of the form for a new character.
async fn guide_page(browser: &Browser, page: &str) -> anyhow::Result<()> {
    browser
        .click(&format!("[data-testid='guide-tab'][data-page='{page}']"))
        .await
}

/// Presses the button that creates the character, and waits for its sheet.
async fn create_guided(browser: &Browser, name: &str) -> anyhow::Result<()> {
    browser.click("[data-testid='guide-create']").await?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='entity-name']", name)
        .await
        .map(drop)
        .with_context(|| format!("the sheet of {name} opens"))
}

async fn create_step_by_step(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    a_finished_cleric(browser).await?;
    a_bard_with_loose_ends(browser).await
}

/// Every choice is made, so nothing is missing at the end.
async fn a_finished_cleric(browser: &Browser) -> anyhow::Result<()> {
    let total = |ability: &str| {
        format!("[data-testid='guide-score'][data-ability='{ability}'] [data-testid='guide-total']")
    };
    let missing = "[data-testid='guide-missing']";
    flows::open_new(browser, "new-character").await?;
    browser
        .fill("[data-testid='guide-name']", "Mira Stone")
        .await?;
    tick(browser, "guide-race", "Dwarf").await?;
    browser
        .wait_text(missing, "Which kind of Dwarf")
        .await
        .context("a dwarf is one of several kinds")?;
    tick(browser, "guide-subrace", "Hill Dwarf").await?;
    browser
        .wait_text("[data-testid='guide-traits']", "Dwarven Toughness")
        .await?;
    browser
        .click("[data-testid='guide-trained'][data-name=\"smith's tools\"]")
        .await?;

    guide_page(browser, "Class").await?;
    tick(browser, "guide-class", "Cleric").await?;
    tick(browser, "level-up-known-subclass", "Life Domain").await?;
    for skill in ["Medicine", "Persuasion"] {
        browser
            .click(&format!(
                "[data-testid='level-up-skill'][data-name='{skill}']"
            ))
            .await?;
    }
    for cantrip in ["Guidance", "Light", "Sacred Flame"] {
        tick(browser, "level-up-spell", cantrip).await?;
    }

    guide_page(browser, "Scores").await?;
    browser
        .wait_text(&total("WIS"), "16")
        .await
        .context("a cleric gets the best number on Wisdom, and one more from the race")?;
    // Each number is there once, so two scores change places. The second time
    // the browser has seen both boxes used.
    for (taker, giver) in [("STR", "CON"), ("CON", "STR"), ("STR", "CON")] {
        let field =
            |ability: &str| format!("[data-testid='guide-score'][data-ability='{ability}'] select");
        browser.select_value(&field(taker), "14").await?;
        browser
            .wait_js(&format!(
                "return document.querySelector(\"{}\").value === '10'",
                field(giver)
            ))
            .await
            .with_context(|| format!("{giver} gets the number of {taker}"))?;
    }
    browser.wait_text(&total("STR"), "14").await?;

    guide_page(browser, "Background").await?;
    tick(browser, "guide-background", "Acolyte").await?;
    browser
        .wait_text("[data-testid='guide-skills']", "Insight, Religion")
        .await?;
    for language in ["Elvish", "Celestial"] {
        browser
            .click(&format!(
                "[data-testid='guide-trained'][data-name='{language}']"
            ))
            .await?;
    }

    guide_page(browser, "Equipment").await?;
    browser
        .wait_text(missing, "4 choices of equipment from the class")
        .await?;
    for option in [
        "Mace",
        "Scale mail",
        "Any simple weapon",
        "Priest's Pack",
        "Book",
    ] {
        browser
            .click(&format!(
                "[data-testid='guide-option'][data-name=\"{option}\"]"
            ))
            .await?;
    }
    browser
        .wait_text(missing, "1 simple weapon")
        .await
        .context("the option leaves the weapon to choose")?;
    browser.wait_count("[data-testid='guide-item']", 3).await?;
    for (line, item) in [(3, "dagger"), (5, "amulet"), (7, "emblem")] {
        let field = format!("[data-testid='guide-line']:nth-of-type({line}) select");
        browser
            .select_value(&field, &format!("srd2014:item/{item}"))
            .await?;
    }

    guide_page(browser, "Class").await?;
    for spell in ["Command", "Guiding Bolt", "Healing Word", "Sanctuary"] {
        tick(browser, "level-up-spell", spell).await?;
    }
    guide_page(browser, "Person").await?;
    browser
        .click("[data-testid='guide-flaws-ideas'] summary")
        .await?;
    browser
        .click("[data-testid='guide-flaws-ideas'] button")
        .await?;
    browser
        .wait_for("[data-testid='guide-complete']")
        .await
        .context("every choice is made")?;
    browser
        .wait_text("[data-testid='guide-number'][data-name='Hit points']", "10")
        .await?;

    create_guided(browser, "Mira Stone").await?;
    browser
        .wait_text("[data-testid='identity']", "Hill Dwarf")
        .await?;
    browser
        .wait_text("[data-testid='hp-value']", "10/10")
        .await?;
    for item in ["Mace", "Dagger", "Amulet", "Emblem", "Tinderbox"] {
        let found = browser
            .wait_text("[data-testid='inventory-row']", item)
            .await;
        found.with_context(|| format!("{item} is carried"))?;
    }
    browser
        .wait_text("[data-testid='entity-detail']", "Guiding Bolt")
        .await
        .map(drop)
}

/// Rolls the scores, buys the equipment and leaves the rest open.
async fn a_bard_with_loose_ends(browser: &Browser) -> anyhow::Result<()> {
    let missing = "[data-testid='guide-missing']";
    flows::open_new(browser, "new-character").await?;
    ensure!(
        browser
            .input_value("[data-testid='guide-name']")
            .await?
            .is_empty(),
        "the form starts over after a character"
    );
    tick(browser, "guide-race", "Dragonborn").await?;
    browser
        .click_text("[data-testid='guide-trait-option']", "Red")
        .await
        .context("a dragonborn has an ancestry")?;
    tick(browser, "guide-race", "Half-Elf").await?;
    browser.wait_count("[data-testid='guide-trait']", 0).await?;
    browser
        .wait_text(missing, "2 points for scores from the race")
        .await?;
    for ability in ["DEX", "CON"] {
        browser
            .click(&format!(
                "[data-testid='guide-race-point'][data-name='{ability}']"
            ))
            .await?;
    }

    guide_page(browser, "Class").await?;
    browser
        .fill("[data-testid='guide-class-name']", "Bard")
        .await?;
    guide_page(browser, "Scores").await?;
    browser.click("[data-testid='guide-points']").await?;
    browser
        .wait_text("[data-testid='guide-points-left']", "0 points left")
        .await?;
    browser.click("[data-testid='guide-rolled']").await?;
    browser.click("[data-testid='guide-roll']").await?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='guide-score'] select", 6)
        .await
        .context("six rolls can be put somewhere")?;

    guide_page(browser, "Background").await?;
    browser
        .fill("[data-testid='guide-background-name']", "Lighthouse keeper")
        .await?;
    browser
        .wait_text(missing, "The feature of the background")
        .await?;
    browser
        .fill("[data-testid='guide-own-feature']", "Eyes of the coast")
        .await?;
    browser
        .click("[data-testid='guide-skill'][data-name='Perception']")
        .await?;
    browser
        .fill("[data-testid='guide-tool-name']", "Signal lamp")
        .await?;
    browser.click("[data-testid='guide-tool-name-add']").await?;
    browser
        .wait_text("[data-testid='level-up-picked']", "Signal lamp")
        .await?;

    guide_page(browser, "Equipment").await?;
    browser.click("[data-testid='guide-bought']").await?;
    browser.fill("[data-testid='guide-gold']", "125").await?;
    browser
        .wait_text(missing, "A name")
        .await
        .context("a character without a name can be made too")?;
    browser
        .fill("[data-testid='guide-name']", "Juna Reed")
        .await?;
    create_guided(browser, "Juna Reed").await?;
    browser
        .wait_text("[data-testid='identity']", "Half-Elf")
        .await?;
    for text in ["Eyes of the coast", "Signal lamp"] {
        let found = browser
            .wait_text("[data-testid='entity-detail']", text)
            .await;
        found.with_context(|| format!("{text} is on the sheet"))?;
    }
    Ok(())
}

/// Adds the level once the plan is up to date.
async fn add_level(browser: &Browser) -> anyhow::Result<()> {
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='level-up-add']:enabled", 1)
        .await?;
    browser.click("[data-testid='level-up-add']").await?;
    browser
        .wait_count("[data-testid='level-up']", 0)
        .await
        .context("the form closes")?;
    browser.wait_idle().await
}

async fn level_up_the_fighter(browser: &Browser) -> anyhow::Result<()> {
    let missing = "[data-testid='level-up-missing']";
    let hit_points = "[data-testid='level-up-hp-total']";
    browser.click("[data-testid='level-up-button']").await?;
    browser
        .wait_text("[data-testid='level-up-title']", "Fighter 4")
        .await
        .context("the main class is preselected")?;
    browser
        .wait_text(hit_points, "+7 hit points, 35 in total")
        .await
        .context("the average and Constitution are filled in")?;
    for open in [
        "Martial Archetype",
        "Fighting Style: choose 1",
        "2 points for ability scores, or a feat",
    ] {
        browser
            .wait_text(missing, open)
            .await
            .context("open choices are listed")?;
    }

    tick(browser, "level-up-known-subclass", "Champion").await?;
    browser
        .wait_text("[data-testid='level-up-changes']", "Improved Critical")
        .await
        .context("the subclass brings its features")?;
    // One style replaces the other, and its text can be read first.
    tick(browser, "level-up-option", "Archery").await?;
    let defense = "[data-testid='level-up-option'][data-name='Defense']";
    browser.click(&format!("{defense} summary")).await?;
    browser
        .wait_text(defense, "bonus to AC")
        .await
        .context("an option opens its text")?;
    tick(browser, "level-up-option", "Defense").await?;
    browser
        .wait_count("[data-testid='level-up-option'] input:checked", 1)
        .await
        .context("there is one style to choose")?;

    browser.click("[data-testid='level-up-take-feat']").await?;
    browser
        .wait_text("[data-testid='level-up-known-feat']", "Grappler")
        .await
        .context("the known feat is listed")?;
    browser.click("[data-testid='level-up-raise']").await?;
    let raise = "[data-testid='level-up-score'][data-ability='CON'] button:last-child";
    browser.click(raise).await?;
    browser.click(raise).await?;
    browser
        .wait_text(hit_points, "+11 hit points, 39 in total")
        .await
        .context("a higher Constitution counts for every level")?;
    browser
        .wait_for("[data-testid='level-up-complete']")
        .await
        .context("nothing is missing any more")?;
    browser.click("[data-testid='level-up-roll']").await?;
    browser
        .wait_text("[data-testid='level-up-hp-parts']", "d10")
        .await?;
    browser
        .click("[data-testid='level-up-average']")
        .await
        .context("a roll can be taken back")?;
    browser
        .wait_text(hit_points, "39 in total")
        .await
        .context("the average is back")?;
    add_level(browser).await?;
    browser
        .wait_text("[data-testid='identity']", "Fighter (Champion) 4")
        .await?;
    browser
        .wait_text("[data-testid='hp-value']", "39/39")
        .await?;
    let features = "[data-testid='features']";
    browser.wait_text(features, "Improved Critical").await?;
    browser
        .wait_text(features, "Fighting Style: Defense")
        .await?;
    Ok(())
}

async fn start_class(browser: &Browser, class: &str) -> anyhow::Result<()> {
    browser.click("[data-testid='level-up-button']").await?;
    browser.click("[data-testid='level-up-new-class']").await?;
    browser
        .fill("[data-testid='level-up-class']", class)
        .await?;
    browser
        .click_text("[data-testid='link-hit']", class)
        .await?;
    browser
        .wait_text("[data-testid='level-up-title']", class)
        .await?;
    Ok(())
}

async fn level_up_as_a_wizard(browser: &Browser) -> anyhow::Result<()> {
    let spell = "[data-testid='level-up-spell']";
    start_class(browser, "Wizard").await?;
    browser
        .wait_text(
            "[data-testid='requirement'][data-met='false']",
            "Intelligence 13, you have 12",
        )
        .await
        .context("a score that is too low is named")?;
    let cantrips = "[data-testid='level-up-cantrips']";
    let book = "[data-testid='level-up-spells']";
    browser.wait_text(cantrips, "0 of 3").await?;
    browser
        .wait_text(book, "0 of 6")
        .await
        .context("cantrips and spells are counted apart")?;
    browser
        .wait_text(
            &format!("{book} [data-testid='level-up-spell-level']"),
            "1st",
        )
        .await
        .context("spells are listed by level")?;
    let healing = format!("{spell}[data-name='Cure Wounds']");
    ensure!(
        browser.count(&healing).await? == 0,
        "a spell of another class is offered"
    );
    browser
        .click(&format!("{book} [data-testid='level-up-every-class']"))
        .await?;
    browser
        .wait_text(&healing, "Cleric")
        .await
        .context("spells of every class can be shown, with their classes")?;
    tick(browser, "level-up-spell", "Fire Bolt").await?;
    browser.wait_text(cantrips, "1 of 3").await?;
    browser
        .fill("[data-testid='level-up-spell-name']", "Frost Fingers")
        .await?;
    browser
        .click("[data-testid='level-up-spell-name-add']")
        .await?;
    browser
        .wait_text(
            &format!("{book} [data-testid='level-up-picked']"),
            "Frost Fingers",
        )
        .await
        .context("a spell from another book is typed")?;
    browser.wait_text(book, "1 of 6").await?;
    add_level(browser).await?;
    browser
        .wait_text(
            "[data-testid='identity']",
            "Fighter (Champion) 4 / Wizard 1",
        )
        .await
        .context("a low score does not stop the level")?;
    let panel = "[data-testid='spell-panel']";
    browser.wait_text(panel, "Fire Bolt").await?;
    browser.wait_text(panel, "Frost Fingers").await?;
    Ok(())
}

/// A paladin has no spells at first, and no cantrips at all.
async fn level_up_as_a_paladin(browser: &Browser) -> anyhow::Result<()> {
    let spells = "[data-testid='level-up-spells']";
    start_class(browser, "Paladin").await?;
    browser.wait_idle().await?;
    ensure!(
        browser.count(spells).await? == 0,
        "a first paladin level offers spells"
    );
    add_level(browser).await?;

    browser.click("[data-testid='level-up-button']").await?;
    browser
        .click_text("[data-testid='level-up-line']", "Paladin 1 to 2")
        .await?;
    browser
        .wait_text(spells, "Prepared spells")
        .await
        .context("the second level brings spells to prepare")?;
    ensure!(
        browser.count("[data-testid='level-up-cantrips']").await? == 0,
        "a paladin is asked for cantrips"
    );
    let style = "[data-testid='level-up-options']";
    browser
        .wait_text(style, "1 of 2")
        .await
        .context("the second class adds a style to that of the first")?;
    browser.wait_text(style, "You have Defense.").await?;
    ensure!(
        browser
            .count("[data-testid='level-up-option'][data-name='Archery']")
            .await?
            == 0,
        "a paladin is offered a style of the fighter"
    );
    tick(browser, "level-up-spell", "Bless").await?;
    browser.click("[data-testid='level-up-cancel']").await
}

async fn classes(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(browser, &Character::new("Tess").level(5)).await?;
    browser.show_detail("simple").await?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='hit-10']", "5/5")
        .await
        .context("a typed class counts without being picked")?;
    let features = "[data-testid='feature-row']";
    browser
        .click_text(&format!("{features} summary"), "Action Surge")
        .await
        .context("a new sheet has the features of its class")?;
    browser
        .wait_text(features, "you can take one additional action")
        .await
        .context("a class feature unfolds to its own text")?;
    ensure!(
        !browser
            .text(&format!("{features}[open]"))
            .await?
            .contains("Second Wind"),
        "a feature shows the text of another"
    );
    browser
        .wait_attr(
            "[data-testid='check-row'][data-stat='save.con'] .mark",
            "title",
            "Proficient",
        )
        .await
        .context("a new sheet has the saves of its class")?;

    browser.click("[data-testid='edit-button']").await?;
    browser.fill("[data-testid='edit-class']", "wiz").await?;
    browser
        .click_text("[data-testid='link-hit']", "Wizard")
        .await
        .context("typing offers the matching class")?;
    browser
        .wait_for("[data-testid='linked']")
        .await
        .context("the form says the class is known")?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text("[data-testid='identity']", "Wizard 5")
        .await?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='hit-6']", "5/5")
        .await
        .context("the picked class brings its hit dice")?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='spell-3']", "2/2")
        .await
        .context("the picked class brings its slots")?;
    browser
        .wait_text(features, "Arcane Recovery")
        .await
        .context("the picked class brings its features")?;
    browser
        .wait_count(features, 2)
        .await
        .context("the features of the old class are gone")?;
    browser.wait_idle().await?;

    browser.show_detail("expanded").await?;
    browser.click("[data-testid='check-sheet']").await?;
    browser
        .wait_text("[data-testid='finding']", "which no class here starts with")
        .await
        .context("the check finds the saves of the old class")?;
    browser.show_detail("simple").await?;

    browser.click("[data-testid='edit-button']").await?;
    browser
        .fill("[data-testid='edit-class']", "Gunslinger")
        .await?;
    browser
        .click("[data-testid='edit-class-own'] summary")
        .await?;
    browser
        .select_value("[data-testid='edit-hit-die']", "12")
        .await?;
    browser
        .select_value("[data-testid='edit-caster']", "half")
        .await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text("[data-testid='identity']", "Gunslinger 5")
        .await?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='hit-12']", "5/5")
        .await
        .context("a homebrew class uses the hit die set by hand")?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='spell-2']", "2/2")
        .await
        .context("a half caster has 2nd-level slots at level 5")?;
    browser
        .wait_count("[data-testid='slot-entry'][data-kind='spell-3']", 0)
        .await
        .context("the wizard's slots are gone")?;
    browser.wait_idle().await?;
    browser.show_detail("expanded").await?;
    browser.click("[data-testid='check-sheet']").await?;
    browser
        .wait_text(
            "[data-testid='check-result']",
            "Nothing is known about Gunslinger",
        )
        .await
        .context("the check says what it could not look at")?;
    Ok(())
}

/// A tracker with a maximum from the sheet: made, spent, and changed to a
/// number of its own.
async fn uses_follow_the_sheet(browser: &Browser) -> anyhow::Result<()> {
    let row = "[data-testid='resources'] [data-testid='slot-entry']";
    browser.click("[data-testid='uses-add'] summary").await?;
    browser
        .fill("[data-testid='uses-name']", "Inspiring Words")
        .await?;
    let base = "[data-testid='uses-add'] [data-testid='max-base']";
    browser.select_value(base, "proficiency").await?;
    browser
        .fill("[data-testid='uses-add'] [data-testid='max-times']", "2")
        .await?;
    browser.click("[data-testid='uses-add-button']").await?;
    browser.wait_idle().await?;
    browser.wait_text(row, "Inspiring Words").await?;
    browser
        .wait_text(row, "6/6")
        .await
        .context("twice the proficiency bonus of level 5, and full")?;
    browser
        .click(&format!("{row} [data-testid='box-spend']"))
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_text(row, "5/6")
        .await
        .context("a filled box spends a use")?;

    browser
        .click(&format!("{row} [data-testid='slot-edit'] summary"))
        .await?;
    let times = format!("{row} [data-testid='max-times']");
    ensure!(
        browser.input_value(&times).await? == "2",
        "the edit form shows how the maximum is calculated"
    );
    browser
        .select_value(&format!("{row} [data-testid='max-base']"), "class:Wizard")
        .await?;
    browser.fill(&times, "1").await?;
    browser
        .click_dom(&format!("{row} [data-testid='slot-edit-apply']"))
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_text(row, "5/5")
        .await
        .context("the maximum is the class level now")?;

    browser.show_detail("simple").await?;
    ensure!(
        browser.count("[data-testid='uses-add']").await? == 0,
        "setting up a tracker is for the expanded view"
    );
    browser.show_detail("expanded").await
}

async fn spell_list(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(
        browser,
        &Character::new("Aria Spells")
            .class("Wizard")
            .level(5)
            .max_hp(27)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;

    // The class fills in the slots, and ticking them needs no setup.
    browser.show_detail("simple").await?;
    let slots = "[data-testid='spell-panel'] [data-testid='slot-row']";
    let first = "[data-testid='slot-entry'][data-kind='spell-1']";
    browser
        .wait_count(slots, 3)
        .await
        .context("a level-5 wizard has slots for levels 1 to 3")?;
    browser.wait_text(first, "4/4").await?;
    browser
        .click(&format!("{first} [data-testid='box-spend']"))
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_text(first, "3/4")
        .await
        .context("a filled box spends a slot")?;
    ensure!(
        browser
            .count(&format!("{first} button[data-testid='box-spend']"))
            .await?
            == 3,
        "an empty box can be clicked"
    );
    browser.click("[data-testid='edit-button']").await?;
    browser
        .wait_text("[data-testid='edit-trackers']", "LEVEL 1 SLOTS (OF 4)")
        .await
        .context("Edit shows what is left")?;
    browser.fill("[data-testid='edit-left']", "4").await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text(first, "4/4")
        .await
        .context("only Edit gives the slot back by hand")?;
    browser.wait_idle().await?;
    browser
        .wait_count(slots, 3)
        .await
        .context("a tracker takes the place of its row")?;
    ensure!(
        browser.count("[data-testid='slot-edit']").await? == 0,
        "the simple view offers to change a tracker"
    );
    browser.show_detail("expanded").await?;

    browser
        .click("[data-testid='spell-add'] summary")
        .await
        .context("the add-spell form opens")?;
    browser.fill("[data-testid='spell-search']", "fire").await?;
    browser
        .click("[data-testid='spell-search-button']")
        .await
        .context("the spell search runs")?;
    browser
        .wait_count("[data-testid='spell-hit']", 1)
        .await
        .context("the spell-only search hides the fireball item")?;
    browser
        .wait_text("[data-testid='spell-hit']", "Fire Bolt")
        .await
        .context("the search finds the fixture spell")?;
    browser
        .click("[data-testid='spell-hit']")
        .await
        .context("picking a hit prefills the form")?;
    browser
        .wait_text("[data-testid='spell-reference']", "fixture:spell/fire-bolt")
        .await
        .context("the picked spell records its reference")?;
    ensure!(
        browser
            .input_value("[data-testid='spell-name-input']")
            .await?
            .trim()
            == "Fire Bolt",
        "the name is prefilled from the entry"
    );
    browser
        .wait_js("return document.querySelector(\"[data-testid='spell-level']\").value === '0';")
        .await
        .context("the level is prefilled from the entry")?;

    browser
        .fill("[data-testid='spell-source']", "Wizard")
        .await
        .context("a new block needs a source")?;
    browser.click("[data-testid='spell-add-button']").await?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='spell-row']", 1)
        .await
        .context("the cantrip is added")?;
    browser
        .wait_text("[data-testid='spell-block'] h4", "Wizard / INT")
        .await
        .context("the new block carries the source and ability")?;
    browser
        .wait_for("[data-testid='spell-group'][data-rank='0']")
        .await
        .context("the cantrip lands in the cantrip group")?;
    browser
        .wait_text("[data-testid='spell-group'][data-rank='0']", "Fire Bolt")
        .await?;

    browser
        .click("[data-testid='spell-link']")
        .await
        .context("a referenced spell links to its entry")?;
    browser
        .wait_text("[data-testid='reference-panel']", "Fire Bolt")
        .await
        .context("the reference panel shows the linked spell")?;
    browser
        .wait_text("[data-testid='reference-panel']", "A mote of fire")
        .await
        .context("the reference panel shows the spell description")?;
    browser.click("[data-testid='reference-back']").await?;

    browser
        .click("[data-testid='spell-add'] summary")
        .await
        .context("the add-spell form reopens")?;
    browser
        .fill("[data-testid='spell-search']", "shield")
        .await?;
    browser
        .click("[data-testid='spell-search-button']")
        .await
        .context("the spell search runs")?;
    browser
        .wait_count("[data-testid='spell-hit']", 1)
        .await
        .context("the spell-only search hides the shield item")?;
    browser
        .wait_text("[data-testid='spell-hit']", "Shield")
        .await
        .context("the search finds the shield spell")?;
    browser.click("[data-testid='spell-hit']").await?;
    browser
        .wait_text("[data-testid='spell-reference']", "fixture:spell/shield")
        .await?;
    browser.click("[data-testid='spell-add-button']").await?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='spell-row']", 2)
        .await
        .context("the leveled spell is added to the existing block")?;
    browser
        .wait_for("[data-testid='spell-group'][data-rank='1']")
        .await
        .context("the leveled spell lands in the first-level group")?;

    browser
        .click("[data-testid='spell-group'][data-rank='1'] [data-testid='spell-edit'] summary")
        .await
        .context("the leveled spell exposes its edit form")?;
    browser
        .select_value(
            "[data-testid='spell-group'][data-rank='1'] [data-testid='spell-edit-level']",
            "2",
        )
        .await?;
    browser
        .click_dom("[data-testid='spell-group'][data-rank='1'] [data-testid='spell-edit-apply']")
        .await
        .context("the edited spell is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_for("[data-testid='spell-group'][data-rank='2']")
        .await
        .context("editing the level moves the spell to its new group")?;
    browser
        .wait_text("[data-testid='spell-group'][data-rank='2']", "Shield")
        .await
        .context("the moved spell stays in the list")?;
    ensure!(
        browser
            .optional_text("[data-testid='spell-group'][data-rank='1']")
            .await?
            .is_none(),
        "the old level group disappears"
    );

    browser
        .click("[data-testid='spell-row'][data-level='0'] > input[type='checkbox']")
        .await
        .context("the prepared checkbox toggles")?;
    browser.wait_idle().await?;
    ensure!(
        !browser
            .is_selected("[data-testid='spell-row'][data-level='0'] > input[type='checkbox']")
            .await?,
        "the prepared toggle persists"
    );

    browser
        .click("[data-testid='spell-group'][data-rank='2'] [data-testid='spell-edit'] summary")
        .await
        .context("the moved spell still exposes its edit form")?;
    browser
        .click_dom("[data-testid='spell-group'][data-rank='2'] [data-testid='spell-edit-remove']")
        .await
        .context("the spell is removed")?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='spell-row']", 1)
        .await
        .context("removing the leveled spell leaves the cantrip")?;
    browser
        .wait_count("[data-testid='spell-group']", 1)
        .await
        .context("the empty level group disappears")?;

    browser
        .click("[data-testid='slot-add-details'] summary")
        .await
        .context("the general tracker form opens")?;
    browser
        .select_value("[data-testid='slot-add-kind']", "pact")
        .await?;
    ensure!(
        browser
            .input_value("[data-testid='slot-add-recharge']")
            .await?
            == "short",
        "a pact tracker defaults to a short-rest recharge"
    );
    browser.fill("[data-testid='slot-add-max']", "2").await?;
    browser
        .fill("[data-testid='slot-add-current']", "2")
        .await?;
    browser
        .click("[data-testid='slot-add-button']")
        .await
        .context("the pact tracker is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_count(slots, 4)
        .await
        .context("the pact tracker is added next to the spell slots")?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='pact']", "2/2")
        .await
        .context("the pact tracker starts full")?;

    browser
        .click("[data-testid='slot-entry'][data-kind='pact'] [data-testid='slot-edit'] summary")
        .await
        .context("the pact tracker exposes its edit form")?;
    browser
        .fill(
            "[data-testid='slot-entry'][data-kind='pact'] [data-testid='slot-edit-max']",
            "3",
        )
        .await?;
    browser
        .click_dom("[data-testid='slot-entry'][data-kind='pact'] [data-testid='slot-edit-apply']")
        .await
        .context("the tracker edit is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='slot-entry'][data-kind='pact']", "2/3")
        .await
        .context("the tracker edit changes its maximum and not what is left")?;

    browser
        .click("[data-testid='slot-entry'][data-kind='pact'] [data-testid='slot-edit'] summary")
        .await?;
    browser
        .click_dom("[data-testid='slot-entry'][data-kind='pact'] [data-testid='slot-edit-remove']")
        .await
        .context("the pact tracker is removed")?;
    browser.wait_idle().await?;
    browser
        .wait_count(slots, 3)
        .await
        .context("removing the pact tracker leaves the spell slots")?;

    uses_follow_the_sheet(browser).await?;

    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the spell-list journey reports no errors")?;
    Ok(())
}

/// Adds the first spell that a search finds.
async fn add_spell(browser: &Browser, name: &str) -> anyhow::Result<()> {
    browser.click("[data-testid='spell-add'] summary").await?;
    browser.fill("[data-testid='spell-search']", name).await?;
    browser.click("[data-testid='spell-search-button']").await?;
    browser
        .click_text("[data-testid='spell-hit']", name)
        .await?;
    browser
        .wait_text("[data-testid='spell-reference']", ":spell/")
        .await?;
    if browser.count("[data-testid='spell-source']").await? > 0 {
        browser
            .fill("[data-testid='spell-source']", "Wizard")
            .await?;
    }
    browser.click("[data-testid='spell-add-button']").await?;
    browser
        .wait_text("[data-testid='spell-panel']", name)
        .await?;
    browser.wait_idle().await
}

/// A spell with a save and more dice for a higher slot, behind Shield on the sheet.
async fn cast_with_a_higher_slot(browser: &Browser) -> anyhow::Result<()> {
    add_spell(browser, "Cinder Fan").await?;
    browser
        .click("[data-testid='spell-row'][data-level='1']:last-child button.spell-cast")
        .await?;
    browser
        .wait_text(
            "[data-testid='cast-facts']",
            "1 action / Self / Instantaneous",
        )
        .await?;
    browser
        .wait_text(
            "[data-testid='cast-save']",
            "DC 15 Dexterity save, half damage on a success",
        )
        .await?;
    browser
        .wait_text("[data-testid='cast-roll']", "3d6 fire")
        .await?;
    ensure!(
        browser.count("[data-testid='cast-higher']").await? == 0,
        "the usual slot needs no text about higher ones"
    );
    browser
        .select_value("[data-testid='cast-payment']", "1")
        .await?;
    browser
        .wait_text("[data-testid='cast-roll']", "4d6 fire")
        .await
        .context("a higher slot adds a die")?;
    browser
        .wait_text("[data-testid='cast-higher']", "increases by 1d6")
        .await?;
    browser.click("[data-testid='cast-roll']").await?;
    browser
        .wait_text("[data-testid='roll-slip']", "Cinder Fan, damage")
        .await
        .context("it rolls before the cast too")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='cast-cancel']").await?;
    browser
        .wait_count("[data-testid='cast-form']", 0)
        .await
        .context("the form closes")
}

async fn cast_from_the_sheet(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser
        .enter_simple_campaign(journey.server().token())
        .await?;
    flows::create_character(
        browser,
        &Character::new("Aria Casts")
            .class("Wizard")
            .level(5)
            .max_hp(27)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;
    for spell in ["Fire Bolt", "Shield", "Recall"] {
        add_spell(browser, spell)
            .await
            .with_context(|| format!("{spell} is added"))?;
    }
    let button =
        |level: u8| format!("[data-testid='spell-row'][data-level='{level}'] button.spell-cast");
    let slots = |level: u8| format!("[data-testid='slot-entry'][data-kind='spell-{level}']");
    let (form, now) = ("[data-testid='cast-form']", "[data-testid='cast-now']");

    // A cantrip takes no slot.
    browser.click(&button(0)).await?;
    browser
        .wait_text("[data-testid='cast-components']", "V, S")
        .await
        .context("the form says what the spell needs")?;
    ensure!(
        browser.count("[data-testid='cast-payment']").await? == 0,
        "a cantrip asks for a slot"
    );
    browser
        .wait_text("[data-testid='cast-roll']", "2d10 fire")
        .await
        .context("a cantrip grows with the character")?;
    browser.click(now).await?;
    browser
        .wait_text("[data-testid='cast-done']", "Fire Bolt is cast.")
        .await
        .context("the form stays for the rolls")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='cast-attack']", "+7 to hit")
        .await?;
    browser.click("[data-testid='cast-attack']").await?;
    browser
        .wait_text("[data-testid='roll-slip']", "Fire Bolt, to hit")
        .await
        .context("the spell rolls to hit")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='cast-roll']").await?;
    browser
        .wait_text("[data-testid='roll-slip']", "damage")
        .await
        .context("the spell rolls its damage")?;
    browser.wait_idle().await?;
    browser.click("[data-testid='cast-close']").await?;
    browser
        .wait_count(form, 0)
        .await
        .context("the form closes when it is done")?;
    browser.wait_text(&slots(1), "4/4").await?;

    // The lowest slot is chosen already, and a higher one can be.
    browser.click(&button(1)).await?;
    browser
        .wait_text("[data-testid='cast-payment']", "Level 1 slot (4 left)")
        .await?;
    browser.click(now).await?;
    browser
        .wait_text(&slots(1), "3/4")
        .await
        .context("the cast spends the slot")?;
    browser.wait_idle().await?;
    browser.click(&button(1)).await?;
    browser.wait_for("[data-testid='cast-payment']").await?;
    browser
        .select_value("[data-testid='cast-payment']", "1")
        .await?;
    browser.click(now).await?;
    browser
        .wait_text(&slots(2), "2/3")
        .await
        .context("a higher slot can pay")?;
    browser.wait_text(&slots(1), "3/4").await?;
    browser.wait_idle().await?;

    // What is missing is named and does not block.
    browser.click(&button(3)).await?;
    browser
        .wait_text("[data-testid='cast-problems']", "material is not chosen")
        .await
        .context("the form names the missing diamond")?;
    browser
        .wait_text(now, "Cast Recall anyway")
        .await
        .context("the spell can still be cast")?;
    browser.click("[data-testid='cast-cancel']").await?;
    browser.wait_count(form, 0).await?;
    browser.wait_text(&slots(3), "2/2").await?;

    // With a diamond in the inventory, the spell takes one.
    if browser.count("[data-testid='inventory-item-name']").await? == 0 {
        browser
            .click("[data-testid='inventory-section'] summary")
            .await?;
    }
    browser
        .fill("[data-testid='inventory-item-name']", "Diamond")
        .await?;
    browser
        .fill("[data-testid='inventory-item-qty']", "1")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    browser
        .wait_text("[data-testid='inventory-row']", "Diamond")
        .await?;
    browser.wait_idle().await?;
    browser.click(&button(3)).await?;
    browser
        .wait_text(now, "Cast Recall")
        .await
        .context("the form offers the cast")?;
    browser
        .wait_count("[data-testid='cast-problems']", 0)
        .await
        .context("the diamond is found")?;
    browser.click(now).await?;
    browser.wait_text(&slots(3), "1/2").await?;
    browser
        .wait_count("[data-testid='inventory-row']", 0)
        .await
        .context("the spell uses the diamond up")?;
    cast_with_a_higher_slot(browser).await?;
    browser.wait_idle().await?;
    cast_in_armor(browser, &button(0)).await?;
    flows::show_screen(browser, "log").await?;
    browser
        .wait_text(
            "[data-testid='feed-panel']",
            "Aria Casts casts Recall with a level 3 slot, using up Diamond",
        )
        .await
        .context("the log says what was cast")?;
    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the journey reports no errors")?;
    Ok(())
}

/// A player casts at two goblins, and the DM applies what the table rolled.
async fn effects_on_targets(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_simple_campaign(journey.server().token()).await?;
    let invite_url = invite_bea(dm).await?;
    let mut player = Browser::launch(journey.server().base_url()).await?;
    let result = burn_the_goblins(dm, &player, &invite_url).await;
    if result.is_err() {
        player.capture_failure("browser-targets-player").await;
    }
    let shutdown = player.shutdown().await;
    result?;
    shutdown
}

/// The line of a target on the DM's card.
fn effect_target(index: usize, testid: &str) -> String {
    format!("[data-testid='effect-target']:nth-child({index}) [data-testid='{testid}']")
}

async fn hit_by_itself(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    let switch = "[data-testid='automatic-button']";
    let menu = "[data-testid='menu-button']";
    dm.enter_simple_campaign(journey.server().token()).await?;
    dm.click(menu).await?;
    dm.wait_for("[data-testid='rolls-button']").await?;
    dm.wait_count(switch, 0)
        .await
        .context("the simple view does not offer it")?;
    dm.click(menu).await?;
    dm.show_detail("expanded").await?;
    dm.click("[data-testid='battle-setup'] summary").await?;
    flows::add_goblins_to_battle(dm, "2").await?;
    dm.wait_count("[data-testid='initiative-row']", 2).await?;
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_idle().await?;
    let second = card_id(dm, "Goblin 2").await?;
    let attack = async || -> anyhow::Result<()> {
        dm.wait_idle().await?;
        dm.click_dom("[data-testid='turn-card'] [data-testid='aim']")
            .await?;
        dm.click_dom(&format!(
            "[data-testid='turn-card'] [data-testid='target'][data-entity-id='{second}']"
        ))
        .await?;
        dm.click_dom("[data-testid='aim-send']").await?;
        dm.wait_count("[data-testid='aim-form']", 0).await?;
        dm.scroll_top().await?;
        dm.fill("[data-testid='owed-number']", "24").await?;
        dm.click("[data-testid='owed-enter']").await?;
        Ok(())
    };

    // As it is, a hit waits for a press. Turning the switch on is that press.
    attack().await?;
    dm.wait_for("[data-testid='effect-judge']")
        .await
        .context("the DM confirms the hit")?;
    dm.wait_idle().await?;
    dm.click_menu("automatic-button").await?;
    dm.wait_count("[data-testid='effect-judge']", 0)
        .await
        .context("it counts as a hit now")?;
    let damage = async |numbers: [&str; 2]| -> anyhow::Result<()> {
        for (index, number) in numbers.into_iter().enumerate() {
            let label = index + 1;
            dm.fill(
                &format!("[data-testid='owed'] label:nth-of-type({label}) input"),
                number,
            )
            .await?;
        }
        dm.wait_idle().await?;
        dm.click("[data-testid='owed-enter']").await
    };
    damage(["2", "1"]).await?;
    dm.wait_count("[data-testid='effect-card']", 0)
        .await
        .context("nobody had to apply it")?;
    dm.wait_text(&row(&second, "overview-hp"), "4/7").await?;

    // The next one needs nothing but its dice.
    attack().await?;
    damage(["1", "1"]).await?;
    dm.wait_text(&row(&second, "overview-hp"), "2/7").await?;
    dm.wait_count("[data-testid='effect-card']", 0).await?;

    // It affects play, so the simple view shows it and can turn it off.
    dm.show_detail("simple").await?;
    dm.click(menu).await?;
    dm.wait_attr(switch, "aria-pressed", "true").await?;
    dm.click(switch).await?;
    dm.wait_count(switch, 0).await
}

async fn count_a_turn(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    dm.enter_campaign(journey.server().token()).await?;
    dm.click("[data-testid='battle-setup'] summary").await?;
    flows::add_goblins_to_battle(dm, "2").await?;
    dm.wait_count("[data-testid='initiative-row']", 2).await?;
    dm.wait_count("[data-testid='turn-boxes']", 0)
        .await
        .context("nobody acts yet")?;
    dm.click("[data-testid='initiative-advance']").await?;
    let part = |testid: &str, part: &str| {
        format!("[data-testid='turn-card'] [data-testid='{testid}'][data-part='{part}']")
    };
    dm.wait_for("[data-testid='turn-card']").await?;
    let acts = dm
        .optional_attr("[data-testid='turn-card']", "data-entity-id")
        .await?
        .context("the card says who acts")?;
    dm.wait_attr(&part("turn-box", "action"), "aria-pressed", "false")
        .await?;

    // An attack takes the action by itself, and a press gives it back.
    dm.click(&row(&acts, "initiative-open")).await?;
    dm.click("[data-testid='aim']").await?;
    dm.wait_for("[data-testid='aim-spends']").await?;
    dm.click_dom("[data-testid='target']").await?;
    dm.click("[data-testid='aim-send']").await?;
    dm.wait_count("[data-testid='aim-form']", 0).await?;
    dm.click("[data-testid='detail-close']").await?;
    dm.wait_attr(&part("turn-box", "action"), "aria-pressed", "true")
        .await
        .context("the attack took the action")?;
    dm.wait_attr(&part("turn-box", "bonus action"), "aria-pressed", "false")
        .await?;
    dm.wait_idle().await?;
    dm.click(&part("turn-more", "action")).await?;
    dm.wait_count(&part("turn-box", "action"), 2)
        .await
        .context("a feature gives one more")?;
    dm.wait_idle().await?;
    dm.click(&part("turn-box", "action")).await?;
    dm.wait_attr(&part("turn-box", "action"), "aria-pressed", "false")
        .await
        .context("a press takes it back")?;

    // The reaction stands in the row of whoever waits, and all is back later.
    dm.wait_idle().await?;
    dm.click("[data-testid='initiative-advance']").await?;
    let reaction = row(&acts, "turn-box");
    dm.wait_count(&reaction, 1).await?;
    dm.wait_idle().await?;
    dm.click(&reaction).await?;
    dm.wait_attr(&reaction, "aria-pressed", "true").await?;
    dm.wait_idle().await?;
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_count(&part("turn-box", "action"), 1).await?;
    dm.wait_attr(&part("turn-box", "reaction"), "aria-pressed", "false")
        .await
        .context("the next turn brings everything back")?;

    dm.show_detail("simple").await?;
    dm.wait_count("[data-testid='turn-boxes']", 0)
        .await
        .context("the simple view keeps no such books")
}

/// Ticks these creatures in the open list of targets.
async fn pick_goblins(browser: &Browser, goblins: &[String]) -> anyhow::Result<()> {
    for id in goblins {
        browser
            .click(&format!("[data-testid='target'][data-entity-id='{id}']"))
            .await?;
    }
    Ok(())
}

async fn burn_the_goblins(dm: &Browser, player: &Browser, invite_url: &str) -> anyhow::Result<()> {
    let panel = "[data-testid='effects-panel']";
    let (number, enter) = ("[data-testid='owed-number']", "[data-testid='owed-enter']");
    flows::create_character(
        dm,
        &Character::new("Aria")
            .class("Wizard")
            .level(5)
            .max_hp(27)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;
    for spell in ["Fire Bolt", "Cinder Fan"] {
        add_spell(dm, spell).await?;
    }
    dm.click("[data-testid='share-summary']").await?;
    dm.click("[data-testid='share-make-owner']").await?;
    dm.wait_text("[data-testid='share-owner']", "Bea owns this")
        .await?;
    dm.wait_idle().await?;
    dm.click("[data-testid='detail-close']").await?;
    dm.click("[data-testid='battle-setup'] summary").await?;
    dm.fill("[data-testid='initiative-add-value']", "40")
        .await?;
    dm.click("[data-testid='initiative-add']").await?;
    dm.wait_count("[data-testid='initiative-row']", 1).await?;
    flows::add_goblins_to_battle(dm, "2").await?;
    dm.wait_count("[data-testid='initiative-row']", 3).await?;
    let first = card_id(dm, "Goblin 1").await?;
    let second = card_id(dm, "Goblin 2").await?;
    let both = [first.clone(), second.clone()];
    dm.click("[data-testid='initiative-advance']").await?;
    dm.wait_idle().await?;
    player.open(invite_url).await?;
    player
        .wait_attr("[data-testid='shell']", "data-state", "ready")
        .await?;
    let button =
        |level: u8| format!("[data-testid='spell-row'][data-level='{level}'] button.spell-cast");

    // One cast at two goblins: the slot is spent and the DM sees it.
    player.click(&button(1)).await?;
    player.wait_for("[data-testid='targets']").await?;
    pick_goblins(player, &both).await?;
    player.click("[data-testid='cast-now']").await?;
    player
        .wait_text("[data-testid='owed-text']", "For all: 3d6 fire")
        .await
        .context("the caster is asked for the damage")?;
    player
        .wait_text("[data-testid='slot-entry'][data-kind='spell-1']", "3/4")
        .await?;
    dm.wait_text(panel, "Cinder Fan")
        .await
        .context("the DM sees what is cast")?;
    dm.wait_text("[data-testid='effect-open']", "2 targets are still open")
        .await?;
    dm.wait_text("[data-testid='effect-apply']", "Apply anyway")
        .await?;

    // Nothing rolls by itself: the DM types both saves, the player the damage.
    dm.wait_count("[data-testid='owed']", 3).await?;
    dm.fill(number, "3").await?;
    dm.click(enter).await?;
    dm.wait_count("[data-testid='owed']", 2).await?;
    dm.wait_idle().await?;
    dm.fill(number, "25").await?;
    dm.click(enter).await?;
    dm.wait_count("[data-testid='owed']", 1).await?;
    dm.wait_idle().await?;
    player.wait_idle().await?;
    player.fill(number, "8").await?;
    player.click(enter).await?;
    player
        .wait_text("[data-testid='effect-waits']", "Waiting for the DM")
        .await
        .context("the player has nothing left to roll")?;
    dm.wait_text(&effect_target(1, "target-rolled"), "8 fire")
        .await?;
    dm.wait_idle().await?;
    for (line, damage, why) in [
        (1, "8", "a failed save takes everything"),
        (2, "4", "a save takes half"),
    ] {
        let shown = dm
            .input_value(&effect_target(line, "target-damage"))
            .await?;
        ensure!(shown == damage, "{why}: {shown}");
    }
    // The DM knows better: the first one resists.
    dm.click(&effect_target(1, "defence-resistant")).await?;
    dm.click("[data-testid='effect-apply']").await?;
    for goblin in &both {
        dm.wait_text(&row(goblin, "overview-hp"), "3/7")
            .await
            .context("one press applies it to both")?;
    }
    dm.wait_count(panel, 0).await?;
    player
        .wait_count(panel, 0)
        .await
        .context("nothing waits any more")?;
    dm.wait_idle().await?;

    // An attack is two parts, and the targets stay the same.
    player.click(&button(0)).await?;
    player.wait_for("[data-testid='targets']").await?;
    pick_goblins(player, &both[1..]).await?;
    player.click("[data-testid='cast-now']").await?;
    player
        .wait_text("[data-testid='owed-text']", "Goblin 2: +7 to hit")
        .await?;
    player.wait_idle().await?;
    player.fill(number, "24").await?;
    player.click(enter).await?;
    player
        .wait_text("[data-testid='effect-waits']", "Waiting for the DM")
        .await
        .context("the DM says whether it hits")?;
    dm.click("[data-testid='effect-judge']").await?;
    player
        .wait_text("[data-testid='owed-text']", "Goblin 2: 2d10 fire")
        .await
        .context("only a hit asks for damage")?;
    player.wait_idle().await?;
    player.fill(number, "2").await?;
    player.click(enter).await?;

    // The poison on the bolt goes on to whoever was hit.
    dm.wait_idle().await?;
    dm.click("[data-testid='effect-then']").await?;
    dm.fill("[data-testid='step-dc']", "11").await?;
    dm.fill("[data-testid='step-damage']", "2d6 poison").await?;
    dm.click("[data-testid='step-add']").await?;
    dm.wait_text(
        "[data-testid='effect-next']",
        "Then Constitution save, DC 11: 2d6 poison, for",
    )
    .await?;
    dm.wait_text("[data-testid='effect-apply']", "Apply")
        .await?;
    dm.wait_idle().await?;
    dm.click("[data-testid='effect-apply']").await?;
    dm.wait_text(&row(&second, "overview-hp"), "1/7").await?;
    dm.wait_text(
        "[data-testid='effect-step']",
        "Constitution save, DC 11: 2d6 poison",
    )
    .await?;
    dm.wait_text(&effect_target(1, "effect-target-name"), "Goblin 2")
        .await
        .context("the next step asks the same target")?;
    dm.wait_idle().await?;
    dm.click("[data-testid='effect-withdraw']").await?;
    player.wait_count(panel, 0).await?;
    dm.wait_count(panel, 0).await?;
    dm.wait_idle().await?;

    // Rolling by itself is a choice.
    dm.click_menu("rolls-button").await?;
    ensure!(
        dm.local_storage("localtt.rolls").await?.as_deref() == Some("monsters"),
        "the browser remembers who rolls"
    );
    player.click(&button(1)).await?;
    player.wait_for("[data-testid='targets']").await?;
    pick_goblins(player, &both).await?;
    player.click("[data-testid='cast-now']").await?;
    dm.wait_text(panel, "For all: 3d6 fire").await?;
    dm.wait_count("[data-testid='owed']", 1)
        .await
        .context("the saves of the goblins roll by themselves")?;
    player.click("[data-testid='effect-withdraw']").await?;
    dm.wait_count(panel, 0)
        .await
        .context("a player can take it back")?;

    // A monster attacks from its own sheet, with a magical blade.
    let aria = card_id(dm, "Aria").await?;
    dm.click(&row(&aria, "initiative-open")).await?;
    dm.click("[data-testid='edit-button']").await?;
    dm.fill(
        "[data-testid='edit-resistances']",
        "poison; slashing from nonmagical attacks",
    )
    .await?;
    dm.click("[data-testid='edit-save']").await?;
    dm.wait_text("[data-testid='traits']", "poison; slashing")
        .await?;
    dm.wait_idle().await?;
    dm.click(&row(&first, "initiative-open")).await?;
    dm.click("[data-testid='aim']").await?;
    dm.click("[data-testid='aim-magical']").await?;
    dm.click_text("[data-testid='aim-form'] label", "Aria")
        .await?;
    dm.click("[data-testid='aim-send']").await?;
    dm.wait_text("[data-testid='effect-step']", "+4 to hit")
        .await?;
    dm.wait_text("[data-testid='effect-step']", "(magical)")
        .await?;
    dm.wait_text(&effect_target(1, "effect-target-name"), "Aria")
        .await
        .context("the DM rolls for the goblin")?;
    dm.fill(number, "24").await?;
    dm.click("[data-testid='owed-natural']").await?;
    dm.click(enter).await?;
    dm.click("[data-testid='effect-judge']").await?;
    dm.wait_text(&effect_target(1, "owed"), "2d6+2 slashing")
        .await
        .context("a natural 20 asks for double dice")?;

    // Aria's sheet says that she resists the poison, and not this blade.
    dm.wait_idle().await?;
    for (index, rolled) in [(1, "9"), (2, "5")] {
        let number = format!("label.owed-number:nth-child({index}) input");
        dm.fill(&number, rolled).await?;
    }
    dm.click(enter).await?;
    for (kind, resists) in [("poison", "true"), ("slashing", "false")] {
        let switch = format!("[aria-label='Resistant, {kind}']");
        dm.wait_attr(&switch, "aria-pressed", resists).await?;
    }
    dm.wait_text("[data-testid='defence-note']", "Damage resistances")
        .await
        .context("the DM sees why")?;
    ensure!(
        player.count("[data-testid='defence-note']").await? == 0,
        "a player does not learn what a target resists"
    );
    dm.wait_idle().await?;
    dm.click("[data-testid='effect-apply']").await?;
    dm.wait_text("[data-testid='initiative-row']", "16/27")
        .await
        .context("half of the poison and all of the slashing")?;
    march(dm, player).await?;
    for browser in [dm, player] {
        browser
            .wait_attr("[data-testid='shell']", "data-error", "false")
            .await?;
    }
    Ok(())
}

/// Everybody walks for nine hours. The player gives their own save, and the DM's
/// creatures roll by themselves, as the DM chose before.
async fn march(dm: &Browser, player: &Browser) -> anyhow::Result<()> {
    dm.wait_idle().await?;
    dm.show_detail("expanded").await?;
    dm.click("[data-testid='clock']").await?;
    dm.fill("[data-testid='travel-hours']", "9").await?;
    dm.click("[data-testid='travel-button']").await?;
    player
        .wait_text(
            "[data-testid='owed-text']",
            "Aria: Constitution save, DC 11",
        )
        .await
        .context("the player is asked on their own screen")?;
    dm.wait_count("[data-testid='owed']", 1)
        .await
        .context("only the player still has to roll")?;
    player.wait_idle().await?;
    player.fill("[data-testid='owed-number']", "10").await?;
    player.click("[data-testid='owed-enter']").await?;
    dm.wait_count("[data-testid='owed']", 0).await?;
    dm.wait_idle().await?;
    dm.click("[data-testid='effect-apply']").await?;
    player
        .wait_for("[data-testid='exhaustion-text']")
        .await
        .context("10 is too low for a DC of 11")
}

async fn equip_from_search(browser: &Browser, query: &str, name: &str) -> anyhow::Result<()> {
    browser.fill("[data-testid='item-search']", query).await?;
    browser.click("[data-testid='item-search-button']").await?;
    browser.wait_text("[data-testid='item-hit']", name).await?;
    browser.click("[data-testid='item-hit']").await?;
    browser
        .select_value("[data-testid='inventory-item-state']", "equipped")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    browser.wait_idle().await
}

/// What the caster wears and holds is in the way: a shield without the
/// proficiency, once the sheet says what they can wear, and full hands.
async fn cast_in_armor(browser: &Browser, cantrip: &str) -> anyhow::Result<()> {
    equip_from_search(browser, "shield", "Shield").await?;
    browser
        .wait_text("[data-testid='ac-value']", "14")
        .await
        .context("the shield adds to the armor class")?;
    let hint = "[data-testid='stat-row'] .hint";
    ensure!(
        browser.count(hint).await? == 0,
        "an empty proficiency box says nothing against the shield"
    );

    browser.click("[data-testid='edit-button']").await?;
    browser
        .fill("[data-testid='edit-armor']", "light armor")
        .await?;
    browser.click("[data-testid='edit-save']").await?;
    browser
        .wait_text(hint, "DIS.")
        .await
        .context("initiative has disadvantage")?;
    browser
        .wait_text("[data-testid='inventory-problems']", "NOT PROFICIENT")
        .await
        .context("the row of the shield says why")?;
    browser.click(cantrip).await?;
    browser
        .wait_text(
            "[data-testid='cast-problems']",
            "no proficiency with Shield",
        )
        .await
        .context("the form says that the shield is in the way")?;
    browser.click("[data-testid='cast-cancel']").await?;

    equip_from_search(browser, "longsword", "Longsword").await?;
    browser
        .wait_text(
            "[data-testid='attack-versatile']",
            "versatile, without the shield",
        )
        .await
        .context("the attack line says that the shield takes a hand")?;
    browser.click(cantrip).await?;
    browser
        .wait_text(
            "[data-testid='cast-problems']",
            "both hands full with Shield, Longsword",
        )
        .await
        .context("the form says that no hand is free")?;
    browser.click("[data-testid='cast-cancel']").await?;
    browser.wait_idle().await
}

async fn item_attack(journey: &mut Journey) -> anyhow::Result<()> {
    let browser = journey.browser();
    browser.enter_campaign(journey.server().token()).await?;
    flows::create_character(
        browser,
        &Character::new("Aria Weapons")
            .class("Fighter")
            .level(5)
            .max_hp(32)
            .abilities("16,12,14,10,10,10"),
    )
    .await?;

    browser
        .fill("[data-testid='item-search']", "longsword")
        .await?;
    browser
        .click("[data-testid='item-search-button']")
        .await
        .context("the item search runs")?;
    browser
        .wait_count("[data-testid='item-hit']", 1)
        .await
        .context("the item search finds the longsword")?;
    browser
        .wait_text("[data-testid='item-hit']", "Longsword")
        .await?;

    browser
        .fill("[data-testid='item-search']", "fire bolt")
        .await?;
    browser
        .click("[data-testid='item-search-button']")
        .await
        .context("the item search runs again")?;
    browser
        .wait_count("[data-testid='item-hit']", 0)
        .await
        .context("an item-only search hides the fire bolt spell")?;

    browser
        .fill("[data-testid='item-search']", "longsword")
        .await?;
    browser.click("[data-testid='item-search-button']").await?;
    browser.wait_count("[data-testid='item-hit']", 1).await?;
    browser
        .click("[data-testid='item-hit']")
        .await
        .context("the longsword hit selects the reference")?;
    browser
        .wait_text("[data-testid='item-reference']", "fixture:item/longsword")
        .await
        .context("the reference line names the content id")?;
    ensure!(
        browser
            .input_value("[data-testid='inventory-item-name']")
            .await?
            .trim()
            == "Longsword",
        "selecting a hit fills the item name"
    );
    browser
        .fill("[data-testid='inventory-item-name']", "Longsword +1")
        .await?;
    browser
        .wait_text("[data-testid='item-reference']", "fixture:item/longsword")
        .await
        .context("editing the name keeps the selected reference")?;
    browser
        .click("[data-testid='item-reference-clear']")
        .await
        .context("the source line offers Clear")?;
    browser
        .wait_count("[data-testid='item-reference']", 0)
        .await
        .context("Clear drops the selected reference")?;
    browser
        .fill("[data-testid='inventory-item-name']", "Longsword")
        .await?;
    browser
        .click("[data-testid='item-search-button']")
        .await
        .context("the search can run again after clearing")?;
    browser.wait_count("[data-testid='item-hit']", 1).await?;
    browser
        .click("[data-testid='item-hit']")
        .await
        .context("the longsword hit is picked again")?;
    browser
        .wait_text("[data-testid='item-reference']", "fixture:item/longsword")
        .await?;
    browser
        .select_value("[data-testid='inventory-item-state']", "equipped")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await
        .context("the linked longsword is added")?;
    browser.wait_idle().await?;

    browser
        .wait_count("[data-testid='attack-row']", 1)
        .await
        .context("the equipped, linked longsword has an attack row")?;
    browser
        .wait_text("[data-testid='attack-name']", "Longsword")
        .await?;
    browser
        .wait_text("[data-testid='attack-bonus']", "+6")
        .await
        .context("a strength fighter attacks with +6")?;
    browser
        .wait_text("[data-testid='attack-damage']", "1d8+3 slashing")
        .await?;
    browser
        .wait_text("[data-testid='attack-versatile']", "1d10+3 versatile")
        .await?;
    let critical = "[data-testid='attack-critical']";
    browser.click(critical).await?;
    browser
        .wait_text("[data-testid='attack-versatile']", "2d10+3 versatile")
        .await
        .context("a critical hit doubles the dice and not the bonus")?;
    browser.click("[data-testid='attack-damage']").await?;
    browser
        .wait_text("[data-testid='roll-slip']", "Longsword, critical damage")
        .await?;
    browser
        .wait_attr(critical, "aria-pressed", "false")
        .await
        .context("the next damage is a normal one again")?;
    browser.wait_idle().await?;
    for (weapons, bonus, untrained) in [("Daggers", "+3", 1), ("Martial weapons", "+6", 0)] {
        browser.click("[data-testid='edit-button']").await?;
        browser
            .fill("[data-testid='edit-weapons']", weapons)
            .await?;
        browser.click("[data-testid='edit-save']").await?;
        browser.wait_idle().await?;
        browser
            .wait_text("[data-testid='attack-bonus']", bonus)
            .await
            .with_context(|| format!("{weapons} decide the longsword's bonus"))?;
        browser
            .wait_count("[data-testid='attack-untrained']", untrained)
            .await?;
    }

    browser
        .click("[data-testid='inventory-item-link']")
        .await
        .context("the inventory row links its content")?;
    browser
        .wait_text("[data-testid='reference-panel'] h3", "Longsword")
        .await
        .context("the reference shows the linked item")?;
    browser.click("[data-testid='reference-back']").await?;

    browser
        .click("[data-testid='inventory-edit'] summary")
        .await
        .context("the inventory row exposes its edit form")?;
    browser
        .select_value("[data-testid='inventory-edit-state']", "both hands")
        .await?;
    browser
        .click("[data-testid='inventory-edit-apply']")
        .await?;
    browser
        .wait_text("[data-testid='attack-damage']", "1d10+3 slashing")
        .await
        .context("held with both hands, the longsword deals its larger dice")?;
    browser
        .wait_count("[data-testid='attack-versatile']", 0)
        .await?;
    browser.wait_idle().await?;
    if browser
        .count("[data-testid='inventory-edit'][open]")
        .await?
        == 0
    {
        browser
            .click("[data-testid='inventory-edit'] summary")
            .await?;
    }
    browser
        .select_value("[data-testid='inventory-edit-state']", "carried")
        .await?;
    browser
        .click_dom("[data-testid='inventory-edit-apply']")
        .await
        .context("the carried state is applied")?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='attack-row']", 0)
        .await
        .context("a carried weapon drops out of the attack list")?;
    browser
        .wait_text("[data-testid='attack-empty']", "Equip a weapon")
        .await
        .context("the attack panel falls back to its empty state")?;

    browser
        .fill("[data-testid='item-search']", "thieves")
        .await?;
    browser.click("[data-testid='item-search-button']").await?;
    browser
        .wait_count("[data-testid='item-hit']", 1)
        .await
        .context("the item search finds the gear entry")?;
    browser
        .wait_text("[data-testid='item-hit']", "Thieves' Tools")
        .await?;
    browser
        .click("[data-testid='item-hit']")
        .await
        .context("the gear hit selects its reference")?;
    browser
        .wait_text(
            "[data-testid='item-reference']",
            "fixture:item/thieves-tools",
        )
        .await?;
    browser
        .select_value("[data-testid='inventory-item-state']", "carried")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='inventory-row']", 2)
        .await
        .context("the gear joins the carried longsword")?;
    browser
        .wait_count("[data-testid='attack-row']", 0)
        .await
        .context("a gear item adds no attack line")?;
    shoot_and_collect(browser).await?;

    browser
        .wait_attr("[data-testid='shell']", "data-error", "false")
        .await
        .context("the item journey reports no errors")?;
    Ok(())
}

/// A bow takes an arrow with each roll to hit, and half of them come back.
async fn shoot_and_collect(browser: &Browser) -> anyhow::Result<()> {
    browser
        .fill("[data-testid='item-search']", "shortbow")
        .await?;
    browser.click("[data-testid='item-search-button']").await?;
    browser
        .wait_text("[data-testid='item-hit']", "Shortbow")
        .await?;
    browser.click("[data-testid='item-hit']").await?;
    browser
        .select_value("[data-testid='inventory-item-state']", "equipped")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    browser.wait_idle().await?;
    browser.wait_count("[data-testid='attack-row']", 1).await?;
    browser
        .wait_count("[data-testid='attack-ammunition']", 0)
        .await
        .context("a sheet without arrows does not count them")?;

    browser
        .fill("[data-testid='inventory-item-name']", "Arrows")
        .await?;
    browser
        .fill("[data-testid='inventory-item-qty']", "2")
        .await?;
    browser
        .select_value("[data-testid='inventory-item-state']", "carried")
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    let ammunition = "[data-testid='attack-ammunition']";
    browser.wait_text(ammunition, "Arrows: 2 left").await?;
    for left in ["Arrows: 1 left", "Arrows: none left"] {
        browser.wait_idle().await?;
        browser.click("[data-testid='attack-bonus']").await?;
        browser
            .wait_text(ammunition, left)
            .await
            .context("a roll to hit takes an arrow")?;
    }
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='inventory-shot']", "2 shot")
        .await?;
    browser.click("[data-testid='inventory-collect']").await?;
    browser
        .wait_text(ammunition, "Arrows: 1 left")
        .await
        .context("half of them are found")?;
    browser
        .wait_count("[data-testid='inventory-collect']", 0)
        .await
}

async fn entity_id(browser: &Browser) -> anyhow::Result<EntityId> {
    let raw = browser
        .optional_attr("[data-testid='entity-detail']", "data-entity-id")
        .await?
        .context("the selected entity exposes its id")?;
    let uuid = Uuid::parse_str(&raw).with_context(|| format!("parsing entity id {raw:?}"))?;
    Ok(EntityId::from_uuid(uuid))
}

async fn formatted_text(journey: &mut Journey) -> anyhow::Result<()> {
    let dm = journey.browser();
    let text = "[data-testid='reference-text']";
    dm.enter_simple_campaign(journey.server().token()).await?;

    flows::show_screen(dm, "reference").await?;
    let look_up = async |words: &str, name: &str| {
        dm.fill("[data-testid='reference-search']", words).await?;
        dm.click("[data-testid='reference-search-button']").await?;
        dm.click_text("[data-testid='reference-hit']", name).await
    };
    look_up("ring of protection", "Ring of Protection").await?;
    dm.wait_text(text, "You gain a +1 bonus to AC").await?;
    dm.wait_attr("[data-testid='pack-picture']", "alt", "A gold ring")
        .await
        .context("the picture of the pack")?;
    dm.wait_js(
        "const picture = document.querySelector(\"[data-testid='pack-picture']\"); \
         return picture !== null && picture.naturalWidth === 160;",
    )
    .await
    .context("the browser can draw the picture")?;
    // A download leaves the page, so the page notes what is saved. The policy of
    // the page lets no script be added to it, only its functions be replaced.
    dm.wait_js(
        "let file = null; \
         const address = URL.createObjectURL; \
         URL.createObjectURL = blob => { file = blob; return address.call(URL, blob); }; \
         HTMLAnchorElement.prototype.click = async function () { \
             document.body.dataset.saved = this.download + '|' + await file.text(); \
         }; \
         return true;",
    )
    .await?;
    dm.click("[data-testid='pack-file']").await?;
    dm.wait_js(
        "return (document.body.dataset.saved || '') \
             .startsWith('ring-of-protection-crafting.txt|Crafting notes: 1,000 gp');",
    )
    .await
    .context("a linked file can be saved")?;

    look_up("barbarian", "Barbarian").await?;
    dm.wait_text(text, "Reckless Attack").await?;
    ensure!(
        dm.count(&format!("{text} h4")).await? > 0 && dm.count(&format!("{text} li")).await? > 0,
        "the rules have headings and lists"
    );
    ensure!(
        !dm.text(text).await?.contains("###"),
        "Markdown shows as typed"
    );
    Ok(())
}
