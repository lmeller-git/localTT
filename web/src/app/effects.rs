//! Effects on targets: picking whom, giving the rolls one owes, and the DM's
//! word on what they do.

use std::collections::{BTreeMap, BTreeSet};

use leptos::prelude::*;
use localtt_core::types::{
    AmountKind,
    AttackQuality,
    DamageType,
    Defence,
    Effect as Spec,
    EffectCheck,
    EffectId,
    EffectTargetId,
    EntityId,
    PlayerId,
    TurnPart,
};
use localtt_protocol::{
    CommandDto,
    EffectAnswerDto,
    EffectTargetViewDto,
    EffectViewDto,
    RollHintDto,
    RollViewDto,
    VerdictDto,
    endpoint::{self, Endpoint as _},
};
use web_sys::window;

use super::{
    api::{execute_command, execute_command_then, run_task},
    detail::{Detail, ExpandedOnly},
    rolling,
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    BUILDER,
    check::ability_name,
    combat,
    commands,
    editing::ABILITIES,
    effects::{self, Choices, Owed, OwedKey, OwedWhat, Roller, Rolls, StepDraft},
    format,
    http,
    url::Screen,
};

const ROLLS_KEY: &str = "localtt.rolls";

/// Which rolls this browser left to the server last.
pub(super) fn stored_rolls() -> Rolls {
    let stored = window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(ROLLS_KEY).ok().flatten());
    Rolls::read(stored.as_deref())
}

/// Loads the effects that wait. Of answers that overtake each other the last
/// one asked for counts.
pub(super) async fn refresh_effects(state: RwSignal<AppState>, token: String) {
    if BUILDER {
        return;
    }
    let asked = state.try_update(|state| {
        state.effects_asked += 1;
        state.effects_asked
    });
    let answer = http::get::<endpoint::Effects>(endpoint::Effects::ROUTE, &token).await;
    if !active(state, &token) || Some(state.with_untracked(|state| state.effects_asked)) != asked {
        return;
    }
    match answer {
        Ok(effects) => state.update(|state| state.effects = effects),
        Err(error) => handle_error(state, &token, &error),
    }
}

/// Reads the effects as the person at this browser.
fn as_roller<T>(state: &AppState, read: impl FnOnce(&Roller<'_>) -> T) -> Option<T> {
    let campaign = state.campaign.as_ref()?;
    let is_dm = state.is_dm();
    let plays = |id: EntityId| {
        if is_dm {
            state.is_monster(id)
        } else {
            state.entity(id).is_some_and(|entity| entity.writable)
        }
    };
    Some(read(&Roller {
        id: campaign.viewer,
        is_dm,
        plays: &plays,
    }))
}

/// Chooses which rolls this browser leaves to the server.
#[component]
pub(super) fn RollsButton(state: RwSignal<AppState>) -> impl IntoView {
    let change = move |_| {
        let next = state.with_untracked(|state| state.rolls.next(state.is_dm()));
        state.update(|state| state.rolls = next);
        if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
            let _ = storage.set_item(ROLLS_KEY, next.value());
        }
    };
    view! {
        <button
            type="button"
            data-testid="rolls-button"
            title="Which rolls this browser leaves to the app without asking"
            on:click=change
        >
            {move || state.with(|state| state.rolls.label(state.is_dm()))}
        </button>
    }
}

/// Lets the DM choose whether hits, saves and what comes of them count without
/// their word. Once they do it shows in the simple view too, because it affects
/// play.
#[component]
pub(super) fn AutomaticButton(state: RwSignal<AppState>) -> impl IntoView {
    let on = Memo::new(move |_| state.with(AppState::automatic_effects));
    let shown = Memo::new(move |_| {
        state.with(|state| state.is_dm() && (on.get() || state.detail == Detail::Expanded))
    });
    view! {
        <Show when=move || shown.get()>
            <button
                type="button"
                data-testid="automatic-button"
                title="Whether attacks and spells are applied as the rules suggest, without asking you"
                aria-pressed=move || on.get().to_string()
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| {
                    let on = !on.get_untracked();
                    execute_command(state, CommandDto::SetAutomaticEffects { on });
                }
            >
                {move || effects::automatic_label(on.get())}
            </button>
        </Show>
    }
}

/// Sends the rolls that the person leaves to the server. Each one is tried once
/// while it is open, so a refusal does not repeat forever.
pub(super) fn roll_by_itself(state: RwSignal<AppState>) {
    let tried = StoredValue::new(BTreeSet::<(EffectId, OwedKey)>::new());
    let next = Memo::new(move |_| {
        state.with(|state| {
            if state.busy || state.rolls == Rolls::Ask {
                return None;
            }
            as_roller(state, |roller| {
                state.effects.iter().find_map(|effect| {
                    let answers = effects::automatic(effect, roller, state.rolls);
                    let new: Vec<_> = answers
                        .into_iter()
                        .filter(|answer| {
                            tried.with_value(|tried| !tried.contains(&(effect.id, key_of(answer))))
                        })
                        .collect();
                    (!new.is_empty()).then(|| (effect.id, effect.name.clone(), new))
                })
            })?
        })
    });
    // A further step asks for the same things again, so what was answered is
    // forgotten.
    Effect::new(move |_| {
        let open = state.with(|state| {
            as_roller(state, |roller| {
                let effects = state.effects.iter();
                let open = effects.flat_map(|effect| {
                    let owed = effects::owed(effect, roller).into_iter();
                    owed.map(|owed| (effect.id, owed.key()))
                });
                open.collect::<BTreeSet<_>>()
            })
        });
        tried.update_value(|tried| {
            tried.retain(|key| open.as_ref().is_some_and(|open| open.contains(key)));
        });
    });
    Effect::new(move |_| {
        let Some((effect, name, answers)) = next.get() else {
            return;
        };
        if state.with_untracked(|state| state.busy) {
            return;
        }
        tried.update_value(|tried| {
            tried.extend(answers.iter().map(|answer| (effect, key_of(answer))));
        });
        let label = slip_label(name, answers.len());
        untrack(move || answer(state, effect, label, answers));
    });
}

