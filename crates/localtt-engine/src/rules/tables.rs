//! Static tables: proficiency bonus, the 2014 multiclass and Pact Magic slot
//! tables, what class data grants and the skill-to-ability map (see `docs/engine.md` section 3).

use std::collections::BTreeMap;

use localtt_core::types::{
    Ability,
    CasterProgression,
    ChallengeRating,
    ClassLevel,
    Formula,
    Profile,
    RefId,
    RefOrText,
    ResourceKind,
    Skill,
    StatblockEntity,
};

use super::PactSlots;
use crate::{
    content::{ClassData, ContentData, ContentEntry, ContentKind, SubclassData},
    error::{Warning, WarningCode},
};

/// The eighteen skills in canonical order.
pub(crate) const SKILLS: [Skill; 18] = [
    Skill::Acrobatics,
    Skill::AnimalHandling,
    Skill::Arcana,
    Skill::Athletics,
    Skill::Deception,
    Skill::History,
    Skill::Insight,
    Skill::Intimidation,
    Skill::Investigation,
    Skill::Medicine,
    Skill::Nature,
    Skill::Perception,
    Skill::Performance,
    Skill::Persuasion,
    Skill::Religion,
    Skill::SleightOfHand,
    Skill::Stealth,
    Skill::Survival,
];

/// The ability a skill is based on (see `docs/engine.md` section 3).
pub(super) fn skill_ability(skill: Skill) -> Ability {
    match skill {
        Skill::Acrobatics | Skill::SleightOfHand | Skill::Stealth => Ability::Dexterity,
        Skill::AnimalHandling
        | Skill::Insight
        | Skill::Medicine
        | Skill::Perception
        | Skill::Survival => Ability::Wisdom,
        Skill::Arcana | Skill::History | Skill::Investigation | Skill::Nature | Skill::Religion => {
            Ability::Intelligence
        }
        Skill::Athletics => Ability::Strength,
        Skill::Deception | Skill::Intimidation | Skill::Performance | Skill::Persuasion => {
            Ability::Charisma
        }
    }
}

/// Class name snapshots with their levels, in document order.
pub(super) fn class_snapshots(entity: &StatblockEntity) -> Vec<(String, i32)> {
    entity
        .body
        .levels
        .iter()
        .map(|level| (class_name(&level.class), level.level))
        .collect()
}

/// Total character level: the saturating sum of class levels.
pub(super) fn total_level(classes: &[(String, i32)]) -> i32 {
    classes
        .iter()
        .fold(0, |total, &(_, level)| total.saturating_add(level))
}

/// The entity's proficiency bonus (see `docs/engine.md` section 3): characters by total
/// level, creatures by challenge rating, and 2 when the sheet has neither.
pub(super) fn proficiency_bonus(profile: Profile, cr: Option<ChallengeRating>, level: i32) -> i32 {
    match profile {
        Profile::Character => level_bonus(level),
        Profile::Creature => cr.map_or(2, |cr| cr_bonus(cr.as_eighths())),
    }
}

/// What the entity's classes grant.
pub(super) struct ClassTables {
    /// Regular spell slots by spell level, 1 to 9.
    pub(super) spell: BTreeMap<u8, i32>,
    /// Pact Magic, when the entity has levels in a pact class.
    pub(super) pact: Option<PactSlots>,
    /// Hit-dice pools by die sides.
    pub(super) hit_dice: BTreeMap<u8, i32>,
    /// Warnings for class lines without class data.
    pub(super) warnings: Vec<Warning>,
}

