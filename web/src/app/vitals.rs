//! Hit points, statuses and death saves as the DM's overview shows them.

use leptos::prelude::*;
use localtt_core::types::{DeathSaves, EntityId, EntityKind, Hp, LifeState, Tally, TurnPart};
use localtt_protocol::CommandDto;

use super::{
    api::{execute_command, execute_command_then},
    detail::ExpandedOnly,
    state::AppState,
};
use crate::{
    combat::{self, StatusMark},
    commands,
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
            hp: format::hit_points(stats),
            ac: value("ac"),
            passive: value("passive.perception"),
            statuses: combat::status_marks(
                stats.statuses.as_deref().unwrap_or_default(),
                state.time_of(id),
            ),
            death_saves: stats.death_saves,
        })
    }

    /// Whether the creature has no hit points left.
    pub(super) fn is_down(&self) -> bool {
        self.hp.is_some_and(|hp| hp.current <= 0)
    }

    /// Whether the creature can act, is dying or is out; `None` while its hit
    /// points are hidden.
    pub(super) fn life(&self) -> Option<LifeState> {
        Some(LifeState::of(
            self.kind,
            self.hp?,
            self.death_saves.unwrap_or_default(),
        ))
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

/// Says what being down means for the creature; nothing while it is up.
#[component]
pub(super) fn LifeBadge(vitals: Memo<Option<Vitals>>) -> impl IntoView {
    let life = Memo::new(move |_| vitals.with(|vitals| vitals.as_ref().and_then(Vitals::life)));
    move || {
        let (word, class) = match life.get()? {
            LifeState::Up => return None,
            LifeState::Dying => ("dying", "badge life dying"),
            LifeState::Stable => ("stable", "badge life"),
            LifeState::Dead => ("dead", "badge life dead"),
        };
        Some(view! { <span class=class data-testid="life-state">{word}</span> })
    }
}

/// Three boxes each for successes and failures of a character.
///
/// They stay open once the character is stable or dead, so a wrong tick can be
/// taken back.
#[component]
pub(super) fn DeathSaveBoxes(
    state: RwSignal<AppState>,
    id: EntityId,
    vitals: Memo<Option<Vitals>>,
    /// Shows the boxes of a character who is up, too, as the paper sheet does.
    #[prop(default = false)]
    always: bool,
    #[prop(default = true)] writable: bool,
) -> impl IntoView {
    let saves = Memo::new(move |_| {
        vitals.with(|vitals| {
            vitals
                .as_ref()
                .filter(|vitals| (always || vitals.is_down()) && vitals.kind == EntityKind::Pc)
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
                        class:fixed=!writable
                        data-testid=format!("death-{word}")
                        aria-label=format!("Death save {word} {}", index + 1)
                        aria-pressed=(index < count).to_string()
                        disabled=move || !writable || state.with(|state| state.busy)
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
                    <span class="label">{if always { "Death saves" } else { "Saves" }}</span>
                    {boxes(saves, true)}
                    <span class="label">"Fails"</span>
                    {boxes(saves, false)}
                </span>
            }
        })
    }
}

/// What a creature in a battle can still do, as boxes to tick: its attacks,
/// actions, bonus actions and reactions.
///
/// Attacks and spells tick them too. Nothing depends on them, so they belong to
/// the expanded view.
#[component]
pub(super) fn TurnBoxes(
    state: RwSignal<AppState>,
    id: EntityId,
    /// Shows the reaction alone, which is all there is in the turn of others.
    #[prop(into)]
    only_reaction: Signal<bool>,
) -> impl IntoView {
    let turn = Memo::new(move |_| {
        state.with(|state| combat::turn_use(&state.campaign.as_ref()?.initiative, id))
    });
    let write = move |part, tally| {
        execute_command(state, commands::set_turn_use_command(id, part, tally));
    };
    let boxes = move |part: TurnPart, tally: Tally| {
        let word = part.label();
        let pips = (0..tally.of).map(|index| {
            view! {
                <button
                    type="button"
                    class="pip"
                    class:filled=index < tally.used
                    data-testid="turn-box"
                    data-part=word
                    aria-label=format!("Used {word} {}", index + 1)
                    aria-pressed=(index < tally.used).to_string()
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| write(part, combat::toggle_box(tally, index))
                ></button>
            }
        });
        view! {
            <span class="turn-part" data-testid="turn-part" data-part=word>
                <span class="label">{word}</span>
                {pips.collect_view()}
                <button
                    type="button"
                    class="more"
                    data-testid="turn-more"
                    data-part=word
                    aria-label=format!("One more {word}")
                    title="One more until the next turn, such as from a feature"
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| {
                        write(part, Tally { of: tally.of.saturating_add(1), ..tally });
                    }
                >
                    "+"
                </button>
            </span>
        }
    };
    view! {
        <ExpandedOnly state>
            {move || {
                turn.get()
                    .map(|turn| {
                        let shown = TurnPart::EVERY
                            .into_iter()
                            .filter(move |part| {
                                !only_reaction.get() || *part == TurnPart::Reaction
                            });
                        view! {
                            <span class="turn-boxes" data-testid="turn-boxes">
                                {shown.map(|part| boxes(part, turn.of(part))).collect_view()}
                            </span>
                        }
                    })
            }}
        </ExpandedOnly>
    }
}

/// Writes damage or healing straight onto one creature.
#[component]
pub(super) fn HpEntry(
    state: RwSignal<AppState>,
    id: EntityId,
    testid: &'static str,
) -> impl IntoView {
    let entry = RwSignal::new(String::new());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match combat::hp_entry_command(id, &entry.get_untracked()) {
            Ok(command) => {
                execute_command_then(state, command, move || entry.set(String::new()));
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="hp-entry" on:submit=submit>
            <input
                type="text"
                inputmode="numeric"
                data-testid=testid
                aria-label="Damage, or healing with a plus"
                title="8 deals damage, +5 heals"
                placeholder="8 / +5"
                prop:value=move || entry.get()
                on:input=move |event| entry.set(event_target_value(&event))
            />
        </form>
    }
}
