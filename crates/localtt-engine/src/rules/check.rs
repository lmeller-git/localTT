//! Comparing a character sheet with the rules.
//!
//! A sheet may break a rule on purpose: a feat, an item or the DM allows it.
//! So a [`Finding`] states a difference and never that something is wrong.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    AttackEntryId,
    CasterProgression,
    Formula,
    KnownStat,
    OverrideValue,
    Profile,
    ResourceKind,
    SpellEntry,
    StatKey,
    StatblockEntity,
    WeaponProperties,
};

use super::{
    DerivedSheet,
    RulesContext,
    derive,
    tables::{self, class_data},
    weapon_proficiency,
    weapons,
};
use crate::content::{ClassData, ClassSpellcasting};

/// Every background gives two skills.
const BACKGROUND_SKILLS: usize = 2;

/// How many more skills species and feats commonly add.
const EXTRA_SKILLS: usize = 2;

/// How many cantrips species and feats commonly add.
const EXTRA_CANTRIPS: usize = 2;

/// A subclass can prepare this many more spells per spell level, up to
/// [`SUBCLASS_SPELL_LEVELS`].
const SUBCLASS_SPELLS: usize = 2;

/// The highest spell level with spells from a subclass.
const SUBCLASS_SPELL_LEVELS: usize = 5;

/// No class goes beyond this level.
const MAX_LEVEL: i32 = 20;

/// From this level on, class features give more saves than the class starts
/// with.
const MANY_SAVES_LEVEL: i32 = 14;

/// The highest bonus of a magic weapon.
const MAGIC_BONUS: i32 = 3;

/// Numbers someone wrote down, to compare with the calculated ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WrittenNumbers {
    /// Written values by stat.
    pub stats: BTreeMap<StatKey, i32>,
    /// Written maximums of slots and hit dice.
    pub trackers: Vec<(ResourceKind, i32)>,
}

/// What a check found, and what it could not look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetCheck {
    /// The differences.
    pub findings: Vec<Finding>,
    /// Classes without data. What depends on them was not checked.
    pub unknown_classes: Vec<String>,
}

/// One difference between a sheet and the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// A written value is not the calculated one.
    Value {
        /// The stat.
        stat: StatKey,
        /// What is written.
        written: i32,
        /// What the rules give.
        calculated: i32,
    },
    /// A tracker of slots or hit dice has another maximum than the classes
    /// give.
    Tracker {
        /// Which slots or dice.
        kind: ResourceKind,
        /// What is written.
        written: i32,
        /// What the classes give.
        calculated: i32,
    },
    /// The hit point maximum cannot be rolled with these classes.
    HitPoints {
        /// The maximum on the sheet.
        written: i32,
        /// The lowest possible roll.
        lowest: i32,
        /// The highest possible roll.
        highest: i32,
    },
    /// An attack line hits worse than the weapon does, or better than magic
    /// explains.
    Attack {
        /// The attack line.
        id: AttackEntryId,
        /// Its name.
        name: String,
        /// The bonus on the line.
        written: i32,
        /// The bonus with proficiency and no magic.
        calculated: i32,
    },
    /// The class gives proficiency in these saves, and the sheet lacks it.
    MissingSaves(Vec<Ability>),
    /// Proficiency in saves that no class on the sheet starts with.
    ExtraSaves(Vec<Ability>),
    /// More or fewer skills than class and background give.
    Skills(Count),
    /// More or fewer cantrips than the classes know.
    Cantrips(Count),
    /// More spells than the classes know or prepare, or fewer than they know.
    Spells(Count),
    /// A spell of a level that no slot reaches.
    SpellLevel {
        /// The spell.
        name: String,
        /// Its level.
        level: u8,
        /// The highest level there is a slot for.
        highest: u8,
    },
}

/// How many there are, and how many the rules give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// How many are on the sheet.
    pub written: usize,
    /// The fewest the rules give.
    pub lowest: usize,
    /// The most the rules usually give.
    pub highest: usize,
}

impl Count {
    fn outside(self) -> bool {
        !(self.lowest..=self.highest).contains(&self.written)
    }
}

