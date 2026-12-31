//! The books the campaign is played with.

use leptos::prelude::*;
use localtt_protocol::{PackChoiceDto, PackDto, PacksDto, endpoint, endpoint::Endpoint as _};
use wasm_bindgen_futures::spawn_local;

use super::{
    filters::{FilterBox, SortBox},
    popover::Popover,
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    http,
    shelf::{self, PackFacet, PackSort, Shelf},
};

/// The packs that are there, each to be switched off or on, and a box for the
/// path of another one. A change counts at once. A long list can be searched.
#[component]
pub(super) fn PacksForm(state: RwSignal<AppState>) -> impl IntoView {
    let shelf = RwSignal::new(Shelf::default());
    let busy = RwSignal::new(false);
    let folder = RwSignal::new(String::new());

    let open = Memo::new(move |_| state.with(|state| state.popover) == Some(Popover::Packs));
    Effect::new(move |_| {
        if open.get() {
            load(state, shelf);
        }
    });
    let choose = Callback::new(move |choice: PackChoiceDto| {
        if !busy.get_untracked() {
            busy.set(true);
            send(state, choice, shelf, busy);
        }
    });
    let shown = Memo::new(move |_| shelf.with(Shelf::shown));
    let summary = Memo::new(move |_| shelf.with(Shelf::summary));
    let long = Memo::new(move |_| shelf.with(Shelf::is_long));
    let add = move || {
        let path = folder.get_untracked().trim().to_owned();
        if path.is_empty() || busy.get_untracked() {
            return;
        }
        let mut choice = shelf.with_untracked(|shelf| shelf.packs().choice());
        if !choice.folders.contains(&path) {
            choice.folders.push(path);
        }
        folder.set(String::new());
        choose.run(choice);
    };

    view! {
        <div class="packs" data-testid="packs-form" aria-busy=move || busy.get().to_string()>
            <p class="muted">
                "What is off is not found in searches and forms. Sheets keep what they have."
            </p>
            <Show when=move || long.get()>
                <PackFinder shelf busy choose />
            </Show>
            <div class="pack-count">
                <p class="muted" data-testid="packs-count">{move || summary.get()}</p>
                <button
                    type="button"
                    data-testid="packs-reload"
                    title="Finds packs that are new or were changed"
                    disabled=move || busy.get()
                    on:click=move |_| choose.run(shelf.with_untracked(|shelf| shelf.packs().choice()))
                >
                    "Look again"
                </button>
            </div>
            <ul>
                <For
                    each=move || shown.get()
                    key=PackDto::clone
                    children=move |pack| view! { <PackRow pack shelf busy choose /> }
                />
            </ul>
            <form
                class="pack-add"
                on:submit=move |event| {
                    event.prevent_default();
                    add();
                }
            >
                <label>
                    "Add a pack by its folder on the server"
                    <input
                        type="text"
                        data-testid="pack-folder"
                        placeholder="/home/me/packs/pack.mine"
                        autocapitalize="off"
                        spellcheck="false"
                        prop:value=move || folder.get()
                        on:input=move |event| folder.set(event_target_value(&event))
                    />
                </label>
                <div class="actions">
                    <button type="submit" data-testid="pack-add" disabled=move || busy.get()>
                        "Add"
                    </button>
                </div>
            </form>
            <p class="muted">
                "More books: run " <code>"localtt packs"</code>
                " where the server runs, then look again."
            </p>
            {move || {
                let notes = shelf.with(|shelf| shelf.packs().notes.clone());
                (!notes.is_empty())
                    .then(|| {
                        view! {
                            <details data-testid="pack-notes">
                                <summary>{format!("Notes ({})", notes.len())}</summary>
                                <ul class="pack-notes">
                                    {notes
                                        .into_iter()
                                        .map(|note| view! { <li class="muted">{note}</li> })
                                        .collect_view()}
                                </ul>
                            </details>
                        }
                    })
            }}
        </div>
    }
}

