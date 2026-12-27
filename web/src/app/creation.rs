//! Making a character step by step.
//!
//! The server works out the whole sheet each time a choice changes, as for a
//! level-up, so the numbers beside the form are those of the finished sheet.
//! Nothing blocks: what is still open is listed and can be left for later.

use std::collections::BTreeMap;

use leptos::{html, prelude::*};
use localtt_core::types::{AnyEntity, SkillProficiency};
use localtt_protocol::{
    CharacterDraftDto,
    CommandDto,
    CreationPlanDto,
    endpoint::{self, Endpoint as _},
};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{run_task, session_context},
    creation_pages::PageView,
    level_up::{Before, Level},
    popover::{NewForm, Popover},
    session::{active, handle_error},
    state::AppState,
};
use crate::{
    creation::{CreationDraft, Open, Page, carried, identity, numbers, open_choices},
    http,
    level_up::LevelUpDraft,
};

/// The choices of the player and what the server made of them.
#[derive(Clone, Copy)]
pub(super) struct Guide {
    pub(super) state: RwSignal<AppState>,
    pub(super) draft: RwSignal<CreationDraft>,
    /// The first level.
    pub(super) class: RwSignal<LevelUpDraft>,
    page: RwSignal<Page>,
    made: RwSignal<Option<CharacterDraftDto>>,
}

impl Guide {
    /// Starts with nothing chosen.
    pub(super) fn new(state: RwSignal<AppState>) -> Self {
        Self {
            state,
            draft: RwSignal::new(CreationDraft::default()),
            class: RwSignal::new(LevelUpDraft::level_in(None)),
            page: RwSignal::new(Page::default()),
            made: RwSignal::new(None),
        }
    }

    /// Follows one part of the plan, so a page is not rebuilt by the others.
    pub(super) fn part<T>(self, read: fn(&CreationPlanDto) -> T) -> Memo<T>
    where
        T: Default + PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| {
            self.made.with(|made| {
                let plan = made.as_ref().map(|made| &made.plan);
                plan.map(read).unwrap_or_default()
            })
        })
    }

    /// Follows something the finished sheet shows.
    fn shown<T>(self, read: fn(&CharacterDraftDto) -> T) -> Memo<T>
    where
        T: Default + PartialEq + Send + Sync + 'static,
    {
        Memo::new(move |_| {
            self.made
                .with(|made| made.as_ref().map(read).unwrap_or_default())
        })
    }

    /// The first level as the steps of a level-up see it.
    pub(super) fn level(self) -> Level {
        let fixed = self.part(|plan| plan.fixed_skills.clone());
        let skills = Memo::new(move |_| {
            let mut skills = fixed.get();
            self.draft.with(|draft| skills.extend(&draft.skills));
            let skills = skills.into_iter();
            let skills = skills.map(|skill| (skill, SkillProficiency::Proficient));
            skills.collect::<BTreeMap<_, _>>()
        });
        let scores = self.draft;
        Level {
            state: self.state,
            sheet: Before {
                scores: Memo::new(move |_| scores.with(|draft| draft.scores.scores())),
                skills,
                spells: Memo::new(|_| Vec::new()),
                single_class: Memo::new(|_| true),
            },
            draft: self.class,
            plan: self.part(|plan| plan.class.clone()),
        }
    }

    fn start_over(self) {
        self.draft.set(CreationDraft::default());
        self.class.set(LevelUpDraft::level_in(None));
        self.page.set(Page::default());
        self.made.set(None);
    }
}

/// The form, one page at a time, beside the character it makes.
#[component]
pub(super) fn CreationForm(guide: Guide) -> impl IntoView {
    let Guide { draft, page, .. } = guide;
    ask_as_chosen(guide);
    suggest_scores(guide);
    let tabs = NodeRef::<html::Div>::new();
    show_top(page, tabs);
    let open = guide.part(open_choices);
    let tab = move |tab: Page| {
        let count = Memo::new(move |_| {
            open.with(|open| {
                let here = open.iter().filter(|open| open.page == Some(tab));
                here.count()
            })
        });
        view! {
            <button
                type="button"
                data-testid="guide-tab"
                data-page=tab.label()
                aria-pressed=move || (page.get() == tab).to_string()
                on:click=move |_| page.set(tab)
            >
                {tab.label()}
                <Show when=move || count.get().gt(&0)>
                    " " <small class="unmet">{move || format!("{} open", count.get())}</small>
                </Show>
            </button>
        }
    };
    view! {
        <form
            class="command-form character-guide steps"
            data-testid="character-guide"
            on:submit=|event| event.prevent_default()
        >
            <label class="guide-name">
                <span>"Name"</span>
                <input
                    type="text"
                    autocomplete="off"
                    data-testid="guide-name"
                    prop:value=move || draft.with(|draft| draft.name.clone())
                    on:input=move |event| draft.update(|draft| draft.name = event_target_value(&event))
                />
            </label>
            <div node_ref=tabs class="choices wrap guide-tabs" role="group" aria-label="Steps">
                {Page::ALL.map(tab).collect_view()}
            </div>
            <div class="guide-page" data-testid="guide-page">
                {move || view! { <PageView guide page=page.get() /> }}
                <Show when=move || page.get().next().is_some()>
                    <button
                        type="button"
                        data-testid="guide-next"
                        on:click=move |_| {
                            if let Some(next) = page.get_untracked().next() {
                                page.set(next);
                            }
                        }
                    >
                        {move || page.get().next().map(|next| format!("Next: {}", next.label()))}
                    </button>
                </Show>
            </div>
            <Summary guide open />
        </form>
    }
}

