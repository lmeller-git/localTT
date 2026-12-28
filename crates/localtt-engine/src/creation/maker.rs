//! Fills the sheet of a new character step by step, and the plan along with
//! it.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Ability,
        CampaignTime,
        EntityId,
        EntityKind,
        Ext,
        FeatureCategory,
        FeatureEntry,
        FeatureEntryId,
        Id,
        PlayerId,
        RefId,
        RefOrText,
        Skill,
        SkillProficiency,
        SpellEntry,
        SpellcastingBlock,
        StatblockEntity,
        Uuid,
    },
};

use super::{
    BackgroundOffer,
    CharacterDraft,
    CreationPlan,
    EquipmentOffer,
    KnownRace,
    NewCharacter,
    Origin,
    RaceOffer,
    StartingEquipment,
    Undecided,
    equipment::Bag,
    training,
};
use crate::{
    commands::validated_spell_name,
    content::{
        BackgroundData,
        ClassData,
        ContentData,
        ContentEntry,
        ContentFault,
        ContentKind,
        ContentSummary,
        EquipmentLine,
        RaceData,
        ReferenceSource,
        SkillChoice,
        Training,
        TraitOptions,
        linked_or_named,
        materialize_content,
        races_of,
    },
    error::EngineError,
    level_up::{self, LevelIn, PreviewEnv, feat_entry, score_mut, train},
    rules::{self, RulesContext},
};

/// The skills of a background that nothing describes.
const CUSTOM_SKILLS: u8 = 2;

/// A sheet with a name and scores.
pub(super) fn blank(choices: &NewCharacter, owner: PlayerId) -> StatblockEntity {
    let name = match choices.name.trim() {
        "" => "Unnamed",
        name => name,
    };
    let mut builder = StatblockBuilder::character();
    builder.abilities(choices.scores).hp(1, 1);
    let mut sheet = builder
        .build_entity(EntityKind::Pc, EntityId::new(), name, owner)
        .expect("abilities and hit points are set, and the kind fits");
    // The first level brings all of them.
    sheet.body.hp.max = 0;
    sheet.body.hp.current = 0;
    let person = &choices.person;
    sheet.body.identity.alignment = person.alignment.clone();
    let biography = &mut sheet.body.biography;
    biography.personality = person.personality.clone();
    biography.ideals = person.ideals.clone();
    biography.bonds = person.bonds.clone();
    biography.flaws = person.flaws.clone();
    sheet
}

/// The entries behind the choices.
pub(super) struct Origins {
    /// A race, and its subrace.
    races: Vec<(RefId, ContentEntry)>,
    class: Option<(RefId, ContentEntry)>,
    background: Option<(RefId, ContentEntry)>,
}

impl Origins {
    pub(super) fn find(
        choices: &NewCharacter,
        reference: &dyn ReferenceSource,
    ) -> Result<Self, ContentFault> {
        let find = |kind, named: Option<&RefOrText>| {
            named.map_or(Ok(None), |named| linked_or_named(kind, named, reference))
        };
        let class = choices.class.as_ref();
        let class = class.and_then(|level| match &level.class {
            LevelIn::Class { class, .. } => Some(class),
            LevelIn::Line(_) => None,
        });
        Ok(Self {
            races: match &choices.race {
                Some(race) => races_of(race, reference)?,
                None => Vec::new(),
            },
            class: find(ContentKind::Class, class)?,
            background: find(ContentKind::Background, choices.background.as_ref())?,
        })
    }

    fn races(&self) -> impl Iterator<Item = (&RefId, &RaceData)> {
        self.races
            .iter()
            .filter_map(|(id, entry)| match &entry.data {
                ContentData::Race(race) => Some((id, race)),
                _ => None,
            })
    }

    fn class(&self) -> Option<&ClassData> {
        match &self.class.as_ref()?.1.data {
            ContentData::Class(class) => Some(class),
            _ => None,
        }
    }

    fn background(&self) -> Option<&BackgroundData> {
        match &self.background.as_ref()?.1.data {
            ContentData::Background(background) => Some(background),
            _ => None,
        }
    }

