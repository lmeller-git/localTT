//! One more level for a character (docs/decisions.md ENG-83).
//!
//! The command and its preview share one function: both take the same choices and
//! make the same sheet, and the preview says what is different and which
//! choices are open. Nothing is refused for being unusual; the plan names it.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Ability,
    CampaignTime,
    ClassLevel,
    ClassLevelId,
    DiceResult,
    Ext,
    FeatureCategory,
    FeatureEntry,
    FeatureEntryId,
    Id,
    KnownStat,
    OverrideValue,
    Profile,
    RefOrText,
    ResourceKind,
    Skill,
    SkillProficiency,
    SpellEntry,
    SpellcastingBlock,
    StatKey,
    StatblockBody,
    StatblockEntity,
    UnixTime,
    Uuid,
};

use crate::{
    commands::{CommandEnv, NewSpell, validated_spell_name},
    content::{
        ClassData,
        ClassFeatureKind,
        ClassSpellcasting,
        ContentSummary,
        ReferenceSource,
        SkillChoice,
        materialize_content,
    },
    dice::RollPlan,
    error::EngineError,
    rules::{self, ClassLookup, DerivedSheet, RulesContext},
};

/// The highest level of a character, in one class or in all together.
const MAX_LEVEL: i32 = 20;

/// The highest score an ability score increase can reach.
const MAX_SCORE: i32 = 20;

/// How many points one ability score increase gives.
const ABILITY_POINTS: u8 = 2;

/// The most sides a hit die has.
const MAX_SIDES: u8 = 20;

/// What the player decided for the new level. Everything but the class can stay
/// open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelUp {
    /// The class that gets the level.
    pub class: LevelIn,
    /// What the hit die shows; `None` for the average. The rules add the rest.
    pub hit_die_roll: Option<u8>,
    /// The subclass chosen with this level.
    pub subclass: Option<RefOrText>,
    /// Points added to ability scores, at most two together.
    pub abilities: BTreeMap<Ability, u8>,
    /// The feat taken with this level.
    pub feat: Option<RefOrText>,
    /// Skills the character becomes proficient in.
    pub skills: BTreeSet<Skill>,
    /// Spells learned with this level.
    pub spells: Vec<NewSpell>,
    /// Overridden values that go back to the calculated number.
    pub release: BTreeSet<StatKey>,
}

/// The class that gets a level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelIn {
    /// A class line of the sheet.
    Line(ClassLevelId),
    /// A class by name. One that is on the sheet already gets the level there.
    Class {
        /// The class.
        class: RefOrText,
        /// Hit-die sides, for a class without data.
        hit_die: Option<u8>,
    },
}

/// What a level changes, and what is still to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelUpPlan {
    /// The class that gets the level.
    pub class: String,
    /// The new level in that class.
    pub class_level: i32,
    /// The new level of the character.
    pub total_level: i32,
    /// The hit points it adds.
    pub hit_points: HitPointGain,
    /// Calculated numbers that change.
    pub numbers: Vec<NumberChange>,
    /// Numbers that would change but were written by hand.
    pub kept: Vec<KeptNumber>,
    /// Slots and hit dice that change.
    pub trackers: Vec<TrackerChange>,
    /// The level of the pact slots, when it changes.
    pub pact_level: Option<u8>,
    /// Names of the features that are added to the sheet.
    pub features: Vec<String>,
    /// Features that get better.
    pub improvements: Vec<String>,
    /// Armor, weapons and tools a new class gives a character that had another
    /// one before.
    pub proficiencies: Vec<String>,
    /// What multiclassing asks for; empty without a second class.
    pub requirements: Vec<Requirement>,
    /// The choices this level offers, made or not.
    pub offers: Offers,
    /// How many spells the class has, when it casts.
    pub spells: Option<SpellCounts>,
    /// What is still to choose or to write.
    pub missing: Vec<Missing>,
}