/// Goes back up to the tabs for a new page, when the last one was scrolled down.
fn show_top(page: RwSignal<Page>, tabs: NodeRef<html::Div>) {
    Effect::new(move |last: Option<Page>| {
        let page = page.get();
        if last.is_some_and(|last| last != page)
            && let Some(tabs) = tabs.get_untracked()
            && let Ok(Some(popover)) = tabs.closest(".popover")
            && popover.scroll_top() > tabs.offset_top()
        {
            popover.set_scroll_top(tabs.offset_top());
        }
        page
    });
}

/// Asks the server for the character while the form is open.
fn ask_as_chosen(guide: Guide) {
    let Guide {
        state,
        draft,
        class,
        made,
        ..
    } = guide;
    let shown = Memo::new(move |_| {
        state.with(|state| state.popover) == Some(Popover::New(NewForm::Character))
    });
    let choices = Memo::new(move |_| draft.with(|draft| class.with(|class| draft.asked(class))));
    Effect::new(move |_| {
        if !shown.get() {
            return;
        }
        let asked = choices.get();
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        spawn_local(async move {
            let route = endpoint::CharacterDraft::ROUTE;
            let answer = http::post::<endpoint::CharacterDraft>(route, &token, &asked).await;
            // A slower answer to an earlier choice must not replace this one.
            if choices.try_get_untracked().as_ref() != Some(&asked) || !active(state, &token) {
                return;
            }
            match answer {
                Ok(answer) => {
                    let _ = made.try_set(Some(answer));
                }
                Err(error) => handle_error(state, &token, &error),
            }
        });
    });
}

/// Keeps the best numbers where the class needs them, until the player moves
/// one.
fn suggest_scores(guide: Guide) {
    let order = guide.part(|plan| plan.score_order.clone());
    Effect::new(move |_| {
        let order = order.get();
        let mut scores = guide.draft.with_untracked(|draft| draft.scores.clone());
        scores.follow(&order);
        if guide.draft.with_untracked(|draft| draft.scores != scores) {
            guide.draft.update(|draft| draft.scores = scores);
        }
    });
}

/// Creates the character from what is chosen now, which can be newer than the
/// numbers on the screen.
fn create(guide: Guide) {
    let Guide {
        state,
        draft,
        class,
        ..
    } = guide;
    let Some((_, ruleset)) = session_context(state) else {
        state.update(|state| state.fail("the campaign is not loaded"));
        return;
    };
    let choices = draft.with_untracked(|draft| class.with_untracked(|class| draft.choices(class)));
    run_task(state, move |sender| async move {
        let mut sheet = *sender.draft_character(&choices).await?.sheet;
        sheet.ruleset = ruleset;
        let id = sheet.id;
        sender
            .send(&CommandDto::CreateEntity {
                entity: Box::new(AnyEntity::from(sheet)),
            })
            .await?;
        state.update(|state| {
            state.popover = None;
            state.open(id);
        });
        guide.start_over();
        Ok(())
    });
}

/// The character so far: its numbers, what it has, and what is still open.
#[component]
fn Summary(guide: Guide, open: Memo<Vec<Open>>) -> impl IntoView {
    let who = guide.shown(identity);
    let numbers = guide.shown(numbers);
    let features = guide.shown(|made| {
        let features = made.sheet.body.features.iter();
        features.map(|feature| feature.name.clone()).collect()
    });
    let items = guide.shown(carried);
    let missing = move |open: Open| {
        let text = open.text.clone();
        view! {
            <li data-testid="guide-open">
                {match open.page {
                    Some(page) => {
                        view! {
                            <button
                                type="button"
                                class="link"
                                title=format!("Go to {}", page.label())
                                on:click=move |_| guide.page.set(page)
                            >
                                {text}
                            </button>
                        }
                            .into_any()
                    }
                    None => text.into_any(),
                }}
            </li>
        }
    };
    view! {
        <aside class="guide-summary" data-testid="guide-summary" aria-label="The character so far">
            <h4 data-testid="guide-identity">
                {move || {
                    let who = who.get();
                    if who.is_empty() { "Nothing chosen yet".to_owned() } else { who }
                }}
            </h4>
            <dl>
                <For each=move || numbers.get() key=Clone::clone let:number>
                    <div data-testid="guide-number" data-name=number.0>
                        <dt>{number.0}</dt>
                        <dd>{number.1}</dd>
                    </div>
                </For>
            </dl>
            <button
                type="button"
                class="primary"
                data-testid="guide-create"
                disabled=move || guide.state.with(|state| state.busy)
                on:click=move |_| create(guide)
            >
                "Create character"
            </button>
            <Show
                when=move || open.with(|open| !open.is_empty())
                fallback=|| view! { <p data-testid="guide-complete">"Nothing is missing."</p> }
            >
                <strong>"Still open"</strong>
                <ul data-testid="guide-missing">
                    <For each=move || open.get() key=Clone::clone children=missing />
                </ul>
                <p class="muted">"You can create the character now and write these on the sheet later."</p>
            </Show>
            <Fold label="Features" lines=features testid="guide-features" />
            <Fold label="Carried" lines=items testid="guide-items" />
        </aside>
    }
}

/// A list that is folded to its length.
#[component]
fn Fold(label: &'static str, lines: Memo<Vec<String>>, testid: &'static str) -> impl IntoView {
    let count = move || lines.with(Vec::len);
    view! {
        <Show when=move || count().gt(&0)>
            <details data-testid=testid>
                <summary>{move || format!("{label} ({})", count())}</summary>
                <ul>
                    {move || {
                        lines.get().into_iter().map(|line| view! { <li>{line}</li> }).collect_view()
                    }}
                </ul>
            </details>
        </Show>
    }
}
