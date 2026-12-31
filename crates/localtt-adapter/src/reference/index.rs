//! The runtime `ReferenceSource` over N snapshots
//! (`docs/architecture.md` section 8).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use localtt_core::types::{Namespace, PackAbout, RefId};
use localtt_engine::content::{
    CatalogEntry,
    ContentData,
    ContentEntry,
    ContentFault,
    ContentKind,
    ContentSummary,
    ItemSummary,
    Provenance,
    ReferenceSource,
    SearchQuery,
    SpellSummary,
};
use serde::Deserialize;

use crate::reference::{
    about::{Description, count, origin},
    aliases::AliasTable,
    files::{LinkedFile, LinkedFiles},
    pack::{PACK_FILE, read_pack},
    replace::settle,
    selection::{KnownPack, PackSelection, about, describe, split},
    source::{DirSnapshot, SnapshotReader},
};

/// One loaded snapshot, indexed for lookup.
struct LoadedSource {
    /// Reads bodies and metadata lazily.
    reader: Box<dyn SnapshotReader>,
    /// Provenance read eagerly at construction.
    provenance: Provenance,
    /// Name summaries, eager.
    summaries: Vec<ContentSummary>,
    /// Validated alias table.
    aliases: AliasTable,
}

impl LoadedSource {
    /// Reads a snapshot's names and validates its alias table.
    fn index(reader: Box<dyn SnapshotReader>) -> Result<Self, ContentFault> {
        let provenance = reader.provenance().clone();
        let summaries = reader.summaries()?;
        let live: BTreeSet<RefId> = summaries.iter().map(|summary| summary.id.clone()).collect();
        let aliases = AliasTable::new(reader.aliases()?, &live, &provenance.namespace)?;
        Ok(Self {
            reader,
            provenance,
            summaries,
            aliases,
        })
    }
}

/// A source that [`IndexedSources::layered`] left out, and why.
#[derive(Clone, Debug)]
pub struct SkippedSource {
    /// The directory that did not load.
    pub path: PathBuf,
    /// What is wrong with it.
    pub fault: ContentFault,
}

/// What [`IndexedSources::layered`] found.
pub struct LayeredSources {
    /// The sources that loaded, possibly none.
    pub source: IndexedSources,
    /// What was left out.
    pub skipped: Vec<SkippedSource>,
    /// What loaded but probably does not do what its author meant, such as two
    /// packs that replace the same entry.
    pub notes: Vec<String>,
    /// Every pack that is there, also those that are not used, by name.
    pub packs: Vec<KnownPack>,
}

/// The sources of a user on their way into an [`IndexedSources`].
struct Loading<'a> {
    selection: &'a PackSelection,
    own: Vec<LoadedSource>,
    packs: Vec<KnownPack>,
    skipped: Vec<SkippedSource>,
    rules: PackRules,
}

impl<'a> Loading<'a> {
    fn new(selection: &'a PackSelection) -> Self {
        Self {
            selection,
            own: Vec::new(),
            packs: Vec::new(),
            skipped: Vec::new(),
            rules: PackRules::default(),
        }
    }

    /// Whether a source of the user has this name and loaded.
    fn has(&self, name: &str) -> bool {
        self.own
            .iter()
            .any(|source| source.provenance.namespace.as_str() == name)
    }

    /// Loads `root/name`, unless it is switched off.
    fn add(&mut self, root: &Path, name: &str, folder: Option<&Path>) {
        let dir = root.join(name);
        if self.selection.off.contains(name) {
            self.note_unused(&dir, name, folder);
            return;
        }
        let loaded = if self.has(name) {
            Namespace::parse(name)
                .map_err(|_| ContentFault::Corrupt {
                    message: format!("{name:?} is not a namespace"),
                })
                .and_then(|namespace| Err(ContentFault::NamespaceConflict { namespace }))
        } else {
            load_checked(root, name, &mut self.rules, &mut self.skipped)
        };
        match loaded {
            Ok(source) => {
                self.note_used(&dir, &source, folder);
                if let Some(pack) = self.packs.last_mut() {
                    pack.by_hand = dir.join(PACK_FILE).is_file();
                }
                self.own.push(source);
            }
            Err(fault) => {
                self.note(&dir, name, describe(&dir, name), folder);
                if let Some(pack) = self.packs.last_mut() {
                    pack.problem = Some(fault.to_string());
                }
                self.skipped.push(SkippedSource { path: dir, fault });
            }
        }
    }