fn key_of(answer: &EffectAnswerDto) -> OwedKey {
    match answer {
        EffectAnswerDto::Check { target, .. } => OwedKey::Check(*target),
        EffectAnswerDto::Amounts { target, .. } => OwedKey::Amounts(*target),
    }
}

/// Brings what waits into sight once it is on the page: the form that sent it can
/// be far below.
pub(super) fn show_waiting() {
    request_animation_frame(|| {
        let Some(document) = window().and_then(|window| window.document()) else {
            return;
        };
        // Only one of them is on the page at a time.
        for place in ["effects-line", "effects-panel"] {
            let found = document.query_selector(&format!("[data-testid='{place}']"));
            if let Ok(Some(place)) = found {
                place.scroll_into_view();
            }
        }
    });
}

/// What the slip says that shows the first of `count` rolls.
fn slip_label(name: String, count: usize) -> String {
    if count > 1 {
        format!("{name}, the first of {count} rolls")
    } else {
        name
    }
}

/// Whether an open sheet covers the overview, as `style.css` says.
fn is_narrow() -> bool {
    let query =
        window().and_then(|window| window.match_media("(max-width: 1100px)").ok().flatten());
    query.is_some_and(|query| query.matches())
}

/// Gives rolls and shows the first one that the server made under `label`.
fn answer(
    state: RwSignal<AppState>,
    effect: EffectId,
    label: String,
    answers: Vec<EffectAnswerDto>,
) {
    let command = CommandDto::AnswerEffect { effect, answers };
    run_task(state, move |sender| async move {
        let applied = sender.send(&command).await?;
        rolling::show(state, label, &applied.feed);
        Ok(())
    });
}

/// Whom something hits. In a battle these are its rows, otherwise all creatures
/// in sight.
#[component]
pub(super) fn TargetPicker(
    state: RwSignal<AppState>,
    targets: RwSignal<Vec<EntityId>>,
    /// Whether one creature can be hit several times.
    #[prop(into)]
    repeats: Signal<bool>,
) -> impl IntoView {
    let candidates = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref();
            campaign
                .map(|campaign| effects::candidates(campaign, &state.entities))
                .unwrap_or_default()
        })
    });
    // Whoever left the battle cannot be ticked off any more.
    Effect::new(move |_| {
        candidates.with(|known| {
            let gone = |id: &EntityId| !known.iter().any(|(known, _)| known == id);
            if targets.with_untracked(|targets| targets.iter().any(gone)) {
                targets.update(|targets| targets.retain(|id| !gone(id)));
            }
        });
    });
    view! {
        <fieldset class="targets" data-testid="targets">
            <legend>"Targets"</legend>
            <For
                each=move || candidates.get()
                key=|candidate| candidate.clone()
                children=move |(id, name)| {
                    let count = move || {
                        targets.with(|targets| targets.iter().filter(|target| **target == id).count())
                    };
                    let set = move |times: usize| {
                        targets.update(|targets| {
                            let place = targets.iter().position(|target| *target == id);
                            targets.retain(|target| *target != id);
                            let place = place.unwrap_or(targets.len());
                            targets.splice(place..place, std::iter::repeat_n(id, times));
                        });
                    };
                    let times = format!("How often {name}");
                    view! {
                        <span class="target">
                            <label class="check">
                                <input
                                    type="checkbox"
                                    data-testid="target"
                                    data-entity-id=id.to_string()
                                    prop:checked=move || count() != 0
                                    on:change=move |event| {
                                        set(usize::from(event_target_checked(&event)));
                                    }
                                />
                                <span>{name}</span>
                            </label>
                            <Show when=move || repeats.get() && count() != 0>
                                <input
                                    type="number"
                                    class="times"
                                    min="1"
                                    max="20"
                                    data-testid="target-times"
                                    aria-label=times.clone()
                                    prop:value=move || count().to_string()
                                    on:change=move |event| {
                                        let typed = event_target_value(&event).parse::<usize>();
                                        set(typed.unwrap_or(1).clamp(1, 20));
                                    }
                                />
                            </Show>
                        </span>
                    }
                }
            />
        </fieldset>
    }
}

