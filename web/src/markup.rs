//! Written text as a small tree of blocks, read from Markdown.
//!
//! The view builds page elements from the tree and never from markup, so nothing
//! that a person writes can become part of the page itself. HTML in the text shows
//! as it was typed.

use std::{collections::BTreeMap, iter::Peekable};

use localtt_core::types::RefId;
use localtt_protocol::{
    ContentEntryDto,
    EntityViewDto,
    endpoint::{entity_file_path, reference_file_path},
};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};

/// Text nested deeper than this shows as it was typed.
const MAX_DEPTH: usize = 32;

/// A block of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A paragraph.
    Paragraph(Vec<Inline>),
    /// A heading, 1 being the largest.
    Heading(u8, Vec<Inline>),
    /// A list; a numbered one has the number it starts at.
    List(Option<u64>, Vec<Vec<Block>>),
    /// A quote or side note.
    Quote(Vec<Block>),
    /// Text kept exactly as typed.
    Code(String),
    /// A table: the cells of the heading row, then the other rows.
    Table(Vec<Vec<Inline>>, Vec<Vec<Vec<Inline>>>),
    /// A line across the text.
    Rule,
}

/// A piece of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Plain text.
    Text(String),
    /// Text kept exactly as typed.
    Code(String),
    /// Bold text.
    Strong(Vec<Inline>),
    /// Slanted text.
    Emphasis(Vec<Inline>),
    /// A link to a website or mail address.
    Web(String, Vec<Inline>),
    /// A link to a file of the pack or the document.
    File(FileRef, Vec<Inline>),
    /// A picture of the pack or the document, with the text that describes it.
    Picture(FileRef, String),
    /// A line break.
    Break,
}

/// A file that a text can show or link to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    /// The request path that answers with the bytes.
    pub path: String,
    /// The file name.
    pub name: String,
}

/// Where a text comes from, which decides how it is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextSource {
    /// Each link target that names a file, with that file.
    files: BTreeMap<String, FileRef>,
    /// Whether a single line break only wraps the line.
    wrapped: bool,
}

impl TextSource {
    /// The source of an entry's description.
    ///
    /// The files of a pack wrap their lines, so a single line break there means
    /// nothing. Everywhere else a break stays a break.
    #[must_use]
    pub fn of_entry(entry: &ContentEntryDto) -> Self {
        let files = entry
            .ext
            .iter()
            .find(|(namespace, _)| namespace.as_str() == "src.pack")
            .and_then(|(_, facts)| facts.get("files"))
            .and_then(|files| {
                serde_json::from_value::<BTreeMap<String, String>>(files.clone()).ok()
            })
            .unwrap_or_default();
        let files = files.into_iter().map(|(link, path)| {
            let name = path.rsplit('/').next().unwrap_or_default().to_owned();
            let path = reference_file_path(&path);
            (link, FileRef { path, name })
        });
        Self {
            files: files.collect(),
            wrapped: is_pack(&entry.id),
        }
    }

    /// The source of a text in a document, which can use the files attached to it.
    #[must_use]
    pub fn of_entity(entity: &EntityViewDto) -> Self {
        let files = entity.files.iter().flatten().map(|file| {
            let path = entity_file_path(entity.id, file.id);
            let name = file.name.clone();
            (file.name.clone(), FileRef { path, name })
        });
        Self {
            files: files.collect(),
            wrapped: false,
        }
    }

    /// The same source for a text from a file, whose lines are wrapped.
    #[must_use]
    pub fn wrapped(self) -> Self {
        Self {
            wrapped: true,
            ..self
        }
    }
}

fn is_pack(id: &RefId) -> bool {
    id.namespace().starts_with("pack.")
}

/// Reads `text` as Markdown.
#[must_use]
pub fn parse(text: &str, source: &TextSource) -> Vec<Block> {
    if depth(text) > MAX_DEPTH {
        return vec![Block::Code(text.to_owned())];
    }
    let mut reader = Reader {
        events: events(text).peekable(),
        source,
    };
    reader.blocks()
}

