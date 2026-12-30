//! What the browser does with an attached file.

use localtt_core::types::{AttachedFile, FileId};
use localtt_protocol::{EntityViewBodyDto, EntityViewDto, endpoint::MAX_FILE_BYTES};

/// The largest text that shows inside a page, in bytes.
const MAX_TEXT: u64 = 512 * 1024;

/// How a file opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A picture, shown in the page.
    Picture,
    /// A text or Markdown file, shown in the page.
    Text,
    /// A PDF, which the browser shows in a new tab.
    Pdf,
    /// Anything else is saved.
    Other,
}

/// How the file called `name` with `size` bytes opens.
///
/// The endings match the media types the server answers with.
#[must_use]
pub fn kind(name: &str, size: u64) -> FileKind {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    match ending.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" => FileKind::Picture,
        "md" | "markdown" | "txt" if size <= MAX_TEXT => FileKind::Text,
        "pdf" => FileKind::Pdf,
        _ => FileKind::Other,
    }
}

/// Whether the file called `name` shows as a picture.
#[must_use]
pub fn is_picture(name: &str) -> bool {
    kind(name, 0) == FileKind::Picture
}

/// The attached file that is the portrait, when it is one that can be shown.
#[must_use]
pub fn portrait(files: &[AttachedFile], portrait: FileId) -> Option<&AttachedFile> {
    files
        .iter()
        .find(|file| file.id == portrait && is_picture(&file.name))
}

/// The newest of the `attached` files that was not `known` before.
#[must_use]
pub fn added(known: &[AttachedFile], attached: &[AttachedFile]) -> Option<FileId> {
    let mut newest = attached.iter().rev().map(|file| file.id);
    newest.find(|id| known.iter().all(|file| file.id != *id))
}

/// A size as people read it.
#[must_use]
pub fn size_label(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * KB;
    if bytes >= MB {
        let tenths = bytes * 10 / MB;
        format!("{}.{} MB", tenths / 10, tenths % 10)
    } else {
        format!("{} KB", bytes.div_ceil(KB))
    }
}

/// Refuses a file that is too large before it is sent.
///
/// # Errors
///
/// A display message that names the file.
#[expect(
    clippy::cast_precision_loss,
    reason = "the browser counts in floats, and the limit is far below their precision"
)]
pub fn check(name: &str, size: f64) -> Result<(), String> {
    if size > MAX_FILE_BYTES as f64 {
        return Err(format!(
            "{name} is too large; a file can have {}",
            size_label(MAX_FILE_BYTES as u64)
        ));
    }
    Ok(())
}

/// The text that shows or links the file from the page it is attached to.
#[must_use]
pub fn embed_text(name: &str, kind: FileKind) -> String {
    let target = target(name);
    match kind {
        FileKind::Picture => format!("![]({target})"),
        FileKind::Text | FileKind::Pdf | FileKind::Other => format!("[{name}]({target})"),
    }
}

/// Whether `text` shows or links the file called `name`.
#[must_use]
pub fn mentions(text: &str, name: &str) -> bool {
    text.contains(&format!("]({})", target(name))) || text.contains(&format!("](<{name}>)"))
}

/// The name as a link target, which must not have a bare space or bracket.
fn target(name: &str) -> String {
    if name.contains([' ', '(', ')']) {
        format!("<{name}>")
    } else {
        name.to_owned()
    }
}

/// The text of a page; a sheet or an item has none.
#[must_use]
pub fn page_text(entity: &EntityViewDto) -> Option<&str> {
    use localtt_core::types::HandoutContent;

    match entity.body.as_ref()? {
        EntityViewBodyDto::Note(note) => Some(&note.text),
        EntityViewBodyDto::Handout(handout) => match &handout.content {
            HandoutContent::Text { text } => Some(text),
            HandoutContent::Item { .. } | HandoutContent::Loot { .. } => None,
        },
        EntityViewBodyDto::Statblock(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ending_decides_how_a_file_opens() {
        assert_eq!(kind("Map.PNG", 1), FileKind::Picture);
        assert_eq!(kind("story.md", 1), FileKind::Text);
        assert_eq!(kind("story.md", MAX_TEXT + 1), FileKind::Other);
        assert_eq!(kind("sheet.pdf", 1), FileKind::Pdf);
        assert_eq!(kind("page.html", 1), FileKind::Other);
        assert_eq!(kind("map.svg", 1), FileKind::Other);
        assert_eq!(kind("png", 1), FileKind::Other);
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_label(0), "0 KB");
        assert_eq!(size_label(3), "1 KB");
        assert_eq!(size_label(48_213), "48 KB");
        assert_eq!(size_label(MAX_FILE_BYTES as u64), "20.0 MB");
        assert_eq!(size_label(1_300_000), "1.2 MB");
    }

    #[test]
    fn a_file_over_the_limit_is_named() {
        assert_eq!(check("a.pdf", MAX_FILE_BYTES as f64), Ok(()));
        let refused = check("a.pdf", MAX_FILE_BYTES as f64 + 1.0);
        assert_eq!(
            refused,
            Err("a.pdf is too large; a file can have 20.0 MB".to_owned())
        );
    }

    fn attached(name: &str) -> AttachedFile {
        AttachedFile {
            id: FileId::new(),
            name: name.to_owned(),
            size: 1,
        }
    }

    #[test]
    fn a_portrait_is_an_attached_picture() {
        let files = [attached("story.md"), attached("face.png")];
        assert_eq!(portrait(&files, files[1].id), Some(&files[1]));
        assert_eq!(portrait(&files, files[0].id), None);
        assert_eq!(portrait(&files, FileId::new()), None);
    }

    #[test]
    fn the_newest_unknown_file_was_added() {
        let files = [attached("a.png"), attached("b.png"), attached("c.png")];
        assert_eq!(added(&files[..1], &files), Some(files[2].id));
        assert_eq!(added(&files, &files), None);
    }

    #[test]
    fn a_page_knows_the_files_it_mentions() {
        for name in ["map.png", "The crypt (old).png", "story.pdf"] {
            let text = embed_text(name, kind(name, 1));
            assert!(mentions(&text, name), "{text}");
        }
        assert_eq!(embed_text("map.png", FileKind::Picture), "![](map.png)");
        assert!(mentions("![A map](<map.png>)", "map.png"));
        assert!(!mentions("the map.png is lost", "map.png"));
        assert!(!mentions("![](my-map.png)", "map.png"));
    }
}
