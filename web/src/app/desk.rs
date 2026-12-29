//! The DM's overview: everyone in the campaign at a glance.

use leptos::prelude::*;
use localtt_core::types::{EntityId, PlayerId};

use super::{
    api::select_entity,
    detail::ExpandedOnly,
    edit::ClearFallen,
    popover::NewButton,
    selection::SelectBox,
    state::AppState,
    vitals::{HpBar, HpEntry, LifeBadge, StatusChips, vitals},
};
use crate::{
    format,
    party::{self, Table},
};

#[component]
pub(super) fn Desk(state: RwSignal<AppState>) -> impl IntoView {
    let table = Memo::new(move |_| {
        state.with(|state| {
            state
                .campaign
                .as_ref()
                .map(|campaign| party::table(campaign, &state.entities))
                .unwrap_or_default()
        })
    });
    let empty = Memo::new(move |_| {
        table.with(|table| {
            table.cast.is_empty() && table.party.iter().all(|group| group.members.is_empty())
        })
    });
    view! {
        <section class="panel desk" data-testid="entities-panel">
            <header class="screen-head">
                <h2>"Overview"</h2>
                <NewButton state />
            </header>
            {move || {
                empty.get()
                    .then(|| {
                        view! {
                            <p class="muted" data-testid="entities-empty">
                                "Nobody is here yet. Press New... to add your party."
                            </p>
                        }
                    })
            }}
            <Party state table />
            <Cast state table />
        </section>
    }
}

/// The party, one group per player.
#[component]
fn Party(state: RwSignal<AppState>, table: Memo<Table>) -> impl IntoView {
    let players = Memo::new(move |_| {
        table.with(|table| {
            table
                .party
                .iter()
                .map(|group| group.player)
                .collect::<Vec<_>>()
        })
    });
    let some = Memo::new(move |_| players.with(|players| !players.is_empty()));
    move || {
        some.get().then(|| {
            view! {
                <section class="pile">
                    <h2>"Party"</h2>
                    <For
                        each=move || players.get()
                        key=|player| *player
                        children=move |player| view! { <PlayerGroup state table player /> }
                    />
                </section>
            }
        })
    }
}

/// The creatures of one player under their name. Folded, one line has the hit
/// points; the only group needs no heading and does not fold.
#[component]
fn PlayerGroup(
    state: RwSignal<AppState>,
    table: Memo<Table>,
    player: Option<PlayerId>,
) -> impl IntoView {
    let group = Memo::new(move |_| {
        table.with(|table| {
            table
                .party
                .iter()
                .find(|group| group.player == player)
                .cloned()
        })
    });
    let alone = Memo::new(move |_| player.is_none() && table.with(|table| table.party.len() == 1));
    let open = RwSignal::new(true);
    let name = move || group.with(|group| group.as_ref().map(|group| group.name.clone()));
    let members = Memo::new(move |_| {
        group.with(|group| {
            group
                .as_ref()
                .map(|group| group.members.clone())
                .unwrap_or_default()
        })
    });
    let line = move || {
        members.with(|members| {
            if members.is_empty() {
                return "No character yet".to_owned();
            }
            if open.get() {
                return String::new();
            }
            state.with(|state| {
                members
                    .iter()
                    .filter_map(|id| {
                        let name = format::entity_name(state.entity(*id)?);
                        let hp = state.statblock(*id).and_then(format::hit_points);
                        Some(hp.map_or_else(
                            || name.clone(),
                            |hp| format!("{name} {}/{}", hp.current, hp.max),
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        })
    };
    view! {
        <details
            class="player-group"
            class:alone=move || alone.get()
            data-testid="player-group"
            prop:open=move || open.get() || alone.get()
        >
            <summary
                data-testid="player-group-name"
                on:click=move |event| {
                    event.prevent_default();
                    open.update(|open| *open = !*open);
                }
            >
                <strong>{name}</strong>
                <span class="muted">{line}</span>
            </summary>
            <div class="pile-cards">
                <For
                    each=move || members.get()
                    key=|id| *id
                    children=move |id| view! { <DeskCard state id /> }
                />
            </div>
        </details>
    }
}

/// The monsters and NPCs the DM runs.
#[component]
fn Cast(state: RwSignal<AppState>, table: Memo<Table>) -> impl IntoView {
    let ids = Memo::new(move |_| table.with(|table| table.cast.clone()));
    let some = Memo::new(move |_| ids.with(|ids| !ids.is_empty()));
    move || {
        some.get().then(|| {
            view! {
                <section class="pile">
                    <h2>"Monsters and NPCs"</h2>
                    <ClearFallen state />
                    <div class="pile-cards">
                        <For
                            each=move || ids.get()
                            key=|id| *id
                            children=move |id| view! { <DeskCard state id /> }
                        />
                    </div>
                </section>
            }
        })
    }
}

/// One creature as a card: press it to open the sheet, or change its hit points.
#[component]
fn DeskCard(state: RwSignal<AppState>, id: EntityId) -> impl IntoView {
    let title = Memo::new(move |_| {
        state.with(|state| {
            state
                .entity(id)
                .map(|entity| (format::entity_name(entity), format::kind_label(entity.kind)))
        })
    });
    let vitals = vitals(state, id);
    let numbers = move || {
        vitals.with(|vitals| {
            vitals
                .as_ref()
                .map(|vitals| format!("AC {}  PP {}", vitals.ac, vitals.passive))
        })
    };
    let down =
        move || vitals.with(|vitals| vitals.as_ref().is_some_and(super::vitals::Vitals::is_down));
    let selected = move || state.with(AppState::sheet_id) == Some(id);
    let away = Memo::new(move |_| state.with(|state| state.group_of_paused(id)));
    let name = Signal::derive(move || title.get().map(|(name, _)| name));
    view! {
        <div
            class="desk-card"
            class:selected=selected
            class:down=down
            class:away=move || away.with(Option::is_some)
            data-testid="desk-card"
            data-entity-id=id.to_string()
        >
            <ExpandedOnly state>
                <SelectBox id name testid="card-select" />
            </ExpandedOnly>
        <button
            type="button"
            class="entity-row"
            data-testid="entity-row"
            data-entity-id=id.to_string()
            on:click=move |_| select_entity(state, id)
        >
            <span class="desk-card-head">
                <span class="entity-name">{move || name.get()}</span>
                <small class="numbers">{numbers}</small>
            </span>
            <span class="entity-kind">{move || title.get().map(|(_, kind)| kind)}</span>
            <HpBar vitals />
            <span class="chips">
                {move || away.get().map(|group| view! { <span class="badge" data-testid="paused-with">{group}": paused"</span> })}
                <LifeBadge vitals /><StatusChips state id vitals editable=false /></span>
        </button>
            <HpEntry state id testid="card-hp" />
        </div>
    }
}
