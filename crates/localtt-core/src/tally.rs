//! Counts that belong to a creature for a while, such as its days without food
//! or the hours it has travelled.
//!
//! Each is an ordinary status whose name ends with the count, so everyone sees
//! it, the DM can end it or write one by hand, and the document needs no field.

use crate::types::Status;

/// The hours that can be travelled in a day before it gets hard.
const EASY_HOURS: u32 = 8;

/// What is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tally {
    /// Days without food, such as `Without food: 2 days`.
    WithoutFood,
    /// Hours travelled since the last long rest, such as `Travelled: 6 hours`.
    Travelled,
}

impl Tally {
    /// What the name of the status starts with.
    const fn label(self) -> &'static str {
        match self {
            Self::WithoutFood => "Without food: ",
            Self::Travelled => "Travelled: ",
        }
    }

    /// The name of the status for `count`.
    ///
    /// # Examples
    ///
    /// ```
    /// use localtt_core::tally::Tally;
    ///
    /// assert_eq!(Tally::WithoutFood.name(1), "Without food: 1 day");
    /// assert_eq!(Tally::WithoutFood.name(2), "Without food: 2 days");
    /// ```
    #[must_use]
    #[inline]
    pub fn name(self, count: u32) -> String {
        let unit = match self {
            Self::WithoutFood => "day",
            Self::Travelled => "hour",
        };
        let plural = if count == 1 { "" } else { "s" };
        format!("{}{count} {unit}{plural}", self.label())
    }

    /// The count that `status` keeps; `None` when it is about something else.
    #[must_use]
    #[inline]
    pub fn read(self, status: &Status) -> Option<u32> {
        let count = status.name.strip_prefix(self.label())?;
        count.split_whitespace().next()?.parse().ok()
    }

    /// The count among the statuses of a creature, zero without one.
    #[must_use]
    #[inline]
    pub fn of(self, statuses: &[Status]) -> u32 {
        let mut counts = statuses.iter().filter_map(|status| self.read(status));
        counts.next().unwrap_or_default()
    }

    /// How many of the next `hours` are past the eighth of the day, for
    /// someone who has `travelled` already. Each takes a save.
    ///
    /// # Examples
    ///
    /// ```
    /// use localtt_core::tally::Tally;
    ///
    /// assert_eq!(Tally::forced_hours(0, 10), 2);
    /// assert_eq!(Tally::forced_hours(6, 4), 2);
    /// assert_eq!(Tally::forced_hours(9, 4), 4);
    /// ```
    #[must_use]
    #[inline]
    pub fn forced_hours(travelled: u32, hours: u32) -> u32 {
        let past = travelled.saturating_add(hours).saturating_sub(EASY_HOURS);
        past.min(hours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CampaignTime, StatusDuration, StatusId, StatusKind};

    fn status(name: &str) -> Status {
        Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: name.to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        }
    }

    #[test]
    fn a_count_is_read_from_its_own_name() {
        for tally in [Tally::WithoutFood, Tally::Travelled] {
            for count in [0, 1, 2, 40] {
                let name = tally.name(count);
                assert_eq!(tally.read(&status(&name)), Some(count), "{name}");
            }
        }
    }

    #[test]
    fn other_names_count_nothing() {
        for name in [
            "Prone",
            "Travelled: 2 hours",
            "Without food",
            "Without food: many",
            "",
        ] {
            assert_eq!(Tally::WithoutFood.read(&status(name)), None, "{name}");
        }
    }

    #[test]
    fn eight_hours_are_easy() {
        for (travelled, hours, forced) in [(0, 8, 0), (8, 1, 1), (3, 5, 0), (0, 24, 16)] {
            assert_eq!(Tally::forced_hours(travelled, hours), forced);
        }
        assert_eq!(Tally::forced_hours(u32::MAX, 3), 3);
    }

    #[test]
    fn the_count_is_found_among_other_statuses() {
        let statuses = [status("Prone"), status("Without food: 3 days")];

        assert_eq!(Tally::WithoutFood.of(&statuses), 3);
        assert_eq!(Tally::WithoutFood.of(&statuses[..1]), 0);
    }
}
