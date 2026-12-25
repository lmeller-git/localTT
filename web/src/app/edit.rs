//! Edit forms for open documents, and deletion.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::{EntityId, HandoutContent, SkillProficiency};
use localtt_protocol::{CommandDto, EntityViewBodyDto, EntityViewDto};

use super::{
    api::{delete_entities, execute_command, run_task},
    create::DraftField,
    state::AppState,
};
use crate::{
    editing::{self, ABILITIES, PageDraft, SKILLS, SheetDraft},
    format,
};

/// Unsaved pages of the session.
///
/// A half-written note survives opening another document, so looking up a
/// stat block never costs the text.
#[derive(Clone, Copy)]
pub(super) struct PageDrafts(RwSignal<BTreeMap<EntityId, PageDraft>>);

impl PageDrafts {
    /// Makes an empty set available to every document below the caller.
    pub(super) fn provide() {
        provide_context(Self(RwSignal::new(BTreeMap::new())));
    }

    /// Whether the document has unsaved text.
    pub(super) fn holds(id: EntityId) -> bool {
        use_context::<Self>()
            .is_some_and(|drafts| drafts.0.with_untracked(|drafts| drafts.contains_key(&id)))
    }
}

/// Sends the commands of a form and closes it once all are accepted.
fn save(
    state: RwSignal<AppState>,
    commands: Result<Vec<CommandDto>, String>,
    on_saved: impl FnOnce() + 'static,
) {
    match commands {
        Ok(commands) => run_task(state, move |sender| async move {
            for command in &commands {
                sender.send(command).await?;
            }
            on_saved();
            Ok(())
        }),
        Err(message) => state.update(|state| state.fail(message)),
    }
}

/// The edit form that fits the document.
#[component]
pub(super) fn EditForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
) -> impl IntoView {
    let view = state.with_untracked(|state| state.entity(entity_id).cloned())?;
    if let Some(EntityViewBodyDto::Statblock(stats)) = &view.body {
        let original = SheetDraft::new(&format::entity_name(&view), stats);
        return Some(view! { <SheetForm state entity_id editing original /> }.into_any());
    }
    let stored = stored_page(&view)?;
    Some(view! { <PageForm state entity_id editing stored /> }.into_any())
}

/// The page as the server last sent it.
fn stored_page(view: &EntityViewDto) -> Option<PageDraft> {
    let text = match view.body.as_ref()? {
        EntityViewBodyDto::Note(note) => Some(note.text.clone()),
        EntityViewBodyDto::Handout(handout) => match &handout.content {
            HandoutContent::Text { text } => Some(text.clone()),
            HandoutContent::Item { .. } => None,
        },
        EntityViewBodyDto::Statblock(_) => return None,
    };
    Some(PageDraft {
        name: format::entity_name(view),
        text,
        rev: view.rev,
    })
}

#[component]
fn PageForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
    stored: PageDraft,
) -> impl IntoView {
    let drafts = expect_context::<PageDrafts>().0;
    let has_text = stored.text.is_some();
    let draft = RwSignal::new(
        drafts
            .with_untracked(|drafts| drafts.get(&entity_id).cloned())
            .unwrap_or(stored),
    );
    Effect::new(move |_| {
        let draft = draft.get();
        drafts.update(|drafts| {
            drafts.insert(entity_id, draft);
        });
    });
    let close = move || {
        editing.set(false);
        drafts.update(|drafts| {
            drafts.remove(&entity_id);
        });
    };
    let overtaken = move || {
        let known = state.with(|state| state.entity(entity_id).map(|entity| entity.rev));
        known.is_some_and(|rev| rev > draft.with(|draft| draft.rev))
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some(current) =
            state.with_untracked(|state| state.entity(entity_id).and_then(stored_page))
        else {
            return;
        };
        let commands = draft
            .get_untracked()
            .commands(&current, entity_id, current.rev);
        save(state, commands, close);
    };
    view! {
        <form class="command-form edit-form" data-testid="page-edit-form" on:submit=submit>
            {move || {
                overtaken()
                    .then(|| {
                        view! {
                            <p class="warning" role="status" data-testid="edit-overtaken">
                                "This page changed since you started. Saving replaces the newer version."
                            </p>
                        }
                    })
            }}
            <DraftField draft label="Title" testid="edit-name" read=|d| &d.name write=|d| &mut d.name />
            {has_text
                .then(|| {
                    view! {
                        <label>
                            <span>"Text"</span>
                            <textarea
                                name="edit_text"
                                class="written"
                                data-testid="edit-text"
                                rows="14"
                                prop:value=move || {
                                    draft.with(|draft| draft.text.clone().unwrap_or_default())
                                }
                                on:input=move |event| {
                                    draft
                                        .update(|draft| draft.text = Some(event_target_value(&event)));
                                }
                            ></textarea>
                        </label>
                    }
                })}
            <FormButtons state on_cancel=Callback::new(move |()| close()) />
        </form>
    }
}

