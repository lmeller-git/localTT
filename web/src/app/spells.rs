//! Spell lists, slot trackers and their forms.

use leptos::{html, prelude::*};
use localtt_core::types::{
    Ability,
    AttackKind,
    EntityId,
    Formula,
    KnownStat,
    Recharge,
    RefId,
    Resource,
    ResourceKind,
    SpellEntry,
    SpellcastingBlock,
    SpellcastingBlockId,
    StatKey,
};
use localtt_protocol::{
    CommandDto,
    ContentKindDto,
    ContentSummaryDto,
    SheetViewDto,
    endpoint::{self},
};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{execute_command, execute_command_then, open_content},
    detail::ExpandedOnly,
    rolling::{RollValue, roll_check},
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    commands::{self, SlotDraft, SlotKind, SpellDraft},
    format,
    http::{self},
};

/// Folds a form away once its command was applied.
fn close_details(details: NodeRef<html::Details>) {
    if let Some(details) = details.get_untracked() {
        details.set_open(false);
    }
}

/// The spell slots a sheet tracks, in level order with pact magic last.
fn slot_resources(resources: &[Resource]) -> Vec<Resource> {
    let mut slots = resources
        .iter()
        .filter_map(|resource| match resource.kind {
            ResourceKind::SpellSlot { level } => Some(((0, level), resource.clone())),
            ResourceKind::PactSlot => Some(((1, 0), resource.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    slots.sort_by_key(|(rank, _)| *rank);
    slots.into_iter().map(|(_, resource)| resource).collect()
}

/// The button that starts tracking a slot capacity the class tables grant.
fn tracker_button(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    kind: SlotKind,
    count: i32,
) -> impl IntoView {
    let testid = match kind {
        SlotKind::PactSlot => "pact-add-tracker",
        SlotKind::SpellSlot { .. } => "slot-add-tracker",
    };
    view! {
        <button
            type="button"
            data-testid=testid
            disabled=move || state.with(|state| state.busy)
            on:click=move |_| execute_command(
                state,
                commands::add_slot_tracker_command(entity_id, kind, count),
            )
        >
            "Add tracker"
        </button>
    }
}

#[component]
pub(super) fn SpellPanel(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    spellcasting: Memo<Vec<SpellcastingBlock>>,
    resources: Memo<Vec<Resource>>,
    sheet: Memo<Option<SheetViewDto>>,
) -> impl IntoView {
    let slots = Memo::new(move |_| resources.with(|resources| slot_resources(resources)));
    let missing_levels = Memo::new(move |_| {
        let tracked = slots.with(|slots| {
            slots
                .iter()
                .map(|resource| resource.kind)
                .collect::<Vec<_>>()
        });
        sheet.with(|sheet| {
            sheet.as_ref().map_or_else(Vec::new, |sheet| {
                sheet
                    .sheet
                    .slots
                    .spell
                    .iter()
                    .map(|(level, count)| (i32::from(*level), *count))
                    .filter(|(level, _)| {
                        !tracked.contains(&ResourceKind::SpellSlot { level: *level })
                    })
                    .collect()
            })
        })
    });
    let missing_pact = Memo::new(move |_| {
        let tracked = slots.with(|slots| {
            slots
                .iter()
                .any(|resource| resource.kind == ResourceKind::PactSlot)
        });
        sheet
            .with(|sheet| sheet.as_ref().and_then(|sheet| sheet.sheet.slots.pact))
            .filter(|_| !tracked)
    });
    let shown = Memo::new(move |_| {
        writable
            || !spellcasting.with(Vec::is_empty)
            || !slots.with(Vec::is_empty)
            || !missing_levels.with(Vec::is_empty)
            || missing_pact.with(Option::is_some)
    });
    let block_options = Memo::new(move |_| {
        spellcasting.with(|blocks| {
            blocks
                .iter()
                .map(|block| {
                    let ability = block.ability.to_string().to_uppercase();
                    (
                        block.id,
                        format!("{} / {ability}", format::ref_text(&block.source)),
                    )
                })
                .collect::<Vec<_>>()
        })
    });

    let header = move || {
        let ability =
            spellcasting.with(|blocks| blocks.first().map(|block| block.ability.to_string()))?;
        let value = |key| {
            sheet.with(|sheet| {
                sheet
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), |sheet| format::stat_value(sheet, key))
            })
        };
        Some(view! {
            <div class="spell-head" data-testid="spell-head">
                <span>{format!("Spellcasting ({})", ability.to_uppercase())}</span>
                <small>
                    {format!("save DC {} / ", value("spell.dc"))}
                    <RollValue
                        state
                        title="Roll a spell attack"
                        testid="spell-attack"
                        on_roll=writable
                            .then(|| {
                                Callback::new(move |()| {
                                    let stat = StatKey::Known(KnownStat::Attack(AttackKind::Spell));
                                    roll_check(state, entity_id, stat);
                                })
                            })
                    >
                        {format!("attack {}", value("attack.spell"))}
                    </RollValue>
                </small>
            </div>
        })
    };
    let slot_rows = move || {
        view! {
            <For
                each=move || slots.get()
                key=|resource| resource.id
                children=move |resource| {
                    let id = resource.id;
                    let row = Memo::new(move |_| {
                        let resource = slots
                            .with(|slots| slots.iter().find(|slot| slot.id == id).cloned())?;
                        let maximum = sheet.with(|sheet| resource_max(&resource, sheet.as_ref()));
                        Some((resource, maximum))
                    });
                    move || {
                        row.get()
                            .map(|(resource, maximum)| {
                                view! { <SlotRow state entity_id writable resource maximum /> }
                            })
                    }
                }
            />
        }
    };
    let capacities = move || {
        missing_levels
            .get()
            .into_iter()
            .map(|(level, count)| {
                view! {
                    <div class="line muted" data-testid="slot-capacity">
                        <span>{format!("Level {level}")}</span>
                        <small>{format!("capacity {count}")}</small>
                        {writable
                            .then(|| tracker_button(state, entity_id, SlotKind::SpellSlot { level }, count))}
                    </div>
                }
            })
            .collect_view()
    };
    let pact_capacity = move || {
        missing_pact.get().map(|pact| {
            view! {
                <div class="line muted" data-testid="pact-capacity">
                    <span>"Pact magic"</span>
                    <small>{format!("capacity {} at level {}", pact.count, pact.level)}</small>
                    {writable
                        .then(|| tracker_button(state, entity_id, SlotKind::PactSlot, pact.count))}
                </div>
            }
        })
    };
    let blocks = move || {
        view! {
            <For
                each=move || block_options.get()
                key=|block| block.clone()
                children=move |(block, title)| {
                    let spells = Memo::new(move |_| {
                        spellcasting
                            .with(|blocks| {
                                blocks
                                    .iter()
                                    .find(|candidate| candidate.id == block)
                                    .map(|block| block.spells.clone())
                                    .unwrap_or_default()
                            })
                    });
                    view! {
                        <section class="spell-block" data-testid="spell-block">
                            <h4>{title}</h4>
                            <SpellGroups state entity_id writable spells />
                        </section>
                    }
                }
            />
        }
    };
    let add_tracker = move || {
        writable.then(|| {
            let details = NodeRef::<html::Details>::new();
            view! {
                <details class="row-edit" data-testid="slot-add-details" node_ref=details>
                    <summary>"Add tracker"</summary>
                    <SlotAddForm state entity_id details />
                </details>
            }
        })
    };

    move || {
        shown.get().then(|| {
            view! {
                <section class="spell-panel" data-testid="spell-panel">
                    <h3>"Spells"</h3>
                    {header}
                    <ExpandedOnly state>
                        {slot_rows}
                        {capacities}
                        {pact_capacity}
                        {add_tracker}
                    </ExpandedOnly>
                    {blocks}
                    {writable
                        .then(|| view! { <SpellAddForm state entity_id blocks=block_options /> })}
                </section>
            }
        })
    }
}

/// One block's spells, grouped by level.
#[component]
fn SpellGroups(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    spells: Memo<Vec<SpellEntry>>,
) -> impl IntoView {
    let groups = Memo::new(move |_| spells.with(|spells| format::spell_groups(spells)));
    view! {
        <div class="spell-groups">
            <For
                each=move || groups.get()
                key=|(rank, _, _)| *rank
                children=move |(rank, label, _)| {
                    let group = move || {
                        groups
                            .get()
                            .into_iter()
                            .find(|(candidate, _, _)| *candidate == rank)
                            .map(|(_, _, spells)| spells)
                            .unwrap_or_default()
                    };
                    view! {
                        <div
                            class="spell-group"
                            data-testid="spell-group"
                            data-rank=rank.to_string()
                        >
                            <h5>{label}</h5>
                            <ul class="spell-list">
                                <For
                                    each=group
                                    key=|spell| spell.id
                                    children=move |spell| {
                                        let id = spell.id;
                                        let row = Memo::new(move |_| {
                                            spells
                                                .with(|spells| {
                                                    spells.iter().find(|spell| spell.id == id).cloned()
                                                })
                                        });
                                        move || {
                                            row.get()
                                                .map(|spell| {
                                                    view! { <SpellRow state entity_id writable spell /> }
                                                })
                                        }
                                    }
                                />
                            </ul>
                        </div>
                    }
                }
            />
        </div>
    }
}

#[component]
pub(super) fn SlotRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    resource: Resource,
    maximum: Option<i32>,
) -> impl IntoView {
    let resource_id = resource.id;
    let (label, kind) = match resource.kind {
        ResourceKind::SpellSlot { level } => (format!("Level {level}"), format!("spell-{level}")),
        ResourceKind::PactSlot => ("Pact magic".to_owned(), "pact".to_owned()),
        _ => (resource.name.clone(), "other".to_owned()),
    };
    let current = resource.current;
    let recharge = resource.recharge;
    let max_is_expression = matches!(resource.max, Formula::Expr(_));
    let stored_max = match &resource.max {
        Formula::Const(max) => Some(*max),
        Formula::Expr(_) => None,
    };
    let pip_count = maximum.unwrap_or(current.max(0)).clamp(0, 20);
    let filled = current.clamp(0, pip_count);
    let pips = (0..pip_count)
        .map(|index| {
            let is_filled = index < filled;
            view! { <span class="pip" class:filled=is_filled></span> }
        })
        .collect_view();
    let at_max = maximum.is_some_and(|maximum| current >= maximum);
    let can_spend = writable && current > 0;
    let can_restore = writable && !at_max;
    let count = maximum.map_or_else(
        || format!("{current}/?"),
        |maximum| format!("{current}/{maximum}"),
    );
    let edit = writable.then(|| {
        let initial_max = maximum.or(stored_max).unwrap_or(current.max(0)).to_string();
        let initial_current = current.to_string();
        let max_input = RwSignal::new(initial_max);
        let current_input = RwSignal::new(initial_current.clone());
        let recharge_input = RwSignal::new(recharge);
        let save = move |_| {
            let max = (!max_is_expression).then(|| max_input.get());
            let current = (current_input.get() != initial_current).then(|| current_input.get());
            let command = match commands::edit_slot_command(
                entity_id,
                resource_id,
                max.as_deref(),
                current.as_deref(),
                recharge_input.get(),
            ) {
                Ok(command) => command,
                Err(message) => {
                    state.update(|state| state.fail(message));
                    return;
                }
            };
            execute_command(state, command);
        };
        let remove = move |_| {
            execute_command(state, commands::remove_resource_command(entity_id, resource_id));
        };
        view! {
            <details class="row-edit" data-testid="slot-edit">
                <summary>"Edit"</summary>
                <div class="command-form slot-edit">
                    <label class="narrow">
                        <span>{if max_is_expression { "Max (derived)" } else { "Max" }}</span>
                        <input
                            type="number"
                            name="max"
                            data-testid="slot-edit-max"
                            min="0"
                            disabled=max_is_expression
                            prop:value=move || max_input.get()
                            on:input=move |event| max_input.set(event_target_value(&event))
                        />
                    </label>
                    <label class="narrow">
                        <span>"Current"</span>
                        <input
                            type="number"
                            name="current"
                            data-testid="slot-edit-current"
                            min="0"
                            prop:value=move || current_input.get()
                            on:input=move |event| current_input.set(event_target_value(&event))
                        />
                    </label>
                    <label>
                        <span>"Recharge"</span>
                        <select
                            name="recharge"
                            data-testid="slot-edit-recharge"
                            prop:value=move || recharge_value(recharge_input.get())
                            on:change=move |event| {
                                if let Some(parsed) = commands::parse_recharge(&event_target_value(&event)) {
                                    recharge_input.set(parsed);
                                }
                            }
                        >
                            {recharge_options()}
                        </select>
                    </label>
                    <button
                        type="button"
                        data-testid="slot-edit-apply"
                        disabled=move || state.with(|state| state.busy)
                        on:click=save
                    >
                        "Apply"
                    </button>
                    <button
                        type="button"
                        class="danger"
                        data-testid="slot-edit-remove"
                        disabled=move || state.with(|state| state.busy)
                        on:click=remove
                    >
                        "Remove"
                    </button>
                </div>
            </details>
        }
    });
    view! {
        <div class="slot-entry" data-testid="slot-entry" data-kind=kind>
            <div class="slot-row" data-testid="slot-row" data-resource-id=resource_id.to_string()>
                <span class="slot-name">{label}</span>
                <span class="pips" data-testid="slot-pips">{pips}</span>
                <small>{count}</small>
                {if writable {
                    view! {
                        <span class="slot-actions">
                            <button
                                type="button"
                                data-testid="slot-spend"
                                disabled=move || state.with(|state| state.busy) || !can_spend
                                on:click=move |_| execute_command(
                                    state,
                                    CommandDto::SpendResource {
                                        entity: entity_id,
                                        resource: resource_id,
                                        amount: 1,
                                        expected_rev: None,
                                    },
                                )
                            >
                                "-"
                            </button>
                            <button
                                type="button"
                                data-testid="slot-restore"
                                disabled=move || state.with(|state| state.busy) || !can_restore
                                on:click=move |_| execute_command(
                                    state,
                                    CommandDto::RestoreResource {
                                        entity: entity_id,
                                        resource: resource_id,
                                        amount: 1,
                                        expected_rev: None,
                                    },
                                )
                            >
                                "+"
                            </button>
                        </span>
                    }
                    .into_any()
                } else {
                    view! { <span></span> }.into_any()
                }}
            </div>
            {edit}
        </div>
    }
}

#[component]
pub(super) fn SpellRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    spell: SpellEntry,
) -> impl IntoView {
    let id = spell.id;
    let level = spell.level;
    let level_attr = commands::spell_level_value(level);
    let prepared = spell.prepared;
    let reference = spell.reference;
    let stored_name = spell.name.clone();
    let name_input = RwSignal::new(spell.name);
    let level_input = RwSignal::new(commands::spell_level_value(level));
    let prepared_input = RwSignal::new(prepared);
    let badge = reference
        .as_ref()
        .map(|reference| reference.namespace().to_owned());
    let name_view = match reference.clone() {
        Some(reference) => {
            let link = reference.clone();
            view! {
                <button
                    type="button"
                    class="spell-link"
                    data-testid="spell-link"
                    on:click=move |_| open_content(state, link.clone())
                >
                    {stored_name.clone()}
                </button>
            }
            .into_any()
        }
        None => view! { <span data-testid="spell-name">{stored_name.clone()}</span> }.into_any(),
    };
    let prepared_box = if writable {
        let toggle_name = stored_name.clone();
        let toggle_reference = reference.clone();
        view! {
            <input
                type="checkbox"
                prop:checked=prepared
                aria-label="prepared"
                on:change=move |event| {
                    let wanted = event_target_checked(&event);
                    // The row is rebuilt once the server agrees; until then the
                    // box keeps showing the stored value.
                    event_target::<web_sys::HtmlInputElement>(&event).set_checked(prepared);
                    execute_command(
                        state,
                        commands::edit_spell_command(
                            entity_id,
                            id,
                            toggle_name.clone(),
                            toggle_reference.clone(),
                            level,
                            wanted,
                        ),
                    );
                }
            />
        }
        .into_any()
    } else {
        view! { <input type="checkbox" checked=prepared disabled=true aria-label="prepared" /> }
            .into_any()
    };
    let edit = writable.then(|| {
        let save = move |_| {
            let level = match commands::parse_spell_level(&level_input.get()) {
                Ok(level) => level,
                Err(message) => {
                    state.update(|state| state.fail(message));
                    return;
                }
            };
            execute_command(
                state,
                commands::edit_spell_command(
                    entity_id,
                    id,
                    name_input.get(),
                    reference.clone(),
                    level,
                    prepared_input.get(),
                ),
            );
        };
        let remove = move |_| {
            execute_command(state, commands::remove_spell_command(entity_id, id));
        };
        view! {
            <details class="row-edit" data-testid="spell-edit">
                <summary>"Edit"</summary>
                <div class="command-form spell-edit-form">
                    <label class="grow">
                        <span>"Name"</span>
                        <input
                            type="text"
                            name="name"
                            data-testid="spell-edit-name"
                            prop:value=move || name_input.get()
                            on:input=move |event| name_input.set(event_target_value(&event))
                        />
                    </label>
                    <label>
                        <span>"Level"</span>
                        <select
                            name="level"
                            data-testid="spell-edit-level"
                            prop:value=move || level_input.get()
                            on:change=move |event| level_input.set(event_target_value(&event))
                        >
                            {spell_level_options()}
                        </select>
                    </label>
                    <label class="check">
                        <input
                            type="checkbox"
                            name="prepared"
                            data-testid="spell-edit-prepared"
                            prop:checked=move || prepared_input.get()
                            on:change=move |event| prepared_input.set(event_target_checked(&event))
                        />
                        <span>"Prepared"</span>
                    </label>
                    <button
                        type="button"
                        data-testid="spell-edit-apply"
                        disabled=move || state.with(|state| state.busy)
                        on:click=save
                    >
                        "Apply"
                    </button>
                    <button
                        type="button"
                        class="danger"
                        data-testid="spell-edit-remove"
                        disabled=move || state.with(|state| state.busy)
                        on:click=remove
                    >
                        "Remove"
                    </button>
                </div>
            </details>
        }
    });
    view! {
        <li class="spell-row" data-testid="spell-row" data-spell-id=id.to_string() data-level=level_attr>
            {prepared_box}
            {name_view}
            {badge.map(|badge| view! { <span class="badge">{badge}</span> })}
            {edit}
        </li>
    }
}

