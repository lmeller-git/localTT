//! The pages of the form for a new character, one step for each choice.

use leptos::prelude::*;
use localtt_core::types::{Ability, ContentRef, RefId, Skill};
use localtt_protocol::{
    ContentKindDto,
    ContentSummaryDto,
    EquipmentOfferDto,
    EquipmentOptionDto,
    KnownRaceDto,
    LearnsDto,
    OriginDto,
    PersonDto,
    SpellSummaryDto,
    TrainingOfferDto,
    TraitOptionsDto,
};

use super::{
    api::{load_spells, run_task},
    creation::Guide,
    level_choices::{
        Choices,
        EntryText,
        KnownEntries,
        PickField,
        PickRow,
        Picked,
        SkillBoxes,
        StepHead,
        WriteIn,
    },
    level_up::HitDieField,
    links::LinkField,
    rolling,
    text::LinkHint,
};
use crate::{
    combat,
    commands::roll_command,
    creation::{
        CreationDraft,
        Page,
        SCORES,
        ScoreWay,
        Trained,
        add_suggestion,
        capitalized,
        first_level_lines,
        kinds_of,
        main_races,
        open_items,
        option_text,
        race_points,
        race_points_text,
        training_title,
    },
    editing::{ABILITIES, SKILLS},
    format::ref_text,
    level_up::{Pick, Progress, learned, spell_tags},
};

/// What is rolled for one score.
const SCORE_DICE: &str = "4d6kh3";

#[component]
pub(super) fn PageView(guide: Guide, page: Page) -> impl IntoView {
    match page {
        Page::Race => view! { <RacePage guide /> }.into_any(),
        Page::Class => view! { <ClassPage guide /> }.into_any(),
        Page::Scores => view! { <ScorePage guide /> }.into_any(),
        Page::Background => view! { <BackgroundPage guide /> }.into_any(),
        Page::Equipment => view! { <EquipmentPage guide /> }.into_any(),
        Page::Person => view! { <PersonPage guide /> }.into_any(),
    }
}

fn one(chosen: bool) -> Progress {
    Progress {
        have: usize::from(chosen),
        total: 1,
    }
}

/// The race, its kind, and what the two leave to choose.
#[component]
fn RacePage(guide: Guide) -> impl IntoView {
    let Guide { state, draft, .. } = guide;
    let races = guide.part(|plan| plan.races.clone());
    let main = move || entries_of(races.with(|races| main_races(races)));
    let name = Memo::new(move |_| draft.with(|draft| draft.race.text.clone()));
    let linked = move || draft.with(|draft| draft.race.linked());
    let kinds = Memo::new(move |_| races.with(|races| name.with(|name| kinds_of(races, name))));
    let take = move |link: Option<ContentRef>| {
        draft.update(|draft| races.with_untracked(|races| draft.take_race(link, races)));
    };
    let count = move || one(name.with(|name| !name.trim().is_empty()));
    let traits = guide.part(|plan| plan.race.traits.clone());
    let points = guide.part(|plan| race_points_text(&plan.race));
    let options = guide.part(|plan| plan.race.options.clone());
    let feats = guide.part(|plan| plan.race.feats.clone());
    view! {
        <div data-testid="guide-race-step">
            <StepHead title=Signal::stored("Race".to_owned()) pool=Signal::derive(count) />
            <KnownEntries
                state
                entries=Signal::derive(main)
                testid="guide-race"
                chosen=name
                on_pick=Callback::new(take)
            />
            <LinkField
                state
                label="By name"
                kind=ContentKindDto::Race
                testid="guide-race-name"
                note="Its traits come with it."
                value=name
                linked=Signal::derive(linked)
                on_type=Callback::new(move |text: String| {
                    draft.update(|draft| draft.write_race(&text));
                })
                on_pick=Callback::new(move |link| take(Some(link)))
            />
        </div>
        <Show when=move || kinds.with(|kinds| !kinds.is_empty())>
            <SubraceStep guide kinds />
        </Show>
        <Show when=move || traits.with(|traits| !traits.is_empty())>
            <div class="level-step" data-testid="guide-traits">
                <h4>"What comes with it"</h4>
                <ul>
                    <Show when=move || points.with(|points| !points.is_empty())>
                        <li>{move || points.get()}</li>
                    </Show>
                    <For each=move || traits.get() key=Clone::clone let:line>
                        <li>{line}</li>
                    </For>
                </ul>
            </div>
        </Show>
        <FreePoints guide />
        <For
            each=move || options.get()
            key=|options| options.name.clone()
            children=move |options| view! { <TraitStep guide options /> }
        />
        <CantripStep guide />
        <Show when=move || feats.with(|feats| !feats.is_empty())>
            <div class="level-step" data-testid="guide-feat">
                <StepHead
                    title=Signal::stored("Feat".to_owned())
                    pool=Signal::derive(move || one(draft.with(|draft| draft.feat.choice().is_some())))
                />
                <KnownEntries
                    state
                    entries=feats
                    testid="guide-known-feat"
                    chosen=Signal::derive(move || draft.with(|draft| draft.feat.text.clone()))
                    on_pick=Callback::new(move |link: Option<ContentRef>| {
                        draft
                            .update(|draft| {
                                draft.feat = link.map(Into::into).unwrap_or_default();
                            });
                    })
                />
                <PickField
                    state
                    draft
                    label="By name"
                    kind=ContentKindDto::Feat
                    testid="guide-feat-name"
                    note="Goes to the features."
                    read=|draft: &CreationDraft| &draft.feat
                    pick=|draft: &mut CreationDraft| &mut draft.feat
                />
            </div>
        </Show>
        <TrainingSteps guide origin=OriginDto::Race />
    }
}

