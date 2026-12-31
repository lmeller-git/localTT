//! What a pack of rules is, for a list with many of them.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What is known about a pack beside its title and licence.
///
/// Everything can be missing: many files do not say it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct PackAbout {
    /// What sort of book it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<PackKind>,
    /// The edition of the rules it was written for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<RulesEdition>,
    /// When it came out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<PublicationDate>,
    /// Who made it, a publisher or authors; empty when nobody is named.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
}

/// What sort of book a pack is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackKind {
    /// Rules to play by, such as the free ones.
    Core,
    /// More of everything for these rules.
    Supplement,
    /// A world to play in.
    Setting,
    /// An adventure.
    Adventure,
    /// Written at somebody's table.
    Homebrew,
}

/// An edition of the fifth-edition rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RulesEdition {
    /// The rules of 2014.
    #[serde(rename = "2014")]
    Of2014,
    /// The rules of 2024.
    #[serde(rename = "2024")]
    Of2024,
}

/// How a pack came to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackOrigin {
    /// Built from the source of an open book.
    Built,
    /// Converted from files that somebody has.
    Converted,
    /// Written by hand.
    ByHand,
}

/// A year, a month or a day, such as `2016`, `2016-03` or `2016-03-15`.
///
/// An earlier date is the smaller one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PublicationDate(String);

/// A text that is no [`PublicationDate`].
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{0:?} is no date; write a year, 2016-03 or 2016-03-15")]
pub struct PublicationDateError(String);

impl PublicationDate {
    /// Reads a date.
    ///
    /// # Errors
    ///
    /// Returns [`PublicationDateError`] for anything but four digits for the
    /// year, and two each for the month and the day after a dash.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, PublicationDateError> {
        let invalid = || PublicationDateError(text.to_owned());
        let number = |part: &str, digits: usize| {
            let is_number = part.len() == digits && part.bytes().all(|byte| byte.is_ascii_digit());
            part.parse::<u16>().ok().filter(|_| is_number)
        };
        let mut parts = text.split('-');
        let year = parts.next().and_then(|year| number(year, 4));
        let month = parts.next().map(|month| number(month, 2));
        let day = parts.next().map(|day| number(day, 2));
        let is_month =
            month.is_none_or(|month| month.is_some_and(|month| (1..=12).contains(&month)));
        let is_day = day.is_none_or(|day| day.is_some_and(|day| (1..=31).contains(&day)));
        if year.is_none() || !is_month || !is_day || parts.next().is_some() {
            return Err(invalid());
        }
        Ok(Self(text.to_owned()))
    }

    /// The date as it is written.
    #[must_use]
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The year.
    #[must_use]
    #[inline]
    pub fn year(&self) -> &str {
        self.0.split('-').next().unwrap_or_default()
    }
}

impl TryFrom<String> for PublicationDate {
    type Error = PublicationDateError;

    #[inline]
    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<PublicationDate> for String {
    #[inline]
    fn from(date: PublicationDate) -> Self {
        date.0
    }
}

impl fmt::Display for PublicationDate {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_is_as_exact_as_somebody_knows_it() {
        for (text, year) in [
            ("2016", "2016"),
            ("2016-03", "2016"),
            ("2024-09-17", "2024"),
        ] {
            let date = PublicationDate::parse(text).expect("a date");
            assert_eq!((date.as_str(), date.year()), (text, year));
            assert_eq!(date.to_string(), text);
        }
        for text in [
            "",
            "16",
            "2016-3",
            "2016-13",
            "2016-00",
            "2016-03-32",
            "2016-03-15-1",
            "+201",
            "May 2016",
        ] {
            assert!(PublicationDate::parse(text).is_err(), "{text}");
        }
        let date = |text| PublicationDate::parse(text).expect("a date");
        assert!(date("2016") < date("2016-03") && date("2016-03-15") < date("2017"));
    }

    #[test]
    fn what_is_not_known_is_not_written() {
        let nothing = serde_json::to_string(&PackAbout::default()).expect("it is written");
        assert_eq!(nothing, "{}");
        let text = r#"{"kind":"adventure","edition":"2014","published":"2016-03-15","by":"Ann"}"#;
        let about: PackAbout = serde_json::from_str(text).expect("it is read");
        assert_eq!(about.kind, Some(PackKind::Adventure));
        assert_eq!(about.edition, Some(RulesEdition::Of2014));
        assert_eq!(serde_json::to_string(&about).expect("it is written"), text);
        assert!(serde_json::from_str::<PackAbout>(r#"{"published":"soon"}"#).is_err());
    }
}
