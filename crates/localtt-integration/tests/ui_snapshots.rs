//! UI snapshot loop: drive a representative journey, then capture and report it.
//!
//! The test is ignored by the normal gate because it needs Firefox and
//! geckodriver. Run it with `just ui-shot` and inspect `target/ui/latest`.

mod support;

use std::path::Path;

use anyhow::{Context, ensure};
use support::{
    browser::Browser,
    flows::{self, Character},
    scenario::{DESKTOP, MOBILE, Scenario},
    server::TestServer,
};

/// A picture to attach to a page.
const PICTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/examples/pack.home/items/ring-of-protection.png"
);

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Firefox and geckodriver; run with `just ui-shot`"]
async fn ui_snapshots() {
    let mut server = TestServer::start("UI Snapshot")
        .await
        .expect("the browser-test server starts");
    let mut browser = match Browser::launch(server.base_url()).await {
        Ok(browser) => browser,
        Err(error) => {
            let _ = server.shutdown().await;
            panic!("the browser starts: {error:#}");
        }
    };
    let mut scenario = match Scenario::start("character-sheet") {
        Ok(scenario) => scenario,
        Err(error) => {
            let _ = browser.shutdown().await;
            let _ = server.shutdown().await;
            panic!("the UI scenario starts: {error:#}");
        }
    };

    let result = run_scenario(&server, &browser, &mut scenario).await;
    if let Err(error) = &result {
        scenario.record_error(error);
        browser.capture_failure("ui-snapshot").await;
    }
    let report = scenario.finish();
    browser
        .shutdown()
        .await
        .expect("the browser session closes");
    server.shutdown().await.expect("the test server stops");

    if let Err(error) = result {
        panic!("UI snapshot scenario failed: {error:#}");
    }
    assert!(
        scenario.problems().is_empty(),
        "{}",
        scenario.problems().join("\n")
    );
    let report = report.expect("the UI snapshot report is written");
    println!("UI snapshots written to {}", report.display());
}

async fn run_scenario(
    server: &TestServer,
    browser: &Browser,
    scenario: &mut Scenario,
) -> anyhow::Result<()> {
    browser
        .wait_for("[data-testid='token-input']")
        .await
        .context("the login form mounts")?;
    scenario.capture(browser, "login", DESKTOP).await?;
    scenario.capture(browser, "login", MOBILE).await?;

    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    browser.enter_campaign(server.token()).await?;

    let campaign = browser.text("[data-testid='campaign-name']").await?;
    ensure!(
        campaign.trim() == "UI Snapshot",
        "unexpected campaign name {campaign:?}"
    );

    flows::create_character(
        browser,
        &Character::new("Aria Vale")
            .class("Wizard")
            .level(5)
            .max_hp(27)
            .abilities("8,14,14,18,12,10"),
    )
    .await?;
    add_item(browser, "Spellbook", "1", "equipped").await?;
    add_item(browser, "Potion of Healing", "2", "carried").await?;
    add_item_from_search(
        browser,
        "longsword",
        "fixture:item/longsword",
        "Longsword",
        "equipped",
    )
    .await?;
    spend_slot(browser).await?;
    add_spell_from_search(
        browser,
        "fire",
        "fixture:spell/fire-bolt",
        "Fire Bolt",
        Some("Wizard"),
        1,
    )
    .await?;
    add_spell_from_search(browser, "shield", "fixture:spell/shield", "Shield", None, 2).await?;
    roll(browser).await?;
    advance_clock(browser).await?;

    scenario.capture(browser, "character", DESKTOP).await?;
    scenario.capture(browser, "character", MOBILE).await?;
    scenario
        .capture_scrolled(
            browser,
            "character-detail",
            MOBILE,
            "[data-testid='detail-panel']",
        )
        .await?;
    scenario
        .capture_scrolled(browser, "spells", DESKTOP, "[data-testid='spell-panel']")
        .await?;
    scenario
        .capture_scrolled(browser, "spells", MOBILE, "[data-testid='spell-panel']")
        .await?;
    browser.click("[data-testid='attack-bonus']").await?;
    browser
        .wait_for("[data-testid='roll-slip']")
        .await
        .context("the attack roll shows its result")?;
    browser.wait_idle().await?;
    scenario
        .capture_scrolled(
            browser,
            "attacks",
            DESKTOP,
            "[data-testid='attack-section']",
        )
        .await?;
    scenario
        .capture_scrolled(browser, "attacks", MOBILE, "[data-testid='attack-section']")
        .await?;
    browser
        .click("[data-testid='feature-row'] summary")
        .await
        .context("the class put features on the sheet")?;
    browser
        .wait_text("[data-testid='feature-row']", "from a spellbook")
        .await?;
    for size in [DESKTOP, MOBILE] {
        scenario
            .capture_scrolled(browser, "features", size, "[data-testid='features']")
            .await?;
    }
    browser.click("[data-testid='check-sheet']").await?;
    browser
        .wait_for("[data-testid='check-result']")
        .await
        .context("the check answers")?;
    scenario
        .capture_scrolled(browser, "check", MOBILE, "[data-testid='sheet-check']")
        .await?;
    level_up(scenario).await?;

    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    browser.scroll_top().await?;
    open_handout(browser, scenario).await?;
    scenario
        .capture_scrolled(browser, "handout", DESKTOP, "[data-testid='entity-detail']")
        .await?;
    prepare_loot(browser, scenario).await?;
    browser
        .click_menu("debug-button")
        .await
        .context("the debug panel opens")?;
    browser
        .wait_for("[data-testid='diagnostics']")
        .await
        .context("the diagnostics endpoint answers")?;
    scenario.capture(browser, "debug", DESKTOP).await?;
    browser
        .click_menu("debug-button")
        .await
        .context("the debug panel closes")?;
    browser.click("[data-testid='clock']").await?;
    browser.click("[data-testid='rest-who'] summary").await?;
    scenario.capture(browser, "time", DESKTOP).await?;
    browser.click("[data-testid='popover-close']").await?;
    open_battle(browser, scenario).await?;
    browser
        .click_menu("theme-button")
        .await
        .context("the page switches to candlelight")?;
    browser
        .wait_attr("html", "data-theme", "candlelight")
        .await
        .context("the document carries the theme")?;
    scenario.capture(browser, "candlelight", DESKTOP).await?;
    browser
        .click_menu("theme-button")
        .await
        .context("the page goes on to the next theme")?;
    // Last, because the battle counts the party.
    import_sheet(browser, scenario).await
}