/// The search by name, the filters, and one press for whatever they leave.
#[component]
fn PackFinder(
    shelf: RwSignal<Shelf>,
    busy: RwSignal<bool>,
    choose: Callback<PackChoiceDto>,
) -> impl IntoView {
    let facets = Memo::new(move |_| shelf.with(Shelf::facets));
    let narrowed = Memo::new(move |_| shelf.with(Shelf::is_narrowed));
    let sorts =
        Memo::new(move |_| Vec::from(PackSort::ALL.map(|sort| (sort.value(), sort.label()))));
    let sort = Memo::new(move |_| shelf.with(Shelf::sort).value());
    let set_sort = Callback::new(move |value: String| shelf.update(|shelf| shelf.set_sort(&value)));
    let switch = move |on: bool| {
        let choice = Memo::new(move |_| shelf.with(|shelf| shelf.switched(on)));
        let (testid, label) = if on {
            ("packs-all-on", "Use all of these")
        } else {
            ("packs-all-off", "Switch these off")
        };
        view! {
            <button
                type="button"
                data-testid=testid
                disabled=move || busy.get() || choice.with(Option::is_none)
                on:click=move |_| {
                    if let Some(choice) = choice.get_untracked() {
                        choose.run(choice);
                    }
                }
            >
                {label}
            </button>
        }
    };
    view! {
        <input
            type="search"
            data-testid="packs-search"
            aria-label="Search the packs by name"
            placeholder="Search by name"
            prop:value=move || shelf.with(|shelf| shelf.text().to_owned())
            on:input=move |event| {
                let text = event_target_value(&event);
                shelf.update(|shelf| shelf.search(&text));
            }
        />
        <div class="filters" data-testid="packs-filters">
            <SortBox testid="packs-sort" sorts current=sort choose=set_sort />
            <For
                each=move || facets.get()
                key=|facet| *facet
                children=move |facet| view! { <PackFilter shelf facet /> }
            />
        </div>
        <Show when=move || narrowed.get()>
            <div class="actions">
                {switch(true)} {switch(false)}
                <button
                    type="button"
                    data-testid="packs-clear"
                    on:click=move |_| shelf.update(Shelf::widen)
                >
                    "Show all"
                </button>
            </div>
        </Show>
    }
}

#[component]
fn PackFilter(shelf: RwSignal<Shelf>, facet: PackFacet) -> impl IntoView {
    let options = Memo::new(move |_| shelf.with(|shelf| shelf.options(facet)));
    let pick = Memo::new(move |_| shelf.with(|shelf| shelf.pick(facet).to_owned()));
    let choose = Callback::new(move |text: String| {
        shelf.update(|shelf| shelf.set_pick(facet, &text));
    });
    let testid = format!("packs-filter-{}", facet.value());
    view! { <FilterBox label=facet.label() testid options pick choose /> }
}

/// One pack with its box, or with the reason why it cannot be used.
#[component]
fn PackRow(
    pack: PackDto,
    shelf: RwSignal<Shelf>,
    busy: RwSignal<bool>,
    choose: Callback<PackChoiceDto>,
) -> impl IntoView {
    let shown = shelf::title(&pack).to_owned();
    let description = shelf::description(&pack.about);
    let contents = shelf::contents(&pack);
    let license = shelf::license(&pack);
    let PackDto {
        name,
        folder,
        used,
        problem,
        ..
    } = pack;
    let broken = problem.is_some();
    let toggled = name.clone();
    let toggle = move |_| {
        let mut choice = shelf.with_untracked(|shelf| shelf.packs().choice());
        if !choice.off.remove(&toggled) {
            choice.off.insert(toggled.clone());
        }
        choose.run(choice);
    };
    view! {
        <li data-testid="pack" data-pack=name>
            <label>
                <input
                    type="checkbox"
                    data-testid="pack-used"
                    prop:checked=used
                    disabled=move || broken || busy.get()
                    on:change=toggle
                />
                <span>{shown.clone()}</span>
            </label>
            {folder
                .clone()
                .map(|folder| {
                    let removed = folder.clone();
                    view! {
                        <button
                            type="button"
                            data-testid="pack-remove"
                            aria-label=format!("Remove {shown} from the list")
                            title="The folder itself stays"
                            disabled=move || busy.get()
                            on:click=move |_| {
                                let mut choice = shelf.with_untracked(|shelf| shelf.packs().choice());
                                choice.folders.retain(|folder| *folder != removed);
                                choose.run(choice);
                            }
                        >
                            "Remove"
                        </button>
                    }
                })}
            {(!description.is_empty())
                .then(|| view! { <small data-testid="pack-about">{description}</small> })}
            <small class="muted">
                {[Some(contents), Some(license), folder]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")}
            </small>
            {problem
                .map(|problem| {
                    view! { <p class="badge warning" data-testid="pack-problem">{problem}</p> }
                })}
        </li>
    }
}

fn load(state: RwSignal<AppState>, shelf: RwSignal<Shelf>) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::get::<endpoint::Packs>(endpoint::Packs::ROUTE, &token).await {
            Ok(found) if active(state, &token) => shelf.update(|shelf| shelf.fill(found)),
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Uses `choice` from now on. When it is refused, the boxes show again what counts.
fn send(
    state: RwSignal<AppState>,
    choice: PackChoiceDto,
    shelf: RwSignal<Shelf>,
    busy: RwSignal<bool>,
) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        busy.set(false);
        return;
    };
    spawn_local(async move {
        let route = endpoint::ChoosePacks::ROUTE;
        let answer = http::post::<endpoint::ChoosePacks>(route, &token, &choice).await;
        busy.set(false);
        match answer {
            Ok(found) if active(state, &token) => shelf.update(|shelf| shelf.fill(found)),
            Ok(_) => {}
            Err(error) => {
                handle_error(state, &token, &error);
                let before = shelf.with_untracked(|shelf| shelf.packs().clone());
                shelf.update(|shelf| shelf.fill(PacksDto::default()));
                shelf.update(|shelf| shelf.fill(before));
            }
        }
    });
}
