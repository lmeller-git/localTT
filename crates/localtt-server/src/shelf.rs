//! The packs a campaign uses: the choice, the file it is kept in and the source
//! that is made of it.
//!
//! The choice belongs to the campaign and not to the data root, because another
//! campaign may be played with other books. It is no part of the campaign itself:
//! what a sheet links to stays linked, and is found again with the pack.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
};

use localtt_adapter::reference::{
    EntryError,
    HandPack,
    IndexedSources,
    KnownPack,
    LayeredSources,
    PackSelection,
};
use localtt_core::types::{Namespace, RefId};
use localtt_engine::content::{
    CatalogEntry,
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

/// The namespace of the free rules, which nearly every form needs.
const RULES: &str = "srd2014";

/// What the name of a new pack starts with.
const BY_HAND: &str = "pack.";

/// An entry to keep in a pack that is written by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEntry {
    /// The name of the pack, which may be new.
    pub pack: String,
    /// What the entry describes.
    pub kind: ContentKind,
    /// The whole file.
    pub text: String,
    /// The entry of this pack that it is written over.
    pub instead: Option<RefId>,
}

/// A source that can be exchanged while others read from it.
///
/// Each call sees one source as a whole. Two calls may see different ones, as
/// if a pack had been added between them.
pub(crate) struct LiveSource(RwLock<Arc<dyn ReferenceSource>>);

impl LiveSource {
    fn new(source: Arc<dyn ReferenceSource>) -> Self {
        Self(RwLock::new(source))
    }

    fn now(&self) -> Arc<dyn ReferenceSource> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn exchange(&self, source: Arc<dyn ReferenceSource>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = source;
    }
}

impl ReferenceSource for LiveSource {
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        self.now().get(id)
    }

    fn is_dm_only(&self, id: &RefId) -> bool {
        self.now().is_dm_only(id)
    }

    fn file_users(&self, path: &str) -> Vec<RefId> {
        self.now().file_users(path)
    }

    fn read_file(&self, path: &str) -> Result<Option<Vec<u8>>, ContentFault> {
        self.now().read_file(path)
    }

    fn search(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        self.now().search(query)
    }

    fn autocomplete(&self, query: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        self.now().autocomplete(query)
    }

    fn subclasses(&self, class: &str) -> Result<Vec<ContentSummary>, ContentFault> {
        self.now().subclasses(class)
    }

    fn list(&self, kind: ContentKind) -> Result<Vec<ContentSummary>, ContentFault> {
        self.now().list(kind)
    }

    fn spells(&self) -> Result<Vec<SpellSummary>, ContentFault> {
        self.now().spells()
    }

    fn items(&self) -> Result<Vec<ItemSummary>, ContentFault> {
        self.now().items()
    }

    fn catalog(&self) -> Result<Vec<CatalogEntry>, ContentFault> {
        self.now().catalog()
    }

    fn sources(&self) -> Vec<Provenance> {
        self.now().sources()
    }
}

/// The packs that are there and which of them are used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packs {
    /// Every pack, by name.
    pub packs: Vec<KnownPack>,
    /// What does not work as somebody meant it, one line each.
    pub notes: Vec<String>,
}

/// Where a shelf finds its packs and keeps the choice.
pub(crate) struct ShelfPaths {
    /// The packs that come with the program.
    pub(crate) shipped: PathBuf,
    /// The packs of the data root.
    pub(crate) reference: PathBuf,
    /// The file with the choice.
    pub(crate) choice: PathBuf,
}

/// The packs of one campaign.
pub(crate) struct Shelf {
    paths: ShelfPaths,
    live: Arc<LiveSource>,
    state: Mutex<State>,
}

struct State {
    selection: PackSelection,
    packs: Packs,
}

impl Shelf {
    /// Loads the packs that were chosen before, or all.
    pub(crate) fn open(paths: ShelfPaths) -> Self {
        let (selection, problem) = match read_choice(&paths.choice) {
            Ok(selection) => (selection, None),
            Err(error) => (
                PackSelection::default(),
                Some(format!(
                    "{}: {error}; using every pack",
                    paths.choice.display()
                )),
            ),
        };
        let (source, mut packs) = load(&paths, &selection);
        packs.notes.extend(problem);
        Self {
            paths,
            live: Arc::new(LiveSource::new(source)),
            state: Mutex::new(State { selection, packs }),
        }
    }

