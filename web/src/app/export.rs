//! Saving a character as a PDF, and the list of what it leaves out.

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::LeftOutDto;

use super::{api::run_task, state::AppState, text::save_file};
use crate::{
    export::{file_name, left_out_lines},
    format,
};

/// Saves the character as a PDF. `left_out` gets what is not in it.
#[component]
pub(super) fn SavePdf(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    left_out: RwSignal<Option<LeftOutDto>>,
) -> impl IntoView {
    let save = move |_| {
        let name = state.with_untracked(|state| state.entity(entity_id).map(format::entity_name));
        run_task(state, move |sender| async move {
            let (pdf, missing) = sender.character_pdf(entity_id).await?;
            save_file(pdf, &file_name(&name.unwrap_or_default()));
            // The page can be closed by now.
            let _ = left_out.try_set(Some(missing));
            Ok(())
        });
    };
    view! {
        <button
            type="button"
            data-testid="save-pdf"
            title="A sheet to print. localtt can open it again."
            disabled=move || state.with(|state| state.busy)
            on:click=save
        >
            "Save as PDF"
        </button>
    }
}

/// Says what the saved PDF leaves out, if anything.
#[component]
pub(super) fn LeftOutList(left_out: RwSignal<Option<LeftOutDto>>) -> impl IntoView {
    move || {
        let lines = left_out.with(|left_out| left_out.as_ref().map(left_out_lines))?;
        (!lines.is_empty()).then(|| {
            view! {
                <section class="note-box import-notes" data-testid="left-out">
                    <h3>"Not in the PDF"</h3>
                    <ul>
                        {lines.into_iter().map(|line| view! { <li>{line}</li> }).collect_view()}
                    </ul>
                    <div class="actions">
                        <button
                            type="button"
                            data-testid="left-out-done"
                            on:click=move |_| left_out.set(None)
                        >
                            "Done"
                        </button>
                    </div>
                </section>
            }
        })
    }
}
