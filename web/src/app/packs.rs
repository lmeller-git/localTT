//! The books the campaign is played with.

use leptos::prelude::*;
use localtt_protocol::{PackChoiceDto, PackDto, PacksDto, endpoint, endpoint::Endpoint as _};
use wasm_bindgen_futures::spawn_local;

use super::{
    popover::Popover,
    session::{active, handle_error},
    state::AppState,
};
use crate::http;

/// The packs that are there, each to be switched off or on, and a box for the
/// path of another one. A change counts at once.
#[component]
pub(super) fn PacksForm(state: RwSignal<AppState>) -> impl IntoView {
    let packs = RwSignal::new(PacksDto::default());
    let busy = RwSignal::new(false);
    let folder = RwSignal::new(String::new());

    let open = Memo::new(move |_| state.with(|state| state.popover) == Some(Popover::Packs));
    Effect::new(move |_| {
        if open.get() {
            load(state, packs);
        }
    });
    let choose = Callback::new(move |choice: PackChoiceDto| {
        if !busy.get_untracked() {
            busy.set(true);
            send(state, choice, packs, busy);
        }
    });
    let add = move || {
        let path = folder.get_untracked().trim().to_owned();
        if path.is_empty() || busy.get_untracked() {
            return;
        }
        let mut choice = packs.with_untracked(PacksDto::choice);
        if !choice.folders.contains(&path) {
            choice.folders.push(path);
        }
        folder.set(String::new());
        choose.run(choice);
    };

    view! {
        <form
            class="packs"
            data-testid="packs-form"
            aria-busy=move || busy.get().to_string()
            on:submit=move |event| {
                event.prevent_default();
                add();
            }
        >
            <p class="muted">
                "What is off is not found in searches and forms. Sheets keep what they have."
            </p>
            <ul>
                <For
                    each=move || packs.get().packs
                    key=|pack| (pack.name.clone(), pack.folder.clone(), pack.used, pack.problem.clone())
                    children=move |pack| view! { <PackRow pack packs busy choose /> }
                />
            </ul>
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
                <button
                    type="button"
                    data-testid="packs-reload"
                    title="Finds packs that are new or were changed"
                    disabled=move || busy.get()
                    on:click=move |_| choose.run(packs.with_untracked(PacksDto::choice))
                >
                    "Look again"
                </button>
            </div>
            <p class="muted">
                "More books: run " <code>"localtt packs"</code>
                " where the server runs, then look again."
            </p>
            {move || {
                let notes = packs.with(|packs| packs.notes.clone());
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
        </form>
    }
}

/// One pack with its box, or with the reason why it cannot be used.
#[component]
fn PackRow(
    pack: PackDto,
    packs: RwSignal<PacksDto>,
    busy: RwSignal<bool>,
    choose: Callback<PackChoiceDto>,
) -> impl IntoView {
    let PackDto {
        name,
        title,
        license,
        folder,
        used,
        problem,
        by_hand: _,
    } = pack;
    let shown = if title.is_empty() {
        name.clone()
    } else {
        title
    };
    let broken = problem.is_some();
    let toggled = name.clone();
    let toggle = move |_| {
        let mut choice = packs.with_untracked(PacksDto::choice);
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
                                let mut choice = packs.with_untracked(PacksDto::choice);
                                choice.folders.retain(|folder| *folder != removed);
                                choose.run(choice);
                            }
                        >
                            "Remove"
                        </button>
                    }
                })}
            <small class="muted">
                {[Some(license), folder]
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

fn load(state: RwSignal<AppState>, packs: RwSignal<PacksDto>) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::get::<endpoint::Packs>(endpoint::Packs::ROUTE, &token).await {
            Ok(found) if active(state, &token) => packs.set(found),
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Uses `choice` from now on. When it is refused, the boxes show again what counts.
fn send(
    state: RwSignal<AppState>,
    choice: PackChoiceDto,
    packs: RwSignal<PacksDto>,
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
            Ok(found) if active(state, &token) => packs.set(found),
            Ok(_) => {}
            Err(error) => {
                handle_error(state, &token, &error);
                let before = packs.get_untracked();
                packs.set(PacksDto::default());
                packs.set(before);
            }
        }
    });
}
