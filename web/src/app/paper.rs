//! The boxes of the paper character sheet that hold no action of their own.
//!
//! Everything here is on a printed sheet, so it shows in both views.

use leptos::prelude::*;
use localtt_core::types::{Coins, EntityId, FeatureEntry, KnownStat, SkillProficiency, StatKey};
use localtt_protocol::{SheetViewDto, StatblockViewDto};

use super::{api::open_content, rolling::roll_check, state::AppState, text::typed_text};
use crate::{
    editing::{ABILITIES, SKILLS},
    format::{self, CheckValue},
};

/// Labelled lines, such as the identity boxes or the languages.
#[component]
pub(super) fn PaperLines(
    testid: &'static str,
    lines: Memo<Vec<(&'static str, String)>>,
) -> impl IntoView {
    move || {
        let lines = lines.get();
        (!lines.is_empty()).then(|| {
            view! {
                <dl class="paper-lines" data-testid=testid>
                    {lines
                        .into_iter()
                        .map(|(label, text)| {
                            view! {
                                <div>
                                    <dt>{label}</dt>
                                    <dd class="written">{text}</dd>
                                </div>
                            }
                        })
                        .collect_view()}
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
                    {value.hint.map(|hint| view! { <small>{hint}</small> })}
                    {value.computed.map(|computed| view! { <s class="pencil">{computed}</s> })}
                    <strong class=face>{value.effective}</strong>
                }
                .into_any()
            },
        )
    };
    let row = view! {
        <span
            class="pip"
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
pub(super) fn CoinBoxes(coins: Memo<Option<Coins>>) -> impl IntoView {
    move || {
        coins.get().map(|coins| {
            view! {
                <div class="coins" data-testid="coins">
                    {[
                        ("CP", coins.cp),
                        ("SP", coins.sp),
                        ("EP", coins.ep),
                        ("GP", coins.gp),
                        ("PP", coins.pp),
                    ]
                        .map(|(label, amount)| {
                            view! {
                                <div class="coin">
                                    <span>{label}</span>
                                    <strong class="written">{amount}</strong>
                                </div>
                            }
                        })
                        .collect_view()}
                </div>
            }
        })
    }
}

/// One feature: its name, and its text a click away.
#[component]
pub(super) fn FeatureRow(state: RwSignal<AppState>, feature: FeatureEntry) -> impl IntoView {
    let category = format::feature_category_label(feature.category);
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
                <div class="content-text written">{typed_text(state, &text)}</div>
            </details>
        }
        .into_any(),
        None => view! { <div class="line" data-testid="feature-row">{head}</div> }.into_any(),
    }
}
