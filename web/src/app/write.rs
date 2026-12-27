//! Boxes on a sheet that are written in directly, as with a pencil.

use leptos::{ev, html, prelude::*};

use super::state::AppState;

/// A number that turns into a field when pressed.
///
/// Enter or leaving the field writes it, Escape leaves it as it was. Every box
/// takes `12`, `+3` or `-3`; `on_write` says what each means.
#[component]
pub(super) fn WriteBox(
    state: RwSignal<AppState>,
    /// What the box holds, for its tooltip.
    label: &'static str,
    testid: &'static str,
    /// The text while nobody writes.
    #[prop(into)]
    text: Signal<String>,
    /// The number the field starts with.
    #[prop(into)]
    value: Signal<String>,
    /// Whether this person may write here; otherwise it is plain text.
    writable: bool,
    on_write: Callback<String>,
) -> impl IntoView {
    if !writable {
        return view! { <strong data-testid=testid>{move || text.get()}</strong> }.into_any();
    }
    let writing = RwSignal::new(false);
    let input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            // The field exists before it is on the page, where it can take the
            // focus.
            request_animation_frame(move || {
                let _ = input.focus();
                input.select();
            });
        }
    });
    // Closing the field also blurs it, so only the first call counts.
    let finish = move || {
        if !writing.get_untracked() {
            return;
        }
        let written = input
            .get_untracked()
            .map(|input| input.value())
            .unwrap_or_default();
        writing.set(false);
        let written = written.trim();
        if !written.is_empty() && written != value.get_untracked() {
            on_write.run(written.to_owned());
        }
    };
    let on_key = move |event: ev::KeyboardEvent| match event.key().as_str() {
        "Enter" => {
            event.prevent_default();
            finish();
        }
        "Escape" => writing.set(false),
        _ => {}
    };
    let hint = format!("{label}: write a number, or +3 and -3 to change it");
    (move || {
        if writing.get() {
            view! {
                <input
                    type="text"
                    inputmode="numeric"
                    autocomplete="off"
                    class="write-box"
                    data-testid=format!("{testid}-input")
                    aria-label=label
                    node_ref=input
                    prop:value=value.get_untracked()
                    on:keydown=on_key
                    on:blur=move |_| finish()
                />
            }
            .into_any()
        } else {
            view! {
                <button
                    type="button"
                    class="write-box"
                    data-testid=testid
                    title=hint.clone()
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| writing.set(true)
                >
                    {move || text.get()}
                </button>
            }
            .into_any()
        }
    })
    .into_any()
}
