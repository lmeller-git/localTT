//! Notes, handouts and prepared items: the list, or the one that is open.

use leptos::prelude::*;
use localtt_core::types::EntityId;

use super::{
    api::select_entity,
    entities::EntityDetail,
    popover::NewButton,
    screens::go_back,
    state::{AppState, is_paper},
};
use crate::{commands::shared_level, format};

#[component]
pub(super) fn PapersScreen(state: RwSignal<AppState>) -> impl IntoView {
    let open = Memo::new(move |_| state.with(|state| state.selected));
    let reading = Memo::new(move |_| open.get().is_some());
    view! {
        <Show
            when=move || reading.get()
            fallback=move || view! { <PaperList state /> }
        >
            <section class="panel paper" data-testid="paper-panel">
                <button
                    type="button"
                    data-testid="paper-back"
                    title="Shortcut: Escape"
                    on:click=move |_| go_back(state)
                >
                    "Back"
                </button>
                <EntityDetail state id=open />
            </section>
        </Show>
    }
}

#[component]
fn PaperList(state: RwSignal<AppState>) -> impl IntoView {
    let papers = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| is_paper(entity.kind))
                .map(|entity| entity.id)
                .collect::<Vec<_>>()
        })
    });
    view! {
        <section class="panel" data-testid="papers-panel">
            <header class="screen-head">
                <h2>"Papers"</h2>
                <NewButton state />
            </header>
            <div class="pile-cards">
                <For
                    each=move || papers.get()
                    key=|id| *id
                    children=move |id| view! { <PaperCard state id /> }
                />
            </div>
            {move || {
                papers
                    .with(Vec::is_empty)
                    .then(|| {
                        view! {
                            <p class="muted" data-testid="papers-empty">
                                "No papers yet. Notes and handouts show up here."
                            </p>
                        }
                    })
            }}
        </section>
    }
}

/// One paper: its title, what it is, and who else reads it or wrote it.
#[component]
fn PaperCard(state: RwSignal<AppState>, id: EntityId) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state.with(|state| {
            let entity = state.entity(id)?;
            let campaign = state.campaign.as_ref()?;
            let kind = format::kind_label(entity.kind);
            let about = if entity.owner == campaign.viewer {
                let acl = entity.acl.as_deref().unwrap_or_default();
                let readers = campaign
                    .roster
                    .iter()
                    .filter(|seat| shared_level(acl, seat.id).is_some())
                    .map(|seat| seat.display_name.as_str())
                    .collect::<Vec<_>>();
                if readers.is_empty() {
                    format!("{kind}, private")
                } else {
                    format!("{kind}, shared with {}", readers.join(", "))
                }
            } else {
                let owner = format::player_name(entity.owner, &campaign.roster);
                format!("{kind} from {owner}")
            };
            Some((format::entity_name(entity), about, state.is_unread(entity)))
        })
    });
    view! {
        <button
            type="button"
            class="entity-row desk-card"
            data-testid="entity-row"
            data-entity-id=id.to_string()
            on:click=move |_| select_entity(state, id)
        >
            <span class="desk-card-head">
                <span class="entity-name">
                    {move || lines.get().map(|(name, _, _)| name)}
                </span>
                {move || {
                    lines
                        .get()
                        .is_some_and(|(_, _, unread)| unread)
                        .then(|| view! { <span class="count">"new"</span> })
                }}
            </span>
            <span class="entity-kind">{move || lines.get().map(|(_, about, _)| about)}</span>
        </button>
    }
}