/// Shows new levels with open choices, on a server of its own with the whole
/// reference.
async fn level_up(scenario: &mut Scenario) -> anyhow::Result<()> {
    let mut server = TestServer::start_with_pack("Levels").await?;
    let mut browser = Browser::launch(server.base_url()).await?;
    let result = level_up_forms(&server, &browser, scenario).await;
    if result.is_err() {
        browser.capture_failure("ui-snapshot-level-up").await;
    }
    browser.shutdown().await?;
    server.shutdown().await?;
    result
}

async fn level_up_forms(
    server: &TestServer,
    browser: &Browser,
    scenario: &mut Scenario,
) -> anyhow::Result<()> {
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    browser.enter_campaign(server.token()).await?;
    let wizard = Character::new("Aria Vale")
        .class("Wizard")
        .level(5)
        .max_hp(27);
    flows::create_character(browser, &wizard).await?;
    browser.show_detail("expanded").await?;
    browser.click("[data-testid='level-up-button']").await?;
    browser
        .wait_for("[data-testid='level-up-spell-list']")
        .await
        .context("the spells of a wizard are listed")?;
    browser.wait_idle().await?;
    let form = "[data-testid='level-up']";
    let spells = "[data-testid='level-up-spells']";
    for size in [DESKTOP, MOBILE] {
        for (name, at) in [("level-up", form), ("level-up-spells", spells)] {
            scenario.capture_scrolled(browser, name, size, at).await?;
        }
    }
    browser.click("[data-testid='level-up-new-class']").await?;
    browser
        .fill("[data-testid='level-up-class']", "Fighter")
        .await?;
    browser
        .wait_for("[data-testid='requirement']")
        .await
        .context("a second class asks for scores")?;
    let options = "[data-testid='level-up-options']";
    for (name, at) in [("level-up-class", form), ("level-up-options", options)] {
        browser.wait_for(at).await?;
        scenario
            .capture_scrolled(browser, name, DESKTOP, at)
            .await?;
    }
    browser.click("[data-testid='level-up-cancel']").await?;
    creation_form(browser, scenario).await
}

