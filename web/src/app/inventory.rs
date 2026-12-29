//! Inventory rows and the add form.

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind, InventoryEntry, InventoryItem, RefId};
use localtt_protocol::{ContentKindDto, ContentSummaryDto};

use super::{
    api::{execute_command, execute_command_then, load_content, open_content, search_kind},
    create::DraftField,
    giving::GiveItem,
    state::AppState,
    text::typed_text,
};
use crate::{
    commands::{self, ItemDraft},
    format,
    giving::Recipient,
};

#[component]
pub(super) fn InventoryAddForm(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let draft = RwSignal::new(ItemDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match draft.get().add_command(entity_id) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(ItemDraft::default());
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };

    view! {
        <form class="command-form inventory-add" data-testid="inventory-add-form" on:submit=submit>
            <ItemFields state draft />
            <label hidden=in_chest(state, entity_id)>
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
                    <option value="both hands">"Equipped, both hands"</option>
                    <option value="stowed">"Stowed"</option>
                </select>
            </label>
            <button type="submit" data-testid="inventory-add-button" disabled=move || state.with(|state| state.busy)>
                "Add"
            </button>
        </form>
    }
}

/// What an item is: picked from the rules and packs, or written by hand.
#[component]
pub(super) fn ItemFields(state: RwSignal<AppState>, draft: RwSignal<ItemDraft>) -> impl IntoView {
    let hits = RwSignal::new(Vec::<ContentSummaryDto>::new());
    let search = move || {
        let text = draft.with_untracked(|draft| draft.query.clone());
        if text.trim().is_empty() {
            hits.set(Vec::new());
            return;
        }
        search_kind(state, text, ContentKindDto::Item, move |results| {
            hits.set(results)
        });
    };
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let pick = move |id: RefId, name: String| {
        hits.set(Vec::new());
        draft.update(|draft| draft.pick(id.clone(), name));
        load_content(state, id.clone(), move |entry| {
            draft.update(|draft| draft.load(&id, &entry));
        });
    };
    let reference = Memo::new(move |_| draft.with(|draft| draft.reference.clone()));
    let improvable = Memo::new(move |_| draft.with(|draft| draft.base.is_some()));
    let by_hand = Memo::new(move |_| {
        draft.with(|draft| draft.reference.is_none() && !draft.name.trim().is_empty())
    });

    view! {
        <div class="item-search">
            <input
                type="search"
                name="query"
                data-testid="item-search"
                placeholder="Search items"
                aria-label="Search items"
                prop:value=move || draft.with(|draft| draft.query.clone())
                on:input=move |event| draft.update(|draft| draft.query = event_target_value(&event))
                on:keydown=move |event| {
                    if event.key() == "Enter" {
                        event.prevent_default();
                        search();
                    }
                }
            />
            <button type="button" data-testid="item-search-button" on:click=move |_| search()>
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
        <DraftField draft label="Item" testid="inventory-item-name" class="grow" read=|d| &d.name write=|d| &mut d.name />
        <DraftField draft label="Qty" testid="inventory-item-qty" class="narrow" kind="number" read=|d| &d.qty write=|d| &mut d.qty />
        {move || {
            reference.get()
                .map(|reference| {
                    view! {
                        <p class="muted item-reference" data-testid="item-reference">
                            {format!("Source: {}", reference.as_str())}
                            <button
                                type="button"
                                data-testid="item-reference-clear"
                                on:click=move |_| draft.update(ItemDraft::unlink)
                            >
                                "Clear"
                            </button>
                        </p>
                    }
                })
        }}
        <Show when=move || improvable.get()>
            <label>
                <span>"Magic bonus"</span>
                <select
                    data-testid="inventory-item-plus"
                    prop:value=move || draft.with(|draft| draft.plus.clone())
                    on:change=move |event| draft.update(|draft| draft.plus = event_target_value(&event))
                >
                    <option value="0">"None"</option>
                    <option value="1">"+1"</option>
                    <option value="2">"+2"</option>
                    <option value="3">"+3"</option>
                </select>
            </label>
        </Show>
        <Show when=move || by_hand.get()>
            <DraftField draft label="Description" testid="inventory-item-description" class="grow" read=|d| &d.text write=|d| &mut d.text />
        </Show>
        <Show when=move || is_dm.get()>
            <label class="check">
                <input
                    type="checkbox"
                    name="unidentified"
                    data-testid="inventory-item-unidentified"
                    prop:checked=move || draft.with(|draft| draft.unidentified)
                    on:change=move |event| {
                        draft.update(|draft| draft.unidentified = event_target_checked(&event));
                    }
                />
                <span>"Not identified"</span>
            </label>
            <Show when=move || draft.with(|draft| draft.unidentified)>
                <DraftField draft label="Players see" testid="inventory-look-name" class="grow" read=|d| &d.look.name write=|d| &mut d.look.name />
                <DraftField draft label="How it looks" testid="inventory-look-text" class="grow" read=|d| &d.look.text write=|d| &mut d.look.text />
            </Show>
        </Show>
    }
}

