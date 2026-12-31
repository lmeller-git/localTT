//! The reader for packs written by hand (`docs/packs.md`).
//!
//! A pack is a namespace directory with a `pack.toml` and one Markdown file per
//! entry, whose facts are TOML between two `+++` lines.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use localtt_core::{
    dice,
    types::{
        Ability,
        ArmorProperties,
        CasterProgression,
        Condition,
        DamageType,
        DiceExpr,
        Ext,
        Formula,
        InlineItem,
        ItemKind,
        ItemLook,
        ItemProperties,
        KnownStat,
        Modifier,
        ModifierOp,
        Namespace,
        PackAbout,
        PackKind,
        PublicationDate,
        RefId,
        RulesEdition,
        ShieldProperties,
        Skill,
        StatKey,
        WeaponCategory,
        WeaponProperties,
        WeaponTag,
    },
};
use localtt_engine::content::{
    ChoiceOption,
    ClassChoice,
    ClassChoiceKind,
    ClassData,
    ClassFeature,
    ClassFeatureKind,
    ClassSpellcasting,
    ContentData,
    ContentEntry,
    ContentFault,
    ContentKind,
    ContentSummary,
    ItemFacts,
    Multiclass,
    Provenance,
    ScoreRequirement,
    SkillChoice,
    SubclassData,
    SubclassSpells,
    Supply,
};
use serde::{Deserialize, Serialize};
use toml::Value;

use crate::reference::{
    class_table::{MAX_LEVEL, class_features},
    files::{LinkedFiles, file_links, link_file, record},
    index::SkippedSource,
    measures::{cost, weight_oz},
    source::SnapshotReader,
};

mod monsters;
mod origins;
mod spells;
#[cfg(feature = "convert")]
mod write;

use origins::{TrainingFacts, equipment};
#[cfg(feature = "convert")]
pub use write::{EntryError, HandPack};

/// The file that makes a directory a pack.
pub(crate) const PACK_FILE: &str = "pack.toml";

/// The line around the facts of an entry.
const FENCE: &str = "+++";

/// The folders that hold entries, and the kind each one gives them.
const FOLDERS: [(&str, ContentKind); 8] = [
    ("classes", ContentKind::Class),
    ("subclasses", ContentKind::Subclass),
    ("races", ContentKind::Race),
    ("backgrounds", ContentKind::Background),
    ("feats", ContentKind::Feat),
    ("spells", ContentKind::Spell),
    ("items", ContentKind::Item),
    ("monsters", ContentKind::Monster),
];

/// The dice a class can have as its hit die.
const HIT_DICE: [&str; 6] = ["d4", "d6", "d8", "d10", "d12", "d20"];

/// A pack as read from disk.
pub(crate) struct Pack {
    /// Who made it.
    pub(crate) provenance: Provenance,
    /// The entries that parsed, ascending by id.
    pub(crate) entries: Vec<ContentEntry>,
    /// Each replaced id with the entries of this pack that claim it.
    pub(crate) replaces: BTreeMap<RefId, Vec<RefId>>,
    /// The entries hidden from players.
    pub(crate) dm_only: BTreeSet<RefId>,
    /// The files the entries link to.
    pub(crate) files: LinkedFiles,
    /// Links that lead nowhere, for the person who wrote them.
    pub(crate) notes: Vec<String>,
}

/// `pack.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    license: String,
    kind: Option<PackKind>,
    edition: Option<RulesEdition>,
    published: Option<PublicationDate>,
}

/// The `ext` namespace for facts of a pack that the content model has no field for.
const EXT_NAMESPACE: &str = "src.pack";

/// The facts every kind of entry can have.
struct Common {
    name: String,
    replaces: Option<RefId>,
    dm_only: bool,
    unidentified: Option<ItemLook>,
    item: ItemFacts,
}

