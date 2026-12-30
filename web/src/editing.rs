//! Drafts of the edit forms and the commands that turn one into the next.
//!
//! A form keeps the draft it started from. Only fields the person changed
//! become commands, so saving a sheet never writes back a value that changed
//! elsewhere in the meantime.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::{
    Abilities,
    Ability,
    AttackEntry,
    AttackEntryId,
    Biography,
    CasterProgression,
    ChallengeRating,
    ClassLevel,
    ClassLevelId,
    Coins,
    ContentRef,
    Defences,
    EntityId,
    Ext,
    FeatureCategory,
    FeatureEntry,
    FeatureEntryId,
    Hp,
    Identity,
    OverrideValue,
    Profile,
    RefOrText,
    Resource,
    ResourceId,
    Size,
    Skill,
    SkillProficiency,
    Speed,
    StatKey,
};
use localtt_protocol::{CommandDto, ProficienciesViewDto, StatblockEditDto, StatblockViewDto};

use crate::{combat::hp_entry_command, commands::linked_or_text, format::ref_text};

/// The hit dice a class can have, by sides.
pub const HIT_DICE: [u8; 5] = [6, 8, 10, 12, 20];

/// The ways of gaining spell slots with their form values and labels.
pub const CASTERS: [(CasterProgression, &str, &str); 4] = [
    (
        CasterProgression::Full,
        "full",
        "Every level, like a wizard",
    ),
    (
        CasterProgression::Half,
        "half",
        "Half the levels, like a paladin",
    ),
    (
        CasterProgression::Third,
        "third",
        "A third of the levels, like an Eldritch Knight",
    ),
    (
        CasterProgression::Pact,
        "pact",
        "Pact slots, like a warlock",
    ),
];

/// The six abilities with their sheet labels, in sheet order.
pub const ABILITIES: [(Ability, &str); 6] = [
    (Ability::Strength, "STR"),
    (Ability::Dexterity, "DEX"),
    (Ability::Constitution, "CON"),
    (Ability::Intelligence, "INT"),
    (Ability::Wisdom, "WIS"),
    (Ability::Charisma, "CHA"),
];

/// The eighteen skills with their sheet labels, in alphabetical order.
pub const SKILLS: [(Skill, &str); 18] = [
    (Skill::Acrobatics, "Acrobatics"),
    (Skill::AnimalHandling, "Animal Handling"),
    (Skill::Arcana, "Arcana"),
    (Skill::Athletics, "Athletics"),
    (Skill::Deception, "Deception"),
    (Skill::History, "History"),
    (Skill::Insight, "Insight"),
    (Skill::Intimidation, "Intimidation"),
    (Skill::Investigation, "Investigation"),
    (Skill::Medicine, "Medicine"),
    (Skill::Nature, "Nature"),
    (Skill::Perception, "Perception"),
    (Skill::Performance, "Performance"),
    (Skill::Persuasion, "Persuasion"),
    (Skill::Religion, "Religion"),
    (Skill::SleightOfHand, "Sleight of Hand"),
    (Skill::Stealth, "Stealth"),
    (Skill::Survival, "Survival"),
];

/// The coin boxes with their sheet labels, in sheet order.
pub const COINS: [&str; 5] = ["CP", "SP", "EP", "GP", "PP"];

/// The sizes in ascending order.
pub const SIZES: [Size; 6] = [
    Size::Tiny,
    Size::Small,
    Size::Medium,
    Size::Large,
    Size::Huge,
    Size::Gargantuan,
];

/// One class line of the sheet form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelDraft {
    /// The id of the line.
    pub id: ClassLevelId,
    /// The class as entered.
    pub class: String,
    /// The subclass as entered; empty means none.
    pub subclass: String,
    /// The level as entered.
    pub level: String,
    /// The class last picked from the reference; it counts while the name
    /// still matches.
    pub link: Option<ContentRef>,
    /// Hit-die sides set by hand; `None` takes them from the class.
    pub hit_die: Option<u8>,
    /// Slot progression set by hand; `None` takes it from the class.
    pub caster: Option<CasterProgression>,
    /// The stored line, unless it is new.
    stored: Option<ClassLevel>,
}

impl LevelDraft {
    /// An empty line at level 1.
    #[must_use]
    pub fn blank() -> Self {
        Self {
            id: ClassLevelId::new(),
            class: String::new(),
            subclass: String::new(),
            level: "1".to_owned(),
            link: None,
            hit_die: None,
            caster: None,
            stored: None,
        }
    }

    fn read(stored: &ClassLevel) -> Self {
        Self {
            id: stored.id,
            class: ref_text(&stored.class).to_owned(),
            subclass: entered(stored.subclass.as_ref()),
            level: stored.level.to_string(),
            link: match &stored.class {
                RefOrText::Ref(class) => Some(class.clone()),
                RefOrText::Text(_) => None,
            },
            hit_die: stored.hit_die,
            caster: stored.caster,
            stored: Some(stored.clone()),
        }
    }

    fn line(&self) -> Result<ClassLevel, String> {
        let stored = self.stored.as_ref();
        Ok(ClassLevel {
            id: self.id,
            class: self.class().ok_or("a class line needs a class")?,
            level: number(&self.level, "a class level", 1, 20)?,
            subclass: reference_or_text(
                &self.subclass,
                stored.and_then(|line| line.subclass.as_ref()),
            ),
            hit_die: self.hit_die,
            caster: self.caster,
        })
    }

