//! Checking a sheet against the rules.

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::{SheetCheckDto, endpoint};
use wasm_bindgen_futures::spawn_local;

use super::{
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    check::{finding_text, unchecked_text},
    http,
};

/// A button that compares the sheet with the rules, and what it found.
///
/// The result belongs to one version of the sheet, so a change takes it away.
#[component]
pub(super) fn SheetCheck(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let rev = Memo::new(move |_| state.with(|state| state.entity(entity_id).map(|view| view.rev)));
    let found = RwSignal::new(None::<(Option<u64>, SheetCheckDto)>);
    let loading = RwSignal::new(false);
    let check = move |_| {
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        let checked = rev.get_untracked();
        loading.set(true);
        spawn_local(async move {
            let path = endpoint::EntityCheck::path(entity_id);
            let result = http::get::<endpoint::EntityCheck>(&path, &token).await;
            // The sheet can be closed by now.
            let _ = loading.try_set(false);
            if !active(state, &token) {
                return;
            }
            match result {
                Ok(result) => {
                    let _ = found.try_set(Some((checked, result)));
                }
                Err(error) => handle_error(state, &token, &error),
            }
        });
    };
    let result = move || {
        let (checked, result) = found.get()?;
        (checked == rev.get()).then(|| view! { <Findings result /> })
    };
    view! {
        <section class="sheet-check" data-testid="sheet-check">
            <button
                type="button"
                data-testid="check-sheet"
                title="Compares the numbers on this sheet with the rules"
                disabled=move || loading.get()
                on:click=check
            >
                "Check this sheet"
            </button>
            {result}
        </section>
    }
}

/// What a check found, as questions to the reader.
#[component]
fn Findings(result: SheetCheckDto) -> impl IntoView {
    let unchecked = unchecked_text(&result);
    let findings = (!result.findings.is_empty()).then(|| {
        let lines = result
            .findings
            .iter()
            .map(|finding| view! { <li data-testid="finding">{finding_text(finding)}</li> })
            .collect_view();
        view! {
            <p>"This does not match the rules. Is it on purpose?"</p>
            <ul>{lines}</ul>
        }
    });
    let fine = result
        .findings
        .is_empty()
        .then(|| view! { <p>"Everything that was checked adds up."</p> });
    view! {
        <div class="note-box" data-testid="check-result">
            {findings} {fine} {unchecked.map(|text| view! { <p class="muted">{text}</p> })}
        </div>
    }
}