    /// Keeps a folder that has no pack in the list, with the reason.
    fn refuse(&mut self, folder: &Path, fault: ContentFault) {
        self.packs.push(KnownPack {
            name: folder.display().to_string(),
            provenance: None,
            about: PackAbout::default(),
            origin: None,
            counts: BTreeMap::new(),
            by_hand: false,
            folder: Some(folder.to_owned()),
            used: false,
            problem: Some(fault.to_string()),
        });
        self.skipped.push(SkippedSource {
            path: folder.to_owned(),
            fault,
        });
    }

    fn note_used(&mut self, dir: &Path, source: &LoadedSource, folder: Option<&Path>) {
        let namespace = &source.provenance.namespace;
        let description = Description {
            provenance: Some(source.provenance.clone()),
            about: about(dir, namespace),
            counts: count(source.summaries.iter().map(|summary| summary.kind)),
        };
        self.note(dir, namespace.as_str(), description, folder);
        if let Some(pack) = self.packs.last_mut() {
            pack.used = true;
        }
    }

    /// A shipped pack may be switched off together with the own one that has its
    /// name; one line stands for both.
    fn note_unused(&mut self, dir: &Path, name: &str, folder: Option<&Path>) {
        if folder.is_some() || self.packs.iter().all(|pack| pack.name != name) {
            self.note(dir, name, describe(dir, name), folder);
        }
    }

    fn note(&mut self, dir: &Path, name: &str, pack: Description, folder: Option<&Path>) {
        self.packs.push(KnownPack {
            name: name.to_owned(),
            provenance: pack.provenance,
            about: pack.about,
            origin: Some(origin(dir, name)),
            counts: pack.counts,
            by_hand: false,
            folder: folder.map(Path::to_owned),
            used: false,
            problem: None,
        });
    }
}

/// The file in the user's directory that ranks the packs.
const ORDER_FILE: &str = "order.toml";

/// `order.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackOrder {
    /// Namespaces, the most important first.
    order: Vec<String>,
}

/// What the packs say about entries beyond their content.
#[derive(Default)]
struct PackRules {
    /// Each replaced id with the entries that claim it.
    replaces: BTreeMap<RefId, Vec<RefId>>,
    /// The entries hidden from players.
    dm_only: BTreeSet<RefId>,
    /// The files the entries link to.
    files: LinkedFiles,
    /// Links that lead nowhere.
    notes: Vec<String>,
}

/// The runtime [`ReferenceSource`]: N loaded snapshots composed by namespace.
///
/// Namespaces are the join key; a ref whose namespace is not loaded answers
/// `Ok(None)`. Construction validates the snapshots (duplicate namespaces,
/// alias tables); bodies stay on disk until `get` or `search` needs them.
pub struct IndexedSources {
    /// Sources in load order (root order, ascending directory names).
    sources: Vec<LoadedSource>,
    /// Each replaced id with the entry that stands in for it.
    replaced: BTreeMap<RefId, RefId>,
    /// The entries hidden from players.
    dm_only: BTreeSet<RefId>,
    /// The files that entries link to, by served path.
    files: LinkedFiles,
    /// Every spell by name, read when somebody first asks for them.
    spells: OnceLock<Vec<SpellSummary>>,
    /// Every item by name, read when somebody first asks for them.
    items: OnceLock<Vec<ItemSummary>>,
    /// Every entry by name, read when somebody first asks for them.
    catalog: OnceLock<Vec<CatalogEntry>>,
}

impl IndexedSources {
    /// Loads every namespace directory under each root, in root order and
    /// ascending directory-name order.
    ///
    /// At least one root is required; a missing root, a namespace directory
    /// without `index.json` or without `entries.jsonl`, or roots that together
    /// yield no namespace directory is `Unavailable`.
    /// `index.json` is read and gated before `entries.jsonl` is checked.
    /// Malformed content is `Corrupt`; a directory whose name differs from its
    /// `provenance.namespace` is `Corrupt`; a version this build does not know
    /// is `SnapshotVersionRefused`; two sources with the same namespace are
    /// `NamespaceConflict`. Names that are not valid namespaces (`*.bak`,
    /// `*.tmp`, `*.old` backups included) and entries that are not directories
    /// are pruned silently.
    #[inline]
    pub fn from_dirs(roots: &[PathBuf]) -> Result<Self, ContentFault> {
        if roots.is_empty() {
            return Err(ContentFault::Unavailable {
                message: "no content roots are configured".to_owned(),
            });
        }
        let mut readers: Vec<Box<dyn SnapshotReader>> = Vec::new();
        for root in roots {
            for name in directory_names(root)? {
                if is_load_candidate(&name) {
                    readers.push(Box::new(open_namespace(root, &name)?));
                }
            }
        }
        if readers.is_empty() {
            return Err(ContentFault::Unavailable {
                message: "no namespace directories were found under the configured roots"
                    .to_owned(),
            });
        }
        Self::from_readers(readers)
    }

