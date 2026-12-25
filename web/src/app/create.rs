//! Character and handout creation.

use leptos::prelude::*;

use super::{
    api::{execute_command_then, session_context},
    state::AppState,
};
use crate::commands::{CharacterDraft, HandoutDraft, HandoutKind};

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
            <label>
                <span>"Class"</span>
                <input
                    type="text"
                    name="class"
                    data-testid="character-class"
                    prop:value=move || draft.get().class
                    on:input=move |event| draft.update(|draft| draft.class = event_target_value(&event))
                />
            </label>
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
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        match draft.get().command(actor, &ruleset) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(HandoutDraft::default());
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
                <span>"Name"</span>
                <input
                    type="text"
                    name="name"
                    data-testid="handout-name"
                    prop:value=move || draft.get().name
                    on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                />
            </label>
            <label>
                <span>{move || if draft.get().kind == HandoutKind::Item { "Item name" } else { "Text" }}</span>
                <textarea
                    name="content"
                    data-testid="handout-content"
                    rows="3"
                    prop:value=move || draft.get().content
                    on:input=move |event| draft.update(|draft| draft.content = event_target_value(&event))
                ></textarea>
            </label>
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