/// One class line with its data.
struct Line<'a> {
    level: i32,
    hit_die: i32,
    data: &'a ClassData,
}

impl Line<'_> {
    /// The entry for this level in a list that starts with level 1.
    fn at(&self, counts: &[u8]) -> usize {
        let index = usize::try_from(self.level.saturating_sub(1)).unwrap_or_default();
        counts
            .get(index)
            .or(counts.last())
            .copied()
            .unwrap_or(0)
            .into()
    }
}

/// Compares a character with the rules. A creature has nothing to compare.
///
/// `written` are numbers to compare with the calculated ones. `weapons` holds
/// the weapon each attack line is named after, where one is known.
///
/// Damage is not compared, because fighting styles and feats change it. A stat
/// that is overridden was changed on purpose and is only compared when it is in
/// `written`.
#[must_use]
#[inline]
pub fn check(
    entity: &StatblockEntity,
    written: &WrittenNumbers,
    weapons: &BTreeMap<AttackEntryId, WeaponProperties>,
    ctx: &RulesContext<'_>,
) -> SheetCheck {
    if entity.body.profile != Profile::Character {
        return SheetCheck::default();
    }
    let sheet = derive(entity, ctx);
    let mut unknown_classes = Vec::new();
    let mut lines = Vec::with_capacity(entity.body.levels.len());
    for line in &entity.body.levels {
        match class_data(&line.class, ctx.content) {
            Ok((_, data)) => lines.push(Line {
                level: line.level.clamp(0, MAX_LEVEL),
                hit_die: line.hit_die.unwrap_or(data.hit_die).into(),
                data,
            }),
            Err(_) => unknown_classes.push(tables::class_name(&line.class)),
        }
    }

    let mut findings = values(written, &sheet);
    findings.extend(attacks(entity, weapons, &sheet));
    // One class without data leaves every total open.
    if unknown_classes.is_empty() && !lines.is_empty() {
        findings.extend(trackers(entity, written, &sheet));
        findings.extend(hit_points(entity.body.hp.max, &lines, &sheet));
        findings.extend(saves(entity, &lines));
        findings.extend(skills(entity, &lines));
        findings.extend(spells(entity, &lines, &sheet));
    }
    SheetCheck {
        findings,
        unknown_classes,
    }
}

fn values(written: &WrittenNumbers, sheet: &DerivedSheet) -> Vec<Finding> {
    written
        .stats
        .iter()
        .filter_map(|(stat, &written)| {
            let calculated = sheet.values.get(stat)?.computed?;
            (calculated != written).then(|| Finding::Value {
                stat: stat.clone(),
                written,
                calculated,
            })
        })
        .collect()
}

fn trackers(
    entity: &StatblockEntity,
    written: &WrittenNumbers,
    sheet: &DerivedSheet,
) -> Vec<Finding> {
    let stored = entity.body.resources.iter().filter_map(|resource| {
        let Formula::Const(max) = resource.max else {
            return None;
        };
        Some((resource.kind, max))
    });
    stored
        .chain(written.trackers.iter().copied())
        .filter_map(|(kind, written)| {
            // No class gives what a homebrew subclass or an item adds.
            let calculated =
                tables::capacity(&sheet.slots.spell, sheet.slots.pact, &sheet.hit_dice, kind)?;
            (calculated != written).then_some(Finding::Tracker {
                kind,
                written,
                calculated,
            })
        })
        .collect()
}

fn attacks(
    entity: &StatblockEntity,
    known: &BTreeMap<AttackEntryId, WeaponProperties>,
    sheet: &DerivedSheet,
) -> Vec<Finding> {
    let scores: BTreeMap<Ability, i32> = super::ABILITIES
        .into_iter()
        .map(|ability| (ability, stat_value(sheet, KnownStat::AbilityScore(ability))))
        .collect();
    let proficiency = stat_value(sheet, KnownStat::ProficiencyBonus);
    entity
        .body
        .attacks
        .iter()
        .filter_map(|line| {
            let written = line.bonus?;
            let weapon = known.get(&line.id)?;
            let trained =
                weapon_proficiency::read(&entity.body.proficiencies.weapons, &line.name, weapon);
            let calculated =
                weapons::plain_bonus(weapon, &scores).saturating_add(trained.counted(proficiency));
            let explained = calculated..=calculated.saturating_add(MAGIC_BONUS);
            (!explained.contains(&written)).then(|| Finding::Attack {
                id: line.id,
                name: line.name.clone(),
                written,
                calculated,
            })
        })
        .collect()
}