/// The facts of a class file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    hit_die: Option<String>,
    saves: Option<Vec<Ability>>,
    skills: Option<SkillFacts>,
    spellcasting: Option<SpellcastingFacts>,
    /// Names by the level that brings them.
    features: Option<BTreeMap<String, Vec<String>>>,
    /// Choices by the feature they belong to.
    choices: Option<BTreeMap<String, ChoiceFacts>>,
    multiclass: Option<MulticlassFacts>,
    training: Option<TrainingFacts>,
    equipment: Option<Vec<Vec<String>>>,
}

/// The facts of a subclass file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubclassFacts {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    /// The name of its class.
    class: String,
    /// Names by the class level that brings them.
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    /// Choices by the feature they belong to.
    #[serde(default)]
    choices: BTreeMap<String, ChoiceFacts>,
    /// Always prepared spells by the class level that brings them.
    #[serde(default)]
    spells: BTreeMap<String, Vec<String>>,
    /// Spells that count as being on the list of the class.
    #[serde(default)]
    spell_list: Vec<String>,
    #[serde(default)]
    training: TrainingFacts,
    /// Hit points for every level of the class.
    #[serde(default)]
    hit_points: u8,
}

/// Something a class lets the player choose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceFacts {
    /// How many there are in all from a level on.
    count: BTreeMap<String, u8>,
    #[serde(default)]
    kind: ClassChoiceKind,
    #[serde(default)]
    from: Vec<OptionFacts>,
}

/// One option: only its name, or also what it asks for.
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "an option is a name, or { name, level, needs } without other fields"
)]
enum OptionFacts {
    Name(String),
    Full(OptionTable),
}

/// An option with what it asks for.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionTable {
    name: String,
    /// The lowest class level that can take it.
    level: Option<u8>,
    /// Anything else, as text.
    needs: Option<String>,
}

/// Taking a class as a further one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MulticlassFacts {
    /// The abilities that have to reach the minimum.
    #[serde(default)]
    requires: Vec<Ability>,
    /// Whether one of them is enough.
    #[serde(default)]
    any: bool,
    /// The score to reach.
    #[serde(default = "usual_minimum")]
    minimum: u8,
    #[serde(default)]
    armor: Vec<String>,
    #[serde(default)]
    weapons: Vec<String>,
    #[serde(default)]
    tools: Vec<String>,
    skills: Option<SkillFacts>,
}

/// The score every class of the rules asks for.
const fn usual_minimum() -> u8 {
    13
}

/// The skills a class lets a new character choose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillFacts {
    choose: u8,
    /// Any skill without it.
    #[serde(default)]
    from: Vec<Skill>,
}

/// How a class casts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpellcastingFacts {
    ability: Ability,
    slots: CasterProgression,
    /// How many cantrips are known from a level on.
    #[serde(default)]
    cantrips: BTreeMap<String, u8>,
    /// How many spells are known from a level on.
    #[serde(default)]
    spells: BTreeMap<String, u8>,
    /// How many spells the class writes into its spellbook by itself.
    #[serde(default)]
    spellbook: BTreeMap<String, u8>,
}

/// The facts of an item file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemFile {
    name: String,
    replaces: Option<String>,
    #[serde(default)]
    dm_only: bool,
    kind: Option<ItemKind>,
    #[serde(default)]
    attunement: bool,
    weight: Option<String>,
    cost: Option<String>,
    weapon: Option<WeaponFacts>,
    armor: Option<ArmorFacts>,
    shield: Option<ShieldFacts>,
    #[serde(default)]
    bonus: Vec<BonusFacts>,
    unidentified: Option<LookFacts>,
    /// What rules ask for that this item is one of.
    #[serde(default)]
    group: String,
    /// What is in it when it is a pack.
    #[serde(default)]
    contents: Vec<String>,
}

/// What players see of the item before it is identified.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LookFacts {
    name: String,
    #[serde(default)]
    text: String,
}

/// The weapon table of an item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponFacts {
    category: Option<WeaponCategory>,
    damage: Option<String>,
    #[serde(rename = "type")]
    damage_type: Option<DamageType>,
    versatile: Option<String>,
    range: Option<(i32, i32)>,
    #[serde(default)]
    tags: Vec<WeaponTag>,
    #[serde(default)]
    bonus: i32,
}

