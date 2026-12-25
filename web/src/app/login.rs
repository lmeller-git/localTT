//! The login form and the join-link prompt.

use leptos::prelude::*;

use super::{
    session::{clear_token, switch_session},
    state::{AppState, Session},
};

#[component]
pub(super) fn JoinPrompt(state: RwSignal<AppState>, token: String) -> impl IntoView {
    let use_link = {
        let token = token.clone();
        Callback::new(move |()| {
            clear_token();
            state.update(|state| state.pending_join = None);
            switch_session(state, token.clone());
        })
    };
    let dismiss = Callback::new(move |()| state.update(|state| state.pending_join = None));

    view! {
        <div class="notice" role="status" data-testid="join-prompt">
            <span>"An invite link was opened. Using it signs out the current session."</span>
            <div class="actions">
                <button type="button" data-testid="join-use" on:click=move |_| use_link.run(())>
                    "Use invite"
                </button>
                <button
                    type="button"
                    data-testid="join-dismiss"
                    on:click=move |_| dismiss.run(())
                >
                    "Dismiss"
                </button>
            </div>
        </div>
    }
}

#[component]
pub(super) fn Login(
    state: RwSignal<AppState>,
    token_input: RwSignal<String>,
    connect: Callback<()>,
) -> impl IntoView {
    let connecting = move || state.with(|state| state.session) == Session::Connecting;
    let error = move || state.with(|state| state.error.clone());

    view! {
        <section class="login" data-testid="login">
            <h1>"local-tt"</h1>
            <p class="muted">
                "Paste your bearer token, an invite link, or read the DM key file."
            </p>
            {move || {
                error()
                    .map(|message| {
                        view! {
                            <div class="error" role="alert" data-testid="login-error">
                                {message}
                            </div>
                        }
                    })
            }}
            <form
                data-testid="login-form"
                on:submit=move |event| {
                    event.prevent_default();
                    connect.run(());
                }
            >
                <label for="token">"Bearer token"</label>
                <input
                    id="token"
                    data-testid="token-input"
                    type="password"
                    autocomplete="off"
                    spellcheck="false"
                    placeholder="64 hex characters or invite link"
                    prop:value=move || token_input.get()
                    on:input=move |event| token_input.set(event_target_value(&event))
                />
                <button type="submit" data-testid="connect-button" disabled=connecting>
                    {move || if connecting() { "Connecting..." } else { "Connect" }}
                </button>
            </form>
        </section>
    }
}
