//! Pure command builders for the browser forms.
//!
//! They build transport DTOs directly. Keeping them native makes validation and wire-shape tests run without a
//! browser.

use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        Ability,
        AclEntry,
        AclLevel,
        AnyEntity,
        Audience,
        Body,
        ContentRef,
        Entity,
        EntityId,
        EntityKind,
        Ext,
        Formula,
        HandoutBody,
        HandoutContent,
        InlineItem,
        InventoryEntryId,
        InventoryItem,
        ItemKind,
        ItemLook,
        ItemProperties,
        ItemState,
        NoteBody,
        OverrideValue,
        PlayerId,
        Recharge,
        RefId,
        RefOrText,
        ResourceId,
        ResourceKind,
        RestKind,
        RulesetId,
        SpellEntryId,
        SpellcastingBlockId,
        Tally,
        TurnPart,
    },
};
use localtt_protocol::{
    CommandDto,
    ContentDataDto,
    ContentEntryDto,
    ContentSummaryDto,
    NewSpellDto,
    RollSpecDto,
    SpellPlacementDto,
    parse_dice,
};

use crate::combat::stat_key;

/// The strongest access `acl` gives `player`.
#[must_use]
pub fn shared_level(acl: &[AclEntry], player: PlayerId) -> Option<AclLevel> {
    acl.iter()
        .filter(|grant| grant.player == player)
        .map(|grant| grant.level)
        .max()
}

/// `acl` with `player`'s access replaced; everyone else keeps theirs.
#[must_use]
pub fn share_with(acl: &[AclEntry], player: PlayerId, level: Option<AclLevel>) -> Vec<AclEntry> {
    acl.iter()
        .filter(|grant| grant.player != player)
        .cloned()
        .chain(level.map(|level| AclEntry {
            player,
            level,
            field_mask: None,
        }))
        .collect()
}

/// A name with its link while the name still matches, else plain text.
#[must_use]
pub fn linked_or_text(raw: &str, link: Option<&ContentRef>) -> RefOrText {
    let text = raw.trim();
    link.filter(|link| link.name == text).map_or_else(
        || RefOrText::Text(text.to_owned()),
        |link| RefOrText::Ref(link.clone()),
    )
}

/// The hits whose name contains `text`, ignoring case.
///
/// The search also reads descriptions, and half the classes mention wizards.
#[must_use]
pub fn name_matches(text: &str, hits: Vec<ContentSummaryDto>) -> Vec<ContentSummaryDto> {
    let text = text.trim().to_lowercase();
    hits.into_iter()
        .filter(|hit| hit.name.to_lowercase().contains(&text))
        .collect()
}

/// Whether two hits have the same name, so a list must say where each is from.
#[must_use]
pub fn same_name(left: &ContentSummaryDto, right: &ContentSummaryDto) -> bool {
    left.name.eq_ignore_ascii_case(&right.name)
}

/// The small character-creation form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterDraft {
    /// Character name.
    pub name: String,
    /// Class name; may stay empty.
    pub class: String,
    /// The class last picked from the reference; it counts while the name
    /// still matches.
    pub class_link: Option<ContentRef>,
    /// Level as entered.
    pub level: String,
    /// Maximum (and starting) hit points as entered.
    pub max_hp: String,
    /// Six ability scores, or `standard`.
    pub abilities: String,
    /// Armour class as entered; computed while empty.
    pub ac: String,
    /// Passive Perception as entered; computed while empty.
    pub passive: String,
}

impl Default for CharacterDraft {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            class: String::new(),
            class_link: None,
            level: "1".to_owned(),
            max_hp: "10".to_owned(),
            abilities: "standard".to_owned(),
            ac: String::new(),
            passive: String::new(),
        }
    }
}

impl CharacterDraft {
    /// Whether the class is a picked one.
    #[must_use]
    pub fn linked(&self) -> bool {
        matches!(
            linked_or_text(&self.class, self.class_link.as_ref()),
            RefOrText::Ref(_)
        )
    }

    /// Builds a player-character creation command.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty, a number is out of range, or the core
    /// builder rejects the document.
    pub fn command(&self, actor: PlayerId, ruleset: &RulesetId) -> Result<CommandDto, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("name is required".to_owned());
        }
        if name.chars().count() > 120 {
            return Err("name must be at most 120 characters".to_owned());
        }
        let class = self.class.trim();
        if class.chars().count() > 80 {
            return Err("class must be at most 80 characters".to_owned());
        }
        let level = parse_number(&self.level, "level", 1, 20)?;
        let hp = parse_number(&self.max_hp, "max hp", 1, 100_000)?;
        let abilities = parse_abilities(&self.abilities)?;

        let mut builder = StatblockBuilder::character();
        builder.abilities(abilities).hp(hp, hp);
        if !class.is_empty() {
            builder.class_level(linked_or_text(class, self.class_link.as_ref()), level, None);
        }
        for (stat, label, raw) in [
            ("ac", "AC", &self.ac),
            ("passive.perception", "passive Perception", &self.passive),
        ] {
            if !raw.trim().is_empty() {
                let value = OverrideValue::Int(parse_number(raw, label, 0, 99)?);
                builder.override_stat(stat_key(stat)?, value);
            }
        }
        let mut entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), name, actor)
            .map_err(|error| format!("could not build character: {error}"))?;
        entity.ruleset = ruleset.clone();
        Ok(CommandDto::CreateEntity {
            entity: Box::new(AnyEntity::from(entity)),
        })
    }
}

/// The form for a new page: a note, or a letter to read aloud or hand over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageDraft {
    /// The title.
    pub name: String,
    /// The text.
    pub text: String,
    /// Whether it looks like a letter instead of notes.
    pub letter: bool,
    /// The players who may read it.
    pub readers: Vec<PlayerId>,
}

impl PageDraft {
    /// Builds the creation command.
    ///
    /// # Errors
    ///
    /// A display message when the title or the text is empty.
    pub fn command(&self, actor: PlayerId, ruleset: &RulesetId) -> Result<CommandDto, String> {
        let text = self.text.trim().to_owned();
        if text.is_empty() {
            return Err("the page is empty".to_owned());
        }
        let paper = Paper {
            name: &self.name,
            readers: &self.readers,
            actor,
            ruleset,
        };
        if self.letter {
            let content = HandoutContent::Text { text };
            paper.create(EntityKind::Handout, HandoutBody { content })
        } else {
            paper.create(EntityKind::Note, NoteBody { text })
        }
    }
}

/// The form for an item prepared to be given, beside the item itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LootDraft {
    /// The title; left empty, it is what players see of the item.
    pub name: String,
    /// The players who may read it.
    pub readers: Vec<PlayerId>,
}

impl LootDraft {
    /// Builds the creation command for `item`.
    ///
    /// # Errors
    ///
    /// A display message when a field of the item is missing or wrong.
    pub fn command(
        &self,
        item: &ItemDraft,
        actor: PlayerId,
        ruleset: &RulesetId,
    ) -> Result<CommandDto, String> {
        let content = item.loot()?;
        let shown = match &content {
            HandoutContent::Loot {
                unidentified: Some(look),
                ..
            } => look.name.clone(),
            HandoutContent::Loot { item, .. } => crate::format::item_name(item),
            HandoutContent::Text { .. } | HandoutContent::Item { .. } => String::new(),
        };
        let title = self.name.trim();
        let paper = Paper {
            name: if title.is_empty() { &shown } else { title },
            readers: &self.readers,
            actor,
            ruleset,
        };
        paper.create(EntityKind::Handout, HandoutBody { content })
    }
}

/// What every new paper has besides its body.
struct Paper<'a> {
    name: &'a str,
    readers: &'a [PlayerId],
    actor: PlayerId,
    ruleset: &'a RulesetId,
}