    fn class(&self) -> Option<RefOrText> {
        (!self.class.trim().is_empty()).then(|| linked_or_text(&self.class, self.link.as_ref()))
    }

    /// Whether the class is a picked one.
    #[must_use]
    pub fn linked(&self) -> bool {
        matches!(self.class(), Some(RefOrText::Ref(_)))
    }

    /// Links a class picked from the reference.
    pub fn pick(&mut self, class: ContentRef) {
        self.class.clone_from(&class.name);
        self.link = Some(class);
    }
}

/// The movement speeds; an empty one besides walking means there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeedDraft {
    /// Walking speed in feet as entered.
    pub walk: String,
    /// Flying speed in feet as entered.
    pub fly: String,
    /// Swimming speed in feet as entered.
    pub swim: String,
    /// Climbing speed in feet as entered.
    pub climb: String,
    /// Burrowing speed in feet as entered.
    pub burrow: String,
    /// Whether the creature hovers while flying.
    pub hover: bool,
}

impl SpeedDraft {
    fn read(speed: &Speed) -> Self {
        let feet = |value: Option<i32>| value.map(|feet| feet.to_string()).unwrap_or_default();
        Self {
            walk: speed.walk_ft.to_string(),
            fly: feet(speed.fly_ft),
            swim: feet(speed.swim_ft),
            climb: feet(speed.climb_ft),
            burrow: feet(speed.burrow_ft),
            hover: speed.hover,
        }
    }

    fn speed(&self) -> Result<Speed, String> {
        let feet = |raw: &str| {
            (!raw.trim().is_empty())
                .then(|| number(raw, "speed", 0, 10_000))
                .transpose()
        };
        Ok(Speed {
            walk_ft: number(&self.walk, "speed", 0, 10_000)?,
            fly_ft: feet(&self.fly)?,
            swim_ft: feet(&self.swim)?,
            climb_ft: feet(&self.climb)?,
            burrow_ft: feet(&self.burrow)?,
            hover: self.hover,
        })
    }
}

/// What is left of one tracker, such as spell slots or hit dice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftDraft {
    /// The tracker.
    pub resource: ResourceId,
    /// Its name on the sheet.
    pub name: String,
    /// The count as entered.
    pub left: String,
}

impl LeftDraft {
    fn read(resource: &Resource) -> Self {
        Self {
            resource: resource.id,
            name: resource.name.clone(),
            left: resource.current.to_string(),
        }
    }

    /// Writes the count, if it is another one than in `original`.
    fn command(&self, original: &[Self], entity: EntityId) -> Result<Option<CommandDto>, String> {
        if original.contains(self) {
            return Ok(None);
        }
        let current = number(&self.left, &self.name, 0, 1_000_000)?;
        Ok(Some(CommandDto::EditResource {
            entity,
            resource: self.resource,
            name: None,
            max: None,
            current: Some(current),
            recharge: None,
            expected_rev: None,
        }))
    }
}

/// The sheet form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetDraft {
    /// Name on the sheet.
    pub name: String,
    /// Armor class override as entered; empty means computed.
    pub ac: String,
    /// Passive Perception override as entered; empty means computed.
    pub passive: String,
    /// Maximum hit points as entered.
    pub max_hp: String,
    /// Whether the sheet is a creature's, with a type and a challenge rating.
    pub creature: bool,
    /// Race as entered.
    pub race: String,
    /// Background as entered.
    pub background: String,
    /// Alignment, free text.
    pub alignment: String,
    /// Experience points as entered; empty means not counted.
    pub experience: String,
    /// Creature type, free text.
    pub creature_type: String,
    /// Challenge rating as entered.
    pub cr: String,
    /// Size category; `None` while it is hidden.
    pub size: Option<Size>,
    /// Movement speeds.
    pub speed: SpeedDraft,
    /// Armor proficiencies, free text.
    pub armor: String,
    /// Weapon proficiencies, free text.
    pub weapons: String,
    /// Tool proficiencies, free text.
    pub tools: String,
    /// Languages, free text.
    pub languages: String,
    /// Personality, appearance and story boxes.
    pub biography: Biography,
    /// Ability scores as entered, in [`ABILITIES`] order.
    pub abilities: [String; 6],
    /// One line per class.
    pub levels: Vec<LevelDraft>,
    /// Save proficiencies.
    pub saves: BTreeSet<Ability>,
    /// Skill proficiencies.
    pub skills: BTreeMap<Skill, SkillProficiency>,
    /// Senses, free text.
    pub senses: String,
    /// What damage and conditions do to it, as text.
    pub defences: Defences,
    /// Session notes.
    pub notes: String,
    /// Whether the character has inspiration.
    pub inspiration: bool,
    /// What is left of each stored tracker.
    pub left: Vec<LeftDraft>,
    /// The stored identity, which keeps the links of unchanged boxes.
    identity: Identity,
}

