//! Inventory entries, inline items and their weapon, armor and shield properties.

use std::hash::Hash;

use serde::{Deserialize, Serialize};

use crate::types::{Coins, ContentRef, DiceExpr, Ext, InventoryEntryId, Modifier, Resource};

/// One inventory entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryEntry {
    /// Element id.
    pub id: InventoryEntryId,
    /// Referenced or inline item.
    pub item: InventoryItem,
    /// Quantity; signed, 0 is allowed and warned about by the engine.
    pub qty: i32,
    /// Carried, equipped or stowed.
    pub state: ItemState,
    /// Whether the entry is attuned.
    pub attuned: bool,
    /// Free-text notes.
    pub notes: String,
    /// What players see instead of the item, until the DM identifies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unidentified: Option<ItemLook>,
    /// How many of it were shot and not collected yet; only ammunition has any.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shot: i32,
}

impl InventoryEntry {
    /// The item's name as the table knows it: the look of an unidentified item,
    /// else the item's own name.
    #[must_use]
    #[inline]
    pub fn known_name(&self) -> &str {
        match (&self.unidentified, &self.item) {
            (Some(look), _) => &look.name,
            (None, InventoryItem::Ref(reference)) => &reference.name,
            (None, InventoryItem::Inline(item)) => &item.name,
        }
    }
}

/// What someone sees of an item without knowing what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLook {
    /// A plain name, e.g. `"Plain silver ring"`.
    pub name: String,
    /// How it looks; may be empty.
    #[serde(default)]
    pub text: String,
}

/// Either a reference to pack/SRD content or a full inline definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "document-shaped payload enum (core DESIGN.md section 3.6); the core test constructs Inline(InlineItem { .. }) inline, so boxing is deferred to a later pass"
)]
pub enum InventoryItem {
    /// Name snapshot plus reference; description resolves via the source.
    Ref(ContentRef),
    /// Full inline definition.
    Inline(InlineItem),
}

/// Inventory state of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// Carried but not worn or wielded.
    Carried,
    /// Worn or wielded.
    Equipped,
    /// Wielded with both hands.
    BothHands,
    /// Packed away.
    Stowed,
}

impl ItemState {
    /// Whether the entry is worn or wielded, with one hand or with both.
    #[must_use]
    #[inline]
    pub const fn is_equipped(self) -> bool {
        match self {
            Self::Equipped | Self::BothHands => true,
            Self::Carried | Self::Stowed => false,
        }
    }
}

/// Full inline item definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineItem {
    /// Item name.
    pub name: String,
    /// Markdown description, opaque to core.
    pub description: String,
    /// Item category.
    pub kind: ItemKind,
    /// Whether the item requires attunement.
    pub requires_attunement: bool,
    /// Weight in ounces; 1 lb = 16 oz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_oz: Option<i32>,
    /// Value in coins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Coins>,
    /// Weapon/armor/shield properties.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<ItemProperties>,
    /// Modifiers while carried, equipped or attuned.
    pub modifiers: Vec<Modifier>,
    /// Charge definition; `current` is ignored until instantiated as a
    /// tracked copy in the statblock's resources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<Resource>,
    /// Plugin payload slot.
    pub ext: Ext,
}

/// Item category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    /// Weapon.
    Weapon,
    /// Armor.
    Armor,
    /// Shield.
    Shield,
    /// Wondrous item.
    Wondrous,
    /// Adventuring gear.
    Gear,
    /// Anything else.
    Other,
}

/// How rare a magic item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    /// Common.
    Common,
    /// Uncommon.
    Uncommon,
    /// Rare.
    Rare,
    /// Very rare.
    VeryRare,
    /// Legendary.
    Legendary,
    /// Artifact.
    Artifact,
}

/// Category-specific item properties.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemProperties {
    /// Weapon properties.
    Weapon(WeaponProperties),
    /// Armor properties.
    Armor(ArmorProperties),
    /// Shield properties.
    Shield(ShieldProperties),
}

/// Weapon properties.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponProperties {
    /// Simple or martial, which decides who is proficient; `None` when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<WeaponCategory>,
    /// Damage dice, e.g. `1d8`; `None` for utility weapons.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage: Option<DiceExpr>,
    /// Damage type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_type: Option<DamageType>,
    /// `(normal, long)` range in feet; reach for melee weapons.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_ft: Option<(i32, i32)>,
    /// Versatile damage dice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versatile_damage: Option<DiceExpr>,
    /// Weapon tags.
    pub tags: Vec<WeaponTag>,
    /// Magic bonus to this weapon's own attack and damage rolls, e.g. `1`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bonus: i32,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls the skip test with a reference"
)]
fn is_zero(value: &i32) -> bool {
    *value == 0
}

/// The two groups weapon proficiencies are given in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponCategory {
    /// A simple weapon.
    Simple,
    /// A martial weapon.
    Martial,
}

/// Armor properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmorProperties {
    /// Base armor class.
    pub base_ac: i32,
    /// Maximum Dexterity bonus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_dex_bonus: Option<i32>,
    /// Whether wearing it imposes Stealth disadvantage.
    pub stealth_disadvantage: bool,
    /// Strength requirement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength_requirement: Option<i32>,
}

/// Shield properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShieldProperties {
    /// Armor class bonus.
    pub ac_bonus: i32,
}

/// Weapon tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponTag {
    /// Finesse.
    Finesse,
    /// Light.
    Light,
    /// Heavy.
    Heavy,
    /// Two-handed.
    TwoHanded,
    /// Versatile.
    Versatile,
    /// Thrown.
    Thrown,
    /// Reach.
    Reach,
    /// Loading.
    Loading,
    /// Ammunition.
    Ammunition,
    /// Special.
    Special,
}

/// Damage types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    /// Acid.
    Acid,
    /// Bludgeoning.
    Bludgeoning,
    /// Cold.
    Cold,
    /// Fire.
    Fire,
    /// Force.
    Force,
    /// Lightning.
    Lightning,
    /// Necrotic.
    Necrotic,
    /// Piercing.
    Piercing,
    /// Poison.
    Poison,
    /// Psychic.
    Psychic,
    /// Radiant.
    Radiant,
    /// Slashing.
    Slashing,
    /// Thunder.
    Thunder,
}

impl DamageType {
    /// The word for it, as it is written to files, such as `fire`.
    #[must_use]
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Acid => "acid",
            Self::Bludgeoning => "bludgeoning",
            Self::Cold => "cold",
            Self::Fire => "fire",
            Self::Force => "force",
            Self::Lightning => "lightning",
            Self::Necrotic => "necrotic",
            Self::Piercing => "piercing",
            Self::Poison => "poison",
            Self::Psychic => "psychic",
            Self::Radiant => "radiant",
            Self::Slashing => "slashing",
            Self::Thunder => "thunder",
        }
    }
}