/// The armor table of an item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArmorFacts {
    ac: i32,
    max_dex: Option<i32>,
    strength: Option<i32>,
    #[serde(default)]
    stealth_disadvantage: bool,
}

/// The shield table of an item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShieldFacts {
    ac: i32,
}

/// One bonus of an item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BonusFacts {
    to: String,
    add: i32,
    when: Option<Value>,
}

/// Reads the pack in `dir`. A file that does not parse is left out and recorded
/// in `skipped`, so one typo does not take the whole pack away.
///
/// A missing or malformed `pack.toml` is an error: nothing of the pack loads.
pub(crate) fn read_pack(
    dir: &Path,
    namespace: &Namespace,
    skipped: &mut Vec<SkippedSource>,
) -> Result<Pack, ContentFault> {
    let provenance = pack_provenance(&dir.join(PACK_FILE), namespace)?;
    let mut pack = Pack {
        provenance,
        entries: Vec::new(),
        replaces: BTreeMap::new(),
        dm_only: BTreeSet::new(),
        files: LinkedFiles::new(),
        notes: Vec::new(),
    };
    for path in markdown_files(dir, skipped) {
        if let Err(message) = pack.add(dir, &path) {
            skipped.push(SkippedSource {
                path,
                fault: ContentFault::Corrupt { message },
            });
        }
    }
    pack.entries.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(pack)
}

/// An entry as its file says it.
struct Parsed {
    common: Common,
    data: ContentData,
    description: String,
}

impl Parsed {
    #[cfg(feature = "convert")]
    fn name(self) -> String {
        self.common.name
    }
}

/// Reads the text of a file as the entry `id`.
fn parse(id: &RefId, kind: ContentKind, text: &str) -> Result<Parsed, String> {
    let (facts, mut description) = split(text)?;
    let (common, data) = match kind {
        ContentKind::Class => class(facts, &description)?,
        ContentKind::Subclass => subclass(facts)?,
        ContentKind::Race => origins::race(facts)?,
        ContentKind::Background => origins::background(facts)?,
        ContentKind::Feat => origins::feat(facts)?,
        ContentKind::Spell => spells::spell(facts, &mut description)?,
        ContentKind::Monster => monsters::monster(facts, &description)?,
        _ => item(facts, &description)?,
    };
    if let Some(target) = &common.replaces {
        if target == id {
            return Err("an entry cannot replace itself".to_owned());
        }
        if target.kind() != kind.as_str() {
            return Err(format!(
                "replaces: {target} is not of kind {}",
                kind.as_str()
            ));
        }
    }
    Ok(Parsed {
        common,
        data,
        description,
    })
}

impl SnapshotReader for Pack {
    #[inline]
    fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    #[inline]
    fn summaries(&self) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(self
            .entries
            .iter()
            .map(|entry| ContentSummary {
                id: entry.id.clone(),
                kind: entry.kind,
                name: entry.name.clone(),
            })
            .collect())
    }

    #[inline]
    fn entry(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        let found = self.entries.binary_search_by(|entry| entry.id.cmp(id));
        Ok(found.ok().map(|position| self.entries[position].clone()))
    }

    #[inline]
    fn aliases(&self) -> Result<Vec<(RefId, RefId)>, ContentFault> {
        Ok(Vec::new())
    }
}