fn entries_of(races: Vec<KnownRaceDto>) -> Vec<ContentSummaryDto> {
    races.into_iter().map(|race| race.entry).collect()
}

/// Which kind of the race.
#[component]
fn SubraceStep(guide: Guide, kinds: Memo<Vec<KnownRaceDto>>) -> impl IntoView {
    let Guide { state, draft, .. } = guide;
    let name = Memo::new(move |_| draft.with(|draft| draft.subrace.text.clone()));
    let rows = move || entries_of(kinds.get());
    let take = move |link| draft.update(|draft| draft.take_subrace(link));
    view! {
        <div class="level-step" data-testid="guide-subrace-step">
            <StepHead
                title=Signal::derive(move || {
                    draft.with(|draft| format!("Which kind of {}", draft.race.text))
                })
                pool=Signal::derive(move || one(name.with(|name| !name.is_empty())))
            />
            <KnownEntries
                state
                entries=Signal::derive(rows)
                testid="guide-subrace"
                chosen=name
                on_pick=Callback::new(take)
                note="The free rules have only this one. For another, leave this open and write its \
                      traits on the sheet, or add it with a pack."
            />
        </div>
    }
}

/// Points of the race that go where the player wants.
#[component]
fn FreePoints(guide: Guide) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let race = guide.part(|plan| plan.race.clone());
    let total = Memo::new(move |_| race.with(|race| usize::from(race.free_abilities)));
    let count = move || Progress {
        have: draft.with(|draft| draft.race_abilities.len()),
        total: total.get(),
    };
    let rows = move || {
        let mut rows = ABILITIES.to_vec();
        race.with(|race| rows.retain(|(ability, _)| !race.abilities.contains_key(ability)));
        rows
    };
    let row = move |(ability, label): (Ability, &'static str)| {
        view! {
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="guide-race-point"
                    data-name=label
                    prop:checked=move || draft.with(|draft| draft.race_abilities.contains(&ability))
                    on:change=move |_| draft.update(|draft| draft.toggle_ability(ability))
                />
                <span>{label}</span>
            </label>
        }
    };
    view! {
        <Show when=move || total.get().gt(&0)>
            <div class="level-step" data-testid="guide-race-points">
                <StepHead title=Signal::stored("One point more on".to_owned()) pool=Signal::derive(count) />
                <div class="skill-grid">
                    <For each=rows key=|(ability, _)| *ability children=row />
                </div>
            </div>
        </Show>
    }
}

/// A trait with options, such as a draconic ancestry.
#[component]
fn TraitStep(guide: Guide, options: TraitOptionsDto) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let feature = StoredValue::new(options.name.clone());
    let chosen = Memo::new(move |_| {
        draft.with(|draft| {
            let option = feature.with_value(|feature| draft.option_of(feature).map(str::to_owned));
            option.unwrap_or_default()
        })
    });
    let buttons = options
        .from
        .into_iter()
        .map(|name| {
            let is_it = name.clone();
            let shown = name.clone();
            view! {
                <button
                    type="button"
                    data-testid="guide-trait-option"
                    aria-pressed=move || chosen.with(|chosen| *chosen == is_it).to_string()
                    on:click=move |_| {
                        draft
                            .update(|draft| {
                                feature.with_value(|feature| draft.take_option(feature, &name));
                            });
                    }
                >
                    {shown}
                </button>
            }
        })
        .collect_view();
    let title = options.name.clone();
    let label = options.name.clone();
    view! {
        <div class="level-step" data-testid="guide-trait" data-feature=options.name>
            <StepHead
                title=Signal::stored(title)
                pool=Signal::derive(move || one(chosen.with(|chosen| !chosen.is_empty())))
            />
            <div class="choices wrap" role="group" aria-label=label>
                {buttons}
            </div>
        </div>
    }
}

