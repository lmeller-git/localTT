//! The domain data model: serialized documents plus their validation. See
//! `DESIGN.md` in the crate root.
//!
//! The module tree follows the section order of `DESIGN.md` section 3. Every
//! public item is re-exported here, so the public path is always
//! `localtt_core::types::Name`; the submodules themselves are private.

mod acl;
mod campaign;
mod chat;
mod defences;
mod dice;
mod effects;
mod entity;
mod error;
mod features;
mod feed;
mod groups;
mod ids;
mod items;
mod modifiers;
mod packs;
mod refs;
mod resources;
mod spells;
mod statblock;
mod stats;
mod time;
mod turn;
mod version;

pub use self::{
    acl::{AclEntry, AclLevel, FieldMask, ViewField},
    campaign::{
        Campaign,
        CampaignSettings,
        Clock,
        Initiative,
        InitiativeEntry,
        Player,
        Role,
        TokenHash,
    },
    chat::{ChatMessage, Recipients, Speaker},
    defences::{AttackQuality, Defence, DefenceKind, Defences, damage_taken},
    dice::{DiceExpr, DiceResult, DieResult, Keep, Roll, RollContext, RollKind, TermResult},
    effects::{
        AmountKind,
        D20Result,
        Effect,
        EffectAmount,
        EffectCheck,
        EffectStep,
        EffectTarget,
        PendingEffect,
        RolledAmount,
    },
    entity::{
        AnyEntity,
        AttachedFile,
        Body,
        BodyKind,
        Entity,
        EntityBuilder,
        EntityHeader,
        EntityKind,
        HandoutBody,
        HandoutContent,
        HandoutEntity,
        NoteBody,
        NoteEntity,
        StatblockEntity,
    },
    error::{
        AbilityError,
        ChallengeRatingError,
        EntityError,
        NamespaceError,
        RefIdError,
        RulesetIdError,
        StatKeyError,
        TokenHashError,
    },
    features::{AttackEntry, FeatureCategory, FeatureEntry, SpellEntry, SpellcastingBlock},
    feed::{Audience, FeedEntry, FeedPayload},
    groups::{PausedGroup, PlayGroup, Split},
    ids::{
        AttackEntryId,
        CampaignId,
        ChatMessageId,
        ClassLevelId,
        EffectId,
        EffectTargetId,
        EntityId,
        FeatureEntryId,
        FeedEntryId,
        FileId,
        GroupId,
        Id,
        InventoryEntryId,
        PlayerId,
        ResourceId,
        RollId,
        SpellEntryId,
        SpellcastingBlockId,
        StatusId,
        Uuid,
    },
    items::{
        ArmorProperties,
        DamageType,
        InlineItem,
        InventoryEntry,
        InventoryItem,
        ItemKind,
        ItemLook,
        ItemProperties,
        ItemState,
        Rarity,
        ShieldProperties,
        WeaponCategory,
        WeaponProperties,
        WeaponTag,
    },
    modifiers::{Condition, Formula, FormulaExpr, Modifier, ModifierOp},
    packs::{PackAbout, PackKind, PackOrigin, PublicationDate, PublicationDateError, RulesEdition},
    refs::{ContentRef, Ext, Json, Namespace, RefId, RefOrText, RulesetId},
    resources::{
        Recharge,
        Resource,
        ResourceKind,
        RestKind,
        Status,
        StatusDuration,
        StatusKind,
        StatusSource,
    },
    spells::{AreaShape, SpellArea},
    statblock::{
        Abilities,
        Biography,
        ChallengeRating,
        ClassLevel,
        Coins,
        DeathSaves,
        Health,
        Hp,
        Identity,
        LifeState,
        OverrideValue,
        Proficiencies,
        Profile,
        Size,
        SkillProficiency,
        Speed,
        StatblockBody,
    },
    stats::{
        Ability,
        AttackKind,
        CasterProgression,
        CustomStatKey,
        KnownStat,
        Skill,
        StatGroup,
        StatKey,
    },
    time::{CampaignTime, DAYS_PER_WEEK, SECONDS_PER_DAY, SECONDS_PER_ROUND, TimeOfDay, UnixTime},
    turn::{Tally, TurnPart, TurnUse},
    version::SchemaVersion,
};

#[cfg(test)]
mod tests;
