//! What an update from a PDF asks and changes, in words.

use std::collections::BTreeSet;

use localtt_core::types::{
    AttackEntry,
    Coins,
    FeatureEntry,
    Formula,
    InventoryEntry,
    Proficiencies,
    Resource,
    SkillProficiency,
    Speed,
    SpellEntry,
    SpellcastingBlock,
    StatblockEntity,
    UnixTime,
};
use localtt_protocol::{
    CharacterUpdateDto,
    ImportedSheetDto,
    MergeChoicesDto,
    MergePlanDto,
    PartDto,
    UpdateCharacterRequest,
};

use crate::{
    check::{ability_name, stat_name},
    commands::recharge_label,
    editing::{SKILLS, amounts, score},
    format::{
        class_line,
        item_name,
        item_state_label,
        item_text,
        other_speeds,
        ref_text,
        signed,
        size_label,
        spell_level_label,
        story_lines,
        value_text,
    },
};

/// A character from a PDF that can update the one in the campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingUpdate {
    /// Whether a newer version wrote the PDF, so that something may be missing.
    pub newer: bool,
    exported_at: UnixTime,
    update: CharacterUpdateDto,
}

impl PendingUpdate {
    /// Takes the update out of an imported character; `None` when there is
    /// nothing to update.
    #[must_use]
    pub fn of(imported: &ImportedSheetDto) -> Option<Self> {
        let offer = imported.update.as_ref()?;
        Some(Self {
            newer: imported.carried.is_some_and(|carried| carried.newer),
            exported_at: offer.exported_at,
            update: CharacterUpdateDto {
                character: imported.sheet.clone(),
                shared: offer.shared.clone(),
                choices: MergeChoicesDto::default(),
            },
        })
    }

    /// Whether the last version that the campaign and the PDF both had is known.
    #[must_use]
    pub fn has_shared(&self) -> bool {
        self.update.shared.is_some()
    }

    /// The update as the plan is asked for. Its questions do not depend on the
    /// answers.
    #[must_use]
    pub fn draft(&self, everything: bool) -> CharacterUpdateDto {
        CharacterUpdateDto {
            choices: MergeChoicesDto {
                everything,
                from_file: BTreeSet::new(),
            },
            ..self.update.clone()
        }
    }

    /// The update that the player confirmed after seeing `plan`.
    #[must_use]
    pub fn confirmed(
        &self,
        plan: &MergePlanDto,
        everything: bool,
        answers: &BTreeSet<PartDto>,
    ) -> UpdateCharacterRequest {
        let mut update = self.draft(everything);
        update.choices.from_file = answered(plan, answers);
        UpdateCharacterRequest {
            update,
            exported_at: self.exported_at,
            expected_rev: plan.rev,
        }
    }
}

/// The answers that still have a question; the sheet can change meanwhile.
fn answered(plan: &MergePlanDto, answers: &BTreeSet<PartDto>) -> BTreeSet<PartDto> {
    plan.questions.intersection(answers).cloned().collect()
}

/// Whether the sheet would change with these answers.
#[must_use]
pub fn changes(plan: &MergePlanDto, answers: &BTreeSet<PartDto>) -> bool {
    !plan.taken.is_empty() || !answered(plan, answers).is_empty()
}

/// Where a value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The character in the campaign.
    Campaign,
    /// The character in the PDF.
    File,
}

/// One box where the two sides differ. `None` stands for an empty one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxDifference {
    /// What the box is called; empty when the title says it.
    pub label: String,
    /// What the campaign has.
    pub ours: Option<String>,
    /// What the PDF has.
    pub file: Option<String>,
}

/// One part of the sheet on both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// What it is, such as `Item: Rope`.
    pub title: String,
    /// Whether the campaign has it at all.
    pub in_campaign: bool,
    /// Whether the PDF has it at all.
    pub in_file: bool,
    /// The boxes that differ.
    pub boxes: Vec<BoxDifference>,
}