/// Applies the class data in `content` to the entity's class lines (see
/// `docs/engine.md` section 3).
///
/// A hit die or progression set by hand on the line wins over the class. A line
/// with neither a class nor a hit die warns (element-less) and contributes no
/// hit dice; its levels still count toward the total level and the proficiency
/// bonus.
pub(super) fn class_tables(
    entity: &StatblockEntity,
    content: &BTreeMap<RefId, ContentEntry>,
) -> ClassTables {
    let mut casters = CasterLevels::default();
    let mut hit_dice: BTreeMap<u8, i32> = BTreeMap::new();
    let mut warnings = Vec::new();
    for line in &entity.body.levels {
        let found = class_data(&line.class, content);
        // A typed class with a hit die set by hand is complete; a lost link
        // still deserves its warning.
        if let Err((code, message)) = &found
            && (line.hit_die.is_none() || *code != WarningCode::UnmodeledClass)
        {
            warnings.push(Warning {
                code: *code,
                message: message.clone(),
                entity: Some(entity.id),
                element: None,
            });
        }
        let found = found.ok();
        if let Some(sides) = line.hit_die.or(found.map(|(_, class)| class.hit_die)) {
            let dice = hit_dice.entry(sides).or_insert(0);
            *dice = dice.saturating_add(line.level);
        }
        let from_class = found
            .and_then(|(_, class)| class.spellcasting.as_ref())
            .map(|spellcasting| spellcasting.progression);
        if let Some(progression) = line.caster.or(from_class) {
            let class = found.map_or_else(
                || class_name(&line.class).trim().to_lowercase(),
                |(id, _)| id.to_string(),
            );
            casters.add(class, progression, line.level);
        }
    }
    ClassTables {
        spell: spell_slots(casters.combined()),
        pact: pact_slots(casters.pact),
        hit_dice,
        warnings,
    }
}

/// The class data a class line stands for: a reference by id, a typed name by
/// the entry's name, ignoring case. Otherwise the warning to raise.
pub(super) fn class_data<'a>(
    class: &RefOrText,
    content: &'a BTreeMap<RefId, ContentEntry>,
) -> Result<(&'a RefId, &'a ClassData), (WarningCode, String)> {
    let found = match class {
        RefOrText::Ref(reference) => {
            let found = content.get_key_value(&reference.id);
            if found.is_none() {
                return Err((
                    WarningCode::UnresolvedReference,
                    format!("`{}` does not resolve to a class", reference.name),
                ));
            }
            found
        }
        RefOrText::Text(name) => content.iter().find(|(_, entry)| {
            entry.kind == ContentKind::Class && entry.name.eq_ignore_ascii_case(name.trim())
        }),
    };
    if let Some((id, entry)) = found
        && let ContentData::Class(data) = &entry.data
    {
        return Ok((id, data));
    }
    Err((
        WarningCode::UnmodeledClass,
        format!(
            "`{}` is not a known class: set its hit die and slots by hand",
            class_name(class)
        ),
    ))
}

/// The subclass data a class line stands for, found as [`class_data`] finds the
/// class. A subclass without data is common and no reason to warn.
pub(super) fn subclass_data<'a>(
    line: &ClassLevel,
    content: &'a BTreeMap<RefId, ContentEntry>,
) -> Option<(&'a RefId, &'a SubclassData)> {
    let (id, entry) = match line.subclass.as_ref()? {
        RefOrText::Ref(link) => content.get_key_value(&link.id)?,
        RefOrText::Text(name) => content.iter().find(|(_, entry)| {
            entry.kind == ContentKind::Subclass && entry.name.eq_ignore_ascii_case(name.trim())
        })?,
    };
    match &entry.data {
        ContentData::Subclass(data) => Some((id, data)),
        _ => None,
    }
}

/// The classes and subclasses among the entries of a sheet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClassLookup<'a> {
    content: &'a BTreeMap<RefId, ContentEntry>,
}

impl<'a> ClassLookup<'a> {
    pub(crate) fn new(content: &'a BTreeMap<RefId, ContentEntry>) -> Self {
        Self { content }
    }

