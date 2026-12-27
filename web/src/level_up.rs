//! The choices for a new level as they are being made, and the plan in words.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    ClassLevel,
    ClassLevelId,
    ContentRef,
    EntityId,
    KnownStat,
    RefId,
    RefOrText,
    Skill,
    StatKey,
};
use localtt_protocol::{
    CommandDto,
    HitPointGainDto,
    KeptNumberDto,
    LevelInDto,
    LevelUpDto,
    LevelUpPlanDto,
    MissingDto,
    NewSpellDto,
    NumberChangeDto,
    RequirementDto,
    SpellCountsDto,
};

use crate::{
    check::{ability_name, stat_name, stat_number, tracker_name},
    commands::linked_or_text,
    format::{ref_text, signed},
};

/// The highest score that points can reach.
const MAX_SCORE: i32 = 20;

/// The most points one level puts on ability scores.
const MAX_POINTS: u8 = 2;

/// A name as typed, with the entry it was picked from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    /// The name.
    pub text: String,
    /// The entry last picked; it counts while the name still matches.
    pub link: Option<ContentRef>,
}

impl Pick {
    /// Takes an entry.
    pub fn take(&mut self, link: ContentRef) {
        self.text.clone_from(&link.name);
        self.link = Some(link);
    }

    /// Whether the name is that of a picked entry.
    #[must_use]
    pub fn linked(&self) -> bool {
        matches!(self.choice(), Some(RefOrText::Ref(_)))
    }

    /// The choice; `None` for an empty name.
    #[must_use]
    pub fn choice(&self) -> Option<RefOrText> {
        (!self.text.trim().is_empty()).then(|| linked_or_text(&self.text, self.link.as_ref()))
    }
}

/// The choices for one new level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelUpDraft {
    /// The class line that gets the level; `None` for a new class.
    pub line: Option<ClassLevelId>,
    /// The new class.
    pub class: Pick,
    /// The hit die of a class without data.
    pub hit_die: Option<u8>,
    /// What the hit die shows; `None` for the average.
    pub roll: Option<u8>,
    /// The subclass.
    pub subclass: Pick,
    /// Points on ability scores.
    pub points: BTreeMap<Ability, u8>,
    /// The feat.
    pub feat: Pick,
    /// New skill proficiencies.
    pub skills: BTreeSet<Skill>,
    /// New spells.
    pub spells: Vec<NewSpellDto>,
    /// Overrides to give up.
    pub release: BTreeSet<StatKey>,
}

impl LevelUpDraft {
    /// Starts with the class that somebody who levels up most likely means: the
    /// one with the most levels, and the earlier one of two alike.
    #[must_use]
    pub fn new(levels: &[ClassLevel]) -> Self {
        let main = levels
            .iter()
            .rev()
            .max_by_key(|line| line.level)
            .map(|line| line.id);
        Self::level_in(main)
    }

    /// Starts over with another class: what was chosen belonged to the old one.
    #[must_use]
    pub fn level_in(line: Option<ClassLevelId>) -> Self {
        Self {
            line,
            ..Self::default()
        }
    }

    /// The choices to send; `None` until a class is named.
    #[must_use]
    pub fn choices(&self) -> Option<LevelUpDto> {
        let class = match self.line {
            Some(id) => LevelInDto::Line { id },
            None => LevelInDto::Class {
                class: self.class.choice()?,
                hit_die: self.hit_die,
            },
        };
        Some(LevelUpDto {
            class,
            hit_die_roll: self.roll,
            subclass: self.subclass.choice(),
            abilities: self
                .points
                .iter()
                .filter(|(_, points)| **points > 0)
                .map(|(ability, points)| (*ability, *points))
                .collect(),
            feat: self.feat.choice(),
            skills: self.skills.clone(),
            spells: self.spells.clone(),
            release: self.release.clone(),
        })
    }

    /// The points on `ability`.
    #[must_use]
    pub fn points_on(&self, ability: Ability) -> u8 {
        self.points.get(&ability).copied().unwrap_or(0)
    }

    /// Whether another point fits on an ability with this score on the sheet.
    #[must_use]
    pub fn can_raise(&self, ability: Ability, score: i32) -> bool {
        self.points.values().sum::<u8>() < MAX_POINTS
            && score + i32::from(self.points_on(ability)) < MAX_SCORE
    }