    /// The source, which follows every later choice.
    pub(crate) fn source(&self) -> Arc<dyn ReferenceSource> {
        Arc::clone(&self.live) as Arc<dyn ReferenceSource>
    }

    /// What is on the shelf.
    pub(crate) fn packs(&self) -> Packs {
        self.state().packs.clone()
    }

    /// Uses another selection from now on and keeps it.
    ///
    /// The packs are read again, so this also finds new and changed ones. When
    /// the choice cannot be written, nothing changes.
    pub(crate) fn choose(&self, selection: PackSelection) -> io::Result<Packs> {
        let mut state = self.state();
        if selection != state.selection {
            write_choice(&self.paths.choice, &selection)?;
        }
        let (source, packs) = load(&self.paths, &selection);
        self.live.exchange(source);
        *state = State { selection, packs };
        Ok(state.packs.clone())
    }

    /// Keeps an entry and reads the packs again. See [`HandPack::write`].
    pub(crate) fn keep(&self, entry: &NewEntry) -> Result<RefId, EntryError> {
        let mut state = self.state();
        let (dir, namespace) = self.by_hand(&state, &entry.pack)?;
        let id = HandPack::new(&dir, &namespace).write(
            entry.kind,
            &entry.text,
            entry.instead.as_ref(),
        )?;
        let (source, packs) = load(&self.paths, &state.selection);
        self.live.exchange(source);
        state.packs = packs;
        Ok(id)
    }

    /// The file of an entry in a pack that is written by hand.
    pub(crate) fn entry_file(&self, id: &RefId) -> io::Result<Option<String>> {
        let state = self.state();
        match self.by_hand(&state, id.namespace()) {
            Ok((dir, namespace)) => HandPack::new(&dir, &namespace).entry(id),
            Err(_) => Ok(None),
        }
    }

