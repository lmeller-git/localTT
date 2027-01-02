//! The document schema version.

use std::hash::Hash;

use serde::{Deserialize, Serialize};

/// Document schema version, `major.minor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SchemaVersion {
    /// Breaking-change counter.
    pub major: u16,
    /// Additive-change counter.
    pub minor: u16,
}

impl SchemaVersion {
    /// The version this build writes.
    ///
    /// `1.1` adds the campaign's initiative queue. `1.2` adds the optional
    /// spell-entry level snapshot. `1.3` adds the remaining boxes of the printed
    /// sheet: experience, armor and weapon proficiencies, and the biography. `1.4` adds
    /// the hidden flag of an initiative entry. `1.5` adds a class line's own hit die and
    /// slot progression. `1.6` adds conditions made of others: all, any and not. `1.7` adds
    /// unidentified inventory entries. `1.8` adds item handouts with a link, and a weapon's
    /// own bonus. `1.9` adds the files attached to an entity. `1.10` adds
    /// whether a weapon is simple or martial. `1.11` adds the document an entity was
    /// copied from. `1.12` adds items wielded with both hands. `1.13` adds
    /// how much ammunition was shot. `1.14` adds the groups of a split party. `1.15`
    /// adds the party chest.
    /// `1.16` adds the effects that wait for rolls or for the DM. `1.17` adds
    /// resistances, vulnerabilities and immunities, and whether an effect is magical,
    /// silvered or adamantine. `1.18` adds steps of an effect that exhaust.
    /// `1.19` adds the portrait of a sheet. `1.20` adds the chat.
    /// `1.21` adds the mark of a seat that an agent plays. `1.22` adds what somebody
    /// in a battle used of their turn, and the stats that say how much there is.
    /// `1.23` adds the choice that effects go on by themselves.
    pub const CURRENT: Self = Self {
        major: 1,
        minor: 23,
    };

    /// True when this build may load `file`: same or older major.
    #[must_use]
    #[inline]
    pub const fn accepts(self, file: Self) -> bool {
        file.major <= self.major
    }
}