/// The hit points of one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitPointGain {
    /// Sides of the hit die, when it is known.
    pub die: Option<u8>,
    /// Whether this is the first level, which takes the whole die.
    pub first: bool,
    /// The Constitution modifier that is added to the die.
    pub constitution: i32,
    /// What a higher Constitution adds for the levels before.
    pub earlier_levels: i32,
    /// What the die counts without a roll: the average, or all of it at the
    /// first level.
    pub average: Option<i32>,
    /// What the die counts now; `None` when the die is not known.
    pub rolled: Option<i32>,
    /// The gain that counts.
    pub gained: i32,
    /// The new maximum.
    pub maximum: i32,
}

/// One calculated number that changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberChange {
    /// The stat.
    pub stat: StatKey,
    /// The number before.
    pub before: i32,
    /// The number after.
    pub after: i32,
}

/// One number that was written by hand and so does not change with the level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptNumber {
    /// The stat.
    pub stat: StatKey,
    /// The number on the sheet.
    pub written: i32,
    /// What the rules give with the new level.
    pub calculated: i32,
}

/// One tracker whose maximum changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackerChange {
    /// Which slots or dice.
    pub kind: ResourceKind,
    /// How many there were.
    pub before: i32,
    /// How many there are.
    pub after: i32,
}

/// One score that multiclassing asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    /// The class that asks for it.
    pub class: String,
    /// The abilities of which one has to reach the minimum.
    pub any_of: Vec<Ability>,
    /// The lowest score that will do.
    pub minimum: i32,
    /// The best score the character has in one of them.
    pub score: i32,
}

impl Requirement {
    /// Whether the character meets it.
    #[must_use]
    #[inline]
    pub fn met(&self) -> bool {
        self.score >= self.minimum
    }
}

/// The choices a level offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// The choice of a subclass.
    pub subclass: Option<SubclassOffer>,
    /// How many points to put on ability scores, or to give up for a feat.
    pub ability_points: u8,
    /// Skills to choose.
    pub skills: Option<SkillChoice>,
}

/// The choice of a subclass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubclassOffer {
    /// What the class calls it, such as `Martial Archetype`.
    pub name: String,
    /// The subclasses that are known.
    pub known: Vec<ContentSummary>,
}

/// How many spells a class has at its new level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellCounts {
    /// The spellcasting ability.
    pub ability: Ability,
    /// Cantrips to learn with this level.
    pub cantrips: usize,
    /// Spells to learn with this level.
    pub learned: usize,
    /// How many spells can be prepared, for a class that prepares them.
    pub prepared: Option<usize>,
    /// The highest spell level of the class; 0 before it has any.
    pub highest_level: u8,
}

/// Something a level needs that was not chosen or cannot be calculated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The hit die of the class is not known, so the hit points are not either.
    HitPoints,
    /// The subclass, by what the class calls the choice.
    Subclass(String),
    /// What a subclass without data brings, to be written by hand.
    SubclassFeature(String),
    /// Points for ability scores, or a feat.
    AbilityPoints(u8),
    /// Skills to choose.
    Skills(usize),
    /// Cantrips to learn.
    Cantrips(usize),
    /// Spells to learn.
    Spells(usize),
}

