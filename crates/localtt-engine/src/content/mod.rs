//! The content model and the read port over reference data
//! (`docs/architecture.md` section 8).
//!
//! The engine owns the model; adapters produce it from snapshots (Open5e today,
//! packs and future importers later) and serve it behind [`ReferenceSource`].
//! Entries are never stored inside campaign documents: a campaign keeps a
//! `RefId` plus a name snapshot (RFC-0001 DATA-7).

use std::collections::BTreeMap;

use localtt_core::types::{
    Abilities,
    Ability,
    CasterProgression,
    ChallengeRating,
    Ext,
    FeatureCategory,
    InlineItem,
    InventoryItem,
    ItemProperties,
    Namespace,
    RefId,
    RefOrText,
    Skill,
    StatblockEntity,
    WeaponProperties,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::EngineError;

mod origins;
mod supplies;

pub use origins::{
    BackgroundData,
    Characteristics,
    EquipmentLine,
    EquipmentOption,
    RaceCantrip,
    RaceData,
    Training,
    TrainingChoice,
    TrainingKind,
    TraitOptions,
};
pub use supplies::{ItemFacts, ItemSummary, Supply, item_named, item_words, singular};

/// Closed set of reference kinds (the `<kind>` segment of a `RefId`).
///
/// Declaration order is the fixed priority order used when a caller ranks
/// unfiltered results; [`ContentKind::ALL`] exposes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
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

impl ContentKind {
    /// Every kind, in the fixed priority order used for unfiltered ranking.
    pub const ALL: [ContentKind; 11] = [
        ContentKind::Spell,
        ContentKind::Item,
        ContentKind::Monster,
        ContentKind::Condition,
        ContentKind::Class,
        ContentKind::Subclass,
        ContentKind::Race,
        ContentKind::Background,
        ContentKind::Feat,
        ContentKind::Feature,
        ContentKind::Rule,
    ];

    /// The `<kind>` segment spelling, e.g. `"spell"`.
    #[must_use]
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            ContentKind::Spell => "spell",
            ContentKind::Item => "item",
            ContentKind::Monster => "monster",
            ContentKind::Condition => "condition",
            ContentKind::Class => "class",
            ContentKind::Subclass => "subclass",
            ContentKind::Race => "race",
            ContentKind::Background => "background",
            ContentKind::Feat => "feat",
            ContentKind::Feature => "feature",
            ContentKind::Rule => "rule",
        }
    }
}

/// A source record adapted to the localtt model. This is what `get` returns and
/// what snapshots carry; never stored inside campaign documents.
///
/// Deliberately serde-free: the adapter owns the crate-private wire types and
/// the only parse path goes through them, gated (the `ExportBundle` mechanism,
/// STORE-9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentEntry {
    /// The reference id, `<namespace>:<kind>/<slug>`.
    pub id: RefId,
    /// The content kind; must match the `id`'s kind segment.
    pub kind: ContentKind,
    /// Display name.
    pub name: String,
    /// Markdown; opaque (sanitization is a frontend concern, RFC-0001 8.7).
    pub description: String,
    /// Structured payload, typed per kind.
    pub data: ContentData,
    /// What the source knows about an item beyond its data; empty for the other
    /// kinds.
    pub item: ItemFacts,
    /// Source and licensing of this entry.
    pub provenance: Provenance,
    /// Conversion fidelity: true when the importer had to guess.
    pub needs_review: bool,
    /// Why the entry needs review, in human-readable form.
    pub review_notes: Vec<String>,
    /// Unmapped source fields, verbatim, under `ext["src.<format>"]`.
    pub ext: Ext,
}

/// Structured payload, typed per kind.
///
/// The U2 payloads are minimal; the rest of each record lives in the
/// description text and in `ext`. Widening a payload is additive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentData {
    /// A spell.
    Spell(SpellData),
    /// An item, reusing the core item shape including modifiers.
    Item(InlineItem),
    /// A creature stat block.
    Monster(MonsterData),
    /// A class, race, feat or creature feature.
    Feature(FeatureData),
    /// A class.
    Class(ClassData),
    /// A subclass.
    Subclass(SubclassData),
    /// A race or subrace.
    Race(RaceData),
    /// A background.
    Background(BackgroundData),
    /// Text-only content: conditions, rules and feats, and whatever its source
    /// has no numbers for.
    Text,
}

