//! The pinned Open5e `wotc-srd` converter (`docs/architecture.md` section 8).
//!
//! Reads the eleven `data/WOTC_5e_SRD_v5.1/*.json` datasets of
//! `open5e/open5e-api`, maps them to `ContentEntry`s and records the pinned
//! revision in the provenance and report. The tool does not read git: the
//! revision is given by the caller.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use localtt_core::types::{
    Abilities,
    Ability,
    ArmorProperties,
    CasterProgression,
    ChallengeRating,
    Coins,
    DamageType,
    DiceExpr,
    Ext,
    InlineItem,
    ItemKind,
    ItemProperties,
    Namespace,
    RefId,
    ShieldProperties,
    Skill,
    WeaponCategory,
    WeaponProperties,
    WeaponTag,
};
use localtt_engine::{
    content::{
        ClassData,
        ClassFeature,
        ClassFeatureKind,
        ClassSpellcasting,
        ContentData,
        ContentEntry,
        ContentKind,
        ItemFacts,
        MonsterData,
        Multiclass,
        Provenance,
        ScoreRequirement,
        SkillChoice,
        SpellComponents,
        SpellData,
        SpellMaterial,
        SubclassData,
        singular,
    },
    dice,
};
use serde_json::Value;

use crate::reference::{
    class_table::{MAX_LEVEL, class_features, subclass_features},
    import::{
        ImportError,
        ImportReport,
        Importer,
        chapters::{self, missing_chapters},
        choices::{class_choices, spell_classes, subclass_choices, subclass_spells},
        gear::{Gear, packs, read_gear},
        monster_attacks,
        origins::{
            background_data,
            background_text,
            class_equipment,
            class_training,
            race_data,
            race_text,
            subclass_hit_points,
            subclass_training,
        },
        spell_effect,
        supplies::Names,
        variants::{self, Variant, read_variants},
    },
    measures::{cost, digits, weight_oz},
    snapshot::SourceSnapshot,
};

/// The provenance `source` field pinned for the dataset.
const SOURCE: &str = "SRD 5.1 (CC-BY-4.0), via Open5e";
/// The pinned license identifier.
const LICENSE: &str = "CC-BY-4.0";
/// The pinned attribution text.
const ATTRIBUTION: &str = "This work includes material taken from the System Reference Document 5.1 (\"SRD 5.1\") by Wizards of the Coast LLC and available at https://dnd.wizards.com/resources/systems-reference-document. The SRD 5.1 is licensed under the Creative Commons Attribution 4.0 International License available at https://creativecommons.org/licenses/by/4.0/legalcode.";
/// The canonical source URL.
const URL: &str = "https://dnd.wizards.com/resources/systems-reference-document";
/// What the source calls the only paladin oath it has.
const MISNAMED_OATH: &str = "Oaths";
/// The name of that oath in its own text.
const OATH: &str = "Oath of Devotion";
/// The format, which also names the ext slot for the source record.
const FORMAT: &str = "open5e";

/// The Open5e `wotc-srd` converter (SRD 5.1, 2014 rules).
#[derive(Clone, Debug)]
pub struct Open5eImporter {
    /// The namespace the snapshot is written under, e.g. `srd2014`.
    namespace: Namespace,
    /// The pinned upstream revision, recorded verbatim.
    source_revision: String,
    /// Where the gear, the item variants and more chapters are, which the
    /// dataset itself does not have.
    gear: Option<PathBuf>,
}

impl Open5eImporter {
    /// Creates the converter for one namespace and revision.
    #[must_use]
    #[inline]
    pub fn new(namespace: Namespace, source_revision: String) -> Self {
        Self {
            namespace,
            source_revision,
            gear: None,
        }
    }

    /// Also reads gear, tools, equipment packs, the variants of magic items and
    /// the chapters of the rules that the dataset leaves out. They are in the
    /// `Item.json`, `ItemSet.json`, `MagicItem.json`, `RuleSet.json` and
    /// `Rule.json` that later revisions have for the same document.
    #[must_use]
    #[inline]
    pub fn with_gear(mut self, dir: PathBuf) -> Self {
        self.gear = Some(dir);
        self
    }
}

impl Importer for Open5eImporter {
    #[inline]
    fn format(&self) -> &'static str {
        FORMAT
    }

    #[inline]
    fn import(&self, input: &Path) -> Result<SourceSnapshot, ImportError> {
        let mut catalog = Catalog::new(Provenance {
            namespace: self.namespace.clone(),
            source: SOURCE.to_owned(),
            source_revision: self.source_revision.clone(),
            license: LICENSE.to_owned(),
            attribution: ATTRIBUTION.to_owned(),
            url: Some(URL.to_owned()),
        });

        for record in &read_records(input, "spells")? {
            catalog.spell("spells.json", record)?;
        }
        for record in &read_records(input, "monsters")? {
            catalog.monster("monsters.json", record)?;
        }
        for record in &read_records(input, "magicitems")? {
            catalog.magic_item("magicitems.json", record)?;
        }
        for record in &read_records(input, "weapons")? {
            catalog.weapon("weapons.json", record)?;
        }
        for record in &read_records(input, "armor")? {
            catalog.armor("armor.json", record)?;
        }
        for record in &read_records(input, "conditions")? {
            catalog.text("conditions.json", ContentKind::Condition, record)?;
        }
        let sections = read_records(input, "sections")?;
        let rule = |name: &str| {
            sections
                .iter()
                .filter(|record| optional_text(record, "name").as_deref() == Some(name))
                .find_map(|record| optional_text(record, "desc"))
                .unwrap_or_default()
        };
        catalog.multiclassing = rule("Multiclassing");
        if let Some(dir) = &self.gear {
            for gear in read_gear(dir)? {
                catalog.gear("Item.json", gear)?;
            }
            for pack in packs(&rule("Equipment Packs"), &Names::new(&catalog.entries)) {
                catalog.gear("sections.json", pack)?;
            }
        }
        catalog.names = Names::new(&catalog.entries);
        // Starting equipment never offers a magic weapon, so these come after.
        if let Some(dir) = &self.gear {
            for variant in read_variants(dir, &catalog.entries)? {
                catalog.variant(variant)?;
            }
        }

        for record in &read_records(input, "classes")? {
            catalog.class("classes.json", record)?;
        }
        for record in &read_records(input, "races")? {
            catalog.race("races.json", record)?;
        }
        for record in &read_records(input, "backgrounds")? {
            catalog.background("backgrounds.json", record)?;
        }
        for record in &read_records(input, "feats")? {
            catalog.feat("feats.json", record)?;
        }
        for record in &sections {
            catalog.text("sections.json", ContentKind::Rule, record)?;
        }
        if let Some(dir) = &self.gear {
            for record in &missing_chapters(dir, &sections)? {
                catalog.text(chapters::FILE, ContentKind::Rule, record)?;
            }
        }

        Ok(catalog.finish())
    }
}

/// Reads one dataset file as a top-level JSON array of records.
pub(super) fn read_records(input: &Path, file: &str) -> Result<Vec<Value>, ImportError> {
    let name = format!("{file}.json");
    let path = input.join(&name);
    let bytes = fs::read(&path).map_err(|error| ImportError::Unavailable {
        message: format!("{}: {error}", path.display()),
    })?;
    serde_json::from_slice::<Vec<Value>>(&bytes).map_err(|error| ImportError::Corrupt {
        file: name,
        message: error.to_string(),
    })
}

/// One mapped record on its way into the catalog.
pub(super) struct Mapped {
    /// Display name; the slug derives from it.
    pub(super) name: String,
    /// Content kind; the id derives from it.
    pub(super) kind: ContentKind,
    /// Entry description text.
    pub(super) description: String,
    /// Structured payload.
    pub(super) data: ContentData,
    /// The group and the contents of an item.
    pub(super) item: ItemFacts,
    /// Review notes; non-empty marks `needs_review`.
    pub(super) notes: Vec<String>,
}

/// The translated fields of one item record, whatever its source file.
struct ItemParts {
    /// The mapped [`ItemKind`].
    kind: ItemKind,
    /// From the `requires-attunement` key.
    requires_attunement: bool,
    /// Parsed `weight`.
    weight_oz: Option<i32>,
    /// Parsed `cost`.
    value: Option<Coins>,
    /// Weapon, armor or shield properties.
    properties: Option<ItemProperties>,
    /// Its group and contents.
    facts: ItemFacts,
    /// Parse notes for the review map.
    notes: Vec<String>,
}

/// The mapped entries and their bookkeeping.
pub(super) struct Catalog {
    /// Provenance recorded on every entry and in the snapshot.
    provenance: Provenance,
    /// The name of the source format, for the report.
    format: &'static str,
    /// The ext key of the source record, such as `src.open5e`.
    ext_key: Namespace,
    /// Mapped entries, in source order.
    entries: Vec<ContentEntry>,
    /// `id -> "<file>: <name>"` of the first record that claimed it.
    claimed: BTreeMap<RefId, String>,
    /// Review notes per entry id.
    review: BTreeMap<RefId, Vec<String>>,
    /// Ids that entries had under a name the source gets wrong.
    aliases: Vec<(RefId, RefId)>,
    /// The text of the multiclassing rule, whose tables belong to the classes.
    multiclassing: String,
    /// The items that starting equipment can name.
    names: Names,
}

impl Catalog {
    /// Starts an empty catalog for one source of Open5e.
    pub(super) fn new(provenance: Provenance) -> Self {
        Self::of_format(provenance, FORMAT)
    }

    /// Starts an empty catalog for one source in the format of that name, which
    /// is a segment of a namespace.
    pub(super) fn of_format(provenance: Provenance, format: &'static str) -> Self {
        Self {
            provenance,
            format,
            ext_key: Namespace::parse(&format!("src.{format}")).expect("a literal segment"),
            entries: Vec::new(),
            claimed: BTreeMap::new(),
            review: BTreeMap::new(),
            aliases: Vec::new(),
            multiclassing: String::new(),
            names: Names::new(&[]),
        }
    }

    /// Maps one `spells.json` record.
    pub(super) fn spell(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        self.push(file, record, mapped_spell(file, record)?)
    }

