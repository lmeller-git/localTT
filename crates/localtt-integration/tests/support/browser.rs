//! Headless Firefox driven through geckodriver.

use std::{
    fs,
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, bail, ensure};
use fantoccini::{
    Client,
    ClientBuilder,
    Locator,
    elements::Element,
    error::{CmdError, ErrorStatus},
    wd::Capabilities,
};
use serde_json::json;
use tempfile::TempDir;
use tokio::time::sleep;

use super::artifact_root;

const ELEMENT_TIMEOUT: Duration = Duration::from_secs(15);
/// The width of a small phone in CSS pixels.
const PHONE_WIDTH: u32 = 360;
const WAIT_PERIOD: Duration = Duration::from_millis(100);

/// A browser session and the geckodriver process that owns it.
pub(crate) struct Browser {
    client: Option<Client>,
    driver: Option<Child>,
    /// Lives as long as the browser that writes into it.
    profile: Option<TempDir>,
}

impl Browser {
    /// Starts geckodriver and opens `base_url` in headless Firefox.
    pub(crate) async fn launch(base_url: &str) -> anyhow::Result<Self> {
        Self::launch_with(base_url, json!({"args": ["-headless"]})).await
    }

    /// As [`Self::launch`], and saves files into `folder` without asking.
    pub(crate) async fn launch_saving_to(base_url: &str, folder: &Path) -> anyhow::Result<Self> {
        let options = json!({
            "args": ["-headless"],
            "prefs": {
                "browser.download.folderList": 2,
                "browser.download.dir": folder,
                "browser.download.useDownloadDir": true,
            },
        });
        Self::launch_with(base_url, options).await
    }

    /// As [`Self::launch`], as narrow as a phone.
    ///
    /// The toolbars of Firefox keep a window from getting narrower than 500
    /// pixels, so a profile takes their width away.
    pub(crate) async fn launch_phone(base_url: &str) -> anyhow::Result<Self> {
        let profile = tempfile::tempdir().context("creating a browser profile")?;
        let chrome = profile.path().join("chrome");
        fs::create_dir_all(&chrome).context("creating the browser styles")?;
        fs::write(
            chrome.join("userChrome.css"),
            "* { min-width: 0 !important; }",
        )
        .context("writing the browser styles")?;
        let options = json!({
            "args": ["-headless", "-profile", profile.path()],
            "prefs": {"toolkit.legacyUserProfileCustomizations.stylesheets": true},
        });
        let mut browser = Self::launch_with(base_url, options).await?;
        browser.profile = Some(profile);
        if let Err(error) = browser.narrow_to_phone().await {
            // Dropping stops the driver only, which leaves Firefox behind.
            let _ = browser.shutdown().await;
            return Err(error);
        }
        Ok(browser)
    }

    async fn narrow_to_phone(&self) -> anyhow::Result<()> {
        self.set_window_size(PHONE_WIDTH, 800).await?;
        let (width, _) = self.viewport_size().await?;
        ensure!(
            width == PHONE_WIDTH,
            "the window is {width} pixels wide, not {PHONE_WIDTH}"
        );
        Ok(())
    }

    async fn launch_with(base_url: &str, options: serde_json::Value) -> anyhow::Result<Self> {
        let port = free_port().context("reserving a geckodriver port")?;
        let mut driver = spawn_driver(port).context("starting geckodriver")?;
        if let Err(error) = wait_for_driver(port, &mut driver).await {
            let _ = driver.kill();
            let _ = driver.wait();
            return Err(error);
        }

        let mut capabilities = Capabilities::new();
        capabilities.insert("browserName".to_owned(), json!("firefox"));
        capabilities.insert("moz:firefoxOptions".to_owned(), options);

        let mut builder = ClientBuilder::native();
        builder.capabilities(capabilities);
        let client = match builder.connect(&format!("http://127.0.0.1:{port}")).await {
            Ok(client) => client,
            Err(error) => {
                let _ = driver.kill();
                let _ = driver.wait();
                return Err(error).context("opening the Firefox WebDriver session");
            }
        };
        if let Err(error) = start_browser(&client, base_url).await {
            let _ = client.close().await;
            let _ = driver.kill();
            let _ = driver.wait();
            return Err(error);
        }

        Ok(Self {
            client: Some(client),
            driver: Some(driver),
            profile: None,
        })
    }

