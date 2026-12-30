//! Bringing a character from a file together with the one in the campaign
//! (`docs/engine.md` section 6.4).
//!
//! Three versions are compared: the campaign's, the file's, and the last one both
//! had. What changed on one side only needs no question. The command and
//! [`crate::services::update_plan`] share one function, as for a level-up.

mod entries;

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use entries::{Entry, align, find};
use localtt_core::types::{
    Ability,
    AttackEntryId,
    CampaignTime,
    FeatureCategory,
    FeatureEntry,
    FeatureEntryId,
    Formula,
    InventoryEntry,
    InventoryEntryId,
    Resource,
    ResourceId,
    ResourceKind,
    SpellEntryId,
    SpellcastingBlock,
    SpellcastingBlockId,
    StatKey,
    StatblockBody,
    StatblockEntity,
};

use crate::{
    authz,
    content::{ReferenceSource, materialize_content},
    error::EngineError,
    rules,
    transfer::{portable, require_character},
};

/// A character from a file that updates the one in the campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterUpdate {
    /// The character of the file.
    pub character: StatblockEntity,
    /// The last version that the campaign and the file both had. Without it
    /// every difference is a question.
    pub shared: Option<StatblockEntity>,
    /// What the player decided.
    pub choices: MergeChoices,
}

/// What a player decided about an update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeChoices {
    /// Whether the file wins wherever it differs. What the DM keeps to
    /// themselves and what changes in play stays the campaign's even then.
    pub everything: bool,
    /// The questions that go to the file. For all others the campaign's side
    /// stays.
    pub from_file: BTreeSet<Part>,
}

/// One thing on a sheet that is taken from one side.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// Everything that belongs to the levels, when both sides changed them.
    Level,
    /// The name.
    Name,
    /// The race.
    Race,
    /// The background.
    Background,
    /// The alignment.
    Alignment,
    /// The experience points.
    Experience,
    /// One ability score.
    Ability(Ability),
    /// The classes with their levels.
    Classes,
    /// The hit point maximum.
    HitPointMaximum,
    /// The creature type.
    CreatureType,
    /// The size.
    Size,
    /// The senses.
    Senses,
    /// The resistances, vulnerabilities and immunities.
    Defences,
    /// The speeds.
    Speed,
    /// The saving throw proficiencies.
    Saves,
    /// The skill proficiencies.
    Skills,
    /// The armor, weapon and tool proficiencies, and the languages.
    Proficiencies,
    /// The purse.
    Coins,
    /// A number written over the calculated one.
    Override(StatKey),
    /// A tracker, without what is spent of it.
    Resource(ResourceId),
    /// The spells of one class or race.
    SpellBlock(SpellcastingBlockId),
    /// A spell.
    Spell(SpellEntryId),
    /// An item.
    Item(InventoryEntryId),
    /// A written attack.
    Attack(AttackEntryId),
    /// A feature.
    Feature(FeatureEntryId),
    /// The notes.
    Notes,
    /// The boxes about the person.
    Biography,
}

/// What an update changes, and what is to decide.
///
/// It names parts only. Their values are in `ours` and `file`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergePlan {
    /// The revision of the campaign's character that this is about.
    pub rev: u64,
    /// The campaign's character as an export shows it, so an unidentified item
    /// is the item it looks like.
    pub ours: StatblockEntity,
    /// The character of the file, where every entry the campaign knows has the
    /// id it has there.
    pub file: StatblockEntity,
    /// Taken from the file without a question.
    pub taken: BTreeSet<Part>,
    /// What the player picks a side for, decided or not.
    pub questions: BTreeSet<Part>,
    /// The parts that [`Part::Level`] decides about together.
    pub level: BTreeSet<Part>,
}

/// Updates a copy of `ours`, and says what is different.
///
/// `now` is the campaign time.
///
/// # Errors
///
/// [`EngineError::Malformed`] for anything but player characters of one ruleset,
/// and [`EngineError::Content`] when the reference source fails.
pub(crate) fn apply(
    ours: &StatblockEntity,
    update: &CharacterUpdate,
    now: CampaignTime,
    reference: &dyn ReferenceSource,
) -> Result<(StatblockEntity, MergePlan), EngineError> {
    for sheet in [Some(ours), Some(&update.character), update.shared.as_ref()]
        .into_iter()
        .flatten()
    {
        require_character(sheet)?;
        if sheet.ruleset != ours.ruleset {
            return Err(EngineError::Malformed {
                reason: "the character follows another ruleset".to_owned(),
            });
        }
    }
    let (mut merged, plan) = merge(ours, update, now);
    if merged.body.levels != ours.body.levels {
        // A tracker the file does not know still counts by the old levels. For
        // the others the maximum is decided.
        let decided = merged.body.resources.clone();
        let before = materialize_content(ours, reference)?;
        let after = materialize_content(&merged, reference)?;
        rules::follow_class_lines(ours, &before, &mut merged, &after);
        for (resource, decided) in merged.body.resources.iter_mut().zip(decided) {
            if find(&plan.file.body.resources, resource.id).is_some() {
                *resource = decided;
            }
        }
    }
    Ok((merged, plan))
}

