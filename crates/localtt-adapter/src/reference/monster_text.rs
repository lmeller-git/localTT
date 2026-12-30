//! What the text of a creature says beyond its attacks: the lines about damage
//! and conditions at the top of a stat block, and whether its weapons are
//! magical.

use localtt_core::types::{DefenceKind, Defences};
use localtt_engine::content::MonsterData;

/// The labels of the lines, as the two versions of the rules print them. The
/// later one has a single line for damage and conditions.
const LABELS: [(&str, &[DefenceKind]); 7] = [
    ("damage vulnerabilities", &[DefenceKind::Vulnerability]),
    ("damage resistances", &[DefenceKind::Resistance]),
    ("damage immunities", &[DefenceKind::Immunity]),
    ("condition immunities", &[DefenceKind::Condition]),
    ("vulnerabilities", &[DefenceKind::Vulnerability]),
    ("resistances", &[DefenceKind::Resistance]),
    (
        "immunities",
        &[DefenceKind::Immunity, DefenceKind::Condition],
    ),
];

/// Fills in what `text` says about a creature: its defences, unless there are
/// some already, and the mark on the attacks of one whose weapons are magical.
pub(crate) fn complete(mut creature: MonsterData, text: &str) -> MonsterData {
    if creature.defences.is_empty() {
        creature.defences = defences(text);
    }
    let magical = text.to_lowercase().contains("weapon attacks are magical");
    let attacks = creature.attacks.iter_mut();
    for attack in attacks.filter(|attack| magical && !attack.damage.is_empty()) {
        attack.damage.push_str(" (magical)");
    }
    creature
}

/// The defences in lines such as `**Damage Resistances** cold, fire`.
fn defences(text: &str) -> Defences {
    let mut found = Defences::default();
    for line in text.lines() {
        let Some((label, value)) = labelled(line) else {
            continue;
        };
        let kinds = LABELS.iter().find(|(known, _)| *known == label);
        for kind in kinds.into_iter().flat_map(|(_, kinds)| *kinds) {
            value.clone_into(found.text_mut(*kind));
        }
    }
    found
}

/// The label of a line in lower case, and what follows it.
fn labelled(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start_matches(['-', ' ']);
    let (label, value) = line.trim().strip_prefix("**")?.split_once("**")?;
    let label = label.trim_end_matches([':', '.', ' ']).to_lowercase();
    Some((label, value.trim_matches([':', ' '])))
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Abilities, ChallengeRating};
    use localtt_engine::content::MonsterAttack;

    use super::*;

    fn creature(damage: &[&str]) -> MonsterData {
        MonsterData {
            abilities: Abilities::all(10),
            challenge_rating: ChallengeRating::parse("1").expect("a rating"),
            armor_class: 10,
            hit_points: 10,
            attacks: damage
                .iter()
                .map(|damage| MonsterAttack {
                    name: "Claw".to_owned(),
                    bonus: 3,
                    damage: (*damage).to_owned(),
                })
                .collect(),
            defences: Defences::default(),
        }
    }

    #[test]
    fn the_lines_of_a_stat_block_become_defences() {
        let text = "*Medium undead*\n\n**Armor Class** 12\n**Damage Vulnerabilities:** radiant\n\
                    **Damage Resistances.** cold; slashing from nonmagical attacks\n\
                    - **Damage Immunities** poison\n**Condition Immunities** charmed, poisoned";

        let defences = complete(creature(&[]), text).defences;

        assert_eq!(defences.vulnerabilities, "radiant");
        assert_eq!(
            defences.resistances,
            "cold; slashing from nonmagical attacks"
        );
        assert_eq!(defences.immunities, "poison");
        assert_eq!(defences.conditions, "charmed, poisoned");
    }

    #[test]
    fn the_later_rules_have_one_line_for_damage_and_conditions() {
        let defences = defences("**Immunities** Fire; Charmed");

        assert_eq!(defences.immunities, "Fire; Charmed");
        assert_eq!(defences.conditions, "Fire; Charmed");
    }

    #[test]
    fn known_defences_stay_as_they_are() {
        let mut known = creature(&[]);
        known.defences.immunities = "fire".to_owned();

        let read = complete(known.clone(), "**Damage Immunities** cold");

        assert_eq!(read, known);
    }

    #[test]
    fn magical_weapons_mark_every_attack_that_deals_damage() {
        let angel = "**Angelic Weapons.** The deva's weapon attacks are magical.";
        let damages = |text| {
            let creature = complete(creature(&["1d6 slashing", ""]), text);
            creature
                .attacks
                .into_iter()
                .map(|attack| attack.damage)
                .collect::<Vec<_>>()
        };

        assert_eq!(damages(angel), ["1d6 slashing (magical)", ""]);
        assert_eq!(damages("**Claw.** It scratches."), ["1d6 slashing", ""]);
    }
}
