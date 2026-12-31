use localtt_core::{
    builders::{CampaignBuilder, StatblockBuilder},
    types::{
        Abilities,
        AclEntry,
        AclLevel,
        AnyEntity,
        AttackEntry,
        Campaign,
        ClassLevel,
        ClassLevelId,
        EntityId,
        EntityKind,
        Ext,
        InlineItem,
        InventoryItem,
        ItemKind,
        ItemLook,
        ItemState,
        KnownStat,
        OverrideValue,
        PlayerId,
        Recharge,
        RefId,
        RefOrText,
        RulesetId,
        Skill,
        SkillProficiency,
        SpellEntry,
        Status,
        StatusDuration,
        StatusId,
        StatusKind,
    },
};

use super::*;
use crate::{
    content::EmptyReference,
    ports::store::CampaignSnapshot,
    services::{update_plan, update_target},
    state::LoadedCampaign,
};

fn now() -> CampaignTime {
    CampaignTime::from_seconds(0)
}

fn item(name: &str, qty: i32) -> InventoryEntry {
    InventoryEntry {
        id: InventoryEntryId::new(),
        item: InventoryItem::Inline(InlineItem {
            name: name.to_owned(),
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
        qty,
        state: ItemState::Carried,
        attuned: false,
        notes: String::new(),
        unidentified: None,
        shot: 0,
    }
}

fn spell(name: &str, reference: Option<&str>) -> SpellEntry {
    SpellEntry {
        id: SpellEntryId::new(),
        name: name.to_owned(),
        reference: reference.map(|raw| RefId::parse(raw).expect("a reference")),
        level: Some(1),
        prepared: true,
    }
}

fn feature(name: &str, category: FeatureCategory) -> FeatureEntry {
    FeatureEntry {
        id: FeatureEntryId::new(),
        category,
        name: name.to_owned(),
        reference: None,
        text: None,
        resource_id: None,
        modifiers: Vec::new(),
        ext: Ext::default(),
    }
}

fn tracker(kind: ResourceKind, name: &str, max: i32, current: i32) -> Resource {
    Resource {
        id: ResourceId::new(),
        name: name.to_owned(),
        kind,
        max: Formula::Const(max),
        current,
        recharge: Recharge::Long,
    }
}

/// A wizard of level 3 with a spell, twenty arrows, two slots and a feature.
fn aria() -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(12)).hp(17, 17);
    let mut aria = builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
        .expect("abilities and hp are set");
    let body = &mut aria.body;
    body.levels = vec![ClassLevel {
        id: ClassLevelId::new(),
        class: RefOrText::Text("Wizard".to_owned()),
        level: 3,
        subclass: None,
        hit_die: Some(6),
        caster: None,
    }];
    body.spellcasting = vec![SpellcastingBlock {
        id: SpellcastingBlockId::new(),
        source: RefOrText::Text("Wizard".to_owned()),
        ability: Ability::Intelligence,
        spells: vec![spell("Shield", None)],
    }];
    body.inventory = vec![item("Arrows", 20)];
    body.resources = vec![tracker(
        ResourceKind::SpellSlot { level: 2 },
        "Level 2",
        2,
        2,
    )];
    body.features = vec![feature("Spellcasting", FeatureCategory::Class)];
    aria
}

/// The three versions: what both had, the campaign's and the file's.
struct Versions {
    shared: Option<StatblockEntity>,
    ours: StatblockEntity,
    file: StatblockEntity,
}

impl Versions {
    fn new() -> Self {
        Self::of(aria())
    }

    fn of(start: StatblockEntity) -> Self {
        Self {
            shared: Some(start.clone()),
            ours: start.clone(),
            file: start,
        }
    }

    fn merge(&self, choices: MergeChoices) -> (StatblockEntity, MergePlan) {
        let update = CharacterUpdate {
            character: self.file.clone(),
            shared: self.shared.clone(),
            choices,
        };
        apply(&self.ours, &update, now(), &EmptyReference).expect("both are characters")
    }

    fn undecided(&self) -> (StatblockEntity, MergePlan) {
        self.merge(MergeChoices::default())
    }

