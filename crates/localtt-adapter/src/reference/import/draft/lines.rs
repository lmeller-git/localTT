//! Pasted text on its way back into paragraphs.
//!
//! A page of a book ends its lines where the column ends, a web page only where
//! a paragraph does, and both lose what was a heading.

/// Names that always stand above a part of a stat block.
const SECTIONS: [&str; 7] = [
    "Traits",
    "Actions",
    "Bonus Actions",
    "Reactions",
    "Legendary Actions",
    "Mythic Actions",
    "Lair Actions",
];

/// Words that a title writes small.
const SMALL_WORDS: [&str; 17] = [
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "into", "of", "on", "or", "the", "to",
    "with", "vs",
];

/// A column of a book is not wider than this many letters.
const WIDEST_COLUMN: usize = 130;

/// What the text of one kind of entry looks like.
pub(super) struct Layout {
    /// Words that start a line with a fact, such as `Range:`. One that ends in a
    /// colon may also follow another fact on the same line.
    pub(super) labels: &'static [&'static str],
    /// Whether the line under the name says what kind of thing it is.
    pub(super) has_kind: bool,
}

/// A pasted text.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Paste {
    /// Its first line.
    pub(super) name: String,
    /// Such as `Medium beast, unaligned`.
    pub(super) kind: String,
    pub(super) parts: Vec<Part>,
}

/// One part of a pasted text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Heading(String),
    /// A label of the layout and what it says.
    Fact(&'static str, String),
    Text(String),
}

impl Paste {
    /// What the first of these labels says.
    pub(super) fn fact(&self, labels: &[&str]) -> Option<&str> {
        self.parts.iter().find_map(|part| match part {
            Part::Fact(label, value) if labels.contains(label) => Some(value.as_str()),
            Part::Fact(..) | Part::Heading(_) | Part::Text(_) => None,
        })
    }

    /// Whether anything stands under a heading.
    pub(super) fn has_headings(&self) -> bool {
        self.parts
            .iter()
            .any(|part| matches!(part, Part::Heading(_)))
    }
}

/// Puts the lines of `text` together again.
pub(super) fn read(text: &str, layout: &Layout) -> Paste {
    let text = apart(&tidy(text), layout.labels);
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let width = lines.iter().map(|line| line.chars().count()).max();
    let mut reader = Reader {
        layout,
        width: width.unwrap_or_default(),
        paste: Paste::default(),
        open: None,
        last: 0,
    };
    let mut rest = lines.iter().skip_while(|line| line.is_empty());
    if let Some(name) = rest.next() {
        reader.paste.name = titled(name.trim_matches(is_mark));
    }
    for line in rest {
        reader.line(line);
    }
    reader.close();
    reader.paste
}

/// Replaces what only looks like a plain letter, and joins words that were
/// divided at the end of a line.
pub(super) fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '\r' | '\u{ad}' | '\u{200b}' | '\u{feff}' => {}
            '\u{a0}' | '\u{2009}' | '\u{202f}' | '\t' => out.push(' '),
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2212}' => out.push('-'),
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            _ => out.push(letter),
        }
    }
    let lines = out
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    lines.collect::<Vec<_>>().join("\n")
}

/// Gives every label with a colon a line of its own.
fn apart(text: &str, labels: &[&str]) -> String {
    let mut text = text.to_owned();
    for label in labels.iter().filter(|label| label.ends_with(':')) {
        text = text.replace(&format!(" {label}"), &format!("\n{label}"));
    }
    text
}

struct Reader<'a> {
    layout: &'a Layout,
    /// The length of the longest line.
    width: usize,
    paste: Paste,
    /// The part that the next line may belong to.
    open: Option<Part>,
    /// The length of the line before.
    last: usize,
}

