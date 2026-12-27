//! What a new level lets the player choose, one step for each choice.
//!
//! Only what the level gives is asked for. Each step says how many there are
//! and lists what the reference knows; a name from another book can be typed.

use std::collections::{BTreeMap, BTreeSet};

use leptos::prelude::*;
use localtt_core::types::{Abilities, ContentRef, RefId, Skill, SkillProficiency, SpellEntry};
use localtt_protocol::{
    ChoiceOptionDto,
    ContentEntryDto,
    ContentKindDto,
    ContentSummaryDto,
    LearnsDto,
    SpellOfferDto,
    SpellSummaryDto,
};

use super::{
    api::{load_content, load_spells},
    level_up::Level,
    links::LinkField,
    state::AppState,
    text::formatted_text,
};
use crate::{
    editing::{ABILITIES, SKILLS, score},
    format::spell_level_label,
    level_up::{
        LevelUpDraft,
        Pick,
        Progress,
        SpellFilter,
        by_name,
        has_list,
        hidden_spells,
        learned,
        needs_text,
        own_spells,
        pool_title,
        spell_choices,
        spell_notes,
        spell_tags,
        written,
    },
    markup::{self, TextSource},
};

/// Said where the free rules know only one entry.
const ONE_KNOWN: &str = "The free rules have only this one. Type the name of another, or add it \
                         with a pack so that its features come along.";

/// One kind of choice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Choice {
    Subclass,
    /// The options of a feature, described in the entry of this class.
    Options(String, RefId),
    Scores,
    Skills,
    Expertise,
    Cantrips,
    Spells,
}

/// What this level asks the player.
#[component]
pub(super) fn Choices(level: Level) -> impl IntoView {
    let picked = Memo::new(move |_| level.draft.with(|draft| draft.picked(true).count()));
    let offered = Memo::new(move |_| {
        level.plan.with(|plan| {
            let mut list = Vec::new();
            let Some(plan) = plan else {
                return list;
            };
            let offers = &plan.offers;
            let mut add = |choice, wanted: bool| list.extend(wanted.then_some(choice));
            add(Choice::Subclass, offers.subclass.is_some());
            for pool in &offers.options {
                let choice = Choice::Options(pool.feature.clone(), pool.source.clone());
                add(choice, true);
            }
            add(Choice::Scores, offers.ability_points > 0);
            add(Choice::Skills, offers.skills.is_some());
            add(Choice::Expertise, offers.expertise > 0);
            let spells = plan.spells.as_ref();
            add(
                Choice::Cantrips,
                spells.is_some_and(|spells| spells.cantrips.total > 0) || picked.get() > 0,
            );
            add(
                Choice::Spells,
                spells.is_some_and(|spells| spells.highest_level > 0),
            );
            list
        })
    });
    let step = move |choice: Choice| match choice {
        Choice::Subclass => view! { <SubclassStep level /> }.into_any(),
        Choice::Options(feature, source) => {
            view! { <OptionStep level feature source /> }.into_any()
        }
        Choice::Scores => view! { <ScoreStep level /> }.into_any(),
        Choice::Skills => view! { <SkillStep level /> }.into_any(),
        Choice::Expertise => view! { <ExpertiseStep level /> }.into_any(),
        Choice::Cantrips => view! { <SpellStep level cantrips=true /> }.into_any(),
        Choice::Spells => view! { <SpellStep level cantrips=false /> }.into_any(),
    };
    view! { <For each=move || offered.get() key=Clone::clone children=step /> }
}

/// The heading of a step, with how much of it is chosen.
#[component]
fn StepHead(
    #[prop(into)] title: Signal<String>,
    #[prop(into)] pool: Signal<Progress>,
) -> impl IntoView {
    view! {
        <h4>
            {move || title.get()} " "
            <span
                class="step-count"
                class:unmet=move || pool.with(|pool| !pool.done())
                data-testid="level-up-count"
            >
                {move || pool.get().to_string()}
            </span>
        </h4>
    }
}

/// One thing to take, with its text to unfold behind it.
#[component]
fn PickRow(
    #[prop(into)] name: String,
    #[prop(into)] tags: String,
    testid: &'static str,
    #[prop(into)] chosen: Signal<bool>,
    on_toggle: Callback<()>,
    children: Children,
) -> impl IntoView {
    let label = name.clone();
    view! {
        <li class="pick-row" data-testid=testid data-name=label>
            <label class="check">
                <input
                    type="checkbox"
                    prop:checked=move || chosen.get()
                    on:change=move |_| on_toggle.run(())
                />
                <span>{name}</span>
                <small class="muted">{tags}</small>
            </label>
            {children()}
        </li>
    }
}

