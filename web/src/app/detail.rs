//! How much of the client is shown: the plain sheet tracker, or everything.
//!
//! The simple view is the default and the point of the app: play happens at
//! the table. It leaves out controls, never facts. What already affects a
//! creature, such as a status or being dead, shows in both views.

use leptos::prelude::*;
use web_sys::window;

use super::state::AppState;

const DETAIL_KEY: &str = "localtt.detail";

/// How much of the client is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Detail {
    /// Sheets, papers and a battle list with initiative and hit points.
    #[default]
    Simple,
    /// Adds everything that tracks state during play.
    Expanded,
}

impl Detail {
    /// The other view.
    pub(super) const fn other(self) -> Self {
        match self {
            Self::Simple => Self::Expanded,
            Self::Expanded => Self::Simple,
        }
    }

    /// The button label naming this view.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Simple => "Simple view",
            Self::Expanded => "Expanded view",
        }
    }

    /// The value of the `data-detail` hook and of the stored choice.
    pub(super) const fn value(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Expanded => "expanded",
        }
    }

    /// The view this browser chose last.
    pub(super) fn stored() -> Self {
        let stored = window()
            .and_then(|window| window.local_storage().ok().flatten())
            .and_then(|storage| storage.get_item(DETAIL_KEY).ok().flatten());
        match stored.as_deref() {
            Some("expanded") => Self::Expanded,
            _ => Self::Simple,
        }
    }

    /// Remembers this view for the next visit.
    pub(super) fn store(self) {
        if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
            let _ = storage.set_item(DETAIL_KEY, self.value());
        }
    }
}

/// Follows whether the expanded view is on.
pub(super) fn expanded(state: RwSignal<AppState>) -> Memo<bool> {
    Memo::new(move |_| state.with(|state| state.detail == Detail::Expanded))
}

/// Shows its children in the expanded view only.
#[component]
pub(super) fn ExpandedOnly(state: RwSignal<AppState>, children: ChildrenFn) -> impl IntoView {
    let expanded = expanded(state);
    view! { <Show when=move || expanded.get()>{children()}</Show> }
}