impl Reader<'_> {
    fn line(&mut self, line: &str) {
        let before = std::mem::replace(&mut self.last, line.chars().count());
        if line.is_empty() {
            if !matches!(&self.open, Some(Part::Fact(_, value)) if value.is_empty()) {
                self.close();
            }
            return;
        }
        if self.takes_kind(line) {
            return;
        }
        if let Some(name) = line.strip_prefix('#') {
            self.heading(name.trim_matches(is_mark));
            return;
        }
        if let Some((label, value)) = labelled(line, self.layout.labels) {
            self.close();
            self.open = Some(Part::Fact(label, value.to_owned()));
            return;
        }
        if let Some(section) = SECTIONS.iter().find(|name| name.eq_ignore_ascii_case(line)) {
            self.heading(section);
            return;
        }
        if let Some(item) = line.strip_prefix(['\u{2022}', '\u{25cf}']) {
            self.close();
            self.open = Some(Part::Text(format!("- {}", item.trim())));
            return;
        }
        if self.goes_on(line, before) {
            self.join(line);
            return;
        }
        self.close();
        if is_title(line) {
            self.heading(line);
        } else {
            self.open = Some(Part::Text(line.to_owned()));
        }
    }

    /// Keeps the line under the name, and the rest of it. False for any other.
    fn takes_kind(&mut self, line: &str) -> bool {
        if !self.layout.has_kind || !self.paste.parts.is_empty() || self.open.is_some() {
            return false;
        }
        let kind = &mut self.paste.kind;
        if kind.is_empty() {
            if labelled(line, self.layout.labels).is_some() {
                return false;
            }
        } else if is_unfinished(kind) {
            kind.push(' ');
        } else {
            return false;
        }
        kind.push_str(line.trim_matches(is_mark));
        true
    }

    fn heading(&mut self, name: &str) {
        self.close();
        self.paste.parts.push(Part::Heading(titled(name)));
    }

    /// Whether `line` belongs to the open part. `before` is the length of the
    /// line above it.
    fn goes_on(&self, line: &str, before: usize) -> bool {
        let is_small = line.starts_with(|first: char| first.is_lowercase());
        match &self.open {
            None | Some(Part::Heading(_)) => false,
            Some(Part::Fact(_, value)) => value.is_empty() || is_unfinished(value) || is_small,
            Some(Part::Text(text)) => {
                let is_ended = text.ends_with(['.', '!', '?', ':', ')', '"']);
                let named = run_in(line).map(|(_, rest)| rest);
                let is_attack = named
                    .is_some_and(|rest| rest.starts_with("Melee ") || rest.starts_with("Ranged "));
                if is_attack || (is_ended && (named.is_some() || line.starts_with("- "))) {
                    return false;
                }
                let is_full = self.width <= WIDEST_COLUMN && before * 10 >= self.width * 9;
                is_small || !is_ended || (is_full && !is_title(line))
            }
        }
    }

    fn join(&mut self, line: &str) {
        let Some(Part::Fact(_, text) | Part::Text(text)) = &mut self.open else {
            return;
        };
        let is_divided = text.ends_with('-') && line.starts_with(|c: char| c.is_lowercase());
        if is_divided {
            // `9th-` and `5-foot-` keep their hyphen.
            let word = text.rsplit(' ').next().unwrap_or_default();
            let is_compound = word.matches('-').count() > 1
                || word.contains(|letter: char| letter.is_ascii_digit());
            if !is_compound {
                text.pop();
            }
        } else if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
    }

    fn close(&mut self) {
        self.paste.parts.extend(self.open.take());
    }
}

/// The label that a line starts with, and what follows it.
fn labelled<'a>(line: &'a str, labels: &[&'static str]) -> Option<(&'static str, &'a str)> {
    let line = line.trim_start_matches(is_mark);
    labels.iter().find_map(|label| {
        let (first, rest) = line.split_at_checked(label.len())?;
        let is_word = label.ends_with(':') || !rest.starts_with(char::is_alphanumeric);
        let is_label = first.eq_ignore_ascii_case(label) && is_word;
        is_label.then(|| (*label, rest.trim_start_matches(|c| is_mark(c) || c == ':')))
    })
}

/// Splits `Keen Smell. The hound has...` into the name and the text.
pub(super) fn run_in(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start_matches(is_mark);
    let (name, rest) = text.split_once('.')?;
    let rest = rest.trim_start_matches(['*', '_']);
    let text = rest.strip_prefix(' ')?.trim_start_matches(is_mark);
    (is_title(name) && !text.is_empty()).then_some((name, text))
}

/// Whether a text is written like the title of something.
fn is_title(text: &str) -> bool {
    let (plain, remark) = text.split_once(" (").unwrap_or((text, ")"));
    let words: Vec<&str> = plain.split(' ').collect();
    let is_big = |word: &&str| {
        SMALL_WORDS.contains(word) || !word.starts_with(|first: char| first.is_lowercase())
    };
    (1..=7).contains(&words.len())
        && text.chars().count() <= 60
        && plain.starts_with(char::is_uppercase)
        && !text.ends_with(['.', ',', ';', ':', '!', '?'])
        && !text.contains('|')
        && !text.contains(". ")
        && remark.ends_with(')')
        && words.iter().all(is_big)
}