fn merge(
    ours: &StatblockEntity,
    update: &CharacterUpdate,
    now: CampaignTime,
) -> (StatblockEntity, MergePlan) {
    let mut merged = ours.clone();
    let mut file = portable(update.character.clone(), now);
    let mut shared = update.shared.clone().map(|shared| portable(shared, now));
    let everything = update.choices.everything;

    for entry in &mut merged.body.inventory {
        *entry = authz::known_to_players(entry);
    }
    let mut base = shared.as_mut().map(|shared| &mut shared.body);
    align_entries(&merged.body, &mut file.body, base.as_deref_mut());
    protect_items(
        &ours.body.inventory,
        &mut file.body.inventory,
        base.as_deref_mut().map(|base| &mut base.inventory),
        everything,
    );
    let mut merger = Merger {
        choices: &update.choices,
        both_levelled: match &base {
            Some(base) => base.levels != merged.body.levels && base.levels != file.body.levels,
            None => merged.body.levels != file.body.levels,
        },
        plan: MergePlan {
            rev: ours.rev,
            ours: portable(ours.clone(), now),
            file: file.clone(),
            taken: BTreeSet::new(),
            questions: BTreeSet::new(),
            level: BTreeSet::new(),
        },
    };

    // What is spent is not compared, so it is not in the way of anything.
    forget_spent(&mut merged.body.resources);
    forget_spent(&mut file.body.resources);
    if let Some(base) = base {
        forget_spent(&mut base.resources);
    }
    let known = shared.as_ref();
    merger.field(
        &Place::alone(Part::Name),
        known.map(|shared| &shared.name),
        &mut merged.name,
        &file.name,
    );
    merger.body(
        known.map(|shared| &shared.body),
        &mut merged.body,
        &file.body,
    );

    restore_hidden(&ours.body.inventory, &mut merged.body.inventory);
    restore_spent(&ours.body.resources, &mut merged.body.resources);
    let hp = &mut merged.body.hp;
    if hp.max < ours.body.hp.max {
        hp.current = hp.current.min(hp.max);
    }
    drop_broken_links(&mut merged.body, [&ours.body, &file.body]);
    (merged, merger.plan)
}

/// Where a decision belongs.
struct Place {
    part: Part,
    /// Whether a level-up can change it.
    level: bool,
}

impl Place {
    fn alone(part: Part) -> Self {
        Self { part, level: false }
    }

    fn of_level(part: Part) -> Self {
        Self { part, level: true }
    }
}

struct Merger<'a> {
    choices: &'a MergeChoices,
    /// Choices of a level belong together, so two different levels are not mixed.
    both_levelled: bool,
    plan: MergePlan,
}

