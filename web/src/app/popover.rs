//! The forms that open on top of a screen: "New...", dice, the clock and the packs.
//!
//! They stay mounted while closed, so closing one by accident loses nothing.

use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, window};

use super::{
    chest::start_chest,
    create::{CharacterForm, CreatureForm, ItemForm, PageForm},
    detail::ExpandedOnly,
    entry_form::{EditEntryForm, NewEntryForm},
    packs::PacksForm,
    selection::GiveForm,
    state::AppState,
    table::{ClockForm, DiceForm},
};
use crate::{BUILDER, holdings};

/// What can be made from the "New..." list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NewForm {
    /// The list itself.
    Pick,
    /// A note or a letter.
    Page,
    /// An item prepared to be given.
    Item,
    /// A full character.
    Character,
    /// Monsters and NPCs.
    Creature,
    /// An entry for the rules that are looked up.
    Entry,
}

/// The one thing open on top of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Popover {
    New(NewForm),
    Dice,
    Clock,
    /// An item for everyone who is selected on the overview.
    Give,
    /// Which books the campaign is played with.
    Packs,
    /// The open entry of the reference, to be changed.
    EditEntry,
}

/// Opens the list of things to make.
#[component]
pub(super) fn NewButton(state: RwSignal<AppState>) -> impl IntoView {
    view! {
        <button
            type="button"
            data-testid="new-button"
            on:click=move |_| {
                state.update(|state| state.popover = Some(Popover::New(NewForm::Pick)));
            }
        >
            "New..."
        </button>
    }
}

/// Every popover, of which at most one shows.
#[component]
pub(super) fn Popovers(state: RwSignal<AppState>) -> impl IntoView {
    let open = Memo::new(move |_| state.with(|state| state.popover));
    let is_dm = Memo::new(move |_| state.with(AppState::is_dm));
    let chestless = Memo::new(move |_| {
        !BUILDER && state.with(|state| holdings::chest(&state.entities).is_none())
    });
    return_focus(open);
    view! {
        <Show when=move || open.get().is_some()>
            <div
                class="shade"
                data-testid="shade"
                on:click=move |_| state.update(|state| state.popover = None)
            ></div>
        </Show>
        <Frame state which=Popover::New(NewForm::Pick) title="New">
            <Choice state form=NewForm::Page testid="new-page" name="Page" about="A note or a letter. Private until you share it." />
            {move || {
                is_dm
                    .get()
                    .then(|| {
                        view! {
                            <Choice state form=NewForm::Item testid="new-item" name="Item" about="Treasure to give or share, from the rules or your own." />
                            <Choice state form=NewForm::Creature testid="new-creature" name="Monster or NPC" about="From the rules, or your own numbers." />
                            <ExpandedOnly state>
                                <Choice state form=NewForm::Entry testid="new-entry" name="Entry for the reference" about="A spell, creature, item, class and so on from a book of yours." />
                            </ExpandedOnly>
                        }
                    })
            }}
            <Choice state form=NewForm::Character testid="new-character" name="Character" about="Step by step, from a PDF, or a few numbers by hand." />
            <Show when=move || chestless.get()>
                <button
                    type="button"
                    class="choice"
                    data-testid="new-chest"
                    on:click=move |_| start_chest(state)
                >
                    <span>"Party chest"</span>
                    <small>"For what the party carries together. Everyone can use it."</small>
                </button>
            </Show>
        </Frame>
        <Frame state which=Popover::New(NewForm::Page) title="New page">
            <PageForm state />
        </Frame>
        <Frame state which=Popover::New(NewForm::Character) title="New character">
            <CharacterForm state />
        </Frame>
        {move || {
            is_dm
                .get()
                .then(|| {
                    view! {
                        <Frame state which=Popover::New(NewForm::Item) title="New item">
                            <ItemForm state />
                        </Frame>
                        <Frame state which=Popover::New(NewForm::Creature) title="Monster or NPC">
                            <CreatureForm state />
                        </Frame>
                        <ExpandedOnly state>
                            <Frame state which=Popover::New(NewForm::Entry) title="New entry for the reference">
                                <NewEntryForm state />
                            </Frame>
                            <Frame state which=Popover::EditEntry title="Change the entry">
                                <EditEntryForm state />
                            </Frame>
                            <Frame state which=Popover::Clock title="Time">
                                <ClockForm state />
                            </Frame>
                            <Frame state which=Popover::Give title="Give an item">
                                <GiveForm state />
                            </Frame>
                            <Frame state which=Popover::Packs title="Books and packs">
                                <PacksForm state />
                            </Frame>
                        </ExpandedOnly>
                    }
                })
        }}
        <Frame state which=Popover::Dice title="Roll dice">
            <DiceForm state />
        </Frame>
    }
}

#[component]
fn Choice(
    state: RwSignal<AppState>,
    form: NewForm,
    testid: &'static str,
    name: &'static str,
    about: &'static str,
) -> impl IntoView {
    view! {
        <button
            type="button"
            class="choice"
            data-testid=testid
            on:click=move |_| state.update(|state| state.popover = Some(Popover::New(form)))
        >
            <span>{name}</span>
            <small>{about}</small>
        </button>
    }
}

#[component]
fn Frame(
    state: RwSignal<AppState>,
    which: Popover,
    title: &'static str,
    children: Children,
) -> impl IntoView {
    let shown = Memo::new(move |_| state.with(|state| state.popover) == Some(which));
    let frame = NodeRef::<html::Section>::new();
    Effect::new(move |_| {
        if !shown.get() {
            return;
        }
        // The frame has to be visible before anything in it takes the focus.
        request_animation_frame(move || {
            let first = frame.get_untracked().and_then(|frame| {
                frame
                    .query_selector(".choice, form:not([hidden]) :is(input:not([type=checkbox]), select, textarea, button)")
                    .ok()
                    .flatten()
            });
            if let Some(first) = first.and_then(|first| first.dyn_into::<HtmlElement>().ok()) {
                let _ = first.focus();
            }
        });
    });
    view! {
        <section
            node_ref=frame
            class="panel popover"
            role="dialog"
            aria-modal="true"
            aria-label=title
            hidden=move || !shown.get()
        >
            <header class="screen-head">
                <h2>{title}</h2>
                <button
                    type="button"
                    data-testid=move || shown.get().then_some("popover-close")
                    title="Shortcut: Escape"
                    on:click=move |_| state.update(|state| state.popover = None)
                >
                    "Close"
                </button>
            </header>
            {children()}
        </section>
    }
}

/// Puts the focus back on the button that opened a popover.
fn return_focus(open: Memo<Option<Popover>>) {
    let opener = StoredValue::new_local(None::<HtmlElement>);
    Effect::new(move |was: Option<bool>| {
        let is = open.get().is_some();
        match (was.unwrap_or_default(), is) {
            (false, true) => opener.set_value(
                window()
                    .and_then(|window| window.document())
                    .and_then(|document| document.active_element())
                    .and_then(|element| element.dyn_into().ok()),
            ),
            (true, false) => {
                if let Some(opener) = opener.try_update_value(Option::take).flatten() {
                    let _ = opener.focus();
                }
            }
            (true, true) | (false, false) => {}
        }
        is
    });
}
