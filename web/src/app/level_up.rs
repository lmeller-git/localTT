//! Adding a level to a character.
//!
//! The server works out what a level brings each time a choice changes, so
//! what is shown is what the command will do. Everything has a usual answer;
//! what needs one from the player is listed as missing until it has one.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::{
    Abilities,
    ClassLevel,
    EntityId,
    Skill,
    SkillProficiency,
    SpellcastingBlock,
};
use localtt_protocol::{
    ContentKindDto,
    KeptNumberDto,
    LevelUpDto,
    LevelUpPlanDto,
    StatblockViewDto,
    endpoint,
};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::run_task,
    level_choices::{Choices, PickField},
    links::CLASS_NOTE,
    rolling,
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    combat,
    commands::roll_command,
    editing::HIT_DICE,
    http,
    level_up::{
        LevelUpDraft,
        change_lines,
        class_step,
        hit_point_text,
        hit_point_total,
        kept_text,
        level_up_command,
        missing_text,
        requirement_text,
    },
};

/// What the server says about one set of choices for one version of the sheet.
#[derive(Clone, Debug, PartialEq)]
struct Planned {
    choices: LevelUpDto,
    rev: u64,
    plan: LevelUpPlanDto,
}

/// What the character has before the level.
#[derive(Clone, Copy)]
pub(super) struct Before {
    pub(super) scores: Memo<Abilities>,
    pub(super) skills: Memo<BTreeMap<Skill, SkillProficiency>>,
    pub(super) spells: Memo<Vec<SpellcastingBlock>>,
    /// Whether all spells belong to one class, whatever their block is called.
    pub(super) single_class: Memo<bool>,
}

impl Before {
    fn on_sheet(state: RwSignal<AppState>, entity_id: EntityId) -> Self {
        fn part<T>(
            state: RwSignal<AppState>,
            entity_id: EntityId,
            read: fn(&StatblockViewDto) -> Option<T>,
        ) -> Memo<Option<T>>
        where
            T: PartialEq + Send + Sync + 'static,
        {
            Memo::new(move |_| state.with(|state| state.statblock(entity_id).and_then(read)))
        }
        let scores = part(state, entity_id, |stats| stats.abilities);
        let trained = part(state, entity_id, |stats| {
            stats.proficiencies.as_ref()?.skills.clone()
        });
        let spells = part(state, entity_id, |stats| stats.spellcasting.clone());
        let lines = part(state, entity_id, |stats| {
            stats.levels.as_ref().map(Vec::len)
        });
        Self {
            scores: Memo::new(move |_| scores.get().unwrap_or_else(|| Abilities::all(0))),
            skills: Memo::new(move |_| trained.get().unwrap_or_default()),
            spells: Memo::new(move |_| spells.get().unwrap_or_default()),
            single_class: Memo::new(move |_| lines.get().is_none_or(|lines| lines < 2)),
        }
    }
}

/// The choices of the player and the plan that belongs to them.
#[derive(Clone, Copy)]
pub(super) struct Level {
    pub(super) state: RwSignal<AppState>,
    pub(super) sheet: Before,
    pub(super) draft: RwSignal<LevelUpDraft>,
    pub(super) plan: Memo<Option<LevelUpPlanDto>>,
}

impl Level {
    /// Follows one part of the plan, so a form is not rebuilt by the others.
    pub(super) fn part<T>(self, read: fn(&LevelUpPlanDto) -> T) -> Memo<Option<T>>
    where
        T: PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| self.plan.with(|plan| plan.as_ref().map(read)))
    }
}

