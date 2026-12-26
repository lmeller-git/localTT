//! Rolling dice from the sheet, and the slip that shows the last result.

use leptos::prelude::*;
use localtt_core::types::{Audience, EntityId, StatKey};
use localtt_protocol::{CommandDto, FeedEntryViewDto};

use super::{api::run_task, state::AppState};
use crate::{combat, format};

/// Who sees the next roll. Players follow the campaign default; the DM decides
/// with the switch next to the dice box.
pub(super) fn audience(state: &AppState) -> Option<Audience> {
    state.is_dm().then_some(if state.open_rolls {
        Audience::Public
    } else {
        Audience::RollerAndDm
    })
}

/// Sends a roll and shows its result under `label`.
pub(super) fn roll(state: RwSignal<AppState>, label: String, command: CommandDto) {
    run_task(state, move |sender| async move {
        let applied = sender.send(&command).await?;
        show(state, label, &applied.feed);
        Ok(())
    });
}

/// Shows the roll in a command's feed entries under `label`.
pub(super) fn show(state: RwSignal<AppState>, label: String, feed: &[FeedEntryViewDto]) {
    if let Some(roll) = combat::first_roll(feed) {
        let slip = format::roll_slip(label, roll);
        state.update(|state| state.last_roll = Some(slip));
    }
}

/// Rolls `1d20` with everything the sheet adds to `stat`.
pub(super) fn roll_check(state: RwSignal<AppState>, entity: EntityId, stat: StatKey) {
    let audience = state.with_untracked(audience);
    let label = format::stat_label(&stat);
    roll(state, label, combat::check(entity, stat, audience));
}

/// A value on the sheet that rolls when clicked, or plain text when the
/// person may not roll for this creature.
#[component]
pub(super) fn RollValue(
    state: RwSignal<AppState>,
    /// What the button does, for its tooltip.
    #[prop(into)]
    title: String,
    testid: &'static str,
    on_roll: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    match on_roll {
        Some(on_roll) => view! {
            <button
                type="button"
                class="roll"
                data-testid=testid
                title=title
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| on_roll.run(())
            >
                {children()}
            </button>
        }
        .into_any(),
        None => view! { <span data-testid=testid>{children()}</span> }.into_any(),
    }
}

/// The last roll this person made.
///
/// It lies on top of the page, so it shows wherever a long sheet is scrolled
/// to. It lets clicks through and fades by itself; the feed keeps the roll.
#[component]
pub(super) fn RollSlip(state: RwSignal<AppState>) -> impl IntoView {
    let slip = Memo::new(move |_| state.with(|state| state.last_roll.clone()));
    view! {
        <div class="roll-slip-place" role="status">
            {move || {
                slip.get()
                    .map(|slip| {
                        view! {
                            <div class="roll-slip" data-testid="roll-slip">
                                <span>{slip.label}</span>
                                <strong>{slip.total}</strong>
                                <small>{slip.detail}</small>
                            </div>
                        }
                    })
            }}
        </div>
    }
}