/// The fold under an attack line that sends it at somebody.
#[component]
pub(super) fn AimAt(
    state: RwSignal<AppState>,
    entity: EntityId,
    /// The attacks of the line with their labels; a versatile weapon has two.
    ways: Vec<(&'static str, Spec)>,
) -> impl IntoView {
    let targets = RwSignal::new(Vec::new());
    let open = RwSignal::new(false);
    let way = RwSignal::new(0_usize);
    let options = ways.iter().enumerate().map(|(index, (label, _))| {
        view! { <option value=index.to_string()>{*label}</option> }
    });
    let options = StoredValue::new((ways.len() > 1).then(|| options.collect_view()));
    let qualities = RwSignal::new(
        ways.first()
            .map(|(_, attack)| attack.qualities.clone())
            .unwrap_or_default(),
    );
    let ways = StoredValue::new(ways);
    let spends = RwSignal::new(Some(TurnPart::Attack));
    let fights = Memo::new(move |_| {
        state.with(|state| {
            let order = state.campaign.as_ref().map(|campaign| &campaign.initiative);
            order.is_some_and(|order| combat::turn_use(order, entity).is_some())
        })
    });
    let costs = [
        (Some(TurnPart::Attack), "an attack of the action"),
        (Some(TurnPart::BonusAction), "a bonus action"),
        (Some(TurnPart::Reaction), "a reaction"),
        (None, "takes nothing"),
    ];
    let send = move |_| {
        let chosen = way.get_untracked();
        let Some(mut attack) = ways.with_value(|ways| ways.get(chosen).map(|(_, it)| it.clone()))
        else {
            return;
        };
        attack.qualities = qualities.get_untracked();
        let spends = spends.get_untracked();
        let command = effects::propose(entity, attack, targets.get_untracked(), spends);
        execute_command_then(state, command, move || {
            let _ = targets.try_set(Vec::new());
            let _ = open.try_set(false);
            show_waiting();
        });
    };
    (!BUILDER).then(|| {
        view! {
            <button
                type="button"
                class="aim"
                data-testid="aim"
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.update(|open| *open = !*open)
            >
                "Attack..."
            </button>
            <Show when=move || open.get()>
                <div class="aim-form" data-testid="aim-form">
                    <TargetPicker state targets repeats=true />
                    {options
                        .get_value()
                        .map(|options| {
                            view! {
                                <select
                                    data-testid="aim-way"
                                    aria-label="How it is held"
                                    on:change=move |event| {
                                        way.set(event_target_value(&event).parse().unwrap_or(0));
                                    }
                                >
                                    {options}
                                </select>
                            }
                        })}
                    <ExpandedOnly state>
                        <Show when=move || fights.get()>
                            <select
                                data-testid="aim-spends"
                                aria-label="What it takes of the turn"
                                on:change=move |event| {
                                    let index = event_target_value(&event).parse::<usize>();
                                    let chosen = index.ok().and_then(|index| costs.get(index));
                                    spends.set(chosen.and_then(|(part, _)| *part));
                                }
                            >
                                {costs
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (part, text))| {
                                        view! {
                                            <option
                                                value=index.to_string()
                                                selected=move || spends.get() == part
                                            >
                                                {text}
                                            </option>
                                        }
                                    })
                                    .collect_view()}
                            </select>
                        </Show>
                    </ExpandedOnly>
                    <span class="aim-qualities" role="group" aria-label="The weapon is">
                        {AttackQuality::EVERY
                            .map(|quality| {
                                let is = move || qualities.with(|known| known.contains(&quality));
                                let press = move |_| {
                                    qualities
                                        .update(|known| {
                                            if !known.remove(&quality) {
                                                known.insert(quality);
                                            }
                                        });
                                };
                                view! {
                                    <button
                                        type="button"
                                        data-testid=format!("aim-{}", quality.as_str())
                                        aria-pressed=move || is().to_string()
                                        on:click=press
                                    >
                                        {quality.as_str()}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </span>
                    <button
                        type="button"
                        class="primary"
                        data-testid="aim-send"
                        disabled=move || {
                            state.with(|state| state.busy) || targets.with(Vec::is_empty)
                        }
                        on:click=send
                    >
                        "Send"
                    </button>
                </div>
            </Show>
        }
    })
}

/// The rolls a player owes, on every screen; for the DM one line that leads to
/// their list.
#[component]
pub(super) fn WaitingEffects(state: RwSignal<AppState>) -> impl IntoView {
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let ids = effect_ids(state);
    // Names what waits, and whether only a sheet hides it: on a narrow screen
    // that covers the overview.
    let elsewhere = Memo::new(move |_| {
        state.with(|state| {
            let covered = state.screen == Screen::Home;
            if !state.is_dm() || (covered && state.sheet_id().is_none()) {
                return None;
            }
            let names = state.effects.iter().map(|effect| effect.name.clone());
            let names = names.collect::<Vec<_>>().join(", ");
            (!names.is_empty()).then_some((names, covered))
        })
    });
    let show = move |_| {
        state.update(|state| {
            state.go(Screen::Home);
            if is_narrow() {
                state.close();
            }
        });
        show_waiting();
    };
    view! {
        <Show when=move || !is_dm.get() && !ids.with(Vec::is_empty)>
            <section class="panel effects" data-testid="effects-panel">
                <For
                    each=move || ids.get()
                    key=|id| *id
                    children=move |id| view! { <PlayerCard state id /> }
                />
            </section>
        </Show>
        {move || {
            elsewhere
                .get()
                .map(|(names, covered)| {
                    view! {
                        <div class="panel turn" class:if-narrow=covered data-testid="effects-line">
                            <strong>{format!("Waiting: {names}")}</strong>
                            <button
                                type="button"
                                data-testid="effects-open"
                                on:click=show
                            >
                                "Show"
                            </button>
                        </div>
                    }
                })
        }}
    }
}

/// Everything that waits, for the DM.
#[component]
pub(super) fn EffectPanel(state: RwSignal<AppState>) -> impl IntoView {
    let ids = effect_ids(state);
    view! {
        <Show when=move || !ids.with(Vec::is_empty)>
            <section class="panel effects" data-testid="effects-panel">
                <For
                    each=move || ids.get()
                    key=|id| *id
                    children=move |id| view! { <DmCard state id /> }
                />
            </section>
        </Show>
    }
}

fn effect_ids(state: RwSignal<AppState>) -> Memo<Vec<EffectId>> {
    Memo::new(move |_| state.with(|state| state.effects.iter().map(|effect| effect.id).collect()))
}

fn effect_view(state: RwSignal<AppState>, id: EffectId) -> Memo<Option<EffectViewDto>> {
    Memo::new(move |_| {
        state.with(|state| state.effects.iter().find(|effect| effect.id == id).cloned())
    })
}

/// What it is, whose, and what it does.
#[component]
fn CardHead(state: RwSignal<AppState>, effect: Memo<Option<EffectViewDto>>) -> impl IntoView {
    let title = Memo::new(move |_| {
        let (name, by, entity) = effect.with(|effect| {
            effect
                .as_ref()
                .map(|it| (it.name.clone(), it.by, it.entity))
        })?;
        let from = state.with(|state| {
            let source = entity.and_then(|id| state.entity(id));
            source
                .map(format::entity_name)
                .or_else(|| player_name(state, by))
        });
        Some((name, from))
    });
    let step = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let step = effects::step_text(&effect.step);
            Some(match effects::weapon_text(effect) {
                Some(weapon) => format!("{step} ({weapon})"),
                None => step,
            })
        })
    });
    let further = Memo::new(move |_| {
        effect.with(|effect| {
            let further = effect.as_ref()?.further.iter().map(effects::step_text);
            let further: Vec<_> = further.collect();
            (!further.is_empty()).then(|| format!("Then {}", further.join(", then ")))
        })
    });
    view! {
        <header class="effect-head">
            {move || {
                title
                    .get()
                    .map(|(name, from)| {
                        view! {
                            <h3 data-testid="effect-name">{name}</h3>
                            {from.map(|from| view! { <span class="muted">{from}</span> })}
                        }
                    })
            }}
            <span data-testid="effect-step">{move || step.get()}</span>
            {move || {
                further.get().map(|text| view! { <span class="muted" data-testid="effect-further">{text}</span> })
            }}
        </header>
    }
}