    /// Puts one more point on `ability`, or takes one back.
    pub fn move_point(&mut self, ability: Ability, up: bool) {
        let points = self.points.entry(ability).or_default();
        *points = if up {
            points.saturating_add(1)
        } else {
            points.saturating_sub(1)
        };
    }

    /// Reads what the hit die shows; anything that is no such number means the
    /// average.
    pub fn read_roll(&mut self, raw: &str, die: Option<u8>) {
        self.roll = raw
            .trim()
            .parse()
            .ok()
            .filter(|roll| (1..=die.unwrap_or(20)).contains(roll));
    }

    /// Adds a spell, or removes it when it is there.
    pub fn toggle_spell(&mut self, name: &str, reference: Option<RefId>, level: Option<u8>) {
        let name = name.trim();
        let count = self.spells.len();
        self.spells
            .retain(|spell| !spell.name.eq_ignore_ascii_case(name));
        if self.spells.len() == count && !name.is_empty() {
            self.spells.push(NewSpellDto {
                name: name.to_owned(),
                reference,
                level,
                prepared: true,
            });
        }
    }
}

/// The command that adds the level to version `rev` of the sheet.
#[must_use]
pub fn level_up_command(entity: EntityId, choices: LevelUpDto, rev: u64) -> CommandDto {
    CommandDto::LevelUp {
        entity,
        choices: Box::new(choices),
        expected_rev: Some(rev),
    }
}

/// A class and the step it takes, such as `Fighter 3 to 4`.
#[must_use]
pub fn class_step(line: &ClassLevel) -> String {
    format!(
        "{} {} to {}",
        ref_text(&line.class),
        line.level,
        line.level + 1
    )
}

/// What the hit points of the level are made of, such as `6 (average of a d10)
/// + 2 Constitution`.
#[must_use]
pub fn hit_point_text(gain: &HitPointGainDto) -> String {
    let (Some(die), Some(rolled)) = (gain.die, gain.rolled) else {
        return match gain.rolled {
            Some(rolled) => format!("{rolled} rolled {} Constitution", spaced(gain.constitution)),
            None => "The hit die of this class is not known.".to_owned(),
        };
    };
    let from = if gain.average != Some(rolled) {
        format!("rolled on a d{die}")
    } else if gain.first {
        format!("all of a d{die}, because it is the first level")
    } else {
        format!("the average of a d{die}")
    };
    let mut text = format!(
        "{rolled} ({from}) {} Constitution",
        spaced(gain.constitution)
    );
    if gain.earlier_levels != 0 {
        text.push_str(&format!(
            " {} for the levels before, because Constitution changed",
            spaced(gain.earlier_levels)
        ));
    }
    if gain.gained > rolled + gain.constitution + gain.earlier_levels {
        text.push_str(", but at least 1");
    }
    text
}

/// A number to add, with a space after its sign.
fn spaced(value: i32) -> String {
    let sign = if value < 0 { '-' } else { '+' };
    format!("{sign} {}", value.unsigned_abs())
}

/// What a class asks for before it can be combined with another one.
#[must_use]
pub fn requirement_text(needed: &RequirementDto) -> String {
    let names: Vec<_> = needed.any_of.iter().copied().map(ability_name).collect();
    let verdict = if needed.met { "" } else { ": not met" };
    format!(
        "{}: {} {}, you have {}{verdict}",
        needed.class,
        names.join(" or "),
        needed.minimum,
        needed.score
    )
}

/// One thing that is not chosen yet.
#[must_use]
pub fn missing_text(missing: &MissingDto) -> String {
    let some = |count: usize, one: &str| {
        if count == 1 {
            format!("1 {one}")
        } else {
            format!("{count} {one}s")
        }
    };
    match missing {
        MissingDto::HitPoints => "The hit die of the class, or what you rolled".to_owned(),
        MissingDto::Subclass { name } => format!("{name}: choose one"),
        MissingDto::SubclassFeature { name } => format!(
            "{name}: nothing is known about your subclass, so write what it brings on the sheet"
        ),
        MissingDto::AbilityPoints { count } => format!(
            "{} for ability scores, or a feat",
            some(usize::from(*count), "point")
        ),
        MissingDto::Skills { count } => some(*count, "skill"),
        MissingDto::Cantrips { count } => some(*count, "cantrip"),
        MissingDto::Spells { count } => some(*count, "spell"),
    }
}