impl Difference {
    /// One side, a line for each box. `None` when that side does not have it.
    fn side(&self, side: Side) -> Option<Vec<String>> {
        let (there, elsewhere) = match side {
            Side::Campaign => (self.in_campaign, self.in_file),
            Side::File => (self.in_file, self.in_campaign),
        };
        if !there {
            return None;
        }
        let text = |difference: &BoxDifference| match side {
            Side::Campaign => difference.ours.clone(),
            Side::File => difference.file.clone(),
        };
        if !elsewhere {
            // The heading has the name, and "no" says nothing without a "yes".
            let telling = |difference: &&BoxDifference| difference.label != "Name";
            let lines = self.boxes.iter().filter(telling).filter_map(|difference| {
                let text = text(difference).filter(|text| text != "no")?;
                Some(labelled(difference, &text))
            });
            return Some(lines.collect());
        }
        if self.boxes.is_empty() {
            // Such as a bonus that the item gives.
            return Some(vec!["differs in its details".to_owned()]);
        }
        let line = |difference| {
            labelled(
                difference,
                &text(difference).unwrap_or_else(|| "empty".to_owned()),
            )
        };
        Some(self.boxes.iter().map(line).collect())
    }

    /// What taking the side of the PDF does, in one line.
    #[must_use]
    pub fn taken(&self) -> String {
        let what = match (self.in_campaign, self.in_file) {
            (true, false) => "goes away".to_owned(),
            (false, _) => "new".to_owned(),
            (true, true) if self.boxes.is_empty() => "changed in its details".to_owned(),
            (true, true) => self
                .boxes
                .iter()
                .map(|difference| {
                    let [ours, file] = [&difference.ours, &difference.file]
                        .map(|side| short(side.as_deref().unwrap_or("empty")));
                    labelled(difference, &format!("{ours} to {file}"))
                })
                .collect::<Vec<_>>()
                .join("; "),
        };
        format!("{} - {what}", self.title)
    }
}

fn labelled(difference: &BoxDifference, text: &str) -> String {
    if difference.label.is_empty() {
        text.to_owned()
    } else {
        format!("{}: {text}", difference.label)
    }
}

/// The start of a long text, for a line that only names it.
fn short(text: &str) -> String {
    const LONGEST: usize = 60;
    let line = text.lines().next().unwrap_or_default();
    if line.len() == text.len() && line.chars().count() <= LONGEST {
        return text.to_owned();
    }
    let start: String = line.chars().take(LONGEST).collect();
    format!("{}...", start.trim_end())
}

/// What one part of the plan is on both sides. [`PartDto::Level`] is several
/// parts, which [`answer_lines`] puts together.
#[must_use]
pub fn difference(plan: &MergePlanDto, part: &PartDto) -> Difference {
    let ours = boxes(part, &plan.ours);
    let file = boxes(part, &plan.file);
    let (in_campaign, in_file) = (ours.is_some(), file.is_some());
    let (ours, file) = (ours.unwrap_or_default(), file.unwrap_or_default());
    let labels: Vec<&String> =
        ours.iter()
            .chain(&file)
            .map(|(label, _)| label)
            .fold(Vec::new(), |mut labels, label| {
                if !labels.contains(&label) {
                    labels.push(label);
                }
                labels
            });
    let text = |side: &[SheetBox], label: &str| {
        side.iter()
            .find(|(known, _)| known == label)
            .map(|(_, text)| text.clone())
            .filter(|text| !text.trim().is_empty())
    };
    let boxes = labels
        .into_iter()
        .map(|label| BoxDifference {
            label: label.clone(),
            ours: text(&ours, label),
            file: text(&file, label),
        })
        .filter(|difference| difference.ours != difference.file)
        .collect();
    Difference {
        title: title(plan, part),
        in_campaign,
        in_file,
        boxes,
    }
}

/// What one side has for a question, line by line.
#[must_use]
pub fn answer_lines(plan: &MergePlanDto, question: &PartDto, side: Side) -> Vec<String> {
    if *question != PartDto::Level {
        let lines = difference(plan, question).side(side);
        return match lines {
            None => vec!["not there".to_owned()],
            Some(lines) if lines.is_empty() => vec!["there".to_owned()],
            Some(lines) => lines,
        };
    }
    plan.level
        .iter()
        .filter_map(|part| {
            let difference = difference(plan, part);
            let lines = difference.side(side)?;
            Some(if lines.is_empty() {
                difference.title
            } else {
                format!("{}: {}", difference.title, lines.join("; "))
            })
        })
        .collect()
}

