//! Character and handout creation.

use leptos::prelude::*;
use localtt_core::types::ContentRef;
use localtt_protocol::{ContentKindDto, ContentSummaryDto};

use super::{
    api::{execute_command_then, load_content, run_task, search_kind, session_context},
    battle::join_battle,
    classes::ClassField,
    detail::ExpandedOnly,
    inventory::ItemFields,
    state::AppState,
};
use crate::{
    combat::{CreatureDraft, NoteDraft, QuickPlayerDraft, Seat},
    commands::{CharacterDraft, HandoutDraft, HandoutKind, ItemDraft},
    format,
};

#[component]
pub(super) fn CreatePanel(state: RwSignal<AppState>) -> impl IntoView {
    view! {
        <section class="create" data-testid="create-panel">
            <h2>"Create"</h2>
            <details data-testid="character-create">
                <summary>"Character"</summary>
                <CharacterForm state />
            </details>
            <details data-testid="handout-create">
                <summary>"Handout"</summary>
                <HandoutForm state />
            </details>
        </section>
    }
}

/// Everything the DM can put on the desk.
#[component]
pub(super) fn DmCreatePanel(state: RwSignal<AppState>) -> impl IntoView {
    view! {
        <section class="create" data-testid="create-panel">
            <h2>"Create"</h2>
            <details data-testid="player-create">
                <summary>"Player with a paper sheet"</summary>
                <QuickPlayerForm state />
            </details>
            <ExpandedOnly state>
                <details data-testid="character-create">
                    <summary>"Full character"</summary>
                    <CharacterForm state />
                </details>
            </ExpandedOnly>
            <details data-testid="creature-create">
                <summary>"Monster or NPC"</summary>
                <CreatureForm state />
            </details>
            <details data-testid="note-create">
                <summary>"Note"</summary>
                <NoteForm state />
            </details>
            <details data-testid="handout-create">
                <summary>"Handout"</summary>
                <HandoutForm state />
            </details>
        </section>
    }
}

/// One labelled input bound to a field of a draft.
#[component]
pub(super) fn DraftField<D>(
    draft: RwSignal<D>,
    label: &'static str,
    testid: &'static str,
    #[prop(default = "text")] kind: &'static str,
    #[prop(default = "")] placeholder: &'static str,
    #[prop(default = "")] class: &'static str,
    read: fn(&D) -> &String,
    write: fn(&mut D) -> &mut String,
) -> impl IntoView
where
    D: Send + Sync + 'static,
{
    view! {
        <label class=class>
            <span>{label}</span>
            <input
                type=kind
                name=testid
                data-testid=testid
                placeholder=placeholder
                prop:value=move || draft.with(|draft| read(draft).clone())
                on:input=move |event| {
                    draft.update(|draft| *write(draft) = event_target_value(&event));
                }
            />
        </label>
    }
}