/// The text of an entry, asked for when it is unfolded.
#[component]
fn EntryText(state: RwSignal<AppState>, #[prop(into)] name: String, id: RefId) -> impl IntoView {
    let entry = RwSignal::new(None::<ContentEntryDto>);
    let asked = StoredValue::new(false);
    let load = move |_| {
        if asked.get_value() {
            return;
        }
        asked.set_value(true);
        // The form can be closed by the time the entry arrives.
        load_content(state, id.clone(), move |loaded| {
            let _ = entry.try_set(Some(loaded));
        });
    };
    view! {
        <details class="pick-text" data-testid="pick-text" on:toggle=load>
            <summary aria-label=format!("Read {name}")>"Read"</summary>
            <div class="content-text">
                {move || {
                    entry
                        .with(|entry| {
                            let entry = entry.as_ref()?;
                            let source = TextSource::of_entry(entry);
                            Some(formatted_text(state, &entry.description, &source))
                        })
                }}
            </div>
        </details>
    }
}

/// A box for a name that is not in the list.
#[component]
fn WriteIn(
    label: &'static str,
    testid: &'static str,
    typed: RwSignal<String>,
    on_add: Callback<String>,
) -> impl IntoView {
    let empty = move || typed.with(|typed| typed.trim().is_empty());
    view! {
        <label>
            <span>{label}</span>
            <input
                type="text"
                autocomplete="off"
                data-testid=testid
                prop:value=typed
                on:input=move |event| typed.set(event_target_value(&event))
            />
        </label>
        <button
            type="button"
            data-testid=format!("{testid}-add")
            disabled=empty
            on:click=move |_| {
                on_add.run(typed.get_untracked());
                typed.set(String::new());
            }
        >
            "Add as written"
        </button>
    }
}

/// A name with the matching entries of one kind.
#[component]
pub(super) fn PickField(
    level: Level,
    label: &'static str,
    kind: ContentKindDto,
    testid: &'static str,
    note: &'static str,
    read: fn(&LevelUpDraft) -> &Pick,
    pick: fn(&mut LevelUpDraft) -> &mut Pick,
    /// What another name takes with it.
    #[prop(optional)]
    changed: Option<fn(&mut LevelUpDraft)>,
) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let edit = move |change: &dyn Fn(&mut Pick)| {
        draft.update(|draft| {
            change(pick(draft));
            if let Some(changed) = changed {
                changed(draft);
            }
        });
    };
    view! {
        <LinkField
            state
            label
            kind
            testid
            note
            value=Signal::derive(move || draft.with(|draft| read(draft).text.clone()))
            linked=Signal::derive(move || draft.with(|draft| read(draft).linked()))
            on_type=Callback::new(move |text: String| edit(&|pick| pick.text.clone_from(&text)))
            on_pick=Callback::new(move |link: ContentRef| edit(&|pick| pick.take(link.clone())))
        />
    }
}

/// The known entries of which one is taken: subclasses or feats.
#[component]
fn KnownEntries(
    state: RwSignal<AppState>,
    #[prop(into)] entries: Signal<Vec<ContentSummaryDto>>,
    testid: &'static str,
    #[prop(into)] chosen: Signal<String>,
    /// Gets the entry, or nothing when it is given back.
    on_pick: Callback<Option<ContentRef>>,
) -> impl IntoView {
    let row = move |entry: ContentSummaryDto| {
        let link = ContentRef {
            id: entry.id.clone(),
            name: entry.name.clone(),
        };
        let name = entry.name.clone();
        let is_it = Signal::derive(move || chosen.with(|chosen| *chosen == name));
        let toggle = move |()| on_pick.run((!is_it.get_untracked()).then(|| link.clone()));
        view! {
            <PickRow name=entry.name.clone() tags="" testid chosen=is_it on_toggle=Callback::new(toggle)>
                <EntryText state name=entry.name.clone() id=entry.id />
            </PickRow>
        }
    };
    view! {
        <ul class="pick-list">
            <For each=move || entries.get() key=|entry| entry.id.clone() children=row />
        </ul>
        <Show when=move || entries.with(|entries| entries.len() == 1)>
            <p class="muted">{ONE_KNOWN}</p>
        </Show>
    }
}

