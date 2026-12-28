//! Things with a number of uses on the sheet: their boxes and their forms.

use leptos::{html, prelude::*};
use localtt_core::types::{EntityId, Resource};
use localtt_protocol::SheetViewDto;

use super::{
    api::execute_command_then,
    spells::{RechargeField, TrackerRows, close_details},
    state::AppState,
};
use crate::{
    trackers,
    uses::{MaxBase, MaxDraft, UsesDraft, class_names},
};

/// The trackers that are neither slots nor hit dice, and the form for a new one.
#[component]
pub(super) fn UsesPanel(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    writable: bool,
    resources: Memo<Vec<Resource>>,
    sheet: Memo<Option<SheetViewDto>>,
) -> impl IntoView {
    let lines = Memo::new(move |_| {
        resources
            .with(|resources| sheet.with(|sheet| trackers::use_lines(resources, sheet.as_ref())))
    });
    view! {
        <section data-testid="resources">
            <h3>"Resources"</h3>
            <TrackerRows state entity_id writable lines />
            {writable.then(|| view! { <UsesAddForm state entity_id /> })}
        </section>
    }
}

#[component]
fn UsesAddForm(state: RwSignal<AppState>, entity_id: EntityId) -> impl IntoView {
    let details = NodeRef::<html::Details>::new();
    let name = RwSignal::new(String::new());
    let max = RwSignal::new(MaxDraft::default());
    let recharge = RwSignal::new(UsesDraft::default().recharge);
    let submit = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let draft = UsesDraft {
            name: name.get(),
            max: max.get(),
            recharge: recharge.get(),
        };
        match draft.add_command(entity_id) {
            Ok(command) => execute_command_then(state, command, move || {
                let UsesDraft {
                    name: no_name,
                    max: first_max,
                    recharge: first_recharge,
                } = UsesDraft::default();
                name.set(no_name);
                max.set(first_max);
                recharge.set(first_recharge);
                close_details(details);
            }),
            Err(message) => state.update(|state| state.fail(message)),
        }
    };
    view! {
        <details class="row-edit" data-testid="uses-add" node_ref=details>
            <summary>"Add tracker"</summary>
            <form class="command-form slot-add" on:submit=submit>
                <label class="full-row">
                    <span>"Name"</span>
                    <input
                        name="name"
                        data-testid="uses-name"
                        placeholder="Bardic Inspiration"
                        prop:value=move || name.get()
                        on:input=move |event| name.set(event_target_value(&event))
                    />
                </label>
                <MaxFields state entity_id draft=max />
                <RechargeField recharge testid="uses-recharge" full_row=true />
                <button
                    type="submit"
                    class="full-row"
                    data-testid="uses-add-button"
                    disabled=move || state.with(|state| state.busy)
                >
                    "Add tracker"
                </button>
            </form>
        </details>
    }
}

/// How often something can be used: a number, or a value of the sheet that is
/// followed from then on.
#[component]
pub(super) fn MaxFields(
    state: RwSignal<AppState>,
    entity_id: EntityId,
    draft: RwSignal<MaxDraft>,
) -> impl IntoView {
    let base = Memo::new(move |_| draft.with(|draft| draft.base.clone()));
    let options = Memo::new(move |_| {
        let classes = state.with(|state| {
            let levels = state.statblock(entity_id)?.levels.as_deref()?;
            Some(class_names(levels))
        });
        let mut options = MaxBase::options(&classes.unwrap_or_default());
        // The class of a stored maximum can be gone from the sheet.
        let chosen = base.get();
        if !options.contains(&chosen) {
            options.push(chosen);
        }
        options
    });
    let number = move |label: &'static str,
                       testid: &'static str,
                       read: fn(&MaxDraft) -> &String,
                       write: fn(&mut MaxDraft) -> &mut String| {
        view! {
            <label class="narrow">
                <span>{label}</span>
                <input
                    type="number"
                    data-testid=testid
                    prop:value=move || draft.with(|draft| read(draft).clone())
                    on:input=move |event| {
                        draft.update(|draft| *write(draft) = event_target_value(&event))
                    }
                />
            </label>
        }
    };
    view! {
        <label class="full-row">
            <span>"Uses"</span>
            <select
                name="base"
                data-testid="max-base"
                on:change=move |event| {
                    if let Some(base) = MaxBase::parse(&event_target_value(&event)) {
                        draft.update(|draft| draft.base = base);
                    }
                }
            >
                {move || {
                    options
                        .get()
                        .into_iter()
                        .map(|option| {
                            let label = option.label();
                            let value = option.value();
                            view! {
                                <option value=value prop:selected=move || base.get() == option>
                                    {label}
                                </option>
                            }
                        })
                        .collect_view()
                }}
            </select>
        </label>
        {move || match base.get() {
            MaxBase::Number => {
                number("Max", "max-number", |draft| &draft.number, |draft| &mut draft.number)
                    .into_any()
            }
            MaxBase::Ability(_) | MaxBase::Proficiency | MaxBase::Level | MaxBase::Class(_) => {
                let at_least = matches!(base.get(), MaxBase::Ability(_));
                view! {
                    {number("Times", "max-times", |draft| &draft.times, |draft| &mut draft.times)}
                    {number("Plus", "max-plus", |draft| &draft.plus, |draft| &mut draft.plus)}
                    {at_least.then(|| view! { <small class="muted full-row">"At least 1."</small> })}
                }
                .into_any()
            }
        }}
    }
}