impl Pack {
    /// Reads the entry at `path` and adds it.
    fn add(&mut self, dir: &Path, path: &Path) -> Result<(), String> {
        let kind = kind_of(dir, path)?;
        let slug = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        let id = RefId::parse(&format!(
            "{}:{}/{slug}",
            self.provenance.namespace,
            kind.as_str()
        ))
        .map_err(|_| "the file name must be lower-case letters, digits and dashes".to_owned())?;
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        let Parsed {
            common,
            data,
            description,
        } = parse(&id, kind, &text)?;
        if let Some(target) = common.replaces {
            self.replaces.entry(target).or_default().push(id.clone());
        }
        if common.dm_only {
            self.dm_only.insert(id.clone());
        }
        let folder = path
            .strip_prefix(dir)
            .ok()
            .and_then(Path::parent)
            .unwrap_or(Path::new(""));
        let extra = self.extra((dir, folder), &id, &description, common.unidentified);
        self.entries.push(ContentEntry {
            id,
            kind,
            name: common.name,
            description,
            data,
            item: common.item,
            provenance: self.provenance.clone(),
            needs_review: false,
            review_notes: Vec::new(),
            ext: extra,
        });
        Ok(())
    }

    /// Collects the facts without a field of their own and records the files that
    /// `id` links to. A link that leads nowhere becomes a note.
    fn extra(
        &mut self,
        place: (&Path, &Path),
        id: &RefId,
        description: &str,
        unidentified: Option<ItemLook>,
    ) -> Ext {
        let mut extra = Extra {
            unidentified,
            ..Extra::default()
        };
        for (link, picture) in file_links(description) {
            if let Some(served) = self.link(place, id, &link, picture) {
                extra.files.insert(link, served);
            }
        }
        let facts = serde_json::to_value(extra).expect("plain text facts serialize");
        if facts.as_object().is_some_and(serde_json::Map::is_empty) {
            return Ext::default();
        }
        let namespace = Namespace::parse(EXT_NAMESPACE).expect("a literal namespace");
        Ext::from([(namespace, facts)])
    }

    /// The served path of the file behind `link`, seen from the `(pack, folder)`
    /// of the entry.
    fn link(
        &mut self,
        (dir, folder): (&Path, &Path),
        id: &RefId,
        link: &str,
        picture: bool,
    ) -> Option<String> {
        match link_file(dir, folder, link, picture) {
            Ok((path, location)) => {
                let served = format!("{}/{path}", self.provenance.namespace);
                record(&mut self.files, served.clone(), location, id);
                Some(served)
            }
            Err(problem) => {
                self.notes.push(format!("{id} links to {link}: {problem}"));
                None
            }
        }
    }
}

/// The facts the content model has no field for, as the browser reads them.
#[derive(Default, Serialize)]
struct Extra {
    /// Each link in the description with the served path it stands for.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    files: BTreeMap<String, String>,
    /// What players see before the item is identified.
    #[serde(skip_serializing_if = "Option::is_none")]
    unidentified: Option<ItemLook>,
}

/// Reads who made a pack from its `pack.toml`.
pub(super) fn pack_provenance(
    path: &Path,
    namespace: &Namespace,
) -> Result<Provenance, ContentFault> {
    let manifest = manifest(path)?;
    Ok(Provenance {
        namespace: namespace.clone(),
        source: manifest.name,
        source_revision: String::new(),
        license: manifest.license,
        attribution: manifest.author,
        url: None,
    })
}

/// What a `pack.toml` says about the pack; nothing when it cannot be read.
pub(super) fn pack_about(path: &Path) -> PackAbout {
    let Ok(manifest) = manifest(path) else {
        return PackAbout::default();
    };
    PackAbout {
        kind: manifest.kind.or(Some(PackKind::Homebrew)),
        edition: manifest.edition,
        published: manifest.published,
        by: manifest.author,
    }
}

fn manifest(path: &Path) -> Result<Manifest, ContentFault> {
    let text = fs::read_to_string(path).map_err(|error| ContentFault::Unavailable {
        message: format!("{}: {error}", path.display()),
    })?;
    toml::from_str(&text).map_err(|error| ContentFault::Corrupt {
        message: format!("{}: {error}", path.display()),
    })
}

/// The kind of every entry in the folders of a pack, without reading any.
pub(super) fn kinds_in(dir: &Path) -> impl Iterator<Item = ContentKind> {
    let files = markdown_files(dir, &mut Vec::new()).into_iter();
    files.filter_map(|path| {
        let folder = path.parent()?.file_name()?.to_str()?;
        let known = FOLDERS.iter().find(|(name, _)| *name == folder);
        known.map(|(_, kind)| *kind)
    })
}