/// The part of a Markdown text under the heading `title`, up to the next
/// heading of the same or a higher rank. The heading itself is left out.
#[must_use]
pub fn section<'a>(text: &'a str, title: &str) -> Option<&'a str> {
    let rank = |line: &str| {
        let marks = line.len() - line.trim_start_matches('#').len();
        (marks > 0 && line[marks..].starts_with(' ')).then_some(marks)
    };
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        match (rank(line), start) {
            (Some(marks), None) if line[marks..].trim().eq_ignore_ascii_case(title.trim()) => {
                start = Some((marks, end));
            }
            (Some(marks), Some((own, from))) if marks <= own => {
                return Some(text[from..offset].trim());
            }
            _ => {}
        }
        offset = end;
    }
    start.map(|(_, from)| text[from..].trim())
}

/// The text of a feature in the description of its class.
///
/// A chosen option has two names, such as `Fighting Style: Defense`. Its own text
/// comes first, else that of the feature.
#[must_use]
pub fn feature_section<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    section(text, name).or_else(|| {
        let (feature, option) = name.split_once(": ")?;
        section(text, option).or_else(|| section(text, feature))
    })
}

fn events(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_TABLES)
}

/// How deep the elements of `text` nest.
fn depth(text: &str) -> usize {
    let mut now = 0_usize;
    let mut most = 0;
    for event in events(text) {
        match event {
            Event::Start(_) => now += 1,
            Event::End(_) => now = now.saturating_sub(1),
            _ => {}
        }
        most = most.max(now);
    }
    most
}

struct Reader<'a> {
    events: Peekable<Parser<'a>>,
    source: &'a TextSource,
}

impl Reader<'_> {
    /// The blocks up to the end of the enclosing element.
    fn blocks(&mut self) -> Vec<Block> {
        let mut blocks = Vec::new();
        // The items of a tight list hold their text without a paragraph.
        let mut loose = Vec::new();
        while let Some(event) = self.events.next() {
            let block = match event {
                Event::End(_) => break,
                Event::Rule => Block::Rule,
                Event::Start(Tag::Paragraph | Tag::HtmlBlock) => {
                    Block::Paragraph(linked(self.line()))
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    Block::Heading(heading(level), linked(self.line()))
                }
                Event::Start(Tag::BlockQuote(_)) => Block::Quote(self.blocks()),
                Event::Start(Tag::CodeBlock(_)) => {
                    Block::Code(plain(&self.line()).trim_end_matches('\n').to_owned())
                }
                Event::Start(Tag::List(start)) => Block::List(start, self.items()),
                Event::Start(Tag::Table(_)) => self.table(),
                other => {
                    loose.extend(self.inline(other));
                    continue;
                }
            };
            flush(&mut loose, &mut blocks);
            blocks.push(block);
        }
        flush(&mut loose, &mut blocks);
        blocks
    }

    /// The children of a list, or the cells of a table row.
    fn items(&mut self) -> Vec<Vec<Block>> {
        let mut items = Vec::new();
        while let Some(Event::Start(_)) = self.events.next() {
            items.push(self.blocks());
        }
        items
    }

    fn table(&mut self) -> Block {
        let mut rows = Vec::new();
        while let Some(Event::Start(_)) = self.events.next() {
            let mut cells = Vec::new();
            while let Some(Event::Start(_)) = self.events.next() {
                cells.push(linked(self.line()));
            }
            rows.push(cells);
        }
        let head = if rows.is_empty() {
            Vec::new()
        } else {
            rows.remove(0)
        };
        Block::Table(head, rows)
    }

    /// The pieces up to the end of the enclosing element.
    fn line(&mut self) -> Vec<Inline> {
        let mut pieces = Vec::new();
        while let Some(event) = self.events.next() {
            if matches!(event, Event::End(_)) {
                break;
            }
            pieces.extend(self.inline(event));
        }
        pieces
    }

    fn inline(&mut self, event: Event<'_>) -> Vec<Inline> {
        let piece = match event {
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                Inline::Text(text.into_string())
            }
            Event::Code(text) => Inline::Code(text.into_string()),
            Event::SoftBreak if self.source.wrapped => Inline::Text(" ".to_owned()),
            Event::SoftBreak | Event::HardBreak => Inline::Break,
            Event::Start(Tag::Strong) => Inline::Strong(self.line()),
            Event::Start(Tag::Emphasis) => Inline::Emphasis(self.line()),
            Event::Start(Tag::Link { dest_url, .. }) => {
                let text = self.line();
                return self.link(&dest_url, text);
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let text = self.line();
                if let Some(path) = self.source.files.get(dest_url.as_ref()) {
                    Inline::Picture(path.clone(), plain(&text))
                } else {
                    return self.link(&dest_url, text);
                }
            }
            Event::Start(_) => return self.line(),
            _ => return Vec::new(),
        };
        vec![piece]
    }

    /// A link to `target`, or just its text when the target is not one to open.
    fn link(&self, target: &str, text: Vec<Inline>) -> Vec<Inline> {
        if let Some(path) = self.source.files.get(target) {
            return vec![Inline::File(path.clone(), text)];
        }
        let scheme = target.split_once(':').map(|(scheme, _)| scheme);
        let opens = scheme.is_some_and(|scheme| {
            ["http", "https", "mailto"]
                .iter()
                .any(|known| scheme.eq_ignore_ascii_case(known))
        });
        if opens {
            vec![Inline::Web(target.to_owned(), text)]
        } else {
            text
        }
    }
}

