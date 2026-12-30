//! Things: who has which item, and the papers; or the one that is open.

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind};

use super::{
    api::select_entity,
    entities::EntityDetail,
    popover::NewButton,
    screens::go_back,
    state::AppState,
};
use crate::{
    format,
    holdings::{self, Holder},
};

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
                .filter(|entity| matches!(entity.kind, EntityKind::Note | EntityKind::Handout))
                .filter(|entity| holdings::loot(entity).is_none())
                .map(|entity| entity.id)
                .collect::<Vec<_>>()
        })
    });
    view! {
        <section class="panel" data-testid="papers-panel">
            <header class="screen-head">
                <h2>"Things"</h2>
                <NewButton state />
            </header>
            <Items state />
            <section class="pile" data-testid="papers">
                <h2>"Papers"</h2>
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
                                    "No papers yet. Notes and letters show up here."
                                </p>
                            }
                        })
                }}
            </section>
        </section>
    }
}

/// Every item somebody can see, under whoever has it.
#[component]
fn Items(state: RwSignal<AppState>) -> impl IntoView {
    let loot = Memo::new(move |_| {
        state.with(|state| {
            let loot = state
                .entities
                .iter()
                .filter(|entity| holdings::loot(entity).is_some());
            loot.map(|entity| entity.id).collect::<Vec<_>>()
        })
    });
    let chest = Memo::new(move |_| {
        state.with(|state| holdings::chest(&state.entities).and_then(holdings::holder))
    });
    let groups = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                holdings::holders(campaign, &state.entities)
            })
        })
    });
    let has_loot = Memo::new(move |_| loot.with(|loot| !loot.is_empty()));
    let has_chest = Memo::new(move |_| chest.with(Option::is_some));
    let nothing = move || !has_loot.get() && !has_chest.get() && groups.with(Vec::is_empty);
    view! {
        <section class="pile" data-testid="items">
            <h2>"Items"</h2>
            <Show when=move || has_loot.get()>
                <Fold name="Not handed out yet">
                    <For
                        each=move || loot.get()
                        key=|id| *id
                        children=move |id| view! { <PaperCard state id /> }
                    />
                </Fold>
            </Show>
            <Show when=move || has_chest.get()>
                <Fold name="Party">
                    {move || chest.get().map(|holder| view! { <HolderCard state holder /> })}
                </Fold>
            </Show>
            <For
                each=move || {
                    groups.with(|groups| groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>())
                }
                key=|name| name.clone()
                children=move |name| {
                    let own = name.clone();
                    let holders = Memo::new(move |_| {
                        groups
                            .with(|groups| {
                                let group = groups.iter().find(|group| group.name == own);
                                group.map(|group| group.holders.clone()).unwrap_or_default()
                            })
                    });
                    view! {
                        <Fold name>
                            <For
                                each=move || holders.get()
                                key=|holder| holder.clone()
                                children=move |holder| view! { <HolderCard state holder /> }
                            />
                        </Fold>
                    }
                }
            />
            {move || {
                nothing()
                    .then(|| {
                        view! { <p class="muted" data-testid="items-empty">"Nobody has an item yet."</p> }
                    })
            }}
        </section>
    }
}

/// The cards of one owner, which can be folded away.
#[component]
fn Fold(#[prop(into)] name: String, children: Children) -> impl IntoView {
    view! {
        <details class="player-group" data-testid="items-of" open=true>
            <summary><strong>{name}</strong></summary>
            <div class="pile-cards">{children()}</div>
        </details>
    }
}

/// What one creature or the chest carries; press it to open the sheet.
#[component]
fn HolderCard(state: RwSignal<AppState>, holder: Holder) -> impl IntoView {
    let Holder {
        id,
        name,
        items,
        coins,
    } = holder;
    let empty = items.is_empty() && coins.is_empty();
    view! {
        <button
            type="button"
            class="entity-row holder"
            data-testid="holder"
            data-entity-id=id.to_string()
            on:click=move |_| select_entity(state, id)
        >
            <span class="entity-name">{name}</span>
            {items
                .into_iter()
                .map(|item| view! { <span data-testid="held">{item.text}</span> })
                .collect_view()}
            {(!coins.is_empty()).then(|| view! { <small class="muted">{coins}</small> })}
            {empty.then(|| view! { <small class="muted">"Empty"</small> })}
        </button>
    }
}

/// One paper or prepared item: its title, what it is, whose it is and who can read it.
#[component]
fn PaperCard(state: RwSignal<AppState>, id: EntityId) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state.with(|state| {
            let entity = state.entity(id)?;
            let about = holdings::access(state.campaign.as_ref()?, entity);
            Some((format::entity_name(entity), about, state.is_unread(entity)))
        })
    });
    let loot = Memo::new(move |_| state.with(|state| holdings::loot(state.entity(id)?)));
    view! {
        <button
            type="button"
            class="entity-row holder"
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
            {move || loot.get().map(|loot| view! { <span data-testid="held">{loot}</span> })}
            <span class="entity-kind">{move || lines.get().map(|(_, about, _)| about)}</span>
        </button>
    }
}