    fn answered(&self, parts: impl IntoIterator<Item = Part>) -> StatblockEntity {
        let choices = MergeChoices {
            everything: false,
            from_file: parts.into_iter().collect(),
        };
        self.merge(choices).0
    }

    fn everything(&self) -> (StatblockEntity, MergePlan) {
        self.merge(MergeChoices {
            everything: true,
            from_file: BTreeSet::new(),
        })
    }
}

fn parts(parts: impl IntoIterator<Item = Part>) -> BTreeSet<Part> {
    parts.into_iter().collect()
}

fn level_to(sheet: &mut StatblockEntity, level: i32, hit_points: i32, slots: i32) {
    let body = &mut sheet.body;
    body.levels[0].level = level;
    body.hp.max = hit_points;
    let slot = &mut body.resources[0];
    let spent = match slot.max {
        Formula::Const(max) => max - slot.current,
        Formula::Expr(_) => 0,
    };
    slot.max = Formula::Const(slots);
    slot.current = slots - spent;
}

#[test]
fn nothing_changes_when_the_file_brings_nothing_new() {
    let mut versions = Versions::new();
    let (merged, plan) = versions.undecided();
    assert_eq!(merged, versions.ours);
    assert!(plan.taken.is_empty() && plan.questions.is_empty());

    // What only the campaign changed is no question either.
    versions.ours.name = "Arya".to_owned();
    versions.ours.body.coins.gp = 50;
    versions.ours.body.inventory.clear();
    let (merged, plan) = versions.undecided();
    assert_eq!(merged, versions.ours);
    assert!(plan.taken.is_empty() && plan.questions.is_empty());
}

#[test]
fn a_change_on_one_side_is_taken_without_a_question() {
    let mut versions = Versions::new();
    let rope = item("Rope", 1);
    versions.ours.body.coins.gp = 50;
    versions.ours.body.inventory.push(rope.clone());
    let file = &mut versions.file;
    file.name = "Arya".to_owned();
    file.body.biography.age = "19".to_owned();
    file.body.abilities.wisdom = 14;
    let book = item("Book", 1);
    file.body.inventory = vec![book.clone()];

    let (merged, plan) = versions.undecided();

    assert_eq!(merged.name, "Arya");
    assert_eq!(merged.body.biography.age, "19");
    assert_eq!(merged.body.abilities.wisdom, 14);
    assert_eq!(merged.body.coins.gp, 50);
    let arrows = versions.ours.body.inventory[0].id;
    assert_eq!(merged.body.inventory, [rope, book.clone()]);
    assert!(plan.questions.is_empty());
    let taken = [
        Part::Name,
        Part::Biography,
        Part::Ability(Ability::Wisdom),
        Part::Item(arrows),
        Part::Item(book.id),
    ];
    assert_eq!(plan.taken, parts(taken));
}

#[test]
fn a_change_on_both_sides_is_a_question_and_the_campaign_wins_until_it_is_answered() {
    let mut versions = Versions::new();
    versions.ours.body.coins.gp = 50;
    versions.file.body.coins.gp = 7;
    let armor_class = StatKey::Known(KnownStat::Ac);
    let ours = &mut versions.ours.body;
    ours.overrides
        .insert(armor_class.clone(), OverrideValue::Int(15));
    let file = &mut versions.file.body;
    file.overrides
        .insert(armor_class.clone(), OverrideValue::Int(16));

    let (merged, plan) = versions.undecided();
    let written = Part::Override(armor_class.clone());
    assert_eq!(merged, versions.ours);
    assert_eq!(plan.questions, parts([Part::Coins, written.clone()]));

    let merged = versions.answered([Part::Coins]);
    assert_eq!(merged.body.coins.gp, 7);
    assert_eq!(
        merged.body.overrides[&armor_class],
        OverrideValue::Int(15),
        "one answer decides one question"
    );
    let merged = versions.answered([written]);
    assert_eq!(merged.body.overrides[&armor_class], OverrideValue::Int(16));
}