fn flush(loose: &mut Vec<Inline>, blocks: &mut Vec<Block>) {
    if !loose.is_empty() {
        blocks.push(Block::Paragraph(linked(std::mem::take(loose))));
    }
}

/// Turns the web addresses in plain text into links.
///
/// The parser cuts text at characters such as `_`, so the parts are joined first.
fn linked(pieces: Vec<Inline>) -> Vec<Inline> {
    let mut out = Vec::with_capacity(pieces.len());
    let mut run = String::new();
    for piece in pieces {
        let piece = match piece {
            Inline::Text(text) => {
                run.push_str(&text);
                continue;
            }
            Inline::Strong(inner) => Inline::Strong(linked(inner)),
            Inline::Emphasis(inner) => Inline::Emphasis(linked(inner)),
            other => other,
        };
        split_links(&std::mem::take(&mut run), &mut out);
        out.push(piece);
    }
    split_links(&run, &mut out);
    out
}

/// Adds `text` to `out`, with a link for each web address in it.
fn split_links(text: &str, out: &mut Vec<Inline>) {
    // Text before `plain` is in `out` already; the search goes on from `from`.
    let mut plain = 0;
    let mut from = 0;
    while let Some(start) = next_address(text, from) {
        let address = address(&text[start..]);
        from = start + address.len();
        // The scheme alone is no address, nor is one inside a word.
        let inside_word = text[..start].ends_with(char::is_alphanumeric);
        if inside_word || address.ends_with("://") {
            continue;
        }
        if plain < start {
            out.push(Inline::Text(text[plain..start].to_owned()));
        }
        out.push(Inline::Web(
            address.to_owned(),
            vec![Inline::Text(address.to_owned())],
        ));
        plain = from;
    }
    if plain < text.len() {
        out.push(Inline::Text(text[plain..].to_owned()));
    }
}

/// Where the next web address at or after `from` starts.
fn next_address(text: &str, from: usize) -> Option<usize> {
    ["https://", "http://"]
        .iter()
        .filter_map(|scheme| text[from..].find(scheme))
        .min()
        .map(|at| from + at)
}

/// The address `text` starts with, without the punctuation of the sentence.
fn address(text: &str) -> &str {
    let scheme = text.find("://").map_or(0, |at| at + 3);
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
        .unwrap_or(text.len());
    let mut address = &text[..end];
    while address.len() > scheme {
        let closes =
            address.ends_with(')') && address.matches(')').count() > address.matches('(').count();
        if !closes && !address.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*']) {
            break;
        }
        address = &address[..address.len() - 1];
    }
    address
}

