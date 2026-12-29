//! Reading what a spell makes the table roll from its text.
//!
//! A later revision of the source has fields for the dice too, but they leave
//! out the ability modifier and every roll but the first.

use localtt_core::{
    dice::parse,
    types::{Ability, DamageType, DiceExpr},
};
use localtt_engine::content::{SpellAttack, SpellEffect, SpellGrowth, SpellRoll, SpellRollKind};

/// Spells with dice for something that goes wrong. A button for them would
/// look like what the spell does.
const ONLY_MISHAPS: [&str; 5] = [
    "Contact Other Plane",
    "Dimension Door",
    "Meld into Stone",
    "Teleport",
    "Wish",
];

/// Spells with several darts, rays or beams, and how many there are at their own
/// level. Each step adds one.
const SEVERAL: [(&str, u8); 3] = [
    ("Eldritch Blast", 1),
    ("Magic Missile", 3),
    ("Scorching Ray", 3),
];

const DAMAGE_TYPES: [(&str, DamageType); 13] = [
    ("acid", DamageType::Acid),
    ("bludgeoning", DamageType::Bludgeoning),
    ("cold", DamageType::Cold),
    ("fire", DamageType::Fire),
    ("force", DamageType::Force),
    ("lightning", DamageType::Lightning),
    ("necrotic", DamageType::Necrotic),
    ("piercing", DamageType::Piercing),
    ("poison", DamageType::Poison),
    ("psychic", DamageType::Psychic),
    ("radiant", DamageType::Radiant),
    ("slashing", DamageType::Slashing),
    ("thunder", DamageType::Thunder),
];

/// The attack, saves and amounts in the text of a spell, and how `higher`, the
/// text about higher slots, lets them grow. `None` when there is nothing.
pub(crate) fn effect(name: &str, text: &str, higher: Option<&str>) -> Option<SpellEffect> {
    let words = words(text);
    let mut rolls = if ONLY_MISHAPS.contains(&name) {
        Vec::new()
    } else {
        rolls(&words)
    };
    let several = SEVERAL.iter().find(|(several, _)| *several == name);
    if let Some((_, count)) = several {
        for roll in &mut rolls {
            roll.count = *count;
            roll.growth = Some(SpellGrowth {
                dice: None,
                count: 1,
                every: 1,
            });
        }
    } else {
        grow(&mut rolls, &words, higher);
    }
    let effect = SpellEffect {
        attack: attack(&words),
        saves: saves(&words),
        half_on_save: has(&words, &["half", "as", "much", "damage"]),
        rolls,
    };
    (effect != SpellEffect::default()).then_some(effect)
}

/// The words of a text in lower case, without the marks around them. The end of
/// a sentence is an empty word, so that nothing reads across it. Dice with a
/// space in them, such as `10d 10`, are one word.
fn words(text: &str) -> Vec<String> {
    let is_mark = |c: char| !c.is_alphanumeric() && c != '+';
    let is_number = |text: &str| text.parse::<u8>().is_ok();
    let mut words: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let plain = word.trim_matches(is_mark).to_lowercase();
        match words.last_mut() {
            Some(last) if is_number(&plain) && last.strip_suffix('d').is_some_and(is_number) => {
                last.push_str(&plain);
            }
            _ => words.push(plain),
        }
        if word.ends_with(['.', ';', ':']) {
            words.push(String::new());
        }
    }
    words
}

fn has(words: &[String], phrase: &[&str]) -> bool {
    words.windows(phrase.len()).any(|part| part == phrase)
}

fn attack(words: &[String]) -> Option<SpellAttack> {
    words
        .windows(3)
        .find_map(|part| match [&*part[0], &*part[1], &*part[2]] {
            ["melee", "spell", "attack"] => Some(SpellAttack::Melee),
            ["ranged", "spell", "attack"] => Some(SpellAttack::Ranged),
            _ => None,
        })
}