/// How many spells the level brings.
#[must_use]
pub fn spell_text(counts: &SpellCountsDto) -> String {
    let mut parts = Vec::new();
    let new = |count: usize, one: &str| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} new {one}{plural}")
    };
    if counts.cantrips > 0 {
        parts.push(new(counts.cantrips, "cantrip"));
    }
    if counts.learned > 0 {
        parts.push(new(counts.learned, "spell"));
    }
    if let Some(prepared) = counts.prepared.filter(|prepared| *prepared > 0) {
        parts.push(format!("you can prepare {prepared}"));
    }
    if parts.is_empty() {
        return "No new spells at this level.".to_owned();
    }
    let mut text = parts.join(", ");
    if counts.highest_level > 0 {
        text.push_str(&format!(", up to level {}", counts.highest_level));
    }
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).chain(['.']).collect())
        .unwrap_or_default()
}

/// What changes by itself, split into what a player looks for and the many
/// numbers that only follow.
#[must_use]
pub fn change_lines(plan: &LevelUpPlanDto) -> (Vec<String>, Vec<String>) {
    let mut lines: Vec<String> = Vec::new();
    lines.extend(plan.features.iter().map(|name| format!("New: {name}")));
    lines.extend(
        plan.improvements
            .iter()
            .map(|name| format!("Better: {name}")),
    );
    if !plan.proficiencies.is_empty() {
        lines.push(format!("Proficient with {}", plan.proficiencies.join(", ")));
    }
    lines.extend(plan.trackers.iter().map(|tracker| {
        format!(
            "{}: {} to {}",
            tracker_name(tracker.kind),
            tracker.before,
            tracker.after
        )
    }));
    if let Some(level) = plan.pact_level {
        lines.push(format!("Pact magic slots are now level {level}"));
    }
    let (main, rest): (Vec<_>, Vec<_>) = plan
        .numbers
        .iter()
        .partition(|change| is_headline(&change.stat));
    lines.extend(main.into_iter().map(number_text));
    (lines, rest.into_iter().map(number_text).collect())
}

fn is_headline(stat: &StatKey) -> bool {
    matches!(
        stat,
        StatKey::Known(
            KnownStat::ProficiencyBonus
                | KnownStat::SpellDc
                | KnownStat::Ac
                | KnownStat::Initiative
                | KnownStat::Speed
        )
    )
}

fn number_text(change: &NumberChangeDto) -> String {
    format!(
        "{}: {} to {}",
        stat_name(&change.stat),
        stat_number(&change.stat, change.before),
        stat_number(&change.stat, change.after)
    )
}

/// The question about a number that was written by hand.
#[must_use]
pub fn kept_text(kept: &KeptNumberDto) -> String {
    format!(
        "{}: you wrote {}. Use {} from now on",
        stat_name(&kept.stat),
        stat_number(&kept.stat, kept.written),
        stat_number(&kept.stat, kept.calculated)
    )
}

/// All hit points of the level, such as `+8 hit points, 36 in total`.
#[must_use]
pub fn hit_point_total(gain: &HitPointGainDto) -> String {
    format!(
        "{} hit points, {} in total",
        signed(gain.gained),
        gain.maximum
    )
}

#[cfg(test)]
mod tests {
    use localtt_core::types::ResourceKind;
    use localtt_protocol::{OffersDto, TrackerChangeDto};

    use super::*;

