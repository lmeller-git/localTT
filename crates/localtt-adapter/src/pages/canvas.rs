//! Fonts, and marks on a page: text and simple shapes.
//!
//! Marks are collected first and written at the end, when the number of pages is
//! known. Lengths are in points, from the top left corner of a page.

use std::{cell::RefCell, collections::BTreeMap};

use krilla::{
    Document,
    color::rgb,
    geom::{Path, PathBuilder, Point, Rect},
    num::NormalizedF32,
    page::PageSettings,
    paint::{Fill, FillRule, Stroke},
    surface::Surface,
    text::{Font, GlyphId, KrillaGlyph},
};
use rustybuzz::{Direction, Face, Feature, UnicodeBuffer, ttf_parser::Tag};

/// The size of an A4 page.
pub(super) const PAGE: (f32, f32) = (595.0, 842.0);

/// Stands in for a character that the font does not have.
const UNKNOWN: char = '?';

/// Figures of one height and width. Those that Alegreya shows by itself stand on
/// different heights, so a 0 reads as an "o".
const FIGURES: [Feature; 2] = [
    Feature {
        tag: Tag::from_bytes(b"lnum"),
        value: 1,
        start: 0,
        end: u32::MAX,
    },
    Feature {
        tag: Tag::from_bytes(b"tnum"),
        value: 1,
        start: 0,
        end: u32::MAX,
    },
];

/// The fonts of the pages (see `fonts/README.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Typeface {
    /// Alegreya Sans.
    Regular,
    /// Alegreya Sans, bold.
    Bold,
    /// Alegreya with small capitals, bold.
    Title,
}

/// The colours of the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
    /// Text.
    Black,
    /// Labels and asides.
    Muted,
    /// Headings.
    Title,
    /// Frames and rules.
    Gold,
}

impl From<Ink> for rgb::Color {
    #[inline]
    fn from(ink: Ink) -> Self {
        match ink {
            Ink::Black => Self::new(0x1f, 0x1a, 0x17),
            Ink::Muted => Self::new(0x62, 0x58, 0x50),
            Ink::Title => Self::new(0x58, 0x18, 0x0d),
            Ink::Gold => Self::new(0xb8, 0x97, 0x55),
        }
    }
}

/// How a piece of text looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) face: Typeface,
    pub(super) size: f32,
    pub(super) ink: Ink,
}

/// A rectangle on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Area {
    pub(super) fn right(&self) -> f32 {
        self.left + self.width
    }

    pub(super) fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// One thing drawn on a page.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Mark {
    /// One line of text; `at` is the left end of its baseline.
    Text {
        at: (f32, f32),
        style: Style,
        text: String,
    },
    /// The outline of a rectangle.
    Frame { area: Area, ink: Ink },
    /// A horizontal line from `from`.
    Rule {
        from: (f32, f32),
        width: f32,
        ink: Ink,
    },
    /// A small square to tick, ticked when `ticked`.
    Square { area: Area, ticked: bool },
    /// A small circle around `center`, inked when `filled`.
    Dot {
        center: (f32, f32),
        radius: f32,
        filled: bool,
    },
}

/// One font, for measuring and for writing.
struct Loaded {
    face: Face<'static>,
    font: Font,
}

impl Loaded {
    fn new(data: &'static [u8]) -> Self {
        Self {
            face: Face::from_slice(data, 0).expect("a bundled font is readable"),
            font: Font::new(data.into(), 0).expect("a bundled font is readable"),
        }
    }

    /// The glyphs of `text`, with lengths for a font size of one.
    fn shape(&self, text: &str) -> Vec<KrillaGlyph> {
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(Direction::LeftToRight);
        let shaped = rustybuzz::shape(&self.face, &FIGURES, buffer);
        let size = f64::from(self.face.units_per_em());
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a length of a glyph needs no more precision"
        )]
        let scaled = |length: i32| (f64::from(length) / size) as f32;
        let starts: Vec<usize> = shaped
            .glyph_infos()
            .iter()
            .map(|glyph| glyph.cluster as usize)
            .collect();
        let glyphs = shaped.glyph_infos().iter().zip(shaped.glyph_positions());
        glyphs
            .enumerate()
            .map(|(index, (glyph, position))| {
                let start = starts[index];
                let later = starts[index..].iter().find(|other| **other > start);
                KrillaGlyph::new(
                    GlyphId::new(glyph.glyph_id),
                    scaled(position.x_advance),
                    scaled(position.x_offset),
                    scaled(position.y_offset),
                    scaled(position.y_advance),
                    start..later.copied().unwrap_or(text.len()),
                    None,
                )
            })
            .collect()
    }
}

