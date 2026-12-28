//! Shows written text with its formatting, pictures and files.

use leptos::prelude::*;
use localtt_core::types::EntityId;
use wasm_bindgen::JsCast as _;
use wasm_bindgen_futures::spawn_local;

use super::{session::handle_error, state::AppState};
use crate::{
    files::{self, FileKind},
    http::{self, FileUrl},
    markup::{self, Block, FileRef, Inline, TextSource},
};

/// Says under a long text box how to link a document kept elsewhere.
#[component]
pub(super) fn LinkHint() -> impl IntoView {
    view! {
        <small class="muted" data-testid="link-hint">
            "Written elsewhere? Paste its web address here, or add the document as a file once this is saved."
        </small>
    }
}

/// Shows text that somebody typed into the app.
pub(super) fn typed_text(state: RwSignal<AppState>, text: &str) -> AnyView {
    formatted_text(state, text, &TextSource::default())
}

/// Shows text of a document, with the files attached to it.
pub(super) fn entity_text(state: RwSignal<AppState>, entity: EntityId, text: String) -> AnyView {
    let source = Memo::new(move |_| {
        state.with(|state| {
            state
                .entity(entity)
                .map(TextSource::of_entity)
                .unwrap_or_default()
        })
    });
    (move || source.with(|source| formatted_text(state, &text, source))).into_any()
}

/// Shows `text`, read the way its source is written.
pub(super) fn formatted_text(
    state: RwSignal<AppState>,
    text: &str,
    source: &TextSource,
) -> AnyView {
    blocks(state, markup::parse(text, source))
}

fn blocks(state: RwSignal<AppState>, list: Vec<Block>) -> AnyView {
    list.into_iter()
        .map(|item| block(state, item))
        .collect_view()
        .into_any()
}

fn block(state: RwSignal<AppState>, block: Block) -> AnyView {
    match block {
        Block::Paragraph(pieces) => view! { <p>{line(state, pieces)}</p> }.into_any(),
        Block::Heading(level, pieces) => {
            let pieces = line(state, pieces);
            if level <= 3 {
                view! { <h4>{pieces}</h4> }.into_any()
            } else {
                view! { <h5>{pieces}</h5> }.into_any()
            }
        }
        Block::List(start, items) => {
            let items = items
                .into_iter()
                .map(|item| view! { <li>{blocks(state, item)}</li> })
                .collect_view();
            match start {
                Some(start) => view! { <ol start=start.to_string()>{items}</ol> }.into_any(),
                None => view! { <ul>{items}</ul> }.into_any(),
            }
        }
        Block::Quote(inner) => view! { <blockquote>{blocks(state, inner)}</blockquote> }.into_any(),
        Block::Code(text) => view! { <pre>{text}</pre> }.into_any(),
        Block::Table(head, rows) => {
            let head = head
                .into_iter()
                .map(|cell| view! { <th>{line(state, cell)}</th> })
                .collect_view();
            let rows = rows
                .into_iter()
                .map(|row| {
                    let cells = row
                        .into_iter()
                        .map(|cell| view! { <td>{line(state, cell)}</td> })
                        .collect_view();
                    view! { <tr>{cells}</tr> }
                })
                .collect_view();
            view! {
                <div class="text-table">
                    <table>
                        <thead><tr>{head}</tr></thead>
                        <tbody>{rows}</tbody>
                    </table>
                </div>
            }
            .into_any()
        }
        Block::Rule => view! { <hr /> }.into_any(),
    }
}

fn line(state: RwSignal<AppState>, pieces: Vec<Inline>) -> AnyView {
    pieces
        .into_iter()
        .map(|piece| match piece {
            Inline::Text(text) => text.into_any(),
            Inline::Code(text) => view! { <code>{text}</code> }.into_any(),
            Inline::Strong(inner) => view! { <strong>{line(state, inner)}</strong> }.into_any(),
            Inline::Emphasis(inner) => view! { <em>{line(state, inner)}</em> }.into_any(),
            Inline::Break => view! { <br /> }.into_any(),
            Inline::Web(target, inner) => view! {
                <a href=target target="_blank" rel="noopener noreferrer">{line(state, inner)}</a>
            }
            .into_any(),
            Inline::File(file, inner) => view! {
                <button
                    type="button"
                    class="file-link"
                    data-testid="pack-file"
                    on:click=move |_| open_file(state, file.clone())
                >
                    {line(state, inner)}
                </button>
            }
            .into_any(),
            Inline::Picture(file, about) => {
                view! { <Picture state path=file.path about /> }.into_any()
            }
        })
        .collect_view()
        .into_any()
}

/// A picture by its request path. Its description stands in until it has loaded.
#[component]
pub(super) fn Picture(state: RwSignal<AppState>, path: String, about: String) -> impl IntoView {
    let loaded = RwSignal::new(None::<Result<FileUrl, String>>);
    if let Some(token) = state.with_untracked(|state| state.token.clone()) {
        spawn_local(async move {
            let picture = http::file(&path, &token).await;
            // The text can be gone by now; the picture is dropped with it.
            let _ = loaded.try_set(Some(picture.map_err(|error| error.to_string())));
        });
    }
    move || {
        let about = about.clone();
        loaded.with(|loaded| match loaded {
            Some(Ok(picture)) => view! {
                <img
                    class="text-picture"
                    data-testid="pack-picture"
                    src=picture.as_str().to_owned()
                    alt=about
                />
            }
            .into_any(),
            Some(Err(problem)) => {
                let problem = format!("{about} (no picture: {problem})");
                view! { <em class="muted">{problem}</em> }.into_any()
            }
            None => view! { <em class="muted">{about}</em> }.into_any(),
        })
    }
}

/// How long the address of an opened file stays valid, in milliseconds. The
/// browser reads it after the call that opens it has returned.
const OPEN_FOR: u32 = 60_000;

/// Fetches a file and opens it: a PDF in a new tab, anything else as a download.
///
/// A plain link cannot do this, because the server wants the token in a header.
pub(super) fn open_file(state: RwSignal<AppState>, file: FileRef) {
    let Some(token) = state.with_untracked(|state| state.token.clone()) else {
        return;
    };
    spawn_local(async move {
        match http::file(&file.path, &token).await {
            Ok(url) => {
                let shown = files::kind(&file.name, 0) == FileKind::Pdf
                    && window()
                        .open_with_url_and_target(url.as_str(), "_blank")
                        .is_ok_and(|tab| tab.is_some());
                // A browser that blocks the new tab still gets the file.
                if !shown {
                    save(url.as_str(), &file.name);
                }
                gloo_timers::future::TimeoutFuture::new(OPEN_FOR).await;
            }
            Err(error) => handle_error(state, &token, &error),
        }
    });
}

/// Saves a loaded file on the device as `name`, whatever its kind.
pub(super) fn save_file(file: FileUrl, name: &str) {
    save(file.as_str(), name);
    spawn_local(async move {
        gloo_timers::future::TimeoutFuture::new(OPEN_FOR).await;
        drop(file);
    });
}

fn save(address: &str, name: &str) {
    if let Some(anchor) = document()
        .create_element("a")
        .ok()
        .and_then(|element| element.dyn_into::<web_sys::HtmlAnchorElement>().ok())
    {
        anchor.set_href(address);
        anchor.set_download(name);
        anchor.click();
    }
}