impl SheetDraft {
    /// Reads the form's starting values from a sheet. A field the viewer may
    /// not see starts empty and is only written once they fill it in.
    #[must_use]
    pub fn new(name: &str, stats: &StatblockViewDto) -> Self {
        let written = |key: &str| {
            let key = StatKey::parse(key).ok()?;
            match stats.overrides.as_ref()?.get(&key)? {
                OverrideValue::Int(value) => Some(value.to_string()),
                OverrideValue::Bool(_) | OverrideValue::Text(_) => None,
            }
        };
        let proficiencies = stats.proficiencies.as_ref();
        let text = |read: fn(&ProficienciesViewDto) -> &Option<String>| {
            proficiencies
                .and_then(|proficiencies| read(proficiencies).clone())
                .unwrap_or_default()
        };
        let identity = stats.identity.clone().unwrap_or_default();
        Self {
            name: name.to_owned(),
            ac: written("ac").unwrap_or_default(),
            passive: written("passive.perception").unwrap_or_default(),
            max_hp: stats.hp.map(|hp| hp.max.to_string()).unwrap_or_default(),
            creature: stats.profile == Some(Profile::Creature),
            race: entered(identity.race.as_ref()),
            background: entered(identity.background.as_ref()),
            alignment: identity.alignment.clone(),
            experience: identity
                .experience
                .map(|points| points.to_string())
                .unwrap_or_default(),
            creature_type: stats.creature_type.clone().unwrap_or_default(),
            cr: stats.cr.map(|cr| cr.to_string()).unwrap_or_default(),
            size: stats.size,
            speed: stats
                .speed
                .as_ref()
                .map(SpeedDraft::read)
                .unwrap_or_default(),
            armor: text(|proficiencies| &proficiencies.armor),
            weapons: text(|proficiencies| &proficiencies.weapons),
            tools: text(|proficiencies| &proficiencies.tools),
            languages: text(|proficiencies| &proficiencies.languages),
            biography: stats.biography.clone().unwrap_or_default(),
            abilities: stats
                .abilities
                .map(|scores| ABILITIES.map(|(ability, _)| score(&scores, ability).to_string()))
                .unwrap_or_default(),
            levels: stats
                .levels
                .iter()
                .flatten()
                .map(LevelDraft::read)
                .collect(),
            saves: proficiencies
                .and_then(|proficiencies| proficiencies.saves.clone())
                .unwrap_or_default(),
            skills: proficiencies
                .and_then(|proficiencies| proficiencies.skills.clone())
                .unwrap_or_default(),
            senses: stats.senses.clone().unwrap_or_default(),
            defences: stats.defences.clone().unwrap_or_default(),
            notes: stats.notes.clone().unwrap_or_default(),
            inspiration: stats.inspiration,
            left: stats
                .resources
                .iter()
                .flatten()
                .map(LeftDraft::read)
                .collect(),
            identity,
        }
    }

    /// The commands that turn `original` into this draft; empty when nothing
    /// changed.
    ///
    /// # Errors
    ///
    /// A display message when a changed field is not valid.
    pub fn commands(&self, original: &Self, entity: EntityId) -> Result<Vec<CommandDto>, String> {
        let mut commands = Vec::new();
        if self.name != original.name {
            commands.push(rename(entity, &self.name)?);
        }
        let edit = self.edit(original)?;
        if edit != StatblockEditDto::default() {
            commands.push(CommandDto::EditStatblock {
                entity,
                edit: Box::new(edit),
                expected_rev: None,
            });
        }
        for (key, value, before) in [
            ("ac", &self.ac, &original.ac),
            ("passive.perception", &self.passive, &original.passive),
        ] {
            if value != before {
                commands.push(override_command(entity, key, value)?);
            }
        }
        if self.notes != original.notes {
            commands.push(CommandDto::EditText {
                entity,
                text: self.notes.clone(),
                expected_rev: None,
            });
        }
        for left in &self.left {
            commands.extend(left.command(&original.left, entity)?);
        }
        Ok(commands)
    }

    fn edit(&self, original: &Self) -> Result<StatblockEditDto, String> {
        let mut edit = StatblockEditDto::default();
        if self.abilities != original.abilities {
            edit.abilities = Some(self.scores()?);
        }
        if self.max_hp != original.max_hp {
            edit.hp_max = Some(number(&self.max_hp, "max HP", 1, 100_000)?);
        }
        if self.speed != original.speed {
            edit.speed = Some(self.speed.speed()?);
        }
        if self.levels != original.levels {
            let levels = self.levels.iter().map(LevelDraft::line);
            edit.levels = Some(levels.collect::<Result<_, _>>()?);
        }
        if self.saves != original.saves {
            edit.saves = Some(self.saves.clone());
        }
        if self.skills != original.skills {
            edit.skills = Some(self.skills.clone());
        }
        if self.senses != original.senses {
            edit.senses = Some(self.senses.clone());
        }
        if self.defences != original.defences {
            edit.defences = Some(self.defences.clone());
        }
        if self.inspiration != original.inspiration {
            edit.inspiration = Some(self.inspiration);
        }
        self.edit_paper_boxes(original, &mut edit)?;
        Ok(edit)
    }