/// The bundled fonts.
pub(super) struct Fonts {
    regular: Loaded,
    bold: Loaded,
    title: Loaded,
    /// The width of every character measured so far, at a font size of one.
    widths: RefCell<BTreeMap<(Typeface, char), f32>>,
}

impl Fonts {
    pub(super) fn load() -> Self {
        Self {
            regular: Loaded::new(include_bytes!("../../fonts/AlegreyaSans-Regular.ttf")),
            bold: Loaded::new(include_bytes!("../../fonts/AlegreyaSans-Bold.ttf")),
            title: Loaded::new(include_bytes!("../../fonts/AlegreyaSC-Bold.ttf")),
            widths: RefCell::default(),
        }
    }

    fn face(&self, face: Typeface) -> &Loaded {
        match face {
            Typeface::Regular => &self.regular,
            Typeface::Bold => &self.bold,
            Typeface::Title => &self.title,
        }
    }

    /// `text` with only what the font can show. Line breaks stay.
    pub(super) fn printable(&self, face: Typeface, text: &str) -> String {
        let face = &self.face(face).face;
        let text = text.replace("\r\n", "\n");
        let shown = text.chars().filter_map(|c| match c {
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => Some('\n'),
            c if c.is_whitespace() => Some(' '),
            // Joiners, direction marks and variants, which have no look.
            '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' => None,
            c if c.is_control() => None,
            c if face.glyph_index(c).is_some() => Some(c),
            _ => Some(UNKNOWN),
        });
        shown.collect()
    }

    /// The width of one character. Pairs that move closer together are ignored,
    /// so a line can come out slightly shorter than its measure.
    pub(super) fn char_width(&self, style: Style, c: char) -> f32 {
        let mut widths = self.widths.borrow_mut();
        let width = widths.entry((style.face, c)).or_insert_with(|| {
            let glyphs = self.face(style.face).shape(c.encode_utf8(&mut [0; 4]));
            glyphs.iter().map(|glyph| glyph.x_advance).sum()
        });
        *width * style.size
    }

    /// The width of `text`.
    pub(super) fn width(&self, style: Style, text: &str) -> f32 {
        text.chars().map(|c| self.char_width(style, c)).sum()
    }
}

/// Draws the collected pages into `document`.
pub(super) fn draw(document: &mut Document, fonts: &Fonts, pages: &[Vec<Mark>]) {
    let (width, height) = PAGE;
    for marks in pages {
        let settings = PageSettings::from_wh(width, height).expect("a page has a size");
        let mut page = document.start_page_with(settings);
        let mut surface = page.surface();
        for mark in marks {
            draw_mark(&mut surface, fonts, mark);
        }
        surface.finish();
        page.finish();
    }
}

fn draw_mark(surface: &mut Surface<'_>, fonts: &Fonts, mark: &Mark) {
    match mark {
        Mark::Text { at, style, text } => {
            fill_with(surface, style.ink);
            let loaded = fonts.face(style.face);
            surface.draw_glyphs(
                Point::from_xy(at.0, at.1),
                &loaded.shape(text),
                loaded.font.clone(),
                text,
                style.size,
                false,
            );
        }
        Mark::Frame { area, ink } => {
            stroke_with(surface, *ink, 0.8);
            draw_path(surface, |path| rectangle(path, *area));
        }
        Mark::Rule { from, width, ink } => {
            stroke_with(surface, *ink, 0.8);
            draw_path(surface, |path| {
                path.move_to(from.0, from.1);
                path.line_to(from.0 + width, from.1);
            });
        }
        Mark::Square { area, ticked } => {
            stroke_with(surface, Ink::Black, 0.7);
            draw_path(surface, |path| {
                rectangle(path, *area);
                if *ticked {
                    path.move_to(area.left, area.top);
                    path.line_to(area.right(), area.bottom());
                    path.move_to(area.right(), area.top);
                    path.line_to(area.left, area.bottom());
                }
            });
        }
        Mark::Dot {
            center,
            radius,
            filled,
        } => {
            if *filled {
                fill_with(surface, Ink::Black);
            } else {
                stroke_with(surface, Ink::Black, 0.7);
            }
            draw_path(surface, |path| circle(path, *center, *radius));
        }
    }
}

