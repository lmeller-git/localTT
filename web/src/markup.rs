//! Written text as a small tree of blocks, read from Markdown.
//!
//! The view builds page elements from the tree and never from markup, so nothing
//! that a person writes can become part of the page itself. HTML in the text shows
//! as it was typed.

use std::{collections::BTreeMap, iter::Peekable};

use localtt_core::types::RefId;
use localtt_protocol::ContentEntryDto;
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
    /// A link to a file of a pack, by served path.
    File(String, Vec<Inline>),
    /// A picture of a pack, by served path, with the text that describes it.
    Picture(String, String),
    /// A line break.
    Break,
}

/// Where a text comes from, which decides how it is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextSource {
    /// Each link that names a file, with the served path it stands for.
    files: BTreeMap<String, String>,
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
            .and_then(|files| serde_json::from_value(files.clone()).ok())
            .unwrap_or_default();
        Self {
            files,
            wrapped: is_pack(&entry.id),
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
                Event::Start(Tag::Paragraph | Tag::HtmlBlock) => Block::Paragraph(self.line()),
                Event::Start(Tag::Heading { level, .. }) => {
                    Block::Heading(heading(level), self.line())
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
                cells.push(self.line());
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
        blocks.push(Block::Paragraph(std::mem::take(loose)));
    }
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

    fn pack() -> TextSource {
        TextSource {
            files: BTreeMap::from([
                ("ring.png".to_owned(), "pack.home/items/ring.png".to_owned()),
                ("map.pdf".to_owned(), "pack.home/items/map.pdf".to_owned()),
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
            [Block::Paragraph(vec![text("a"), text(" "), text("b")])]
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
                text(" "),
                text("b"),
                text(" "),
                text("c"),
            ])]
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
                Inline::Picture("pack.home/items/ring.png".to_owned(), "The ring".to_owned()),
                Inline::File("pack.home/items/map.pdf".to_owned(), vec![text("Map")]),
                Inline::Web("https://example.com/a.png".to_owned(), vec![text("Far")]),
            ])]
        );
    }

    #[test]
    fn absurd_nesting_shows_as_typed() {
        let raw = ">".repeat(5_000);
        assert_eq!(typed(&raw), [Block::Code(raw)]);
    }
}
