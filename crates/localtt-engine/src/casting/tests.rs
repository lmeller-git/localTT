use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        Ability,
        ArmorProperties,
        CasterProgression,
        ClassLevel,
        ClassLevelId,
        ContentRef,
        EntityId,
        EntityKind,
        FeatureCategory,
        FeatureEntry,
        FeatureEntryId,
        InlineItem,
        InventoryItem,
        ItemKind,
        ItemLook,
        ItemProperties,
        Namespace,
        PlayerId,
        RefOrText,
        ShieldProperties,
        SpellcastingBlock,
        SpellcastingBlockId,
        Status,
        StatusDuration,
        StatusId,
        WeaponProperties,
    },
};

use super::*;
use crate::content::{
    ContentFault,
    ContentKind,
    ContentSummary,
    ItemFacts,
    Provenance,
    SearchQuery,
    SpellGrowth,
    SpellRoll,
};

/// Knows the entries it is given.
struct Entries(Vec<ContentEntry>);

impl ReferenceSource for Entries {
    fn get(&self, id: &RefId) -> Result<Option<ContentEntry>, ContentFault> {
        Ok(self.0.iter().find(|entry| entry.id == *id).cloned())
    }

    fn search(&self, _: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    fn autocomplete(&self, _: &SearchQuery<'_>) -> Result<Vec<ContentSummary>, ContentFault> {
        Ok(Vec::new())
    }

    fn sources(&self) -> Vec<Provenance> {
        Vec::new()
    }
}

fn entry(id: &str, kind: ContentKind, data: ContentData) -> ContentEntry {
    ContentEntry {
        id: RefId::parse(id).expect("a literal reference"),
        kind,
        name: id.to_owned(),
        description: String::new(),
        data,
        provenance: Provenance {
            namespace: Namespace::parse("test").expect("a literal namespace"),
            source: String::new(),
            source_revision: String::new(),
            license: String::new(),
            attribution: String::new(),
            url: None,
        },
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    }
}

fn components(material: Option<SpellMaterial>) -> SpellComponents {
    SpellComponents {
        verbal: true,
        somatic: true,
        material,
    }
}

fn material(text: &str, price_gp: Option<u32>, consumed: bool) -> SpellMaterial {
    SpellMaterial {
        text: text.to_owned(),
        price_gp,
        consumed,
    }
}

fn spell_data(level: u8, components: Option<SpellComponents>) -> SpellData {
    SpellData {
        level,
        school: "Evocation".to_owned(),
        concentration: true,
        ritual: true,
        classes: Vec::new(),
        components,
        ..SpellData::default()
    }
}

/// A source with one spell, `test:spell/one`.
fn one_spell(level: u8, components: Option<SpellComponents>) -> Entries {
    let data = ContentData::Spell(spell_data(level, components));
    Entries(vec![entry("test:spell/one", ContentKind::Spell, data)])
}

/// A caster with the levels who knows `test:spell/one`.
fn caster(levels: &[(CasterProgression, i32)]) -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(14)).hp(20, 20);
    let mut caster = builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Ada", PlayerId::new())
        .expect("a valid character");
    caster.body.levels = levels
        .iter()
        .map(|(progression, level)| ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text(format!("{progression:?}")),
            level: *level,
            subclass: None,
            hit_die: Some(6),
            caster: Some(*progression),
        })
        .collect();
    caster.body.spellcasting = vec![SpellcastingBlock {
        id: SpellcastingBlockId::new(),
        source: RefOrText::Text("Wizard".to_owned()),
        ability: Ability::Intelligence,
        spells: vec![SpellEntry {
            id: SpellEntryId::new(),
            name: "One".to_owned(),
            reference: Some(RefId::parse("test:spell/one").expect("a literal reference")),
            level: Some(2),
            prepared: true,
        }],
    }];
    caster
}

fn item(name: &str, description: &str) -> InventoryEntry {
    InventoryEntry {
        id: InventoryEntryId::new(),
        item: InventoryItem::Inline(InlineItem {
            name: name.to_owned(),
            description: description.to_owned(),
            kind: ItemKind::Other,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: Vec::new(),
            resource: None,
            ext: BTreeMap::new(),
        }),
        qty: 1,
        state: ItemState::Carried,
        attuned: false,
        notes: String::new(),
        unidentified: None,
        shot: 0,
    }
}

