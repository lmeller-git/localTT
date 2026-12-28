//! Text and rows that flow through the columns of the pages.

use std::{collections::VecDeque, mem};

use super::canvas::{Area, Fonts, Ink, Mark, PAGE, Style, Typeface};

/// The space around the content of a page.
pub(super) const MARGIN: f32 = 36.0;
/// Where the content of a page ends; the footer is below.
pub(super) const BOTTOM: f32 = PAGE.1 - 46.0;
/// The space between two columns.
pub(super) const GUTTER: f32 = 18.0;
/// The height of a line for a font size of one.
const LEADING: f32 = 1.25;
/// The side of a box to tick, and its distance to the next one.
const TICK: (f32, f32) = (8.0, 3.0);

/// Running text.
pub(super) const BODY: Style = Style {
    face: Typeface::Regular,
    size: 9.5,
    ink: Ink::Black,
};
/// Names in running text.
pub(super) const STRONG: Style = Style {
    face: Typeface::Bold,
    ..BODY
};
/// Asides.
pub(super) const ASIDE: Style = Style {
    size: 8.5,
    ink: Ink::Muted,
    ..BODY
};
/// Labels of boxes.
pub(super) const LABEL: Style = Style { size: 7.5, ..ASIDE };
/// Section headings.
pub(super) const HEADING: Style = Style {
    face: Typeface::Title,
    size: 13.0,
    ink: Ink::Title,
};
/// Headings within a section.
pub(super) const SUBHEADING: Style = Style {
    size: 10.5,
    ..HEADING
};

/// The height of a line in `style`.
pub(super) fn line_height(style: Style) -> f32 {
    style.size * LEADING
}

/// Text in several styles.
#[derive(Clone, Debug, Default)]
pub(super) struct Text(Vec<(Style, String)>);

impl Text {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// The same text with `text` at the end.
    pub(super) fn with(mut self, style: Style, text: impl Into<String>) -> Self {
        self.0.push((style, text.into()));
        self
    }

    fn printable(&self, fonts: &Fonts) -> Self {
        let shown = |(style, text): &(Style, String)| (*style, fonts.printable(style.face, text));
        Self(self.0.iter().map(shown).collect())
    }
}

/// A part of a text that is not broken unless it is wider than a line.
#[derive(Clone, Copy, Debug)]
enum Word<'a> {
    Break,
    Word {
        style: Style,
        text: &'a str,
        width: f32,
        /// Whether a space comes before it.
        spaced: bool,
    },
}

/// The pieces of one line, each with its distance to the start of the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Line {
    pieces: Vec<(f32, Style, String)>,
    width: f32,
}

impl Line {
    fn push(&mut self, gap: f32, style: Style, text: &str, width: f32) {
        match self.pieces.last_mut() {
            Some((_, last, piece)) if *last == style => {
                if gap > 0.0 {
                    piece.push(' ');
                }
                piece.push_str(text);
            }
            _ => self.pieces.push((self.width + gap, style, text.to_owned())),
        }
        self.width += gap + width;
    }

    fn height(&self) -> f32 {
        let heights = self.pieces.iter().map(|(_, style, _)| line_height(*style));
        heights.reduce(f32::max).unwrap_or(line_height(BODY) / 2.0)
    }

    /// Writes the line with its top left corner at `at`.
    pub(super) fn write(self, at: (f32, f32), marks: &mut Vec<Mark>) {
        let sizes = self.pieces.iter().map(|(_, style, _)| style.size);
        let baseline = at.1 + sizes.fold(0.0, f32::max);
        marks.extend(self.pieces.into_iter().map(|(x, style, text)| Mark::Text {
            at: (at.0 + x, baseline),
            style,
            text,
        }));
    }
}

/// The words of a printable text.
fn words<'a>(fonts: &Fonts, text: &'a Text) -> VecDeque<Word<'a>> {
    let mut words = VecDeque::new();
    let mut spaced = false;
    for (style, text) in &text.0 {
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                words.push_back(Word::Break);
                spaced = false;
            }
            for (index, word) in line.split(' ').enumerate() {
                spaced |= index > 0;
                if !word.is_empty() {
                    words.push_back(Word::Word {
                        style: *style,
                        text: word,
                        width: fonts.width(*style, word),
                        spaced: mem::take(&mut spaced),
                    });
                }
            }
        }
    }
    words
}