fn player_name(state: &AppState, id: PlayerId) -> Option<String> {
    let mut roster = state.campaign.as_ref()?.roster.iter();
    let seat = roster.find(|seat| seat.id == id)?;
    Some(format::seat_name(seat))
}

/// An effect for a player: what they roll, and what became of it so far.
#[component]
fn PlayerCard(state: RwSignal<AppState>, id: EffectId) -> impl IntoView {
    let effect = effect_view(state, id);
    let mine = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref();
            let viewer = campaign.map(|campaign| campaign.viewer);
            effect.with(|effect| effect.as_ref().map(|effect| effect.by) == viewer)
        })
    });
    let known = Memo::new(move |_| {
        effect.with(|effect| {
            let targets = effect.iter().flat_map(|effect| &effect.targets);
            targets.filter_map(fate).collect::<Vec<_>>()
        })
    });
    let waits = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let owes = state.with(|state| {
                as_roller(state, |roller| {
                    effects::owed(effect, roller).iter().any(|owed| owed.mine)
                })
            });
            let whom = if state.with(AppState::automatic_effects) {
                "Waiting for the others."
            } else {
                "Waiting for the DM."
            };
            (owes == Some(false)).then_some(whom)
        })
    });
    view! {
        <article class="effect-card" data-testid="effect-card">
            <CardHead state effect />
            {move || {
                let known = known.get();
                (!known.is_empty())
                    .then(|| view! { <p class="muted" data-testid="effect-known">{known.join(". ")}</p> })
            }}
            <OwedRolls state effect shown=Shown::Every />
            <RollAll state effect />
            {move || {
                waits.get().map(|text| view! { <p class="muted" data-testid="effect-waits">{text}</p> })
            }}
            <Show when=move || mine.get()>
                <CardActions state id label="Take back" />
            </Show>
        </article>
    }
}

/// What a player knows of one target, once there is something.
fn fate(target: &EffectTargetViewDto) -> Option<String> {
    let name = &target.name;
    let rolled = match target.roll {
        Some(RollViewDto::Rolled(roll)) => format!("{name}: {}", roll.total),
        Some(RollViewDto::Open | RollViewDto::Secret) | None => return None,
    };
    let landed = target
        .landed
        .map(|landed| if landed { "hit" } else { "missed" });
    let dealt = effects::rolled_text(&target.amounts);
    let mut words = vec![rolled];
    words.extend(landed.map(str::to_owned));
    words.extend((landed == Some("hit") && !dealt.is_empty()).then_some(dealt));
    Some(words.join(", "))
}

/// Adding a step and ending the effect.
#[component]
fn CardActions(
    state: RwSignal<AppState>,
    id: EffectId,
    label: &'static str,
    /// More buttons in front.
    #[prop(optional)]
    children: Option<Children>,
) -> impl IntoView {
    let adding = RwSignal::new(false);
    view! {
        <div class="actions">
            {children.map(|children| children())}
            <button
                type="button"
                data-testid="effect-then"
                aria-expanded=move || adding.get().to_string()
                on:click=move |_| adding.update(|adding| *adding = !*adding)
            >
                "Then..."
            </button>
            <button
                type="button"
                data-testid="effect-withdraw"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| execute_command(state, CommandDto::WithdrawEffect { effect: id })
            >
                {label}
            </button>
        </div>
        <Show when=move || adding.get()>
            <StepForm state id open=adding />
        </Show>
    }
}

