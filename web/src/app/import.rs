//! Filling a new character from a PDF.

use std::sync::Arc;

use leptos::prelude::*;
use localtt_core::types::EntityId;
use localtt_protocol::{
    EntityViewBodyDto,
    FindingDto,
    ImportedSheetDto,
    endpoint::entity_file_path,
};
use web_sys::File;

use super::{
    api::{Sender, Stop, run_task, session_context},
    files::FilePicker,
    state::AppState,
    text::open_file,
};
use crate::{
    BUILDER,
    check::{finding_text, unchecked_text},
    files::{self, FileKind},
    format,
    import::{ImportNotes, add_command, keep_command, keepable, unread_text},
    markup::FileRef,
    merge::PendingUpdate,
};

/// Picks a filled-in sheet and makes a character of it.
#[component]
pub(super) fn FillFromPdf(state: RwSignal<AppState>) -> impl IntoView {
    // A file belongs to this page alone, so it cannot go into the shared state.
    let known = RwSignal::new_local(None::<Known>);
    let fill = move |picked: Vec<File>| {
        if let Some(file) = picked.into_iter().next() {
            known.set(None);
            read(state, file, known);
        }
    };
    view! {
        <div class="fill-from-pdf">
            <FilePicker
                state
                label="Fill it from a PDF..."
                testid="import-sheet"
                accept=".pdf"
                on_pick=fill
            />
            <p class="muted">
                "Reads a character that was saved here as a PDF, or the official 2014 character \
                 sheet with the boxes typed in. Or make it here:"
            </p>
            {move || known.get().map(|found| view! { <AlreadyHere state found known /> })}
        </div>
    }
}

/// A character from a PDF that the campaign has already.
#[derive(Clone)]
struct Known {
    file: File,
    imported: ImportedSheetDto,
    entity: EntityId,
    update: PendingUpdate,
}

/// Asks what to do with a character that is there already.
#[component]
fn AlreadyHere(
    state: RwSignal<AppState>,
    found: Known,
    known: RwSignal<Option<Known>, LocalStorage>,
) -> impl IntoView {
    let Known {
        file,
        imported,
        entity,
        update,
    } = found;
    let name = state.with_untracked(|state| {
        let view = state.entity(entity);
        view.map_or_else(|| imported.sheet.name.clone(), format::entity_name)
    });
    let update = move |_| {
        state.update(|state| {
            state.updates.insert(entity, Arc::new(update.clone()));
            state.popover = None;
            state.open(entity);
        });
    };
    let second = move |_| {
        let (file, imported) = (file.clone(), imported.clone());
        run_task(state, move |sender| add(state, sender, file, imported));
    };
    view! {
        <div class="note-box" role="status" data-testid="already-here">
            <p>{format!("{name} is already in the campaign.")}</p>
            <div class="actions">
                <button type="button" class="primary" data-testid="import-update" on:click=update>
                    {format!("Update {name}")}
                </button>
                <button
                    type="button"
                    data-testid="import-second"
                    disabled=move || state.with(|state| state.busy)
                    on:click=second
                >
                    "Add as a second character"
                </button>
                <button type="button" on:click=move |_| known.set(None)>
                    "Cancel"
                </button>
            </div>
        </div>
    }
}

/// Reads the file. A character that the campaign has already goes into `known`,
/// any other one is added.
fn read(state: RwSignal<AppState>, file: File, known: RwSignal<Option<Known>, LocalStorage>) {
    run_task(state, move |sender| async move {
        let Some(imported) = sender.read_sheet(&file).await? else {
            state.update(|state| {
                state.fail(format!(
                    "{} is not the official 2014 sheet and holds no character data, so nothing \
                     was read. If localtt made it, another program removed the data: use the \
                     original file. Otherwise create the character by hand{}.",
                    file.name(),
                    if BUILDER {
                        ""
                    } else {
                        " and add the file to it"
                    }
                ));
            });
            return Ok(());
        };
        let update = PendingUpdate::of(&imported);
        let entity = imported.update.as_ref().map(|offer| offer.entity);
        if let (Some(update), Some(entity)) = (update, entity) {
            // The form can be closed by now, and then nobody is asking.
            let _ = known.try_set(Some(Known {
                file,
                imported,
                entity,
                update,
            }));
            return Ok(());
        }
        add(state, sender, file, imported).await
    });
}

/// Creates the character and attaches the file to it.
///
/// The character is open with its notes before the file is attached, so a
/// failed upload costs neither.
async fn add(
    state: RwSignal<AppState>,
    sender: Sender,
    file: File,
    imported: ImportedSheetDto,
) -> Result<(), Stop> {
    let Some((_, ruleset)) = session_context(state) else {
        state.update(|state| state.fail("the campaign is not loaded"));
        return Ok(());
    };
    let notes = ImportNotes::of(&imported);
    let id = imported.sheet.id;
    sender.send(&add_command(imported, ruleset)).await?;
    state.update(|state| {
        state.imports.extend(notes.map(|notes| (id, notes)));
        state.popover = None;
        state.open(id);
    });
    if BUILDER {
        // Nothing here keeps files.
        return Ok(());
    }
    sender.upload(id, &file).await
}

