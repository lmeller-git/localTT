//! Reference-content DTOs (`docs/architecture.md` section 6).
//!
//! The engine's content types are the adapter's snapshot vocabulary, not the
//! wire contract: the server maps them to these transport shapes, and the wire
//! spelling of kinds and payloads is pinned here independently of them.

use localtt_core::types::{
    Abilities,
    Ability,
    CasterProgression,
    ChallengeRating,
    DamageType,
    Defences,
    Ext,
    FeatureCategory,
    InlineItem,
    ItemKind,
    Namespace,
    Rarity,
    RefId,
    Size,
    Skill,
    SpellArea,
};
use serde::{Deserialize, Serialize};

/// The closed set of reference kinds, spelled as the `<kind>` segment of a
/// reference id.
///
/// Declaration order is the fixed priority order used when a caller ranks
/// unfiltered results; [`ContentKindDto::ALL`] exposes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKindDto {
    /// A spell.
    Spell,
    /// An item, magic or mundane.
    Item,
    /// A creature stat block.
    Monster,
    /// A condition.
    Condition,
    /// A class.
    Class,
    /// A subclass.
    Subclass,
    /// A race (including subraces).
    Race,
    /// A background.
    Background,
    /// A feat.
    Feat,
    /// A class, race, feat or creature feature.
    Feature,
    /// A rules section.
    Rule,
}

impl ContentKindDto {
    /// Every kind, in the fixed priority order used for unfiltered ranking.
    pub const ALL: [ContentKindDto; 11] = [
        ContentKindDto::Spell,
        ContentKindDto::Item,
        ContentKindDto::Monster,
        ContentKindDto::Condition,
        ContentKindDto::Class,
        ContentKindDto::Subclass,
        ContentKindDto::Race,
        ContentKindDto::Background,
        ContentKindDto::Feat,
        ContentKindDto::Feature,
        ContentKindDto::Rule,
    ];

    /// The `<kind>` segment spelling, e.g. `"spell"`.
    #[must_use]
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            ContentKindDto::Spell => "spell",
            ContentKindDto::Item => "item",
            ContentKindDto::Monster => "monster",
            ContentKindDto::Condition => "condition",
            ContentKindDto::Class => "class",
            ContentKindDto::Subclass => "subclass",
            ContentKindDto::Race => "race",
            ContentKindDto::Background => "background",
            ContentKindDto::Feat => "feat",
            ContentKindDto::Feature => "feature",
            ContentKindDto::Rule => "rule",
        }
    }
}

/// One reference hit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentSummaryDto {
    /// The reference id.
    pub id: RefId,
    /// The content kind.
    pub kind: ContentKindDto,
    /// Display name.
    pub name: String,
}

/// One entry in a list that can be filtered and sorted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntryDto {
    /// The reference id.
    pub id: RefId,
    /// The content kind.
    pub kind: ContentKindDto,
    /// Display name.
    pub name: String,
    /// What it can be filtered and sorted by.
    #[serde(default)]
    pub facts: EntryFactsDto,
}

/// What an entry can be filtered and sorted by; tagged `type`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EntryFactsDto {
    /// A spell.
    Spell(SpellTraitsDto),
    /// An item.
    Item(ItemTraitsDto),
    /// A creature.
    Monster(MonsterTraitsDto),
    /// A subclass.
    Subclass {
        /// The name of the class it belongs to.
        class: String,
    },
    /// A race that is a kind of another one.
    Subrace {
        /// The name of the other one.
        of: String,
    },
    /// Nothing but a name and a text.
    #[default]
    Plain,
}

/// What a spell can be filtered and sorted by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpellTraitsDto {
    /// Spell level; 0 for cantrips.
    pub level: u8,
    /// School of magic.
    pub school: String,
    /// The names of the classes that have it on their list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Whether it takes concentration.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub concentration: bool,
    /// Whether it can be cast as a ritual.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ritual: bool,
    /// How long casting takes, without the condition of a reaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub casting_time: Option<String>,
    /// Whether it deals damage.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub damage: bool,
    /// The types of the damage; empty when the text names none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damage_types: Vec<DamageType>,
    /// Whether it gives hit points back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub healing: bool,
    /// The saves against it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saves: Vec<Ability>,
    /// Whether it covers an area; `area` is absent when the source does not say
    /// how large that is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_area: bool,
    /// The area it covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<SpellArea>,
}

