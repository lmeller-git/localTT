//! Updating a character from a PDF.
//!
//! The server compares the two and says what comes from the PDF and what both
//! sides changed. The form asks about the latter only.

use std::{collections::BTreeSet, sync::Arc};

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::{MergePlanDto, PartDto, endpoint};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::run_task,
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    http,
    merge::{PendingUpdate, Side, answer_lines, changes, difference, title},
};

/// What the server says about an update of one version of the sheet.
#[derive(Clone, Debug, PartialEq)]
struct Planned {
    everything: bool,
    plan: MergePlanDto,
}

/// The form above a sheet that a PDF can update, until it is decided.
#[component]
pub(super) fn UpdateForm(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let pending = Memo::new(move |_| state.with(|state| state.updates.get(&entity_id).cloned()));
    move || {
        pending
            .get()
            .map(|pending| view! { <Update state entity_id pending /> })
    }
}

#[component]
fn Update(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    pending: Arc<PendingUpdate>,
) -> impl IntoView {
    let everything = RwSignal::new(false);
    let answers = RwSignal::new(BTreeSet::<PartDto>::new());
    let rev = Memo::new(move |_| state.with(|state| state.entity(entity_id).map(|view| view.rev)));
    let planned = plan_update(state, entity_id, Arc::clone(&pending), everything, rev);
    let plan = Memo::new(move |_| planned.with(|planned| planned.as_ref().map(|p| p.plan.clone())));
    // A plan for another version stays visible but cannot be accepted.
    let ready = Memo::new(move |_| {
        planned.with(|planned| {
            planned.as_ref().is_some_and(|planned| {
                Some(planned.plan.rev) == rev.get()
                    && planned.everything == everything.get()
                    && answers.with(|answers| changes(&planned.plan, answers))
            })
        })
    });
    let done = move || {
        state.update(|state| {
            state.updates.remove(&entity_id);
        });
    };
    let newer = pending.newer;
    let guessing = !pending.has_shared();
    let update = move |_| {
        let Some(planned) = planned.get_untracked().filter(|_| ready.get_untracked()) else {
            return;
        };
        let request = answers.with_untracked(|answers| {
            pending.confirmed(&planned.plan, planned.everything, answers)
        });
        run_task(state, move |sender| async move {
            sender.update_character(entity_id, &request).await?;
            done();
            Ok(())
        });
    };
    let way = move |all: bool, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (everything.get() == all).to_string()
                on:click=move |_| everything.set(all)
            >
                {label}
            </button>
        }
    };
    view! {
        <section class="sheet-edit level-up steps" data-testid="update">
            <h3>"Update from the PDF"</h3>
            {newer
                .then(|| {
                    view! {
                        <p class="unmet" data-testid="update-newer">
                            "A newer version of localtt made this PDF. What this version does not \
                             know cannot be taken from it."
                        </p>
                    }
                })}
            <div class="choices wrap" role="group" aria-label="What to take from the PDF">
                {way(false, "What changed in the PDF", "update-changes")}
                {way(true, "Everything from the PDF", "update-everything")}
            </div>
            <p class="muted">
                {move || {
                    if everything.get() {
                        "Wherever the two differ, the PDF wins, and what only the campaign has goes \
                         away."
                    } else if guessing {
                        "What the campaign and the PDF last had in common is not known, so every \
                         difference is a question."
                    } else {
                        "What changed in the campaign only stays as it is."
                    }
                }}
            </p>
            <Questions plan answers />
            <Taken plan />
            <Show when=move || {
                plan.with(|plan| {
                    plan.as_ref()
                        .is_some_and(|plan| plan.taken.is_empty() && plan.questions.is_empty())
                })
            }>
                <p data-testid="update-nothing">"The PDF brings nothing new."</p>
            </Show>
            <p class="muted">
                "Hit points, spent slots and conditions stay as they are in the campaign. The sheet \
                 as it is now is kept as a PDF among its files."
            </p>
            <div class="actions">
                <button
                    type="button"
                    class="primary"
                    data-testid="update-confirm"
                    disabled=move || !ready.get() || state.with(|state| state.busy)
                    on:click=update
                >
                    "Update the character"
                </button>
                <button type="button" data-testid="update-cancel" on:click=move |_| done()>
                    "Cancel"
                </button>
            </div>
        </section>
    }
}