    fn equipment(&self) -> impl Iterator<Item = (Origin, usize, &EquipmentLine)> {
        let class = self.class().into_iter().flat_map(|class| &class.equipment);
        let background = self.background().into_iter();
        let background = background.flat_map(|background| &background.equipment);
        let class = class.enumerate();
        class
            .map(|(index, line)| (Origin::Class, index, line))
            .chain(
                background
                    .enumerate()
                    .map(|(index, line)| (Origin::Background, index, line)),
            )
    }
}

/// Fills the sheet step by step, and the plan along with it.
pub(super) struct Maker<'a> {
    pub(super) choices: &'a NewCharacter,
    pub(super) origins: &'a Origins,
    pub(super) reference: &'a dyn ReferenceSource,
    pub(super) dm: bool,
    pub(super) sheet: StatblockEntity,
    pub(super) plan: CreationPlan,
}

impl Maker<'_> {
    pub(super) fn make(mut self) -> Result<CharacterDraft, EngineError> {
        if self.choices.name.trim().is_empty() {
            self.plan.missing.push(Undecided::Name);
        }
        self.lists()?;
        self.race()?;
        self.background();
        self.skills();
        self.training()?;
        self.class()?;
        // After the class, because the first spell block is the one that counts.
        self.race_cantrips()?;
        self.equipment()?;
        let hp = &mut self.sheet.body.hp;
        hp.max = hp.max.max(1);
        hp.current = hp.max;

        let content = materialize_content(&self.sheet, self.reference)?;
        let derived = rules::derive(
            &self.sheet,
            &RulesContext {
                now: CampaignTime::from_seconds(0),
                content: &content,
            },
        );
        Ok(CharacterDraft {
            sheet: self.sheet,
            derived,
            plan: self.plan,
        })
    }

    fn missing(&mut self, what: Undecided) {
        self.plan.missing.push(what);
    }

    /// The entries of a kind that the player may see.
    fn list(&self, kind: ContentKind) -> Result<Vec<ContentSummary>, EngineError> {
        let mut entries = self.reference.list(kind).map_err(EngineError::Content)?;
        entries.retain(|entry| self.dm || !self.reference.is_dm_only(&entry.id));
        Ok(entries)
    }

    fn lists(&mut self) -> Result<(), EngineError> {
        self.plan.score_order = score_order(self.origins.class());
        self.plan.classes = self.list(ContentKind::Class)?;
        self.plan.backgrounds = self.list(ContentKind::Background)?;
        for entry in self.list(ContentKind::Race)? {
            let found = self
                .reference
                .get(&entry.id)
                .map_err(EngineError::Content)?;
            let of = match found.map(|found| found.data) {
                Some(ContentData::Race(race)) => race.of,
                _ => None,
            };
            self.plan.races.push(KnownRace { entry, of });
        }
        Ok(())
    }

    fn race(&mut self) -> Result<(), EngineError> {
        let choices = self.choices;
        let Some(race) = &choices.race else {
            self.missing(Undecided::Race);
            return Ok(());
        };
        self.sheet.body.identity.race = Some(race.clone());
        let mut offer = RaceOffer::default();
        let mut feat = false;
        for (id, entry) in &self.origins.races {
            offer.entries.push(summary(id, entry));
        }
        for (id, race) in self.origins.races() {
            for (ability, points) in &race.abilities {
                let sum = offer.abilities.entry(*ability).or_default();
                *sum = sum.saturating_add(*points);
            }
            offer.free_abilities = offer.free_abilities.saturating_add(race.free_abilities);
            offer.traits.extend(race.traits.iter().cloned());
            offer.options.extend(race.options.iter().cloned());
            offer.cantrips.extend(race.cantrips.iter().cloned());
            feat |= race.feat;
            let body = &mut self.sheet.body;
            body.size = race.size.unwrap_or(body.size);
            body.speed.walk_ft = race.speed_ft.unwrap_or(body.speed.walk_ft);
            if !race.senses.is_empty() {
                body.senses = race.senses.clone();
            }
            for name in &race.traits {
                body.features
                    .push(entry_feature(FeatureCategory::Race, name, Some(id)));
            }
        }
        let free: Vec<Ability> = choices
            .race_abilities
            .iter()
            .copied()
            .take(offer.free_abilities.into())
            .collect();
        let abilities = &mut self.sheet.body.abilities;
        for (ability, points) in &offer.abilities {
            *score_mut(abilities, *ability) += i32::from(*points);
        }
        for ability in &free {
            *score_mut(abilities, *ability) += 1;
        }
        self.kind_of_race(&offer);
        let open = usize::from(offer.free_abilities) - free.len();
        if open > 0 {
            self.missing(Undecided::Abilities(open));
        }
        self.trait_options(&offer.options);
        if feat {
            offer.feats = self.list(ContentKind::Feat)?;
            match &choices.feat {
                Some(feat) => self
                    .sheet
                    .body
                    .features
                    .push(feat_entry(feat, Uuid::now_v7())),
                None => self.missing(Undecided::Feat),
            }
        }
        self.plan.race = offer;
        Ok(())
    }

    /// Asks which dwarf a dwarf is.
    fn kind_of_race(&mut self, offer: &RaceOffer) {
        let [only] = offer.entries.as_slice() else {
            return;
        };
        let has_kinds = self.plan.races.iter().any(|race| {
            let of = race.of.as_deref();
            of.is_some_and(|of| of.eq_ignore_ascii_case(&only.name))
        });
        if has_kinds {
            self.missing(Undecided::Subrace(only.name.clone()));
        }
    }

    /// Writes `Draconic Ancestry: Red (fire)` in place of the plain trait.
    fn trait_options(&mut self, options: &[TraitOptions]) {
        for trait_ in options {
            let pick = self.choices.race_options.iter().find(|pick| {
                pick.feature.eq_ignore_ascii_case(&trait_.name) && !pick.name.trim().is_empty()
            });
            let Some(pick) = pick else {
                self.missing(Undecided::TraitOption(trait_.name.clone()));
                continue;
            };
            let name = format!("{}: {}", trait_.name, pick.name.trim());
            let mut features = self.sheet.body.features.iter_mut();
            if let Some(feature) = features.find(|feature| feature.name == trait_.name) {
                feature.name = name;
            }
        }
    }

    fn background(&mut self) {
        let choices = self.choices;
        let Some(background) = &choices.background else {
            self.missing(Undecided::Background);
            return;
        };
        let body = &mut self.sheet.body;
        body.identity.background = Some(background.clone());
        let (Some((id, entry)), Some(data)) = (&self.origins.background, self.origins.background())
        else {
            match choices.background_feature.trim() {
                "" => self.missing(Undecided::BackgroundFeature),
                name => body
                    .features
                    .push(entry_feature(FeatureCategory::Other, name, None)),
            }
            return;
        };
        if !data.feature.is_empty() {
            body.features.push(entry_feature(
                FeatureCategory::Other,
                &data.feature,
                Some(id),
            ));
        }
        self.plan.background = BackgroundOffer {
            entry: Some(summary(id, entry)),
            feature: data.feature.clone(),
            coins: data.coins,
            characteristics: data.characteristics.clone(),
        };
    }

    /// Whether the player writes the background, because nothing describes it.
    fn custom_background(&self) -> bool {
        self.choices.background.is_some() && self.origins.background().is_none()
    }

    /// Whether nothing says what the race gives.
    fn unknown_race(&self) -> bool {
        self.choices.race.is_some() && self.origins.races().next().is_none()
    }

    /// Skills of race and background. One that both give may be another one.
    fn skills(&mut self) {
        let races = self.origins.races().map(|(_, race)| &race.training);
        let background = self.origins.background().map(|data| &data.training);
        let sources: Vec<&Training> = races.chain(background).collect();
        let custom_background = self.custom_background();
        let unknown_race = self.unknown_race();
        let skills = &mut self.sheet.body.proficiencies.skills;
        let mut free = 0_u8;
        for skill in sources.iter().flat_map(|training| &training.skills) {
            if skills
                .insert(*skill, SkillProficiency::Proficient)
                .is_some()
            {
                free += 1;
            }
        }
        self.plan.fixed_skills = skills.keys().copied().collect();
        let mut offers: Vec<SkillChoice> = sources
            .iter()
            .filter_map(|training| training.skill_choice.clone())
            .collect();
        if custom_background {
            free += CUSTOM_SKILLS;
        }
        // A race that nothing describes can give any, and does not say how many.
        if free > 0 || unknown_race {
            offers.push(SkillChoice {
                choose: free,
                from: Vec::new(),
            });
        }
        let Some(choice) = offers.into_iter().reduce(either) else {
            return;
        };
        let mut chosen = 0;
        for skill in &self.choices.skills {
            if !skills.contains_key(skill) {
                skills.insert(*skill, SkillProficiency::Proficient);
                chosen += 1;
            }
        }
        let open = usize::from(choice.choose).saturating_sub(chosen);
        if open > 0 {
            self.missing(Undecided::Skills(open));
        }
        self.plan.skills = Some(choice);
    }

    fn training(&mut self) -> Result<(), EngineError> {
        let items = self.reference.items().map_err(EngineError::Content)?;
        // Without data there is no count, and writing something in is fine.
        let unknown_class = self.choices.class.is_some() && self.origins.class().is_none();
        let own = [
            (Origin::Race, self.unknown_race(), 0),
            (Origin::Class, unknown_class, 0),
            (
                Origin::Background,
                self.custom_background(),
                training::CUSTOM_TRAINING,
            ),
        ];
        let own = own.into_iter().filter(|(_, applies, _)| *applies);
        let own: Vec<(Origin, u8)> = own.map(|(origin, _, count)| (origin, count)).collect();
        let boxes = &mut self.sheet.body.proficiencies;
        let mut gifts = Vec::new();
        for (_, race) in self.origins.races() {
            gifts.push((Origin::Race, &race.training));
        }
        if let Some(class) = self.origins.class() {
            gifts.push((Origin::Class, &class.training));
        }
        if let Some(background) = self.origins.background() {
            gifts.push((Origin::Background, &background.training));
        }
        let mut offers = training::offers(&gifts, &own, &items);
        for (_, given) in gifts.iter().filter(|(origin, _)| *origin != Origin::Class) {
            train(boxes, given);
        }
        let missing = training::choose(self.choices, &offers, boxes);
        self.plan.missing.extend(missing);
        training::hide_picked(self.choices, &mut offers);
        self.plan.training = offers;
        Ok(())
    }

    fn class(&mut self) -> Result<(), EngineError> {
        let Some(level) = &self.choices.class else {
            self.missing(Undecided::Class);
            return Ok(());
        };
        let mut level = level.clone();
        // A skill the character has already does not use up one of the class.
        let had = &self.sheet.body.proficiencies.skills;
        level.skills.retain(|skill| !had.contains_key(skill));
        let (sheet, mut plan) = level_up::apply(
            &self.sheet,
            &level,
            CampaignTime::from_seconds(0),
            &mut PreviewEnv {
                reference: self.reference,
            },
        )?;
        if !self.dm {
            level_up::hide_from_players(&mut plan, self.reference);
        }
        self.sheet = sheet;
        self.plan.class = Some(plan);
        Ok(())
    }

    /// Writes the cantrips of the race into blocks of their own.
    fn race_cantrips(&mut self) -> Result<(), EngineError> {
        let Some(race) = &self.choices.race else {
            return Ok(());
        };
        if self.plan.race.cantrips.is_empty() {
            return Ok(());
        }
        let known = self.reference.spells().map_err(EngineError::Content)?;
        let mut picks = self.choices.race_cantrips.iter();
        let mut blocks: BTreeMap<Ability, Vec<SpellEntry>> = BTreeMap::new();
        let mut open = 0;
        for cantrip in &self.plan.race.cantrips {
            let entry = if let Some(name) = &cantrip.name {
                let found = known.iter().find(|spell| spell.name == *name);
                SpellEntry {
                    id: Id::new(),
                    name: name.clone(),
                    reference: found.map(|spell| spell.id.clone()),
                    level: Some(0),
                    prepared: true,
                }
            } else if let Some(pick) = picks.next() {
                SpellEntry {
                    id: Id::new(),
                    name: validated_spell_name(&pick.name, pick.reference.as_ref(), pick.level)?,
                    reference: pick.reference.clone(),
                    level: pick.level.or(Some(0)),
                    prepared: true,
                }
            } else {
                open += 1;
                continue;
            };
            blocks.entry(cantrip.ability).or_default().push(entry);
        }
        for (ability, spells) in blocks {
            self.sheet.body.spellcasting.push(SpellcastingBlock {
                id: Id::new(),
                source: race.clone(),
                ability,
                spells,
            });
        }
        if open > 0 {
            self.missing(Undecided::RaceCantrips(open));
        }
        Ok(())
    }

    fn equipment(&mut self) -> Result<(), EngineError> {
        let picks = match &self.choices.equipment {
            StartingEquipment::Items(picks) => picks.as_slice(),
            StartingEquipment::Coins(coins) => {
                self.sheet.body.coins = *coins;
                return Ok(());
            }
        };
        self.sheet.body.coins = self.plan.background.coins;
        let items = self.reference.items().map_err(EngineError::Content)?;
        let mut bag = Bag::new(&items);
        for (origin, index, line) in self.origins.equipment() {
            let mut picks = picks.iter();
            let pick = picks.find(|pick| pick.origin == origin && pick.line == index);
            let chosen = match (line.options.len(), pick) {
                (1, _) => Some(0),
                (count, Some(pick)) if pick.option < count => Some(pick.option),
                _ => None,
            };
            match chosen {
                Some(option) => {
                    let taken = pick.map_or(&[][..], |pick| pick.items.as_slice());
                    let open = bag.take(&line.options[option], taken);
                    self.plan.missing.extend(open);
                }
                None => self.plan.missing.push(Undecided::Equipment {
                    origin,
                    line: index,
                }),
            }
            let wanted = line.options.iter().flat_map(|option| &option.items);
            for supply in wanted.filter(|supply| supply.any) {
                let group = self.plan.groups.entry(supply.name.clone());
                group.or_insert_with(|| {
                    items
                        .iter()
                        .filter(|item| item.is_any(&supply.name))
                        .filter(|item| self.dm || !self.reference.is_dm_only(&item.id))
                        .map(|item| ContentSummary {
                            id: item.id.clone(),
                            kind: ContentKind::Item,
                            name: item.name.clone(),
                        })
                        .collect()
                });
            }
            self.plan.equipment.push(EquipmentOffer {
                origin,
                line: index,
                options: line.options.clone(),
                chosen,
            });
        }
        self.sheet.body.inventory = bag.into_entries();
        Ok(())
    }
}

