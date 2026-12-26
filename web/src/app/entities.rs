//! The entity list and the selected document.

use leptos::prelude::*;
use localtt_core::types::{EntityId, HandoutContent, InventoryItem};
use localtt_protocol::{CommandDto, EntityViewBodyDto};

use super::{
    api::{execute_command, select_entity},
    edit::{DeleteButton, EditForm, PageDrafts},
    inventory::ItemName,
    share::SharePanel,
    sheet::StatblockPanel,
    state::AppState,
    text::typed_text,
};
use crate::format;

#[component]
pub(super) fn EntityList(state: RwSignal<AppState>) -> impl IntoView {
    let entries = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .map(|entity| {
                    (
                        entity.id,
                        format::entity_name(entity),
                        format::kind_label(entity.kind),
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    view! {
        <div class="entity-list" data-testid="entity-list">
            <For
                each=move || entries.get()
                key=|entry| entry.clone()
                children=move |(id, name, kind)| {
                    let selected = move || state.with(|state| state.selected) == Some(id);
                    view! {
                        <button
                            type="button"
                            class="entity-row"
                            data-testid="entity-row"
                            data-entity-id=id.to_string()
                            class:selected=selected
                            on:click=move |_| select_entity(state, id)
                        >
                            <span class="entity-name">{name}</span>
                            <span class="entity-kind">{kind}</span>
                        </button>
                    }
                }
            />
        </div>
        {move || {
            if entries.with(Vec::is_empty) {
                view! { <p class="muted" data-testid="entities-empty">"No visible entities."</p> }.into_any()
            } else {
                view! { <div></div> }.into_any()
            }
        }}
    }
}

/// Which body the detail pane shows; the pane is rebuilt only when it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetailBody {
    Statblock,
    Note,
    Handout,
    Hidden,
}

impl From<Option<&EntityViewBodyDto>> for DetailBody {
    fn from(body: Option<&EntityViewBodyDto>) -> Self {
        match body {
            Some(EntityViewBodyDto::Statblock(_)) => Self::Statblock,
            Some(EntityViewBodyDto::Note(_)) => Self::Note,
            Some(EntityViewBodyDto::Handout(_)) => Self::Handout,
            None => Self::Hidden,
        }
    }
}

#[component]
pub(super) fn EntityDetail(state: RwSignal<AppState>) -> impl IntoView {
    let frame = Memo::new(move |_| {
        state.with(|state| {
            state.selected_view().map(|entity| {
                (
                    entity.id,
                    entity.writable,
                    DetailBody::from(entity.body.as_ref()),
                )
            })
        })
    });
    move || {
        let Some((entity_id, writable, body)) = frame.get() else {
            return view! {
                <p class="empty" data-testid="detail-empty">
                    "Select a character to read its sheet."
                </p>
            }
            .into_any();
        };
        view! { <EntityPage state entity_id writable body /> }.into_any()
    }
}

/// One entity as a sheet of paper.
#[component]
fn EntityPage(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    body: DetailBody,
) -> impl IntoView {
    let entity = Memo::new(move |_| state.with(|state| state.entity(entity_id).cloned()));
    let name = move || entity.with(|entity| entity.as_ref().map(format::entity_name));
    let subtitle = move || {
        entity.with(|entity| {
            let entity = entity.as_ref()?;
            let owner = state.with(|state| {
                state.campaign.as_ref().map_or_else(
                    || entity.owner.to_string(),
                    |campaign| format::player_name(entity.owner, &campaign.roster),
                )
            });
            Some(format!("{} / {owner}", format::kind_label(entity.kind)))
        })
    };
    let hidden = Memo::new(move |_| {
        entity.with(|entity| entity.as_ref().map_or(0, |entity| entity.hidden.len()))
    });
    let editable = writable && body != DetailBody::Hidden;
    let editing = RwSignal::new(editable && PageDrafts::holds(entity_id));
    let manages = Memo::new(move |_| state.with(|state| state.manages(entity_id)));
    // A sheet stays usable while its form is open; a page is replaced by it.
    let replaced = move || editing.get() && body != DetailBody::Statblock;
    let paper = match body {
        DetailBody::Statblock => "detail-body paper-sheet",
        DetailBody::Note => "detail-body paper-note",
        DetailBody::Handout => "detail-body paper-letter",
        DetailBody::Hidden => "detail-body",
    };
    let content = match body {
        DetailBody::Statblock => {
            view! { <StatblockPanel state entity_id writable entity /> }.into_any()
        }
        DetailBody::Note => {
            let text = move || {
                entity.with(|entity| match entity.as_ref()?.body.as_ref()? {
                    EntityViewBodyDto::Note(note) => Some(note.text.clone()),
                    _ => None,
                })
            };
            view! {
                <div class="content-text written">
                    {move || text().map(|text| typed_text(state, &text))}
                </div>
            }
            .into_any()
        }
        DetailBody::Handout => {
            let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
            let content = Memo::new(move |_| {
                entity.with(|entity| match entity.as_ref()?.body.as_ref()? {
                    EntityViewBodyDto::Handout(handout) => Some(handout.content.clone()),
                    _ => None,
                })
            });
            (move || match content.get()? {
                HandoutContent::Text { text } => Some(
                    view! { <div class="content-text">{typed_text(state, &text)}</div> }.into_any(),
                ),
                HandoutContent::Item { item } => Some(
                    view! {
                        <p class="written">{format::item_name(&InventoryItem::Inline(item))}</p>
                        {is_dm.get().then(|| view! { <GiveHandoutForm state handout=entity_id /> })}
                    }
                    .into_any(),
                ),
                HandoutContent::Loot { item, qty, unidentified } => {
                    let name = view! { <ItemName state item=item.clone() /> };
                    let text = format::item_text(&item).map(|text| {
                        view! { <div class="content-text">{typed_text(state, &text)}</div> }
                    });
                    let look = unidentified.map(|look| {
                        view! {
                            <p class="muted" data-testid="loot-look">
                                {format!("Players see: {}", look.name)}
                            </p>
                        }
                    });
                    Some(
                        view! {
                            <p data-testid="loot">{name} " x" {qty}</p>
                            {look}
                            {text}
                            {is_dm.get().then(|| view! { <GiveHandoutForm state handout=entity_id /> })}
                        }
                        .into_any(),
                    )
                }
            })
            .into_any()
        }
        DetailBody::Hidden => view! { <p class="muted">"The body is not visible."</p> }.into_any(),
    };

    view! {
        <article
            class=paper
            data-testid="entity-detail"
            data-entity-id=entity_id.to_string()
            data-writable=writable.to_string()
        >
            <header class="detail-head">
                <div>
                    <h2 data-testid="entity-name">{name}</h2>
                    <p class="muted">{subtitle}</p>
                </div>
                <div class="badges">
                    {(!writable).then(|| view! { <span class="badge">"read-only"</span> })}
                    {move || {
                        let hidden = hidden.get();
                        (hidden > 0)
                            .then(|| view! { <span class="badge warning">{hidden} " hidden"</span> })
                    }}
                </div>
            </header>
            <div class="page-actions">
                {move || {
                    (editable && !editing.get())
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    data-testid="edit-button"
                                    on:click=move |_| editing.set(true)
                                >
                                    "Edit"
                                </button>
                            }
                        })
                }}
                {move || {
                    manages.get().then(|| view! { <DeleteButton state entity_id /> })
                }}
            </div>
            {move || manages.get().then(|| view! { <SharePanel state entity_id /> })}
            {move || editing.get().then(|| view! { <EditForm state entity_id editing /> })}
            <div hidden=replaced>{content}</div>
        </article>
    }
}