#[component]
pub(super) fn SpellAddForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    blocks: Memo<Vec<(SpellcastingBlockId, String)>>,
) -> impl IntoView {
    let draft = RwSignal::new(SpellDraft::default());
    let details = NodeRef::<html::Details>::new();
    let first_block = move || blocks.with_untracked(|blocks| blocks.first().map(|(id, _)| *id));
    // The first block to appear becomes the default target; a target that was
    // removed falls back the same way.
    Effect::new(move |_| {
        let known = blocks.with(|blocks| blocks.iter().map(|(id, _)| *id).collect::<Vec<_>>());
        let target = draft.with_untracked(|draft| draft.block);
        if target.is_none_or(|target| !known.contains(&target)) {
            draft.update(|draft| draft.block = known.first().copied());
        }
    });
    let new_block = Memo::new(move |_| draft.with(|draft| draft.block.is_none()));
    let reference = Memo::new(move |_| draft.with(|draft| draft.reference.clone()));
    let query = RwSignal::new(String::new());
    let hits = RwSignal::new(Vec::<ContentSummaryDto>::new());
    let searching = RwSignal::new(false);
    let prefilling = RwSignal::new(false);
    let search = move || {
        if prefilling.get() {
            return;
        }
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
                &endpoint::ReferenceSearch::path(&text, Some(ContentKindDto::Spell), 20),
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
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match draft.get().add_command(entity_id) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(SpellDraft {
                    block: first_block(),
                    ..SpellDraft::default()
                });
                query.set(String::new());
                close_details(details);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let pick = move |id: RefId, name: String| {
        hits.set(Vec::new());
        draft.update(|draft| {
            draft.name = name;
            draft.reference = Some(id.clone());
        });
        prefill_spell(state, draft, prefilling, id);
    };
    let clear_reference = move |_| draft.update(|draft| draft.reference = None);

    view! {
        <details class="row-edit spell-add" data-testid="spell-add" node_ref=details>
            <summary>"Add spell"</summary>
            <form class="command-form" data-testid="spell-add-form" on:submit=submit>
                <div class="spell-search">
                    <input
                        type="search"
                        name="query"
                        data-testid="spell-search"
                        placeholder="Search spells"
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
                        data-testid="spell-search-button"
                        disabled=move || searching.get() || prefilling.get()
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
                                data-testid="spell-hit"
                                on:click=move |_| pick(id.clone(), name.clone())
                            >
                                {hit.name.clone()}
                            </button>
                        }
                    }
                />
                <label class="grow">
                    <span>"Name"</span>
                    <input
                        type="text"
                        name="name"
                        data-testid="spell-name-input"
                        prop:value=move || draft.get().name
                        on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                    />
                </label>
                <label>
                    <span>"Level"</span>
                    <select
                        name="level"
                        data-testid="spell-level"
                        prop:value=move || draft.get().level
                        on:change=move |event| draft.update(|draft| draft.level = event_target_value(&event))
                    >
                        {spell_level_options()}
                    </select>
                </label>
                <label class="check">
                    <input
                        type="checkbox"
                        name="prepared"
                        data-testid="spell-prepared"
                        prop:checked=move || draft.get().prepared
                        on:change=move |event| draft.update(|draft| draft.prepared = event_target_checked(&event))
                    />
                    <span>"Prepared"</span>
                </label>
                <label>
                    <span>"Block"</span>
                    <select
                        name="block"
                        data-testid="spell-block-select"
                        prop:value=move || draft.get().block.map_or_else(|| "new".to_owned(), |block| block.to_string())
                        on:change=move |event| {
                            let value = event_target_value(&event);
                            let block = blocks.with_untracked(|blocks| {
                                blocks
                                    .iter()
                                    .map(|(block, _)| *block)
                                    .find(|block| block.to_string() == value)
                            });
                            draft.update(|draft| draft.block = block);
                        }
                    >
                        <For
                            each=move || blocks.get()
                            key=|(block, _)| *block
                            children=move |(block, label)| {
                                view! {
                                    <option
                                        value=block.to_string()
                                        prop:selected=move || draft.with(|draft| draft.block == Some(block))
                                    >
                                        {label}
                                    </option>
                                }
                            }
                        />
                        <option value="new">"New block"</option>
                    </select>
                </label>
                {move || {
                    if new_block.get() {
                        view! {
                            <div class="field-row">
                                <label>
                                    <span>"Source"</span>
                                    <input
                                        type="text"
                                        name="source"
                                        data-testid="spell-source"
                                        placeholder="Class or feature"
                                        prop:value=move || draft.get().source
                                        on:input=move |event| draft.update(|draft| draft.source = event_target_value(&event))
                                    />
                                </label>
                                <label>
                                    <span>"Ability"</span>
                                    <select
                                        name="ability"
                                        data-testid="spell-ability"
                                        prop:value=move || draft.get().ability.to_string()
                                        on:change=move |event| {
                                            if let Ok(ability) = event_target_value(&event).parse::<Ability>() {
                                                draft.update(|draft| draft.ability = ability);
                                            }
                                        }
                                    >
                                        {ability_options()}
                                    </select>
                                </label>
                            </div>
                        }
                        .into_any()
                    } else {
                        view! { <span></span> }.into_any()
                    }
                }}
                {move || {
                    reference.get()
                        .map(|reference| {
                            view! {
                                <p class="muted" data-testid="spell-reference">
                                    {format!("Source: {}", reference.as_str())}
                                    <button type="button" on:click=clear_reference>"Clear"</button>
                                </p>
                            }
                        })
                }}
                <button
                    type="submit"
                    data-testid="spell-add-button"
                    disabled=move || state.with(|state| state.busy) || prefilling.get()
                >
                    "Add spell"
                </button>
            </form>
        </details>
    }
}