/// The minimal U2 spell payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellData {
    /// Spell level; 0 for cantrips.
    pub level: u8,
    /// School of magic, e.g. `"Evocation"`.
    pub school: String,
    /// Whether the spell requires concentration.
    pub concentration: bool,
    /// Whether the spell can be cast as a ritual.
    pub ritual: bool,
    /// The names of the classes that have it on their spell list. A class that
    /// gets it only through a subclass is not among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// What casting it takes; `None` when the source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<SpellComponents>,
}

/// What a caster needs for a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellComponents {
    /// Whether it is spoken (V).
    pub verbal: bool,
    /// Whether it takes gestures (S).
    pub somatic: bool,
    /// The material (M).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<SpellMaterial>,
}

/// The material component of a spell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellMaterial {
    /// What the source says, such as `a bit of fleece`; empty if it says nothing.
    pub text: String,
    /// The first price in the text, in gold pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_gp: Option<u32>,
    /// Whether the spell uses it up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub consumed: bool,
}

impl SpellMaterial {
    /// Whether the caster needs the thing itself. A component pouch or a focus
    /// stands in for everything without a price that is not used up.
    #[must_use]
    #[inline]
    pub const fn needs_item(&self) -> bool {
        self.price_gp.is_some() || self.consumed
    }
}

/// The minimal U2 monster payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterData {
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
    pub attacks: Vec<MonsterAttack>,
}

/// One attack of a monster, as an attack line on a sheet has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonsterAttack {
    /// What it is called.
    pub name: String,
    /// The bonus to hit.
    pub bonus: i32,
    /// The damage dice and types, such as `"1d6 + 2 slashing"`; empty for an
    /// attack without damage.
    pub damage: String,
}

/// A feature-shaped payload for class, race, feat and creature features.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureData {
    /// Feature category.
    pub category: FeatureCategory,
    /// The feature text, markdown.
    pub text: String,
}

/// The parts of a class the rules compute with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassData {
    /// Sides of the class's hit die, e.g. 10 for a fighter.
    pub hit_die: u8,
    /// The saving throws the class is proficient in.
    pub saves: Vec<Ability>,
    /// The skills the class lets a new character choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<SkillChoice>,
    /// How the class casts spells; `None` for a class without spell slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spellcasting: Option<ClassSpellcasting>,
    /// What each level brings, in level order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<ClassFeature>,
    /// What the player chooses on the way, besides skills, the subclass and
    /// ability scores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ClassChoice>,
    /// Taking the class as a further one; `None` when the source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiclass: Option<Multiclass>,
    /// What the class is proficient in as the first one, besides saves and
    /// skills.
    #[serde(default, skip_serializing_if = "Training::is_empty")]
    pub training: Training,
    /// The starting equipment, a line for each choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equipment: Vec<EquipmentLine>,
}

/// The parts of a subclass the rules compute with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubclassData {
    /// The name of the class it belongs to.
    pub class: String,
    /// What each class level brings, in level order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<ClassFeature>,
    /// What the player chooses on the way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ClassChoice>,
    /// Spells that are always prepared, in level order. They do not count
    /// against what the class can prepare.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<SubclassSpells>,
    /// Names of spells that count as being on the list of the class.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spell_list: Vec<String>,
    /// What somebody becomes proficient in who takes it.
    #[serde(default, skip_serializing_if = "Training::is_empty")]
    pub training: Training,
    /// Hit points added at every level of the class.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hit_points: u8,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference to skip_serializing_if"
)]
const fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// Something a class or subclass lets the player choose, such as a fighting
/// style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassChoice {
    /// The feature it belongs to.
    pub feature: String,
    /// What is chosen.
    #[serde(default, skip_serializing_if = "ClassChoiceKind::is_option")]
    pub kind: ClassChoiceKind,
    /// How many there are in all, per class level, the first for level 1.
    pub counts: Vec<u8>,
    /// The options; empty for the other kinds, for anything a player writes,
    /// and in a subclass for one more from the choice of the class with the
    /// same name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<ChoiceOption>,
}

impl ClassChoice {
    /// How many there are in all at a class level; the last count holds for
    /// every level after it.
    #[must_use]
    #[inline]
    pub fn count_at(&self, level: i32) -> usize {
        count_at(&self.counts, level)
    }
}

/// How many `counts` gives at a class level, where the first is for level 1 and
/// the last holds for every level after it.
#[must_use]
#[inline]
pub fn count_at(counts: &[u8], level: i32) -> usize {
    usize::try_from(level.saturating_sub(1))
        .ok()
        .and_then(|index| counts.get(index).or(counts.last()))
        .copied()
        .unwrap_or(0)
        .into()
}