    /// Layers the namespaces of `user` over those of `shipped`, leaving out
    /// what does not load instead of failing.
    ///
    /// A namespace in `user` takes the place of the shipped one with the same
    /// name; while it does not load, the shipped one stays. Every entry in
    /// `user` is read once here, because a damaged body would otherwise fail
    /// each search across all sources later.
    ///
    /// A directory with a `pack.toml` is a pack written by hand: a file in it that
    /// does not parse is left out alone. Packs can replace entries of other
    /// sources; `order.toml` in `user` ranks them.
    ///
    /// What was left out includes directories in `user` whose name is not a
    /// namespace, but not backups (`*.bak`, `*.tmp`, `*.old`) and hidden
    /// directories.
    #[must_use]
    #[inline]
    pub fn layered(shipped: &Path, user: &Path) -> LayeredSources {
        Self::selected(shipped, user, &PackSelection::default())
    }

    /// Like [`Self::layered`], with only the packs of a selection and with those
    /// that lie elsewhere.
    #[must_use]
    #[inline]
    pub fn selected(shipped: &Path, user: &Path, selection: &PackSelection) -> LayeredSources {
        let mut loading = Loading::new(selection);
        for name in names_or_skip(user, &mut loading.skipped) {
            if !is_backup(&name) && !name.starts_with('.') {
                loading.add(user, &name, None);
            }
        }
        for folder in &selection.folders {
            match split(folder) {
                Ok((root, name)) => loading.add(root, name, Some(folder)),
                Err(fault) => loading.refuse(folder, fault),
            }
        }

        let mut sources = Vec::new();
        for name in names_or_skip(shipped, &mut loading.skipped) {
            if loading.has(&name) || !is_load_candidate(&name) {
                continue;
            }
            let dir = shipped.join(&name);
            if selection.off.contains(&name) {
                loading.note_unused(&dir, &name, None);
                continue;
            }
            let opened = open_namespace(shipped, &name)
                .and_then(|snapshot| LoadedSource::index(Box::new(snapshot)));
            match opened {
                Ok(source) => {
                    loading.note_used(&dir, &source, None);
                    sources.push(source);
                }
                Err(fault) => loading.skipped.push(SkippedSource { path: dir, fault }),
            }
        }
        let Loading {
            mut own,
            mut packs,
            mut skipped,
            rules,
            ..
        } = loading;
        sources.append(&mut own);
        packs.sort_by(|left, right| left.name.cmp(&right.name));
        let mut source = Self {
            sources,
            replaced: BTreeMap::new(),
            dm_only: rules.dm_only,
            files: rules.files,
            spells: OnceLock::new(),
            items: OnceLock::new(),
            catalog: OnceLock::new(),
        };
        let mut notes = rules.notes;
        let order = pack_order(user, &mut skipped);
        for name in &order {
            if !source.has_namespace(name) {
                notes.push(format!("{ORDER_FILE} names {name}, which is not loaded"));
            }
        }
        let claims = source.live_claims(rules.replaces, &mut notes);
        source.replaced = settle(&claims, &order, &mut notes);
        LayeredSources {
            source,
            skipped,
            notes,
            packs,
        }
    }

    /// Whether a source with this namespace is loaded.
    fn has_namespace(&self, name: &str) -> bool {
        self.sources
            .iter()
            .any(|source| source.provenance.namespace.as_str() == name)
    }

    /// Points each claim at a live entry, following aliases, and drops those
    /// that replace nothing.
    fn live_claims(
        &self,
        claims: BTreeMap<RefId, Vec<RefId>>,
        notes: &mut Vec<String>,
    ) -> BTreeMap<RefId, Vec<RefId>> {
        let mut live: BTreeMap<RefId, Vec<RefId>> = BTreeMap::new();
        for (target, by) in claims {
            match self.live(&target) {
                Some(id) => live.entry(id.clone()).or_default().extend(by),
                None => notes.extend(
                    by.iter()
                        .map(|id| format!("{id} replaces {target}, which is not loaded")),
                ),
            }
        }
        live
    }

    /// The live id behind `id`, following a one-hop alias.
    fn live<'a>(&'a self, id: &'a RefId) -> Option<&'a RefId> {
        let source = self.source_of(id)?;
        let target = source.aliases.resolve(id).unwrap_or(id);
        source
            .summaries
            .iter()
            .any(|summary| summary.id == *target)
            .then_some(target)
    }