    /// The data of a class; `None` when nothing describes it.
    pub(crate) fn class(self, class: &RefOrText) -> Option<&'a ClassData> {
        class_data(class, self.content).ok().map(|(_, data)| data)
    }

    /// The name of a class in the reference; `None` when nothing describes it.
    pub(crate) fn name(self, class: &RefOrText) -> Option<&'a str> {
        let (id, _) = class_data(class, self.content).ok()?;
        self.content.get(id).map(|entry| entry.name.as_str())
    }

    /// The data of the subclass on `line`; `None` when nothing describes it.
    pub(crate) fn subclass(self, line: &ClassLevel) -> Option<&'a SubclassData> {
        subclass_data(line, self.content).map(|(_, data)| data)
    }
}

/// The highest level of the spells a class can learn or prepare at `level`; 0
/// before it has any.
pub(super) fn highest_spell_level(progression: CasterProgression, level: i32) -> u8 {
    if progression == CasterProgression::Pact {
        return pact_slots(level).map_or(0, |pact| pact.level);
    }
    let mut own = CasterLevels::default();
    own.add(String::new(), progression, level);
    let slots = spell_slots(own.combined());
    slots.keys().last().copied().unwrap_or(0)
}

/// Levels in classes that grant spell slots.
#[derive(Default)]
struct CasterLevels {
    /// Levels per class and progression on the shared slot table.
    shared: BTreeMap<(String, CasterProgression), i32>,
    /// Levels in pact classes.
    pact: i32,
}

impl CasterLevels {
    /// Counts one class line.
    fn add(&mut self, class: String, progression: CasterProgression, level: i32) {
        if progression == CasterProgression::Pact {
            self.pact = self.pact.saturating_add(level);
            return;
        }
        let levels = self.shared.entry((class, progression)).or_insert(0);
        *levels = levels.saturating_add(level);
    }

    /// The row of the multiclass table the levels reach.
    ///
    /// One spellcasting class uses its own table, which rounds up. Several
    /// share the multiclass rule, which adds up the levels of one progression
    /// and rounds down. A class too low to cast yet does not count.
    fn combined(&self) -> i32 {
        let casting: Vec<_> = self
            .shared
            .iter()
            .map(|((_, progression), level)| (*progression, *level))
            .filter(|&(progression, level)| level >= divisor(progression))
            .collect();
        if let [(progression, level)] = casting[..] {
            let divisor = divisor(progression);
            return level / divisor + i32::from(level % divisor != 0);
        }
        [
            CasterProgression::Full,
            CasterProgression::Half,
            CasterProgression::Third,
        ]
        .into_iter()
        .map(|wanted| {
            let levels = casting
                .iter()
                .filter(|(progression, _)| *progression == wanted)
                .fold(0_i32, |sum, (_, level)| sum.saturating_add(*level));
            levels / divisor(wanted)
        })
        .fold(0, i32::saturating_add)
    }
}

/// How many class levels make one caster level, which is also the first class
/// level with slots.
fn divisor(progression: CasterProgression) -> i32 {
    match progression {
        CasterProgression::Full | CasterProgression::Pact => 1,
        CasterProgression::Half => 2,
        CasterProgression::Third => 3,
    }
}

impl ClassTables {
    /// How many of `kind` the classes grant; `None` when they grant none.
    fn capacity(&self, kind: ResourceKind) -> Option<i32> {
        capacity(&self.spell, self.pact, &self.hit_dice, kind)
    }
}

/// How many of `kind` there are in these class totals; `None` for none.
pub(super) fn capacity(
    spell: &BTreeMap<u8, i32>,
    pact: Option<PactSlots>,
    hit_dice: &BTreeMap<u8, i32>,
    kind: ResourceKind,
) -> Option<i32> {
    match kind {
        ResourceKind::SpellSlot { level } => spell.get(&u8::try_from(level).ok()?).copied(),
        ResourceKind::PactSlot => pact.map(|pact| pact.count),
        ResourceKind::HitDie { sides } => hit_dice.get(&u8::try_from(sides).ok()?).copied(),
        ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => None,
    }
}