/// The subclass: the known ones to pick, any other by name.
#[component]
fn SubclassStep(level: Level) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let offer = level.part(|plan| plan.offers.subclass.clone());
    let title = move || {
        let offer = offer.get().flatten();
        offer.map_or_else(|| "Subclass".to_owned(), |offer| offer.name)
    };
    let known = move || {
        let offer = offer.get().flatten();
        offer.map(|offer| offer.known).unwrap_or_default()
    };
    let chosen = move || draft.with(|draft| draft.subclass.text.clone());
    let count = move || Progress {
        have: usize::from(draft.with(|draft| draft.subclass.choice().is_some())),
        total: 1,
    };
    let pick = move |link: Option<ContentRef>| {
        draft.update(|draft| {
            draft.subclass = Pick::default();
            if let Some(link) = link {
                draft.subclass.take(link);
            }
            draft.subclass_changed();
        });
    };
    view! {
        <div class="level-step" data-testid="level-up-subclass-step">
            <StepHead title=Signal::derive(title) pool=Signal::derive(count) />
            <KnownEntries
                state
                entries=Signal::derive(known)
                testid="level-up-known-subclass"
                chosen=Signal::derive(chosen)
                on_pick=Callback::new(pick)
            />
            <div class="field-row">
                <PickField level label="By name" kind=ContentKindDto::Subclass testid="level-up-subclass" note="Its features come with it." read=|d| &d.subclass pick=|d| &mut d.subclass changed=LevelUpDraft::subclass_changed />
            </div>
        </div>
    }
}

/// The options of one class feature, such as fighting styles.
#[component]
fn OptionStep(level: Level, feature: String, source: RefId) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let title = feature.clone();
    let label = feature.clone();
    let wanted = feature.clone();
    let pool = Memo::new(move |_| {
        level.plan.with(|plan| {
            let mut pools = plan.as_ref()?.offers.options.iter();
            pools.find(|pool| pool.feature == wanted).cloned()
        })
    });
    // The sheet of before and what is chosen now, without waiting for the plan.
    let names = Memo::new(move |_| {
        draft.with(|draft| {
            let names = draft.options_of(&feature).map(str::to_owned);
            names.collect::<Vec<_>>()
        })
    });
    let count = move || {
        pool.with(|pool| {
            pool.as_ref()
                .map_or_else(Progress::default, |pool| Progress {
                    have: pool.chosen.len() + names.with(Vec::len),
                    total: pool.total,
                })
        })
    };
    let entry = RwSignal::new(None::<ContentEntryDto>);
    load_content(state, source, move |loaded| {
        let _ = entry.try_set(Some(loaded));
    });
    let toggle = move |name: &str| {
        if let Some(pool) = pool.get_untracked() {
            draft.update(|draft| draft.toggle_option(&pool, name));
        }
    };
    let row = move |option: ChoiceOptionDto| {
        let name = option.name.clone();
        let is_it = name.clone();
        let read = format!("Read {name}");
        let chosen = move || names.with(|names| names.contains(&is_it));
        let text = {
            let name = name.clone();
            Memo::new(move |_| {
                entry.with(|entry| {
                    let text = markup::section(&entry.as_ref()?.description, &name)?;
                    Some(text.to_owned())
                })
            })
        };
        view! {
            <PickRow
                name=option.name.clone()
                tags=needs_text(&option)
                testid="level-up-option"
                chosen=Signal::derive(chosen)
                on_toggle=Callback::new(move |()| toggle(&name))
            >
                <Show when=move || text.with(Option::is_some)>
                    <details class="pick-text" data-testid="pick-text">
                        <summary aria-label=read.clone()>"Read"</summary>
                        <div class="content-text">
                            {move || {
                                entry
                                    .with(|entry| {
                                        let source = TextSource::of_entry(entry.as_ref()?);
                                        Some(formatted_text(state, &text.get()?, &source))
                                    })
                            }}
                        </div>
                    </details>
                </Show>
            </PickRow>
        }
    };
    let open = move || {
        let pool = pool.get();
        pool.map_or_else(Vec::new, |pool| pool.open)
    };
    // What was typed is in no list, so it needs a line of its own to go again.
    let typed_in = move || {
        let known = open();
        names
            .get()
            .into_iter()
            .filter(|name| !known.iter().any(|option| option.name == *name))
            .collect::<Vec<_>>()
    };
    let typed = RwSignal::new(String::new());
    view! {
        <div class="level-step" data-testid="level-up-options" data-feature=label>
            <StepHead title=Signal::derive(move || title.clone()) pool=Signal::derive(count) />
            <Show when=move || pool.with(|pool| pool.as_ref().is_some_and(|p| !p.chosen.is_empty()))>
                <p class="muted" data-testid="level-up-options-have">
                    {move || {
                        pool.with(|pool| {
                            pool.as_ref().map(|pool| format!("You have {}.", pool.chosen.join(", ")))
                        })
                    }}
                </p>
            </Show>
            <Picked names=Signal::derive(typed_in) on_remove=Callback::new(move |name: String| toggle(&name)) />
            <ul class="pick-list">
                <For each=open key=|option| option.name.clone() children=row />
            </ul>
            <div class="field-row">
                <WriteIn label="From another book" testid="level-up-option-name" typed on_add=Callback::new(move |name: String| toggle(&name)) />
            </div>
        </div>
    }
}