/// A step that follows for whoever was reached, such as the poison of a bite.
#[component]
fn StepForm(state: RwSignal<AppState>, id: EffectId, open: RwSignal<bool>) -> impl IntoView {
    let draft = RwSignal::new(StepDraft::default());
    let saves = Memo::new(move |_| draft.with(|draft| draft.save.is_some()));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match draft.with_untracked(StepDraft::step) {
            Ok(step) => {
                let command = CommandDto::ExtendEffect { effect: id, step };
                execute_command_then(state, command, move || {
                    let _ = open.try_set(false);
                });
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let options = ABILITIES
        .into_iter()
        .enumerate()
        .map(|(index, (ability, _))| {
            view! {
                <option
                    value=index.to_string()
                    selected=move || draft.with(|draft| draft.save == Some(ability))
                >
                    {format!("{} save", ability_name(ability))}
                </option>
            }
        });
    view! {
        <form class="command-form step-form" data-testid="step-form" on:submit=submit>
            <p class="muted">"What follows for those who were hit or failed:"</p>
            <div class="field-row">
                <label>
                    <span>"Check"</span>
                    <select
                        data-testid="step-save"
                        on:change=move |event| {
                            let index = event_target_value(&event).parse::<usize>().ok();
                            draft.update(|draft| {
                                let chosen = index.and_then(|index| ABILITIES.get(index));
                                draft.save = chosen.map(|(ability, _)| *ability);
                            });
                        }
                    >
                        {options.collect_view()}
                        <option value="" selected=move || !saves.get()>"None"</option>
                    </select>
                </label>
                <Show when=move || saves.get()>
                    <label>
                        <span>"DC"</span>
                        <input
                            type="number"
                            data-testid="step-dc"
                            prop:value=move || draft.with(|draft| draft.dc.clone())
                            on:input=move |event| {
                                draft.update(|draft| draft.dc = event_target_value(&event));
                            }
                        />
                    </label>
                </Show>
                <label>
                    <span>"Damage"</span>
                    <input
                        type="text"
                        data-testid="step-damage"
                        placeholder="2d6 poison"
                        prop:value=move || draft.with(|draft| draft.damage.clone())
                        on:input=move |event| {
                            draft.update(|draft| draft.damage = event_target_value(&event));
                        }
                    />
                </label>
            </div>
            <Show when=move || saves.get()>
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="step-half"
                        prop:checked=move || draft.with(|draft| draft.half)
                        on:change=move |event| {
                            draft.update(|draft| draft.half = event_target_checked(&event));
                        }
                    />
                    <span>"Half damage on a success"</span>
                </label>
            </Show>
            <button
                type="submit"
                data-testid="step-add"
                disabled=move || state.with(|state| state.busy)
            >
                "Add"
            </button>
        </form>
    }
}

/// Which open rolls a list shows. The DM finds those of a target in its line.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Every,
    Of(EffectTargetId),
    Shared,
}

impl Shown {
    fn has(self, owed: &Owed) -> bool {
        match self {
            Self::Every => true,
            Self::Of(target) => owed.key().target() == Some(target),
            Self::Shared => owed.key().target().is_none(),
        }
    }
}

/// The open rolls of an effect that this person can give, each with its boxes.
#[component]
fn OwedRolls(
    state: RwSignal<AppState>,
    effect: Memo<Option<EffectViewDto>>,
    shown: Shown,
) -> impl IntoView {
    let owed = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let owed = state.with(|state| as_roller(state, |roller| effects::owed(effect, roller)));
            let mut owed = owed?;
            owed.retain(|owed| shown.has(owed));
            Some((effect.id, effect.name.clone(), owed))
        })
    });
    let rows = move || {
        let (id, name, owed) = owed.get()?;
        let rows = owed.into_iter().map(move |owed| (id, name.clone(), owed));
        Some(rows.collect::<Vec<_>>())
    };
    view! {
        <For
            each=move || rows().unwrap_or_default()
            key=|(id, _, owed)| (*id, owed.key(), owed.text.clone())
            children=move |(id, name, owed)| {
                let titled = !matches!(shown, Shown::Of(_));
                view! { <OwedRoll state id name owed titled /> }
            }
        />
    }
}

/// Rolls every save of one's own creatures at once: they are many, and nobody
/// types them one by one.
#[component]
fn RollAll(state: RwSignal<AppState>, effect: Memo<Option<EffectViewDto>>) -> impl IntoView {
    let saves = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let owed =
                state.with(|state| as_roller(state, |roller| effects::owed(effect, roller)))?;
            let saves = owed
                .iter()
                .filter(|owed| owed.mine && matches!(owed.what, OwedWhat::Save(_)));
            let answers: Vec<_> = saves.map(Owed::by_engine).collect();
            (answers.len() > 1).then(|| (effect.id, effect.name.clone(), answers))
        })
    });
    view! {
        {move || {
            saves
                .get()
                .map(|(id, name, answers)| {
                    view! {
                        <div class="actions">
                            <button
                                type="button"
                                data-testid="roll-all"
                                disabled=move || state.with(|state| state.busy)
                                on:click=move |_| {
                                    let label = slip_label(name.clone(), answers.len());
                                    answer(state, id, label, answers.clone());
                                }
                            >
                                {format!("Roll all {} saves", answers.len())}
                            </button>
                        </div>
                    }
                })
        }}
    }
}