#[component]
pub(super) fn SlotAddForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    details: NodeRef<html::Details>,
) -> impl IntoView {
    let draft = RwSignal::new(SlotDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match draft.get().add_command(entity_id) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(SlotDraft::default());
                close_details(details);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form slot-add" data-testid="slot-add-form" on:submit=submit>
            <label>
                <span>"Kind"</span>
                <select
                    name="kind"
                    data-testid="slot-add-kind"
                    prop:value=move || if matches!(draft.get().kind, SlotKind::PactSlot) { "pact" } else { "spell" }
                    on:change=move |event| {
                        let kind = if event_target_value(&event) == "pact" {
                            SlotKind::PactSlot
                        } else {
                            SlotKind::SpellSlot { level: 1 }
                        };
                        draft.update(|draft| {
                            draft.kind = kind;
                            draft.recharge = kind.recharge();
                        });
                    }
                >
                    <option value="spell">"Spell level"</option>
                    <option value="pact">"Pact magic"</option>
                </select>
            </label>
            {move || match draft.get().kind {
                SlotKind::SpellSlot { level } => view! {
                    <label>
                        <span>"Level"</span>
                        <select
                            name="level"
                            data-testid="slot-add-level"
                            prop:value=level.to_string()
                            on:change=move |event| {
                                if let Ok(level) = event_target_value(&event).parse::<i32>() {
                                    draft.update(|draft| draft.kind = SlotKind::SpellSlot { level });
                                }
                            }
                        >
                            {(1..=9).map(|level| view! { <option value=level.to_string()>{format::spell_level_label(Some(level as u8))}</option> }).collect_view()}
                        </select>
                    </label>
                }.into_any(),
                SlotKind::PactSlot => view! { <span></span> }.into_any(),
            }}
            <label class="narrow">
                <span>"Max"</span>
                <input
                    type="number"
                    name="max"
                    data-testid="slot-add-max"
                    min="0"
                    prop:value=move || draft.get().max
                    on:input=move |event| draft.update(|draft| draft.max = event_target_value(&event))
                />
            </label>
            <label class="narrow">
                <span>"Current"</span>
                <input
                    type="number"
                    name="current"
                    data-testid="slot-add-current"
                    min="0"
                    prop:value=move || draft.get().current
                    on:input=move |event| draft.update(|draft| draft.current = event_target_value(&event))
                />
            </label>
            <label>
                <span>"Recharge"</span>
                <select
                    name="recharge"
                    data-testid="slot-add-recharge"
                    prop:value=move || recharge_value(draft.get().recharge)
                    on:change=move |event| {
                        if let Some(parsed) = commands::parse_recharge(&event_target_value(&event)) {
                            draft.update(|draft| draft.recharge = parsed);
                        }
                    }
                >
                    {recharge_options()}
                </select>
            </label>
            <button type="submit" data-testid="slot-add-button" disabled=move || state.with(|state| state.busy)>
                "Add tracker"
            </button>
        </form>
    }
}

