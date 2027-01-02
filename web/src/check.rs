//! What the check of a sheet found, in words.
//!
//! A sheet may break a rule on purpose, so no line calls a number wrong.

use localtt_core::types::{Ability, KnownStat, ResourceKind, Skill, StatKey, TurnPart};
use localtt_protocol::{CountDto, FindingDto, SheetCheckDto};

use crate::{
    editing::SKILLS,
    format::{signed, stat_label},
};

/// One line per difference.
#[must_use]
pub fn finding_text(finding: &FindingDto) -> String {
    match finding {
        FindingDto::Value {
            stat,
            written,
            calculated,
        } => format!(
            "{} is {}, calculated {}.",
            stat_name(stat),
            stat_number(stat, *written),
            stat_number(stat, *calculated)
        ),
        FindingDto::Tracker {
            kind,
            written,
            calculated,
        } => format!(
            "{}: {written} written, {calculated} from the classes.",
            tracker_name(*kind)
        ),
        FindingDto::HitPoints {
            written,
            lowest,
            highest,
        } => format!("{written} maximum hit points; the hit dice give {lowest} to {highest}."),
        FindingDto::Attack {
            name,
            written,
            calculated,
            ..
        } => format!(
            "{name} hits with {}; with proficiency it is {}.",
            signed(*written),
            signed(*calculated)
        ),
        FindingDto::MissingSaves { saves } => format!(
            "No proficiency in {} saves, which the class gives.",
            ability_names(saves)
        ),
        FindingDto::ExtraSaves { saves } => format!(
            "Proficiency in {} saves, which no class here starts with.",
            ability_names(saves)
        ),
        FindingDto::Skills { count } => format!(
            "{} skill proficiencies; class and background give {}.",
            count.written,
            range(count)
        ),
        FindingDto::ClassSkills {
            class,
            written,
            given,
            from,
        } => format!(
            "{class} gives {given} skills of its list; the sheet has {}. The list: {}.",
            some(*written),
            from.iter()
                .map(|skill| skill_name(*skill))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        FindingDto::Expertise { count } => format!(
            "{} skills with expertise; the class gives {}.",
            count.written, count.highest
        ),
        FindingDto::Subclass { class, choice } => {
            format!("{class}: no subclass chosen ({choice}).")
        }
        FindingDto::Choice {
            feature,
            written,
            given,
        } => format!(
            "{feature}: {} chosen among the features; the class gives {given}.",
            some(*written)
        ),
        FindingDto::Cantrips { count } => {
            format!(
                "{} cantrips; the class knows {}.",
                count.written,
                range(count)
            )
        }
        FindingDto::Spells { count } => format!(
            "{} spells known or prepared; the class gives {}.",
            count.written,
            range(count)
        ),
        FindingDto::SpellLevel {
            name,
            level,
            highest,
        } => format!("{name} is a level {level} spell; the highest slot is level {highest}."),
        FindingDto::OtherSpells { spells, classes } => format!(
            "Not on the {} spell list: {}.",
            classes.join(" or "),
            spells.join(", ")
        ),
    }
}

/// What was not checked, when a class has no data.
#[must_use]
pub fn unchecked_text(check: &SheetCheckDto) -> Option<String> {
    (!check.unknown_classes.is_empty()).then(|| {
        format!(
            "Nothing is known about {}, so hit points, slots, proficiencies and spells were not checked.",
            check.unknown_classes.join(" and ")
        )
    })
}

/// A stat as the paper sheet names it, such as `Passive Perception`.
#[must_use]
pub fn stat_name(stat: &StatKey) -> String {
    let StatKey::Known(known) = stat else {
        return stat.to_string();
    };
    match known {
        KnownStat::ProficiencyBonus => "Proficiency bonus".to_owned(),
        KnownStat::AbilityScore(ability) => ability_name(*ability).to_owned(),
        KnownStat::AbilityModifier(ability) => format!("{} modifier", ability_name(*ability)),
        KnownStat::Save(ability) => format!("{} save", ability_name(*ability)),
        KnownStat::Skill(skill) => skill_name(*skill).to_owned(),
        KnownStat::PassiveScore(skill) => format!("Passive {}", skill_name(*skill)),
        KnownStat::HpMax => "Hit point maximum".to_owned(),
        KnownStat::Ac => "Armor class".to_owned(),
        KnownStat::Initiative => "Initiative".to_owned(),
        KnownStat::Speed => "Speed".to_owned(),
        KnownStat::SpellDc => "Spell save DC".to_owned(),
        KnownStat::PerTurn(part) => match part {
            TurnPart::Attack => "Attacks per action",
            TurnPart::Action => "Actions per turn",
            TurnPart::BonusAction => "Bonus actions per turn",
            TurnPart::Reaction => "Reactions per round",
        }
        .to_owned(),
        KnownStat::Attack(_) | KnownStat::Group(_) => {
            let label = stat_label(stat);
            let mut letters = label.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        }
    }
}

/// A bonus with its sign, any other number plain.
pub(crate) fn stat_number(stat: &StatKey, value: i32) -> String {
    match stat {
        StatKey::Known(
            KnownStat::AbilityScore(_)
            | KnownStat::PassiveScore(_)
            | KnownStat::HpMax
            | KnownStat::Ac
            | KnownStat::Speed
            | KnownStat::SpellDc
            | KnownStat::PerTurn(_),
        ) => value.to_string(),
        _ => signed(value),
    }
}

pub(crate) fn tracker_name(kind: ResourceKind) -> String {
    match kind {
        ResourceKind::SpellSlot { level } => format!("Level {level} slots"),
        ResourceKind::PactSlot => "Pact magic slots".to_owned(),
        ResourceKind::HitDie { sides } => format!("d{sides} hit dice"),
        ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => "Uses".to_owned(),
    }
}

fn skill_name(skill: Skill) -> &'static str {
    SKILLS
        .iter()
        .find(|(known, _)| *known == skill)
        .map_or("skill", |(_, label)| *label)
}