    /// Maps one `monsters.json` record.
    pub(super) fn monster(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let raw_rating = text(record, file, "challenge_rating")?;
        let challenge_rating = ChallengeRating::parse(&raw_rating).map_err(|_| {
            corrupt(
                file,
                format!("monster {name} has an invalid challenge rating {raw_rating:?}"),
            )
        })?;
        let abilities = Abilities {
            strength: int32(record, file, "strength")?,
            dexterity: int32(record, file, "dexterity")?,
            constitution: int32(record, file, "constitution")?,
            intelligence: int32(record, file, "intelligence")?,
            wisdom: int32(record, file, "wisdom")?,
            charisma: int32(record, file, "charisma")?,
        };
        let armor_class = int32(record, file, "armor_class")?;
        let hit_points = int32(record, file, "hit_points")?;

        let mut description = String::new();
        let mut attacks = Vec::new();
        for key in [
            "special_abilities",
            "actions",
            "bonus_actions",
            "reactions",
            "legendary_actions",
        ] {
            let Some(section) = optional_array(record, file, key)? else {
                continue;
            };
            for ability in section {
                let ability_name = text(ability, file, "name")?;
                let ability_desc = text(ability, file, "desc")?;
                if !description.is_empty() {
                    description.push_str("\n\n");
                }
                attacks.extend(monster_attacks::attacks(&ability_name, &ability_desc));
                description.push_str(&format!("**{ability_name}.** {}", ability_desc.trim_end()));
            }
        }

        self.push(
            file,
            record,
            Mapped {
                name,
                kind: ContentKind::Monster,
                description,
                data: ContentData::Monster(MonsterData {
                    abilities,
                    challenge_rating,
                    armor_class,
                    hit_points,
                    attacks,
                }),
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )
    }

    /// Maps one `magicitems.json` record.
    pub(super) fn magic_item(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let item_type = text(record, file, "type")?;
        let attunement = record.get("requires-attunement");
        let requires_attunement = attunement.is_some_and(|value| !value.is_null());

        let mut description = text(record, file, "desc")?.trim_end().to_owned();
        if let Some(qualifier) = attunement
            .and_then(Value::as_str)
            .filter(|qualifier| !qualifier.is_empty())
        {
            description.push_str("\n\n*");
            description.push_str(&capitalize_first(qualifier));
            description.push('*');
        }

        self.item(
            file,
            &name,
            description,
            ItemParts {
                kind: magic_item_kind(&item_type),
                requires_attunement,
                weight_oz: None,
                value: None,
                properties: None,
                facts: ItemFacts::default(),
                notes: Vec::new(),
            },
            record,
        )
    }

    /// Maps one `weapons.json` record.
    fn weapon(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let measures = parse_measures(record);
        let mut notes = measures.notes;
        let properties = Some(weapon_properties(record, &mut notes));
        let facts = item_group(record);

        self.item(
            file,
            &name,
            String::new(),
            ItemParts {
                kind: ItemKind::Weapon,
                requires_attunement: false,
                weight_oz: measures.weight_oz,
                value: measures.value,
                properties,
                facts,
                notes,
            },
            record,
        )
    }

    /// Maps one `armor.json` record.
    fn armor(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let kind =
            if category(record).is_some_and(|category| category.eq_ignore_ascii_case("Shield")) {
                ItemKind::Shield
            } else {
                ItemKind::Armor
            };
        let measures = parse_measures(record);
        let mut notes = measures.notes;
        let properties = armor_properties(record, &mut notes);
        let facts = item_group(record);

        self.item(
            file,
            &name,
            String::new(),
            ItemParts {
                kind,
                requires_attunement: false,
                weight_oz: measures.weight_oz,
                value: measures.value,
                properties,
                facts,
                notes,
            },
            record,
        )
    }

    /// Adds a piece of gear.
    fn gear(&mut self, file: &str, gear: Gear) -> Result<(), ImportError> {
        self.item(
            file,
            &gear.name,
            gear.description,
            ItemParts {
                kind: gear.kind,
                requires_attunement: false,
                weight_oz: gear.weight_oz,
                value: gear.value,
                properties: None,
                facts: gear.facts,
                notes: Vec::new(),
            },
            &gear.source,
        )
    }

    /// Adds a variant of a magic item.
    fn variant(&mut self, variant: Variant) -> Result<(), ImportError> {
        self.item(
            variants::FILE,
            &variant.name,
            variant.description,
            ItemParts {
                kind: variant.kind,
                requires_attunement: variant.requires_attunement,
                weight_oz: variant.weight_oz,
                value: None,
                properties: variant.properties,
                facts: ItemFacts {
                    group: variants::GROUP.to_owned(),
                    contents: Vec::new(),
                },
                notes: Vec::new(),
            },
            &variant.source,
        )
    }

    /// Pushes one item entry; `description` is the entry text, the payload
    /// carries the same text.
    fn item(
        &mut self,
        file: &str,
        name: &str,
        description: String,
        parts: ItemParts,
        record: &Value,
    ) -> Result<(), ImportError> {
        self.push(
            file,
            record,
            Mapped {
                name: name.to_owned(),
                kind: ContentKind::Item,
                description: description.clone(),
                data: ContentData::Item(InlineItem {
                    name: name.to_owned(),
                    description,
                    kind: parts.kind,
                    requires_attunement: parts.requires_attunement,
                    weight_oz: parts.weight_oz,
                    value: parts.value,
                    properties: parts.properties,
                    modifiers: Vec::new(),
                    resource: None,
                    ext: Ext::default(),
                }),
                item: parts.facts,
                notes: parts.notes,
            },
        )
    }

    /// Maps one `classes.json` record: the class and its subclasses.
    fn class(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let features = field(record, file, "features")?;
        let desc = features
            .get("desc")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                corrupt(
                    file,
                    format!("class {name} features.desc is missing or not a string"),
                )
            })?;
        let mut notes = Vec::new();
        let mut data = class_data(&name, features, &mut notes);
        if let Some(data) = &mut data {
            let equipment = optional_text(features, "equipment").unwrap_or_default();
            data.equipment = class_equipment(&equipment, &self.names);
        }
        if let Some(data) = &mut data
            && !self.multiclassing.is_empty()
        {
            data.multiclass = multiclass(&self.multiclassing, &name, data, &mut notes);
        }
        let first = data
            .iter()
            .flat_map(|data| &data.features)
            .find(|feature| feature.kind == ClassFeatureKind::Subclass)
            .map_or(1, |feature| feature.level);
        let data = data.map_or(ContentData::Text, ContentData::Class);
        let class = name.clone();
        self.push(
            file,
            record,
            Mapped {
                name,
                kind: ContentKind::Class,
                description: desc.trim_end().to_owned(),
                data,
                item: ItemFacts::default(),
                notes,
            },
        )?;