/// Every page of the form for a new character, half filled in.
async fn creation_form(browser: &Browser, scenario: &mut Scenario) -> anyhow::Result<()> {
    let tick = async |testid: &str, name: &str| {
        let row = format!("[data-testid='{testid}'][data-name='{name}'] input");
        browser.click(&row).await
    };
    let page = async |name: &str| {
        let tab = format!("[data-testid='guide-tab'][data-page='{name}']");
        browser.click(&tab).await
    };
    let form = "[data-testid='character-guide']";
    flows::open_new(browser, "new-character").await?;
    browser.click("[data-testid='character-guided']").await?;
    browser
        .fill("[data-testid='guide-name']", "Mira Stone")
        .await?;
    tick("guide-race", "Dwarf").await?;
    browser.wait_for("[data-testid='guide-subrace']").await?;
    tick("guide-subrace", "Hill Dwarf").await?;
    page("Class").await?;
    tick("guide-class", "Cleric").await?;
    browser
        .wait_text("[data-testid='guide-class-brings']", "Spellcasting")
        .await?;
    page("Background").await?;
    tick("guide-background", "Acolyte").await?;
    browser
        .wait_text("[data-testid='guide-feature']", "Shelter")
        .await?;
    for size in [DESKTOP, MOBILE] {
        for name in [
            "Race",
            "Class",
            "Scores",
            "Background",
            "Equipment",
            "Person",
        ] {
            page(name).await?;
            let shot = format!("create-{}", name.to_lowercase());
            scenario
                .capture_scrolled(browser, &shot, size, form)
                .await?;
        }
    }
    Ok(())
}

/// Fills a character from a PDF and shows what is left to do by hand.
async fn import_sheet(browser: &Browser, scenario: &mut Scenario) -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("mira.pdf");
    std::fs::write(&path, flows::filled_in_sheet())?;
    flows::open_new(browser, "new-character").await?;
    scenario.capture(browser, "new-character", DESKTOP).await?;
    browser
        .attach(
            "[data-testid='import-sheet']",
            path.to_str().context("the path is text")?,
        )
        .await?;
    browser
        .wait_for("[data-testid='import-open']")
        .await
        .context("the character is there with its PDF")?;
    browser.wait_idle().await?;
    for size in [DESKTOP, MOBILE] {
        scenario
            .capture_scrolled(browser, "import", size, "[data-testid='entity-detail']")
            .await?;
    }
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    browser.scroll_top().await
}

/// Shows the desk, a running battle and a sheet open beside it.
async fn open_battle(browser: &Browser, scenario: &mut Scenario) -> anyhow::Result<()> {
    browser.click("[data-testid='detail-close']").await?;
    flows::add_paper_player(browser, "Borin", "18", "44", "13").await?;
    flows::add_paper_player(browser, "Mirelle", "15", "31", "15").await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "desk", DESKTOP).await?;

    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    browser.click("[data-testid='initiative-party']").await?;
    browser.click("[data-testid='initiative-add']").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 3)
        .await
        .context("the party joins the battle")?;
    flows::add_goblins_to_battle(browser, "4").await?;
    browser
        .wait_count("[data-testid='initiative-row']", 7)
        .await
        .context("the goblins join the battle")?;
    browser
        .click("[data-testid='battle-setup'] summary")
        .await?;
    browser.click("[data-testid='initiative-advance']").await?;

    let select = "[data-testid='initiative-row']:nth-child(odd) [data-testid='initiative-select']";
    for _ in 0..browser.count(select).await? {
        let next = format!("{select}:not(:checked)");
        browser.scroll_to(&next).await?;
        browser.click(&next).await?;
    }
    browser
        .fill("[data-testid='selection-amount']", "5")
        .await?;
    browser.click("[data-testid='selection-damage']").await?;
    browser.wait_idle().await?;
    browser.fill("[data-testid='status-name']", "Prone").await?;
    browser.fill("[data-testid='status-rounds']", "3").await?;
    browser.click("[data-testid='status-add']").await?;
    browser
        .wait_count("[data-testid='selection-bar']", 0)
        .await
        .context("the status is on every selected row")?;
    browser.wait_idle().await?;
    browser
        .click("[data-testid='initiative-row']:nth-child(2) [data-testid='initiative-select']")
        .await?;
    let second = "[data-testid='initiative-row']:nth-child(2)";
    browser
        .click(&format!("{second} [data-testid='initiative-more'] summary"))
        .await?;
    browser
        .click(&format!("{second} [data-testid='initiative-hide']"))
        .await?;
    browser
        .wait_for("[data-testid='initiative-hidden']")
        .await
        .context("a hidden row is marked")?;
    browser.wait_idle().await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "battle", DESKTOP).await?;
    browser.click("[data-testid='selection-give']").await?;
    browser.wait_for("[data-testid='give-names']").await?;
    scenario.capture(browser, "give", DESKTOP).await?;
    browser.click("[data-testid='popover-close']").await?;
    browser.scroll_to("[data-testid='desk-card']").await?;
    scenario.capture(browser, "desk-selected", MOBILE).await?;
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    // The bar for the selection lies over the lower rows until they are scrolled up.
    browser
        .scroll_to("[data-testid='initiative-row']:nth-child(3)")
        .await?;

    browser
        .click_text("[data-testid='initiative-open']", "Aria Vale")
        .await?;
    browser
        .wait_text("[data-testid='entity-name']", "Aria Vale")
        .await
        .context("the sheet opens beside the battle")?;
    browser.wait_idle().await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "battle-sheet", DESKTOP).await?;
    scenario.capture(browser, "battle-sheet", MOBILE).await?;
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;

    browser
        .click("[data-testid='inventory-edit'] summary")
        .await?;
    browser.click("[data-testid='coins-give'] summary").await?;
    for size in [DESKTOP, MOBILE] {
        scenario
            .capture_scrolled(browser, "giving", size, "[data-testid='coins']")
            .await?;
    }
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;

    browser.click("[data-testid='edit-button']").await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "sheet-edit", DESKTOP).await?;
    scenario.capture(browser, "sheet-edit", MOBILE).await?;
    scenario
        .capture_scrolled(
            browser,
            "sheet-edit-text",
            DESKTOP,
            "[data-testid='edit-languages']",
        )
        .await?;
    browser.click("[data-testid='edit-cancel']").await?;
    browser.wait_idle().await?;

    browser.show_detail("simple").await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "simple-sheet", DESKTOP).await?;
    browser.click("[data-testid='detail-close']").await?;
    browser.scroll_top().await?;
    scenario.capture(browser, "simple-battle", DESKTOP).await?;
    scenario.capture(browser, "simple-battle", MOBILE).await?;
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    browser.show_detail("expanded").await?;
    browser
        .click_text("[data-testid='initiative-open']", "Aria Vale")
        .await?;
    browser.wait_idle().await
}