    /// Opens `url` in the current tab.
    pub(crate) async fn open(&self, url: &str) -> anyhow::Result<()> {
        self.client()
            .goto(url)
            .await
            .context("opening the browser client")
    }

    /// Enters the token on the login form and connects.
    pub(crate) async fn login(&self, token: &str) -> anyhow::Result<()> {
        let input = self.wait_element("[data-testid='token-input']").await?;
        input.send_keys(token).await?;
        self.click("[data-testid='connect-button']").await?;
        Ok(())
    }

    /// Logs in, waits for the campaign reads and the event stream, and
    /// switches to the expanded view, which has every control.
    pub(crate) async fn enter_campaign(&self, token: &str) -> anyhow::Result<()> {
        self.enter_simple_campaign(token).await?;
        self.show_detail("expanded").await
    }

    /// Logs in and stays in the simple view a new browser starts with.
    pub(crate) async fn enter_simple_campaign(&self, token: &str) -> anyhow::Result<()> {
        self.login(token).await?;
        self.wait_ready().await
    }

    /// Switches to the `simple` or `expanded` view.
    pub(crate) async fn show_detail(&self, detail: &str) -> anyhow::Result<()> {
        let shell = "[data-testid='shell']";
        if self.optional_attr(shell, "data-detail").await?.as_deref() != Some(detail) {
            self.click_menu("detail-button").await?;
        }
        self.wait_attr(shell, "data-detail", detail)
            .await
            .with_context(|| format!("the {detail} view is on"))?;
        Ok(())
    }

    /// Pastes a join URL into the login form instead of a raw token.
    pub(crate) async fn enter_campaign_with_join_link(
        &self,
        base_url: &str,
        token: &str,
    ) -> anyhow::Result<()> {
        self.login(&format!("{base_url}/#token={token}")).await?;
        self.wait_ready().await?;
        self.show_detail("expanded").await
    }

    async fn wait_ready(&self) -> anyhow::Result<()> {
        self.wait_attr("[data-testid='shell']", "data-state", "ready")
            .await
            .context("the campaign becomes ready")?;
        self.wait_attr("[data-testid='shell']", "data-error", "false")
            .await
            .context("the initial reads do not report an error")?;
        self.wait_attr("[data-testid='shell']", "data-ws-state", "live")
            .await
            .context("the event stream connects")?;
        Ok(())
    }

    /// Waits until no command is in flight.
    pub(crate) async fn wait_idle(&self) -> anyhow::Result<()> {
        self.wait_attr("[data-testid='shell']", "data-busy", "false")
            .await
            .context("the current command finishes")?;
        Ok(())
    }

