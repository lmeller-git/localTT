//! Edit forms for open documents, and deletion.

use std::collections::BTreeMap;

use leptos::prelude::*;
use localtt_core::types::{ClassLevelId, EntityId, HandoutContent, SkillProficiency};
use localtt_protocol::{CommandDto, EntityViewBodyDto, EntityViewDto};

use super::{
    api::{delete_entities, execute_command, run_task},
    classes::ClassField,
    create::DraftField,
    state::AppState,
};
use crate::{
    editing::{
        self,
        ABILITIES,
        CASTERS,
        COINS,
        HIT_DICE,
        LevelDraft,
        PageDraft,
        SIZES,
        SKILLS,
        SheetDraft,
    },
    format,
};

/// Unsaved pages of the session.
///
/// A half-written note survives opening another document, so looking up a
/// stat block never costs the text.
#[derive(Clone, Copy)]
pub(super) struct PageDrafts(RwSignal<BTreeMap<EntityId, PageDraft>>);

impl PageDrafts {
    /// Makes an empty set available to every document below the caller.
    pub(super) fn provide() {
        provide_context(Self(RwSignal::new(BTreeMap::new())));
    }

    /// Whether the document has unsaved text.
    pub(super) fn holds(id: EntityId) -> bool {
        use_context::<Self>()
            .is_some_and(|drafts| drafts.0.with_untracked(|drafts| drafts.contains_key(&id)))
    }
}

/// Sends the commands of a form and closes it once all are accepted.
fn save(
    state: RwSignal<AppState>,
    commands: Result<Vec<CommandDto>, String>,
    on_saved: impl FnOnce() + 'static,
) {
    match commands {
        Ok(commands) => run_task(state, move |sender| async move {
            for command in &commands {
                sender.send(command).await?;
            }
            on_saved();
            Ok(())
        }),
        Err(message) => state.update(|state| state.fail(message)),
    }
}

/// The edit form that fits the document.
#[component]
pub(super) fn EditForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
) -> impl IntoView {
    let view = state.with_untracked(|state| state.entity(entity_id).cloned())?;
    if let Some(EntityViewBodyDto::Statblock(stats)) = &view.body {
        let original = SheetDraft::new(&format::entity_name(&view), stats);
        return Some(view! { <SheetForm state entity_id editing original /> }.into_any());
    }
    let stored = stored_page(&view)?;
    Some(view! { <PageForm state entity_id editing stored /> }.into_any())
}

/// The page as the server last sent it.
fn stored_page(view: &EntityViewDto) -> Option<PageDraft> {
    let text = match view.body.as_ref()? {
        EntityViewBodyDto::Note(note) => Some(note.text.clone()),
        EntityViewBodyDto::Handout(handout) => match &handout.content {
            HandoutContent::Text { text } => Some(text.clone()),
            HandoutContent::Item { .. } | HandoutContent::Loot { .. } => None,
        },
        EntityViewBodyDto::Statblock(_) => return None,
    };
    Some(PageDraft {
        name: format::entity_name(view),
        text,
        rev: view.rev,
    })
}