/// What a [`ClassChoice`] is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassChoiceKind {
    /// Named options, which go to the features.
    #[default]
    Option,
    /// Skill proficiencies.
    Skill,
    /// Skills the character is proficient in, to double the bonus.
    Expertise,
    /// Cantrips beyond those the class table counts.
    Cantrip,
    /// Spells beyond those the class table counts.
    Spell,
    /// How many of the spells may come from the list of another class. It adds
    /// none.
    AnyClass,
}

impl ClassChoiceKind {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference to skip_serializing_if"
    )]
    fn is_option(&self) -> bool {
        *self == Self::Option
    }
}

/// One option of a [`ClassChoice`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    /// Its name; also the heading of its text, where the source has one.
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
pub struct SubclassSpells {
    /// The class level.
    pub level: u8,
    /// The names of the spells.
    pub spells: Vec<String>,
    /// The chosen option that brings them; `None` when they come anyway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
}

/// What it takes to add a class to another one, and what it then gives.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Multiclass {
    /// The scores to have; all of them count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<ScoreRequirement>,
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
    pub skills: Option<SkillChoice>,
}

/// An ability score that has to be reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreRequirement {
    /// The abilities of which one has to reach it.
    pub any_of: Vec<Ability>,
    /// The lowest score that will do.
    pub minimum: u8,
}

/// A choice of skill proficiencies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillChoice {
    /// How many to choose.
    pub choose: u8,
    /// The skills to choose from; empty for any skill.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Skill>,
}

/// One thing a class level brings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassFeature {
    /// The class level that brings it.
    pub level: u8,
    /// Its name; for a [`ClassFeatureKind::Feature`] also the heading of its
    /// text in the entry's description, where the source has one.
    pub name: String,
    /// What it is.
    #[serde(default, skip_serializing_if = "ClassFeatureKind::is_feature")]
    pub kind: ClassFeatureKind,
}

/// What a class level brings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassFeatureKind {
    /// A new feature, which goes onto the sheet.
    #[default]
    Feature,
    /// A feature from an earlier level gets better.
    Improvement,
    /// The choice of a subclass, or something the chosen one brings.
    Subclass,
    /// Better ability scores, or a feat.
    AbilityScores,
}

impl ClassFeatureKind {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes a reference to skip_serializing_if"
    )]
    fn is_feature(&self) -> bool {
        *self == Self::Feature
    }
}

/// How a class casts spells.
///
/// The counts are per class level, the first for level 1, and empty where the
/// class has no such limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassSpellcasting {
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
    /// How many spells the class has written into its spellbook by itself, to
    /// prepare from; empty for a class without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spellbook: Vec<u8>,
}

/// Provenance of one imported snapshot, recorded per entry and reported by
/// [`ReferenceSource::sources`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// Source namespace, e.g. `srd2014` or `pack.mytome`.
    pub namespace: Namespace,
    /// Human-readable source document, e.g. `"SRD 5.1 (CC-BY-4.0), via Open5e"`.
    pub source: String,
    /// Pinned source revision, e.g. a commit SHA plus dataset version.
    pub source_revision: String,
    /// License identifier, e.g. `"CC-BY-4.0"`.
    pub license: String,
    /// Attribution text to surface in the UI.
    pub attribution: String,
    /// Canonical source URL, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Lightweight hit for lists and autocomplete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentSummary {
    /// The reference id.
    pub id: RefId,
    /// The content kind.
    pub kind: ContentKind,
    /// Display name.
    pub name: String,
}

/// A spell as lists of spells show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellSummary {
    /// The reference id.
    pub id: RefId,
    /// Display name.
    pub name: String,
    /// What the rules know about it.
    pub data: SpellData,
}

/// One search or autocomplete request.
///
/// `text` is trimmed and matched case-insensitively; an empty text yields no
/// hits. `kinds` filters before ranking and its order is the kind priority;
/// empty means all kinds ([`ContentKind::ALL`] order). `limit` of 0 yields no
/// hits.
#[derive(Clone, Copy, Debug)]
pub struct SearchQuery<'a> {
    /// The query text.
    pub text: &'a str,
    /// Kinds to include; empty means all.
    pub kinds: &'a [ContentKind],
    /// Maximum number of hits.
    pub limit: usize,
}

