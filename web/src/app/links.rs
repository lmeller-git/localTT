//! A form box that links what is picked to its reference entry: class, race or
//! background.

use leptos::prelude::*;
use localtt_core::types::ContentRef;
use localtt_protocol::{ContentKindDto, ContentSummaryDto};

use super::{api::search_kind, state::AppState};
use crate::commands::{name_matches, same_name};

/// What linking a class does.
pub(super) const CLASS_NOTE: &str = "Hit die and spell slots come from this class.";

/// A box with the matching entries of one kind below it.
///
/// Typing is enough: a name nobody knows is homebrew. Picking a match calls
/// `on_pick` with the link; typing calls `on_type` with the text.
#[component]
pub(super) fn LinkField(
    state: RwSignal<AppState>,
    label: &'static str,
    kind: ContentKindDto,
    testid: &'static str,
    /// What the link does, shown once there is one.
    note: &'static str,
    #[prop(into)] value: Signal<String>,
    #[prop(into)] linked: Signal<bool>,
    on_type: Callback<String>,
    on_pick: Callback<ContentRef>,
) -> impl IntoView {
    let hits = RwSignal::new(Vec::<ContentSummaryDto>::new());
    let search = move |text: String| {
        if text.trim().is_empty() {
            hits.set(Vec::new());
            return;
        }
        search_kind(state, text.clone(), kind, move |results| {
            // A slower answer to an earlier keystroke must not replace this one.
            if value.try_get_untracked().as_ref() == Some(&text) {
                hits.set(name_matches(&text, results));
            }
        });
    };
    view! {
        <div class="link-field">
            <label>
                <span>{label}</span>
                <input
                    type="text"
                    name=testid
                    data-testid=testid
                    autocomplete="off"
                    prop:value=move || value.get()
                    on:input=move |event| {
                        let text = event_target_value(&event);
                        on_type.run(text.clone());
                        search(text);
                    }
                />
            </label>
            <For
                each=move || hits.get()
                key=|hit| hit.id.clone()
                children=move |hit| {
                    let label = if hits
                        .with_untracked(|hits| hits.iter().filter(|other| same_name(other, &hit)).count())
                        > 1
                    {
                        format!("{} ({})", hit.name, hit.id.namespace())
                    } else {
                        hit.name.clone()
                    };
                    view! {
                        <button
                            type="button"
                            class="hit"
                            data-testid="link-hit"
                            on:click=move |_| {
                                hits.set(Vec::new());
                                on_pick
                                    .run(ContentRef {
                                        id: hit.id.clone(),
                                        name: hit.name.clone(),
                                    });
                            }
                        >
                            {label}
                        </button>
                    }
                }
            />
            <Show when=move || linked.get()>
                <small class="muted" data-testid="linked">
                    {note}
                </small>
            </Show>
        </div>
    }
}