impl Paper<'_> {
    fn create<B>(&self, kind: EntityKind, body: B) -> Result<CommandDto, String>
    where
        B: Body,
        AnyEntity: From<Entity<B>>,
    {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("the title must not be empty".to_owned());
        }
        if name.chars().count() > 120 {
            return Err("the title must be at most 120 characters".to_owned());
        }
        let mut entity = Entity::builder(kind, EntityId::new(), name, self.actor, body)
            .build()
            .map_err(|error| format!("could not build {name}: {error}"))?;
        entity.ruleset = self.ruleset.clone();
        entity.acl = self.readers.iter().fold(Vec::new(), |acl, reader| {
            share_with(&acl, *reader, Some(AclLevel::Read))
        });
        Ok(CommandDto::CreateEntity {
            entity: Box::new(AnyEntity::from(entity)),
        })
    }
}

/// Builds the command that starts the party chest.
///
/// # Errors
///
/// A display message when the document cannot be built.
pub fn chest_command(actor: PlayerId, ruleset: &RulesetId) -> Result<CommandDto, String> {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(1, 1);
    let mut entity = builder
        .build_entity(EntityKind::Chest, EntityId::new(), "Party chest", actor)
        .map_err(|error| format!("could not build the chest: {error}"))?;
    entity.ruleset = ruleset.clone();
    Ok(CommandDto::CreateEntity {
        entity: Box::new(AnyEntity::from(entity)),
    })
}

/// The inventory add form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDraft {
    /// The search text.
    pub query: String,
    /// Item name.
    pub name: String,
    /// Quantity as entered.
    pub qty: String,
    /// Carried, equipped or stowed.
    pub state: ItemState,
    /// The selected reference, when the name came from a content search.
    pub reference: Option<RefId>,
    /// Whether players see only the look below.
    pub unidentified: bool,
    /// What players see of an unidentified item.
    pub look: ItemLook,
    /// What an item written by hand is or does.
    pub text: String,
    /// The magic bonus as picked, `"0"` for none.
    pub plus: String,
    /// The picked weapon, armor or shield, which a magic bonus can improve.
    pub base: Option<InlineItem>,
}

impl Default for ItemDraft {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            qty: "1".to_owned(),
            state: ItemState::Carried,
            reference: None,
            unidentified: false,
            look: ItemLook {
                name: String::new(),
                text: String::new(),
            },
            query: String::new(),
            text: String::new(),
            plus: "0".to_owned(),
            base: None,
        }
    }
}

impl ItemDraft {
    /// Picks a search hit. What was written for another item goes.
    pub fn pick(&mut self, id: RefId, name: String) {
        let fresh = Self::default();
        self.name = name;
        self.reference = Some(id);
        self.look = fresh.look;
        self.plus = fresh.plus;
        self.base = None;
    }

    /// Drops the link and keeps the name as an item written by hand.
    pub fn unlink(&mut self) {
        self.reference = None;
        self.base = None;
        self.plus = Self::default().plus;
    }

    /// Takes over what the entry of the picked `id` says: a base for a magic
    /// bonus, and a look for an untouched one.
    pub fn load(&mut self, id: &RefId, entry: &ContentEntryDto) {
        if self.reference.as_ref() != Some(id) {
            return;
        }
        if let ContentDataDto::Item(item) = &entry.data
            && item.properties.is_some()
        {
            let mut base = item.clone();
            if base.description.is_empty() {
                base.description.clone_from(&entry.description);
            }
            self.base = Some(base);
        }
        if self.look == Self::default().look
            && let Some(look) = pack_look(&entry.ext)
        {
            self.look = look;
        }
    }

    /// The look to send, when the item is not identified.
    fn hidden_look(&self) -> Result<Option<ItemLook>, String> {
        if !self.unidentified {
            return Ok(None);
        }
        let name = self.look.name.trim();
        if name.is_empty() {
            return Err("write the name players see".to_owned());
        }
        if name.chars().count() > 120 {
            return Err("the name players see must be at most 120 characters".to_owned());
        }
        Ok(Some(ItemLook {
            name: name.to_owned(),
            text: self.look.text.trim().to_owned(),
        }))
    }

    /// The item: a link, a copy with a magic bonus, or one written by hand.
    fn item(&self) -> Result<InventoryItem, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("item name is required".to_owned());
        }
        if name.chars().count() > 120 {
            return Err("item name must be at most 120 characters".to_owned());
        }
        let plus = self
            .plus
            .parse::<i32>()
            .map_err(|_| "the magic bonus must be a number".to_owned())?;
        match (&self.reference, &self.base) {
            (_, Some(base)) if plus != 0 => Ok(InventoryItem::Inline(improved(base, name, plus))),
            (Some(reference), _) => Ok(referenced_item(name, reference)),
            (None, _) => Ok(InventoryItem::Inline(InlineItem {
                description: self.text.trim().to_owned(),
                ..inline_item(name)
            })),
        }
    }

    /// The content of an item handout.
    fn loot(&self) -> Result<HandoutContent, String> {
        let qty = parse_quantity(&self.qty)?;
        if qty == 0 {
            return Err("give at least one".to_owned());
        }
        Ok(HandoutContent::Loot {
            item: self.item()?,
            qty,
            unidentified: self.hidden_look()?,
        })
    }

    /// Builds the command that gives the item to `entity`.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty or the quantity is not at least one.
    pub fn give_command(&self, entity: EntityId) -> Result<CommandDto, String> {
        if parse_quantity(&self.qty)? == 0 {
            return Err("give at least one".to_owned());
        }
        self.add_command(entity)
    }

    /// Builds an add-inventory command for `entity`.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty or the quantity is invalid.
    pub fn add_command(&self, entity: EntityId) -> Result<CommandDto, String> {
        let item = self.item()?;
        let qty = parse_quantity(&self.qty)?;
        Ok(CommandDto::AddInventoryItem {
            entity,
            item: Box::new(item),
            qty,
            state: self.state,
            attuned: false,
            notes: String::new(),
            unidentified: self.hidden_look()?,
            expected_rev: None,
        })
    }
}

/// A copy of `base` with a magic bonus, named after it.
fn improved(base: &InlineItem, name: &str, plus: i32) -> InlineItem {
    let mut item = base.clone();
    item.name = if name.contains('+') {
        name.to_owned()
    } else {
        format!("{name} +{plus}")
    };
    match &mut item.properties {
        Some(ItemProperties::Weapon(weapon)) => weapon.bonus += plus,
        Some(ItemProperties::Armor(armor)) => armor.base_ac += plus,
        Some(ItemProperties::Shield(shield)) => shield.ac_bonus += plus,
        None => {}
    }
    item
}

/// The look a pack suggests for an item, from the entry's extra facts.
fn pack_look(ext: &Ext) -> Option<ItemLook> {
    let facts = ext
        .iter()
        .find(|(namespace, _)| namespace.as_str() == "src.pack")?
        .1;
    serde_json::from_value(facts.get("unidentified")?.clone()).ok()
}

/// Builds the command that shows players what an item is.
#[must_use]
#[inline]
pub fn identify_item_command(entity: EntityId, entry: InventoryEntryId) -> CommandDto {
    CommandDto::IdentifyItem {
        entity,
        entry,
        expected_rev: None,
    }
}

fn referenced_item(name: &str, reference: &RefId) -> InventoryItem {
    InventoryItem::Ref(ContentRef {
        id: reference.clone(),
        name: name.to_owned(),
    })
}