    fn edit_paper_boxes(&self, original: &Self, edit: &mut StatblockEditDto) -> Result<(), String> {
        let changed =
            |read: fn(&Self) -> &String| (read(self) != read(original)).then(|| read(self).clone());
        edit.armor = changed(|draft| &draft.armor);
        edit.weapons = changed(|draft| &draft.weapons);
        edit.tools = changed(|draft| &draft.tools);
        edit.languages = changed(|draft| &draft.languages);
        edit.creature_type = changed(|draft| &draft.creature_type);
        if self.cr != original.cr {
            let cr = ChallengeRating::parse(self.cr.trim())
                .map_err(|_| "the challenge rating is 0, 1/8, 1/4, 1/2 or 1 to 30".to_owned())?;
            edit.cr = Some(cr);
        }
        if self.size != original.size {
            edit.size = self.size;
        }
        if self.biography != original.biography {
            edit.biography = Some(self.biography.clone());
        }
        let identity = self.identity()?;
        if identity != original.identity {
            edit.identity = Some(identity);
        }
        Ok(())
    }

    /// Takes a race from the reference; the link holds while the name does.
    pub fn pick_race(&mut self, race: ContentRef) {
        self.race.clone_from(&race.name);
        self.identity.race = Some(RefOrText::Ref(race));
    }

    /// Takes a background from the reference, as [`Self::pick_race`] does.
    pub fn pick_background(&mut self, background: ContentRef) {
        self.background.clone_from(&background.name);
        self.identity.background = Some(RefOrText::Ref(background));
    }

    /// Whether the race is a reference entry.
    #[must_use]
    pub fn race_linked(&self) -> bool {
        is_link(&self.race, self.identity.race.as_ref())
    }

    /// Whether the background is a reference entry.
    #[must_use]
    pub fn background_linked(&self) -> bool {
        is_link(&self.background, self.identity.background.as_ref())
    }

    fn identity(&self) -> Result<Identity, String> {
        let points = self.experience.trim();
        let experience = (!points.is_empty())
            .then(|| points.parse::<u32>())
            .transpose()
            .map_err(|_| "experience must be a whole number".to_owned())?;
        Ok(Identity {
            race: reference_or_text(&self.race, self.identity.race.as_ref()),
            background: reference_or_text(&self.background, self.identity.background.as_ref()),
            alignment: self.alignment.clone(),
            experience,
        })
    }

    fn scores(&self) -> Result<Abilities, String> {
        let [
            strength,
            dexterity,
            constitution,
            intelligence,
            wisdom,
            charisma,
        ] = &self.abilities;
        let read = |raw: &str, label: &str| number(raw, label, 1, 30);
        Ok(Abilities {
            strength: read(strength, "STR")?,
            dexterity: read(dexterity, "DEX")?,
            constitution: read(constitution, "CON")?,
            intelligence: read(intelligence, "INT")?,
            wisdom: read(wisdom, "WIS")?,
            charisma: read(charisma, "CHA")?,
        })
    }
}

/// The feature categories in sheet order.
pub const FEATURE_CATEGORIES: [FeatureCategory; 8] = [
    FeatureCategory::Class,
    FeatureCategory::Race,
    FeatureCategory::Feat,
    FeatureCategory::Trait,
    FeatureCategory::Action,
    FeatureCategory::Reaction,
    FeatureCategory::Legendary,
    FeatureCategory::Other,
];

/// The form of one attack line written by hand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttackDraft {
    /// Attack name.
    pub name: String,
    /// Attack bonus as entered; empty means none, as for a save-based attack.
    pub bonus: String,
    /// Damage line, free text.
    pub damage: String,
}

impl AttackDraft {
    /// Reads the form's starting values from a stored line.
    #[must_use]
    pub fn read(attack: &AttackEntry) -> Self {
        Self {
            name: attack.name.clone(),
            bonus: attack
                .bonus
                .map(|bonus| bonus.to_string())
                .unwrap_or_default(),
            damage: attack.damage_text.clone(),
        }
    }

    /// The stored lines with the line `id` changed, or a new one appended.
    ///
    /// # Errors
    ///
    /// A display message when a field is not valid or the line is gone.
    pub fn apply(
        &self,
        stored: &[AttackEntry],
        id: Option<AttackEntryId>,
    ) -> Result<Vec<AttackEntry>, String> {
        let name = entry_name(&self.name, "an attack")?;
        let bonus = (!self.bonus.trim().is_empty())
            .then(|| number(&self.bonus, "the bonus", -99, 99))
            .transpose()?;
        let damage_text = self.damage.trim().to_owned();
        let mut attacks = stored.to_vec();
        if let Some(id) = id {
            let attack = attacks
                .iter_mut()
                .find(|attack| attack.id == id)
                .ok_or("this attack was removed in the meantime")?;
            attack.name = name;
            attack.bonus = bonus;
            attack.damage_text = damage_text;
        } else {
            attacks.push(AttackEntry {
                id: AttackEntryId::new(),
                name,
                bonus,
                damage_text,
                from_inventory: None,
            });
        }
        Ok(attacks)
    }
}

/// The form of one feature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureDraft {
    /// Feature name.
    pub name: String,
    /// Feature category.
    pub category: FeatureCategory,
    /// Description, free text.
    pub text: String,
}

impl Default for FeatureDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            category: FeatureCategory::Class,
            text: String::new(),
        }
    }
}

impl FeatureDraft {
    /// Reads the form's starting values from a stored feature.
    #[must_use]
    pub fn read(feature: &FeatureEntry) -> Self {
        Self {
            name: feature.name.clone(),
            category: feature.category,
            text: feature.text.clone().unwrap_or_default(),
        }
    }