/// The heading of a part, such as `Spell: Fly`.
#[must_use]
pub fn title(plan: &MergePlanDto, part: &PartDto) -> String {
    let fixed = match part {
        PartDto::Level => "Levels",
        PartDto::Name => "Name",
        PartDto::Race => "Race",
        PartDto::Background => "Background",
        PartDto::Alignment => "Alignment",
        PartDto::Experience => "Experience",
        PartDto::Classes => "Class and level",
        PartDto::HitPointMaximum => "Hit point maximum",
        PartDto::CreatureType => "Type",
        PartDto::Size => "Size",
        PartDto::Senses => "Senses",
        PartDto::Defences => "Resistances and immunities",
        PartDto::Speed => "Speed",
        PartDto::Saves => "Saving throws",
        PartDto::Skills => "Skills",
        PartDto::Proficiencies => "Proficiencies and languages",
        PartDto::Coins => "Coins",
        PartDto::Notes => "Notes",
        PartDto::Biography => "Person and story",
        PartDto::Ability(ability) => ability_name(*ability),
        PartDto::Override(stat) => return format!("{}, written by hand", stat_name(stat)),
        PartDto::Resource(id) => {
            return named(plan, "Tracker", |sheet| {
                let found = sheet.body.resources.iter().find(|entry| entry.id == *id)?;
                Some(found.name.clone())
            });
        }
        PartDto::SpellBlock(id) => {
            return named(plan, "Spells of", |sheet| {
                let mut blocks = sheet.body.spellcasting.iter();
                let found = blocks.find(|entry| entry.id == *id)?;
                Some(ref_text(&found.source).to_owned())
            });
        }
        PartDto::Spell(id) => {
            return named(plan, "Spell", |sheet| {
                let mut spells = sheet.body.spellcasting.iter().flat_map(|b| &b.spells);
                Some(spells.find(|entry| entry.id == *id)?.name.clone())
            });
        }
        PartDto::Item(id) => {
            return named(plan, "Item", |sheet| {
                let found = sheet.body.inventory.iter().find(|entry| entry.id == *id)?;
                Some(item_name(&found.item))
            });
        }
        PartDto::Attack(id) => {
            return named(plan, "Attack", |sheet| {
                let found = sheet.body.attacks.iter().find(|entry| entry.id == *id)?;
                Some(found.name.clone())
            });
        }
        PartDto::Feature(id) => {
            return named(plan, "Feature", |sheet| {
                let found = sheet.body.features.iter().find(|entry| entry.id == *id)?;
                Some(found.name.clone())
            });
        }
    };
    fixed.to_owned()
}

/// The name of an entry, from the campaign if it has it.
fn named(
    plan: &MergePlanDto,
    kind: &str,
    name: impl Fn(&StatblockEntity) -> Option<String>,
) -> String {
    let name = name(&plan.ours).or_else(|| name(&plan.file));
    format!("{kind}: {}", name.unwrap_or_default())
}

/// A box of the sheet: its label and what is in it.
type SheetBox = (String, String);

fn single(text: impl Into<String>) -> Option<Vec<SheetBox>> {
    Some(vec![(String::new(), text.into())])
}

fn labels<const N: usize>(lines: [(&str, String); N]) -> Vec<SheetBox> {
    lines
        .into_iter()
        .map(|(label, text)| (label.to_owned(), text))
        .collect()
}

