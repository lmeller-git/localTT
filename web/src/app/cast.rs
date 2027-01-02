//! The form under a spell that casts it.
//!
//! The server says what the spell takes and what the sheet has for it. The
//! usual answers are chosen already; whatever is missing is named, and the
//! player can cast anyway.

use leptos::prelude::*;
use localtt_core::types::{
    Ability,
    AttackKind,
    DiceExpr,
    EntityId,
    InventoryEntryId,
    SpellEntryId,
};
use localtt_protocol::{CastDto, CastPlanDto, CommandDto, SpellRollKindDto, endpoint};
use wasm_bindgen_futures::spawn_local;

use super::{
    api::{execute_command_then, run_task},
    effects::{TargetPicker, show_waiting},
    rolling::{self, RollValue},
    session::{active, handle_error},
    sheet::{AttackLine, CriticalSwitch},
    state::AppState,
};
use crate::{
    BUILDER,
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
        save_text,
        usual_payment,
    },
    check::ability_name,
    combat,
    effects,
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
    let aim = SpellAim::default();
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
                    <EffectLines line=line.clone() effect=effect.clone() />
                    <AimSpell line effect aim label="Send" open />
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
            .map(|plan| view! { <Planned line spell plan changed aim done open /> }.into_any())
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
                    roll_text(&roll, &roll.dice.critical())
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
            {effect.save.as_ref().map(save_text).map(|save| view! { <span data-testid="cast-save">{save}</span> })}
            {rolls}
            {hits.then(|| view! { <CriticalSwitch critical /> })}
        </div>
        {effect.higher.map(|text| view! { <small data-testid="cast-higher">{text}</small> })}
    }
}

/// Whom a spell is meant for, and with what they save if they can choose.
#[derive(Clone, Copy)]
struct SpellAim {
    targets: RwSignal<Vec<EntityId>>,
    ability: RwSignal<Option<Ability>>,
}

impl Default for SpellAim {
    fn default() -> Self {
        Self {
            targets: RwSignal::new(Vec::new()),
            ability: RwSignal::new(None),
        }
    }
}

impl SpellAim {
    /// The command that starts the effect; `None` without a target or when the
    /// spell does nothing that the table rolls for.
    fn command(self, line: &AttackLine, effect: &SpellEffect) -> Option<CommandDto> {
        let targets = self.targets.get_untracked();
        if targets.is_empty() {
            return None;
        }
        let spell = effects::spell(&line.name, effect, self.ability.get_untracked())?;
        Some(effects::propose(line.entity, spell, targets, None))
    }
}

/// Picks whom the spell is for. Without anybody it stays with the table.
#[component]
fn AimSpell(
    line: AttackLine,
    effect: SpellEffect,
    aim: SpellAim,
    label: &'static str,
    open: RwSignal<bool>,
) -> impl IntoView {
    let state = line.state;
    let spell = (!BUILDER).then(|| effects::spell(&line.name, &effect, None));
    spell.flatten().map(|spell| {
        let targets = aim.targets;
        let count = effect.rolls.iter().map(|roll| roll.count).max();
        let count = count.filter(|count| *count > 1);
        let shared_out = count.map(|count| {
            view! {
                <small data-testid="cast-shared-out">
                    {move || format!("{} of {count} shared out", targets.with(Vec::len))}
                </small>
            }
        });
        let abilities = effect.save.as_ref().map(|save| save.abilities.clone());
        let abilities = abilities
            .filter(|abilities| abilities.len() > 1)
            .map(|abilities| {
                let options = abilities.iter().enumerate().map(|(index, ability)| {
                    view! { <option value=index.to_string()>{ability_name(*ability)}</option> }
                });
                let options = options.collect_view();
                view! {
                    <label>
                        <span>"Save with"</span>
                        <select
                            data-testid="cast-ability"
                            on:change=move |event| {
                                let index = event_target_value(&event).parse::<usize>().ok();
                                let chosen = index.and_then(|index| abilities.get(index));
                                aim.ability.set(chosen.copied());
                            }
                        >
                            {options}
                        </select>
                    </label>
                }
            });
        let repeats = spell.steps.first().is_some_and(effects::repeats);
        let send = move |_| {
            if let Some(command) = aim.command(&line, &effect) {
                execute_command_then(state, command, move || {
                    let _ = open.try_set(false);
                    show_waiting();
                });
            }
        };
        view! {
            <TargetPicker state targets repeats />
            {shared_out}
            {abilities}
            <Show when=move || !targets.with(Vec::is_empty)>
                <button
                    type="button"
                    data-testid="cast-send"
                    disabled=move || state.with(|state| state.busy)
                    on:click=send.clone()
                >
                    {label}
                </button>
            </Show>
        }
    })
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
    aim: SpellAim,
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
    let does = {
        let line = line.clone();
        move || view! { <EffectLines line=line.clone() effect=effect.get() /> }
    };
    let whom = {
        let line = line.clone();
        move || {
            let effect = effect.get();
            view! { <AimSpell line=line.clone() effect aim label="Send without casting" open /> }
        }
    };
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
        let aimed = aim.command(&line, &after);
        run_task(state, move |sender| async move {
            sender.send(&command).await?;
            // The sheet can be closed by now.
            if let Some(aimed) = aimed {
                // The spell is cast already, so a refusal leaves the choice of
                // targets open instead of casting it twice.
                let _ = done.try_set(Some(after));
                sender.send(&aimed).await?;
                let _ = open.try_set(false);
                show_waiting();
            } else if after.is_something() {
                let _ = done.try_set(Some(after));
            } else {
                let _ = open.try_set(false);
            }
            Ok(())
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
        {whom}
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
