//! The form under a spell that casts it.
//!
//! The server says what the spell takes and what the sheet has for it. The
//! usual answers are chosen already; whatever is missing is named, and the
//! player can cast anyway.

use leptos::prelude::*;
use localtt_core::types::{AttackKind, DiceExpr, EntityId, InventoryEntryId, SpellEntryId};
use localtt_protocol::{CastDto, CastPlanDto, SpellRollKindDto, endpoint};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::execute_command_then,
    rolling::{self, RollValue},
    session::{active, handle_error},
    sheet::{AttackLine, CriticalSwitch},
    state::AppState,
};
use crate::{
    cast::{
        Payment,
        SpellEffect,
        asks_for_material,
        cast_command,
        components_text,
        effect,
        facts_text,
        material_options,
        payments,
        problems,
        roll_text,
        usual_payment,
    },
    combat,
    format,
    http,
};

/// What the player changed about the usual way to cast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Changed {
    payment: Option<Payment>,
    material: Option<Option<InventoryEntryId>>,
    concentrate: bool,
}

/// The form for one spell.
#[component]
pub(super) fn CastForm(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    spell: SpellEntryId,
    name: String,
    open: RwSignal<bool>,
) -> impl IntoView {
    let plan = plan_for(state, entity_id, spell);
    let changed = RwSignal::new(Changed::default());
    let done = RwSignal::new(None::<SpellEffect>);
    let line = AttackLine {
        state,
        entity: entity_id,
        name,
        critical: RwSignal::new(false),
    };
    let form = move || {
        let line = line.clone();
        if let Some(effect) = done.get() {
            let cast = format!("{} is cast.", line.name);
            return Some(
                view! {
                    <p data-testid="cast-done">{cast}</p>
                    <EffectLines line effect />
                    <div class="actions">
                        <button
                            type="button"
                            data-testid="cast-close"
                            on:click=move |_| open.set(false)
                        >
                            "Done"
                        </button>
                    </div>
                }
                .into_any(),
            );
        }
        plan.get()
            .map(|plan| view! { <Planned line spell plan changed done open /> }.into_any())
    };
    view! {
        <div class="command-form cast-form" data-testid="cast-form">
            {form}
        </div>
    }
}

/// Asks what the spell takes, again whenever the sheet changes.
fn plan_for(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    spell: SpellEntryId,
) -> RwSignal<Option<CastPlanDto>> {
    let plan = RwSignal::new(None::<CastPlanDto>);
    let rev = Memo::new(move |_| state.with(|state| state.entity(entity_id).map(|view| view.rev)));
    Effect::new(move |_| {
        let rev_now = rev.get();
        let Some(token) = state.with_untracked(|state| state.token.clone()) else {
            return;
        };
        spawn_local(async move {
            let path = endpoint::EntityCastPlan::path(entity_id);
            let answer =
                http::post::<endpoint::EntityCastPlan>(&path, &token, &CastDto { spell }).await;
            if rev.try_get_untracked() != Some(rev_now) || !active(state, &token) {
                return;
            }
            match answer {
                Ok(answer) => {
                    let _ = plan.try_set(Some(answer));
                }
                Err(error) => handle_error(state, &token, &error),
            }
        });
    });
    plan
}