        for subtype in optional_array(record, file, "subtypes")?.unwrap_or_default() {
            self.subclass(file, &class, first, subtype)?;
        }
        Ok(())
    }

    /// Maps one subclass of `class`, which a character chooses at the level
    /// `first`.
    pub(super) fn subclass(
        &mut self,
        file: &str,
        class: &str,
        first: u8,
        record: &Value,
    ) -> Result<(), ImportError> {
        let printed = text(record, file, "name")?;
        let misnamed = printed == MISNAMED_OATH;
        let description = text(record, file, "desc")?;
        let name = if misnamed { OATH.to_owned() } else { printed };
        let features = subclass_features(&description, first);
        let choices = subclass_choices(&name, &description);
        let training = subclass_training(&description);
        let hit_points = subclass_hit_points(&description);
        let (spells, spell_list) =
            subclass_spells(&description, |name| self.spell_name(file, name));
        self.push(
            file,
            record,
            Mapped {
                name,
                kind: ContentKind::Subclass,
                description,
                data: ContentData::Subclass(SubclassData {
                    class: class.to_owned(),
                    features,
                    choices,
                    spells,
                    spell_list,
                    training,
                    hit_points,
                }),
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )?;
        if misnamed {
            let renamed = self.entry_id(file, ContentKind::Subclass, OATH)?;
            let old = self.entry_id(file, ContentKind::Subclass, MISNAMED_OATH)?;
            self.aliases.push((old, renamed));
        }
        Ok(())
    }

    /// Maps one `races.json` record: the race and its subraces.
    pub(super) fn race(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        self.push(
            file,
            record,
            Mapped {
                name: name.clone(),
                kind: ContentKind::Race,
                description: race_text(&text(record, file, "desc")?, record),
                data: ContentData::Race(race_data(record, None)),
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )?;

        for subtype in optional_array(record, file, "subtypes")?.unwrap_or_default() {
            self.push(
                file,
                subtype,
                Mapped {
                    name: text(subtype, file, "name")?,
                    kind: ContentKind::Race,
                    description: race_text(&text(subtype, file, "desc")?, subtype),
                    data: ContentData::Race(race_data(subtype, Some(&name))),
                    item: ItemFacts::default(),
                    notes: Vec::new(),
                },
            )?;
        }
        Ok(())
    }

    /// Maps one `feats.json` record.
    pub(super) fn feat(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        let mut description = text(record, file, "desc")?.trim_end().to_owned();
        if let Some(needs) = optional_text(record, "prerequisite")
            && !needs.trim().is_empty()
        {
            description = format!("*Prerequisite: {}*\n\n{description}", needs.trim());
        }
        if let Some(bullets) = optional_array(record, file, "effects_desc")?
            && !bullets.is_empty()
        {
            description.push_str("\n\n");
            let mut rendered = Vec::with_capacity(bullets.len());
            for bullet in bullets {
                rendered.push(
                    bullet
                        .as_str()
                        .ok_or_else(|| {
                            corrupt(
                                file,
                                format!("feat {name} has a non-string effects_desc entry"),
                            )
                        })?
                        .trim_end(),
                );
            }
            description.push_str(&rendered.join("\n"));
        }
        self.push(
            file,
            record,
            Mapped {
                name,
                kind: ContentKind::Feat,
                description,
                data: ContentData::Text,
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )
    }

    /// Maps one `backgrounds.json` record.
    pub(super) fn background(&mut self, file: &str, record: &Value) -> Result<(), ImportError> {
        let data = background_data(record, &self.names);
        self.push(
            file,
            record,
            Mapped {
                name: text(record, file, "name")?,
                kind: ContentKind::Background,
                description: background_text(record),
                data: ContentData::Background(data),
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )
    }

    /// Maps a text-only record: `conditions.json` or `sections.json`.
    fn text(&mut self, file: &str, kind: ContentKind, record: &Value) -> Result<(), ImportError> {
        let name = text(record, file, "name")?;
        self.push(
            file,
            record,
            Mapped {
                name,
                kind,
                description: text(record, file, "desc")?.trim_end().to_owned(),
                data: ContentData::Text,
                item: ItemFacts::default(),
                notes: Vec::new(),
            },
        )
    }

    /// The name of the spell that a table writes in small letters; as written
    /// when there is no such spell.
    fn spell_name(&self, file: &str, name: &str) -> String {
        let id = self.entry_id(file, ContentKind::Spell, name).ok();
        self.entries
            .iter()
            .find(|entry| Some(&entry.id) == id.as_ref())
            .map_or_else(|| name.to_owned(), |entry| entry.name.clone())
    }

    /// The id of the entry called `name`.
    fn entry_id(&self, file: &str, kind: ContentKind, name: &str) -> Result<RefId, ImportError> {
        let slug = slugify(name);
        if slug.is_empty() {
            return Err(corrupt(
                file,
                format!("record {name} produces an empty slug"),
            ));
        }
        RefId::parse(&format!(
            "{}:{}/{slug}",
            self.provenance.namespace.as_str(),
            kind.as_str()
        ))
        .map_err(|error| {
            corrupt(
                file,
                format!("record {name} derives an invalid id: {error}"),
            )
        })
    }

    /// Whether an entry of this kind has the name already.
    pub(super) fn has(&self, kind: ContentKind, name: &str) -> bool {
        self.entry_id("", kind, name)
            .is_ok_and(|id| self.claimed.contains_key(&id))
    }

    /// Adds one mapped entry, guarding against collisions.
    pub(super) fn push(
        &mut self,
        file: &str,
        record: &Value,
        mapped: Mapped,
    ) -> Result<(), ImportError> {
        let Mapped {
            name,
            kind,
            description,
            data,
            item,
            notes,
        } = mapped;
        let id = self.entry_id(file, kind, &name)?;
        let origin = format!("{file}: {name}");
        if let Some(first) = self.claimed.get(&id) {
            return Err(ImportError::Collision {
                id,
                first: first.clone(),
                second: origin,
            });
        }
        self.claimed.insert(id.clone(), origin);

        let mut ext = Ext::new();
        ext.insert(self.ext_key.clone(), record.clone());
        if !notes.is_empty() {
            self.review.insert(id.clone(), notes.clone());
        }
        self.entries.push(ContentEntry {
            id,
            kind,
            name,
            description,
            data,
            item,
            provenance: self.provenance.clone(),
            needs_review: !notes.is_empty(),
            review_notes: notes,
            ext,
        });
        Ok(())
    }

    /// Builds the snapshot and its report.
    pub(super) fn finish(self) -> SourceSnapshot {
        let mut counts = BTreeMap::new();
        for entry in &self.entries {
            *counts.entry(entry.kind).or_insert(0) += 1;
        }
        let source_revision = self.provenance.source_revision.clone();
        SourceSnapshot {
            provenance: self.provenance,
            entries: self.entries,
            aliases: self.aliases,
            report: ImportReport {
                format: self.format.to_owned(),
                source_revision,
                counts,
                review: self.review,
            },
        }
    }
}

/// A spell in the form of `spells.json`.
pub(super) fn mapped_spell(file: &str, record: &Value) -> Result<Mapped, ImportError> {
    let name = text(record, file, "name")?;
    let level = u8::try_from(integer(record, file, "level_int")?)
        .map_err(|_| corrupt(file, format!("spell {name} has a level outside 0..=255")))?;
    let school = text(record, file, "school")?;
    let concentration = text(record, file, "concentration")? == "yes";
    let ritual = text(record, file, "ritual")? == "yes";
    let casting_time = text(record, file, "casting_time")?;
    let range = text(record, file, "range")?;
    let components = text(record, file, "components")?;
    let material = optional_text(record, "material").filter(|material| !material.is_empty());
    let duration = text(record, file, "duration")?;
    let desc = text(record, file, "desc")?;
    let classes = spell_classes(
        &optional_text(record, "class").unwrap_or_default(),
        &optional_text(record, "archetype").unwrap_or_default(),
    );
    let higher_levels = optional_text(record, "higher_level")
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());

    let mut description = format!("*{} {school}*\n\n", level_label(level));
    description.push_str(&format!("**Casting Time:** {casting_time}\n"));
    description.push_str(&format!("**Range:** {range}\n"));
    match &material {
        Some(material) => {
            description.push_str(&format!("**Components:** {components} ({material})\n"));
        }
        None => description.push_str(&format!("**Components:** {components}\n")),
    }
    let lasting = if concentration {
        format!("Concentration, {}", lowercase_first(&duration))
    } else {
        duration.clone()
    };
    description.push_str(&format!("**Duration:** {lasting}\n\n"));
    description.push_str(desc.trim_end());
    if let Some(higher_levels) = &higher_levels {
        description.push_str("\n\n**At Higher Levels.** ");
        description.push_str(higher_levels);
    }

    Ok(Mapped {
        kind: ContentKind::Spell,
        description,
        data: ContentData::Spell(SpellData {
            level,
            school,
            concentration,
            ritual,
            classes,
            components: Some(spell_components(&components, material)),
            casting_time: Some(casting_time),
            range: Some(range),
            duration: Some(duration),
            effect: spell_effect::effect(&name, &desc, higher_levels.as_deref()),
            higher_levels,
        }),
        name,
        item: ItemFacts::default(),
        notes: Vec::new(),
    })
}

/// Reads simple or martial from a category like `"Martial Melee Weapons"`.
fn weapon_category(record: &Value, notes: &mut Vec<String>) -> Option<WeaponCategory> {
    let category = category(record)?;
    match category.split_whitespace().next() {
        Some("Simple") => Some(WeaponCategory::Simple),
        Some("Martial") => Some(WeaponCategory::Martial),
        _ => {
            notes.push(format!(
                "category {category:?} is neither simple nor martial"
            ));
            None
        }
    }
}

/// Maps one weapon record's damage, damage type, tags and extracted range or
/// versatile dice, appending a note for every value that did not parse.
fn weapon_properties(record: &Value, notes: &mut Vec<String>) -> ItemProperties {
    let damage = weapon_damage(record, notes);
    let damage_type = weapon_damage_type(record, notes);
    let (tags, range_ft, versatile_damage) = weapon_tags(record, notes);
    ItemProperties::Weapon(WeaponProperties {
        category: weapon_category(record, notes),
        damage,
        damage_type,
        range_ft,
        versatile_damage,
        tags,
        bonus: 0,
    })
}

/// Maps one armor or shield record; non-wearable categories map to `None`.
/// Unparsable fields degrade to `None` or the partial mapping with a note.
fn armor_properties(record: &Value, notes: &mut Vec<String>) -> Option<ItemProperties> {
    match category(record) {
        Some(category) if category.eq_ignore_ascii_case("Shield") => {
            let ac_bonus = required_i32(record, "plus_flat_mod", notes)?;
            Some(ItemProperties::Shield(ShieldProperties { ac_bonus }))
        }
        Some(category)
            if category.eq_ignore_ascii_case("Light Armor")
                || category.eq_ignore_ascii_case("Medium Armor")
                || category.eq_ignore_ascii_case("Heavy Armor") =>
        {
            let base_ac = required_i32(record, "base_ac", notes)?;
            let max_dex_bonus = armor_dex_cap(record, notes);
            let stealth_disadvantage = armor_stealth(record, notes);
            let strength_requirement = optional_i32(record, "strength_requirement", notes);
            Some(ItemProperties::Armor(ArmorProperties {
                base_ac,
                max_dex_bonus,
                stealth_disadvantage,
                strength_requirement,
            }))
        }
        _ => None,
    }
}

/// The group of a weapon or armor: its category in the singular. The source
/// also has categories such as `Spell`, for other ways to get an armor class.
fn item_group(record: &Value) -> ItemFacts {
    let category = category(record).unwrap_or_default().to_lowercase();
    let group = singular(&category);
    let known = group.ends_with(" weapon")
        || ["light armor", "medium armor", "heavy armor", "shield"].contains(&group);
    ItemFacts {
        group: if known {
            group.to_owned()
        } else {
            String::new()
        },
        contents: Vec::new(),
    }
}

/// The record's `category`, when it is a string.
fn category(record: &Value) -> Option<&str> {
    record.get("category").and_then(Value::as_str)
}

/// The weapon's damage dice; `0` and absent or unparsable values are `None`.
fn weapon_damage(record: &Value, notes: &mut Vec<String>) -> Option<DiceExpr> {
    match record.get("damage_dice") {
        None => {
            notes.push("damage_dice is missing".to_owned());
            None
        }
        Some(Value::String(raw)) if raw == "0" => None,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => None,
        Some(Value::String(raw)) => match dice::parse(raw) {
            Ok(expr) => Some(expr),
            Err(error) => {
                notes.push(format!("damage_dice {raw:?} did not parse: {error}"));
                None
            }
        },
        Some(other) => {
            notes.push(format!("damage_dice {other} is not a dice string"));
            None
        }
    }
}

/// The most words in a skill's name: Sleight of Hand.
const LONGEST_SKILL: usize = 3;

/// The parts of a class the rules compute with; `None` with a note when the hit
/// die is missing or unreadable.
fn class_data(class: &str, features: &Value, notes: &mut Vec<String>) -> Option<ClassData> {
    let raw = optional_text(features, "hit-dice").unwrap_or_default();
    let Some(hit_die) = raw
        .strip_prefix("1d")
        .and_then(|sides| sides.parse::<u8>().ok())
        .filter(|sides| *sides > 0)
    else {
        notes.push(format!("hit-dice {raw:?} is not a single die"));
        return None;
    };
    Some(ClassData {
        hit_die,
        saves: class_saves(features, notes),
        skills: class_skills(features, notes),
        spellcasting: class_spellcasting(features, notes),
        features: class_table_features(features),
        choices: class_choices(
            class,
            &optional_text(features, "desc").unwrap_or_default(),
            known_column(
                &optional_text(features, "table").unwrap_or_default(),
                "Invocations Known",
            ),
        ),
        multiclass: None,
        training: class_training(features),
        equipment: Vec::new(),
    })
}

/// What the multiclassing rule says about `class`; `None` with a note when its
/// tables do not list it.
fn multiclass(
    rule: &str,
    class: &str,
    data: &ClassData,
    notes: &mut Vec<String>,
) -> Option<Multiclass> {
    let cell = |title: &str, column: &str| {
        let table = rule.split_once(title)?.1.trim_start_matches(['*', '\n']);
        let classes = table_column(table, "Class")?;
        let row = classes.iter().position(|name| *name == class)?;
        table_column(table, column)?.get(row).copied()
    };
    let scores = cell(
        "Multiclassing Prerequisites (table)",
        "Ability Score Minimum",
    );
    let gained = cell(
        "Multiclassing Proficiencies (table)",
        "Proficiencies Gained",
    );
    let (Some(scores), Some(gained)) = (scores, gained) else {
        notes.push("the multiclassing tables do not list the class".to_owned());
        return None;
    };
    let mut multiclass = Multiclass {
        requires: scores
            .split(" and ")
            .filter_map(score_requirement)
            .collect(),
        ..Multiclass::default()
    };
    // Remarks in parentheses are advice, and one of them has a comma.
    let gained = gained.split('(').next().unwrap_or_default();
    for name in gained.split(',').map(str::trim) {
        let lower = name.to_lowercase();
        if lower.contains(" skill ") {
            let from = if lower.contains("skill list") {
                data.skills.as_ref().map(|skills| skills.from.clone())
            } else {
                None
            };
            multiclass.skills = Some(SkillChoice {
                choose: 1,
                from: from.unwrap_or_default(),
            });
        } else if lower.ends_with("armor") || lower == "shields" {
            multiclass.armor.push(lower);
        } else if lower.ends_with("weapons") || lower == "shortswords" {
            multiclass.weapons.push(lower);
        } else if !lower.is_empty() && lower != "-" {
            multiclass.tools.push(lower);
        }
    }
    Some(multiclass)
}

/// Reads `Strength 13 or Dexterity 13`.
fn score_requirement(text: &str) -> Option<ScoreRequirement> {
    let scores: Vec<(Ability, u8)> = text
        .split(" or ")
        .filter_map(|score| {
            let (name, minimum) = score.trim().split_once(' ')?;
            Some((ability_named(name)?, minimum.parse().ok()?))
        })
        .collect();
    Some(ScoreRequirement {
        minimum: scores.first()?.1,
        any_of: scores.into_iter().map(|(ability, _)| ability).collect(),
    })
}

/// The skills a new character may choose from, written as `Choose two from
/// Arcana, History, and Religion` or `Choose any three`.
fn class_skills(features: &Value, notes: &mut Vec<String>) -> Option<SkillChoice> {
    let raw = optional_text(features, "prof-skills").filter(|raw| !raw.trim().is_empty())?;
    // One record splits "Animal Handling" with a comma, so commas mean nothing.
    let lower = raw.to_lowercase().replace(',', " ");
    let (head, list) = lower.split_once(" from ").unwrap_or((&lower, ""));
    let count = head.split_whitespace().find_map(|word| match word {
        "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        _ => None,
    });
    let Some(choose) = count else {
        notes.push(format!("prof-skills {raw:?} has no count"));
        return None;
    };
    let words: Vec<&str> = list
        .split_whitespace()
        .filter(|word| *word != "and")
        .collect();
    let mut from = Vec::new();
    let mut rest = words.as_slice();
    while !rest.is_empty() {
        let named = (1..=rest.len().min(LONGEST_SKILL)).find_map(|length| {
            let name = Value::String(rest[..length].join("_"));
            Some((serde_json::from_value::<Skill>(name).ok()?, length))
        });
        if let Some((skill, length)) = named {
            from.push(skill);
            rest = &rest[length..];
        } else {
            notes.push(format!(
                "prof-skills names {:?}, which is no skill",
                rest[0]
            ));
            rest = &rest[1..];
        }
    }
    Some(SkillChoice { choose, from })
}

/// One column of a class table, from the first level on.
fn table_column<'a>(table: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let index = table
        .lines()
        .next()?
        .split('|')
        .position(|column| column.trim() == name)?;
    // The second line only draws the table.
    let cells = table
        .lines()
        .skip(2)
        .map(|row| row.split('|').nth(index).unwrap_or_default().trim());
    Some(cells.collect())
}

/// How many spells each level knows by a column of the class table; empty
/// without that column. A dash is none.
fn known_column(table: &str, name: &str) -> Vec<u8> {
    table_column(table, name)
        .unwrap_or_default()
        .iter()
        .map(|cell| cell.parse().unwrap_or(0))
        .collect()
}

/// What each level brings, from the class table.
fn class_table_features(features: &Value) -> Vec<ClassFeature> {
    let table = optional_text(features, "table").unwrap_or_default();
    let text = optional_text(features, "desc").unwrap_or_default();
    let rows = table_column(&table, "Features").unwrap_or_default();
    let rows = (1..=u8::MAX)
        .zip(rows)
        .flat_map(|(level, cell)| cell.split(',').map(move |name| (level, name)));
    class_features(rows, &text)
}

/// The class's saving throw proficiencies; unknown names are dropped with a
/// note.
fn class_saves(features: &Value, notes: &mut Vec<String>) -> Vec<Ability> {
    optional_text(features, "prof-saving-throws")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter_map(|name| {
            let ability = ability_named(name);
            if ability.is_none() {
                notes.push(format!("saving throw {name:?} is not an ability"));
            }
            ability
        })
        .collect()
}

/// The class's spellcasting; `None` without an ability, and with a note when
/// the ability or the slot table is not understood.
fn class_spellcasting(features: &Value, notes: &mut Vec<String>) -> Option<ClassSpellcasting> {
    let raw =
        optional_text(features, "spellcasting-ability").filter(|raw| !raw.trim().is_empty())?;
    let Some(ability) = ability_named(raw.trim()) else {
        notes.push(format!("spellcasting-ability {raw:?} is not an ability"));
        return None;
    };
    let table = optional_text(features, "table").unwrap_or_default();
    let Some(progression) = caster_progression(&table) else {
        notes.push("the class table has no known spell slot progression".to_owned());
        return None;
    };
    let text = optional_text(features, "desc").unwrap_or_default();
    let mut cantrips = known_column(&table, "Cantrips Known");
    let mut spells = known_column(&table, "Spells Known");
    // The bard's two columns are swapped at the source. No class ends up with
    // more cantrips than spells.
    if !spells.is_empty() && cantrips.last() > spells.last() {
        std::mem::swap(&mut cantrips, &mut spells);
    }
    Some(ClassSpellcasting {
        ability,
        progression,
        cantrips,
        spells,
        spellbook: if text.contains("spellbook containing six") {
            (0..MAX_LEVEL).map(|level| 6 + 2 * level).collect()
        } else {
            Vec::new()
        },
    })
}

/// Reads how a class gains slots from its level table: Pact Magic has a
/// `Slot Level` column, every other caster one column per spell level it
/// reaches.
fn caster_progression(table: &str) -> Option<CasterProgression> {
    let columns: Vec<&str> = table.lines().next()?.split('|').map(str::trim).collect();
    if columns.contains(&"Slot Level") {
        return Some(CasterProgression::Pact);
    }
    let highest = (1..=9u8)
        .rev()
        .find(|level| columns.contains(&format!("{level}{}", ordinal_suffix(*level)).as_str()))?;
    match highest {
        9 => Some(CasterProgression::Full),
        5 => Some(CasterProgression::Half),
        4 => Some(CasterProgression::Third),
        _ => None,
    }
}

/// Maps a full ability name, case-insensitively.
pub(super) fn ability_named(raw: &str) -> Option<Ability> {
    match raw.to_ascii_lowercase().as_str() {
        "strength" => Some(Ability::Strength),
        "dexterity" => Some(Ability::Dexterity),
        "constitution" => Some(Ability::Constitution),
        "intelligence" => Some(Ability::Intelligence),
        "wisdom" => Some(Ability::Wisdom),
        "charisma" => Some(Ability::Charisma),
        _ => None,
    }
}

/// The weapon's damage type; unknown values are `None` with a note.
fn weapon_damage_type(record: &Value, notes: &mut Vec<String>) -> Option<DamageType> {
    match record.get("damage_type") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => match damage_type(raw) {
            Some(damage_type) => Some(damage_type),
            None => {
                notes.push(format!("damage_type {raw:?} is not a known type"));
                None
            }
        },
        Some(other) => {
            notes.push(format!("damage_type {other} is not a string"));
            None
        }
    }
}