    /// The stored features with the feature `id` changed, or a new one
    /// appended. The parts the form does not show, such as modifiers, stay.
    ///
    /// # Errors
    ///
    /// A display message when the name is empty or the feature is gone.
    pub fn apply(
        &self,
        stored: &[FeatureEntry],
        id: Option<FeatureEntryId>,
    ) -> Result<Vec<FeatureEntry>, String> {
        let name = entry_name(&self.name, "a feature")?;
        let text = (!self.text.trim().is_empty()).then(|| self.text.clone());
        let mut features = stored.to_vec();
        if let Some(id) = id {
            let feature = features
                .iter_mut()
                .find(|feature| feature.id == id)
                .ok_or("this feature was removed in the meantime")?;
            feature.name = name;
            feature.category = self.category;
            feature.text = text;
        } else {
            features.push(FeatureEntry {
                id: FeatureEntryId::new(),
                category: self.category,
                name,
                reference: None,
                text,
                resource_id: None,
                modifiers: Vec::new(),
                ext: Ext::default(),
            });
        }
        Ok(features)
    }
}

/// Replaces the attack lines of a sheet, checked against the revision `rev`
/// the new list was made from.
#[must_use]
pub fn attacks_command(
    entity: EntityId,
    attacks: Vec<AttackEntry>,
    rev: Option<u64>,
) -> CommandDto {
    CommandDto::EditStatblock {
        entity,
        edit: Box::new(StatblockEditDto {
            attacks: Some(attacks),
            ..StatblockEditDto::default()
        }),
        expected_rev: rev,
    }
}

/// Replaces the features of a sheet, checked against the revision `rev` the
/// new list was made from.
#[must_use]
pub fn features_command(
    entity: EntityId,
    features: Vec<FeatureEntry>,
    rev: Option<u64>,
) -> CommandDto {
    CommandDto::EditStatblock {
        entity,
        edit: Box::new(StatblockEditDto {
            features: Some(features),
            ..StatblockEditDto::default()
        }),
        expected_rev: rev,
    }
}

fn entry_name(raw: &str, what: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(format!("{what} needs a name"));
    }
    Ok(name.to_owned())
}

/// The form of a note or handout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDraft {
    /// Title.
    pub name: String,
    /// The text; `None` for a handout that holds an item.
    pub text: Option<String>,
    /// The revision the draft was started from.
    pub rev: u64,
}

impl PageDraft {
    /// The commands that turn the stored page into this draft, checked
    /// against `known`, the newest revision the person has been shown.
    ///
    /// # Errors
    ///
    /// A display message when the title is empty.
    pub fn commands(
        &self,
        stored: &Self,
        entity: EntityId,
        known: u64,
    ) -> Result<Vec<CommandDto>, String> {
        let mut commands = Vec::new();
        // The text goes first: it is the part worth protecting, and a rename
        // before it would move the revision.
        if let Some(text) = &self.text
            && self.text != stored.text
        {
            commands.push(CommandDto::EditText {
                entity,
                text: text.clone(),
                expected_rev: Some(known),
            });
        }
        if self.name != stored.name {
            commands.push(rename(entity, &self.name)?);
        }
        Ok(commands)
    }
}

/// Reads an override field: a whole number, or empty for the computed value.
///
/// # Errors
///
/// A display message when the stat or the number is not valid.
pub fn override_command(entity: EntityId, key: &str, raw: &str) -> Result<CommandDto, String> {
    let stat = StatKey::parse(key).map_err(|_| format!("{key} is not a stat"))?;
    let value = if raw.trim().is_empty() {
        None
    } else {
        Some(OverrideValue::Int(number(raw, key, -999, 999)?))
    };
    Ok(CommandDto::SetOverride {
        entity,
        stat,
        value,
        expected_rev: None,
    })
}

fn rename(entity: EntityId, name: &str) -> Result<CommandDto, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the name is empty".to_owned());
    }
    Ok(CommandDto::RenameEntity {
        entity,
        name: name.to_owned(),
        expected_rev: None,
    })
}

/// The text of an optional box.
fn entered(value: Option<&RefOrText>) -> String {
    value.map(ref_text).unwrap_or_default().to_owned()
}

/// Reads a box that may link to the reference. Unchanged text keeps its link;
/// anything else is plain text, and an empty box is `None`.
fn reference_or_text(raw: &str, stored: Option<&RefOrText>) -> Option<RefOrText> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    stored
        .filter(|stored| ref_text(stored) == text)
        .cloned()
        .or_else(|| Some(RefOrText::Text(text.to_owned())))
}

fn is_link(raw: &str, stored: Option<&RefOrText>) -> bool {
    matches!(reference_or_text(raw, stored), Some(RefOrText::Ref(_)))
}

/// A number written into a box that holds `current`: `12` replaces it, `+3`
/// and `-3` change it.
///
/// # Errors
///
/// A display message when it is no whole number or leaves the box out of range.
pub fn written(raw: &str, current: i32, label: &str, max: i32) -> Result<i32, String> {
    let raw = raw.trim();
    let changes = raw.starts_with(['+', '-']);
    raw.parse::<i32>()
        .ok()
        .and_then(|value| {
            if changes {
                current.checked_add(value)
            } else {
                Some(value)
            }
        })
        .filter(|value| (0..=max).contains(value))
        .ok_or_else(|| {
            if max == i32::MAX {
                format!("{label} must be a whole number from 0")
            } else {
                format!("{label} must be a whole number from 0 to {max}")
            }
        })
}