/// Builds an inventory edit command.
#[must_use]
#[inline]
pub fn edit_item_command(
    entity: EntityId,
    entry: InventoryEntryId,
    qty: i32,
    state: ItemState,
    attuned: bool,
    notes: String,
) -> CommandDto {
    CommandDto::EditInventoryItem {
        entity,
        entry,
        qty: Some(qty),
        state: Some(state),
        attuned: Some(attuned),
        notes: Some(notes),
        expected_rev: None,
    }
}

/// Takes one of an inventory entry, because it is used up.
#[must_use]
#[inline]
pub const fn use_item_command(entity: EntityId, entry: InventoryEntryId) -> CommandDto {
    CommandDto::UseItem {
        entity,
        entry,
        expected_rev: None,
    }
}

/// Picks up half of the ammunition that was shot from an entry.
#[must_use]
#[inline]
pub const fn collect_ammunition_command(entity: EntityId, entry: InventoryEntryId) -> CommandDto {
    CommandDto::CollectAmmunition {
        entity,
        entry,
        expected_rev: None,
    }
}

/// Words of things that are gone once they are used.
const CONSUMABLES: [&str; 22] = [
    "acid",
    "alchemist",
    "ale",
    "antitoxin",
    "bearing",
    "caltrop",
    "candle",
    "chalk",
    "elixir",
    "food",
    "holy water",
    "incense",
    "oil",
    "philter",
    "piton",
    "poison",
    "potion",
    "ration",
    "scroll",
    "spike",
    "torch",
    "wine",
];

/// Whether an item looks like one that is gone once it is used, by its name.
#[must_use]
pub fn is_consumable(name: &str) -> bool {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphabetic()).collect();
    if words.iter().any(|word| ["case", "kit"].contains(word)) {
        return false;
    }
    CONSUMABLES.iter().any(|known| {
        if known.contains(' ') {
            return name.contains(known);
        }
        let mut singular = words
            .iter()
            .flat_map(|word| [Some(*word), word.strip_suffix('s'), word.strip_suffix("es")]);
        singular.any(|word| word == Some(*known))
    })
}

/// Builds an inventory removal command.
#[must_use]
#[inline]
pub fn remove_item_command(entity: EntityId, entry: InventoryEntryId) -> CommandDto {
    CommandDto::RemoveInventoryItem {
        entity,
        entry,
        expected_rev: None,
    }
}

/// The add-spell form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellDraft {
    /// Name snapshot; prefill from a search hit or type a homebrew name.
    pub name: String,
    /// The selected content reference, when the spell came from a source.
    pub reference: Option<RefId>,
    /// Level select value: `"unknown"`, `"0"` or `"1"` through `"9"`.
    pub level: String,
    /// Whether the spell starts prepared.
    pub prepared: bool,
    /// The target block; `None` creates a new block.
    pub block: Option<SpellcastingBlockId>,
    /// Source text for a new block.
    pub source: String,
    /// Ability for a new block.
    pub ability: Ability,
}

impl Default for SpellDraft {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            reference: None,
            level: "unknown".to_owned(),
            prepared: true,
            block: None,
            source: String::new(),
            ability: Ability::Intelligence,
        }
    }
}

impl SpellDraft {
    /// Builds an add-spell command for `entity`.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty, the level is invalid or a new
    /// block has no source.
    pub fn add_command(&self, entity: EntityId) -> Result<CommandDto, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("spell name is required".to_owned());
        }
        let level = parse_spell_level(&self.level)?;
        let placement = match self.block {
            Some(block) => SpellPlacementDto::Existing { block },
            None => {
                let source = self.source.trim();
                if source.is_empty() {
                    return Err("a new spellcasting block needs a source".to_owned());
                }
                SpellPlacementDto::New {
                    source: RefOrText::Text(source.to_owned()),
                    ability: self.ability,
                }
            }
        };
        Ok(CommandDto::AddSpell {
            entity,
            placement,
            spell: NewSpellDto {
                name: name.to_owned(),
                reference: self.reference.clone(),
                level,
                prepared: self.prepared,
            },
            expected_rev: None,
        })
    }
}

/// Reads a spell-level select value.
///
/// # Errors
///
/// A display message when the value is neither `"unknown"` nor `0` to `9`.
#[inline]
pub fn parse_spell_level(raw: &str) -> Result<Option<u8>, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "unknown" {
        return Ok(None);
    }
    let level = raw
        .parse::<u8>()
        .map_err(|_| "spell level must be between 0 and 9".to_owned())?;
    if level > 9 {
        return Err("spell level must be between 0 and 9".to_owned());
    }
    Ok(Some(level))
}

/// The select value for a stored spell level.
#[must_use]
#[inline]
pub fn spell_level_value(level: Option<u8>) -> String {
    level.map_or_else(|| "unknown".to_owned(), |level| level.to_string())
}

/// Builds a spell edit command, keeping the reference.
#[must_use]
#[inline]
pub fn edit_spell_command(
    entity: EntityId,
    spell: SpellEntryId,
    name: String,
    reference: Option<RefId>,
    level: Option<u8>,
    prepared: bool,
) -> CommandDto {
    CommandDto::EditSpell {
        entity,
        spell,
        name,
        reference,
        level,
        prepared,
        expected_rev: None,
    }
}

/// Builds a spell removal command.
#[must_use]
#[inline]
pub fn remove_spell_command(entity: EntityId, spell: SpellEntryId) -> CommandDto {
    CommandDto::RemoveSpell {
        entity,
        spell,
        expected_rev: None,
    }
}

/// The kind of slot tracker a form creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    /// A regular spell slot of the given level.
    SpellSlot {
        /// Spell level, 1 to 9.
        level: i32,
    },
    /// A warlock pact slot.
    PactSlot,
}

impl SlotKind {
    /// The stored resource kind.
    #[must_use]
    #[inline]
    pub fn resource_kind(self) -> ResourceKind {
        match self {
            Self::SpellSlot { level } => ResourceKind::SpellSlot { level },
            Self::PactSlot => ResourceKind::PactSlot,
        }
    }

    /// The display name a new tracker starts with.
    #[must_use]
    #[inline]
    pub fn name(self) -> String {
        match self {
            Self::SpellSlot { level } => format!("Level {level} slots"),
            Self::PactSlot => "Pact slots".to_owned(),
        }
    }

    /// The recharge trigger a new tracker starts with.
    #[must_use]
    #[inline]
    pub fn recharge(self) -> Recharge {
        match self {
            Self::SpellSlot { .. } => Recharge::Long,
            Self::PactSlot => Recharge::Short,
        }
    }
}

/// The add-slot-tracker form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotDraft {
    /// Spell slot or pact slot.
    pub kind: SlotKind,
    /// Maximum as entered.
    pub max: String,
    /// Current value as entered.
    pub current: String,
    /// Recharge trigger.
    pub recharge: Recharge,
}

impl Default for SlotDraft {
    #[inline]
    fn default() -> Self {
        Self {
            kind: SlotKind::SpellSlot { level: 1 },
            max: "1".to_owned(),
            current: "1".to_owned(),
            recharge: Recharge::Long,
        }
    }
}

impl SlotDraft {
    /// Builds an add-resource command for `entity`.
    ///
    /// # Errors
    ///
    /// A display message when the level, maximum or current value is invalid.
    pub fn add_command(&self, entity: EntityId) -> Result<CommandDto, String> {
        let kind = self.kind.resource_kind();
        if let ResourceKind::SpellSlot { level } = kind
            && !(1..=9).contains(&level)
        {
            return Err("spell level must be between 1 and 9".to_owned());
        }
        let max = parse_resource_max(&self.max)?;
        let current = parse_resource_current(&self.current)?;
        Ok(CommandDto::AddResource {
            entity,
            name: self.kind.name(),
            kind,
            max: Formula::Const(max),
            current: Some(current),
            recharge: self.recharge,
            expected_rev: None,
        })
    }
}