/// The name of an item, which opens its entry when it has one.
#[component]
pub(super) fn ItemName(state: RwSignal<AppState>, item: InventoryItem) -> impl IntoView {
    let name = format::item_name(&item);
    match format::item_reference(&item) {
        Some(reference) => view! {
            <button
                type="button"
                class="item-link"
                data-testid="inventory-item-link"
                on:click=move |_| open_content(state, reference.clone())
            >
                {name}
            </button>
        }
        .into_any(),
        None => view! { <span class="written">{name}</span> }.into_any(),
    }
}

fn in_chest(state: RwSignal<AppState>, id: EntityId) -> bool {
    state.with_untracked(|state| {
        state
            .entity(id)
            .is_some_and(|entity| entity.kind == EntityKind::Chest)
    })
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
    let name_view = view! { <ItemName state item=entry.item.clone() /> };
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
    let problems = move || {
        let problems = state.with(|state| {
            let sheet = state.sheets.get(&entity_id);
            sheet.map_or_else(Vec::new, |sheet| format::item_problems(sheet, entry_id))
        });
        (!problems.is_empty()).then(|| {
            view! {
                <p class="hint" data-testid="inventory-problems">{problems.join(", ")}</p>
            }
        })
    };
    let qty = entry.qty;
    // Nobody wears or uses what lies in the chest.
    let chest = in_chest(state, entity_id);
    let amount = if chest {
        format!("x{qty}")
    } else {
        format!("x{qty} / {}", format::item_state_label(entry.state))
    };
    let notes = entry.notes.clone();
    if !writable {
        return view! {
            <div
                class="line"
                data-testid="inventory-row"
                data-entry-id=entry_id.to_string()
            >
                {name_view}
                <small>{amount}</small>
                {problems}
                {text}
            </div>
        }
        .into_any();
    }

    let use_button = move |label: &'static str| {
        view! {
            <button
                type="button"
                data-testid="inventory-use"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| {
                    execute_command(state, commands::use_item_command(entity_id, entry_id));
                }
            >
                {label}
            </button>
        }
    };
    let collect = (entry.shot > 0).then(|| {
        view! {
            <small data-testid="inventory-shot">{format!("{} shot", entry.shot)}</small>
            <button
                type="button"
                data-testid="inventory-collect"
                title="Search the field after the fight: half of what was shot is found, the rest is lost."
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| {
                    let command = commands::collect_ammunition_command(entity_id, entry_id);
                    execute_command(state, command);
                }
            >
                "Collect half"
            </button>
        }
    });
    // Whatever looks like it is used up can be used without opening the form.
    let consumable = commands::is_consumable(entry.known_name());
    let use_now = (qty > 0 && consumable && !chest).then(|| use_button("Use"));
    let use_one = (qty > 0 && !consumable && !chest).then(|| use_button("Use one up"));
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
                {collect}
                {use_now}
                <small>{amount}</small>
            </div>
            {problems}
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
                    <label hidden=chest>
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
                            <option value="both hands">"Equipped, both hands"</option>
                            <option value="stowed">"Stowed"</option>
                        </select>
                    </label>
                    <label class="check" hidden=chest>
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
                    {use_one}
                </div>
                {(qty > 0)
                    .then(|| view! { <GiveItem state source=entity_id entry=entry_id recipients /> })}
            </details>
        </div>
    }
    .into_any()
}
