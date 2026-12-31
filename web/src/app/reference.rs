//! Looking things up in the rules and packs.

use leptos::prelude::*;
use localtt_protocol::{ContentEntryDto, ContentKindDto, endpoint};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::open_content,
    detail::ExpandedOnly,
    popover::Popover,
    screens::go_back,
    session::{active, handle_error},
    state::AppState,
    text::formatted_text,
};
use crate::{
    catalog::{self, Facet, Lookup},
    entry::is_own,
    format,
    http,
    markup::TextSource,
};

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

/// Asks the server for what the finder says.
fn look_up(
    state: RwSignal<AppState>,
    lookup: RwSignal<Lookup>,
    text: String,
    kind: Option<ContentKindDto>,
) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    lookup.update(|lookup| lookup.ask(&text, kind));
    spawn_local(async move {
        let path = endpoint::ReferenceBrowse::path(text.trim(), kind);
        match http::get::<endpoint::ReferenceBrowse>(&path, &token).await {
            Ok(entries) if active(state, &token) => {
                let sources = state.with_untracked(|state| state.sources.clone());
                // The session can be over by now, and the store with it.
                let _ = lookup.try_update(|lookup| lookup.answer((&text, kind), entries, &sources));
            }
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Asks again when the packs change, or an entry of one is opened or saved.
fn stay_current(state: RwSignal<AppState>, lookup: RwSignal<Lookup>) {
    let sources = Memo::new(move |_| state.with(|state| state.sources.clone()));
    let own = Memo::new(move |_| {
        state.with(|state| state.content.clone().filter(|entry| is_own(&entry.id)))
    });
    Effect::new(move |_| {
        // A memo that is only tracked is never worked out, and never changes.
        sources.with(|_| ());
        own.with(|_| ());
        let question = lookup.with_untracked(|lookup| {
            lookup
                .is_loaded()
                .then(|| (lookup.text().to_owned(), lookup.kind()))
        });
        if let Some((text, kind)) = question {
            look_up(state, lookup, text, kind);
        }
    });
}

/// The search, the filters and the list.
#[component]
fn Finder(state: RwSignal<AppState>) -> impl IntoView {
    let lookup = RwSignal::new(Lookup::default());
    let query = RwSignal::new(String::new());
    stay_current(state, lookup);
    let kind = Memo::new(move |_| lookup.with(Lookup::kind));
    let search = move |kind| look_up(state, lookup, query.get_untracked(), kind);
    let pick_kind = move |event| {
        let value = event_target_value(&event);
        let Some((_, _, kind)) = KINDS.iter().find(|(known, _, _)| *known == value) else {
            return;
        };
        let empty = query.with_untracked(|query| query.trim().is_empty());
        if kind.is_none() && empty {
            lookup.update(|lookup| {
                lookup.ask("", None);
                lookup.clear();
            });
        } else {
            search(*kind);
        }
    };
    view! {
        <form
            class="search"
            data-testid="reference-search-form"
            on:submit=move |event| {
                event.prevent_default();
                search(kind.get_untracked());
            }
        >
            <input
                type="search"
                name="query"
                data-testid="reference-search"
                aria-label="Search the rules"
                placeholder="Search names and texts"
                prop:value=move || query.get()
                on:input=move |event| query.set(event_target_value(&event))
            />
            <button type="submit" data-testid="reference-search-button">"Search"</button>
            <select data-testid="reference-kind" aria-label="Look in" on:change=pick_kind>
                {KINDS
                    .iter()
                    .map(|(value, label, own)| {
                        view! {
                            <option value=*value prop:selected=move || kind.get() == *own>
                                {*label}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
        </form>
        <Filters lookup />
        <Hits state lookup />
    }
}

/// How the list is sorted, and a filter for whatever tells its entries apart.
#[component]
fn Filters(lookup: RwSignal<Lookup>) -> impl IntoView {
    let filled = Memo::new(move |_| lookup.with(|lookup| lookup.counts().1 > 1));
    let facets = Memo::new(move |_| lookup.with(Lookup::facets));
    let sorts = Memo::new(move |_| lookup.with(Lookup::sorts));
    let sort = Memo::new(move |_| lookup.with(Lookup::sort));
    let filtered = Memo::new(move |_| lookup.with(Lookup::is_filtered));
    let sort_options = move || {
        sorts
            .get()
            .into_iter()
            .map(|by| {
                view! {
                    <option value=by.value() prop:selected=move || sort.get() == by>
                        {by.label()}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <Show when=move || filled.get()>
            <div class="filters" data-testid="reference-filters">
                <label>
                    <span>"Sort by"</span>
                    <select
                        data-testid="reference-sort"
                        on:change=move |event| {
                            let value = event_target_value(&event);
                            lookup.update(|lookup| lookup.set_sort(&value));
                        }
                    >
                        {sort_options}
                    </select>
                </label>
                <For
                    each=move || facets.get()
                    key=|facet| *facet
                    children=move |facet| view! { <Filter lookup facet /> }
                />
                <Show when=move || filtered.get()>
                    <button
                        type="button"
                        data-testid="reference-clear"
                        on:click=move |_| lookup.update(Lookup::clear_picks)
                    >
                        "Clear filters"
                    </button>
                </Show>
            </div>
        </Show>
    }
}

/// One filter, with how many entries each choice leaves.
#[component]
fn Filter(lookup: RwSignal<Lookup>, facet: Facet) -> impl IntoView {
    let options = Memo::new(move |_| lookup.with(|lookup| lookup.options(facet)));
    let pick = Memo::new(move |_| lookup.with(|lookup| lookup.pick(facet).to_owned()));
    let choices = move || {
        options
            .get()
            .into_iter()
            .map(|(text, count)| {
                let label = format!("{text} ({count})");
                let own = text.clone();
                view! {
                    <option value=text prop:selected=move || pick.with(|pick| *pick == own)>
                        {label}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <label class:picked=move || !pick.with(String::is_empty)>
            <span>{facet.label()}</span>
            <select
                data-testid=format!("reference-filter-{}", facet.value())
                on:change=move |event| {
                    let value = event_target_value(&event);
                    lookup.update(|lookup| lookup.set_pick(facet, &value));
                }
            >
                <option value="" prop:selected=move || pick.with(String::is_empty)>
                    "Any"
                </option>
                {choices}
            </select>
        </label>
    }
}

/// The entries that fit, each with what it is and where it is from.
#[component]
fn Hits(state: RwSignal<AppState>, lookup: RwSignal<Lookup>) -> impl IntoView {
    let rows = Memo::new(move |_| lookup.with(Lookup::shown));
    let counts =
        Memo::new(move |_| lookup.with(|lookup| lookup.is_loaded().then(|| lookup.counts())));
    let sources = Memo::new(move |_| lookup.with(Lookup::has_sources));
    let reading = Memo::new(move |_| state.with(|state| state.reading.clone()));
    let more = Memo::new(move |_| {
        let found = counts.get().map_or(0, |(found, _)| found);
        found.saturating_sub(rows.with(Vec::len))
    });
    let summary = move || {
        let (found, all) = counts.get()?;
        let text = match (found, all) {
            (_, 0) => {
                return Some(
                    view! { <p class="muted" data-testid="reference-none">"Nothing found."</p> }
                        .into_any(),
                );
            }
            (found, all) if found == all => format!("{all} found"),
            (found, all) => format!("{found} of {all}"),
        };
        Some(view! { <p class="muted" data-testid="reference-count">{text}</p> }.into_any())
    };
    view! {
        {summary}
        <For
            each=move || rows.get()
            key=|row| row.entry().id.clone()
            children=move |row| {
                let id = row.entry().id.clone();
                let own = id.clone();
                let detail = catalog::detail(&row.entry().facts);
                let source = row.source().to_owned();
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
                        <span class="hit-name">{row.entry().name.clone()}</span>
                        <Show when=move || sources.get()>
                            <small class="hit-source" data-testid="reference-hit-source">
                                {source.clone()}
                            </small>
                        </Show>
                        {(!detail.is_empty()).then(|| view! { <small class="hit-detail">{detail}</small> })}
                    </button>
                }
            }
        />
        <Show when=move || { more.get() > 0 }>
            <button
                type="button"
                data-testid="reference-more"
                on:click=move |_| lookup.update(Lookup::show_more)
            >
                {move || format!("Show more ({} left)", more.get())}
            </button>
        </Show>
    }
}

/// An open entry: what it is and where it is from, then its text.
#[component]
fn Entry(state: RwSignal<AppState>, entry: ContentEntryDto) -> impl IntoView {
    let source = TextSource::of_entry(&entry);
    let description = formatted_text(state, &entry.description, &source);
    let book = catalog::source_label(&entry.provenance.source).to_owned();
    view! {
        <article class="entry note-box">
            <header class="entry-head">
                <div>
                    <h3>{entry.name}</h3>
                    <p class="muted" data-testid="reference-headline">
                        {catalog::headline(entry.kind, &entry.facts)}
                    </p>
                </div>
                <div class="badges">
                    <span class="badge" data-testid="reference-source">{book}</span>
                    {entry
                        .needs_review
                        .then(|| view! { <span class="badge warning">"needs review"</span> })}
                </div>
            </header>
            <div class="content-text" data-testid="reference-text">
                {description}
            </div>
            <p class="muted">
                {format::credit(&entry.provenance.source, &entry.provenance.attribution)}
            </p>
        </article>
    }
}

/// Looks things up: a finder beside the entry that is open.
#[component]
pub(super) fn ReferenceScreen(state: RwSignal<AppState>) -> impl IntoView {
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
                <Finder state />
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
                    let entry = content.get().map(|entry| view! { <Entry state entry /> });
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