#[component]
fn FormButtons(state: RwSignal<AppState>, on_cancel: Callback<()>) -> impl IntoView {
    view! {
        <div class="actions">
            <button
                type="submit"
                class="primary"
                data-testid="edit-save"
                disabled=move || state.with(|state| state.busy)
            >
                "Save changes"
            </button>
            <button type="button" data-testid="edit-cancel" on:click=move |_| on_cancel.run(())>
                "Discard"
            </button>
        </div>
    }
}

#[component]
fn SheetForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
    original: SheetDraft,
) -> impl IntoView {
    let draft = RwSignal::new(original.clone());
    let original = StoredValue::new(original);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let commands =
            original.with_value(|original| draft.get_untracked().commands(original, entity_id));
        save(state, commands, move || editing.set(false));
    };
    let ability_fields = ABILITIES
        .into_iter()
        .enumerate()
        .map(|(index, (_, label))| {
            view! {
                <label>
                    <span>{label}</span>
                    <input
                        type="number"
                        data-testid=format!("edit-{}", label.to_lowercase())
                        prop:value=move || draft.with(|draft| draft.abilities[index].clone())
                        on:input=move |event| {
                            draft
                                .update(|draft| {
                                    draft.abilities[index] = event_target_value(&event);
                                });
                        }
                    />
                </label>
            }
        })
        .collect_view();
    let level_fields = original.with_value(|original| {
        original
            .levels
            .iter()
            .enumerate()
            .map(|(index, line)| {
                view! {
                    <label>
                        <span>{format!("{} level", format::ref_text(&line.stored.class))}</span>
                        <input
                            type="number"
                            data-testid="edit-level"
                            prop:value=move || draft.with(|draft| draft.levels[index].level.clone())
                            on:input=move |event| {
                                draft
                                    .update(|draft| {
                                        draft.levels[index].level = event_target_value(&event);
                                    });
                            }
                        />
                    </label>
                }
            })
            .collect_view()
    });
    let saves = ABILITIES
        .into_iter()
        .map(|(ability, label)| {
            view! {
                <label class="check">
                    <input
                        type="checkbox"
                        prop:checked=move || draft.with(|draft| draft.saves.contains(&ability))
                        on:change=move |event| {
                            let proficient = event_target_checked(&event);
                            draft
                                .update(|draft| {
                                    if proficient {
                                        draft.saves.insert(ability);
                                    } else {
                                        draft.saves.remove(&ability);
                                    }
                                });
                        }
                    />
                    <span>{label}</span>
                </label>
            }
        })
        .collect_view();
    let skills = SKILLS
        .into_iter()
        .map(|(skill, label)| {
            let value = move || match draft.with(|draft| draft.skills.get(&skill).copied()) {
                None => "none",
                Some(SkillProficiency::Proficient) => "proficient",
                Some(SkillProficiency::Expertise) => "expertise",
            };
            view! {
                <label>
                    <span>{label}</span>
                    <select
                        prop:value=value
                        on:change=move |event| {
                            let level = match event_target_value(&event).as_str() {
                                "proficient" => Some(SkillProficiency::Proficient),
                                "expertise" => Some(SkillProficiency::Expertise),
                                _ => None,
                            };
                            draft
                                .update(|draft| match level {
                                    Some(level) => {
                                        draft.skills.insert(skill, level);
                                    }
                                    None => {
                                        draft.skills.remove(&skill);
                                    }
                                });
                        }
                    >
                        <option value="none" selected=value() == "none">"-"</option>
                        <option value="proficient" selected=value() == "proficient">"Proficient"</option>
                        <option value="expertise" selected=value() == "expertise">"Expertise"</option>
                    </select>
                </label>
            }
        })
        .collect_view();

    view! {
        <form class="command-form edit-form" data-testid="sheet-edit-form" on:submit=submit>
            <DraftField draft label="Name" testid="edit-name" read=|d| &d.name write=|d| &mut d.name />
            <div class="field-row">
                <DraftField
                    draft
                    label="Max HP"
                    testid="edit-max-hp"
                    kind="number"
                    read=|d| &d.max_hp
                    write=|d| &mut d.max_hp
                />
                <DraftField
                    draft
                    label="AC"
                    testid="edit-ac"
                    kind="number"
                    placeholder="computed"
                    read=|d| &d.ac
                    write=|d| &mut d.ac
                />
                <DraftField
                    draft
                    label="Passive Perc."
                    testid="edit-passive"
                    kind="number"
                    placeholder="computed"
                    read=|d| &d.passive
                    write=|d| &mut d.passive
                />
                <DraftField
                    draft
                    label="Speed (ft)"
                    testid="edit-walk"
                    kind="number"
                    read=|d| &d.walk
                    write=|d| &mut d.walk
                />
            </div>
            <div class="field-row">{ability_fields}</div>
            <div class="field-row">
                {level_fields}
                <DraftField
                    draft
                    label="Exhaustion"
                    testid="edit-exhaustion"
                    kind="number"
                    read=|d| &d.exhaustion
                    write=|d| &mut d.exhaustion
                />
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="edit-inspiration"
                        prop:checked=move || draft.with(|draft| draft.inspiration)
                        on:change=move |event| {
                            draft.update(|draft| draft.inspiration = event_target_checked(&event));
                        }
                    />
                    <span>"Inspiration"</span>
                </label>
            </div>
            <details>
                <summary>"Saves and skills"</summary>
                <div class="save-checks">{saves}</div>
                <div class="skill-grid">{skills}</div>
            </details>
            <DraftField
                draft
                label="Senses"
                testid="edit-senses"
                read=|d| &d.senses
                write=|d| &mut d.senses
            />
            <label>
                <span>"Notes"</span>
                <textarea
                    name="edit_notes"
                    class="written"
                    data-testid="edit-notes"
                    rows="5"
                    prop:value=move || draft.with(|draft| draft.notes.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.notes = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <FormButtons state on_cancel=Callback::new(move |()| editing.set(false)) />
        </form>
    }
}

