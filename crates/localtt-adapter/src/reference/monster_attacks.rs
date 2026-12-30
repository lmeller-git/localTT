//! Reading the attacks of a monster from the texts of its actions.
//!
//! The source has fields for the bonus and the dice too, but they leave out
//! damage types and further dice, and some of them are wrong.

use localtt_engine::content::MonsterAttack;

/// The attacks in the text of a creature, whose actions are paragraphs such as
/// `**Bite.** Melee Weapon Attack: ...`.
pub(crate) fn attacks_in(text: &str) -> Vec<MonsterAttack> {
    text.split("\n\n")
        .filter_map(|paragraph| {
            let marked = paragraph.trim().strip_prefix(['*', '_'])?;
            let (name, action) = marked
                .trim_start_matches(['*', '_'])
                .split_once(['*', '_'])?;
            Some(attacks(name.trim(), &action.replace('\n', " ")))
        })
        .flatten()
        .collect()
}

/// The attack lines of one action such as `"Melee Weapon Attack: +4 to hit,
/// reach 5 ft., one target. Hit: 5 (1d6 + 2) slashing damage."`.
///
/// None for an action without an attack roll, one for most attacks, and one
/// more for each other way to deal the damage, such as with two hands. An
/// attack whose damage does not read has none written.
pub(crate) fn attacks(name: &str, text: &str) -> Vec<MonsterAttack> {
    let Some(bonus) = to_hit(text) else {
        return Vec::new();
    };
    let hit = text
        .split_once("Hit:")
        .map_or("", |(_, hit)| hit.trim_start_matches(['*', '_', ' ']));
    let sentence = hit.split(". ").next().unwrap_or_default();
    let name = name.trim_end_matches('.');
    let line = |name: String, damage: String| MonsterAttack {
        name,
        bonus,
        damage,
    };
    let (options, extra) = match sentence.split_once(", plus ") {
        Some((options, extra)) => (options, damage(extra)),
        None => (sentence, None),
    };
    let mut lines = Vec::new();
    for option in options.replace(" in melee or ", ", or ").split(", or ") {
        let Some(read) = damage(option) else { break };
        let named = match read.condition {
            Some(condition) if !lines.is_empty() => format!("{name} ({condition})"),
            _ => name.to_owned(),
        };
        let written = match &extra {
            Some(extra) => format!("{} plus {}", read.text, extra.text),
            None => read.text,
        };
        lines.push(line(named, written));
    }
    if lines.is_empty() {
        lines.push(line(name.to_owned(), String::new()));
    }
    lines
}

/// The bonus in `"Melee Weapon Attack: +4 to hit"`, or `"Melee Attack Roll: +4,"`
/// as the later rules write it.
fn to_hit(text: &str) -> Option<i32> {
    if let Some((_, rest)) = text.split_once(" Attack Roll: ") {
        return rest.split([',', ' ']).next()?.parse().ok();
    }
    let (before, _) = text.split_once(" to hit")?;
    let (kind, bonus) = before.rsplit_once(' ')?;
    let kind = kind.trim_end_matches([':', '*', '_', ' ']);
    if !kind.ends_with("Attack") {
        return None;
    }
    bonus.parse().ok()
}

/// Damage as an attack line writes it, and what follows it.
struct Damage {
    /// Such as `"1d6 + 2 slashing plus 1d8 fire"`.
    text: String,
    /// Such as `"used with two hands"`.
    condition: Option<String>,
}

/// Reads `"5 (1d6 + 2) slashing damage plus 4 (1d8) fire damage"` up to the
/// first thing that is no damage.
fn damage(text: &str) -> Option<Damage> {
    let (first, mut rest) = part(text)?;
    let mut read = first;
    while let Some((next, after)) = rest.strip_prefix(" plus ").and_then(part) {
        read = format!("{read} plus {next}");
        rest = after;
    }
    let condition = rest
        .strip_prefix(' ')
        .and_then(|rest| rest.split([',', '.', '\n']).next())
        .map(|rest| rest.strip_prefix("if ").unwrap_or(rest))
        .map(|rest| rest.trim_end_matches(" to make a melee attack").to_owned())
        .filter(|rest| !rest.is_empty());
    Some(Damage {
        text: read,
        condition,
    })
}