#[component]
fn PageForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
    stored: PageDraft,
) -> impl IntoView {
    let drafts = expect_context::<PageDrafts>().0;
    let has_text = stored.text.is_some();
    let draft = RwSignal::new(
        drafts
            .with_untracked(|drafts| drafts.get(&entity_id).cloned())
            .unwrap_or(stored),
    );
    Effect::new(move |_| {
        let draft = draft.get();
        drafts.update(|drafts| {
            drafts.insert(entity_id, draft);
        });
    });
    let close = move || {
        editing.set(false);
        drafts.update(|drafts| {
            drafts.remove(&entity_id);
        });
    };
    let overtaken = move || {
        let known = state.with(|state| state.entity(entity_id).map(|entity| entity.rev));
        known.is_some_and(|rev| rev > draft.with(|draft| draft.rev))
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some(current) =
            state.with_untracked(|state| state.entity(entity_id).and_then(stored_page))
        else {
            return;
        };
        let commands = draft
            .get_untracked()
            .commands(&current, entity_id, current.rev);
        save(state, commands, close);
    };
    view! {
        <form class="command-form edit-form" data-testid="page-edit-form" on:submit=submit>
            {move || {
                overtaken()
                    .then(|| {
                        view! {
                            <p class="warning" role="status" data-testid="edit-overtaken">
                                "This page changed since you started. Saving replaces the newer version."
                            </p>
                        }
                    })
            }}
            <DraftField draft label="Title" testid="edit-name" read=|d| &d.name write=|d| &mut d.name />
            {has_text
                .then(|| {
                    view! {
                        <label>
                            <span>"Text"</span>
                            <textarea
                                name="edit_text"
                                class="written"
                                data-testid="edit-text"
                                rows="14"
                                prop:value=move || {
                                    draft.with(|draft| draft.text.clone().unwrap_or_default())
                                }
                                on:input=move |event| {
                                    draft
                                        .update(|draft| draft.text = Some(event_target_value(&event)));
                                }
                            ></textarea>
                        </label>
                    }
                })}
            <FormButtons state on_cancel=Callback::new(move |()| close()) />
        </form>
    }
}

#[component]
fn FormButtons(state: RwSignal<AppState>, on_cancel: Callback<()>) -> impl IntoView {
    view! {
        <div class="actions">
            <button
                type="submit"
                class="primary"
                data-testid="edit-save"
                disabled=move || state.with(|state| state.busy)
            >
                "Save changes"
            </button>
            <button type="button" data-testid="edit-cancel" on:click=move |_| on_cancel.run(())>
                "Discard"
            </button>
        </div>
    }
}