/// What the spell makes the table roll. Each number rolls when it is pressed.
#[component]
fn EffectLines(line: AttackLine, effect: SpellEffect) -> impl IntoView {
    let AttackLine {
        state,
        entity,
        critical,
        ..
    } = line;
    let attack = effect.attack.map(|attack| {
        let kind = if attack.ranged { "ranged" } else { "melee" };
        let bonus = format::signed(attack.bonus);
        let on_roll = Some(line.attack(AttackKind::Spell, attack.bonus, None));
        view! {
            <span>
                <RollValue state title="Roll to hit" testid="cast-attack" on_roll>
                    {format!("{bonus} to hit")}
                </RollValue>
                {format!(" ({kind})")}
            </span>
        }
    });
    let hits = attack.is_some();
    let rolls = effect
        .rolls
        .into_iter()
        .map(|roll| {
            let fixed = matches!(roll.dice, DiceExpr::Const { .. });
            let dice = roll.dice.clone();
            let name = line.name.clone();
            let on_roll = (!fixed).then(|| match roll.kind {
                SpellRollKindDto::Damage => {
                    let one = <[_; 1]>::try_from(roll.types.clone()).ok();
                    line.damage(dice, one.map(|[kind]| kind))
                }
                SpellRollKindDto::Healing => amount(state, entity, (name, "healing"), dice),
                SpellRollKindDto::TempHp => amount(state, entity, (name, "temp_hp"), dice),
                SpellRollKindDto::Affected => amount(state, entity, (name, "affected_hp"), dice),
            });
            let text = move || {
                let doubled = hits && roll.kind == SpellRollKindDto::Damage && critical.get();
                if doubled {
                    roll_text(&roll, &combat::critical(&roll.dice))
                } else {
                    roll_text(&roll, &roll.dice)
                }
            };
            view! {
                <RollValue state title="Roll it" testid="cast-roll" on_roll>
                    {text}
                </RollValue>
            }
        })
        .collect_view();
    view! {
        <div class="cast-effect" data-testid="cast-effect">
            {attack}
            {effect.save.map(|save| view! { <span data-testid="cast-save">{save}</span> })}
            {rolls}
            {hits.then(|| view! { <CriticalSwitch critical /> })}
        </div>
        {effect.higher.map(|text| view! { <small data-testid="cast-higher">{text}</small> })}
    }
}