/// Failure of a content operation.
///
/// `message` fields are diagnostic, not user-facing; the server maps variants
/// to status codes and must not forward the messages (the `StoreFault` rule).
#[derive(Clone, Debug, Error)]
#[non_exhaustive]
pub enum ContentFault {
    /// The source root or a required file is missing or unreadable.
    #[error("the content source is unavailable: {message}")]
    Unavailable {
        /// Diagnostic detail (path, IO error).
        message: String,
    },
    /// A snapshot file, index row or entry body failed to parse or validate.
    #[error("the content snapshot is corrupt: {message}")]
    Corrupt {
        /// Diagnostic detail (path, parse error, invariant).
        message: String,
    },
    /// A snapshot's on-disk version does not match the version this build
    /// supports.
    #[error("snapshot version {found} does not match this build's supported version ({supported})")]
    SnapshotVersionRefused {
        /// The version found on disk.
        found: u32,
        /// The version this build supports.
        supported: u32,
    },
    /// Two loaded sources share one namespace.
    #[error("namespace {namespace} appears in more than one source")]
    NamespaceConflict {
        /// The duplicated namespace.
        namespace: Namespace,
    },
}

/// Read-only content access for the engine.
///
/// Implementations are immutable after construction (snapshots are pinned), so
/// caching is trivial: load once. `Ok(None)` from [`ReferenceSource::get`]
/// means "not in any loaded source" and is what the rules layer turns into an
/// unresolved-reference warning; a failure means the source itself is broken.
pub trait ReferenceSource: Send + Sync {
    /// Resolves one entry, following a one-hop alias.
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault>;

    /// Whether players must not find `id` on their own. An id that stands for
    /// another entry answers for that one.
    #[inline]
    fn is_dm_only(&self, _id: &RefId) -> bool {
        false
    }

    /// The entries that link to the file at `path`; none when nothing serves it.
    #[inline]
    fn file_users(&self, _path: &str) -> Vec<RefId> {
        Vec::new()
    }

    /// The bytes of a file that an entry links to.
    ///
    /// `Ok(None)` means that no entry links to `path`.
    #[inline]
    fn read_file(&self, _path: &str) -> Result<Option<Vec<u8>>, ContentFault> {
        Ok(None)
    }

    /// Name-and-description search, deterministic order.
    fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault>;

    /// Ranked name autocomplete, deterministic order.
    fn autocomplete(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault>;

    /// The subclasses of the class with this name, ordered by name.
    ///
    /// A source without subclass data has none.
    #[inline]
    fn subclasses(&self, _class: &str) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    /// Every entry of a kind, ordered by name.
    ///
    /// A source that cannot list its entries has none.
    #[inline]
    fn list(&self, _kind: ContentKind) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    /// Every spell, ordered by name.
    ///
    /// A source without spell data has none.
    #[inline]
    fn spells(&self) -> Result<Vec<SpellSummary>, ContentFault> {
        Ok(Vec::new())
    }

    /// Every item, ordered by name.
    ///
    /// A source without item data has none.
    #[inline]
    fn items(&self) -> Result<Vec<ItemSummary>, ContentFault> {
        Ok(Vec::new())
    }

    /// Sources (namespaces) currently loaded, in load order.
    fn sources(&self) -> Vec<Provenance>;
}

/// A [`ReferenceSource`] with no entries.
///
/// `get` answers `Ok(None)`, search and autocomplete answer no hits and
/// `sources` is empty. It is the source for a campaign with no content loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmptyReference;

impl ReferenceSource for EmptyReference {
    #[inline]
    fn get(&self, _id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        Ok(None)
    }