/// Overrides one derived value by hand.
#[component]
pub(super) fn OverrideForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    stat: String,
    overridden: bool,
) -> impl IntoView {
    let value = RwSignal::new(String::new());
    let stat = StoredValue::new(stat);
    let send = move |raw: &str| match stat
        .with_value(|stat| editing::override_command(entity_id, stat, raw))
    {
        Ok(command) => execute_command(state, command),
        Err(message) => state.update(|state| state.fail(message)),
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        if !value.with_untracked(|value| value.trim().is_empty()) {
            send(&value.get_untracked());
        }
    };
    view! {
        <form class="override-form" on:submit=submit>
            <input
                type="number"
                data-testid="override-value"
                aria-label="Override"
                placeholder="override"
                prop:value=move || value.get()
                on:input=move |event| value.set(event_target_value(&event))
            />
            <button
                type="submit"
                data-testid="override-set"
                disabled=move || state.with(|state| state.busy)
            >
                "Set"
            </button>
            {overridden
                .then(|| {
                    view! {
                        <button
                            type="button"
                            data-testid="override-clear"
                            disabled=move || state.with(|state| state.busy)
                            on:click=move |_| send("")
                        >
                            "Use computed"
                        </button>
                    }
                })}
        </form>
    }
}

/// Deletes the open document after a second click.
#[component]
pub(super) fn DeleteButton(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let name = move || {
        state.with(|state| {
            state
                .entity(entity_id)
                .map(format::entity_name)
                .unwrap_or_default()
        })
    };
    view! {
        <Confirm
            state
            label="Delete".into()
            question=Signal::derive(move || format!("Delete {} for good?", name()))
            testid="delete"
            on_confirm=Callback::new(move |()| delete_entities(state, vec![entity_id]))
        />
    }
}

/// Clears monsters without hit points off the desk after a second click.
#[component]
pub(super) fn ClearFallen(state: RwSignal<AppState>) -> impl IntoView {
    let fallen = Memo::new(move |_| state.with(AppState::fallen_monsters));
    move || {
        let fallen = fallen.get();
        if fallen.is_empty() {
            return None;
        }
        let (ids, names): (Vec<_>, Vec<_>) = fallen.into_iter().unzip();
        let label = format!("Clear {} fallen", ids.len());
        let question = format!("Delete {} for good?", names.join(", "));
        Some(view! {
            <Confirm
                state
                label=label.into()
                question=Signal::stored(question)
                testid="clear-fallen"
                on_confirm=Callback::new(move |()| delete_entities(state, ids.clone()))
            />
        })
    }
}

/// A button that asks before it acts.
#[component]
fn Confirm(
    state: RwSignal<AppState>,
    label: Oco<'static, str>,
    question: Signal<String>,
    testid: &'static str,
    on_confirm: Callback<()>,
) -> impl IntoView {
    let asking = RwSignal::new(false);
    move || {
        if !asking.get() {
            let label = label.clone();
            return view! {
                <button
                    type="button"
                    data-testid=format!("{testid}-button")
                    on:click=move |_| asking.set(true)
                >
                    {label}
                </button>
            }
            .into_any();
        }
        view! {
            <span class="confirm" role="group" aria-label=move || question.get()>
                <span>{move || question.get()}</span>
                <button
                    type="button"
                    class="danger"
                    data-testid=format!("{testid}-confirm")
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| {
                        asking.set(false);
                        on_confirm.run(());
                    }
                >
                    "Delete"
                </button>
                <button
                    type="button"
                    data-testid=format!("{testid}-keep")
                    on:click=move |_| asking.set(false)
                >
                    "Keep"
                </button>
            </span>
        }
        .into_any()
    }
}