#[component]
fn SheetForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    editing: RwSignal<bool>,
    original: SheetDraft,
) -> impl IntoView {
    let draft = RwSignal::new(original.clone());
    let original = StoredValue::new(original);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let commands =
            original.with_value(|original| draft.get_untracked().commands(original, entity_id));
        save(state, commands, move || editing.set(false));
    };
    let ability_fields = ABILITIES
        .into_iter()
        .enumerate()
        .map(|(index, (_, label))| {
            view! {
                <label>
                    <span>{label}</span>
                    <input
                        type="number"
                        data-testid=format!("edit-{}", label.to_lowercase())
                        prop:value=move || draft.with(|draft| draft.abilities[index].clone())
                        on:input=move |event| {
                            draft
                                .update(|draft| {
                                    draft.abilities[index] = event_target_value(&event);
                                });
                        }
                    />
                </label>
            }
        })
        .collect_view();
    let saves = ABILITIES
        .into_iter()
        .map(|(ability, label)| {
            view! {
                <label class="check">
                    <input
                        type="checkbox"
                        prop:checked=move || draft.with(|draft| draft.saves.contains(&ability))
                        on:change=move |event| {
                            let proficient = event_target_checked(&event);
                            draft
                                .update(|draft| {
                                    if proficient {
                                        draft.saves.insert(ability);
                                    } else {
                                        draft.saves.remove(&ability);
                                    }
                                });
                        }
                    />
                    <span>{label}</span>
                </label>
            }
        })
        .collect_view();
    let skills = SKILLS
        .into_iter()
        .map(|(skill, label)| {
            let value = move || match draft.with(|draft| draft.skills.get(&skill).copied()) {
                None => "none",
                Some(SkillProficiency::Proficient) => "proficient",
                Some(SkillProficiency::Expertise) => "expertise",
            };
            view! {
                <label>
                    <span>{label}</span>
                    <select
                        prop:value=value
                        on:change=move |event| {
                            let level = match event_target_value(&event).as_str() {
                                "proficient" => Some(SkillProficiency::Proficient),
                                "expertise" => Some(SkillProficiency::Expertise),
                                _ => None,
                            };
                            draft
                                .update(|draft| match level {
                                    Some(level) => {
                                        draft.skills.insert(skill, level);
                                    }
                                    None => {
                                        draft.skills.remove(&skill);
                                    }
                                });
                        }
                    >
                        <option value="none" selected=value() == "none">"-"</option>
                        <option value="proficient" selected=value() == "proficient">"Proficient"</option>
                        <option value="expertise" selected=value() == "expertise">"Expertise"</option>
                    </select>
                </label>
            }
        })
        .collect_view();

    view! {
        <form class="command-form edit-form" data-testid="sheet-edit-form" on:submit=submit>
            <DraftField draft label="Name" testid="edit-name" read=|d| &d.name write=|d| &mut d.name />
            <div class="field-row">
                <DraftField
                    draft
                    label="Max HP"
                    testid="edit-max-hp"
                    kind="number"
                    read=|d| &d.max_hp
                    write=|d| &mut d.max_hp
                />
                <DraftField
                    draft
                    label="AC"
                    testid="edit-ac"
                    kind="number"
                    placeholder="computed"
                    read=|d| &d.ac
                    write=|d| &mut d.ac
                />
                <DraftField
                    draft
                    label="Passive Perc."
                    testid="edit-passive"
                    kind="number"
                    placeholder="computed"
                    read=|d| &d.passive
                    write=|d| &mut d.passive
                />
                <DraftField
                    draft
                    label="Speed (ft)"
                    testid="edit-walk"
                    kind="number"
                    read=|d| &d.speed.walk
                    write=|d| &mut d.speed.walk
                />
            </div>
            <div class="field-row">{ability_fields}</div>
            <LevelFields state draft />
            <IdentityFields draft />
            <div class="field-row">
                <DraftField
                    draft
                    label="Exhaustion"
                    testid="edit-exhaustion"
                    kind="number"
                    read=|d| &d.exhaustion
                    write=|d| &mut d.exhaustion
                />
                <label class="check">
                    <input
                        type="checkbox"
                        data-testid="edit-inspiration"
                        prop:checked=move || draft.with(|draft| draft.inspiration)
                        on:change=move |event| {
                            draft.update(|draft| draft.inspiration = event_target_checked(&event));
                        }
                    />
                    <span>"Inspiration"</span>
                </label>
            </div>
            <details>
                <summary>"Saves and skills"</summary>
                <div class="save-checks">{saves}</div>
                <div class="skill-grid">{skills}</div>
            </details>
            <CoinFields draft />
            <details data-testid="edit-traits">
                <summary>"Proficiencies, languages and movement"</summary>
                <TraitFields draft />
            </details>
            <details data-testid="edit-story">
                <summary>"Personality and story"</summary>
                <StoryFields draft />
            </details>
            <label>
                <span>"Notes"</span>
                <textarea
                    name="edit_notes"
                    class="written"
                    data-testid="edit-notes"
                    rows="5"
                    prop:value=move || draft.with(|draft| draft.notes.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.notes = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <FormButtons state on_cancel=Callback::new(move |()| editing.set(false)) />
        </form>
    }
}

/// One labelled text area bound to a field of the sheet.
#[component]
fn DraftText(
    draft: RwSignal<SheetDraft>,
    label: &'static str,
    testid: &'static str,
    read: fn(&SheetDraft) -> &String,
    write: fn(&mut SheetDraft) -> &mut String,
) -> impl IntoView {
    view! {
        <label>
            <span>{label}</span>
            <textarea
                name=testid
                class="written"
                data-testid=testid
                rows="2"
                prop:value=move || draft.with(|draft| read(draft).clone())
                on:input=move |event| {
                    draft.update(|draft| *write(draft) = event_target_value(&event));
                }
            ></textarea>
        </label>
    }
}