/// Builds an edit-resource command for a slot tracker.
///
/// `None` leaves the maximum unchanged. The form omits one it cannot show, so
/// that it survives an edit of the recharge trigger.
#[must_use]
#[inline]
pub fn edit_slot_command(
    entity: EntityId,
    resource: ResourceId,
    max: Option<Formula>,
    recharge: Recharge,
) -> CommandDto {
    CommandDto::EditResource {
        entity,
        resource,
        name: None,
        max,
        current: None,
        recharge: Some(recharge),
        expected_rev: None,
    }
}

/// Reads a written maximum of a tracker.
///
/// # Errors
///
/// A display message when it is no whole number or out of range.
pub(crate) fn parse_resource_max(raw: &str) -> Result<i32, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "maximum must be a whole number".to_owned())?;
    if !(0..=1_000_000).contains(&value) {
        return Err("maximum must be between 0 and 1000000".to_owned());
    }
    Ok(value)
}

fn parse_resource_current(raw: &str) -> Result<i32, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "current value must be a whole number".to_owned())?;
    if !(0..=1_000_000).contains(&value) {
        return Err("current value must be between 0 and 1000000".to_owned());
    }
    Ok(value)
}

/// Builds a resource removal command.
#[must_use]
#[inline]
pub fn remove_resource_command(entity: EntityId, resource: ResourceId) -> CommandDto {
    CommandDto::RemoveResource {
        entity,
        resource,
        expected_rev: None,
    }
}

/// The form label for a recharge trigger.
#[must_use]
#[inline]
pub fn recharge_label(recharge: Recharge) -> &'static str {
    match recharge {
        Recharge::Short => "short rest",
        Recharge::Long => "long rest",
        Recharge::Dawn => "dawn",
        Recharge::Manual => "manual",
        Recharge::Never => "never",
    }
}

/// Reads a recharge form value.
#[must_use]
#[inline]
pub fn parse_recharge(value: &str) -> Option<Recharge> {
    match value {
        "short" => Some(Recharge::Short),
        "long" => Some(Recharge::Long),
        "dawn" => Some(Recharge::Dawn),
        "manual" => Some(Recharge::Manual),
        "never" => Some(Recharge::Never),
        _ => None,
    }
}

/// Builds an initiative-value command for one participant.
///
/// `hidden` is the DM's choice whether players see the entry; `None` keeps it.
///
/// # Errors
///
/// A display message when the value is not a whole number.
#[inline]
pub fn set_initiative_command(
    entity: EntityId,
    raw: &str,
    hidden: Option<bool>,
) -> Result<CommandDto, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "initiative must be a whole number".to_owned())?;
    Ok(CommandDto::SetInitiative {
        entity,
        value,
        hidden,
    })
}

/// The initiative that somebody typed for `name`; `None` leaves it to the app,
/// which only happens when `rolls` allows it.
///
/// # Errors
///
/// A display message when the box is empty and nobody asked for a roll, or when
/// it holds no whole number.
pub fn typed_initiative(raw: &str, rolls: bool, name: &str) -> Result<Option<i32>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return if rolls {
            Ok(None)
        } else {
            Err(format!(
                "type the initiative of {name}, or let the app roll it"
            ))
        };
    }
    raw.parse()
        .map(Some)
        .map_err(|_| format!("the initiative of {name} is not a whole number"))
}

/// What a person typed for a die with `sides`.
///
/// # Errors
///
/// A display message when the die cannot show that.
pub fn die_shows(sides: i32, raw: &str) -> Result<i32, String> {
    let number = raw.trim().parse::<i32>().ok();
    number
        .filter(|number| (1..=sides).contains(number))
        .ok_or_else(|| format!("a d{sides} shows 1 to {sides}"))
}

/// Builds a participant-removal command.
#[must_use]
#[inline]
pub fn remove_initiative_command(entity: EntityId) -> CommandDto {
    CommandDto::RemoveInitiative { entity }
}

/// Builds a command that starts or advances the round.
#[must_use]
#[inline]
pub const fn advance_initiative_command() -> CommandDto {
    CommandDto::AdvanceInitiative
}

/// Builds a command that ends the turn of one participant.
#[must_use]
#[inline]
pub const fn end_turn_command(entity: EntityId) -> CommandDto {
    CommandDto::EndTurn { entity }
}

/// Builds a command that writes down how much of a turn is used.
#[must_use]
#[inline]
pub const fn set_turn_use_command(entity: EntityId, part: TurnPart, tally: Tally) -> CommandDto {
    CommandDto::SetTurnUse {
        entity,
        part,
        tally,
    }
}

/// Builds the command of the DM that goes on in a battle, from the turn that
/// the page shows. If a player ended that turn a moment ago, nobody is skipped.
#[must_use]
#[inline]
pub const fn next_turn_command(current: Option<EntityId>) -> CommandDto {
    match current {
        Some(entity) => end_turn_command(entity),
        None => advance_initiative_command(),
    }
}

/// Builds a command that selects one participant's turn.
#[must_use]
#[inline]
pub fn set_initiative_turn_command(entity: EntityId) -> CommandDto {
    CommandDto::SetInitiativeTurn { entity }
}

/// Builds a command that empties the initiative order.
#[must_use]
#[inline]
pub const fn clear_initiative_command() -> CommandDto {
    CommandDto::ClearInitiative
}

/// The units offered by the clock form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockUnit {
    /// Seconds.
    Seconds,
    /// Rounds of a battle.
    Rounds,
    /// Minutes.
    Minutes,
    /// Hours.
    Hours,
    /// Days.
    Days,
}

impl ClockUnit {
    /// The value used by the form select.
    #[must_use]
    #[inline]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Seconds => "seconds",
            Self::Rounds => "rounds",
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
        }
    }

    /// Reads a form value.
    #[must_use]
    #[inline]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "seconds" => Some(Self::Seconds),
            "rounds" => Some(Self::Rounds),
            "minutes" => Some(Self::Minutes),
            "hours" => Some(Self::Hours),
            "days" => Some(Self::Days),
            _ => None,
        }
    }

    /// Seconds in one unit.
    #[must_use]
    #[inline]
    pub const fn seconds(self) -> i64 {
        match self {
            Self::Seconds => 1,
            Self::Rounds => localtt_core::types::SECONDS_PER_ROUND,
            Self::Minutes => 60,
            Self::Hours => 3_600,
            Self::Days => 86_400,
        }
    }
}

/// Builds a clock-advance command.
///
/// # Errors
///
/// A display message when the amount is not a whole number, is zero, or the
/// converted value overflows.
#[inline]
pub fn advance_clock_command(amount: &str, unit: ClockUnit) -> Result<CommandDto, String> {
    let amount = amount
        .trim()
        .parse::<i64>()
        .map_err(|_| "clock advance must be a whole number".to_owned())?;
    let seconds = amount
        .checked_mul(unit.seconds())
        .ok_or_else(|| "clock advance is too large".to_owned())?;
    if seconds == 0 {
        return Err("clock advance must not be zero".to_owned());
    }
    Ok(CommandDto::AdvanceClock {
        by_seconds: seconds,
    })
}

/// Builds a rest of `hours` for everyone in `entities`; with `rations`, each
/// character eats one on a long rest.
///
/// # Errors
///
/// A display message when the hours are not a whole number above zero, or are
/// too large.
pub fn rest_command(
    rest: RestKind,
    hours: &str,
    entities: Vec<EntityId>,
    rations: bool,
) -> Result<CommandDto, String> {
    let hours = hours
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|hours| *hours > 0)
        .ok_or_else(|| "a rest takes at least one whole hour".to_owned())?;
    let advance_seconds = hours
        .checked_mul(ClockUnit::Hours.seconds())
        .ok_or_else(|| "that rest is too long".to_owned())?;
    Ok(CommandDto::Rest {
        rest,
        entities,
        advance_seconds,
        rations: rations && rest == RestKind::Long,
    })
}

