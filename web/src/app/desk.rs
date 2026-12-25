//! The DM's desk: everyone and everything in the campaign at a glance.

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind};

use super::{
    api::select_entity,
    create::DmCreatePanel,
    edit::ClearFallen,
    state::AppState,
    vitals::{HpBar, LifeBadge, StatusChips, vitals},
};
use crate::format;

/// The groups the desk sorts documents into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pile {
    Party,
    Cast,
    Papers,
}

impl From<EntityKind> for Pile {
    fn from(kind: EntityKind) -> Self {
        match kind {
            EntityKind::Pc | EntityKind::Companion | EntityKind::Familiar | EntityKind::Summon => {
                Self::Party
            }
            EntityKind::Npc | EntityKind::Monster => Self::Cast,
            EntityKind::Note | EntityKind::Handout => Self::Papers,
        }
    }
}

#[component]
pub(super) fn Desk(state: RwSignal<AppState>) -> impl IntoView {
    let empty = Memo::new(move |_| state.with(|state| state.entities.is_empty()));
    view! {
        <section class="panel desk" data-testid="entities-panel">
            {move || {
                empty.get()
                    .then(|| {
                        view! {
                            <p class="muted" data-testid="entities-empty">
                                "No visible entities. Add your party below to begin."
                            </p>
                        }
                    })
            }}
            <DeskPile state pile=Pile::Party title="Party" />
            <DeskPile state pile=Pile::Cast title="Monsters and NPCs" />
            <DeskPile state pile=Pile::Papers title="Notes and handouts" />
            <DmCreatePanel state />
        </section>
    }
}

#[component]
fn DeskPile(state: RwSignal<AppState>, pile: Pile, title: &'static str) -> impl IntoView {
    let ids = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| Pile::from(entity.kind) == pile)
                .map(|entity| entity.id)
                .collect::<Vec<_>>()
        })
    });
    let some = Memo::new(move |_| ids.with(|ids| !ids.is_empty()));
    move || {
        some.get().then(|| {
            view! {
                <section class="pile">
                    <h2>{title}</h2>
                    {(pile == Pile::Cast).then(|| view! { <ClearFallen state /> })}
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

/// One document as a card that opens it.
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
    let selected = move || state.with(|state| state.selected) == Some(id);
    view! {
        <button
            type="button"
            class="entity-row desk-card"
            class:selected=selected
            class:down=down
            data-testid="entity-row"
            data-entity-id=id.to_string()
            on:click=move |_| select_entity(state, id)
        >
            <span class="desk-card-head">
                <span class="entity-name">{move || title.get().map(|(name, _)| name)}</span>
                <small class="numbers">{numbers}</small>
            </span>
            <span class="entity-kind">{move || title.get().map(|(_, kind)| kind)}</span>
            <HpBar vitals />
            <span class="chips"><LifeBadge vitals /><StatusChips state id vitals editable=false /></span>
        </button>
    }
}
