//! Comparing a character sheet with the rules.
//!
//! A sheet may break a rule on purpose: a feat, an item or the DM allows it.
//! So a [`Finding`] states a difference and never that something is wrong.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    AttackEntryId,
    ClassLevel,
    Formula,
    KnownStat,
    OverrideValue,
    Profile,
    ResourceKind,
    Skill,
    SkillProficiency,
    SpellEntry,
    SpellEntryId,
    StatKey,
    StatblockEntity,
    WeaponProperties,
};

use super::{
    DerivedSheet,
    RulesContext,
    choices::{self, SpellTotals},
    derive,
    tables::{self, class_data, subclass_data},
    weapon_proficiency,
    weapons,
};
use crate::content::{ClassChoiceKind, ClassData, SkillChoice, SpellData, SubclassData};

/// Every background gives two skills.
const BACKGROUND_SKILLS: usize = 2;

/// How many more skills species and feats commonly add.
const EXTRA_SKILLS: usize = 2;

/// How many cantrips species and feats commonly add.
const EXTRA_CANTRIPS: usize = 2;

/// How many of the skills with expertise can be something else, such as the
/// thieves' tools of a rogue.
const OTHER_EXPERTISE: usize = 1;

/// A subclass without data may prepare this many more spells per spell level,
/// up to [`SUBCLASS_SPELL_LEVELS`].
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

/// What the lines of a sheet are named after, as far as the reference knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// The weapons of attack lines.
    pub weapons: BTreeMap<AttackEntryId, WeaponProperties>,
    /// The spells of spell lines.
    pub spells: BTreeMap<SpellEntryId, SpellData>,
    /// The classes that have a list of spells.
    pub spell_lists: BTreeSet<String>,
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
    /// Fewer skills from the list of the class than it lets one choose.
    ClassSkills {
        /// The class.
        class: String,
        /// How many of its skills are on the sheet.
        written: usize,
        /// How many it gives.
        given: usize,
        /// The skills to choose from.
        from: Vec<Skill>,
    },
    /// Fewer skills with expertise than the classes give.
    Expertise(Count),
    /// The class has the level for a subclass, and none is chosen.
    Subclass {
        /// The class.
        class: String,
        /// What it calls the choice, such as `Sacred Oath`.
        choice: String,
    },
    /// Fewer options of a feature than the classes give, such as fighting
    /// styles.
    Choice {
        /// The feature.
        feature: String,
        /// How many of its options are on the sheet.
        written: usize,
        /// How many the classes give.
        given: usize,
    },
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
    /// Spells that are on the list of no class here.
    OtherSpells {
        /// The names of the spells.
        spells: Vec<String>,
        /// The classes that cast.
        classes: Vec<String>,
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
    line: &'a ClassLevel,
    /// The name of the class in the reference.
    class: &'a str,
    level: i32,
    hit_die: i32,
    data: &'a ClassData,
    subclass: Option<&'a SubclassData>,
}