    /// The source that owns the namespace of `id`.
    fn source_of(&self, id: &RefId) -> Option<&LoadedSource> {
        self.sources
            .iter()
            .find(|source| source.provenance.namespace.as_str() == id.namespace())
    }

    /// The id whose entry `id` stands for: aliases first, then replacements.
    fn resolve<'a>(&'a self, id: &'a RefId) -> &'a RefId {
        let live = self
            .source_of(id)
            .and_then(|source| source.aliases.resolve(id))
            .unwrap_or(id);
        self.replaced.get(live).unwrap_or(live)
    }

    /// Composes already-open readers, running the same composition checks as
    /// [`IndexedSources::from_dirs`] without a directory layout.
    #[inline]
    pub fn from_readers(readers: Vec<Box<dyn SnapshotReader>>) -> Result<Self, ContentFault> {
        if readers.is_empty() {
            return Err(ContentFault::Unavailable {
                message: "no content readers are configured".to_owned(),
            });
        }
        let mut sources = Vec::with_capacity(readers.len());
        let mut namespaces = BTreeSet::new();
        for reader in readers {
            let namespace = reader.provenance().namespace.clone();
            if !namespaces.insert(namespace.clone()) {
                return Err(ContentFault::NamespaceConflict { namespace });
            }
            sources.push(LoadedSource::index(reader)?);
        }
        Ok(Self {
            sources,
            replaced: BTreeMap::new(),
            dm_only: BTreeSet::new(),
            files: LinkedFiles::new(),
            spells: OnceLock::new(),
            items: OnceLock::new(),
            catalog: OnceLock::new(),
        })
    }

    /// Reads every spell that no other entry replaces.
    fn read_spells(&self) -> Result<Vec<SpellSummary>, ContentFault> {
        self.read_all(ContentKind::Spell, |entry| match entry.data {
            ContentData::Spell(data) => Some(SpellSummary {
                id: entry.id,
                name: entry.name,
                data,
            }),
            _ => None,
        })
    }

    /// Reads every item that no other entry replaces.
    fn read_items(&self) -> Result<Vec<ItemSummary>, ContentFault> {
        self.read_all(ContentKind::Item, |entry| match entry.data {
            ContentData::Item(item) => Some(ItemSummary::new(entry.id, item, entry.item)),
            _ => None,
        })
    }

    /// Reads what lists show of every entry that no other entry replaces.
    fn read_catalog(&self) -> Result<Vec<CatalogEntry>, ContentFault> {
        let mut entries = Vec::new();
        for source in &self.sources {
            for summary in &source.summaries {
                if !self.replaced.contains_key(&summary.id) {
                    let entry = source.reader.entry(&summary.id)?;
                    entries.extend(entry.as_ref().map(CatalogEntry::from));
                }
            }
        }
        entries.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        Ok(entries)
    }

    /// Reads the entries of a kind that no other entry replaces, by name.
    fn read_all<T>(
        &self,
        kind: ContentKind,
        read: impl Fn(ContentEntry) -> Option<T>,
    ) -> Result<Vec<T>, ContentFault> {
        let mut entries = Vec::new();
        for source in &self.sources {
            let summaries = source
                .summaries
                .iter()
                .filter(|summary| summary.kind == kind && !self.replaced.contains_key(&summary.id));
            for summary in summaries {
                entries.extend(source.reader.entry(&summary.id)?);
            }
        }
        entries.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        Ok(entries.into_iter().filter_map(read).collect())
    }

    /// Shared matching and ordering for `search` and `autocomplete` (see
    /// `docs/architecture.md` section 8): filter by kind, match names,
    /// optionally scan descriptions, sort by
    /// `(tier, kind priority, namespace, name, id)` and truncate.
    ///
    /// `include_description` adds tier 4: the description contains the query.
    /// An entry already matched by name is never demoted to tier 4.
    fn rank(
        &self,
        query: &SearchQuery<'_>,
        include_description: bool,
    ) -> Result<Vec<ContentSummary>, ContentFault> {
        let text = query
            .text
            .trim_matches(|character: char| character.is_ascii_whitespace());
        if text.is_empty() || query.limit == 0 {
            return Ok(Vec::new());
        }
        let needle = text.to_lowercase();
        let mut hits = Vec::new();
        for source in &self.sources {
            let namespace = source.provenance.namespace.as_str();
            for summary in &source.summaries {
                if self.replaced.contains_key(&summary.id) {
                    continue;
                }
                let Some(kind_priority) = kind_priority(summary.kind, query.kinds) else {
                    continue;
                };
                let tier = match name_tier(&summary.name, &needle) {
                    Some(tier) => tier,
                    None if include_description => {
                        let Some(entry) = source.reader.entry(&summary.id)? else {
                            return Err(ContentFault::Corrupt {
                                message: format!("{} has no body behind its summary", summary.id),
                            });
                        };
                        if !entry.description.to_lowercase().contains(&needle) {
                            continue;
                        }
                        4
                    }
                    None => continue,
                };
                hits.push(Hit {
                    tier,
                    kind_priority,
                    namespace,
                    name: &summary.name,
                    id: &summary.id,
                    summary,
                });
            }
        }
        hits.sort_by(|left, right| {
            left.tier
                .cmp(&right.tier)
                .then_with(|| left.kind_priority.cmp(&right.kind_priority))
                .then_with(|| left.namespace.cmp(right.namespace))
                .then_with(|| left.name.cmp(right.name))
                .then_with(|| left.id.cmp(right.id))
        });
        hits.truncate(query.limit);
        Ok(hits.into_iter().map(|hit| hit.summary.clone()).collect())
    }
}