    /// The folder of a pack that is used and written by hand, or of a new one.
    fn by_hand(&self, state: &State, name: &str) -> Result<(PathBuf, Namespace), EntryError> {
        let invalid = |message: String| EntryError::Invalid(message);
        let namespace = Namespace::parse(name)
            .map_err(|_| invalid(format!("{name:?} is no name for a pack")))?;
        let known = state.packs.packs.iter().find(|pack| pack.name == name);
        match known {
            Some(pack) if pack.by_hand => {
                let own = || self.paths.reference.join(name);
                Ok((pack.folder.clone().unwrap_or_else(own), namespace))
            }
            None if name.starts_with(BY_HAND) => Ok((self.paths.reference.join(name), namespace)),
            Some(_) | None => Err(invalid(format!("{name} is not a pack to write in"))),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn load(paths: &ShelfPaths, selection: &PackSelection) -> (Arc<dyn ReferenceSource>, Packs) {
    let LayeredSources {
        source,
        skipped,
        notes,
        packs,
    } = IndexedSources::selected(&paths.shipped, &paths.reference, selection);
    let left_out = skipped
        .iter()
        .map(|skipped| format!("left out: {}: {}", skipped.path.display(), skipped.fault));
    let no_rules = packs
        .iter()
        .all(|pack| pack.name != RULES)
        .then(|| format!("the free rules are not here yet: run `localtt packs build {RULES}`"));
    let notes = no_rules.into_iter().chain(left_out).chain(notes).collect();
    (Arc::new(source), Packs { packs, notes })
}

fn read_choice(path: &Path) -> io::Result<PackSelection> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(PackSelection::default()),
        Err(error) => Err(error),
    }
}

/// Writes the file beside the old one and puts it in its place.
fn write_choice(path: &Path, selection: &PackSelection) -> io::Result<()> {
    let mut fresh = path.as_os_str().to_owned();
    fresh.push(".tmp");
    fs::write(&fresh, serde_json::to_vec_pretty(selection)?)?;
    fs::rename(&fresh, path)
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;

    use localtt_adapter::reference::FixtureSource;
    use tempfile::TempDir;

    use super::*;

    const PACK: &str = "name = \"Home\"\nauthor = \"Me\"\n";
    const ITEM: &str = "+++\nname = \"Odd Hat\"\n+++\nIt is odd.\n";

    fn write_pack(dir: &Path) {
        fs::create_dir_all(dir.join("items")).expect("the folder");
        fs::write(dir.join("pack.toml"), PACK).expect("the manifest");
        fs::write(dir.join("items/odd-hat.md"), ITEM).expect("the item");
    }

    fn open(root: &TempDir) -> Shelf {
        Shelf::open(ShelfPaths {
            shipped: root.path().join("shipped"),
            reference: root.path().join("reference"),
            choice: root.path().join("campaign.packs.json"),
        })
    }

    fn shelf() -> (TempDir, Shelf) {
        let root = TempDir::new().expect("a temporary directory");
        fs::create_dir_all(root.path().join("shipped")).expect("the folder");
        write_pack(&root.path().join("reference/pack.home"));
        let shelf = open(&root);
        (root, shelf)
    }

    fn finds(source: &dyn ReferenceSource, pack: &str) -> bool {
        let id = RefId::parse(&format!("{pack}:item/odd-hat")).expect("a literal reference");
        source.get(&id).expect("the source works").is_some()
    }

    fn off(name: &str) -> PackSelection {
        PackSelection {
            off: [name.to_owned()].into(),
            folders: Vec::new(),
        }
    }

    /// A fault has no equality, so the written form is compared.
    fn same(left: &impl Debug, right: &impl Debug) {
        assert_eq!(format!("{left:?}"), format!("{right:?}"));
    }

    #[test]
    fn a_choice_counts_at_once_and_after_a_restart() {
        let (root, shelf) = shelf();
        let source = shelf.source();
        assert!(finds(&*source, "pack.home"));
        assert_eq!(source.sources().len(), 1);

        let packs = shelf.choose(off("pack.home")).expect("the choice is kept");

        assert!(!packs.packs[0].used);
        assert!(!finds(&*source, "pack.home"));
        assert!(!open(&root).packs().packs[0].used);

        shelf
            .choose(PackSelection::default())
            .expect("the choice is kept");
        assert!(finds(&*source, "pack.home"));
    }

    #[test]
    fn missing_rules_are_announced_with_the_command_that_builds_them() {
        let (root, shelf) = shelf();
        assert!(shelf.packs().notes[0].contains("localtt packs build srd2014"));

        write_pack(&root.path().join("reference/srd2014"));
        let packs = shelf.choose(off(RULES)).expect("the choice is kept");

        assert!(packs.notes.is_empty(), "{:?}", packs.notes);
    }

    #[test]
    fn choosing_the_same_again_reads_the_packs_again() {
        let (root, shelf) = shelf();
        write_pack(&root.path().join("reference/pack.more"));
        assert_eq!(shelf.packs().packs.len(), 1);

        let packs = shelf
            .choose(PackSelection::default())
            .expect("nothing to write");

        assert_eq!(packs.packs.len(), 2);
        assert!(!root.path().join("campaign.packs.json").exists());
    }

    #[test]
    fn a_folder_without_a_pack_stays_in_the_list_with_the_reason() {
        let (root, shelf) = shelf();
        write_pack(&root.path().join("elsewhere/pack.far"));
        let selection = PackSelection {
            folders: vec![
                root.path().join("elsewhere/pack.far"),
                root.path().join("nowhere"),
            ],
            ..PackSelection::default()
        };

        let packs = shelf.choose(selection).expect("the choice is kept");

        assert!(finds(&*shelf.source(), "pack.far"));
        let wrong = packs.packs.iter().find(|pack| pack.problem.is_some());
        assert!(wrong.is_some_and(|pack| !pack.used && pack.folder.is_some()));
        assert!(packs.notes.iter().any(|note| note.contains("nowhere")));
    }

    #[test]
    fn every_read_reaches_the_source_that_counts_now() {
        let (_root, shelf) = shelf();
        let first = shelf.source();
        let fixture = FixtureSource::new();
        shelf.live.exchange(Arc::new(FixtureSource::new()));

        let query = SearchQuery {
            text: "a",
            kinds: &[],
            limit: 50,
        };
        same(&first.search(&query), &fixture.search(&query));
        same(&first.autocomplete(&query), &fixture.autocomplete(&query));
        same(&first.spells(), &fixture.spells());
        same(&first.items(), &fixture.items());
        same(&first.catalog(), &fixture.catalog());
        same(&first.sources(), &fixture.sources());
        same(&first.subclasses("fighter"), &fixture.subclasses("fighter"));
        let kind = ContentKind::Item;
        same(&first.list(kind), &fixture.list(kind));
        assert!(!first.list(kind).expect("the fixture works").is_empty());
        let id = &FixtureSource::catalog()[0].id;
        same(&first.get(id), &fixture.get(id));
        same(&first.is_dm_only(id), &fixture.is_dm_only(id));
        same(&first.file_users("a/b.png"), &fixture.file_users("a/b.png"));
        same(&first.read_file("a/b.png"), &fixture.read_file("a/b.png"));
    }

    #[test]
    fn a_choice_that_cannot_be_read_uses_every_pack() {
        let (root, _shelf) = shelf();
        fs::create_dir_all(root.path().join("campaign.packs.json")).expect("the folder");

        assert!(open(&root).packs().packs[0].used);
    }

    #[test]
    fn a_damaged_choice_uses_every_pack_and_says_so() {
        let (root, _shelf) = shelf();
        fs::write(root.path().join("campaign.packs.json"), "{").expect("the file");

        let packs = open(&root).packs();

        assert!(packs.packs[0].used);
        let notes = packs.notes.join("\n");
        assert!(notes.contains("using every pack"), "{notes}");
    }

    #[test]
    fn a_choice_that_cannot_be_kept_changes_nothing() {
        let (root, shelf) = shelf();
        fs::create_dir_all(root.path().join("campaign.packs.json.tmp")).expect("the folder");

        assert!(shelf.choose(off("pack.home")).is_err());

        assert!(shelf.packs().packs[0].used);
        assert!(finds(&*shelf.source(), "pack.home"));
    }

    fn new_hat(pack: &str) -> NewEntry {
        NewEntry {
            pack: pack.to_owned(),
            kind: ContentKind::Item,
            text: "+++\nname = \"New Hat\"\n+++\nIt is new.\n".to_owned(),
            instead: None,
        }
    }

    #[test]
    fn a_kept_entry_counts_at_once() {
        let (root, shelf) = shelf();
        let source = shelf.source();
        let far = root.path().join("far/pack.far");
        write_pack(&far);
        shelf
            .choose(PackSelection {
                folders: vec![far.clone()],
                ..PackSelection::default()
            })
            .expect("the choice is kept");

        for pack in ["pack.home", "pack.far", "pack.new"] {
            let id = shelf.keep(&new_hat(pack)).expect("it is kept");
            assert_eq!(id.as_str(), format!("{pack}:item/new-hat"));
            assert!(source.get(&id).expect("the source works").is_some());
            let file = shelf.entry_file(&id).expect("it is read");
            assert_eq!(file, Some(new_hat(pack).text));
        }

        assert!(far.join("items/new-hat.md").is_file());
        assert!(
            shelf
                .packs()
                .packs
                .iter()
                .any(|pack| pack.name == "pack.new")
        );
        assert!(matches!(
            shelf.keep(&new_hat("pack.home")),
            Err(EntryError::Taken(_))
        ));
    }

    #[test]
    fn only_packs_written_by_hand_take_entries() {
        let (root, shelf) = shelf();
        shelf.choose(off("pack.home")).expect("the choice is kept");

        for pack in [
            "pack.home",
            "srd2014",
            "brew.new",
            "pack./../far",
            "pack..x",
            "",
        ] {
            let refused = shelf.keep(&new_hat(pack));
            assert!(matches!(refused, Err(EntryError::Invalid(_))), "{pack}");
        }

        let hat = RefId::parse("srd2014:item/new-hat").expect("a literal reference");
        assert_eq!(shelf.entry_file(&hat).expect("nothing is wrong"), None);
        assert!(!root.path().join("reference/brew.new").exists());
    }
}