/// Every Markdown file one folder down, ascending. Other files are ignored: they
/// are pictures and the like.
fn markdown_files(dir: &Path, skipped: &mut Vec<SkippedSource>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    folders.extend(
        children(dir, skipped)
            .into_iter()
            .filter(|path| path.is_dir()),
    );
    for folder in folders {
        found.extend(children(&folder, skipped).into_iter().filter(|path| {
            path.is_file() && path.extension().is_some_and(|extension| extension == "md")
        }));
    }
    found.retain(|path| path.file_name().is_some_and(|name| name != "README.md"));
    found.sort();
    found
}

fn children(dir: &Path, skipped: &mut Vec<SkippedSource>) -> Vec<PathBuf> {
    let read = fs::read_dir(dir).and_then(|items| {
        items
            .map(|item| item.map(|item| item.path()))
            .collect::<Result<Vec<_>, _>>()
    });
    read.unwrap_or_else(|error| {
        skipped.push(SkippedSource {
            path: dir.to_path_buf(),
            fault: ContentFault::Unavailable {
                message: error.to_string(),
            },
        });
        Vec::new()
    })
}

fn kind_of(dir: &Path, path: &Path) -> Result<ContentKind, String> {
    let folder = path.strip_prefix(dir).ok().and_then(Path::parent);
    FOLDERS
        .iter()
        .find(|(name, _)| folder == Some(Path::new(name)))
        .map(|(_, kind)| *kind)
        .ok_or_else(|| {
            let names: Vec<&str> = FOLDERS.iter().map(|(name, _)| *name).collect();
            format!("entries go in one of the folders {}", names.join(", "))
        })
}

/// Splits a file into its facts and its description. The facts keep the line break
/// after the opening fence, so that errors count lines as the file does.
fn split(text: &str) -> Result<(&str, String), String> {
    let missing = || format!("the file must start with facts between two {FENCE} lines");
    let text = text.trim_start_matches('\u{feff}');
    let (first, rest) = text.split_once('\n').ok_or_else(missing)?;
    if first.trim_end() != FENCE {
        return Err(missing());
    }
    let mut start = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == FENCE {
            let description = rest[start + line.len()..].trim().replace("\r\n", "\n");
            return Ok((&text[first.len()..=first.len() + start], description));
        }
        start += line.len();
    }
    Err(missing())
}

fn common(name: String, replaces: Option<String>, dm_only: bool) -> Result<Common, String> {
    if name.trim().is_empty() {
        return Err("name is empty".to_owned());
    }
    let replaces = replaces
        .map(|raw| {
            RefId::parse(&raw).map_err(|_| {
                format!("replaces: {raw:?} is not an id such as srd2014:item/ring-of-protection")
            })
        })
        .transpose()?;
    Ok(Common {
        name,
        replaces,
        dm_only,
        unidentified: None,
        item: ItemFacts::default(),
    })
}

fn class(facts: &str, description: &str) -> Result<(Common, ContentData), String> {
    let facts: ClassFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    let data = match facts.hit_die {
        Some(raw) => ContentData::Class(ClassData {
            hit_die: hit_die(&raw)?,
            saves: facts.saves.unwrap_or_default(),
            skills: facts.skills.map(skill_choice),
            spellcasting: facts.spellcasting.map(spellcasting).transpose()?,
            features: by_level("features", facts.features.unwrap_or_default()).map(|levels| {
                let rows = levels
                    .iter()
                    .flat_map(|(level, names)| names.iter().map(|name| (*level, name.as_str())));
                class_features(rows, description)
            })?,
            choices: choices(facts.choices.unwrap_or_default())?,
            multiclass: facts.multiclass.map(multiclass),
            training: facts.training.unwrap_or_default().into(),
            equipment: equipment(&facts.equipment.unwrap_or_default())?,
        }),
        None if facts.saves.is_some()
            || facts.skills.is_some()
            || facts.spellcasting.is_some()
            || facts.features.is_some()
            || facts.choices.is_some()
            || facts.multiclass.is_some()
            || facts.training.is_some()
            || facts.equipment.is_some() =>
        {
            return Err("a class with more than a name and a text also needs a hit_die".to_owned());
        }
        None => ContentData::Text,
    };
    Ok((common(facts.name, facts.replaces, facts.dm_only)?, data))
}