/// Cantrips of the player's choice that the race gives.
#[component]
fn CantripStep(guide: Guide) -> impl IntoView {
    let Guide { state, draft, .. } = guide;
    let open = guide.part(|plan| {
        let cantrips = plan.race.cantrips.iter();
        let open = cantrips.filter(|cantrip| cantrip.name.is_none());
        open.map(|cantrip| cantrip.class.clone())
            .collect::<Vec<_>>()
    });
    let total = Memo::new(move |_| open.with(Vec::len));
    let spells = RwSignal::new(Vec::<SpellSummaryDto>::new());
    Effect::new(move |_| {
        if total.get() > 0 && spells.with_untracked(Vec::is_empty) {
            load_spells(state, move |loaded| {
                let _ = spells.try_set(loaded);
            });
        }
    });
    let rows = move || {
        let of_class = |spell: &SpellSummaryDto, class: &Option<String>| {
            class.as_ref().is_none_or(|class| {
                let mut classes = spell.data.classes.iter();
                classes.any(|of| of.eq_ignore_ascii_case(class))
            })
        };
        open.with(|open| {
            spells.with(|spells| {
                let mut rows: Vec<_> = spells
                    .iter()
                    .filter(|spell| spell.data.level == 0)
                    .filter(|spell| open.iter().any(|class| of_class(spell, class)))
                    .cloned()
                    .collect();
                rows.sort_by(|left, right| left.name.cmp(&right.name));
                rows
            })
        })
    };
    let row = move |spell: SpellSummaryDto| {
        let name = spell.name.clone();
        let id = spell.id.clone();
        let tags = spell_tags(&spell.data, false);
        let is_it = name.clone();
        let label = name.clone();
        let chosen = Signal::derive(move || draft.with(|draft| draft.has_cantrip(&is_it)));
        let toggle = move |()| {
            let spell = learned(&spell, LearnsDto::Known);
            draft.update(|draft| draft.toggle_cantrip(spell, total.get_untracked()));
        };
        view! {
            <PickRow name tags testid="guide-cantrip" chosen on_toggle=Callback::new(toggle)>
                <EntryText state name=label id />
            </PickRow>
        }
    };
    let count = move || Progress {
        have: draft.with(|draft| draft.race_cantrips.len()),
        total: total.get(),
    };
    view! {
        <Show when=move || total.get().gt(&0)>
            <div class="level-step" data-testid="guide-cantrips">
                <StepHead title=Signal::stored("Cantrip".to_owned()) pool=Signal::derive(count) />
                <ul class="pick-list">
                    <For each=rows key=|spell| spell.id.clone() children=row />
                </ul>
            </div>
        </Show>
    }
}

/// The class and everything its first level asks for.
#[component]
fn ClassPage(guide: Guide) -> impl IntoView {
    let Guide {
        state,
        draft,
        class,
        ..
    } = guide;
    let level = guide.level();
    let known = guide.part(|plan| plan.classes.clone());
    let name = Memo::new(move |_| class.with(|class| class.class.text.clone()));
    // What was chosen for the class of before goes with it.
    let change = move |write: &dyn Fn(&mut Pick)| {
        class.update(|class| {
            write(&mut class.class);
            class.class_changed();
        });
        draft.update(CreationDraft::class_changed);
    };
    let take = move |link: Option<ContentRef>| {
        change(&|pick| *pick = link.clone().map(Into::into).unwrap_or_default());
    };
    let brings = guide.part(|plan| {
        let class = plan.class.as_ref();
        class.map(first_level_lines).unwrap_or_default()
    });
    view! {
        <div data-testid="guide-class-step">
            <StepHead
                title=Signal::stored("Class".to_owned())
                pool=Signal::derive(move || one(name.with(|name| !name.trim().is_empty())))
            />
            <KnownEntries
                state
                entries=known
                testid="guide-class"
                chosen=name
                on_pick=Callback::new(take)
            />
            <div class="field-row">
                <LinkField
                    state
                    label="By name"
                    kind=ContentKindDto::Class
                    testid="guide-class-name"
                    note="Hit die, features and spells come from this class."
                    value=name
                    linked=Signal::derive(move || class.with(|class| class.class.linked()))
                    on_type=Callback::new(move |text: String| {
                        change(&|pick| pick.text.clone_from(&text));
                    })
                    on_pick=Callback::new(move |link| take(Some(link)))
                />
                <HitDieField level />
            </div>
        </div>
        <Show when=move || brings.with(|lines| !lines.is_empty())>
            <div class="level-step" data-testid="guide-class-brings">
                <h4>"What comes with it"</h4>
                <ul>
                    <For each=move || brings.get() key=Clone::clone let:line>
                        <li>{line}</li>
                    </For>
                </ul>
            </div>
        </Show>
        <Choices level />
        <TrainingSteps guide origin=OriginDto::Class />
        <p class="muted">
            "This makes a character of level 1. For a higher one, create it and press Level up on the sheet."
        </p>
    }
}

