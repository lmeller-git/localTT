//! The chat: reading, writing and noticing messages.

use std::collections::BTreeSet;

use leptos::{ev, html, prelude::*};
use localtt_core::types::{ChatMessageId, EntityId, PlayerId};
use localtt_protocol::{ChatCursorDto, endpoint};
use wasm_bindgen_futures::spawn_local;
use web_sys::window;

use super::{
    api::execute_command_then,
    session::{active, handle_error},
    state::AppState,
    text::typed_text,
};
use crate::{
    chat::{self, ChatLine, VoiceChoice},
    http,
    url::Screen,
};

/// How many messages one request asks for.
const PAGE: usize = 100;

/// Where a browser keeps the last message that a seat has read.
fn read_key(viewer: PlayerId) -> String {
    format!("localtt.chat-read.{viewer}")
}

fn stored_read(viewer: PlayerId) -> Option<ChatMessageId> {
    let storage = window()?.local_storage().ok()??;
    let read = storage.get_item(&read_key(viewer)).ok()??;
    read.parse().ok().map(ChatMessageId::new)
}

fn store_read(viewer: PlayerId, read: ChatMessageId) {
    if let Some(storage) = window().and_then(|window| window.local_storage().ok().flatten()) {
        let _ = storage.set_item(&read_key(viewer), &read.get().to_string());
    }
}

/// Loads the newest messages, after signing in or an outage.
pub(super) async fn load_chat(state: RwSignal<AppState>, token: String) {
    let path = endpoint::Chat::path(ChatCursorDto::Latest, PAGE);
    loop {
        let asked = state.with_untracked(|state| state.chat.next());
        let page = match http::get::<endpoint::Chat>(&path, &token).await {
            Ok(page) if active(state, &token) => page,
            Ok(_) => return,
            Err(error) => return handle_error(state, &token, &error),
        };
        // Asked again when a message arrived in the meantime.
        if state.try_update(|state| state.chat.restart(asked, page)) != Some(false) {
            return state.update(find_place);
        }
    }
}

/// Finds out how far this seat has read.
fn find_place(state: &mut AppState) {
    let Some(viewer) = state.viewer() else {
        return;
    };
    let newest = state.chat.messages.last().map(|message| message.id);
    let stored = stored_read(viewer);
    state.chat_read = state.chat_read.max(stored).min(newest);
    // A campaign from a backup counts from an earlier number again.
    if stored > newest {
        store_read(viewer, newest.unwrap_or_else(|| ChatMessageId::new(0)));
    }
}

/// Loads what was said since the last message here, and points it out.
pub(super) async fn refresh_chat(state: RwSignal<AppState>, token: String) {
    loop {
        let cursor = state.with_untracked(|state| state.chat.next());
        if cursor == ChatCursorDto::Latest {
            return load_chat(state, token).await;
        }
        let path = endpoint::Chat::path(cursor, PAGE);
        let page = match http::get::<endpoint::Chat>(&path, &token).await {
            Ok(page) if active(state, &token) => page,
            Ok(_) => return,
            Err(error) => return handle_error(state, &token, &error),
        };
        let more = page.more;
        state.update(|state| state.hear(page));
        if !more {
            return;
        }
    }
}