#[component]
pub(super) fn GiveHandoutForm(state: RwSignal<AppState>, handout: EntityId) -> impl IntoView {
    let recipient = RwSignal::new(0usize);
    let recipients = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| {
                    entity.id != handout
                        && matches!(entity.body, Some(EntityViewBodyDto::Statblock(_)))
                })
                .map(|entity| (entity.id, format::entity_name(entity)))
                .collect::<Vec<_>>()
        })
    });
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let list = recipients.get();
        let Some((recipient_id, _)) = list.get(recipient.get()).or_else(|| list.first()) else {
            state.update(|state| state.fail("there is no statblock to receive the item"));
            return;
        };
        execute_command(
            state,
            CommandDto::GiveHandout {
                handout,
                recipient: *recipient_id,
                expected_rev: None,
            },
        );
    };

    view! {
        <section class="give" data-testid="give-panel">
            <h3>"Give"</h3>
            {move || {
                let list = recipients.get();
                if list.is_empty() {
                    view! { <p class="muted" data-testid="give-empty">"No visible statblock can receive this item."</p> }.into_any()
                } else {
                    view! {
                        <form class="command-form inline" data-testid="give-form" on:submit=submit>
                            <select
                                name="recipient"
                                data-testid="give-recipient"
                                prop:value=move || recipient.get().to_string()
                                on:change=move |event| {
                                    if let Ok(index) = event_target_value(&event).parse() {
                                        recipient.set(index);
                                    }
                                }
                            >
                                {move || {
                                    recipients.get()
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, (_, name))| {
                                            view! {
                                                <option value=index.to_string()>{name}</option>
                                            }
                                        })
                                        .collect_view()
                                }}
                            </select>
                            <button
                                type="submit"
                                data-testid="give-button"
                                disabled=move || state.with(|state| state.busy)
                            >
                                "Give item"
                            </button>
                        </form>
                    }
                    .into_any()
                }
            }}
        </section>
    }
}