fn status(kind: StatusKind, name: &str, duration: StatusDuration) -> Status {
    Status {
        id: StatusId::new(),
        kind,
        name: name.to_owned(),
        reference: None,
        text: None,
        started_at: CampaignTime::from_seconds(0),
        duration,
        source: None,
        modifiers: Vec::new(),
    }
}

fn plan_of(caster: &StatblockEntity, reference: &Entries) -> CastPlan {
    let spell = caster.body.spellcasting[0].spells[0].id;
    plan(caster, spell, reference, CampaignTime::from_seconds(100)).expect("the spell is there")
}

/// The id of the item that `at_hand` finds as a focus.
fn focus_in(items: Vec<InventoryEntry>) -> Option<InventoryEntryId> {
    let mut caster = caster(&[]);
    caster.body.inventory = items;
    let cheap = components(Some(material("A bit of fleece.", None, false)));
    plan_of(&caster, &one_spell(1, Some(cheap))).focus
}

/// The name of the item that is suggested for a material with a price.
fn suggested(text: &str, names: &[&str]) -> Option<String> {
    let mut caster = caster(&[]);
    caster.body.inventory = names.iter().map(|name| item(name, "")).collect();
    let dear = components(Some(material(text, Some(100), false)));
    let found = plan_of(&caster, &one_spell(1, Some(dear))).material;
    let inventory = caster.body.inventory.iter();
    let mut inventory = inventory.filter(|item| Some(item.id) == found);
    inventory.next().map(|item| item.known_name().to_owned())
}

#[test]
fn slots_start_at_the_level_of_the_spell_and_count_what_is_left() {
    let mut caster = caster(&[(CasterProgression::Full, 5)]);
    let stored = CastSlot::tracker(ResourceKind::SpellSlot { level: 2 }, ResourceId::new(), 3);
    let stored = Resource {
        current: 1,
        ..stored
    };
    let id = stored.id;
    caster.body.resources = vec![stored];

    let plan = plan_of(&caster, &one_spell(2, None));

    let third = ResourceKind::SpellSlot { level: 3 };
    assert_eq!(
        plan.slots,
        [
            SlotChoice {
                slot: CastSlot::Tracked(id),
                pact: false,
                level: Some(2),
                left: 1,
            },
            SlotChoice {
                slot: CastSlot::Granted(third),
                pact: false,
                level: Some(3),
                left: 2,
            },
        ]
    );
    assert_eq!((plan.level, plan.ritual), (Some(2), true));
}

#[test]
fn a_pact_slot_comes_before_a_regular_one_of_its_level() {
    let levels = [(CasterProgression::Full, 3), (CasterProgression::Pact, 3)];
    let mut caster = caster(&levels);

    let first = plan_of(&caster, &one_spell(1, None));
    caster.body.resources = vec![CastSlot::tracker(
        ResourceKind::PactSlot,
        ResourceId::new(),
        2,
    )];
    let tracked = plan_of(&caster, &one_spell(1, None));

    for plan in [first, tracked] {
        let slots: Vec<_> = plan.slots.iter().map(|it| (it.level, it.pact)).collect();
        assert_eq!(
            slots,
            [(Some(1), false), (Some(2), true), (Some(2), false)],
            "{plan:?}"
        );
    }
}

#[test]
fn a_cantrip_takes_no_slot() {
    let caster = caster(&[(CasterProgression::Full, 5)]);

    assert!(plan_of(&caster, &one_spell(0, None)).slots.is_empty());
}

#[test]
fn an_unknown_spell_uses_the_level_on_the_sheet() {
    let caster = caster(&[(CasterProgression::Full, 5)]);

    let plan = plan_of(&caster, &Entries(Vec::new()));

    assert_eq!((plan.level, plan.components), (Some(2), None));
    assert!(!plan.ritual && !plan.concentration);
    assert_eq!(plan.slots.len(), 2);
}

#[test]
fn a_spell_that_is_not_on_the_sheet_is_not_found() {
    let caster = caster(&[]);
    let other = SpellEntryId::new();
    let now = CampaignTime::from_seconds(0);

    let refused = plan(&caster, other, &one_spell(1, None), now);

    let spell = Some(ElementRef::Spell(other));
    assert!(matches!(refused, Err(EngineError::NotFound { element, .. }) if element == spell));
}