impl Merger<'_> {
    /// Whether the file's value replaces the campaign's. `shared` is `None` when
    /// it is not known what both once had.
    fn takes<T: PartialEq>(
        &mut self,
        place: &Place,
        shared: Option<&T>,
        ours: &T,
        file: &T,
    ) -> bool {
        if ours == file {
            return false;
        }
        let part = place.part.clone();
        if self.choices.everything {
            self.plan.taken.insert(part);
            return true;
        }
        if place.level && self.both_levelled {
            self.plan.level.insert(part);
            return self.ask(Part::Level);
        }
        match shared {
            Some(shared) if shared == file => false,
            Some(shared) if shared == ours => {
                self.plan.taken.insert(part);
                true
            }
            _ => self.ask(part),
        }
    }

    fn ask(&mut self, part: Part) -> bool {
        let answer = self.choices.from_file.contains(&part);
        self.plan.questions.insert(part);
        answer
    }

    fn field<T: Clone + PartialEq>(
        &mut self,
        place: &Place,
        shared: Option<&T>,
        ours: &mut T,
        file: &T,
    ) {
        if self.takes(place, shared, ours, file) {
            ours.clone_from(file);
        }
    }

    fn map<K: Clone + Ord, V: Clone + PartialEq>(
        &mut self,
        place: impl Fn(&K) -> Place,
        shared: Option<&BTreeMap<K, V>>,
        ours: &mut BTreeMap<K, V>,
        file: &BTreeMap<K, V>,
    ) {
        let keys: BTreeSet<K> = ours.keys().chain(file.keys()).cloned().collect();
        for key in keys {
            let before = shared.map(|shared| shared.get(&key));
            let theirs = file.get(&key);
            if self.takes(&place(&key), before.as_ref(), &ours.get(&key), &theirs) {
                match theirs {
                    Some(value) => ours.insert(key, value.clone()),
                    None => ours.remove(&key),
                };
            }
        }
    }

    /// Merges a list whose entries have ids. `both` merges one that is on both
    /// sides.
    fn list<E: Entry>(
        &mut self,
        place: impl Fn(&E) -> Place,
        shared: Option<&[E]>,
        ours: &mut Vec<E>,
        file: &[E],
        both: impl Fn(&mut Self, &Place, Option<&E>, &mut E, &E),
    ) {
        let known: BTreeSet<E::Id> = ours.iter().map(Entry::id).collect();
        for mut entry in mem::take(ours) {
            let before = shared.map(|shared| find(shared, entry.id()));
            let place = place(&entry);
            if let Some(theirs) = find(file, entry.id()) {
                both(self, &place, before.flatten(), &mut entry, theirs);
                ours.push(entry);
            } else if !self.takes(&place, before.as_ref(), &Some(&entry), &None) {
                ours.push(entry);
            }
        }
        for entry in file.iter().filter(|entry| !known.contains(&entry.id())) {
            let before = shared.map(|shared| find(shared, entry.id()));
            if self.takes(&place(entry), before.as_ref(), &None, &Some(entry)) {
                ours.push(entry.clone());
            }
        }
    }

    fn body(
        &mut self,
        shared: Option<&StatblockBody>,
        ours: &mut StatblockBody,
        file: &StatblockBody,
    ) {
        // A character has no challenge rating, and hit points, death saves,
        // exhaustion, inspiration and statuses change in play.
        macro_rules! fields {
            ($($place:expr => $($field:ident).+;)*) => {$(
                self.field(
                    &$place,
                    shared.map(|shared| &shared.$($field).+),
                    &mut ours.$($field).+,
                    &file.$($field).+,
                );
            )*};
        }
        fields! {
            Place::alone(Part::Race) => identity.race;
            Place::alone(Part::Background) => identity.background;
            Place::alone(Part::Alignment) => identity.alignment;
            Place::alone(Part::Experience) => identity.experience;
            Place::of_level(Part::Ability(Ability::Strength)) => abilities.strength;
            Place::of_level(Part::Ability(Ability::Dexterity)) => abilities.dexterity;
            Place::of_level(Part::Ability(Ability::Constitution)) => abilities.constitution;
            Place::of_level(Part::Ability(Ability::Intelligence)) => abilities.intelligence;
            Place::of_level(Part::Ability(Ability::Wisdom)) => abilities.wisdom;
            Place::of_level(Part::Ability(Ability::Charisma)) => abilities.charisma;
            Place::of_level(Part::Classes) => levels;
            Place::of_level(Part::HitPointMaximum) => hp.max;
            Place::alone(Part::CreatureType) => creature_type;
            Place::alone(Part::Size) => size;
            Place::alone(Part::Senses) => senses;
            Place::alone(Part::Defences) => defences.vulnerabilities;
            Place::alone(Part::Defences) => defences.resistances;
            Place::alone(Part::Defences) => defences.immunities;
            Place::alone(Part::Defences) => defences.conditions;
            Place::alone(Part::Speed) => speed;
            Place::of_level(Part::Saves) => proficiencies.saves;
            Place::of_level(Part::Proficiencies) => proficiencies.armor;
            Place::of_level(Part::Proficiencies) => proficiencies.weapons;
            Place::of_level(Part::Proficiencies) => proficiencies.tools;
            Place::of_level(Part::Proficiencies) => proficiencies.languages;
            Place::alone(Part::Coins) => coins;
            Place::alone(Part::Notes) => notes;
            Place::alone(Part::Biography) => biography.personality;
            Place::alone(Part::Biography) => biography.ideals;
            Place::alone(Part::Biography) => biography.bonds;
            Place::alone(Part::Biography) => biography.flaws;
            Place::alone(Part::Biography) => biography.age;
            Place::alone(Part::Biography) => biography.height;
            Place::alone(Part::Biography) => biography.weight;
            Place::alone(Part::Biography) => biography.eyes;
            Place::alone(Part::Biography) => biography.skin;
            Place::alone(Part::Biography) => biography.hair;
            Place::alone(Part::Biography) => biography.appearance;
            Place::alone(Part::Biography) => biography.backstory;
            Place::alone(Part::Biography) => biography.allies;
            Place::alone(Part::Biography) => biography.faction;
            Place::alone(Part::Biography) => biography.treasure;
        }
        self.map(
            |_| Place::of_level(Part::Skills),
            shared.map(|shared| &shared.proficiencies.skills),
            &mut ours.proficiencies.skills,
            &file.proficiencies.skills,
        );
        self.map(
            |stat: &StatKey| Place::alone(Part::Override(stat.clone())),
            shared.map(|shared| &shared.overrides),
            &mut ours.overrides,
            &file.overrides,
        );
        self.list(
            resource_place,
            shared.map(|shared| shared.resources.as_slice()),
            &mut ours.resources,
            &file.resources,
            Self::field,
        );
        self.list(
            |block| Place::of_level(Part::SpellBlock(block.id)),
            shared.map(|shared| shared.spellcasting.as_slice()),
            &mut ours.spellcasting,
            &file.spellcasting,
            Self::spells,
        );
        self.list(
            |entry| Place::alone(Part::Item(entry.id)),
            shared.map(|shared| shared.inventory.as_slice()),
            &mut ours.inventory,
            &file.inventory,
            Self::item,
        );
        self.list(
            |attack| Place::alone(Part::Attack(attack.id)),
            shared.map(|shared| shared.attacks.as_slice()),
            &mut ours.attacks,
            &file.attacks,
            Self::field,
        );
        self.list(
            feature_place,
            shared.map(|shared| shared.features.as_slice()),
            &mut ours.features,
            &file.features,
            Self::field,
        );
    }

    fn spells(
        &mut self,
        place: &Place,
        shared: Option<&SpellcastingBlock>,
        ours: &mut SpellcastingBlock,
        file: &SpellcastingBlock,
    ) {
        let source = shared.map(|shared| &shared.source);
        self.field(place, source, &mut ours.source, &file.source);
        let ability = shared.map(|shared| &shared.ability);
        self.field(place, ability, &mut ours.ability, &file.ability);
        self.list(
            |spell| Place::of_level(Part::Spell(spell.id)),
            shared.map(|shared| shared.spells.as_slice()),
            &mut ours.spells,
            &file.spells,
            Self::field,
        );
    }

    /// Twenty arrows less in the campaign and a new note in the file are no
    /// contradiction, so an item is merged field by field.
    fn item(
        &mut self,
        place: &Place,
        shared: Option<&InventoryEntry>,
        ours: &mut InventoryEntry,
        file: &InventoryEntry,
    ) {
        let item = shared.map(|shared| &shared.item);
        self.field(place, item, &mut ours.item, &file.item);
        let qty = shared.map(|shared| &shared.qty);
        self.field(place, qty, &mut ours.qty, &file.qty);
        let shot = shared.map(|shared| &shared.shot);
        self.field(place, shot, &mut ours.shot, &file.shot);
        let state = shared.map(|shared| &shared.state);
        self.field(place, state, &mut ours.state, &file.state);
        let attuned = shared.map(|shared| &shared.attuned);
        self.field(place, attuned, &mut ours.attuned, &file.attuned);
        let notes = shared.map(|shared| &shared.notes);
        self.field(place, notes, &mut ours.notes, &file.notes);
    }
}

