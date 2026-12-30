//! Bringing a character from a file together with the one in the campaign.

use std::collections::BTreeSet;

use localtt_core::types::{
    Ability,
    AttackEntryId,
    EntityId,
    FeatureEntryId,
    InventoryEntryId,
    ResourceId,
    SpellEntryId,
    SpellcastingBlockId,
    StatKey,
    StatblockEntity,
    UnixTime,
};
use serde::{Deserialize, Serialize};

/// The character in the campaign that an imported one can update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateOfferDto {
    /// The character in the campaign.
    pub entity: EntityId,
    /// When the file was written.
    pub exported_at: UnixTime,
    /// The last version that the campaign and the file both had, if it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Box<StatblockEntity>>,
}

/// A character from a file that updates the one in the campaign.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterUpdateDto {
    /// The character of the file.
    pub character: Box<StatblockEntity>,
    /// The last version that the campaign and the file both had. Without it
    /// every difference is a question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Box<StatblockEntity>>,
    /// What the player decided.
    #[serde(default)]
    pub choices: MergeChoicesDto,
}

/// An update that the player confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCharacterRequest {
    /// The update.
    pub update: CharacterUpdateDto,
    /// When the file was written, as the offer said.
    pub exported_at: UnixTime,
    /// The revision the player saw; the server refuses any other.
    pub expected_rev: u64,
}

/// What a player decided about an update.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeChoicesDto {
    /// Whether the file wins wherever it differs.
    #[serde(default)]
    pub everything: bool,
    /// The questions that go to the file. For all others the campaign's side
    /// stays.
    #[serde(default)]
    pub from_file: BTreeSet<PartDto>,
}

/// One thing on a sheet that is taken from one side.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartDto {
    /// Everything that belongs to the levels, when both sides changed them.
    Level,
    /// The name.
    Name,
    /// The race.
    Race,
    /// The background.
    Background,
    /// The alignment.
    Alignment,
    /// The experience points.
    Experience,
    /// One ability score.
    Ability(Ability),
    /// The classes with their levels.
    Classes,
    /// The hit point maximum.
    HitPointMaximum,
    /// The creature type.
    CreatureType,
    /// The size.
    Size,
    /// The senses.
    Senses,
    /// The resistances, vulnerabilities and immunities.
    Defences,
    /// The speeds.
    Speed,
    /// The saving throw proficiencies.
    Saves,
    /// The skill proficiencies.
    Skills,
    /// The armor, weapon and tool proficiencies, and the languages.
    Proficiencies,
    /// The purse.
    Coins,
    /// A number written over the calculated one.
    Override(StatKey),
    /// A tracker, without what is spent of it.
    Resource(ResourceId),
    /// The spells of one class or race.
    SpellBlock(SpellcastingBlockId),
    /// A spell.
    Spell(SpellEntryId),
    /// An item.
    Item(InventoryEntryId),
    /// A written attack.
    Attack(AttackEntryId),
    /// A feature.
    Feature(FeatureEntryId),
    /// The notes.
    Notes,
    /// The boxes about the person.
    Biography,
}

/// What an update changes, and what is to decide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergePlanDto {
    /// The revision of the campaign's character that this is about.
    pub rev: u64,
    /// The campaign's character, as an export shows it.
    pub ours: Box<StatblockEntity>,
    /// The character of the file. An entry that is on both sides has the same id
    /// in both.
    pub file: Box<StatblockEntity>,
    /// Taken from the file without a question.
    pub taken: BTreeSet<PartDto>,
    /// What the player picks a side for, decided or not.
    pub questions: BTreeSet<PartDto>,
    /// The parts that [`PartDto::Level`] decides about together.
    pub level: BTreeSet<PartDto>,
}
