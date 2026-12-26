//! Inventory rows and the add form.

use leptos::prelude::*;
use localtt_core::types::{EntityId, InventoryEntry, RefId};
use localtt_protocol::{
    ContentKindDto,
    ContentSummaryDto,
    endpoint::{self},
};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{execute_command, execute_command_then, load_content, open_content},
    giving::GiveItem,
    session::{active, handle_error},
    state::AppState,
    text::typed_text,
};
use crate::{
    commands::{self, ItemDraft},
    format,
    giving::Recipient,
    http::{self},
};

#[component]
pub(super) fn InventoryAddForm(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let draft = RwSignal::new(ItemDraft::default());
    let query = RwSignal::new(String::new());
    let hits = RwSignal::new(Vec::<ContentSummaryDto>::new());
    let searching = RwSignal::new(false);
    let search = move || {
        let text = query.get();
        if text.trim().is_empty() {
            hits.set(Vec::new());
            return;
        }
        let Some(token) = state.with(|state| state.token.clone()) else {
            return;
        };
        searching.set(true);
        spawn_local(async move {
            match http::get::<endpoint::ReferenceSearch>(
                &endpoint::ReferenceSearch::path(&text, Some(ContentKindDto::Item), 20),
                &token,
            )
            .await
            {
                Ok(results) => {
                    if active(state, &token) {
                        hits.set(results);
                    }
                }
                Err(error) => handle_error(state, &token, &error),
            }
            searching.set(false);
        });
    };
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let pick = move |id: RefId, name: String| {
        hits.set(Vec::new());
        draft.update(|draft| draft.pick(id.clone(), name));
        if is_dm.get_untracked() {
            load_content(state, id.clone(), move |entry| {
                draft.update(|draft| draft.suggest_look(&id, &entry));
            });
        }
    };
    let reference = Memo::new(move |_| draft.with(|draft| draft.reference.clone()));
    let clear_reference = move |_| draft.update(|draft| draft.reference = None);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match draft.get().add_command(entity_id) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(ItemDraft::default());
                query.set(String::new());
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <form class="command-form inventory-add" data-testid="inventory-add-form" on:submit=submit>
            <div class="item-search">
                <input
                    type="search"
                    name="query"
                    data-testid="item-search"
                    placeholder="Search items"
                    prop:value=move || query.get()
                    on:input=move |event| query.set(event_target_value(&event))
                    on:keydown=move |event| {
                        if event.key() == "Enter" {
                            event.prevent_default();
                            search();
                        }
                    }
                />
                <button
                    type="button"
                    data-testid="item-search-button"
                    disabled=move || searching.get()
                    on:click=move |_| search()
                >
                    "Search"
                </button>
            </div>
            <For
                each=move || hits.get()
                key=|hit| hit.id.clone()
                children=move |hit| {
                    let id = hit.id.clone();
                    let name = hit.name.clone();
                    view! {
                        <button
                            type="button"
                            class="hit"
                            data-testid="item-hit"
                            on:click=move |_| pick(id.clone(), name.clone())
                        >
                            {format::hit_label(&hit.name, &hit.id)}
                        </button>
                    }
                }
            />
            <label class="grow">
                <span>"Item"</span>
                <input
                    type="text"
                    name="item"
                    data-testid="inventory-item-name"
                    placeholder="Item name"
                    prop:value=move || draft.get().name
                    on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                />
            </label>
            <label class="narrow">
                <span>"Qty"</span>
                <input
                    type="number"
                    name="qty"
                    data-testid="inventory-item-qty"
                    min="0"
                    prop:value=move || draft.get().qty
                    on:input=move |event| draft.update(|draft| draft.qty = event_target_value(&event))
                />
            </label>
            <label>
                <span>"State"</span>
                <select
                    name="state"
                    data-testid="inventory-item-state"
                    prop:value=move || format::item_state_label(draft.get().state)
                    on:change=move |event| {
                        if let Some(item_state) = commands::parse_item_state(&event_target_value(&event)) {
                            draft.update(|draft| draft.state = item_state);
                        }
                    }
                >
                    <option value="carried">"Carried"</option>
                    <option value="equipped">"Equipped"</option>
                    <option value="stowed">"Stowed"</option>
                </select>
            </label>
            {move || {
                reference.get()
                    .map(|reference| {
                        view! {
                            <p class="muted item-reference" data-testid="item-reference">
                                {format!("Source: {}", reference.as_str())}
                                <button
                                    type="button"
                                    data-testid="item-reference-clear"
                                    on:click=clear_reference
                                >
                                    "Clear"
                                </button>
                            </p>
                        }
                    })
            }}
            <Show when=move || is_dm.get()>
                <label class="check">
                    <input
                        type="checkbox"
                        name="unidentified"
                        data-testid="inventory-item-unidentified"
                        prop:checked=move || draft.get().unidentified
                        on:change=move |event| {
                            draft.update(|draft| draft.unidentified = event_target_checked(&event));
                        }
                    />
                    <span>"Not identified"</span>
                </label>
                <Show when=move || draft.with(|draft| draft.unidentified)>
                    <label class="grow">
                        <span>"Players see"</span>
                        <input
                            type="text"
                            name="look-name"
                            data-testid="inventory-look-name"
                            placeholder="Plain silver ring"
                            prop:value=move || draft.get().look.name
                            on:input=move |event| {
                                draft.update(|draft| draft.look.name = event_target_value(&event));
                            }
                        />
                    </label>
                    <label class="grow">
                        <span>"How it looks"</span>
                        <input
                            type="text"
                            name="look-text"
                            data-testid="inventory-look-text"
                            prop:value=move || draft.get().look.text
                            on:input=move |event| {
                                draft.update(|draft| draft.look.text = event_target_value(&event));
                            }
                        />
                    </label>
                </Show>
            </Show>
            <button type="submit" data-testid="inventory-add-button" disabled=move || state.with(|state| state.busy)>
                "Add"
            </button>
        </form>
    }
}