/// The class lines, which can be added and removed.
#[component]
fn LevelFields(state: RwSignal<AppState>, draft: RwSignal<SheetDraft>) -> impl IntoView {
    let ids = Memo::new(move |_| {
        draft.with(|draft| draft.levels.iter().map(|line| line.id).collect::<Vec<_>>())
    });
    view! {
        <For each=move || ids.get() key=|id| *id let:id>
            <div class="field-row" data-testid="edit-class-line">
                <ClassField
                    state
                    testid="edit-class"
                    value=Signal::derive(move || level_line(draft, id, |line| line.class.clone()))
                    linked=Signal::derive(move || level_line(draft, id, LevelDraft::linked))
                    on_type=Callback::new(move |text| {
                        update_level(draft, id, |line| line.class = text);
                    })
                    on_pick=Callback::new(move |class| {
                        update_level(draft, id, |line| line.pick(class));
                    })
                />
                <LevelField draft id label="Subclass" testid="edit-subclass" read=|l| &l.subclass write=|l| &mut l.subclass />
                <LevelField draft id label="Level" testid="edit-level" kind="number" read=|l| &l.level write=|l| &mut l.level />
                <button
                    type="button"
                    data-testid="edit-class-remove"
                    on:click=move |_| draft.update(|draft| draft.levels.retain(|line| line.id != id))
                >
                    "Remove"
                </button>
                <OwnClassFields draft id />
            </div>
        </For>
        <div>
            <button
                type="button"
                data-testid="edit-class-add"
                on:click=move |_| draft.update(|draft| draft.levels.push(LevelDraft::blank()))
            >
                "Add class"
            </button>
        </div>
    }
}

/// Reads the class line with the given id; the default once it is removed.
fn level_line<T: Default>(
    draft: RwSignal<SheetDraft>,
    id: ClassLevelId,
    read: impl FnOnce(&LevelDraft) -> T,
) -> T {
    draft.with(|draft| {
        draft
            .levels
            .iter()
            .find(|line| line.id == id)
            .map(read)
            .unwrap_or_default()
    })
}

/// Changes the class line with the given id.
fn update_level(
    draft: RwSignal<SheetDraft>,
    id: ClassLevelId,
    change: impl FnOnce(&mut LevelDraft),
) {
    draft.update(|draft| {
        if let Some(line) = draft.levels.iter_mut().find(|line| line.id == id) {
            change(line);
        }
    });
}

/// Hit die and spell slots of a class line set by hand: a homebrew class has no
/// entry to take them from, and some subclasses add slots.
#[component]
fn OwnClassFields(draft: RwSignal<SheetDraft>, id: ClassLevelId) -> impl IntoView {
    let hit_die = move || level_line(draft, id, |line| line.hit_die);
    let caster = move || level_line(draft, id, |line| line.caster);
    let set = untrack(|| hit_die().is_some() || caster().is_some());
    let dice = HIT_DICE
        .map(|sides| {
            view! {
                <option value=sides.to_string() selected=move || hit_die() == Some(sides)>
                    {format!("d{sides}")}
                </option>
            }
        })
        .collect_view();
    let casters = CASTERS
        .map(|(progression, value, label)| {
            view! {
                <option value=value selected=move || caster() == Some(progression)>
                    {label}
                </option>
            }
        })
        .collect_view();
    view! {
        <details class="class-own" data-testid="edit-class-own" open=set>
            <summary>"Homebrew class or casting subclass"</summary>
            <div class="field-row">
                <label>
                    <span>"Hit die"</span>
                    <select
                        name="edit-hit-die"
                        data-testid="edit-hit-die"
                        on:change=move |event| {
                            let sides = event_target_value(&event).parse().ok();
                            update_level(draft, id, |line| line.hit_die = sides);
                        }
                    >
                        <option value="" selected=move || hit_die().is_none()>"From the class"</option>
                        {dice}
                    </select>
                </label>
                <label>
                    <span>"Spell slots"</span>
                    <select
                        name="edit-caster"
                        data-testid="edit-caster"
                        on:change=move |event| {
                            let chosen = event_target_value(&event);
                            let progression = CASTERS
                                .iter()
                                .find(|(_, value, _)| *value == chosen)
                                .map(|(progression, ..)| *progression);
                            update_level(draft, id, |line| line.caster = progression);
                        }
                    >
                        <option value="" selected=move || caster().is_none()>"From the class"</option>
                        {casters}
                    </select>
                </label>
            </div>
        </details>
    }
}