/// What an item can be filtered and sorted by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemTraitsDto {
    /// The kind of item.
    pub kind: ItemKind,
    /// What rules call it, such as `martial melee weapon`; can be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// How rare a magic item is. Several for one that comes in more than one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rarity: Vec<Rarity>,
    /// Whether it needs attunement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub attunement: bool,
}

/// What a creature can be filtered and sorted by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterTraitsDto {
    /// Challenge rating.
    pub challenge_rating: ChallengeRating,
    /// Its type, such as `humanoid`, when the source says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature_type: Option<String>,
    /// Its size, when the source says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
}

/// Source and licensing information for one loaded reference source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfoDto {
    /// Source namespace, e.g. `srd2014`.
    pub namespace: Namespace,
    /// Human-readable source document.
    pub source: String,
    /// Pinned source revision.
    pub source_revision: String,
    /// License identifier.
    pub license: String,
    /// Attribution text to surface in the UI.
    pub attribution: String,
    /// Canonical source URL, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// One full reference entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentEntryDto {
    /// The reference id.
    pub id: RefId,
    /// The content kind.
    pub kind: ContentKindDto,
    /// Display name.
    pub name: String,
    /// Markdown; frontends sanitize before rendering.
    pub description: String,
    /// Structured payload, typed per kind.
    pub data: ContentDataDto,
    /// What lists can filter and sort by.
    #[serde(default)]
    pub facts: EntryFactsDto,
    /// Source and licensing.
    pub provenance: SourceInfoDto,
    /// Conversion fidelity: true when the importer had to guess.
    pub needs_review: bool,
    /// Why the entry needs review.
    pub review_notes: Vec<String>,
    /// Unmapped source fields, verbatim.
    pub ext: Ext,
}

/// Structured payload, typed per kind; tagged `type` like the engine payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentDataDto {
    /// A spell.
    Spell(SpellDataDto),
    /// An item, reusing the core item shape including modifiers.
    Item(InlineItem),
    /// A creature stat block.
    Monster(MonsterDataDto),
    /// A class, race, feat or creature feature.
    Feature(FeatureDataDto),
    /// A class.
    Class(ClassDataDto),
    /// A subclass.
    Subclass(SubclassDataDto),
    /// Text-only content: conditions, rules, races, backgrounds, feats.
    Text,
}

/// The spell payload of a reference entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellDataDto {
    /// Spell level; 0 for cantrips.
    pub level: u8,
    /// Whether the spell requires concentration.
    pub concentration: bool,
    /// School of magic, e.g. `"Evocation"`.
    pub school: String,
    /// Whether the spell can be cast as a ritual.
    pub ritual: bool,
    /// The names of the classes that have it on their spell list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
}

/// One spell in the list of all spells.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellSummaryDto {
    /// The reference id.
    pub id: RefId,
    /// Display name.
    pub name: String,
    /// What the rules know about it.
    #[serde(flatten)]
    pub data: SpellDataDto,
}

/// The monster payload of a reference entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterDataDto {
    /// The six ability scores.
    pub abilities: Abilities,
    /// Challenge rating.
    pub challenge_rating: ChallengeRating,
    /// Armor class.
    pub armor_class: i32,
    /// Hit points.
    pub hit_points: i32,
    /// The attacks among its actions, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attacks: Vec<MonsterAttackDto>,
    /// Its resistances, vulnerabilities and immunities.
    #[serde(default, skip_serializing_if = "Defences::is_empty")]
    pub defences: Defences,
}

/// One attack of a monster, as an attack line on a sheet has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterAttackDto {
    /// What it is called.
    pub name: String,
    /// The bonus to hit.
    pub bonus: i32,
    /// The damage dice and types; empty for an attack without damage.
    pub damage: String,
}

/// The feature payload of a reference entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureDataDto {
    /// Feature category.
    pub category: FeatureCategory,
    /// The feature text, markdown.
    pub text: String,
}

/// The parts of a class the rules compute with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassDataDto {
    /// Sides of the class's hit die.
    pub hit_die: u8,
    /// The saving throws the class is proficient in.
    pub saves: Vec<Ability>,
    /// The skills the class lets a new character choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<SkillChoiceDto>,
    /// How the class casts spells, when it has spell slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spellcasting: Option<ClassSpellcastingDto>,
    /// What each level brings, in level order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<ClassFeatureDto>,
    /// What the player chooses on the way, besides skills, the subclass and
    /// ability scores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ClassChoiceDto>,
    /// Taking the class as a further one, when the source says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiclass: Option<MulticlassDto>,
}