/// One `"5 (1d6 + 2) slashing damage"`, and what is behind it.
fn part(text: &str) -> Option<(String, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let (average, rest) = text.split_at(digits);
    let rest = rest.trim_start();
    let (amount, rest) = match rest.strip_prefix('(') {
        Some(dice) => dice.split_once(')')?,
        None => (average, rest),
    };
    let (kind, rest) = rest.split_once("damage")?;
    let kind = kind.trim();
    let is_type = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphabetic() || c == ' ');
    is_type.then(|| {
        let kind = kind.to_ascii_lowercase();
        (format!("{} {kind}", amount.trim()), rest)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(String, i32, String)> {
        attacks("Strike", text)
            .into_iter()
            .map(|attack| (attack.name, attack.bonus, attack.damage))
            .collect()
    }

    fn line(name: &str, bonus: i32, damage: &str) -> (String, i32, String) {
        (name.to_owned(), bonus, damage.to_owned())
    }

    #[test]
    fn an_attack_has_its_bonus_and_every_part_of_its_damage() {
        for (hit, damage) in [
            ("5 (1d6 + 2) slashing damage.", "1d6 + 2 slashing"),
            ("2 (1d6 - 1) slashing damage", "1d6 - 1 slashing"),
            ("1 piercing damage.", "1 piercing"),
            (
                "18 (2d10 + 7) piercing damage plus 9 (2d8) acid damage. Then more.",
                "2d10 + 7 piercing plus 2d8 acid",
            ),
            (
                "8 (1d8 + 4) piercing damage, and the target must save or take 7 (2d6) poison damage.",
                "1d8 + 4 piercing",
            ),
            (
                "8 (1d8 + 4) slashing damage plus 3 (1d6) lightning or thunder damage (its choice).",
                "1d8 + 4 slashing plus 1d6 lightning or thunder",
            ),
            ("The target is restrained by webbing.", ""),
        ] {
            let text =
                format!("Melee Weapon Attack: +4 to hit, reach 5 ft., one target. Hit: {hit}");
            assert_eq!(read(&text), [line("Strike", 4, damage)], "{hit}");
        }
    }

    #[test]
    fn the_attacks_of_a_text_are_those_of_its_actions() {
        let text = "Melee Weapon Attack: +9 to hit\n\n**Keen.** It smells.\n\n***Bite.*** \
                    *Melee Weapon Attack:* +4 to hit,\nreach 5 ft. *Hit:* 3 (1d6) piercing\ndamage.\
                    \n\n**broken";
        let read = attacks_in(text);
        assert_eq!(read.len(), 1);
        assert_eq!((&*read[0].name, &*read[0].damage), ("Bite", "1d6 piercing"));
    }

    #[test]
    fn the_attack_rolls_of_the_later_rules_read_too() {
        assert_eq!(
            read("Melee Attack Roll: +6, reach 5 ft. Hit: 8 (1d8 + 4) Bludgeoning damage. More."),
            [line("Strike", 6, "1d8 + 4 bludgeoning")]
        );
        assert_eq!(read("Melee Attack Roll: yours, reach 5 ft."), []);
    }

    #[test]
    fn another_way_to_deal_the_damage_is_another_line() {
        assert_eq!(
            read(
                "*Melee Weapon Attack:* +7 to hit, reach 5 ft., one target. *Hit:* 8 (1d8 + 4) \
                 bludgeoning damage, or 9 (1d10 + 4) bludgeoning damage if used with two hands, \
                 plus 3 (1d6) fire damage."
            ),
            [
                line("Strike", 7, "1d8 + 4 bludgeoning plus 1d6 fire"),
                line(
                    "Strike (used with two hands)",
                    7,
                    "1d10 + 4 bludgeoning plus 1d6 fire"
                ),
            ]
        );
        assert_eq!(
            read(
                "Melee or Ranged Weapon Attack: +5 to hit, one target. Hit: 13 (2d8 + 4) piercing \
                 damage in melee or 11 (2d6 + 4) piercing damage at range."
            ),
            [
                line("Strike", 5, "2d8 + 4 piercing"),
                line("Strike (at range)", 5, "2d6 + 4 piercing"),
            ]
        );
    }

    #[test]
    fn an_action_without_an_attack_roll_has_no_line() {
        for text in [
            "The dragon makes three attacks: one with its bite and two with its claws.",
            "The mage is a spellcaster (spell save DC 14, +6 to hit with spell attacks).",
            "Each creature must make a DC 18 Dexterity saving throw, taking 54 (12d8) acid damage.",
        ] {
            assert_eq!(read(text), []);
        }
    }
}