/// The form above a sheet that adds one level to it.
#[component]
pub(super) fn LevelUpForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    open: RwSignal<bool>,
) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state
            .with(|state| {
                let stats = state.statblock(entity_id)?;
                stats.levels.clone()
            })
            .unwrap_or_default()
    });
    let draft = RwSignal::new(lines.with_untracked(|lines| LevelUpDraft::new(lines)));
    let rev = Memo::new(move |_| state.with(|state| state.entity(entity_id).map(|view| view.rev)));
    let planned = plan_as_chosen(state, entity_id, draft, rev);
    let plan = Memo::new(move |_| planned.with(|planned| planned.as_ref().map(|p| p.plan.clone())));
    let level = Level {
        state,
        sheet: Before::on_sheet(state, entity_id),
        draft,
        plan,
    };
    // The answer to an earlier choice stays visible but cannot be accepted.
    let ready = Memo::new(move |_| {
        planned.with(|planned| {
            planned.as_ref().is_some_and(|planned| {
                Some(planned.rev) == rev.get()
                    && draft.with(LevelUpDraft::choices).as_ref() == Some(&planned.choices)
            })
        })
    });
    let add = move |_| {
        let Some(planned) = planned.get_untracked().filter(|_| ready.get_untracked()) else {
            return;
        };
        let command = level_up_command(entity_id, planned.choices, planned.rev);
        run_task(state, move |sender| async move {
            sender.send(&command).await?;
            // The sheet can be closed by now.
            let _ = open.try_set(false);
            Ok(())
        });
    };
    let title = move || {
        plan.with(|plan| {
            plan.as_ref().map_or_else(
                || "Level up".to_owned(),
                |plan| format!("Level up: {} {}", plan.class, plan.class_level),
            )
        })
    };
    let total = level.part(|plan| plan.total_level);
    view! {
        <section class="sheet-edit level-up steps" data-testid="level-up">
            <h3 data-testid="level-up-title">{title}</h3>
            <ClassStep level lines />
            <Show when=move || plan.with(Option::is_some)>
                <HitPointStep level entity_id />
                <Choices level />
                <Changes level />
                <KeptNumbers level />
                <MissingChoices level />
            </Show>
            <div class="actions">
                <button
                    type="button"
                    class="primary"
                    data-testid="level-up-add"
                    disabled=move || !ready.get() || state.with(|state| state.busy)
                    on:click=add
                >
                    {move || {
                        total
                            .get()
                            .map_or_else(|| "Add level".to_owned(), |total| format!("Add level {total}"))
                    }}
                </button>
                <button type="button" data-testid="level-up-cancel" on:click=move |_| open.set(false)>
                    "Cancel"
                </button>
            </div>
        </section>
    }
}

/// Asks the server what the level brings, for every change of the choices or
/// of the sheet.
fn plan_as_chosen(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    draft: RwSignal<LevelUpDraft>,
    rev: Memo<Option<u64>>,
) -> RwSignal<Option<Planned>> {
    let planned = RwSignal::new(None::<Planned>);
    let choices = Memo::new(move |_| draft.with(LevelUpDraft::choices));
    Effect::new(move |_| {
        let (Some(choices_now), Some(rev_now)) = (choices.get(), rev.get()) else {
            planned.set(None);
            return;
        };
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        spawn_local(async move {
            let path = endpoint::EntityLevelUp::path(entity_id);
            let answer = http::post::<endpoint::EntityLevelUp>(&path, &token, &choices_now).await;
            let current = choices.try_get_untracked() == Some(Some(choices_now.clone()))
                && rev.try_get_untracked() == Some(Some(rev_now));
            if !current || !active(state, &token) {
                return;
            }
            match answer {
                Ok(plan) => {
                    let _ = planned.try_set(Some(Planned {
                        choices: choices_now,
                        rev: rev_now,
                        plan,
                    }));
                }
                Err(error) => handle_error(state, &token, &error),
            }
        });
    });
    planned
}

/// Which class gets the level.
#[component]
fn ClassStep(level: Level, lines: Memo<Vec<ClassLevel>>) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let chosen = Memo::new(move |_| draft.with(|draft| draft.line));
    let known = Memo::new(move |_| lines.with(|lines| !lines.is_empty()));
    let requirements = level.part(|plan| plan.requirements.clone());
    let unmet = move || requirements.with(|all| all.iter().flatten().any(|needed| !needed.met));
    let own = move || {
        lines
            .get()
            .into_iter()
            .map(|line| {
                let id = line.id;
                view! {
                    <button
                        type="button"
                        data-testid="level-up-line"
                        aria-pressed=move || (chosen.get() == Some(id)).to_string()
                        on:click=move |_| draft.set(LevelUpDraft::level_in(Some(id)))
                    >
                        {class_step(&line)}
                    </button>
                }
            })
            .collect_view()
    };
    view! {
        <Show when=move || known.get()>
            <div class="choices wrap" role="group" aria-label="Class">
                {own}
                <button
                    type="button"
                    data-testid="level-up-new-class"
                    aria-pressed=move || chosen.get().is_none().to_string()
                    on:click=move |_| draft.set(LevelUpDraft::level_in(None))
                >
                    "Another class"
                </button>
            </div>
        </Show>
        <Show when=move || chosen.get().is_none()>
            <div class="field-row">
                <PickField state draft label="New class" kind=ContentKindDto::Class testid="level-up-class" note=CLASS_NOTE read=|d| &d.class pick=|d| &mut d.class changed=LevelUpDraft::class_changed />
                <HitDieField level />
            </div>
            <div data-testid="level-up-requirements">
                <Show when=move || requirements.with(|all| all.iter().flatten().next().is_some())>
                    <p class="muted">"Combining classes asks for these scores:"</p>
                    <ul>
                        {move || {
                            requirements
                                .get()
                                .unwrap_or_default()
                                .iter()
                                .map(|needed| {
                                    view! {
                                        <li class:unmet=!needed.met data-testid="requirement" data-met=needed.met.to_string()>
                                            {requirement_text(needed)}
                                        </li>
                                    }
                                })
                                .collect_view()
                        }}
                    </ul>
                </Show>
                <Show when=unmet>
                    <p class="muted">"Your table decides. You can take the level anyway."</p>
                </Show>
            </div>
        </Show>
    }
}