fn resource_place(resource: &Resource) -> Place {
    let part = Part::Resource(resource.id);
    match resource.kind {
        ResourceKind::SpellSlot { .. } | ResourceKind::PactSlot | ResourceKind::HitDie { .. } => {
            Place::of_level(part)
        }
        ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => Place::alone(part),
    }
}

fn feature_place(feature: &FeatureEntry) -> Place {
    let part = Part::Feature(feature.id);
    match feature.category {
        FeatureCategory::Class | FeatureCategory::Feat => Place::of_level(part),
        FeatureCategory::Race
        | FeatureCategory::Trait
        | FeatureCategory::Action
        | FeatureCategory::Reaction
        | FeatureCategory::Legendary
        | FeatureCategory::Other => Place::alone(part),
    }
}

/// Gives the same entries the same ids, also where one names another.
fn align_entries(
    ours: &StatblockBody,
    file: &mut StatblockBody,
    mut shared: Option<&mut StatblockBody>,
) {
    macro_rules! same_ids {
        ($list:ident) => {
            align(
                &ours.$list,
                &mut file.$list,
                shared.as_deref_mut().map(|shared| &mut shared.$list),
            )
        };
    }
    same_ids!(levels);
    same_ids!(attacks);
    same_ids!(features);
    same_ids!(spellcasting);
    let items = same_ids!(inventory);
    let resources = same_ids!(resources);
    for body in [Some(&mut *file), shared.as_deref_mut()]
        .into_iter()
        .flatten()
    {
        let links = body.attacks.iter_mut();
        for link in links.filter_map(|attack| attack.from_inventory.as_mut()) {
            *link = items.get(link).copied().unwrap_or(*link);
        }
        let links = body.features.iter_mut();
        for link in links.filter_map(|feature| feature.resource_id.as_mut()) {
            *link = resources.get(link).copied().unwrap_or(*link);
        }
    }
    for block in &mut file.spellcasting {
        let Some(known) = find(&ours.spellcasting, block.id) else {
            continue;
        };
        let before = shared.as_deref_mut().and_then(|shared| {
            shared
                .spellcasting
                .iter_mut()
                .find(|old| old.id == block.id)
        });
        align(
            &known.spells,
            &mut block.spells,
            before.map(|before| &mut before.spells),
        );
    }
}

