//! The choices for a new level as they are being made, and the plan in words.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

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
    SpellEntry,
    SpellEntryId,
    SpellcastingBlock,
    StatKey,
};
use localtt_protocol::{
    ChoiceOptionDto,
    CommandDto,
    HitPointGainDto,
    KeptNumberDto,
    LearnsDto,
    LevelInDto,
    LevelUpDto,
    LevelUpPlanDto,
    MissingDto,
    NewSpellDto,
    NumberChangeDto,
    OptionPickDto,
    OptionPoolDto,
    RequirementDto,
    SpellDataDto,
    SpellOfferDto,
    SpellPoolDto,
    SpellSummaryDto,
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

impl From<ContentRef> for Pick {
    fn from(link: ContentRef) -> Self {
        Self {
            text: link.name.clone(),
            link: Some(link),
        }
    }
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

/// An option of a class feature, with the entry that describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenOption {
    /// The class or subclass that gives the choice.
    pub source: RefId,
    /// The feature and the option.
    pub pick: OptionPickDto,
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
    /// Whether the level brings a feat in place of points.
    pub takes_feat: bool,
    /// Points on ability scores.
    pub points: BTreeMap<Ability, u8>,
    /// The feat.
    pub feat: Pick,
    /// New skill proficiencies.
    pub skills: BTreeSet<Skill>,
    /// Skills with expertise from now on.
    pub expertise: BTreeSet<Skill>,
    /// Options of class features.
    pub options: Vec<ChosenOption>,
    /// New spells.
    pub spells: Vec<NewSpellDto>,
    /// A known spell that is traded for one of them.
    pub forget: Option<SpellEntryId>,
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

    /// Starts over when another class is named, for the same reason.
    pub fn class_changed(&mut self) {
        *self = Self {
            class: std::mem::take(&mut self.class),
            hit_die: self.hit_die,
            ..Self::default()
        };
    }

    /// Drops the options that only the subclass of before had.
    pub fn subclass_changed(&mut self) {
        self.options
            .retain(|option| option.source.kind() == "class");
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
            expertise: self.expertise.clone(),
            options: self
                .options
                .iter()
                .map(|option| option.pick.clone())
                .collect(),
            spells: self.spells.clone(),
            forget: self.forget,
            release: self.release.clone(),
        })
    }

    /// The points on `ability`.
    #[must_use]
    pub fn points_on(&self, ability: Ability) -> u8 {
        self.points.get(&ability).copied().unwrap_or(0)
    }

    /// Takes a feat in place of points, or the other way round.
    pub fn take_feat(&mut self, feat: bool) {
        self.takes_feat = feat;
        self.points.clear();
        self.feat = Pick::default();
    }

    /// Whether another point fits on an ability with this score on the sheet.
    /// Some feats bring one point of their own.
    #[must_use]
    pub fn can_raise(&self, ability: Ability, score: i32) -> bool {
        let most = if self.takes_feat { 1 } else { MAX_POINTS };
        self.points.values().sum::<u8>() < most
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

    /// Takes a skill, or gives it back.
    pub fn toggle_skill(&mut self, skill: Skill) {
        if !self.skills.remove(&skill) {
            self.skills.insert(skill);
        } else {
            self.expertise.remove(&skill);
        }
    }

    /// Takes expertise in a skill, or gives it back.
    pub fn toggle_expertise(&mut self, skill: Skill) {
        if !self.expertise.remove(&skill) {
            self.expertise.insert(skill);
        }
    }

    /// The options chosen now for one feature.
    pub fn options_of<'a>(&'a self, feature: &'a str) -> impl Iterator<Item = &'a str> {
        self.options
            .iter()
            .filter(move |option| option.pick.feature == feature)
            .map(|option| option.pick.name.as_str())
    }

    /// Takes an option, or gives it back. Where there is room for one, the new
    /// one replaces the other.
    pub fn toggle_option(&mut self, pool: &OptionPoolDto, name: &str) {
        let name = name.trim();
        let is_it = |option: &ChosenOption| {
            option.pick.feature == pool.feature && option.pick.name.eq_ignore_ascii_case(name)
        };
        let had = self.options.iter().any(is_it);
        let mut known = pool.open.iter().map(|option| option.name.as_str());
        let spelled = known
            .find(|known| known.eq_ignore_ascii_case(name))
            .unwrap_or(name);
        let single = pool.total.saturating_sub(pool.chosen.len()) == 1;
        self.options
            .retain(|option| !(is_it(option) || (single && option.pick.feature == pool.feature)));
        if !had && !name.is_empty() {
            self.options.push(ChosenOption {
                source: pool.source.clone(),
                pick: OptionPickDto {
                    feature: pool.feature.clone(),
                    name: spelled.to_owned(),
                },
            });
        }
    }

    /// The new cantrips, or the other new spells.
    pub fn picked(&self, cantrips: bool) -> impl Iterator<Item = &NewSpellDto> {
        self.spells
            .iter()
            .filter(move |spell| (spell.level == Some(0)) == cantrips)
    }

    /// Whether a spell with this name is among the new ones.
    #[must_use]
    pub fn has_spell(&self, name: &str) -> bool {
        self.spells
            .iter()
            .any(|spell| spell.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Adds a spell, or removes it when it is there.
    pub fn toggle_spell(&mut self, spell: NewSpellDto) {
        let name = spell.name.trim();
        if self.has_spell(name) {
            self.spells
                .retain(|other| !other.name.eq_ignore_ascii_case(name));
        } else if !name.is_empty() {
            self.spells.push(NewSpellDto {
                name: name.to_owned(),
                ..spell
            });
        }
    }
}

/// A spell from the reference as a class learns it. What goes into a spellbook
/// is not prepared yet.
#[must_use]
pub fn learned(spell: &SpellSummaryDto, learns: LearnsDto) -> NewSpellDto {
    NewSpellDto {
        name: spell.name.clone(),
        reference: Some(spell.id.clone()),
        level: Some(spell.data.level),
        prepared: is_ready(learns, spell.data.level == 0),
    }
}

/// A spell that nothing is known about.
#[must_use]
pub fn written(name: &str, learns: LearnsDto, cantrip: bool) -> NewSpellDto {
    NewSpellDto {
        name: name.trim().to_owned(),
        reference: None,
        level: cantrip.then_some(0),
        prepared: is_ready(learns, cantrip),
    }
}

/// A spell by its name: the entry when the reference has one, else as written.
#[must_use]
pub fn by_name(
    spells: &[SpellSummaryDto],
    name: &str,
    learns: LearnsDto,
    cantrip: bool,
) -> NewSpellDto {
    let entry = spells
        .iter()
        .find(|spell| spell.name.eq_ignore_ascii_case(name.trim()));
    entry.map_or_else(
        || written(name, learns, cantrip),
        |spell| learned(spell, learns),
    )
}

fn is_ready(learns: LearnsDto, cantrip: bool) -> bool {
    cantrip || learns != LearnsDto::Spellbook
}

/// Which spells of the reference to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpellFilter {
    /// Cantrips, or everything else.
    pub cantrips: bool,
    /// Also those that are not on the list of the class.
    pub every_class: bool,
    /// A part of the name.
    pub text: String,
}

/// Whether any spell of the reference names the class; a class from elsewhere
/// may have no list.
#[must_use]
pub fn has_list(spells: &[SpellSummaryDto], offer: &SpellOfferDto) -> bool {
    spells.iter().any(|spell| on_list(spell, offer))
}

/// Whether the class has the spell on its list, by itself or from the subclass.
#[must_use]
pub fn on_list(spell: &SpellSummaryDto, offer: &SpellOfferDto) -> bool {
    let same = |name: &String, other: &str| name.eq_ignore_ascii_case(other);
    let mut classes = spell.data.classes.iter();
    classes.any(|class| same(class, &offer.class))
        || offer.also.iter().any(|name| same(name, &spell.name))
}

/// The spells on the sheet that belong to a class.
///
/// They stand in the block named after it. A character with a `single` class
/// may have named the block otherwise.
#[must_use]
pub fn own_spells(blocks: &[SpellcastingBlock], class: &str, single: bool) -> Vec<SpellEntry> {
    blocks
        .iter()
        .filter(|block| single || ref_text(&block.source).trim().eq_ignore_ascii_case(class))
        .flat_map(|block| block.spells.iter().cloned())
        .collect()
}

/// The names, in small letters, of the spells that cannot be taken again. One
/// that is only noted down can still be prepared.
#[must_use]
pub fn hidden_spells(own: &[SpellEntry], offer: &SpellOfferDto) -> BTreeSet<String> {
    let taken = |spell: &&SpellEntry| {
        spell.prepared || spell.level == Some(0) || offer.learns != LearnsDto::Prepared
    };
    own.iter()
        .filter(taken)
        .map(|spell| &spell.name)
        .chain(&offer.always)
        .map(|name| name.trim().to_lowercase())
        .collect()
}

/// What an option asks for, such as `level 5, Pact of the Blade`.
#[must_use]
pub fn needs_text(option: &ChoiceOptionDto) -> String {
    let level = option.level.map(|level| format!("level {level}"));
    let parts: Vec<_> = level.into_iter().chain(option.needs.clone()).collect();
    parts.join(", ")
}

/// The spells that the class can take now, by level and name.
#[must_use]
pub fn spell_choices(
    spells: &[SpellSummaryDto],
    offer: &SpellOfferDto,
    sheet: &BTreeSet<String>,
    filter: &SpellFilter,
) -> Vec<(u8, Vec<SpellSummaryDto>)> {
    let every_class = filter.every_class || !has_list(spells, offer);
    let text = filter.text.trim().to_lowercase();
    let mut levels: BTreeMap<u8, Vec<SpellSummaryDto>> = BTreeMap::new();
    for spell in spells {
        let level = spell.data.level;
        let name = spell.name.to_lowercase();
        if (level == 0) == filter.cantrips
            && (level == 0 || level <= offer.highest_level)
            && (every_class || on_list(spell, offer))
            && name.contains(&text)
            && !sheet.contains(&name)
        {
            levels.entry(level).or_default().push(spell.clone());
        }
    }
    for group in levels.values_mut() {
        group.sort_by(|left, right| left.name.cmp(&right.name));
    }
    levels.into_iter().collect()
}

/// What a player wants to know before opening a spell, such as `ritual`.
#[must_use]
pub fn spell_tags(data: &SpellDataDto, classes: bool) -> String {
    let mut tags = Vec::new();
    if data.concentration {
        tags.push("concentration".to_owned());
    }
    if data.ritual {
        tags.push("ritual".to_owned());
    }
    if classes {
        tags.extend(data.classes.iter().cloned());
    }
    tags.join(", ")
}

/// What the spells of a class are called.
#[must_use]
pub fn pool_title(learns: LearnsDto) -> &'static str {
    match learns {
        LearnsDto::Known => "Known spells",
        LearnsDto::Spellbook => "Spells in the book",
        LearnsDto::Prepared => "Prepared spells",
    }
}