    /// Waits until an element has a specific attribute value.
    pub(crate) async fn wait_attr(
        &self,
        css: &str,
        attribute: &str,
        expected: &str,
    ) -> anyhow::Result<Element> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            match self.client().find(Locator::Css(css)).await {
                Ok(element) => {
                    let value = match element.attr(attribute).await {
                        Ok(value) => value,
                        Err(CmdError::Standard(error))
                            if error.error == ErrorStatus::StaleElementReference =>
                        {
                            None
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if value.as_deref() == Some(expected) {
                        return Ok(element);
                    }
                }
                Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {css} to have {attribute}={expected}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Waits until an element's attribute differs from `previous`.
    pub(crate) async fn wait_attr_change(
        &self,
        css: &str,
        attribute: &str,
        previous: &str,
    ) -> anyhow::Result<Element> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            match self.client().find(Locator::Css(css)).await {
                Ok(element) => {
                    let value = match element.attr(attribute).await {
                        Ok(value) => value,
                        Err(CmdError::Standard(error))
                            if error.error == ErrorStatus::StaleElementReference =>
                        {
                            None
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if value.as_deref().is_some_and(|value| value != previous) {
                        return Ok(element);
                    }
                }
                Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {css} to change {attribute} from {previous:?}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Waits until an element no longer carries `attribute`.
    pub(crate) async fn wait_attr_absent(
        &self,
        css: &str,
        attribute: &str,
    ) -> anyhow::Result<Element> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            match self.client().find(Locator::Css(css)).await {
                Ok(element) => {
                    let value = match element.attr(attribute).await {
                        Ok(value) => value,
                        Err(CmdError::Standard(error))
                            if error.error == ErrorStatus::StaleElementReference =>
                        {
                            ensure!(
                                Instant::now() < deadline,
                                "timed out waiting for {css} to drop {attribute}"
                            );
                            sleep(WAIT_PERIOD).await;
                            continue;
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if value.is_none() {
                        return Ok(element);
                    }
                }
                Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {css} to drop {attribute}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Waits until an element's attribute contains `expected`.
    pub(crate) async fn wait_attr_contains(
        &self,
        css: &str,
        attribute: &str,
        expected: &str,
    ) -> anyhow::Result<Element> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            match self.client().find(Locator::Css(css)).await {
                Ok(element) => {
                    let value = match element.attr(attribute).await {
                        Ok(value) => value,
                        Err(CmdError::Standard(error))
                            if error.error == ErrorStatus::StaleElementReference =>
                        {
                            None
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if value.is_some_and(|value| value.contains(expected)) {
                        return Ok(element);
                    }
                }
                Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {css} to have {attribute} containing {expected:?}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Waits until an element's text contains `expected`.
    pub(crate) async fn wait_text(&self, css: &str, expected: &str) -> anyhow::Result<Element> {
        self.wait_by_text(css, expected).await
    }

    /// Waits until an element whose text contains `expected` appears, then
    /// clicks it.
    pub(crate) async fn click_text(&self, css: &str, expected: &str) -> anyhow::Result<()> {
        self.wait_by_text(css, expected)
            .await?
            .click()
            .await
            .with_context(|| format!("clicking {css} containing {expected:?}"))?;
        Ok(())
    }

    /// Whether an element lies within the left and right edges of another.
    pub(crate) async fn fits_inside(&self, css: &str, container: &str) -> anyhow::Result<bool> {
        self.wait_element(css).await?;
        let value = self
            .client()
            .execute(
                "const [inner, outer] = Array.from(arguments).map(
                    (css) => document.querySelector(css).getBoundingClientRect());
                 return inner.left >= outer.left && inner.right <= outer.right;",
                vec![
                    serde_json::Value::String(css.to_owned()),
                    serde_json::Value::String(container.to_owned()),
                ],
            )
            .await
            .with_context(|| format!("comparing {css} with {container}"))?;
        value.as_bool().context("the comparison is a boolean")
    }

    /// Reads a `localStorage` value from the page.
    pub(crate) async fn local_storage(&self, key: &str) -> anyhow::Result<Option<String>> {
        let value = self
            .client()
            .execute(
                "return window.localStorage.getItem(arguments[0]);",
                vec![serde_json::Value::String(key.to_owned())],
            )
            .await
            .context("reading a localStorage value")?;
        Ok(value.as_str().map(str::to_owned))
    }

    /// Clears a field and types `value`.
    pub(crate) async fn fill(&self, css: &str, value: &str) -> anyhow::Result<()> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let element = self.wait_element(css).await?;
            let result = async {
                element.clear().await?;
                element.send_keys(value).await
            }
            .await;
            match result {
                Ok(()) => return Ok(()),
                Err(CmdError::Standard(error))
                    if error.error == ErrorStatus::StaleElementReference => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(Instant::now() < deadline, "timed out filling {css}");
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Types into the element matching `css` without clearing it first, which
    /// would take the focus away.
    pub(crate) async fn type_keys(&self, css: &str, keys: &str) -> anyhow::Result<()> {
        self.wait_element(css).await?.send_keys(keys).await?;
        Ok(())
    }

    /// Clicks the first element matching `css`.
    ///
    /// A reactive update can replace the node between lookup and click, so a
    /// stale reference is retried against the current DOM.
    pub(crate) async fn click(&self, css: &str) -> anyhow::Result<()> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let element = self.wait_element(css).await?;
            // A click on a greyed out control is lost without an error.
            let clicked = match element.is_enabled().await {
                Ok(true) => element.click().await.map(|()| true),
                other => other,
            };
            match clicked {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(CmdError::Standard(error))
                    if error.error == ErrorStatus::StaleElementReference => {}
                Err(error) => return Err(error.into()),
            }
            ensure!(Instant::now() < deadline, "timed out clicking {css}");
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Opens the top-bar menu and clicks one of its items.
    pub(crate) async fn click_menu(&self, testid: &str) -> anyhow::Result<()> {
        self.click("[data-testid='menu-button']").await?;
        self.click(&format!("[data-testid='{testid}']")).await
    }

    /// Clicks an element through the DOM.
    ///
    /// Used for controls deep in a long sheet, where geckodriver cannot bring
    /// the element into view before clicking it.
    pub(crate) async fn click_dom(&self, css: &str) -> anyhow::Result<()> {
        self.wait_element(css).await?;
        self.client()
            .execute(
                "document.querySelector(arguments[0]).click();",
                vec![serde_json::Value::String(css.to_owned())],
            )
            .await
            .with_context(|| format!("clicking {css} through the DOM"))?;
        Ok(())
    }

    /// Reads an element's text.
    pub(crate) async fn text(&self, css: &str) -> anyhow::Result<String> {
        Ok(self.wait_element(css).await?.text().await?)
    }

    /// Waits for an element to exist.
    pub(crate) async fn wait_for(&self, css: &str) -> anyhow::Result<()> {
        self.wait_element(css).await?;
        Ok(())
    }

    /// Reads an element's text when it is present.
    pub(crate) async fn optional_text(&self, css: &str) -> anyhow::Result<Option<String>> {
        match self.client().find(Locator::Css(css)).await {
            Ok(element) => Ok(Some(element.text().await?)),
            Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Reads an element attribute when the element is present.
    pub(crate) async fn optional_attr(
        &self,
        css: &str,
        attribute: &str,
    ) -> anyhow::Result<Option<String>> {
        match self.client().find(Locator::Css(css)).await {
            Ok(element) => Ok(element.attr(attribute).await?),
            Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Counts elements matching `css`.
    pub(crate) async fn count(&self, css: &str) -> anyhow::Result<usize> {
        Ok(self.find_all(css).await?.len())
    }

    /// Waits until the page has opened one more tab, and closes that tab.
    pub(crate) async fn close_new_tab(&self) -> anyhow::Result<()> {
        let client = self.client();
        let page = client.window().await?;
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let tabs = client.windows().await?;
            if let Some(tab) = tabs.into_iter().find(|tab| *tab != page) {
                client.switch_to_window(tab).await?;
                client.close_window().await?;
                client.switch_to_window(page).await?;
                return Ok(());
            }
            ensure!(Instant::now() < deadline, "no new tab opened");
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Picks the file at `path` in a file box.
    pub(crate) async fn attach(&self, css: &str, path: &str) -> anyhow::Result<()> {
        Ok(self.wait_element(css).await?.send_keys(path).await?)
    }

    /// Waits until exactly `expected` elements match `css`.
    pub(crate) async fn wait_count(&self, css: &str, expected: usize) -> anyhow::Result<()> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let count = self.count(css).await?;
            if count == expected {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {expected} elements matching {css}, last saw {count}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Waits until a script returns `true`.
    pub(crate) async fn wait_js(&self, script: &str) -> anyhow::Result<()> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let value = self
                .client()
                .execute(script, Vec::new())
                .await
                .context("running a script in the page")?;
            if value == serde_json::Value::Bool(true) {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for the script {script}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    /// Lists what is wrong with the page as it is shown: sideways scrolling,
    /// controls and pictures without a name, and ids that do not match.
    pub(crate) async fn audit(&self) -> anyhow::Result<Vec<String>> {
        let found = self
            .client()
            .execute(include_str!("audit.js"), Vec::new())
            .await
            .context("checking the page")?;
        serde_json::from_value(found).context("the check answers with a list of problems")
    }

    /// Reads an input's current `value` property.
    pub(crate) async fn input_value(&self, css: &str) -> anyhow::Result<String> {
        let value = self
            .client()
            .execute(
                "return document.querySelector(arguments[0]).value;",
                vec![serde_json::Value::String(css.to_owned())],
            )
            .await
            .context("reading an input value")?;
        value
            .as_str()
            .map(str::to_owned)
            .context("the input reports a string value")
    }

    /// Reads whether a checkbox or radio is checked.
    pub(crate) async fn is_selected(&self, css: &str) -> anyhow::Result<bool> {
        self.wait_element(css)
            .await?
            .is_selected()
            .await
            .with_context(|| format!("reading whether {css} is selected"))
    }

    /// Reads the current page URL.
    pub(crate) async fn current_url(&self) -> anyhow::Result<String> {
        self.client()
            .current_url()
            .await
            .map(|url| url.to_string())
            .context("reading the current URL")
    }

    /// Picks a select option by value.
    ///
    /// Sets the value and dispatches the events directly: geckodriver's native
    /// option click cannot reach options in long, scrolled sheets.
    pub(crate) async fn select_value(&self, css: &str, value: &str) -> anyhow::Result<()> {
        self.wait_element(css).await?;
        self.client()
            .execute(
                "const select = document.querySelector(arguments[0]);
                 const option = Array.from(select.options).find(
                     (candidate) => candidate.value === arguments[1],
                 );
                 if (!option) {
                     throw new Error('missing option ' + arguments[1]);
                 }
                 select.value = arguments[1];
                 select.dispatchEvent(new Event('input', { bubbles: true }));
                 select.dispatchEvent(new Event('change', { bubbles: true }));",
                vec![
                    serde_json::Value::String(css.to_owned()),
                    serde_json::Value::String(value.to_owned()),
                ],
            )
            .await
            .with_context(|| format!("selecting {value:?} in {css}"))?;
        Ok(())
    }

    /// Changes the browser window size.
    pub(crate) async fn set_window_size(&self, width: u32, height: u32) -> anyhow::Result<()> {
        self.client()
            .set_window_size(width, height)
            .await
            .context("resizing the browser window")
    }

    /// Captures the visible viewport as PNG.
    pub(crate) async fn screenshot(&self) -> anyhow::Result<Vec<u8>> {
        self.client()
            .screenshot()
            .await
            .context("capturing the browser screenshot")
    }

    /// Reads the CSS-pixel viewport size after browser chrome and window limits.
    pub(crate) async fn viewport_size(&self) -> anyhow::Result<(u32, u32)> {
        let value = self
            .client()
            .execute(
                "return [window.innerWidth, window.innerHeight];",
                Vec::new(),
            )
            .await
            .context("reading the browser viewport size")?;
        let width = value
            .get(0)
            .and_then(serde_json::Value::as_u64)
            .context("the browser reports a numeric viewport width")?;
        let height = value
            .get(1)
            .and_then(serde_json::Value::as_u64)
            .context("the browser reports a numeric viewport height")?;
        Ok((
            u32::try_from(width).context("the viewport width fits in u32")?,
            u32::try_from(height).context("the viewport height fits in u32")?,
        ))
    }

    /// Scrolls the page to the top.
    pub(crate) async fn scroll_top(&self) -> anyhow::Result<()> {
        self.client()
            .execute("window.scrollTo(0, 0);", Vec::new())
            .await
            .context("scrolling the page to the top")?;
        Ok(())
    }

    /// Scrolls an element into view.
    pub(crate) async fn scroll_to(&self, css: &str) -> anyhow::Result<()> {
        let element = self.wait_element(css).await?;
        let argument =
            serde_json::to_value(element).context("serializing the scroll target element")?;
        self.client()
            .execute(
                "arguments[0].scrollIntoView({block: 'start'});",
                vec![argument],
            )
            .await
            .context("scrolling the target element into view")?;
        Ok(())
    }

    /// Saves a screenshot and page source for a failed test when possible.
    pub(crate) async fn capture_failure(&self, name: &str) {
        let directory = artifact_root().join("failure");
        if fs::create_dir_all(&directory).is_err() {
            return;
        }
        let Some(client) = self.client.as_ref() else {
            return;
        };
        if let Ok(pixels) = client.screenshot().await {
            let _ = fs::write(directory.join(format!("{name}.png")), pixels);
        }
        if let Ok(source) = client.source().await {
            let _ = fs::write(directory.join(format!("{name}.html")), source);
        }
        if let Ok(url) = client.current_url().await {
            let _ = fs::write(directory.join(format!("{name}.url")), url.as_str());
        }
    }

    /// Closes the WebDriver session and stops geckodriver.
    pub(crate) async fn shutdown(&mut self) -> anyhow::Result<()> {
        let result = if let Some(client) = self.client.take() {
            client.close().await.context("closing the browser session")
        } else {
            Ok(())
        };
        self.stop_driver();
        result
    }

    async fn wait_element(&self, css: &str) -> anyhow::Result<Element> {
        self.client()
            .wait()
            .at_most(ELEMENT_TIMEOUT)
            .every(WAIT_PERIOD)
            .for_element(Locator::Css(css))
            .await
            .with_context(|| format!("waiting for {css}"))
    }

    async fn wait_by_text(&self, css: &str, expected: &str) -> anyhow::Result<Element> {
        let deadline = Instant::now() + ELEMENT_TIMEOUT;
        loop {
            let elements = match self.find_all(css).await {
                Ok(elements) => elements,
                Err(CmdError::Standard(error)) if error.error == ErrorStatus::NoSuchElement => {
                    Vec::new()
                }
                Err(error) => return Err(error.into()),
            };
            for element in elements {
                let text = match element.text().await {
                    Ok(text) => text,
                    Err(CmdError::Standard(error))
                        if error.error == ErrorStatus::StaleElementReference =>
                    {
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                };
                if text.contains(expected) {
                    return Ok(element);
                }
            }
            ensure!(
                Instant::now() < deadline,
                "timed out waiting for {css} to contain {expected:?}"
            );
            sleep(WAIT_PERIOD).await;
        }
    }

    async fn find_all(&self, css: &str) -> Result<Vec<Element>, CmdError> {
        self.client().find_all(Locator::Css(css)).await
    }

    fn client(&self) -> &Client {
        self.client
            .as_ref()
            .expect("browser methods are not called after shutdown")
    }

    fn stop_driver(&mut self) {
        if let Some(mut driver) = self.driver.take() {
            let _ = driver.kill();
            let _ = driver.wait();
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stop_driver();
    }
}

fn free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

fn spawn_driver(port: u16) -> std::io::Result<Child> {
    let binary = std::env::var("GECKODRIVER").unwrap_or_else(|_| "geckodriver".to_owned());
    Command::new(binary)
        .arg("--port")
        .arg(port.to_string())
        .arg("--log")
        .arg("error")
        .env("MOZ_HEADLESS", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

async fn start_browser(client: &Client, base_url: &str) -> anyhow::Result<()> {
    client
        .set_window_size(1440, 900)
        .await
        .context("sizing the browser window")?;
    client
        .goto(base_url)
        .await
        .context("opening the browser client")?;
    Ok(())
}

async fn wait_for_driver(port: u16, driver: &mut Child) -> anyhow::Result<()> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
            return Ok(());
        }
        if let Some(status) = driver.try_wait()? {
            bail!("geckodriver exited before accepting connections: {status}");
        }
        if Instant::now() >= deadline {
            let _ = driver.kill();
            bail!("geckodriver did not accept connections on {address}");
        }
        sleep(WAIT_PERIOD).await;
    }
}