pub(super) fn spell_level_options() -> impl IntoView {
    let levels = (0..=9)
        .map(|level| {
            view! {
                <option value=level.to_string()>
                    {format::spell_level_label(Some(level as u8))}
                </option>
            }
        })
        .collect_view();
    view! {
        <option value="unknown">"Unleveled"</option>
        {levels}
    }
}

pub(super) fn ability_options() -> impl IntoView {
    [
        Ability::Strength,
        Ability::Dexterity,
        Ability::Constitution,
        Ability::Intelligence,
        Ability::Wisdom,
        Ability::Charisma,
    ]
    .into_iter()
    .map(|ability| {
        view! {
            <option value=ability.to_string()>
                {ability.to_string().to_uppercase()}
            </option>
        }
    })
    .collect_view()
}

pub(super) fn recharge_options() -> impl IntoView {
    [
        Recharge::Short,
        Recharge::Long,
        Recharge::Dawn,
        Recharge::Manual,
        Recharge::Never,
    ]
    .into_iter()
    .map(|recharge| {
        view! {
            <option value=recharge_value(recharge)>
                {commands::recharge_label(recharge)}
            </option>
        }
    })
    .collect_view()
}

pub(super) fn recharge_value(recharge: Recharge) -> &'static str {
    match recharge {
        Recharge::Short => "short",
        Recharge::Long => "long",
        Recharge::Dawn => "dawn",
        Recharge::Manual => "manual",
        Recharge::Never => "never",
    }
}

pub(super) fn prefill_spell(
    state: RwSignal<AppState>,
    draft: RwSignal<SpellDraft>,
    prefilling: RwSignal<bool>,
    id: RefId,
) {
    let Some(token) = state.with(|state| state.token.clone()) else {
        return;
    };
    prefilling.set(true);
    spawn_local(async move {
        match http::get::<endpoint::ReferenceEntry>(&endpoint::ReferenceEntry::path(&id), &token)
            .await
        {
            Ok(entry) => {
                if active(state, &token) {
                    draft.update(|draft| {
                        draft.name = entry.name.clone();
                        draft.reference = Some(entry.id.clone());
                        if let Some(spell) = entry.spell() {
                            draft.level = spell.level.to_string();
                        }
                    });
                }
            }
            Err(error) => handle_error(state, &token, &error),
        }
        prefilling.set(false);
    });
}

pub(super) fn resource_max(resource: &Resource, sheet: Option<&SheetViewDto>) -> Option<i32> {
    sheet
        .and_then(|sheet| sheet.sheet.resources.get(&resource.id))
        .and_then(|derived| derived.max)
        .or(match &resource.max {
            Formula::Const(max) => Some(*max),
            Formula::Expr(_) => None,
        })
}