fn subclass(facts: &str) -> Result<(Common, ContentData), String> {
    let facts: SubclassFacts = toml::from_str(facts).map_err(|error| error.to_string())?;
    if facts.class.trim().is_empty() {
        return Err("class is empty".to_owned());
    }
    let features = by_level("features", facts.features)?
        .into_iter()
        .flat_map(|(level, names)| {
            names.into_iter().map(move |name| ClassFeature {
                level,
                name,
                kind: ClassFeatureKind::Feature,
            })
        })
        .collect();
    let data = ContentData::Subclass(SubclassData {
        class: facts.class.trim().to_owned(),
        features,
        choices: choices(facts.choices)?,
        spells: by_level("spells", facts.spells)?
            .into_iter()
            .map(|(level, spells)| SubclassSpells {
                level,
                spells,
                option: None,
            })
            .collect(),
        spell_list: facts.spell_list,
        training: facts.training.into(),
        hit_points: facts.hit_points,
    });
    Ok((common(facts.name, facts.replaces, facts.dm_only)?, data))
}

fn choices(facts: BTreeMap<String, ChoiceFacts>) -> Result<Vec<ClassChoice>, String> {
    facts
        .into_iter()
        .map(|(feature, facts)| {
            let counts = known(&format!("choices.{feature}"), facts.count)?;
            if counts.is_empty() {
                return Err(format!("choices.{feature}: count is empty"));
            }
            if facts.kind != ClassChoiceKind::Option && !facts.from.is_empty() {
                return Err(format!("choices.{feature}: only options have a from list"));
            }
            Ok(ClassChoice {
                feature,
                kind: facts.kind,
                counts,
                from: facts
                    .from
                    .into_iter()
                    .map(|option| match option {
                        OptionFacts::Name(name) => ChoiceOption {
                            name,
                            ..ChoiceOption::default()
                        },
                        OptionFacts::Full(option) => ChoiceOption {
                            name: option.name,
                            level: option.level,
                            needs: option.needs,
                        },
                    })
                    .collect(),
            })
        })
        .collect()
}

fn skill_choice(facts: SkillFacts) -> SkillChoice {
    SkillChoice {
        choose: facts.choose,
        from: facts.from,
    }
}

fn multiclass(facts: MulticlassFacts) -> Multiclass {
    let minimum = facts.minimum;
    let groups = if facts.any {
        vec![facts.requires]
    } else {
        facts
            .requires
            .into_iter()
            .map(|ability| vec![ability])
            .collect()
    };
    Multiclass {
        requires: groups
            .into_iter()
            .filter(|any_of| !any_of.is_empty())
            .map(|any_of| ScoreRequirement { any_of, minimum })
            .collect(),
        armor: facts.armor,
        weapons: facts.weapons,
        tools: facts.tools,
        skills: facts.skills.map(skill_choice),
    }
}

fn spellcasting(facts: SpellcastingFacts) -> Result<ClassSpellcasting, String> {
    Ok(ClassSpellcasting {
        ability: facts.ability,
        progression: facts.slots,
        cantrips: known("cantrips", facts.cantrips)?,
        spells: known("spells", facts.spells)?,
        spellbook: known("spellbook", facts.spellbook)?,
    })
}

