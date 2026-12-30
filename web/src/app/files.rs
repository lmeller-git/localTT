//! The files attached to a document.

use leptos::{html, prelude::*};
use localtt_core::types::{AttachedFile, EntityId};
use localtt_protocol::{CommandDto, EntityViewDto, endpoint::entity_file_path};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;

use super::{
    api::{execute_command, run_task},
    edit::Confirm,
    portrait::{AddPortrait, PortraitSwitch, portrait_of},
    state::AppState,
    text::{Picture, formatted_text, open_file},
};
use crate::{
    files::{self, FileKind},
    http,
    markup::{FileRef, TextSource},
};

/// The files under a document, and the button that adds one.
///
/// Adding or removing changes the document's revision, which would overtake what
/// is being written, so both rest while it is edited.
#[component]
pub(super) fn FileSection(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    entity: Memo<Option<EntityViewDto>>,
    editing: RwSignal<bool>,
) -> impl IntoView {
    let list = Memo::new(move |_| {
        entity.with(|entity| {
            entity
                .as_ref()
                .and_then(|entity| entity.files.clone())
                .unwrap_or_default()
        })
    });
    let some = Memo::new(move |_| list.with(|list| !list.is_empty()));
    let changing = Memo::new(move |_| writable && !editing.get());
    let portrait = portrait_of(entity);
    let faceless = Memo::new(move |_| {
        let creature = entity.with(|entity| {
            entity
                .as_ref()
                .is_some_and(|entity| entity.kind.is_creature())
        });
        creature && portrait.with(Option::is_none)
    });
    view! {
        <Show when=move || some.get() || changing.get()>
            <section class="files" data-testid="files">
                <Show when=move || some.get()>
                    <h3>"Files"</h3>
                </Show>
                <For
                    each=move || list.get()
                    key=|file| file.id
                    children=move |file| {
                        view! { <FileRow state entity_id file entity editing changing /> }
                    }
                />
                <Show when=move || changing.get()>
                    <div class="line file-buttons">
                        <Show when=move || faceless.get()>
                            <AddPortrait state entity_id />
                        </Show>
                        <AddFiles state entity_id />
                    </div>
                </Show>
            </section>
        </Show>
    }
}

/// One file: a picture or text in place, anything else as a link.
#[component]
fn FileRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    file: AttachedFile,
    entity: Memo<Option<EntityViewDto>>,
    editing: RwSignal<bool>,
    changing: Memo<bool>,
) -> impl IntoView {
    let AttachedFile { id, name, size } = file;
    let portrait = portrait_of(entity);
    let is_portrait =
        Memo::new(move |_| portrait.with(|file| file.as_ref().is_some_and(|file| file.id == id)));
    let can_be_portrait = files::is_picture(&name)
        && entity.with_untracked(|entity| {
            entity
                .as_ref()
                .is_some_and(|entity| entity.kind.is_creature())
        });
    let kind = files::kind(&name, size);
    let path = entity_file_path(entity_id, id);
    let embed = files::embed_text(&name, kind);
    let question = format!("Delete {name} for good?");
    let link = FileRef {
        path: path.clone(),
        name: name.clone(),
    };
    let content = match kind {
        FileKind::Picture => {
            let shown = name.clone();
            // A portrait shows on the sheet already.
            let elsewhere = Memo::new(move |_| {
                is_portrait.get()
                    || entity.with(|entity| {
                        entity
                            .as_ref()
                            .and_then(files::page_text)
                            .is_some_and(|text| files::mentions(text, &shown))
                    })
            });
            view! {
                <Show when=move || !elsewhere.get()>
                    <Picture state path=path.clone() about=name.clone() />
                </Show>
            }
            .into_any()
        }
        FileKind::Text => view! { <FileText state entity_id path /> }.into_any(),
        FileKind::Pdf | FileKind::Other => ().into_any(),
    };
    view! {
        <div class="file" data-testid="file">
            <div class="line">
                <button
                    type="button"
                    class="file-link"
                    data-testid="file-open"
                    on:click=move |_| open_file(state, link.clone())
                >
                    {link.name.clone()}
                </button>
                <small class="muted">{files::size_label(size)}</small>
                <Show when=move || editing.get()>
                    <small class="muted">
                        "Show it in the text with "
                        <code data-testid="file-embed">{embed.clone()}</code>
                    </small>
                </Show>
                <Show when=move || can_be_portrait && changing.get()>
                    <PortraitSwitch state entity_id file=id is_portrait />
                </Show>
                {move || {
                    changing
                        .get()
                        .then(|| {
                            view! {
                                <Confirm
                                    state
                                    label="Remove".into()
                                    question=Signal::stored(question.clone())
                                    testid="file-remove"
                                    on_confirm=Callback::new(move |()| execute_command(
                                        state,
                                        CommandDto::RemoveFile {
                                            entity: entity_id,
                                            file: id,
                                            expected_rev: None,
                                        },
                                    ))
                                />
                            }
                        })
                }}
            </div>
            {content}
        </div>
    }
}