#[component]
fn QuickPlayerForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(QuickPlayerDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        let command = draft.get_untracked().command(Seat {
            actor,
            ruleset: &ruleset,
        });
        match command {
            // The sheet stays closed: there is nothing more on it, and the
            // next player is usually entered right after.
            Ok(command) => run_task(state, move |sender| async move {
                sender.send(&command).await?;
                draft.set(QuickPlayerDraft::default());
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="player-form" on:submit=submit>
            <DraftField draft label="Name" testid="player-name" read=|d| &d.name write=|d| &mut d.name />
            <div class="field-row">
                <DraftField draft label="AC" testid="player-ac" kind="number" read=|d| &d.ac write=|d| &mut d.ac />
                <DraftField
                    draft
                    label="Max HP"
                    testid="player-max-hp"
                    kind="number"
                    read=|d| &d.max_hp
                    write=|d| &mut d.max_hp
                />
                <DraftField
                    draft
                    label="Passive Perc."
                    testid="player-passive"
                    kind="number"
                    read=|d| &d.passive
                    write=|d| &mut d.passive
                />
            </div>
            <button
                type="submit"
                data-testid="create-player-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Add player"
            </button>
        </form>
    }
}

/// Creates creatures by hand or from the reference; `joins` queues them too,
/// hidden from the players while it is set.
#[component]
pub(super) fn CreatureForm(
    state: RwSignal<AppState>,
    #[prop(optional)] joins: Option<RwSignal<bool>>,
) -> impl IntoView {
    let draft = RwSignal::new(CreatureDraft::default());
    let query = RwSignal::new(String::new());
    let hits = RwSignal::new(Vec::<ContentSummaryDto>::new());
    let search = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        search_kind(
            state,
            query.get_untracked(),
            ContentKindDto::Monster,
            move |results| hits.set(results),
        );
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        let taken = state.with_untracked(|state| {
            state
                .entities
                .iter()
                .map(format::entity_name)
                .collect::<Vec<_>>()
        });
        let seat = Seat {
            actor,
            ruleset: &ruleset,
        };
        match draft.get_untracked().commands(seat, &taken) {
            Ok(commands) => run_task(state, move |sender| async move {
                let mut group = Vec::with_capacity(commands.len());
                for (id, command) in &commands {
                    sender.send(command).await?;
                    group.push(*id);
                }
                draft.set(CreatureDraft::default());
                hits.set(Vec::new());
                if let Some(hide) = joins {
                    join_battle(state, &sender, &group, hide.get_untracked()).await?;
                }
                Ok(())
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <div class="creature-form" data-testid="creature-form">
            <form class="search" on:submit=search>
                <input
                    type="search"
                    data-testid="creature-search"
                    aria-label="Search creatures"
                    placeholder="Search creatures, e.g. goblin"
                    prop:value=move || query.get()
                    on:input=move |event| query.set(event_target_value(&event))
                />
                <button type="submit" data-testid="creature-search-button">"Search"</button>
            </form>
            <For
                each=move || hits.get()
                key=|hit| hit.id.clone()
                children=move |hit| {
                    let id = hit.id;
                    view! {
                        <button
                            type="button"
                            class="hit"
                            data-testid="creature-hit"
                            on:click=move |_| load_content(
                                state,
                                id.clone(),
                                move |entry| {
                                    draft
                                        .update(|draft| {
                                            draft.fill_from(&entry);
                                        });
                                    hits.set(Vec::new());
                                },
                            )
                        >
                            {hit.name}
                        </button>
                    }
                }
            />
            <form class="command-form" on:submit=submit>
                <DraftField
                    draft
                    label="Name"
                    testid="creature-name"
                    read=|d| &d.name
                    write=|d| &mut d.name
                />
                <div class="field-row">
                    <DraftField
                        draft
                        label="How many"
                        testid="creature-count"
                        kind="number"
                        read=|d| &d.count
                        write=|d| &mut d.count
                    />
                    <DraftField
                        draft
                        label="AC"
                        testid="creature-ac"
                        kind="number"
                        read=|d| &d.ac
                        write=|d| &mut d.ac
                    />
                    <DraftField
                        draft
                        label="Max HP"
                        testid="creature-max-hp"
                        kind="number"
                        read=|d| &d.max_hp
                        write=|d| &mut d.max_hp
                    />
                    <label class="check">
                        <input
                            type="checkbox"
                            data-testid="creature-npc"
                            prop:checked=move || draft.with(|draft| draft.npc)
                            on:change=move |event| {
                                draft.update(|draft| draft.npc = event_target_checked(&event));
                            }
                        />
                        <span>"NPC"</span>
                    </label>
                </div>
                <button
                    type="submit"
                    data-testid="create-creature-button"
                    disabled=move || state.with(|state| state.busy)
                >
                    {if joins.is_some() { "Create and roll into battle" } else { "Create" }}
                </button>
            </form>
        </div>
    }
}

#[component]
fn NoteForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(NoteDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        let command = draft.get_untracked().command(Seat {
            actor,
            ruleset: &ruleset,
        });
        match command {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(NoteDraft::default());
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="note-form" on:submit=submit>
            <DraftField draft label="Title" testid="note-name" read=|d| &d.name write=|d| &mut d.name />
            <label>
                <span>"Text"</span>
                <textarea
                    name="note_text"
                    data-testid="note-text"
                    rows="4"
                    prop:value=move || draft.with(|draft| draft.text.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.text = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <button
                type="submit"
                data-testid="create-note-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Create note"
            </button>
        </form>
    }
}

#[component]
pub(super) fn CharacterForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(CharacterDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        match draft.get().command(actor, &ruleset) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(CharacterDraft::default());
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <form class="command-form" data-testid="character-form" on:submit=submit>
            <label>
                <span>"Name"</span>
                <input
                    type="text"
                    name="name"
                    data-testid="character-name"
                    prop:value=move || draft.get().name
                    on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                />
            </label>
            <ClassField
                state
                testid="character-class"
                value=Signal::derive(move || draft.with(|draft| draft.class.clone()))
                linked=Signal::derive(move || draft.with(CharacterDraft::linked))
                on_type=Callback::new(move |text| draft.update(|draft| draft.class = text))
                on_pick=Callback::new(move |class: ContentRef| {
                    draft
                        .update(|draft| {
                            draft.class.clone_from(&class.name);
                            draft.class_link = Some(class);
                        });
                })
            />
            <div class="field-row">
                <label>
                    <span>"Level"</span>
                    <input
                        type="number"
                        name="level"
                        data-testid="character-level"
                        min="1"
                        max="20"
                        prop:value=move || draft.get().level
                        on:input=move |event| draft.update(|draft| draft.level = event_target_value(&event))
                    />
                </label>
                <label>
                    <span>"Max HP"</span>
                    <input
                        type="number"
                        name="max_hp"
                        data-testid="character-max-hp"
                        min="1"
                        prop:value=move || draft.get().max_hp
                        on:input=move |event| draft.update(|draft| draft.max_hp = event_target_value(&event))
                    />
                </label>
            </div>
            <label>
                <span>"Abilities"</span>
                <input
                    type="text"
                    name="abilities"
                    data-testid="character-abilities"
                    prop:value=move || draft.get().abilities
                    on:input=move |event| draft.update(|draft| draft.abilities = event_target_value(&event))
                />
            </label>
            <p class="muted">"Use standard or six scores, e.g. 15,14,13,12,10,8."</p>
            <button
                type="submit"
                data-testid="create-character-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Create character"
            </button>
        </form>
    }
}

#[component]
pub(super) fn HandoutForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(HandoutDraft::default());
    let item = RwSignal::new(ItemDraft::default());
    let gives_item = Memo::new(move |_| draft.with(|draft| draft.kind == HandoutKind::Item));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        match draft.get().command(&item.get(), actor, &ruleset) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(HandoutDraft::default());
                item.set(ItemDraft::default());
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <form class="command-form" data-testid="handout-form" on:submit=submit>
            <label>
                <span>"Kind"</span>
                <select
                    name="kind"
                    data-testid="handout-kind"
                    prop:value=move || draft.get().kind.value()
                    on:change=move |event| {
                        if let Some(kind) = HandoutKind::parse(&event_target_value(&event)) {
                            draft.update(|draft| draft.kind = kind);
                        }
                    }
                >
                    <option value="text">"Text"</option>
                    <option value="item">"Item"</option>
                </select>
            </label>
            <label>
                <span>{move || if gives_item.get() { "Title (optional)" } else { "Name" }}</span>
                <input
                    type="text"
                    name="name"
                    data-testid="handout-name"
                    prop:value=move || draft.get().name
                    on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                />
            </label>
            <Show
                when=move || gives_item.get()
                fallback=move || {
                    view! {
                        <label>
                            <span>"Text"</span>
                            <textarea
                                name="content"
                                data-testid="handout-content"
                                rows="3"
                                prop:value=move || draft.get().content
                                on:input=move |event| {
                                    draft.update(|draft| draft.content = event_target_value(&event));
                                }
                            ></textarea>
                        </label>
                    }
                }
            >
                <div class="command-form inventory-add">
                    <ItemFields state draft=item />
                </div>
            </Show>
            <button
                type="submit"
                data-testid="create-handout-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Create handout"
            </button>
        </form>
    }
}