/// Moves slot and hit-die trackers along when the class lines change.
///
/// Only a tracker whose maximum equals what `before` granted follows, so a
/// maximum set by hand stays. What was spent stays spent.
///
/// `content_before` and `content_after` hold the class entries of each version.
pub(crate) fn follow_class_lines(
    before: &StatblockEntity,
    content_before: &BTreeMap<RefId, ContentEntry>,
    after: &mut StatblockEntity,
    content_after: &BTreeMap<RefId, ContentEntry>,
) {
    let old = class_tables(before, content_before);
    let new = class_tables(after, content_after);
    for resource in &mut after.body.resources {
        let Formula::Const(max) = resource.max else {
            continue;
        };
        if old.capacity(resource.kind) != Some(max) {
            continue;
        }
        if let Some(granted) = new.capacity(resource.kind) {
            let spent = max.saturating_sub(resource.current);
            resource.max = Formula::Const(granted);
            resource.current = granted.saturating_sub(spent).max(0);
        }
    }
}

/// The 2014 multiclass spellcaster table: slots per spell level (1st to 9th)
/// for combined full-caster levels 1 to 20.
const MULTICLASS_SLOTS: [[i32; 9]; 20] = [
    [2, 0, 0, 0, 0, 0, 0, 0, 0],
    [3, 0, 0, 0, 0, 0, 0, 0, 0],
    [4, 2, 0, 0, 0, 0, 0, 0, 0],
    [4, 3, 0, 0, 0, 0, 0, 0, 0],
    [4, 3, 2, 0, 0, 0, 0, 0, 0],
    [4, 3, 3, 0, 0, 0, 0, 0, 0],
    [4, 3, 3, 1, 0, 0, 0, 0, 0],
    [4, 3, 3, 2, 0, 0, 0, 0, 0],
    [4, 3, 3, 3, 1, 0, 0, 0, 0],
    [4, 3, 3, 3, 2, 0, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 0, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 0, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 0],
    [4, 3, 3, 3, 2, 1, 1, 1, 1],
    [4, 3, 3, 3, 3, 1, 1, 1, 1],
    [4, 3, 3, 3, 3, 2, 1, 1, 1],
    [4, 3, 3, 3, 3, 2, 2, 1, 1],
];

/// The Pact Magic table: `(slot level, slot count)` by warlock level 1 to 20.
const PACT_SLOTS: [(u8, i32); 20] = [
    (1, 1),
    (1, 2),
    (2, 2),
    (2, 2),
    (3, 2),
    (3, 2),
    (4, 2),
    (4, 2),
    (5, 2),
    (5, 2),
    (5, 3),
    (5, 3),
    (5, 3),
    (5, 3),
    (5, 3),
    (5, 3),
    (5, 4),
    (5, 4),
    (5, 4),
    (5, 4),
];

/// The multiclass table row for a combined full-caster level, clamped to
/// 1..=20; no full-caster levels means no slots.
fn spell_slots(level: i32) -> BTreeMap<u8, i32> {
    if level <= 0 {
        return BTreeMap::new();
    }
    MULTICLASS_SLOTS[(level.clamp(1, 20) - 1) as usize]
        .iter()
        .enumerate()
        .filter_map(|(index, count)| (*count > 0).then_some(((index + 1) as u8, *count)))
        .collect()
}

/// The Pact Magic row for a warlock level, clamped to 1..=20; no warlock
/// levels means no Pact Magic.
fn pact_slots(level: i32) -> Option<PactSlots> {
    if level <= 0 {
        return None;
    }
    let (level, count) = PACT_SLOTS[(level.clamp(1, 20) - 1) as usize];
    Some(PactSlots { level, count })
}

/// The class name snapshot: the reference's display name or the inline text.
pub(crate) fn class_name(class: &RefOrText) -> String {
    match class {
        RefOrText::Ref(reference) => reference.name.clone(),
        RefOrText::Text(text) => text.clone(),
    }
}

/// The 2014 character table, clamped to levels 1..=20.
fn level_bonus(level: i32) -> i32 {
    2 + (level.clamp(1, 20) - 1) / 4
}

