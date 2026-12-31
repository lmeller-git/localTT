//! Converter for files in the format of 5etools, in which many people write down
//! their homebrew.
//!
//! The files come from the user; nothing here knows where to get any. One file
//! has records of many kinds, whose texts are trees with tags in them. `library`
//! holds the records and merges those that copy another, `tags` and `text` write
//! Markdown, and `spells`, `items`, `origins` and `classes` make the entries.
//!
//! A record that cannot be read is left out and reported, because the files are
//! written by hand and one mistake should not cost the rest.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::PathBuf,
};

use localtt_core::types::{Namespace, PackAbout, PackKind, PublicationDate, RulesEdition};
use localtt_engine::content::{ContentKind, Provenance};
use serde_json::{Map, Value};

use crate::reference::{
    about::CONVERTED,
    import::{
        ImportError,
        fivetools::{
            library::{Library, field, take_notes},
            text::Writer,
        },
        open5e::{Catalog, Mapped, corrupt, slugify},
    },
    snapshot::SourceSnapshot,
};

mod classes;
mod items;
mod library;
mod origins;
mod spells;
mod tags;
mod text;

/// The name of the format in the report and for the source record of an entry.
const FORMAT: &str = "5etools";

/// What stands for the licence, which the format has no field for.
const NO_LICENSE: &str = "not stated";

/// Kinds that only belong to other records, or that say nothing for a table.
const PARTS: [&str; 10] = [
    "adventure",
    "adventureData",
    "book",
    "bookData",
    "classFeature",
    "itemEntry",
    "itemProperty",
    "itemType",
    "itemTypeAdditionalEntries",
    "subclassFeature",
];

/// Kinds that are nothing but text, with what they become.
const TEXTS: [(&str, ContentKind); 14] = [
    ("condition", ContentKind::Condition),
    ("disease", ContentKind::Condition),
    ("status", ContentKind::Condition),
    ("action", ContentKind::Rule),
    ("cult", ContentKind::Rule),
    ("hazard", ContentKind::Rule),
    ("itemMastery", ContentKind::Rule),
    ("language", ContentKind::Rule),
    ("sense", ContentKind::Rule),
    ("skill", ContentKind::Rule),
    ("table", ContentKind::Rule),
    ("trap", ContentKind::Rule),
    ("variantrule", ContentKind::Rule),
    ("facility", ContentKind::Rule),
];

/// Kinds that a character gets and writes down like a feature.
const FEATURES: [&str; 5] = ["boon", "charoption", "optionalfeature", "psionic", "reward"];

/// What came out of some files.
#[derive(Clone, Debug)]
pub struct Converted {
    /// The entries.
    pub snapshot: SourceSnapshot,
    /// What the files say about the book.
    pub about: PackAbout,
    /// A line for each source in the files: its title, version, authors and
    /// where it is from. Then one for each that something was copied from.
    pub credits: Vec<String>,
    /// A line for each record, or each kind of record, that is not among the
    /// entries, with the reason.
    pub left_out: Vec<String>,
}

/// Converts files in the format of 5etools into one source.
///
/// The files are read together, so that one can copy records of another. `name`
/// is the last part of the namespace, `brew.<name>`; without one it is that of
/// the first source in the files.
///
/// # Errors
///
/// Returns [`ImportError::Unavailable`] for a file that cannot be read, and
/// [`ImportError::Corrupt`] for one that is no such file, for a `name` that
/// cannot be part of a namespace, or when nothing at all could be converted.
#[inline]
pub fn convert(files: &[PathBuf], name: Option<&str>) -> Result<Converted, ImportError> {
    convert_using(files, &[], name)
}

