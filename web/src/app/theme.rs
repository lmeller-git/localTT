//! The paper theme: daylight parchment or a dim candlelit page.

use web_sys::window;

const THEME_KEY: &str = "localtt.theme";

/// How the page is lit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Theme {
    /// Dark ink on light parchment.
    #[default]
    Daylight,
    /// Light ink on dark paper, for a dim room.
    Candlelight,
}

impl Theme {
    /// The other lighting.
    pub(super) const fn other(self) -> Self {
        match self {
            Self::Daylight => Self::Candlelight,
            Self::Candlelight => Self::Daylight,
        }
    }

    /// The button label naming this lighting.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Daylight => "Daylight",
            Self::Candlelight => "Candlelight",
        }
    }

    const fn value(self) -> &'static str {
        match self {
            Self::Daylight => "daylight",
            Self::Candlelight => "candlelight",
        }
    }

    /// The lighting this browser chose last.
    pub(super) fn stored() -> Self {
        let stored = window()
            .and_then(|window| window.local_storage().ok().flatten())
            .and_then(|storage| storage.get_item(THEME_KEY).ok().flatten());
        match stored.as_deref() {
            Some("candlelight") => Self::Candlelight,
            _ => Self::Daylight,
        }
    }

    /// Remembers this lighting for the next visit.
    pub(super) fn store(self) {
        if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
            let _ = storage.set_item(THEME_KEY, self.value());
        }
    }

    /// Lights the whole document; the stylesheet reads the attribute.
    pub(super) fn apply(self) {
        if let Some(root) = window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        {
            let _ = root.set_attribute("data-theme", self.value());
        }
    }
}
