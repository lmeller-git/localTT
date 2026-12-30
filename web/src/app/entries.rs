//! Attack lines and features a person writes on the sheet.

use leptos::prelude::*;
use localtt_core::types::{
    AttackEntry,
    AttackKind,
    AttackQuality,
    EffectCheck,
    EntityId,
    FeatureEntry,
};
use localtt_protocol::CommandDto;

use super::{
    api::{execute_command, execute_command_then},
    create::DraftField,
    effects::AimAt,
    paper::FeatureRow,
    rolling::RollValue,
    sheet::{AttackLine, CriticalSwitch},
    state::AppState,
};
use crate::{
    combat,
    editing::{self, AttackDraft, FEATURE_CATEGORIES, FeatureDraft},
    effects,
    format,
};

/// Sends the list `change` makes of the stored attack lines.
fn change_attacks(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    change: impl FnOnce(&[AttackEntry]) -> Result<Vec<AttackEntry>, String>,
) -> Result<CommandDto, String> {
    state.with_untracked(|state| {
        let stored = state
            .statblock(entity_id)
            .and_then(|stats| stats.attacks.as_deref())
            .ok_or("the attacks of this sheet are hidden")?;
        let rev = state.entity(entity_id).map(|entity| entity.rev);
        Ok(editing::attacks_command(entity_id, change(stored)?, rev))
    })
}

/// Sends the list `change` makes of the stored features.
fn change_features(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    change: impl FnOnce(&[FeatureEntry]) -> Result<Vec<FeatureEntry>, String>,
) -> Result<CommandDto, String> {
    state.with_untracked(|state| {
        let stored = state
            .statblock(entity_id)
            .and_then(|stats| stats.features.as_deref())
            .ok_or("the features of this sheet are hidden")?;
        let rev = state.entity(entity_id).map(|entity| entity.rev);
        Ok(editing::features_command(entity_id, change(stored)?, rev))
    })
}

fn send_or_fail(state: RwSignal<AppState>, command: Result<CommandDto, String>) {
    match command {
        Ok(command) => execute_command(state, command),
        Err(message) => state.update(|state| state.fail(message)),
    }
}

/// The attack lines written by hand, with their edit forms when `writable`.
#[component]
pub(super) fn ManualAttacks(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    rollable: bool,
    attacks: Memo<Vec<AttackEntry>>,
) -> impl IntoView {
    view! {
        <For
            each=move || attacks.get()
            key=|attack| attack.id
            children=move |attack| {
                let id = attack.id;
                let row = Memo::new(move |_| {
                    attacks.with(|attacks| attacks.iter().find(|attack| attack.id == id).cloned())
                });
                move || {
                    row.get()
                        .map(|attack| view! { <ManualAttack state entity_id writable rollable attack /> })
                }
            }
        />
        {writable
            .then(|| {
                view! {
                    <details class="row-edit" data-testid="attack-add">
                        <summary>"Write an attack"</summary>
                        <AttackForm state entity_id stored=None />
                    </details>
                }
            })}
    }
}

#[component]
fn ManualAttack(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    rollable: bool,
    attack: AttackEntry,
) -> impl IntoView {
    let id = attack.id;
    let edit = writable.then(|| {
        let stored = Some(attack.clone());
        view! {
            <details class="row-edit" data-testid="attack-edit">
                <summary>"Edit"</summary>
                <AttackForm state entity_id stored />
                <button
                    type="button"
                    data-testid="attack-remove"
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| send_or_fail(
                        state,
                        change_attacks(
                            state,
                            entity_id,
                            |stored| {
                                Ok(stored.iter().filter(|line| line.id != id).cloned().collect())
                            },
                        ),
                    )
                >
                    "Remove"
                </button>
            </details>
        }
    });
    let critical = RwSignal::new(false);
    let line = AttackLine {
        state,
        entity: entity_id,
        name: attack.name.clone(),
        critical,
    };
    let bonus = attack.bonus.map(|bonus| {
        let to_hit = rollable.then(|| line.attack(AttackKind::Melee, bonus, None));
        view! {
            <strong class="written">
                <RollValue state title="Roll to hit" testid="manual-attack-bonus" on_roll=to_hit>
                    {format::signed(bonus)}
                </RollValue>
            </strong>
        }
    });
    let ways = attack.bonus.filter(|_| rollable).map(|bonus| {
        let damage = effects::written_amounts(&attack.damage_text);
        let name = attack.name.clone();
        let check = EffectCheck::Attack {
            kind: AttackKind::Melee,
            bonus,
            ammunition: None,
        };
        let qualities = AttackQuality::named_in(&attack.damage_text);
        let line = effects::attack(name, check, damage, qualities);
        vec![("as written", line)]
    });
    let dice = combat::written_damage(&attack.damage_text).filter(|_| rollable);
    let twice = dice
        .as_ref()
        .map(|dice| format::dice_expr(&dice.critical()));
    let switch = dice
        .is_some()
        .then(|| view! { <CriticalSwitch critical /> });
    let damage = dice.map(|dice| line.damage(dice, None));
    let written = attack.damage_text;
    let shown = move || match &twice {
        Some(twice) if critical.get() => twice.clone(),
        _ => written.clone(),
    };
    view! {
        <div class="attack-row" data-testid="manual-attack-row" data-attack-id=id.to_string()>
            <div class="attack-head">
                <span class="written">{attack.name}</span>
                {bonus}
            </div>
            <div class="attack-detail written">
                <RollValue state title="Roll damage" testid="manual-attack-damage" on_roll=damage>
                    {shown}
                </RollValue>
                {switch}
                {ways.map(|ways| view! { <AimAt state entity=entity_id ways /> })}
            </div>
            {edit}
        </div>
    }
}