fn heading(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// The text of `pieces` without any formatting.
fn plain(pieces: &[Inline]) -> String {
    pieces
        .iter()
        .map(|piece| match piece {
            Inline::Text(text) | Inline::Code(text) | Inline::Picture(_, text) => text.clone(),
            Inline::Strong(inner)
            | Inline::Emphasis(inner)
            | Inline::Web(_, inner)
            | Inline::File(_, inner) => plain(inner),
            Inline::Break => "\n".to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &str) -> Inline {
        Inline::Text(raw.to_owned())
    }

    fn typed(raw: &str) -> Vec<Block> {
        parse(raw, &TextSource::default())
    }

    fn file(name: &str) -> FileRef {
        FileRef {
            path: format!("/files/{name}"),
            name: name.to_owned(),
        }
    }

    fn pack() -> TextSource {
        TextSource {
            files: BTreeMap::from([
                ("ring.png".to_owned(), file("ring.png")),
                ("map.pdf".to_owned(), file("map.pdf")),
            ]),
            wrapped: true,
        }
    }

    #[test]
    fn typed_lines_stay_lines_and_pack_lines_join() {
        assert_eq!(
            typed("a\nb"),
            [Block::Paragraph(vec![text("a"), Inline::Break, text("b")])]
        );
        assert_eq!(
            parse("a\nb", &pack()),
            [Block::Paragraph(vec![text("a b")])]
        );
    }

    #[test]
    fn headings_lists_quotes_and_rules_are_blocks() {
        assert_eq!(
            typed("## Rage\n\n3. **one**\n4. _two_\n\n> aside\n\n---\n\n    code"),
            [
                Block::Heading(2, vec![text("Rage")]),
                Block::List(
                    Some(3),
                    vec![
                        vec![Block::Paragraph(vec![Inline::Strong(vec![text("one")])])],
                        vec![Block::Paragraph(vec![Inline::Emphasis(vec![text("two")])])],
                    ]
                ),
                Block::Quote(vec![Block::Paragraph(vec![text("aside")])]),
                Block::Rule,
                Block::Code("code".to_owned()),
            ]
        );
    }

    #[test]
    fn a_nested_list_stays_in_its_item() {
        assert_eq!(
            typed("- a\n  - b"),
            [Block::List(
                None,
                vec![vec![
                    Block::Paragraph(vec![text("a")]),
                    Block::List(None, vec![vec![Block::Paragraph(vec![text("b")])]]),
                ]]
            )]
        );
    }

    #[test]
    fn a_table_has_a_heading_row_and_rows() {
        assert_eq!(
            typed("| d6 | Effect |\n|---|---|\n| 1 | Boom |"),
            [Block::Table(
                vec![vec![text("d6")], vec![text("Effect")]],
                vec![vec![vec![text("1")], vec![text("Boom")]]],
            )]
        );
    }

    #[test]
    fn html_shows_as_it_was_typed() {
        let Block::Paragraph(pieces) = &typed("hi <img src=x onerror=alert(1)> <b>you</b>")[0]
        else {
            panic!("one paragraph");
        };
        assert_eq!(plain(pieces), "hi <img src=x onerror=alert(1)> <b>you</b>");
        let block = typed("<script>\nalert(1)\n</script>");
        let Block::Paragraph(pieces) = &block[0] else {
            panic!("one paragraph");
        };
        assert!(plain(pieces).starts_with("<script>"));
    }

    #[test]
    fn only_web_and_mail_links_open() {
        assert_eq!(
            typed("[a](https://example.com) [b](javascript:alert(1)) [c](map.pdf)"),
            [Block::Paragraph(vec![
                Inline::Web("https://example.com".to_owned(), vec![text("a")]),
                text(" b c"),
            ])]
        );
    }

    /// The link a bare address becomes.
    fn bare(address: &str) -> Inline {
        Inline::Web(address.to_owned(), vec![text(address)])
    }

    #[test]
    fn a_bare_web_address_becomes_a_link() {
        assert_eq!(
            typed("Read https://example.com/my_back_story.pdf, then rest."),
            [Block::Paragraph(vec![
                text("Read "),
                bare("https://example.com/my_back_story.pdf"),
                text(", then rest."),
            ])]
        );
        assert_eq!(
            typed("(see http://a.example/x_(y)) **https://b.example?q=1&r=2**"),
            [Block::Paragraph(vec![
                text("(see "),
                bare("http://a.example/x_(y)"),
                text(") "),
                Inline::Strong(vec![bare("https://b.example?q=1&r=2")]),
            ])]
        );
        assert_eq!(
            typed("- https://a.example\n- b"),
            [Block::List(
                None,
                vec![
                    vec![Block::Paragraph(vec![bare("https://a.example")])],
                    vec![Block::Paragraph(vec![text("b")])],
                ]
            )]
        );
    }

    #[test]
    fn what_is_no_address_stays_text() {
        for raw in [
            "https:// alone",
            "xhttps://a.example",
            "file:///home/me/story.pdf",
            "javascript:alert(1)",
        ] {
            assert_eq!(typed(raw), [Block::Paragraph(vec![text(raw)])], "{raw}");
        }
        assert_eq!(
            typed("[https://a.example](https://b.example)"),
            [Block::Paragraph(vec![Inline::Web(
                "https://b.example".to_owned(),
                vec![text("https://a.example")]
            )])]
        );
    }

    #[test]
    fn pictures_come_from_the_pack_and_never_from_the_web() {
        assert_eq!(
            parse(
                "![The ring](ring.png)[Map](map.pdf)![Far](https://example.com/a.png)",
                &pack()
            ),
            [Block::Paragraph(vec![
                Inline::Picture(file("ring.png"), "The ring".to_owned()),
                Inline::File(file("map.pdf"), vec![text("Map")]),
                Inline::Web("https://example.com/a.png".to_owned(), vec![text("Far")]),
            ])]
        );
    }

    #[test]
    fn a_chosen_option_opens_its_own_text_or_that_of_the_feature() {
        let text =
            "### Fighting Style\n\nOne of:\n\n#### Defense\n\n+1 to AC.\n\n### Smite\n\nHit.";

        assert_eq!(feature_section(text, "Smite"), Some("Hit."));
        assert_eq!(
            feature_section(text, "Fighting Style: Defense"),
            Some("+1 to AC.")
        );
        let whole = feature_section(text, "Fighting Style: Brawling").expect("the feature");
        assert!(whole.starts_with("One of:"), "{whole}");
        assert_eq!(feature_section(text, "Rage: Bear"), None);
        assert_eq!(feature_section(text, "Rage"), None);
    }

    #[test]
    fn a_section_ends_at_the_next_heading_of_its_rank() {
        let text = "### Rage\n\nAngry.\n\n#### Ending\n\nTired.\n\n### Rage Beyond\n\nEnd.";

        assert_eq!(
            section(text, "rage"),
            Some("Angry.\n\n#### Ending\n\nTired.")
        );
        assert_eq!(section(text, "Ending"), Some("Tired."));
        assert_eq!(section(text, "Rage Beyond"), Some("End."));
        assert_eq!(section(text, "Angry."), None);
    }

    #[test]
    fn a_page_shows_its_own_files() {
        let entity: EntityViewDto = serde_json::from_value(serde_json::json!({
            "id": "018f0000-0000-7000-8000-000000000001",
            "kind": "note",
            "owner": "018f0000-0000-7000-8000-000000000002",
            "parent": null,
            "rev": 1,
            "writable": true,
            "hidden": [],
            "files": [{
                "id": "018f0000-0000-7000-8000-000000000003",
                "name": "The map.png",
                "size": 3,
            }],
        }))
        .expect("an entity view");
        let blocks = parse(
            "![Crypt](<The map.png>)\n![](other.png)",
            &TextSource::of_entity(&entity),
        );
        let Block::Paragraph(pieces) = &blocks[0] else {
            panic!("one paragraph");
        };
        let Inline::Picture(map, about) = &pieces[0] else {
            panic!("a picture: {pieces:?}");
        };
        assert_eq!(about, "Crypt");
        assert_eq!(map.name, "The map.png");
        assert_eq!(
            map.path,
            "/api/v1/entities/018f0000-0000-7000-8000-000000000001\
             /files/018f0000-0000-7000-8000-000000000003"
        );
        assert!(
            !pieces[1..]
                .iter()
                .any(|piece| matches!(piece, Inline::Picture(..)))
        );
    }

    #[test]
    fn absurd_nesting_shows_as_typed() {
        let raw = ">".repeat(5_000);
        assert_eq!(typed(&raw), [Block::Code(raw)]);
    }
}