/// The 2014 monster table by whole challenge rating (fractions under 1 share
/// the CR 0 band). `eighths` is a valid rating in eighths.
fn cr_bonus(eighths: i32) -> i32 {
    2 + (eighths / 8 - 1).max(0) / 4
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{Abilities, ContentRef, EntityId, EntityKind, PlayerId},
    };

    use super::*;
    use crate::content::test_classes;

    #[test]
    fn character_proficiency_follows_the_2014_bands() {
        for (level, expected) in [
            (0, 2),
            (1, 2),
            (4, 2),
            (5, 3),
            (8, 3),
            (9, 4),
            (13, 5),
            (17, 6),
            (20, 6),
            (21, 6),
        ] {
            assert_eq!(
                proficiency_bonus(Profile::Character, None, level),
                expected,
                "level {level}"
            );
        }
    }

    #[test]
    fn creature_proficiency_follows_the_challenge_rating() {
        for (eighths, expected) in [(0, 2), (1, 2), (4, 2), (32, 2), (40, 3), (240, 9)] {
            let cr = ChallengeRating::from_eighths(eighths).expect("a valid rating");
            assert_eq!(
                proficiency_bonus(Profile::Creature, Some(cr), 0),
                expected,
                "CR in eighths {eighths}"
            );
        }
        assert_eq!(proficiency_bonus(Profile::Creature, None, 5), 2);
    }

    #[test]
    fn the_multiclass_table_clamps_beyond_level_twenty() {
        assert_eq!(spell_slots(0), BTreeMap::new());
        assert_eq!(
            spell_slots(5),
            BTreeMap::from([(1, 4), (2, 3), (3, 2)]),
            "the golden multiclass row"
        );
        assert_eq!(spell_slots(1), BTreeMap::from([(1, 2)]));
        assert_eq!(
            spell_slots(20),
            BTreeMap::from([
                (1, 4),
                (2, 3),
                (3, 3),
                (4, 3),
                (5, 3),
                (6, 2),
                (7, 2),
                (8, 1),
                (9, 1)
            ])
        );
        assert_eq!(spell_slots(40), spell_slots(20));
    }

    #[test]
    fn the_pact_table_clamps_beyond_level_twenty() {
        assert_eq!(pact_slots(0), None);
        assert_eq!(pact_slots(2), Some(PactSlots { level: 1, count: 2 }));
        assert_eq!(pact_slots(11), Some(PactSlots { level: 5, count: 3 }));
        assert_eq!(pact_slots(40), pact_slots(20));
    }

    /// A character with the given class lines.
    fn character(lines: &[(&str, i32)]) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(10, 10);
        for (name, level) in lines {
            builder.class_level(RefOrText::Text((*name).to_owned()), *level, None);
        }
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
            .expect("a valid character")
    }

    /// The class tables of a character over the test classes.
    fn tables(lines: &[(&str, i32)]) -> ClassTables {
        class_tables(&character(lines), &test_classes::entries())
    }

    #[test]
    fn class_tables_sum_hit_dice_and_match_names_case_insensitively() {
        let tables = tables(&[
            ("wizard", 3),
            ("Wizard ", 2),
            ("Fighter", 3),
            ("Warlock", 2),
        ]);

        assert!(tables.warnings.is_empty());
        assert_eq!(tables.hit_dice, BTreeMap::from([(6, 5), (8, 2), (10, 3)]));
        assert_eq!(
            tables.spell,
            BTreeMap::from([(1, 4), (2, 3), (3, 2)]),
            "only the wizard levels are full-caster levels"
        );
        assert_eq!(tables.pact, Some(PactSlots { level: 1, count: 2 }));
    }

    #[test]
    fn a_single_half_or_third_caster_rounds_up() {
        for (class, level, caster_level) in [
            ("Paladin", 1, 0),
            ("Paladin", 2, 1),
            ("Paladin", 5, 3),
            ("Paladin", 20, 10),
            ("Trickster", 2, 0),
            ("Trickster", 3, 1),
            ("Trickster", 7, 3),
            ("Trickster", 20, 7),
        ] {
            assert_eq!(
                tables(&[(class, level)]).spell,
                spell_slots(caster_level),
                "{class} {level}"
            );
        }
    }

    #[test]
    fn several_casters_round_down_and_skip_classes_that_cannot_cast_yet() {
        for (lines, caster_level) in [
            (&[("Wizard", 3), ("Cleric", 2)][..], 5),
            (&[("Wizard", 3), ("Paladin", 5)], 5),
            (&[("Paladin", 3), ("Ranger", 3)], 3),
            (&[("Wizard", 1), ("Trickster", 5)], 2),
            (&[("Paladin", 5), ("Trickster", 2)], 3),
            (&[("Paladin", 5), ("Fighter", 4)], 3),
            (&[("Paladin", 5), ("Warlock", 2)], 3),
        ] {
            assert_eq!(tables(lines).spell, spell_slots(caster_level), "{lines:?}");
        }
    }

    #[test]
    fn classes_without_data_warn_and_contribute_nothing() {
        let tables = tables(&[("Gunslinger", 3), ("Fighter", 1)]);

        assert_eq!(tables.hit_dice, BTreeMap::from([(10, 1)]));
        assert_eq!(tables.spell, BTreeMap::new());
        assert_eq!(tables.pact, None);
        assert_eq!(tables.warnings.len(), 1);
        assert_eq!(tables.warnings[0].code, WarningCode::UnmodeledClass);
    }

    #[test]
    fn a_class_reference_resolves_by_id_and_never_by_name() {
        let entries = test_classes::entries();
        let mut hero = character(&[("Fighter", 3)]);
        let linked = |raw: &str| {
            RefOrText::Ref(ContentRef {
                id: RefId::parse(raw).expect("a literal reference"),
                name: "Fighter".to_owned(),
            })
        };

        hero.body.levels[0].class = linked("test:class/paladin");
        let found = class_tables(&hero, &entries);
        assert_eq!(found.hit_dice, BTreeMap::from([(10, 3)]));
        assert_eq!(found.spell, spell_slots(2), "the id decides, not the name");

        hero.body.levels[0].class = linked("pack.lost:class/fighter");
        let lost = class_tables(&hero, &entries);
        assert!(lost.hit_dice.is_empty());
        assert_eq!(lost.warnings[0].code, WarningCode::UnresolvedReference);
    }

    #[test]
    fn a_line_set_by_hand_needs_no_class_and_wins_over_one() {
        let entries = test_classes::entries();
        let mut hero = character(&[("Gunslinger", 5)]);
        hero.body.levels[0].hit_die = Some(12);
        hero.body.levels[0].caster = Some(CasterProgression::Half);
        let homebrew = class_tables(&hero, &entries);
        assert!(homebrew.warnings.is_empty());
        assert_eq!(homebrew.hit_dice, BTreeMap::from([(12, 5)]));
        assert_eq!(homebrew.spell, spell_slots(3));

        // An Eldritch Knight: the fighter's hit die, and a third of the slots.
        let mut hero = character(&[("Fighter", 7)]);
        hero.body.levels[0].caster = Some(CasterProgression::Third);
        let knight = class_tables(&hero, &entries);
        assert_eq!(knight.hit_dice, BTreeMap::from([(10, 7)]));
        assert_eq!(knight.spell, spell_slots(3));
    }

    #[test]
    fn a_lost_link_warns_even_with_a_hit_die_set_by_hand() {
        let mut hero = character(&[("Fighter", 2)]);
        hero.body.levels[0].hit_die = Some(8);
        hero.body.levels[0].class = RefOrText::Ref(ContentRef {
            id: RefId::parse("pack.lost:class/fighter").expect("a literal reference"),
            name: "Fighter".to_owned(),
        });

        let tables = class_tables(&hero, &test_classes::entries());

        assert_eq!(tables.hit_dice, BTreeMap::from([(8, 2)]));
        assert_eq!(tables.warnings[0].code, WarningCode::UnresolvedReference);
    }
}