/// Edits `stored`, or writes a new attack line without it.
#[component]
fn AttackForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    stored: Option<AttackEntry>,
) -> impl IntoView {
    let id = stored.as_ref().map(|attack| attack.id);
    let start = stored.as_ref().map(AttackDraft::read).unwrap_or_default();
    let draft = RwSignal::new(start);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let command = change_attacks(state, entity_id, |stored| {
            draft.with_untracked(|draft| draft.apply(stored, id))
        });
        match command {
            Ok(command) => execute_command_then(state, command, move || {
                if id.is_none() {
                    draft.set(AttackDraft::default());
                }
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <form class="command-form" data-testid="attack-form" on:submit=submit>
            <DraftField
                draft
                label="Attack"
                testid="attack-form-name"
                read=|d| &d.name
                write=|d| &mut d.name
            />
            <div class="field-row">
                <DraftField
                    draft
                    label="Bonus"
                    testid="attack-form-bonus"
                    kind="number"
                    read=|d| &d.bonus
                    write=|d| &mut d.bonus
                />
                <DraftField
                    draft
                    label="Damage"
                    testid="attack-form-damage"
                    placeholder="1d8+3 slashing"
                    read=|d| &d.damage
                    write=|d| &mut d.damage
                />
                <button
                    type="submit"
                    data-testid="attack-form-save"
                    disabled=move || state.with(|state| state.busy)
                >
                    {if id.is_some() { "Save" } else { "Add" }}
                </button>
            </div>
        </form>
    }
}

/// The features of a sheet, with their edit forms when `writable`.
#[component]
pub(super) fn Features(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    features: Memo<Vec<FeatureEntry>>,
) -> impl IntoView {
    view! {
        <For
            each=move || features.get()
            key=|feature| feature.id
            children=move |feature| {
                let id = feature.id;
                let row = Memo::new(move |_| {
                    features
                        .with(|features| features.iter().find(|feature| feature.id == id).cloned())
                });
                move || {
                    row.get()
                        .map(|feature| {
                            view! { <EditableFeature state entity_id writable feature /> }
                        })
                }
            }
        />
        {writable
            .then(|| {
                view! {
                    <details class="row-edit" data-testid="feature-add">
                        <summary>"Write a feature"</summary>
                        <FeatureForm state entity_id stored=None />
                    </details>
                }
            })}
    }
}

#[component]
fn EditableFeature(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    feature: FeatureEntry,
) -> impl IntoView {
    let id = feature.id;
    let edit = writable.then(|| {
        let stored = Some(feature.clone());
        view! {
            <details class="row-edit" data-testid="feature-edit">
                <summary>"Edit"</summary>
                <FeatureForm state entity_id stored />
                <button
                    type="button"
                    data-testid="feature-remove"
                    disabled=move || state.with(|state| state.busy)
                    on:click=move |_| send_or_fail(
                        state,
                        change_features(
                            state,
                            entity_id,
                            |stored| {
                                Ok(stored.iter().filter(|entry| entry.id != id).cloned().collect())
                            },
                        ),
                    )
                >
                    "Remove"
                </button>
            </details>
        }
    });
    view! {
        <div class="feature-entry" data-testid="feature-entry">
            <FeatureRow state entity_id feature />
            {edit}
        </div>
    }
}

/// Edits `stored`, or writes a new feature without it.
#[component]
fn FeatureForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    stored: Option<FeatureEntry>,
) -> impl IntoView {
    let id = stored.as_ref().map(|feature| feature.id);
    let start = stored.as_ref().map(FeatureDraft::read).unwrap_or_default();
    let draft = RwSignal::new(start);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let command = change_features(state, entity_id, |stored| {
            draft.with_untracked(|draft| draft.apply(stored, id))
        });
        match command {
            Ok(command) => execute_command_then(state, command, move || {
                if id.is_none() {
                    draft.set(FeatureDraft::default());
                }
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    let chosen = move || draft.with(|draft| draft.category);
    let categories = FEATURE_CATEGORIES
        .map(|category| {
            let label = format::feature_category_label(category);
            view! {
                <option value=label selected=move || chosen() == category>
                    {label}
                </option>
            }
        })
        .collect_view();
    view! {
        <form class="command-form" data-testid="feature-form" on:submit=submit>
            <div class="field-row">
                <DraftField
                    draft
                    label="Feature"
                    testid="feature-form-name"
                    read=|d| &d.name
                    write=|d| &mut d.name
                />
                <label>
                    <span>"Kind"</span>
                    <select
                        data-testid="feature-form-category"
                        prop:value=move || format::feature_category_label(chosen())
                        on:change=move |event| {
                            let label = event_target_value(&event);
                            let category = FEATURE_CATEGORIES
                                .into_iter()
                                .find(|category| format::feature_category_label(*category) == label);
                            if let Some(category) = category {
                                draft.update(|draft| draft.category = category);
                            }
                        }
                    >
                        {categories}
                    </select>
                </label>
            </div>
            <label>
                <span>"Text"</span>
                <textarea
                    name="feature_text"
                    class="written"
                    data-testid="feature-form-text"
                    rows="4"
                    prop:value=move || draft.with(|draft| draft.text.clone())
                    on:input=move |event| {
                        draft.update(|draft| draft.text = event_target_value(&event));
                    }
                ></textarea>
            </label>
            <div class="actions">
                <button
                    type="submit"
                    data-testid="feature-form-save"
                    disabled=move || state.with(|state| state.busy)
                >
                    {if id.is_some() { "Save" } else { "Add" }}
                </button>
            </div>
        </form>
    }
}