/// One open roll: boxes for what the dice show, and a button that rolls.
#[component]
fn OwedRoll(
    state: RwSignal<AppState>,
    id: EffectId,
    name: String,
    owed: Owed,
    /// Whether it says what it is; in the line of a target that is clear.
    titled: bool,
) -> impl IntoView {
    let labels = owed.number_labels();
    let numbers = RwSignal::new(vec![String::new(); labels.len()]);
    let natural = RwSignal::new(false);
    let mode = RwSignal::new(None::<RollHintDto>);
    let extra = RwSignal::new(String::new());
    let is_check = !matches!(owed.what, OwedWhat::Amounts { .. });
    let is_attack = matches!(owed.what, OwedWhat::Attack(_));
    // What everybody shares has no hit to add to.
    let adds = !matches!(owed.what, OwedWhat::Amounts { target: None, .. });
    // Without a title the boxes have to say which dice, doubled or not.
    let named = labels.len() > 1 || !(titled || is_check);
    let label = format!("{name}, {}", owed.text);
    let text = owed.text.clone();
    let title = text.clone();
    let waits = (!owed.mine).then(|| view! { <small class="muted">"a player rolls this"</small> });
    let owed = StoredValue::new(owed);
    let type_it = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let typed = owed.with_value(|owed| {
            numbers.with_untracked(|numbers| owed.by_hand(numbers, natural.get_untracked()))
        });
        match typed {
            Ok(typed) => answer(state, id, String::new(), vec![typed]),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let roll = move |_| {
        let rolled = owed.with_value(|owed| {
            extra.with_untracked(|extra| owed.by_engine_with(mode.get_untracked(), extra))
        });
        match rolled {
            Ok(rolled) => answer(state, id, label.clone(), vec![rolled]),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let boxes = labels.into_iter().enumerate().map(|(index, label)| {
        let described = format!("{title}, {label}");
        view! {
            <label class="owed-number">
                {named.then(|| view! { <span>{label}</span> })}
                <input
                    type="number"
                    data-testid="owed-number"
                    aria-label=described
                    prop:value=move || numbers.with(|numbers| numbers[index].clone())
                    on:input=move |event| {
                        numbers.update(|numbers| numbers[index] = event_target_value(&event));
                    }
                />
            </label>
        }
    });
    let modes = [
        (None, "as on the sheet"),
        (Some(RollHintDto::Advantage), "with advantage"),
        (Some(RollHintDto::Disadvantage), "with disadvantage"),
    ];
    let mode_options = modes.into_iter().enumerate().map(|(index, (value, text))| {
        view! {
            <option value=index.to_string() selected=move || mode.get() == value>
                {text}
            </option>
        }
    });
    view! {
        <form class="owed" data-testid="owed" on:submit=type_it>
            {titled.then(|| view! { <strong data-testid="owed-text">{text}</strong> })}
            {waits}
            <span class="owed-entry">
                {boxes.collect_view()}
                {is_attack
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                class="critical"
                                data-testid="owed-natural"
                                title="The die shows a 20: it hits and doubles the damage dice."
                                aria-pressed=move || natural.get().to_string()
                                on:click=move |_| natural.update(|natural| *natural = !*natural)
                            >
                                "Natural 20"
                            </button>
                        }
                    })}
                <button
                    type="submit"
                    data-testid="owed-enter"
                    disabled=move || state.with(|state| state.busy)
                >
                    "Enter"
                </button>
            </span>
            <span class="owed-entry">
                {adds
                    .then(|| {
                        view! {
                            <input
                                type="text"
                                class="extra"
                                data-testid="owed-extra"
                                aria-label="Extra dice"
                                title=if is_check {
                                    "Rolled on top, such as 1d4 that somebody gives"
                                } else {
                                    "Rolled on top, such as 2d8 radiant for a smite"
                                }
                                placeholder="+ extra dice"
                                prop:value=move || extra.get()
                                on:input=move |event| extra.set(event_target_value(&event))
                            />
                        }
                    })}
                {is_check
                    .then(|| {
                        view! {
                            <select
                                data-testid="owed-mode"
                                aria-label="Advantage"
                                on:change=move |event| {
                                    let index = event_target_value(&event).parse::<usize>().ok();
                                    let chosen = index.and_then(|index| modes.get(index));
                                    mode.set(chosen.and_then(|(mode, _)| *mode));
                                }
                            >
                                {mode_options.collect_view()}
                            </select>
                        }
                    })}
                <button
                    type="button"
                    data-testid="owed-roll"
                    disabled=move || state.with(|state| state.busy)
                    on:click=roll
                >
                    "Roll"
                </button>
            </span>
        </form>
    }
}

/// An effect for the DM: every roll, the verdicts and the result.
#[component]
fn DmCard(state: RwSignal<AppState>, id: EffectId) -> impl IntoView {
    let effect = effect_view(state, id);
    let choices = RwSignal::new(Choices::default());
    let targets = Memo::new(move |_| {
        effect.with(|effect| {
            let targets = effect.iter().flat_map(|effect| &effect.targets);
            targets.map(|target| target.id).collect::<Vec<_>>()
        })
    });
    let verdicts = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let attack = matches!(effect.step.check, EffectCheck::Attack { .. });
            let open = effects::as_rolled(effect);
            (attack && !open.is_empty()).then_some(open)
        })
    });
    let judge = move |_| {
        if let Some(verdicts) = verdicts.get_untracked() {
            execute_command(
                state,
                CommandDto::JudgeEffect {
                    effect: id,
                    verdicts,
                },
            );
        }
    };
    let aiming = RwSignal::new(false);
    let judges = Memo::new(move |_| {
        state.with(AppState::automatic_effects)
            && effect.with(|effect| effect.as_ref().is_some_and(effects::needs_judging))
    });
    view! {
        <article class="effect-card" data-testid="effect-card">
            <CardHead state effect />
            <ul class="effect-targets">
                <For
                    each=move || targets.get()
                    key=|id| *id
                    children=move |target| {
                        let target = Memo::new(move |_| {
                            effect.with(|effect| {
                                let mut targets = effect.as_ref()?.targets.iter();
                                targets.find(|known| known.id == target).cloned()
                            })
                        });
                        view! { <TargetLine state id effect target choices /> }
                    }
                />
            </ul>
            <OwedRolls state effect shown=Shown::Shared />
            <RollAll state effect />
            <Show when=move || judges.get()>
                <p class="warning" data-testid="effect-judges">
                    "The rules do not say what this does, so it waits for you."
                </p>
            </Show>
            {move || {
                verdicts
                    .get()
                    .map(|_| {
                        view! {
                            <div class="actions">
                                <button
                                    type="button"
                                    class="primary"
                                    data-testid="effect-judge"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=judge
                                >
                                    "Hits and misses as rolled"
                                </button>
                            </div>
                        }
                    })
            }}
            <Settle state effect choices />
            <CardActions state id label="Discard">
                <button
                    type="button"
                    data-testid="effect-aim"
                    aria-expanded=move || aiming.get().to_string()
                    on:click=move |_| aiming.update(|aiming| *aiming = !*aiming)
                >
                    "Targets..."
                </button>
            </CardActions>
            <Show when=move || aiming.get()>
                <Aim state effect open=aiming />
            </Show>
        </article>
    }
}

