//! Giving items and coins to another sheet.

use leptos::{html, prelude::*};
use localtt_core::types::{EntityId, InventoryEntryId};

use super::{
    api::{execute_command, execute_command_then},
    state::AppState,
};
use crate::{
    editing::COINS,
    giving::{self, Recipient},
};

/// Picks who receives a gift; a single recipient is already picked.
#[component]
fn RecipientSelect(recipients: Memo<Vec<Recipient>>, key: RwSignal<String>) -> impl IntoView {
    view! {
        <select
            data-testid="give-to"
            aria-label="Give to"
            prop:value=move || key.get()
            on:change=move |event| key.set(event_target_value(&event))
        >
            {move || {
                let list = recipients.get();
                let several = list.len() > 1;
                let options = list
                    .into_iter()
                    .map(|recipient| {
                        let value = recipient.key();
                        let selected = key.with_untracked(|key| *key == value);
                        view! { <option value=value selected=selected>{recipient.name}</option> }
                    })
                    .collect_view();
                view! {
                    {several.then(|| view! { <option value="">"To whom?"</option> })}
                    {options}
                }
            }}
        </select>
    }
}

/// The recipient that is picked when the form appears.
fn first_choice(state: RwSignal<AppState>, recipients: Memo<Vec<Recipient>>) -> String {
    let viewer = state.with_untracked(|state| Some(state.campaign.as_ref()?.viewer));
    viewer.map_or_else(String::new, |viewer| {
        recipients.with_untracked(|list| giving::assumed(list, viewer))
    })
}

/// Hands out a prepared item, all of it or a part.
#[component]
pub(super) fn GiveLoot(
    state: RwSignal<AppState>,
    handout: EntityId,
    /// How many there are.
    there: i32,
) -> impl IntoView {
    let qty = RwSignal::new(there.to_string());
    let key = RwSignal::new(String::new());
    let recipients = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                giving::recipients(campaign, &state.entities, handout)
            })
        })
    });
    let none = Memo::new(move |_| recipients.with(Vec::is_empty));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let command = recipients.with_untracked(|list| {
            let to = giving::chosen(list, &key.get_untracked())?;
            giving::give_loot(handout, &qty.get_untracked(), to)
        });
        match command {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let form = move || {
        view! {
            <form class="command-form give-line" data-testid="give-loot" on:submit=submit>
                {(there > 1)
                    .then(|| {
                        view! {
                            <label class="narrow">
                                <span>"How many"</span>
                                <input
                                    type="number"
                                    data-testid="give-qty"
                                    min="1"
                                    max=there.to_string()
                                    prop:value=move || qty.get()
                                    on:input=move |event| qty.set(event_target_value(&event))
                                />
                            </label>
                        }
                    })}
                <RecipientSelect recipients key />
                <button
                    type="submit"
                    data-testid="give-button"
                    disabled=move || state.with(|state| state.busy)
                >
                    "Give"
                </button>
            </form>
        }
    };
    view! {
        <section class="give" data-testid="give-panel">
            <h3>"Give"</h3>
            <Show
                when=move || !none.get()
                fallback=|| {
                    view! {
                        <p class="muted" data-testid="give-empty">
                            "There is nobody to give it to yet."
                        </p>
                    }
                }
            >
                {form}
            </Show>
        </section>
    }
}

/// Gives some or all of one inventory line; nothing without a recipient.
#[component]
pub(super) fn GiveItem(
    state: RwSignal<AppState>,
    source: EntityId,
    entry: InventoryEntryId,
    recipients: Memo<Vec<Recipient>>,
) -> impl IntoView {
    let qty = RwSignal::new("1".to_owned());
    let key = RwSignal::new(first_choice(state, recipients));
    let some = Memo::new(move |_| recipients.with(|list| !list.is_empty()));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let command = recipients.with_untracked(|list| {
            let to = giving::chosen(list, &key.get_untracked())?;
            giving::give_item(source, entry, &qty.get_untracked(), to)
        });
        match command {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    move || {
        some.get().then(|| {
            view! {
                <form class="command-form give-line" data-testid="item-give" on:submit=submit>
                    <label class="narrow">
                        <span>"Give"</span>
                        <input
                            type="number"
                            data-testid="item-give-qty"
                            min="1"
                            prop:value=move || qty.get()
                            on:input=move |event| qty.set(event_target_value(&event))
                        />
                    </label>
                    <RecipientSelect recipients key />
                    <button
                        type="submit"
                        data-testid="item-give-button"
                        disabled=move || state.with(|state| state.busy)
                    >
                        "Give"
                    </button>
                </form>
            }
        })
    }
}

/// Gives coins from the purse; nothing without a recipient.
#[component]
pub(super) fn GiveCoins(
    state: RwSignal<AppState>,
    source: EntityId,
    recipients: Memo<Vec<Recipient>>,
) -> impl IntoView {
    let coins = RwSignal::new(<[String; 5]>::default());
    let key = RwSignal::new(String::new());
    let details = NodeRef::<html::Details>::new();
    let some = Memo::new(move |_| recipients.with(|list| !list.is_empty()));
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let command = recipients.with_untracked(|list| {
            let to = giving::chosen(list, &key.get_untracked())?;
            giving::give_coins(source, &coins.get_untracked(), to)
        });
        match command {
            Ok(command) => execute_command_then(state, command, move || {
                coins.set(Default::default());
                if let Some(details) = details.get_untracked() {
                    details.set_open(false);
                }
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    move || {
        some.get().then(|| {
            view! {
                <details class="row-edit" data-testid="coins-give" node_ref=details>
                    <summary>"Give coins"</summary>
                    <form class="command-form give-line" on:submit=submit>
                        {COINS
                            .into_iter()
                            .enumerate()
                            .map(|(index, label)| {
                                view! {
                                    <label class="narrow">
                                        <span>{label}</span>
                                        <input
                                            type="number"
                                            data-testid=format!("give-{}", label.to_lowercase())
                                            min="0"
                                            prop:value=move || coins.with(|coins| coins[index].clone())
                                            on:input=move |event| {
                                                coins
                                                    .update(|coins| {
                                                        coins[index] = event_target_value(&event);
                                                    });
                                            }
                                        />
                                    </label>
                                }
                            })
                            .collect_view()}
                        <RecipientSelect recipients key />
                        <button
                            type="submit"
                            data-testid="coins-give-button"
                            disabled=move || state.with(|state| state.busy)
                        >
                            "Give"
                        </button>
                    </form>
                </details>
            }
        })
    }
}
