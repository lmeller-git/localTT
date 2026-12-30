//! The statblock sheet.

use leptos::prelude::*;
use localtt_core::types::{
    AttackEntry,
    AttackKind,
    DamageType,
    DiceExpr,
    EffectCheck,
    EntityId,
    EntityKind,
    InventoryEntry,
    InventoryEntryId,
    KnownStat,
    StatKey,
};
use localtt_protocol::{
    CommandDto,
    DerivedAttackDto,
    DerivedValueDto,
    EntityViewBodyDto,
    EntityViewDto,
    RollHintDto,
    StatblockEditDto,
    StatblockViewDto,
    WeaponAttackKindDto,
    WeaponProficiencyDto,
};

use super::{
    api::{execute_command, open_content, run_task},
    check::SheetCheck,
    detail::ExpandedOnly,
    edit::OverrideForm,
    effects::AimAt,
    entries::{Features, ManualAttacks},
    giving::GiveCoins,
    inventory::{InventoryAddForm, InventoryRow},
    paper::{ChecksPanel, CoinBoxes, PaperLines, write_edit},
    rolling::{self, RollValue, roll_check},
    spells::{SpellPanel, TrackerRows},
    state::AppState,
    text::entity_text,
    uses::UsesPanel,
    vitals::{DeathSaveBoxes, LifeBadge, vitals},
    write::WriteBox,
};
use crate::{
    combat::{self, HpChange},
    commands::{self},
    editing::{self, ABILITIES},
    effects,
    format,
    giving,
    trackers,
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
    let hint = move |key: &str| {
        let hint = sheet.with(|sheet| format::stat_hint(sheet.as_ref()?, key))?;
        Some(view! { <small class="hint" title=hint.reason>{hint.text}</small> })
    };
    let hp = Memo::new(move |_| stats.with(|stats| stats.as_ref().and_then(format::hit_points)));
    let hp_text = Signal::derive(move || {
        hp.get().map_or_else(
            || "hidden".to_owned(),
            |hp| format!("{}/{}", hp.current, hp.max),
        )
    });
    let changed_maximum = move || {
        let text = stats.with(|stats| {
            let stats = stats.as_ref()?;
            sheet.with(|sheet| format::changed_maximum(stats, sheet.as_ref()))
        });
        text.map(|text| view! { <p class="condition" data-testid="hp-changed">{text}"."</p> })
    };
    let hp_now = Signal::derive(move || hp.get().map_or(0, |hp| hp.current).to_string());
    let temp_hp = Signal::derive(move || hp.get().map_or(0, |hp| hp.temp).to_string());
    let write_hp = Callback::new(move |raw: String| {
        let Some(hp) = hp.get_untracked() else {
            return;
        };
        match editing::hp_command(entity_id, &raw, hp) {
            Ok(command) => execute_command(state, command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    });
    let write_temp = Callback::new(move |raw: String| {
        let current = hp.get_untracked().map_or(0, |hp| hp.temp);
        let edit = editing::written(&raw, current, "Temporary HP", i32::MAX).map(|temp| {
            StatblockEditDto {
                hp_temp: Some(temp),
                ..StatblockEditDto::default()
            }
        });
        write_edit(state, entity_id, edit);
    });
    let speed = move || {
        let stored = stats.with(|stats| stats.as_ref()?.speed);
        let Some(stored) = stored else {
            return "-".to_owned();
        };
        // The stored speed stands in until the derived one has arrived.
        match derived("speed").as_str() {
            "-" => format!("{} ft", stored.walk_ft),
            feet => format!("{feet} ft"),
        }
    };
    let inspired = Memo::new(move |_| {
        stats.with(|stats| stats.as_ref().is_some_and(|stats| stats.inspiration))
    });
    let use_inspiration = move |_| {
        let edit = StatblockEditDto {
            inspiration: Some(false),
            ..StatblockEditDto::default()
        };
        write_edit(state, entity_id, Ok(edit));
    };
    let exhaustion =
        Memo::new(move |_| stats.with(|stats| stats.as_ref().map_or(0, |stats| stats.exhaustion)));
    let exhaustion_text = Signal::derive(move || exhaustion.get().to_string());
    let exhausted = move || {
        format::exhaustion_text(exhaustion.get()).map(|text| {
            view! { <p class="condition" data-testid="exhaustion-text">"Exhaustion: "{text}"."</p> }
        })
    };
    let write_exhaustion = Callback::new(move |raw: String| {
        let edit = editing::written(&raw, exhaustion.get_untracked().into(), "Exhaustion", 6).map(
            |level| StatblockEditDto {
                exhaustion: u8::try_from(level).ok(),
                ..StatblockEditDto::default()
            },
        );
        write_edit(state, entity_id, edit);
    });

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
        stats.with(|stats| {
            let Some(stats) = stats else {
                return Vec::new();
            };
            let mut lines = format::trait_lines(stats);
            lines.extend(sheet.with(|sheet| {
                format::defence_lines(stats, sheet.as_ref().map(|sheet| &sheet.sheet))
            }));
            lines
        })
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

    let vitals = vitals(state, entity_id);
    let is_character = entity.with_untracked(|entity| {
        entity
            .as_ref()
            .is_some_and(|entity| entity.kind == EntityKind::Pc)
    });
    // The server checks a sheet only for someone who can read all of it.
    let checkable = Memo::new(move |_| {
        is_character
            && entity.with(|entity| {
                entity
                    .as_ref()
                    .is_some_and(|entity| entity.hidden.is_empty())
            })
    });
    let ability_boxes = move || {
        abilities.get().map_or_else(
            || view! { <p class="muted">"Abilities are hidden."</p> }.into_any(),
            |abilities| {
                ABILITIES
                    .map(|(ability, label)| {
                        let score = editing::score(&abilities, ability);
                        let stat = StatKey::Known(KnownStat::AbilityModifier(ability));
                        let key = stat.to_string();
                        let modifier = move || {
                            sheet.with(|sheet| {
                                sheet.as_ref().map_or_else(
                                    || "-".to_owned(),
                                    |sheet| format::stat_bonus(sheet, &key),
                                )
                            })
                        };
                        let title = format!("Roll {}", format::stat_label(&stat));
                        let key = stat.to_string();
                        let box_content = view! {
                            <span>{label}</span>
                            <strong class="written">{score}</strong>
                            <small class="pencil">{modifier}</small>
                            {move || hint(&key)}
                        };
                        if writable {
                            view! {
                                <button
                                    type="button"
                                    class="ability roll"
                                    data-testid="ability-roll"
                                    title=title
                                    disabled=move || state.with(|state| state.busy)
                                    on:click=move |_| roll_check(state, entity_id, stat.clone())
                                >
                                    {box_content}
                                </button>
                            }
                            .into_any()
                        } else {
                            view! { <div class="ability">{box_content}</div> }.into_any()
                        }
                    })
                    .collect_view()
                    .into_any()
            },
        )
    };
    let recipients = Memo::new(move |_| {
        state.with(|state| {
            state.campaign.as_ref().map_or_else(Vec::new, |campaign| {
                giving::recipients(campaign, &state.entities, entity_id)
            })
        })
    });
    let roll_initiative = writable.then(|| {
        Callback::new(move |()| {
            roll_check(state, entity_id, StatKey::Known(KnownStat::Initiative));
        })
    });
    let status_lines = move || {
        statuses
            .get()
            .into_iter()
            .map(|status| {
                let end = writable.then(|| {
                    let ended = CommandDto::RemoveStatus {
                        entity: entity_id,
                        status: status.id,
                        expected_rev: None,
                    };
                    view! {
                        <ExpandedOnly state>
                            <EndButton state command=ended.clone() />
                        </ExpandedOnly>
                    }
                });
                view! {
                    <div class="line">
                        <span class="written">{status.name}</span>
                        {end}
                    </div>
                }
            })
            .collect_view()
    };
    let hit_dice = Memo::new(move |_| {
        resources.with(|resources| {
            sheet.with(|sheet| trackers::hit_die_lines(resources, sheet.as_ref()))
        })
    });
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
        <PaperLines state testid="identity" lines=identity />
        <div class="sheet">
            <div class="abilities">{ability_boxes}</div>
            <div class="sheet-main">
                <div class="stat-block">
                    <div class="stat-row" data-testid="stat-row">
                        <div class="stat"><span>"HP"</span>
                            <WriteBox state label="Hit points" testid="hp-value" text=hp_text value=hp_now writable on_write=write_hp />
                        </div>
                        <div class="stat"><span>"Temp"</span>
                            <WriteBox state label="Temporary hit points" testid="temp-hp-value" text=temp_hp value=temp_hp writable on_write=write_temp />
                        </div>
                        <div class="stat"><span>"AC"</span><strong data-testid="ac-value">{move || derived("ac")}</strong></div>
                        <div class="stat"><span>"Initiative"</span><strong>
                            <RollValue state title="Roll initiative" testid="initiative-value" on_roll=roll_initiative>
                                {move || bonus("initiative")}
                            </RollValue>
                            " "
                            {move || hint("initiative")}
                        </strong></div>
                        <div class="stat"><span>"Speed"</span><strong data-testid="speed-value">{speed}</strong></div>
                        <div class="stat"><span>"Proficiency"</span><strong data-testid="proficiency-value">{move || bonus("proficiency_bonus")}</strong></div>
                        <div class="stat"><span>"Passive perc."</span><strong data-testid="passive-value">{move || derived("passive.perception")}</strong></div>
                        <div class="stat"><span>"Inspiration"</span>
                            <button
                                type="button"
                                class="pip"
                                class:filled=move || inspired.get()
                                class:fixed=!writable
                                data-testid="inspiration"
                                aria-label="Use inspiration"
                                title=move || {
                                    if inspired.get() { "Use inspiration" } else { "Given with Edit" }
                                }
                                aria-pressed=move || inspired.get().to_string()
                                disabled=move || {
                                    !writable || !inspired.get() || state.with(|state| state.busy)
                                }
                                on:click=use_inspiration
                            ></button>
                        </div>
                        <div class="stat"><span>"Exhaustion"</span>
                            <WriteBox state label="Exhaustion" testid="exhaustion-value" text=exhaustion_text value=exhaustion_text writable on_write=write_exhaustion />
                        </div>
                    </div>
                    {changed_maximum}
                    {exhausted}

                    {is_character
                        .then(|| {
                            view! {
                                <div class="chips">
                                    <LifeBadge vitals />
                                    <DeathSaveBoxes state id=entity_id vitals always=true writable />
                                </div>
                            }
                        })}
                    {writable.then(|| view! { <ActionPanel state entity_id /> })}

                    <AttackPanel state entity_id writable rollable=writable attacks manual=manual_attacks inventory />
                </div>

                <ChecksPanel state entity_id writable stats sheet />

                <section data-testid="inventory-section">
                    <h3>"Inventory"</h3>
                    <CoinBoxes state entity_id writable coins />
                    {writable.then(|| view! { <GiveCoins state source=entity_id recipients /> })}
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
                                    .map(|entry| view! { <InventoryRow state entity_id writable recipients entry /> })
                            }
                        }
                    />
                </section>
            </div>
            <div class="sheet-side">
                <PaperLines state testid="traits" lines=traits />
                <section data-testid="statuses"><h3>"Statuses"</h3>{status_lines}</section>
                <section data-testid="features"><h3>"Features"</h3><Features state entity_id writable features /></section>
                <section data-testid="hit-dice"><h3>"Hit dice"</h3><TrackerRows state entity_id writable lines=hit_dice /></section>
                <ExpandedOnly state>
                    <UsesPanel state entity_id writable resources sheet />
                </ExpandedOnly>
                <PaperLines state testid="story" lines=story prose=entity_id />
                {move || {
                    notes
                        .get()
                        .filter(|notes| !notes.is_empty())
                        .map(|notes| {
                            view! {
                                <section class="paper-note note-box">
                                    <h3>"Notes"</h3>
                                    <div class="content-text written">{entity_text(state, entity_id, notes)}</div>
                                </section>
                            }
                        })
                }}
            </div>
        </div>

        <SpellPanel state entity_id writable spellcasting resources sheet />

        <ExpandedOnly state>
            {move || {
                checkable.get().then(|| view! { <SheetCheck state entity_id /> })
            }}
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

/// The attacks of a creature: the ones its weapons give it, then the ones
/// written by hand.
#[component]
pub(super) fn AttackPanel(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    rollable: bool,
    attacks: Memo<Vec<DerivedAttackDto>>,
    manual: Memo<Vec<AttackEntry>>,
    inventory: Memo<Vec<InventoryEntry>>,
) -> impl IntoView {
    let derived = move || {
        let attacks = attacks.get();
        let assumed = attacks
            .iter()
            .any(|attack| attack.proficiency == WeaponProficiencyDto::Assumed);
        (!attacks.is_empty()).then(|| {
            view! {
                {assumed.then(|| view! {
                    <p class="muted" data-testid="attack-proficiency-note">
                        "Attack bonuses assume proficiency."
                    </p>
                })}
                <DerivedAttacks state entity_id rollable attacks inventory=inventory.get() />
            }
        })
    };
    let empty = move || {
        (attacks.with(Vec::is_empty) && manual.with(Vec::is_empty)).then(|| {
            view! {
                <p class="muted" data-testid="attack-empty">
                    "Equip a weapon to see its attacks."
                </p>
            }
        })
    };
    view! {
        <section class="attack-panel" data-testid="attack-section">
            <h3>"Attacks"</h3>
            {derived}
            {empty}
            <ManualAttacks state entity_id writable rollable attacks=manual />
        </section>
    }
}

#[component]
fn DerivedAttacks(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    rollable: bool,
    attacks: Vec<DerivedAttackDto>,
    inventory: Vec<InventoryEntry>,
) -> impl IntoView {
    attacks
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
            let kind = match attack.kind {
                WeaponAttackKindDto::Melee => AttackKind::Melee,
                WeaponAttackKindDto::Ranged => AttackKind::Ranged,
            };
            let critical = RwSignal::new(false);
            let line = AttackLine {
                state,
                entity: entity_id,
                name: attack.name.clone(),
                critical,
            };
            let shoots = attack.ammunition.as_ref().map(|found| found.entry);
            let to_hit = rollable.then(|| line.attack(kind, attack.attack_bonus, shoots));
            let ammunition = attack.ammunition.as_ref().map(format::ammunition);
            let damage_roll = |dice: &DiceExpr| {
                let expr = combat::with_bonus(dice.clone(), attack.damage_bonus);
                line.damage(expr, attack.damage_type)
            };
            let one_handed = rollable.then(|| damage_roll(&attack.damage));
            let aim = |dice: &DiceExpr| {
                let dice = combat::with_bonus(dice.clone(), attack.damage_bonus);
                let damage = vec![effects::damage_of(dice, attack.damage_type)];
                let name = attack.name.clone();
                let check = EffectCheck::Attack {
                    kind,
                    bonus: attack.attack_bonus,
                    ammunition: shoots,
                };
                effects::attack(name, check, damage, attack.qualities.clone())
            };
            let mut ways = vec![("one-handed", aim(&attack.damage))];
            ways.extend(attack.versatile_damage.as_ref().map(|dice| ("two-handed", aim(dice))));
            let two_handed = attack
                .versatile_damage
                .as_ref()
                .filter(|_| rollable)
                .map(damage_roll);
            let damage_bonus = format::signed(attack.damage_bonus);
            let shown = move |dice: &DiceExpr, note: &str| {
                let lines = [dice.clone(), dice.critical()]
                    .map(|dice| format!("{}{damage_bonus} {note}", format::dice_expr(&dice)));
                move || lines[usize::from(critical.get())].trim_end().to_owned()
            };
            let damage = shown.clone()(
                &attack.damage,
                attack.damage_type.map_or("", DamageType::as_str),
            );
            let versatile = attack
                .versatile_damage
                .as_ref()
                .map(|versatile| {
                    let note = if attack.shield_in_the_way {
                        "versatile, without the shield"
                    } else {
                        "versatile"
                    };
                    shown(versatile, note)
                });
            let needs_both_hands = attack.shield_in_the_way && attack.versatile_damage.is_none();
            let range = attack
                .range_ft
                .map(|(normal, long)| format!("{normal}/{long} ft"));
            let hint = match attack.hint {
                RollHintDto::Advantage => Some("advantage"),
                RollHintDto::Disadvantage => Some("disadvantage"),
                RollHintDto::Normal => None,
            };
            let qualities = (!attack.qualities.is_empty())
                .then(|| effects::qualities_text(&attack.qualities));
            let untrained = attack.proficiency == WeaponProficiencyDto::Missing;
            view! {
                <div
                    class="attack-row"
                    data-testid="attack-row"
                    data-entry-id=attack.entry.to_string()
                >
                    <div class="attack-head">
                        {name_view}
                        <strong><RollValue state title="Roll to hit" testid="attack-bonus" on_roll=to_hit>{bonus}</RollValue></strong>
                    </div>
                    <div class="attack-detail">
                        <RollValue state title="Roll damage" testid="attack-damage" on_roll=one_handed>{damage}</RollValue>
                        {versatile.map(|line| view! {
                            <small>
                                <RollValue
                                    state
                                    title="Roll two-handed damage"
                                    testid="attack-versatile"
                                    on_roll=two_handed
                                >
                                    {line}
                                </RollValue>
                            </small>
                        })}
                        {range.map(|line| view! {
                            <small data-testid="attack-range">{line}</small>
                        })}
                        {ammunition.map(|line| view! {
                            <small data-testid="attack-ammunition">{line}</small>
                        })}
                        {qualities.map(|line| view! {
                            <small data-testid="attack-qualities">{line}</small>
                        })}
                        {untrained.then(|| view! {
                            <small
                                data-testid="attack-untrained"
                                title="The weapon proficiencies on the sheet do not cover it, so the proficiency bonus is left out."
                            >
                                "not proficient"
                            </small>
                        })}
                        {needs_both_hands.then(|| view! {
                            <small data-testid="attack-hands">"two-handed, without the shield"</small>
                        })}
                        {hint.map(|hint| view! {
                            <small class="attack-hint" data-testid="attack-hint">{hint}</small>
                        })}
                        {rollable.then(|| view! { <CriticalSwitch critical /> })}
                        {rollable.then(|| view! { <AimAt state entity=entity_id ways /> })}
                    </div>
                </div>
            }
        })
        .collect_view()
}

