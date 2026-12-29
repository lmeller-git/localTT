//! The groups of a split party, with the clock.

use std::collections::BTreeSet;

use leptos::prelude::*;
use localtt_core::types::{EntityId, GroupId};
use localtt_protocol::{CommandDto, GroupViewDto};

use super::{
    api::{execute_command, execute_command_then},
    detail::ExpandedOnly,
    state::AppState,
};
use crate::{
    format,
    groups::{self, BattleNews, Meeting},
    party,
};

/// What the form shows of one group.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    id: GroupId,
    name: String,
    clock: String,
    members: String,
    /// How it stands to the group that is played; `None` for that one.
    meeting: Option<Meeting>,
}

impl Line {
    fn read(state: &AppState, group: &GroupViewDto) -> Option<Self> {
        let campaign = state.campaign.as_ref()?;
        let names = group.members.iter().filter_map(|id| state.entity(*id));
        Some(Self {
            id: group.id,
            name: group.name.clone(),
            clock: format::clock(group.clock),
            members: names
                .map(format::entity_name)
                .collect::<Vec<_>>()
                .join(", "),
            meeting: (!group.playing).then(|| Meeting::of(campaign, group)),
        })
    }
}

/// The groups with their clocks, and the form that splits some off.
#[component]
pub(super) fn GroupsForm(state: RwSignal<AppState>) -> impl IntoView {
    let lines = Memo::new(move |_| {
        state.with(|state| {
            let groups = state.campaign.iter().flat_map(|campaign| &campaign.groups);
            groups
                .filter_map(|group| Line::read(state, group))
                .collect::<Vec<_>>()
        })
    });
    let split = Memo::new(move |_| lines.with(|lines| !lines.is_empty()));
    view! {
        <section class="rest-form" data-testid="groups-form">
            {move || split.get().then(|| view! { <h3>"Groups"</h3> })}
            <For
                each=move || lines.get()
                key=Clone::clone
                children=move |line| view! { <GroupLine state line /> }
            />
            <SplitForm state />
        </section>
    }
}

impl std::hash::Hash for Line {
    fn hash<H: std::hash::Hasher>(&self, hasher: &mut H) {
        self.id.hash(hasher);
        self.clock.hash(hasher);
    }
}

/// One group, with what can be done when it is paused.
#[component]
fn GroupLine(state: RwSignal<AppState>, line: Line) -> impl IntoView {
    let Line {
        id,
        name,
        clock,
        members,
        meeting,
    } = line;
    let send = move |command: CommandDto| {
        execute_command_then(state, command, move || {
            state.update(|state| state.popover = None);
        });
    };
    let busy = move || state.with(|state| state.busy);
    let play = format!("Play {name}");
    let paused = meeting.map(|meeting| {
        view! {
            <p class="muted" data-testid="group-gap">{meeting.text()}</p>
            <div class="actions">
                <button
                    type="button"
                    data-testid="group-switch"
                    disabled=busy
                    on:click=move |_| send(groups::switch_command(id))
                >
                    {play}
                </button>
                <button
                    type="button"
                    data-testid="group-meet"
                    disabled=move || busy() || !meeting.is_possible()
                    on:click=move |_| send(groups::meet_command(id))
                >
                    "Meet"
                </button>
            </div>
        }
    });
    view! {
        <div class="group-line" data-testid="group-line" data-playing=meeting.is_none().to_string()>
            <p>
                <strong>{name}</strong>
                " "
                <span class="muted">{clock}</span>
                {meeting.is_none().then(|| view! { " " <span class="badge">"playing"</span> })}
            </p>
            <p class="muted">{members}</p>
            {paused}
        </div>
    }
}

/// What the other groups of a split party mean for the battle: who can join,
/// and whose round is next.
#[component]
pub(super) fn BattleNewsList(state: RwSignal<AppState>) -> impl IntoView {
    let news = Memo::new(move |_| {
        state.with(|state| {
            let campaign = state.campaign.as_ref();
            campaign.map(groups::battle_news).unwrap_or_default()
        })
    });
    let busy = move || state.with(|state| state.busy);
    move || {
        let news = news.get();
        (!news.is_empty()).then(|| {
            let lines = news.into_iter().map(|news| {
                let BattleNews {
                    group,
                    name,
                    text,
                    can_join,
                    is_due,
                } = news;
                let play = StoredValue::new(format!("Play {name}"));
                let join = StoredValue::new(format!("Join: {name}"));
                view! {
                    <li data-testid="battle-news" data-name=name.clone()>
                        <span>{text}</span>
                        <ExpandedOnly state>
                            <button
                                type="button"
                                class:primary=is_due
                                data-testid="battle-switch"
                                disabled=busy
                                on:click=move |_| execute_command(
                                    state,
                                    groups::switch_command(group),
                                )
                            >
                                {play.get_value()}
                            </button>
                            {can_join
                                .then(|| {
                                    view! {
                                        <button
                                            type="button"
                                            data-testid="battle-join"
                                            aria-label=join.get_value()
                                            disabled=busy
                                            on:click=move |_| execute_command(
                                                state,
                                                groups::meet_command(group),
                                            )
                                        >
                                            "Join"
                                        </button>
                                    }
                                })}
                        </ExpandedOnly>
                    </li>
                }
            });
            view! { <ul class="battle-news">{lines.collect_view()}</ul> }
        })
    }
}

/// Picks who leaves the group that is played.
#[component]
fn SplitForm(state: RwSignal<AppState>) -> impl IntoView {
    let present = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                party::resters(campaign, &state.entities)
            })
        })
    });
    let name = RwSignal::new(String::new());
    let picked = RwSignal::new(BTreeSet::<EntityId>::new());
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let members = picked.get_untracked().into_iter().collect();
        match groups::split_command(&name.get_untracked(), members) {
            Ok(command) => {
                execute_command(state, command);
                name.set(String::new());
                picked.set(BTreeSet::new());
            }
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <details data-testid="split-form">
            <summary>"Split the party"</summary>
            <form class="command-form" on:submit=submit>
                <label>
                    <span>"Name of the group that leaves"</span>
                    <input
                        type="text"
                        name="group_name"
                        data-testid="split-name"
                        placeholder="Scouts"
                        prop:value=move || name.get()
                        on:input=move |event| name.set(event_target_value(&event))
                    />
                </label>
                <div class="check-list">
                    <For
                        each=move || present.get()
                        key=|rester| (rester.id, rester.name.clone())
                        let:rester
                    >
                        <label class="check">
                            <input
                                type="checkbox"
                                data-testid="split-member"
                                aria-label=rester.name.clone()
                                prop:checked=move || picked.with(|picked| picked.contains(&rester.id))
                                on:change=move |event| {
                                    let leaves = event_target_checked(&event);
                                    picked
                                        .update(|picked| {
                                            if leaves {
                                                picked.insert(rester.id);
                                            } else {
                                                picked.remove(&rester.id);
                                            }
                                        });
                                }
                            />
                            <span>{rester.name}</span>
                        </label>
                    </For>
                </div>
                <button
                    type="submit"
                    data-testid="split-button"
                    disabled=move || state.with(|state| state.busy)
                >
                    "Split off"
                </button>
            </form>
        </details>
    }
}