/// A matched summary with its sort key.
struct Hit<'a> {
    /// Match quality: 0 exact name through 4 description-only.
    tier: u8,
    /// The caller's kind priority ([`kind_priority`]).
    kind_priority: usize,
    /// The source namespace.
    namespace: &'a str,
    /// The display name.
    name: &'a str,
    /// The reference id.
    id: &'a RefId,
    /// The summary this hit is derived from.
    summary: &'a ContentSummary,
}

/// The caller's kind priority for a candidate, or `None` when the kind is
/// filtered out: first occurrence in `kinds`, or the declaration order of
/// [`ContentKind::ALL`] when unfiltered.
fn kind_priority(kind: ContentKind, kinds: &[ContentKind]) -> Option<usize> {
    if kinds.is_empty() {
        ContentKind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
    } else {
        kinds.iter().position(|candidate| *candidate == kind)
    }
}

/// The best name-match tier, 0 (exact) through 3 (substring).
fn name_tier(name: &str, needle: &str) -> Option<u8> {
    let lowered = name.to_lowercase();
    if lowered == needle {
        return Some(0);
    }
    if lowered.starts_with(needle) {
        return Some(1);
    }
    if lowered
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word.starts_with(needle))
    {
        return Some(2);
    }
    if lowered.contains(needle) {
        Some(3)
    } else {
        None
    }
}

