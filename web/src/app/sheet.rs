//! The statblock sheet.

use leptos::prelude::*;
use localtt_core::types::{AttackEntry, EntityId, InventoryEntry, ResourceKind};
use localtt_protocol::{
    CommandDto,
    DerivedAttackDto,
    DerivedValueDto,
    EntityViewBodyDto,
    EntityViewDto,
    RollHintDto,
    StatblockViewDto,
};

use super::{
    api::{execute_command, open_content},
    detail::ExpandedOnly,
    edit::OverrideForm,
    inventory::{InventoryAddForm, InventoryRow},
    paper::{ChecksPanel, CoinBoxes, FeatureRow, PaperLines},
    spells::{SpellPanel, resource_max},
    state::AppState,
};
use crate::{
    commands::{self},
    format,
};

/// The paper sheet of one statblock.
///
/// Every box reads its own slice of the document, so a change to one box never
/// rebuilds the forms in another.
#[component]
pub(super) fn StatblockPanel(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    entity: Memo<Option<EntityViewDto>>,
) -> impl IntoView {
    let stats = Memo::new(move |_| {
        entity.with(|entity| match entity.as_ref()?.body.as_ref()? {
            EntityViewBodyDto::Statblock(stats) => Some(stats.clone()),
            _ => None,
        })
    });
    let sheet = Memo::new(move |_| state.with(|state| state.sheets.get(&entity_id).cloned()));
    let derived = move |key: &'static str| {
        sheet.with(|sheet| {
            sheet
                .as_ref()
                .map_or_else(|| "-".to_owned(), |sheet| format::stat_value(sheet, key))
        })
    };
    let bonus = move |key: &'static str| {
        sheet.with(|sheet| {
            sheet
                .as_ref()
                .map_or_else(|| "-".to_owned(), |sheet| format::stat_bonus(sheet, key))
        })
    };
    let hp = move || {
        stats.with(|stats| {
            stats.as_ref().and_then(|stats| stats.hp).map_or_else(
                || "hidden".to_owned(),
                |hp| format!("{}/{}", hp.current, hp.max),
            )
        })
    };
    let temp_hp = move || {
        stats.with(|stats| {
            stats
                .as_ref()
                .and_then(|stats| stats.hp)
                .map_or(0, |hp| hp.temp)
        })
    };
    let speed = move || {
        stats.with(|stats| {
            stats
                .as_ref()
                .and_then(|stats| stats.speed)
                .map_or_else(|| "-".to_owned(), |speed| format!("{} ft", speed.walk_ft))
        })
    };
    let inspiration = move || {
        let inspired = stats.with(|stats| stats.as_ref().is_some_and(|stats| stats.inspiration));
        if inspired { "yes" } else { "no" }
    };
    let exhaustion = move || stats.with(|stats| stats.as_ref().map_or(0, |stats| stats.exhaustion));

    let inventory = section(stats, |stats| stats.inventory.clone());
    let resources = section(stats, |stats| stats.resources.clone());
    let spellcasting = section(stats, |stats| stats.spellcasting.clone());
    let features = section(stats, |stats| stats.features.clone());
    let statuses = section(stats, |stats| stats.statuses.clone());
    let attacks = Memo::new(move |_| {
        sheet.with(|sheet| {
            sheet
                .as_ref()
                .map(|sheet| sheet.sheet.attacks.clone())
                .unwrap_or_default()
        })
    });
    let manual_attacks = section(stats, |stats| stats.attacks.clone());
    let identity = Memo::new(move |_| {
        stats.with(|stats| {
            stats
                .as_ref()
                .map(format::identity_lines)
                .unwrap_or_default()
        })
    });
    let traits = Memo::new(move |_| {
        stats.with(|stats| stats.as_ref().map(format::trait_lines).unwrap_or_default())
    });
    let story = Memo::new(move |_| {
        stats.with(|stats| {
            stats
                .as_ref()
                .and_then(|stats| stats.biography.as_ref())
                .map(format::story_lines)
                .unwrap_or_default()
        })
    });
    let coins =
        Memo::new(move |_| stats.with(|stats| stats.as_ref().and_then(|stats| stats.coins)));
    let abilities =
        Memo::new(move |_| stats.with(|stats| stats.as_ref().and_then(|stats| stats.abilities)));
    let notes = Memo::new(move |_| {
        stats.with(|stats| stats.as_ref().and_then(|stats| stats.notes.clone()))
    });

    let ability_boxes = move || {
        abilities.get().map_or_else(
            || view! { <p class="muted">"Abilities are hidden."</p> }.into_any(),
            |abilities| {
                [
                    ("STR", abilities.strength, "ability_mod.str"),
                    ("DEX", abilities.dexterity, "ability_mod.dex"),
                    ("CON", abilities.constitution, "ability_mod.con"),
                    ("INT", abilities.intelligence, "ability_mod.int"),
                    ("WIS", abilities.wisdom, "ability_mod.wis"),
                    ("CHA", abilities.charisma, "ability_mod.cha"),
                ]
                .into_iter()
                .map(|(label, score, key)| {
                    view! {
                        <div class="ability">
                            <span>{label}</span>
                            <strong class="written">{score}</strong>
                            <small class="pencil">{move || bonus(key)}</small>
                        </div>
                    }
                })
                .collect_view()
                .into_any()
            },
        )
    };
    let resource_lines = move || {
        resources
            .get()
            .into_iter()
            .filter(|resource| {
                !matches!(
                    resource.kind,
                    ResourceKind::SpellSlot { .. } | ResourceKind::PactSlot
                )
            })
            .map(|resource| {
                let maximum = sheet
                    .with(|sheet| resource_max(&resource, sheet.as_ref()))
                    .map_or_else(|| "?".to_owned(), |maximum| maximum.to_string());
                view! {
                    <div class="line">
                        <span class="written">{resource.name}</span>
                        <small>{format!("{} / {maximum}", resource.current)}</small>
                    </div>
                }
            })
            .collect_view()
    };
    let feature_lines = move || {
        features
            .get()
            .into_iter()
            .map(|feature| view! { <FeatureRow state feature /> })
            .collect_view()
    };
    let status_lines = move || {
        statuses
            .get()
            .into_iter()
            .map(|status| view! { <div class="line written">{status.name}</div> })
            .collect_view()
    };
    let hit_dice = move || {
        sheet
            .with(|sheet| {
                sheet
                    .as_ref()
                    .map(|sheet| sheet.sheet.hit_dice.clone())
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|(sides, count)| {
                view! { <div class="line">{format!("d{sides}")}<small>{count}</small></div> }
            })
            .collect_view()
    };
    let warnings = move || {
        let warnings = sheet.with(|sheet| {
            sheet
                .as_ref()
                .map(|sheet| sheet.sheet.warnings.clone())
                .unwrap_or_default()
        });
        (!warnings.is_empty()).then(|| {
            view! {
                <section class="warnings">
                    <h3>"Warnings"</h3>
                    {warnings
                        .into_iter()
                        .map(|warning| view! { <p>{warning.message}</p> })
                        .collect_view()}
                </section>
            }
        })
    };
    let values = move || {
        sheet
            .with(|sheet| {
                sheet
                    .as_ref()
                    .map(|sheet| sheet.sheet.values.clone())
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|(key, value)| view! { <ValueRow state entity_id writable stat=key.to_string() value /> })
            .collect_view()
    };

    view! {
        <PaperLines testid="identity" lines=identity />
        <div class="sheet">
            <div class="abilities">{ability_boxes}</div>
            <div class="sheet-main">
                <div class="stat-block">
                    <div class="stat-row" data-testid="stat-row">
                        <div class="stat"><span>"HP"</span><strong data-testid="hp-value">{hp}</strong></div>
                        <div class="stat"><span>"Temp"</span><strong data-testid="temp-hp-value">{temp_hp}</strong></div>
                        <div class="stat"><span>"AC"</span><strong data-testid="ac-value">{move || derived("ac")}</strong></div>
                        <div class="stat"><span>"Initiative"</span><strong>{move || bonus("initiative")}</strong></div>
                        <div class="stat"><span>"Speed"</span><strong>{speed}</strong></div>
                        <div class="stat"><span>"Proficiency"</span><strong data-testid="proficiency-value">{move || bonus("proficiency_bonus")}</strong></div>
                        <div class="stat"><span>"Passive perc."</span><strong data-testid="passive-value">{move || derived("passive.perception")}</strong></div>
                        <div class="stat"><span>"Inspiration"</span><strong>{inspiration}</strong></div>
                        <div class="stat"><span>"Exhaustion"</span><strong>{exhaustion}</strong></div>
                    </div>

                    {writable.then(|| view! { <ActionPanel state entity_id /> })}

                    {move || view! { <AttackPanel state attacks=attacks.get() manual=manual_attacks.get() inventory=inventory.get() /> }}
                </div>

                <ChecksPanel stats sheet />

                <section data-testid="inventory-section">
                    <h3>"Inventory"</h3>
                    <CoinBoxes coins />
                    {writable.then(|| view! { <InventoryAddForm state entity_id /> })}
                    <For
                        each=move || inventory.get()
                        key=|entry| entry.id
                        children=move |entry| {
                            let id = entry.id;
                            let row = Memo::new(move |_| {
                                inventory
                                    .with(|entries| entries.iter().find(|entry| entry.id == id).cloned())
                            });
                            move || {
                                row.get()
                                    .map(|entry| view! { <InventoryRow state entity_id writable entry /> })
                            }
                        }
                    />
                </section>
            </div>
            <div class="sheet-side">
                <PaperLines testid="traits" lines=traits />
                <section><h3>"Statuses"</h3>{status_lines}</section>
                <section><h3>"Features"</h3>{feature_lines}</section>
                <section data-testid="hit-dice"><h3>"Hit dice"</h3>{hit_dice}</section>
                <ExpandedOnly state>
                    <section><h3>"Resources"</h3>{resource_lines}</section>
                </ExpandedOnly>
                <PaperLines testid="story" lines=story />
                {move || {
                    notes
                        .get()
                        .filter(|notes| !notes.is_empty())
                        .map(|notes| {
                            view! {
                                <section class="paper-note note-box">
                                    <h3>"Notes"</h3>
                                    <pre class="content-text written">{notes}</pre>
                                </section>
                            }
                        })
                }}
            </div>
        </div>

        <SpellPanel state entity_id writable spellcasting resources sheet />

        <ExpandedOnly state>
            {warnings}
            <details class="derived">
                <summary>"Derived values"</summary>
                {values}
            </details>
        </ExpandedOnly>
    }
}

/// One list section of the statblock; a hidden section reads as empty.
fn section<T>(
    stats: Memo<Option<StatblockViewDto>>,
    read: impl Fn(&StatblockViewDto) -> Option<Vec<T>> + Send + Sync + 'static,
) -> Memo<Vec<T>>
where
    T: PartialEq + Send + Sync + 'static,
{
    Memo::new(move |_| stats.with(|stats| stats.as_ref().and_then(&read).unwrap_or_default()))
}

#[component]
pub(super) fn AttackPanel(
    state: RwSignal<AppState>,
    attacks: Vec<DerivedAttackDto>,
    manual: Vec<AttackEntry>,
    inventory: Vec<InventoryEntry>,
) -> impl IntoView {
    let is_derived = !attacks.is_empty();
    let is_empty = attacks.is_empty() && manual.is_empty();
    let manual_rows = manual
        .into_iter()
        .map(|attack| {
            view! {
                <div
                    class="attack-row"
                    data-testid="manual-attack-row"
                    data-attack-id=attack.id.to_string()
                >
                    <div class="attack-head">
                        <span class="written">{attack.name}</span>
                        {attack
                            .bonus
                            .map(|bonus| view! { <strong class="written">{format::signed(bonus)}</strong> })}
                    </div>
                    <div class="attack-detail written">{attack.damage_text}</div>
                </div>
            }
        })
        .collect_view();
    let rows = attacks
        .into_iter()
        .map(|attack| {
            let reference = inventory
                .iter()
                .find(|entry| entry.id == attack.entry)
                .and_then(|entry| format::item_reference(&entry.item));
            let name = attack.name.clone();
            let name_view = match reference {
                Some(reference) => view! {
                    <button
                        type="button"
                        class="item-link"
                        data-testid="attack-name"
                        on:click=move |_| open_content(state, reference.clone())
                    >
                        {name.clone()}
                    </button>
                }
                .into_any(),
                None => view! { <span data-testid="attack-name">{name.clone()}</span> }.into_any(),
            };
            let bonus = format::signed(attack.attack_bonus);
            let dice = format::dice_expr(&attack.damage);
            let damage_bonus = format::signed(attack.damage_bonus);
            let damage = match attack.damage_type {
                Some(kind) => format!("{dice}{damage_bonus} {}", format::damage_type_label(kind)),
                None => format!("{dice}{damage_bonus}"),
            };
            let versatile = attack.versatile_damage.as_ref().map(|versatile| {
                format!("{}{damage_bonus} versatile", format::dice_expr(versatile))
            });
            let range = attack
                .range_ft
                .map(|(normal, long)| format!("{normal}/{long} ft"));
            let hint = match attack.hint {
                RollHintDto::Advantage => Some("advantage"),
                RollHintDto::Disadvantage => Some("disadvantage"),
                RollHintDto::Normal => None,
            };
            view! {
                <div
                    class="attack-row"
                    data-testid="attack-row"
                    data-entry-id=attack.entry.to_string()
                >
                    <div class="attack-head">
                        {name_view}
                        <strong data-testid="attack-bonus">{bonus}</strong>
                    </div>
                    <div class="attack-detail">
                        <span data-testid="attack-damage">{damage}</span>
                        {versatile.map(|line| view! {
                            <small data-testid="attack-versatile">{line}</small>
                        })}
                        {range.map(|line| view! {
                            <small data-testid="attack-range">{line}</small>
                        })}
                        {hint.map(|hint| view! {
                            <small class="attack-hint" data-testid="attack-hint">{hint}</small>
                        })}
                    </div>
                </div>
            }
        })
        .collect_view();

    view! {
        <section class="attack-panel" data-testid="attack-section">
            <h3>"Attacks"</h3>
            {is_derived
                .then(|| {
                    view! {
                        <p class="muted" data-testid="attack-proficiency-note">
                            "Attack bonuses assume proficiency."
                        </p>
                    }
                })}
            {if is_empty {
                view! {
                    <p class="muted" data-testid="attack-empty">
                        "Equip a weapon to see its attacks."
                    </p>
                }
                .into_any()
            } else {
                view! { {rows}{manual_rows} }.into_any()
            }}
        </section>
    }
    .into_any()
}

/// One derived value: pencilled when computed, inked when overridden.
#[component]
pub(super) fn ValueRow(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    stat: String,
    value: DerivedValueDto,
) -> impl IntoView {
    let effective = format::value_text(value.effective.as_ref());
    let overridden = value.override_value.is_some();
    let struck = value
        .computed
        .filter(|_| overridden)
        .map(|computed| view! { <s class="pencil">{computed}</s> });
    let breakdown = value
        .breakdown
        .iter()
        .map(|contribution| {
            view! { <div class="line muted">{format::contribution_text(contribution)}</div> }
        })
        .collect_view();
    view! {
        <details class="value-row">
            <summary>
                <span>{stat.clone()}</span>
                {struck}
                <strong class=if overridden { "written" } else { "pencil" }>{effective}</strong>
            </summary>
            {breakdown}
            {writable.then(|| view! { <OverrideForm state entity_id stat overridden /> })}
        </details>
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HpAction {
    Damage,
    Heal,
    Temp,
}

#[component]
pub(super) fn ActionPanel(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let amount = RwSignal::new("1".to_owned());
    let apply = Callback::new(move |action: HpAction| {
        let value = match commands::parse_amount(&amount.get()) {
            Ok(value) => value,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        let command = match action {
            HpAction::Damage => CommandDto::ApplyDamage {
                entity: entity_id,
                amount: value,
                expected_rev: None,
            },
            HpAction::Heal => CommandDto::Heal {
                entity: entity_id,
                amount: value,
                expected_rev: None,
            },
            HpAction::Temp => CommandDto::SetTempHp {
                entity: entity_id,
                amount: value,
                expected_rev: None,
            },
        };
        execute_command(state, command);
    });

    view! {
        <div class="command-bar" data-testid="action-panel">
            <label class="amount">
                <span>"Amount"</span>
                <input
                    type="number"
                    name="hp_amount"
                    data-testid="hp-amount"
                    min="0"
                    prop:value=move || amount.get()
                    on:input=move |event| amount.set(event_target_value(&event))
                />
            </label>
            <button
                type="button"
                data-testid="damage-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| apply.run(HpAction::Damage)
            >
                "Damage"
            </button>
            <button
                type="button"
                data-testid="heal-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| apply.run(HpAction::Heal)
            >
                "Heal"
            </button>
            <button
                type="button"
                data-testid="temp-hp-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| apply.run(HpAction::Temp)
            >
                "Temp HP"
            </button>
            <span class="divider"></span>
            <button
                type="button"
                data-testid="short-rest-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| execute_command(
                    state,
                    CommandDto::ShortRest {
                        entity: entity_id,
                        advance_seconds: None,
                        expected_rev: None,
                    },
                )
            >
                "Short rest"
            </button>
            <button
                type="button"
                data-testid="long-rest-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| execute_command(
                    state,
                    CommandDto::LongRest {
                        entity: entity_id,
                        advance_seconds: None,
                        expected_rev: None,
                    },
                )
            >
                "Long rest"
            </button>
        </div>
    }
}
