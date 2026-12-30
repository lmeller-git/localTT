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
    api::{execute_command, execute_command_then, open_content, run_task},
    cast::CastForm,
    detail::ExpandedOnly,
    rolling::{self, RollValue, roll_check},
    session::{active, handle_error},
    state::AppState,
    uses::MaxFields,
};
use crate::{
    commands::{self, SlotDraft, SlotKind, SpellDraft},
    effects::Rolls,
    format,
    http::{self},
    trackers::{self, TrackerLine},
    uses::MaxDraft,
};

/// Folds a form away once its command was applied.
pub(super) fn close_details(details: NodeRef<html::Details>) {
    if let Some(details) = details.get_untracked() {
        details.set_open(false);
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
    let slots = Memo::new(move |_| {
        resources
            .with(|resources| sheet.with(|sheet| trackers::slot_lines(resources, sheet.as_ref())))
    });
    let shown = Memo::new(move |_| {
        writable || !spellcasting.with(Vec::is_empty) || !slots.with(Vec::is_empty)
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
                    <TrackerRows state entity_id writable lines=slots />
                    <ExpandedOnly state>{add_tracker}</ExpandedOnly>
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

/// Rows of boxes for slots, hit dice or other uses.
#[component]
pub(super) fn TrackerRows(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    lines: Memo<Vec<TrackerLine>>,
) -> impl IntoView {
    view! {
        <For
            each=move || lines.get()
            key=|line| line.key
            children=move |line| {
                let key = line.key;
                let row = Memo::new(move |_| {
                    lines.with(|lines| lines.iter().find(|line| line.key == key).cloned())
                });
                move || {
                    row.get().map(|line| view! { <TrackerRow state entity_id writable line /> })
                }
            }
        />
    }
}

/// One row: its boxes, and the count. A click on a filled box spends one; a rest
/// or the edit form gives it back.
#[component]
fn TrackerRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    line: TrackerLine,
) -> impl IntoView {
    let label = line.label();
    let current = line.current();
    let count = line.maximum.map_or_else(
        || format!("{current}/?"),
        |maximum| format!("{current}/{maximum}"),
    );
    let boxes = line
        .boxes()
        .into_iter()
        .map(|filled| {
            if !writable {
                return view! { <span class="pip fixed" class:filled=filled></span> }.into_any();
            }
            if !filled {
                return view! {
                    <span
                        class="pip spent"
                        data-testid="box-spent"
                        title="A rest gives it back, or Edit"
                    ></span>
                }
                .into_any();
            }
            let command = line.spend(entity_id);
            let title = format!("{label}: spend 1");
            view! {
                <button
                    type="button"
                    class="pip filled"
                    data-testid="box-spend"
                    title=title.clone()
                    aria-label=title
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| execute_command(state, command.clone())
                ></button>
            }
            .into_any()
        })
        .collect_view();
    let roll = match line.kind {
        ResourceKind::HitDie { sides } if writable => {
            Some(view! { <HitDieRoll state entity_id line=line.clone() sides /> })
        }
        _ => None,
    };
    let details = line.tracker.clone().filter(|_| writable).map(|resource| {
        let maximum = line.maximum;
        view! {
            <ExpandedOnly state>
                <TrackerEdit state entity_id resource=resource.clone() maximum />
            </ExpandedOnly>
        }
    });
    view! {
        <div class="slot-entry" data-testid="slot-entry" data-kind=line.slug()>
            <div class="slot-row" data-testid="slot-row">
                <span class="slot-name">{line.label()}</span>
                <span class="pips" data-testid="slot-pips">{boxes}</span>
                <small>{count}</small>
                {roll}
            </div>
            {details}
        </div>
    }
}

/// Spends one hit die and heals by it. It asks what the die shows, unless this
/// browser rolls everything by itself.
#[component]
fn HitDieRoll(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    line: TrackerLine,
    sides: i32,
) -> impl IntoView {
    let kind = line.kind;
    let label = format!("Hit die {}", line.label());
    let empty = line.current() <= 0;
    let asks = RwSignal::new(false);
    let shown = RwSignal::new(String::new());
    let spend = Callback::new(move |roll: Option<i32>| {
        let start = line
            .tracker
            .is_none()
            .then(|| line.start(entity_id, line.current()));
        let label = label.clone();
        run_task(state, move |sender| async move {
            if let Some(start) = start {
                sender.send(&start).await?;
            }
            let resource = state.with_untracked(|state| {
                state
                    .statblock(entity_id)?
                    .resources
                    .as_ref()?
                    .iter()
                    .find(|resource| resource.kind == kind)
                    .map(|resource| resource.id)
            });
            let Some(resource) = resource else {
                state.update(|state| state.fail("the hit dice are not tracked"));
                return Ok(());
            };
            let applied = sender
                .send(&CommandDto::SpendHitDie {
                    entity: entity_id,
                    resource,
                    expected_rev: None,
                    roll,
                })
                .await?;
            rolling::show(state, label, &applied.feed);
            Ok(())
        });
    });
    let press = move |_| {
        if state.with_untracked(|state| state.rolls == Rolls::Everything) {
            spend.run(None);
        } else {
            asks.update(|asks| *asks = !*asks);
        }
    };
    let enter = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        match commands::die_shows(sides, &shown.get_untracked()) {
            Ok(number) => spend.run(Some(number)),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let busy = move || state.with(|state| state.busy);
    view! {
        <button
            type="button"
            class="hit-die-spend"
            data-testid="hit-die-spend"
            title="Spends one hit die and heals by it plus Constitution"
            aria-expanded=move || asks.get().to_string()
            disabled=move || empty || busy()
            on:click=press
        >
            "Spend and heal"
        </button>
        <Show when=move || asks.get()>
            <form class="hit-die-form" data-testid="hit-die-form" on:submit=enter>
                <label>
                    <span>{format!("The d{sides} shows")}</span>
                    <input
                        type="number"
                        min="1"
                        max=sides.to_string()
                        data-testid="hit-die-shown"
                        prop:value=move || shown.get()
                        on:input=move |event| shown.set(event_target_value(&event))
                    />
                </label>
                <button type="submit" data-testid="hit-die-enter" disabled=busy>
                    "Enter"
                </button>
                <button
                    type="button"
                    data-testid="hit-die-roll"
                    disabled=busy
                    on:click=move |_| spend.run(None)
                >
                    "Roll"
                </button>
            </form>
        </Show>
    }
}

/// Changes what a stored tracker counts to, or removes it. What is left of it is
/// on the edit form of the sheet.
#[component]
fn TrackerEdit(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    resource: Resource,
    maximum: Option<i32>,
) -> impl IntoView {
    let resource_id = resource.id;
    let recharge = resource.recharge;
    let stored = MaxDraft::read(&resource.max);
    let readable = stored.is_some();
    // Slots and hit dice are counted by the class table, so a number is enough.
    let counted = matches!(
        resource.kind,
        ResourceKind::SpellSlot { .. } | ResourceKind::PactSlot | ResourceKind::HitDie { .. }
    );
    let is_number = matches!(resource.max, Formula::Const(_));
    let calculated = maximum.map_or_else(String::new, |maximum| maximum.to_string());
    let max_draft = RwSignal::new(stored.unwrap_or_default());
    let recharge_input = RwSignal::new(recharge);
    let save = move |_| {
        let max = match readable.then(|| max_draft.get().formula()).transpose() {
            Ok(max) => max,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        let recharge = recharge_input.get();
        execute_command(
            state,
            commands::edit_slot_command(entity_id, resource_id, max, recharge),
        );
    };
    let remove = move |_| {
        execute_command(
            state,
            commands::remove_resource_command(entity_id, resource_id),
        );
    };
    let max_field = if readable && !(counted && is_number) {
        view! { <MaxFields state entity_id draft=max_draft /> }.into_any()
    } else {
        view! {
            <label class="narrow">
                <span>{if readable { "Max" } else { "Max (derived)" }}</span>
                <input
                    type="number"
                    name="max"
                    data-testid="slot-edit-max"
                    min="0"
                    disabled=!readable
                    prop:value=move || {
                        if readable {
                            max_draft.with(|draft| draft.number.clone())
                        } else {
                            calculated.clone()
                        }
                    }
                    on:input=move |event| {
                        max_draft.update(|draft| draft.number = event_target_value(&event))
                    }
                />
            </label>
        }
        .into_any()
    };
    view! {
        <details class="row-edit" data-testid="slot-edit">
            <summary>"Edit"</summary>
            <div class="command-form slot-edit">
                {max_field}
                <RechargeField recharge=recharge_input testid="slot-edit-recharge" full_row=!counted />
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
    let spell_name = spell.name.clone();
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
    let casting = RwSignal::new(false);
    let cast_name = spell_name.clone();
    let cast = writable.then(|| {
        let label = format!("Cast {spell_name}");
        view! {
            <button
                type="button"
                class="spell-cast"
                data-testid="spell-cast"
                aria-label=label
                aria-expanded=move || casting.get().to_string()
                on:click=move |_| casting.update(|open| *open = !*open)
            >
                "Cast"
            </button>
        }
    });
    view! {
        <li class="spell-row" data-testid="spell-row" data-spell-id=id.to_string() data-level=level_attr>
            {prepared_box}
            {name_view}
            {badge.map(|badge| view! { <span class="badge">{badge}</span> })}
            {cast}
            <Show when=move || casting.get()>
                <CastForm state entity_id spell=id name=cast_name.clone() open=casting />
            </Show>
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
                        aria-label="Search spells"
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

/// What gives the uses of a tracker back.
#[component]
pub(super) fn RechargeField(
    recharge: RwSignal<Recharge>,
    testid: &'static str,
    /// Whether it takes a row of the form for itself.
    #[prop(optional)]
    full_row: bool,
) -> impl IntoView {
    view! {
        <label class:full-row=full_row>
            <span>"Recharge"</span>
            <select
                name="recharge"
                data-testid=testid
                prop:value=move || recharge_value(recharge.get())
                on:change=move |event| {
                    if let Some(parsed) = commands::parse_recharge(&event_target_value(&event)) {
                        recharge.set(parsed);
                    }
                }
            >
                {recharge_options()}
            </select>
        </label>
    }
}

fn recharge_options() -> impl IntoView {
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