pub(crate) fn ability_name(ability: Ability) -> &'static str {
    match ability {
        Ability::Strength => "Strength",
        Ability::Dexterity => "Dexterity",
        Ability::Constitution => "Constitution",
        Ability::Intelligence => "Intelligence",
        Ability::Wisdom => "Wisdom",
        Ability::Charisma => "Charisma",
    }
}

fn ability_names(abilities: &[Ability]) -> String {
    let names: Vec<_> = abilities.iter().copied().map(ability_name).collect();
    names.join(" and ")
}

fn some(count: usize) -> String {
    match count {
        0 => "none".to_owned(),
        count => count.to_string(),
    }
}

fn range(count: &CountDto) -> String {
    match (count.lowest, count.highest) {
        (0, highest) => format!("up to {highest}"),
        (lowest, highest) if lowest == highest => lowest.to_string(),
        (lowest, highest) => format!("{lowest} to {highest}"),
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::AttackEntryId;

    use super::*;

    fn value(stat: &str, written: i32, calculated: i32) -> String {
        finding_text(&FindingDto::Value {
            stat: StatKey::parse(stat).expect("a literal stat"),
            written,
            calculated,
        })
    }

    #[test]
    fn only_a_bonus_has_a_sign() {
        assert_eq!(
            value("initiative", 3, 2),
            "Initiative is +3, calculated +2."
        );
        assert_eq!(
            value("passive.perception", 14, 12),
            "Passive Perception is 14, calculated 12."
        );
        assert_eq!(
            value("save.cha", -1, 0),
            "Charisma save is -1, calculated +0."
        );
        assert_eq!(
            value("attack.spell", 8, 7),
            "Spell attack is +8, calculated +7."
        );
    }

    #[test]
    fn a_count_names_what_the_rules_give() {
        let text = |lowest, highest| {
            finding_text(&FindingDto::Spells {
                count: CountDto {
                    written: 9,
                    lowest,
                    highest,
                },
            })
        };

        assert!(text(0, 7).ends_with("the class gives up to 7."));
        assert!(text(3, 3).ends_with("the class gives 3."));
        assert!(text(3, 5).ends_with("the class gives 3 to 5."));
    }

    #[test]
    fn slots_and_saves_read_as_on_paper() {
        assert_eq!(
            finding_text(&FindingDto::Tracker {
                kind: ResourceKind::SpellSlot { level: 1 },
                written: 3,
                calculated: 4,
            }),
            "Level 1 slots: 3 written, 4 from the classes."
        );
        assert_eq!(
            finding_text(&FindingDto::MissingSaves {
                saves: vec![Ability::Strength, Ability::Constitution],
            }),
            "No proficiency in Strength and Constitution saves, which the class gives."
        );
    }

    #[test]
    fn every_finding_names_both_numbers() {
        let count = CountDto {
            written: 9,
            lowest: 4,
            highest: 6,
        };
        for (finding, expected) in [
            (
                FindingDto::HitPoints {
                    written: 99,
                    lowest: 12,
                    highest: 30,
                },
                "99 maximum hit points; the hit dice give 12 to 30.",
            ),
            (
                FindingDto::Attack {
                    id: AttackEntryId::new(),
                    name: "Longbow".to_owned(),
                    written: 4,
                    calculated: 7,
                },
                "Longbow hits with +4; with proficiency it is +7.",
            ),
            (
                FindingDto::ExtraSaves {
                    saves: vec![Ability::Dexterity],
                },
                "Proficiency in Dexterity saves, which no class here starts with.",
            ),
            (
                FindingDto::Skills { count },
                "9 skill proficiencies; class and background give 4 to 6.",
            ),
            (
                FindingDto::Cantrips { count },
                "9 cantrips; the class knows 4 to 6.",
            ),
            (
                FindingDto::SpellLevel {
                    name: "Web".to_owned(),
                    level: 2,
                    highest: 1,
                },
                "Web is a level 2 spell; the highest slot is level 1.",
            ),
            (
                FindingDto::ClassSkills {
                    class: "Fighter".to_owned(),
                    written: 1,
                    given: 2,
                    from: vec![Skill::Athletics, Skill::AnimalHandling],
                },
                "Fighter gives 2 skills of its list; the sheet has 1. \
                 The list: Athletics, Animal Handling.",
            ),
            (
                FindingDto::Expertise {
                    count: CountDto {
                        written: 0,
                        lowest: 1,
                        highest: 2,
                    },
                },
                "0 skills with expertise; the class gives 2.",
            ),
            (
                FindingDto::Subclass {
                    class: "Paladin".to_owned(),
                    choice: "Sacred Oath".to_owned(),
                },
                "Paladin: no subclass chosen (Sacred Oath).",
            ),
            (
                FindingDto::Choice {
                    feature: "Fighting Style".to_owned(),
                    written: 0,
                    given: 1,
                },
                "Fighting Style: none chosen among the features; the class gives 1.",
            ),
            (
                FindingDto::OtherSpells {
                    spells: vec!["Fireball".to_owned(), "Light".to_owned()],
                    classes: vec!["Paladin".to_owned(), "Warlock".to_owned()],
                },
                "Not on the Paladin or Warlock spell list: Fireball, Light.",
            ),
        ] {
            assert_eq!(finding_text(&finding), expected);
        }
    }

    #[test]
    fn stats_are_named_as_on_paper() {
        for (key, name) in [
            ("proficiency_bonus", "Proficiency bonus"),
            ("ability.int", "Intelligence"),
            ("ability_mod.wis", "Wisdom modifier"),
            ("skill.sleight_of_hand", "Sleight of Hand"),
            ("ac", "Armor class"),
            ("speed", "Speed"),
            ("spell.dc", "Spell save DC"),
        ] {
            let stat = StatKey::parse(key).expect("a literal stat");
            assert_eq!(stat_name(&stat), name, "{key}");
        }
    }

    #[test]
    fn a_class_without_data_is_named() {
        let mut check = SheetCheckDto::default();
        assert_eq!(unchecked_text(&check), None);
        check.unknown_classes = vec!["Gunslinger".to_owned()];
        assert!(unchecked_text(&check).is_some_and(|text| text.contains("Gunslinger")));
    }
}