/// What is chosen, to be given back from here.
#[component]
fn Picked(#[prop(into)] names: Signal<Vec<String>>, on_remove: Callback<String>) -> impl IntoView {
    let row = move |name: String| {
        let shown = name.clone();
        let label = format!("Remove {name}");
        view! {
            <li data-testid="level-up-picked">
                <span class="written">{shown}</span>
                <button
                    type="button"
                    aria-label=label
                    on:click=move |_| on_remove.run(name.clone())
                >
                    "Remove"
                </button>
            </li>
        }
    };
    view! {
        <Show when=move || names.with(|names| !names.is_empty())>
            <ul class="picked">
                <For each=move || names.get() key=Clone::clone children=row />
            </ul>
        </Show>
    }
}

/// Points on ability scores, or a feat.
#[component]
fn ScoreStep(level: Level) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let feats = level.part(|plan| plan.offers.feats.clone());
    let feats = move || feats.get().unwrap_or_default();
    let takes_feat = Memo::new(move |_| draft.with(|draft| draft.takes_feat));
    let way = move |feat: bool, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (takes_feat.get() == feat).to_string()
                on:click=move |_| {
                    if takes_feat.get_untracked() != feat {
                        draft.update(|draft| draft.take_feat(feat));
                    }
                }
            >
                {label}
            </button>
        }
    };
    let chosen = move || draft.with(|draft| draft.feat.text.clone());
    let pick = move |link: Option<ContentRef>| {
        draft.update(|draft| {
            draft.feat = Pick::default();
            if let Some(link) = link {
                draft.feat.take(link);
            }
        });
    };
    view! {
        <div class="level-step" data-testid="level-up-scores">
            <h4>"Two points for ability scores, or a feat"</h4>
            <div class="choices wrap" role="group" aria-label="Points or a feat">
                {way(false, "Raise scores", "level-up-raise")}
                {way(true, "Take a feat", "level-up-take-feat")}
            </div>
            <Show when=move || takes_feat.get()>
                <KnownEntries
                    state
                    entries=Signal::derive(feats)
                    testid="level-up-known-feat"
                    chosen=Signal::derive(chosen)
                    on_pick=Callback::new(pick)
                />
                <div class="field-row">
                    <PickField level label="By name" kind=ContentKindDto::Feat testid="level-up-feat" note="Goes to the features." read=|d| &d.feat pick=|d| &mut d.feat />
                </div>
                <p class="muted">"If the feat raises a score, put that point here:"</p>
            </Show>
            <Scores level />
        </div>
    }
}