/// Asks the server what the update brings, again for every change of the sheet.
fn plan_update(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    pending: Arc<PendingUpdate>,
    everything: RwSignal<bool>,
    rev: Memo<Option<u64>>,
) -> RwSignal<Option<Planned>> {
    let planned = RwSignal::new(None::<Planned>);
    Effect::new(move |_| {
        let (all, rev_now) = (everything.get(), rev.get());
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        let request = pending.draft(all);
        spawn_local(async move {
            let path = endpoint::EntityUpdatePlan::path(entity_id);
            let answer = http::post::<endpoint::EntityUpdatePlan>(&path, &token, &request).await;
            let current = everything.try_get_untracked() == Some(all)
                && rev.try_get_untracked() == Some(rev_now);
            if !current || !active(state, &token) {
                return;
            }
            match answer {
                Ok(plan) => {
                    let _ = planned.try_set(Some(Planned {
                        everything: all,
                        plan,
                    }));
                }
                Err(error) => handle_error(state, &token, &error),
            }
        });
    });
    planned
}

/// What both sides changed, with a side to pick for each.
#[component]
fn Questions(
    plan: Memo<Option<MergePlanDto>>,
    answers: RwSignal<BTreeSet<PartDto>>,
) -> impl IntoView {
    let questions = move || {
        plan.with(|plan| {
            let plan = plan.as_ref().filter(|plan| !plan.questions.is_empty())?;
            let list = plan
                .questions
                .iter()
                .map(|part| view! { <Question plan=plan.clone() part=part.clone() answers /> })
                .collect_view();
            Some(view! {
                <h4>"Which side counts?"</h4>
                <p class="muted">"What you do not pick stays as it is in the campaign."</p>
                <ul class="update-questions">{list}</ul>
            })
        })
    };
    view! { <div class="update-part">{questions}</div> }
}

#[component]
fn Question(
    plan: MergePlanDto,
    part: PartDto,
    answers: RwSignal<BTreeSet<PartDto>>,
) -> impl IntoView {
    let title = title(&plan, &part);
    let from_file = Memo::new({
        let part = part.clone();
        move |_| answers.with(|answers| answers.contains(&part))
    });
    let side = |side: Side, label: &'static str, testid: &'static str| {
        let lines = answer_lines(&plan, &part, side)
            .into_iter()
            .map(|line| view! { <span class="update-line">{line}</span> })
            .collect_view();
        let part = part.clone();
        let file = side == Side::File;
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (from_file.get() == file).to_string()
                on:click=move |_| {
                    answers
                        .update(|answers| {
                            if file {
                                answers.insert(part.clone());
                            } else {
                                answers.remove(&part);
                            }
                        });
                }
            >
                <strong>{label}</strong>
                {lines}
            </button>
        }
    };
    let campaign = side(Side::Campaign, "Campaign", "update-campaign");
    let file = side(Side::File, "PDF", "update-file");
    view! {
        <li data-testid="update-question">
            <h5>{title.clone()}</h5>
            <div class="choices" role="group" aria-label=title>
                {campaign}
                {file}
            </div>
        </li>
    }
}

/// What comes from the PDF without a question.
#[component]
fn Taken(plan: Memo<Option<MergePlanDto>>) -> impl IntoView {
    let taken = move || {
        plan.with(|plan| {
            let plan = plan.as_ref().filter(|plan| !plan.taken.is_empty())?;
            let list = plan
                .taken
                .iter()
                .map(|part| {
                    let line = difference(plan, part).taken();
                    view! { <li data-testid="update-taken">{line}</li> }
                })
                .collect_view();
            Some(view! {
                <h4>"Comes from the PDF"</h4>
                <ul>{list}</ul>
            })
        })
    };
    view! { <div class="update-part">{taken}</div> }
}