#[test]
fn a_pouch_or_focus_stands_in_for_a_cheap_material() {
    for (name, text) in [
        ("Component Pouch", ""),
        ("Crystal", "Can be used as an Arcane Focus."),
    ] {
        let focus = item(name, text);
        let id = focus.id;
        assert_eq!(focus_in(vec![item("Rope", ""), focus]), Some(id), "{name}");
    }
    assert_eq!(focus_in(vec![item("Rope", "")]), None);
    let lute = item("Lute", "a musical instrument as a spellcasting focus");
    assert_eq!(focus_in(vec![lute]), None, "a wizard has no use for it");
    let pouch = item("Pouch", "For spell components, see the component pouch.");
    assert_eq!(focus_in(vec![pouch]), None);
}

#[test]
fn only_what_is_at_hand_counts() {
    let mut stowed = item("Component Pouch", "");
    stowed.state = ItemState::Stowed;
    let mut gone = item("Component Pouch", "");
    gone.qty = 0;
    let mut unknown = item("Component Pouch", "");
    unknown.unidentified = Some(ItemLook {
        name: "Old bag".to_owned(),
        text: String::new(),
    });

    assert_eq!(focus_in(vec![stowed, gone, unknown]), None);
}

#[test]
fn a_linked_item_is_a_focus_when_the_reference_says_so() {
    let mut caster = caster(&[]);
    let mut orb = item("", "");
    let link = RefId::parse("test:item/orb").expect("a literal reference");
    orb.item = InventoryItem::Ref(ContentRef {
        id: link,
        name: "Orb".to_owned(),
    });
    let InventoryItem::Inline(known) = item("Orb", "Can be used as an arcane focus.").item else {
        panic!("the helper makes inline items");
    };
    caster.body.inventory = vec![orb];
    let cheap = components(Some(material("A bit of fleece.", None, false)));
    let mut source = one_spell(1, Some(cheap));
    let known = ContentData::Item(known);
    source
        .0
        .push(entry("test:item/orb", ContentKind::Item, known));

    let plan = plan_of(&caster, &source);

    assert_eq!(plan.focus, Some(caster.body.inventory[0].id));
}

#[test]
fn a_dear_material_is_looked_up_by_its_name() {
    let diamonds = "Diamonds worth 300 gp, which the spell consumes.";
    for (text, names, expected) in [
        (
            diamonds,
            &["Rope", "Diamond (300 gp)"][..],
            Some("Diamond (300 gp)"),
        ),
        (
            diamonds,
            &["Ring of the Diamond Kings of Old", "Component Pouch"],
            None,
        ),
        (
            "A pearl worth at least 100 gp and an owl feather.",
            &["Feather", "Owl feather"],
            Some("Owl feather"),
        ),
        ("Ruby dust worth 50 gp", &[], None),
    ] {
        assert_eq!(suggested(text, names).as_deref(), expected, "{text}");
    }
}

#[test]
fn a_focus_does_not_replace_a_dear_material() {
    let mut caster = caster(&[]);
    caster.body.inventory = vec![item("Component Pouch", "")];
    let used_up = components(Some(material("Holy water.", None, true)));

    let plan = plan_of(&caster, &one_spell(1, Some(used_up)));

    assert_eq!((plan.focus, plan.material), (None, None));
}

#[test]
fn conditions_are_in_the_way_until_they_expire() {
    let always = StatusDuration::Indefinite;
    let over = StatusDuration::Timed {
        expires_at: CampaignTime::from_seconds(50),
    };
    let mut caster = caster(&[]);
    caster.body.statuses = vec![
        status(StatusKind::Condition, "Stunned", always.clone()),
        status(StatusKind::Condition, "Paralyzed", over),
        status(StatusKind::Condition, "Prone", always.clone()),
        status(StatusKind::Effect, "silence", always),
    ];
    let mut silent = components(None);
    silent.verbal = false;

    let spoken = plan_of(&caster, &one_spell(1, Some(components(None))));
    let silent = plan_of(&caster, &one_spell(1, Some(silent)));
    let unknown = plan_of(&caster, &one_spell(1, None));

    assert_eq!(spoken.hindered_by, ["Stunned", "silence"]);
    assert_eq!(silent.hindered_by, ["Stunned"]);
    assert_eq!(unknown.hindered_by, ["Stunned"]);
}