/// Fills the levels between those where a count changes.
fn known(field: &str, steps: BTreeMap<String, u8>) -> Result<Vec<u8>, String> {
    let steps = by_level(field, steps)?;
    if steps.is_empty() {
        return Ok(Vec::new());
    }
    let count = |level| {
        steps
            .range(..=level)
            .next_back()
            .map_or(0, |(_, count)| *count)
    };
    Ok((1..=MAX_LEVEL).map(count).collect())
}

/// Reads the levels, which TOML keeps as text, and so puts them in order.
fn by_level<T>(field: &str, table: BTreeMap<String, T>) -> Result<BTreeMap<u8, T>, String> {
    table
        .into_iter()
        .map(|(raw, value)| {
            let level = raw
                .parse()
                .ok()
                .filter(|level| (1..=MAX_LEVEL).contains(level));
            let level =
                level.ok_or_else(|| format!("{field}: {raw:?} is not a level from 1 to 20"))?;
            Ok((level, value))
        })
        .collect()
}

fn hit_die(raw: &str) -> Result<u8, String> {
    HIT_DICE
        .contains(&raw)
        .then(|| raw[1..].parse().ok())
        .flatten()
        .ok_or_else(|| format!("hit_die: {raw:?} is not one of {}", HIT_DICE.join(", ")))
}

fn item(facts: &str, description: &str) -> Result<(Common, ContentData), String> {
    let facts: ItemFile = toml::from_str(facts).map_err(|error| error.to_string())?;
    let mut common = common(facts.name, facts.replaces, facts.dm_only)?;
    if let Some(look) = facts.unidentified {
        if look.name.trim().is_empty() {
            return Err("unidentified: name is empty".to_owned());
        }
        let look = ItemLook {
            name: look.name,
            text: look.text,
        };
        common.unidentified = Some(look);
    }
    common.item = ItemFacts {
        group: facts.group.trim().to_lowercase(),
        contents: supplies("contents", &facts.contents)?,
    };
    let properties = properties(facts.weapon, facts.armor, facts.shield)?;
    let implied = properties.as_ref().map(|properties| match properties {
        ItemProperties::Weapon(_) => ItemKind::Weapon,
        ItemProperties::Armor(_) => ItemKind::Armor,
        ItemProperties::Shield(_) => ItemKind::Shield,
    });
    if let (Some(kind), Some(implied)) = (facts.kind, implied)
        && kind != implied
    {
        return Err("kind does not fit the weapon, armor or shield table".to_owned());
    }
    let data = ContentData::Item(InlineItem {
        name: common.name.clone(),
        description: description.to_owned(),
        kind: facts.kind.or(implied).unwrap_or(ItemKind::Other),
        requires_attunement: facts.attunement,
        weight_oz: measure("weight", facts.weight, "\"3 lb\" or \"8 oz\"", weight_oz)?,
        value: measure("cost", facts.cost, "\"15 gp\"", cost)?,
        properties,
        modifiers: facts
            .bonus
            .into_iter()
            .map(bonus)
            .collect::<Result<_, _>>()?,
        resource: None,
        ext: Ext::default(),
    });
    Ok((common, data))
}

/// Reads items with a count before the name, such as `10 torches` or `2 any
/// martial weapon`.
fn supplies(field: &str, raw: &[String]) -> Result<Vec<Supply>, String> {
    raw.iter()
        .map(|raw| {
            let text = raw.trim();
            let count = text
                .split_once(' ')
                .and_then(|(count, rest)| Some((count.parse().ok()?, rest.trim())));
            let (count, name) = count.unwrap_or((1, text));
            let group = name.strip_prefix("any ").map(str::trim);
            let name = group.unwrap_or(name);
            if count == 0 || matches!(name, "" | "any") {
                return Err(format!(
                    "{field}: {raw:?} is not like \"rope\", \"10 torches\" or \"any simple \
                     weapon\""
                ));
            }
            Ok(Supply {
                name: name.to_owned(),
                count,
                any: group.is_some(),
            })
        })
        .collect()
}

