//! Writing an entry for a pack, from a text that is pasted or typed.

use leptos::prelude::*;
use localtt_core::types::RefId;
use localtt_protocol::{PacksDto, endpoint, endpoint::Endpoint as _};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::open_content,
    popover::{NewForm, Popover},
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    entry::{EntryDraft, KINDS, offered},
    http::{self, WebError},
};

/// What the form is made of.
#[derive(Clone, Copy)]
struct Form {
    state: RwSignal<AppState>,
    draft: RwSignal<EntryDraft>,
    packs: RwSignal<PacksDto>,
    /// Whether the file shows, and not the text it is made from.
    writing: RwSignal<bool>,
    busy: RwSignal<bool>,
    problem: RwSignal<Option<String>>,
}

impl Form {
    fn new(state: RwSignal<AppState>, writing: bool) -> Self {
        Self {
            state,
            draft: RwSignal::new(EntryDraft::default()),
            packs: RwSignal::new(PacksDto::default()),
            writing: RwSignal::new(writing),
            busy: RwSignal::new(false),
            problem: RwSignal::new(None),
        }
    }

    /// Asks the server one thing at a time and gives its answer to `then`.
    fn ask<T: 'static>(
        self,
        question: impl AsyncFnOnce(String) -> Result<T, WebError> + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        let token = self.state.with_untracked(|state| state.token.clone());
        let Some(token) = token.filter(|_| !self.busy.get_untracked()) else {
            return;
        };
        self.busy.set(true);
        self.problem.set(None);
        spawn_local(async move {
            let answer = question(token.clone()).await;
            self.busy.set(false);
            match answer {
                Ok(answer) if active(self.state, &token) => then(answer),
                Ok(_) => {}
                Err(error) => handle_error(self.state, &token, &error),
            }
        });
    }

    /// Shows the file, and has it made first when the text is another one.
    fn fill_in(self) {
        let Some(request) = self.draft.with_untracked(EntryDraft::to_draft) else {
            self.writing.set(true);
            return;
        };
        let asked = request.clone();
        let question = async move |token: String| {
            let route = endpoint::DraftEntry::ROUTE;
            http::post::<endpoint::DraftEntry>(route, &token, &asked).await
        };
        self.ask(question, move |made| {
            self.draft.update(|draft| draft.filled(request, made.text));
            self.writing.set(true);
        });
    }

    fn save(self) {
        let offered = self.packs.with_untracked(offered);
        let request = self.draft.with_untracked(|draft| draft.request(&offered));
        let is_new = request.instead.is_none();
        let question = async move |token: String| {
            let route = endpoint::KeepEntry::ROUTE;
            http::post::<endpoint::KeepEntry>(route, &token, &request).await
        };
        self.ask(question, move |kept| {
            self.problem.set(kept.problem);
            let Some(id) = kept.id else {
                return;
            };
            self.draft.set(EntryDraft::default());
            self.writing.set(!is_new);
            self.state.update(|state| state.popover = None);
            open_content(self.state, id);
        });
    }

    fn load_packs(self) {
        let question = async move |token: String| {
            http::get::<endpoint::Packs>(endpoint::Packs::ROUTE, &token).await
        };
        self.ask(question, move |packs| self.packs.set(packs));
    }

    /// Loads the file of an entry, unless it is being changed already.
    fn load_file(self, id: RefId) {
        let is_open = |draft: &EntryDraft| draft.instead.as_ref() == Some(&id);
        if self.draft.with_untracked(is_open) {
            return;
        }
        self.draft.set(EntryDraft::default());
        let path = endpoint::EntryFile::path(&id);
        let question =
            async move |token: String| http::get::<endpoint::EntryFile>(&path, &token).await;
        self.ask(question, move |file| {
            let kind = KINDS.iter().find(|(value, _, _)| *value == id.kind());
            if let Some((_, _, kind)) = kind {
                self.draft.set(EntryDraft::of_file(id, *kind, file.text));
            }
        });
    }
}