/// Takes as many words as fit into `width`; `None` when no word is left.
fn take_line(fonts: &Fonts, words: &mut VecDeque<Word<'_>>, width: f32) -> Option<Line> {
    let mut line = Line::default();
    words.front()?;
    while let Some(word) = words.pop_front() {
        let Word::Word {
            style,
            text,
            width: wide,
            spaced,
        } = word
        else {
            break;
        };
        let gap = if spaced && !line.pieces.is_empty() {
            fonts.char_width(style, ' ')
        } else {
            0.0
        };
        if line.width + gap + wide <= width {
            line.push(gap, style, text, wide);
        } else if line.pieces.is_empty() {
            let (end, taken) = longest_start(fonts, style, text, width);
            line.push(0.0, style, &text[..end], taken);
            if end < text.len() {
                words.push_front(Word::Word {
                    style,
                    text: &text[end..],
                    width: wide - taken,
                    spaced: false,
                });
            }
            break;
        } else {
            words.push_front(word);
            break;
        }
    }
    Some(line)
}

/// Where a word that is too long is cut for `width`, and how wide the start is.
/// At least one character is taken.
fn longest_start(fonts: &Fonts, style: Style, text: &str, width: f32) -> (usize, f32) {
    let mut taken = 0.0;
    for (index, c) in text.char_indices() {
        let wide = fonts.char_width(style, c);
        if index > 0 && taken + wide > width {
            return (index, taken);
        }
        taken += wide;
    }
    (text.len(), taken)
}

/// Content that fills one column after another.
pub(super) struct Flow<'f> {
    pub(super) fonts: &'f Fonts,
    pages: Vec<Vec<Mark>>,
    /// The columns of the first page. Later pages have two of the same width.
    first: [Area; 2],
    column: usize,
    y: f32,
}

impl<'f> Flow<'f> {
    /// Starts below what is already on the first page.
    pub(super) fn new(fonts: &'f Fonts, first_page: Vec<Mark>, first: [Area; 2]) -> Self {
        Self {
            fonts,
            pages: vec![first_page],
            first,
            column: 0,
            y: first[0].top,
        }
    }

    /// The finished pages.
    pub(super) fn into_pages(self) -> Vec<Vec<Mark>> {
        self.pages
    }

    /// The column that is being filled.
    pub(super) fn area(&self) -> Area {
        if self.pages.len() == 1 {
            return self.first[self.column];
        }
        let width = (PAGE.0 - 2.0 * MARGIN - GUTTER) / 2.0;
        let left = if self.column == 0 {
            MARGIN
        } else {
            MARGIN + width + GUTTER
        };
        Area {
            left,
            top: MARGIN,
            width,
            height: BOTTOM - MARGIN,
        }
    }

    /// Goes on at the top of the next column.
    pub(super) fn next_column(&mut self) {
        if self.column == 0 {
            self.column = 1;
        } else {
            self.column = 0;
            self.pages.push(Vec::new());
        }
        self.y = self.area().top;
    }

    /// Goes on at the top of a column that is not on the first page.
    pub(super) fn next_part(&mut self) {
        if self.pages.len() == 1 {
            self.column = 1;
        }
        self.next_column();
    }

    /// Whether `height` is left in this column.
    pub(super) fn fits(&self, height: f32) -> bool {
        self.y + height <= self.area().bottom()
    }

    /// Goes to the next column unless `height` is left in this one.
    fn reserve(&mut self, height: f32) {
        if !self.fits(height) && self.y > self.area().top {
            self.next_column();
        }
    }

    /// Leaves room, except at the top of a column.
    pub(super) fn gap(&mut self, height: f32) {
        if self.y > self.area().top {
            self.y += height;
        }
    }

    fn marks(&mut self) -> &mut Vec<Mark> {
        self.pages.last_mut().expect("there is a page")
    }