/// As [`convert`], for `files` that build on others.
///
/// A record can copy one of the files in `using` or refer to it. What is in
/// these does not become an entry itself.
///
/// # Errors
///
/// As [`convert`], also for the files in `using`.
#[inline]
pub fn convert_using(
    files: &[PathBuf],
    using: &[PathBuf],
    name: Option<&str>,
) -> Result<Converted, ImportError> {
    let mut library = Library::default();
    let mut origin = Origin::default();
    for path in files {
        let file = read(path)?;
        origin.add(&file);
        library.add(file);
    }
    let mut others = Origin::default();
    for path in using {
        let file = read(path)?;
        others.add(&file);
        library.add_other(file);
    }
    let mut left_out = library.merge_copies();
    let provenance = origin.provenance(name)?;
    let mut work = Conversion {
        catalog: Catalog::of_format(provenance, FORMAT),
        library: &library,
        origin: &origin,
        left_out: Vec::new(),
    };
    work.run();
    let Conversion {
        catalog,
        left_out: more,
        ..
    } = work;
    left_out.extend(more);
    let snapshot = catalog.finish();
    if snapshot.entries.is_empty() {
        let why = left_out.first().map(|why| format!(" ({why})"));
        let why = why.unwrap_or_default();
        let message = format!("there is nothing in it that can be converted{why}");
        return Err(corrupt(&shown(files), message));
    }
    let mut credits = origin.credits();
    let copied = library.copied_from().iter();
    credits.extend(copied.map(|code| format!("with copies from {}", others.credit_of(code))));
    Ok(Converted {
        snapshot,
        about: origin.about(),
        credits,
        left_out,
    })
}

fn shown(files: &[PathBuf]) -> String {
    let names: Vec<String> = files
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    names.join(", ")
}

fn read(path: &PathBuf) -> Result<Map<String, Value>, ImportError> {
    let name = path.display().to_string();
    let bytes = fs::read(path).map_err(|error| ImportError::Unavailable {
        message: format!("{name}: {error}"),
    })?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let value = serde_json::from_slice(bytes).map_err(|error| corrupt(&name, error.to_string()))?;
    match value {
        Value::Object(file) => Ok(file),
        _ => Err(corrupt(
            &name,
            "it is no object with lists of records".to_owned(),
        )),
    }
}

/// Who wrote the files.
#[derive(Debug, Default)]
struct Origin {
    /// The records about the sources, in the order of the files.
    sources: Vec<Value>,
    /// The first source that a record names, for files that say nothing.
    first: Option<String>,
    schools: Map<String, Value>,
    /// Whether the files have an adventure or a book in them, and its group and
    /// date.
    book: Option<Book>,
    /// Every edition that a record names.
    editions: BTreeSet<String>,
}

/// The record about an adventure or a book.
#[derive(Debug)]
struct Book {
    kind: PackKind,
    published: Option<PublicationDate>,
}

impl Book {
    fn of(file: &Map<String, Value>) -> Option<Self> {
        let first = |key: &str| file.get(key).and_then(|records| records.get(0));
        let (kind, record) = match (first("adventure"), first("book")) {
            (Some(adventure), _) => (PackKind::Adventure, adventure),
            (None, Some(book)) => match field(book, "group") {
                "core" => (PackKind::Core, book),
                group if group.starts_with("setting") => (PackKind::Setting, book),
                group if group.starts_with("supplement") => (PackKind::Supplement, book),
                _ => (PackKind::Homebrew, book),
            },
            (None, None) => return None,
        };
        let published = PublicationDate::parse(field(record, "published")).ok();
        Some(Self { kind, published })
    }
}

/// The day the rules of 2024 came out.
const NEW_RULES: &str = "2024-09-17";

impl Origin {
    fn add(&mut self, file: &Map<String, Value>) {
        let meta = file.get("_meta").unwrap_or(&Value::Null);
        for source in meta["sources"].as_array().into_iter().flatten() {
            if !self.sources.contains(source) {
                self.sources.push(source.clone());
            }
        }
        if let Some(schools) = meta["spellSchools"].as_object() {
            self.schools.extend(schools.clone());
        }
        self.book = self.book.take().or_else(|| Book::of(file));
        let records = file.values().filter_map(Value::as_array).flatten();
        let editions = records.clone().map(|record| field(record, "edition"));
        let editions = editions.filter(|edition| !edition.is_empty());
        self.editions.extend(editions.map(str::to_owned));
        let mut records = records;
        let named = records.find_map(|record| record["source"].as_str());
        self.first = self.first.take().or_else(|| named.map(str::to_owned));
    }