/// What `sheet` has in the boxes of a part; `None` when it has no such entry.
fn boxes(part: &PartDto, sheet: &StatblockEntity) -> Option<Vec<SheetBox>> {
    let body = &sheet.body;
    let identity = &body.identity;
    match part {
        PartDto::Level => Some(Vec::new()),
        PartDto::Name => single(&sheet.name),
        PartDto::Race => single(identity.race.as_ref().map_or("", ref_text)),
        PartDto::Background => single(identity.background.as_ref().map_or("", ref_text)),
        PartDto::Alignment => single(&identity.alignment),
        PartDto::Experience => single(
            identity
                .experience
                .map_or_else(String::new, |points| points.to_string()),
        ),
        PartDto::Ability(ability) => single(score(&body.abilities, *ability).to_string()),
        PartDto::Classes => single(class_line(&body.levels)),
        PartDto::HitPointMaximum => single(body.hp.max.to_string()),
        PartDto::CreatureType => single(body.creature_type.clone().unwrap_or_default()),
        PartDto::Size => single(size_label(body.size)),
        PartDto::Senses => single(&body.senses),
        PartDto::Defences => {
            let boxes = body.defences.boxes();
            Some(labels(
                boxes.map(|(kind, text)| (kind.label(), text.to_owned())),
            ))
        }
        PartDto::Speed => single(speed_text(&body.speed)),
        PartDto::Saves => {
            let saves = body.proficiencies.saves.iter();
            single(
                saves
                    .map(|save| ability_name(*save))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        }
        PartDto::Skills => Some(skill_boxes(&body.proficiencies)),
        PartDto::Proficiencies => {
            let trained = &body.proficiencies;
            Some(labels([
                ("Armor", trained.armor.clone()),
                ("Weapons", trained.weapons.clone()),
                ("Tools", trained.tools.clone()),
                ("Languages", trained.languages.clone()),
            ]))
        }
        PartDto::Coins => single(coins_text(&body.coins)),
        PartDto::Override(stat) => {
            let written = body.overrides.get(stat)?;
            single(value_text(Some(written)))
        }
        PartDto::Resource(id) => {
            let found = body.resources.iter().find(|entry| entry.id == *id)?;
            Some(tracker_boxes(found))
        }
        PartDto::SpellBlock(id) => {
            let found = body.spellcasting.iter().find(|entry| entry.id == *id)?;
            Some(block_boxes(found))
        }
        PartDto::Spell(id) => {
            let mut spells = body.spellcasting.iter().flat_map(|block| &block.spells);
            spells.find(|entry| entry.id == *id).map(spell_boxes)
        }
        PartDto::Item(id) => {
            let found = body.inventory.iter().find(|entry| entry.id == *id)?;
            Some(item_boxes(found))
        }
        PartDto::Attack(id) => {
            let found = body.attacks.iter().find(|entry| entry.id == *id)?;
            Some(attack_boxes(found))
        }
        PartDto::Feature(id) => {
            let found = body.features.iter().find(|entry| entry.id == *id)?;
            Some(feature_boxes(found))
        }
        PartDto::Notes => single(&body.notes),
        PartDto::Biography => Some(
            story_lines(&body.biography)
                .into_iter()
                .map(|line| (line.label.to_owned(), line.text))
                .collect(),
        ),
    }
}

fn speed_text(speed: &Speed) -> String {
    let others = other_speeds(speed);
    if others.is_empty() {
        format!("{} ft", speed.walk_ft)
    } else {
        format!("{} ft, {others}", speed.walk_ft)
    }
}

fn skill_boxes(trained: &Proficiencies) -> Vec<SheetBox> {
    let trained = |skill| match trained.skills.get(skill)? {
        SkillProficiency::Proficient => Some("proficient"),
        SkillProficiency::Expertise => Some("expertise"),
    };
    SKILLS
        .iter()
        .filter_map(|(skill, label)| Some(((*label).to_owned(), trained(skill)?.to_owned())))
        .collect()
}

fn coins_text(coins: &Coins) -> String {
    let [cp, sp, ep, gp, pp] = amounts(coins);
    let purse = [(pp, "pp"), (gp, "gp"), (ep, "ep"), (sp, "sp"), (cp, "cp")]
        .into_iter()
        .filter(|(amount, _)| *amount != 0)
        .map(|(amount, coin)| format!("{amount} {coin}"))
        .collect::<Vec<_>>();
    if purse.is_empty() {
        "no coins".to_owned()
    } else {
        purse.join(", ")
    }
}

fn tracker_boxes(tracker: &Resource) -> Vec<SheetBox> {
    let max = match &tracker.max {
        Formula::Const(max) => max.to_string(),
        Formula::Expr(_) => "calculated".to_owned(),
    };
    labels([
        ("Name", tracker.name.clone()),
        ("Maximum", max),
        ("Comes back", recharge_label(tracker.recharge).to_owned()),
    ])
}

fn block_boxes(block: &SpellcastingBlock) -> Vec<SheetBox> {
    labels([
        ("Name", ref_text(&block.source).to_owned()),
        ("Ability", ability_name(block.ability).to_owned()),
    ])
}

fn spell_boxes(spell: &SpellEntry) -> Vec<SheetBox> {
    labels([
        ("Name", spell.name.clone()),
        ("Level", spell_level_label(spell.level)),
        ("Prepared", yes_or_no(spell.prepared)),
    ])
}

fn item_boxes(entry: &InventoryEntry) -> Vec<SheetBox> {
    labels([
        ("Name", item_name(&entry.item)),
        ("Amount", entry.qty.to_string()),
        ("Worn", item_state_label(entry.state).to_owned()),
        ("Attuned", yes_or_no(entry.attuned)),
        ("Notes", entry.notes.clone()),
        ("Description", item_text(&entry.item).unwrap_or_default()),
    ])
}

fn attack_boxes(attack: &AttackEntry) -> Vec<SheetBox> {
    labels([
        ("Name", attack.name.clone()),
        ("Bonus", attack.bonus.map_or_else(String::new, signed)),
        ("Damage", attack.damage_text.clone()),
    ])
}

fn feature_boxes(feature: &FeatureEntry) -> Vec<SheetBox> {
    labels([
        ("Name", feature.name.clone()),
        ("Text", feature.text.clone().unwrap_or_default()),
    ])
}

fn yes_or_no(value: bool) -> String {
    if value { "yes" } else { "no" }.to_owned()
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            Abilities,
            ClassLevel,
            ClassLevelId,
            EntityId,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntryId,
            InlineItem,
            InventoryEntryId,
            InventoryItem,
            ItemKind,
            ItemState,
            KnownStat,
            OverrideValue,
            PlayerId,
            RefOrText,
            Skill,
            StatKey,
        },
    };
    use localtt_protocol::{CarriedDto, SheetCheckDto, UpdateOfferDto};

    use super::*;

    fn aria() -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 7);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn plan(change: impl FnOnce(&mut StatblockEntity, &mut StatblockEntity)) -> MergePlanDto {
        let (mut ours, mut file) = (aria(), aria());
        change(&mut ours, &mut file);
        MergePlanDto {
            rev: 4,
            ours: Box::new(ours),
            file: Box::new(file),
            taken: BTreeSet::new(),
            questions: BTreeSet::new(),
            level: BTreeSet::new(),
        }
    }

    fn rope(notes: &str) -> InventoryEntry {
        InventoryEntry {
            id: InventoryEntryId::new(),
            item: InventoryItem::Inline(InlineItem {
                name: "Rope".to_owned(),
                description: String::new(),
                kind: ItemKind::Gear,
                requires_attunement: false,
                weight_oz: None,
                value: None,
                properties: None,
                modifiers: Vec::new(),
                resource: None,
                ext: Ext::default(),
            }),
            qty: 2,
            state: ItemState::Stowed,
            attuned: false,
            notes: notes.to_owned(),
            unidentified: None,
            shot: 0,
        }
    }

    fn feature(name: &str) -> FeatureEntry {
        FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Feat,
            name: name.to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        }
    }

    fn wizard(level: i32) -> ClassLevel {
        ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text("Wizard".to_owned()),
            level,
            subclass: None,
            hit_die: Some(6),
            caster: None,
        }
    }

    fn lines(plan: &MergePlanDto, part: &PartDto) -> [Vec<String>; 2] {
        [Side::Campaign, Side::File].map(|side| answer_lines(plan, part, side))
    }

    #[test]
    fn a_value_shows_both_sides() {
        let plan = plan(|ours, file| {
            ours.body.coins.gp = 50;
            ours.body.coins.cp = 3;
            file.body.identity.alignment = "Good".to_owned();
            let ac = StatKey::Known(KnownStat::Ac);
            file.body.overrides.insert(ac, OverrideValue::Int(16));
        });
        assert_eq!(
            lines(&plan, &PartDto::Coins),
            [["50 gp, 3 cp"], ["no coins"]]
        );
        assert_eq!(lines(&plan, &PartDto::Alignment), [["empty"], ["Good"]]);
        let ac = PartDto::Override(StatKey::Known(KnownStat::Ac));
        assert_eq!(lines(&plan, &ac), [["not there"], ["16"]]);
        assert_eq!(title(&plan, &ac), "Armor class, written by hand");
        assert_eq!(
            difference(&plan, &PartDto::Alignment).taken(),
            "Alignment - empty to Good"
        );
    }

    #[test]
    fn only_the_boxes_that_differ_are_named() {
        let plan = plan(|ours, file| {
            for (sheet, age) in [(ours, "19"), (file, "20")] {
                sheet.body.biography.age = age.to_owned();
                sheet.body.biography.eyes = "green".to_owned();
                let skills = &mut sheet.body.proficiencies.skills;
                skills.insert(Skill::Stealth, SkillProficiency::Proficient);
                if age == "20" {
                    skills.insert(Skill::Stealth, SkillProficiency::Expertise);
                    skills.insert(Skill::Nature, SkillProficiency::Proficient);
                }
            }
        });
        assert_eq!(
            lines(&plan, &PartDto::Biography),
            [["Age: 19"], ["Age: 20"]]
        );
        let [ours, file] = lines(&plan, &PartDto::Skills);
        assert_eq!(ours, ["Stealth: proficient", "Nature: empty"]);
        assert_eq!(file, ["Stealth: expertise", "Nature: proficient"]);
        assert_eq!(
            difference(&plan, &PartDto::Skills).taken(),
            "Skills - Stealth: proficient to expertise; Nature: empty to proficient"
        );
    }

    #[test]
    fn an_entry_on_one_side_is_new_or_goes_away() {
        let (old, new) = (rope("old"), rope(""));
        let [gone, added] = [&old, &new].map(|entry| PartDto::Item(entry.id));
        let plan = plan(|ours, file| {
            ours.body.inventory = vec![old];
            file.body.inventory = vec![new];
        });
        let shown = vec!["Amount: 2".to_owned(), "Worn: stowed".to_owned()];
        let nothing = vec!["not there".to_owned()];
        assert_eq!(lines(&plan, &added), [nothing.clone(), shown.clone()]);
        let with_notes = [shown, vec!["Notes: old".to_owned()]].concat();
        assert_eq!(lines(&plan, &gone), [with_notes, nothing]);
        assert_eq!(difference(&plan, &gone).taken(), "Item: Rope - goes away");
        assert_eq!(difference(&plan, &added).taken(), "Item: Rope - new");
    }

    #[test]
    fn a_difference_without_a_box_still_says_so() {
        let feat = feature("Alert");
        let part = PartDto::Feature(feat.id);
        let plan = plan(|ours, file| {
            let mut other = feat.clone();
            other.category = FeatureCategory::Other;
            ours.body.features = vec![feat];
            file.body.features = vec![other];
        });
        let details = ["differs in its details"];
        assert_eq!(lines(&plan, &part), [details, details]);
        assert_eq!(
            difference(&plan, &part).taken(),
            "Feature: Alert - changed in its details"
        );
    }

    #[test]
    fn two_levels_are_shown_as_a_whole() {
        let (tough, alert) = (feature("Tough"), feature("Alert"));
        let level = [&tough, &alert].map(|feat| PartDto::Feature(feat.id));
        let mut plan = plan(|ours, file| {
            ours.body.levels = vec![wizard(4)];
            ours.body.features = vec![tough];
            file.body.levels = vec![wizard(5)];
            file.body.features = vec![alert];
        });
        plan.level = level.into_iter().chain([PartDto::Classes]).collect();

        let [ours, file] = lines(&plan, &PartDto::Level);

        assert_eq!(ours, ["Class and level: Wizard 4", "Feature: Tough"]);
        assert_eq!(file, ["Class and level: Wizard 5", "Feature: Alert"]);
    }

    #[test]
    fn long_texts_are_cut_in_the_list_and_whole_in_a_question() {
        let story = "word ".repeat(40);
        let plan = plan(|_, file| file.body.notes = format!("{story}\nmore"));
        let taken = difference(&plan, &PartDto::Notes).taken();
        assert!(taken.ends_with("word..."), "{taken}");
        assert!(taken.len() < 100);
        let [_, file] = lines(&plan, &PartDto::Notes);
        assert!(file[0].ends_with("more"));
    }

    #[test]
    fn the_update_holds_only_answers_to_open_questions() {
        let shared = aria();
        let mut imported = ImportedSheetDto {
            sheet: Box::new(aria()),
            unread: Vec::new(),
            check: SheetCheckDto::default(),
            carried: Some(CarriedDto { newer: true }),
            update: None,
        };
        assert_eq!(PendingUpdate::of(&imported), None);
        imported.update = Some(UpdateOfferDto {
            entity: EntityId::new(),
            exported_at: UnixTime::from_seconds(7),
            shared: Some(Box::new(shared.clone())),
        });
        let pending = PendingUpdate::of(&imported).expect("there is an offer");
        assert!(pending.newer && pending.has_shared());
        let mut plan = plan(|_, _| ());
        plan.questions = BTreeSet::from([PartDto::Coins, PartDto::Name]);
        let answers = BTreeSet::from([PartDto::Coins, PartDto::Race]);

        let request = pending.confirmed(&plan, false, &answers);

        assert_eq!(request.expected_rev, 4);
        assert_eq!(request.exported_at, UnixTime::from_seconds(7));
        assert_eq!(request.update.shared.as_deref(), Some(&shared));
        let from_file = BTreeSet::from([PartDto::Coins]);
        assert_eq!(request.update.choices.from_file, from_file);
        assert!(!request.update.choices.everything);
        assert!(changes(&plan, &answers));
        assert!(!changes(&plan, &BTreeSet::from([PartDto::Race])));
        plan.taken = BTreeSet::from([PartDto::Notes]);
        assert!(changes(&plan, &BTreeSet::new()));
    }
}