/// Compares a character with the rules. A creature has nothing to compare.
///
/// `written` are numbers to compare with the calculated ones. `named` holds
/// what the attack and spell lines stand for, where that is known.
///
/// Damage is not compared, because fighting styles and feats change it. A stat
/// that is overridden was changed on purpose and is only compared when it is in
/// `written`.
#[must_use]
#[inline]
pub fn check(
    entity: &StatblockEntity,
    written: &WrittenNumbers,
    named: &Named,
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
            Ok((id, data)) => lines.push(Line {
                line,
                class: ctx.content.get(id).map_or("", |entry| entry.name.as_str()),
                level: line.level.clamp(0, MAX_LEVEL),
                hit_die: line.hit_die.unwrap_or(data.hit_die).into(),
                data,
                subclass: subclass_data(line, ctx.content).map(|(_, data)| data),
            }),
            Err(_) => unknown_classes.push(tables::class_name(&line.class)),
        }
    }

    let mut findings = values(written, &sheet);
    findings.extend(attacks(entity, &named.weapons, &sheet));
    // One class without data leaves every total open.
    if unknown_classes.is_empty() && !lines.is_empty() {
        findings.extend(trackers(entity, written, &sheet));
        findings.extend(hit_points(entity, &lines, &sheet, ctx));
        findings.extend(saves(entity, &lines));
        findings.extend(skills(entity, &lines, ctx));
        findings.extend(expertise(entity, &lines, ctx));
        findings.extend(options(entity, &lines, ctx));
        findings.extend(spells(entity, &lines, &sheet, named, ctx));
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

fn hit_points(
    entity: &StatblockEntity,
    lines: &[Line<'_>],
    sheet: &DerivedSheet,
    ctx: &RulesContext<'_>,
) -> Option<Finding> {
    let written = entity.body.hp.max;
    let constitution = stat_value(sheet, KnownStat::AbilityModifier(Ability::Constitution));
    let level: i32 = lines.iter().map(|line| line.level).sum();
    let bonus = constitution
        .saturating_mul(level)
        .saturating_add(choices::hit_points_from_traits(&entity.body, ctx.content));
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

fn skills(entity: &StatblockEntity, lines: &[Line<'_>], ctx: &RulesContext<'_>) -> Option<Finding> {
    let choices = lines
        .iter()
        .map(|line| Some((line, line.data.skills.as_ref()?)))
        .collect::<Option<Vec<_>>>()?;
    let number = |line: &(&Line<'_>, &SkillChoice)| usize::from(line.1.choose);
    let subclasses: usize = lines
        .iter()
        .map(|line| choices::given(line.line, ctx.content, ClassChoiceKind::Skill))
        .sum();
    let written = &entity.body.proficiencies.skills;
    let count = Count {
        written: written.len(),
        lowest: choices.iter().map(number).min()? + BACKGROUND_SKILLS + subclasses,
        // Some classes also give a skill when they are taken later.
        highest: choices.iter().map(number).max()?
            + BACKGROUND_SKILLS
            + EXTRA_SKILLS
            + subclasses
            + lines.len()
            - 1,
    };
    if count.outside() {
        return Some(Finding::Skills(count));
    }
    // Only the first class gives its skills, and the lines may be in any order.
    let mut short = Vec::with_capacity(choices.len());
    for (line, choice) in choices {
        let given = usize::from(choice.choose);
        let own = |skill: &&Skill| choice.from.is_empty() || choice.from.contains(skill);
        let written = written.keys().filter(own).count();
        if written >= given {
            return None;
        }
        short.push(Finding::ClassSkills {
            class: line.class.to_owned(),
            written,
            given,
            from: choice.from.clone(),
        });
    }
    short.into_iter().next()
}

fn expertise(
    entity: &StatblockEntity,
    lines: &[Line<'_>],
    ctx: &RulesContext<'_>,
) -> Option<Finding> {
    let highest: usize = lines
        .iter()
        .map(|line| choices::given(line.line, ctx.content, ClassChoiceKind::Expertise))
        .sum();
    let skills = entity.body.proficiencies.skills.values();
    let count = Count {
        written: skills
            .filter(|skill| **skill == SkillProficiency::Expertise)
            .count(),
        lowest: highest.saturating_sub(OTHER_EXPERTISE),
        highest,
    };
    (count.written < count.lowest).then_some(Finding::Expertise(count))
}

/// The choices that the levels give and the sheet does not show.
fn options(entity: &StatblockEntity, lines: &[Line<'_>], ctx: &RulesContext<'_>) -> Vec<Finding> {
    let subclasses = lines.iter().filter_map(|line| {
        Some(Finding::Subclass {
            class: line.class.to_owned(),
            choice: choices::open_subclass(line.line, ctx.content)?.to_owned(),
        })
    });
    let pools = choices::option_pools(&entity.body, ctx.content);
    let options = pools
        .into_iter()
        .filter(|pool| pool.missing() > 0)
        .map(|pool| Finding::Choice {
            written: pool.chosen.len(),
            given: pool.total,
            feature: pool.feature,
        });
    subclasses.chain(options).collect()
}

fn spells(
    entity: &StatblockEntity,
    lines: &[Line<'_>],
    sheet: &DerivedSheet,
    named: &Named,
    ctx: &RulesContext<'_>,
) -> Vec<Finding> {
    let casters: Vec<(&Line<'_>, SpellTotals)> = lines
        .iter()
        .filter_map(|line| {
            let totals = choices::spell_totals(line.line, &entity.body, ctx.content, sheet)?;
            Some((line, totals))
        })
        .collect();
    if casters.is_empty() {
        return Vec::new();
    }
    // What the race brings is on no list of a class.
    let blocks = entity.body.spellcasting.iter();
    let blocks = blocks.filter(|block| !choices::is_of_race(block, &entity.body));
    let listed: Vec<Listed<'_>> = blocks
        .flat_map(|block| &block.spells)
        .map(|spell| {
            let data = named.spells.get(&spell.id);
            Listed {
                spell,
                level: spell.level.or(data.map(|data| data.level)),
                data,
            }
        })
        .collect();
    let mut findings = spell_counts(&listed, &casters, sheet);

    // A pact class gets single spells above its slots.
    if sheet.slots.pact.is_none()
        && let Some(&highest) = sheet.slots.spell.keys().last()
    {
        findings.extend(listed.iter().filter_map(|listed| {
            let level = listed.level.filter(|level| *level > highest)?;
            Some(Finding::SpellLevel {
                name: listed.spell.name.clone(),
                level,
                highest,
            })
        }));
    }
    let others = lines
        .iter()
        .any(|line| line.line.caster.is_some() && line.data.spellcasting.is_none());
    if !others {
        findings.extend(other_spells(&listed, &casters, &named.spell_lists));
    }
    findings
}

/// A spell on the sheet with what the reference knows about it.
struct Listed<'a> {
    spell: &'a SpellEntry,
    level: Option<u8>,
    data: Option<&'a SpellData>,
}

fn spell_counts(
    listed: &[Listed<'_>],
    casters: &[(&Line<'_>, SpellTotals)],
    sheet: &DerivedSheet,
) -> Vec<Finding> {
    let count = |counts: fn(&Listed<'_>) -> bool| listed.iter().filter(|one| counts(one)).count();
    let sum = |number: fn(&SpellTotals) -> usize| -> usize {
        casters.iter().map(|(_, totals)| number(totals)).sum()
    };
    // A spell without a level can be the one that seems to be missing.
    let unknown = count(|one| one.level.is_none());
    let leveled = count(|one| one.level.is_some_and(|level| level > 0));
    let ready = count(|one| one.spell.prepared && one.level.is_some_and(|level| level > 0));

    let cantrips = sum(|totals| totals.cantrips);
    let cantrips = Count {
        written: count(|one| one.level == Some(0)),
        lowest: cantrips.saturating_sub(unknown),
        highest: cantrips + EXTRA_CANTRIPS,
    };

    let known = sum(|totals| totals.known.unwrap_or(0));
    let given = known + sum(|totals| totals.prepared.unwrap_or(0));
    let prepares = casters.iter().any(|(_, totals)| totals.prepared.is_some());
    // A subclass that nobody described may prepare some of its own.
    let undescribed = casters
        .iter()
        .any(|(line, totals)| totals.prepared.is_some() && line.subclass.is_none());
    let always = if undescribed {
        sheet.slots.spell.len().min(SUBCLASS_SPELL_LEVELS) * SUBCLASS_SPELLS
    } else {
        sum(|totals| totals.always.len())
    };
    // A class that prepares spells may list all it could prepare, so the ready
    // ones are too many and all of them too few.
    let short = leveled + unknown < given;
    let spells = Count {
        written: if prepares && !short { ready } else { leveled },
        lowest: if prepares && !short {
            0
        } else {
            given.saturating_sub(unknown)
        },
        highest: given + if prepares { always } else { 0 },
    };

    let mut findings = Vec::new();
    if cantrips.outside() {
        findings.push(Finding::Cantrips(cantrips));
    }
    if spells.outside() {
        findings.push(Finding::Spells(spells));
    }
    findings
}

/// The spells that no class here has on its list. `lists` are the classes that
/// have one; a homebrew class without a list may take any spell.
fn other_spells(
    listed: &[Listed<'_>],
    casters: &[(&Line<'_>, SpellTotals)],
    lists: &BTreeSet<String>,
) -> Option<Finding> {
    if casters.iter().any(|(line, _)| !lists.contains(line.class)) {
        return None;
    }
    let subclass = |name: &str| {
        casters.iter().any(|(line, totals)| {
            let list = line.subclass.into_iter().flat_map(|data| &data.spell_list);
            let mut names = list.chain(&totals.always);
            names.any(|known| known.eq_ignore_ascii_case(name.trim()))
        })
    };
    let spells: Vec<String> = listed
        .iter()
        .filter(|one| {
            let on_list = |data: &SpellData| {
                let mut classes = data.classes.iter();
                classes.any(|class| casters.iter().any(|(line, _)| line.class == class))
            };
            one.data.is_some_and(|data| !on_list(data)) && !subclass(&one.spell.name)
        })
        .map(|one| one.spell.name.clone())
        .collect();
    let any_class: usize = casters.iter().map(|(_, totals)| totals.any_class).sum();
    (spells.len() > any_class).then(|| Finding::OtherSpells {
        spells,
        classes: casters
            .iter()
            .map(|(line, _)| line.class.to_owned())
            .collect(),
    })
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
    use crate::content::{ContentData, ContentEntry, test_classes};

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
            let subclass = RefOrText::Text("From another book".to_owned());
            builder.class_level(RefOrText::Text((*class).to_owned()), *level, Some(subclass));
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
        let named = Named {
            weapons,
            ..Named::default()
        };
        check(&entity, written, &named, &context)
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
    fn skills_come_from_the_list_of_one_class() {
        let list = [Skill::Athletics, Skill::Survival];
        let skill_findings = |lines: &[(&str, i32)], skills: &[Skill]| {
            let mut content = classes();
            for entry in content.values_mut() {
                if let ContentData::Class(class) = &mut entry.data
                    && let Some(choice) = &mut class.skills
                    && entry.name != "Wizard"
                {
                    choice.from = list.to_vec();
                }
            }
            let mut builder = hero(lines, Abilities::all(10), 10);
            proficient(
                &mut builder,
                [Ability::Strength, Ability::Constitution],
                skills,
            );
            let entity = builder
                .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
                .expect("a valid character");
            let context = RulesContext {
                now: CampaignTime::from_seconds(0),
                content: &content,
            };
            let check = check(
                &entity,
                &WrittenNumbers::default(),
                &Named::default(),
                &context,
            );
            let about = |finding: &Finding| matches!(finding, Finding::ClassSkills { .. });
            check.findings.into_iter().find(about)
        };
        let one = [
            Skill::Athletics,
            Skill::Arcana,
            Skill::Insight,
            Skill::Persuasion,
        ];
        let two = [
            Skill::Athletics,
            Skill::Survival,
            Skill::Insight,
            Skill::Persuasion,
        ];

        assert_eq!(
            skill_findings(&[("Fighter", 1)], &one),
            Some(Finding::ClassSkills {
                class: "Fighter".to_owned(),
                written: 1,
                given: 2,
                from: list.to_vec(),
            })
        );
        assert_eq!(skill_findings(&[("Fighter", 1)], &two), None);
        assert_eq!(
            skill_findings(&[("Fighter", 1), ("Wizard", 1)], &one),
            None,
            "a wizard may start with any of these"
        );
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