    fn line(class: &str, level: i32) -> ClassLevel {
        ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text(class.to_owned()),
            level,
            subclass: None,
            hit_die: None,
            caster: None,
        }
    }

    fn stat(name: &str) -> StatKey {
        StatKey::parse(name).expect("a literal stat")
    }

    fn gain() -> HitPointGainDto {
        HitPointGainDto {
            die: Some(10),
            first: false,
            constitution: 2,
            earlier_levels: 0,
            average: Some(6),
            rolled: Some(6),
            gained: 8,
            maximum: 36,
        }
    }

    #[test]
    fn a_draft_starts_with_the_main_class() {
        let lines = [line("Wizard", 2), line("Fighter", 5), line("Cleric", 5)];

        assert_eq!(LevelUpDraft::new(&lines).line, Some(lines[1].id));
        let fresh = LevelUpDraft::new(&[]);
        assert_eq!((fresh.line, fresh.choices()), (None, None));
        assert_eq!(class_step(&lines[0]), "Wizard 2 to 3");
    }

    #[test]
    fn a_new_class_needs_a_name() {
        let mut draft = LevelUpDraft::level_in(None);
        assert_eq!(draft.choices(), None);

        draft.class.text = " Gunslinger ".to_owned();
        draft.hit_die = Some(8);
        assert_eq!(
            draft.choices().map(|choices| choices.class),
            Some(LevelInDto::Class {
                class: RefOrText::Text("Gunslinger".to_owned()),
                hit_die: Some(8),
            })
        );
    }

    #[test]
    fn a_picked_entry_counts_until_the_name_changes() {
        let link = ContentRef {
            id: RefId::parse("srd2014:feat/grappler").expect("a literal reference"),
            name: "Grappler".to_owned(),
        };
        let mut pick = Pick::default();
        assert_eq!(pick.choice(), None);

        pick.take(link.clone());
        assert!(pick.linked());
        assert_eq!(pick.choice(), Some(RefOrText::Ref(link)));

        pick.text.push('s');
        assert!(!pick.linked());
        assert_eq!(pick.choice(), Some(RefOrText::Text("Grapplers".to_owned())));
    }

    #[test]
    fn two_points_go_on_scores_below_twenty() {
        let mut draft = LevelUpDraft::level_in(Some(ClassLevelId::new()));

        draft.move_point(Ability::Strength, true);
        assert!(!draft.can_raise(Ability::Strength, 19));
        assert!(draft.can_raise(Ability::Strength, 18));
        draft.move_point(Ability::Wisdom, true);
        assert!(!draft.can_raise(Ability::Charisma, 8));

        draft.move_point(Ability::Wisdom, false);
        draft.move_point(Ability::Wisdom, false);
        let choices = draft.choices().expect("the class is known");
        assert_eq!(choices.abilities, [(Ability::Strength, 1)].into());
    }

    #[test]
    fn a_roll_has_to_fit_the_die() {
        let mut draft = LevelUpDraft::default();
        for (raw, die, roll) in [
            ("7", Some(8), Some(7)),
            ("9", Some(8), None),
            ("0", Some(8), None),
            ("", Some(8), None),
            (" 12 ", None, Some(12)),
        ] {
            draft.read_roll(raw, die);
            assert_eq!(draft.roll, roll, "{raw}");
        }
    }

    #[test]
    fn a_spell_is_added_once_and_taken_back() {
        let mut draft = LevelUpDraft::default();
        draft.toggle_spell("Light", None, Some(0));
        draft.toggle_spell("Hex", None, Some(1));
        draft.toggle_spell("  ", None, None);
        assert_eq!(draft.spells.len(), 2);

        draft.toggle_spell("light", None, Some(0));
        let names: Vec<_> = draft
            .spells
            .iter()
            .map(|spell| spell.name.as_str())
            .collect();
        assert_eq!(names, ["Hex"]);
    }

    #[test]
    fn hit_points_say_where_they_come_from() {
        let text = |change: fn(&mut HitPointGainDto)| {
            let mut gain = gain();
            change(&mut gain);
            hit_point_text(&gain)
        };

        assert_eq!(hit_point_total(&gain()), "+8 hit points, 36 in total");
        assert_eq!(text(|_| {}), "6 (the average of a d10) + 2 Constitution");
        assert_eq!(
            text(|gain| {
                gain.rolled = Some(1);
                gain.constitution = -2;
                gain.gained = 1;
            }),
            "1 (rolled on a d10) - 2 Constitution, but at least 1"
        );
        assert_eq!(
            text(|gain| {
                gain.earlier_levels = 3;
                gain.gained = 11;
            }),
            "6 (the average of a d10) + 2 Constitution + 3 for the levels before, because \
             Constitution changed"
        );
        assert!(
            text(|gain| {
                gain.first = true;
                gain.rolled = Some(10);
                gain.average = Some(10);
                gain.gained = 12;
            })
            .starts_with("10 (all of a d10")
        );
        assert_eq!(
            text(|gain| {
                gain.die = None;
                gain.average = None;
            }),
            "6 rolled + 2 Constitution"
        );
        assert!(
            text(|gain| {
                gain.die = None;
                gain.rolled = None;
            })
            .contains("not known")
        );
    }

    #[test]
    fn requirements_and_open_choices_read_as_sentences() {
        let mut needed = RequirementDto {
            class: "Fighter".to_owned(),
            any_of: vec![Ability::Strength, Ability::Dexterity],
            minimum: 13,
            score: 14,
            met: true,
        };
        assert_eq!(
            requirement_text(&needed),
            "Fighter: Strength or Dexterity 13, you have 14"
        );
        needed.met = false;
        assert!(requirement_text(&needed).ends_with(": not met"));

        let name = "Martial Archetype".to_owned();
        for (missing, text) in [
            (
                MissingDto::HitPoints,
                "The hit die of the class, or what you rolled",
            ),
            (
                MissingDto::Subclass { name: name.clone() },
                "Martial Archetype: choose one",
            ),
            (
                MissingDto::AbilityPoints { count: 1 },
                "1 point for ability scores, or a feat",
            ),
            (
                MissingDto::AbilityPoints { count: 2 },
                "2 points for ability scores, or a feat",
            ),
            (MissingDto::Skills { count: 1 }, "1 skill"),
            (MissingDto::Cantrips { count: 3 }, "3 cantrips"),
            (MissingDto::Spells { count: 2 }, "2 spells"),
        ] {
            assert_eq!(missing_text(&missing), text);
        }
        let by_hand = missing_text(&MissingDto::SubclassFeature { name });
        assert!(by_hand.starts_with("Martial Archetype: nothing is known"));
    }

    #[test]
    fn spells_are_counted_in_words() {
        let mut counts = SpellCountsDto {
            ability: Ability::Charisma,
            cantrips: 1,
            learned: 2,
            prepared: None,
            highest_level: 3,
        };
        assert_eq!(
            spell_text(&counts),
            "1 new cantrip, 2 new spells, up to level 3."
        );
        counts.cantrips = 0;
        counts.learned = 0;
        assert_eq!(spell_text(&counts), "No new spells at this level.");
        counts.prepared = Some(5);
        assert_eq!(spell_text(&counts), "You can prepare 5, up to level 3.");
    }

    #[test]
    fn what_changes_is_split_into_headlines_and_the_rest() {
        let change = |name: &str, before, after| NumberChangeDto {
            stat: stat(name),
            before,
            after,
        };
        let plan = LevelUpPlanDto {
            class: "Warlock".to_owned(),
            class_level: 5,
            total_level: 5,
            hit_points: gain(),
            numbers: vec![
                change("proficiency_bonus", 2, 3),
                change("save.wis", 4, 5),
                change("spell.dc", 13, 14),
            ],
            kept: Vec::new(),
            trackers: vec![TrackerChangeDto {
                kind: ResourceKind::HitDie { sides: 8 },
                before: 4,
                after: 5,
            }],
            pact_level: Some(3),
            features: vec!["Pact Boon".to_owned()],
            improvements: vec!["Extra Attack (2)".to_owned()],
            proficiencies: vec!["light armor".to_owned(), "shields".to_owned()],
            requirements: Vec::new(),
            offers: OffersDto::default(),
            spells: None,
            missing: Vec::new(),
        };

        let (lines, rest) = change_lines(&plan);

        assert_eq!(
            lines,
            [
                "New: Pact Boon",
                "Better: Extra Attack (2)",
                "Proficient with light armor, shields",
                "d8 hit dice: 4 to 5",
                "Pact magic slots are now level 3",
                "Proficiency bonus: +2 to +3",
                "Spell save DC: 13 to 14",
            ]
        );
        assert_eq!(rest, ["Wisdom save: +4 to +5"]);
        assert_eq!(
            kept_text(&KeptNumberDto {
                stat: stat("ac"),
                written: 18,
                calculated: 17,
            }),
            "Armor class: you wrote 18. Use 17 from now on"
        );
    }

    #[test]
    fn the_command_is_for_the_sheet_that_was_shown() {
        let entity = EntityId::new();
        let choices = LevelUpDraft::level_in(Some(ClassLevelId::new()))
            .choices()
            .expect("the class is known");

        let CommandDto::LevelUp {
            entity: target,
            expected_rev,
            ..
        } = level_up_command(entity, choices, 7)
        else {
            panic!("a level-up command");
        };

        assert_eq!((target, expected_rev), (entity, Some(7)));
    }
}
