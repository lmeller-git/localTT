//! The drop-downs above a long list.

use leptos::prelude::*;

/// One filter, with how many rows each choice leaves.
#[component]
pub(super) fn FilterBox(
    label: &'static str,
    testid: String,
    options: Memo<Vec<(String, usize)>>,
    /// The text of the choice in use; empty for any.
    pick: Memo<String>,
    choose: Callback<String>,
) -> impl IntoView {
    let choices = move || {
        options
            .get()
            .into_iter()
            .map(|(text, count)| {
                let label = format!("{text} ({count})");
                let own = text.clone();
                view! {
                    <option value=text prop:selected=move || pick.with(|pick| *pick == own)>
                        {label}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <label class:picked=move || !pick.with(String::is_empty)>
            <span>{label}</span>
            <select data-testid=testid on:change=move |event| choose.run(event_target_value(&event))>
                <option value="" prop:selected=move || pick.with(String::is_empty)>
                    "Any"
                </option>
                {choices}
            </select>
        </label>
    }
}

/// What a list is sorted by, from pairs of the value and the label.
#[component]
pub(super) fn SortBox(
    testid: &'static str,
    sorts: Memo<Vec<(&'static str, &'static str)>>,
    /// The value of the sort in use.
    current: Memo<&'static str>,
    choose: Callback<String>,
) -> impl IntoView {
    let choices = move || {
        sorts
            .get()
            .into_iter()
            .map(|(value, label)| {
                view! {
                    <option value=value prop:selected=move || current.get() == value>
                        {label}
                    </option>
                }
            })
            .collect_view()
    };
    view! {
        <label>
            <span>"Sort by"</span>
            <select data-testid=testid on:change=move |event| choose.run(event_target_value(&event))>
                {choices}
            </select>
        </label>
    }
}
