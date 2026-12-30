//! Looking things up in the rules and packs.

use leptos::prelude::*;
use localtt_protocol::ContentKindDto;
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{open_content, search_content},
    detail::ExpandedOnly,
    popover::Popover,
    screens::go_back,
    state::AppState,
    text::formatted_text,
};
use crate::{entry::is_own, format, markup::TextSource};

/// What a search can be limited to: the value, the label and the kind.
const KINDS: [(&str, &str, Option<ContentKindDto>); 11] = [
    ("all", "Everything", None),
    ("spell", "Spells", Some(ContentKindDto::Spell)),
    ("item", "Items", Some(ContentKindDto::Item)),
    ("monster", "Monsters", Some(ContentKindDto::Monster)),
    ("condition", "Conditions", Some(ContentKindDto::Condition)),
    ("rule", "Rules", Some(ContentKindDto::Rule)),
    ("class", "Classes", Some(ContentKindDto::Class)),
    ("subclass", "Subclasses", Some(ContentKindDto::Subclass)),
    ("race", "Races", Some(ContentKindDto::Race)),
    (
        "background",
        "Backgrounds",
        Some(ContentKindDto::Background),
    ),
    ("feat", "Feats", Some(ContentKindDto::Feat)),
];

#[component]
pub(super) fn ReferenceScreen(state: RwSignal<AppState>) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let kind = RwSignal::new(KINDS[0].0);
    let searched = RwSignal::new(false);
    let search = move || {
        let text = query.get_untracked();
        let limit = KINDS
            .iter()
            .find(|(value, _, _)| *value == kind.get_untracked())
            .and_then(|(_, _, kind)| *kind);
        if let Some(token) = state.with_untracked(|state| state.token.clone())
            && !text.trim().is_empty()
        {
            spawn_local(async move {
                search_content(state, token, text, limit).await;
                searched.set(true);
            });
        }
    };
    let results = Memo::new(move |_| state.with(|state| state.search_results.clone()));
    let reading = Memo::new(move |_| state.with(|state| state.reading.clone()));
    let content = Memo::new(move |_| state.with(|state| state.content.clone()));
    let can_edit = Memo::new(move |_| {
        state.with(|state| state.is_dm() && state.reading.as_ref().is_some_and(is_own))
    });
    let sources = Memo::new(move |_| state.with(|state| state.sources.clone()));

    view! {
        <section
            class="panel reference"
            class:reading=move || reading.with(Option::is_some)
            data-testid="reference-panel"
        >
            <div class="finder">
                <h2>"Reference"</h2>
                <form
                    class="search"
                    data-testid="reference-search-form"
                    on:submit=move |event| {
                        event.prevent_default();
                        search();
                    }
                >
                    <input
                        type="search"
                        name="query"
                        data-testid="reference-search"
                        aria-label="Search the rules"
                        placeholder="Search the rules"
                        prop:value=move || query.get()
                        on:input=move |event| query.set(event_target_value(&event))
                    />
                    <button type="submit" data-testid="reference-search-button">"Search"</button>
                    <select
                        data-testid="reference-kind"
                        aria-label="Look in"
                        prop:value=move || kind.get()
                        on:change=move |event| {
                            let value = event_target_value(&event);
                            if let Some((known, _, _)) = KINDS.iter().find(|(known, _, _)| *known == value) {
                                kind.set(known);
                                search();
                            }
                        }
                    >
                        {KINDS
                            .iter()
                            .map(|(value, label, _)| view! { <option value=*value>{*label}</option> })
                            .collect_view()}
                    </select>
                </form>
                <For
                    each=move || results.get()
                    key=|hit| hit.id.clone()
                    children=move |hit| {
                        let id = hit.id.clone();
                        let own = hit.id.clone();
                        view! {
                            <button
                                type="button"
                                class="hit"
                                data-testid="reference-hit"
                                aria-current=move || {
                                    reading.with(|open| open.as_ref() == Some(&own)).then_some("true")
                                }
                                on:click=move |_| open_content(state, id.clone())
                            >
                                {format::hit_label(&hit.name, &hit.id)}
                            </button>
                        }
                    }
                />
                {move || {
                    (searched.get() && results.with(Vec::is_empty))
                        .then(|| {
                            view! {
                                <p class="muted" data-testid="reference-none">"Nothing found."</p>
                            }
                        })
                }}
                <details class="sources">
                    <summary>"Sources"</summary>
                    <For
                        each=move || sources.get()
                        key=|source| source.namespace.to_string()
                        children=move |source| {
                            view! { <p class="muted">{format::credit(&source.source, &source.license)}</p> }
                        }
                    />
                </details>
            </div>
            <div class="reader">
                {move || {
                    if reading.with(Option::is_none) {
                        return view! { <p class="muted">"Pick an entry to read it here."</p> }.into_any();
                    }
                    let entry = content
                        .get()
                        .map(|entry| {
                            let source = TextSource::of_entry(&entry);
                            let description = formatted_text(state, &entry.description, &source);
                            view! {
                                <article class="entry note-box">
                                    <h3>{entry.name}</h3>
                                    <p class="muted">{format!("{:?}", entry.kind).to_lowercase()}</p>
                                    {entry
                                        .needs_review
                                        .then(|| view! { <p class="badge warning">"needs review"</p> })}
                                    <div class="content-text" data-testid="reference-text">
                                        {description}
                                    </div>
                                    <p class="muted">
                                        {format::credit(&entry.provenance.source, &entry.provenance.attribution)}
                                    </p>
                                </article>
                            }
                        });
                    view! {
                        <button
                            type="button"
                            data-testid="reference-back"
                            title="Shortcut: Escape"
                            on:click=move |_| go_back(state)
                        >
                            "Back"
                        </button>
                        <ExpandedOnly state>
                            <Show when=move || can_edit.get()>
                                <button
                                    type="button"
                                    class="edit-entry"
                                    data-testid="reference-edit"
                                    on:click=move |_| {
                                        state.update(|state| state.popover = Some(Popover::EditEntry));
                                    }
                                >
                                    "Edit"
                                </button>
                            </Show>
                        </ExpandedOnly>
                        {entry}
                    }
                        .into_any()
                }}
            </div>
        </section>
    }
}
