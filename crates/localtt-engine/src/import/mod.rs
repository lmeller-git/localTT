//! Reading a filled-in character sheet (see `docs/engine.md` section 6.1).
//!
//! The official 2014 sheet is a form with one named field per box. What a box
//! says is taken over where it can be read; the rest is listed, so that nothing
//! gets lost without a word.

mod form;
mod parse;

pub use form::FormFields;
use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        Ability,
        AttackEntry,
        AttackEntryId,
        AttackKind,
        CampaignTime,
        ClassLevel,
        ClassLevelId,
        Coins,
        ContentRef,
        DeathSaves,
        EntityId,
        EntityKind,
        Ext,
        FeatureCategory,
        FeatureEntry,
        FeatureEntryId,
        Formula,
        InlineItem,
        InventoryEntry,
        InventoryEntryId,
        InventoryItem,
        ItemKind,
        ItemState,
        KnownStat,
        OverrideValue,
        PlayerId,
        Proficiencies,
        Recharge,
        RefOrText,
        Resource,
        ResourceId,
        ResourceKind,
        Skill,
        SkillProficiency,
        SpellEntry,
        SpellcastingBlock,
        SpellcastingBlockId,
        StatKey,
        StatblockEntity,
    },
};

use crate::{
    commands::MAX_ENTITY_NAME,
    content::{
        ContentData,
        ContentKind,
        ContentSummary,
        ReferenceSource,
        entry_named,
        materialize_content,
    },
    error::EngineError,
    rules::{self, DerivedSheet, RulesContext, SheetCheck, WrittenNumbers},
    services::check_draft,
    transfer,
};

/// The highest level of a character.
const MAX_LEVEL: i32 = 20;

/// Equipment longer than this is a sentence and not an item.
const LONGEST_ITEM: usize = 80;

/// Longer lists are left as text, so that no file makes the search run for long.
const MOST_ITEMS: usize = 200;

/// A longer class line is no class line.
const LONGEST_CLASS_LINE: usize = 200;

/// A character read from a sheet, not yet in the campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedSheet {
    /// The character, as far as it could be read.
    pub sheet: StatblockEntity,
    /// The boxes that were not understood.
    pub unread: Vec<Unread>,
    /// How the numbers on the sheet compare with the rules.
    pub check: SheetCheck,
    /// Set when the file carried the character as data, so that nothing had to
    /// be read from boxes.
    pub carried: Option<Carried>,
}

/// About a character that a file carried as data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carried {
    /// A newer version wrote the file. What this one does not know is missing
    /// from the sheet.
    pub newer: bool,
}

/// A box that has to be filled by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    /// The box, as the sheet names it.
    pub label: String,
    /// What is written there; empty when something is missing.
    pub text: String,
}

/// Reads the official 2014 character sheet. `None` when these are the fields of
/// another form.
///
/// Calculated numbers are left to the rules: where the sheet says something
/// else, the check has a finding. Armor class and attacks are taken as written,
/// because the sheet does not say how they came about.
///
/// # Errors
///
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn read_sheet(
    fields: FormFields,
    owner: PlayerId,
    reference: &dyn ReferenceSource,
) -> Result<Option<ImportedSheet>, EngineError> {
    if !fields.is_official_sheet() {
        return Ok(None);
    }
    let reader = Reader {
        fields,
        reference,
        unread: Vec::new(),
        written: WrittenNumbers::default(),
    };
    reader.read(owner).map(Some)
}

/// Takes a character that a file carried as data, for `owner`.
///
/// `copy` is the id it gets when its own is taken; the copy remembers where it
/// came from.
///
/// # Errors
///
/// [`EngineError::Malformed`] for anything but a player character, and
/// [`EngineError::Content`] when the reference source fails.
#[inline]
pub fn take_character(
    character: StatblockEntity,
    carried: Carried,
    owner: PlayerId,
    copy: Option<EntityId>,
    reference: &dyn ReferenceSource,
) -> Result<ImportedSheet, EngineError> {
    transfer::require_character(&character)?;
    let now = CampaignTime::from_seconds(0);
    let mut sheet = transfer::portable(character, now);
    sheet.owner = owner;
    if let Some(copy) = copy {
        sheet = transfer::copy_of(sheet, copy);
    }
    let check = check_draft(&sheet, &WrittenNumbers::default(), reference, now)?;
    Ok(ImportedSheet {
        sheet,
        unread: Vec::new(),
        check,
        carried: Some(carried),
    })
}