/// The ability scores.
#[component]
fn ScorePage(guide: Guide) -> impl IntoView {
    let Guide { state, draft, .. } = guide;
    let order = guide.part(|plan| plan.score_order.clone());
    let way = Memo::new(move |_| draft.with(|draft| draft.scores.way()));
    let button = move |to: ScoreWay, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (way.get() == to).to_string()
                on:click=move |_| {
                    let order = order.get_untracked();
                    draft.update(|draft| draft.scores.decide(to, &order));
                }
            >
                {label}
            </button>
        }
    };
    let roll = move |_| {
        let audience = state.with_untracked(rolling::audience);
        let command = match roll_command(SCORE_DICE, None, audience) {
            Ok(command) => command,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        run_task(state, move |sender| async move {
            let mut rolls = Vec::with_capacity(SCORES);
            for number in 1..=SCORES {
                let applied = sender.send(&command).await?;
                rolling::show(state, format!("Score {number} of {SCORES}"), &applied.feed);
                rolls.extend(combat::first_roll(&applied.feed).map(|roll| roll.result.total));
            }
            let order = order.try_get_untracked().unwrap_or_default();
            draft.update(|draft| draft.scores.roll(rolls, &order));
            Ok(())
        });
    };
    let about = move || match way.get() {
        ScoreWay::Array => "Everybody gets the same six numbers. Put them where you want them.",
        ScoreWay::Points => "27 points to spend. The steps to 14 and to 15 cost two points each.",
        ScoreWay::Rolled => {
            "Four dice for each score, without the lowest. Then put them where you want them."
        }
        ScoreWay::Typed => "Any number from 1 to 30, for scores you have already.",
    };
    let hands_out = Memo::new(move |_| draft.with(|draft| draft.scores.has_numbers()));
    let rows = ABILITIES
        .map(|(ability, label)| view! { <ScoreRow guide ability label /> })
        .collect_view();
    view! {
        <div data-testid="guide-scores">
            <h4>"Ability scores"</h4>
            <div class="choices wrap" role="group" aria-label="How to decide the scores">
                {button(ScoreWay::Array, "Fixed numbers", "guide-array")}
                {button(ScoreWay::Points, "Buy with points", "guide-points")}
                {button(ScoreWay::Rolled, "Roll", "guide-rolled")}
                {button(ScoreWay::Typed, "Type them in", "guide-typed")}
            </div>
            <p class="muted">{about}</p>
            <div class="field-row">
                <Show when=move || way.get() == ScoreWay::Rolled>
                    <button
                        type="button"
                        data-testid="guide-roll"
                        disabled=move || state.with(|state| state.busy)
                        on:click=roll
                    >
                        "Roll six scores"
                    </button>
                </Show>
                <Show when=move || way.get() == ScoreWay::Points>
                    <strong data-testid="guide-points-left">
                        {move || {
                            let left = draft.with(|draft| draft.scores.points_left());
                            left.map(|left| format!("{left} points left"))
                        }}
                    </strong>
                </Show>
                <Show when=move || hands_out.get()>
                    <button
                        type="button"
                        data-testid="guide-suggest"
                        on:click=move |_| {
                            let order = order.get_untracked();
                            draft.update(|draft| draft.scores.suggest(&order));
                        }
                    >
                        "Best for the class"
                    </button>
                </Show>
            </div>
            <div class="guide-scores">{rows}</div>
        </div>
    }
}

