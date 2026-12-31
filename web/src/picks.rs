//! The filters above a long list, whatever is in it.
//!
//! What can be filtered by is a type of the list, here `F`. A list says which
//! values a row has for each filter; the rest is the same everywhere.

use std::collections::{BTreeMap, BTreeSet};

/// One value of a filter: its place among the others, and its text.
pub type Choice = (u32, String);

/// What is picked in the filters of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picks<F: Ord>(BTreeMap<F, String>);

impl<F: Ord> Default for Picks<F> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<F: Copy + Ord> Picks<F> {
    /// What is picked in a filter; empty for anything.
    #[must_use]
    pub fn get(&self, facet: F) -> &str {
        self.0.get(&facet).map_or("", String::as_str)
    }

    /// Picks a choice of a filter; an empty text takes it away.
    pub fn set(&mut self, facet: F, text: &str) {
        if text.is_empty() {
            self.0.remove(&facet);
        } else {
            self.0.insert(facet, text.to_owned());
        }
    }

    /// Whether no filter is in use.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes every filter away.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Whether a row with these values fits the filters, not counting that for
    /// `except`.
    pub fn fits(&self, except: Option<F>, values: impl Fn(F) -> Vec<Choice>) -> bool {
        self.0
            .iter()
            .filter(|(facet, _)| Some(**facet) != except)
            .all(|(facet, text)| values(*facet).iter().any(|(_, value)| value == text))
    }

    /// Those of `facets` that tell the rows apart, and those in use.
    pub fn useful<R>(
        &self,
        facets: &[F],
        rows: &[R],
        values: impl Fn(&R, F) -> Vec<Choice>,
    ) -> Vec<F> {
        let tells_apart = |facet: F| {
            let mut found: BTreeSet<Vec<Choice>> = BTreeSet::new();
            rows.iter().any(|row| {
                found.insert(values(row, facet));
                found.len() > 1
            })
        };
        let facets = facets.iter().copied();
        facets
            .filter(|facet| self.0.contains_key(facet) || tells_apart(*facet))
            .collect()
    }

    /// What a filter offers and how many of `rows` each choice leaves, given
    /// the other filters.
    pub fn options<'a, R: 'a>(
        &self,
        facet: F,
        rows: impl Iterator<Item = &'a R>,
        values: impl Fn(&R, F) -> Vec<Choice>,
    ) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<Choice, usize> = BTreeMap::new();
        for row in rows.filter(|row| self.fits(Some(facet), |facet| values(row, facet))) {
            for value in values(row, facet) {
                *counts.entry(value).or_default() += 1;
            }
        }
        let mut options: Vec<_> = counts
            .into_iter()
            .map(|((_, text), count)| (text, count))
            .collect();
        if let Some(pick) = self.0.get(&facet)
            && options.iter().all(|(text, _)| text != pick)
        {
            options.push((pick.clone(), 0));
        }
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row is its colour and its size.
    type Row = (&'static str, u32);

    const ROWS: [Row; 3] = [("red", 2), ("blue", 1), ("red", 10)];

    fn values(row: &Row, facet: char) -> Vec<Choice> {
        match facet {
            'c' => vec![(0, row.0.to_owned())],
            's' => vec![(row.1, row.1.to_string())],
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_filter_counts_what_the_others_leave() {
        let mut picks = Picks::default();
        let sizes = |picks: &Picks<char>| picks.options('s', ROWS.iter(), values);
        let all = [("1", 1), ("2", 1), ("10", 1)].map(|(text, count)| (text.to_owned(), count));
        assert_eq!(sizes(&picks), all);

        picks.set('c', "red");
        assert_eq!(sizes(&picks), all[1..]);
        assert!(picks.fits(None, |facet| values(&ROWS[0], facet)));
        assert!(!picks.fits(None, |facet| values(&ROWS[1], facet)));

        picks.set('s', "1");
        assert_eq!(sizes(&picks).last(), Some(&("1".to_owned(), 0)));
        picks.set('s', "");
        assert_eq!((picks.get('c'), picks.get('s')), ("red", ""));
        picks.clear();
        assert!(picks.is_empty());
    }

    #[test]
    fn only_filters_that_tell_rows_apart_show() {
        let mut picks = Picks::default();
        assert_eq!(picks.useful(&['c', 's', 'x'], &ROWS, values), ['c', 's']);
        assert!(picks.useful(&['c', 's'], &ROWS[..1], values).is_empty());
        picks.set('x', "gone");
        assert_eq!(picks.useful(&['x'], &ROWS, values), ['x']);
    }
}