/// What a number written into the hit point box does: `-5` is damage and `+5`
/// healing, with everything that brings; `12` corrects the number.
///
/// # Errors
///
/// A display message when it is no whole number or more than the maximum.
pub fn hp_command(entity: EntityId, raw: &str, hp: Hp) -> Result<CommandDto, String> {
    if raw.trim().starts_with(['+', '-']) {
        return hp_entry_command(entity, raw);
    }
    let current = written(raw, hp.current, "HP", hp.max.max(0))?;
    Ok(play_command(
        entity,
        StatblockEditDto {
            hp_current: Some(current),
            ..StatblockEditDto::default()
        },
    ))
}

/// Writes the boxes that change in play, straight from the sheet.
#[must_use]
pub fn play_command(entity: EntityId, edit: StatblockEditDto) -> CommandDto {
    CommandDto::EditStatblock {
        entity,
        edit: Box::new(edit),
        expected_rev: None,
    }
}

/// The purse as amounts in [`COINS`] order.
#[must_use]
pub const fn amounts(coins: &Coins) -> [i32; 5] {
    [coins.cp, coins.sp, coins.ep, coins.gp, coins.pp]
}

/// `coins` with the box at `index` in [`COINS`] order written over.
///
/// # Errors
///
/// A display message when it is no whole number or fewer than no coins.
pub fn coins_written(coins: &Coins, index: usize, raw: &str) -> Result<Coins, String> {
    let mut amounts = amounts(coins);
    if let (Some(amount), Some(label)) = (amounts.get_mut(index), COINS.get(index)) {
        *amount = written(raw, *amount, label, i32::MAX)?;
    }
    let [cp, sp, ep, gp, pp] = amounts;
    Ok(Coins { cp, sp, ep, gp, pp })
}

/// Reads one ability score.
#[must_use]
pub fn score(scores: &Abilities, ability: Ability) -> i32 {
    match ability {
        Ability::Strength => scores.strength,
        Ability::Dexterity => scores.dexterity,
        Ability::Constitution => scores.constitution,
        Ability::Intelligence => scores.intelligence,
        Ability::Wisdom => scores.wisdom,
        Ability::Charisma => scores.charisma,
    }
}

fn number(raw: &str, label: &str, min: i32, max: i32) -> Result<i32, String> {
    raw.trim()
        .parse::<i32>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("{label} must be a whole number from {min} to {max}"))
}