/// The abilities of the saves that somebody makes, each once.
///
/// Other mentions, such as advantage on wisdom saving throws, are about other
/// saves, and one against a given DC is made by the caster.
fn saves(words: &[String]) -> Vec<Ability> {
    let mut saves = Vec::new();
    for part in words.windows(4) {
        let named = match [&*part[0], &*part[1], &*part[2], &*part[3]] {
            ["a" | "an", ability, "saving", "throw"]
            | ["make", ability, "saving", "throws"]
            | ["saving", "throw", "of", ability] => ability,
            _ => continue,
        };
        let ability = match named {
            "strength" => Ability::Strength,
            "dexterity" => Ability::Dexterity,
            "constitution" => Ability::Constitution,
            "intelligence" => Ability::Intelligence,
            "wisdom" => Ability::Wisdom,
            "charisma" => Ability::Charisma,
            _ => continue,
        };
        if !saves.contains(&ability) {
            saves.push(ability);
        }
    }
    saves
}

/// An amount in the text and where the text goes on.
struct Amount {
    dice: DiceExpr,
    add_ability: bool,
    end: usize,
}

/// Reads `1d8`, `10d6 + 40`, `70` or `1d8 + your spellcasting ability modifier`.
fn amount(words: &[String], at: usize) -> Option<Amount> {
    let first = words.get(at)?;
    if !first.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let after = |offset: usize| words.get(at + offset).map(String::as_str);
    let mut read = Amount {
        dice: parse(first).ok()?,
        add_ability: false,
        end: at + 1,
    };
    if after(1) == Some("+") {
        let modifier = ["your", "spellcasting", "ability", "modifier"];
        if (2..)
            .zip(modifier)
            .all(|(at, word)| after(at) == Some(word))
        {
            read.add_ability = true;
            read.end = at + 6;
        } else if let Some(more) = after(2).and_then(|more| more.parse::<i32>().ok()) {
            read.dice = parse(&format!("{first}+{more}")).ok()?;
            read.end = at + 3;
        }
    }
    Some(read)
}

fn damage_type(word: &str) -> Option<DamageType> {
    let known = DAMAGE_TYPES.iter().find(|(name, _)| *name == word);
    known.map(|(_, kind)| *kind)
}

/// Every amount of damage or hit points in the text, each once.
fn rolls(words: &[String]) -> Vec<SpellRoll> {
    let mut rolls: Vec<SpellRoll> = Vec::new();
    let mut read_to = 0;
    for at in 0..words.len() {
        let Some(read) = amount(words, at).filter(|_| at >= read_to) else {
            continue;
        };
        read_to = read.end;
        let Some((kind, types)) = meaning(words, at, &read) else {
            continue;
        };
        let roll = SpellRoll {
            kind,
            types,
            dice: read.dice,
            add_ability: read.add_ability,
            count: 1,
            growth: None,
        };
        if !rolls.contains(&roll) {
            rolls.push(roll);
        }
    }
    rolls
}

/// What the amount at `at` is, by the words around it.
fn meaning(
    words: &[String],
    at: usize,
    amount: &Amount,
) -> Option<(SpellRollKind, Vec<DamageType>)> {
    let before = |phrase: &[&str]| words[..at].ends_with_words(phrase);
    let after = |phrase: &[&str]| words[amount.end..].starts_with_words(phrase);
    let plain = |kind| Some((kind, Vec::new()));
    if before(&["damage", "equal", "to"]) {
        let kind = at.checked_sub(4).and_then(|at| damage_type(&words[at]));
        return Some((SpellRollKind::Damage, kind.into_iter().collect()));
    }
    if before(&["damage", "is"]) {
        let mut pairs = words.windows(2).filter(|pair| pair[1] == "damage");
        let kind = pairs.find_map(|pair| damage_type(&pair[0]));
        return Some((SpellRollKind::Damage, kind.into_iter().collect()));
    }
    if after(&["temporary", "hit", "points"]) {
        return plain(SpellRollKind::TempHp);
    }
    if before(&["hit", "points", "equal", "to"])
        || (before(&["regain"]) || before(&["regains"])) && after(&["hit", "points"])
    {
        return plain(SpellRollKind::Healing);
    }
    if before(&["roll"]) && after(&["", "the", "total", "is", "how", "many", "hit", "points"]) {
        return plain(SpellRollKind::Affected);
    }
    // A fixed number can also be what it takes to break something.
    if matches!(amount.dice, DiceExpr::Const { .. }) && !before(&["takes"]) {
        return None;
    }
    damage_after(words, at, amount.end).map(|types| (SpellRollKind::Damage, types))
}