/// What the sheet counts with; 0 for a stat it does not derive.
pub(crate) fn stat_value(sheet: &DerivedSheet, stat: KnownStat) -> i32 {
    let value = sheet.values.get(&StatKey::Known(stat));
    match value.map(|value| (&value.effective, value.computed)) {
        Some((Some(OverrideValue::Int(effective)), _)) => *effective,
        Some((_, computed)) => computed.unwrap_or(0),
        None => 0,
    }
}

fn hit_points(written: i32, lines: &[Line<'_>], sheet: &DerivedSheet) -> Option<Finding> {
    let constitution = stat_value(sheet, KnownStat::AbilityModifier(Ability::Constitution));
    let level: i32 = lines.iter().map(|line| line.level).sum();
    let bonus = constitution.saturating_mul(level);
    let rolled: i32 = lines.iter().map(|line| line.hit_die * line.level).sum();
    // The first level is the full die, and the sheet does not say of which
    // class. A level never takes hit points away.
    let first = lines.iter().map(|line| line.hit_die).min()?;
    let lowest = bonus.saturating_add(first + level - 1).max(level);
    let highest = bonus.saturating_add(rolled).max(lowest);
    (!(lowest..=highest).contains(&written)).then_some(Finding::HitPoints {
        written,
        lowest,
        highest,
    })
}

fn saves(entity: &StatblockEntity, lines: &[Line<'_>]) -> Vec<Finding> {
    let written = &entity.body.proficiencies.saves;
    // Only the first class gives saves, and the lines may be in any order.
    let missing = lines
        .iter()
        .map(|line| -> Vec<Ability> {
            line.data
                .saves
                .iter()
                .copied()
                .filter(|save| !written.contains(save))
                .collect()
        })
        .min_by_key(Vec::len)
        .unwrap_or_default();
    let given: BTreeSet<Ability> = lines
        .iter()
        .flat_map(|line| line.data.saves.iter().copied())
        .collect();
    let level: i32 = lines.iter().map(|line| line.level).sum();
    let extra: Vec<Ability> = written.difference(&given).copied().collect();
    let mut findings = Vec::new();
    if !missing.is_empty() {
        findings.push(Finding::MissingSaves(missing));
    }
    if !extra.is_empty() && level < MANY_SAVES_LEVEL {
        findings.push(Finding::ExtraSaves(extra));
    }
    findings
}

fn skills(entity: &StatblockEntity, lines: &[Line<'_>]) -> Option<Finding> {
    let choices = lines
        .iter()
        .map(|line| Some(usize::from(line.data.skills.as_ref()?.choose)))
        .collect::<Option<Vec<usize>>>()?;
    let count = Count {
        written: entity.body.proficiencies.skills.len(),
        lowest: choices.iter().min()? + BACKGROUND_SKILLS,
        // Some classes also give a skill when they are taken later.
        highest: choices.iter().max()? + BACKGROUND_SKILLS + EXTRA_SKILLS + lines.len() - 1,
    };
    count.outside().then_some(Finding::Skills(count))
}

fn spells(entity: &StatblockEntity, lines: &[Line<'_>], sheet: &DerivedSheet) -> Vec<Finding> {
    let casters: Vec<_> = lines
        .iter()
        .filter_map(|line| Some((line, line.data.spellcasting.as_ref()?)))
        .collect();
    if casters.is_empty() {
        return Vec::new();
    }
    let listed: Vec<&SpellEntry> = entity
        .body
        .spellcasting
        .iter()
        .flat_map(|block| &block.spells)
        .collect();
    let count =
        |counts: fn(&SpellEntry) -> bool| listed.iter().filter(|spell| counts(spell)).count();
    // A spell without a level can be the one that seems to be missing.
    let unknown = count(|spell| spell.level.is_none());
    let mut findings = Vec::new();

    let cantrips: usize = casters
        .iter()
        .map(|(line, casting)| line.at(&casting.cantrips))
        .sum();
    let cantrips = Count {
        written: count(|spell| spell.level == Some(0)),
        lowest: cantrips.saturating_sub(unknown),
        highest: cantrips + EXTRA_CANTRIPS,
    };
    if cantrips.outside() {
        findings.push(Finding::Cantrips(cantrips));
    }

    let known: usize = casters
        .iter()
        .map(|(line, casting)| line.at(&casting.spells))
        .sum();
    let prepared: Vec<usize> = casters
        .iter()
        .filter(|(_, casting)| casting.spells.is_empty())
        .map(|(line, casting)| prepared_spells(line.level, casting, sheet))
        .collect();
    let leveled = if prepared.is_empty() {
        Count {
            written: count(|spell| spell.level.is_some_and(|level| level > 0)),
            lowest: known.saturating_sub(unknown),
            highest: known,
        }
    } else {
        // A class that prepares spells may list all it could prepare.
        Count {
            written: count(|spell| spell.prepared && spell.level.is_some_and(|level| level > 0)),
            lowest: 0,
            highest: known
                + prepared.iter().sum::<usize>()
                + sheet.slots.spell.len().min(SUBCLASS_SPELL_LEVELS) * SUBCLASS_SPELLS,
        }
    };
    if leveled.outside() {
        findings.push(Finding::Spells(leveled));
    }

    // A pact class gets single spells above its slots.
    if sheet.slots.pact.is_none()
        && let Some(&highest) = sheet.slots.spell.keys().last()
    {
        findings.extend(listed.iter().filter_map(|spell| {
            let level = spell.level.filter(|level| *level > highest)?;
            Some(Finding::SpellLevel {
                name: spell.name.clone(),
                level,
                highest,
            })
        }));
    }
    findings
}

/// How many spells a class that prepares them can have ready.
pub(crate) fn prepared_spells(
    level: i32,
    casting: &ClassSpellcasting,
    sheet: &DerivedSheet,
) -> usize {
    let levels = match casting.progression {
        CasterProgression::Full | CasterProgression::Pact => level,
        CasterProgression::Half => level / 2,
        CasterProgression::Third => level / 3,
    };
    // A half caster has no spells at level 1, and any caster has at least one.
    if levels == 0 {
        return 0;
    }
    let modifier = stat_value(sheet, KnownStat::AbilityModifier(casting.ability));
    usize::try_from(levels.saturating_add(modifier))
        .unwrap_or(0)
        .max(1)
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{
            StatblockBuilder,
            literal::{dice_pool, stat},
        },
        types::{
            Abilities,
            CampaignTime,
            EntityId,
            EntityKind,
            PlayerId,
            Recharge,
            RefId,
            RefOrText,
            Resource,
            ResourceId,
            Skill,
            SkillProficiency,
            WeaponCategory,
            WeaponTag,
        },
    };

    use super::*;
    use crate::content::{ContentData, ContentEntry, SkillChoice, test_classes};

    /// The test classes with the numbers of the real ones.
    fn classes() -> BTreeMap<RefId, ContentEntry> {
        let mut entries = test_classes::entries();
        for entry in entries.values_mut() {
            let ContentData::Class(class) = &mut entry.data else {
                continue;
            };
            let (saves, choose): (_, u8) = match entry.name.as_str() {
                "Fighter" => ([Ability::Strength, Ability::Constitution], 2),
                "Wizard" => ([Ability::Intelligence, Ability::Wisdom], 2),
                "Ranger" => ([Ability::Strength, Ability::Dexterity], 3),
                _ => ([Ability::Wisdom, Ability::Charisma], 2),
            };
            class.saves = saves.to_vec();
            class.skills = Some(SkillChoice {
                choose,
                from: Vec::new(),
            });
            if let Some(casting) = &mut class.spellcasting {
                (casting.cantrips, casting.spells) = match entry.name.as_str() {
                    "Warlock" => (vec![2, 2, 2, 3], vec![2, 3, 4, 5]),
                    "Ranger" => (Vec::new(), vec![0, 2, 3, 3]),
                    "Wizard" => (vec![3, 3, 3, 4], Vec::new()),
                    _ => (Vec::new(), Vec::new()),
                };
            }
        }
        entries
    }

    fn hero(lines: &[(&str, i32)], abilities: Abilities, hp: i32) -> StatblockBuilder {
        let mut builder = StatblockBuilder::character();
        builder.abilities(abilities).hp(hp, hp);
        for (class, level) in lines {
            builder.class_level(RefOrText::Text((*class).to_owned()), *level, None);
        }
        builder
    }

    fn found(
        builder: StatblockBuilder,
        written: &WrittenNumbers,
        weapon: Option<WeaponProperties>,
    ) -> SheetCheck {
        let entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
            .expect("a valid character");
        let weapons = entity
            .body
            .attacks
            .iter()
            .filter_map(|line| Some((line.id, weapon.clone()?)))
            .collect();
        let context = RulesContext {
            now: CampaignTime::from_seconds(0),
            content: &classes(),
        };
        check(&entity, written, &weapons, &context)
    }

    fn findings(builder: StatblockBuilder) -> Vec<Finding> {
        found(builder, &WrittenNumbers::default(), None).findings
    }

    fn proficient(builder: &mut StatblockBuilder, saves: [Ability; 2], skills: &[Skill]) {
        for save in saves {
            builder.save_proficiency(save);
        }
        for skill in skills {
            builder.skill(*skill, SkillProficiency::Proficient);
        }
    }

    fn cast(builder: &mut StatblockBuilder, spells: &[(u8, usize)]) {
        let spells = spells
            .iter()
            .flat_map(|(level, count)| {
                (0..*count).map(|_| SpellEntry::new("Spell").with_level(*level))
            })
            .collect();
        builder.spellcasting_block(
            RefOrText::Text("Magic".to_owned()),
            Ability::Charisma,
            spells,
        );
    }

    fn known(raw: &str) -> StatKey {
        let stat = stat(raw).expect("a literal stat");
        assert!(matches!(stat, StatKey::Known(_)), "{raw} is a known stat");
        stat
    }

    const FOUR_SKILLS: [Skill; 4] = [
        Skill::Athletics,
        Skill::Insight,
        Skill::Intimidation,
        Skill::Persuasion,
    ];

    /// A paladin and warlock with the usual slips of a sheet kept by hand.
    fn slipping_paladin() -> StatblockBuilder {
        let abilities = Abilities {
            strength: 15,
            dexterity: 15,
            constitution: 18,
            intelligence: 12,
            wisdom: 14,
            charisma: 20,
        };
        let mut builder = hero(&[("Paladin", 5), ("Warlock", 2)], abilities, 76);
        proficient(
            &mut builder,
            [Ability::Wisdom, Ability::Charisma],
            &FOUR_SKILLS,
        );
        cast(&mut builder, &[(0, 2), (1, 10), (2, 4)]);
        builder
    }

    #[test]
    fn only_the_numbers_that_do_not_add_up_are_found() {
        let written = WrittenNumbers {
            stats: BTreeMap::from([
                (known("initiative"), 3),
                (known("passive.perception"), 14),
                (known("skill.athletics"), 5),
                (known("save.cha"), 8),
                (known("spell.dc"), 16),
            ]),
            trackers: vec![
                (ResourceKind::SpellSlot { level: 1 }, 3),
                (ResourceKind::SpellSlot { level: 2 }, 2),
                (ResourceKind::PactSlot, 2),
            ],
        };

        let check = found(slipping_paladin(), &written, None);

        assert_eq!(check.unknown_classes, Vec::<String>::new());
        assert_eq!(
            check.findings,
            [
                Finding::Value {
                    stat: known("initiative"),
                    written: 3,
                    calculated: 2,
                },
                Finding::Value {
                    stat: known("passive.perception"),
                    written: 14,
                    calculated: 12,
                },
                Finding::Tracker {
                    kind: ResourceKind::SpellSlot { level: 1 },
                    written: 3,
                    calculated: 4,
                },
            ]
        );
    }

    #[test]
    fn an_override_is_on_purpose_and_a_tracker_set_by_hand_is_compared() {
        let mut builder = slipping_paladin();
        builder.override_stat(known("initiative"), OverrideValue::Int(3));
        builder.resource(Resource {
            id: ResourceId::new(),
            name: "Hit dice".to_owned(),
            kind: ResourceKind::HitDie { sides: 10 },
            max: Formula::Const(4),
            current: 4,
            recharge: Recharge::Long,
        });

        assert_eq!(
            findings(builder),
            [Finding::Tracker {
                kind: ResourceKind::HitDie { sides: 10 },
                written: 4,
                calculated: 5,
            }]
        );
    }

    /// A fighter with `bonus` on their longbow and these weapon proficiencies.
    fn archer_with(bonus: i32, weapons: &str) -> Vec<Finding> {
        let abilities = Abilities {
            strength: 14,
            dexterity: 20,
            constitution: 18,
            intelligence: 8,
            wisdom: 13,
            charisma: 12,
        };
        let mut builder = hero(&[("Fighter", 3)], abilities, 30);
        let mut skills = FOUR_SKILLS.to_vec();
        skills.push(Skill::Stealth);
        proficient(
            &mut builder,
            [Ability::Strength, Ability::Constitution],
            &skills,
        );
        builder.weapons(weapons);
        builder.attack("Longbow", Some(bonus), "1d8 + 5", None);
        let longbow = WeaponProperties {
            category: Some(WeaponCategory::Martial),
            damage: Some(dice_pool(1, 8)),
            damage_type: None,
            range_ft: None,
            versatile_damage: None,
            tags: vec![WeaponTag::Ammunition],
            bonus: 0,
        };
        found(builder, &WrittenNumbers::default(), Some(longbow)).findings
    }

    fn archer(bonus: i32) -> Vec<Finding> {
        archer_with(bonus, "")
    }

    #[test]
    fn an_attack_without_proficiency_counts_without_the_bonus() {
        assert_eq!(archer_with(5, "Simple weapons"), []);
        assert_eq!(archer_with(7, "Simple weapons, longbows"), []);
        assert!(matches!(
            archer_with(4, "Simple weapons")[..],
            [Finding::Attack { calculated: 5, .. }]
        ));
    }

    #[test]
    fn an_attack_may_be_magic_but_not_worse_than_the_weapon() {
        assert_eq!(archer(7), []);
        assert_eq!(archer(10), []);
        for written in [4, 11] {
            assert!(
                matches!(
                    archer(written)[..],
                    [Finding::Attack { written: found, calculated: 7, .. }] if found == written
                ),
                "+{written}"
            );
        }
    }

    #[test]
    fn hit_points_have_to_be_possible() {
        for (hp, possible) in [(11, false), (12, true), (30, true), (31, false)] {
            let mut builder = hero(&[("Fighter", 3)], Abilities::all(10), hp);
            proficient(
                &mut builder,
                [Ability::Strength, Ability::Constitution],
                &FOUR_SKILLS,
            );
            let expected = Finding::HitPoints {
                written: hp,
                lowest: 12,
                highest: 30,
            };
            let expected = if possible { vec![] } else { vec![expected] };
            assert_eq!(findings(builder), expected, "{hp} hit points");
        }
    }

    #[test]
    fn saves_come_from_one_class_and_later_levels_add_more() {
        let missing = Finding::MissingSaves(vec![Ability::Constitution]);
        let extra = Finding::ExtraSaves(vec![Ability::Dexterity]);
        for (level, expected) in [(3, vec![missing.clone(), extra]), (14, vec![missing])] {
            let mut builder = hero(&[("Fighter", level)], Abilities::all(10), level * 7);
            proficient(
                &mut builder,
                [Ability::Strength, Ability::Dexterity],
                &FOUR_SKILLS,
            );
            assert_eq!(findings(builder), expected, "level {level}");
        }
    }

    #[test]
    fn skills_count_class_and_background_with_room_for_more() {
        let all = tables::SKILLS;
        for (count, fits) in [(3, false), (4, true), (6, true), (7, false)] {
            let mut builder = hero(&[("Fighter", 1)], Abilities::all(10), 10);
            proficient(
                &mut builder,
                [Ability::Strength, Ability::Constitution],
                &all[..count],
            );
            let expected = Finding::Skills(Count {
                written: count,
                lowest: 4,
                highest: 6,
            });
            let expected = if fits { vec![] } else { vec![expected] };
            assert_eq!(findings(builder), expected, "{count} skills");
        }
    }

    /// The findings for a caster who only differs in their spells.
    fn spellbook(class: &str, level: i32, spells: &[(u8, usize)]) -> Vec<Finding> {
        let mut builder = hero(&[(class, level)], Abilities::all(10), level * 5);
        let (saves, skills) = match class {
            "Wizard" => ([Ability::Intelligence, Ability::Wisdom], 4),
            _ => ([Ability::Strength, Ability::Dexterity], 5),
        };
        proficient(&mut builder, saves, &tables::SKILLS[..skills]);
        cast(&mut builder, spells);
        findings(builder)
    }

    #[test]
    fn spells_follow_what_the_class_knows_or_prepares() {
        let count = |written, lowest, highest| Count {
            written,
            lowest,
            highest,
        };

        // Three prepared, and up to four more from a subclass.
        assert_eq!(spellbook("Wizard", 3, &[(0, 3), (1, 5), (2, 2)]), []);
        assert_eq!(
            spellbook("Wizard", 3, &[(0, 2), (1, 8), (2, 0)]),
            [
                Finding::Cantrips(count(2, 3, 5)),
                Finding::Spells(count(8, 0, 7)),
            ]
        );
        assert_eq!(spellbook("Ranger", 3, &[(1, 3)]), []);
        assert_eq!(
            spellbook("Ranger", 3, &[(1, 2)]),
            [Finding::Spells(count(2, 3, 3))]
        );
        assert_eq!(
            spellbook("Ranger", 3, &[(1, 2), (2, 1)]),
            [Finding::SpellLevel {
                name: "Spell".to_owned(),
                level: 2,
                highest: 1,
            }]
        );
    }

    #[test]
    fn a_spell_without_a_level_may_be_the_missing_one() {
        let mut builder = hero(&[("Ranger", 3)], Abilities::all(10), 20);
        proficient(
            &mut builder,
            [Ability::Strength, Ability::Dexterity],
            &tables::SKILLS[..5],
        );
        builder.spellcasting_block(
            RefOrText::Text("Ranger".to_owned()),
            Ability::Wisdom,
            vec![
                SpellEntry::new("Goodberry").with_level(1),
                SpellEntry::new("Fog Cloud").with_level(1),
                SpellEntry::new("Secret"),
            ],
        );

        assert_eq!(findings(builder), []);
    }

    #[test]
    fn a_class_without_data_leaves_the_totals_open() {
        let builder = hero(&[("Fighter", 3), ("Gunslinger", 2)], Abilities::all(10), 1);
        let written = WrittenNumbers {
            trackers: vec![(ResourceKind::HitDie { sides: 10 }, 5)],
            ..WrittenNumbers::default()
        };

        let check = found(builder, &written, None);

        assert_eq!(check.findings, []);
        assert_eq!(check.unknown_classes, ["Gunslinger"]);
    }

    #[test]
    fn a_creature_and_absurd_numbers_are_harmless() {
        let mut creature = StatblockBuilder::character();
        creature.abilities(Abilities::all(10)).hp(1, 1);
        assert_eq!(findings(creature), []);

        let absurd = hero(
            &[("Fighter", i32::MAX), ("Wizard", i32::MIN)],
            Abilities::all(i32::MAX),
            1,
        );
        assert!(!findings(absurd).is_empty());
    }
}