#[test]
fn the_plan_names_the_concentration_that_ends() {
    let mut caster = caster(&[]);
    let bless = status(
        StatusKind::Concentration,
        "Bless",
        StatusDuration::Indefinite,
    );
    caster.body.statuses = vec![bless];

    let concentrating = plan_of(&caster, &one_spell(1, None));
    let unknown = plan_of(&caster, &Entries(Vec::new()));

    assert!(concentrating.concentration);
    assert_eq!(concentrating.ends, ["Bless"]);
    assert!(unknown.ends.is_empty());
}

fn worn(name: &str, properties: ItemProperties) -> InventoryEntry {
    let mut entry = item(name, "");
    entry.state = ItemState::Equipped;
    if let InventoryItem::Inline(inline) = &mut entry.item {
        inline.properties = Some(properties);
    }
    entry
}

/// A shield and a mace, both equipped.
fn shield_and_mace() -> Vec<InventoryEntry> {
    let mace = WeaponProperties {
        category: None,
        damage: None,
        damage_type: None,
        range_ft: None,
        versatile_damage: None,
        tags: Vec::new(),
        bonus: 0,
    };
    vec![
        worn(
            "Shield",
            ItemProperties::Shield(ShieldProperties { ac_bonus: 2 }),
        ),
        worn("Mace", ItemProperties::Weapon(mace)),
    ]
}

#[test]
fn armor_without_proficiency_is_in_the_way() {
    let mut caster = caster(&[]);
    let mail = ArmorProperties {
        base_ac: 16,
        max_dex_bonus: Some(0),
        stealth_disadvantage: true,
        strength_requirement: None,
    };
    caster.body.inventory = vec![worn("Chain mail", ItemProperties::Armor(mail))];
    let spell = one_spell(1, None);

    let unwritten = plan_of(&caster, &spell).hindered_by;
    caster.body.proficiencies.armor = "light armor".to_owned();
    let untrained = plan_of(&caster, &spell).hindered_by;
    caster.body.proficiencies.armor = "all armor".to_owned();
    let trained = plan_of(&caster, &spell).hindered_by;

    assert_eq!(untrained, ["no proficiency with Chain mail"]);
    assert!(unwritten.is_empty() && trained.is_empty());
}

#[test]
fn full_hands_are_in_the_way_of_gestures_and_materials() {
    let full = ["both hands full with Shield, Mace"];
    let spoken = SpellComponents {
        verbal: true,
        somatic: false,
        material: None,
    };
    let hindered = |components: SpellComponents, war_caster: bool| {
        let mut caster = caster(&[]);
        caster.body.inventory = shield_and_mace();
        caster.body.inventory.push(item("Component pouch", ""));
        if war_caster {
            caster.body.features.push(FeatureEntry {
                id: FeatureEntryId::new(),
                name: "War Caster".to_owned(),
                category: FeatureCategory::Feat,
                reference: None,
                text: None,
                modifiers: Vec::new(),
                resource_id: None,
                ext: BTreeMap::new(),
            });
        }
        plan_of(&caster, &one_spell(1, Some(components))).hindered_by
    };
    let fleece = || Some(material("A bit of fleece.", None, false));

    assert!(hindered(spoken, false).is_empty());
    assert_eq!(hindered(components(None), false), full);
    assert!(hindered(components(None), true).is_empty());
    assert_eq!(hindered(components(fleece()), false), full);
    assert_eq!(
        hindered(components(fleece()), true),
        full,
        "the pouch still takes a hand"
    );
}

#[test]
fn the_hand_with_the_focus_makes_the_gestures_of_a_spell_with_a_material() {
    let mut caster = caster(&[]);
    caster.body.spellcasting[0].source = RefOrText::Text("Cleric".to_owned());
    caster.body.inventory = shield_and_mace();
    caster.body.inventory.push(item("Emblem", ""));
    let cheap = components(Some(material("A bit of fleece.", None, false)));
    let dear = components(Some(material("A diamond.", Some(300), false)));

    let with = |components| plan_of(&caster, &one_spell(1, Some(components))).hindered_by;

    assert!(with(cheap).is_empty());
    assert_eq!(with(components(None)).len(), 1, "no material, no focus");
    assert_eq!(with(dear).len(), 1, "no focus replaces a diamond");
}