/// The one list above a sheet that was read from a PDF.
#[component]
pub(super) fn ImportList(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let notes = Memo::new(move |_| state.with(|state| state.imports.get(&entity_id).cloned()));
    let done = move |_| {
        state.update(|state| {
            state.imports.remove(&entity_id);
        });
    };
    move || {
        notes.get().map(|notes| {
            view! {
                <section class="note-box import-notes" data-testid="import-notes">
                    <h3>"Filled from the PDF"</h3>
                    {if notes.newer {
                        view! {
                            <p data-testid="import-newer">
                                "A newer version of localtt made this PDF. What this version does \
                                 not know is missing here."
                            </p>
                        }
                            .into_any()
                    } else {
                        view! { <UnreadBoxes notes=notes.clone() /> }.into_any()
                    }}
                    <Differences state entity_id notes />
                    <div class="actions">
                        <OpenPdf state entity_id />
                        <button type="button" data-testid="import-done" on:click=done>
                            "Done"
                        </button>
                    </div>
                </section>
            }
        })
    }
}

#[component]
fn UnreadBoxes(notes: ImportNotes) -> impl IntoView {
    if notes.unread.is_empty() {
        return view! { <p>"Every box was read."</p> }.into_any();
    }
    let lines = notes
        .unread
        .iter()
        .map(|unread| view! { <li data-testid="unread">{unread_text(unread)}</li> })
        .collect_view();
    view! {
        <p>"Not understood, so please fill these in yourself:"</p>
        <ul>{lines}</ul>
    }
    .into_any()
}

/// What does not match the rules, with a way back to a written number.
#[component]
fn Differences(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    notes: ImportNotes,
) -> impl IntoView {
    let unchecked = unchecked_text(&notes.check);
    let findings = notes.check.findings;
    let calculated = findings.iter().any(|finding| keepable(finding).is_some());
    let lines = findings
        .into_iter()
        .map(|finding| view! { <Difference state entity_id finding /> })
        .collect::<Vec<_>>();
    view! {
        {(!lines.is_empty())
            .then(|| {
                view! {
                    <p>
                        "This does not match the rules. Is it on purpose?"
                        {calculated
                            .then_some(
                                " Where there is a button, the sheet has the calculated number.",
                            )}
                    </p>
                    <ul>{lines}</ul>
                }
            })}
        {unchecked.map(|text| view! { <p class="muted">{text}</p> })}
    }
}

#[component]
fn Difference(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    finding: FindingDto,
) -> impl IntoView {
    let text = finding_text(&finding);
    let keep = keepable(&finding).map(|written| {
        view! {
            <button
                type="button"
                data-testid="keep-written"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| keep(state, entity_id, finding.clone())
            >
                {format!("Keep {written}")}
            </button>
        }
    });
    view! { <li data-testid="import-finding">{text} " " {keep}</li> }
}

/// Puts the written number on the sheet and takes the line off the list.
fn keep(state: RwSignal<AppState>, entity_id: EntityId, finding: FindingDto) {
    let command = state.with_untracked(|state| {
        let resources = match state.entity(entity_id)?.body.as_ref()? {
            EntityViewBodyDto::Statblock(stats) => stats.resources.as_deref().unwrap_or_default(),
            EntityViewBodyDto::Note(_) | EntityViewBodyDto::Handout(_) => return None,
        };
        keep_command(entity_id, &finding, resources)
    });
    let Some(command) = command else {
        return;
    };
    run_task(state, move |sender| async move {
        sender.send(&command).await?;
        state.update(|state| {
            if let Some(notes) = state.imports.get_mut(&entity_id) {
                notes.settle(&finding);
            }
        });
        Ok(())
    });
}

/// Opens the PDF the sheet was read from, once it is attached.
#[component]
fn OpenPdf(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let pdf = Memo::new(move |_| {
        state.with(|state| {
            let files = state.entity(entity_id)?.files.as_ref()?;
            files
                .iter()
                .find(|file| files::kind(&file.name, file.size) == FileKind::Pdf)
                .map(|file| (file.id, file.name.clone()))
        })
    });
    move || {
        pdf.get().map(|(id, name)| {
            let link = FileRef {
                path: entity_file_path(entity_id, id),
                name,
            };
            view! {
                <button
                    type="button"
                    data-testid="import-open"
                    on:click=move |_| open_file(state, link.clone())
                >
                    "Open the PDF"
                </button>
            }
        })
    }
}