/// The names of the directories in `root`, ascending. A name that is not UTF-8
/// cannot be a namespace and is left out.
fn directory_names(root: &Path) -> Result<Vec<String>, ContentFault> {
    if !root.is_dir() {
        return Err(ContentFault::Unavailable {
            message: format!("{}: not a directory", root.display()),
        });
    }
    let unreadable = |error: io::Error| ContentFault::Unavailable {
        message: format!("{}: {error}", root.display()),
    };
    let mut names = Vec::new();
    for item in fs::read_dir(root).map_err(unreadable)? {
        let item = item.map_err(unreadable)?;
        if item.path().is_dir()
            && let Ok(name) = item.file_name().into_string()
        {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// [`directory_names`], or none with the root recorded as skipped.
fn names_or_skip(root: &Path, skipped: &mut Vec<SkippedSource>) -> Vec<String> {
    directory_names(root).unwrap_or_else(|fault| {
        skipped.push(SkippedSource {
            path: root.to_path_buf(),
            fault,
        });
        Vec::new()
    })
}

/// Opens the snapshot in `root/name`, whose namespace must be `name`.
fn open_namespace(root: &Path, name: &str) -> Result<DirSnapshot, ContentFault> {
    let dir = root.join(name);
    let snapshot = DirSnapshot::open(&dir)?;
    let namespace = &snapshot.provenance().namespace;
    if namespace.as_str() != name {
        return Err(ContentFault::Corrupt {
            message: format!(
                "{}: directory name disagrees with provenance namespace {namespace}",
                dir.display(),
            ),
        });
    }
    Ok(snapshot)
}

/// Opens the namespace in `root/name` and reads every entry once. What a pack
/// says beyond its content goes into `rules`, and its broken files into `skipped`.
fn load_checked(
    root: &Path,
    name: &str,
    rules: &mut PackRules,
    skipped: &mut Vec<SkippedSource>,
) -> Result<LoadedSource, ContentFault> {
    let Ok(namespace) = Namespace::parse(name) else {
        return Err(ContentFault::Corrupt {
            message: format!("{name:?} is not a namespace, such as pack.mytome"),
        });
    };
    let dir = root.join(name);
    if dir.join(PACK_FILE).is_file() {
        let mut pack = read_pack(&dir, &namespace, skipped)?;
        rules.dm_only.append(&mut pack.dm_only);
        rules.files.append(&mut pack.files);
        rules.notes.append(&mut pack.notes);
        for (target, mut by) in std::mem::take(&mut pack.replaces) {
            rules.replaces.entry(target).or_default().append(&mut by);
        }
        return LoadedSource::index(Box::new(pack));
    }
    let source = LoadedSource::index(Box::new(open_namespace(root, name)?))?;
    for summary in &source.summaries {
        source.reader.entry(&summary.id)?;
    }
    Ok(source)
}

/// The ranking in `order.toml`; without the file there is none.
fn pack_order(user: &Path, skipped: &mut Vec<SkippedSource>) -> Vec<String> {
    let path = user.join(ORDER_FILE);
    if !path.is_file() {
        return Vec::new();
    }
    let parsed = fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| toml::from_str::<PackOrder>(&text).map_err(|error| error.to_string()));
    match parsed {
        Ok(order) => order.order,
        Err(message) => {
            skipped.push(SkippedSource {
                path,
                fault: ContentFault::Corrupt { message },
            });
            Vec::new()
        }
    }
}

/// True for a backup copy (`*.bak`, `*.tmp`, `*.old`).
fn is_backup(name: &str) -> bool {
    [".bak", ".tmp", ".old"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

/// True when a directory name is a load candidate: a valid namespace and not a
/// backup copy.
fn is_load_candidate(name: &str) -> bool {
    !is_backup(name) && Namespace::parse(name).is_ok()
}

impl ReferenceSource for IndexedSources {
    #[inline]
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        let id = self.resolve(id);
        match self.source_of(id) {
            Some(source) => source.reader.entry(id),
            None => Ok(None),
        }
    }

    #[inline]
    fn is_dm_only(&self, id: &RefId) -> bool {
        self.dm_only.contains(self.resolve(id))
    }

    #[inline]
    fn file_users(&self, path: &str) -> Vec<RefId> {
        self.files
            .get(path)
            .map(|file| file.users().cloned().collect())
            .unwrap_or_default()
    }

    #[inline]
    fn read_file(&self, path: &str) -> Result<Option<Vec<u8>>, ContentFault> {
        let bytes = self.files.get(path).map(LinkedFile::read).transpose();
        bytes.map_err(|error| ContentFault::Unavailable {
            message: format!("{path}: {error}"),
        })
    }

    #[inline]
    fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        self.rank(query, true)
    }

    #[inline]
    fn autocomplete(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        self.rank(query, false)
    }

    #[inline]
    fn subclasses(&self, class: &str) -> Result<Vec<ContentSummary>, ContentFault> {
        let mut found = Vec::new();
        for source in &self.sources {
            let summaries = source.summaries.iter().filter(|summary| {
                summary.kind == ContentKind::Subclass && !self.replaced.contains_key(&summary.id)
            });
            for summary in summaries {
                if let Some(ContentEntry {
                    data: ContentData::Subclass(data),
                    ..
                }) = source.reader.entry(&summary.id)?
                    && data.class.trim().eq_ignore_ascii_case(class.trim())
                {
                    found.push(summary.clone());
                }
            }
        }
        found.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        Ok(found)
    }

    #[inline]
    fn list(&self, kind: ContentKind) -> Result<Vec<ContentSummary>, ContentFault> {
        let entries = self.sources.iter().flat_map(|source| &source.summaries);
        let mut found: Vec<ContentSummary> = entries
            .filter(|entry| entry.kind == kind && !self.replaced.contains_key(&entry.id))
            .cloned()
            .collect();
        found.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        Ok(found)
    }

    #[inline]
    fn spells(&self) -> Result<Vec<SpellSummary>, ContentFault> {
        if let Some(spells) = self.spells.get() {
            return Ok(spells.clone());
        }
        let spells = self.read_spells()?;
        Ok(self.spells.get_or_init(|| spells).clone())
    }

    #[inline]
    fn items(&self) -> Result<Vec<ItemSummary>, ContentFault> {
        if let Some(items) = self.items.get() {
            return Ok(items.clone());
        }
        let items = self.read_items()?;
        Ok(self.items.get_or_init(|| items).clone())
    }

    #[inline]
    fn catalog(&self) -> Result<Vec<CatalogEntry>, ContentFault> {
        if let Some(catalog) = self.catalog.get() {
            return Ok(catalog.clone());
        }
        let catalog = self.read_catalog()?;
        Ok(self.catalog.get_or_init(|| catalog).clone())
    }

    #[inline]
    fn sources(&self) -> Vec<Provenance> {
        self.sources
            .iter()
            .map(|source| source.provenance.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ext, Namespace, RefId};
    use localtt_engine::content::{
        ContentData,
        ContentEntry,
        ContentFault,
        ContentKind,
        ItemFacts,
        Provenance,
        ReferenceSource,
        SearchQuery,
    };
    use tempfile::TempDir;

    use super::IndexedSources;
    use crate::reference::{
        ImportReport,
        fixture::MemorySnapshot,
        snapshot::{SourceSnapshot, write_source},
    };

    fn ref_id(raw: &str) -> RefId {
        RefId::parse(raw).expect("a literal reference")
    }

    fn provenance(namespace: &str) -> Provenance {
        Provenance {
            namespace: Namespace::parse(namespace).expect("a literal namespace"),
            source: "Test pack".to_owned(),
            source_revision: "test-revision".to_owned(),
            license: "CC0".to_owned(),
            attribution: "Test fixture".to_owned(),
            url: None,
        }
    }

    fn snapshot(namespace: &str) -> SourceSnapshot {
        SourceSnapshot {
            provenance: provenance(namespace),
            entries: vec![ContentEntry {
                id: ref_id(&format!("{namespace}:item/alpha")),
                kind: ContentKind::Item,
                name: "Alpha".to_owned(),
                description: "A test entry.".to_owned(),
                data: ContentData::Text,
                provenance: provenance(namespace),
                item: ItemFacts::default(),
                needs_review: false,
                review_notes: Vec::new(),
                ext: Ext::default(),
            }],
            aliases: Vec::new(),
            report: ImportReport::new("test".to_owned(), "test-revision".to_owned()),
        }
    }

    #[test]
    fn backup_copies_and_non_namespace_names_are_pruned() {
        let dir = TempDir::new().expect("a temp dir");
        write_source(dir.path(), &snapshot("pack.keep")).expect("the kept snapshot writes");
        write_source(dir.path(), &snapshot("pack.drop")).expect("the dropped snapshot writes");
        std::fs::rename(
            dir.path().join("pack.drop"),
            dir.path().join("pack.drop.bak"),
        )
        .expect("the backup rename");
        std::fs::create_dir_all(dir.path().join("NotANamespace")).expect("a foreign dir");
        std::fs::write(dir.path().join("plainfile"), b"not a directory").expect("a foreign file");

        let source =
            IndexedSources::from_dirs(&[dir.path().to_path_buf()]).expect("the root loads");
        let sources = source.sources();
        let namespaces: Vec<&str> = sources.iter().map(|item| item.namespace.as_str()).collect();

        assert_eq!(namespaces, ["pack.keep"]);
        assert!(
            source
                .get(&ref_id("pack.drop:item/alpha"))
                .expect("a lookup")
                .is_none(),
            "the pruned namespace is not served"
        );
    }

    #[test]
    fn a_directory_name_disagreeing_with_provenance_is_corrupt() {
        let dir = TempDir::new().expect("a temp dir");
        write_source(dir.path(), &snapshot("pack.test")).expect("the snapshot writes");
        std::fs::rename(dir.path().join("pack.test"), dir.path().join("pack.other"))
            .expect("the rename");

        match IndexedSources::from_dirs(&[dir.path().to_path_buf()]) {
            Err(ContentFault::Corrupt { .. }) => {}
            Err(other) => panic!("a name mismatch must be corrupt, got {other:?}"),
            Ok(_) => panic!("a name mismatch must not load"),
        }
    }

    #[test]
    fn no_roots_is_unavailable() {
        match IndexedSources::from_dirs(&[]) {
            Err(ContentFault::Unavailable { .. }) => {}
            Err(other) => panic!("zero roots must be unavailable, got {other:?}"),
            Ok(_) => panic!("zero roots must not load"),
        }
    }

    #[test]
    fn a_root_without_namespaces_is_unavailable() {
        let dir = TempDir::new().expect("a temp dir");
        std::fs::create_dir_all(dir.path().join("srd2014.bak")).expect("a pruned name");

        match IndexedSources::from_dirs(&[dir.path().to_path_buf()]) {
            Err(ContentFault::Unavailable { .. }) => {}
            Err(other) => panic!("an empty root must be unavailable, got {other:?}"),
            Ok(_) => panic!("an empty root must not load"),
        }
    }

    fn memory_source(entries: Vec<ContentEntry>) -> IndexedSources {
        IndexedSources::from_readers(vec![Box::new(MemorySnapshot::new(
            provenance("fixture"),
            entries,
            Vec::new(),
        ))])
        .expect("the fixture composes")
    }

    fn named(kind: ContentKind, slug: &str, name: &str, description: &str) -> ContentEntry {
        ContentEntry {
            id: ref_id(&format!("fixture:{}/{slug}", kind.as_str())),
            kind,
            name: name.to_owned(),
            description: description.to_owned(),
            data: ContentData::Text,
            provenance: provenance("fixture"),
            item: ItemFacts::default(),
            needs_review: false,
            review_notes: Vec::new(),
            ext: Ext::default(),
        }
    }

    fn autocomplete_ids(source: &IndexedSources, text: &str, kinds: &[ContentKind]) -> Vec<String> {
        source
            .autocomplete(&SearchQuery {
                text,
                kinds,
                limit: 100,
            })
            .expect("the source answers")
            .into_iter()
            .map(|hit| hit.id.as_str().to_owned())
            .collect()
    }

    fn search_ids(
        source: &IndexedSources,
        text: &str,
        kinds: &[ContentKind],
        limit: usize,
    ) -> Vec<String> {
        source
            .search(&SearchQuery { text, kinds, limit })
            .expect("the source answers")
            .into_iter()
            .map(|hit| hit.id.as_str().to_owned())
            .collect()
    }

    fn fire_catalog() -> IndexedSources {
        memory_source(vec![
            named(
                ContentKind::Spell,
                "fire-bolt",
                "Fire Bolt",
                "A mote of fire streaks toward a creature.",
            ),
            named(
                ContentKind::Item,
                "wand-of-fire",
                "Wand of Fire",
                "A gnarled wand.",
            ),
            named(ContentKind::Feat, "bonfire", "Bonfire", "A bonfire burns."),
            named(
                ContentKind::Background,
                "acolyte",
                "Acolyte",
                "You tend a temple's sacred fire.",
            ),
        ])
    }

    #[test]
    fn name_tiers_rank_exact_prefix_word_and_substring_before_descriptions() {
        let source = fire_catalog();

        assert_eq!(
            search_ids(&source, "fire", &[], 100),
            [
                "fixture:spell/fire-bolt",
                "fixture:item/wand-of-fire",
                "fixture:feat/bonfire",
                "fixture:background/acolyte",
            ]
        );
        assert_eq!(
            autocomplete_ids(&source, "fire", &[]),
            [
                "fixture:spell/fire-bolt",
                "fixture:item/wand-of-fire",
                "fixture:feat/bonfire",
            ],
            "autocomplete ignores descriptions"
        );
        assert_eq!(
            autocomplete_ids(&source, "bonfire", &[]),
            ["fixture:feat/bonfire"]
        );
    }

    #[test]
    fn kind_filter_order_decides_exact_name_ties() {
        let source = memory_source(vec![
            named(ContentKind::Spell, "shield", "Shield", "A barrier."),
            named(ContentKind::Item, "shield", "Shield", "A board."),
        ]);

        assert_eq!(
            autocomplete_ids(&source, "shield", &[ContentKind::Item, ContentKind::Spell]),
            ["fixture:item/shield", "fixture:spell/shield"]
        );
        assert_eq!(
            autocomplete_ids(&source, "shield", &[ContentKind::Spell, ContentKind::Item]),
            ["fixture:spell/shield", "fixture:item/shield"]
        );
        assert_eq!(
            autocomplete_ids(&source, "shield", &[]),
            ["fixture:spell/shield", "fixture:item/shield"],
            "unfiltered priority follows ContentKind::ALL order"
        );
    }

    #[test]
    fn empty_queries_and_zero_limits_yield_no_hits() {
        let source = fire_catalog();

        assert!(autocomplete_ids(&source, "", &[]).is_empty());
        assert!(autocomplete_ids(&source, "   ", &[]).is_empty());
        assert!(search_ids(&source, "fire", &[], 0).is_empty());
    }

    #[test]
    fn limit_truncates_after_ranking() {
        let source = fire_catalog();

        assert_eq!(
            search_ids(&source, "fire", &[], 2),
            ["fixture:spell/fire-bolt", "fixture:item/wand-of-fire"]
        );
    }

    #[test]
    fn reruns_are_stable() {
        let source = fire_catalog();

        assert_eq!(
            search_ids(&source, "fire", &[], 100),
            search_ids(&source, "fire", &[], 100)
        );
    }

    #[test]
    fn unicode_names_match_case_insensitively() {
        let source = memory_source(vec![named(
            ContentKind::Feat,
            "elan",
            "Élan",
            "A surge of vitality.",
        )]);

        assert_eq!(
            autocomplete_ids(&source, "ÉLAN", &[]),
            ["fixture:feat/elan"]
        );
        assert_eq!(autocomplete_ids(&source, "él", &[]), ["fixture:feat/elan"]);
    }
}