/// One score: the number, what the race adds, and the sum.
#[component]
fn ScoreRow(guide: Guide, ability: Ability, label: &'static str) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let race = guide.part(|plan| plan.race.clone());
    let own = Memo::new(move |_| draft.with(|draft| draft.scores.of(ability)));
    let added =
        Memo::new(move |_| race.with(|race| draft.with(|draft| race_points(race, draft, ability))));
    let way =
        Memo::new(move |_| draft.with(|draft| (draft.scores.way(), draft.scores.has_numbers())));
    let values = Memo::new(move |_| draft.with(|draft| draft.scores.values()));
    let step = move |up: bool| {
        let (sign, name) = if up {
            ("+", format!("Raise {label}"))
        } else {
            ("-", format!("Lower {label}"))
        };
        view! {
            <button
                type="button"
                aria-label=name
                disabled=move || !draft.with(|draft| draft.scores.can_buy(ability, up))
                on:click=move |_| draft.update(|draft| draft.scores.buy(ability, up))
            >
                {sign}
            </button>
        }
    };
    let number = move || {
        match way.get() {
        (ScoreWay::Array | ScoreWay::Rolled, true) => view! {
            <select
                aria-label=label
                on:change=move |event| {
                    if let Ok(number) = event_target_value(&event).parse() {
                        draft.update(|draft| draft.scores.place(ability, number));
                    }
                }
            >
                {move || {
                    values
                        .get()
                        .into_iter()
                        .map(|value| {
                            view! {
                                <option value=value.to_string() prop:selected=move || own.get() == value>
                                    {value}
                                </option>
                            }
                        })
                        .collect_view()
                }}
            </select>
        }
        .into_any(),
        (ScoreWay::Points, _) => view! {
            {step(false)}
            <strong>{own}</strong>
            {step(true)}
        }
        .into_any(),
        (ScoreWay::Typed, _) => view! {
            <input
                type="number"
                min="1"
                max="30"
                aria-label=label
                prop:value=move || own.get().to_string()
                on:input=move |event| {
                    let raw = event_target_value(&event);
                    draft.update(|draft| draft.scores.write(ability, &raw));
                }
            />
        }
        .into_any(),
        (ScoreWay::Array | ScoreWay::Rolled, false) => {
            view! { <span class="muted">"not rolled"</span> }.into_any()
        }
    }
    };
    view! {
        <div class="guide-score" data-testid="guide-score" data-ability=label>
            <span class="label">{label}</span>
            <span class="guide-number">{number}</span>
            <span class="muted">
                {move || (added.get() != 0).then(|| format!("+{} race", added.get()))}
            </span>
            <strong data-testid="guide-total" title="Score with what the race adds">
                {move || own.get() + added.get()}
            </strong>
        </div>
    }
}

/// The background, and the skills that it and the race leave open.
#[component]
fn BackgroundPage(guide: Guide) -> impl IntoView {
    let Guide { state, draft, .. } = guide;
    let known = guide.part(|plan| plan.backgrounds.clone());
    let feature = guide.part(|plan| plan.background.feature.clone());
    let name = Memo::new(move |_| draft.with(|draft| draft.background.text.clone()));
    let described = guide.part(|plan| plan.background.entry.is_some());
    let own = Memo::new(move |_| !described.get() && name.with(|name| !name.trim().is_empty()));
    view! {
        <div data-testid="guide-background-step">
            <StepHead
                title=Signal::stored("Background".to_owned())
                pool=Signal::derive(move || one(name.with(|name| !name.trim().is_empty())))
            />
            <KnownEntries
                state
                entries=known
                testid="guide-background"
                chosen=name
                on_pick=Callback::new(move |link| draft.update(|draft| draft.take_background(link)))
                note="The free rules have only this one. Type the name of another or of your own, and \
                      choose what it gives below."
            />
            <LinkField
                state
                label="By name"
                kind=ContentKindDto::Background
                testid="guide-background-name"
                note="Its skills, feature and equipment come with it."
                value=name
                linked=Signal::derive(move || draft.with(|draft| draft.background.linked()))
                on_type=Callback::new(move |text: String| {
                    draft.update(|draft| draft.write_background(&text));
                })
                on_pick=Callback::new(move |link| {
                    draft.update(|draft| draft.take_background(Some(link)));
                })
            />
            <Show when=move || described.get() && feature.with(|feature| !feature.is_empty())>
                <p>"Feature: " <strong data-testid="guide-feature">{feature}</strong></p>
            </Show>
            <Show when=move || own.get()>
                <label>
                    <span>"Its feature"</span>
                    <input
                        type="text"
                        data-testid="guide-own-feature"
                        prop:value=move || draft.with(|draft| draft.background_feature.clone())
                        on:input=move |event| {
                            draft
                                .update(|draft| draft.background_feature = event_target_value(&event));
                        }
                    />
                </label>
            </Show>
        </div>
        <OriginSkills guide />
        <TrainingSteps guide origin=OriginDto::Background />
    }
}

