//! Drafts of creatures.

use localtt_core::types::ChallengeRating;
use toml::Value;

use crate::reference::import::draft::{
    Facts,
    lines::{Layout, read, tidy},
    markdown,
    number_in,
};

/// Longer names first, because the first one that fits counts.
const LAYOUT: Layout = Layout {
    labels: &[
        "Armor Class",
        "AC",
        "Hit Points",
        "HP",
        "Initiative",
        "Speed",
        "Saving Throws",
        "Skills",
        "Damage Vulnerabilities",
        "Damage Resistances",
        "Damage Immunities",
        "Condition Immunities",
        "Vulnerabilities",
        "Resistances",
        "Immunities",
        "Gear",
        "Senses",
        "Languages",
        "Challenge Rating",
        "Challenge",
        "CR",
        "Proficiency Bonus",
    ],
    has_kind: true,
};

/// The short and the long name of each score, in the order of a stat block.
const SCORES: [(&str, &str); 6] = [
    ("str", "strength"),
    ("dex", "dexterity"),
    ("con", "constitution"),
    ("int", "intelligence"),
    ("wis", "wisdom"),
    ("cha", "charisma"),
];

pub(super) fn monster(text: &str) -> (Facts, String) {
    let (scores, text) = scores(&tidy(text));
    let paste = read(&text, &LAYOUT);
    let number = |labels: &[&str]| paste.fact(labels).and_then(number_in).map(Value::from);
    let rating = paste
        .fact(&["Challenge Rating", "Challenge", "CR"])
        .and_then(|value| value.split([' ', '(']).next())
        .filter(|rating| ChallengeRating::parse(rating).is_ok());

    let mut facts = Facts::named(&paste.name);
    facts.set("ac", number(&["Armor Class", "AC"]), "13");
    facts.set("hp", number(&["Hit Points", "HP"]), "22");
    facts.text("cr", rating.unwrap_or_default(), "\"1/4\"");
    let written = scores.map(|scores| {
        let named = SCORES.iter().zip(scores);
        let named = named.map(|((name, _), score)| format!("{name} = {score}"));
        format!("{{ {} }}", named.collect::<Vec<_>>().join(", "))
    });
    let example = "{ str = 10, dex = 10, con = 10, int = 10, wis = 10, cha = 10 }";
    facts.raw("abilities", written, example);
    let mut text = markdown(&paste.parts, LAYOUT.labels);
    if !paste.kind.is_empty() {
        text.insert_str(0, &format!("*{}*\n\n", paste.kind));
    }
    (facts, text)
}

/// The six scores, and the text without the lines they stood in.
///
/// They come as a row of names over a row of numbers, or as a number after
/// each name.
fn scores(text: &str) -> (Option<[i64; 6]>, String) {
    let words: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .flat_map(|(at, line)| line.split(' ').map(move |word| (at, word)))
        .filter(|(_, word)| !word.is_empty())
        .collect();
    let mut starts = (0..words.len()).filter(|at| is_score(words[*at].1, 0));
    let found = starts.find_map(|start| {
        row(&words[start..])
            .or_else(|| pairs(&words[start..]))
            .map(|(scores, length)| (scores, words[start].0, words[start + length - 1].0))
    });
    let Some((scores, first, last)) = found else {
        return (None, text.to_owned());
    };
    let is_modifiers = |line: &&str| {
        !line.is_empty()
            && line
                .split(' ')
                .all(|word| word.starts_with(['+', '-', '(']) || is_column(word))
    };
    let rest = text.lines().skip(last + 1).skip_while(is_modifiers);
    let before = text.lines().take(first).filter(|line| !is_modifiers(line));
    let lines: Vec<&str> = before.chain(rest).collect();
    (Some(scores), lines.join("\n"))
}

/// The scores of six names in a row, and how many words that takes.
fn row(words: &[(usize, &str)]) -> Option<([i64; 6], usize)> {
    let names = words.get(..6)?;
    if !names
        .iter()
        .enumerate()
        .all(|(at, (_, name))| is_score(name, at))
    {
        return None;
    }
    let mut scores = [0; 6];
    let mut filled = 0;
    for (at, (_, word)) in words.iter().enumerate().skip(6) {
        if let Some(score) = whole(word) {
            scores[filled] = score;
            filled += 1;
        } else if !word.starts_with(['(', '+', '-']) && !word.ends_with(')') {
            return None;
        }
        if filled == 6 {
            return Some((scores, at + 1));
        }
    }
    None
}

/// The scores that each follow their name, and how many words that takes.
fn pairs(words: &[(usize, &str)]) -> Option<([i64; 6], usize)> {
    let mut scores = [0; 6];
    let mut filled = 0;
    let mut at = 0;
    while filled < 6 {
        let (_, word) = words.get(at)?;
        if is_score(word, filled) {
            scores[filled] = whole(words.get(at + 1)?.1)?;
            filled += 1;
            at += 2;
        } else if word.starts_with(['(', '+', '-']) || word.ends_with(')') || is_column(word) {
            at += 1;
        } else {
            return None;
        }
    }
    Some((scores, at))
}

/// Whether a word names the score at this place of a stat block.
fn is_score(word: &str, at: usize) -> bool {
    let (short, long) = SCORES[at];
    word.eq_ignore_ascii_case(short) || word.eq_ignore_ascii_case(long)
}

/// Whether a word stands above the modifiers and saves of the later rules.
fn is_column(word: &str) -> bool {
    word.eq_ignore_ascii_case("mod") || word.eq_ignore_ascii_case("save")
}

/// A number without a sign.
fn whole(word: &str) -> Option<i64> {
    word.starts_with(|first: char| first.is_ascii_digit())
        .then(|| word.parse().ok())
        .flatten()
}