/// Works through the form. Every box is taken out when it is read, so what is
/// left at the end was not understood.
struct Reader<'a> {
    fields: FormFields,
    reference: &'a dyn ReferenceSource,
    unread: Vec<Unread>,
    written: WrittenNumbers,
}

impl Reader<'_> {
    fn read(mut self, owner: PlayerId) -> Result<ImportedSheet, EngineError> {
        let mut sheet = self.outline(owner);
        self.identity(&mut sheet)?;
        self.classes(&mut sheet)?;
        // Skills and slots are read against what the classes and scores give.
        let content = materialize_content(&sheet, self.reference)?;
        let context = RulesContext {
            now: CampaignTime::from_seconds(0),
            content: &content,
        };
        let derived = rules::derive(&sheet, &context);
        self.proficiencies(&mut sheet.body.proficiencies, &derived);
        rules::fill_from_classes(&mut sheet.body, &content, &mut FeatureEntryId::new);
        self.vitals(&mut sheet);
        self.hit_dice(&mut sheet, &derived);
        self.slots(&mut sheet, &derived);
        self.magic(&mut sheet)?;
        self.attacks(&mut sheet);
        self.features(&mut sheet);
        self.equipment(&mut sheet)?;
        self.story(&mut sheet);
        self.leftovers();
        let check = check_draft(&sheet, &self.written, self.reference, context.now)?;
        Ok(ImportedSheet {
            sheet,
            unread: self.unread,
            check,
            carried: None,
        })
    }

    fn unread(&mut self, label: impl Into<String>, text: impl Into<String>) {
        self.unread.push(Unread {
            label: label.into(),
            text: text.into(),
        });
    }

    /// Takes the number out of a box; anything else written there is listed.
    fn number(&mut self, field: &str, label: &str) -> Option<i32> {
        let text = self.fields.take(field);
        if text.is_empty() {
            return None;
        }
        let number = parse::number(&text);
        if number.is_none() {
            self.unread(label, text);
        }
        number
    }

    /// Takes a number that every character has.
    fn required(&mut self, field: &str, label: &str) -> Option<i32> {
        if self.fields.is_empty(field) {
            self.unread(label, "");
        }
        self.number(field, label)
    }

    /// Takes a number that the rules also calculate.
    fn stat(&mut self, field: &str, label: &str, stat: KnownStat) -> Option<i32> {
        let written = self.number(field, label)?;
        self.written.stats.insert(StatKey::Known(stat), written);
        Some(written)
    }

    fn find(&self, kind: ContentKind, name: &str) -> Result<Option<ContentSummary>, EngineError> {
        entry_named(kind, name, self.reference).map_err(EngineError::Content)
    }

    /// Links a name to the entry that is called exactly that.
    fn link(&self, kind: ContentKind, name: String) -> Result<Option<RefOrText>, EngineError> {
        if name.is_empty() {
            return Ok(None);
        }
        Ok(Some(match self.find(kind, &name)? {
            Some(entry) => RefOrText::Ref(ContentRef {
                id: entry.id,
                name: entry.name,
            }),
            None => RefOrText::Text(name),
        }))
    }

    /// The document with what every sheet needs: a name, scores, hit points.
    fn outline(&mut self, owner: PlayerId) -> StatblockEntity {
        let mut name = self.fields.take("CharacterName");
        if name.is_empty() || name.chars().count() > MAX_ENTITY_NAME {
            self.unread("Character name", name);
            name = "Unnamed".to_owned();
        }
        let [
            strength,
            dexterity,
            constitution,
            intelligence,
            wisdom,
            charisma,
        ] = form::ABILITIES.map(|row| self.score(&row));
        let current = self.number("HPCurrent", "Current hit points");
        let max = self.required("HPMax", "Maximum hit points");
        let max = max.or(current).unwrap_or(1).max(1);
        let mut builder = StatblockBuilder::character();
        builder
            .abilities(Abilities {
                strength,
                dexterity,
                constitution,
                intelligence,
                wisdom,
                charisma,
            })
            .hp(max, current.unwrap_or(max).clamp(0, max));
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), name, owner)
            .expect("abilities and hit points are set, and the kind fits")
    }

    /// Reads one ability. Score and modifier share a box, and players put them
    /// either way round; the score is always the larger one.
    fn score(&mut self, row: &form::AbilityRow) -> i32 {
        let label = rules::ability_label(row.ability);
        if self.fields.is_empty(row.score) && self.fields.is_empty(row.modifier) {
            self.unread(label, "");
        }
        let written = [row.score, row.modifier].map(|field| {
            let text = self.fields.take(field);
            let number = parse::number(&text);
            if number.is_none() && !text.is_empty() {
                self.unread(label, text.clone());
            }
            number.map(|number| (number, text))
        });
        let (score, modifier) = match written {
            [Some((first, _)), Some((second, _))] => (first.max(second), Some(first.min(second))),
            [Some((number, text)), None] | [None, Some((number, text))] => {
                if text.starts_with(['+', '-']) || number <= form::HIGHEST_LONE_MODIFIER {
                    self.unread(format!("{label} score"), "");
                    (10 + 2 * number, None)
                } else {
                    (number, None)
                }
            }
            [None, None] => (10, None),
        };
        if let Some(modifier) = modifier {
            let stat = StatKey::Known(KnownStat::AbilityModifier(row.ability));
            self.written.stats.insert(stat, modifier);
        }
        if !(1..=30).contains(&score) {
            self.unread(format!("{label} score"), score.to_string());
            return 10;
        }
        score
    }

    fn identity(&mut self, sheet: &mut StatblockEntity) -> Result<(), EngineError> {
        let race = self.fields.take("Race");
        let background = self.fields.take("Background");
        sheet.body.identity.race = self.link(ContentKind::Race, race)?;
        sheet.body.identity.background = self.link(ContentKind::Background, background)?;
        sheet.body.identity.alignment = self.fields.take("Alignment");
        let label = "Experience points";
        let experience = self.number("XP", label).unwrap_or_default();
        match u32::try_from(experience) {
            Ok(points) => sheet.body.identity.experience = (points > 0).then_some(points),
            Err(_) => self.unread(label, experience.to_string()),
        }
        Ok(())
    }

    fn classes(&mut self, sheet: &mut StatblockEntity) -> Result<(), EngineError> {
        let text = self.fields.take("ClassLevel");
        let parts = if text.len() > LONGEST_CLASS_LINE {
            Vec::new()
        } else {
            parse::class_parts(&text)
        };
        let mut clear = !parts.is_empty();
        for part in parts {
            let (class, subclass) = self.class(part.name, part.subclass)?;
            let level = part.level.filter(|level| (1..=MAX_LEVEL).contains(level));
            clear &= level.is_some();
            sheet.body.levels.push(ClassLevel {
                id: ClassLevelId::new(),
                class,
                level: level.unwrap_or(1),
                subclass,
                hit_die: None,
                caster: None,
            });
        }
        if !clear {
            self.unread("Class & level", text);
        }
        Ok(())
    }

    /// Finds the class in a name such as `Champion Fighter`; the other words are
    /// the subclass.
    fn class(
        &self,
        name: String,
        subclass: Option<String>,
    ) -> Result<(RefOrText, Option<RefOrText>), EngineError> {
        let link = |entry: ContentSummary| {
            RefOrText::Ref(ContentRef {
                id: entry.id,
                name: entry.name,
            })
        };
        let subclass_link = |words: String| self.link(ContentKind::Subclass, words);
        if let Some(entry) = self.find(ContentKind::Class, &name)? {
            return Ok((link(entry), subclass_link(subclass.unwrap_or_default())?));
        }
        let words: Vec<&str> = name.split_whitespace().collect();
        for (index, word) in words.iter().enumerate() {
            if let Some(entry) = self.find(ContentKind::Class, word)? {
                let rest: Vec<&str> = [&words[..index], &words[index + 1..]].concat();
                let words = subclass.unwrap_or_else(|| rest.join(" "));
                return Ok((link(entry), subclass_link(words)?));
            }
        }
        Ok((
            RefOrText::Text(name),
            subclass_link(subclass.unwrap_or_default())?,
        ))
    }

    fn proficiencies(&mut self, target: &mut Proficiencies, derived: &DerivedSheet) {
        let value = |stat| {
            let value = derived.values.get(&StatKey::Known(stat));
            value.and_then(|value| value.computed).unwrap_or_default()
        };
        let bonus = value(KnownStat::ProficiencyBonus);
        self.stat(
            "ProfBonus",
            "Proficiency bonus",
            KnownStat::ProficiencyBonus,
        );
        // Whoever ticks no circle at all still wrote the bonuses down.
        let ticks = self.fields.any_proficiency();
        for row in form::ABILITIES {
            let label = format!("{} save", rules::ability_label(row.ability));
            let stat = KnownStat::Save(row.ability);
            let written = self.stat(row.save, &label, stat);
            let inferred = !ticks && written == Some(value(stat) + bonus);
            if self.fields.checked(row.save_circle) || inferred {
                target.saves.insert(row.ability);
            }
        }
        for (index, skill) in rules::SKILLS.into_iter().enumerate() {
            let field = form::SKILL_FIELDS[index];
            let stat = KnownStat::Skill(skill);
            let written = self.stat(field, field, stat);
            let above = written.map(|written| written - value(stat));
            let level = if above == Some(2 * bonus) {
                Some(SkillProficiency::Expertise)
            } else if self.fields.checked(&form::skill_circle(index))
                || (!ticks && above == Some(bonus))
            {
                Some(SkillProficiency::Proficient)
            } else {
                None
            };
            if let Some(level) = level {
                target.skills.insert(skill, level);
            }
        }
        self.stat("Initiative", "Initiative", KnownStat::Initiative);
        self.stat(
            "Passive",
            "Passive Perception",
            KnownStat::PassiveScore(Skill::Perception),
        );
        let text = self.fields.take("ProficienciesLang");
        let known = parse::proficiencies(&text);
        target.armor = known.armor;
        target.weapons = known.weapons;
        target.tools = known.tools;
        target.languages = known.languages;
    }

    fn vitals(&mut self, sheet: &mut StatblockEntity) {
        if let Some(temp) = self.number("HPTemp", "Temporary hit points") {
            sheet.body.hp.temp = temp.max(0);
        }
        // Armor in the bag is not worn yet, so the calculated value says little.
        if let Some(ac) = self.number("AC", "Armor class") {
            let stat = StatKey::Known(KnownStat::Ac);
            sheet.body.overrides.insert(stat, OverrideValue::Int(ac));
        }
        let speed = self.fields.take("Speed");
        match parse::feet(&speed) {
            Some(feet) => sheet.body.speed.walk_ft = feet,
            None if speed.is_empty() => {}
            None => self.unread("Speed", speed),
        }
        let inspiration = self.fields.take("Inspiration").to_lowercase();
        sheet.body.inspiration = !matches!(inspiration.as_str(), "" | "0" | "no" | "-");
        sheet.body.death_saves = DeathSaves {
            successes: self.fields.count_checked(form::DEATH_SUCCESSES),
            failures: self.fields.count_checked(form::DEATH_FAILURES),
        };
    }

    fn hit_dice(&mut self, sheet: &mut StatblockEntity, derived: &DerivedSheet) {
        let total = self.fields.take("HDTotal");
        let granted = |dice: &Vec<(i32, u8)>| {
            dice.iter()
                .all(|(_, sides)| derived.hit_dice.contains_key(sides))
        };
        match parse::dice(&total).filter(granted) {
            Some(dice) => {
                let dice = dice.into_iter();
                self.written.trackers.extend(dice.map(|(count, sides)| {
                    let sides = sides.into();
                    (ResourceKind::HitDie { sides }, count)
                }));
            }
            // A plain number only repeats the level.
            None if total.is_empty() || parse::number(&total).is_some() => {}
            None => self.unread("Hit dice in total", total),
        }
        let left = self.fields.take("HD");
        if left.is_empty() {
            return;
        }
        let single = match derived.hit_dice.iter().collect::<Vec<_>>()[..] {
            [(&sides, _)] => Some(sides),
            _ => None,
        };
        let dice = parse::dice(&left)
            .or_else(|| Some(vec![(parse::number(&left)?, single?)]))
            .filter(granted);
        let Some(dice) = dice else {
            self.unread("Hit dice left", left);
            return;
        };
        for (count, sides) in dice {
            let resource = Spent {
                kind: ResourceKind::HitDie {
                    sides: sides.into(),
                },
                name: format!("Hit dice (d{sides})"),
                max: derived.hit_dice[&sides],
                recharge: Recharge::Long,
            };
            sheet.body.resources.extend(resource.tracker(count));
        }
    }

    fn slots(&mut self, sheet: &mut StatblockEntity, derived: &DerivedSheet) {
        for level in 1..=9_u8 {
            let label = format!("Level {level} slots");
            let total = self.number(&form::slot_field("SlotsTotal", level), &label);
            let left = self.fields.take(&form::slot_field("SlotsRemaining", level));
            let slot = ResourceKind::SpellSlot {
                level: level.into(),
            };
            let pact = derived.slots.pact.filter(|pact| pact.level == level);
            let spent = match (derived.slots.spell.get(&level), pact) {
                (Some(&max), _) => Some(Spent {
                    kind: slot,
                    name: label.clone(),
                    max,
                    recharge: Recharge::Long,
                }),
                (None, Some(pact)) => Some(Spent {
                    kind: ResourceKind::PactSlot,
                    name: "Pact slots".to_owned(),
                    max: pact.count,
                    recharge: Recharge::Short,
                }),
                (None, None) => None,
            };
            let left_number = parse::number(&left);
            match (spent, total) {
                (Some(spent), Some(total)) => {
                    self.written.trackers.push((spent.kind, total));
                    if let Some(left) = left_number.filter(|left| *left < total) {
                        sheet.body.resources.extend(spent.tracker(left));
                    }
                }
                // The classes on the sheet give no such slots.
                (None, Some(total)) if total > 0 => self.unread(&label, total.to_string()),
                _ => {}
            }
            let counted = left_number.is_some_and(|left| left == 0 || total.is_some());
            if !counted && !left.is_empty() {
                self.unread(format!("{label} left"), left);
            }
        }
    }

    fn magic(&mut self, sheet: &mut StatblockEntity) -> Result<(), EngineError> {
        let class = self.fields.take("Spellcasting Class 2");
        let ability = self.fields.take("SpellcastingAbility 2");
        let dc = self.stat("SpellSaveDC 2", "Spell save DC", KnownStat::SpellDc);
        let attack = KnownStat::Attack(AttackKind::Spell);
        let attack = self.stat("SpellAtkBonus 2", "Spell attack bonus", attack);
        let mut spells = Vec::new();
        for (level, name, ticked) in self.fields.take_spells() {
            let entry = self.find(ContentKind::Spell, &name)?;
            let mut spell =
                SpellEntry::new(entry.as_ref().map_or(name, |entry| entry.name.clone()))
                    .with_level(level)
                    .with_prepared(level == 0 || ticked);
            spell.reference = entry.map(|entry| entry.id);
            spells.push(spell);
        }
        let casting = self.casting_class(sheet, &class)?;
        if spells.is_empty() && dc.is_none() && attack.is_none() && casting.is_none() {
            return Ok(());
        }
        let known = casting.as_ref().is_some_and(|casting| casting.knows);
        if known {
            for spell in &mut spells {
                spell.prepared = true;
            }
        }
        let written = parse::ability(&ability);
        if written.is_none() && !ability.is_empty() {
            self.unread("Spellcasting ability", ability);
        }
        let given = casting.as_ref().map(|casting| casting.ability);
        let ability = written.or(given).unwrap_or_else(|| {
            self.unread("Spellcasting ability", "");
            Ability::Intelligence
        });
        let source = match casting {
            Some(casting) => casting.class,
            None => RefOrText::Text(if class.is_empty() {
                "Spells".to_owned()
            } else {
                class
            }),
        };
        sheet.body.spellcasting.push(SpellcastingBlock {
            id: SpellcastingBlockId::new(),
            source,
            ability,
            spells,
        });
        Ok(())
    }

    /// The class on the sheet that casts: the one `written` on the spell page,
    /// else the first.
    fn casting_class(
        &self,
        sheet: &StatblockEntity,
        written: &str,
    ) -> Result<Option<CastingClass>, EngineError> {
        let mut first = None;
        for line in &sheet.body.levels {
            let RefOrText::Ref(link) = &line.class else {
                continue;
            };
            let entry = self.reference.get(&link.id).map_err(EngineError::Content)?;
            let Some(ContentData::Class(class)) = entry.map(|entry| entry.data) else {
                continue;
            };
            let Some(casting) = class.spellcasting else {
                continue;
            };
            let found = CastingClass {
                class: line.class.clone(),
                ability: casting.ability,
                knows: !casting.spells.is_empty(),
            };
            if written.to_lowercase().contains(&link.name.to_lowercase()) {
                return Ok(Some(found));
            }
            first.get_or_insert(found);
        }
        Ok(first)
    }

    fn attacks(&mut self, sheet: &mut StatblockEntity) {
        for row in form::WEAPONS {
            let name = self.fields.take(row.name);
            let bonus = self.number(row.bonus, "Attack bonus");
            let damage_text = self.fields.take(row.damage);
            if name.is_empty() && bonus.is_none() && damage_text.is_empty() {
                continue;
            }
            sheet.body.attacks.push(AttackEntry {
                id: AttackEntryId::new(),
                name: if name.is_empty() {
                    "Attack".to_owned()
                } else {
                    name
                },
                bonus,
                damage_text,
                from_inventory: None,
            });
        }
    }

    /// Players shorten their features each in their own way, so the boxes stay
    /// one text each.
    fn features(&mut self, sheet: &mut StatblockEntity) {
        for (field, name, category) in [
            (
                "AttacksSpellcasting",
                "Attacks & spellcasting",
                FeatureCategory::Action,
            ),
            (
                "Features and Traits",
                "Features & traits",
                FeatureCategory::Other,
            ),
            (
                "Feat+Traits",
                "Additional features & traits",
                FeatureCategory::Other,
            ),
        ] {
            let text = self.fields.take(field);
            if text.is_empty() {
                continue;
            }
            sheet.body.features.push(FeatureEntry {
                id: FeatureEntryId::new(),
                category,
                name: name.to_owned(),
                reference: None,
                text: Some(text),
                resource_id: None,
                modifiers: Vec::new(),
                ext: Ext::new(),
            });
        }
    }

    fn equipment(&mut self, sheet: &mut StatblockEntity) -> Result<(), EngineError> {
        let mut coin = |field, label| self.number(field, label).unwrap_or_default().max(0);
        sheet.body.coins = Coins {
            cp: coin("CP", "Copper"),
            sp: coin("SP", "Silver"),
            ep: coin("EP", "Electrum"),
            gp: coin("GP", "Gold"),
            pp: coin("PP", "Platinum"),
        };
        let text = self.fields.take("Equipment");
        let parts = parse::list(&text);
        let sentences = parts.iter().any(|part| part.chars().count() > LONGEST_ITEM);
        if sentences || parts.len() > MOST_ITEMS {
            note(&mut sheet.body.notes, "Equipment", &text);
            return Ok(());
        }
        for part in parts {
            let (item, qty) = self.item(part)?;
            sheet.body.inventory.push(InventoryEntry {
                id: InventoryEntryId::new(),
                item,
                qty,
                state: ItemState::Carried,
                attuned: false,
                notes: String::new(),
                unidentified: None,
                shot: 0,
            });
        }
        Ok(())
    }

    /// Finds an item by its exact name. A count in front only counts when the
    /// rest is an item: `50 ft of rope` is no fifty of anything.
    fn item(&self, text: &str) -> Result<(InventoryItem, i32), EngineError> {
        let mut readings = vec![(1, text)];
        if let Some((count, rest)) = parse::counted(text) {
            readings.push((count, rest));
            readings.extend(rest.strip_suffix('s').map(|single| (count, single)));
        }
        for (count, name) in readings {
            if let Some(entry) = self.find(ContentKind::Item, name)? {
                let link = ContentRef {
                    id: entry.id,
                    name: entry.name,
                };
                return Ok((InventoryItem::Ref(link), count));
            }
        }
        let item = InlineItem {
            name: text.to_owned(),
            description: String::new(),
            kind: ItemKind::Gear,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: Ext::new(),
        };
        Ok((InventoryItem::Inline(item), 1))
    }

    fn story(&mut self, sheet: &mut StatblockEntity) {
        let biography = &mut sheet.body.biography;
        for (field, target) in [
            ("PersonalityTraits", &mut biography.personality),
            ("Ideals", &mut biography.ideals),
            ("Bonds", &mut biography.bonds),
            ("Flaws", &mut biography.flaws),
            ("Age", &mut biography.age),
            ("Height", &mut biography.height),
            ("Weight", &mut biography.weight),
            ("Eyes", &mut biography.eyes),
            ("Skin", &mut biography.skin),
            ("Hair", &mut biography.hair),
            ("Backstory", &mut biography.backstory),
        ] {
            *target = self.fields.take(field);
        }
        let groups =
            ["FactionName", "FactionName 1", "Allies"].map(|field| self.fields.take(field));
        biography.allies = groups
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let treasure = self.fields.take("Treasure");
        note(&mut sheet.body.notes, "Treasure", &treasure);
    }

    /// Lists every box that is filled and was not read.
    fn leftovers(&mut self) {
        // The player is known, and the second page repeats the name.
        for repeated in ["PlayerName", "CharacterName 2"] {
            self.fields.take(repeated);
        }
        for (label, text) in self.fields.drain() {
            self.unread(label, text);
        }
    }
}

/// A class line that casts spells.
struct CastingClass {
    class: RefOrText,
    ability: Ability,
    /// Whether it knows its spells instead of preparing them.
    knows: bool,
}

/// Slots or dice of which some are used up.
struct Spent {
    kind: ResourceKind,
    name: String,
    max: i32,
    recharge: Recharge,
}

impl Spent {
    /// The tracker with `left` of them; `None` while nothing is spent, because a
    /// full row needs no tracker.
    fn tracker(self, left: i32) -> Option<Resource> {
        (0..self.max).contains(&left).then(|| Resource {
            id: ResourceId::new(),
            name: self.name,
            kind: self.kind,
            max: Formula::Const(self.max),
            current: left,
            recharge: self.recharge,
        })
    }
}

/// Appends a titled paragraph to the notes.
fn note(notes: &mut String, title: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    if !notes.is_empty() {
        notes.push_str("\n\n");
    }
    notes.push_str(&format!("### {title}\n\n{text}"));
}

#[cfg(test)]
mod tests;