/// A source with one spell that has an attack, a save, dice with the modifier
/// and one more of them for each step.
fn rolling_spell(level: u8) -> Entries {
    let dice = |count| DiceExpr::Roll {
        count,
        sides: 6,
        keep: None,
    };
    let data = SpellData {
        range: Some("Touch".to_owned()),
        higher_levels: Some("More.".to_owned()),
        effect: Some(SpellEffect {
            attack: Some(SpellAttack::Melee),
            saves: vec![Ability::Wisdom],
            half_on_save: true,
            rolls: vec![SpellRoll {
                kind: SpellRollKind::Damage,
                types: vec![DamageType::Cold],
                dice: dice(2),
                add_ability: true,
                count: 1,
                growth: Some(SpellGrowth {
                    dice: Some(dice(1)),
                    count: 0,
                    every: 1,
                }),
            }],
        }),
        ..spell_data(level, None)
    };
    let data = ContentData::Spell(data);
    Entries(vec![entry("test:spell/one", ContentKind::Spell, data)])
}

/// The levels of an effect and how many dice each rolls.
fn dice_by_level(effect: &CastEffect) -> Vec<(u8, i32)> {
    let count = |rolls: &LeveledRolls| match &rolls.rolls[0].dice {
        DiceExpr::Add { lhs, .. } => match **lhs {
            DiceExpr::Roll { count, .. } => (rolls.level, count),
            _ => panic!("expected dice in {rolls:?}"),
        },
        other => panic!("expected the modifier to be added, got {other:?}"),
    };
    effect.rolls.iter().map(count).collect()
}

#[test]
fn the_effect_has_the_numbers_of_the_caster_at_every_level_it_can_pay() {
    let caster = caster(&[(CasterProgression::Full, 5)]);

    let plan = plan_of(&caster, &rolling_spell(1));

    let effect = plan.effect.expect("the source knows it");
    assert_eq!(effect.attack, Some((SpellAttack::Melee, 5)));
    let save = effect.save.clone().expect("there is a save");
    assert_eq!(
        (save.abilities, save.dc, save.half),
        (vec![Ability::Wisdom], 13, true)
    );
    assert_eq!(dice_by_level(&effect), [(1, 2), (2, 3), (3, 4)]);
    assert_eq!(plan.range.as_deref(), Some("Touch"));
    assert_eq!(plan.higher_levels.as_deref(), Some("More."));
}

#[test]
fn a_spell_without_a_slot_still_rolls_and_a_cantrip_grows_with_the_character() {
    let novice = caster(&[]);
    let expert = caster(&[(CasterProgression::Full, 6), (CasterProgression::Pact, 5)]);
    let dice = |caster, level| {
        let effect = plan_of(caster, &rolling_spell(level)).effect;
        dice_by_level(&effect.expect("the source knows it"))
    };

    assert_eq!(dice(&novice, 1), [(1, 2)]);
    assert_eq!(dice(&novice, 0), [(0, 2)]);
    assert_eq!(dice(&expert, 0), [(0, 4)]);
}

#[test]
fn a_second_class_casts_with_its_own_ability() {
    let mut caster = caster(&[(CasterProgression::Full, 1)]);
    caster.body.abilities.charisma = 20;
    let spell = caster.body.spellcasting[0].spells.remove(0);
    let id = spell.id;
    caster.body.spellcasting.push(SpellcastingBlock {
        id: SpellcastingBlockId::new(),
        source: RefOrText::Text("Sorcerer".to_owned()),
        ability: Ability::Charisma,
        spells: vec![spell],
    });

    let plan = plan(
        &caster,
        id,
        &rolling_spell(1),
        CampaignTime::from_seconds(0),
    );

    let effect = plan.expect("the spell is there").effect;
    let effect = effect.expect("the source knows it");
    assert_eq!(effect.attack, Some((SpellAttack::Melee, 7)));
    assert_eq!(effect.save.map(|save| save.dc), Some(15));
}
