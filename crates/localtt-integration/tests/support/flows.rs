//! Browser steps shared by more than one journey.

use std::{path::Path, time::Duration};

use anyhow::{Context, ensure};
use localtt_adapter::pdf::sample::character_sheet;
use tokio::time::{Instant, sleep};

use super::browser::Browser;

/// The fields of the browser character-creation form.
pub(crate) struct Character<'a> {
    name: &'a str,
    class: &'a str,
    level: u32,
    max_hp: u32,
    abilities: &'a str,
}

impl<'a> Character<'a> {
    /// A level-1 fighter with 10 hit points and the standard array.
    pub(crate) fn new(name: &'a str) -> Self {
        Self {
            name,
            class: "Fighter",
            level: 1,
            max_hp: 10,
            abilities: "standard",
        }
    }

    /// Sets the class label.
    #[must_use]
    pub(crate) fn class(mut self, class: &'a str) -> Self {
        self.class = class;
        self
    }

    /// Sets the level.
    #[must_use]
    pub(crate) fn level(mut self, level: u32) -> Self {
        self.level = level;
        self
    }

    /// Sets the maximum hit points.
    #[must_use]
    pub(crate) fn max_hp(mut self, max_hp: u32) -> Self {
        self.max_hp = max_hp;
        self
    }

    /// Sets the ability scores field, as six comma-separated values or
    /// `standard`.
    #[must_use]
    pub(crate) fn abilities(mut self, abilities: &'a str) -> Self {
        self.abilities = abilities;
        self
    }
}

/// Switches the screen. On the current screen this closes what is open.
pub(crate) async fn show_screen(browser: &Browser, screen: &str) -> anyhow::Result<()> {
    browser
        .click(&format!("[data-testid='screen-{screen}']"))
        .await?;
    browser
        .wait_attr("[data-testid='shell']", "data-screen", screen)
        .await
        .with_context(|| format!("the {screen} screen shows"))?;
    Ok(())
}

/// Opens one form of the "New..." list, from any screen.
pub(crate) async fn open_new(browser: &Browser, form: &str) -> anyhow::Result<()> {
    browser.click_menu("menu-new-button").await?;
    browser
        .click(&format!("[data-testid='{form}']"))
        .await
        .with_context(|| format!("the list offers {form}"))
}

/// Writes over the number in a box of the open sheet: opening it selects the
/// old one, and Enter leaves it.
pub(crate) async fn write_box(browser: &Browser, place: &str, value: &str) -> anyhow::Result<()> {
    const ENTER: char = '\u{E007}';
    browser.wait_idle().await?;
    browser.click(&format!("[data-testid='{place}']")).await?;
    browser
        .wait_js(&format!(
            "const field = document.activeElement;
             return field.dataset.testid === '{place}-input'
                 && field.selectionStart === 0
                 && field.selectionEnd === field.value.length;"
        ))
        .await
        .with_context(|| format!("{place} opens with its number selected"))?;
    browser
        .type_keys(
            &format!("[data-testid='{place}-input']"),
            &format!("{value}{ENTER}"),
        )
        .await
        .with_context(|| format!("{place} opens for writing"))?;
    browser.wait_idle().await
}

/// Creates a page and waits until it is open.
pub(crate) async fn create_page(
    browser: &Browser,
    name: &str,
    text: &str,
    letter: bool,
) -> anyhow::Result<()> {
    open_new(browser, "new-page").await?;
    browser.fill("[data-testid='page-name']", name).await?;
    browser.fill("[data-testid='page-text']", text).await?;
    if letter {
        browser.click("[data-testid='page-letter']").await?;
    }
    browser
        .click("[data-testid='create-page-button']")
        .await
        .context("the page is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='entity-name']", name)
        .await
        .with_context(|| format!("{name} is open"))?;
    Ok(())
}

/// Opens the short form for a character; the long one shows first.
pub(crate) async fn open_character_by_hand(browser: &Browser) -> anyhow::Result<()> {
    open_new(browser, "new-character").await?;
    browser.click("[data-testid='character-by-hand']").await?;
    browser.wait_for("[data-testid='character-form']").await
}

/// Creates a character and waits for its sheet to become the selection.
pub(crate) async fn create_character(
    browser: &Browser,
    character: &Character<'_>,
) -> anyhow::Result<()> {
    open_character_by_hand(browser).await?;
    fill_in_character(browser, character).await
}