/// The text of a file, fetched when it is unfolded.
#[component]
fn FileText(state: RwSignal<AppState>, entity_id: EntityId, path: String) -> impl IntoView {
    let details = NodeRef::<html::Details>::new();
    let text = RwSignal::new(None::<Result<String, String>>);
    let load = move |_| {
        let open = details
            .get_untracked()
            .is_some_and(|details| details.open());
        let loaded = text.with_untracked(|text| matches!(text, Some(Ok(_))));
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        if !open || loaded {
            return;
        }
        let path = path.clone();
        spawn_local(async move {
            let read = http::file_text(&path, &token).await;
            // The document can be closed by now.
            let _ = text.try_set(Some(read.map_err(|error| error.to_string())));
        });
    };
    let source = move || {
        state.with_untracked(|state| {
            state
                .entity(entity_id)
                .map(TextSource::of_entity)
                .unwrap_or_default()
                .wrapped()
        })
    };
    view! {
        <details node_ref=details data-testid="file-text" on:toggle=load>
            <summary>"Read"</summary>
            <div class="content-text">
                {move || {
                    text.with(|text| match text {
                        Some(Ok(text)) => formatted_text(state, text, &source()),
                        Some(Err(problem)) => {
                            view! { <p class="muted">{problem.clone()}</p> }.into_any()
                        }
                        None => view! { <p class="muted">"Loading"</p> }.into_any(),
                    })
                }}
            </div>
        </details>
    }
}

/// Picks files and attaches them, one after another.
#[component]
fn AddFiles(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let add = move |picked: Vec<File>| {
        run_task(state, move |sender| async move {
            for file in &picked {
                sender.upload(entity_id, file).await?;
            }
            Ok(())
        });
    };
    view! {
        <FilePicker state label="Add a file..." testid="file-input" multiple=true on_pick=add />
    }
}

/// A button that lets a person pick files from their device.
///
/// `on_pick` gets at least one file, and none that is too large to send.
#[component]
pub(super) fn FilePicker(
    state: RwSignal<AppState>,
    label: &'static str,
    testid: &'static str,
    #[prop(default = false)] multiple: bool,
    /// The endings the device offers first; empty for every file.
    #[prop(default = "")]
    accept: &'static str,
    on_pick: impl Fn(Vec<File>) + 'static,
) -> impl IntoView {
    let input = NodeRef::<html::Input>::new();
    let pick = move |_| {
        let Some(input) = input.get_untracked() else {
            return;
        };
        let picked = input.files().map_or_else(Vec::new, |list| {
            (0..list.length())
                .filter_map(|index| list.get(index))
                .collect::<Vec<_>>()
        });
        // The same file can be picked again after a failure.
        input.set_value("");
        let checked = picked
            .iter()
            .try_for_each(|file| files::check(&file.name(), file.size()));
        if let Err(message) = checked {
            state.update(|state| state.fail(message));
            return;
        }
        if !picked.is_empty() {
            on_pick(picked);
        }
    };
    view! {
        <label class="file-add">
            <input
                node_ref=input
                type="file"
                multiple=multiple
                accept=accept
                data-testid=testid
                disabled=move || state.with(|state| state.busy)
                on:change=pick
            />
            <span>{label}</span>
        </label>
    }
}