/// Loads the messages before the first one here.
fn load_earlier(state: RwSignal<AppState>) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    let cursor = state.with_untracked(|state| state.chat.before());
    let path = endpoint::Chat::path(cursor, PAGE);
    spawn_local(async move {
        match http::get::<endpoint::Chat>(&path, &token).await {
            Ok(page) if active(state, &token) => {
                state.update(|state| state.chat.look_back(cursor, page));
            }
            Ok(_) => {}
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// The messages, newest first, as the person reads them.
fn lines(state: &AppState) -> Vec<ChatLine> {
    let Some(campaign) = &state.campaign else {
        return Vec::new();
    };
    let messages = state.chat.messages.iter().rev();
    messages
        .map(|message| chat::line(message, campaign.viewer, &campaign.roster))
        .collect()
}

/// What an answer changes in the form.
#[derive(Clone, Copy)]
struct Form {
    /// Who hears it; `None` for the whole table.
    whom: RwSignal<Option<BTreeSet<PlayerId>>>,
    /// Where the text is written.
    text: NodeRef<html::Textarea>,
}

/// The screen: a form and the messages under it.
#[component]
pub(super) fn TalkScreen(state: RwSignal<AppState>) -> impl IntoView {
    let shown = Memo::new(move |_| state.with(|state| state.screen == Screen::Talk));
    let newest = Memo::new(move |_| {
        state.with(|state| state.chat.messages.last().map(|message| message.id))
    });
    Effect::new(move |_| {
        let (true, Some(newest)) = (shown.get(), newest.get()) else {
            return;
        };
        state.update(|state| state.chat_read = Some(newest));
        if let Some(viewer) = state.with_untracked(AppState::viewer) {
            store_read(viewer, newest);
        }
    });
    let form = Form {
        whom: RwSignal::new(None),
        text: NodeRef::new(),
    };
    let lines = Memo::new(move |_| state.with(lines));
    let earlier = Memo::new(move |_| state.with(|state| state.chat.earlier));
    let inspected = Memo::new(move |_| state.with(|state| state.chat.inspected));
    view! {
        <section class="panel talk" data-testid="talk-panel">
            <header class="screen-head">
                <h2>"Talk"</h2>
            </header>
            <Show when=move || inspected.get()>
                <p class="muted" data-testid="talk-inspected">
                    "This server runs with diagnostics, so the DM can read every whisper."
                </p>
            </Show>
            <TalkForm state form />
            <div role="log" aria-label="Messages, newest first" data-testid="talk-lines">
                <For each=move || lines.get() key=|line| line.clone() let:line>
                    <TalkLine state line form />
                </For>
            </div>
            <Show when=move || lines.with(Vec::is_empty)>
                <p class="muted" data-testid="talk-empty">"Nobody has said anything yet."</p>
            </Show>
            <Show when=move || earlier.get()>
                <button
                    type="button"
                    data-testid="talk-earlier"
                    on:click=move |_| load_earlier(state)
                >
                    "Earlier messages"
                </button>
            </Show>
        </section>
    }
}

#[component]
fn TalkLine(state: RwSignal<AppState>, line: ChatLine, form: Form) -> impl IntoView {
    let ChatLine {
        id,
        speaker,
        person,
        whisper,
        time,
        text,
        answer,
    } = line;
    let whispered = whisper.is_some();
    let answer = (!answer.is_empty()).then(|| {
        view! {
            <button
                type="button"
                data-testid="talk-answer"
                on:click=move |_| {
                    form.whom.set(Some(answer.clone()));
                    if let Some(text) = form.text.get_untracked() {
                        let _ = text.focus();
                    }
                }
            >
                "Answer"
            </button>
        }
    });
    view! {
        <article
            class="talk-line"
            class:whisper=whispered
            data-testid="talk-line"
            data-message-id=id.get().to_string()
        >
            <header>
                <strong data-testid="talk-speaker">{speaker}</strong>
                {person.map(|person| view! { <small data-testid="talk-person">{person}</small> })}
                {whisper
                    .map(|whisper| {
                        view! { <em data-testid="talk-whisper">{whisper}</em> }
                    })}
                <small class="muted">{time}</small>
                {answer}
            </header>
            <div class="written" data-testid="talk-text">{typed_text(state, &text)}</div>
        </article>
    }
}

/// Who speaks, to whom, and what.
#[component]
fn TalkForm(state: RwSignal<AppState>, form: Form) -> impl IntoView {
    let Form { whom, text } = form;
    let picked = RwSignal::new(VoiceChoice::Own);
    let name = RwSignal::new(String::new());
    let draft = RwSignal::new(String::new());
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let speakers = Memo::new(move |_| state.with(|state| chat::speakers(&state.entities)));
    // A creature can be gone or change hands while it is picked.
    let voice = Memo::new(move |_| match picked.get() {
        VoiceChoice::Creature(id)
            if speakers.with(|speakers| !speakers.iter().any(|(known, _)| *known == id)) =>
        {
            VoiceChoice::Own
        }
        voice => voice,
    });
    let send = move || {
        let command = chat::say_command(
            voice.get_untracked(),
            &name.get_untracked(),
            whom.get_untracked(),
            &draft.get_untracked(),
        );
        match command {
            Ok(command) => {
                let sent = draft.get_untracked();
                execute_command_then(state, command, move || {
                    // What was typed while it was on its way stays.
                    if draft.with_untracked(|draft| *draft == sent) {
                        draft.set(String::new());
                    }
                });
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form
            class="command-form talk-form"
            data-testid="talk-form"
            on:submit=move |event| {
                event.prevent_default();
                send();
            }
        >
            <div class="field-row">
                <label>
                    <span>"Speak as"</span>
                    <select
                        data-testid="talk-voice"
                        prop:value=move || voice.get().value()
                        on:change=move |event| {
                            if let Some(voice) = VoiceChoice::parse(&event_target_value(&event)) {
                                picked.set(voice);
                            }
                        }
                    >
                        {move || voice_options(voice, speakers.get(), is_dm.get())}
                    </select>
                </label>
                <Show when=move || voice.get() == VoiceChoice::Name>
                    <label>
                        <span>"Name"</span>
                        <input
                            type="text"
                            data-testid="talk-name"
                            prop:value=move || name.get()
                            on:input=move |event| name.set(event_target_value(&event))
                        />
                    </label>
                </Show>
                <label>
                    <span>"To"</span>
                    <select
                        data-testid="talk-to"
                        prop:value=move || whom.with(|whom| to_value(whom.is_some()))
                        on:change=move |event| {
                            let some = event_target_value(&event) == to_value(true);
                            whom.set(some.then(BTreeSet::new));
                        }
                    >
                        <option value=to_value(false)>"Everyone at the table"</option>
                        <option value=to_value(true)>"Only some people"</option>
                    </select>
                </label>
            </div>
            <Show when=move || whom.with(Option::is_some)>
                <Listeners state whom />
            </Show>
            <label>
                <span>"Message"</span>
                <textarea
                    node_ref=text
                    rows="3"
                    data-testid="talk-text-box"
                    title="Enter sends it, Shift and Enter start a new line"
                    prop:value=move || draft.get()
                    on:input=move |event| draft.set(event_target_value(&event))
                    on:keydown=move |event: ev::KeyboardEvent| {
                        if event.key() == "Enter" && !event.shift_key() && !event.is_composing() {
                            event.prevent_default();
                            send();
                        }
                    }
                ></textarea>
            </label>
            <button
                type="submit"
                class="primary"
                data-testid="talk-send"
                disabled=move || state.with(|state| state.busy)
            >
                {move || if whom.with(Option::is_some) { "Whisper" } else { "Say" }}
            </button>
        </form>
    }
}

/// The value of an option of "To".
const fn to_value(some: bool) -> &'static str {
    if some { "some" } else { "table" }
}

fn voice_options(
    voice: Memo<VoiceChoice>,
    speakers: Vec<(EntityId, String)>,
    is_dm: bool,
) -> impl IntoView {
    let creatures = speakers
        .into_iter()
        .map(|(id, name)| (VoiceChoice::Creature(id), name));
    let own = (VoiceChoice::Own, "Yourself".to_owned());
    let typed = is_dm.then(|| (VoiceChoice::Name, "Another name...".to_owned()));
    [own]
        .into_iter()
        .chain(typed)
        .chain(creatures)
        .map(|(choice, label)| {
            let selected = voice.get_untracked() == choice;
            view! { <option value=choice.value() selected=selected>{label}</option> }
        })
        .collect_view()
}

/// The people to tick for a whisper.
#[component]
fn Listeners(
    state: RwSignal<AppState>,
    whom: RwSignal<Option<BTreeSet<PlayerId>>>,
) -> impl IntoView {
    let people = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                chat::listeners(campaign.viewer, &campaign.roster, &state.entities)
            })
        })
    });
    // Whoever left can hear nothing any more.
    Effect::new(move |_| {
        let here: BTreeSet<_> = people.with(|people| people.iter().map(|(id, _)| *id).collect());
        if whom.with_untracked(|whom| whom.as_ref().is_some_and(|whom| !whom.is_subset(&here))) {
            whom.update(|whom| {
                whom.iter_mut()
                    .for_each(|whom| whom.retain(|id| here.contains(id)))
            });
        }
    });
    view! {
        <div class="talk-people" data-testid="talk-people" role="group" aria-label="Who hears it">
            <For each=move || people.get() key=|person| person.clone() let:person>
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="talk-person-box"
                        prop:checked=move || {
                            whom.with(|whom| whom.as_ref().is_some_and(|whom| whom.contains(&person.0)))
                        }
                        on:change=move |event| {
                            let hears = event_target_checked(&event);
                            whom.update(|whom| {
                                let whom = whom.get_or_insert_default();
                                if hears {
                                    whom.insert(person.0);
                                } else {
                                    whom.remove(&person.0);
                                }
                            });
                        }
                    />
                    <span>{person.1}</span>
                </label>
            </For>
            <Show when=move || people.with(Vec::is_empty)>
                <p class="muted">"Nobody else is in the campaign yet."</p>
            </Show>
        </div>
    }
}