/// The hit die of a class that nothing is known about.
#[component]
pub(super) fn HitDieField(level: Level) -> impl IntoView {
    let Level { draft, .. } = level;
    let own = Memo::new(move |_| draft.with(|draft| draft.hit_die));
    let die = level.part(|plan| plan.hit_points.die);
    let needed = Memo::new(move |_| own.get().is_some() || die.get() == Some(None));
    let dice = HIT_DICE
        .map(|sides| view! { <option value=sides.to_string()>{format!("d{sides}")}</option> })
        .collect_view();
    view! {
        <Show when=move || needed.get()>
            <label>
                <span>"Hit die"</span>
                <select
                    data-testid="level-up-hit-die"
                    prop:value=move || own.get().map(|sides| sides.to_string()).unwrap_or_default()
                    on:change=move |event| {
                        draft.update(|draft| {
                            draft.hit_die = event_target_value(&event).parse().ok();
                            draft.roll = None;
                        });
                    }
                >
                    <option value="">"not set"</option>
                    {dice.clone()}
                </select>
            </label>
        </Show>
    }
}

/// The hit points: the average, or a roll.
#[component]
fn HitPointStep(level: Level, entity_id: EntityId) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let gain = level.part(|plan| plan.hit_points);
    let die = Memo::new(move |_| gain.get().and_then(|gain| gain.die));
    let rolled = Memo::new(move |_| draft.with(|draft| draft.roll));
    let roll = move |_| {
        let Some(sides) = die.get_untracked() else {
            return;
        };
        let audience = state.with_untracked(rolling::audience);
        let command = match roll_command(&format!("1d{sides}"), Some(entity_id), audience) {
            Ok(command) => command,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        run_task(state, move |sender| async move {
            let applied = sender.send(&command).await?;
            rolling::show(state, "Hit points".to_owned(), &applied.feed);
            if let Some(roll) = combat::first_roll(&applied.feed) {
                let shown = roll.result.total.to_string();
                let _ = draft.try_update(|draft| draft.read_roll(&shown, Some(sides)));
            }
            Ok(())
        });
    };
    view! {
        <div class="level-step" data-testid="level-up-hp">
            <h4>"Hit points"</h4>
            <p>
                <strong data-testid="level-up-hp-total">
                    {move || gain.get().map(|gain| hit_point_total(&gain))}
                </strong>
                " "
                <span class="muted" data-testid="level-up-hp-parts">
                    {move || gain.get().map(|gain| hit_point_text(&gain))}
                </span>
            </p>
            <div class="field-row">
                <label class="narrow">
                    <span>"The die shows"</span>
                    <input
                        type="number"
                        min="1"
                        max=move || die.get().unwrap_or(20).to_string()
                        data-testid="level-up-roll-value"
                        placeholder=move || {
                            gain.get().and_then(|gain| gain.average).map(|average| average.to_string())
                        }
                        prop:value=move || rolled.get().map(|roll| roll.to_string()).unwrap_or_default()
                        on:change=move |event| {
                            draft
                                .update(|draft| {
                                    draft.read_roll(&event_target_value(&event), die.get_untracked());
                                });
                        }
                    />
                </label>
                <Show when=move || die.get().is_some()>
                    <button
                        type="button"
                        data-testid="level-up-roll"
                        disabled=move || state.with(|state| state.busy)
                        on:click=roll
                    >
                        {move || format!("Roll a d{}", die.get().unwrap_or_default())}
                    </button>
                </Show>
                <Show when=move || rolled.get().is_some()>
                    <button
                        type="button"
                        data-testid="level-up-average"
                        on:click=move |_| draft.update(|draft| draft.roll = None)
                    >
                        "Use the average"
                    </button>
                </Show>
            </div>
        </div>
    }
}