/// Adds the level with these choices to a copy of `before`, and says what is
/// different.
///
/// `now` is the campaign time, and `env` names the entries that are added.
///
/// # Errors
///
/// [`EngineError::Malformed`] for a creature, a level above 20, a class line
/// that is not on the sheet, or a choice no level can offer, and
/// [`EngineError::Content`] when the reference source fails.
pub(crate) fn apply(
    before: &StatblockEntity,
    choices: &LevelUp,
    now: CampaignTime,
    env: &mut dyn CommandEnv,
) -> Result<(StatblockEntity, LevelUpPlan), EngineError> {
    if before.body.profile != Profile::Character {
        return Err(malformed("only a character has class levels"));
    }
    validate(choices)?;
    let mut after = before.clone();
    let index = raise(&mut after.body, &choices.class, env)?;
    if let Some(subclass) = &choices.subclass {
        after.body.levels[index].subclass = Some(subclass.clone());
    }
    raise_scores(&mut after.body, &choices.abilities)?;
    for stat in &choices.release {
        after.body.overrides.remove(stat);
    }

    let content_before = materialize_content(before, env.reference())?;
    let content_after = materialize_content(&after, env.reference())?;
    rules::follow_class_lines(before, &content_before, &mut after, &content_after);
    rules::follow_class_features(
        &before.body.levels,
        &content_before,
        &mut after.body,
        &content_after,
        &mut || FeatureEntryId::from_uuid(env.new_uuid()),
    );
    let features = after
        .body
        .features
        .iter()
        .filter(|feature| before.body.features.iter().all(|old| old.id != feature.id))
        .map(|feature| feature.name.clone())
        .collect();
    let old = Snapshot {
        sheet: before,
        classes: ClassLookup::new(&content_before),
        derived: rules::derive(
            before,
            &RulesContext {
                now,
                content: &content_before,
            },
        ),
    };
    let classes = ClassLookup::new(&content_after);
    let line = after.body.levels[index].clone();
    let data = classes.class(&line.class);
    let second = before.body.levels.len() < after.body.levels.len() && index > 0;
    let proficiencies = match data.and_then(|data| data.multiclass.as_ref()) {
        Some(multiclass) if second => {
            let proficiencies = &mut after.body.proficiencies;
            [
                gain(&mut proficiencies.armor, &multiclass.armor),
                gain(&mut proficiencies.weapons, &multiclass.weapons),
                gain(&mut proficiencies.tools, &multiclass.tools),
            ]
            .concat()
        }
        _ => Vec::new(),
    };
    if before.body.levels.is_empty()
        && after.body.proficiencies.saves.is_empty()
        && let Some(data) = data
    {
        after.body.proficiencies.saves = data.saves.iter().copied().collect();
    }
    for skill in &choices.skills {
        after
            .body
            .proficiencies
            .skills
            .entry(*skill)
            .or_insert(SkillProficiency::Proficient);
    }
    if let Some(feat) = &choices.feat {
        after.body.features.push(feat_entry(feat, env.new_uuid()));
    }
    learn(&mut after.body, &line, data, &choices.spells, env)?;

    let derived = rules::derive(
        &after,
        &RulesContext {
            now,
            content: &content_after,
        },
    );
    let hit_points = hit_points(&old, &derived, &line, data, choices.hit_die_roll)?;
    let hp = &mut after.body.hp;
    hp.max = hit_points.maximum;
    // Somebody at 0 is still down after the level.
    if hp.current > 0 {
        hp.current = hp.current.saturating_add(hit_points.gained);
    }

    let requirements = if second {
        requirements(&old, &line, data)
    } else {
        Vec::new()
    };
    let offers = offers(&old, &line, data, second, env.reference())?;
    let spells = data
        .and_then(|data| data.spellcasting.as_ref())
        .map(|casting| spell_counts(casting, line.level, &derived));
    let missing = missing(&offers, spells, &hit_points, &line, data, &classes, choices);
    let (numbers, kept) = number_changes(&old.derived, &derived);
    let pact = |sheet: &DerivedSheet| sheet.slots.pact.map(|pact| pact.level);
    let plan = LevelUpPlan {
        class: rules::class_name(&line.class),
        class_level: line.level,
        total_level: total(&after.body),
        hit_points,
        numbers,
        kept,
        trackers: tracker_changes(&old.derived, &derived),
        pact_level: pact(&derived).filter(|level| Some(*level) != pact(&old.derived)),
        features,
        improvements: rows(data, line.level, ClassFeatureKind::Improvement)
            .map(str::to_owned)
            .collect(),
        proficiencies,
        requirements,
        offers,
        spells,
        missing,
    };
    Ok((after, plan))
}

/// Says what [`apply`] would change, without an environment to change it in.
///
/// # Errors
///
/// As [`apply`].
pub(crate) fn plan(
    before: &StatblockEntity,
    choices: &LevelUp,
    reference: &dyn ReferenceSource,
    now: CampaignTime,
) -> Result<LevelUpPlan, EngineError> {
    let (_, plan) = apply(before, choices, now, &mut PreviewEnv { reference })?;
    Ok(plan)
}