/// Maps a damage-type name, case-insensitively.
fn damage_type(raw: &str) -> Option<DamageType> {
    match raw.to_ascii_lowercase().as_str() {
        "acid" => Some(DamageType::Acid),
        "bludgeoning" => Some(DamageType::Bludgeoning),
        "cold" => Some(DamageType::Cold),
        "fire" => Some(DamageType::Fire),
        "force" => Some(DamageType::Force),
        "lightning" => Some(DamageType::Lightning),
        "necrotic" => Some(DamageType::Necrotic),
        "piercing" => Some(DamageType::Piercing),
        "poison" => Some(DamageType::Poison),
        "psychic" => Some(DamageType::Psychic),
        "radiant" => Some(DamageType::Radiant),
        "slashing" => Some(DamageType::Slashing),
        "thunder" => Some(DamageType::Thunder),
        _ => None,
    }
}

/// The tag list plus the range and versatile dice extracted from it.
fn weapon_tags(
    record: &Value,
    notes: &mut Vec<String>,
) -> (Vec<WeaponTag>, Option<(i32, i32)>, Option<DiceExpr>) {
    let mut tags = Vec::new();
    let mut range_ft = None;
    let mut versatile_damage = None;
    let Some(raw_tags) = record.get("properties") else {
        return (tags, range_ft, versatile_damage);
    };
    if raw_tags.is_null() {
        return (tags, range_ft, versatile_damage);
    }
    let Some(raw_tags) = raw_tags.as_array() else {
        notes.push("properties is not an array".to_owned());
        return (tags, range_ft, versatile_damage);
    };
    for raw in raw_tags {
        let Some(raw) = raw.as_str() else {
            notes.push(format!("property {raw} is not a string"));
            continue;
        };
        let (name, suffix) = split_tag(raw);
        match name.to_ascii_lowercase().as_str() {
            "finesse" => tags.push(WeaponTag::Finesse),
            "light" => tags.push(WeaponTag::Light),
            "heavy" => tags.push(WeaponTag::Heavy),
            "two-handed" => tags.push(WeaponTag::TwoHanded),
            "reach" => tags.push(WeaponTag::Reach),
            "loading" => tags.push(WeaponTag::Loading),
            "special" => tags.push(WeaponTag::Special),
            "versatile" => {
                tags.push(WeaponTag::Versatile);
                if let Some(suffix) = suffix {
                    match dice::parse(suffix) {
                        Ok(expr) => versatile_damage = Some(expr),
                        Err(error) => {
                            notes.push(format!(
                                "versatile damage {suffix:?} did not parse: {error}"
                            ));
                        }
                    }
                }
            }
            "thrown" => {
                tags.push(WeaponTag::Thrown);
                if let Some(suffix) = suffix
                    && let Some(parsed) = parse_range(suffix, raw, notes)
                {
                    range_ft = Some(parsed);
                }
            }
            "ammunition" => {
                tags.push(WeaponTag::Ammunition);
                if let Some(suffix) = suffix
                    && let Some(parsed) = parse_range(suffix, raw, notes)
                {
                    range_ft = Some(parsed);
                }
            }
            _ => notes.push(format!("property {raw:?} is not mapped")),
        }
    }
    (tags, range_ft, versatile_damage)
}

/// Splits `versatile (1d10)` into `("versatile", Some("1d10"))`.
fn split_tag(raw: &str) -> (&str, Option<&str>) {
    let raw = raw.trim();
    if let Some(open) = raw.find('(')
        && let Some(rest) = raw[open + 1..].strip_suffix(')')
    {
        return (raw[..open].trim(), Some(rest.trim()));
    }
    (raw, None)
}

/// Parses a `range <normal>/<long>` suffix; a malformed suffix is a note.
fn parse_range(raw: &str, tag: &str, notes: &mut Vec<String>) -> Option<(i32, i32)> {
    let lowered = raw.to_ascii_lowercase();
    let Some(rest) = lowered.strip_prefix("range ") else {
        notes.push(format!("{tag:?} has a malformed range suffix"));
        return None;
    };
    let Some((normal, long)) = rest.split_once('/') else {
        notes.push(format!("{tag:?} has a malformed range suffix"));
        return None;
    };
    match (digits(normal), digits(long)) {
        (Some(normal), Some(long)) => Some((normal, long)),
        _ => {
            notes.push(format!("{tag:?} has a malformed range suffix"));
            None
        }
    }
}

/// The Dexterity cap from `plus_dex_mod` and `plus_max`; no contribution is
/// `Some(0)` and no cap is `None`.
fn armor_dex_cap(record: &Value, notes: &mut Vec<String>) -> Option<i32> {
    match record.get("plus_dex_mod") {
        None => Some(0),
        Some(Value::Bool(false)) => Some(0),
        Some(Value::Bool(true)) => match record.get("plus_max") {
            None | Some(Value::Null) => None,
            Some(value) => match value.as_i64().and_then(|number| i32::try_from(number).ok()) {
                Some(cap) => Some(cap),
                None => {
                    notes.push(format!("plus_max {value} is not an integer"));
                    None
                }
            },
        },
        Some(other) => {
            notes.push(format!("plus_dex_mod {other} is not a boolean"));
            Some(0)
        }
    }
}

/// `stealth_disadvantage`, defaulting to `false`.
fn armor_stealth(record: &Value, notes: &mut Vec<String>) -> bool {
    match record.get("stealth_disadvantage") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(other) => {
            notes.push(format!("stealth_disadvantage {other} is not a boolean"));
            false
        }
    }
}

/// A required integer field; a missing or unparsable value is `None` and a
/// note.
fn required_i32(record: &Value, key: &str, notes: &mut Vec<String>) -> Option<i32> {
    match record.get(key) {
        None => {
            notes.push(format!("{key} is missing"));
            None
        }
        Some(value) => match value.as_i64().and_then(|number| i32::try_from(number).ok()) {
            Some(number) => Some(number),
            None => {
                notes.push(format!("{key} {value} is not an integer"));
                None
            }
        },
    }
}

/// An optional integer field; an unparsable value is `None` and a note.
fn optional_i32(record: &Value, key: &str, notes: &mut Vec<String>) -> Option<i32> {
    match record.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64().and_then(|number| i32::try_from(number).ok()) {
            Some(number) => Some(number),
            None => {
                notes.push(format!("{key} {value} is not an integer"));
                None
            }
        },
    }
}

/// The result of parsing the `weight` and `cost` fields of an item record.
struct Measures {
    /// Parsed `weight`.
    weight_oz: Option<i32>,
    /// Parsed `cost`.
    value: Option<Coins>,
    /// Notes for values that did not match their pattern.
    notes: Vec<String>,
}

/// Parses `weight` and `cost`, leaving non-matching values `None` with a note.
fn parse_measures(record: &Value) -> Measures {
    let mut notes = Vec::new();
    let weight_oz = match optional_text(record, "weight") {
        Some(raw) => match weight_oz(&raw) {
            Some(ounces) => Some(ounces),
            None => {
                notes.push(format!(
                    "weight {raw:?} did not match <n> lb., <n>/<d> lb. or <n> oz."
                ));
                None
            }
        },
        None => None,
    };
    let value = match optional_text(record, "cost") {
        Some(raw) => match cost(&raw) {
            Some(coins) => Some(coins),
            None => {
                notes.push(format!("cost {raw:?} did not match <n> <cp|sp|ep|gp|pp>"));
                None
            }
        },
        None => None,
    };
    Measures {
        weight_oz,
        value,
        notes,
    }
}

/// Classifies a magic item by its `type` prefix.
fn magic_item_kind(item_type: &str) -> ItemKind {
    if item_type.starts_with("Weapon") {
        ItemKind::Weapon
    } else if item_type.starts_with("Armor (shield)") {
        ItemKind::Shield
    } else if item_type.starts_with("Armor") {
        ItemKind::Armor
    } else {
        ItemKind::Wondrous
    }
}

/// The slug rule: lowercase ASCII, runs outside `[a-z0-9]` become `-`,
/// leading/trailing `-` trimmed.
pub(super) fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut pending_dash = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(character.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    slug
}

/// Reads `V, S, M` and the text of the material.
fn spell_components(letters: &str, material: Option<String>) -> SpellComponents {
    let has = |letter| letters.split(',').any(|part| part.trim() == letter);
    SpellComponents {
        verbal: has("V"),
        somatic: has("S"),
        material: has("M").then(|| {
            let text = material.unwrap_or_default();
            SpellMaterial {
                price_gp: gold_price(&text),
                consumed: text.contains("consume"),
                text,
            }
        }),
    }
}

/// The first price in a text, such as 1000 in `worth at least 1,000gp`.
fn gold_price(text: &str) -> Option<u32> {
    let text = text.replace(',', "");
    text.match_indices("gp").find_map(|(end, _)| {
        let before = text[..end].trim_end();
        let digits = before.rfind(|c: char| !c.is_ascii_digit());
        before[digits.map_or(0, |at| at + 1)..].parse().ok()
    })
}

/// The spell stat line prefix: `Cantrip` or `3rd-level`.
fn level_label(level: u8) -> String {
    match level {
        0 => "Cantrip".to_owned(),
        other => format!("{other}{}-level", ordinal_suffix(other)),
    }
}

/// The English ordinal suffix: `1st`, `2nd`, `3rd`, `4th`, `11th`, `21st`.
fn ordinal_suffix(number: u8) -> &'static str {
    match number % 100 {
        11..=13 => "th",
        _ => match number % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    }
}