/// Prepares a magic item nobody has identified: the filled form, then the page.
async fn prepare_loot(browser: &Browser, scenario: &mut Scenario) -> anyhow::Result<()> {
    let form = |field: &str| format!("[data-testid='item-form'] [data-testid='{field}']");
    browser.click_menu("menu-new-button").await?;
    scenario.capture(browser, "new", DESKTOP).await?;
    browser.click("[data-testid='new-item']").await?;
    browser.fill(&form("item-search"), "longsword").await?;
    browser.click(&form("item-search-button")).await?;
    browser
        .click_text(&form("item-hit"), "Longsword")
        .await
        .context("the item is found")?;
    browser
        .select_value(&form("inventory-item-plus"), "1")
        .await
        .context("a weapon can be made magic")?;
    browser.click(&form("inventory-item-unidentified")).await?;
    browser
        .fill(&form("inventory-look-name"), "Old sword")
        .await?;
    scenario
        .capture_scrolled(browser, "loot-form", DESKTOP, "[data-testid='item-form']")
        .await?;
    browser.click("[data-testid='create-item-button']").await?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='entity-name']", "Old sword")
        .await
        .context("an untitled item is named after what players see")?;
    scenario
        .capture_scrolled(browser, "loot", DESKTOP, "[data-testid='entity-detail']")
        .await?;
    browser.click("[data-testid='screen-papers']").await?;
    browser
        .wait_for("[data-testid='papers-panel']")
        .await
        .context("the tab goes back to the list")?;
    scenario.capture(browser, "papers", DESKTOP).await?;
    flows::show_screen(browser, "log").await?;
    scenario.capture(browser, "log", DESKTOP).await?;
    flows::show_screen(browser, "home").await
}

/// Follows a link into the reference, then writes a letter.
async fn open_handout(browser: &Browser, scenario: &mut Scenario) -> anyhow::Result<()> {
    browser
        .click("[data-testid='attack-name']")
        .await
        .context("the attack links to its reference entry")?;
    browser
        .wait_text("[data-testid='reference-panel'] .entry", "Longsword")
        .await
        .context("the reference entry opens")?;
    for size in [DESKTOP, MOBILE] {
        scenario.capture(browser, "reference", size).await?;
    }
    browser
        .set_window_size(DESKTOP.width(), DESKTOP.height())
        .await?;
    flows::create_page(
        browser,
        "A sealed letter",
        "The vault opens only at dawn. Bring the silver key and come alone.",
        true,
    )
    .await?;
    let folder = tempfile::tempdir()?;
    let story = folder.path().join("The first vault.md");
    std::fs::write(&story, "# The first vault\n\nBuilt in the year of the owl.")?;
    for path in [Path::new(PICTURE), &story] {
        let name = path.file_name().and_then(|name| name.to_str());
        browser
            .attach(
                "[data-testid='file-input']",
                path.to_str().context("the path is text")?,
            )
            .await?;
        browser
            .wait_text(
                "[data-testid='files']",
                name.context("the file has a name")?,
            )
            .await?;
        browser.wait_idle().await?;
    }
    browser
        .wait_for("[data-testid='pack-picture']")
        .await
        .context("the attached picture shows")?;
    browser.click("[data-testid='file-text'] summary").await?;
    browser
        .wait_for("[data-testid='file-text'] h4")
        .await
        .context("the attached text shows")
}