/// Whether a parenthesis is open, or a list goes on.
fn is_unfinished(text: &str) -> bool {
    text.ends_with(',') || text.matches('(').count() > text.matches(')').count()
}

fn is_mark(letter: char) -> bool {
    matches!(letter, '*' | '_' | '#' | ' ')
}

/// A name in capitals as a title writes it.
fn titled(name: &str) -> String {
    let has_small = name.chars().any(char::is_lowercase);
    if has_small || name.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        return name.to_owned();
    }
    let words = name.split(' ').enumerate().map(|(at, word)| {
        let small = word.to_lowercase();
        if at > 0 && SMALL_WORDS.contains(&small.as_str()) {
            return small;
        }
        let mut letters = small.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    });
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Layout = Layout {
        labels: &["Casting Time:", "Range:", "Armor Class"],
        has_kind: true,
    };

    fn text(text: &str) -> Part {
        Part::Text(text.to_owned())
    }

    fn heading(text: &str) -> Part {
        Part::Heading(text.to_owned())
    }

    #[test]
    fn the_lines_of_a_column_become_paragraphs() {
        let paste = read(
            "\n  ASH AND EMBER  \nMedium beast (hound,\nthe big kind)\nArmor Class 13\n\
             The hound of the ash fields eats what-\never burns. It is seldom alone, and it is\n\
             seldom far. Some say it was a man.\nKeen Smell. It smells\u{a0}\u{fb01}re.\nACTIONS\n\
             Bite. It bites.\nLife in the Ash\nHounds sleep in embers.",
            &PLAIN,
        );

        assert_eq!(paste.name, "Ash and Ember");
        assert_eq!(paste.kind, "Medium beast (hound, the big kind)");
        assert_eq!(
            paste.parts,
            [
                Part::Fact("Armor Class", "13".to_owned()),
                text(
                    "The hound of the ash fields eats whatever burns. It is seldom alone, and it is \
                     seldom far. Some say it was a man."
                ),
                text("Keen Smell. It smells fire."),
                heading("Actions"),
                text("Bite. It bites."),
                heading("Life in the Ash"),
                text("Hounds sleep in embers."),
            ]
        );
        assert!(paste.has_headings());
    }

    #[test]
    fn the_paragraphs_of_a_web_page_stay_apart() {
        let start = "This is one long paragraph of a page, ".repeat(5);
        let long = format!("{start}and here it ends.");
        let paste = read(
            &format!(
                "Ash\n\n{long}\nAnother one.\n\u{2022} first thing\n\u{2022} second thing\n\n## Part ##\nEnd"
            ),
            &Layout {
                labels: &[],
                has_kind: false,
            },
        );

        assert_eq!(
            paste.parts,
            [
                text(&long),
                text("Another one."),
                text("- first thing"),
                text("- second thing"),
                heading("Part"),
                heading("End"),
            ]
        );
    }

    #[test]
    fn facts_may_share_a_line_or_stand_under_their_label() {
        let paste = read(
            "Zap\n**Casting Time:** 1 action Range: 60 feet\nIt zaps.\nArmor Class\n\n13",
            &PLAIN,
        );

        assert_eq!(paste.kind, "");
        assert_eq!(paste.fact(&["Casting Time:"]), Some("1 action"));
        assert_eq!(paste.fact(&["Range:"]), Some("60 feet"));
        assert_eq!(paste.fact(&["Armor Class"]), Some("13"));
        assert_eq!(paste.fact(&["Speed"]), None);
        assert!(paste.parts.contains(&text("It zaps.")));
        assert_eq!(read(" \n", &PLAIN), Paste::default());
    }

    #[test]
    fn a_name_before_a_text_is_told_from_a_sentence() {
        for (line, name) in [
            ("Keen Smell. It smells.", Some("Keen Smell")),
            (
                "***Fire Breath (Recharge 5-6).*** It burns.",
                Some("Fire Breath (Recharge 5-6)"),
            ),
            ("Hold of the Deep. It holds.", Some("Hold of the Deep")),
            ("It smells of ash. It burns.", None),
            ("Bite.", None),
            ("No end", None),
        ] {
            assert_eq!(run_in(line).map(|(name, _)| name), name, "{line}");
        }
    }
}