fn measure<T>(
    field: &str,
    raw: Option<String>,
    example: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Option<T>, String> {
    raw.map(|raw| parse(&raw).ok_or_else(|| format!("{field}: {raw:?} is not like {example}")))
        .transpose()
}

fn properties(
    weapon: Option<WeaponFacts>,
    armor: Option<ArmorFacts>,
    shield: Option<ShieldFacts>,
) -> Result<Option<ItemProperties>, String> {
    Ok(match (weapon, armor, shield) {
        (None, None, None) => None,
        (Some(weapon), None, None) => Some(ItemProperties::Weapon(WeaponProperties {
            category: weapon.category,
            damage: roll("damage", weapon.damage)?,
            damage_type: weapon.damage_type,
            range_ft: weapon.range,
            versatile_damage: roll("versatile", weapon.versatile)?,
            tags: weapon.tags,
            bonus: weapon.bonus,
        })),
        (None, Some(armor), None) => Some(ItemProperties::Armor(ArmorProperties {
            base_ac: armor.ac,
            max_dex_bonus: armor.max_dex,
            stealth_disadvantage: armor.stealth_disadvantage,
            strength_requirement: armor.strength,
        })),
        (None, None, Some(shield)) => Some(ItemProperties::Shield(ShieldProperties {
            ac_bonus: shield.ac,
        })),
        _ => return Err("an item is a weapon, armor or a shield, not several".to_owned()),
    })
}

fn roll(field: &str, raw: Option<String>) -> Result<Option<DiceExpr>, String> {
    raw.map(|raw| dice::parse(&raw).map_err(|error| format!("{field}: {raw:?}: {error}")))
        .transpose()
}

fn bonus(facts: BonusFacts) -> Result<Modifier, String> {
    // A custom key parses but changes nothing, so here it can only be a typo.
    let target = match StatKey::parse(&facts.to) {
        Ok(StatKey::Known(KnownStat::HpMax)) => {
            return Err(format!("to: {:?} cannot be changed by an item", facts.to));
        }
        Ok(known @ StatKey::Known(_)) => known,
        Ok(StatKey::Custom(_)) | Err(_) => {
            return Err(format!("to: {:?} is not a number on the sheet", facts.to));
        }
    };
    Ok(Modifier {
        target,
        op: ModifierOp::Add {
            value: Formula::Const(facts.add),
        },
        when: facts.when.as_ref().map(condition).transpose()?,
        note: None,
    })
}

/// Reads a condition: a word, a list that must all hold, or a table with one of
/// `all`, `any`, `not` and `status`.
fn condition(value: &Value) -> Result<Condition, String> {
    let unknown = || {
        format!(
            "when: {value} is not \"attuned\", \"equipped\", a list, or a table with one of \
             all, any, not, status"
        )
    };
    match value {
        Value::String(word) => match word.as_str() {
            "attuned" => Ok(Condition::Attuned),
            "equipped" => Ok(Condition::Equipped),
            _ => Err(unknown()),
        },
        Value::Array(parts) => Ok(Condition::All {
            of: conditions(parts)?,
        }),
        Value::Table(table) => {
            let mut fields = table.iter();
            let (Some((key, value)), None) = (fields.next(), fields.next()) else {
                return Err(unknown());
            };
            match (key.as_str(), value) {
                ("all", Value::Array(parts)) => Ok(Condition::All {
                    of: conditions(parts)?,
                }),
                ("any", Value::Array(parts)) => Ok(Condition::Any {
                    of: conditions(parts)?,
                }),
                ("not", part) => Ok(Condition::Not {
                    of: Box::new(condition(part)?),
                }),
                ("status", Value::String(name)) => {
                    Ok(Condition::StatusActive { name: name.clone() })
                }
                _ => Err(unknown()),
            }
        }
        _ => Err(unknown()),
    }
}

/// The parts of a combination; an empty one is a mistake.
fn conditions(parts: &[Value]) -> Result<Vec<Condition>, String> {
    if parts.is_empty() {
        return Err("when: a list of conditions is empty".to_owned());
    }
    parts.iter().map(condition).collect()
}