#[test]
fn the_same_change_on_both_sides_is_no_question() {
    let mut versions = Versions::new();
    for sheet in [&mut versions.ours, &mut versions.file] {
        sheet.body.coins.gp = 50;
        level_to(sheet, 4, 22, 3);
    }

    let (merged, plan) = versions.undecided();

    assert_eq!(merged, versions.ours);
    assert!(plan.taken.is_empty() && plan.questions.is_empty());
}

#[test]
fn something_removed_here_and_changed_there_is_a_question() {
    let mut versions = Versions::new();
    let arrows = Part::Item(versions.ours.body.inventory[0].id);
    versions.file.body.inventory[0].notes = "silvered".to_owned();
    versions.ours.body.inventory.clear();

    let (merged, plan) = versions.undecided();
    assert!(merged.body.inventory.is_empty());
    assert_eq!(plan.questions, parts([arrows.clone()]));
    let merged = versions.answered([arrows.clone()]);
    assert_eq!(merged.body.inventory, versions.file.body.inventory);

    mem::swap(&mut versions.ours, &mut versions.file);
    let (merged, plan) = versions.undecided();
    assert_eq!(merged.body.inventory, versions.ours.body.inventory);
    assert_eq!(plan.questions, parts([arrows.clone()]));
    assert!(versions.answered([arrows]).body.inventory.is_empty());
}

#[test]
fn an_item_is_merged_field_by_field() {
    let mut versions = Versions::new();
    versions.ours.body.inventory[0].qty = 12;
    versions.file.body.inventory[0].notes = "silvered".to_owned();

    let (merged, plan) = versions.undecided();

    let arrows = &merged.body.inventory[0];
    assert_eq!((arrows.qty, arrows.notes.as_str()), (12, "silvered"));
    assert!(plan.questions.is_empty());
    assert_eq!(plan.taken, parts([Part::Item(arrows.id)]));
}

#[test]
fn defences_are_one_question() {
    let mut versions = Versions::new();
    versions.ours.body.defences.resistances = "fire".to_owned();
    versions.file.body.defences.resistances = "cold".to_owned();
    versions.file.body.defences.conditions = "charmed".to_owned();

    let (_, plan) = versions.undecided();
    let merged = versions.answered([Part::Defences]);

    assert_eq!(plan.questions, parts([Part::Defences]));
    assert_eq!(merged.body.defences, versions.file.body.defences);
}

#[test]
fn without_a_shared_version_every_difference_is_a_question() {
    let mut versions = Versions::new();
    versions.shared = None;
    let rope = item("Rope", 1);
    versions.ours.body.inventory.push(rope.clone());
    versions.file.name = "Arya".to_owned();
    let bow = item("Bow", 1);
    versions.file.body.inventory.push(bow.clone());

    let (merged, plan) = versions.undecided();
    assert_eq!(merged, versions.ours);
    assert!(plan.taken.is_empty());
    let questions = [Part::Name, Part::Item(rope.id), Part::Item(bow.id)];
    assert_eq!(plan.questions, parts(questions.clone()));

    let merged = versions.answered(questions);
    assert_eq!(merged, versions.file);
}

#[test]
fn a_level_in_the_file_is_taken_whole() {
    let mut versions = Versions::new();
    level_to(&mut versions.file, 4, 22, 3);
    versions.file.body.abilities.intelligence = 14;
    let feat = feature("Alert", FeatureCategory::Feat);
    versions.file.body.features.push(feat.clone());
    // Played meanwhile: hurt, one slot spent.
    versions.ours.body.hp.current = 9;
    versions.ours.body.resources[0].current = 1;

    let (merged, plan) = versions.undecided();

    assert!(plan.questions.is_empty());
    assert_eq!(merged.body.levels[0].level, 4);
    assert_eq!((merged.body.hp.max, merged.body.hp.current), (22, 9));
    assert_eq!(merged.body.abilities.intelligence, 14);
    assert!(merged.body.features.contains(&feat));
    let slots = &merged.body.resources[0];
    assert_eq!((&slots.max, slots.current), (&Formula::Const(3), 2));
}