#[component]
pub(super) fn InventoryRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    recipients: Memo<Vec<Recipient>>,
    entry: InventoryEntry,
) -> impl IntoView {
    let entry_id = entry.id;
    let name = format::item_name(&entry.item);
    let name_view = match format::item_reference(&entry.item) {
        Some(reference) => view! {
            <button
                type="button"
                class="item-link"
                data-testid="inventory-item-link"
                on:click=move |_| open_content(state, reference.clone())
            >
                {name.clone()}
            </button>
        }
        .into_any(),
        None => view! { <span class="written">{name.clone()}</span> }.into_any(),
    };
    let text = format::item_text(&entry.item).map(|text| {
        view! {
            <div class="content-text small-text muted" data-testid="inventory-item-text">
                {typed_text(state, &text)}
            </div>
        }
    });
    let unidentified = entry.unidentified.clone().map(|look| {
        view! {
            <div class="line" data-testid="inventory-unidentified">
                <small>{format!("Players see: {}", look.name)}</small>
                <button
                    type="button"
                    data-testid="inventory-identify"
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| execute_command(
                        state,
                        commands::identify_item_command(entity_id, entry_id),
                    )
                >
                    "Identify"
                </button>
            </div>
        }
    });
    let qty = entry.qty;
    let state_label = format::item_state_label(entry.state);
    let notes = entry.notes.clone();
    if !writable {
        return view! {
            <div
                class="line"
                data-testid="inventory-row"
                data-entry-id=entry_id.to_string()
            >
                {name_view}
                <small>{format!("x{qty} / {state_label}")}</small>
                {text}
            </div>
        }
        .into_any();
    }

    let qty_input = RwSignal::new(qty.to_string());
    let item_state = RwSignal::new(entry.state);
    let attuned = RwSignal::new(entry.attuned);
    let notes_input = RwSignal::new(notes);
    let save = move |_| {
        let qty = match commands::parse_quantity(&qty_input.get()) {
            Ok(qty) => qty,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        execute_command(
            state,
            commands::edit_item_command(
                entity_id,
                entry_id,
                qty,
                item_state.get(),
                attuned.get(),
                notes_input.get(),
            ),
        );
    };
    let remove = move |_| {
        execute_command(state, commands::remove_item_command(entity_id, entry_id));
    };

    view! {
        <div
            class="inventory-row"
            data-testid="inventory-row"
            data-entry-id=entry_id.to_string()
        >
            <div class="line">
                {name_view}
                <small>{format!("x{qty} / {state_label}")}</small>
            </div>
            {text}
            {unidentified}
            <details class="row-edit" data-testid="inventory-edit">
                <summary>
                    {move || {
                        if recipients.with(Vec::is_empty) { "Edit" } else { "Edit or give" }
                    }}
                </summary>
                <div class="command-form inventory-edit">
                    <label class="narrow">
                        <span>"Qty"</span>
                        <input
                            type="number"
                            name="qty"
                            data-testid="inventory-edit-qty"
                            min="0"
                            prop:value=move || qty_input.get()
                            on:input=move |event| qty_input.set(event_target_value(&event))
                        />
                    </label>
                    <label>
                        <span>"State"</span>
                        <select
                            name="state"
                            data-testid="inventory-edit-state"
                            prop:value=move || format::item_state_label(item_state.get())
                            on:change=move |event| {
                                if let Some(parsed) = commands::parse_item_state(&event_target_value(&event)) {
                                    item_state.set(parsed);
                                }
                            }
                        >
                            <option value="carried">"Carried"</option>
                            <option value="equipped">"Equipped"</option>
                            <option value="stowed">"Stowed"</option>
                        </select>
                    </label>
                    <label class="check">
                        <input
                            type="checkbox"
                            name="attuned"
                            data-testid="inventory-edit-attuned"
                            prop:checked=move || attuned.get()
                            on:change=move |event| attuned.set(event_target_checked(&event))
                        />
                        <span>"Attuned"</span>
                    </label>
                    <label class="grow">
                        <span>"Notes"</span>
                        <input
                            type="text"
                            name="notes"
                            data-testid="inventory-edit-notes"
                            prop:value=move || notes_input.get()
                            on:input=move |event| notes_input.set(event_target_value(&event))
                        />
                    </label>
                    <button
                        type="button"
                        data-testid="inventory-edit-apply"
                        disabled=move || state.with(|state| state.busy)
                        on:click=save
                    >
                        "Apply"
                    </button>
                    <button
                        type="button"
                        class="danger"
                        data-testid="inventory-edit-remove"
                        disabled=move || state.with(|state| state.busy)
                        on:click=remove
                    >
                        "Remove"
                    </button>
                </div>
                {(qty > 0)
                    .then(|| view! { <GiveItem state source=entity_id entry=entry_id recipients /> })}
            </details>
        </div>
    }
    .into_any()
}
