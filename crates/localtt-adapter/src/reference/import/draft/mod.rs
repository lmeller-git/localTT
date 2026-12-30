//! Drafts of pack entries from pasted text (`docs/packs.md`).
//!
//! A draft is a whole file for a pack. What the text says is filled in, and every
//! other fact that matters stands there as a comment, so that a person can see
//! what is missing and write it without the manual. Nothing here is certain:
//! somebody reads a draft before it is kept.

use localtt_engine::content::ContentKind;
use toml::Value;

use crate::reference::import::draft::lines::{Part, Paste, run_in};

mod classes;
mod items;
mod lines;
mod monsters;
mod origins;
mod spells;

/// Writes the file of an entry of this kind from a text such as a page of a book.
///
/// An empty text gives an empty form, and a text that is such a file already stays
/// as it is. `None` for a kind that a pack has no
/// folder for.
///
/// # Examples
///
/// ```
/// use localtt_adapter::reference::import::draft;
/// use localtt_engine::content::ContentKind;
///
/// let text = "Zap\nEvocation cantrip\nCasting Time: 1 action\n\nIt takes 1d6 fire damage.";
/// let file = draft(ContentKind::Spell, text).expect("packs have spells");
/// assert!(file.starts_with("+++\nname = \"Zap\"\nlevel = 0\nschool = \"Evocation\"\n"));
/// assert!(file.ends_with("+++\n\nIt takes 1d6 fire damage.\n"));
/// ```
#[must_use]
#[inline]
pub fn draft(kind: ContentKind, pasted: &str) -> Option<String> {
    let (facts, text) = match kind {
        ContentKind::Spell => spells::spell(pasted),
        ContentKind::Monster => monsters::monster(pasted),
        ContentKind::Item => items::item(pasted),
        ContentKind::Race => origins::race(pasted),
        ContentKind::Background => origins::background(pasted),
        ContentKind::Feat => origins::feat(pasted),
        ContentKind::Class => classes::class(pasted),
        ContentKind::Subclass => classes::subclass(pasted),
        ContentKind::Feature | ContentKind::Condition | ContentKind::Rule => return None,
    };
    if pasted.trim_start().starts_with("+++") {
        return Some(pasted.to_owned());
    }
    Some(format!("+++\n{}+++\n\n{}\n", facts.written(), text.trim()))
}

/// The facts of a draft, in the order of the file.
#[derive(Default)]
struct Facts {
    lines: Vec<String>,
    /// Tables, which have to stand below everything else.
    tables: Vec<String>,
}

impl Facts {
    /// The facts of an entry with this name.
    fn named(name: &str) -> Self {
        let mut facts = Self::default();
        facts.lines.push(format!("name = {}", quoted(name)));
        facts
    }

    /// Adds a fact, or a comment with an example for it.
    fn set(&mut self, key: &str, value: Option<Value>, example: &str) {
        self.raw(key, value.map(|value| value.to_string()), example);
    }

    /// Adds a fact that is written like the file already.
    fn raw(&mut self, key: &str, value: Option<String>, example: &str) {
        self.lines.push(match value {
            Some(value) => format!("{key} = {value}"),
            None => format!("# {key} = {example}"),
        });
    }

    /// Adds a text, or a comment with an example when it is empty.
    fn text(&mut self, key: &str, value: &str, example: &str) {
        let value = (!value.is_empty()).then(|| Value::from(value));
        self.set(key, value, example);
    }

    /// Adds a list of texts, or a comment with an example when it is empty.
    fn list(&mut self, key: &str, value: &[String], example: &str) {
        let value = (!value.is_empty()).then(|| Value::from(value.to_vec()));
        self.set(key, value, example);
    }

    /// Adds a table with these lines, all of them as comments when nothing is known.
    fn table(&mut self, name: &str, known: &[String], example: &[&str]) {
        let lines = if known.is_empty() {
            let example = example.iter().map(|line| format!("# {line}"));
            std::iter::once(format!("# [{name}]"))
                .chain(example)
                .collect::<Vec<_>>()
        } else {
            std::iter::once(format!("[{name}]"))
                .chain(known.iter().cloned())
                .collect()
        };
        self.tables.push(lines.join("\n"));
    }

    fn written(&self) -> String {
        let mut out = self.lines.join("\n");
        out.push('\n');
        for table in &self.tables {
            out.push('\n');
            out.push_str(table);
            out.push('\n');
        }
        out
    }
}

fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

/// One paragraph in the Markdown of a pack. A name before the text is bold.
fn paragraph(text: &str) -> String {
    if text.starts_with('*') {
        return text.to_owned();
    }
    run_in(text).map_or_else(
        || text.to_owned(),
        |(name, rest)| format!("**{name}.** {rest}"),
    )
}

/// The parts as Markdown. Facts are left out, unless `kept` has their label.
fn markdown(parts: &[Part], kept: &[&str]) -> String {
    let mut out = String::new();
    let mut is_list = false;
    for part in parts {
        let next = match part {
            Part::Heading(name) => format!("### {name}"),
            Part::Fact(label, value) if kept.contains(label) => {
                format!("**{}** {value}", label.trim_end_matches(':'))
            }
            Part::Fact(..) => continue,
            Part::Text(text) => paragraph(text),
        };
        let was_list = std::mem::replace(&mut is_list, next.starts_with("- "));
        if !out.is_empty() {
            out.push_str(if was_list && is_list { "\n" } else { "\n\n" });
        }
        out.push_str(&next);
    }
    out
}

/// The parts with a heading in place of every name that stands before its text.
///
/// The app finds a feature by its heading. A text that has headings of its own
/// keeps the rest as it is, unless one of the names is among `usual`.
fn under_headings(paste: &mut Paste, usual: &[&str]) {
    let is_usual = |part: &Part| match part {
        Part::Text(text) => run_in(text).is_some_and(|(name, _)| usual.contains(&name)),
        Part::Heading(_) | Part::Fact(..) => false,
    };
    if paste.has_headings() && !paste.parts.iter().any(is_usual) {
        return;
    }
    let parts = std::mem::take(&mut paste.parts).into_iter();
    paste.parts = parts
        .flat_map(|part| match &part {
            Part::Text(text) => match run_in(text) {
                Some((name, rest)) => {
                    vec![Part::Heading(name.to_owned()), Part::Text(rest.to_owned())]
                }
                None => vec![part],
            },
            Part::Heading(_) | Part::Fact(..) => vec![part],
        })
        .collect();
}

/// The first whole number in a text.
fn number_in(text: &str) -> Option<i64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let digits = &text[start..];
    let end = digits.find(|c: char| !c.is_ascii_digit());
    digits[..end.unwrap_or(digits.len())].parse().ok()
}

/// The names in `Insight, Perception and one of your choice`, without the last.
fn names(text: &str) -> Vec<String> {
    let text = text.trim().trim_end_matches('.').replace(" and ", ", ");
    text.split([',', ';'])
        .map(|name| name.trim().trim_start_matches("and "))
        .filter(|name| !name.is_empty() && !name.contains(" choice"))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests;