    /// The heading of a section, never alone at the end of a column.
    pub(super) fn heading(&mut self, title: &str) {
        self.gap(9.0);
        let height = line_height(HEADING) + 4.0;
        self.reserve(height + 2.0 * line_height(BODY));
        self.single(HEADING, title);
        let area = self.area();
        let from = (area.left, self.y);
        self.marks().push(Mark::Rule {
            from,
            width: area.width,
            ink: Ink::Gold,
        });
        self.y += 4.0;
    }

    /// The heading of a part of a section.
    pub(super) fn subheading(&mut self, title: &str) {
        self.gap(3.0);
        self.reserve(line_height(SUBHEADING) + line_height(BODY));
        self.single(SUBHEADING, title);
    }

    /// One line, cut off when it is too long.
    fn single(&mut self, style: Style, text: &str) {
        let area = self.area();
        let line = fitted(self.fonts, style, text, area.width);
        let at = (area.left, self.y);
        line.write(at, self.marks());
        self.y += line_height(style);
    }

    /// The height of `text` in the current column.
    pub(super) fn height(&self, text: &Text) -> f32 {
        let text = text.printable(self.fonts);
        let mut words = words(self.fonts, &text);
        let width = self.area().width;
        let mut height = 0.0;
        while let Some(line) = take_line(self.fonts, &mut words, width) {
            height += line.height();
        }
        height
    }

    /// A paragraph, which goes on in the next column when it does not fit.
    pub(super) fn paragraph(&mut self, text: &Text) {
        self.indented(0.0, text);
    }

    /// A paragraph with room on its left.
    pub(super) fn indented(&mut self, indent: f32, text: &Text) {
        let fonts = self.fonts;
        let text = text.printable(fonts);
        let mut words = words(fonts, &text);
        while let Some(line) = {
            // The width can change with the column.
            self.reserve(line_height(BODY));
            take_line(fonts, &mut words, self.area().width - indent)
        } {
            let height = line.height();
            let at = (self.area().left + indent, self.y);
            line.write(at, self.marks());
            self.y += height;
        }
    }

    /// A paragraph after a small circle.
    pub(super) fn dotted(&mut self, filled: bool, text: &Text) {
        self.reserve(line_height(BODY));
        let center = (self.area().left + 4.0, self.y + BODY.size * 0.68);
        self.marks().push(Mark::Dot {
            center,
            radius: 2.4,
            filled,
        });
        self.indented(12.0, text);
    }

    /// A name with a value at the right end of the line.
    pub(super) fn row(&mut self, name: Style, text: &str, value: &str) {
        self.reserve(line_height(name) + line_height(ASIDE));
        let area = self.area();
        let value = fitted(self.fonts, STRONG, value, area.width / 2.0);
        let name = fitted(self.fonts, name, text, area.width - value.width - 6.0);
        let y = self.y;
        self.y += name.height().max(value.height());
        let right = area.right() - value.width;
        name.write((area.left, y), self.marks());
        value.write((right, y), self.marks());
    }

    /// A name with a box for each use, ticked when it is `spent`.
    pub(super) fn tracker(&mut self, name: &str, spent: &[bool]) {
        const NAME_WIDTH: f32 = 96.0;
        let (side, gap) = TICK;
        self.reserve(line_height(BODY));
        let mut left = NAME_WIDTH;
        let mut squares = Vec::with_capacity(spent.len());
        let mut rows = 0.0;
        for ticked in spent {
            if left + side > self.area().width {
                left = NAME_WIDTH;
                rows += 1.0;
            }
            squares.push((left, rows, *ticked));
            left += side + gap;
        }
        let height = line_height(BODY) + 1.0;
        self.reserve((rows + 1.0) * height);
        let area = self.area();
        let y = self.y;
        let name = fitted(self.fonts, BODY, name, NAME_WIDTH - 6.0);
        name.write((area.left, y), self.marks());
        self.marks()
            .extend(squares.into_iter().map(|(left, row, ticked)| Mark::Square {
                area: Area {
                    left: area.left + left,
                    top: y + row * height + 1.8,
                    width: side,
                    height: side,
                },
                ticked,
            }));
        self.y += (rows + 1.0) * height;
    }

