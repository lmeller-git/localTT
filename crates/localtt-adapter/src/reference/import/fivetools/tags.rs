//! The tags inside a line, such as `{@damage 1d6}` or `{@spell bless|phb}`.

/// Tags whose text is made of other text with a mark around it.
const MARKED: [(&str, &str); 8] = [
    ("b", "**"),
    ("bold", "**"),
    ("i", "*"),
    ("italic", "*"),
    ("note", "*"),
    ("code", "`"),
    ("spell", "*"),
    ("actSave", ""),
];

/// Tags for a thing that has a page of its own, with the place of the text to
/// show; without one the first part shows. For every other tag that is the third.
const SHOWN_AT: [(&str, usize); 14] = [
    ("5etools", 0),
    ("adventure", 0),
    ("area", 0),
    ("book", 0),
    ("card", 3),
    ("classFeature", 5),
    ("color", 0),
    ("deity", 3),
    ("filter", 0),
    ("footnote", 0),
    ("link", 0),
    ("loader", 0),
    ("subclass", 4),
    ("subclassFeature", 7),
];

/// Tags that style text and have nothing else worth keeping.
const PLAIN: [&str; 12] = [
    "font",
    "help",
    "highlight",
    "homebrew",
    "kbd",
    "s",
    "strike",
    "style",
    "sub",
    "sup",
    "tip",
    "u",
];

/// Tags for a roll, which show the dice unless they name another text.
const ROLLS: [&str; 5] = ["autodice", "d20", "damage", "dice", "initiative"];

/// The text with Markdown in place of the tags.
pub(super) fn markdown(text: &str) -> String {
    replaced(text, true)
}

/// The text with nothing in place of the tags but what they show.
pub(super) fn plain(text: &str) -> String {
    replaced(text, false)
}

fn replaced(text: &str, marks: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, tag, after)) = next_tag(rest) {
        out.push_str(before);
        let (name, body) = tag.split_once(' ').unwrap_or((tag, ""));
        out.push_str(&shown(name, body, marks));
        rest = after;
    }
    out.push_str(rest);
    // Some writers add the colon that the tag for an attack brings along.
    out.replace("Attack::", "Attack:")
}

/// The text before the first tag, the tag without its braces, and the rest.
fn next_tag(text: &str) -> Option<(&str, &str, &str)> {
    let start = text.find("{@")?;
    let inside = &text[start + 2..];
    let mut open = 1_usize;
    for (at, sign) in inside.char_indices() {
        match sign {
            '{' => open += 1,
            '}' => open -= 1,
            _ => {}
        }
        if open == 0 {
            return Some((&text[..start], &inside[..at], &inside[at + 1..]));
        }
    }
    None
}

