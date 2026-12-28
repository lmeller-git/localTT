//! The boxes of the paper character sheet.
//!
//! Everything here is on a printed sheet, so it shows in both views.

use leptos::prelude::*;
use localtt_core::types::{
    Coins,
    EntityId,
    FeatureEntry,
    KnownStat,
    RefId,
    SkillProficiency,
    StatKey,
};
use localtt_protocol::{ContentEntryDto, SheetViewDto, StatblockEditDto, StatblockViewDto};

use super::{
    api::{execute_command, load_content, open_content},
    rolling::roll_check,
    state::AppState,
    text::{entity_text, formatted_text},
    write::WriteBox,
};
use crate::{
    editing::{self, ABILITIES, COINS, SKILLS},
    format::{self, CheckValue, PaperLine},
    markup::{self, TextSource},
};

/// Labelled lines, such as the identity boxes or the languages.
#[component]
pub(super) fn PaperLines(
    state: RwSignal<AppState>,
    testid: &'static str,
    lines: Memo<Vec<PaperLine>>,
    /// The sheet the lines are running text of, with its links and pictures.
    #[prop(optional)]
    prose: Option<EntityId>,
) -> impl IntoView {
    let line = move |line: PaperLine| {
        let text = match line.link {
            Some(link) => view! {
                <button
                    type="button"
                    class="item-link"
                    data-testid="paper-link"
                    on:click=move |_| open_content(state, link.clone())
                >
                    {line.text}
                </button>
            }
            .into_any(),
            None => match prose {
                Some(sheet) => entity_text(state, sheet, line.text),
                None => line.text.into_any(),
            },
        };
        view! {
            <div>
                <dt>{line.label}</dt>
                <dd class="written" class:content-text=prose.is_some()>{text}</dd>
            </div>
        }
    };
    move || {
        let lines = lines.get();
        (!lines.is_empty()).then(|| {
            view! {
                <dl class="paper-lines" data-testid=testid>
                    {lines.into_iter().map(line).collect_view()}
                </dl>
            }
        })
    }
}

/// Saving throws and skills with their proficiency marks and bonuses.
#[component]
pub(super) fn ChecksPanel(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    stats: Memo<Option<StatblockViewDto>>,
    sheet: Memo<Option<SheetViewDto>>,
) -> impl IntoView {
    let saves = ABILITIES.map(|(ability, label)| {
        let mark = Memo::new(move |_| {
            stats.with(|stats| {
                stats
                    .as_ref()?
                    .proficiencies
                    .as_ref()?
                    .saves
                    .as_ref()?
                    .contains(&ability)
                    .then_some(SkillProficiency::Proficient)
            })
        });
        let stat = StatKey::Known(KnownStat::Save(ability));
        view! { <CheckRow state entity_id writable label stat mark sheet /> }
    });
    let skills = SKILLS.map(|(skill, label)| {
        let mark = Memo::new(move |_| {
            stats.with(|stats| {
                stats
                    .as_ref()?
                    .proficiencies
                    .as_ref()?
                    .skills
                    .as_ref()?
                    .get(&skill)
                    .copied()
            })
        });
        let stat = StatKey::Known(KnownStat::Skill(skill));
        view! { <CheckRow state entity_id writable label stat mark sheet /> }
    });
    view! {
        <section class="checks" data-testid="checks">
            <h3>"Saving throws"</h3>
            <div class="check-grid saves" data-testid="saves">{saves.collect_view()}</div>
            <h3>"Skills"</h3>
            <div class="check-grid" data-testid="skills">{skills.collect_view()}</div>
        </section>
    }
}

#[component]
fn CheckRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    label: &'static str,
    stat: StatKey,
    mark: Memo<Option<SkillProficiency>>,
    sheet: Memo<Option<SheetViewDto>>,
) -> impl IntoView {
    let key = stat.to_string();
    let rolled = stat.clone();
    let value = Memo::new(move |_| {
        sheet.with(|sheet| {
            sheet
                .as_ref()
                .and_then(|sheet| sheet.sheet.values.get(&stat))
                .map(CheckValue::from)
        })
    });
    let word = move || match mark.get() {
        None => "Not proficient",
        Some(SkillProficiency::Proficient) => "Proficient",
        Some(SkillProficiency::Expertise) => "Expertise",
    };
    let bonus = move || {
        value.get().map_or_else(
            || view! { <strong class="pencil">"-"</strong> }.into_any(),
            |value| {
                let face = if value.computed.is_some() {
                    "written"
                } else {
                    "pencil"
                };
                view! {
                    {value.hint.map(|hint| view! { <small title=hint.reason>{hint.text}</small> })}
                    {value.computed.map(|computed| view! { <s class="pencil">{computed}</s> })}
                    <strong class=face>{value.effective}</strong>
                }
                .into_any()
            },
        )
    };
    let row = view! {
        <span
            class="mark"
            class:filled=move || mark.get().is_some()
            class:expert=move || mark.get() == Some(SkillProficiency::Expertise)
            role="img"
            title=word
            aria-label=word
        ></span>
        <span class="check-label">{label}</span>
        {bonus}
    };
    if writable {
        view! {
            <button
                type="button"
                class="check-row roll"
                data-testid="check-row"
                data-stat=key
                title=format!("Roll {}", format::stat_label(&rolled))
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| roll_check(state, entity_id, rolled.clone())
            >
                {row}
            </button>
        }
        .into_any()
    } else {
        view! { <div class="check-row" data-testid="check-row" data-stat=key>{row}</div> }
            .into_any()
    }
}

