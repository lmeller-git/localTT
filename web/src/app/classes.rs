//! The class box of a form, which links a picked class to its reference entry.

use leptos::prelude::*;
use localtt_core::types::ContentRef;
use localtt_protocol::{ContentKindDto, ContentSummaryDto};

use super::{api::search_kind, state::AppState};
use crate::commands::{class_matches, same_class};

/// A class box with the matching classes below it.
///
/// Typing is enough: a name nobody knows is a homebrew class. Picking a match
/// calls `on_pick` with the link; typing calls `on_type` with the text.
#[component]
pub(super) fn ClassField(
    state: RwSignal<AppState>,
    testid: &'static str,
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
        search_kind(state, text.clone(), ContentKindDto::Class, move |results| {
            // A slower answer to an earlier keystroke must not replace this one.
            if value.try_get_untracked().as_ref() == Some(&text) {
                hits.set(class_matches(&text, results));
            }
        });
    };
    view! {
        <div class="class-field">
            <label>
                <span>"Class"</span>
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
                        .with_untracked(|hits| hits.iter().filter(|other| same_class(other, &hit)).count())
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
                            data-testid="class-hit"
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
                <small class="muted" data-testid="class-linked">
                    "Hit die and spell slots come from this class."
                </small>
            </Show>
        </div>
    }
}