/// Skills that race and background leave to choose.
#[component]
fn OriginSkills(guide: Guide) -> impl IntoView {
    let Guide { draft, class, .. } = guide;
    let offer = guide.part(|plan| plan.skills.clone());
    let fixed = guide.part(|plan| plan.fixed_skills.clone());
    let list = Memo::new(move |_| {
        let from = offer.get().map(|offer| offer.from).unwrap_or_default();
        let mut list = SKILLS.to_vec();
        list.retain(|(skill, _)| {
            (from.is_empty() || from.contains(skill))
                && !fixed.with(|fixed| fixed.contains(skill))
                && !class.with(|class| class.skills.contains(skill))
        });
        list
    });
    let count = move || Progress {
        have: draft.with(|draft| draft.skills.len()),
        total: offer.get().map_or(0, |offer| offer.choose.into()),
    };
    let given = move || {
        let names = fixed.with(|fixed| {
            let names = SKILLS.iter().filter(|(skill, _)| fixed.contains(skill));
            names.map(|(_, label)| *label).collect::<Vec<_>>()
        });
        names.join(", ")
    };
    view! {
        <Show when=move || fixed.with(|fixed| !fixed.is_empty()) || offer.with(Option::is_some)>
            <div class="level-step" data-testid="guide-skills">
                <Show
                    when=move || offer.with(Option::is_some)
                    fallback=|| view! { <h4>"Skills"</h4> }
                >
                    <StepHead title=Signal::stored("Skills".to_owned()) pool=Signal::derive(count) />
                </Show>
                <Show when=move || fixed.with(|fixed| !fixed.is_empty())>
                    <p>"From race and background: " {given} "."</p>
                </Show>
                <Show when=move || offer.with(Option::is_some)>
                    <SkillBoxes
                        draft
                        list
                        testid="guide-skill"
                        read=|draft: &CreationDraft| &draft.skills
                        toggle=|draft: &mut CreationDraft, skill: Skill| draft.toggle_skill(skill)
                    />
                </Show>
            </div>
        </Show>
    }
}

/// The tools and languages that one source leaves to choose.
#[component]
fn TrainingSteps(guide: Guide, origin: OriginDto) -> impl IntoView {
    let offers = guide.part(|plan| plan.training.clone());
    let mine = move || {
        let mut offers = offers.get();
        offers.retain(|offer| offer.origin == origin);
        offers
    };
    view! {
        <For
            each=mine
            key=|offer| offer.kind
            children=move |offer| {
                let kind = offer.kind;
                let now = Memo::new(move |_| {
                    offers
                        .with(|offers| {
                            let mut offers = offers.iter();
                            offers
                                .find(|offer| offer.origin == origin && offer.kind == kind)
                                .cloned()
                        })
                        .unwrap_or_else(|| offer.clone())
                });
                view! { <TrainingStep guide offer=now /> }
            }
        />
    }
}

#[component]
fn TrainingStep(guide: Guide, offer: Memo<TrainingOfferDto>) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let kind = offer.with_untracked(|offer| offer.kind);
    let count = move || Progress {
        have: offer.with(|offer| draft.with(|draft| draft.chosen_of(offer))),
        total: offer.with(|offer| offer.choose.into()),
    };
    let known = Memo::new(move |_| offer.with(|offer| offer.choose > 0));
    let lists = Trained::of(kind)
        .iter()
        .map(|list| view! { <TrainingList guide offer list=*list /> })
        .collect_view();
    view! {
        <div class="level-step" data-testid="guide-training" data-kind=training_title(kind)>
            <Show
                when=move || known.get()
                fallback=move || {
                    view! {
                        <h4>{training_title(kind)}</h4>
                        <p class="muted">"Nothing is known about this one, so add what it gives."</p>
                    }
                }
            >
                <StepHead title=Signal::stored(training_title(kind).to_owned()) pool=Signal::derive(count) />
            </Show>
            {lists}
        </div>
    }
}

/// The boxes for one list, and one for a name that is not in it.
#[component]
fn TrainingList(guide: Guide, offer: Memo<TrainingOfferDto>, list: Trained) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let names = Memo::new(move |_| offer.with(|offer| list.offered(offer).to_vec()));
    let chosen = Memo::new(move |_| {
        offer.with(|offer| {
            draft.with(|draft| {
                let chosen = draft.trained(list, offer.origin).map(str::to_owned);
                chosen.collect::<Vec<_>>()
            })
        })
    });
    let toggle = move |name: &str| {
        offer.with_untracked(|offer| {
            draft.update(|draft| draft.toggle_training(offer, list, name));
        });
    };
    let typed_in = move || {
        let mut typed = chosen.get();
        names.with(|names| typed.retain(|name| !names.contains(name)));
        typed
    };
    let row = move |name: String| {
        let is_it = name.clone();
        let label = name.clone();
        let shown = capitalized(&name);
        view! {
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="guide-trained"
                    data-name=label
                    prop:checked=move || chosen.with(|chosen| chosen.contains(&is_it))
                    on:change=move |_| toggle(&name)
                />
                <span>{shown}</span>
            </label>
        }
    };
    let typed = RwSignal::new(String::new());
    let (label, testid) = match list {
        Trained::Tools => ("Another tool", "guide-tool-name"),
        Trained::Languages => ("Another language", "guide-language-name"),
    };
    view! {
        <Picked
            names=Signal::derive(typed_in)
            on_remove=Callback::new(move |name: String| toggle(&name))
        />
        <div class="skill-grid">
            <For each=move || names.get() key=Clone::clone children=row />
        </div>
        <div class="field-row">
            <WriteIn
                label
                testid
                typed
                on_add=Callback::new(move |name: String| {
                    if !chosen.with_untracked(|chosen| chosen.contains(&name)) {
                        toggle(&name);
                    }
                })
            />
        </div>
    }
}

