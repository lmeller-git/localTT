//! What values are called on a sheet.

use localtt_core::types::{
    Ability,
    ClassLevel,
    DamageType,
    DiceExpr,
    FeatureCategory,
    ItemState,
    Keep,
    RefOrText,
    Size,
    Skill,
    Speed,
    UnixTime,
};
use localtt_engine::rules::RollHint;

pub(super) const ABILITIES: [Ability; 6] = [
    Ability::Strength,
    Ability::Dexterity,
    Ability::Constitution,
    Ability::Intelligence,
    Ability::Wisdom,
    Ability::Charisma,
];

/// The skills with their names and abilities.
pub(super) const SKILLS: [(Skill, &str, &str); 18] = [
    (Skill::Acrobatics, "Acrobatics", "Dex"),
    (Skill::AnimalHandling, "Animal Handling", "Wis"),
    (Skill::Arcana, "Arcana", "Int"),
    (Skill::Athletics, "Athletics", "Str"),
    (Skill::Deception, "Deception", "Cha"),
    (Skill::History, "History", "Int"),
    (Skill::Insight, "Insight", "Wis"),
    (Skill::Intimidation, "Intimidation", "Cha"),
    (Skill::Investigation, "Investigation", "Int"),
    (Skill::Medicine, "Medicine", "Wis"),
    (Skill::Nature, "Nature", "Int"),
    (Skill::Perception, "Perception", "Wis"),
    (Skill::Performance, "Performance", "Cha"),
    (Skill::Persuasion, "Persuasion", "Cha"),
    (Skill::Religion, "Religion", "Int"),
    (Skill::SleightOfHand, "Sleight of Hand", "Dex"),
    (Skill::Stealth, "Stealth", "Dex"),
    (Skill::Survival, "Survival", "Wis"),
];

pub(super) fn ability(ability: Ability) -> &'static str {
    match ability {
        Ability::Strength => "Strength",
        Ability::Dexterity => "Dexterity",
        Ability::Constitution => "Constitution",
        Ability::Intelligence => "Intelligence",
        Ability::Wisdom => "Wisdom",
        Ability::Charisma => "Charisma",
    }
}

pub(super) fn size(size: Size) -> &'static str {
    match size {
        Size::Tiny => "Tiny",
        Size::Small => "Small",
        Size::Medium => "Medium",
        Size::Large => "Large",
        Size::Huge => "Huge",
        Size::Gargantuan => "Gargantuan",
    }
}

pub(super) fn features(category: FeatureCategory) -> &'static str {
    match category {
        FeatureCategory::Class => "Class",
        FeatureCategory::Race => "Race",
        FeatureCategory::Feat => "Feats",
        FeatureCategory::Trait => "Traits",
        FeatureCategory::Action => "Actions",
        FeatureCategory::Reaction => "Reactions",
        FeatureCategory::Legendary => "Legendary actions",
        FeatureCategory::Other => "Other",
    }
}

/// Where an item is, unless it is simply carried.
pub(super) fn item_state(state: ItemState) -> Option<&'static str> {
    match state {
        ItemState::Carried => None,
        ItemState::Equipped => Some("equipped"),
        ItemState::BothHands => Some("in both hands"),
        ItemState::Stowed => Some("stowed"),
    }
}

pub(super) fn damage(kind: DamageType) -> &'static str {
    match kind {
        DamageType::Acid => "acid",
        DamageType::Bludgeoning => "bludgeoning",
        DamageType::Cold => "cold",
        DamageType::Fire => "fire",
        DamageType::Force => "force",
        DamageType::Lightning => "lightning",
        DamageType::Necrotic => "necrotic",
        DamageType::Piercing => "piercing",
        DamageType::Poison => "poison",
        DamageType::Psychic => "psychic",
        DamageType::Radiant => "radiant",
        DamageType::Slashing => "slashing",
        DamageType::Thunder => "thunder",
    }
}

pub(super) fn hint(hint: Option<RollHint>) -> Option<&'static str> {
    match hint? {
        RollHint::Normal => None,
        RollHint::Advantage => Some("adv."),
        RollHint::Disadvantage => Some("dis."),
    }
}

pub(super) fn signed(value: i32) -> String {
    format!("{value:+}")
}

pub(super) fn name_of(origin: &RefOrText) -> &str {
    match origin {
        RefOrText::Ref(reference) => &reference.name,
        RefOrText::Text(text) => text,
    }
}