/// The types in `fire damage`, `acid, cold or fire damage` or `extra damage`
/// behind an amount; `None` when it is no damage. Damage without a type counts
/// only when it is extra, because a table of attacks looks the same.
fn damage_after(words: &[String], at: usize, end: usize) -> Option<Vec<DamageType>> {
    let mut extra = at > 0 && words[at - 1] == "extra";
    let mut types = Vec::new();
    for (word, next) in words[end..].iter().zip(end + 1..) {
        match &**word {
            "damage" => {
                if let [or, other, ..] = &words[next..]
                    && or == "or"
                {
                    types.extend(damage_type(other));
                }
                return (extra || !types.is_empty()).then_some(types);
            }
            "extra" => extra = true,
            "points" | "of" | "or" | "and" => {}
            other => types.push(damage_type(other)?),
        }
    }
    None
}

/// Lets the rolls grow the way the text about higher levels says.
///
/// Several increases belong to the rolls in their order. What does not fit,
/// such as a choice between two of them, is left to the reader of the text.
fn grow(rolls: &mut [SpellRoll], words_at_level: &[String], higher: Option<&str>) {
    let higher = words(higher.unwrap_or_default());
    let cantrip = has(words_at_level, &["when", "you", "reach", "5th", "level"]);
    let words = if cantrip { words_at_level } else { &higher };
    if !cantrip && !has(words, &["for", "each"]) && !has(words, &["for", "every"]) {
        return;
    }
    if has(words, &["your", "choice"]) && !cantrip {
        return;
    }
    let every = if has(words, &["every", "two", "slot", "levels"]) {
        2
    } else {
        1
    };
    let mut steps = Vec::new();
    for at in 1..words.len() {
        let is_step = match &*words[at - 1] {
            "by" => !cantrip || words[at + 1..].starts_with_words(&["when", "you", "reach"]),
            "additional" | "gain" => !cantrip,
            _ => false,
        };
        if let Some(read) = amount(words, at).filter(|_| is_step) {
            steps.push((read.dice, only_type(&words[..at])));
        }
    }
    let growth = |dice: &DiceExpr| {
        Some(SpellGrowth {
            dice: Some(dice.clone()),
            count: 0,
            every,
        })
    };
    if let [(dice, only)] = &steps[..] {
        for roll in rolls {
            if only.is_none_or(|only| roll.types == [only]) {
                roll.growth = growth(dice);
            }
        }
    } else if steps.len() == rolls.len() {
        for (roll, (dice, _)) in rolls.iter_mut().zip(&steps) {
            roll.growth = growth(dice);
        }
    }
}

/// The damage type in `the cold damage increases by`.
fn only_type(before: &[String]) -> Option<DamageType> {
    let rest = before.strip_suffix_words(&["damage", "increases", "by"])?;
    damage_type(rest.last()?)
}

/// Comparing a run of words with a phrase.
trait Phrase {
    fn starts_with_words(&self, phrase: &[&str]) -> bool;
    fn ends_with_words(&self, phrase: &[&str]) -> bool;
    fn strip_suffix_words(&self, phrase: &[&str]) -> Option<&[String]>;
}

impl Phrase for [String] {
    fn starts_with_words(&self, phrase: &[&str]) -> bool {
        self.get(..phrase.len()).is_some_and(|part| part == phrase)
    }

    fn ends_with_words(&self, phrase: &[&str]) -> bool {
        self.strip_suffix_words(phrase).is_some()
    }