    /// Boxes of the same width beside each other.
    pub(super) fn cells(&mut self, cells: &[Cell], size: f32) {
        const GAP: f32 = 6.0;
        let height = size * 1.2 + line_height(LABEL) + 5.0;
        self.reserve(height + GAP);
        let area = self.area();
        let mut left = area.left;
        let count = cells.iter().fold(0.0, |count, _| count + 1.0);
        let width = (area.width - GAP * (count - 1.0)) / count;
        for cell in cells {
            let area = Area {
                left,
                top: self.y,
                width,
                height,
            };
            let fonts = self.fonts;
            cell.write(fonts, area, size, self.marks());
            left += width + GAP;
        }
        self.y += height + GAP;
    }

    /// Puts something of its own into this column, `height` high.
    pub(super) fn custom(&mut self, height: f32, write: impl FnOnce(&Fonts, Area, &mut Vec<Mark>)) {
        self.reserve(height);
        let area = Area {
            top: self.y,
            height,
            ..self.area()
        };
        let fonts = self.fonts;
        write(fonts, area, self.marks());
        self.y += height;
    }
}

/// A box with a label below its content.
#[derive(Clone, Debug)]
pub(super) struct Cell {
    label: &'static str,
    content: Content,
}

#[derive(Clone, Debug)]
enum Content {
    Value(String),
    /// Circles of which the first ones are filled.
    Dots(u8, u8),
}

impl Cell {
    pub(super) fn value(label: &'static str, value: impl Into<String>) -> Self {
        Self {
            label,
            content: Content::Value(value.into()),
        }
    }

    pub(super) fn dots(label: &'static str, filled: u8, count: u8) -> Self {
        Self {
            label,
            content: Content::Dots(filled, count),
        }
    }

    fn write(&self, fonts: &Fonts, area: Area, size: f32, marks: &mut Vec<Mark>) {
        marks.push(Mark::Frame {
            area,
            ink: Ink::Gold,
        });
        let middle = area.left + area.width / 2.0;
        match &self.content {
            Content::Value(value) => {
                let style = Style { size, ..STRONG };
                let at = (middle, area.top + 1.0);
                marks.extend(centered(fonts, style, value, at, area.width - 6.0));
            }
            Content::Dots(filled, count) => {
                const STEP: f32 = 13.0;
                let start = middle - STEP * f32::from(count.saturating_sub(1)) / 2.0;
                marks.extend((0..*count).map(|index| Mark::Dot {
                    center: (
                        start + STEP * f32::from(index),
                        area.top + 1.0 + size * 0.65,
                    ),
                    radius: 4.0,
                    filled: index < *filled,
                }));
            }
        }
        let below = area.bottom() - line_height(LABEL) - 1.5;
        marks.extend(centered(
            fonts,
            LABEL,
            self.label,
            (middle, below),
            area.width - 2.0,
        ));
    }
}

/// A line around `at`, its top in the middle.
fn centered(fonts: &Fonts, style: Style, text: &str, at: (f32, f32), width: f32) -> Vec<Mark> {
    let line = fitted(fonts, style, text, width);
    let mut marks = Vec::new();
    let left = at.0 - line.width / 2.0;
    line.write((left, at.1), &mut marks);
    marks
}