/// Builds a leg of travel for everyone in `entities`. `saves` is what the DM
/// wrote instead of the saves that the hours ask for.
///
/// # Errors
///
/// A display message when the hours are not a whole number from 1 to 24, or the
/// saves not one from 0 to the hours.
pub fn travel_command(
    hours: &str,
    entities: Vec<EntityId>,
    saves: Option<&str>,
) -> Result<CommandDto, String> {
    let hours = travel_hours(hours)
        .ok_or_else(|| "a leg of travel takes 1 to 24 whole hours".to_owned())?;
    let saves = saves
        .map(|saves| {
            let count = saves.trim().parse::<u32>().ok();
            count
                .filter(|count| *count <= hours)
                .ok_or_else(|| format!("{hours} hours take 0 to {hours} saves"))
        })
        .transpose()?;
    Ok(CommandDto::Travel {
        entities,
        hours,
        saves,
    })
}

/// The hours of a leg as entered; `None` when they make no sense.
#[must_use]
pub fn travel_hours(entered: &str) -> Option<u32> {
    let hours = entered.trim().parse::<u32>().ok()?;
    (1..=24).contains(&hours).then_some(hours)
}

/// Builds a dice-roll command; no audience means the campaign default.
///
/// # Errors
///
/// A display message when the expression is empty or invalid.
#[inline]
pub fn roll_command(
    expression: &str,
    entity: Option<EntityId>,
    audience: Option<Audience>,
) -> Result<CommandDto, String> {
    let expression = expression.trim();
    if expression.is_empty() {
        return Err("roll expression is required".to_owned());
    }
    let expr = parse_dice(expression)?;
    Ok(CommandDto::Roll {
        entity,
        spec: RollSpecDto::Expression { expr, target: None },
        audience,
        ammunition: None,
    })
}

/// Parses an inventory quantity.
///
/// # Errors
///
/// A display message when the value is not a whole number or is out of range.
#[inline]
pub fn parse_quantity(raw: &str) -> Result<i32, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "quantity must be a whole number".to_owned())?;
    if !(0..=1_000_000).contains(&value) {
        return Err("quantity must be between 0 and 1000000".to_owned());
    }
    Ok(value)
}

/// Parses a non-negative command amount.
///
/// # Errors
///
/// A display message when the value is not a whole number or is out of range.
#[inline]
pub fn parse_amount(raw: &str) -> Result<i32, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| "amount must be a whole number".to_owned())?;
    if !(0..=1_000_000).contains(&value) {
        return Err("amount must be between 0 and 1000000".to_owned());
    }
    Ok(value)
}

/// Reads an inventory-state form value.
#[must_use]
#[inline]
pub fn parse_item_state(value: &str) -> Option<ItemState> {
    match value {
        "carried" => Some(ItemState::Carried),
        "equipped" => Some(ItemState::Equipped),
        "both hands" => Some(ItemState::BothHands),
        "stowed" => Some(ItemState::Stowed),
        _ => None,
    }
}

fn inline_item(name: &str) -> InlineItem {
    InlineItem {
        name: name.to_owned(),
        description: String::new(),
        kind: ItemKind::Gear,
        requires_attunement: false,
        weight_oz: None,
        value: None,
        properties: None,
        modifiers: Vec::new(),
        resource: None,
        ext: Ext::new(),
    }
}

pub(crate) fn parse_number(raw: &str, label: &str, min: i32, max: i32) -> Result<i32, String> {
    let value = raw
        .trim()
        .parse::<i32>()
        .map_err(|_| format!("{label} must be a whole number"))?;
    if !(min..=max).contains(&value) {
        return Err(format!("{label} must be between {min} and {max}"));
    }
    Ok(value)
}

