//! The pictures and other files that the entries of a pack link to
//! (`docs/packs.md`).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

use localtt_core::types::RefId;
use pulldown_cmark::{Event, Options, Parser, Tag};

/// The endings of the pictures the browser shows.
const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// The largest file that is served, in bytes.
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;

/// One linked file of a pack.
pub(crate) struct LinkedFile {
    /// Where it is on disk, with links resolved.
    location: PathBuf,
    /// The entries that link to it.
    users: BTreeSet<RefId>,
}

impl LinkedFile {
    /// The entries that link to the file.
    pub(crate) fn users(&self) -> impl Iterator<Item = &RefId> {
        self.users.iter()
    }

    /// The bytes of the file.
    pub(crate) fn read(&self) -> std::io::Result<Vec<u8>> {
        fs::read(&self.location)
    }
}

/// The linked files of a pack by served path, `<namespace>/<path in the pack>`.
pub(crate) type LinkedFiles = BTreeMap<String, LinkedFile>;

/// The links in a description that name a file: those without a scheme, that are
/// not a jump inside the page. The flag tells a picture from a link.
pub(crate) fn file_links(description: &str) -> BTreeSet<(String, bool)> {
    Parser::new_ext(description, Options::ENABLE_TABLES)
        .filter_map(|event| match event {
            Event::Start(Tag::Image { dest_url, .. }) => Some((dest_url.into_string(), true)),
            Event::Start(Tag::Link { dest_url, .. }) => Some((dest_url.into_string(), false)),
            _ => None,
        })
        .filter(|(link, _)| !link.is_empty() && !link.starts_with('#') && !has_scheme(link))
        .collect()
}

/// Whether a link names a protocol, such as `https:`.
fn has_scheme(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || "+-.".contains(char))
    })
}

/// Finds the file that `link` names, seen from `folder` in the pack at `root`.
/// Returns its path in the pack and its place on disk.
///
/// The error says what is wrong with the link.
pub(crate) fn link_file(
    root: &Path,
    folder: &Path,
    link: &str,
    picture: bool,
) -> Result<(String, PathBuf), String> {
    let path = inside(folder, &decode(link)).ok_or("it leaves the pack")?;
    let ending = path
        .extension()
        .and_then(|ending| ending.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ["md", "toml"].contains(&ending.as_str()) {
        return Err("text files of the pack are not served".to_owned());
    }
    if picture && !PICTURES.contains(&ending.as_str()) {
        return Err("a picture must be PNG, JPEG or WebP".to_owned());
    }
    let missing = "it is not in the pack";
    let root = root.canonicalize().map_err(|_| missing)?;
    let location = root.join(&path).canonicalize().map_err(|_| missing)?;
    if !location.starts_with(&root) {
        return Err("it leaves the pack".to_owned());
    }
    let facts = fs::metadata(&location).map_err(|_| missing)?;
    if !facts.is_file() {
        return Err(missing.to_owned());
    }
    if facts.len() > MAX_FILE_BYTES {
        return Err(format!(
            "it is larger than {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    let served = path
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()
        .ok_or("its name is not readable text")?
        .join("/");
    Ok((served, location))
}

/// Adds `user` to the file served at `path`.
pub(crate) fn record(files: &mut LinkedFiles, path: String, location: PathBuf, user: &RefId) {
    files
        .entry(path)
        .or_insert_with(|| LinkedFile {
            location,
            users: BTreeSet::new(),
        })
        .users
        .insert(user.clone());
}

/// `link` seen from `folder`, or `None` when it climbs out of the pack.
fn inside(folder: &Path, link: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in Path::new(link).components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

/// Undoes `%20` and the like; a sequence that is not valid stays as written.
fn decode(link: &str) -> String {
    let mut bytes = Vec::with_capacity(link.len());
    let mut rest = link.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let hex = after
            .get(..2)
            .filter(|_| first == b'%')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match hex {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| link.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_without_a_scheme_name_files() {
        let links = file_links(
            "![Ring](ring.png) [map](../maps/crypt.pdf) [site](https://example.com/a.png) \
             [mail](mailto:a@b.c) [up](#top) ![far](http://example.com/b.png) `[x](code.png)`",
        );

        assert_eq!(
            links,
            BTreeSet::from([
                ("ring.png".to_owned(), true),
                ("../maps/crypt.pdf".to_owned(), false),
            ])
        );
    }

    #[test]
    fn a_path_cannot_climb_out_of_the_pack() {
        let items = Path::new("items");
        assert_eq!(
            inside(items, "../maps/a.pdf"),
            Some(PathBuf::from("maps/a.pdf"))
        );
        assert_eq!(inside(items, "./a.png"), Some(PathBuf::from("items/a.png")));
        assert_eq!(inside(items, "../../secret"), None);
        assert_eq!(inside(items, "/etc/passwd"), None);
    }

    #[test]
    fn escapes_are_undone_once() {
        assert_eq!(decode("old%20map.pdf"), "old map.pdf");
        assert_eq!(decode("%252e"), "%2e");
        assert_eq!(decode("50%.png"), "50%.png");
        assert_eq!(decode("%+1.png"), "%+1.png");
    }
}