    #[inline]
    fn search(&self, _query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    #[inline]
    fn autocomplete(&self, _query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    #[inline]
    fn sources(&self) -> Vec<Provenance> {
        Vec::new()
    }
}

/// How many entries with the same beginning a name lookup considers.
const SAME_NAME_HITS: usize = 32;

/// Materializes the entries a statblock's derivation reads: one per item
/// reference, the race, and the class and subclass of each class line.
///
/// This is the content-resolution step of derivation, shared by the command
/// handlers and the read services. A missing entry is omitted, because
/// derivation warns about it itself.
///
/// # Errors
///
/// [`EngineError::Content`] when the source itself fails.
pub(crate) fn materialize_content(
    entity: &StatblockEntity,
    reference: &dyn ReferenceSource,
) -> Result<BTreeMap<RefId, ContentEntry>, EngineError> {
    let mut content = BTreeMap::new();
    for entry in &entity.body.inventory {
        let InventoryItem::Ref(item) = &entry.item else {
            continue;
        };
        if let Some(resolved) = reference.get(&item.id).map_err(EngineError::Content)? {
            content.insert(item.id.clone(), resolved);
        }
    }
    let classes = entity.body.levels.iter().flat_map(|line| {
        let subclass = line.subclass.as_ref();
        let subclass = subclass.map(|subclass| (ContentKind::Subclass, subclass));
        [(ContentKind::Class, &line.class)]
            .into_iter()
            .chain(subclass)
    });
    if let Some(race) = &entity.body.identity.race {
        content.extend(races_of(race, reference).map_err(EngineError::Content)?);
    }
    for (kind, named) in classes {
        if let Some((id, entry)) =
            linked_or_named(kind, named, reference).map_err(EngineError::Content)?
        {
            content.insert(id, entry);
        }
    }
    Ok(content)
}

/// The entries behind a race: the race that a subrace belongs to, then the one
/// itself. None when nothing describes it.
pub(crate) fn races_of(
    race: &RefOrText,
    reference: &dyn ReferenceSource,
) -> Result<Vec<(RefId, ContentEntry)>, ContentFault> {
    let Some((id, entry)) = linked_or_named(ContentKind::Race, race, reference)? else {
        return Ok(Vec::new());
    };
    let parent = match &entry.data {
        ContentData::Race(RaceData {
            of: Some(parent), ..
        }) => linked_or_named(
            ContentKind::Race,
            &RefOrText::Text(parent.clone()),
            reference,
        )?,
        _ => None,
    };
    let parent = parent.filter(|(parent, _)| *parent != id);
    Ok(parent.into_iter().chain([(id, entry)]).collect())
}

/// The entry a box stands for: the linked one, or for a typed name the
/// best-ranked one with exactly that name, ignoring case and surrounding space.
pub(crate) fn linked_or_named(
    kind: ContentKind,
    named: &RefOrText,
    reference: &dyn ReferenceSource,
) -> Result<Option<(RefId, ContentEntry)>, ContentFault> {
    let id = match named {
        RefOrText::Ref(link) => link.id.clone(),
        RefOrText::Text(name) => match entry_named(kind, name, reference)? {
            Some(entry) => entry.id,
            None => return Ok(None),
        },
    };
    Ok(reference.get(&id)?.map(|entry| (id, entry)))
}

/// The best-ranked entry of `kind` with exactly this name, ignoring case and
/// surrounding space. A DM-only entry needs a link, so that guessing its name
/// tells a player nothing.
pub(crate) fn entry_named(
    kind: ContentKind,
    name: &str,
    reference: &dyn ReferenceSource,
) -> Result<Option<ContentSummary>, ContentFault> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let hits = reference.autocomplete(&SearchQuery {
        text: name,
        kinds: &[kind],
        limit: SAME_NAME_HITS,
    })?;
    Ok(hits
        .into_iter()
        .find(|hit| hit.name.eq_ignore_ascii_case(name) && !reference.is_dm_only(&hit.id)))
}

/// The weapon a written attack line is named after. A magic bonus in the name,
/// as in `Longsword +1`, does not count.
///
/// # Errors
///
/// [`EngineError::Content`] when the source fails.
pub(crate) fn weapon_named(
    name: &str,
    reference: &dyn ReferenceSource,
) -> Result<Option<WeaponProperties>, EngineError> {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|word| !word.starts_with('+'))
        .collect();
    let found = entry_named(ContentKind::Item, &words.join(" "), reference)
        .map_err(EngineError::Content)?;
    let Some(found) = found else {
        return Ok(None);
    };
    let entry = reference.get(&found.id).map_err(EngineError::Content)?;
    Ok(entry.and_then(|entry| match entry.data {
        ContentData::Item(InlineItem {
            properties: Some(ItemProperties::Weapon(weapon)),
            ..
        }) => Some(weapon),
        _ => None,
    }))
}

/// A few classes for the crate's tests, one per way of casting.
#[cfg(test)]
pub(crate) mod test_classes {
    use super::*;

    /// A source that holds only these classes.
    pub(crate) struct TestClasses;

    impl ReferenceSource for TestClasses {
        fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
            Ok(entries().remove(id))
        }

        fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
            self.autocomplete(query)
        }

