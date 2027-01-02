//! What a turn in a battle is made of, and how much of it is used.

use serde::{Deserialize, Serialize};

/// Something that one can do only so often before the next turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnPart {
    /// One of the attacks of an Attack action.
    Attack,
    /// An action.
    Action,
    /// A bonus action.
    BonusAction,
    /// A reaction, which also counts in the turns of others.
    Reaction,
}

impl TurnPart {
    /// Every part, in the order in which people read them.
    pub const EVERY: [Self; 4] = [
        Self::Attack,
        Self::Action,
        Self::BonusAction,
        Self::Reaction,
    ];

    /// The word for one of it, such as `bonus action`.
    #[must_use]
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Attack => "attack",
            Self::Action => "action",
            Self::BonusAction => "bonus action",
            Self::Reaction => "reaction",
        }
    }
}

/// How many of something are used. One that nobody wrote down is `0` of `1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    /// Those that are gone.
    pub used: u8,
    /// Those there are until the next turn, with what came on top.
    pub of: u8,
}

impl Tally {
    /// Nothing used of `of`.
    #[must_use]
    #[inline]
    pub const fn fresh(of: u8) -> Self {
        Self { used: 0, of }
    }

    /// Those that are left.
    #[must_use]
    #[inline]
    pub const fn left(self) -> u8 {
        self.of.saturating_sub(self.used)
    }

    /// Uses one and returns whether there was one.
    #[inline]
    pub const fn take(&mut self) -> bool {
        let had = self.left() > 0;
        if had {
            self.used += 1;
        }
        had
    }
}

impl Default for Tally {
    #[inline]
    fn default() -> Self {
        Self::fresh(1)
    }
}

/// What somebody in a battle did since their turn began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TurnUse {
    /// The attacks of the Attack action that is under way. `0` used means that
    /// none is; the next attack then takes an action.
    pub attacks: Tally,
    /// Actions.
    pub actions: Tally,
    /// Bonus actions.
    pub bonus_actions: Tally,
    /// Reactions.
    pub reactions: Tally,
}

impl TurnUse {
    /// The tally of one part.
    #[must_use]
    #[inline]
    pub const fn of(&self, part: TurnPart) -> Tally {
        match part {
            TurnPart::Attack => self.attacks,
            TurnPart::Action => self.actions,
            TurnPart::BonusAction => self.bonus_actions,
            TurnPart::Reaction => self.reactions,
        }
    }

    /// The tally of one part, to change it.
    #[inline]
    pub const fn of_mut(&mut self, part: TurnPart) -> &mut Tally {
        match part {
            TurnPart::Attack => &mut self.attacks,
            TurnPart::Action => &mut self.actions,
            TurnPart::BonusAction => &mut self.bonus_actions,
            TurnPart::Reaction => &mut self.reactions,
        }
    }

    /// Uses one of `part` and returns whether there was one.
    ///
    /// The first attack takes an action, and so does the one after the last of
    /// that action.
    ///
    /// ```
    /// use localtt_core::types::{Tally, TurnPart, TurnUse};
    ///
    /// let mut fighter = TurnUse {
    ///     attacks: Tally::fresh(2),
    ///     ..TurnUse::default()
    /// };
    /// assert!(fighter.take(TurnPart::Attack));
    /// assert_eq!(fighter.actions.left(), 0);
    /// assert!(fighter.take(TurnPart::Attack), "the second of the same action");
    /// assert!(!fighter.take(TurnPart::Attack));
    ///
    /// fighter.actions.of += 1;
    /// assert!(fighter.take(TurnPart::Attack), "an action came on top");
    /// ```
    #[inline]
    pub const fn take(&mut self, part: TurnPart) -> bool {
        if !matches!(part, TurnPart::Attack) {
            return self.of_mut(part).take();
        }
        if self.attacks.used > 0 && self.attacks.take() {
            return true;
        }
        let had = self.actions.take();
        if had {
            self.attacks.used = 1;
        }
        had
    }

    /// The same number of everything with nothing used.
    #[must_use]
    #[inline]
    pub const fn renewed(&self) -> Self {
        Self {
            attacks: Tally::fresh(self.attacks.of),
            actions: Tally::fresh(self.actions.of),
            bonus_actions: Tally::fresh(self.bonus_actions.of),
            reactions: Tally::fresh(self.reactions.of),
        }
    }

    /// Whether it is what somebody has that nobody wrote anything down for.
    #[must_use]
    #[inline]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
