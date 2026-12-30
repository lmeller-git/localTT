//! The portrait of a creature: small at the head of its sheet, and whole on the
//! back of it.

use leptos::prelude::*;
use localtt_core::types::{AttachedFile, EntityId, FileId};
use localtt_protocol::{CommandDto, EntityViewBodyDto, EntityViewDto, endpoint::entity_file_path};
use wasm_bindgen_futures::spawn_local;
use web_sys::File;

use super::{
    api::{execute_command, run_task},
    files::FilePicker,
    state::AppState,
};
use crate::{
    files,
    http::{self, FileUrl},
};

/// The endings a portrait can have.
const PICTURES: &str = ".png,.jpg,.jpeg,.webp";

/// Follows which of the attached files is the portrait of `entity`.
pub(super) fn portrait_of(entity: Memo<Option<EntityViewDto>>) -> Memo<Option<AttachedFile>> {
    Memo::new(move |_| {
        entity.with(|entity| {
            let entity = entity.as_ref()?;
            let Some(EntityViewBodyDto::Statblock(stats)) = &entity.body else {
                return None;
            };
            files::portrait(entity.files.as_deref()?, stats.portrait?).cloned()
        })
    })
}

/// The portrait of one open sheet, fetched once for both of its sides.
#[derive(Clone, Copy)]
pub(super) struct Portrait {
    file: Memo<Option<AttachedFile>>,
    picture: RwSignal<Option<Result<FileUrl, String>>>,
    turned: RwSignal<bool>,
}

impl Portrait {
    /// Fetches the portrait of `entity_id` whenever it is another one.
    pub(super) fn load(
        state: RwSignal<AppState>,
        entity_id: EntityId,
        entity: Memo<Option<EntityViewDto>>,
    ) -> Self {
        let file = portrait_of(entity);
        let id = Memo::new(move |_| file.with(|file| file.as_ref().map(|file| file.id)));
        let picture = RwSignal::new(None);
        let turned = RwSignal::new(false);
        Effect::new(move |_| {
            let wanted = id.get();
            picture.set(None);
            let (Some(file), Some(token)) =
                (wanted, state.with_untracked(|state| state.token.clone()))
            else {
                turned.set(false);
                return;
            };
            spawn_local(async move {
                let path = entity_file_path(entity_id, file);
                let loaded = http::file(&path, &token).await;
                // The sheet can be closed, or have another portrait, by now.
                if id.try_get_untracked().flatten() == wanted {
                    picture.set(Some(loaded.map_err(|error| error.to_string())));
                }
            });
        });
        Self {
            file,
            picture,
            turned,
        }
    }

    /// Whether the sheet shows its back.
    pub(super) fn is_turned(self) -> bool {
        self.turned.get()
    }

    /// Shows the front again.
    pub(super) fn turn_back(self) {
        self.turned.set(false);
    }

    /// The picture, or why there is none.
    fn image(self) -> impl IntoView {
        move || {
            self.picture.with(|picture| match picture {
                Some(Ok(picture)) => view! {
                    <img data-testid="portrait-picture" src=picture.as_str().to_owned() alt="Portrait" />
                }
                .into_any(),
                Some(Err(problem)) => {
                    let problem = format!("No picture: {problem}");
                    view! { <em class="muted">{problem}</em> }.into_any()
                }
                None => view! { <em class="muted">"Loading"</em> }.into_any(),
            })
        }
    }
}

/// The small portrait at the head of a sheet, which turns the sheet around.
#[component]
pub(super) fn PortraitBox(portrait: Portrait) -> impl IntoView {
    let there = Memo::new(move |_| portrait.file.with(Option::is_some));
    let label = move || {
        if portrait.is_turned() {
            "Turn the sheet back"
        } else {
            "Turn the sheet around"
        }
    };
    view! {
        <Show when=move || there.get()>
            <button
                type="button"
                class="portrait"
                data-testid="portrait"
                title=label
                aria-label=label
                aria-pressed=move || portrait.is_turned().to_string()
                on:click=move |_| portrait.turned.update(|turned| *turned = !*turned)
            >
                {portrait.image()}
            </button>
        </Show>
    }
}

/// The back of a sheet: the whole portrait.
#[component]
pub(super) fn SheetBack(portrait: Portrait) -> impl IntoView {
    view! {
        <div class="sheet-back" data-testid="sheet-back">
            {portrait.image()}
            <button
                type="button"
                data-testid="sheet-front"
                on:click=move |_| portrait.turn_back()
            >
                "Back to the sheet"
            </button>
        </div>
    }
}

/// Makes the attached picture `file` the portrait, or stops showing it as one.
#[component]
pub(super) fn PortraitSwitch(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    file: FileId,
    is_portrait: Memo<bool>,
) -> impl IntoView {
    let switch = move |_| {
        execute_command(
            state,
            CommandDto::SetPortrait {
                entity: entity_id,
                file: (!is_portrait.get_untracked()).then_some(file),
                expected_rev: None,
            },
        );
    };
    view! {
        <button
            type="button"
            data-testid="file-portrait"
            disabled=move || state.with(|state| state.busy)
            on:click=switch
        >
            {move || if is_portrait.get() { "Not the portrait" } else { "Make it the portrait" }}
        </button>
    }
}

/// Picks a picture from the device and makes it the portrait.
#[component]
pub(super) fn AddPortrait(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let attached = move || {
        state.with_untracked(|state| {
            let entity = state.entity(entity_id);
            entity
                .and_then(|entity| entity.files.clone())
                .unwrap_or_default()
        })
    };
    let add = move |picked: Vec<File>| {
        let Some(file) = picked.into_iter().next() else {
            return;
        };
        if !files::is_picture(&file.name()) {
            state.update(|state| state.fail("a portrait is a PNG, JPEG or WebP picture"));
            return;
        }
        run_task(state, move |sender| async move {
            let known = attached();
            sender.upload(entity_id, &file).await?;
            if let Some(added) = files::added(&known, &attached()) {
                let command = CommandDto::SetPortrait {
                    entity: entity_id,
                    file: Some(added),
                    expected_rev: None,
                };
                sender.send(&command).await?;
            }
            Ok(())
        });
    };
    view! {
        <FilePicker
            state
            label="Add a portrait..."
            testid="portrait-input"
            accept=PICTURES
            on_pick=add
        />
    }
}