/// How far a choice is, such as `2 of 5`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// How many are chosen.
    pub have: usize,
    /// How many there are to choose.
    pub total: usize,
}

impl Progress {
    /// How many are still to choose.
    #[must_use]
    pub fn open(self) -> usize {
        self.total.saturating_sub(self.have)
    }

    /// Whether it is as many as there should be.
    #[must_use]
    pub fn done(self) -> bool {
        self.have == self.total
    }
}

impl From<SpellPoolDto> for Progress {
    fn from(pool: SpellPoolDto) -> Self {
        Self {
            have: pool.have,
            total: pool.total,
        }
    }
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} of {}", self.have, self.total)?;
        match self.have.saturating_sub(self.total) {
            0 => Ok(()),
            more => write!(f, ", {more} too many"),
        }
    }
}

/// What else there is to know about the spells from level 1 on.
#[must_use]
pub fn spell_notes(offer: &SpellOfferDto) -> Vec<String> {
    let mut notes = vec![format!("Up to level {}.", offer.highest_level)];
    if let (LearnsDto::Spellbook, Some(prepared)) = (offer.learns, offer.prepared) {
        notes.push(format!(
            "You can have {prepared} of them prepared; mark those on the sheet."
        ));
    }
    if offer.any_class > 0 {
        notes.push(format!(
            "{} of the new ones may come from any class.",
            offer.any_class
        ));
    }
    notes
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
    if gain.traits != 0 {
        text.push_str(&format!(" {} from traits", spaced(gain.traits)));
    }
    if gain.earlier_levels != 0 {
        text.push_str(&format!(
            " {} for the levels before, because Constitution changed",
            spaced(gain.earlier_levels)
        ));
    }
    if gain.gained > rolled + gain.constitution + gain.traits + gain.earlier_levels {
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
        MissingDto::Spells { count } => format!("{} to learn", some(*count, "spell")),
        MissingDto::Prepared { count } => format!("{} to prepare", some(*count, "spell")),
        MissingDto::Expertise { count } => format!("{} for expertise", some(*count, "skill")),
        MissingDto::Options { feature, count } => format!("{feature}: choose {count}"),
    }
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
                | KnownStat::PerTurn(_)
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
    use localtt_core::types::{Id, ResourceKind};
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
            traits: 0,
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

    fn entry(name: &str, level: u8, classes: &[&str]) -> SpellSummaryDto {
        SpellSummaryDto {
            id: RefId::parse(&format!("srd2014:spell/{}", name.to_lowercase()))
                .expect("a literal reference"),
            name: name.to_owned(),
            data: SpellDataDto {
                level,
                concentration: name == "Bless",
                school: "Evocation".to_owned(),
                ritual: name == "Alarm",
                classes: classes.iter().map(|class| (*class).to_owned()).collect(),
            },
        }
    }

    fn offer(class: &str) -> SpellOfferDto {
        SpellOfferDto {
            ability: Ability::Charisma,
            class: class.to_owned(),
            also: vec!["Shield".to_owned()],
            highest_level: 1,
            cantrips: SpellPoolDto::default(),
            spells: SpellPoolDto { have: 1, total: 3 },
            learns: LearnsDto::Prepared,
            prepared: Some(3),
            any_class: 0,
            always: Vec::new(),
            trade: false,
        }
    }

    fn pool(feature: &str, source: &str, total: usize, chosen: &[&str]) -> OptionPoolDto {
        OptionPoolDto {
            feature: feature.to_owned(),
            source: RefId::parse(source).expect("a literal reference"),
            total,
            chosen: chosen.iter().map(|name| (*name).to_owned()).collect(),
            open: Vec::new(),
        }
    }

    #[test]
    fn a_spell_is_added_once_and_taken_back() {
        let known = |name, level| learned(&entry(name, level, &[]), LearnsDto::Known);
        let mut draft = LevelUpDraft::default();
        draft.toggle_spell(known("Light", 0));
        draft.toggle_spell(known("Hex", 1));
        draft.toggle_spell(written(" ", LearnsDto::Known, false));
        draft.toggle_spell(written(" Frostbite ", LearnsDto::Known, true));
        let names = |cantrips| -> Vec<String> {
            let picked = draft.picked(cantrips);
            picked.map(|spell| spell.name.clone()).collect()
        };
        assert_eq!(names(true), ["Light", "Frostbite"]);
        assert_eq!(names(false), ["Hex"]);
        assert!(draft.has_spell("hex"));

        draft.toggle_spell(written("light", LearnsDto::Known, true));

        assert!(!draft.has_spell("Light"));
        assert_eq!(draft.spells.len(), 2);
    }

    #[test]
    fn only_a_spellbook_holds_spells_that_are_not_prepared() {
        let spell = entry("Sleep", 1, &["Wizard"]);
        let ready = |learns| learned(&spell, learns).prepared;

        assert!(ready(LearnsDto::Known) && ready(LearnsDto::Prepared));
        assert!(!ready(LearnsDto::Spellbook));
        assert!(!written("Snow", LearnsDto::Spellbook, false).prepared);
        assert!(written("Snow", LearnsDto::Spellbook, true).prepared);
        assert_eq!(written("Snow", LearnsDto::Known, false).level, None);
        let typed = |name| by_name(std::slice::from_ref(&spell), name, LearnsDto::Known, false);
        assert_eq!(typed(" sleep"), learned(&spell, LearnsDto::Known));
        assert_eq!(typed("Snow"), written("Snow", LearnsDto::Known, false));
    }

    #[test]
    fn the_spells_on_offer_fit_the_class_and_the_level() {
        let spells = [
            entry("Heroism", 1, &["Bard", "Paladin"]),
            entry("Bless", 1, &["Cleric", "Paladin"]),
            entry("Shield", 1, &["Wizard"]),
            entry("Sleep", 1, &["Wizard"]),
            entry("Aid", 2, &["Paladin"]),
            entry("Light", 0, &["Cleric"]),
        ];
        let sheet = BTreeSet::from(["heroism".to_owned()]);
        let names = |class: &str, filter: SpellFilter| -> Vec<(u8, Vec<String>)> {
            spell_choices(&spells, &offer(class), &sheet, &filter)
                .into_iter()
                .map(|(level, group)| (level, group.into_iter().map(|spell| spell.name).collect()))
                .collect()
        };
        let list = |level, names: &[&str]| {
            let names = names.iter().map(|name| (*name).to_owned()).collect();
            vec![(level, names)]
        };

        // Shield comes from the subclass, Heroism is on the sheet already.
        let own = names("Paladin", SpellFilter::default());
        assert_eq!(own, list(1, &["Bless", "Shield"]));
        let every = SpellFilter {
            every_class: true,
            text: " sl".to_owned(),
            ..SpellFilter::default()
        };
        assert_eq!(names("Paladin", every), list(1, &["Sleep"]));
        let cantrips = SpellFilter {
            cantrips: true,
            ..SpellFilter::default()
        };
        assert_eq!(names("Paladin", cantrips.clone()), []);
        assert_eq!(names("Cleric", cantrips), list(0, &["Light"]));
    }

    #[test]
    fn a_spell_on_the_sheet_is_not_offered_again() {
        let block = |source: &str, spells: Vec<SpellEntry>| SpellcastingBlock {
            id: Id::new(),
            source: RefOrText::Text(source.to_owned()),
            ability: Ability::Charisma,
            spells,
        };
        let spell = |name: &str, level, prepared| {
            SpellEntry::new(name)
                .with_level(level)
                .with_prepared(prepared)
        };
        let blocks = [
            block(
                "paladin ",
                vec![spell("Bless", 1, true), spell("Aid", 2, false)],
            ),
            block("Wizard", vec![spell("Light", 0, false)]),
        ];
        let mut offer = offer("Paladin");
        offer.always = vec!["Sanctuary".to_owned()];

        let own = own_spells(&blocks, "Paladin", false);
        assert_eq!(own.len(), 2);
        assert_eq!(own_spells(&blocks, "Paladin", true).len(), 3);
        // Aid is noted down and can still be prepared.
        let hidden: Vec<_> = hidden_spells(&own, &offer).into_iter().collect();
        assert_eq!(hidden, ["bless", "sanctuary"]);
        offer.learns = LearnsDto::Known;
        assert_eq!(hidden_spells(&own, &offer).len(), 3);
    }

    #[test]
    fn an_option_says_what_it_asks_for() {
        let option = |level, needs: Option<&str>| {
            needs_text(&ChoiceOptionDto {
                name: "Thirsting Blade".to_owned(),
                level,
                needs: needs.map(str::to_owned),
            })
        };

        assert_eq!(option(None, None), "");
        assert_eq!(
            option(Some(5), Some("Pact of the Blade")),
            "level 5, Pact of the Blade"
        );
    }

    #[test]
    fn a_class_without_a_list_sees_every_spell() {
        let spells = [entry("Bless", 1, &["Cleric"])];
        let mut unknown = offer("Witch");
        unknown.also.clear();

        assert!(!has_list(&spells, &unknown));
        let all = spell_choices(&spells, &unknown, &BTreeSet::new(), &SpellFilter::default());

        assert_eq!(all.len(), 1);
    }

    #[test]
    fn a_single_option_is_replaced_and_several_add_up() {
        let mut draft = LevelUpDraft::default();
        let mut style = pool("Fighting Style", "srd2014:class/fighter", 1, &[]);
        style.open = vec![ChoiceOptionDto {
            name: "Defense".to_owned(),
            level: None,
            needs: None,
        }];
        let sights = pool("Invocations", "srd2014:class/warlock", 3, &["Leap"]);

        for name in ["Archery", "defense"] {
            draft.toggle_option(&style, name);
        }
        for name in ["Sight", " Mask ", "sight", " "] {
            draft.toggle_option(&sights, name);
        }

        let of = |feature| draft.options_of(feature).collect::<Vec<_>>();
        assert_eq!(of("Fighting Style"), ["Defense"]);
        assert_eq!(of("Invocations"), ["Mask"]);
        draft.toggle_option(&style, "defense");
        assert_eq!(draft.options_of("Fighting Style").count(), 0);
    }

    #[test]
    fn another_class_or_subclass_drops_what_belonged_to_it() {
        let mut draft = LevelUpDraft::level_in(None);
        draft.class.text = "Sorcerer".to_owned();
        draft.hit_die = Some(6);
        let magic = pool("Metamagic", "srd2014:class/sorcerer", 2, &[]);
        let dragon = pool("Dragon Ancestor", "srd2014:subclass/draconic", 1, &[]);
        draft.toggle_option(&magic, "Subtle Spell");
        draft.toggle_option(&dragon, "Red");
        assert_eq!(
            draft.choices().map(|choices| choices.options.len()),
            Some(2)
        );

        draft.subclass_changed();
        assert_eq!(draft.options_of("Dragon Ancestor").count(), 0);
        assert_eq!(draft.options_of("Metamagic").count(), 1);

        draft.class_changed();
        assert_eq!(
            (draft.class.text.as_str(), draft.hit_die),
            ("Sorcerer", Some(6))
        );
        assert!(draft.options.is_empty());
    }

    #[test]
    fn expertise_leaves_with_its_skill() {
        let mut draft = LevelUpDraft::default();
        draft.toggle_skill(Skill::Stealth);
        draft.toggle_expertise(Skill::Stealth);
        draft.toggle_expertise(Skill::Arcana);
        assert_eq!(draft.expertise.len(), 2);

        draft.toggle_expertise(Skill::Arcana);
        draft.toggle_skill(Skill::Stealth);

        assert!(draft.skills.is_empty() && draft.expertise.is_empty());
    }

    #[test]
    fn a_feat_takes_the_place_of_the_points() {
        let mut draft = LevelUpDraft::default();
        draft.move_point(Ability::Wisdom, true);

        draft.take_feat(true);
        assert_eq!(draft.points_on(Ability::Wisdom), 0);
        assert!(draft.can_raise(Ability::Wisdom, 10));
        draft.move_point(Ability::Wisdom, true);
        assert!(!draft.can_raise(Ability::Wisdom, 10), "a feat brings one");
        draft.feat.text = "Observant".to_owned();

        draft.take_feat(false);
        assert_eq!((draft.feat.text.as_str(), draft.points.len()), ("", 0));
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
        assert_eq!(
            text(|gain| {
                gain.traits = 1;
                gain.gained = 9;
            }),
            "6 (the average of a d10) + 2 Constitution + 1 from traits"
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
            (MissingDto::Spells { count: 2 }, "2 spells to learn"),
            (MissingDto::Prepared { count: 1 }, "1 spell to prepare"),
            (MissingDto::Expertise { count: 2 }, "2 skills for expertise"),
            (
                MissingDto::Options {
                    feature: "Metamagic".to_owned(),
                    count: 2,
                },
                "Metamagic: choose 2",
            ),
        ] {
            assert_eq!(missing_text(&missing), text);
        }
        let by_hand = missing_text(&MissingDto::SubclassFeature { name });
        assert!(by_hand.starts_with("Martial Archetype: nothing is known"));
    }

    #[test]
    fn spells_are_counted_in_words() {
        let text = |have, total| Progress::from(SpellPoolDto { have, total }).to_string();
        let progress = |have| Progress { have, total: 2 };
        assert_eq!([0, 2, 3].map(|have| progress(have).open()), [2, 0, 0]);
        assert_eq!(
            [0, 2, 3].map(|have| progress(have).done()),
            [false, true, false]
        );
        assert_eq!(text(1, 3), "1 of 3");
        assert_eq!(text(3, 3), "3 of 3");
        assert_eq!(text(5, 3), "5 of 3, 2 too many");

        let mut book = offer("Wizard");
        assert_eq!(spell_notes(&book), ["Up to level 1."]);
        book.learns = LearnsDto::Spellbook;
        book.any_class = 2;
        assert_eq!(
            spell_notes(&book)[1..],
            [
                "You can have 3 of them prepared; mark those on the sheet.",
                "2 of the new ones may come from any class.",
            ]
        );
        assert_eq!(pool_title(LearnsDto::Prepared), "Prepared spells");
        assert_eq!(pool_title(LearnsDto::Spellbook), "Spells in the book");
        assert_eq!(pool_title(LearnsDto::Known), "Known spells");

        let bless = entry("Bless", 1, &["Cleric", "Paladin"]).data;
        assert_eq!(spell_tags(&bless, false), "concentration");
        assert_eq!(spell_tags(&bless, true), "concentration, Cleric, Paladin");
        assert_eq!(spell_tags(&entry("Alarm", 1, &[]).data, false), "ritual");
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
