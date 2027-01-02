//! The engine's error and warning vocabulary (see `docs/engine.md` section 2).
//!
//! [`EngineError`] is the failure type of a command or of the executor;
//! [`Warning`] is a non-blocking rule outcome that never fails a command
//! (RFC-0001 2.2).

use localtt_core::{
    dice::DiceError,
    types::{
        EffectId,
        EffectTargetId,
        EntityId,
        FeatureEntryId,
        InventoryEntryId,
        PlayerId,
        ResourceId,
        SpellEntryId,
        SpellcastingBlockId,
        StatusId,
    },
};
use thiserror::Error;

use crate::{content::ContentFault, ports::store::StoreFault};

/// Failure of a command or of the executor.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EngineError {
    /// The actor may not read/write the target entity or perform the command.
    /// No U3 producer: commands carry no actor yet (U6).
    #[error("player {actor} may not perform the command on {entity:?}")]
    Unauthorized {
        /// The player attempting the command.
        actor: PlayerId,
        /// The target entity, when the command addressed one.
        entity: Option<EntityId>,
    },
    /// No such entity, or no such element inside the entity.
    #[error("no entity {entity} or element {element:?}")]
    NotFound {
        /// The entity the command addressed.
        entity: EntityId,
        /// The missing element, when the command addressed one.
        element: Option<ElementRef>,
    },
    /// A create named an entity id that already exists (server: 409).
    #[error("entity {entity} already exists")]
    AlreadyExists {
        /// The colliding entity id.
        entity: EntityId,
    },
    /// A roster command named a player seat that does not exist.
    #[error("player {player} is not on the roster")]
    PlayerNotFound {
        /// The missing seat.
        player: PlayerId,
    },
    /// A roster command tried to create a seat that already exists.
    #[error("player {player} already exists")]
    PlayerExists {
        /// The colliding seat.
        player: PlayerId,
    },
    /// A roster command addressed a seat whose token is managed elsewhere.
    #[error("player {player} is a protected seat")]
    PlayerProtected {
        /// The protected seat.
        player: PlayerId,
    },
    /// A token hash is already assigned to another seat.
    #[error("the token hash is already assigned to player {player}")]
    PlayerTokenInUse {
        /// The seat that already owns the hash.
        player: PlayerId,
    },
    /// No such effect waits, or it has no such target. A step that was settled is
    /// gone, so settling it again ends here (server: 404).
    #[error("no effect {effect} or target {target:?}")]
    EffectNotFound {
        /// The effect the command addressed.
        effect: EffectId,
        /// The missing target, when the command addressed one.
        target: Option<EffectTargetId>,
    },
    /// Optimistic concurrency mismatch (server: 409).
    #[error("entity {entity} is at revision {actual}, not {expected}")]
    Conflict {
        /// The entity whose revision did not match.
        entity: EntityId,
        /// The revision the client expected.
        expected: u64,
        /// The revision the entity actually has.
        actual: u64,
    },
    /// Request-level invalid input (server: 400).
    #[error("malformed command: {reason}")]
    Malformed {
        /// What made the command invalid.
        reason: String,
    },
    /// A dice expression exceeded configured caps (U5); declared for the
    /// taxonomy, no U3 producer.
    #[error("{what} exceeds the limit of {limit}")]
    TooLarge {
        /// The capped quantity, e.g. `"dice count"`.
        what: &'static str,
        /// The configured cap.
        limit: u32,
    },
    /// Persistence failure, transparent.
    #[error(transparent)]
    Store(#[from] StoreFault),
    /// The command environment could not provide a service it promises.
    #[error("the command environment is unavailable: {reason}")]
    Environment {
        /// Diagnostic detail.
        reason: String,
    },
    /// A content source failed while a command resolved references.
    #[error(transparent)]
    Content(ContentFault),
}