/// What follows from the level without a choice.
#[component]
fn Changes(level: Level) -> impl IntoView {
    let lines = Memo::new(move |_| {
        level
            .plan
            .with(|plan| plan.as_ref().map(change_lines))
            .unwrap_or_default()
    });
    let count = move || lines.with(|(_, rest)| rest.len());
    view! {
        <div class="level-step" data-testid="level-up-changes">
            <h4>"What changes by itself"</h4>
            <ul>
                {move || {
                    lines.with(|(main, _)| {
                        main.iter()
                            .map(|line| view! { <li data-testid="level-up-change">{line.clone()}</li> })
                            .collect_view()
                    })
                }}
            </ul>
            <Show when=move || count().gt(&0)>
                <details>
                    <summary>{move || format!("Other numbers that follow ({})", count())}</summary>
                    <ul>
                        {move || {
                            lines.with(|(_, rest)| {
                                rest.iter().map(|line| view! { <li>{line.clone()}</li> }).collect_view()
                            })
                        }}
                    </ul>
                </details>
            </Show>
        </div>
    }
}

/// Numbers written by hand that the level would change.
#[component]
fn KeptNumbers(level: Level) -> impl IntoView {
    let Level { draft, .. } = level;
    // A released number leaves the plan, but its box must stay to be unticked.
    let kept = RwSignal::new(Vec::<KeptNumberDto>::new());
    Effect::new(move |_| {
        let now = level
            .plan
            .with(|plan| plan.as_ref().map(|plan| plan.kept.clone()))
            .unwrap_or_default();
        kept.update(|kept| {
            draft.with_untracked(|draft| kept.retain(|old| draft.release.contains(&old.stat)));
            for number in now {
                if !kept.iter().any(|old| old.stat == number.stat) {
                    kept.push(number);
                }
            }
            kept.sort_by(|left, right| left.stat.cmp(&right.stat));
        });
    });
    view! {
        <Show when=move || kept.with(|kept| !kept.is_empty())>
            <div class="level-step" data-testid="level-up-kept">
                <h4>"You wrote these numbers yourself"</h4>
                <For
                    each=move || kept.get()
                    key=|number| (number.stat.clone(), number.calculated)
                    children=move |number| {
                        let text = kept_text(&number);
                        let stat = number.stat;
                        let shown = stat.clone();
                        view! {
                            <label class="check">
                                <input
                                    type="checkbox"
                                    data-testid="level-up-release"
                                    prop:checked=move || {
                                        draft.with(|draft| draft.release.contains(&shown))
                                    }
                                    on:change=move |event| {
                                        let on = event_target_checked(&event);
                                        draft
                                            .update(|draft| {
                                                if on {
                                                    draft.release.insert(stat.clone());
                                                } else {
                                                    draft.release.remove(&stat);
                                                }
                                            });
                                    }
                                />
                                <span>{text}</span>
                            </label>
                        }
                    }
                />
            </div>
        </Show>
    }
}

/// The choices that are still open.
#[component]
fn MissingChoices(level: Level) -> impl IntoView {
    let missing = level.part(|plan| plan.missing.clone());
    view! {
        <Show
            when=move || missing.with(|missing| missing.iter().flatten().next().is_some())
            fallback=|| view! { <p data-testid="level-up-complete">"Nothing is missing."</p> }
        >
            <div class="warnings" data-testid="level-up-missing">
                <strong>"Still missing"</strong>
                <ul>
                    {move || {
                        missing
                            .get()
                            .unwrap_or_default()
                            .iter()
                            .map(|missing| view! { <li>{missing_text(missing)}</li> })
                            .collect_view()
                    }}
                </ul>
                <p>"You can add the level now and write these on the sheet later."</p>
            </div>
        </Show>
    }
}