#[test]
fn a_level_on_both_sides_is_one_question() {
    let mut versions = Versions::new();
    let wounded = &mut versions.ours;
    level_to(wounded, 4, 21, 3);
    wounded.body.abilities.constitution = 14;
    wounded.body.hp.current = 9;
    let tough = feature("Tough", FeatureCategory::Feat);
    wounded.body.features.push(tough.clone());
    let file = &mut versions.file;
    level_to(file, 5, 27, 4);
    file.body.abilities.intelligence = 14;
    let fly = spell("Fly", None);
    file.body.spellcasting[0].spells.push(fly.clone());
    file.body.biography.age = "19".to_owned();

    let (merged, plan) = versions.undecided();
    let mut expected = versions.ours.clone();
    expected.body.biography.age = "19".to_owned();
    assert_eq!(merged, expected, "the campaign's level stays until then");
    assert_eq!(plan.questions, parts([Part::Level]));
    assert_eq!(plan.taken, parts([Part::Biography]));
    let level = [
        Part::Classes,
        Part::HitPointMaximum,
        Part::Ability(Ability::Constitution),
        Part::Ability(Ability::Intelligence),
        Part::Feature(tough.id),
        Part::Spell(fly.id),
        Part::Resource(versions.ours.body.resources[0].id),
    ];
    assert_eq!(plan.level, parts(level));

    let merged = versions.answered([Part::Level]);
    let mut expected = versions.file.clone();
    expected.body.hp.current = 9;
    assert_eq!(merged, expected, "nothing of the campaign's level is left");
}

#[test]
fn play_stays_with_the_campaign_even_when_everything_is_taken() {
    let mut versions = Versions::new();
    let status = Status {
        id: StatusId::new(),
        kind: StatusKind::Condition,
        name: "Poisoned".to_owned(),
        reference: None,
        text: None,
        started_at: now(),
        duration: StatusDuration::Indefinite,
        source: None,
        modifiers: Vec::new(),
    };
    let ours = &mut versions.ours;
    ours.rev = 7;
    ours.owner = PlayerId::new();
    ours.body.statuses = vec![status];
    ours.body.hp.current = 3;
    ours.body.hp.temp = 5;
    ours.body.exhaustion = 2;
    ours.body.inspiration = true;
    ours.body.resources[0].current = 0;
    ours.body.coins.gp = 50;
    let file = &mut versions.file;
    file.body.hp.current = 1;
    file.body.resources[0].current = 1;
    file.body.notes = "From the builder".to_owned();

    let (merged, plan) = versions.everything();

    let mut expected = versions.ours.clone();
    expected.body.coins.gp = 0;
    expected.body.notes = "From the builder".to_owned();
    assert_eq!(merged, expected);
    assert_eq!(plan.taken, parts([Part::Coins, Part::Notes]));
    assert!(plan.questions.is_empty());
}

#[test]
fn a_lower_maximum_takes_the_hit_points_above_it() {
    let mut versions = Versions::new();
    versions.file.body.hp.max = 12;
    assert_eq!(versions.undecided().0.body.hp.current, 12);
    versions.ours.body.hp.current = 4;
    assert_eq!(versions.undecided().0.body.hp.current, 4);
}

fn hidden_ring() -> InventoryEntry {
    let mut ring = item("Ring of Doom", 1);
    ring.unidentified = Some(ItemLook {
        name: "Plain ring".to_owned(),
        text: "It is cold.".to_owned(),
    });
    ring
}