/// One field of the class line with the given id.
#[component]
fn LevelField(
    draft: RwSignal<SheetDraft>,
    id: ClassLevelId,
    label: &'static str,
    testid: &'static str,
    #[prop(default = "text")] kind: &'static str,
    read: fn(&LevelDraft) -> &String,
    write: fn(&mut LevelDraft) -> &mut String,
) -> impl IntoView {
    let value = move || level_line(draft, id, |line| read(line).clone());
    view! {
        <label>
            <span>{label}</span>
            <input
                type=kind
                name=testid
                data-testid=testid
                prop:value=value
                on:input=move |event| {
                    let text = event_target_value(&event);
                    update_level(draft, id, |line| *write(line) = text);
                }
            />
        </label>
    }
}

/// Race, background, alignment, experience, size and the creature boxes.
#[component]
fn IdentityFields(draft: RwSignal<SheetDraft>) -> impl IntoView {
    let creature = draft.with_untracked(|draft| draft.creature);
    let chosen = move || draft.with(|draft| draft.size);
    let sizes = SIZES
        .map(|size| {
            let label = format::size_label(size);
            view! {
                <option value=label selected=move || chosen() == Some(size)>
                    {label}
                </option>
            }
        })
        .collect_view();
    view! {
        <div class="field-row">
            <DraftField draft label="Race" testid="edit-race" read=|d| &d.race write=|d| &mut d.race />
            <DraftField draft label="Background" testid="edit-background" read=|d| &d.background write=|d| &mut d.background />
            <DraftField draft label="Alignment" testid="edit-alignment" read=|d| &d.alignment write=|d| &mut d.alignment />
            <label>
                <span>"Size"</span>
                <select
                    data-testid="edit-size"
                    prop:value=move || chosen().map(format::size_label).unwrap_or_default()
                    on:change=move |event| {
                        let label = event_target_value(&event);
                        draft
                            .update(|draft| {
                                draft.size = SIZES
                                    .into_iter()
                                    .find(|size| format::size_label(*size) == label);
                            });
                    }
                >
                    {sizes}
                </select>
            </label>
            {if creature {
                view! {
                    <DraftField draft label="Type" testid="edit-creature-type" read=|d| &d.creature_type write=|d| &mut d.creature_type />
                    <DraftField draft label="Challenge" testid="edit-cr" read=|d| &d.cr write=|d| &mut d.cr />
                }
                    .into_any()
            } else {
                view! {
                    <DraftField draft label="Experience" testid="edit-experience" kind="number" read=|d| &d.experience write=|d| &mut d.experience />
                }
                    .into_any()
            }}
        </div>
    }
}

/// The five coin boxes.
#[component]
fn CoinFields(draft: RwSignal<SheetDraft>) -> impl IntoView {
    let fields = COINS
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            view! {
                <label>
                    <span>{label}</span>
                    <input
                        type="number"
                        min="0"
                        data-testid=format!("edit-{}", label.to_lowercase())
                        prop:value=move || draft.with(|draft| draft.coins[index].clone())
                        on:input=move |event| {
                            draft.update(|draft| draft.coins[index] = event_target_value(&event));
                        }
                    />
                </label>
            }
        })
        .collect_view();
    view! { <div class="field-row">{fields}</div> }
}