/// One attack line that rolls: whose it is, and whether it hit critically.
///
/// A natural 20 makes the hit critical, the next damage roll uses that up. The
/// player can change it, because some hits are critical for another reason.
#[derive(Clone)]
pub(super) struct AttackLine {
    pub(super) state: RwSignal<AppState>,
    pub(super) entity: EntityId,
    pub(super) name: String,
    pub(super) critical: RwSignal<bool>,
}

impl AttackLine {
    /// Rolls to hit; a shot takes one from the entry `ammunition`.
    pub(super) fn attack(
        &self,
        kind: AttackKind,
        bonus: i32,
        ammunition: Option<InventoryEntryId>,
    ) -> Callback<()> {
        let Self {
            state,
            entity,
            critical,
            ..
        } = *self;
        let label = format!("{}, to hit", self.name);
        Callback::new(move |()| {
            let audience = state.with_untracked(rolling::audience);
            let command = combat::attack(entity, kind, bonus, audience, ammunition);
            let label = label.clone();
            run_task(state, move |sender| async move {
                let applied = sender.send(&command).await?;
                let natural = combat::first_roll(&applied.feed).and_then(combat::natural);
                let _ = critical.try_set(natural == Some(20));
                rolling::show(state, label, &applied.feed);
                Ok(())
            });
        })
    }

