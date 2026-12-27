//! The forms that make something new.

use leptos::prelude::*;
use localtt_core::types::{ContentRef, PlayerId, Role};
use localtt_protocol::{ContentKindDto, ContentSummaryDto};

use super::{
    api::{execute_command_then, load_content, run_task, search_kind, session_context},
    battle::join_battle,
    creation::{CreationForm, Guide},
    detail::expanded,
    import::FillFromPdf,
    inventory::ItemFields,
    links::{CLASS_NOTE, LinkField},
    state::AppState,
    text::LinkHint,
};
use crate::{
    combat::{CreatureDraft, QuickPlayerDraft, Seat},
    commands::{CharacterDraft, ItemDraft, LootDraft, PageDraft},
    format,
};

/// One labelled input bound to a field of a draft.
#[component]
pub(super) fn DraftField<D>(
    draft: RwSignal<D>,
    label: &'static str,
    testid: &'static str,
    #[prop(default = "text")] kind: &'static str,
    #[prop(optional, into)] placeholder: String,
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
pub(super) fn QuickPlayerForm(state: RwSignal<AppState>) -> impl IntoView {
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
                match joins {
                    Some(hide) => {
                        join_battle(state, &sender, &group, hide.get_untracked()).await?;
                    }
                    None => close(state),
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

/// A new note, or a letter to read aloud or hand over.
#[component]
pub(super) fn PageForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(PageDraft::default());
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        match draft.get_untracked().command(actor, &ruleset) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(PageDraft::default());
                close(state);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="page-form" on:submit=submit>
            <DraftField draft label="Title" testid="page-name" read=|d| &d.name write=|d| &mut d.name />
            <label>
                <span>"Text"</span>
                <textarea
                    name="page_text"
                    data-testid="page-text"
                    rows="6"
                    prop:value=move || draft.with(|draft| draft.text.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.text = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <LinkHint />
            <Show when=move || is_dm.get()>
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="page-letter"
                        prop:checked=move || draft.with(|draft| draft.letter)
                        on:change=move |event| {
                            draft.update(|draft| draft.letter = event_target_checked(&event));
                        }
                    />
                    <span>"Looks like a letter"</span>
                </label>
            </Show>
            <Readers state draft read=|d| &d.readers write=|d| &mut d.readers />
            <button
                type="submit"
                class="primary"
                data-testid="create-page-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Create page"
            </button>
        </form>
    }
}

/// An item prepared to be given to a sheet or shown to players.
#[component]
pub(super) fn ItemForm(state: RwSignal<AppState>) -> impl IntoView {
    let draft = RwSignal::new(LootDraft::default());
    let item = RwSignal::new(ItemDraft::default());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        let command = draft
            .get_untracked()
            .command(&item.get_untracked(), actor, &ruleset);
        match command {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(LootDraft::default());
                item.set(ItemDraft::default());
                close(state);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="item-form" on:submit=submit>
            <div class="command-form inventory-add">
                <ItemFields state draft=item />
            </div>
            <DraftField
                draft
                label="Title (optional)"
                testid="loot-name"
                read=|d| &d.name
                write=|d| &mut d.name
            />
            <Readers state draft read=|d| &d.readers write=|d| &mut d.readers />
            <button
                type="submit"
                class="primary"
                data-testid="create-item-button"
                disabled=move || state.with(|state| state.busy)
            >
                "Create item"
            </button>
        </form>
    }
}

/// Who may read a new paper from the start.
#[component]
fn Readers<D>(
    state: RwSignal<AppState>,
    draft: RwSignal<D>,
    read: fn(&D) -> &Vec<PlayerId>,
    write: fn(&mut D) -> &mut Vec<PlayerId>,
) -> impl IntoView
where
    D: Send + Sync + 'static,
{
    let players = Memo::new(move |_| {
        state.with(|state| {
            state
                .campaign
                .iter()
                .flat_map(|campaign| {
                    campaign
                        .roster
                        .iter()
                        .filter(|seat| seat.role == Role::Player && seat.id != campaign.viewer)
                })
                .map(|seat| (seat.id, seat.display_name.clone()))
                .collect::<Vec<_>>()
        })
    });
    let some = Memo::new(move |_| players.with(|players| !players.is_empty()));
    view! {
        <Show when=move || some.get()>
            <fieldset class="readers" data-testid="readers">
                <legend>"Share it right away with"</legend>
                <For
                    each=move || players.get()
                    key=|player| player.clone()
                    children=move |(player, name)| {
                        view! {
                            <label class="check">
                                <input
                                    type="checkbox"
                                    data-testid="reader"
                                    prop:checked=move || {
                                        draft.with(|draft| read(draft).contains(&player))
                                    }
                                    on:change=move |event| {
                                        let on = event_target_checked(&event);
                                        draft
                                            .update(|draft| {
                                                let readers = write(draft);
                                                readers.retain(|reader| *reader != player);
                                                if on {
                                                    readers.push(player);
                                                }
                                            });
                                    }
                                />
                                <span>{name}</span>
                            </label>
                        }
                    }
                />
            </fieldset>
        </Show>
    }
}

/// Closes the form after it did its job.
fn close(state: RwSignal<AppState>) {
    state.update(|state| state.popover = None);
}

#[component]
pub(super) fn CharacterForm(state: RwSignal<AppState>) -> impl IntoView {
    // Both ways keep what was entered while the other one shows.
    let guide = Guide::new(state);
    let draft = RwSignal::new(CharacterDraft::default());
    let by_hand = RwSignal::new(false);
    let expanded = expanded(state);
    let way = move |to: bool, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (by_hand.get() == to).to_string()
                on:click=move |_| by_hand.set(to)
            >
                {label}
            </button>
        }
    };
    view! {
        <FillFromPdf state />
        <Show when=move || expanded.get()>
            <div class="choices wrap" role="group" aria-label="How to make the character">
                {way(false, "Step by step", "character-guided")}
                {way(true, "By hand", "character-by-hand")}
            </div>
        </Show>
        <Show
            when=move || expanded.get() && !by_hand.get()
            fallback=move || view! { <QuickCharacterForm state draft /> }
        >
            <CreationForm guide />
        </Show>
    }
}

/// The few numbers a sheet needs, for somebody who writes the rest by hand.
#[component]
fn QuickCharacterForm(state: RwSignal<AppState>, draft: RwSignal<CharacterDraft>) -> impl IntoView {
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some((actor, ruleset)) = session_context(state) else {
            state.update(|state| state.fail("the campaign is not loaded"));
            return;
        };
        match draft.get().command(actor, &ruleset) {
            Ok(command) => execute_command_then(state, command, move || {
                draft.set(CharacterDraft::default());
                close(state);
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
            <LinkField
                state
                label="Class"
                kind=ContentKindDto::Class
                note=CLASS_NOTE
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