/// The environment of a preview: nothing it makes is stored.
struct PreviewEnv<'a> {
    reference: &'a dyn ReferenceSource,
}

impl CommandEnv for PreviewEnv<'_> {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(0)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        self.reference
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "a preview has no dice".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// The character before the level.
struct Snapshot<'a> {
    sheet: &'a StatblockEntity,
    classes: ClassLookup<'a>,
    derived: DerivedSheet,
}

fn malformed(reason: impl Into<String>) -> EngineError {
    EngineError::Malformed {
        reason: reason.into(),
    }
}

fn total(body: &StatblockBody) -> i32 {
    body.levels
        .iter()
        .fold(0, |sum, line| sum.saturating_add(line.level))
}

fn validate(choices: &LevelUp) -> Result<(), EngineError> {
    let points = choices
        .abilities
        .values()
        .fold(0_u8, |sum, points| sum.saturating_add(*points));
    if points > ABILITY_POINTS {
        return Err(malformed(format!(
            "a level adds at most {ABILITY_POINTS} points to ability scores, got {points}"
        )));
    }
    for (what, choice) in [
        ("class", class_choice(&choices.class)),
        ("subclass", choices.subclass.as_ref()),
        ("feat", choices.feat.as_ref()),
    ] {
        let Some(choice) = choice else { continue };
        match choice {
            RefOrText::Ref(link) if link.id.kind() != what => {
                return Err(malformed(format!("reference {} is not a {what}", link.id)));
            }
            RefOrText::Text(name) if name.trim().is_empty() => {
                return Err(malformed(format!("the {what} needs a name")));
            }
            RefOrText::Ref(_) | RefOrText::Text(_) => {}
        }
    }
    if let LevelIn::Class {
        hit_die: Some(sides),
        ..
    } = choices.class
        && !(2..=MAX_SIDES).contains(&sides)
    {
        return Err(malformed(format!(
            "a hit die has 2 to {MAX_SIDES} sides, got {sides}"
        )));
    }
    Ok(())
}

fn class_choice(class: &LevelIn) -> Option<&RefOrText> {
    match class {
        LevelIn::Line(_) => None,
        LevelIn::Class { class, .. } => Some(class),
    }
}

/// Adds the level to its class line, or starts one, and says which line it is.
fn raise(
    body: &mut StatblockBody,
    class: &LevelIn,
    env: &mut dyn CommandEnv,
) -> Result<usize, EngineError> {
    if total(body) >= MAX_LEVEL {
        return Err(malformed(format!(
            "a character has at most {MAX_LEVEL} levels"
        )));
    }
    let known = match class {
        LevelIn::Line(id) => Some(
            body.levels
                .iter()
                .position(|line| line.id == *id)
                .ok_or_else(|| malformed("that class is not on the sheet"))?,
        ),
        LevelIn::Class { class, .. } => {
            let name = rules::class_name(class);
            body.levels.iter().position(|line| {
                rules::class_name(&line.class)
                    .trim()
                    .eq_ignore_ascii_case(name.trim())
            })
        }
    };
    if let Some(index) = known {
        body.levels[index].level += 1;
        return Ok(index);
    }
    if let LevelIn::Class { class, hit_die } = class {
        body.levels.push(ClassLevel {
            id: ClassLevelId::from_uuid(env.new_uuid()),
            class: class.clone(),
            level: 1,
            subclass: None,
            hit_die: *hit_die,
            caster: None,
        });
    }
    Ok(body.levels.len() - 1)
}

fn raise_scores(
    body: &mut StatblockBody,
    points: &BTreeMap<Ability, u8>,
) -> Result<(), EngineError> {
    for (ability, points) in points.iter().filter(|(_, points)| **points > 0) {
        let abilities = &mut body.abilities;
        let score = match ability {
            Ability::Strength => &mut abilities.strength,
            Ability::Dexterity => &mut abilities.dexterity,
            Ability::Constitution => &mut abilities.constitution,
            Ability::Intelligence => &mut abilities.intelligence,
            Ability::Wisdom => &mut abilities.wisdom,
            Ability::Charisma => &mut abilities.charisma,
        };
        let raised = score.saturating_add(i32::from(*points));
        if raised > MAX_SCORE {
            return Err(malformed(format!(
                "a level cannot raise a score above {MAX_SCORE}, got {raised}"
            )));
        }
        *score = raised;
    }
    Ok(())
}