/// The five coin boxes; nothing while the purse is hidden.
#[component]
pub(super) fn CoinBoxes(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    coins: Memo<Option<Coins>>,
) -> impl IntoView {
    let visible = Memo::new(move |_| coins.with(Option::is_some));
    let boxes = move || {
        COINS
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let amount = Signal::derive(move || {
                    coins.with(|coins| {
                        coins
                            .as_ref()
                            .map_or(0, |coins| editing::amounts(coins)[index])
                            .to_string()
                    })
                });
                let write = Callback::new(move |raw: String| {
                    let edit = editing::coins_written(
                        &coins.get_untracked().unwrap_or_default(),
                        index,
                        &raw,
                    )
                    .map(|coins| StatblockEditDto {
                        coins: Some(coins),
                        ..StatblockEditDto::default()
                    });
                    write_edit(state, entity_id, edit);
                });
                view! {
                    <div class="coin">
                        <span>{label}</span>
                        <WriteBox
                            state
                            label
                            testid=COIN_BOXES[index]
                            text=amount
                            value=amount
                            writable
                            on_write=write
                        />
                    </div>
                }
            })
            .collect_view()
    };
    move || {
        visible
            .get()
            .then(|| view! { <div class="coins" data-testid="coins">{boxes()}</div> })
    }
}

/// The hooks of the coin boxes, in the order of [`COINS`].
const COIN_BOXES: [&str; 5] = ["coin-cp", "coin-sp", "coin-ep", "coin-gp", "coin-pp"];

/// Sends an edit written straight onto the sheet, or says what is wrong with it.
pub(super) fn write_edit(
    state: RwSignal<AppState>,
    entity: EntityId,
    edit: Result<StatblockEditDto, String>,
) {
    match edit {
        Ok(edit) => execute_command(state, editing::play_command(entity, edit)),
        Err(message) => state.update(|state| state.fail(message)),
    }
}

/// One feature: its name, and its text a click away.
#[component]
pub(super) fn FeatureRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    feature: FeatureEntry,
) -> impl IntoView {
    let category = format::feature_category_label(feature.category);
    let own_text = feature
        .text
        .as_ref()
        .is_some_and(|text| !text.trim().is_empty());
    if let Some(class) = feature.reference.clone()
        && class.kind() == "class"
        && !own_text
    {
        return view! { <ClassFeatureRow state class name=feature.name category /> }.into_any();
    }
    let name = match feature.reference {
        Some(reference) => {
            let name = feature.name.clone();
            view! {
                <button
                    type="button"
                    class="item-link"
                    data-testid="feature-link"
                    on:click=move |event| {
                        event.prevent_default();
                        open_content(state, reference.clone());
                    }
                >
                    {name}
                </button>
            }
            .into_any()
        }
        None => view! { <span class="written">{feature.name}</span> }.into_any(),
    };
    let head = view! {
        {name}
        <small class="muted">{category}</small>
    };
    match feature.text.filter(|text| !text.trim().is_empty()) {
        Some(text) => view! {
            <details class="feature-row" data-testid="feature-row">
                <summary>{head}</summary>
                <div class="content-text written">{entity_text(state, entity_id, text)}</div>
            </details>
        }
        .into_any(),
        None => view! { <div class="line" data-testid="feature-row">{head}</div> }.into_any(),
    }
}

/// A feature from a class: unfolds to its part of the class description.
#[component]
fn ClassFeatureRow(
    state: RwSignal<AppState>,
    class: RefId,
    name: String,
    category: &'static str,
) -> impl IntoView {
    let entry = RwSignal::new(None::<ContentEntryDto>);
    let asked = StoredValue::new(false);
    let load = {
        let class = class.clone();
        move |_| {
            if asked.get_value() {
                return;
            }
            asked.set_value(true);
            // The sheet can be closed by the time the entry arrives.
            load_content(state, class.clone(), move |loaded| {
                let _ = entry.try_set(Some(loaded));
            });
        }
    };
    let title = name.clone();
    let text = move || {
        entry.with(|entry| {
            let entry = entry.as_ref()?;
            let text = markup::feature_section(&entry.description, &title)?;
            Some(formatted_text(state, text, &TextSource::of_entry(entry)))
        })
    };
    view! {
        <details class="feature-row" data-testid="feature-row" on:toggle=load>
            <summary>
                <span class="written">{name}</span>
                <small class="muted">{category}</small>
            </summary>
            <div class="content-text">
                {text}
                <button
                    type="button"
                    class="file-link"
                    data-testid="feature-class"
                    on:click=move |_| open_content(state, class.clone())
                >
                    "Open the class"
                </button>
            </div>
        </details>
    }
}