/// Free-text proficiencies, languages, senses and the special speeds.
#[component]
fn TraitFields(draft: RwSignal<SheetDraft>) -> impl IntoView {
    view! {
        <DraftText draft label="Armor" testid="edit-armor" read=|d| &d.armor write=|d| &mut d.armor />
        <DraftText draft label="Weapons" testid="edit-weapons" read=|d| &d.weapons write=|d| &mut d.weapons />
        <DraftText draft label="Tools" testid="edit-tools" read=|d| &d.tools write=|d| &mut d.tools />
        <DraftText draft label="Languages" testid="edit-languages" read=|d| &d.languages write=|d| &mut d.languages />
        <DraftField draft label="Senses" testid="edit-senses" read=|d| &d.senses write=|d| &mut d.senses />
        <div class="field-row">
            <DraftField draft label="Fly (ft)" testid="edit-fly" kind="number" placeholder="none" read=|d| &d.speed.fly write=|d| &mut d.speed.fly />
            <DraftField draft label="Swim (ft)" testid="edit-swim" kind="number" placeholder="none" read=|d| &d.speed.swim write=|d| &mut d.speed.swim />
            <DraftField draft label="Climb (ft)" testid="edit-climb" kind="number" placeholder="none" read=|d| &d.speed.climb write=|d| &mut d.speed.climb />
            <DraftField draft label="Burrow (ft)" testid="edit-burrow" kind="number" placeholder="none" read=|d| &d.speed.burrow write=|d| &mut d.speed.burrow />
            <label class="check">
                <input
                    type="checkbox"
                    data-testid="edit-hover"
                    prop:checked=move || draft.with(|draft| draft.speed.hover)
                    on:change=move |event| {
                        draft.update(|draft| draft.speed.hover = event_target_checked(&event));
                    }
                />
                <span>"Hovers"</span>
            </label>
        </div>
    }
}

/// Who the character is, one field per box of the printed sheet.
#[component]
fn StoryFields(draft: RwSignal<SheetDraft>) -> impl IntoView {
    view! {
        <DraftText draft label="Personality traits" testid="edit-personality" read=|d| &d.biography.personality write=|d| &mut d.biography.personality />
        <DraftText draft label="Ideals" testid="edit-ideals" read=|d| &d.biography.ideals write=|d| &mut d.biography.ideals />
        <DraftText draft label="Bonds" testid="edit-bonds" read=|d| &d.biography.bonds write=|d| &mut d.biography.bonds />
        <DraftText draft label="Flaws" testid="edit-flaws" read=|d| &d.biography.flaws write=|d| &mut d.biography.flaws />
        <div class="field-row">
            <DraftField draft label="Age" testid="edit-age" read=|d| &d.biography.age write=|d| &mut d.biography.age />
            <DraftField draft label="Height" testid="edit-height" read=|d| &d.biography.height write=|d| &mut d.biography.height />
            <DraftField draft label="Weight" testid="edit-weight" read=|d| &d.biography.weight write=|d| &mut d.biography.weight />
            <DraftField draft label="Eyes" testid="edit-eyes" read=|d| &d.biography.eyes write=|d| &mut d.biography.eyes />
            <DraftField draft label="Skin" testid="edit-skin" read=|d| &d.biography.skin write=|d| &mut d.biography.skin />
            <DraftField draft label="Hair" testid="edit-hair" read=|d| &d.biography.hair write=|d| &mut d.biography.hair />
        </div>
        <DraftText draft label="Appearance" testid="edit-appearance" read=|d| &d.biography.appearance write=|d| &mut d.biography.appearance />
        <DraftText draft label="Backstory" testid="edit-backstory" read=|d| &d.biography.backstory write=|d| &mut d.biography.backstory />
        <DraftText draft label="Allies and organizations" testid="edit-allies" read=|d| &d.biography.allies write=|d| &mut d.biography.allies />
        <DraftField draft label="Faction" testid="edit-faction" read=|d| &d.biography.faction write=|d| &mut d.biography.faction />
        <DraftText draft label="Treasure" testid="edit-treasure" read=|d| &d.biography.treasure write=|d| &mut d.biography.treasure />
    }
}