/// Adds the names a proficiency box does not have yet, and says which.
fn gain(text: &mut String, names: &[String]) -> Vec<String> {
    let lower = text.to_lowercase();
    // "All armor" covers every kind of armor, as "all weapons" does weapons.
    let covered = |name: &str| {
        let last = name.rsplit(' ').next().unwrap_or(name);
        lower.contains(name) || lower.contains(&format!("all {last}"))
    };
    let new: Vec<String> = names
        .iter()
        .filter(|name| !covered(&name.to_lowercase()))
        .cloned()
        .collect();
    for name in &new {
        if !text.trim().is_empty() {
            text.push_str(", ");
        }
        text.push_str(name);
    }
    new
}

fn feat_entry(feat: &RefOrText, id: Uuid) -> FeatureEntry {
    let (name, reference) = match feat {
        RefOrText::Ref(link) => (link.name.clone(), Some(link.id.clone())),
        RefOrText::Text(name) => (name.trim().to_owned(), None),
    };
    FeatureEntry {
        id: FeatureEntryId::from_uuid(id),
        category: FeatureCategory::Feat,
        name,
        reference,
        text: None,
        resource_id: None,
        modifiers: Vec::new(),
        ext: Ext::default(),
    }
}

/// Writes new spells into the block of the class, which is started when there
/// is none.
fn learn(
    body: &mut StatblockBody,
    line: &ClassLevel,
    data: Option<&ClassData>,
    spells: &[NewSpell],
    env: &mut dyn CommandEnv,
) -> Result<(), EngineError> {
    if spells.is_empty() {
        return Ok(());
    }
    let mut entries = Vec::with_capacity(spells.len());
    for spell in spells {
        entries.push(SpellEntry {
            id: Id::from_uuid(env.new_uuid()),
            name: validated_spell_name(&spell.name, spell.reference.as_ref(), spell.level)?,
            reference: spell.reference.clone(),
            level: spell.level,
            prepared: spell.prepared,
        });
    }
    let class = rules::class_name(&line.class);
    let blocks = &mut body.spellcasting;
    let own = blocks.iter().position(|block| {
        rules::class_name(&block.source)
            .trim()
            .eq_ignore_ascii_case(class.trim())
    });
    // A subclass or a homebrew class may cast without saying how; then the
    // only block there is has to be the one.
    let index = own.or(
        (data.is_none_or(|data| data.spellcasting.is_none()) && blocks.len() == 1).then_some(0),
    );
    if let Some(index) = index {
        blocks[index].spells.extend(entries);
        return Ok(());
    }
    let Some(casting) = data.and_then(|data| data.spellcasting.as_ref()) else {
        return Err(malformed(format!(
            "`{class}` has no spellcasting ability; add its spells on the sheet"
        )));
    };
    blocks.push(SpellcastingBlock {
        id: Id::from_uuid(env.new_uuid()),
        source: line.class.clone(),
        ability: casting.ability,
        spells: entries,
    });
    Ok(())
}