/// Makes an entry: first the text, then the file that was read from it.
#[component]
pub(super) fn NewEntryForm(state: RwSignal<AppState>) -> impl IntoView {
    let form = Form::new(state, false);
    let which = Some(Popover::New(NewForm::Entry));
    let open = Memo::new(move |_| state.with(|state| state.popover) == which);
    Effect::new(move |_| {
        if open.get() {
            form.load_packs();
        }
    });
    let Form { draft, writing, .. } = form;
    let packs = Memo::new(move |_| form.packs.with(offered));
    let kind = move || {
        let kind = draft.with(|draft| draft.kind);
        KINDS
            .iter()
            .find(|known| known.2 == kind)
            .map(|known| known.0)
    };
    view! {
        <form
            class="command-form entry-form"
            data-testid="entry-text-form"
            hidden=move || writing.get()
            on:submit=move |event| {
                event.prevent_default();
                form.fill_in();
            }
        >
            <p class="muted">
                "For what your books have and the app does not. The text is sorted into boxes where it can be, and you correct the rest. It stays on your server."
            </p>
            <label>
                <span>"What it is"</span>
                <select
                    data-testid="entry-kind"
                    prop:value=kind
                    on:change=move |event| {
                        let value = event_target_value(&event);
                        if let Some((_, _, kind)) = KINDS.iter().find(|known| known.0 == value) {
                            draft.update(|draft| draft.kind = *kind);
                        }
                    }
                >
                    {KINDS
                        .iter()
                        .map(|(value, name, _)| view! { <option value=*value>{*name}</option> })
                        .collect_view()}
                </select>
            </label>
            <label>
                <span>"Its text, with the name on the first line"</span>
                <textarea
                    data-testid="entry-pasted"
                    rows="12"
                    placeholder="Paste or type it here, or leave it empty for a blank form"
                    prop:value=move || draft.with(|draft| draft.pasted.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.pasted = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <button
                type="submit"
                class="primary"
                data-testid="entry-fill"
                disabled=move || form.busy.get()
            >
                "Next"
            </button>
        </form>
        <FileForm form name="entry" hidden=Signal::derive(move || !writing.get())>
            <label>
                <span>"Pack"</span>
                <select
                    data-testid="entry-pack"
                    prop:value=move || draft.with(|draft| draft.request(&packs.get()).pack)
                    on:change=move |event| {
                        draft.update(|draft| draft.pack = event_target_value(&event));
                    }
                >
                    {move || {
                        packs
                            .get()
                            .into_iter()
                            .map(|(name, label)| view! { <option value=name>{label}</option> })
                            .collect_view()
                    }}
                </select>
            </label>
        </FileForm>
    }
}

/// Changes the entry that is open on the reference screen.
#[component]
pub(super) fn EditEntryForm(state: RwSignal<AppState>) -> impl IntoView {
    let form = Form::new(state, true);
    let open = Memo::new(move |_| {
        state.with(|state| {
            let is_open = state.popover == Some(Popover::EditEntry);
            state.reading.clone().filter(|_| is_open)
        })
    });
    Effect::new(move |_| {
        if let Some(id) = open.get() {
            form.load_file(id);
        }
    });
    view! {
        <FileForm form name="edit" hidden=Signal::derive(|| false) />
    }
}

/// The file itself, to be corrected and kept.
#[component]
fn FileForm(
    form: Form,
    name: &'static str,
    hidden: Signal<bool>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    let Form {
        draft,
        writing,
        busy,
        problem,
        ..
    } = form;
    let named = move |part: &str| format!("{name}-{part}");
    let is_new = move || draft.with(|draft| draft.instead.is_none());
    view! {
        <form
            class="command-form entry-form"
            data-testid=named("file-form")
            aria-busy=move || busy.get().to_string()
            hidden=move || hidden.get()
            on:submit=move |event| {
                event.prevent_default();
                form.save();
            }
        >
            <p class="muted">
                "Between the lines with " <code>"+++"</code>
                " stand the numbers the app works with. A line with a " <code>"#"</code>
                " is only an example: take the " <code>"#"</code>
                " away to use it. The text for reading is below."
            </p>
            <label>
                <span>"The entry"</span>
                <textarea
                    class="entry-file"
                    data-testid=named("file")
                    rows="18"
                    spellcheck="false"
                    autocapitalize="off"
                    prop:value=move || draft.with(|draft| draft.file.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.file = event_target_value(&event));
                    }
                ></textarea>
            </label>
            {children.map(|children| children())}
            <div class="actions">
                <button
                    type="submit"
                    class="primary"
                    data-testid=named("save")
                    disabled=move || busy.get()
                >
                    "Save"
                </button>
                <Show when=is_new>
                    <button
                        type="button"
                        data-testid=named("back")
                        on:click=move |_| writing.set(false)
                    >
                        "Back to the text"
                    </button>
                </Show>
            </div>
            <div role="alert">
                {move || {
                    problem
                        .get()
                        .map(|problem| {
                            view! {
                                <p class="badge warning" data-testid=named("problem")>{problem}</p>
                            }
                        })
                }}
            </div>
        </form>
    }
}