async fn add_item(
    browser: &Browser,
    item_name: &str,
    quantity: &str,
    state: &str,
) -> anyhow::Result<()> {
    browser
        .fill("[data-testid='inventory-item-name']", item_name)
        .await?;
    browser
        .fill("[data-testid='inventory-item-qty']", quantity)
        .await?;
    browser
        .select_value("[data-testid='inventory-item-state']", state)
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='inventory-section']", item_name)
        .await
        .with_context(|| format!("the inventory shows {item_name}"))?;
    Ok(())
}

async fn add_item_from_search(
    browser: &Browser,
    query: &str,
    reference: &str,
    name: &str,
    state: &str,
) -> anyhow::Result<()> {
    browser.fill("[data-testid='item-search']", query).await?;
    browser
        .click("[data-testid='item-search-button']")
        .await
        .context("the item search runs")?;
    browser
        .wait_text("[data-testid='item-hit']", name)
        .await
        .with_context(|| format!("the item search finds {name}"))?;
    browser.click("[data-testid='item-hit']").await?;
    browser
        .wait_text("[data-testid='item-reference']", reference)
        .await
        .with_context(|| format!("{name} is linked from its entry"))?;
    browser
        .select_value("[data-testid='inventory-item-state']", state)
        .await?;
    browser
        .click("[data-testid='inventory-add-button']")
        .await
        .with_context(|| format!("{name} is submitted"))?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='inventory-section']", name)
        .await
        .with_context(|| format!("the inventory shows {name}"))?;
    Ok(())
}

async fn spend_slot(browser: &Browser) -> anyhow::Result<()> {
    browser
        .click("[data-testid='slot-entry'][data-kind='spell-1'] [data-testid='box-spend']")
        .await
        .context("a slot box can be ticked")?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='spell-panel'] [data-testid='box-restore']", 1)
        .await
        .context("the slot is spent")?;
    Ok(())
}

async fn add_spell_from_search(
    browser: &Browser,
    query: &str,
    reference: &str,
    name: &str,
    source: Option<&str>,
    expected_rows: usize,
) -> anyhow::Result<()> {
    browser
        .click("[data-testid='spell-add'] summary")
        .await
        .context("the add-spell form opens")?;
    browser.fill("[data-testid='spell-search']", query).await?;
    browser
        .click("[data-testid='spell-search-button']")
        .await
        .context("the spell search runs")?;
    browser
        .wait_text("[data-testid='spell-hit']", name)
        .await
        .with_context(|| format!("the spell search finds {name}"))?;
    browser.click("[data-testid='spell-hit']").await?;
    browser
        .wait_text("[data-testid='spell-reference']", reference)
        .await
        .with_context(|| format!("{name} is prefilled from its entry"))?;
    if let Some(source) = source {
        browser.fill("[data-testid='spell-source']", source).await?;
    }
    browser
        .click("[data-testid='spell-add-button']")
        .await
        .with_context(|| format!("{name} is submitted"))?;
    browser.wait_idle().await?;
    browser
        .wait_count("[data-testid='spell-row']", expected_rows)
        .await
        .with_context(|| format!("the spell list shows {name}"))?;
    Ok(())
}

async fn roll(browser: &Browser) -> anyhow::Result<()> {
    browser.click("[data-testid='dice-button']").await?;
    browser
        .fill("[data-testid='roll-expression']", "1d20+5")
        .await?;
    browser.click("[data-testid='roll-button']").await?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='roll-slip']", "1d20+5")
        .await
        .context("the dice result shows")?;
    Ok(())
}

async fn advance_clock(browser: &Browser) -> anyhow::Result<()> {
    browser.click("[data-testid='clock']").await?;
    browser.fill("[data-testid='clock-amount']", "1").await?;
    browser
        .select_value("[data-testid='clock-unit']", "hours")
        .await?;
    browser
        .click("[data-testid='clock-advance-button']")
        .await?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='clock']", "01:00:00")
        .await
        .context("the clock advances one hour")?;
    Ok(())
}