/// Reads coins entered in [`COINS`] order; an empty box is none.
///
/// # Errors
///
/// A display message when an amount is not a non-negative whole number.
pub fn purse(coins: &[String; 5]) -> Result<Coins, String> {
    let [cp, sp, ep, gp, pp] = coins;
    let read = |raw: &str, label: &str| {
        if raw.trim().is_empty() {
            Ok(0)
        } else {
            number(raw, label, 0, i32::MAX)
        }
    };
    Ok(Coins {
        cp: read(cp, "CP")?,
        sp: read(sp, "SP")?,
        ep: read(ep, "EP")?,
        gp: read(gp, "GP")?,
        pp: read(pp, "PP")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> StatblockViewDto {
        serde_json::from_value(serde_json::json!({
            "levels": [{
                "id": EntityId::new(),
                "class": "Wizard",
                "level": 5,
            }],
            "abilities": {
                "str": 8, "dex": 14, "con": 14, "int": 18, "wis": 12, "cha": 10,
            },
            "proficiencies": { "saves": ["int"], "skills": { "arcana": "proficient" } },
            "hp": { "max": 27, "current": 20, "temp": 0 },
            "speed": { "walk_ft": 30, "fly_ft": 60, "hover": true },
            "overrides": { "ac": 17 },
            "senses": "darkvision",
            "defences": { "resistances": "fire" },
            "notes": "Owes Borin 5 gp",
            "exhaustion": 0,
            "inspiration": false,
        }))
        .expect("the statblock parses")
    }

    fn draft() -> SheetDraft {
        SheetDraft::new("Aria", &stats())
    }

    fn only_edit(commands: Vec<CommandDto>) -> StatblockEditDto {
        match commands.as_slice() {
            [CommandDto::EditStatblock { edit, .. }] => edit.as_ref().clone(),
            other => panic!("expected one statblock edit, got {other:?}"),
        }
    }

    #[test]
    fn an_untouched_sheet_sends_nothing() {
        let original = draft();
        assert_eq!(original.ac, "17");
        assert_eq!(original.passive, "");
        assert_eq!(original.abilities[3], "18");
        assert_eq!(
            original.commands(&original, EntityId::new()),
            Ok(Vec::new())
        );
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let original = draft();
        let mut changed = original.clone();
        changed.max_hp = "33".to_owned();
        changed.levels[0].level = "6".to_owned();
        changed.speed.walk = "25".to_owned();
        changed.defences.conditions = "charmed".to_owned();

        let edit = only_edit(
            changed
                .commands(&original, EntityId::new())
                .expect("the draft is valid"),
        );

        assert_eq!(edit.hp_max, Some(33));
        assert_eq!(edit.levels.expect("levels changed")[0].level, 6);
        let speed = edit.speed.expect("the speed changed");
        assert_eq!((speed.walk_ft, speed.fly_ft), (25, Some(60)));
        let defences = edit.defences.expect("the defences changed");
        assert_eq!(
            (&*defences.resistances, &*defences.conditions),
            ("fire", "charmed")
        );
        assert_eq!(edit.abilities, None);
        assert_eq!(edit.saves, None);
    }

    #[test]
    fn what_is_used_up_is_given_back_by_hand() {
        let mut stats = stats();
        let tracker = |name: &str, current| {
            serde_json::from_value::<Resource>(serde_json::json!({
                "id": ResourceId::new(),
                "name": name,
                "kind": { "type": "spell_slot", "level": 1 },
                "max": 4,
                "current": current,
                "recharge": "long",
            }))
            .expect("the tracker parses")
        };
        let (slots, luck) = (tracker("Level 1 slots", 1), tracker("Luck", 2));
        stats.resources = Some(vec![slots.clone(), luck]);
        let original = SheetDraft::new("Aria", &stats);
        let entity = EntityId::new();

        let mut refilled = original.clone();
        refilled.left[0].left = "4".to_owned();
        let mut inspired = original.clone();
        inspired.inspiration = true;
        let mut wrong = original.clone();
        wrong.left[0].left = "many".to_owned();

        assert_eq!(original.left[0].left, "1");
        assert!(matches!(
            refilled.commands(&original, entity).as_deref(),
            Ok([CommandDto::EditResource { resource, current: Some(4), max: None, .. }])
                if *resource == slots.id
        ));
        let edit = only_edit(inspired.commands(&original, entity).expect("it is valid"));
        assert_eq!(edit.inspiration, Some(true));
        assert!(wrong.commands(&original, entity).is_err());
    }

    #[test]
    fn a_class_line_carries_its_link_and_what_was_set_by_hand() {
        let original = draft();
        let mut changed = original.clone();
        let paladin = ContentRef {
            id: localtt_core::types::RefId::parse("srd2014:class/paladin")
                .expect("a literal reference"),
            name: "Paladin".to_owned(),
        };
        changed.levels[0].pick(paladin.clone());
        let mut homebrew = LevelDraft::blank();
        homebrew.class = "Gunslinger".to_owned();
        homebrew.hit_die = Some(12);
        homebrew.caster = Some(CasterProgression::Third);
        changed.levels.push(homebrew);

        let edit = only_edit(
            changed
                .commands(&original, EntityId::new())
                .expect("the draft is valid"),
        );

        let levels = edit.levels.expect("the levels changed");
        assert_eq!(levels[0].class, RefOrText::Ref(paladin));
        assert_eq!(levels[0].hit_die, None);
        assert_eq!(levels[1].class, RefOrText::Text("Gunslinger".to_owned()));
        assert_eq!(levels[1].hit_die, Some(12));
        assert_eq!(levels[1].caster, Some(CasterProgression::Third));
    }

    #[test]
    fn the_paper_boxes_become_one_edit() {
        let original = draft();
        let mut changed = original.clone();
        changed.race = "High Elf".to_owned();
        changed.experience = "6500".to_owned();
        changed.languages = "Elvish".to_owned();
        changed.biography.bonds = "The library".to_owned();
        changed.speed.fly.clear();
        let mut fighter = LevelDraft::blank();
        fighter.class = "Fighter".to_owned();
        changed.levels.push(fighter);

        let edit = only_edit(
            changed
                .commands(&original, EntityId::new())
                .expect("the draft is valid"),
        );

        let identity = edit.identity.expect("the identity changed");
        assert_eq!(identity.race, Some(RefOrText::Text("High Elf".to_owned())));
        assert_eq!(identity.experience, Some(6_500));
        assert_eq!(edit.languages.as_deref(), Some("Elvish"));
        assert_eq!(edit.tools, None);
        assert_eq!(edit.speed.and_then(|speed| speed.fly_ft), None);
        assert_eq!(edit.levels.map(|levels| levels.len()), Some(2));
        assert_eq!(
            edit.biography.map(|biography| biography.bonds).as_deref(),
            Some("The library")
        );
    }

    #[test]
    fn a_picked_race_is_stored_as_a_link_until_it_is_retyped() {
        let original = draft();
        let mut changed = original.clone();
        let elf: ContentRef = serde_json::from_value(serde_json::json!({
            "id": "srd2014:race/elf",
            "name": "Elf",
        }))
        .expect("the reference parses");
        let race = |changed: &SheetDraft| {
            only_edit(
                changed
                    .commands(&original, EntityId::new())
                    .expect("the draft is valid"),
            )
            .identity
            .and_then(|identity| identity.race)
        };

        changed.pick_race(elf.clone());
        assert!(changed.race_linked());
        assert_eq!(race(&changed), Some(RefOrText::Ref(elf)));

        changed.race = "Drow".to_owned();
        assert!(!changed.race_linked());
        assert_eq!(race(&changed), Some(RefOrText::Text("Drow".to_owned())));
    }

    #[test]
    fn a_written_number_replaces_and_a_signed_one_changes() {
        for (raw, expected) in [("12", Some(12)), (" +3 ", Some(8)), ("-3", Some(2))] {
            assert_eq!(written(raw, 5, "GP", 100).ok(), expected, "{raw}");
        }
        for raw in ["", "x", "-6", "101", "+2147483647"] {
            assert!(written(raw, 5, "GP", 100).is_err(), "{raw}");
        }

        let purse = Coins {
            gp: 10,
            sp: 4,
            ..Coins::default()
        };
        assert_eq!(coins_written(&purse, 3, "-4"), Ok(Coins { gp: 6, ..purse }));
        assert!(coins_written(&purse, 1, "-5").is_err(), "no debts");
    }

    #[test]
    fn hit_points_are_corrected_and_signs_are_damage_or_healing() {
        let entity = EntityId::new();
        let hp = Hp {
            max: 20,
            current: 9,
            temp: 5,
        };
        assert!(matches!(
            hp_command(entity, "-4", hp),
            Ok(CommandDto::ApplyDamage { amount: 4, .. })
        ));
        assert!(matches!(
            hp_command(entity, "+4", hp),
            Ok(CommandDto::Heal { amount: 4, .. })
        ));
        let edit = only_edit(vec![hp_command(entity, "12", hp).expect("12 of 20")]);
        assert_eq!(edit.hp_current, Some(12));
        assert!(hp_command(entity, "21", hp).is_err());
    }

    #[test]
    fn an_unchanged_box_keeps_its_link() {
        let stored: RefOrText = serde_json::from_value(serde_json::json!({
            "id": "srd2014:race/high-elf",
            "name": "High Elf",
        }))
        .expect("the reference parses");

        assert_eq!(
            reference_or_text("High Elf ", Some(&stored)),
            Some(stored.clone())
        );
        assert_eq!(
            reference_or_text("Drow", Some(&stored)),
            Some(RefOrText::Text("Drow".to_owned()))
        );
        assert_eq!(reference_or_text(" ", Some(&stored)), None);
    }

    #[test]
    fn an_emptied_armor_class_goes_back_to_the_computed_value() {
        let original = draft();
        let mut changed = original.clone();
        changed.ac = " ".to_owned();
        changed.passive = "14".to_owned();

        let commands = changed
            .commands(&original, EntityId::new())
            .expect("the draft is valid");

        assert!(matches!(
            commands.as_slice(),
            [
                CommandDto::SetOverride { value: None, .. },
                CommandDto::SetOverride {
                    value: Some(OverrideValue::Int(14)),
                    ..
                },
            ]
        ));
    }

    #[test]
    fn a_bad_field_names_itself() {
        let original = draft();
        for (change, label) in [
            (
                (|draft| draft.max_hp = "0".to_owned()) as fn(&mut SheetDraft),
                "max HP",
            ),
            (|draft| draft.abilities[1] = "x".to_owned(), "DEX"),
            (|draft| draft.name = " ".to_owned(), "name"),
            (|draft| draft.ac = "high".to_owned(), "ac"),
            (|draft| draft.levels[0].class.clear(), "class"),
            (|draft| draft.cr = "3/7".to_owned(), "challenge"),
            (|draft| draft.experience = "lots".to_owned(), "experience"),
        ] {
            let mut changed = original.clone();
            change(&mut changed);
            let message = changed
                .commands(&original, EntityId::new())
                .expect_err("the draft is not valid");
            assert!(message.contains(label), "{message}");
        }
    }

    #[test]
    fn an_attack_is_added_changed_and_checked() {
        let mut draft = AttackDraft {
            name: " Claw ".to_owned(),
            bonus: "4".to_owned(),
            damage: "1d6+2 slashing".to_owned(),
        };
        let added = draft.apply(&[], None).expect("the draft is valid");
        assert_eq!((added[0].name.as_str(), added[0].bonus), ("Claw", Some(4)));

        draft.bonus.clear();
        let id = added[0].id;
        let changed = draft.apply(&added, Some(id)).expect("the draft is valid");
        assert_eq!((changed.len(), changed[0].bonus), (1, None));

        assert!(draft.apply(&[], Some(id)).is_err(), "the line is gone");
        draft.name = " ".to_owned();
        assert!(draft.apply(&[], None).is_err(), "the name is empty");
    }

    #[test]
    fn a_changed_feature_keeps_what_the_form_does_not_show() {
        let mut stored = FeatureDraft {
            name: "Sculpt Spells".to_owned(),
            ..FeatureDraft::default()
        }
        .apply(&[], None)
        .expect("the draft is valid");
        let resource = localtt_core::types::ResourceId::new();
        stored[0].resource_id = Some(resource);

        let mut draft = FeatureDraft::read(&stored[0]);
        draft.text = "Allies are safe.".to_owned();
        let changed = draft
            .apply(&stored, Some(stored[0].id))
            .expect("the draft is valid");

        assert_eq!(changed[0].text.as_deref(), Some("Allies are safe."));
        assert_eq!(changed[0].resource_id, Some(resource));
    }

    #[test]
    fn a_page_checks_its_text_against_the_shown_revision() {
        let stored = PageDraft {
            name: "Plot".to_owned(),
            text: Some("old".to_owned()),
            rev: 3,
        };
        let changed = PageDraft {
            name: "Plot twist".to_owned(),
            text: Some("new".to_owned()),
            rev: 3,
        };

        let commands = changed
            .commands(&stored, EntityId::new(), 5)
            .expect("the draft is valid");

        assert!(matches!(
            commands.as_slice(),
            [
                CommandDto::EditText {
                    expected_rev: Some(5),
                    ..
                },
                CommandDto::RenameEntity { .. },
            ]
        ));
        assert_eq!(stored.commands(&stored, EntityId::new(), 5), Ok(Vec::new()));
    }
}