        fn autocomplete(
            &self,
            query: &SearchQuery<'_>,
        ) -> Result<Vec<ContentSummary>, ContentFault> {
            let text = query.text.to_lowercase();
            Ok(entries()
                .into_values()
                .filter(|entry| query.kinds.is_empty() || query.kinds.contains(&entry.kind))
                .filter(|entry| entry.name.to_lowercase().starts_with(&text))
                .map(|entry| ContentSummary {
                    id: entry.id,
                    kind: entry.kind,
                    name: entry.name,
                })
                .collect())
        }

        fn subclasses(&self, class: &str) -> Result<Vec<ContentSummary>, ContentFault> {
            let entries = entries().into_values();
            Ok(entries
                .filter(|entry| {
                    matches!(&entry.data, ContentData::Subclass(data) if data.class == class)
                })
                .map(|entry| ContentSummary {
                    id: entry.id,
                    kind: entry.kind,
                    name: entry.name,
                })
                .collect())
        }

        fn sources(&self) -> Vec<Provenance> {
            Vec::new()
        }
    }

    /// A source with the classes that have choices, two spells and a feat.
    pub(crate) struct Choosing;

    impl ReferenceSource for Choosing {
        fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
            Ok(choosing().remove(id))
        }

        fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
            TestClasses.search(query)
        }

        fn autocomplete(
            &self,
            query: &SearchQuery<'_>,
        ) -> Result<Vec<ContentSummary>, ContentFault> {
            TestClasses.autocomplete(query)
        }

        fn list(&self, kind: ContentKind) -> Result<Vec<ContentSummary>, ContentFault> {
            let feat = ContentSummary {
                id: RefId::parse("test:feat/grappler").expect("a literal reference"),
                kind: ContentKind::Feat,
                name: "Grappler".to_owned(),
            };
            Ok(if kind == ContentKind::Feat {
                vec![feat]
            } else {
                Vec::new()
            })
        }

        fn spells(&self) -> Result<Vec<SpellSummary>, ContentFault> {
            let spell = |name: &str, level| SpellSummary {
                id: RefId::parse(&format!("test:spell/{}", name.to_lowercase()))
                    .expect("a literal reference"),
                name: name.to_owned(),
                data: SpellData {
                    level,
                    school: String::new(),
                    concentration: false,
                    ritual: false,
                    classes: vec!["Paladin".to_owned()],
                    components: None,
                },
            };
            Ok(vec![spell("Aid", 2), spell("Bless", 1)])
        }

        fn sources(&self) -> Vec<Provenance> {
            Vec::new()
        }
    }

    /// The class entries by id.
    pub(crate) fn entries() -> BTreeMap<RefId, ContentEntry> {
        [
            ("Wizard", 6, Some(CasterProgression::Full)),
            ("Cleric", 8, Some(CasterProgression::Full)),
            ("Paladin", 10, Some(CasterProgression::Half)),
            ("Ranger", 10, Some(CasterProgression::Half)),
            ("Trickster", 8, Some(CasterProgression::Third)),
            ("Warlock", 8, Some(CasterProgression::Pact)),
            ("Fighter", 10, None),
        ]
        .into_iter()
        .map(|(name, hit_die, progression)| class(name, hit_die, progression))
        .chain([subclass()])
        .map(|entry| (entry.id.clone(), entry))
        .collect()
    }

    fn option(name: &str, level: Option<u8>) -> ChoiceOption {
        ChoiceOption {
            name: name.to_owned(),
            level,
            needs: None,
        }
    }

    fn choice(
        feature: &str,
        kind: ClassChoiceKind,
        counts: &[u8],
        from: &[(&str, Option<u8>)],
    ) -> ClassChoice {
        ClassChoice {
            feature: feature.to_owned(),
            kind,
            counts: counts.to_vec(),
            from: from
                .iter()
                .map(|(name, level)| option(name, *level))
                .collect(),
        }
    }

    /// The class entries with choices like the real ones.
    pub(crate) fn choosing() -> BTreeMap<RefId, ContentEntry> {
        use ClassChoiceKind::{AnyClass, Cantrip, Option, Spell};

        const STYLE: &str = "Fighting Style";
        let mut entries = entries();
        for entry in entries.values_mut() {
            match &mut entry.data {
                ContentData::Class(class) => {
                    if entry.name == "Cleric" {
                        class.skills = Some(SkillChoice {
                            choose: 2,
                            from: vec![Skill::Insight, Skill::Religion],
                        });
                    }
                    class.choices = match entry.name.as_str() {
                        "Fighter" => vec![choice(
                            STYLE,
                            Option,
                            &[1],
                            &[("Archery", None), ("Defense", None)],
                        )],
                        "Paladin" => vec![choice(
                            STYLE,
                            Option,
                            &[0, 1],
                            &[("Defense", None), ("Dueling", None)],
                        )],
                        "Warlock" => vec![
                            choice(
                                "Invocations",
                                Option,
                                &[0, 2],
                                &[("Sight", None), ("Leap", Some(9))],
                            ),
                            choice(
                                "Arcanum",
                                Spell,
                                &[[0; 10].as_slice(), &[1, 1, 2]].concat(),
                                &[],
                            ),
                        ],
                        "Cleric" => vec![
                            choice("Extra", Cantrip, &[1], &[]),
                            choice("Extra", Spell, &[2], &[]),
                            choice("Extra", AnyClass, &[2], &[]),
                        ],
                        _ => Vec::new(),
                    };
                    if let Some(casting) = &mut class.spellcasting {
                        (casting.cantrips, casting.spells, casting.spellbook) =
                            match entry.name.as_str() {
                                "Warlock" => (vec![2], vec![2, 3, 4], Vec::new()),
                                "Wizard" => (vec![3], Vec::new(), vec![6, 8]),
                                _ => Default::default(),
                            };
                    }
                }
                ContentData::Subclass(subclass) => {
                    subclass.choices = vec![
                        choice(STYLE, Option, &[&[0; 9][..], &[1]].concat(), &[]),
                        choice("Lore", ClassChoiceKind::Skill, &[0, 0, 3], &[]),
                        choice("Lore", ClassChoiceKind::Expertise, &[0, 0, 2], &[]),
                        choice(
                            "Land",
                            Option,
                            &[0, 0, 1],
                            &[("Arctic", None), ("Coast", None)],
                        ),
                    ];
                    let spells =
                        |level, name: &str, option: std::option::Option<&str>| SubclassSpells {
                            level,
                            spells: vec![name.to_owned()],
                            option: option.map(str::to_owned),
                        };
                    subclass.spells = vec![
                        spells(3, "Bless", None),
                        spells(3, "Blur", Some("Coast")),
                        spells(5, "Aid", None),
                    ];
                }
                _ => {}
            }
        }
        entries
    }

    /// The one subclass, of the fighter.
    fn subclass() -> ContentEntry {
        ContentEntry {
            id: RefId::parse("test:subclass/champion").expect("a literal reference"),
            kind: ContentKind::Subclass,
            data: ContentData::Subclass(SubclassData {
                class: "Fighter".to_owned(),
                features: [(3, "Improved Critical"), (7, "Remarkable Athlete")]
                    .map(|(level, name)| ClassFeature {
                        level,
                        name: name.to_owned(),
                        kind: ClassFeatureKind::Feature,
                    })
                    .into(),
                choices: Vec::new(),
                spells: Vec::new(),
                spell_list: Vec::new(),
                training: Training::default(),
                hit_points: 0,
            }),
            ..class("Champion", 10, None)
        }
    }

    /// The fighter and the ranger share a feature, as in the real tables.
    fn features(class: &str) -> Vec<ClassFeature> {
        let rows: &[(u8, &str, ClassFeatureKind)] = match class {
            "Fighter" => &[
                (1, "Second Wind", ClassFeatureKind::Feature),
                (2, "Action Surge", ClassFeatureKind::Feature),
                (3, "Martial Archetype", ClassFeatureKind::Subclass),
                (
                    4,
                    "Ability Score Improvement",
                    ClassFeatureKind::AbilityScores,
                ),
                (5, "Extra Attack", ClassFeatureKind::Feature),
                (11, "Extra Attack (2)", ClassFeatureKind::Improvement),
            ],
            "Ranger" => &[
                (1, "Natural Explorer", ClassFeatureKind::Feature),
                (5, "Extra Attack", ClassFeatureKind::Feature),
            ],
            _ => &[],
        };
        rows.iter()
            .map(|&(level, name, kind)| ClassFeature {
                level,
                name: name.to_owned(),
                kind,
            })
            .collect()
    }

    /// The fighter asks for one of two scores, the ranger for both of two.
    fn multiclass(class: &str) -> Option<Multiclass> {
        let needs = |any_of: &[Ability]| ScoreRequirement {
            any_of: any_of.to_vec(),
            minimum: 13,
        };
        let weapons = ["Simple weapons", "martial weapons"].map(str::to_owned);
        match class {
            "Fighter" => Some(Multiclass {
                requires: vec![needs(&[Ability::Strength, Ability::Dexterity])],
                armor: Vec::new(),
                weapons: weapons.into(),
                tools: Vec::new(),
                skills: None,
            }),
            "Ranger" => Some(Multiclass {
                requires: vec![needs(&[Ability::Dexterity]), needs(&[Ability::Wisdom])],
                armor: vec!["Light armor".to_owned(), "shields".to_owned()],
                weapons: weapons.into(),
                tools: Vec::new(),
                skills: Some(SkillChoice {
                    choose: 1,
                    from: Vec::new(),
                }),
            }),
            _ => None,
        }
    }

    fn class(name: &str, hit_die: u8, progression: Option<CasterProgression>) -> ContentEntry {
        ContentEntry {
            id: RefId::parse(&format!("test:class/{}", name.to_lowercase()))
                .expect("a literal reference"),
            kind: ContentKind::Class,
            name: name.to_owned(),
            description: String::new(),
            data: ContentData::Class(ClassData {
                hit_die,
                saves: vec![Ability::Wisdom],
                skills: None,
                spellcasting: progression.map(|progression| ClassSpellcasting {
                    ability: Ability::Charisma,
                    progression,
                    cantrips: if name == "Warlock" {
                        vec![2, 2, 2, 3]
                    } else {
                        Vec::new()
                    },
                    spells: if name == "Warlock" {
                        vec![2, 3, 4, 5]
                    } else {
                        Vec::new()
                    },
                    spellbook: Vec::new(),
                }),
                features: features(name),
                choices: Vec::new(),
                multiclass: multiclass(name),
                training: Training::default(),
                equipment: Vec::new(),
            }),
            provenance: Provenance {
                namespace: Namespace::parse("test").expect("a literal namespace"),
                source: "Test classes".to_owned(),
                source_revision: "1".to_owned(),
                license: "CC0".to_owned(),
                attribution: String::new(),
                url: None,
            },
            item: ItemFacts::default(),
            needs_review: false,
            review_notes: Vec::new(),
            ext: Ext::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ContentKind, EmptyReference, ReferenceSource, SearchQuery, count_at};

    /// The exhaustive match is the guard: adding a variant breaks this test's
    /// compilation, forcing a deliberate decision about the variant's `ALL` slot
    /// instead of silently dropping it from unfiltered ranking.
    fn rank(kind: ContentKind) -> usize {
        match kind {
            ContentKind::Spell => 0,
            ContentKind::Item => 1,
            ContentKind::Monster => 2,
            ContentKind::Condition => 3,
            ContentKind::Class => 4,
            ContentKind::Subclass => 5,
            ContentKind::Race => 6,
            ContentKind::Background => 7,
            ContentKind::Feat => 8,
            ContentKind::Feature => 9,
            ContentKind::Rule => 10,
        }
    }

    #[test]
    fn all_lists_every_kind_in_rank_order() {
        let ranks: Vec<usize> = ContentKind::ALL.iter().copied().map(rank).collect();

        assert_eq!(ranks, (0..ContentKind::ALL.len()).collect::<Vec<_>>());
    }

    #[test]
    fn kind_spellings_match_the_wire_names() {
        let expected = [
            "spell",
            "item",
            "monster",
            "condition",
            "class",
            "subclass",
            "race",
            "background",
            "feat",
            "feature",
            "rule",
        ];

        assert_eq!(ContentKind::ALL.map(ContentKind::as_str), expected);
    }

    #[test]
    fn counts_hold_after_the_last_level_and_start_at_the_first() {
        let counts = [0, 2, 3];

        let found = [i32::MIN, 0, 1, 2, 3, 4, 20].map(|level| count_at(&counts, level));

        assert_eq!(found, [0, 0, 0, 2, 3, 3, 3]);
        assert_eq!(count_at(&[], 5), 0);
    }

    #[test]
    fn the_empty_reference_has_no_entries() {
        let source = EmptyReference;
        let query = SearchQuery {
            text: "fire",
            kinds: &[],
            limit: 10,
        };

        assert!(source.search(&query).expect("empty search").is_empty());
        assert!(
            source
                .autocomplete(&query)
                .expect("empty autocomplete")
                .is_empty()
        );
        assert!(source.sources().is_empty());
        assert_eq!(source.spells().expect("no spells"), []);
    }
}
