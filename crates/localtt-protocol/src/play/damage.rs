//! Dice and damage lines that somebody wrote.

use localtt_core::types::{AmountKind, DamageType, DiceExpr, EffectAmount};
use serde::{
    Deserialize,
    de::{
        IntoDeserializer,
        value::{Error, StrDeserializer},
    },
};

use crate::parse_dice;

/// Adds a flat bonus to damage dice.
#[must_use]
#[inline]
pub fn with_bonus(dice: DiceExpr, bonus: i32) -> DiceExpr {
    if bonus == 0 {
        return dice;
    }
    DiceExpr::Add {
        lhs: Box::new(dice),
        rhs: Box::new(DiceExpr::Const { value: bonus }),
    }
}

/// The dice of a written damage line such as `1d8+3 slashing plus 2d6 fire`,
/// added up.
///
/// `None` when the line does not start with a number of dice, or when it has
/// dice that do not read: a button that rolled only half would mislead.
#[must_use]
#[inline]
pub fn written_damage(line: &str) -> Option<DiceExpr> {
    let mut parts = line.split(" plus ");
    let (mut sum, rest) = leading_dice(parts.next()?)?;
    let mut unread = vec![rest];
    for part in parts {
        match leading_dice(part) {
            Some((more, rest)) => {
                sum = DiceExpr::Add {
                    lhs: Box::new(sum),
                    rhs: Box::new(more),
                };
                unread.push(rest);
            }
            None => unread.push(part.to_owned()),
        }
    }
    let complete = !unread.iter().any(|rest| mentions_dice(rest));
    (complete && has_dice(&sum)).then_some(sum)
}

/// The longest start of `text` that is dice or a number, and what follows it.
fn leading_dice(text: &str) -> Option<(DiceExpr, String)> {
    let words = text.split_whitespace().collect::<Vec<_>>();
    (1..=words.len()).rev().find_map(|end| {
        let expr = parse_dice(&words[..end].join(" ")).ok()?;
        Some((expr, words[end..].join(" ")))
    })
}

fn mentions_dice(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        word.contains(['d', 'D'])
            && word.starts_with(|c: char| c.is_ascii_digit() || c == 'd')
            && word.ends_with(|c: char| c.is_ascii_digit())
    })
}

fn has_dice(expr: &DiceExpr) -> bool {
    match expr {
        DiceExpr::Const { .. } => false,
        DiceExpr::Roll { .. } => true,
        DiceExpr::Advantage { inner } | DiceExpr::Disadvantage { inner } => has_dice(inner),
        DiceExpr::Add { lhs, rhs } | DiceExpr::Sub { lhs, rhs } | DiceExpr::Mul { lhs, rhs } => {
            has_dice(lhs) || has_dice(rhs)
        }
    }
}

/// Dice that somebody adds to one attack or save, such as `1d4`, `+1d4` or
/// `-1d4`. `None` for an empty line.
///
/// # Errors
///
/// A display message when they do not read.
#[inline]
pub fn bonus_dice(line: &str) -> Result<Option<DiceExpr>, String> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    let written = match line.strip_prefix('+') {
        Some(dice) => dice.to_owned(),
        None if line.starts_with('-') => format!("0{line}"),
        None => line.to_owned(),
    };
    parse_dice(&written).map(Some)
}

/// The amounts of a written damage line such as `1d8+3 slashing plus 2d6 fire`.
/// Empty when not all of it reads, so that nobody rolls only half.
#[must_use]
#[inline]
pub fn written_amounts(line: &str) -> Vec<EffectAmount> {
    if written_damage(line).is_none() {
        return Vec::new();
    }
    let parts = line.split(" plus ").filter_map(leading_dice);
    parts
        .map(|(dice, rest)| damage_of(dice, damage_type(&rest)))
        .collect()
}

/// Damage of one type.
#[must_use]
#[inline]
pub fn damage_of(dice: DiceExpr, damage_type: Option<DamageType>) -> EffectAmount {
    EffectAmount {
        kind: AmountKind::Damage,
        damage_type,
        dice,
    }
}

/// The first damage type that a text names.
fn damage_type(text: &str) -> Option<DamageType> {
    let words = text.split(|c: char| !c.is_ascii_alphabetic());
    words.map(str::to_ascii_lowercase).find_map(|word| {
        let word: StrDeserializer<'_, Error> = word.as_str().into_deserializer();
        DamageType::deserialize(word).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_damage_reads_the_leading_dice() {
        let dice = |line: &str| written_damage(line);
        let read = |notation: &str| parse_dice(notation).ok();
        assert_eq!(dice("1d8+3 slashing"), read("1d8+3"));
        assert_eq!(dice("2d6 + 1 fire"), read("2d6+1"));
        assert_eq!(dice("1d8 + 2 slashing plus 2d6 fire"), read("1d8+2+2d6"));
        assert_eq!(dice("1d8 slashing plus 3 fire"), read("1d8+3"));
        assert_eq!(dice("1 slashing plus 1d4 fire"), read("1+1d4"));
        assert_eq!(dice("1d8 slashing plus Strength"), read("1d8"));
        assert_eq!(dice("1d8 slashing, or 1d10 with two hands"), None);
        assert_eq!(dice("1d8 slashing plus up to 2d6 fire"), None);
        assert_eq!(dice("5 piercing"), None, "nothing to roll");
        assert_eq!(dice("see text"), None);
        assert_eq!(dice(""), None);
    }

    #[test]
    fn a_damage_line_is_read_by_type_or_not_at_all() {
        let amount = |notation: &str, kind| damage_of(parse_dice(notation).expect("dice"), kind);
        assert_eq!(
            written_amounts("1d8+3 Slashing damage plus 2d6 (fire)"),
            [
                amount("1d8+3", Some(DamageType::Slashing)),
                amount("2d6", Some(DamageType::Fire)),
            ]
        );
        assert_eq!(written_amounts("1d4"), [amount("1d4", None)]);
        assert!(written_amounts("see the text").is_empty());
        assert!(written_amounts("1d8 plus half of 2d6").is_empty());
    }

    #[test]
    fn a_bonus_is_added_unless_there_is_none() {
        let dice = parse_dice("1d6").expect("dice");
        assert_eq!(with_bonus(dice.clone(), 0), dice);
        assert_eq!(with_bonus(dice, 3), parse_dice("1d6+3").expect("dice"));
    }

    #[test]
    fn bonus_dice_are_written_with_or_without_a_sign() {
        let read = |notation| Ok(Some(parse_dice(notation).expect("dice")));

        assert_eq!(bonus_dice(" 1d4 "), read("1d4"));
        assert_eq!(bonus_dice("+ 1d4+1"), read("1d4+1"));
        assert_eq!(bonus_dice("-1d4"), read("0-1d4"));
        assert_eq!(bonus_dice(" "), Ok(None));
        for wrong in ["a d4 or so", "+", "-", "1d4 fire", "1000000d4"] {
            assert!(bonus_dice(wrong).is_err(), "{wrong}");
        }
    }
}