#[test]
fn nobody_learns_or_loses_what_the_dm_keeps_hidden() {
    let mut start = aria();
    start.body.inventory = vec![hidden_ring()];
    let ring = Part::Item(start.body.inventory[0].id);
    let mut versions = Versions::of(start);
    // The export shows the look only, and the player writes on it.
    versions.shared = versions
        .shared
        .map(|shared| portable(shared, CampaignTime::from_seconds(0)));
    versions.file = portable(versions.file, now());
    let theirs = &mut versions.file.body.inventory[0];
    theirs.state = ItemState::Equipped;
    if let InventoryItem::Inline(item) = &mut theirs.item {
        item.name = "My precious".to_owned();
    }

    let mut alone = Versions {
        shared: None,
        ours: versions.ours.clone(),
        file: versions.file.clone(),
    };
    for case in [&versions, &alone] {
        for (merged, plan) in [case.undecided(), case.everything()] {
            let entry = &merged.body.inventory[0];
            assert_eq!(entry.item, versions.ours.body.inventory[0].item);
            assert_eq!(entry.known_name(), "Plain ring");
            assert!(!format!("{plan:?}").contains("Doom"));
        }
    }
    let (merged, _) = versions.undecided();
    assert_eq!(merged.body.inventory[0].state, ItemState::Equipped);
    alone.file.body.inventory[0].state = ItemState::Carried;
    assert!(
        alone.undecided().1.questions.is_empty(),
        "a hidden difference must not show as a question"
    );

    // The player may still throw it away.
    versions.file.body.inventory.clear();
    let (merged, plan) = versions.undecided();
    assert!(merged.body.inventory.is_empty());
    assert_eq!(plan.taken, parts([ring]));
}

#[test]
fn an_item_the_file_cannot_know_well_stays_known() {
    // The DM identified the ring and hid a new one after the file was made.
    let mut start = aria();
    start.body.inventory = vec![hidden_ring()];
    let mut versions = Versions::of(start);
    versions.shared = versions.shared.map(|shared| portable(shared, now()));
    versions.file = portable(versions.file, now());
    versions.file.body.inventory[0].notes = "from my aunt".to_owned();
    versions.ours.body.inventory[0].unidentified = None;
    let mut amulet = hidden_ring();
    amulet.unidentified = Some(ItemLook {
        name: "Amulet".to_owned(),
        text: String::new(),
    });
    versions.ours.body.inventory.push(amulet.clone());

    for (merged, plan) in [versions.undecided(), versions.everything()] {
        let ring = &merged.body.inventory[0];
        assert_eq!(ring.known_name(), "Ring of Doom");
        assert_eq!(ring.notes, "from my aunt");
        assert_eq!(merged.body.inventory[1], amulet);
        assert!(plan.questions.is_empty());
        assert_eq!(plan.taken, parts([Part::Item(ring.id)]));
    }
}

#[test]
fn the_same_spell_added_on_both_sides_is_one_spell() {
    let mut versions = Versions::new();
    let linked = spell("Misty Step", Some("srd2014:spell/misty-step"));
    let ours = &mut versions.ours.body.spellcasting[0].spells;
    ours.push(linked.clone());
    ours.push(spell("Fly", None));
    let kept = versions.ours.clone();
    let file = &mut versions.file.body.spellcasting[0].spells;
    file.push(spell("fly ", None));
    file.push(spell("Misty Step", Some("srd2014:spell/misty-step")));
    file[1].name = "Fly".to_owned();

    let (merged, plan) = versions.undecided();
    assert_eq!(merged, kept);
    assert!(plan.taken.is_empty() && plan.questions.is_empty());

    // By another name it is still the same, and the name is the question.
    versions.file.body.spellcasting[0].spells[2].name = "Blink away".to_owned();
    let (merged, plan) = versions.undecided();
    assert_eq!(merged, kept);
    assert_eq!(plan.questions, parts([Part::Spell(linked.id)]));
    let file = &plan.file.body.spellcasting[0].spells;
    assert_eq!(
        find(file, linked.id).map(|spell| spell.name.as_str()),
        Some("Blink away"),
        "the plan shows the file's side under the campaign's id"
    );
}

#[test]
fn a_new_class_on_both_sides_is_recognized_with_its_spells() {
    let mut versions = Versions::new();
    for sheet in [&mut versions.ours, &mut versions.file] {
        let mut cleric = sheet.body.levels[0].clone();
        cleric.id = ClassLevelId::new();
        cleric.class = RefOrText::Text("Cleric".to_owned());
        cleric.level = 1;
        sheet.body.levels.push(cleric);
        sheet.body.spellcasting.push(SpellcastingBlock {
            id: SpellcastingBlockId::new(),
            source: RefOrText::Text("Cleric".to_owned()),
            ability: Ability::Wisdom,
            spells: vec![spell("Bless", None)],
        });
    }
    let (merged, plan) = versions.undecided();
    assert_eq!(merged, versions.ours);
    assert!(plan.taken.is_empty() && plan.questions.is_empty());
}