/// A new message while another screen shows. It fades like the slip of a roll.
#[component]
pub(super) fn TalkSlip(state: RwSignal<AppState>) -> impl IntoView {
    let slip = Memo::new(move |_| {
        state.with(|state| {
            let slip = state.chat_slip.clone()?;
            (state.screen != Screen::Talk && Some(slip.0) > state.chat_read).then_some(slip)
        })
    });
    view! {
        <div class="talk-slip-place" role="status">
            <For each=move || slip.get() key=|(id, _)| *id let:slip>
                <div class="roll-slip talk-slip" data-testid="talk-slip">{slip.1}</div>
            </For>
        </div>
    }
}

/// Every message of everybody, for the DM of a server that runs to debug.
#[component]
pub(super) fn ChatInspector(state: RwSignal<AppState>) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state.with(|state| {
            let roster = state.campaign.as_ref().map(|campaign| &campaign.roster)?;
            let log = state.inspection.as_ref()?;
            let messages = log.messages.iter().rev();
            let lines: Vec<_> = messages
                .map(|message| (message.id, chat::inspected(message, roster)))
                .collect();
            Some((lines, log.earlier))
        })
    });
    let shown = move || lines.with(Option::is_some);
    view! {
        <Show when=shown>
            <h3>"Every message, whispers included"</h3>
            <ol class="debug-ring" data-testid="chat-inspection">
                <For
                    each=move || lines.get().map(|(lines, _)| lines).unwrap_or_default()
                    key=|line| line.clone()
                    let:line
                >
                    <li data-testid="chat-inspection-line">{line.1}</li>
                </For>
            </ol>
            <Show when=move || lines.with(|lines| lines.as_ref().is_some_and(|(_, more)| *more))>
                <button
                    type="button"
                    data-testid="chat-inspection-earlier"
                    on:click=move |_| inspect_chat(state, true)
                >
                    "Earlier messages"
                </button>
            </Show>
        </Show>
    }
}

/// Loads the newest messages of everybody, or some before those that are here.
pub(super) fn inspect_chat(state: RwSignal<AppState>, earlier: bool) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    let cursor = state.with_untracked(|state| match &state.inspection {
        Some(log) if earlier => log.before(),
        _ => ChatCursorDto::Latest,
    });
    spawn_local(async move {
        let path = endpoint::ChatInspection::path(cursor, PAGE);
        let page = http::get::<endpoint::ChatInspection>(&path, &token).await;
        if !active(state, &token) {
            return;
        }
        match page {
            Ok(page) => state.update(|state| {
                let log = state.inspection.get_or_insert_default();
                if cursor == ChatCursorDto::Latest {
                    log.restart(log.next(), page);
                } else {
                    log.look_back(cursor, page);
                }
            }),
            Err(error) => handle_error(state, &token, &error),
        }
    });
}