    /// Rolls damage.
    pub(super) fn damage(&self, expr: DiceExpr, kind: Option<DamageType>) -> Callback<()> {
        let Self {
            state,
            entity,
            critical,
            ..
        } = *self;
        let name = self.name.clone();
        Callback::new(move |()| {
            let audience = state.with_untracked(rolling::audience);
            let (label, dice) = if critical.get_untracked() {
                (format!("{name}, critical damage"), expr.critical())
            } else {
                (format!("{name}, damage"), expr.clone())
            };
            match combat::damage(entity, dice, kind, audience) {
                Ok(command) => run_task(state, move |sender| async move {
                    let applied = sender.send(&command).await?;
                    let _ = critical.try_set(false);
                    rolling::show(state, label, &applied.feed);
                    Ok(())
                }),
                Err(message) => state.update(|state| state.fail(message)),
            }
        })
    }
}

/// Says whether the next damage of a line is that of a critical hit.
#[component]
pub(super) fn CriticalSwitch(critical: RwSignal<bool>) -> impl IntoView {
    view! {
        <button
            type="button"
            class="critical"
            data-testid="attack-critical"
            title="Rolls every damage die twice. A natural 20 sets this."
            aria-pressed=move || critical.get().to_string()
            on:click=move |_| critical.update(|critical| *critical = !*critical)
        >
            "Critical"
        </button>
    }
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

/// Ends one status by hand.
#[component]
fn EndButton(state: RwSignal<AppState>, command: CommandDto) -> impl IntoView {
    view! {
        <button
            type="button"
            data-testid="sheet-status-end"
            disabled=move || state.with(|state| state.busy)
            on:click=move |_| execute_command(state, command.clone())
        >
            "End"
        </button>
    }
}

/// The amount and what it does to the hit points.
#[component]
pub(super) fn ActionPanel(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let amount = RwSignal::new("1".to_owned());
    let apply = Callback::new(move |action: HpChange| {
        let value = match commands::parse_amount(&amount.get()) {
            Ok(value) => value,
            Err(message) => {
                state.update(|state| state.fail(message));
                return;
            }
        };
        if let Some(command) = action.command(entity_id, value, false) {
            execute_command(state, command);
        }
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
                on:click=move |_| apply.run(HpChange::Damage)
            >
                "Damage"
            </button>
            <button
                type="button"
                data-testid="heal-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| apply.run(HpChange::Heal)
            >
                "Heal"
            </button>
            <button
                type="button"
                data-testid="temp-hp-button"
                disabled=move || state.with(|state| state.busy)
                on:click=move |_| apply.run(HpChange::Temp)
            >
                "Temp HP"
            </button>
            <ExpandedOnly state>
                <button
                    type="button"
                    data-testid="lower-max-button"
                    title="Lowers the maximum until a long rest"
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| apply.run(HpChange::LowerMaximum)
                >
                    "Lower max"
                </button>
            </ExpandedOnly>
        </div>
    }
}
