//! Who a document is shared with.

use leptos::prelude::*;
use localtt_core::types::{AclLevel, EntityId, PlayerId, Role};
use localtt_protocol::CommandDto;

use super::{api::execute_command, state::AppState};
use crate::{
    commands::{share_with, shared_level},
    format,
};

/// One access choice: its label and the value tests select it by.
const CHOICES: [(Option<AclLevel>, &str, &str); 3] = [
    (None, "Not shared", "none"),
    (Some(AclLevel::Read), "Can read", "read"),
    (Some(AclLevel::Write), "Can edit", "write"),
];

/// Lets the owner or the DM share a document with the other players.
#[component]
pub(super) fn SharePanel(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    // The DM always has access, and so does the owner.
    let players = Memo::new(move |_| {
        state.with(|state| {
            let owner = state.entity(entity_id).map(|entity| entity.owner);
            state
                .campaign
                .iter()
                .flat_map(|campaign| &campaign.roster)
                .filter(|seat| seat.role == Role::Player && Some(seat.id) != owner)
                .map(|seat| (seat.id, seat.display_name.clone()))
                .collect::<Vec<_>>()
        })
    });
    let level = move |player: PlayerId| {
        state.with(|state| {
            let acl = state.entity(entity_id)?.acl.as_deref()?;
            shared_level(acl, player)
        })
    };
    let summary = move || {
        let names = players
            .get()
            .into_iter()
            .filter(|(player, _)| level(*player).is_some())
            .map(|(_, name)| name)
            .collect::<Vec<_>>();
        if names.is_empty() {
            "Share with...".to_owned()
        } else {
            format!("Shared with {}", names.join(", "))
        }
    };
    let choose = move |player: PlayerId, level: Option<AclLevel>| {
        let command = state.with(|state| {
            let entity = state.entity(entity_id)?;
            Some(CommandDto::SetAcl {
                entity: entity_id,
                acl: share_with(entity.acl.as_deref()?, player, level),
                expected_rev: Some(entity.rev),
            })
        });
        if let Some(command) = command {
            execute_command(state, command);
        }
    };

    // Gifts between players go to a character the player owns, and editing
    // rights alone do not make it theirs.
    let give_to = move |player: PlayerId| {
        execute_command(
            state,
            CommandDto::TransferEntity {
                entity: entity_id,
                recipient: player,
                expected_rev: None,
            },
        );
    };
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let is_sheet = Memo::new(move |_| state.with(|state| state.statblock(entity_id).is_some()));
    let lent = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref()?;
            let owner = state.entity(entity_id)?.owner;
            (state.is_dm() && owner != campaign.viewer).then(|| {
                (
                    campaign.viewer,
                    format::player_name(owner, &campaign.roster),
                )
            })
        })
    });

    view! {
        <details class="share" data-testid="share">
            <summary data-testid="share-summary">{summary}</summary>
            {move || {
                lent.get()
                    .map(|(viewer, owner)| {
                        view! {
                            <div class="share-row" data-testid="share-owner">
                                <span>{format!("{owner} owns this")}</span>
                                <button
                                    type="button"
                                    data-testid="share-take-back"
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=move |_| give_to(viewer)
                                >
                                    "Take back"
                                </button>
                            </div>
                        }
                    })
            }}
            <For
                each=move || players.get()
                key=|player| player.clone()
                children=move |(player, name)| {
                    let label = format!("Access for {name}");
                    view! {
                        <div class="share-row" data-testid="share-row">
                            <span>{name}</span>
                            <div class="choices" role="group" aria-label=label>
                                {CHOICES
                                    .into_iter()
                                    .map(|(choice, label, value)| {
                                        view! {
                                            <button
                                                type="button"
                                                data-testid=format!("share-{value}")
                                                aria-pressed=move || {
                                                    (level(player) == choice).to_string()
                                                }
                                                disabled=move || state.with(|state| state.busy)
                                                on:click=move |_| choose(player, choice)
                                            >
                                                {label}
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                                {move || {
                                    (is_dm.get() && is_sheet.get())
                                        .then(|| {
                                            view! {
                                                <button
                                                    type="button"
                                                    data-testid="share-make-owner"
                                                    title="The sheet becomes theirs; you keep full access"
                                                    disabled=move || state.with(|state| state.busy)
                                                    on:click=move |_| give_to(player)
                                                >
                                                    "Make owner"
                                                </button>
                                            }
                                        })
                                }}
                            </div>
                        </div>
                    }
                }
            />
            {move || {
                players
                    .with(Vec::is_empty)
                    .then(|| view! { <p class="muted">"No other player has a seat yet."</p> })
            }}
        </details>
    }
}