/// What class and background give, or coins to buy it with.
#[component]
fn EquipmentPage(guide: Guide) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let offers = guide.part(|plan| plan.equipment.clone());
    let buys = Memo::new(move |_| draft.with(|draft| draft.buys));
    let way = move |to: bool, label: &'static str, testid: &'static str| {
        view! {
            <button
                type="button"
                data-testid=testid
                aria-pressed=move || (buys.get() == to).to_string()
                on:click=move |_| draft.update(|draft| draft.buys = to)
            >
                {label}
            </button>
        }
    };
    let coins = move || {
        view! {
            <label class="narrow">
                <span>"Gold pieces"</span>
                <input
                    type="number"
                    min="0"
                    data-testid="guide-gold"
                    prop:value=move || draft.with(|draft| draft.gold.clone())
                    on:input=move |event| draft.update(|draft| draft.gold = event_target_value(&event))
                />
            </label>
            <p class="muted">
                "Your DM says how much. Buy your equipment on the sheet, under Edit."
            </p>
        }
    };
    let line = move |offer: EquipmentOfferDto| view! { <EquipmentLine guide offer /> };
    view! {
        <h4>"Starting equipment"</h4>
        <div class="choices wrap" role="group" aria-label="How to get equipment">
            {way(false, "From class and background", "guide-given")}
            {way(true, "Buy it", "guide-bought")}
        </div>
        <Show when=move || !buys.get() fallback=coins>
            <Show
                when=move || offers.with(|offers| !offers.is_empty())
                fallback=|| {
                    view! {
                        <p class="muted">
                            "Choose a class or a background first. One that nothing is known about gives none, so add it on the sheet."
                        </p>
                    }
                }
            >
                // The whole offer is the key: another class can have as many lines.
                <For
                    each=move || offers.get()
                    key=|offer| {
                        let options = offer.options.iter().map(option_text).collect::<Vec<_>>();
                        (offer.origin, offer.line, options)
                    }
                    children=line
                />
            </Show>
            <p class="muted">"A pack comes unpacked: everything in it is on the sheet by itself."</p>
        </Show>
    }
}

/// One line of equipment: its options, and the items the taken one leaves open.
#[component]
fn EquipmentLine(guide: Guide, offer: EquipmentOfferDto) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let offer = StoredValue::new(offer);
    let chosen = Memo::new(move |_| {
        draft.with(|draft| offer.with_value(|offer| draft.equipment_option(offer)))
    });
    let single = offer.with_value(|offer| offer.options.len() == 1);
    let radio = offer.with_value(|offer| format!("equipment-{:?}-{}", offer.origin, offer.line));
    let row = move |(index, option): (usize, EquipmentOptionDto)| {
        let text = option_text(&option);
        let open = open_items(&option);
        let items = move || {
            let open = open.clone();
            (chosen.get() == Some(index) && !open.is_empty()).then(|| {
                let open = open.into_iter().enumerate();
                let fields =
                    open.map(|(slot, group)| view! { <ItemChoice guide offer place=slot group /> });
                view! { <div class="field-row">{fields.collect_view()}</div> }
            })
        };
        let label = text.clone();
        let choice = if single {
            view! { <span>{text}</span> }.into_any()
        } else {
            view! {
                <label class="check">
                    <input
                        type="radio"
                        name=radio.clone()
                        data-testid="guide-option"
                        data-name=label
                        prop:checked=move || chosen.get() == Some(index)
                        on:change=move |_| {
                            draft
                                .update(|draft| {
                                    offer.with_value(|offer| draft.take_equipment(offer, index));
                                });
                        }
                    />
                    <span>{text}</span>
                </label>
            }
            .into_any()
        };
        view! { <li>{choice} {items}</li> }
    };
    let options = offer.with_value(|offer| offer.options.clone());
    let rows = options.into_iter().enumerate().map(row).collect_view();
    view! {
        <ul class="level-step guide-line" data-testid="guide-line">
            {rows}
        </ul>
    }
}