fn parse_abilities(raw: &str) -> Result<Abilities, String> {
    let values = if raw.trim().eq_ignore_ascii_case("standard") {
        vec![15, 14, 13, 12, 10, 8]
    } else {
        raw.split(|character: char| character == ',' || character.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| {
                part.parse::<i32>()
                    .map_err(|_| "abilities must be six whole numbers".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    if values.len() != 6 {
        return Err("abilities must be six scores, for example 15,14,13,12,10,8".to_owned());
    }
    if values.iter().any(|value| !(1..=30).contains(value)) {
        return Err("ability scores must be between 1 and 30".to_owned());
    }
    Ok(Abilities {
        strength: values[0],
        dexterity: values[1],
        constitution: values[2],
        intelligence: values[3],
        wisdom: values[4],
        charisma: values[5],
    })
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Namespace, RulesetId, WeaponProperties};

    use super::*;

    fn ids() -> (PlayerId, RulesetId) {
        (
            PlayerId::new(),
            RulesetId::parse("5e-2014").expect("a valid ruleset"),
        )
    }

    #[test]
    fn giving_needs_at_least_one() {
        let entity = EntityId::new();
        let mut draft = ItemDraft {
            name: "Torch".to_owned(),
            qty: "0".to_owned(),
            ..ItemDraft::default()
        };
        assert!(draft.give_command(entity).is_err());

        draft.qty = "2".to_owned();
        assert_eq!(draft.give_command(entity), draft.add_command(entity));
    }

    #[test]
    fn an_unidentified_item_sends_its_look_and_needs_a_name() {
        let entity = EntityId::new();
        let mut draft = ItemDraft {
            name: "Ring of Protection".to_owned(),
            unidentified: true,
            ..ItemDraft::default()
        };
        assert!(draft.add_command(entity).is_err());

        draft.look.name = " Plain ring ".to_owned();
        let Ok(CommandDto::AddInventoryItem { unidentified, .. }) = draft.add_command(entity)
        else {
            panic!("an add command");
        };
        assert_eq!(unidentified.expect("a look").name, "Plain ring");

        draft.unidentified = false;
        let Ok(CommandDto::AddInventoryItem { unidentified, .. }) = draft.add_command(entity)
        else {
            panic!("an add command");
        };
        assert_eq!(unidentified, None, "an unticked box sends nothing");
    }

    #[test]
    fn a_pack_suggests_the_look() {
        let ext = Ext::from([(
            Namespace::parse("src.pack").expect("a literal namespace"),
            serde_json::json!({"unidentified": {"name": "Plain ring"}}),
        )]);

        assert_eq!(pack_look(&ext).expect("a look").name, "Plain ring");
        assert_eq!(pack_look(&Ext::default()), None);
    }

    #[test]
    fn sharing_changes_one_player_and_keeps_the_rest() {
        let (alex, bea) = (PlayerId::new(), PlayerId::new());

        let one = share_with(&[], alex, Some(AclLevel::Read));
        let both = share_with(&one, bea, Some(AclLevel::Write));
        let raised = share_with(&both, alex, Some(AclLevel::Write));
        let withdrawn = share_with(&raised, bea, None);

        assert_eq!(shared_level(&both, alex), Some(AclLevel::Read));
        assert_eq!(shared_level(&both, bea), Some(AclLevel::Write));
        assert_eq!(raised.len(), 2);
        assert_eq!(shared_level(&withdrawn, alex), Some(AclLevel::Write));
        assert_eq!(shared_level(&withdrawn, bea), None);
    }

    #[test]
    fn the_chest_starts_empty() {
        let (actor, ruleset) = ids();
        let CommandDto::CreateEntity { entity } =
            chest_command(actor, &ruleset).expect("the chest builds")
        else {
            panic!("a chest is a create command");
        };
        assert_eq!(
            (entity.kind(), entity.ruleset()),
            (EntityKind::Chest, &ruleset)
        );
        let AnyEntity::Statblock(block) = entity.as_ref() else {
            panic!("a chest has a statblock body");
        };
        assert!(block.body.inventory.is_empty());
    }

    #[test]
    fn a_character_draft_builds_a_player_character() {
        let (actor, ruleset) = ids();
        let draft = CharacterDraft {
            name: "Aria".to_owned(),
            class: "Ranger".to_owned(),
            class_link: None,
            level: "3".to_owned(),
            max_hp: "24".to_owned(),
            abilities: "12,14,13,10,15,8".to_owned(),
            ..CharacterDraft::default()
        };

        let CommandDto::CreateEntity { entity } =
            draft.command(actor, &ruleset).expect("the draft is valid")
        else {
            panic!("a character is a create command");
        };
        assert_eq!(entity.kind(), EntityKind::Pc);
        assert_eq!(entity.name(), "Aria");
        assert_eq!(entity.owner(), actor);
        assert_eq!(entity.ruleset(), &ruleset);
        assert_eq!(entity.rev(), 0);
        let AnyEntity::Statblock(block) = entity.as_ref() else {
            panic!("a character has a statblock body");
        };
        assert_eq!(block.body.hp.max, 24);
        assert_eq!(block.body.abilities.strength, 12);
        assert_eq!(block.body.levels[0].level, 3);
        assert_eq!(
            block.body.levels[0].class,
            RefOrText::Text("Ranger".to_owned())
        );
    }

    #[test]
    fn a_player_with_a_paper_sheet_needs_no_class() {
        let (actor, ruleset) = ids();
        let draft = CharacterDraft {
            name: "Borin".to_owned(),
            max_hp: "31".to_owned(),
            ac: "18".to_owned(),
            passive: " 13 ".to_owned(),
            ..CharacterDraft::default()
        };

        let command = draft.command(actor, &ruleset);

        let Ok(CommandDto::CreateEntity { entity }) = command else {
            panic!("the draft is valid");
        };
        let AnyEntity::Statblock(borin) = *entity else {
            panic!("a character has a sheet");
        };
        assert_eq!(borin.body.hp.current, 31);
        let written = |key| {
            let key = stat_key(key).expect("the key parses");
            borin.body.overrides.get(&key)
        };
        assert_eq!(written("ac"), Some(&OverrideValue::Int(18)));
        assert_eq!(written("passive.perception"), Some(&OverrideValue::Int(13)));

        let wrong = CharacterDraft {
            ac: "high".to_owned(),
            ..draft
        };
        assert!(wrong.command(actor, &ruleset).is_err());
    }

    #[test]
    fn a_character_draft_rejects_bad_fields() {
        let (actor, ruleset) = ids();
        let mut draft = CharacterDraft::default();
        assert_eq!(
            draft.command(actor, &ruleset),
            Err("name is required".to_owned())
        );

        draft.name = "Aria".to_owned();
        draft.level = "21".to_owned();
        assert_eq!(
            draft.command(actor, &ruleset),
            Err("level must be between 1 and 20".to_owned())
        );

        draft.level = "1".to_owned();
        draft.abilities = "1,2,3".to_owned();
        assert_eq!(
            draft.command(actor, &ruleset),
            Err("abilities must be six scores, for example 15,14,13,12,10,8".to_owned())
        );
    }

    #[test]
    fn a_handout_carries_text_or_an_item() {
        let (actor, ruleset) = ids();
        let content_of = |command: Result<CommandDto, String>| {
            let command = command.expect("it builds");
            let CommandDto::CreateEntity { entity } = command else {
                panic!("a handout is a create command");
            };
            let name = entity.name().to_owned();
            let AnyEntity::Handout(handout) = *entity else {
                panic!("a handout has a handout body");
            };
            (name, handout.body.content)
        };
        let mut page = PageDraft {
            name: "A note".to_owned(),
            text: "Meet at dusk.".to_owned(),
            letter: true,
            readers: vec![actor],
        };
        assert_eq!(
            content_of(page.command(actor, &ruleset)),
            (
                "A note".to_owned(),
                HandoutContent::Text {
                    text: "Meet at dusk.".to_owned()
                }
            )
        );
        page.letter = false;
        let Ok(CommandDto::CreateEntity { entity }) = page.command(actor, &ruleset) else {
            panic!("a page is a create command");
        };
        let AnyEntity::Note(note) = *entity else {
            panic!("a plain page is a note");
        };
        assert_eq!(shared_level(&note.acl, actor), Some(AclLevel::Read));
        page.text = " ".to_owned();
        assert!(page.command(actor, &ruleset).is_err());

        let untitled = LootDraft::default();
        let mut ring = ItemDraft::default();
        let id = RefId::parse("srd2014:item/ring-of-protection").expect("a literal id");
        ring.pick(id.clone(), "Ring of Protection".to_owned());
        ring.qty = "2".to_owned();
        let (name, content) = content_of(untitled.command(&ring, actor, &ruleset));
        assert_eq!(name, "Ring of Protection");
        let HandoutContent::Loot { item, qty, .. } = content else {
            panic!("an item handout holds loot");
        };
        assert_eq!((item, qty), (referenced_item("Ring of Protection", &id), 2));

        ring.unidentified = true;
        ring.look.name = "Plain ring".to_owned();
        let (name, _) = content_of(untitled.command(&ring, actor, &ruleset));
        assert_eq!(name, "Plain ring", "the title must not give it away");

        ring.qty = "0".to_owned();
        assert!(untitled.command(&ring, actor, &ruleset).is_err());
    }

    #[test]
    fn a_magic_bonus_copies_the_picked_item() {
        let blade = |bonus| InlineItem {
            properties: Some(ItemProperties::Weapon(WeaponProperties {
                category: None,
                damage: None,
                damage_type: None,
                range_ft: None,
                versatile_damage: None,
                tags: Vec::new(),
                bonus,
            })),
            ..inline_item("Blade")
        };
        let mut draft = ItemDraft::default();
        draft.pick(
            RefId::parse("srd2014:item/blade").expect("a literal id"),
            "Blade".to_owned(),
        );
        draft.base = Some(blade(0));
        assert!(matches!(draft.item(), Ok(InventoryItem::Ref(_))));

        draft.plus = "2".to_owned();
        assert_eq!(
            draft.item(),
            Ok(InventoryItem::Inline(InlineItem {
                name: "Blade +2".to_owned(),
                ..blade(2)
            }))
        );

        draft.unlink();
        draft.text = " Sharp. ".to_owned();
        let Ok(InventoryItem::Inline(own)) = draft.item() else {
            panic!("an item written by hand");
        };
        assert_eq!((own.description.as_str(), own.properties), ("Sharp.", None));
    }

    #[test]
    fn a_picked_class_stays_linked_while_its_name_does() {
        let (actor, ruleset) = ids();
        let link = ContentRef {
            id: RefId::parse("srd2014:class/paladin").expect("a literal reference"),
            name: "Paladin".to_owned(),
        };
        let class_of = |class: &str| {
            let draft = CharacterDraft {
                name: "Tess".to_owned(),
                class: class.to_owned(),
                class_link: Some(link.clone()),
                ..CharacterDraft::default()
            };
            let linked = draft.linked();
            let Ok(CommandDto::CreateEntity { entity }) = draft.command(actor, &ruleset) else {
                panic!("the draft creates a character");
            };
            let AnyEntity::Statblock(statblock) = *entity else {
                panic!("a character is a statblock");
            };
            (linked, statblock.body.levels[0].class.clone())
        };

        assert_eq!(class_of(" Paladin "), (true, RefOrText::Ref(link.clone())));
        assert_eq!(
            class_of("Gunslinger"),
            (false, RefOrText::Text("Gunslinger".to_owned()))
        );
    }

    #[test]
    fn matches_look_at_names_only() {
        let hit = |namespace: &str, name: &str| ContentSummaryDto {
            id: RefId::parse(&format!("{namespace}:class/{}", name.to_lowercase()))
                .expect("a literal reference"),
            kind: localtt_protocol::ContentKindDto::Class,
            name: name.to_owned(),
        };
        let hits = vec![
            hit("srd2014", "Wizard"),
            hit("srd2014", "Fighter"),
            hit("pack.home", "wizard"),
        ];

        let found = name_matches(" WIZ", hits);

        assert_eq!(found.len(), 2);
        assert!(same_name(&found[0], &found[1]));
    }

    #[test]
    fn items_validate_quantity_and_carry_a_state() {
        let entity = EntityId::new();
        let draft = ItemDraft {
            name: "Rope".to_owned(),
            qty: "2".to_owned(),
            state: ItemState::Equipped,
            ..ItemDraft::default()
        };
        let CommandDto::AddInventoryItem {
            entity: target,
            item,
            qty,
            state,
            ..
        } = draft.add_command(entity).expect("the item builds")
        else {
            panic!("an item add command");
        };
        assert_eq!(target, entity);
        assert_eq!(qty, 2);
        assert_eq!(state, ItemState::Equipped);
        assert_eq!(crate::format::item_name(&item), "Rope");
        assert!(matches!(item.as_ref(), InventoryItem::Inline(_)));

        assert_eq!(
            ItemDraft {
                name: "Rope".to_owned(),
                qty: "many".to_owned(),
                state: ItemState::Carried,
                ..ItemDraft::default()
            }
            .add_command(entity),
            Err("quantity must be a whole number".to_owned())
        );
        assert_eq!(
            ItemDraft {
                name: "Rope".to_owned(),
                qty: "1000001".to_owned(),
                state: ItemState::Carried,
                ..ItemDraft::default()
            }
            .add_command(entity),
            Err("quantity must be between 0 and 1000000".to_owned())
        );
    }

    #[test]
    fn a_selected_reference_becomes_a_content_link() {
        let entity = EntityId::new();
        let reference = RefId::parse("fixture:item/longsword").expect("a literal reference");
        let draft = ItemDraft {
            name: " Longsword ".to_owned(),
            reference: Some(reference.clone()),
            ..ItemDraft::default()
        };

        let CommandDto::AddInventoryItem { item, .. } =
            draft.add_command(entity).expect("the item builds")
        else {
            panic!("an item add command");
        };
        let InventoryItem::Ref(content) = item.as_ref() else {
            panic!("a selected reference stays a reference");
        };
        assert_eq!(content.id, reference);
        assert_eq!(content.name, "Longsword");
    }

    #[test]
    fn rolls_use_the_engine_grammar() {
        let entity = EntityId::new();
        let CommandDto::Roll {
            entity: target,
            spec,
            ..
        } = roll_command("1d20+3", Some(entity), None).expect("the roll parses")
        else {
            panic!("a roll command");
        };
        assert_eq!(target, Some(entity));
        assert!(matches!(spec, RollSpecDto::Expression { .. }));

        assert_eq!(
            roll_command("", None, None),
            Err("roll expression is required".to_owned())
        );
        assert!(roll_command("not dice", None, None).is_err());
    }

    #[test]
    fn clock_units_convert_and_overflow_is_rejected() {
        assert_eq!(
            advance_clock_command("2", ClockUnit::Hours),
            Ok(CommandDto::AdvanceClock { by_seconds: 7_200 })
        );
        assert_eq!(
            advance_clock_command("0", ClockUnit::Minutes),
            Err("clock advance must not be zero".to_owned())
        );
        assert_eq!(
            advance_clock_command("9223372036854775807", ClockUnit::Days),
            Err("clock advance is too large".to_owned())
        );
    }

    #[test]
    fn consumables_are_known_by_their_name() {
        for name in [
            "Torches",
            "Rations (1 day)",
            "Potion of Healing",
            "Lamp Oil (flask)",
            "Holy Water (flask)",
            "Alchemist's Fire (flask)",
            "Ball bearings (bag of 1000)",
        ] {
            assert!(is_consumable(name), "{name}");
        }
        for name in [
            "Rope",
            "Waterskin",
            "Case, Map or Scroll",
            "Poisoner's Kit",
            "Scale Mail",
        ] {
            assert!(!is_consumable(name), "{name}");
        }
    }

    #[test]
    fn a_leg_takes_a_day_at_most_and_one_save_per_hour() {
        let aria = EntityId::new();
        let leg = |hours, saves| travel_command(hours, vec![aria], saves);
        let expected = |saves| {
            Ok(CommandDto::Travel {
                entities: vec![aria],
                hours: 10,
                saves,
            })
        };

        assert_eq!(leg(" 10 ", None), expected(None));
        assert_eq!(leg("10", Some(" 0 ")), expected(Some(0)));
        for (hours, saves) in [
            ("0", None),
            ("25", None),
            ("1.5", None),
            ("", None),
            ("10", Some("11")),
            ("10", Some("")),
        ] {
            assert!(leg(hours, saves).is_err(), "{hours} hours, {saves:?} saves");
        }
    }

    #[test]
    fn a_rest_takes_whole_hours() {
        let aria = EntityId::new();
        assert_eq!(
            rest_command(RestKind::Long, " 8 ", vec![aria], true),
            Ok(CommandDto::Rest {
                rest: RestKind::Long,
                entities: vec![aria],
                advance_seconds: 28_800,
                rations: true,
            })
        );
        assert!(
            matches!(
                rest_command(RestKind::Short, "1", vec![aria], true),
                Ok(CommandDto::Rest { rations: false, .. })
            ),
            "nobody eats on a short rest"
        );
        for hours in ["", "0", "-1", "1.5", "9223372036854775807"] {
            assert!(
                rest_command(RestKind::Short, hours, vec![aria], false).is_err(),
                "{hours} hours"
            );
        }
    }

    #[test]
    fn clock_units_and_item_states_round_trip() {
        assert_eq!(ClockUnit::parse("days"), Some(ClockUnit::Days));
        assert_eq!(ClockUnit::Days.seconds(), 86_400);
        assert_eq!(ClockUnit::parse("rounds"), Some(ClockUnit::Rounds));
        assert_eq!(ClockUnit::Rounds.seconds(), 6);
        assert_eq!(ClockUnit::parse("nope"), None);
        assert_eq!(parse_item_state("equipped"), Some(ItemState::Equipped));
        assert_eq!(parse_item_state("nope"), None);
        assert_eq!(parse_amount("12"), Ok(12));
        assert_eq!(
            parse_amount("1000001"),
            Err("amount must be between 0 and 1000000".to_owned())
        );
    }

    #[test]
    fn an_initiative_is_asked_for_unless_the_app_may_roll() {
        assert_eq!(typed_initiative(" 14 ", false, "Aria"), Ok(Some(14)));
        assert_eq!(typed_initiative("14", true, "Aria"), Ok(Some(14)));
        assert_eq!(typed_initiative(" ", true, "Aria"), Ok(None));
        for (raw, rolls) in [("", false), ("fast", false), ("fast", true)] {
            let refused = typed_initiative(raw, rolls, "Aria");
            assert!(
                refused.is_err_and(|message| message.contains("Aria")),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_die_shows_one_of_its_sides() {
        for (raw, shown) in [
            ("1", Some(1)),
            (" 8 ", Some(8)),
            ("9", None),
            ("0", None),
            ("", None),
        ] {
            assert_eq!(die_shows(8, raw).ok(), shown, "{raw}");
        }
        assert_eq!(die_shows(8, "9"), Err("a d8 shows 1 to 8".to_owned()));
    }

    #[test]
    fn initiative_commands_carry_the_entity_and_value() {
        let entity = EntityId::new();
        assert_eq!(
            set_initiative_command(entity, " 17 ", Some(true)),
            Ok(CommandDto::SetInitiative {
                entity,
                value: 17,
                hidden: Some(true)
            })
        );
        assert_eq!(
            set_initiative_command(entity, "high", None),
            Err("initiative must be a whole number".to_owned())
        );
        assert!(matches!(
            remove_initiative_command(entity),
            CommandDto::RemoveInitiative { entity: actual } if actual == entity
        ));
        assert!(matches!(
            set_initiative_turn_command(entity),
            CommandDto::SetInitiativeTurn { entity: actual } if actual == entity
        ));
        assert!(matches!(
            next_turn_command(None),
            CommandDto::AdvanceInitiative
        ));
        assert!(matches!(
            next_turn_command(Some(entity)),
            CommandDto::EndTurn { entity: actual } if actual == entity
        ));
        let tally = Tally { used: 1, of: 1 };
        assert!(matches!(
            set_turn_use_command(entity, TurnPart::Reaction, tally),
            CommandDto::SetTurnUse { part: TurnPart::Reaction, tally: written, .. }
                if written == tally
        ));
        assert!(matches!(
            clear_initiative_command(),
            CommandDto::ClearInitiative
        ));
    }

    #[test]
    fn edit_and_remove_commands_keep_the_entry_id() {
        let entity = EntityId::new();
        let entry = InventoryEntryId::new();
        assert!(matches!(
            edit_item_command(entity, entry, 2, ItemState::Stowed, true, "bag".to_owned()),
            CommandDto::EditInventoryItem { entry: actual, qty: Some(2), .. } if actual == entry
        ));
        assert!(matches!(
            remove_item_command(entity, entry),
            CommandDto::RemoveInventoryItem { entry: actual, .. } if actual == entry
        ));
    }

    #[test]
    fn spell_levels_parse_to_unknown_cantrip_or_leveled() {
        assert_eq!(parse_spell_level("unknown"), Ok(None));
        assert_eq!(parse_spell_level(""), Ok(None));
        assert_eq!(parse_spell_level("0"), Ok(Some(0)));
        assert_eq!(parse_spell_level("9"), Ok(Some(9)));
        assert_eq!(
            parse_spell_level("10"),
            Err("spell level must be between 0 and 9".to_owned())
        );
        assert_eq!(
            parse_spell_level("fire"),
            Err("spell level must be between 0 and 9".to_owned())
        );
        assert_eq!(spell_level_value(None), "unknown");
        assert_eq!(spell_level_value(Some(0)), "0");
        assert_eq!(spell_level_value(Some(3)), "3");
    }

    #[test]
    fn spell_drafts_need_a_name_and_a_new_block_source() {
        let entity = EntityId::new();
        assert_eq!(
            SpellDraft::default().add_command(entity),
            Err("spell name is required".to_owned())
        );

        let draft = SpellDraft {
            name: "Shield".to_owned(),
            block: None,
            source: "  ".to_owned(),
            ..SpellDraft::default()
        };
        assert_eq!(
            draft.add_command(entity),
            Err("a new spellcasting block needs a source".to_owned())
        );
    }

    #[test]
    fn spell_drafts_build_add_edit_and_remove_commands() {
        let entity = EntityId::new();
        let block = SpellcastingBlockId::new();
        let reference = RefId::parse("srd2014:spell/fireball").expect("a spell reference");
        let draft = SpellDraft {
            name: " Fireball ".to_owned(),
            reference: Some(reference.clone()),
            level: "3".to_owned(),
            prepared: true,
            block: Some(block),
            source: String::new(),
            ability: Ability::Intelligence,
        };
        let CommandDto::AddSpell {
            entity: actual,
            placement,
            spell,
            expected_rev,
        } = draft.add_command(entity).expect("the draft is valid")
        else {
            panic!("an add-spell command");
        };
        assert_eq!(actual, entity);
        assert_eq!(placement, SpellPlacementDto::Existing { block });
        assert_eq!(spell.name, "Fireball");
        assert_eq!(spell.reference, Some(reference));
        assert_eq!(spell.level, Some(3));
        assert!(spell.prepared);
        assert_eq!(expected_rev, None);

        let draft = SpellDraft {
            name: "Shield".to_owned(),
            level: "1".to_owned(),
            prepared: false,
            block: None,
            source: " Wizard ".to_owned(),
            ability: Ability::Intelligence,
            ..SpellDraft::default()
        };
        let CommandDto::AddSpell {
            placement, spell, ..
        } = draft.add_command(entity).expect("the draft is valid")
        else {
            panic!("an add-spell command");
        };
        assert_eq!(
            placement,
            SpellPlacementDto::New {
                source: RefOrText::Text("Wizard".to_owned()),
                ability: Ability::Intelligence,
            }
        );
        assert!(!spell.prepared);

        let spell_id = SpellEntryId::new();
        assert_eq!(
            edit_spell_command(entity, spell_id, "Fireball".to_owned(), None, Some(3), true),
            CommandDto::EditSpell {
                entity,
                spell: spell_id,
                name: "Fireball".to_owned(),
                reference: None,
                level: Some(3),
                prepared: true,
                expected_rev: None,
            }
        );
        assert_eq!(
            remove_spell_command(entity, spell_id),
            CommandDto::RemoveSpell {
                entity,
                spell: spell_id,
                expected_rev: None,
            }
        );
    }

    #[test]
    fn slot_drafts_build_add_edit_and_remove_commands() {
        let entity = EntityId::new();
        let draft = SlotDraft {
            kind: SlotKind::SpellSlot { level: 3 },
            max: "2".to_owned(),
            current: "1".to_owned(),
            recharge: Recharge::Long,
        };
        assert_eq!(
            draft.add_command(entity),
            Ok(CommandDto::AddResource {
                entity,
                name: "Level 3 slots".to_owned(),
                kind: ResourceKind::SpellSlot { level: 3 },
                max: Formula::Const(2),
                current: Some(1),
                recharge: Recharge::Long,
                expected_rev: None,
            })
        );
        assert_eq!(
            SlotDraft {
                kind: SlotKind::SpellSlot { level: 10 },
                ..SlotDraft::default()
            }
            .add_command(entity),
            Err("spell level must be between 1 and 9".to_owned())
        );
        let resource = ResourceId::new();
        assert_eq!(
            edit_slot_command(entity, resource, Some(Formula::Const(3)), Recharge::Short),
            CommandDto::EditResource {
                entity,
                resource,
                name: None,
                max: Some(Formula::Const(3)),
                current: None,
                recharge: Some(Recharge::Short),
                expected_rev: None,
            }
        );
        assert_eq!(
            edit_slot_command(entity, resource, None, Recharge::Short),
            CommandDto::EditResource {
                entity,
                resource,
                name: None,
                max: None,
                current: None,
                recharge: Some(Recharge::Short),
                expected_rev: None,
            }
        );
        assert_eq!(
            parse_resource_max("many"),
            Err("maximum must be a whole number".to_owned())
        );
        assert_eq!(
            remove_resource_command(entity, resource),
            CommandDto::RemoveResource {
                entity,
                resource,
                expected_rev: None,
            }
        );
    }

    #[test]
    fn recharge_values_round_trip() {
        for (value, recharge) in [
            ("short", Recharge::Short),
            ("long", Recharge::Long),
            ("dawn", Recharge::Dawn),
            ("manual", Recharge::Manual),
            ("never", Recharge::Never),
        ] {
            assert_eq!(parse_recharge(value), Some(recharge));
            assert!(!recharge_label(recharge).is_empty());
        }
        assert_eq!(parse_recharge("sometimes"), None);
    }
}