#[test]
fn two_equal_entries_of_the_shared_version_stay_two() {
    let mut start = aria();
    start.body.inventory = vec![item("Dagger", 1), item("Dagger", 1)];
    let mut versions = Versions::of(start);
    // One was lost in the campaign, the other one was sold in the file.
    versions.ours.body.inventory.remove(0);
    versions.file.body.inventory.remove(1);

    let (merged, plan) = versions.undecided();

    assert!(merged.body.inventory.is_empty());
    assert!(plan.questions.is_empty());
}

#[test]
fn an_entry_with_the_same_id_twice_counts_once() {
    let mut versions = Versions::new();
    let mut twin = versions.file.body.inventory[0].clone();
    twin.qty = 99;
    versions.file.body.inventory.push(twin);
    let new = item("Rope", 1);
    versions.file.body.inventory.extend([new.clone(), new]);

    let (merged, _) = versions.undecided();

    let ids: BTreeSet<_> = merged.body.inventory.iter().map(|entry| entry.id).collect();
    assert_eq!((ids.len(), merged.body.inventory.len()), (2, 2));
}

#[test]
fn links_follow_the_entry_they_name() {
    let mut versions = Versions::new();
    let rage = |sheet: &mut StatblockEntity| {
        let uses = tracker(ResourceKind::Feature, "Rage", 2, 2);
        let mut feature = feature("Rage", FeatureCategory::Other);
        feature.resource_id = Some(uses.id);
        sheet.body.resources.push(uses);
        sheet.body.features.push(feature);
    };
    rage(&mut versions.ours);
    rage(&mut versions.file);
    let bow = item("Bow", 1);
    versions.file.body.inventory.push(bow.clone());
    versions.file.body.attacks = vec![AttackEntry {
        id: AttackEntryId::new(),
        name: "Bow".to_owned(),
        bonus: None,
        damage_text: "1d6".to_owned(),
        from_inventory: Some(bow.id),
    }];
    let (merged, plan) = versions.undecided();
    assert!(plan.questions.is_empty(), "{:?}", plan.questions);
    assert_eq!(merged.body.features, versions.ours.body.features);
    assert_eq!(merged.body.attacks[0].from_inventory, Some(bow.id));

    // Without its item the attack stands alone.
    versions.shared = None;
    let attack = Part::Attack(versions.file.body.attacks[0].id);
    let merged = versions.answered([attack]);
    assert_eq!(merged.body.attacks[0].from_inventory, None);
}

#[test]
fn a_link_that_led_nowhere_before_is_no_change() {
    let mut start = aria();
    start.body.features[0].resource_id = Some(ResourceId::new());
    let versions = Versions::of(start);
    assert_eq!(versions.undecided().0, versions.ours);
}

#[test]
fn a_new_tracker_is_full_and_what_is_spent_is_no_difference() {
    let mut versions = Versions::new();
    versions.ours.body.resources[0].current = 1;
    versions.file.body.resources[0].current = 0;
    let uses = tracker(ResourceKind::Feature, "Luck", 3, 1);
    versions.file.body.resources.push(uses.clone());

    let (merged, plan) = versions.undecided();

    let current: Vec<i32> = merged.body.resources.iter().map(|r| r.current).collect();
    assert_eq!(current, [1, 3]);
    assert_eq!(plan.taken, parts([Part::Resource(uses.id)]));
}