/// An item of the player's choice from a group.
#[component]
fn ItemChoice(
    guide: Guide,
    offer: StoredValue<EquipmentOfferDto>,
    /// Which open item of the option.
    place: usize,
    group: String,
) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let groups = guide.part(|plan| plan.groups.clone());
    let label = group.clone();
    let items =
        Memo::new(move |_| groups.with(|groups| groups.get(&group).cloned().unwrap_or_default()));
    let chosen = Memo::new(move |_| {
        draft.with(|draft| {
            offer.with_value(|offer| {
                let item = draft.item_in(offer, place);
                item.map(|item| ref_text(item).to_owned())
            })
        })
    });
    let choose = move |event| {
        let raw = event_target_value(&event);
        let item = RefId::parse(&raw).ok().and_then(|id| {
            items.with_untracked(|items| {
                let item = items.iter().find(|item| item.id == id)?;
                Some(ContentRef {
                    id,
                    name: item.name.clone(),
                })
            })
        });
        draft.update(|draft| offer.with_value(|offer| draft.take_item(offer, place, item)));
    };
    let options = move || {
        items
            .get()
            .into_iter()
            .map(|item| {
                let name = item.name.clone();
                view! {
                    <option
                        value=item.id.to_string()
                        prop:selected=move || chosen.with(|chosen| chosen.as_ref() == Some(&name))
                    >
                        {item.name}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <label>
            <span>{capitalized(&label)}</span>
            <select data-testid="guide-item" on:change=choose>
                <option value="">"Choose one"</option>
                {options}
            </select>
        </label>
    }
}

/// Who the character is.
#[component]
fn PersonPage(guide: Guide) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let background = guide.part(|plan| plan.background.clone());
    view! {
        <h4>"The person"</h4>
        <p class="muted">"All of this can wait. You find it on the sheet under Edit."</p>
        <label>
            <span>"Alignment"</span>
            <input
                type="text"
                data-testid="guide-alignment"
                prop:value=move || draft.with(|draft| draft.person.alignment.clone())
                on:input=move |event| {
                    draft.update(|draft| draft.person.alignment = event_target_value(&event));
                }
            />
        </label>
        <PersonBox
            guide
            label="Personality traits"
            testid="guide-personality"
            text=|person| &mut person.personality
            ideas=Signal::derive(move || background.with(|from| from.personality.clone()))
        />
        <PersonBox
            guide
            label="Ideals"
            testid="guide-ideals"
            text=|person| &mut person.ideals
            ideas=Signal::derive(move || background.with(|from| from.ideals.clone()))
        />
        <PersonBox
            guide
            label="Bonds"
            testid="guide-bonds"
            text=|person| &mut person.bonds
            ideas=Signal::derive(move || background.with(|from| from.bonds.clone()))
        />
        <PersonBox
            guide
            label="Flaws"
            testid="guide-flaws"
            text=|person| &mut person.flaws
            ideas=Signal::derive(move || background.with(|from| from.flaws.clone()))
        />
        <LinkHint />
    }
}

/// A long box with the ideas of the background below it.
#[component]
fn PersonBox(
    guide: Guide,
    label: &'static str,
    testid: &'static str,
    text: fn(&mut PersonDto) -> &mut String,
    ideas: Signal<Vec<String>>,
) -> impl IntoView {
    let Guide { draft, .. } = guide;
    let written = Memo::new(move |_| {
        draft.with(|draft| {
            let mut person = draft.person.clone();
            std::mem::take(text(&mut person))
        })
    });
    let idea = move |idea: String| {
        let shown = idea.clone();
        view! {
            <li>
                <button
                    type="button"
                    class="link"
                    data-testid="guide-idea"
                    on:click=move |_| {
                        draft.update(|draft| add_suggestion(text(&mut draft.person), &idea));
                    }
                >
                    {shown}
                </button>
            </li>
        }
    };
    view! {
        <div class="level-step">
            <label>
                <span>{label}</span>
                <textarea
                    rows="2"
                    data-testid=testid
                    prop:value=written
                    on:input=move |event| {
                        let value = event_target_value(&event);
                        draft.update(|draft| *text(&mut draft.person) = value);
                    }
                ></textarea>
            </label>
            <Show when=move || ideas.with(|ideas| !ideas.is_empty())>
                <details data-testid=format!("{testid}-ideas")>
                    <summary>"Ideas from your background"</summary>
                    <ul>
                        <For each=move || ideas.get() key=Clone::clone children=idea />
                    </ul>
                </details>
            </Show>
        </div>
    }
}