/// Changes whom an effect hits.
#[component]
fn Aim(
    state: RwSignal<AppState>,
    effect: Memo<Option<EffectViewDto>>,
    open: RwSignal<bool>,
) -> impl IntoView {
    let start = effect.with_untracked(|effect| {
        let targets = effect.iter().flat_map(|effect| &effect.targets);
        targets.map(|target| target.entity).collect::<Vec<_>>()
    });
    let targets = RwSignal::new(start);
    let repeats = Signal::derive(move || {
        effect.with(|effect| {
            effect
                .as_ref()
                .is_some_and(|effect| effects::repeats(&effect.step))
        })
    });
    let save = move |_| {
        let Some(id) = effect.with_untracked(|effect| effect.as_ref().map(|effect| effect.id))
        else {
            return;
        };
        let command = CommandDto::AimEffect {
            effect: id,
            targets: targets.get_untracked(),
        };
        execute_command_then(state, command, move || {
            let _ = open.try_set(false);
        });
    };
    view! {
        <div class="aim-form" data-testid="retarget-form">
            <TargetPicker state targets repeats />
            <button
                type="button"
                data-testid="retarget-save"
                disabled=move || state.with(|state| state.busy) || targets.with(Vec::is_empty)
                on:click=save
            >
                "Save"
            </button>
        </div>
    }
}

/// One target for the DM: its roll, whether that reaches it, and what it gets.
#[component]
fn TargetLine(
    state: RwSignal<AppState>,
    id: EffectId,
    effect: Memo<Option<EffectViewDto>>,
    target: Memo<Option<EffectTargetViewDto>>,
    choices: RwSignal<Choices>,
) -> impl IntoView {
    let words = Memo::new(move |_| {
        effect.with(|effect| match effect.as_ref()?.step.check {
            EffectCheck::None { .. } => None,
            EffectCheck::Attack { .. } => Some(["Hit", "Miss"]),
            EffectCheck::Save { .. } => Some(["Failed", "Saved"]),
        })
    });
    let rolled = move || {
        target.with(|target| match target.as_ref()?.roll? {
            RollViewDto::Rolled(roll) if roll.natural == Some(20) => {
                Some(format!("{} (natural 20)", roll.total))
            }
            RollViewDto::Rolled(roll) => Some(roll.total.to_string()),
            RollViewDto::Open | RollViewDto::Secret => None,
        })
    };
    let judge = move |landed: bool| {
        let Some(target) = target.with_untracked(|target| target.as_ref().map(|it| it.id)) else {
            return;
        };
        // A number that was chosen for the old verdict means nothing now.
        choices.update(|choices| choices.forget(target));
        let verdicts = vec![VerdictDto { target, landed }];
        execute_command(
            state,
            CommandDto::JudgeEffect {
                effect: id,
                verdicts,
            },
        );
    };
    let verdict = move || {
        words.get().map(|words| {
            let button = |word: &'static str, landed: bool| {
                let said = move || {
                    target.with(|target| target.as_ref().and_then(|it| it.landed) == Some(landed))
                };
                let suggested = move || {
                    target.with(|target| {
                        let target = target.as_ref();
                        target.is_some_and(|it| {
                            it.landed.is_none() && it.suggested == Some(landed)
                        })
                    })
                };
                view! {
                    <button
                        type="button"
                        class="verdict"
                        class:suggested=suggested
                        data-testid=if landed { "verdict-hit" } else { "verdict-miss" }
                        aria-pressed=move || said().to_string()
                        title=move || suggested().then_some("This is what the roll says")
                        disabled=move || state.with(|state| state.busy)
                        on:click=move |_| judge(landed)
                    >
                        {word}
                    </button>
                }
            };
            view! { <span class="verdicts">{button(words[0], true)}{button(words[1], false)}</span> }
        })
    };
    let result = Memo::new(move |_| {
        effect.with(|effect| {
            let step = &effect.as_ref()?.step;
            target.with(|target| {
                choices.with(|choices| effects::outcome(step, target.as_ref()?, choices))
            })
        })
    });
    let damage_types =
        Memo::new(move |_| target.with(|target| target.as_ref().map(effects::damage_by_type)));
    // One line of switches for each damage type, because a creature can resist
    // the fire of a burning sword and not the blade.
    let defences = move || {
        damage_types.get().map(|types| {
            types
                .into_iter()
                .map(|(kind, total)| view! { <Defences effect target choices kind total /> })
                .collect_view()
        })
    };
    let notes = Memo::new(move |_| {
        target.with(|target| {
            target
                .as_ref()
                .map(effects::defence_notes)
                .unwrap_or_default()
        })
    });
    let tires = move || {
        let levels = result.with(|result| result.as_ref().map(|result| result.exhaustion));
        levels.filter(|levels| *levels > 0).map(|levels| {
            view! { <span data-testid="target-exhaustion">{effects::exhaustion_text(levels)}</span> }
        })
    };
    let notes = move || {
        let notes = notes.get().into_iter();
        notes
            .map(|note| view! { <small data-testid="defence-note">{note}</small> })
            .collect_view()
    };
    let name = move || target.with(|target| target.as_ref().map(|it| it.name.clone()));
    let kinds = Memo::new(move |_| {
        effect.with(|effect| effect.as_ref().map(|effect| effects::kinds(&effect.step)))
    });
    let write = move |kind: AmountKind, total: i32| {
        if let Some(id) = target.with_untracked(|target| target.as_ref().map(|it| it.id)) {
            choices.update(|choices| choices.write(id, kind, total));
        }
    };
    let boxes = move || {
        let boxes = kinds.get().unwrap_or_default().into_iter().map(|kind| {
            let word = effects::kind_text(kind, None);
            let total = move || {
                result.with(|result| {
                    let result = result.as_ref();
                    result.map(|result| effects::part(result, kind).to_string())
                })
            };
            view! {
                <label class="takes">
                    <input
                        type="number"
                        min="0"
                        data-testid=if kind == AmountKind::Damage {
                            "target-damage"
                        } else {
                            "target-relief"
                        }
                        aria-label=move || format!("{}, {word}", name().unwrap_or_default())
                        prop:value=move || total().unwrap_or_default()
                        on:change=move |event| {
                            if let Ok(total) = commands::parse_amount(&event_target_value(&event)) {
                                write(kind, total);
                            }
                        }
                    />
                    <span>{word}</span>
                </label>
            }
        });
        boxes.collect_view()
    };
    let entry = target.with_untracked(|target| target.as_ref().map(|it| it.id));
    view! {
        <li class="effect-target" data-testid="effect-target">
            <strong data-testid="effect-target-name">{name}</strong>
            {move || {
                rolled().map(|text| view! { <span data-testid="effect-target-roll">{text}</span> })
            }}
            {entry.map(|entry| view! { <OwedRolls state effect shown=Shown::Of(entry) /> })}
            {verdict}
            {boxes}
            {tires}
            {defences}
            {notes}
        </li>
    }
}