/// `text` as one line, cut off with dots when it is wider than `width`.
pub(super) fn fitted(fonts: &Fonts, style: Style, text: &str, width: f32) -> Line {
    const DOTS: &str = "...";
    let text = fonts.printable(style.face, text).replace('\n', " ");
    let text = text.trim();
    let wide = fonts.width(style, text);
    let mut line = Line::default();
    if wide <= width {
        line.push(0.0, style, text, wide);
    } else {
        let room = width - fonts.width(style, DOTS);
        let (end, _) = longest_start(fonts, style, text, room);
        let cut = format!("{}{DOTS}", text[..end].trim_end());
        line.push(0.0, style, &cut, fonts.width(style, &cut));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Area = Area {
        left: 0.0,
        top: 100.0,
        width: 200.0,
        height: 60.0,
    };

    fn lines(fonts: &Fonts, text: &Text, width: f32) -> Vec<String> {
        let mut words = words(fonts, text);
        let mut lines = Vec::new();
        while let Some(line) = take_line(fonts, &mut words, width) {
            assert!(line.width <= width + 0.01, "{line:?}");
            let pieces = line.pieces.into_iter().map(|(_, _, text)| text);
            lines.push(pieces.collect::<Vec<_>>().join("|"));
        }
        lines
    }

    #[test]
    fn text_breaks_at_spaces_and_line_ends() {
        let fonts = Fonts::load();
        let text = Text::new()
            .with(STRONG, "Rage. ")
            .with(BODY, "Hits  harder,\n\ntakes less");
        assert_eq!(
            lines(&fonts, &text, 500.0),
            ["Rage.|Hits harder,", "", "takes less"]
        );
        let narrow = fonts.width(BODY, "takes les");
        let text = Text::new().with(BODY, "takes less");
        assert_eq!(lines(&fonts, &text, narrow), ["takes", "less"]);
    }

    #[test]
    fn a_word_wider_than_the_line_is_cut() {
        let fonts = Fonts::load();
        let word = "Donaudampfschifffahrt".repeat(20);
        let text = Text::new().with(BODY, format!("a {word}"));
        let lines = lines(&fonts, &text, 60.0);
        assert_eq!(lines[0], "a");
        assert_eq!(lines[1..].concat(), word);
        // Even a column narrower than a letter comes to an end.
        assert_eq!(lines_of_nothing(&fonts), 3);
    }

    /// How many lines three letters take without any room.
    fn lines_of_nothing(fonts: &Fonts) -> usize {
        let text = Text::new().with(BODY, "abc");
        let mut words = words(fonts, &text);
        std::iter::from_fn(|| take_line(fonts, &mut words, 0.0)).count()
    }

    #[test]
    fn long_text_goes_on_in_the_next_column_and_page() {
        let fonts = Fonts::load();
        let second = Area {
            left: 220.0,
            ..WIDE
        };
        let mut flow = Flow::new(&fonts, Vec::new(), [WIDE, second]);
        let words: Vec<String> = (0..2000).map(|number| number.to_string()).collect();

        flow.paragraph(&Text::new().with(BODY, words.join(" ")));

        let columns = |page: &[Mark]| {
            let mut lefts: Vec<f32> = Vec::new();
            for mark in page {
                let Mark::Text { at, .. } = mark else {
                    panic!("only text is expected: {mark:?}");
                };
                if !lefts.contains(&at.0) {
                    lefts.push(at.0);
                }
                assert!(at.1 < PAGE.1 - MARGIN);
            }
            lefts.len()
        };
        let pages = flow.into_pages();
        assert!(pages.len() > 1);
        assert_eq!(columns(&pages[0]), 2);
        let written: Vec<&str> = pages
            .iter()
            .flatten()
            .flat_map(|mark| match mark {
                Mark::Text { text, .. } => text.split(' '),
                _ => panic!("only text is expected: {mark:?}"),
            })
            .collect();
        assert_eq!(written, words);
    }

    #[test]
    fn a_heading_stays_with_its_text() {
        let fonts = Fonts::load();
        let second = Area {
            left: 220.0,
            ..WIDE
        };
        let mut flow = Flow::new(&fonts, Vec::new(), [WIDE, second]);
        flow.custom(40.0, |_, _, _| {});

        flow.heading("Features");

        assert_eq!(flow.area(), second);
    }

    #[test]
    fn what_does_not_fit_on_one_line_is_cut_off() {
        let fonts = Fonts::load();
        let long = fitted(&fonts, BODY, "Longsword of the Ninth Legion", 60.0);
        assert!(long.width <= 60.0);
        assert!(long.pieces[0].2.ends_with("..."));
        let short = fitted(&fonts, BODY, "Dagger", 60.0);
        assert_eq!(short.pieces[0].2, "Dagger");
    }
}