impl From<DiceError> for EngineError {
    #[inline]
    fn from(error: DiceError) -> Self {
        match error {
            DiceError::Malformed { reason } => Self::Malformed { reason },
            DiceError::TooLarge { what, limit } => Self::TooLarge { what, limit },
            _ => Self::Malformed {
                reason: error.to_string(),
            },
        }
    }
}

/// A non-blocking rule outcome (RFC-0001 2.2).
///
/// `message` is a short human-readable sentence (U7 may render it); `code` is
/// the machine-readable key clients switch on. The exact sentence is not
/// contractual. Warnings never block and never fail a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The machine-readable warning kind.
    pub code: WarningCode,
    /// A short human-readable sentence.
    pub message: String,
    /// The affected entity, when the warning is entity-scoped.
    pub entity: Option<EntityId>,
    /// The affected element, when the warning is element-scoped.
    pub element: Option<ElementRef>,
}

/// Machine-readable warning kinds; a closed set with additive additions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WarningCode {
    /// A spend left the resource below zero.
    ResourceOverspent,
    /// Damage was more than the hit points that were left.
    NegativeHp,
    /// A concentration status was added while one was already active.
    MultipleConcentration,
    /// A clock move crossed at least one dawn instant backwards.
    DawnRewind,
    /// A formula was unevaluable where it had to be evaluated: U3 skips a
    /// refill or leaves a restore unclamped; U4 degrades a resource maximum
    /// to `None` or contributes nothing for a modifier operand (OQ-2).
    FormulaUnevaluated,
    /// A dice leaf was flattened to its flat part (0) in a static context.
    DiceInStaticContext,
    /// A content reference did not resolve to a usable entry.
    UnresolvedReference,
    /// More than one applicable body armor, or more than one shield.
    OverArmored,
    /// More than three attuned inventory entries.
    OverAttunement,
    /// An equipped armor's strength requirement is unmet.
    StrengthRequirement,
    /// Armor or a shield is worn that the sheet has no proficiency for.
    ArmorProficiency,
    /// An equipped item needs attunement and has none.
    NotAttuned,
    /// An inventory entry with non-positive quantity was skipped.
    ZeroQuantity,
    /// A modifier contributed nothing: its `Condition::Custom` is not modeled,
    /// or its source cannot change that stat.
    UnmodeledCondition,
    /// The rules let the creature die, such as by the sixth level of
    /// exhaustion; nothing on the sheet changes by itself.
    Deadly,
    /// A status was put on a creature that is immune to it.
    Immune,
    /// A class level named a class the static tables do not model.
    UnmodeledClass,
    /// A cast asked for concentration on a resolved spell that does not
    /// concentrate.
    ConcentrationUnsupported,
    /// A spell was cast without a material component it needs.
    MissingMaterial,
    /// A spell was cast in spite of something that prevents it.
    CastHindered,
    /// Somebody acted without an action, a bonus action or a reaction left.
    TurnOverspent,
}

/// One element inside an entity document, for scoped errors and warnings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElementRef {
    /// A status inside the entity's `statuses`.
    Status(StatusId),
    /// A resource inside the entity's `resources`.
    Resource(ResourceId),
    /// One inventory entry.
    Item(InventoryEntryId),
    /// One feature entry.
    Feature(FeatureEntryId),
    /// One spell entry (U5's unresolved cast warnings).
    Spell(SpellEntryId),
    /// One spellcasting block inside the entity's `spellcasting`.
    SpellcastingBlock(SpellcastingBlockId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_refusals_map_onto_the_same_engine_variants() {
        let malformed = EngineError::from(DiceError::Malformed {
            reason: "bad".to_owned(),
        });
        let too_large = EngineError::from(DiceError::TooLarge {
            what: "dice count",
            limit: 100,
        });

        assert!(matches!(malformed, EngineError::Malformed { reason } if reason == "bad"));
        assert!(matches!(
            too_large,
            EngineError::TooLarge {
                what: "dice count",
                limit: 100
            }
        ));
    }
}