fn fill_with(surface: &mut Surface<'_>, ink: Ink) {
    surface.set_stroke(None);
    surface.set_fill(Some(Fill {
        paint: rgb::Color::from(ink).into(),
        opacity: NormalizedF32::ONE,
        rule: FillRule::NonZero,
    }));
}

fn stroke_with(surface: &mut Surface<'_>, ink: Ink, width: f32) {
    surface.set_fill(None);
    surface.set_stroke(Some(Stroke {
        paint: rgb::Color::from(ink).into(),
        width,
        ..Stroke::default()
    }));
}

fn draw_path(surface: &mut Surface<'_>, build: impl FnOnce(&mut PathBuilder)) {
    let mut path = PathBuilder::new();
    build(&mut path);
    let path: Option<Path> = path.finish();
    if let Some(path) = path {
        surface.draw_path(&path);
    }
}

fn rectangle(path: &mut PathBuilder, area: Area) {
    let rectangle = Rect::from_xywh(area.left, area.top, area.width, area.height);
    path.push_rect(rectangle.expect("an area has a size"));
}

/// A circle of four curves.
fn circle(path: &mut PathBuilder, (x, y): (f32, f32), radius: f32) {
    let pull = radius * 0.552_28;
    path.move_to(x + radius, y);
    path.cubic_to(x + radius, y + pull, x + pull, y + radius, x, y + radius);
    path.cubic_to(x - pull, y + radius, x - radius, y + pull, x - radius, y);
    path.cubic_to(x - radius, y - pull, x - pull, y - radius, x, y - radius);
    path.cubic_to(x + pull, y - radius, x + radius, y - pull, x + radius, y);
    path.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(face: Typeface) -> Style {
        Style {
            face,
            size: 10.0,
            ink: Ink::Black,
        }
    }

    #[test]
    fn unknown_characters_are_marked_and_invisible_ones_dropped() {
        let fonts = Fonts::load();
        for (text, shown) in [
            ("Ægir Þorláksson", "Ægir Þorláksson"),
            ("Łucja, Борис", "Łucja, Борис"),
            ("a\tb\u{a0}c", "a b c"),
            ("one\r\ntwo\rthree\n", "one\ntwo\nthree\n"),
            ("龍 \u{1f600}\u{fe0f}", "? ?"),
            ("a\u{200b}b\u{7}", "ab"),
        ] {
            assert_eq!(fonts.printable(Typeface::Regular, text), shown);
        }
    }

    #[test]
    fn every_figure_is_as_wide_as_the_others() {
        let fonts = Fonts::load();
        for face in [Typeface::Regular, Typeface::Bold, Typeface::Title] {
            let widths: Vec<f32> = ('0'..='9')
                .map(|figure| fonts.char_width(style(face), figure))
                .collect();
            assert!(widths.iter().all(|width| *width == widths[0]), "{widths:?}");
            assert!(widths[0] > 0.0);
        }
    }

    #[test]
    fn a_line_is_never_much_wider_than_its_measure() {
        let fonts = Fonts::load();
        let text = "Two-handed fighting, 1d12+3 slashing (Avernus)";
        for face in [Typeface::Regular, Typeface::Bold, Typeface::Title] {
            let style = style(face);
            let drawn: f32 = fonts
                .face(face)
                .shape(text)
                .iter()
                .map(|g| g.x_advance)
                .sum();
            assert!(drawn * style.size <= fonts.width(style, text) + 1.0);
        }
    }
}