fn hit_points(
    old: &Snapshot<'_>,
    derived: &DerivedSheet,
    line: &ClassLevel,
    data: Option<&ClassData>,
    roll: Option<u8>,
) -> Result<HitPointGain, EngineError> {
    let modifier =
        |sheet| rules::stat_value(sheet, KnownStat::AbilityModifier(Ability::Constitution));
    let levels = total(&old.sheet.body);
    let constitution = modifier(derived);
    let earlier_levels = constitution
        .saturating_sub(modifier(&old.derived))
        .saturating_mul(levels);
    let die = line.hit_die.or(data.map(|data| data.hit_die));
    let first = levels == 0;
    if let Some(roll) = roll
        && !(1..=die.unwrap_or(MAX_SIDES)).contains(&roll)
    {
        return Err(malformed(format!(
            "a hit die with {} sides cannot show {roll}",
            die.unwrap_or(MAX_SIDES)
        )));
    }
    let average = die.map(|die| {
        let die = i32::from(die);
        if first { die } else { die / 2 + 1 }
    });
    let rolled = roll.map(i32::from).or(average);
    let gained = rolled
        .map_or(0, |rolled| rolled.saturating_add(constitution).max(1))
        .saturating_add(earlier_levels)
        .max(0);
    let maximum = old
        .sheet
        .body
        .hp
        .max
        .checked_add(gained)
        .ok_or_else(|| malformed("the hit point maximum is too high"))?;
    Ok(HitPointGain {
        die,
        first,
        constitution,
        earlier_levels,
        average,
        rolled,
        gained,
        maximum,
    })
}

/// The scores that every class on the sheet and the new one ask for.
fn requirements(
    old: &Snapshot<'_>,
    line: &ClassLevel,
    data: Option<&ClassData>,
) -> Vec<Requirement> {
    let before = old
        .sheet
        .body
        .levels
        .iter()
        .map(|line| (line, old.classes.class(&line.class)));
    before
        .chain([(line, data)])
        .filter_map(|(line, data)| Some((line, data?.multiclass.as_ref()?)))
        .flat_map(|(line, multiclass)| {
            multiclass.requires.iter().map(|needed| Requirement {
                class: rules::class_name(&line.class),
                any_of: needed.any_of.clone(),
                minimum: needed.minimum.into(),
                score: needed
                    .any_of
                    .iter()
                    .map(|ability| {
                        rules::stat_value(&old.derived, KnownStat::AbilityScore(*ability))
                    })
                    .max()
                    .unwrap_or(0),
            })
        })
        .collect()
}

/// The names a class table has for exactly this level.
fn rows(
    data: Option<&ClassData>,
    level: i32,
    kind: ClassFeatureKind,
) -> impl Iterator<Item = &str> {
    data.into_iter()
        .flat_map(|data| &data.features)
        .filter(move |feature| i32::from(feature.level) == level && feature.kind == kind)
        .map(|feature| feature.name.as_str())
}

fn offers(
    old: &Snapshot<'_>,
    line: &ClassLevel,
    data: Option<&ClassData>,
    second: bool,
    reference: &dyn ReferenceSource,
) -> Result<Offers, EngineError> {
    // One that was skipped at an earlier level is still open.
    let open = old
        .sheet
        .body
        .levels
        .iter()
        .find(|known| known.id == line.id)
        .is_none_or(|known| known.subclass.is_none());
    let choice = data
        .into_iter()
        .flat_map(|data| &data.features)
        .find(|feature| feature.kind == ClassFeatureKind::Subclass)
        .filter(|feature| open && i32::from(feature.level) <= line.level);
    let subclass = match choice {
        Some(feature) => Some(SubclassOffer {
            name: feature.name.clone(),
            known: reference
                .subclasses(&rules::class_name(&line.class))
                .map_err(EngineError::Content)?,
        }),
        None => None,
    };
    let points = rows(data, line.level, ClassFeatureKind::AbilityScores).next();
    let skills = data
        .and_then(|data| data.multiclass.as_ref())
        .and_then(|multiclass| multiclass.skills.clone())
        .filter(|_| second);
    Ok(Offers {
        subclass,
        ability_points: points.map_or(0, |_| ABILITY_POINTS),
        skills,
    })
}

fn spell_counts(casting: &ClassSpellcasting, level: i32, derived: &DerivedSheet) -> SpellCounts {
    let at = |counts: &[u8], level: i32| {
        usize::try_from(level - 1)
            .ok()
            .and_then(|index| counts.get(index).or(counts.last()))
            .map_or(0, |count| usize::from(*count))
    };
    let new = |counts: &[u8]| at(counts, level).saturating_sub(at(counts, level - 1));
    SpellCounts {
        ability: casting.ability,
        cantrips: new(&casting.cantrips),
        learned: new(&casting.spells),
        prepared: casting
            .spells
            .is_empty()
            .then(|| rules::prepared_spells(level, casting, derived)),
        highest_level: rules::highest_spell_level(casting.progression, level),
    }
}