#[test]
fn skills_are_one_question_for_what_differs() {
    let mut versions = Versions::new();
    let ours = &mut versions.ours.body.proficiencies.skills;
    ours.insert(Skill::Arcana, SkillProficiency::Expertise);
    ours.insert(Skill::Nature, SkillProficiency::Proficient);
    let file = &mut versions.file.body.proficiencies.skills;
    file.insert(Skill::Arcana, SkillProficiency::Proficient);
    file.insert(Skill::History, SkillProficiency::Proficient);

    let (_, plan) = versions.undecided();
    assert_eq!(plan.questions, parts([Part::Skills]));
    let merged = versions.answered([Part::Skills]);

    let skills = &merged.body.proficiencies.skills;
    assert_eq!(skills[&Skill::Arcana], SkillProficiency::Proficient);
    assert!(skills.contains_key(&Skill::History) && skills.contains_key(&Skill::Nature));
}

#[test]
fn only_characters_of_one_ruleset_are_merged() {
    let mut versions = Versions::new();
    let update = |file: &StatblockEntity| CharacterUpdate {
        character: file.clone(),
        shared: None,
        choices: MergeChoices::default(),
    };
    let refused = |versions: &Versions| {
        matches!(
            apply(
                &versions.ours,
                &update(&versions.file),
                now(),
                &EmptyReference
            ),
            Err(EngineError::Malformed { .. })
        )
    };
    assert!(!refused(&versions));
    versions.file.ruleset = RulesetId::parse("5e-2024").expect("the id parses");
    assert!(refused(&versions));
    versions.file = aria();
    versions
        .file
        .set_kind(EntityKind::Npc)
        .expect("both are statblocks");
    assert!(refused(&versions));
}

/// A campaign where `owner` has the character, `writer` may write it and
/// `reader` may read it.
fn table(character: &mut StatblockEntity) -> (Campaign, PlayerId, PlayerId, PlayerId) {
    let mut builder = CampaignBuilder::new("Vault");
    builder.dm("DM");
    let owner = builder.player("Owner");
    let writer = builder.player("Writer");
    let reader = builder.player("Reader");
    character.owner = owner;
    character.rev = 3;
    let grant = |player, level| AclEntry {
        player,
        level,
        field_mask: None,
    };
    character.acl = vec![
        grant(writer, AclLevel::Write),
        grant(reader, AclLevel::Read),
    ];
    (builder.build(), owner, writer, reader)
}

fn holding(campaign: Campaign, character: StatblockEntity) -> LoadedCampaign {
    LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign,
        entities: vec![AnyEntity::from(character)],
        feed: Vec::new(),
        chat: Vec::new(),
    })
}

#[test]
fn whoever_may_write_the_sheet_finds_and_updates_it() {
    let mut character = aria();
    let (campaign, owner, writer, reader) = table(&mut character);
    let id = character.id;
    let mut copy = character.clone();
    copy.id = EntityId::new();
    copy.origin = Some(id);
    let mut stranger = copy.clone();
    stranger.origin = None;
    let state = holding(campaign, character.clone());

    assert_eq!(update_target(&state, &character, owner), Some(id));
    assert_eq!(update_target(&state, &copy, writer), Some(id));
    assert_eq!(update_target(&state, &character, reader), None);
    assert_eq!(update_target(&state, &stranger, owner), None);

    let update = CharacterUpdate {
        character: copy,
        shared: Some(character),
        choices: MergeChoices::default(),
    };
    let preview = |viewer| update_plan(&state, &EmptyReference, id, &update, viewer);
    assert!(preview(owner).is_ok() && preview(writer).is_ok());
    assert!(matches!(
        preview(reader),
        Err(EngineError::Unauthorized { .. })
    ));
}

#[test]
fn only_a_tracker_the_file_does_not_have_follows_the_level() {
    let hit_dice = tracker(ResourceKind::HitDie { sides: 6 }, "Hit dice", 3, 1);
    let mut versions = Versions::new();
    versions.ours.body.resources.push(hit_dice.clone());
    level_to(&mut versions.file, 4, 22, 3);
    let dice = |versions: &Versions| {
        let (merged, _) = versions.undecided();
        let dice = merged.body.resources[1].clone();
        (dice.max, dice.current)
    };
    assert_eq!(dice(&versions), (Formula::Const(4), 2));

    versions.file.body.resources.push(hit_dice);
    assert_eq!(dice(&versions), (Formula::Const(3), 1));
}