/// The six scores with the points on them.
#[component]
fn Scores(level: Level) -> impl IntoView {
    let Level {
        state,
        entity_id,
        draft,
        ..
    } = level;
    let scores = Memo::new(move |_| {
        state
            .with(|state| state.statblock(entity_id).and_then(|stats| stats.abilities))
            .unwrap_or_else(|| Abilities::all(0))
    });
    let rows = ABILITIES
        .map(|(ability, label)| {
            let base = move || scores.with(|scores| score(scores, ability));
            let points = Memo::new(move |_| draft.with(|draft| draft.points_on(ability)));
            let full = move || !draft.with(|draft| draft.can_raise(ability, base()));
            view! {
                <div class="score-step" data-testid="level-up-score" data-ability=label>
                    <span>{label}</span>
                    <button
                        type="button"
                        aria-label=format!("Take a point off {label}")
                        disabled=move || points.get() == 0
                        on:click=move |_| draft.update(|draft| draft.move_point(ability, false))
                    >
                        "-"
                    </button>
                    <strong class:written=move || points.get().gt(&0)>
                        {move || base() + i32::from(points.get())}
                    </strong>
                    <button
                        type="button"
                        aria-label=format!("Put a point on {label}")
                        disabled=full
                        on:click=move |_| draft.update(|draft| draft.move_point(ability, true))
                    >
                        "+"
                    </button>
                </div>
            }
        })
        .collect_view();
    view! { <div class="score-steps">{rows}</div> }
}

/// The skills on the sheet.
fn sheet_skills(level: Level) -> Memo<BTreeMap<Skill, SkillProficiency>> {
    Memo::new(move |_| {
        level
            .state
            .with(|state| {
                let stats = state.statblock(level.entity_id)?;
                stats.proficiencies.as_ref()?.skills.clone()
            })
            .unwrap_or_default()
    })
}

/// Skill proficiencies: those the class lets one choose from and the sheet does
/// not have.
#[component]
fn SkillStep(level: Level) -> impl IntoView {
    let Level { draft, .. } = level;
    let offer = level.part(|plan| plan.offers.skills.clone());
    let sheet = sheet_skills(level);
    let list = Memo::new(move |_| {
        let from = offer.get().flatten().map(|offer| offer.from);
        let from = from.unwrap_or_default();
        sheet.with(|sheet| {
            let mut list = SKILLS.to_vec();
            list.retain(|(skill, _)| {
                (from.is_empty() || from.contains(skill)) && !sheet.contains_key(skill)
            });
            list
        })
    });
    let count = move || Progress {
        have: draft.with(|draft| draft.skills.len()),
        total: offer.get().flatten().map_or(0, |offer| offer.choose.into()),
    };
    view! {
        <div class="level-step" data-testid="level-up-skills">
            <StepHead title=Signal::stored("Skills".to_owned()) pool=Signal::derive(count) />
            <SkillBoxes
                draft
                list
                testid="level-up-skill"
                read=|draft| &draft.skills
                toggle=LevelUpDraft::toggle_skill
            />
        </div>
    }
}

/// Skills that count the proficiency bonus twice from now on.
#[component]
fn ExpertiseStep(level: Level) -> impl IntoView {
    let Level { draft, .. } = level;
    let offer = level.part(|plan| plan.offers.expertise);
    let sheet = sheet_skills(level);
    let list = Memo::new(move |_| {
        sheet.with(|sheet| {
            draft.with(|draft| {
                let mut list = SKILLS.to_vec();
                list.retain(|(skill, _)| {
                    sheet.get(skill) == Some(&SkillProficiency::Proficient)
                        || draft.skills.contains(skill)
                });
                list
            })
        })
    });
    let count = move || Progress {
        have: draft.with(|draft| draft.expertise.len()),
        total: offer.get().unwrap_or_default(),
    };
    view! {
        <div class="level-step" data-testid="level-up-expertise">
            <StepHead title=Signal::stored("Expertise".to_owned()) pool=Signal::derive(count) />
            <p class="muted">"The proficiency bonus counts twice for these skills."</p>
            <SkillBoxes
                draft
                list
                testid="level-up-expert"
                read=|draft| &draft.expertise
                toggle=LevelUpDraft::toggle_expertise
            />
        </div>
    }
}