/// Rolls an amount that no critical hit doubles, under the name of the spell and
/// the key of what it is.
fn amount(
    state: RwSignal<AppState>,
    entity: EntityId,
    (name, what): (String, &'static str),
    dice: DiceExpr,
) -> Callback<()> {
    let label = format!("{name}, {}", format::amount_label(what).unwrap_or(what));
    Callback::new(move |()| {
        let audience = state.with_untracked(rolling::audience);
        match combat::amount(entity, dice.clone(), what, audience) {
            Ok(command) => rolling::roll(state, label.clone(), command),
            Err(message) => state.update(|state| state.fail(message)),
        }
    })
}

/// The form once the server has answered.
#[component]
fn Planned(
    line: AttackLine,
    spell: SpellEntryId,
    plan: CastPlanDto,
    changed: RwSignal<Changed>,
    /// Set after the cast to what there is to roll then.
    done: RwSignal<Option<SpellEffect>>,
    open: RwSignal<bool>,
) -> impl IntoView {
    let (state, entity_id, name) = (line.state, line.entity, line.name.clone());
    let ways = payments(&plan);
    let usual = usual_payment(&plan);
    // A way that is gone since the last answer falls back to the usual one.
    let known: Vec<Payment> = ways.iter().map(|(way, _)| *way).collect();
    let payment = Memo::new(move |_| {
        let chosen = changed.with(|changed| changed.payment);
        chosen.filter(|way| known.contains(way)).unwrap_or(usual)
    });
    let suggested = plan.material;
    let material =
        Memo::new(move |_| changed.with(|changed| changed.material.unwrap_or(suggested)));
    let missing = {
        let plan = plan.clone();
        Memo::new(move |_| problems(&plan, payment.get(), material.get()))
    };

    let effect = {
        let plan = plan.clone();
        Memo::new(move |_| effect(&plan, payment.get()))
    };
    let does = move || view! { <EffectLines line=line.clone() effect=effect.get() /> };
    let facts = facts_text(&plan);

    let needs = plan.components.as_ref().map_or_else(
        || "The reference does not know this spell, so check its components yourself.".to_owned(),
        |components| format!("Components: {}", components_text(components)),
    );
    let concentration = plan.concentration.then(|| {
        if plan.ends.is_empty() {
            "Takes concentration.".to_owned()
        } else {
            format!("Takes concentration and ends {}.", plan.ends.join(", "))
        }
    });
    let ask_concentration = plan.components.is_none().then(|| {
        view! {
            <label class="check">
                <input
                    type="checkbox"
                    name="concentrate"
                    data-testid="cast-concentrate"
                    prop:checked=move || changed.with(|changed| changed.concentrate)
                    on:change=move |event| {
                        let wanted = event_target_checked(&event);
                        changed.update(|changed| changed.concentrate = wanted);
                    }
                />
                <span>"Takes concentration"</span>
            </label>
        }
    });
    let pay = (!ways.is_empty()).then(|| view! { <PaymentField ways payment changed /> });
    let pick = asks_for_material(&plan).then(|| {
        let components = plan.components.as_ref();
        let consumed = components
            .and_then(|components| components.material.as_ref())
            .is_some_and(|material| material.consumed);
        view! { <MaterialField state entity_id material changed consumed /> }
    });
    let cast = move |_| {
        let concentrate = changed.with_untracked(|changed| changed.concentrate);
        let command = cast_command(
            entity_id,
            spell,
            &plan,
            payment.get_untracked(),
            material.get_untracked(),
            concentrate,
        );
        let after = effect.get_untracked();
        execute_command_then(state, command, move || {
            // The sheet can be closed by now.
            if after.is_something() {
                let _ = done.try_set(Some(after));
            } else {
                let _ = open.try_set(false);
            }
        });
    };
    let problem_list = move || {
        let missing = missing.get();
        (!missing.is_empty()).then(|| {
            let lines = missing.into_iter().map(|line| view! { <li>{line}</li> });
            view! {
                <ul class="problems" data-testid="cast-problems">
                    {lines.collect_view()}
                </ul>
            }
        })
    };
    let label = move || {
        let anyway = missing.with(|missing| !missing.is_empty());
        if anyway {
            format!("Cast {name} anyway")
        } else {
            format!("Cast {name}")
        }
    };
    view! {
        {facts.map(|text| view! { <p data-testid="cast-facts">{text}</p> })}
        <p data-testid="cast-components">{needs}</p>
        {concentration.map(|text| view! { <p data-testid="cast-concentration">{text}</p> })}
        {pay}
        {pick}
        {ask_concentration}
        {does}
        {problem_list}
        <div class="actions">
            <button
                type="button"
                class="primary"
                data-testid="cast-now"
                disabled=move || state.with(|state| state.busy)
                on:click=cast
            >
                {label}
            </button>
            <button type="button" data-testid="cast-cancel" on:click=move |_| open.set(false)>
                "Cancel"
            </button>
        </div>
    }
}

/// Which slot is spent, if any.
#[component]
fn PaymentField(
    ways: Vec<(Payment, String)>,
    payment: Memo<Payment>,
    changed: RwSignal<Changed>,
) -> impl IntoView {
    let values: Vec<Payment> = ways.iter().map(|(way, _)| *way).collect();
    let options = ways.into_iter().enumerate().map(|(index, (way, text))| {
        view! {
            <option value=index.to_string() selected=move || payment.get() == way>
                {text}
            </option>
        }
    });
    view! {
        <label>
            <span>"Pay with"</span>
            <select
                name="payment"
                data-testid="cast-payment"
                on:change=move |event| {
                    let index = event_target_value(&event).parse::<usize>().ok();
                    let way = index.and_then(|index| values.get(index)).copied();
                    changed.update(|changed| changed.payment = way);
                }
            >
                {options.collect_view()}
            </select>
        </label>
    }
}

/// Which inventory line is the material.
#[component]
fn MaterialField(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    material: Memo<Option<InventoryEntryId>>,
    changed: RwSignal<Changed>,
    consumed: bool,
) -> impl IntoView {
    let lines = state.with_untracked(|state| {
        let inventory = state.statblock(entity_id)?.inventory.as_ref()?;
        Some(material_options(inventory))
    });
    let options = lines.unwrap_or_default().into_iter().map(|(id, text)| {
        view! {
            <option value=id.to_string() selected=move || material.get() == Some(id)>
                {text}
            </option>
        }
    });
    let label = if consumed {
        "Material (one is used up)"
    } else {
        "Material (is kept)"
    };
    view! {
        <label>
            <span>{label}</span>
            <select
                name="material"
                data-testid="cast-material"
                on:change=move |event| {
                    let id = serde_json::from_value(event_target_value(&event).into()).ok();
                    changed.update(|changed| changed.material = Some(id));
                }
            >
                <option value="" selected=move || material.get().is_none()>
                    "Not in the inventory"
                </option>
                {options.collect_view()}
            </select>
        </label>
    }
}