fn missing(
    offers: &Offers,
    spells: Option<SpellCounts>,
    hit_points: &HitPointGain,
    line: &ClassLevel,
    data: Option<&ClassData>,
    classes: &ClassLookup<'_>,
    choices: &LevelUp,
) -> Vec<Missing> {
    let mut missing = Vec::new();
    if hit_points.rolled.is_none() {
        missing.push(Missing::HitPoints);
    }
    if let Some(offer) = &offers.subclass
        && line.subclass.is_none()
    {
        missing.push(Missing::Subclass(offer.name.clone()));
    }
    if line.subclass.is_some() && classes.subclass(line).is_none() {
        let names = rows(data, line.level, ClassFeatureKind::Subclass);
        missing.extend(names.map(|name| Missing::SubclassFeature(name.to_owned())));
    }
    let spent = choices
        .abilities
        .values()
        .fold(0_u8, |sum, points| sum.saturating_add(*points));
    let points = offers.ability_points.saturating_sub(spent);
    if points > 0 && choices.feat.is_none() {
        missing.push(Missing::AbilityPoints(points));
    }
    let skills = offers.skills.as_ref().map_or(0, |choice| {
        usize::from(choice.choose).saturating_sub(choices.skills.len())
    });
    if skills > 0 {
        missing.push(Missing::Skills(skills));
    }
    if let Some(counts) = spells {
        let chosen = |cantrip: bool| {
            choices
                .spells
                .iter()
                .filter(|spell| (spell.level == Some(0)) == cantrip)
                .count()
        };
        let cantrips = counts.cantrips.saturating_sub(chosen(true));
        if cantrips > 0 {
            missing.push(Missing::Cantrips(cantrips));
        }
        let learned = counts.learned.saturating_sub(chosen(false));
        if learned > 0 {
            missing.push(Missing::Spells(learned));
        }
    }
    missing
}

fn number_changes(
    before: &DerivedSheet,
    after: &DerivedSheet,
) -> (Vec<NumberChange>, Vec<KeptNumber>) {
    let mut numbers = Vec::new();
    let mut kept = Vec::new();
    for (stat, value) in &after.values {
        let old = before.values.get(stat);
        let (Some(calculated), Some(was)) = (value.computed, old.and_then(|old| old.computed))
        else {
            continue;
        };
        match value.override_value {
            Some(OverrideValue::Int(written)) if calculated != was => kept.push(KeptNumber {
                stat: stat.clone(),
                written,
                calculated,
            }),
            Some(_) => {}
            None => {
                // A released number changes from what was written.
                let was = match old.and_then(|old| old.effective.as_ref()) {
                    Some(OverrideValue::Int(shown)) => *shown,
                    _ => was,
                };
                if calculated != was {
                    numbers.push(NumberChange {
                        stat: stat.clone(),
                        before: was,
                        after: calculated,
                    });
                }
            }
        }
    }
    (numbers, kept)
}

fn tracker_changes(before: &DerivedSheet, after: &DerivedSheet) -> Vec<TrackerChange> {
    let counts = |sheet: &DerivedSheet| {
        let spell = sheet.slots.spell.iter().map(|(level, count)| {
            let level = i32::from(*level);
            (ResourceKind::SpellSlot { level }, *count)
        });
        let pact = sheet
            .slots
            .pact
            .map(|pact| (ResourceKind::PactSlot, pact.count));
        let dice = sheet.hit_dice.iter().map(|(sides, count)| {
            let sides = i32::from(*sides);
            (ResourceKind::HitDie { sides }, *count)
        });
        dice.chain(spell).chain(pact).collect::<Vec<_>>()
    };
    let old = counts(before);
    counts(after)
        .into_iter()
        .filter_map(|(kind, after)| {
            let before = old
                .iter()
                .find(|(known, _)| *known == kind)
                .map_or(0, |(_, count)| *count);
            (before != after).then_some(TrackerChange {
                kind,
                before,
                after,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