/// Lowercases the first character, for the `Concentration, up to ...` line.
fn lowercase_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => {
            let mut lowered: String = first.to_lowercase().collect();
            lowered.push_str(characters.as_str());
            lowered
        }
        None => String::new(),
    }
}

/// Uppercases the first character, for the attunement qualifier.
fn capitalize_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => {
            let mut capitalized: String = first.to_uppercase().collect();
            capitalized.push_str(characters.as_str());
            capitalized
        }
        None => String::new(),
    }
}

/// Builds a `Corrupt` error for one dataset file.
pub(super) fn corrupt(file: &str, message: String) -> ImportError {
    ImportError::Corrupt {
        file: file.to_owned(),
        message,
    }
}

/// The `name` of a record, for diagnostics.
fn record_name(record: &Value) -> &str {
    record
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("<unnamed>")
}

/// Required field access.
fn field<'a>(value: &'a Value, file: &str, key: &str) -> Result<&'a Value, ImportError> {
    value.get(key).ok_or_else(|| {
        corrupt(
            file,
            format!("record {} is missing {key}", record_name(value)),
        )
    })
}

/// A required string field.
fn text(value: &Value, file: &str, key: &str) -> Result<String, ImportError> {
    field(value, file, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| {
            corrupt(
                file,
                format!("record {} field {key} is not a string", record_name(value)),
            )
        })
}

/// An optional string field; absent and `null` both read as `None`.
pub(super) fn optional_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// A required integer field.
fn integer(value: &Value, file: &str, key: &str) -> Result<i64, ImportError> {
    field(value, file, key)?.as_i64().ok_or_else(|| {
        corrupt(
            file,
            format!(
                "record {} field {key} is not an integer",
                record_name(value)
            ),
        )
    })
}

/// A required `i32` field.
fn int32(value: &Value, file: &str, key: &str) -> Result<i32, ImportError> {
    i32::try_from(integer(value, file, key)?).map_err(|_| {
        corrupt(
            file,
            format!("record {} field {key} is out of range", record_name(value)),
        )
    })
}