/// The parts of a subclass the rules compute with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubclassDataDto {
    /// The name of the class it belongs to.
    pub class: String,
    /// What each class level brings, in level order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<ClassFeatureDto>,
    /// What the player chooses on the way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ClassChoiceDto>,
    /// Spells that are always prepared, in level order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<SubclassSpellsDto>,
    /// Names of spells that count as being on the list of the class.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_list: Vec<String>,
}

/// Something a class or subclass lets the player choose, such as a fighting
/// style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassChoiceDto {
    /// The feature it belongs to.
    pub feature: String,
    /// What is chosen.
    #[serde(default, skip_serializing_if = "ClassChoiceKindDto::is_option")]
    pub kind: ClassChoiceKindDto,
    /// How many there are in all, per class level, the first for level 1.
    pub counts: Vec<u8>,
    /// The options, when they are named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<ChoiceOptionDto>,
}

/// What a [`ClassChoiceDto`] is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassChoiceKindDto {
    /// Named options, which go to the features.
    #[default]
    Option,
    /// Skill proficiencies.
    Skill,
    /// Skills to double the proficiency bonus of.
    Expertise,
    /// Cantrips beyond those the class table counts.
    Cantrip,
    /// Spells beyond those the class table counts.
    Spell,
    /// How many of the spells may come from the list of another class.
    AnyClass,
}

impl ClassChoiceKindDto {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference to skip_serializing_if"
    )]
    fn is_option(&self) -> bool {
        *self == Self::Option
    }
}

/// One option of a [`ClassChoiceDto`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOptionDto {
    /// Its name.
    pub name: String,
    /// The lowest class level that can take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// What else it asks for, as the source says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
}

/// Spells a subclass has always prepared from a class level on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubclassSpellsDto {
    /// The class level.
    pub level: u8,
    /// The names of the spells.
    pub spells: Vec<String>,
    /// The chosen option that brings them; `None` when they come anyway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
}

/// What it takes to add a class to another one, and what it then gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MulticlassDto {
    /// The scores to have; all of them count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<ScoreRequirementDto>,
    /// Armor proficiencies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub armor: Vec<String>,
    /// Weapon proficiencies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<String>,
    /// Tool proficiencies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The skills to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<SkillChoiceDto>,
}

/// An ability score that has to be reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreRequirementDto {
    /// The abilities of which one has to reach it.
    pub any_of: Vec<Ability>,
    /// The lowest score that will do.
    pub minimum: u8,
}

/// A choice of skill proficiencies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillChoiceDto {
    /// How many to choose.
    pub choose: u8,
    /// The skills to choose from; empty for any skill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Skill>,
}

/// One thing a class level brings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassFeatureDto {
    /// The class level that brings it.
    pub level: u8,
    /// Its name.
    pub name: String,
    /// What it is.
    #[serde(default, skip_serializing_if = "ClassFeatureKindDto::is_feature")]
    pub kind: ClassFeatureKindDto,
}

/// What a class level brings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassFeatureKindDto {
    /// A new feature.
    #[default]
    Feature,
    /// A feature from an earlier level gets better.
    Improvement,
    /// The choice of a subclass, or something the chosen one brings.
    Subclass,
    /// Better ability scores, or a feat.
    AbilityScores,
}

impl ClassFeatureKindDto {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference to skip_serializing_if"
    )]
    fn is_feature(&self) -> bool {
        *self == Self::Feature
    }
}

/// How a class casts spells. The counts are per class level, the first for
/// level 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassSpellcastingDto {
    /// The spellcasting ability.
    pub ability: Ability,
    /// How class levels advance the slot tables.
    pub progression: CasterProgression,
    /// How many cantrips the class knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cantrips: Vec<u8>,
    /// How many spells the class knows; empty for a class that prepares them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<u8>,
    /// How many spells the class writes into its spellbook by itself; empty
    /// for a class without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spellbook: Vec<u8>,
}

impl ContentEntryDto {
    /// The structured spell payload, when this entry is a spell.
    ///
    /// Clients use this to prefill a spell form and to show concentration and
    /// ritual markers.
    #[must_use]
    #[inline]
    pub fn spell(&self) -> Option<SpellDataDto> {
        if self.kind != ContentKindDto::Spell {
            return None;
        }
        match &self.data {
            ContentDataDto::Spell(data) => Some(data.clone()),
            _ => None,
        }
    }
}
