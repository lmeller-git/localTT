//! The paper theme: daylight parchment or a dim candlelit page.

use web_sys::window;

use crate::BUILDER;

const THEME_KEY: &str = "localtt.theme";

/// How the page is lit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Theme {
    /// Dark ink on light parchment.
    #[default]
    Daylight,
    /// Light ink on dark paper, for a dim room.
    Candlelight,
    /// Daylight while the sun is up in the game, candlelight at night.
    GameTime,
}

impl Theme {
    /// The lighting the button switches to.
    pub(super) const fn next(self) -> Self {
        match self {
            Self::Daylight => Self::Candlelight,
            // The builder has no clock.
            Self::Candlelight if BUILDER => Self::Daylight,
            Self::Candlelight => Self::GameTime,
            Self::GameTime => Self::Daylight,
        }
    }

    /// The button label naming the lighting in use.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Daylight => "Light: day",
            Self::Candlelight => "Light: candles",
            Self::GameTime => "Light: game time",
        }
    }

    const fn value(self) -> &'static str {
        match self {
            Self::Daylight => "daylight",
            Self::Candlelight => "candlelight",
            Self::GameTime => "game-time",
        }
    }

    /// The lighting this browser chose last.
    pub(super) fn stored() -> Self {
        let stored = window()
            .and_then(|window| window.local_storage().ok().flatten())
            .and_then(|storage| storage.get_item(THEME_KEY).ok().flatten());
        match stored.as_deref() {
            Some("candlelight") => Self::Candlelight,
            Some("game-time") => Self::GameTime,
            _ => Self::Daylight,
        }
    }

    /// Remembers this lighting for the next visit.
    pub(super) fn store(self) {
        if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
            let _ = storage.set_item(THEME_KEY, self.value());
        }
    }

    /// Lights the whole document; the stylesheet reads the attribute. `day` is
    /// whether the sun is up in the game.
    pub(super) fn apply(self, day: bool) {
        let page = match self {
            Self::GameTime if day => Self::Daylight,
            Self::GameTime => Self::Candlelight,
            Self::Daylight | Self::Candlelight => self,
        };
        if let Some(root) = window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        {
            let _ = root.set_attribute("data-theme", page.value());
        }
    }
}
