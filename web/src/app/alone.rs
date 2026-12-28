//! The client as a character builder, without a server.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    session::{active, load_initial, start_session},
    state::AppState,
};
use crate::builder;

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