    fn strip_suffix_words(&self, phrase: &[&str]) -> Option<&[String]> {
        let (rest, end) = self.split_at_checked(self.len().checked_sub(phrase.len())?)?;
        (end == phrase).then_some(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rolls as text, such as `8d6 fire (+1d6)`.
    fn rolls(name: &str, text: &str, higher: Option<&str>) -> Vec<String> {
        let effect = effect(name, text, higher).unwrap_or_default();
        effect.rolls.iter().map(shown).collect()
    }

    fn shown(roll: &SpellRoll) -> String {
        let what = match roll.kind {
            SpellRollKind::Damage => {
                let types: Vec<_> = roll.types.iter().map(|kind| format!("{kind:?}")).collect();
                types.join("/").to_lowercase()
            }
            other => format!("{other:?}").to_lowercase(),
        };
        let ability = if roll.add_ability { "+mod" } else { "" };
        let growth = roll.growth.as_ref().map_or_else(String::new, |growth| {
            let dice = growth.dice.as_ref().map_or_else(String::new, dice);
            format!(" (+{dice}/{}/{})", growth.count, growth.every)
        });
        format!("{}{ability} {what}{growth}", dice(&roll.dice))
    }

    fn dice(expr: &DiceExpr) -> String {
        match expr {
            DiceExpr::Const { value } => value.to_string(),
            DiceExpr::Roll { count, sides, .. } => format!("{count}d{sides}"),
            DiceExpr::Add { lhs, rhs } => format!("{}+{}", dice(lhs), dice(rhs)),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn damage_is_read_with_its_types_and_what_is_added() {
        for (text, expected) in [
            (
                "A target takes 8d6 fire damage on a failed save.",
                "8d6 fire",
            ),
            ("The target takes 10d6 + 40 force damage.", "10d6+40 force"),
            (
                "The target takes force damage equal to 1d8 + your spellcasting ability modifier.",
                "1d8+mod force",
            ),
            (
                "It takes 5d8 acid, cold, or fire damage.",
                "5d8 acid/cold/fire",
            ),
            (
                "It suffers 2d8 points of fire damage or cold.",
                "2d8 fire/cold",
            ),
            ("You deal an extra 1d6 damage to the target.", "1d6 "),
            ("Your attacks deal 1d4 extra damage.", "1d4 "),
            ("The creature takes 20 radiant damage.", "20 radiant"),
            ("They take 10d 10 necrotic damage.", "10d10 necrotic"),
            (
                "It takes fire damage equal to the total. The base damage is 12d6.",
                "12d6 fire",
            ),
        ] {
            assert_eq!(rolls("Test", text, None), [expected], "{text}");
        }
    }

    #[test]
    fn hit_points_are_read_as_what_they_are() {
        for (text, expected) in [
            (
                "It regains a number of hit points equal to 1d8 + your spellcasting ability modifier.",
                "1d8+mod healing",
            ),
            ("The target regains 4d8 + 15 hit points.", "4d8+15 healing"),
            ("It causes it to regain 70 hit points.", "70 healing"),
            ("You gain 1d4 + 4 temporary hit points.", "1d4+4 temphp"),
            (
                "Roll 5d8; the total is how many hit points of creatures it affects.",
                "5d8 affected",
            ),
        ] {
            assert_eq!(rolls("Test", text, None), [expected], "{text}");
        }
    }

    #[test]
    fn numbers_that_the_spell_does_not_deal_are_left_out() {
        for text in [
            "| Tiny | +8 to hit, 1d4 + 4 damage |",
            "It is destroyed by at least 25 cold damage.",
            "The storm lasts 1d4 hours.",
            "When it is stormy, the spell's damage increases by 1d10.",
            "The target regains 1 hit point.",
        ] {
            assert_eq!(rolls("Test", text, None), [""; 0], "{text}");
        }
        let mishap = "You each take 4d6 force damage.";
        assert_eq!(rolls("Dimension Door", mishap, None), [""; 0]);
    }

    #[test]
    fn a_higher_slot_adds_what_its_text_says() {
        let fire = "It takes 8d6 fire damage. It takes 8d6 fire damage again.";
        let two = "It takes 2d8 bludgeoning damage and 4d6 cold damage.";
        for (text, higher, expected) in [
            (
                fire,
                "The damage increases by 1d6 for each slot level above 3rd.",
                &["8d6 fire (+1d6/0/1)"][..],
            ),
            (
                fire,
                "The damage increases by 1d8 for every two slot levels above the 2nd.",
                &["8d6 fire (+1d8/0/2)"],
            ),
            (
                two,
                "The damage (both initial and later) increases by 1d4 for each slot level.",
                &["2d8 bludgeoning (+1d4/0/1)", "4d6 cold (+1d4/0/1)"],
            ),
            (
                two,
                "The bludgeoning damage increases by 1d8 for each slot level above 4th.",
                &["2d8 bludgeoning (+1d8/0/1)", "4d6 cold"],
            ),
            (
                two,
                "The fist increases by 2d8 and the hand increases by 2d6 for each slot level.",
                &["2d8 bludgeoning (+2d8/0/1)", "4d6 cold (+2d6/0/1)"],
            ),
            (
                two,
                "The one or the other (your choice) increases by 1d6 for each slot level.",
                &["2d8 bludgeoning", "4d6 cold"],
            ),
            (
                fire,
                "You can target one additional creature for each slot level.",
                &["8d6 fire"],
            ),
            (fire, "The duration is 8 hours.", &["8d6 fire"]),
            (
                "Roll 5d8; the total is how many hit points it affects.",
                "Roll an additional 2d8 for each slot level above 1st.",
                &["5d8 affected (+2d8/0/1)"],
            ),
            (
                "You gain 1d4 + 4 temporary hit points.",
                "You gain 5 additional temporary hit points for each slot level above 1st.",
                &["1d4+4 temphp (+5/0/1)"],
            ),
        ] {
            assert_eq!(rolls("Test", text, Some(higher)), expected, "{higher}");
        }
    }

    #[test]
    fn a_cantrip_grows_with_the_character() {
        let text = "It takes 1d10 fire damage. This spell's damage increases by 1d10 when you \
                    reach 5th level (2d10), 11th level (3d10), and 17th level (4d10).";

        assert_eq!(rolls("Test", text, None), ["1d10 fire (+1d10/0/1)"]);
    }

    #[test]
    fn darts_rays_and_beams_grow_in_number() {
        let effect = effect("Magic Missile", "A dart deals 1d4 + 1 force damage.", None)
            .expect("it has an effect");

        assert_eq!(shown(&effect.rolls[0]), "1d4+1 force (+/1/1)");
        assert_eq!(effect.rolls[0].count, 3);
    }

    #[test]
    fn attacks_and_saves_are_those_the_spell_asks_for() {
        let of = |text| {
            let effect = effect("Test", text, None).unwrap_or_default();
            (effect.attack, effect.saves, effect.half_on_save)
        };

        assert_eq!(
            of("Make a ranged spell attack against the target."),
            (Some(SpellAttack::Ranged), Vec::new(), false)
        );
        assert_eq!(
            of("Make a melee spell attack. It must make a Constitution saving throw."),
            (Some(SpellAttack::Melee), vec![Ability::Constitution], false)
        );
        assert_eq!(
            of(
                "It must succeed on a strength saving throw or an intelligence saving throw. It \
                 can repeat a strength saving throw. It takes half as much damage."
            ),
            (None, vec![Ability::Strength, Ability::Intelligence], true)
        );
        assert_eq!(
            of("Creatures must make charisma saving throws, then a saving throw of wisdom."),
            (None, vec![Ability::Charisma, Ability::Wisdom], false)
        );
        assert_eq!(
            effect(
                "Test",
                "You have advantage on dexterity saving throws. Make a DC 15 saving throw.",
                None
            ),
            None
        );
    }
}
