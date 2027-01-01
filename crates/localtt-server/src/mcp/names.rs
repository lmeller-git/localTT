//! Names instead of ids, because models copy ids badly.

use std::{collections::BTreeSet, fmt::Display};

use super::Mistake;

/// The people or things that a seat sees, and how to tell them apart.
pub(super) struct Names<I> {
    known: Vec<(I, Option<String>)>,
    /// The names, in lower case, that more than one has.
    shared: BTreeSet<String>,
}

impl<I: Copy + PartialEq + Display> Names<I> {
    /// Collects names. Something without a visible name has only its id.
    pub(super) fn new(known: impl IntoIterator<Item = (I, Option<String>)>) -> Self {
        let known: Vec<_> = known.into_iter().collect();
        let mut seen = BTreeSet::new();
        let names = known.iter().filter_map(|(_, name)| name.as_deref());
        let shared = names
            .map(str::to_lowercase)
            .filter(|name| !seen.insert(name.clone()))
            .collect();
        Self { known, shared }
    }

    /// The id, where the name alone does not tell which one it is.
    pub(super) fn id_if_needed(&self, id: I, name: Option<&str>) -> Option<String> {
        let clear = name.is_some_and(|name| !self.shared.contains(&name.to_lowercase()));
        (!clear).then(|| id.to_string())
    }

    /// What to call the one with `id`, so that [`Self::find`] finds it again.
    /// `None` if nobody here has it.
    pub(super) fn of(&self, id: I) -> Option<String> {
        let (_, name) = self.known.iter().find(|(known, _)| *known == id)?;
        let needed = self.id_if_needed(id, name.as_deref());
        Some(match (name, needed) {
            (Some(name), None) => name.clone(),
            (Some(name), Some(id)) => format!("{name} ({id})"),
            (None, _) => id.to_string(),
        })
    }

    /// Finds the one that `said` means: by its id, or by its name unless
    /// another one has the same.
    ///
    /// # Errors
    ///
    /// Tells which ones there are, or which ones `said` fits.
    pub(super) fn find(&self, said: &str) -> Result<I, Mistake> {
        let said = said.trim();
        let by = |fits: &dyn Fn(I, &str) -> bool| {
            let known = self.known.iter();
            let found = known.filter(|(id, name)| fits(*id, name.as_deref().unwrap_or_default()));
            // One thing can have two names.
            let mut ids = Vec::new();
            for (id, _) in found {
                if !ids.contains(id) {
                    ids.push(*id);
                }
            }
            ids
        };
        let exact = by(&|id, _| id.to_string() == said || self.of(id).as_deref() == Some(said));
        if let [only] = exact[..] {
            return Ok(only);
        }
        let named = by(&|_, name| !said.is_empty() && name.to_lowercase() == said.to_lowercase());
        match named[..] {
            [only] => Ok(only),
            [] => Err(Mistake(format!(
                "Nothing here is called {said:?}. There is: {}.",
                self.list(self.known.iter().map(|(id, _)| *id))
            ))),
            _ => Err(Mistake(format!(
                "{said:?} could be: {}. Use the id of the one you mean.",
                self.list(named.into_iter())
            ))),
        }
    }

    fn list(&self, ids: impl Iterator<Item = I>) -> String {
        let names: Vec<_> = ids.filter_map(|id| self.of(id)).collect();
        if names.is_empty() {
            "nothing".to_owned()
        } else {
            names.join(", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(known: &[(u8, Option<&str>)]) -> Names<u8> {
        let known = known.iter().copied();
        Names::new(known.map(|(id, name)| (id, name.map(str::to_owned))))
    }

    #[test]
    fn a_name_is_enough_unless_two_share_it() {
        let names = names(&[
            (1, Some("Alex")),
            (2, Some("Bea")),
            (3, Some("alex")),
            (4, None),
        ]);

        assert_eq!(names.of(2).as_deref(), Some("Bea"));
        assert_eq!(names.of(1).as_deref(), Some("Alex (1)"));
        assert_eq!(names.of(4).as_deref(), Some("4"));
        assert_eq!(names.of(9), None);
        assert_eq!(names.id_if_needed(2, Some("Bea")), None);
        assert_eq!(names.id_if_needed(3, Some("alex")).as_deref(), Some("3"));
        assert_eq!(names.find(" bea "), Ok(2));
        for id in 1..=4 {
            let called = names.of(id).expect("it is known");
            assert_eq!(names.find(&called), Ok(id), "{called}");
            assert_eq!(names.find(&id.to_string()), Ok(id));
        }
    }

    #[test]
    fn a_name_that_fits_none_or_two_is_explained() {
        let names = names(&[
            (1, Some("Alex")),
            (2, Some("Bea")),
            (3, Some("Alex")),
            (4, None),
        ]);

        let Mistake(two) = names.find("Alex").expect_err("it could be either");
        assert!(
            two.contains("Alex (1), Alex (3)") && !two.contains("Bea"),
            "{two}"
        );
        for unknown in ["Axel", "", "7"] {
            let Mistake(none) = names.find(unknown).expect_err("nobody");
            assert!(none.contains("Alex (1), Bea, Alex (3), 4"), "{none}");
        }
        let Mistake(empty) = Names::<u8>::new([]).find("Bea").expect_err("nobody");
        assert!(empty.contains("There is: nothing"), "{empty}");
    }
}