/// Overrides one derived value by hand.
#[component]
pub(super) fn OverrideForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    stat: String,
    overridden: bool,
) -> impl IntoView {
    let value = RwSignal::new(String::new());
    let stat = StoredValue::new(stat);
    let send = move |raw: &str| match stat
        .with_value(|stat| editing::override_command(entity_id, stat, raw))
    {
        Ok(command) => execute_command(state, command),
        Err(message) => state.update(|state| state.fail(message)),
    };
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        if !value.with_untracked(|value| value.trim().is_empty()) {
            send(&value.get_untracked());
        }
    };
    view! {
        <form class="override-form" on:submit=submit>
            <input
                type="number"
                data-testid="override-value"
                aria-label="Override"
                placeholder="override"
                prop:value=move || value.get()
                on:input=move |event| value.set(event_target_value(&event))
            />
            <button
                type="submit"
                data-testid="override-set"
                disabled=move || state.with(|state| state.busy)
            >
                "Set"
            </button>
            {overridden
                .then(|| {
                    view! {
                        <button
                            type="button"
                            data-testid="override-clear"
                            disabled=move || state.with(|state| state.busy)
                            on:click=move |_| send("")
                        >
                            "Use computed"
                        </button>
                    }
                })}
        </form>
    }
}

/// Deletes the open document after a second click.
#[component]
pub(super) fn DeleteButton(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let name = move || {
        state.with(|state| {
            state
                .entity(entity_id)
                .map(format::entity_name)
                .unwrap_or_default()
        })
    };
    view! {
        <Confirm
            state
            label="Delete".into()
            question=Signal::derive(move || format!("Delete {} for good?", name()))
            testid="delete"
            on_confirm=Callback::new(move |()| delete_entities(state, vec![entity_id]))
        />
    }
}

/// Clears monsters without hit points off the desk after a second click.
#[component]
pub(super) fn ClearFallen(state: RwSignal<AppState>) -> impl IntoView {
    let fallen = Memo::new(move |_| state.with(AppState::fallen_monsters));
    move || {
        let fallen = fallen.get();
        if fallen.is_empty() {
            return None;
        }
        let (ids, names): (Vec<_>, Vec<_>) = fallen.into_iter().unzip();
        let label = format!("Clear {} fallen", ids.len());
        let question = format!("Delete {} for good?", names.join(", "));
        Some(view! {
            <Confirm
                state
                label=label.into()
                question=Signal::stored(question)
                testid="clear-fallen"
                on_confirm=Callback::new(move |()| delete_entities(state, ids.clone()))
            />
        })
    }
}

/// A button that asks before it acts.
#[component]
fn Confirm(
    state: RwSignal<AppState>,
    label: Oco<'static, str>,
    question: Signal<String>,
    testid: &'static str,
    on_confirm: Callback<()>,
) -> impl IntoView {
    let asking = RwSignal::new(false);
    move || {
        if !asking.get() {
            let label = label.clone();
            return view! {
                <button
                    type="button"
                    data-testid=format!("{testid}-button")
                    on:click=move |_| asking.set(true)
                >
                    {label}
                </button>
            }
            .into_any();
        }
        view! {
            <span class="confirm" role="group" aria-label=move || question.get()>
                <span>{move || question.get()}</span>
                <button
                    type="button"
                    class="danger"
                    data-testid=format!("{testid}-confirm")
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| {
                        asking.set(false);
                        on_confirm.run(());
                    }
                >
                    "Delete"
                </button>
                <button
                    type="button"
                    data-testid=format!("{testid}-keep")
                    on:click=move |_| asking.set(false)
                >
                    "Keep"
                </button>
            </span>
        }
        .into_any()
    }
}
