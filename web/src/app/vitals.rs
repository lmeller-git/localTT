//! Hit points, statuses and death saves as the DM's overview shows them.

use leptos::prelude::*;
use localtt_core::types::{DeathSaves, EntityId, EntityKind, Hp};
use localtt_protocol::CommandDto;

use super::{api::execute_command, state::AppState};
use crate::{
    combat::{self, StatusMark},
    format,
};

/// What the overview needs to know about one creature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Vitals {
    pub(super) name: String,
    pub(super) kind: EntityKind,
    pub(super) hp: Option<Hp>,
    pub(super) ac: String,
    pub(super) passive: String,
    pub(super) statuses: Vec<StatusMark>,
    pub(super) death_saves: Option<DeathSaves>,
}

impl Vitals {
    fn read(state: &AppState, id: EntityId) -> Option<Self> {
        let entity = state.entity(id)?;
        let stats = state.statblock(id)?;
        let sheet = state.sheets.get(&id);
        let value =
            |key| sheet.map_or_else(|| "-".to_owned(), |sheet| format::stat_value(sheet, key));
        Some(Self {
            name: format::entity_name(entity),
            kind: entity.kind,
            hp: stats.hp,
            ac: value("ac"),
            passive: value("passive.perception"),
            statuses: combat::status_marks(
                stats.statuses.as_deref().unwrap_or_default(),
                state.now(),
            ),
            death_saves: stats.death_saves,
        })
    }

    /// Whether the creature has no hit points left.
    pub(super) fn is_down(&self) -> bool {
        self.hp.is_some_and(|hp| hp.current <= 0)
    }

    /// Whether the creature rolls death saves instead of dying outright.
    pub(super) fn is_dying(&self) -> bool {
        self.is_down() && self.kind == EntityKind::Pc
    }
}

/// Follows the vitals of one creature.
pub(super) fn vitals(state: RwSignal<AppState>, id: EntityId) -> Memo<Option<Vitals>> {
    Memo::new(move |_| state.with(|state| Vitals::read(state, id)))
}

/// The hit points as a bar and a number.
#[component]
pub(super) fn HpBar(vitals: Memo<Option<Vitals>>) -> impl IntoView {
    let hp = Memo::new(move |_| vitals.with(|vitals| vitals.as_ref().and_then(|vitals| vitals.hp)));
    move || {
        hp.get().map(|hp| {
            let low = hp.current.saturating_mul(2) <= hp.max;
            view! {
                <span class="hp" class:low=low>
                    <progress max=hp.max.max(1).to_string() value=hp.current.max(0).to_string()></progress>
                    <strong data-testid="overview-hp">{format!("{}/{}", hp.current, hp.max)}</strong>
                    {(hp.temp > 0).then(|| view! { <small>{format!("+{} temp", hp.temp)}</small> })}
                </span>
            }
        })
    }
}

/// The statuses of one creature; `editable` adds a button that ends each.
#[component]
pub(super) fn StatusChips(
    state: RwSignal<AppState>,
    id: EntityId,
    vitals: Memo<Option<Vitals>>,
    editable: bool,
) -> impl IntoView {
    let marks = Memo::new(move |_| {
        vitals.with(|vitals| {
            vitals
                .as_ref()
                .map(|vitals| vitals.statuses.clone())
                .unwrap_or_default()
        })
    });
    move || {
        marks
            .get()
            .into_iter()
            .map(|mark| {
                let end = mark.id;
                let label = format!("End {}", mark.name);
                view! {
                    <span
                        class="chip"
                        class:concentration=mark.concentration
                        class:ended=mark.ended
                        data-testid="status-chip"
                    >
                        {mark.concentration.then_some("Conc: ")}
                        {mark.name}
                        {mark.left.map(|left| view! { <small>{left}</small> })}
                        {editable
                            .then(|| {
                                view! {
                                    <button
                                        type="button"
                                        data-testid="status-end"
                                        aria-label=label.clone()
                                        title=label
                                        disabled=move || state.with(|state| state.busy)
                                        on:click=move |_| execute_command(
                                            state,
                                            CommandDto::RemoveStatus {
                                                entity: id,
                                                status: end,
                                                expected_rev: None,
                                            },
                                        )
                                    >
                                        "x"
                                    </button>
                                }
                            })}
                    </span>
                }
            })
            .collect_view()
    }
}

/// Three boxes each for successes and failures of a dying character.
#[component]
pub(super) fn DeathSaveBoxes(
    state: RwSignal<AppState>,
    id: EntityId,
    vitals: Memo<Option<Vitals>>,
) -> impl IntoView {
    let saves = Memo::new(move |_| {
        vitals.with(|vitals| {
            vitals
                .as_ref()
                .filter(|vitals| vitals.is_dying())
                .and_then(|vitals| vitals.death_saves)
        })
    });
    let boxes = move |saves: DeathSaves, success: bool| {
        let (count, word) = if success {
            (saves.successes, "success")
        } else {
            (saves.failures, "failure")
        };
        (0..3u8)
            .map(|index| {
                view! {
                    <button
                        type="button"
                        class="pip"
                        class:filled=index < count
                        data-testid=format!("death-{word}")
                        aria-label=format!("Death save {word} {}", index + 1)
                        aria-pressed=(index < count).to_string()
                        disabled=move || state.with(|state| state.busy)
                        on:click=move |_| execute_command(
                            state,
                            CommandDto::SetDeathSaves {
                                entity: id,
                                value: combat::toggle_death_save(saves, success, index),
                                expected_rev: None,
                            },
                        )
                    ></button>
                }
            })
            .collect_view()
    };
    move || {
        saves.get().map(|saves| {
            view! {
                <span class="death-saves" data-testid="death-saves">
                    <span class="label">"Saves"</span>
                    {boxes(saves, true)}
                    <span class="label">"Fails"</span>
                    {boxes(saves, false)}
                </span>
            }
        })
    }
}