/// An optional array field; absent and `null` both read as `None`.
fn optional_array<'a>(
    value: &'a Value,
    file: &str,
    key: &str,
) -> Result<Option<&'a [Value]>, ImportError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(found) => found
            .as_array()
            .map(Vec::as_slice)
            .map(Some)
            .ok_or_else(|| {
                corrupt(
                    file,
                    format!("record {} field {key} is not an array", record_name(value)),
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use localtt_core::types::{
        Ability,
        ArmorProperties,
        CasterProgression,
        ChallengeRating,
        Coins,
        DamageType,
        DiceExpr,
        InlineItem,
        ItemKind,
        ItemProperties,
        Namespace,
        RefId,
        ShieldProperties,
        Skill,
        WeaponCategory,
        WeaponProperties,
        WeaponTag,
    };
    use localtt_engine::{
        content::{
            ClassSpellcasting,
            ContentData,
            ContentEntry,
            ContentKind,
            ScoreRequirement,
            SkillChoice,
            SpellComponents,
            SpellData,
            SpellEffect,
            SpellGrowth,
            SpellMaterial,
            SpellRoll,
            SpellRollKind,
        },
        dice,
    };
    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::{
        Open5eImporter,
        armor_dex_cap,
        armor_stealth,
        class_data,
        class_skills,
        damage_type,
        item_group,
        level_label,
        multiclass,
        optional_i32,
        parse_measures,
        parse_range,
        required_i32,
        spell_components,
        split_tag,
        weapon_damage,
        weapon_damage_type,
        weapon_tags,
    };
    use crate::reference::import::{ImportError, Importer};

    fn importer() -> Open5eImporter {
        Open5eImporter::new(
            Namespace::parse("srd2014").expect("a literal namespace"),
            "test-revision".to_owned(),
        )
    }

    fn ref_id(raw: &str) -> RefId {
        RefId::parse(raw).expect("a literal reference")
    }

    fn ext_key() -> Namespace {
        Namespace::parse("src.open5e").expect("a literal namespace")
    }

    fn entry_of<'a>(entries: &'a [ContentEntry], raw: &str) -> &'a ContentEntry {
        let id = ref_id(raw);
        entries
            .iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("{raw} must convert"))
    }

    fn import_items(weapons: Value, armor: Value) -> Vec<ContentEntry> {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            match *file {
                "weapons" => *value = weapons.clone(),
                "armor" => *value = armor.clone(),
                _ => {}
            }
        }
        let dir = write_dataset(&records);
        importer()
            .import(dir.path())
            .expect("the dataset converts")
            .entries
    }

    fn item_of<'a>(entries: &'a [ContentEntry], raw: &str) -> &'a InlineItem {
        match &entry_of(entries, raw).data {
            ContentData::Item(item) => item,
            other => panic!("expected an item payload, got {other:?}"),
        }
    }

    fn weapon_of<'a>(entries: &'a [ContentEntry], raw: &str) -> &'a WeaponProperties {
        match &item_of(entries, raw).properties {
            Some(ItemProperties::Weapon(weapon)) => weapon,
            other => panic!("expected weapon properties, got {other:?}"),
        }
    }

    fn armor_of<'a>(entries: &'a [ContentEntry], raw: &str) -> &'a ArmorProperties {
        match &item_of(entries, raw).properties {
            Some(ItemProperties::Armor(armor)) => armor,
            other => panic!("expected armor properties, got {other:?}"),
        }
    }

    fn shield_of<'a>(entries: &'a [ContentEntry], raw: &str) -> &'a ShieldProperties {
        match &item_of(entries, raw).properties {
            Some(ItemProperties::Shield(shield)) => shield,
            other => panic!("expected shield properties, got {other:?}"),
        }
    }

    fn dice(raw: &str) -> DiceExpr {
        dice::parse(raw).expect("a literal dice expression")
    }

    /// What the fireball of the records does, for `duration`.
    fn fireball_facts(duration: &str) -> SpellData {
        let dice = |count| DiceExpr::Roll {
            count,
            sides: 6,
            keep: None,
        };
        SpellData {
            components: guano(),
            casting_time: Some("1 action".to_owned()),
            range: Some("150 feet".to_owned()),
            duration: Some(duration.to_owned()),
            higher_levels: Some(
                "The damage increases by 1d6 for each slot level above 3rd.".to_owned(),
            ),
            effect: Some(SpellEffect {
                rolls: vec![SpellRoll {
                    kind: SpellRollKind::Damage,
                    types: vec![DamageType::Fire],
                    dice: dice(8),
                    add_ability: false,
                    count: 1,
                    growth: Some(SpellGrowth {
                        dice: Some(dice(1)),
                        count: 0,
                        every: 1,
                    }),
                }],
                ..SpellEffect::default()
            }),
            ..SpellData::default()
        }
    }

    fn guano() -> Option<SpellComponents> {
        Some(SpellComponents {
            verbal: true,
            somatic: true,
            material: Some(SpellMaterial {
                text: "A tiny ball of bat guano and sulfur.".to_owned(),
                price_gp: None,
                consumed: false,
            }),
        })
    }

    fn minimal_records() -> Vec<(&'static str, Value)> {
        vec![
            (
                "spells",
                json!([{
                    "name": "Fireball",
                    "level_int": 3,
                    "school": "Evocation",
                    "concentration": "no",
                    "ritual": "no",
                    "casting_time": "1 action",
                    "range": "150 feet",
                    "components": "V, S, M",
                    "material": "A tiny ball of bat guano and sulfur.",
                    "duration": "Instantaneous",
                    "desc": "A bright streak flashes from your pointing finger. It takes 8d6 fire damage.",
                    "higher_level": "The damage increases by 1d6 for each slot level above 3rd."
                }]),
            ),
            (
                "monsters",
                json!([{
                    "name": "Goblin",
                    "armor_class": 15,
                    "hit_points": 7,
                    "challenge_rating": "1/4",
                    "strength": 8,
                    "dexterity": 14,
                    "constitution": 10,
                    "intelligence": 10,
                    "wisdom": 8,
                    "charisma": 8,
                    "special_abilities": [{
                        "name": "Nimble Escape",
                        "desc": "The goblin can take the Disengage or Hide action."
                    }],
                    "actions": [{
                        "name": "Scimitar",
                        "desc": "Melee Weapon Attack: +4 to hit, 1d6+2 slashing damage."
                    }]
                }]),
            ),
            (
                "magicitems",
                json!([{
                    "name": "Wand of Fireballs",
                    "desc": "This wand has 7 charges.",
                    "type": "Wand",
                    "requires-attunement": "requires attunement by a spellcaster"
                }]),
            ),
            (
                "weapons",
                json!([{
                    "name": "Longsword",
                    "category": "Martial Melee Weapons",
                    "cost": "15 gp",
                    "weight": "3 lb.",
                    "damage_dice": "1d8",
                    "damage_type": "slashing",
                    "properties": ["Versatile"]
                }]),
            ),
            (
                "armor",
                json!([{
                    "name": "Shield",
                    "category": "Shield",
                    "base_ac": 0,
                    "plus_flat_mod": 2,
                    "cost": "10 gp",
                    "weight": "6 lb."
                }]),
            ),
            (
                "conditions",
                json!([{"name": "Prone", "desc": "You can't stand, only crawl."}]),
            ),
            (
                "classes",
                json!([{
                    "name": "Fighter",
                    "features": {
                        "desc": "A master of martial combat.",
                        "hit-dice": "1d10",
                        "prof-saving-throws": "Strength, Constitution",
                        "spellcasting-ability": ""
                    },
                    "subtypes": [{"name": "Champion", "desc": "The archetypal Champion."}]
                }]),
            ),
            (
                "races",
                json!([{
                    "name": "Elf",
                    "desc": "Elves are a magical people.",
                    "traits": "Darkvision: 60 feet.",
                    "subtypes": [{"name": "High Elf", "desc": "Keen mind."}]
                }]),
            ),
            (
                "backgrounds",
                json!([{"name": "Acolyte", "desc": "You have spent your life in a temple."}]),
            ),
            (
                "feats",
                json!([{
                    "name": "Sharpshooter",
                    "desc": "You are a master of ranged weapons.",
                    "effects_desc": ["- Attacking at long range doesn't impose disadvantage."]
                }]),
            ),
            (
                "sections",
                json!([{"name": "Cover", "desc": "Walls and trees can provide cover."}]),
            ),
        ]
    }

    fn write_dataset(records: &[(&str, Value)]) -> TempDir {
        let dir = TempDir::new().expect("a temp dir");
        for (name, value) in records {
            let path = dir.path().join(format!("{name}.json"));
            fs::write(&path, serde_json::to_vec(value).expect("a record")).expect("a dataset file");
        }
        dir
    }

    #[test]
    fn imports_a_minimal_dataset() {
        let dir = write_dataset(&minimal_records());
        let snapshot = importer().import(dir.path()).expect("the dataset converts");

        assert_eq!(importer().format(), "open5e");
        assert_eq!(snapshot.provenance.namespace.as_str(), "srd2014");
        assert_eq!(snapshot.provenance.source_revision, "test-revision");
        assert_eq!(snapshot.provenance.license, "CC-BY-4.0");
        assert!(
            snapshot
                .provenance
                .attribution
                .contains("System Reference Document 5.1")
        );
        assert_eq!(snapshot.report.format, "open5e");
        assert_eq!(snapshot.entries.len(), 13);
        assert_eq!(snapshot.report.counts[&ContentKind::Item], 3);
        assert_eq!(snapshot.report.counts[&ContentKind::Race], 2);
        assert_eq!(snapshot.report.counts[&ContentKind::Spell], 1);
        assert!(snapshot.aliases.is_empty());
        assert!(snapshot.report.review.is_empty());
        assert!(snapshot.entries.iter().all(|entry| !entry.needs_review));

        let fireball = entry_of(&snapshot.entries, "srd2014:spell/fireball");
        assert!(fireball.description.contains("bright streak"));
        assert!(fireball.description.contains("**At Higher Levels.**"));
        assert_eq!(
            fireball.data,
            ContentData::Spell(SpellData {
                level: 3,
                school: "Evocation".to_owned(),
                concentration: false,
                ritual: false,
                classes: Vec::new(),
                ..fireball_facts("Instantaneous")
            })
        );
        assert_eq!(fireball.ext[&ext_key()]["name"], "Fireball");

        let goblin = entry_of(&snapshot.entries, "srd2014:monster/goblin");
        assert!(goblin.description.starts_with("**Nimble Escape.**"));
        assert!(goblin.description.contains("**Scimitar.**"));
        match &goblin.data {
            ContentData::Monster(monster) => {
                assert_eq!(monster.abilities.dexterity, 14);
                assert_eq!(monster.armor_class, 15);
                assert_eq!(monster.hit_points, 7);
                assert_eq!(
                    monster.challenge_rating,
                    ChallengeRating::from_eighths(2).expect("1/4")
                );
            }
            other => panic!("expected a monster payload, got {other:?}"),
        }

        let wand = entry_of(&snapshot.entries, "srd2014:item/wand-of-fireballs");
        assert!(
            wand.description
                .contains("*Requires attunement by a spellcaster*"),
            "{}",
            wand.description
        );
        match &wand.data {
            ContentData::Item(item) => {
                assert_eq!(item.kind, ItemKind::Wondrous);
                assert!(item.requires_attunement);
                assert!(item.weight_oz.is_none());
                assert!(item.value.is_none());
            }
            other => panic!("expected an item payload, got {other:?}"),
        }

        let sword = entry_of(&snapshot.entries, "srd2014:item/longsword");
        match &sword.data {
            ContentData::Item(item) => {
                assert_eq!(item.kind, ItemKind::Weapon);
                assert_eq!(item.weight_oz, Some(48));
                assert_eq!(
                    item.value,
                    Some(Coins {
                        gp: 15,
                        ..Coins::default()
                    })
                );
            }
            other => panic!("expected an item payload, got {other:?}"),
        }

        let shield = entry_of(&snapshot.entries, "srd2014:item/shield");
        match &shield.data {
            ContentData::Item(item) => {
                assert_eq!(item.kind, ItemKind::Shield);
                assert_eq!(item.weight_oz, Some(96));
            }
            other => panic!("expected an item payload, got {other:?}"),
        }

        assert_eq!(
            entry_of(&snapshot.entries, "srd2014:class/fighter").description,
            "A master of martial combat."
        );
        assert_eq!(
            entry_of(&snapshot.entries, "srd2014:subclass/champion").description,
            "The archetypal Champion."
        );
        assert_eq!(
            entry_of(&snapshot.entries, "srd2014:race/elf").description,
            "Elves are a magical people.\n\nDarkvision: 60 feet."
        );
        assert_eq!(
            entry_of(&snapshot.entries, "srd2014:race/high-elf").description,
            "Keen mind."
        );
        assert_eq!(
            entry_of(&snapshot.entries, "srd2014:feat/sharpshooter").description,
            "You are a master of ranged weapons.\n\n- Attacking at long range doesn't impose disadvantage."
        );
    }

    #[test]
    fn weapons_and_armor_are_grouped_by_their_category() {
        let group = |category: &str| item_group(&json!({ "category": category })).group;

        assert_eq!(group("Martial Ranged Weapons"), "martial ranged weapon");
        assert_eq!(group("Light Armor"), "light armor");
        assert_eq!(group("Shield"), "shield");
        assert_eq!(group("Class Feature"), "");
    }

    #[test]
    fn gear_comes_from_its_own_directory() {
        let mut records = minimal_records();
        for (file, rows) in &mut records {
            if *file == "sections" {
                rows.as_array_mut().expect("rows").push(json!({
                    "name": "Equipment Packs",
                    "desc": "Explorer's Pack (10 gp). Includes a backpack and 10 torches.",
                }));
            }
        }
        let dir = write_dataset(&records);
        let gear = |key: &str, name: &str| {
            json!({
                "pk": key,
                "fields": {
                    "name": name,
                    "category": "adventuring-gear",
                    "desc": "",
                    "cost": "1.00",
                    "weight": "1.000",
                },
            })
        };
        let gear = write_dataset(&[
            (
                "Item",
                json!([gear("a_backpack", "Backpack"), gear("a_torch", "Torch")]),
            ),
            ("ItemSet", json!([])),
            (
                "MagicItem",
                json!([{ "pk": "a_torch-ever", "fields": {
                    "name": "Torch of Ages",
                    "category": "wondrous-item",
                    "desc": "It never goes out.",
                    "rarity": "rare",
                    "requires_attunement": false,
                }}]),
            ),
            (
                "RuleSet",
                json!([{ "pk": "a_walls", "fields": { "name": "Walls", "desc": "Walls help." }}]),
            ),
            (
                "Rule",
                json!([{ "pk": "a_half", "fields": {
                    "name": "Half", "desc": "+2 AC.", "ruleset": "a_walls", "index": 1,
                    "initialHeaderLevel": 2,
                }}]),
            ),
        ]);

        let snapshot = importer()
            .with_gear(gear.path().to_path_buf())
            .import(dir.path())
            .expect("the dataset converts");

        assert_eq!(snapshot.report.counts[&ContentKind::Item], 7);
        let variant = entry_of(&snapshot.entries, "srd2014:item/torch-of-ages");
        assert_eq!(variant.item.group, "magic item");
        let chapter = entry_of(&snapshot.entries, "srd2014:rule/walls");
        assert_eq!(chapter.description, "Walls help.\n\n## Half\n\n+2 AC.");
        let pack = entry_of(&snapshot.entries, "srd2014:item/explorer-s-pack");
        assert_eq!(pack.item.group, "equipment pack");
        let contents: Vec<_> = pack
            .item
            .contents
            .iter()
            .map(|supply| (supply.name.as_str(), supply.count))
            .collect();
        assert_eq!(contents, [("Backpack", 1), ("Torch", 10)]);
    }

    #[test]
    fn a_material_tells_its_price_and_whether_it_is_used_up() {
        for (text, price_gp, consumed) in [
            ("A bit of fleece.", None, false),
            (
                "Gold dust worth at least 25gp, which the spell consumes.",
                Some(25),
                true,
            ),
            (
                "A diamond worth at least 1,000 gp and a vessel worth 2,000 gp.",
                Some(1000),
                false,
            ),
            (
                "One 150 gp black onyx stone for each corpse.",
                Some(150),
                false,
            ),
            (
                "10 gp worth of charcoal that must be consumed by fire",
                Some(10),
                true,
            ),
            ("Holy water, which the spell consumes.", None, true),
        ] {
            let read = spell_components("S, M", Some(text.to_owned()));
            assert!(!read.verbal && read.somatic);
            let material = read.material.expect("it has one");
            assert_eq!(
                (material.price_gp, material.consumed),
                (price_gp, consumed),
                "{text}"
            );
            assert_eq!(material.needs_item(), price_gp.is_some() || consumed);
        }
        let spoken = spell_components("V", None);
        assert!(spoken.verbal && !spoken.somatic && spoken.material.is_none());
    }

    #[test]
    fn concentration_and_ritual_flags_map() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            if *file == "spells" {
                value[0]["concentration"] = json!("yes");
                value[0]["duration"] = json!("Up to 1 minute");
                value[0]["ritual"] = json!("yes");
            }
        }
        let dir = write_dataset(&records);
        let snapshot = importer().import(dir.path()).expect("the dataset converts");
        let fireball = entry_of(&snapshot.entries, "srd2014:spell/fireball");

        assert!(
            fireball
                .description
                .contains("**Duration:** Concentration, up to 1 minute"),
            "{}",
            fireball.description
        );
        assert_eq!(
            fireball.data,
            ContentData::Spell(SpellData {
                level: 3,
                school: "Evocation".to_owned(),
                concentration: true,
                ritual: true,
                classes: Vec::new(),
                ..fireball_facts("Up to 1 minute")
            })
        );
    }

    #[test]
    fn weapons_map_damage_tags_and_range() {
        let entries = import_items(
            json!([
                {
                    "name": "Longsword",
                    "category": "Martial Melee Weapons",
                    "weight": "3 lb.",
                    "cost": "15 gp",
                    "damage_dice": "1d8",
                    "damage_type": "slashing",
                    "properties": ["versatile (1d10)"]
                },
                {
                    "name": "Dagger",
                    "category": "Simple Melee Weapons",
                    "weight": "1 lb.",
                    "cost": "2 gp",
                    "damage_dice": "1d4",
                    "damage_type": "piercing",
                    "properties": ["finesse", "light", "thrown (range 20/60)"]
                },
                {
                    "name": "Longbow",
                    "category": "Martial Ranged Weapons",
                    "weight": "2 lb.",
                    "cost": "50 gp",
                    "damage_dice": "1d8",
                    "damage_type": "piercing",
                    "properties": ["ammunition (range 150/600)", "heavy", "two-handed"]
                }
            ]),
            json!([]),
        );

        let sword = weapon_of(&entries, "srd2014:item/longsword");
        let dagger = weapon_of(&entries, "srd2014:item/dagger");
        assert_eq!(dagger.category, Some(WeaponCategory::Simple));
        assert_eq!(
            sword,
            &WeaponProperties {
                category: Some(WeaponCategory::Martial),
                damage: Some(dice("1d8")),
                damage_type: Some(DamageType::Slashing),
                range_ft: None,
                versatile_damage: Some(dice("1d10")),
                tags: vec![WeaponTag::Versatile],
                bonus: 0,
            }
        );

        let dagger = weapon_of(&entries, "srd2014:item/dagger");
        assert_eq!(dagger.damage, Some(dice("1d4")));
        assert_eq!(dagger.damage_type, Some(DamageType::Piercing));
        assert_eq!(dagger.range_ft, Some((20, 60)));
        assert_eq!(
            dagger.tags,
            vec![WeaponTag::Finesse, WeaponTag::Light, WeaponTag::Thrown]
        );

        let bow = weapon_of(&entries, "srd2014:item/longbow");
        assert_eq!(bow.range_ft, Some((150, 600)));
        assert_eq!(
            bow.tags,
            vec![
                WeaponTag::Ammunition,
                WeaponTag::Heavy,
                WeaponTag::TwoHanded
            ]
        );
    }

    #[test]
    fn utility_dice_shapes_map_to_a_constant_or_no_damage() {
        let entries = import_items(
            json!([
                {
                    "name": "Blowgun",
                    "category": "Martial Ranged Weapons",
                    "damage_dice": "1",
                    "damage_type": "piercing",
                    "properties": ["ammunition (range 25/100)", "loading"]
                },
                {
                    "name": "Net",
                    "category": "Martial Ranged Weapons",
                    "damage_dice": 0,
                    "properties": ["special", "thrown (range 5/15)"]
                }
            ]),
            json!([]),
        );

        let blowgun = weapon_of(&entries, "srd2014:item/blowgun");
        assert_eq!(blowgun.damage, Some(DiceExpr::Const { value: 1 }));
        assert_eq!(blowgun.range_ft, Some((25, 100)));

        let net = weapon_of(&entries, "srd2014:item/net");
        assert_eq!(net.damage, None);
        assert_eq!(net.damage_type, None);
        assert_eq!(net.range_ft, Some((5, 15)));
        assert_eq!(net.tags, vec![WeaponTag::Special, WeaponTag::Thrown]);
        assert!(!entry_of(&entries, "srd2014:item/net").needs_review);
    }

    #[test]
    fn armor_maps_ac_dex_caps_and_shields() {
        let entries = import_items(
            json!([]),
            json!([
                {
                    "name": "Chain mail",
                    "category": "Heavy Armor",
                    "base_ac": 16,
                    "stealth_disadvantage": true,
                    "strength_requirement": 13
                },
                {
                    "name": "Breastplate",
                    "category": "Medium Armor",
                    "base_ac": 14,
                    "plus_dex_mod": true,
                    "plus_max": 2,
                    "stealth_disadvantage": false
                },
                {
                    "name": "Leather",
                    "category": "Light Armor",
                    "base_ac": 11,
                    "plus_dex_mod": true,
                    "stealth_disadvantage": false
                },
                {
                    "name": "Shield",
                    "category": "Shield",
                    "base_ac": 0,
                    "plus_flat_mod": 2,
                    "stealth_disadvantage": false
                }
            ]),
        );

        assert_eq!(
            armor_of(&entries, "srd2014:item/chain-mail"),
            &ArmorProperties {
                base_ac: 16,
                max_dex_bonus: Some(0),
                stealth_disadvantage: true,
                strength_requirement: Some(13),
            }
        );
        assert_eq!(
            armor_of(&entries, "srd2014:item/breastplate"),
            &ArmorProperties {
                base_ac: 14,
                max_dex_bonus: Some(2),
                stealth_disadvantage: false,
                strength_requirement: None,
            }
        );
        assert_eq!(
            armor_of(&entries, "srd2014:item/leather"),
            &ArmorProperties {
                base_ac: 11,
                max_dex_bonus: None,
                stealth_disadvantage: false,
                strength_requirement: None,
            }
        );
        assert_eq!(
            shield_of(&entries, "srd2014:item/shield"),
            &ShieldProperties { ac_bonus: 2 }
        );
        assert_eq!(
            item_of(&entries, "srd2014:item/shield").kind,
            ItemKind::Shield
        );
    }

    #[test]
    fn a_shield_kind_follows_the_category_not_the_name() {
        let entries = import_items(
            json!([]),
            json!([{
                "name": "Buckler",
                "category": "Shield",
                "plus_flat_mod": 1,
                "stealth_disadvantage": false
            }]),
        );

        assert_eq!(
            item_of(&entries, "srd2014:item/buckler").kind,
            ItemKind::Shield
        );
        assert_eq!(
            shield_of(&entries, "srd2014:item/buckler"),
            &ShieldProperties { ac_bonus: 1 }
        );
    }

    #[test]
    fn non_wearable_armor_records_keep_no_properties() {
        let entries = import_items(
            json!([]),
            json!([
                {
                    "name": "Draconic Resilience",
                    "category": "Class Feature",
                    "base_ac": 13,
                    "plus_dex_mod": true
                },
                {
                    "name": "Mage Armor",
                    "category": "Spell",
                    "base_ac": 13,
                    "plus_dex_mod": true
                },
                {
                    "name": "Unarmored",
                    "category": "No Armor",
                    "base_ac": 10,
                    "plus_dex_mod": true
                }
            ]),
        );

        for id in [
            "srd2014:item/draconic-resilience",
            "srd2014:item/mage-armor",
            "srd2014:item/unarmored",
        ] {
            assert_eq!(item_of(&entries, id).kind, ItemKind::Armor);
            assert_eq!(item_of(&entries, id).properties, None);
            assert!(!entry_of(&entries, id).needs_review);
        }
    }

    #[test]
    fn missing_ac_fields_leave_properties_empty_with_notes() {
        let entries = import_items(
            json!([]),
            json!([
                {"name": "Broken Shield", "category": "Shield"},
                {"name": "Broken Armor", "category": "Light Armor"}
            ]),
        );

        for id in ["srd2014:item/broken-shield", "srd2014:item/broken-armor"] {
            assert!(entry_of(&entries, id).needs_review);
            assert_eq!(item_of(&entries, id).properties, None);
            assert!(!entry_of(&entries, id).review_notes.is_empty());
        }
    }

    #[test]
    fn armor_categories_match_case_insensitively() {
        let entries = import_items(
            json!([]),
            json!([{
                "name": "Odd Leather",
                "category": "light armor",
                "base_ac": 11,
                "plus_dex_mod": true,
                "stealth_disadvantage": false
            }]),
        );

        assert_eq!(
            armor_of(&entries, "srd2014:item/odd-leather"),
            &ArmorProperties {
                base_ac: 11,
                max_dex_bonus: None,
                stealth_disadvantage: false,
                strength_requirement: None,
            }
        );
    }

    #[test]
    fn malformed_item_fields_become_review_notes() {
        let entries = import_items(
            json!([{
                "name": "Broken Blade",
                "category": "Martial Melee Weapons",
                "damage_dice": "1d",
                "damage_type": "sonic",
                "properties": [
                    "versatile (nope)",
                    "thrown (range wide/far)",
                    "glowing"
                ]
            }]),
            json!([{
                "name": "Broken Plate",
                "category": "Heavy Armor",
                "base_ac": "heavy",
                "stealth_disadvantage": false
            }]),
        );

        let blade = entry_of(&entries, "srd2014:item/broken-blade");
        assert!(blade.needs_review);
        assert_eq!(
            blade.review_notes.len(),
            5,
            "every unparsable field gets one note: {:?}",
            blade.review_notes
        );
        for needle in [
            "damage_dice",
            "damage_type",
            "versatile damage",
            "malformed range",
            "not mapped",
        ] {
            assert!(
                blade.review_notes.iter().any(|note| note.contains(needle)),
                "a {needle:?} note is present: {:?}",
                blade.review_notes
            );
        }
        let weapon = weapon_of(&entries, "srd2014:item/broken-blade");
        assert_eq!(weapon.damage, None);
        assert_eq!(weapon.damage_type, None);
        assert_eq!(weapon.versatile_damage, None);
        assert_eq!(weapon.range_ft, None);
        assert_eq!(weapon.tags, vec![WeaponTag::Versatile, WeaponTag::Thrown]);

        let plate = entry_of(&entries, "srd2014:item/broken-plate");
        assert!(plate.needs_review);
        assert!(!plate.review_notes.is_empty());
        assert_eq!(
            item_of(&entries, "srd2014:item/broken-plate").properties,
            None
        );
    }

    #[test]
    fn classes_map_hit_die_saves_and_spellcasting() {
        let mut notes = Vec::new();
        let features = |ability: &str, table: &str| {
            json!({
                "hit-dice": "1d8",
                "prof-saving-throws": "Wisdom, Charisma",
                "spellcasting-ability": ability,
                "table": table,
            })
        };
        let cases = [
            ("", "| Level |", None),
            (
                "Wisdom",
                "| Level | 1st | 2nd | 3rd | 4th | 5th | 6th | 7th | 8th | 9th |",
                Some(CasterProgression::Full),
            ),
            (
                "Wisdom",
                "| Level | 1st | 2nd | 3rd | 4th | 5th |",
                Some(CasterProgression::Half),
            ),
            (
                "Wisdom",
                "| Level | 1st | 2nd | 3rd | 4th |",
                Some(CasterProgression::Third),
            ),
            (
                "Wisdom",
                "| Level | Spell Slots | Slot Level |",
                Some(CasterProgression::Pact),
            ),
        ];

        for (ability, table, progression) in cases {
            let class =
                class_data("Test", &features(ability, table), &mut notes).expect("a class payload");

            assert_eq!(class.hit_die, 8);
            assert_eq!(class.saves, [Ability::Wisdom, Ability::Charisma]);
            assert_eq!(
                class.spellcasting,
                progression.map(|progression| ClassSpellcasting {
                    ability: Ability::Wisdom,
                    progression,
                    cantrips: Vec::new(),
                    spells: Vec::new(),
                    spellbook: Vec::new(),
                })
            );
        }
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn a_class_table_gives_skills_features_and_known_spells() {
        let mut notes = Vec::new();
        let class = class_data(
            "Test",
            &json!({
                "hit-dice": "1d8",
                "prof-skills": "Choose two skills from Animal, Handling, Sleight of Hand, and Stealth",
                "spellcasting-ability": "Charisma",
                "desc": "### Song of Rest\n\nA soothing song.",
                "table": "| Level | Features | Spells Known | Cantrips Known | 9th |\n\
                          |---|---|---|---|---|\n\
                          | 1st | Song of Rest (d6), Expertise | 2 | 4 | - |\n\
                          | 2nd | - | 2 | 5 | - |",
            }),
            &mut notes,
        )
        .expect("the hit die reads");

        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(
            class.skills,
            Some(SkillChoice {
                choose: 2,
                from: vec![Skill::AnimalHandling, Skill::SleightOfHand, Skill::Stealth],
            })
        );
        let names: Vec<_> = class.features.iter().map(|feature| &feature.name).collect();
        assert_eq!(names, ["Song of Rest", "Expertise"]);
        let casting = class.spellcasting.expect("a caster");
        assert_eq!(casting.cantrips, [2, 2], "the source swaps the columns");
        assert_eq!(casting.spells, [4, 5]);

        let any = class_skills(&json!({"prof-skills": "Choose any three"}), &mut notes);
        assert_eq!(
            any,
            Some(SkillChoice {
                choose: 3,
                from: Vec::new(),
            })
        );
        assert!(
            class_skills(&json!({"prof-skills": "Choose some from Luck"}), &mut notes).is_none()
        );
        assert_eq!(notes.len(), 1);
    }

    /// The two tables of the multiclassing rule, as the source prints them.
    const MULTICLASSING: &str = "Text.\n\n\
        **Multiclassing Prerequisites (table)**\n\n\
        | Class | Ability Score Minimum |\n|---|---|\n\
        | Fighter | Strength 13 or Dexterity 13 |\n\
        | Monk | Dexterity 13 and Wisdom 13 |\n\
        | Ranger | Dexterity 13 and Wisdom 13 |\n\
        | Bard | Charisma 13 |\n\n\
        **Multiclassing Proficiencies (table)**\n\n\
        | Class | Proficiencies Gained |\n|---|---|\n\
        | Fighter | Light armor, medium armor, shields, simple weapons, martial weapons |\n\
        | Monk | Simple weapons, shortswords |\n\
        | Ranger | Light armor, one skill from the class's skill list |\n\
        | Bard | Light armor, one skill of your choice, one musical instrument (such as a lute, a drum) |\n";

    #[test]
    fn the_multiclassing_tables_say_what_a_class_asks_for_and_gives() {
        let data = class_data(
            "Test",
            &json!({
                "hit-dice": "1d10",
                "prof-skills": "Choose three from Stealth and Survival",
            }),
            &mut Vec::new(),
        )
        .expect("the hit die reads");
        let mut notes = Vec::new();
        let mut read = |class: &str| multiclass(MULTICLASSING, class, &data, &mut notes);

        let fighter = read("Fighter").expect("it is listed");
        assert_eq!(
            fighter.requires,
            [ScoreRequirement {
                any_of: vec![Ability::Strength, Ability::Dexterity],
                minimum: 13,
            }]
        );
        assert_eq!(fighter.armor, ["light armor", "medium armor", "shields"]);
        assert_eq!(fighter.weapons, ["simple weapons", "martial weapons"]);
        assert_eq!(fighter.skills, None);

        let monk = read("Monk").expect("it is listed");
        assert_eq!(monk.requires.len(), 2);
        assert_eq!(monk.weapons, ["simple weapons", "shortswords"]);

        let ranger = read("Ranger").expect("it is listed");
        assert_eq!(
            ranger.skills,
            Some(SkillChoice {
                choose: 1,
                from: vec![Skill::Stealth, Skill::Survival],
            })
        );

        let bard = read("Bard").expect("it is listed");
        assert_eq!(bard.tools, ["one musical instrument"]);
        assert_eq!(
            bard.skills,
            Some(SkillChoice {
                choose: 1,
                from: Vec::new(),
            })
        );

        assert_eq!(read("Gunslinger"), None);
        assert_eq!(notes.len(), 1, "{notes:?}");
    }

    #[test]
    fn subclasses_and_feats_keep_what_the_source_says_about_them() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            match *file {
                "classes" => {
                    *value = json!([{
                        "name": "Paladin",
                        "features": {
                            "hit-dice": "1d10",
                            "desc": "### Sacred Oath\n\nSwear one.",
                            "table": "| Level | Features |\n|---|---|\n\
                                      | 1st | Divine Sense |\n\
                                      | 2nd | Sacred Oath |\n\
                                      | 3rd | Sacred Oath feature |",
                        },
                        "subtypes": [{
                            "name": "Oaths",
                            "desc": "##### Channel Divinity\n\nTwo options.\n\n\
                                     ##### Purity of Spirit\n\nBeginning at 15th level, you are safe.",
                        }],
                    }]);
                }
                "sections" => {
                    *value = json!([{"name": "Multiclassing", "desc": MULTICLASSING}]);
                }
                "feats" => {
                    *value = json!([{
                        "name": "Grappler",
                        "prerequisite": "Strength 13 or higher",
                        "desc": "You hold on.",
                    }]);
                }
                _ => {}
            }
        }
        let dir = write_dataset(&records);

        let snapshot = importer().import(dir.path()).expect("the dataset converts");

        let oath = entry_of(&snapshot.entries, "srd2014:subclass/oath-of-devotion");
        let ContentData::Subclass(data) = &oath.data else {
            panic!("expected a subclass payload, got {:?}", oath.data);
        };
        assert_eq!(data.class, "Paladin");
        let features: Vec<_> = data
            .features
            .iter()
            .map(|feature| (feature.level, feature.name.as_str()))
            .collect();
        assert_eq!(
            features,
            [(2, "Channel Divinity"), (15, "Purity of Spirit")]
        );
        let ids = |(old, new): &(RefId, RefId)| (old.to_string(), new.to_string());
        assert_eq!(
            snapshot.aliases.iter().map(ids).collect::<Vec<_>>(),
            [(
                "srd2014:subclass/oaths".to_owned(),
                "srd2014:subclass/oath-of-devotion".to_owned()
            )]
        );
        let paladin = entry_of(&snapshot.entries, "srd2014:class/paladin");
        assert!(paladin.needs_review, "the tables do not list the paladin");
        let feat = entry_of(&snapshot.entries, "srd2014:feat/grappler");
        assert_eq!(
            feat.description,
            "*Prerequisite: Strength 13 or higher*\n\nYou hold on."
        );
    }

    #[test]
    fn unreadable_class_fields_become_review_notes() {
        let mut notes = Vec::new();

        assert_eq!(
            class_data("Test", &json!({"hit-dice": "2d6"}), &mut notes),
            None
        );
        assert_eq!(notes.len(), 1);

        notes.clear();
        let class = class_data(
            "Test",
            &json!({
                "hit-dice": "1d6",
                "prof-saving-throws": "Luck, Wisdom",
                "spellcasting-ability": "Wisdom",
                "table": "| Level | 1st | 2nd |",
            }),
            &mut notes,
        )
        .expect("the hit die reads");
        assert_eq!(class.saves, [Ability::Wisdom]);
        assert_eq!(class.spellcasting, None);
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn a_missing_file_is_unavailable() {
        let records = minimal_records();
        let dir = write_dataset(&records[1..]);

        match importer().import(dir.path()) {
            Err(ImportError::Unavailable { message }) => {
                assert!(message.contains("spells.json"), "{message}");
            }
            other => panic!("a missing dataset file must be unavailable, got {other:?}"),
        }
    }

    #[test]
    fn malformed_json_is_corrupt() {
        let dir = write_dataset(&minimal_records());
        fs::write(dir.path().join("spells.json"), b"{ not json").expect("a broken file");

        match importer().import(dir.path()) {
            Err(ImportError::Corrupt { file, .. }) => assert_eq!(file, "spells.json"),
            other => panic!("malformed json must be corrupt, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_slug_is_corrupt() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            if *file == "spells" {
                value[0]["name"] = json!("!!!");
            }
        }
        let dir = write_dataset(&records);

        match importer().import(dir.path()) {
            Err(ImportError::Corrupt { file, message }) => {
                assert_eq!(file, "spells.json");
                assert!(message.contains("empty slug"), "{message}");
            }
            other => panic!("an empty slug must be corrupt, got {other:?}"),
        }
    }

    #[test]
    fn a_collision_names_both_records() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            if *file == "spells" {
                let mut second = value[0].clone();
                second["name"] = json!("Fire-Ball");
                value[0]["name"] = json!("Fire Ball");
                value
                    .as_array_mut()
                    .expect("an array of spells")
                    .push(second);
            }
        }
        let dir = write_dataset(&records);

        match importer().import(dir.path()) {
            Err(ImportError::Collision { id, first, second }) => {
                assert_eq!(id, ref_id("srd2014:spell/fire-ball"));
                assert_eq!(first, "spells.json: Fire Ball");
                assert_eq!(second, "spells.json: Fire-Ball");
            }
            other => panic!("a slug collision must be a collision, got {other:?}"),
        }
    }

    #[test]
    fn unparsable_measures_get_review_notes() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            if *file == "weapons" {
                value[0]["weight"] = json!("3 stone");
                value[0]["cost"] = json!("a handful of gold");
            }
        }
        let dir = write_dataset(&records);
        let snapshot = importer().import(dir.path()).expect("the dataset converts");
        let sword = entry_of(&snapshot.entries, "srd2014:item/longsword");

        assert!(sword.needs_review);
        assert_eq!(sword.review_notes.len(), 2);
        assert_eq!(snapshot.report.review[&sword.id], sword.review_notes);
        match &sword.data {
            ContentData::Item(item) => {
                assert!(item.weight_oz.is_none());
                assert!(item.value.is_none());
            }
            other => panic!("expected an item payload, got {other:?}"),
        }
    }

    #[test]
    fn a_bad_challenge_rating_is_corrupt() {
        let mut records = minimal_records();
        for (file, value) in &mut records {
            if *file == "monsters" {
                value[0]["challenge_rating"] = json!("CR 1/4");
            }
        }
        let dir = write_dataset(&records);

        match importer().import(dir.path()) {
            Err(ImportError::Corrupt { file, .. }) => assert_eq!(file, "monsters.json"),
            other => panic!("a bad challenge rating must be corrupt, got {other:?}"),
        }
    }

    #[test]
    fn split_tag_keeps_a_known_name_and_its_suffix() {
        assert_eq!(split_tag("versatile (1d10)"), ("versatile", Some("1d10")));
        assert_eq!(split_tag("  finesse  "), ("finesse", None));
        assert_eq!(
            split_tag("thrown (range 20/60"),
            ("thrown (range 20/60", None),
            "an unbalanced suffix stays in the tag name"
        );
    }

    #[test]
    fn ranges_parse_the_pinned_shape_and_note_the_rest() {
        let mut notes = Vec::new();
        assert_eq!(
            parse_range("range 20/60", "thrown", &mut notes),
            Some((20, 60))
        );
        assert!(notes.is_empty());

        assert_eq!(parse_range("20/60", "thrown", &mut notes), None);
        assert_eq!(parse_range("range 20", "thrown", &mut notes), None);
        assert_eq!(parse_range("range wide/far", "thrown", &mut notes), None);
        assert_eq!(notes.len(), 3);
    }

    #[test]
    fn damage_types_map_case_insensitively() {
        assert_eq!(damage_type("Slashing"), Some(DamageType::Slashing));
        assert_eq!(damage_type("piercing"), Some(DamageType::Piercing));
        assert_eq!(damage_type("sonic"), None);
    }

    #[test]
    fn weapon_damage_handles_absent_zero_and_odd_values() {
        let mut notes = Vec::new();
        assert_eq!(weapon_damage(&json!({}), &mut notes), None);
        assert_eq!(notes.len(), 1);
        assert_eq!(
            weapon_damage(&json!({"damage_dice": "1d8"}), &mut notes),
            Some(dice("1d8"))
        );
        assert_eq!(
            weapon_damage(&json!({"damage_dice": "0"}), &mut notes),
            None
        );
        assert_eq!(weapon_damage(&json!({"damage_dice": 0}), &mut notes), None);
        assert_eq!(notes.len(), 1);
        assert_eq!(
            weapon_damage(&json!({"damage_dice": true}), &mut notes),
            None
        );
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn weapon_damage_type_handles_absent_unknown_and_odd_values() {
        let mut notes = Vec::new();
        assert_eq!(weapon_damage_type(&json!({}), &mut notes), None);
        assert_eq!(
            weapon_damage_type(&json!({"damage_type": null}), &mut notes),
            None
        );
        assert!(notes.is_empty());
        assert_eq!(
            weapon_damage_type(&json!({"damage_type": "Slashing"}), &mut notes),
            Some(DamageType::Slashing)
        );
        assert_eq!(
            weapon_damage_type(&json!({"damage_type": "sonic"}), &mut notes),
            None
        );
        assert_eq!(
            weapon_damage_type(&json!({"damage_type": 3}), &mut notes),
            None
        );
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn weapon_tags_report_odd_properties_and_keep_known_tags() {
        let mut notes = Vec::new();
        let (tags, range, versatile) = weapon_tags(&json!({"properties": "finesse"}), &mut notes);
        assert!(tags.is_empty());
        assert_eq!(notes.len(), 1);
        assert!(range.is_none());
        assert!(versatile.is_none());

        let (tags, range, versatile) = weapon_tags(
            &json!({"properties": ["finesse", 3, "glowing"]}),
            &mut notes,
        );
        assert_eq!(tags, vec![WeaponTag::Finesse]);
        assert_eq!(notes.len(), 3);
        assert!(range.is_none());
        assert!(versatile.is_none());
    }

    #[test]
    fn armor_dex_caps_read_the_open5e_flags() {
        let mut notes = Vec::new();
        assert_eq!(armor_dex_cap(&json!({}), &mut notes), Some(0));
        assert_eq!(
            armor_dex_cap(&json!({"plus_dex_mod": false, "plus_max": 2}), &mut notes),
            Some(0)
        );
        assert_eq!(
            armor_dex_cap(&json!({"plus_dex_mod": true}), &mut notes),
            None
        );
        assert_eq!(
            armor_dex_cap(&json!({"plus_dex_mod": true, "plus_max": 2}), &mut notes),
            Some(2)
        );
        assert_eq!(
            armor_dex_cap(&json!({"plus_dex_mod": "yes"}), &mut notes),
            Some(0)
        );
        assert_eq!(notes.len(), 1);
        assert_eq!(
            armor_dex_cap(
                &json!({"plus_dex_mod": true, "plus_max": "two"}),
                &mut notes
            ),
            None
        );
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn armor_stealth_defaults_and_reports_odd_values() {
        let mut notes = Vec::new();
        assert!(!armor_stealth(&json!({}), &mut notes));
        assert!(
            !armor_stealth(&json!({"stealth_disadvantage": null}), &mut notes),
            "null is absent"
        );
        assert!(armor_stealth(
            &json!({"stealth_disadvantage": true}),
            &mut notes
        ));
        assert!(!armor_stealth(
            &json!({"stealth_disadvantage": "yes"}),
            &mut notes
        ));
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn optional_ints_default_and_report_odd_values() {
        let mut notes = Vec::new();
        assert_eq!(
            optional_i32(
                &json!({"strength_requirement": 13}),
                "strength_requirement",
                &mut notes
            ),
            Some(13)
        );
        assert_eq!(
            optional_i32(&json!({}), "strength_requirement", &mut notes),
            None
        );
        assert_eq!(
            optional_i32(
                &json!({"strength_requirement": null}),
                "strength_requirement",
                &mut notes
            ),
            None
        );
        assert_eq!(
            optional_i32(
                &json!({"strength_requirement": "13"}),
                "strength_requirement",
                &mut notes
            ),
            None
        );
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn required_ints_report_missing_and_odd_values() {
        let mut notes = Vec::new();
        assert_eq!(
            required_i32(&json!({"base_ac": 16}), "base_ac", &mut notes),
            Some(16)
        );
        assert_eq!(required_i32(&json!({}), "base_ac", &mut notes), None);
        assert_eq!(
            required_i32(&json!({"base_ac": "16"}), "base_ac", &mut notes),
            None
        );
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn rejected_measures_become_review_notes() {
        let measures = parse_measures(&json!({"weight": "-3 lb.", "cost": "-5 gp"}));

        assert!(measures.weight_oz.is_none());
        assert!(measures.value.is_none());
        assert_eq!(measures.notes.len(), 2);
    }

    #[test]
    fn level_labels_use_english_ordinals() {
        assert_eq!(level_label(0), "Cantrip");
        assert_eq!(level_label(1), "1st-level");
        assert_eq!(level_label(3), "3rd-level");
        assert_eq!(level_label(4), "4th-level");
        assert_eq!(level_label(9), "9th-level");
        assert_eq!(level_label(11), "11th-level");
        assert_eq!(level_label(21), "21st-level");
        assert_eq!(level_label(23), "23rd-level");
    }
}