    fn provenance(&self, name: Option<&str>) -> Result<Provenance, ImportError> {
        let first = self.sources.first();
        let code = first.map_or("", |source| field(source, "json"));
        let code = [code, self.first.as_deref().unwrap_or_default(), "homebrew"]
            .into_iter()
            .map(slugify)
            .find(|code| !code.is_empty())
            .unwrap_or_default();
        let name = name.unwrap_or(&code);
        let namespace = Namespace::parse(&format!("{CONVERTED}.{name}")).map_err(|_| {
            let rule = "use small letters, digits, - and _";
            corrupt("name", format!("{name:?} cannot name a pack; {rule}"))
        })?;
        let titles: Vec<&str> = self.sources.iter().map(title).collect();
        let credits = self.credits().join("; ");
        Ok(Provenance {
            source: if titles.is_empty() {
                name.to_owned()
            } else {
                titles.join(", ")
            },
            namespace,
            source_revision: first
                .map(|source| field(source, "version"))
                .filter(|version| !version.is_empty())
                .unwrap_or("not stated")
                .to_owned(),
            license: NO_LICENSE.to_owned(),
            attribution: if credits.is_empty() {
                "The file does not say who wrote it.".to_owned()
            } else {
                credits
            },
            url: first
                .map(|source| field(source, "url").to_owned())
                .filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        })
    }

    /// What sort of book it is. The files need not say; whatever is older than
    /// the rules of 2024 was written for those of 2014.
    fn about(&self) -> PackAbout {
        let released = || {
            let first = self.sources.first()?;
            PublicationDate::parse(field(first, "dateReleased")).ok()
        };
        let book = self.book.as_ref();
        let published = book.and_then(|book| book.published.clone());
        let published = published.or_else(released);
        let named: Vec<&str> = self.editions.iter().map(String::as_str).collect();
        let edition = match (named.as_slice(), &published) {
            (["classic"], _) => Some(RulesEdition::Of2014),
            (["one"], _) => Some(RulesEdition::Of2024),
            ([], Some(date)) if date.as_str() < NEW_RULES => Some(RulesEdition::Of2014),
            _ => None,
        };
        let mut by: Vec<&str> = Vec::new();
        for source in &self.sources {
            for author in texts(source, "authors") {
                if !by.contains(&author) {
                    by.push(author);
                }
            }
        }
        PackAbout {
            kind: Some(book.map_or(PackKind::Homebrew, |book| book.kind)),
            edition,
            published,
            by: by.join(", "),
        }
    }

    fn credits(&self) -> Vec<String> {
        self.sources.iter().map(credit).collect()
    }

    /// The record about a source.
    fn source(&self, code: &str) -> Option<&Value> {
        let mut sources = self.sources.iter();
        sources.find(|source| field(source, "json").eq_ignore_ascii_case(code))
    }

    /// Who wrote a source, or only its code when the files do not say.
    fn credit_of(&self, code: &str) -> String {
        self.source(code).map_or_else(|| code.to_owned(), credit)
    }

    /// The short name of a source.
    fn abbreviation(&self, code: &str) -> String {
        self.source(code)
            .map(|source| field(source, "abbreviation"))
            .filter(|short| !short.is_empty())
            .unwrap_or(code)
            .to_owned()
    }
}

fn title(source: &Value) -> &str {
    match field(source, "full") {
        "" => field(source, "json"),
        full => full,
    }
}

fn texts<'a>(source: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    let texts = source[key].as_array().into_iter().flatten();
    texts.filter_map(Value::as_str)
}