/// Keeps what the campaign alone knows about an item out of the comparison, so
/// that no question gives it away and no answer replaces it.
fn protect_items(
    ours: &[InventoryEntry],
    file: &mut Vec<InventoryEntry>,
    mut shared: Option<&mut Vec<InventoryEntry>>,
    everything: bool,
) {
    for entry in ours {
        let known = authz::known_to_players(entry);
        let mut before = shared
            .as_mut()
            .and_then(|shared| shared.iter_mut().find(|old| old.id == entry.id));
        let hidden = entry.unidentified.is_some();
        match file.iter_mut().find(|other| other.id == entry.id) {
            Some(theirs) if hidden => {
                theirs.item = known.item.clone();
                if let Some(before) = &mut before {
                    before.item = known.item;
                }
            }
            // The file knows only what the item looked like before the DM told.
            Some(theirs)
                if everything && before.as_ref().is_some_and(|old| old.item == theirs.item) =>
            {
                theirs.item = known.item;
            }
            // Given after the file was made, so its player did not drop it.
            None if hidden && everything && before.is_none() => file.push(known),
            _ => {}
        }
    }
}

fn restore_hidden(ours: &[InventoryEntry], merged: &mut [InventoryEntry]) {
    for entry in merged {
        if let Some(known) = find(ours, entry.id)
            && known.unidentified.is_some()
        {
            entry.item = known.item.clone();
            entry.unidentified.clone_from(&known.unidentified);
        }
    }
}

fn forget_spent(resources: &mut [Resource]) {
    for resource in resources {
        resource.current = 0;
    }
}

/// What was spent stays spent when a maximum changes; a new tracker is full.
fn restore_spent(ours: &[Resource], merged: &mut [Resource]) {
    for resource in merged {
        let known = find(ours, resource.id);
        resource.current = match (known, &resource.max) {
            (Some(known), Formula::Const(max)) => match known.max {
                Formula::Const(before) if before != *max => {
                    let spent = before.saturating_sub(known.current);
                    max.saturating_sub(spent).max(0)
                }
                Formula::Const(_) | Formula::Expr(_) => known.current,
            },
            (Some(known), Formula::Expr(_)) => known.current,
            (None, Formula::Const(max)) => *max,
            (None, Formula::Expr(_)) => 0,
        };
    }
}

/// An attack or a feature can come from one side and what it names not. A link
/// that led nowhere before is not touched.
fn drop_broken_links(merged: &mut StatblockBody, sides: [&StatblockBody; 2]) {
    let items = &merged.inventory;
    for attack in &mut merged.attacks {
        attack.from_inventory.take_if(|item| {
            find(items, *item).is_none()
                && sides
                    .iter()
                    .any(|side| find(&side.inventory, *item).is_some())
        });
    }
    let resources = &merged.resources;
    for feature in &mut merged.features {
        feature.resource_id.take_if(|resource| {
            find(resources, *resource).is_none()
                && sides
                    .iter()
                    .any(|side| find(&side.resources, *resource).is_some())
        });
    }
}

#[cfg(test)]
mod tests;