/// Fills in the open form for a character by hand and waits for the sheet.
pub(crate) async fn fill_in_character(
    browser: &Browser,
    character: &Character<'_>,
) -> anyhow::Result<()> {
    browser
        .fill("[data-testid='character-name']", character.name)
        .await?;
    browser
        .fill("[data-testid='character-class']", character.class)
        .await?;
    browser
        .fill(
            "[data-testid='character-level']",
            &character.level.to_string(),
        )
        .await?;
    browser
        .fill(
            "[data-testid='character-max-hp']",
            &character.max_hp.to_string(),
        )
        .await?;
    browser
        .fill("[data-testid='character-abilities']", character.abilities)
        .await?;
    browser
        .click("[data-testid='create-character-button']")
        .await
        .context("the character is submitted")?;
    browser.wait_idle().await?;
    browser
        .wait_text("[data-testid='entity-name']", character.name)
        .await
        .with_context(|| format!("{} is selected after creation", character.name))?;
    browser
        .wait_text(
            "[data-testid='hp-value']",
            &format!("{hp}/{hp}", hp = character.max_hp),
        )
        .await
        .with_context(|| format!("{} starts at full hit points", character.name))?;
    browser
        .wait_attr("[data-testid='entity-detail']", "data-writable", "true")
        .await
        .with_context(|| format!("{} is writable by the signed-in player", character.name))?;
    Ok(())
}

/// Adds a player who keeps their sheet on paper.
pub(crate) async fn add_paper_player(
    browser: &Browser,
    name: &str,
    ac: &str,
    max_hp: &str,
    passive: &str,
) -> anyhow::Result<()> {
    open_character_by_hand(browser).await?;
    for (field, value) in [
        ("character-name", name),
        ("character-max-hp", max_hp),
        ("character-abilities", "10,10,10,10,10,10"),
        ("character-ac", ac),
        ("character-passive", passive),
    ] {
        browser
            .fill(&format!("[data-testid='{field}']"), value)
            .await?;
    }
    browser
        .click("[data-testid='create-character-button']")
        .await
        .context("the player is submitted")?;
    browser
        .wait_text("[data-testid='entity-name']", name)
        .await
        .with_context(|| format!("the sheet of {name} opens"))?;
    let shell = "[data-testid='shell']";
    if browser
        .optional_attr(shell, "data-screen")
        .await?
        .as_deref()
        != Some("home")
    {
        show_screen(browser, "home").await?;
    }
    browser
        .wait_text("[data-testid='entity-row']", name)
        .await
        .with_context(|| format!("{name} is on the overview"))?;
    Ok(())
}

/// Finds the goblin in the reference and rolls copies of it into the battle.
///
/// The battle setup must be open.
pub(crate) async fn add_goblins_to_battle(browser: &Browser, count: &str) -> anyhow::Result<()> {
    let setup = |testid: &str| format!("[data-testid='battle-setup'] [data-testid='{testid}']");
    browser.fill(&setup("creature-search"), "goblin").await?;
    browser.click(&setup("creature-search-button")).await?;
    browser
        .click_text(&setup("creature-hit"), "Goblin")
        .await
        .context("the reference knows goblins")?;
    browser
        .wait_count(&setup("creature-hit"), 0)
        .await
        .context("the entry fills the form")?;
    browser.fill(&setup("creature-count"), count).await?;
    browser
        .click(&setup("create-creature-button"))
        .await
        .context("the goblins are submitted")?;
    browser.wait_idle().await
}

/// Waits until the browser has saved a whole PDF at `path`, and reads it.
pub(crate) async fn downloaded(path: &Path) -> anyhow::Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        // Firefox reserves the name with an empty file first.
        if let Ok(pdf) = std::fs::read(path)
            && pdf.trim_ascii_end().ends_with(b"%%EOF")
        {
            return Ok(pdf);
        }
        ensure!(
            Instant::now() < deadline,
            "{} was not saved",
            path.display()
        );
        sleep(Duration::from_millis(100)).await;
    }
}

/// A made-up sheet of a level 3 wizard as a PDF. The initiative and the level 2
/// slots are off by one, and the level 1 slots hold two numbers.
pub(crate) fn filled_in_sheet() -> Vec<u8> {
    character_sheet(
        &[
            ("CharacterName", "Mira"),
            ("ClassLevel", "Wizard 3"),
            ("Race ", "High Elf"),
            ("Background", "Sage"),
            ("STR", "8"),
            ("DEX", "14"),
            ("CON", "13"),
            ("INT", "16"),
            ("WIS", "12"),
            ("CHA", "10"),
            ("AC", "12"),
            ("Initiative", "+3"),
            ("HPMax", "17"),
            ("HPCurrent", "17"),
            ("SlotsTotal 19", "3p | 2w"),
            ("SlotsTotal 20", "3"),
            ("Equipment", "Quarterstaff, spellbook"),
        ],
        // Intelligence and Wisdom saves, Arcana, History, Insight, Investigation.
        &[
            "Check Box 20",
            "Check Box 21",
            "Check Box 25",
            "Check Box 28",
            "Check Box 29",
            "Check Box 31",
        ],
    )
}