/// A box to tick for every skill of a list.
#[component]
fn SkillBoxes(
    draft: RwSignal<LevelUpDraft>,
    list: Memo<Vec<(Skill, &'static str)>>,
    testid: &'static str,
    read: fn(&LevelUpDraft) -> &BTreeSet<Skill>,
    toggle: fn(&mut LevelUpDraft, Skill),
) -> impl IntoView {
    let row = move |(skill, label): (Skill, &'static str)| {
        view! {
            <label class="check">
                <input
                    type="checkbox"
                    data-testid=testid
                    data-name=label
                    prop:checked=move || draft.with(|draft| read(draft).contains(&skill))
                    on:change=move |_| draft.update(|draft| toggle(draft, skill))
                />
                <span>{label}</span>
            </label>
        }
    };
    view! {
        <div class="skill-grid">
            <For each=move || list.get() key=|(skill, _)| *skill children=row />
        </div>
    }
}

/// New cantrips, or new spells of the other levels.
#[component]
fn SpellStep(level: Level, cantrips: bool) -> impl IntoView {
    let Level {
        state,
        entity_id,
        draft,
        ..
    } = level;
    let offer = Memo::new(move |_| {
        level
            .plan
            .with(|plan| plan.as_ref().and_then(|plan| plan.spells.clone()))
    });
    let pool = Memo::new(move |_| {
        offer.with(|offer| {
            offer.as_ref().map_or_else(Progress::default, |offer| {
                if cantrips {
                    offer.cantrips.into()
                } else {
                    offer.spells.into()
                }
            })
        })
    });
    let own = Memo::new(move |_| {
        state
            .with(|state| {
                let stats = state.statblock(entity_id)?;
                let blocks = stats.spellcasting.as_ref()?;
                let single = stats.levels.as_ref().is_none_or(|levels| levels.len() < 2);
                let class = offer.with(|offer| offer.as_ref().map(|offer| offer.class.clone()))?;
                Some(own_spells(blocks, &class, single))
            })
            .unwrap_or_default()
    });
    let picked = Memo::new(move |_| {
        draft.with(|draft| {
            let picked = draft.picked(cantrips);
            picked.map(|spell| spell.name.clone()).collect::<Vec<_>>()
        })
    });
    // A list with nothing left to choose is only in the way.
    let choosing =
        Memo::new(move |_| pool.with(|pool| pool.open() > 0) || !picked.with(Vec::is_empty));
    let title = move || {
        if cantrips {
            "Cantrips".to_owned()
        } else {
            let learns = offer.with(|offer| offer.as_ref().map(|offer| offer.learns));
            learns.map_or("Spells", pool_title).to_owned()
        }
    };
    let notes = move || {
        let notes = offer.with(|offer| offer.as_ref().map(spell_notes));
        notes.unwrap_or_default().join(" ")
    };
    let always = Memo::new(move |_| {
        offer.with(|offer| {
            offer
                .as_ref()
                .map(|offer| offer.always.join(", "))
                .unwrap_or_default()
        })
    });
    let testid = if cantrips {
        "level-up-cantrips"
    } else {
        "level-up-spells"
    };
    let remove = move |name: String| {
        draft.update(|draft| draft.toggle_spell(written(&name, LearnsDto::Known, cantrips)));
    };
    view! {
        <div class="level-step" data-testid=testid>
            <StepHead title=Signal::derive(title) pool />
            <Show when=move || !cantrips>
                <p class="muted" data-testid="level-up-spell-notes">{notes}</p>
                <Show when=move || !always.with(String::is_empty)>
                    <p data-testid="level-up-always">
                        "Your subclass adds " <span class="written">{move || always.get()}</span>
                        ". They are always prepared and do not count."
                    </p>
                </Show>
                <Trade draft offer own />
            </Show>
            <Picked names=picked on_remove=Callback::new(remove) />
            <Show when=move || choosing.get()>
                <SpellPicker level offer own cantrips />
            </Show>
        </div>
    }
}

/// A known spell to give up for another one.
#[component]
fn Trade(
    draft: RwSignal<LevelUpDraft>,
    offer: Memo<Option<SpellOfferDto>>,
    own: Memo<Vec<SpellEntry>>,
) -> impl IntoView {
    let allowed =
        Memo::new(move |_| offer.with(|offer| offer.as_ref().is_some_and(|offer| offer.trade)));
    let forget = Memo::new(move |_| draft.with(|draft| draft.forget));
    let options = move || {
        own.get()
            .into_iter()
            .filter(|spell| spell.level != Some(0))
            .map(|spell| {
                let id = spell.id;
                view! {
                    <option value=id.to_string() selected=move || forget.get() == Some(id)>
                        {spell.name}
                    </option>
                }
            })
            .collect_view()
    };
    let choose = move |event| {
        let raw = event_target_value(&event);
        let spell = own.with_untracked(|own| {
            let mut spells = own.iter().map(|spell| spell.id);
            spells.find(|id| id.to_string() == raw)
        });
        draft.update(|draft| draft.forget = spell);
    };
    view! {
        <Show when=move || allowed.get()>
            <div class="field-row">
                <label>
                    <span>"Trade one you know for another"</span>
                    <select data-testid="level-up-trade" on:change=choose>
                        <option value="">"Keep them all"</option>
                        {options}
                    </select>
                </label>
            </div>
        </Show>
    }
}

/// The spells that the class can take now, by level.
#[component]
fn SpellPicker(
    level: Level,
    offer: Memo<Option<SpellOfferDto>>,
    own: Memo<Vec<SpellEntry>>,
    cantrips: bool,
) -> impl IntoView {
    let Level { state, draft, .. } = level;
    let spells = RwSignal::new(Vec::<SpellSummaryDto>::new());
    load_spells(state, move |loaded| {
        let _ = spells.try_set(loaded);
    });
    let every_class = RwSignal::new(false);
    let typed = RwSignal::new(String::new());
    let groups = Memo::new(move |_| {
        offer.with(|offer| {
            let Some(offer) = offer else {
                return Vec::new();
            };
            let sheet = own.with(|own| hidden_spells(own, offer));
            let filter = SpellFilter {
                cantrips,
                every_class: every_class.get(),
                text: typed.get(),
            };
            spells.with(|spells| spell_choices(spells, offer, &sheet, &filter))
        })
    });
    let class_unknown = Memo::new(move |_| {
        offer.with(|offer| {
            offer.as_ref().is_some_and(|offer| {
                spells.with(|spells| !spells.is_empty() && !has_list(spells, offer))
            })
        })
    });
    let learns = move || {
        let learns = offer.with_untracked(|offer| offer.as_ref().map(|offer| offer.learns));
        learns.unwrap_or(LearnsDto::Known)
    };
    let row = move |(spell, classes): (SpellSummaryDto, bool)| {
        let id = spell.id.clone();
        let name = spell.name.clone();
        let label = name.clone();
        let tags = spell_tags(&spell.data, classes);
        let chosen = {
            let name = name.clone();
            Signal::derive(move || draft.with(|draft| draft.has_spell(&name)))
        };
        let toggle = move |()| {
            draft.update(|draft| draft.toggle_spell(learned(&spell, learns())));
        };
        view! {
            <PickRow name tags testid="level-up-spell" chosen on_toggle=Callback::new(toggle)>
                <EntryText state name=label id />
            </PickRow>
        }
    };
    let group = move |rank: u8| {
        let rows = move || {
            let classes = every_class.get() || class_unknown.get();
            groups.with(|groups| {
                let group = groups.iter().find(|(level, _)| *level == rank);
                let spells = group.map_or(&[][..], |(_, spells)| spells);
                let spells = spells.iter().cloned();
                spells.map(|spell| (spell, classes)).collect::<Vec<_>>()
            })
        };
        view! {
            <li class="pick-level" data-testid="level-up-spell-level">
                <Show when=move || !cantrips>
                    <h5>{spell_level_label(Some(rank))} " level"</h5>
                </Show>
                <ul>
                    <For
                        each=rows
                        key=|(spell, classes)| (spell.id.clone(), *classes)
                        children=row
                    />
                </ul>
            </li>
        }
    };
    let ranks =
        move || groups.with(|groups| groups.iter().map(|(level, _)| *level).collect::<Vec<_>>());
    let add = move |name: String| {
        let spell = spells.with_untracked(|spells| by_name(spells, &name, learns(), cantrips));
        draft.update(|draft| {
            if !draft.has_spell(&spell.name) {
                draft.toggle_spell(spell);
            }
        });
    };
    let testid = if cantrips {
        "level-up-cantrip-name"
    } else {
        "level-up-spell-name"
    };
    view! {
        <div class="field-row">
            <WriteIn label="Find by name" testid typed on_add=Callback::new(add) />
            <Show when=move || !class_unknown.get()>
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="level-up-every-class"
                        prop:checked=every_class
                        on:change=move |event| every_class.set(event_target_checked(&event))
                    />
                    <span>"Spells of every class"</span>
                </label>
            </Show>
        </div>
        <Show when=move || class_unknown.get()>
            <p class="muted">"No list is known for this class, so here are all spells."</p>
        </Show>
        <Show
            when=move || groups.with(|groups| !groups.is_empty())
            fallback=|| view! { <p class="muted">"No other spell with that name."</p> }
        >
            <ul class="pick-list" data-testid="level-up-spell-list">
                <For each=ranks key=|rank| *rank children=group />
            </ul>
        </Show>
    }
}