pub(super) fn classes(levels: &[ClassLevel]) -> String {
    let lines = levels.iter().map(|line| {
        let class = name_of(&line.class);
        match &line.subclass {
            Some(subclass) => format!("{class} ({}) {}", name_of(subclass), line.level),
            None => format!("{class} {}", line.level),
        }
    });
    lines.collect::<Vec<_>>().join(" / ")
}

pub(super) fn other_speeds(speed: &Speed) -> String {
    let hover = if speed.hover { " (hover)" } else { "" };
    let speeds = [
        ("fly", speed.fly_ft, hover),
        ("swim", speed.swim_ft, ""),
        ("climb", speed.climb_ft, ""),
        ("burrow", speed.burrow_ft, ""),
    ];
    let known = speeds
        .into_iter()
        .filter_map(|(name, feet, more)| feet.map(|feet| format!("{name} {feet} ft{more}")));
    known.collect::<Vec<_>>().join(", ")
}

pub(super) fn spell_level(level: Option<u8>) -> String {
    match level {
        None => "Other spells".to_owned(),
        Some(0) => "Cantrips".to_owned(),
        Some(level) => format!("Level {level}"),
    }
}

/// Dice as a person writes them.
pub(super) fn dice(expr: &DiceExpr) -> String {
    // A sum inside a product or behind a minus needs brackets.
    let grouped = |expr: &DiceExpr| match expr {
        DiceExpr::Add { .. } | DiceExpr::Sub { .. } => format!("({})", dice(expr)),
        DiceExpr::Const { .. }
        | DiceExpr::Roll { .. }
        | DiceExpr::Advantage { .. }
        | DiceExpr::Disadvantage { .. }
        | DiceExpr::Mul { .. } => dice(expr),
    };
    match expr {
        DiceExpr::Const { value } => value.to_string(),
        DiceExpr::Roll { count, sides, keep } => match keep {
            None => format!("{count}d{sides}"),
            Some(Keep::Highest { count: kept }) => format!("{count}d{sides}kh{kept}"),
            Some(Keep::Lowest { count: kept }) => format!("{count}d{sides}kl{kept}"),
        },
        DiceExpr::Advantage { inner } => format!("adv({})", dice(inner)),
        DiceExpr::Disadvantage { inner } => format!("dis({})", dice(inner)),
        DiceExpr::Add { lhs, rhs } => format!("{}+{}", dice(lhs), dice(rhs)),
        DiceExpr::Sub { lhs, rhs } => format!("{}-{}", dice(lhs), grouped(rhs)),
        DiceExpr::Mul { lhs, rhs } => format!("{}*{}", grouped(lhs), grouped(rhs)),
    }
}

/// The day of `time` as year, month and day, in universal time.
pub(super) fn date(time: UnixTime) -> (i64, u8, u8) {
    // Counting in years that begin in March puts the leap day at the end of one.
    // 719468 days lie between March of the year 0 and 1970.
    let days = time.seconds().div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (year, month) = if month < 10 {
        (year, month + 3)
    } else {
        (year + 1, month - 9)
    };
    let small = |number| u8::try_from(number).expect("months and days are small");
    (era * 400 + year, small(month), small(date))
}

#[cfg(test)]
mod tests {
    use localtt_core::dice::parse;

    use super::*;

    #[test]
    fn dates_follow_the_calendar() {
        for (seconds, day) in [
            (0, (1970, 1, 1)),
            (-1, (1969, 12, 31)),
            (951_782_400, (2000, 2, 29)),
            (1_750_000_000, (2025, 6, 15)),
            (4_107_542_400, (2100, 3, 1)),
        ] {
            assert_eq!(date(UnixTime::from_seconds(seconds)), day, "{seconds}");
        }
    }

    #[test]
    fn only_a_carried_item_needs_no_word() {
        for (state, word) in [
            (ItemState::Carried, None),
            (ItemState::Equipped, Some("equipped")),
            (ItemState::BothHands, Some("in both hands")),
            (ItemState::Stowed, Some("stowed")),
        ] {
            assert_eq!(item_state(state), word);
        }
    }

    #[test]
    fn dice_keep_their_meaning() {
        for text in ["1d8+3", "4d6kh3", "2*(1d6+1)", "10-(1d4-1)", "1d6-1+2"] {
            let expr = parse(text).expect("the text is a roll");
            let printed = dice(&expr);
            assert_eq!(parse(&printed), Ok(expr), "{text} as {printed}");
        }
    }
}
