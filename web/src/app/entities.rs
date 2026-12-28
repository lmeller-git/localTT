//! One open document: a sheet or a paper.

use leptos::prelude::*;
use localtt_core::types::{EntityId, EntityKind, HandoutContent, InventoryItem, Profile};
use localtt_protocol::{CommandDto, EntityViewBodyDto};

use super::{
    alone,
    api::{execute_command, select_entity},
    edit::{DeleteButton, EditForm, PageDrafts},
    export::{LeftOutList, SavePdf},
    files::FileSection,
    import::ImportList,
    inventory::ItemName,
    level_up::LevelUpForm,
    merge::UpdateForm,
    share::SharePanel,
    sheet::StatblockPanel,
    state::{AppState, is_paper},
    text::{entity_text, typed_text},
};
use crate::{BUILDER, format};

/// A player's sheets side by side, when there is more than one to pick from.
#[component]
pub(super) fn SheetTabs(state: RwSignal<AppState>) -> impl IntoView {
    let sheets = Memo::new(move |_| {
        state.with(|state| {
            state
                .entities
                .iter()
                .filter(|entity| !is_paper(entity.kind))
                .map(|entity| (entity.id, format::entity_name(entity)))
                .collect::<Vec<_>>()
        })
    });
    let open = Memo::new(move |_| state.with(AppState::sheet_id));
    let choice = Memo::new(move |_| {
        let count = sheets.with(Vec::len);
        count > 1 || (count == 1 && open.get().is_none())
    });
    view! {
        <Show when=move || choice.get()>
            <div class="sheet-tabs" data-testid="entity-list">
                <For
                    each=move || sheets.get()
                    key=|sheet| sheet.clone()
                    children=move |(id, name)| {
                        view! {
                            <button
                                type="button"
                                class="tab"
                                data-testid="entity-row"
                                data-entity-id=id.to_string()
                                aria-current=move || (open.get() == Some(id)).then_some("true")
                                on:click=move |_| select_entity(state, id)
                            >
                                {name}
                            </button>
                        }
                    }
                />
            </div>
        </Show>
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
pub(super) fn EntityDetail(
    state: RwSignal<AppState>,
    /// The document to show.
    id: Memo<Option<EntityId>>,
) -> impl IntoView {
    let frame = Memo::new(move |_| {
        let id = id.get()?;
        state.with(|state| {
            state.entity(id).map(|entity| {
                (
                    entity.id,
                    entity.writable,
                    DetailBody::from(entity.body.as_ref()),
                )
            })
        })
    });
    move || {
        frame.get().map(
            |(entity_id, writable, body)| view! { <EntityPage state entity_id writable body /> },
        )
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
            if BUILDER {
                return Some(format::kind_label(entity.kind).to_owned());
            }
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
    let levelling = RwSignal::new(false);
    let levels = Memo::new(move |_| {
        writable
            && state.with(|state| {
                state.statblock(entity_id).is_some_and(|stats| {
                    let lines = stats.levels.as_deref().unwrap_or_default();
                    stats.profile == Some(Profile::Character)
                        && lines.iter().map(|line| line.level).sum::<i32>() < 20
                })
            })
    });
    let manages = Memo::new(move |_| state.with(|state| state.manages(entity_id)));
    // A PDF holds the whole sheet, so it is only for someone who can read it.
    let savable = Memo::new(move |_| {
        body == DetailBody::Statblock
            && entity.with(|entity| {
                entity
                    .as_ref()
                    .is_some_and(|entity| entity.kind == EntityKind::Pc && entity.hidden.is_empty())
            })
    });
    let left_out = RwSignal::new(None);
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
                    {move || text().map(|text| entity_text(state, entity_id, text))}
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
                    view! { <div class="content-text">{entity_text(state, entity_id, text)}</div> }.into_any(),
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
                    <h2
                        data-testid="entity-name"
                        hidden=move || editing.get() && body == DetailBody::Statblock
                    >{name}</h2>
                    <p class="muted">{subtitle}</p>
                </div>
                <div class="badges">
                    {alone::unsaved(state, entity_id)}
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
                <Show when=move || levels.get() && !editing.get() && !levelling.get()>
                    <button
                        type="button"
                        data-testid="level-up-button"
                        on:click=move |_| levelling.set(true)
                    >
                        "Level up"
                    </button>
                </Show>
                <Show when=move || savable.get() && !editing.get()>
                    <SavePdf state entity_id left_out />
                    {alone::duplicate(state, entity_id)}
                </Show>
                {move || {
                    manages.get().then(|| view! { <DeleteButton state entity_id /> })
                }}
            </div>
            {move || {
                (manages.get() && !BUILDER).then(|| view! { <SharePanel state entity_id /> })
            }}
            <LeftOutList left_out />
            <ImportList state entity_id />
            <UpdateForm state entity_id />
            <Show when=move || levelling.get() && !editing.get()>
                <LevelUpForm state entity_id open=levelling />
            </Show>
            {move || editing.get().then(|| view! { <EditForm state entity_id editing /> })}
            <div hidden=move || editing.get()>{content}</div>
            {(body != DetailBody::Hidden && !BUILDER)
                .then(|| view! { <FileSection state entity_id writable entity editing /> })}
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
                                aria-label="Who gets it"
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