/// The parts between the bars that are not inside another tag.
pub(super) fn parts(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut open = 0_usize;
    let mut from = 0;
    for (at, sign) in body.char_indices() {
        match sign {
            '{' => open += 1,
            '}' => open = open.saturating_sub(1),
            '|' if open == 0 => {
                parts.push(&body[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[from..]);
    parts
}

fn shown(tag: &str, body: &str, marks: bool) -> String {
    let parts = parts(body);
    let first = parts[0].trim();
    let part = |at: usize| parts.get(at).map(|part| part.trim());
    let named = |at: usize| part(at).filter(|part| !part.is_empty()).unwrap_or(first);
    if let Some((_, mark)) = MARKED.iter().find(|(name, _)| *name == tag) {
        let text = match tag {
            "spell" => named(2),
            "actSave" => return format!("{} Saving Throw:", ability(first)),
            _ => body.trim(),
        };
        let text = replaced(text, marks);
        let mark = if marks && !text.is_empty() { mark } else { "" };
        return format!("{mark}{text}{mark}");
    }
    if PLAIN.contains(&tag) {
        return replaced(first, marks);
    }
    if ROLLS.contains(&tag) {
        let text = named(1);
        return match tag {
            "d20" | "initiative" => signed(text),
            _ => text.replace(';', "/"),
        };
    }
    match tag {
        "atk" => attack(first, "Attack:"),
        "atkr" => attack(first, "Attack Roll:"),
        "h" => "Hit: ".to_owned(),
        "m" => "Miss: ".to_owned(),
        "hom" => "Hit or Miss: ".to_owned(),
        "hit" => signed(named(1)),
        "hitYourSpellAttack" if first.is_empty() => "your spell attack modifier".to_owned(),
        "dc" => format!("DC {}", named(1)),
        "dcYourSpellSave" if first.is_empty() => "your spell save DC".to_owned(),
        "chance" => part(1).map_or_else(|| format!("{first} percent"), str::to_owned),
        "recharge" if first.is_empty() => "(Recharge 6)".to_owned(),
        "recharge" => format!("(Recharge {first}-6)"),
        "coinflip" if first.is_empty() => "flip a coin".to_owned(),
        // The base, the levels, what is added for each, and the text.
        "scaledice" | "scaledamage" => part(4).or(part(2)).unwrap_or(first).to_owned(),
        "ability" | "skillCheck" | "savingThrow" => part(1).map_or_else(
            || signed(first.rsplit(' ').next().unwrap_or(first)),
            str::to_owned,
        ),
        "actSaveFail" => "Failure:".to_owned(),
        "actSaveSuccess" => "Success:".to_owned(),
        "actSaveSuccessOrFail" => "Failure or Success:".to_owned(),
        "actTrigger" => "Trigger:".to_owned(),
        "actResponse" => "Response:".to_owned(),
        _ => {
            let place = SHOWN_AT.iter().find(|(name, _)| *name == tag);
            replaced(named(place.map_or(2, |(_, at)| *at)), marks)
        }
    }
}

/// `5` as `+5`; what has a sign or is no number stays.
fn signed(text: &str) -> String {
    if text.starts_with(|sign: char| sign.is_ascii_digit()) && text.parse::<i32>().is_ok() {
        format!("+{text}")
    } else {
        text.to_owned()
    }
}

/// `mw,rw` as `Melee or Ranged Weapon Attack:`.
fn attack(codes: &str, what: &str) -> String {
    let has = |letter: char| codes.contains(letter);
    let reach = match (has('m'), has('r')) {
        (true, true) => "Melee or Ranged ",
        (true, false) => "Melee ",
        (false, true) => "Ranged ",
        (false, false) => "",
    };
    let with = match (has('w'), has('s')) {
        (true, false) => "Weapon ",
        (false, true) => "Spell ",
        (true, true) => "Weapon or Spell ",
        (false, false) => "",
    };
    format!("{reach}{with}{what}")
}

/// The full name of the ability that `dex` stands for.
pub(super) fn ability(code: &str) -> String {
    let name = match code.to_lowercase().get(..3) {
        Some("str") => "Strength",
        Some("dex") => "Dexterity",
        Some("con") => "Constitution",
        Some("int") => "Intelligence",
        Some("wis") => "Wisdom",
        Some("cha") => "Charisma",
        _ => code,
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_shows_what_a_reader_needs() {
        for (written, read) in [
            ("{@dice 2d6} rounds", "2d6 rounds"),
            ("{@dice 1d6;2d6}", "1d6/2d6"),
            ("{@damage 1d8 + 3|a lot}", "a lot"),
            ("{@scaledamage 1d6|1-9|2d6} more", "2d6 more"),
            ("{@scaledice 1d6|1-9|1d6||extra}", "extra"),
            ("{@item shield|phb|shields}", "shields"),
            ("{@creature owlbear}", "owlbear"),
            ("{@class fighter|phb|a fighter|champion}", "a fighter"),
            ("{@subclass champion|fighter|phb|phb|the best}", "the best"),
            (
                "{@filter a simple weapon|items|type=simple}",
                "a simple weapon",
            ),
            ("{@link the page|https://example.org}", "the page"),
            ("{@chance 50}", "50 percent"),
            ("{@chance 50|half the time}", "half the time"),
            ("{@recharge}/{@recharge 5}", "(Recharge 6)/(Recharge 5-6)"),
            ("{@dc 13} and {@hit 5}, {@hit -1}", "DC 13 and +5, -1"),
            ("{@d20 4}", "+4"),
            ("{@skillCheck stealth 5}", "+5"),
            ("{@coinflip}", "flip a coin"),
            ("{@hitYourSpellAttack}", "your spell attack modifier"),
            (
                "{@actSave dex} {@actSaveFail}",
                "Dexterity Saving Throw: Failure:",
            ),
            ("{@style big words|small-caps}", "big words"),
            ("{@spell bless|phb}", "bless"),
        ] {
            assert_eq!(plain(written), read, "{written}");
        }
    }

    #[test]
    fn an_attack_reads_like_a_printed_one() {
        let line = "{@atk mw,rw} {@hit 5} to hit. {@h}7 ({@damage 1d8 + 3}) cold damage.";

        assert_eq!(
            markdown(line),
            "Melee or Ranged Weapon Attack: +5 to hit. Hit: 7 (1d8 + 3) cold damage."
        );
        assert_eq!(markdown("{@atk ms}: far"), "Melee Spell Attack: far");
        assert_eq!(markdown("{@atkr m} {@hit 5}"), "Melee Attack Roll: +5");
    }

    #[test]
    fn styles_become_marks_and_tags_can_hold_tags() {
        assert_eq!(
            markdown("{@b all {@i of} it}, {@spell bless|phb}"),
            "**all *of* it**, *bless*"
        );
        assert_eq!(markdown("{@note see {@book here|abc|1}}"), "*see here*");
    }

    #[test]
    fn a_brace_that_never_closes_stays() {
        assert_eq!(markdown("so {@b far"), "so {@b far");
        assert_eq!(markdown("a {plain} brace"), "a {plain} brace");
    }
}