/// The scores from the one the class needs most: what multiclassing asks for,
/// then what every class can use.
fn score_order(class: Option<&ClassData>) -> Vec<Ability> {
    let needed = class.and_then(|class| class.multiclass.as_ref());
    let needed = needed
        .into_iter()
        .flat_map(|multiclass| &multiclass.requires);
    // Of scores that can stand for each other one is enough.
    let mut order: Vec<Ability> = needed
        .filter_map(|needed| needed.any_of.first().copied())
        .collect();
    let casting = class.and_then(|class| class.spellcasting.as_ref());
    order.extend(casting.map(|casting| casting.ability));
    order.push(Ability::Constitution);
    order.extend(class.into_iter().flat_map(|class| class.saves.iter()));
    order.extend([
        Ability::Dexterity,
        Ability::Wisdom,
        Ability::Strength,
        Ability::Charisma,
        Ability::Intelligence,
    ]);
    let mut seen = BTreeSet::new();
    order.retain(|ability| seen.insert(*ability));
    order
}

/// Two choices of skills as one; a list only counts when both have one.
fn either(one: SkillChoice, other: SkillChoice) -> SkillChoice {
    let from = if one.from.is_empty() || other.from.is_empty() {
        Vec::new()
    } else {
        let all: BTreeSet<Skill> = one.from.into_iter().chain(other.from).collect();
        all.into_iter().collect()
    };
    SkillChoice {
        choose: one.choose.saturating_add(other.choose),
        from,
    }
}

fn summary(id: &RefId, entry: &ContentEntry) -> ContentSummary {
    ContentSummary {
        id: id.clone(),
        kind: entry.kind,
        name: entry.name.clone(),
    }
}

/// A feature whose text stands in an entry.
fn entry_feature(category: FeatureCategory, name: &str, reference: Option<&RefId>) -> FeatureEntry {
    FeatureEntry {
        id: FeatureEntryId::new(),
        category,
        name: name.to_owned(),
        reference: reference.cloned(),
        text: None,
        resource_id: None,
        modifiers: Vec::new(),
        ext: Ext::default(),
    }
}