fn credit(source: &Value) -> String {
    let names = |key: &str| texts(source, key).collect::<Vec<_>>().join(", ");
    let mut text = title(source).to_owned();
    for (before, value) in [
        (" ", field(source, "version").to_owned()),
        (" by ", names("authors")),
        (", brought into the format by ", names("convertedBy")),
        (", ", field(source, "url").to_owned()),
    ] {
        if !value.is_empty() {
            let _ = write!(text, "{before}{value}");
        }
    }
    text
}

/// The records on their way into the catalog.
struct Conversion<'a> {
    catalog: Catalog,
    library: &'a Library,
    origin: &'a Origin,
    left_out: Vec<String>,
}

impl Conversion<'_> {
    fn run(&mut self) {
        let library = self.library;
        let writer = Writer::new(library);
        let schools = &self.origin.schools;
        self.each("spell", |record| spells::spell(writer, schools, record));
        self.each("monster", |record| Ok(spells::monster(writer, record)));
        self.each("item", |record| Ok(items::item(library, record)));
        self.each("baseitem", |record| Ok(items::item(library, record)));
        self.each("magicvariant", |record| Ok(items::variant(library, record)));
        self.each("race", |record| Ok(origins::race(library, record, None)));
        self.each("subrace", |record| {
            let parent = Some(field(record, "raceName"));
            Ok(origins::race(library, record, parent))
        });
        self.each("background", |record| {
            Ok(origins::background(library, record))
        });
        self.each("feat", |record| Ok(origins::feat(library, record)));
        self.each("class", |record| classes::class(library, record));
        self.each("subclass", |record| Ok(classes::subclass(library, record)));
        for kind in FEATURES {
            self.each(kind, |record| Ok(origins::feature(library, record)));
        }
        for (kind, becomes) in TEXTS {
            self.each(kind, |record| Ok(origins::text(library, becomes, record)));
        }
        self.report_unknown_kinds();
    }

    /// Converts every record of a kind.
    fn each(&mut self, kind: &str, convert: impl Fn(&Value) -> Result<Mapped, String>) {
        for record in self.library.all(kind) {
            let mut record = record.clone();
            let notes = take_notes(&mut record);
            let name = field(&record, "name").to_owned();
            let added = convert(&record).and_then(|mut entry| {
                entry.notes.splice(0..0, notes);
                self.add(kind, &record, entry)
            });
            if let Err(why) = added {
                self.left_out.push(format!("{kind} {name}: {why}"));
            }
        }
    }

    /// Adds an entry. When the name is taken, that of the source tells the two
    /// apart, or for a subclass that of the class.
    fn add(&mut self, kind: &str, record: &Value, mut entry: Mapped) -> Result<(), String> {
        if self.catalog.has(entry.kind, &entry.name) {
            let other = match entry.kind {
                ContentKind::Subclass => field(record, "className").to_owned(),
                _ => self.origin.abbreviation(field(record, "source")),
            };
            entry.name = format!("{} ({other})", entry.name);
        }
        if self.catalog.has(entry.kind, &entry.name) {
            return Err("another one has the same name".to_owned());
        }
        let added = self.catalog.push(kind, record, entry);
        added.map_err(|error| error.to_string())
    }

    fn report_unknown_kinds(&mut self) {
        let known = |kind: &str| {
            const MADE: [&str; 11] = [
                "spell",
                "monster",
                "item",
                "baseitem",
                "magicvariant",
                "race",
                "subrace",
                "background",
                "feat",
                "class",
                "subclass",
            ];
            MADE.contains(&kind)
                || PARTS.contains(&kind)
                || FEATURES.contains(&kind)
                || TEXTS.iter().any(|(text, _)| *text == kind)
                // Pictures and stories, and data for other programs.
                || kind.ends_with("Fluff")
                || ["foundry", "roll20"].iter().any(|other| kind.starts_with(other))
        };
        let unknown: BTreeMap<&str, usize> = self
            .library
            .kinds()
            .filter(|(kind, _)| !known(kind))
            .collect();
        for (kind, count) in unknown {
            self.left_out.push(format!(
                "{count} of the kind {kind}: there is no place for them"
            ));
        }
    }
}

#[cfg(test)]
mod tests;