/// The damage of one type that a target was dealt, and what its creature has
/// against it.
#[component]
fn Defences(
    effect: Memo<Option<EffectViewDto>>,
    target: Memo<Option<EffectTargetViewDto>>,
    choices: RwSignal<Choices>,
    kind: Option<DamageType>,
    total: i32,
) -> impl IntoView {
    let word = effects::kind_text(AmountKind::Damage, kind);
    let current = Memo::new(move |_| {
        target.with(|target| {
            let target = target.as_ref()?;
            Some(choices.with(|choices| choices.defences(target, kind)))
        })
    });
    let buttons = Defence::EVERY.map(|defence| {
        let has =
            move || current.with(|known| known.as_ref().is_some_and(|it| it.contains(&defence)));
        let press = move |_| {
            effect.with_untracked(|effect| {
                let targets = effect.as_ref().map(|effect| &effect.targets[..]);
                target.with_untracked(|target| {
                    let Some(target) = target else {
                        return;
                    };
                    choices.update(|choices| {
                        choices.toggle(target, kind, defence, targets.unwrap_or_default());
                    });
                });
            });
        };
        let label = effects::defence_label(defence);
        view! {
            <button
                type="button"
                data-testid=format!("defence-{}", label.to_ascii_lowercase())
                aria-label=format!("{label}, {word}")
                aria-pressed=move || has().to_string()
                on:click=press
            >
                {label}
            </button>
        }
    });
    view! {
        <span class="defences" data-testid="defences">
            <span data-testid="target-rolled">{format!("{total} {word}")}</span>
            {buttons.collect_view()}
        </span>
    }
}

/// Who goes on to the further step, and the button that applies this one.
#[component]
fn Settle(
    state: RwSignal<AppState>,
    effect: Memo<Option<EffectViewDto>>,
    choices: RwSignal<Choices>,
) -> impl IntoView {
    // Whoever the DM ticked or unticked, against what the rolls say.
    let turned = RwSignal::new(BTreeMap::<EntityId, bool>::new());
    // The entries are new with every step, and so is the question who goes on.
    let first =
        Memo::new(move |_| effect.with(|effect| Some(effect.as_ref()?.targets.first()?.id)));
    Effect::new(move |before: Option<Option<EffectTargetId>>| {
        let now = first.get();
        if before.is_some_and(|before| before != now) {
            turned.set(BTreeMap::new());
        }
        now
    });
    let next = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let step = effect.further.first().map(effects::step_text)?;
            let rows = effects::creatures(effect).into_iter().map(|(id, name)| {
                let chosen = turned.with(|turned| turned.get(&id).copied());
                (
                    id,
                    name,
                    chosen.unwrap_or_else(|| effects::goes_on(effect, id)),
                )
            });
            Some((step, rows.collect::<Vec<_>>()))
        })
    });
    let open = Memo::new(move |_| {
        effect.with(|effect| {
            let effect = effect.as_ref()?;
            let count = choices.with(|choices| effects::undecided(effect, choices));
            Some(count).filter(|count| *count > 0)
        })
    });
    let apply = move |_| {
        let going = next
            .get_untracked()
            .map(|(_, rows)| rows)
            .unwrap_or_default();
        let going = going.into_iter().filter(|(_, _, goes)| *goes);
        let going = going.map(|(id, _, _)| id).collect();
        let command = effect.with_untracked(|effect| {
            let effect = effect.as_ref()?;
            Some(choices.with_untracked(|choices| effects::settle(effect, choices, going)))
        });
        if let Some(command) = command {
            execute_command(state, command);
        }
    };
    view! {
        {move || {
            next.get()
                .map(|(step, rows)| {
                    let rows = rows
                        .into_iter()
                        .map(|(id, name, goes)| {
                            view! {
                                <label class="check">
                                    <input
                                        type="checkbox"
                                        data-testid="goes-on"
                                        prop:checked=goes
                                        on:change=move |event| {
                                            let goes = event_target_checked(&event);
                                            turned.update(|turned| {
                                                turned.insert(id, goes);
                                            });
                                        }
                                    />
                                    <span>{name}</span>
                                </label>
                            }
                        })
                        .collect_view();
                    view! {
                        <fieldset class="targets" data-testid="effect-next">
                            <legend>{format!("Then {step}, for")}</legend>
                            {rows}
                        </fieldset>
                    }
                })
        }}
        {move || {
            open.get()
                .map(|count| {
                    let text = if count == 1 {
                        "One target is still open and gets nothing.".to_owned()
                    } else {
                        format!("{count} targets are still open and get nothing.")
                    };
                    view! { <p class="problems" data-testid="effect-open">{text}</p> }
                })
        }}
        <div class="actions">
            <button
                type="button"
                class:primary=move || open.get().is_none()
                data-testid="effect-apply"
                disabled=move || state.with(|state| state.busy)
                on:click=apply
            >
                {move || if open.get().is_some() { "Apply anyway" } else { "Apply" }}
            </button>
        </div>
    }
}
