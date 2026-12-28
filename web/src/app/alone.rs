//! The client as a character builder, without a server.

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::ErrorResponse;
use wasm_bindgen_futures::spawn_local;

use super::{
    api::select_entity,
    session::{active, load_initial, start_session},
    state::AppState,
    text::typed_text,
};
use crate::{builder, http};

/// Stands for the credential that a server would want. Nobody reads it.
const TOKEN: &str = "builder";

/// Opens the characters of this browser, and follows what another tab does.
pub(super) fn open(state: RwSignal<AppState>) {
    Effect::new(move |_| untrack(move || start_session(state, TOKEN.to_owned())));
    // The browser tells every tab but the one that changed something.
    let elsewhere = window_event_listener(leptos::ev::storage, move |event| {
        let ours = event.key().is_none_or(|key| builder::is_kept(&key));
        if ours && active(state, TOKEN) {
            builder::reopen();
            spawn_local(async move {
                load_initial(state, TOKEN.to_owned()).await;
            });
        }
    });
    on_cleanup(move || elsewhere.remove());
}

/// What the person has to know before they rely on this browser.
pub(super) fn notices(state: RwSignal<AppState>) -> impl IntoView {
    let known = Memo::new(move |_| {
        // Another tab can change this, which loads the characters again.
        state.with(|state| state.entities.len());
        (
            builder::keeps(),
            builder::with(|builder| builder.unreadable()),
        )
    });
    move || {
        let (keeps, unreadable) = known.get();
        let forgets = (!keeps).then_some(
            "This browser does not keep anything for this page. Save your characters as PDFs \
             before you close it."
                .to_owned(),
        );
        let unread = (unreadable > 0).then(|| {
            format!(
                "{unreadable} of the characters in this browser cannot be read here. They stay \
                 where they are: a newer version of this page may open them."
            )
        });
        [forgets, unread]
            .into_iter()
            .flatten()
            .map(|text| view! { <p class="note-box" data-testid="builder-notice">{text}</p> })
            .collect_view()
    }
}

/// Reminds that a change is not in a PDF yet.
pub(super) fn unsaved(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let unsaved = Memo::new(move |_| {
        // Every command and every PDF ends with a change of the state.
        state.with(|state| state.busy);
        builder::with(|builder| builder.is_unsaved(entity_id))
    });
    view! {
        <Show when=move || unsaved.get()>
            <span
                class="badge warning"
                data-testid="unsaved"
                title="Only this browser has the last changes, and it can lose them."
            >
                "not saved as a PDF yet"
            </span>
        </Show>
    }
}

/// Makes a second character to try things out on.
pub(super) fn duplicate(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let copy = move |_| match builder::with(|builder| builder.duplicate(entity_id)) {
        Ok(copy) => spawn_local(async move {
            load_initial(state, TOKEN.to_owned()).await;
            select_entity(state, copy);
        }),
        Err(error) => {
            let error = http::refused(&ErrorResponse::from_engine(&error));
            state.update(|state| state.fail(error.to_string()));
        }
    };
    view! {
        <button
            type="button"
            data-testid="duplicate-button"
            title="A copy to try things out on"
            disabled=move || state.with(|state| state.busy)
            on:click=copy
        >
            "Duplicate"
        </button>
    }
}

/// Fonts inside the page or its PDFs, with whose they are and their licence.
const FONTS: [(&str, &str, &str); 5] = [
    (
        "Mr Eaves Small Caps, Bookinsanity and Scaly Sans",
        "by Solbera, with fixes by Ryrok, Ners and Lucastucious; converted to WOFF2; CC-BY-SA 4.0",
        include_str!("../../fonts/LICENSE-solbera-CC-BY-SA-4.0.txt"),
    ),
    (
        "Alegreya Sans, digits only",
        "by the Alegreya Sans Project Authors; OFL 1.1",
        include_str!("../../fonts/OFL-alegreya-sans.txt"),
    ),
    (
        "Patrick Hand",
        "by Patrick Wagesreiter; OFL 1.1",
        include_str!("../../fonts/OFL-patrick-hand.txt"),
    ),
    (
        "Alegreya Sans, in the PDFs",
        "by the Alegreya Sans Project Authors; OFL 1.1",
        include_str!("../../../crates/localtt-adapter/fonts/OFL-alegreya-sans.txt"),
    ),
    (
        "Alegreya SC, in the PDFs",
        "by the Alegreya Project Authors; OFL 1.1",
        include_str!("../../../crates/localtt-adapter/fonts/OFL-alegreya-sc.txt"),
    ),
];

/// Where the characters are, and whose rules and fonts the page contains.
pub(super) fn about(state: RwSignal<AppState>) -> impl IntoView {
    let sources = Memo::new(move |_| state.with(|state| state.sources.clone()));
    let fonts = FONTS
        .map(|(name, whose, licence)| {
            view! {
                <details>
                    <summary>{name}", "{whose}</summary>
                    <pre>{licence}</pre>
                </details>
            }
        })
        .collect_view();
    view! {
        <details class="panel about" data-testid="about">
            <summary>"About this page"</summary>
            <p>
                "Your characters stay in this browser, and nothing you enter is sent anywhere. A \
                 browser can delete what it keeps, so save your characters as PDFs. This page and \
                 a localtt campaign can open them again."
            </p>
            <h3>"Rules"</h3>
            {move || {
                sources
                    .get()
                    .into_iter()
                    .map(|source| view! { <div>{typed_text(state, &source.attribution)}</div> })
                    .collect_view()
            }}
            <p>"The text was converted for this page; some of it was left out."</p>
            <h3>"Fonts"</h3>
            {fonts}
        </details>
    }
}

#[cfg(test)]
mod tests {
    use gloo_timers::future::TimeoutFuture;
    use leptos::mount::mount_to;
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::{HtmlElement, HtmlInputElement, window};

    use super::super::App;

    /// Waits for an element, which may need a few answers first.
    async fn find(root: &HtmlElement, testid: &str) -> HtmlElement {
        for _ in 0..200 {
            let found = root
                .query_selector(&format!("[data-testid='{testid}']"))
                .expect("the selector is valid");
            if let Some(found) = found {
                return found.unchecked_into();
            }
            TimeoutFuture::new(20).await;
        }
        panic!("{testid} does not appear");
    }

    fn page() -> HtmlElement {
        let body = window()
            .and_then(|window| window.document())
            .and_then(|document| document.body())
            .expect("the test needs a page");
        let root = body
            .owner_document()
            .and_then(|document| document.create_element("div").ok())
            .expect("a mount point");
        body.append_child(&root).expect("the mount point attaches");
        root.unchecked_into()
    }

    #[wasm_bindgen_test]
    async fn a_character_made_without_a_server_is_there_on_the_next_visit() {
        let first = page();
        // Forgotten, because its last answers still arrive after the test.
        mount_to(first.clone(), App).forget();
        find(&first, "first-character").await.click();
        find(&first, "character-by-hand").await.click();
        let name: HtmlInputElement = find(&first, "character-name").await.unchecked_into();
        name.set_value("Aria");
        let typed = web_sys::Event::new("input").expect("an event");
        name.dispatch_event(&typed).expect("the form listens");
        find(&first, "create-character-button").await.click();
        assert_eq!(find(&first, "entity-name").await.inner_text(), "Aria");
        first.remove();

        crate::builder::reopen();
        let next = page();
        mount_to(next.clone(), App).forget();

        assert_eq!(find(&next, "entity-name").await.inner_text(), "Aria");
        assert!(
            next.query_selector("[data-testid='token-input']")
                .is_ok_and(|field| field.is_none())
        );
    }
}
