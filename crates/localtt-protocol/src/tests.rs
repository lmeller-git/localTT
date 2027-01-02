//! Golden JSON and mapping tests for the transport DTOs.

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::{
    builders::{CampaignBuilder, StatblockBuilder},
    types::{
        Abilities,
        Ability,
        AclEntry,
        AclLevel,
        AmountKind,
        AnyEntity,
        AttackQuality,
        Audience,
        CampaignId,
        CampaignTime,
        CasterProgression,
        ChallengeRating,
        ChatMessageId,
        Coins,
        ContentRef,
        D20Result,
        DamageType,
        DeathSaves,
        Defence,
        DefenceKind,
        Defences,
        DiceExpr,
        Effect,
        EffectAmount,
        EffectCheck,
        EffectStep,
        EntityId,
        EntityKind,
        FeatureCategory,
        FeatureEntryId,
        FeedEntryId,
        FeedPayload,
        FileId,
        Formula,
        GroupId,
        Id,
        InlineItem,
        InventoryEntryId,
        InventoryItem,
        ItemKind,
        ItemLook,
        ItemState,
        KnownStat,
        Namespace,
        OverrideValue,
        PlayerId,
        Recharge,
        Recipients,
        RefId,
        RefOrText,
        ResourceId,
        ResourceKind,
        RestKind,
        Role,
        RolledAmount,
        RulesetId,
        SchemaVersion,
        Skill,
        SpellEntryId,
        SpellcastingBlockId,
        StatKey,
        StatblockEntity,
        StatusDuration,
        StatusId,
        StatusKind,
        Tally,
        TokenHash,
        TurnPart,
        TurnUse,
        UnixTime,
    },
};
use localtt_engine::{
    authz::{
        CampaignSettingsView,
        CampaignView,
        EntityView,
        FeedEntryView,
        GroupView,
        InitiativeEntryView,
        InitiativeView,
        RosterAdminEntry,
        RosterEntryView,
    },
    casting::{CastEffect, CastPlan, CastRoll, CastSave, CastSlot, LeveledRolls, SlotChoice},
    chat::{ChatMessageView, ChatPage},
    commands::{
        Command,
        Event,
        ItemMove,
        NewSpell,
        RollSpec,
        SpellPlacement,
        StatblockEdit,
        Voice,
    },
    content::{
        ChoiceOption,
        ClassChoice,
        ClassChoiceKind,
        ClassData,
        ClassFeature,
        ClassFeatureKind,
        ClassSpellcasting,
        ContentData,
        ContentEntry,
        ContentFault,
        ContentKind,
        ContentSummary,
        FeatureData,
        ItemFacts,
        MonsterAttack,
        MonsterData,
        Multiclass,
        Provenance,
        ScoreRequirement,
        SkillChoice,
        SpellAttack,
        SpellComponents,
        SpellData,
        SpellMaterial,
        SpellRollKind,
        SubclassData,
        SubclassSpells,
        Training,
    },
    effects::{
        AmountAsk,
        AmountRoll,
        CheckRoll,
        DamageDefence,
        EffectAnswer,
        EffectTargetView,
        EffectView,
        HpResult,
        RollView,
        Verdict,
    },
    error::{ElementRef, EngineError, Warning, WarningCode},
    ports::store::StoreFault,
    rules::{
        Ammunition,
        Contribution,
        ContributionOp,
        ContributionSource,
        DerivedAttack,
        DerivedDefence,
        DerivedResource,
        DerivedSheet,
        DerivedValue,
        PactSlots,
        RollHint,
        SlotMaxima,
        WeaponAttackKind,
        WeaponProficiency,
    },
    services::SheetView,
};
use serde_json::json;
use uuid::Uuid;

use super::*;

fn id<T>(value: u128) -> Id<T> {
    Id::from_uuid(Uuid::from_u128(value))
}

fn entity_id() -> EntityId {
    id(1)
}

fn player_id() -> PlayerId {
    id(2)
}

fn status_id() -> StatusId {
    id(3)
}

fn resource_id() -> ResourceId {
    id(4)
}

fn entry_id() -> InventoryEntryId {
    id(5)
}

fn spell_entry_id() -> SpellEntryId {
    id(6)
}

fn spellcasting_block_id() -> SpellcastingBlockId {
    id(9)
}

fn feature_entry_id() -> FeatureEntryId {
    id(7)
}

fn campaign_id() -> CampaignId {
    id(8)
}

fn recipient_id() -> EntityId {
    id(15)
}

fn inventory_item() -> InventoryItem {
    InventoryItem::Ref(ContentRef {
        id: RefId::parse("srd2014:item/potion").expect("a valid reference"),
        name: "Potion".to_owned(),
    })
}

fn status_spec() -> StatusSpecDto {
    StatusSpecDto {
        kind: StatusKind::Condition,
        name: "Prone".to_owned(),
        reference: None,
        text: None,
        duration: StatusDuration::Indefinite,
        source: None,
        modifiers: Vec::new(),
    }
}

fn sample_entity() -> AnyEntity {
    sample_character().into()
}

fn sample_character() -> StatblockEntity {
    let mut builder = StatblockBuilder::character();
    builder.abilities(Abilities::all(10)).hp(12, 12);
    builder
        .build_entity(EntityKind::Pc, entity_id(), "Aria", player_id())
        .expect("the test statblock has its required sections")
}

fn provenance() -> Provenance {
    Provenance {
        namespace: Namespace::parse("srd2014").expect("a valid namespace"),
        source: "SRD 5.1".to_owned(),
        source_revision: "2024-01-01".to_owned(),
        license: "CC-BY-4.0".to_owned(),
        attribution: "Example attribution".to_owned(),
        url: None,
    }
}

fn assert_command_json(dto: CommandDto, expected: serde_json::Value) {
    assert_eq!(
        serde_json::to_value(&dto).expect("the DTO serializes"),
        expected
    );
    let decoded: CommandDto =
        serde_json::from_value(expected).expect("the golden JSON deserializes");
    Command::try_from(decoded).expect("every known command converts");
}

#[test]
fn a_cast_plan_keeps_what_the_engine_says() {
    let slot = |slot, level| SlotChoice {
        slot,
        pact: false,
        level: Some(level),
        left: 2,
    };
    let plan = CastPlan {
        rev: 7,
        level: Some(3),
        ritual: false,
        concentration: true,
        ends: vec!["Bless".to_owned()],
        slots: vec![
            slot(CastSlot::Tracked(resource_id()), 3),
            slot(CastSlot::Granted(ResourceKind::PactSlot), 4),
        ],
        components: Some(SpellComponents {
            verbal: true,
            somatic: false,
            material: Some(SpellMaterial {
                text: "A diamond".to_owned(),
                price_gp: Some(300),
                consumed: true,
            }),
        }),
        focus: None,
        material: Some(entry_id()),
        hindered_by: Vec::new(),
        casting_time: Some("1 action".to_owned()),
        range: Some("Touch".to_owned()),
        duration: Some("Instantaneous".to_owned()),
        higher_levels: Some("More damage.".to_owned()),
        effect: Some(CastEffect {
            attack: Some((SpellAttack::Ranged, 7)),
            save: Some(CastSave {
                abilities: vec![Ability::Dexterity],
                dc: 15,
                half: true,
            }),
            rolls: vec![LeveledRolls {
                level: 3,
                rolls: vec![CastRoll {
                    kind: SpellRollKind::Damage,
                    types: vec![DamageType::Fire],
                    dice: DiceExpr::Const { value: 20 },
                    count: 1,
                }],
            }],
        }),
    };

    let dto = CastPlanDto::from(plan);
    let json = serde_json::to_value(&dto).expect("the DTO serializes");

    assert_eq!(
        json,
        json!({
            "rev": 7,
            "level": 3,
            "ritual": false,
            "concentration": true,
            "ends": ["Bless"],
            "slots": [
                {"slot": resource_id(), "pact": false, "level": 3, "left": 2},
                {"slot": {"type": "pact_slot"}, "pact": false, "level": 4, "left": 2},
            ],
            "components": {
                "verbal": true,
                "somatic": false,
                "material": {"text": "A diamond", "price_gp": 300, "consumed": true},
            },
            "material": entry_id(),
            "hindered_by": [],
            "casting_time": "1 action",
            "range": "Touch",
            "duration": "Instantaneous",
            "higher_levels": "More damage.",
            "effect": {
                "attack": {"ranged": true, "bonus": 7},
                "save": {"abilities": ["dex"], "dc": 15, "half": true},
                "rolls": [{
                    "level": 3,
                    "rolls": [{
                        "kind": "damage",
                        "types": ["fire"],
                        "dice": {"type": "const", "value": 20},
                        "count": 1,
                    }],
                }],
            },
        })
    );
    let decoded: CastPlanDto = serde_json::from_value(json).expect("the DTO deserializes");
    assert_eq!(decoded, dto);
    let material = dto.components.and_then(|it| it.material);
    assert!(material.is_some_and(|material| material.needs_item()));
}

#[test]
fn every_kind_of_spell_roll_keeps_its_name() {
    for (kind, name) in [
        (SpellRollKind::Damage, "damage"),
        (SpellRollKind::Healing, "healing"),
        (SpellRollKind::TempHp, "temp_hp"),
        (SpellRollKind::Affected, "affected"),
    ] {
        let json = serde_json::to_value(SpellRollKindDto::from(kind)).expect("it serializes");
        assert_eq!(json, name);
    }
}

#[test]
fn command_golden_json_covers_every_variant() {
    let entity = entity_id();
    let item = inventory_item();

    assert_command_json(
        CommandDto::AdvanceClock { by_seconds: 60 },
        json!({"type": "advance_clock", "by_seconds": 60}),
    );
    assert_command_json(
        CommandDto::SetClock {
            to: CampaignTime::from_seconds(120),
        },
        json!({"type": "set_clock", "to": 120}),
    );
    assert_command_json(
        CommandDto::SetInitiative {
            entity,
            value: 18,
            hidden: None,
        },
        json!({"type": "set_initiative", "entity": entity, "value": 18}),
    );
    assert_command_json(
        CommandDto::RemoveInitiative { entity },
        json!({"type": "remove_initiative", "entity": entity}),
    );
    assert_command_json(
        CommandDto::ClearInitiative,
        json!({"type": "clear_initiative"}),
    );
    assert_command_json(
        CommandDto::AdvanceInitiative,
        json!({"type": "advance_initiative"}),
    );
    assert_command_json(
        CommandDto::EndTurn { entity },
        json!({"type": "end_turn", "entity": entity}),
    );
    assert_command_json(
        CommandDto::SetTurnUse {
            entity,
            part: TurnPart::BonusAction,
            tally: Tally { used: 1, of: 2 },
        },
        json!({
            "type": "set_turn_use", "entity": entity, "part": "bonus_action",
            "tally": {"used": 1, "of": 2}
        }),
    );
    assert_command_json(
        CommandDto::SetInitiativeTurn { entity },
        json!({"type": "set_initiative_turn", "entity": entity}),
    );

    let entity_document = sample_entity();
    let entity_json = serde_json::to_value(&entity_document).expect("the entity serializes");
    assert_command_json(
        CommandDto::CreateEntity {
            entity: Box::new(entity_document),
        },
        json!({"type": "create_entity", "entity": entity_json}),
    );
    let character = sample_character();
    let character_json = serde_json::to_value(&character).expect("the character serializes");
    assert_command_json(
        CommandDto::ImportCharacter {
            character: Box::new(character),
        },
        json!({"type": "import_character", "character": character_json}),
    );

    assert_command_json(
        CommandDto::AddInventoryItem {
            entity,
            item: Box::new(item),
            qty: 2,
            state: ItemState::Equipped,
            attuned: true,
            notes: "belt".to_owned(),
            expected_rev: Some(3),
            unidentified: None,
        },
        json!({
            "type": "add_inventory_item",
            "entity": entity,
            "item": {"type": "ref", "id": "srd2014:item/potion", "name": "Potion"},
            "qty": 2,
            "state": "equipped",
            "attuned": true,
            "notes": "belt",
            "expected_rev": 3
        }),
    );
    assert_command_json(
        CommandDto::IdentifyItem {
            entity,
            entry: entry_id(),
            expected_rev: None,
        },
        json!({"type": "identify_item", "entity": entity, "entry": entry_id()}),
    );
    assert_command_json(
        CommandDto::EditInventoryItem {
            entity,
            entry: entry_id(),
            qty: Some(1),
            state: Some(ItemState::Stowed),
            attuned: Some(false),
            notes: Some("packed".to_owned()),
            expected_rev: Some(4),
        },
        json!({
            "type": "edit_inventory_item",
            "entity": entity,
            "entry": entry_id(),
            "qty": 1,
            "state": "stowed",
            "attuned": false,
            "notes": "packed",
            "expected_rev": 4
        }),
    );
    assert_command_json(
        CommandDto::UseItem {
            entity,
            entry: entry_id(),
            expected_rev: Some(4),
        },
        json!({"type": "use_item", "entity": entity, "entry": entry_id(), "expected_rev": 4}),
    );
    assert_command_json(
        CommandDto::CollectAmmunition {
            entity,
            entry: entry_id(),
            expected_rev: None,
        },
        json!({"type": "collect_ammunition", "entity": entity, "entry": entry_id()}),
    );
    assert_command_json(
        CommandDto::RemoveInventoryItem {
            entity,
            entry: entry_id(),
            expected_rev: None,
        },
        json!({"type": "remove_inventory_item", "entity": entity, "entry": entry_id()}),
    );
    assert_command_json(
        CommandDto::GiveHandout {
            handout: entity,
            recipient: recipient_id(),
            qty: Some(2),
            expected_rev: Some(5),
        },
        json!({
            "type": "give_handout",
            "handout": entity,
            "recipient": recipient_id(),
            "qty": 2,
            "expected_rev": 5
        }),
    );
    assert_command_json(
        CommandDto::TransferItems {
            source: entity,
            moves: vec![
                ItemMoveDto {
                    entry: entry_id(),
                    qty: 2,
                },
                ItemMoveDto {
                    entry: entry_id(),
                    qty: 1,
                },
            ],
            recipient: player_id(),
            destination: None,
            expected_source_rev: Some(4),
            expected_destination_rev: None,
        },
        json!({
            "type": "transfer_items",
            "source": entity,
            "moves": [
                {"entry": entry_id(), "qty": 2},
                {"entry": entry_id(), "qty": 1}
            ],
            "recipient": player_id(),
            "expected_source_rev": 4
        }),
    );
    assert_command_json(
        CommandDto::TransferItems {
            source: entity,
            moves: vec![ItemMoveDto {
                entry: entry_id(),
                qty: 1,
            }],
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: None,
            expected_destination_rev: Some(9),
        },
        json!({
            "type": "transfer_items",
            "source": entity,
            "moves": [{"entry": entry_id(), "qty": 1}],
            "recipient": player_id(),
            "destination": recipient_id(),
            "expected_destination_rev": 9
        }),
    );
    assert_command_json(
        CommandDto::TransferCoins {
            source: entity,
            amount: Coins {
                cp: 1,
                sp: 2,
                ep: 3,
                gp: 4,
                pp: 5,
            },
            recipient: player_id(),
            destination: None,
            expected_source_rev: Some(4),
            expected_destination_rev: None,
        },
        json!({
            "type": "transfer_coins",
            "source": entity,
            "amount": {"cp": 1, "sp": 2, "ep": 3, "gp": 4, "pp": 5},
            "recipient": player_id(),
            "expected_source_rev": 4
        }),
    );
    assert_command_json(
        CommandDto::TransferCoins {
            source: entity,
            amount: Coins {
                cp: 0,
                sp: 0,
                ep: 0,
                gp: 1,
                pp: 0,
            },
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: None,
            expected_destination_rev: Some(9),
        },
        json!({
            "type": "transfer_coins",
            "source": entity,
            "amount": {"cp": 0, "sp": 0, "ep": 0, "gp": 1, "pp": 0},
            "recipient": player_id(),
            "destination": recipient_id(),
            "expected_destination_rev": 9
        }),
    );
    assert_command_json(
        CommandDto::TransferEntity {
            entity,
            recipient: player_id(),
            expected_rev: None,
        },
        json!({
            "type": "transfer_entity",
            "entity": entity,
            "recipient": player_id()
        }),
    );
    assert_command_json(
        CommandDto::AddStatus {
            entity,
            status: status_spec(),
            expected_rev: None,
        },
        json!({
            "type": "add_status",
            "entity": entity,
            "status": {"kind": "condition", "name": "Prone", "duration": {"type": "indefinite"}}
        }),
    );
    assert_command_json(
        CommandDto::RemoveStatus {
            entity,
            status: status_id(),
            expected_rev: Some(6),
        },
        json!({
            "type": "remove_status",
            "entity": entity,
            "status": status_id(),
            "expected_rev": 6
        }),
    );
    assert_command_json(
        CommandDto::EditStatusDuration {
            entity,
            status: status_id(),
            duration: StatusDuration::Timed {
                expires_at: CampaignTime::from_seconds(600),
            },
            expected_rev: None,
        },
        json!({
            "type": "edit_status_duration",
            "entity": entity,
            "status": status_id(),
            "duration": {"type": "timed", "expires_at": 600}
        }),
    );
    assert_command_json(
        CommandDto::ApplyDamage {
            entity,
            amount: 7,
            expected_rev: Some(7),
        },
        json!({"type": "apply_damage", "entity": entity, "amount": 7, "expected_rev": 7}),
    );
    assert_command_json(
        CommandDto::Heal {
            entity,
            amount: 4,
            expected_rev: None,
        },
        json!({"type": "heal", "entity": entity, "amount": 4}),
    );
    assert_command_json(
        CommandDto::SetTempHp {
            entity,
            amount: 3,
            expected_rev: None,
        },
        json!({"type": "set_temp_hp", "entity": entity, "amount": 3}),
    );
    assert_command_json(
        CommandDto::EditStatblock {
            entity,
            edit: Box::new(StatblockEditDto {
                hp_max: Some(12),
                ..StatblockEditDto::default()
            }),
            expected_rev: None,
        },
        json!({
            "type": "edit_statblock",
            "entity": entity,
            "edit": {"hp_max": 12}
        }),
    );
    assert_command_json(
        CommandDto::SetOverride {
            entity,
            stat: StatKey::Known(KnownStat::Ac),
            value: None,
            expected_rev: None,
        },
        json!({"type": "set_override", "entity": entity, "stat": "ac"}),
    );
    assert_command_json(
        CommandDto::RemoveFile {
            entity,
            file: FileId::from_uuid(entity.as_uuid()),
            expected_rev: None,
        },
        json!({"type": "remove_file", "entity": entity, "file": entity}),
    );
    assert_command_json(
        CommandDto::SetPortrait {
            entity,
            file: Some(FileId::from_uuid(entity.as_uuid())),
            expected_rev: None,
        },
        json!({"type": "set_portrait", "entity": entity, "file": entity}),
    );
    assert_command_json(
        CommandDto::SetAcl {
            entity,
            acl: vec![AclEntry {
                player: player_id(),
                level: AclLevel::Read,
                field_mask: None,
            }],
            expected_rev: Some(3),
        },
        json!({
            "type": "set_acl",
            "entity": entity,
            "acl": [{"player": player_id(), "level": "read"}],
            "expected_rev": 3
        }),
    );
    assert_command_json(
        CommandDto::DeleteEntity {
            entity,
            expected_rev: Some(3),
        },
        json!({"type": "delete_entity", "entity": entity, "expected_rev": 3}),
    );
    assert_command_json(
        CommandDto::SetDeathSaves {
            entity,
            value: DeathSaves {
                successes: 1,
                failures: 2,
            },
            expected_rev: None,
        },
        json!({
            "type": "set_death_saves",
            "entity": entity,
            "value": {"successes": 1, "failures": 2}
        }),
    );
    assert_command_json(
        CommandDto::SpendResource {
            entity,
            resource: resource_id(),
            amount: 1,
            expected_rev: None,
        },
        json!({
            "type": "spend_resource",
            "entity": entity,
            "resource": resource_id(),
            "amount": 1
        }),
    );
    assert_command_json(
        CommandDto::RestoreResource {
            entity,
            resource: resource_id(),
            amount: 2,
            expected_rev: None,
        },
        json!({
            "type": "restore_resource",
            "entity": entity,
            "resource": resource_id(),
            "amount": 2
        }),
    );
    assert_command_json(
        CommandDto::AddResource {
            entity,
            name: "Spell Slots (1st)".to_owned(),
            kind: ResourceKind::SpellSlot { level: 1 },
            max: Formula::Const(4),
            current: None,
            recharge: Recharge::Long,
            expected_rev: None,
        },
        json!({
            "type": "add_resource",
            "entity": entity,
            "name": "Spell Slots (1st)",
            "kind": {"type": "spell_slot", "level": 1},
            "max": 4,
            "recharge": "long"
        }),
    );
    assert_command_json(
        CommandDto::EditResource {
            entity,
            resource: resource_id(),
            name: Some("Spell Slots".to_owned()),
            max: Some(Formula::Const(2)),
            current: Some(1),
            recharge: Some(Recharge::Short),
            expected_rev: Some(9),
        },
        json!({
            "type": "edit_resource",
            "entity": entity,
            "resource": resource_id(),
            "name": "Spell Slots",
            "max": 2,
            "current": 1,
            "recharge": "short",
            "expected_rev": 9
        }),
    );
    assert_command_json(
        CommandDto::RemoveResource {
            entity,
            resource: resource_id(),
            expected_rev: None,
        },
        json!({
            "type": "remove_resource",
            "entity": entity,
            "resource": resource_id()
        }),
    );
    assert_command_json(
        CommandDto::ShortRest {
            entity,
            advance_seconds: Some(3600),
            expected_rev: None,
        },
        json!({"type": "short_rest", "entity": entity, "advance_seconds": 3600}),
    );
    assert_command_json(
        CommandDto::LongRest {
            entity,
            advance_seconds: None,
            expected_rev: None,
        },
        json!({"type": "long_rest", "entity": entity}),
    );
    assert_command_json(
        CommandDto::Rest {
            rest: RestKind::Long,
            entities: vec![entity],
            advance_seconds: 28_800,
            rations: true,
        },
        json!({"type": "rest", "rest": "long", "entities": [entity], "advance_seconds": 28800, "rations": true}),
    );
    let group = GroupId::new();
    assert_command_json(
        CommandDto::SplitParty {
            name: "Scouts".to_owned(),
            members: vec![entity],
        },
        json!({"type": "split_party", "name": "Scouts", "members": [entity]}),
    );
    assert_command_json(
        CommandDto::SwitchGroup { group },
        json!({"type": "switch_group", "group": group}),
    );
    assert_command_json(
        CommandDto::MeetGroup { group },
        json!({"type": "meet_group", "group": group}),
    );
    for (saves, json) in [
        (
            None,
            json!({"type": "travel", "entities": [entity], "hours": 10}),
        ),
        (
            Some(1),
            json!({"type": "travel", "entities": [entity], "hours": 10, "saves": 1}),
        ),
    ] {
        let entities = vec![entity];
        assert_command_json(
            CommandDto::Travel {
                entities,
                hours: 10,
                saves,
            },
            json,
        );
    }
    assert_command_json(
        CommandDto::Roll {
            entity: Some(entity),
            spec: RollSpecDto::Check {
                stat: StatKey::parse("save.wis").expect("a known stat"),
                target_dc: Some(15),
                bonus: None,
            },
            audience: Some(Audience::Public),
            ammunition: None,
        },
        json!({
            "type": "roll",
            "entity": entity,
            "spec": {"type": "check", "stat": "save.wis", "target_dc": 15},
            "audience": "public"
        }),
    );
    assert_command_json(
        CommandDto::CastSpell {
            entity,
            spell: spell_entry_id(),
            slot: Some(CastSlotDto::Tracked(resource_id())),
            upcast_slots: Some(1),
            material: Some(entry_id()),
            concentrate: true,
            spends: None,
            expected_rev: Some(8),
        },
        json!({
            "type": "cast_spell",
            "entity": entity,
            "spell": spell_entry_id(),
            "slot": resource_id(),
            "upcast_slots": 1,
            "material": entry_id(),
            "concentrate": true,
            "expected_rev": 8
        }),
    );
    assert_command_json(
        CommandDto::CastSpell {
            entity,
            spell: spell_entry_id(),
            slot: Some(CastSlotDto::Granted(ResourceKind::SpellSlot { level: 3 })),
            upcast_slots: None,
            material: None,
            concentrate: false,
            spends: None,
            expected_rev: None,
        },
        json!({
            "type": "cast_spell",
            "entity": entity,
            "spell": spell_entry_id(),
            "slot": {"type": "spell_slot", "level": 3},
            "concentrate": false
        }),
    );
    assert_command_json(
        CommandDto::AddSpell {
            entity,
            placement: SpellPlacementDto::Existing {
                block: spellcasting_block_id(),
            },
            spell: NewSpellDto {
                name: "Fireball".to_owned(),
                reference: Some(
                    RefId::parse("srd2014:spell/fireball").expect("a literal spell reference"),
                ),
                level: Some(3),
                prepared: true,
            },
            expected_rev: None,
        },
        json!({
            "type": "add_spell",
            "entity": entity,
            "placement": {"type": "existing", "block": spellcasting_block_id()},
            "spell": {
                "name": "Fireball",
                "reference": "srd2014:spell/fireball",
                "level": 3,
                "prepared": true
            }
        }),
    );
    assert_command_json(
        CommandDto::AddSpell {
            entity,
            placement: SpellPlacementDto::New {
                source: RefOrText::Text("Cleric".to_owned()),
                ability: Ability::Wisdom,
            },
            spell: NewSpellDto {
                name: "Bless".to_owned(),
                reference: None,
                level: None,
                prepared: false,
            },
            expected_rev: Some(4),
        },
        json!({
            "type": "add_spell",
            "entity": entity,
            "placement": {"type": "new", "source": "Cleric", "ability": "wis"},
            "spell": {"name": "Bless", "prepared": false},
            "expected_rev": 4
        }),
    );
    assert_command_json(
        CommandDto::EditSpell {
            entity,
            spell: spell_entry_id(),
            name: "Fireball".to_owned(),
            reference: None,
            level: Some(3),
            prepared: false,
            expected_rev: Some(5),
        },
        json!({
            "type": "edit_spell",
            "entity": entity,
            "spell": spell_entry_id(),
            "name": "Fireball",
            "level": 3,
            "prepared": false,
            "expected_rev": 5
        }),
    );
    assert_command_json(
        CommandDto::RemoveSpell {
            entity,
            spell: spell_entry_id(),
            expected_rev: None,
        },
        json!({
            "type": "remove_spell",
            "entity": entity,
            "spell": spell_entry_id()
        }),
    );
    assert_command_json(
        CommandDto::BeginConcentration {
            entity,
            status: status_spec(),
            expected_rev: None,
        },
        json!({
            "type": "begin_concentration",
            "entity": entity,
            "status": {"kind": "condition", "name": "Prone", "duration": {"type": "indefinite"}}
        }),
    );
    assert_command_json(
        CommandDto::EndConcentration {
            entity,
            expected_rev: None,
        },
        json!({"type": "end_concentration", "entity": entity}),
    );
    assert_command_json(
        CommandDto::SpendHitDie {
            entity,
            resource: resource_id(),
            expected_rev: None,
            roll: Some(5),
        },
        json!({
            "type": "spend_hit_die",
            "entity": entity,
            "resource": resource_id(),
            "roll": 5
        }),
    );
}

/// One save for 2d6 fire damage.
fn effect_step() -> EffectStep {
    EffectStep {
        check: EffectCheck::Save {
            ability: Ability::Dexterity,
            dc: 15,
            half: true,
        },
        amounts: vec![EffectAmount {
            kind: AmountKind::Damage,
            damage_type: Some(DamageType::Fire),
            dice: DiceExpr::Roll {
                count: 2,
                sides: 6,
                keep: None,
            },
        }],
        exhaustion: 0,
        everybody: false,
    }
}

#[test]
fn effect_commands_have_a_stable_shape_and_map_to_the_engine() {
    let (entity, effect, target) = (entity_id(), id(0xE0), id(0xE1));
    let check = |dto, json: serde_json::Value, command| {
        assert_command_json(dto, json.clone());
        let dto: CommandDto = serde_json::from_value(json).expect("the DTO parses");
        assert_eq!(Command::try_from(dto).expect("a known command"), command);
    };
    let step = json!({
        "check": {"type": "save", "ability": "dex", "dc": 15, "half": true},
        "amounts": [{
            "kind": "damage",
            "damage_type": "fire",
            "dice": {"type": "roll", "count": 2, "sides": 6},
        }],
    });
    let burst = Effect {
        name: "Burst".to_owned(),
        qualities: BTreeSet::from([AttackQuality::Magical]),
        steps: vec![effect_step()],
    };

    check(
        CommandDto::ProposeEffect {
            entity: Some(entity),
            effect: burst.clone(),
            targets: vec![entity],
            audience: Some(Audience::Public),
            spends: None,
        },
        json!({
            "type": "propose_effect",
            "entity": entity,
            "effect": {"name": "Burst", "qualities": ["magical"], "steps": [step]},
            "targets": [entity],
            "audience": "public",
        }),
        Command::ProposeEffect {
            entity: Some(entity),
            effect: burst,
            targets: vec![entity],
            audience: Some(Audience::Public),
            spends: None,
        },
    );
    check(
        CommandDto::JudgeEffect {
            effect,
            verdicts: vec![VerdictDto {
                target,
                landed: false,
            }],
        },
        json!({
            "type": "judge_effect",
            "effect": effect,
            "verdicts": [{"target": target, "landed": false}],
        }),
        Command::JudgeEffect {
            effect,
            verdicts: vec![Verdict {
                target,
                landed: false,
            }],
        },
    );
    check(
        CommandDto::AimEffect {
            effect,
            targets: vec![entity],
        },
        json!({"type": "aim_effect", "effect": effect, "targets": [entity]}),
        Command::AimEffect {
            effect,
            targets: vec![entity],
        },
    );
    check(
        CommandDto::ExtendEffect {
            effect,
            step: effect_step(),
        },
        json!({"type": "extend_effect", "effect": effect, "step": step}),
        Command::ExtendEffect {
            effect,
            step: effect_step(),
        },
    );
    check(
        CommandDto::SettleEffect {
            effect,
            results: vec![HpResultDto {
                entity,
                damage: 7,
                healing: 2,
                temp_hp: 1,
                exhaustion: 3,
            }],
            next: Vec::new(),
        },
        json!({
            "type": "settle_effect",
            "effect": effect,
            "results": [{"entity": entity, "damage": 7, "healing": 2, "temp_hp": 1, "exhaustion": 3}],
        }),
        Command::SettleEffect {
            effect,
            results: vec![HpResult {
                entity,
                damage: 7,
                healing: 2,
                temp_hp: 1,
                exhaustion: 3,
            }],
            next: Vec::new(),
        },
    );
    check(
        CommandDto::WithdrawEffect { effect },
        json!({"type": "withdraw_effect", "effect": effect}),
        Command::WithdrawEffect { effect },
    );
}

#[test]
fn every_way_to_answer_an_effect_has_a_stable_shape() {
    let (effect, target) = (id(0xE0), id(0xE1));
    let fire = RolledAmount {
        kind: AmountKind::Damage,
        damage_type: Some(DamageType::Fire),
        total: 9,
    };
    let result = D20Result {
        total: 17,
        natural: Some(12),
    };
    let modes = [
        (RollHintDto::Normal, "normal", RollHint::Normal),
        (RollHintDto::Advantage, "advantage", RollHint::Advantage),
        (
            RollHintDto::Disadvantage,
            "disadvantage",
            RollHint::Disadvantage,
        ),
    ];
    let mut cases = vec![
        (
            CheckRollDto::Person(result),
            json!({"by": "person", "total": 17, "natural": 12}),
            CheckRoll::Typed(result),
        ),
        (
            CheckRollDto::Engine {
                mode: None,
                extra: None,
            },
            json!({"by": "engine"}),
            CheckRoll::Engine {
                mode: None,
                extra: None,
            },
        ),
        (
            CheckRollDto::Engine {
                mode: None,
                extra: Some(DiceExpr::Const { value: 2 }),
            },
            json!({"by": "engine", "extra": {"type": "const", "value": 2}}),
            CheckRoll::Engine {
                mode: None,
                extra: Some(DiceExpr::Const { value: 2 }),
            },
        ),
    ];
    cases.extend(modes.map(|(dto, name, mode)| {
        (
            CheckRollDto::Engine {
                mode: Some(dto),
                extra: None,
            },
            json!({"by": "engine", "mode": name}),
            CheckRoll::Engine {
                mode: Some(mode),
                extra: None,
            },
        )
    }));
    let checks = cases.into_iter().map(|(dto, json, roll)| {
        (
            EffectAnswerDto::Check { target, roll: dto },
            json!({"type": "check", "target": target, "roll": json}),
            EffectAnswer::Check { target, roll },
        )
    });
    let extra = effect_step().amounts;
    let amounts = [
        (
            EffectAnswerDto::Amounts {
                target: Some(target),
                roll: AmountRollDto::Person {
                    amounts: vec![fire],
                },
            },
            json!({
                "type": "amounts",
                "target": target,
                "roll": {
                    "by": "person",
                    "amounts": [{"kind": "damage", "damage_type": "fire", "total": 9}],
                },
            }),
            EffectAnswer::Amounts {
                target: Some(target),
                roll: AmountRoll::Typed(vec![fire]),
            },
        ),
        (
            EffectAnswerDto::Amounts {
                target: None,
                roll: AmountRollDto::Engine {
                    extra: extra.clone(),
                },
            },
            json!({"type": "amounts", "roll": {"by": "engine", "extra": extra}}),
            EffectAnswer::Amounts {
                target: None,
                roll: AmountRoll::Engine { extra },
            },
        ),
    ];

    for (dto, json, answer) in checks.chain(amounts) {
        let dto = CommandDto::AnswerEffect {
            effect,
            answers: vec![dto],
        };
        let json = json!({"type": "answer_effect", "effect": effect, "answers": [json]});
        assert_command_json(dto.clone(), json);
        let command = Command::try_from(dto).expect("a known command");
        let answers = vec![answer];
        assert_eq!(command, Command::AnswerEffect { effect, answers });
    }
}

#[test]
fn an_effect_shows_what_the_viewer_may_know() {
    // Arrange
    let entity = entity_id();
    let target = |number, roll, result| EffectTargetView {
        id: id(number),
        entity,
        name: "Goblin".to_owned(),
        roll,
        suggested: result,
        landed: result,
        amounts: Vec::new(),
        defences: Vec::from_iter(result.map(|_| DamageDefence {
            damage_type: Some(DamageType::Fire),
            defences: BTreeSet::from([Defence::Resistant]),
            because: vec!["Damage resistances: fire".to_owned()],
        })),
        remarks: Vec::from_iter(result.map(|_| "Damage immunities: moonlight".to_owned())),
        result: result.map(|_| HpResult {
            entity,
            damage: 4,
            healing: 0,
            temp_hp: 0,
            exhaustion: 0,
        }),
    };
    let rolled = RollView::Rolled(D20Result {
        total: 9,
        natural: None,
    });
    let step = effect_step();
    let view = EffectView {
        id: id(0xE0),
        by: player_id(),
        entity: None,
        name: "Burst".to_owned(),
        qualities: BTreeSet::from([AttackQuality::Silvered]),
        step: step.clone(),
        further: Vec::new(),
        asks: vec![AmountAsk {
            target: None,
            dice: step.amounts.clone(),
        }],
        targets: vec![
            target(1, Some(RollView::Open), None),
            target(2, Some(RollView::Secret), None),
            target(3, Some(rolled), Some(true)),
        ],
    };

    // Act
    let dto = EffectViewDto::from(view);
    let written = serde_json::to_value(&dto).expect("it serializes");

    // Assert
    assert_eq!(
        written["targets"],
        json!([
            {"id": id::<()>(1), "entity": entity, "name": "Goblin", "roll": {"state": "open"}},
            {"id": id::<()>(2), "entity": entity, "name": "Goblin", "roll": {"state": "secret"}},
            {
                "id": id::<()>(3),
                "entity": entity,
                "name": "Goblin",
                "roll": {"state": "rolled", "total": 9},
                "suggested": true,
                "landed": true,
                "defences": [{
                    "damage_type": "fire",
                    "defences": ["resistant"],
                    "because": ["Damage resistances: fire"],
                }],
                "remarks": ["Damage immunities: moonlight"],
                "result": {"entity": entity, "damage": 4, "healing": 0, "temp_hp": 0, "exhaustion": 0},
            },
        ])
    );
    assert_eq!(written["asks"], json!([{"dice": step.amounts}]));
    assert_eq!(written["qualities"], json!(["silvered"]));
    assert_eq!(written.get("entity"), None);
    let read: EffectViewDto = serde_json::from_value(written).expect("it parses");
    assert_eq!(read, dto);
}

#[test]
fn the_roll_expression_variant_maps_its_dice_and_target() {
    let dto = CommandDto::Roll {
        entity: None,
        spec: RollSpecDto::Expression {
            expr: DiceExpr::Roll {
                count: 1,
                sides: 20,
                keep: None,
            },
            target: Some(StatKey::parse("attack").expect("a known stat")),
        },
        audience: None,
        ammunition: None,
    };

    let command = Command::try_from(dto).expect("a known command");
    let Command::Roll {
        entity,
        spec,
        audience,
        ammunition: None,
    } = command
    else {
        panic!("the DTO maps to a roll");
    };
    assert!(entity.is_none());
    assert!(audience.is_none());
    let RollSpec::Expression { expr, target } = spec else {
        panic!("the DTO maps to an expression roll");
    };
    assert_eq!(
        expr,
        DiceExpr::Roll {
            count: 1,
            sides: 20,
            keep: None
        }
    );
    assert_eq!(
        target,
        Some(StatKey::parse("attack").expect("a known stat"))
    );
}

#[test]
fn inventory_field_mapping_is_not_swapped() {
    let dto = CommandDto::EditInventoryItem {
        entity: entity_id(),
        entry: entry_id(),
        qty: Some(9),
        state: Some(ItemState::Carried),
        attuned: Some(true),
        notes: Some("notes".to_owned()),
        expected_rev: Some(11),
    };

    let command = Command::try_from(dto).expect("a known command");
    let Command::EditInventoryItem {
        entity,
        entry,
        qty,
        state,
        attuned,
        notes,
        expected_rev,
    } = command
    else {
        panic!("the DTO maps to an inventory edit");
    };
    assert_eq!(entity, entity_id());
    assert_eq!(entry, entry_id());
    assert_eq!(qty, Some(9));
    assert_eq!(state, Some(ItemState::Carried));
    assert_eq!(attuned, Some(true));
    assert_eq!(notes.as_deref(), Some("notes"));
    assert_eq!(expected_rev, Some(11));
}

#[test]
fn every_known_command_maps_to_its_engine_variant() {
    macro_rules! maps {
        ($dto:expr, $expected:expr) => {
            assert_eq!(Command::try_from($dto).expect("a known command"), $expected);
        };
    }

    let entity = entity_id();
    let duration = StatusDuration::Timed {
        expires_at: CampaignTime::from_seconds(600),
    };
    let entity_document = sample_entity();

    maps!(
        CommandDto::AdvanceClock { by_seconds: 60 },
        Command::AdvanceClock { by_seconds: 60 }
    );
    maps!(
        CommandDto::SetClock {
            to: CampaignTime::from_seconds(120)
        },
        Command::SetClock {
            to: CampaignTime::from_seconds(120)
        }
    );
    maps!(
        CommandDto::CreateEntity {
            entity: Box::new(entity_document.clone())
        },
        Command::CreateEntity {
            entity: Box::new(entity_document)
        }
    );
    let character = sample_character();
    maps!(
        CommandDto::ImportCharacter {
            character: Box::new(character.clone())
        },
        Command::ImportCharacter {
            character: Box::new(character)
        }
    );
    maps!(
        CommandDto::AddInventoryItem {
            entity,
            item: Box::new(inventory_item()),
            qty: 2,
            state: ItemState::Equipped,
            attuned: true,
            notes: "belt".to_owned(),
            expected_rev: Some(3),
            unidentified: Some(look()),
        },
        Command::AddInventoryItem {
            entity,
            item: Box::new(inventory_item()),
            qty: 2,
            state: ItemState::Equipped,
            attuned: true,
            notes: "belt".to_owned(),
            expected_rev: Some(3),
            unidentified: Some(look()),
        }
    );
    maps!(
        CommandDto::IdentifyItem {
            entity,
            entry: entry_id(),
            expected_rev: Some(2),
        },
        Command::IdentifyItem {
            entity,
            entry: entry_id(),
            expected_rev: Some(2),
        }
    );
    maps!(
        CommandDto::EditInventoryItem {
            entity,
            entry: entry_id(),
            qty: Some(1),
            state: Some(ItemState::Stowed),
            attuned: Some(false),
            notes: Some("packed".to_owned()),
            expected_rev: Some(4),
        },
        Command::EditInventoryItem {
            entity,
            entry: entry_id(),
            qty: Some(1),
            state: Some(ItemState::Stowed),
            attuned: Some(false),
            notes: Some("packed".to_owned()),
            expected_rev: Some(4),
        }
    );
    maps!(
        CommandDto::UseItem {
            entity,
            entry: entry_id(),
            expected_rev: Some(4),
        },
        Command::UseItem {
            entity,
            entry: entry_id(),
            expected_rev: Some(4),
        }
    );
    maps!(
        CommandDto::CollectAmmunition {
            entity,
            entry: entry_id(),
            expected_rev: Some(4),
        },
        Command::CollectAmmunition {
            entity,
            entry: entry_id(),
            expected_rev: Some(4),
        }
    );
    maps!(
        CommandDto::RemoveInventoryItem {
            entity,
            entry: entry_id(),
            expected_rev: None,
        },
        Command::RemoveInventoryItem {
            entity,
            entry: entry_id(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::GiveHandout {
            handout: entity,
            recipient: recipient_id(),
            qty: Some(2),
            expected_rev: Some(5),
        },
        Command::GiveHandout {
            handout: entity,
            recipient: recipient_id(),
            qty: Some(2),
            expected_rev: Some(5),
        }
    );
    maps!(
        CommandDto::TransferItems {
            source: entity,
            moves: vec![ItemMoveDto {
                entry: entry_id(),
                qty: 2,
            }],
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: Some(4),
            expected_destination_rev: Some(9),
        },
        Command::TransferItems {
            source: entity,
            moves: vec![ItemMove {
                entry: entry_id(),
                qty: 2,
            }],
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: Some(4),
            expected_destination_rev: Some(9),
        }
    );
    maps!(
        CommandDto::TransferCoins {
            source: entity,
            amount: Coins {
                cp: 1,
                sp: 2,
                ep: 3,
                gp: 4,
                pp: 5,
            },
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: Some(4),
            expected_destination_rev: Some(9),
        },
        Command::TransferCoins {
            source: entity,
            amount: Coins {
                cp: 1,
                sp: 2,
                ep: 3,
                gp: 4,
                pp: 5,
            },
            recipient: player_id(),
            destination: Some(recipient_id()),
            expected_source_rev: Some(4),
            expected_destination_rev: Some(9),
        }
    );
    maps!(
        CommandDto::TransferEntity {
            entity,
            recipient: player_id(),
            expected_rev: None,
        },
        Command::TransferEntity {
            entity,
            recipient: player_id(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::AddStatus {
            entity,
            status: status_spec(),
            expected_rev: None,
        },
        Command::AddStatus {
            entity,
            status: status_spec().into(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::RemoveStatus {
            entity,
            status: status_id(),
            expected_rev: Some(6),
        },
        Command::RemoveStatus {
            entity,
            status: status_id(),
            expected_rev: Some(6),
        }
    );
    maps!(
        CommandDto::EditStatusDuration {
            entity,
            status: status_id(),
            duration: duration.clone(),
            expected_rev: None,
        },
        Command::EditStatusDuration {
            entity,
            status: status_id(),
            duration,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::ApplyDamage {
            entity,
            amount: 7,
            expected_rev: Some(7),
        },
        Command::ApplyDamage {
            entity,
            amount: 7,
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::Heal {
            entity,
            amount: 4,
            expected_rev: None,
        },
        Command::Heal {
            entity,
            amount: 4,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::RenameEntity {
            entity,
            name: "Aria".to_owned(),
            expected_rev: Some(7),
        },
        Command::RenameEntity {
            entity,
            name: "Aria".to_owned(),
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::EditText {
            entity,
            text: "The door is trapped.".to_owned(),
            expected_rev: Some(7),
        },
        Command::EditText {
            entity,
            text: "The door is trapped.".to_owned(),
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::EditStatblock {
            entity,
            edit: Box::new(StatblockEditDto {
                hp_max: Some(12),
                exhaustion: Some(1),
                ..StatblockEditDto::default()
            }),
            expected_rev: None,
        },
        Command::EditStatblock {
            entity,
            edit: Box::new(StatblockEdit {
                hp_max: Some(12),
                exhaustion: Some(1),
                ..StatblockEdit::default()
            }),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::SetOverride {
            entity,
            stat: StatKey::Known(KnownStat::Ac),
            value: Some(OverrideValue::Int(17)),
            expected_rev: None,
        },
        Command::SetOverride {
            entity,
            stat: StatKey::Known(KnownStat::Ac),
            value: Some(OverrideValue::Int(17)),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::SetAcl {
            entity,
            acl: Vec::new(),
            expected_rev: Some(7),
        },
        Command::SetAcl {
            entity,
            acl: Vec::new(),
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::RemoveFile {
            entity,
            file: FileId::from_uuid(entity.as_uuid()),
            expected_rev: Some(7),
        },
        Command::RemoveFile {
            entity,
            file: FileId::from_uuid(entity.as_uuid()),
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::SetPortrait {
            entity,
            file: None,
            expected_rev: Some(7),
        },
        Command::SetPortrait {
            entity,
            file: None,
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::DeleteEntity {
            entity,
            expected_rev: Some(7),
        },
        Command::DeleteEntity {
            entity,
            expected_rev: Some(7),
        }
    );
    maps!(
        CommandDto::SetTempHp {
            entity,
            amount: 3,
            expected_rev: None,
        },
        Command::SetTempHp {
            entity,
            amount: 3,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::SetDeathSaves {
            entity,
            value: DeathSaves {
                successes: 1,
                failures: 2,
            },
            expected_rev: None,
        },
        Command::SetDeathSaves {
            entity,
            value: DeathSaves {
                successes: 1,
                failures: 2,
            },
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::SpendResource {
            entity,
            resource: resource_id(),
            amount: 1,
            expected_rev: None,
        },
        Command::SpendResource {
            entity,
            resource: resource_id(),
            amount: 1,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::RestoreResource {
            entity,
            resource: resource_id(),
            amount: 2,
            expected_rev: None,
        },
        Command::RestoreResource {
            entity,
            resource: resource_id(),
            amount: 2,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::AddResource {
            entity,
            name: "Spell Slots (1st)".to_owned(),
            kind: ResourceKind::SpellSlot { level: 1 },
            max: Formula::Const(4),
            current: Some(4),
            recharge: Recharge::Long,
            expected_rev: None,
        },
        Command::AddResource {
            entity,
            name: "Spell Slots (1st)".to_owned(),
            kind: ResourceKind::SpellSlot { level: 1 },
            max: Formula::Const(4),
            current: Some(4),
            recharge: Recharge::Long,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::EditResource {
            entity,
            resource: resource_id(),
            name: Some("Spell Slots".to_owned()),
            max: Some(Formula::Const(2)),
            current: Some(1),
            recharge: Some(Recharge::Short),
            expected_rev: Some(9),
        },
        Command::EditResource {
            entity,
            resource: resource_id(),
            name: Some("Spell Slots".to_owned()),
            max: Some(Formula::Const(2)),
            current: Some(1),
            recharge: Some(Recharge::Short),
            expected_rev: Some(9),
        }
    );
    maps!(
        CommandDto::RemoveResource {
            entity,
            resource: resource_id(),
            expected_rev: None,
        },
        Command::RemoveResource {
            entity,
            resource: resource_id(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::ShortRest {
            entity,
            advance_seconds: Some(3600),
            expected_rev: None,
        },
        Command::ShortRest {
            entity,
            advance_seconds: Some(3600),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::LongRest {
            entity,
            advance_seconds: None,
            expected_rev: None,
        },
        Command::LongRest {
            entity,
            advance_seconds: None,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::Rest {
            rest: RestKind::Short,
            entities: vec![entity],
            advance_seconds: 3600,
            rations: false,
        },
        Command::Rest {
            rest: RestKind::Short,
            entities: vec![entity],
            advance_seconds: 3600,
            rations: false,
        }
    );
    let group = GroupId::new();
    maps!(
        CommandDto::SplitParty {
            name: "Scouts".to_owned(),
            members: vec![entity],
        },
        Command::SplitParty {
            name: "Scouts".to_owned(),
            members: vec![entity],
        }
    );
    maps!(
        CommandDto::SwitchGroup { group },
        Command::SwitchGroup { group }
    );
    maps!(
        CommandDto::MeetGroup { group },
        Command::MeetGroup { group }
    );
    maps!(
        CommandDto::Travel {
            entities: vec![entity],
            hours: 9,
            saves: Some(2),
        },
        Command::Travel {
            entities: vec![entity],
            hours: 9,
            saves: Some(2),
        }
    );
    maps!(
        CommandDto::Roll {
            entity: Some(entity),
            spec: RollSpecDto::Check {
                stat: StatKey::parse("save.wis").expect("a known stat"),
                target_dc: Some(15),
                bonus: None,
            },
            audience: Some(Audience::Public),
            ammunition: Some(entry_id()),
        },
        Command::Roll {
            entity: Some(entity),
            spec: RollSpec::Check {
                stat: StatKey::parse("save.wis").expect("a known stat"),
                target_dc: Some(15),
                bonus: None,
            },
            audience: Some(Audience::Public),
            ammunition: Some(entry_id()),
        }
    );
    maps!(
        CommandDto::CastSpell {
            entity,
            spell: spell_entry_id(),
            slot: Some(CastSlotDto::Tracked(resource_id())),
            upcast_slots: Some(1),
            material: Some(entry_id()),
            concentrate: true,
            spends: None,
            expected_rev: Some(8),
        },
        Command::CastSpell {
            entity,
            spell: spell_entry_id(),
            slot: Some(CastSlot::Tracked(resource_id())),
            upcast_slots: Some(1),
            material: Some(entry_id()),
            concentrate: true,
            spends: None,
            expected_rev: Some(8),
        }
    );
    maps!(
        CommandDto::AddSpell {
            entity,
            placement: SpellPlacementDto::Existing {
                block: spellcasting_block_id(),
            },
            spell: NewSpellDto {
                name: "Fireball".to_owned(),
                reference: None,
                level: Some(3),
                prepared: true,
            },
            expected_rev: None,
        },
        Command::AddSpell {
            entity,
            placement: SpellPlacement::Existing(spellcasting_block_id()),
            spell: NewSpell {
                name: "Fireball".to_owned(),
                reference: None,
                level: Some(3),
                prepared: true,
            },
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::AddSpell {
            entity,
            placement: SpellPlacementDto::New {
                source: RefOrText::Text("Cleric".to_owned()),
                ability: Ability::Wisdom,
            },
            spell: NewSpellDto {
                name: "Bless".to_owned(),
                reference: None,
                level: None,
                prepared: false,
            },
            expected_rev: None,
        },
        Command::AddSpell {
            entity,
            placement: SpellPlacement::New {
                source: RefOrText::Text("Cleric".to_owned()),
                ability: Ability::Wisdom,
            },
            spell: NewSpell {
                name: "Bless".to_owned(),
                reference: None,
                level: None,
                prepared: false,
            },
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::EditSpell {
            entity,
            spell: spell_entry_id(),
            name: "Fireball".to_owned(),
            reference: None,
            level: Some(3),
            prepared: false,
            expected_rev: None,
        },
        Command::EditSpell {
            entity,
            spell: spell_entry_id(),
            name: "Fireball".to_owned(),
            reference: None,
            level: Some(3),
            prepared: false,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::RemoveSpell {
            entity,
            spell: spell_entry_id(),
            expected_rev: None,
        },
        Command::RemoveSpell {
            entity,
            spell: spell_entry_id(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::BeginConcentration {
            entity,
            status: status_spec(),
            expected_rev: None,
        },
        Command::BeginConcentration {
            entity,
            status: status_spec().into(),
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::EndConcentration {
            entity,
            expected_rev: None,
        },
        Command::EndConcentration {
            entity,
            expected_rev: None,
        }
    );
    maps!(
        CommandDto::SpendHitDie {
            entity,
            resource: resource_id(),
            expected_rev: None,
            roll: Some(5),
        },
        Command::SpendHitDie {
            entity,
            resource: resource_id(),
            expected_rev: None,
            roll: Some(5),
        }
    );
}

#[test]
fn unknown_command_tags_are_rejected() {
    let dto: CommandDto = serde_json::from_value(json!({
        "type": "future_command",
        "anything": [1, 2, 3]
    }))
    .expect("an unknown tag has a fallback");

    assert_eq!(dto, CommandDto::Unknown);
    assert!(Command::try_from(dto).is_err());
}

#[test]
fn a_missing_required_field_is_rejected() {
    let error = serde_json::from_value::<CommandDto>(json!({
        "type": "apply_damage",
        "entity": entity_id()
    }))
    .expect_err("amount is required");

    assert!(error.to_string().contains("amount"));
}

#[test]
fn the_mark_of_an_agent_crosses_the_command_api() {
    let wire = json!({"type": "mark_agent", "player": player_id(), "agent": true});

    let command: CommandDto = serde_json::from_value(wire.clone()).expect("a command");

    assert_eq!(serde_json::to_value(&command).expect("serializes"), wire);
    assert_eq!(
        Command::try_from(command).expect("a known command"),
        Command::MarkAgent {
            player: player_id(),
            agent: true,
        }
    );
}

#[test]
fn the_dm_lets_effects_go_on_by_themselves() {
    let command = CommandDto::SetAutomaticEffects { on: true };
    assert_command_json(
        command.clone(),
        json!({"type": "set_automatic_effects", "on": true}),
    );
    assert_eq!(
        Command::try_from(command).expect("a known command"),
        Command::SetAutomaticEffects { on: true }
    );
}

#[test]
fn roster_commands_are_not_client_executable() {
    for tag in [
        "add_player",
        "set_player_token",
        "rotate_dm_key",
        "remove_player",
    ] {
        let dto: CommandDto =
            serde_json::from_value(json!({"type": tag})).expect("the tag deserializes");
        assert_eq!(
            dto,
            CommandDto::Unknown,
            "{tag} must not cross the command API"
        );
        assert!(
            Command::try_from(dto).is_err(),
            "{tag} must stay a server-only engine command"
        );
    }
}

#[test]
fn roster_admin_views_never_carry_invite_hashes() {
    let entry = RosterAdminEntry {
        id: player_id(),
        display_name: "Aria".to_owned(),
        role: Role::Player,
        agent: true,
        has_invite: true,
    };
    assert_eq!(
        serde_json::to_value(RosterAdminEntryDto::from(entry)).expect("the admin entry serializes"),
        json!({
            "id": player_id(),
            "display_name": "Aria",
            "role": "player",
            "agent": true,
            "has_invite": true
        })
    );

    let request: CreateRosterEntryRequest = serde_json::from_value(json!({
        "display_name": "Borin"
    }))
    .expect("the create request deserializes");
    assert_eq!(
        request,
        CreateRosterEntryRequest {
            display_name: "Borin".to_owned()
        }
    );

    let invite = InviteDto {
        player: player_id(),
        invite_url: format!("http://127.0.0.1:8787/#token={}", "ab".repeat(32)),
    };
    let json = serde_json::to_value(&invite).expect("the invite serializes");
    assert_eq!(json["player"], json!(player_id()));
    assert_eq!(json["invite_url"], invite.invite_url);
    assert!(!json.to_string().contains("token_hash"));
}

#[test]
fn warning_and_event_golden_json() {
    let warning = WarningDto::from(Warning {
        code: WarningCode::NegativeHp,
        message: "hit points below zero".to_owned(),
        entity: Some(entity_id()),
        element: Some(ElementRef::Status(status_id())),
    });
    assert_eq!(
        serde_json::to_value(warning).expect("the warning serializes"),
        json!({
            "code": "negative_hp",
            "message": "hit points below zero",
            "entity": entity_id(),
            "element": {"type": "status", "id": status_id()}
        })
    );

    assert_eq!(
        serde_json::to_value(EventDto::from(Event::EntityChanged {
            id: entity_id(),
            rev: 2,
            kind: EntityKind::Pc,
        }))
        .expect("the event serializes"),
        json!({"type": "entity_changed", "id": entity_id(), "rev": 2, "kind": "pc"})
    );
    assert_eq!(
        serde_json::to_value(EventDto::from(Event::FeedAppended {
            ids: vec![FeedEntryId::new(7), FeedEntryId::new(8)],
        }))
        .expect("the event serializes"),
        json!({"type": "feed_appended", "ids": [7, 8]})
    );
    assert_eq!(
        serde_json::to_value(EventDto::from(Event::CampaignChanged)).expect("the event serializes"),
        json!({"type": "campaign_changed"})
    );
    assert_eq!(
        serde_json::to_value(EventDto::from(Event::EntityRemoved { id: entity_id() }))
            .expect("the event serializes"),
        json!({"type": "entity_removed", "id": entity_id()})
    );
}

#[test]
fn every_element_reference_has_a_stable_tag() {
    let cases = [
        (
            ElementRef::Status(status_id()),
            json!({"type": "status", "id": status_id()}),
        ),
        (
            ElementRef::Resource(resource_id()),
            json!({"type": "resource", "id": resource_id()}),
        ),
        (
            ElementRef::Item(entry_id()),
            json!({"type": "item", "id": entry_id()}),
        ),
        (
            ElementRef::Feature(feature_entry_id()),
            json!({"type": "feature", "id": feature_entry_id()}),
        ),
        (
            ElementRef::Spell(spell_entry_id()),
            json!({"type": "spell", "id": spell_entry_id()}),
        ),
        (
            ElementRef::SpellcastingBlock(spellcasting_block_id()),
            json!({"type": "spellcasting_block", "id": spellcasting_block_id()}),
        ),
    ];

    for (element, expected) in cases {
        assert_eq!(
            serde_json::to_value(ElementRefDto::from(element)).expect("the element serializes"),
            expected
        );
    }
}

#[test]
fn every_warning_code_has_a_stable_name() {
    let cases = [
        (WarningCode::ResourceOverspent, "resource_overspent"),
        (WarningCode::NegativeHp, "negative_hp"),
        (WarningCode::MultipleConcentration, "multiple_concentration"),
        (WarningCode::DawnRewind, "dawn_rewind"),
        (WarningCode::FormulaUnevaluated, "formula_unevaluated"),
        (WarningCode::DiceInStaticContext, "dice_in_static_context"),
        (WarningCode::UnresolvedReference, "unresolved_reference"),
        (WarningCode::OverArmored, "over_armored"),
        (WarningCode::OverAttunement, "over_attunement"),
        (WarningCode::StrengthRequirement, "strength_requirement"),
        (WarningCode::ArmorProficiency, "armor_proficiency"),
        (WarningCode::Deadly, "deadly"),
        (WarningCode::Immune, "immune"),
        (WarningCode::NotAttuned, "not_attuned"),
        (WarningCode::ZeroQuantity, "zero_quantity"),
        (WarningCode::UnmodeledCondition, "unmodeled_condition"),
        (WarningCode::UnmodeledClass, "unmodeled_class"),
        (
            WarningCode::ConcentrationUnsupported,
            "concentration_unsupported",
        ),
        (WarningCode::MissingMaterial, "missing_material"),
        (WarningCode::CastHindered, "cast_hindered"),
    ];

    for (code, expected) in cases {
        assert_eq!(
            serde_json::to_value(WarningCodeDto::from(code)).expect("the code serializes"),
            json!(expected)
        );
    }
}

#[test]
fn error_mapping_uses_safe_fields_and_stable_statuses() {
    let conflict = ErrorResponse::from_engine(&EngineError::Conflict {
        entity: entity_id(),
        expected: 1,
        actual: 2,
    });
    assert_eq!(conflict.status, HttpStatus::Conflict);
    assert_eq!(
        serde_json::to_value(&conflict.body).expect("the body serializes"),
        json!({
            "code": "conflict",
            "entity": entity_id(),
            "expected_rev": 1,
            "actual_rev": 2
        })
    );

    let already_exists = ErrorResponse::from_engine(&EngineError::AlreadyExists {
        entity: entity_id(),
    });
    assert_eq!(already_exists.status, HttpStatus::Conflict);
    assert_eq!(already_exists.status.as_u16(), 409);
    assert_eq!(
        serde_json::to_value(&already_exists.body).expect("the body serializes"),
        json!({"code": "already_exists", "entity": entity_id()})
    );

    let unauthorized = ErrorResponse::from_engine(&EngineError::Unauthorized {
        actor: player_id(),
        entity: Some(entity_id()),
    });
    assert_eq!(unauthorized.status, HttpStatus::Forbidden);
    assert_eq!(
        serde_json::to_value(&unauthorized.body).expect("the body serializes"),
        json!({"code": "unauthorized", "entity": entity_id()})
    );

    let missing = ErrorResponse::from_engine(&EngineError::NotFound {
        entity: entity_id(),
        element: Some(ElementRef::Item(entry_id())),
    });
    assert_eq!(missing.status, HttpStatus::NotFound);
    assert_eq!(
        serde_json::to_value(&missing.body).expect("the body serializes"),
        json!({
            "code": "not_found",
            "entity": entity_id(),
            "element": {"type": "item", "id": entry_id()}
        })
    );

    let missing_player = ErrorResponse::from_engine(&EngineError::PlayerNotFound {
        player: player_id(),
    });
    assert_eq!(missing_player.status, HttpStatus::NotFound);
    assert_eq!(
        serde_json::to_value(&missing_player.body).expect("the body serializes"),
        json!({"code": "not_found"})
    );

    let duplicate_player = ErrorResponse::from_engine(&EngineError::PlayerExists {
        player: player_id(),
    });
    assert_eq!(duplicate_player.status, HttpStatus::Conflict);
    assert_eq!(
        serde_json::to_value(&duplicate_player.body).expect("the body serializes"),
        json!({"code": "already_exists"})
    );

    let protected = ErrorResponse::from_engine(&EngineError::PlayerProtected {
        player: player_id(),
    });
    assert_eq!(protected.status, HttpStatus::Forbidden);
    assert_eq!(
        serde_json::to_value(&protected.body).expect("the body serializes"),
        json!({"code": "unauthorized"})
    );

    let token_in_use = ErrorResponse::from_engine(&EngineError::PlayerTokenInUse {
        player: player_id(),
    });
    assert_eq!(token_in_use.status, HttpStatus::Conflict);
    assert_eq!(
        serde_json::to_value(&token_in_use.body).expect("the body serializes"),
        json!({"code": "conflict"})
    );

    let malformed = ErrorResponse::from_engine(&EngineError::Malformed {
        reason: "secret diagnostic".to_owned(),
    });
    assert_eq!(malformed.status, HttpStatus::BadRequest);
    let malformed_json = serde_json::to_string(&malformed.body).expect("the body serializes");
    assert!(malformed_json.contains("\"malformed\""));
    assert!(!malformed_json.contains("secret"));

    let too_large = ErrorResponse::from_engine(&EngineError::TooLarge {
        what: "dice count",
        limit: 20,
    });
    assert_eq!(too_large.status, HttpStatus::BadRequest);
    assert_eq!(
        serde_json::to_value(&too_large.body).expect("the body serializes"),
        json!({"code": "too_large", "what": "dice count", "limit": 20})
    );

    let unavailable = ErrorResponse::from_store(&StoreFault::Unavailable {
        message: "secret path".to_owned(),
    });
    assert_eq!(unavailable.status, HttpStatus::ServiceUnavailable);
    assert_eq!(unavailable.body.code, ErrorCode::StoreUnavailable);
    let unavailable_json = serde_json::to_string(&unavailable.body).expect("the body serializes");
    assert!(!unavailable_json.contains("secret"));

    let content = ErrorResponse::from_content(&ContentFault::Corrupt {
        message: "secret content".to_owned(),
    });
    assert_eq!(content.status, HttpStatus::InternalServerError);
    assert_eq!(content.body.code, ErrorCode::ContentCorrupt);

    let version = ErrorResponse::from_store(&StoreFault::VersionRefused {
        found: SchemaVersion { major: 2, minor: 0 },
        supported: SchemaVersion::CURRENT,
    });
    assert_eq!(version.status, HttpStatus::Conflict);
    assert_eq!(version.status.as_u16(), 409);
    assert_eq!(version.body.code, ErrorCode::StoreVersionRefused);

    let format = ErrorResponse::from_store(&StoreFault::FormatRefused {
        found: 2,
        supported: 1,
    });
    assert_eq!(format.status, HttpStatus::Conflict);
    assert_eq!(format.body.code, ErrorCode::StoreFormatRefused);

    let unsupported = ErrorResponse::unsupported_command();
    assert_eq!(unsupported.status, HttpStatus::BadRequest);
    assert_eq!(unsupported.body.code, ErrorCode::UnsupportedCommand);

    let from_unsupported = ErrorResponse::from(UnsupportedCommand);
    assert_eq!(from_unsupported, unsupported);

    let auth = ErrorResponse::new(HttpStatus::Unauthorized, ErrorCode::Unauthorized);
    assert_eq!(auth.status.as_u16(), 401);
    assert_eq!(auth.body.code, ErrorCode::Unauthorized);
    assert_eq!(ErrorResponse::unauthorized(), auth);

    let forbidden = ErrorResponse::forbidden();
    assert_eq!(forbidden.status.as_u16(), 403);
    assert_eq!(forbidden.body.code, ErrorCode::Unauthorized);

    let not_found = ErrorResponse::not_found();
    assert_eq!(not_found.status.as_u16(), 404);
    assert_eq!(not_found.body.code, ErrorCode::NotFound);

    let rate_limited = ErrorResponse::auth_rate_limited();
    assert_eq!(rate_limited.status.as_u16(), 429);
    assert_eq!(rate_limited.body.code, ErrorCode::AuthRateLimited);

    let origin_denied = ErrorResponse::origin_denied();
    assert_eq!(origin_denied.status, HttpStatus::Forbidden);
    assert_eq!(origin_denied.body.code, ErrorCode::OriginDenied);

    let body_cap = ErrorResponse::payload_too_large();
    assert_eq!(body_cap.status.as_u16(), 413);
    assert_eq!(body_cap.body.code, ErrorCode::PayloadTooLarge);

    let malformed_request = ErrorResponse::malformed();
    assert_eq!(malformed_request.status, HttpStatus::BadRequest);
    assert_eq!(malformed_request.body.code, ErrorCode::Malformed);
}

#[test]
fn store_and_content_faults_map_to_stable_statuses() {
    let future = SchemaVersion { major: 2, minor: 0 };
    let current = SchemaVersion::CURRENT;
    let store_cases = [
        (
            StoreFault::NoCampaign,
            HttpStatus::InternalServerError,
            ErrorCode::StoreNoCampaign,
        ),
        (
            StoreFault::StoreNotEmpty,
            HttpStatus::Conflict,
            ErrorCode::StoreNotEmpty,
        ),
        (
            StoreFault::VersionRefused {
                found: future,
                supported: current,
            },
            HttpStatus::Conflict,
            ErrorCode::StoreVersionRefused,
        ),
        (
            StoreFault::Corrupt {
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::StoreCorrupt,
        ),
        (
            StoreFault::DdlVersionRefused {
                found: 2,
                supported: 1,
            },
            HttpStatus::Conflict,
            ErrorCode::StoreDdlVersionRefused,
        ),
        (
            StoreFault::DocumentMigration {
                from: current,
                to: future,
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::StoreMigrationFailed,
        ),
        (
            StoreFault::DdlMigration {
                from: 1,
                to: 2,
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::StoreMigrationFailed,
        ),
        (
            StoreFault::FormatRefused {
                found: 2,
                supported: 1,
            },
            HttpStatus::Conflict,
            ErrorCode::StoreFormatRefused,
        ),
        (
            StoreFault::Unavailable {
                message: "secret".to_owned(),
            },
            HttpStatus::ServiceUnavailable,
            ErrorCode::StoreUnavailable,
        ),
        (
            StoreFault::Backend {
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::StoreBackend,
        ),
        (
            StoreFault::InvalidPatch {
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::StoreInvalidPatch,
        ),
    ];
    for (fault, expected_status, expected_code) in store_cases {
        let response = ErrorResponse::from_store(&fault);
        assert_eq!(response.status, expected_status);
        assert_eq!(response.body.code, expected_code);
    }

    let content_cases = [
        (
            ContentFault::Unavailable {
                message: "secret".to_owned(),
            },
            HttpStatus::ServiceUnavailable,
            ErrorCode::ContentUnavailable,
        ),
        (
            ContentFault::Corrupt {
                message: "secret".to_owned(),
            },
            HttpStatus::InternalServerError,
            ErrorCode::ContentCorrupt,
        ),
        (
            ContentFault::SnapshotVersionRefused {
                found: 2,
                supported: 1,
            },
            HttpStatus::InternalServerError,
            ErrorCode::ContentVersionRefused,
        ),
        (
            ContentFault::NamespaceConflict {
                namespace: Namespace::parse("srd2014").expect("a valid namespace"),
            },
            HttpStatus::InternalServerError,
            ErrorCode::ContentNamespaceConflict,
        ),
    ];
    for (fault, expected_status, expected_code) in content_cases {
        let response = ErrorResponse::from_content(&fault);
        assert_eq!(response.status, expected_status);
        assert_eq!(response.body.code, expected_code);
    }
}

#[test]
fn content_golden_json_uses_the_transport_shape() {
    let summary = ContentSummaryDto::from(ContentSummary {
        id: RefId::parse("srd2014:spell/fireball").expect("a valid reference"),
        kind: ContentKind::Spell,
        name: "Fireball".to_owned(),
    });
    let summary_json = serde_json::to_value(&summary).expect("the summary serializes");
    assert_eq!(
        summary_json,
        json!({
            "id": "srd2014:spell/fireball",
            "kind": "spell",
            "name": "Fireball"
        })
    );
    assert_eq!(
        serde_json::from_value::<ContentSummaryDto>(summary_json).expect("the summary round-trips"),
        summary
    );

    let source = SourceInfoDto::from(provenance());
    assert_eq!(
        serde_json::to_value(&source).expect("the source serializes"),
        json!({
            "namespace": "srd2014",
            "source": "SRD 5.1",
            "source_revision": "2024-01-01",
            "license": "CC-BY-4.0",
            "attribution": "Example attribution"
        })
    );

    let entry = ContentEntryDto::from(ContentEntry {
        id: RefId::parse("srd2014:spell/fireball").expect("a valid reference"),
        kind: ContentKind::Spell,
        name: "Fireball".to_owned(),
        description: "A bright streak".to_owned(),
        data: ContentData::Text,
        provenance: provenance(),
        item: ItemFacts::default(),
        needs_review: true,
        review_notes: vec!["checked".to_owned()],
        ext: BTreeMap::new(),
    });
    let entry_json = serde_json::to_value(&entry).expect("the entry serializes");
    assert_eq!(
        entry_json,
        json!({
            "id": "srd2014:spell/fireball",
            "kind": "spell",
            "name": "Fireball",
            "description": "A bright streak",
            "data": {"type": "text"},
            "facts": {"type": "plain"},
            "provenance": {
                "namespace": "srd2014",
                "source": "SRD 5.1",
                "source_revision": "2024-01-01",
                "license": "CC-BY-4.0",
                "attribution": "Example attribution"
            },
            "needs_review": true,
            "review_notes": ["checked"],
            "ext": {}
        })
    );
    assert_eq!(
        serde_json::from_value::<ContentEntryDto>(entry_json).expect("the entry round-trips"),
        entry
    );
}

#[test]
fn a_spell_entry_exposes_the_spell_payload() {
    let entry = ContentEntryDto::from(ContentEntry {
        id: RefId::parse("srd2014:spell/fireball").expect("a valid reference"),
        kind: ContentKind::Spell,
        name: "Fireball".to_owned(),
        description: "A bright streak".to_owned(),
        data: ContentData::Spell(SpellData {
            level: 3,
            school: "Evocation".to_owned(),
            concentration: false,
            ritual: false,
            classes: Vec::new(),
            components: None,
            ..SpellData::default()
        }),
        provenance: provenance(),
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    });
    assert_eq!(
        entry.spell(),
        Some(SpellDataDto {
            level: 3,
            concentration: false,
            school: "Evocation".to_owned(),
            ritual: false,
            classes: Vec::new(),
        })
    );

    let text = ContentEntryDto::from(ContentEntry {
        id: RefId::parse("srd2014:rule/prone").expect("a valid reference"),
        kind: ContentKind::Rule,
        name: "Prone".to_owned(),
        description: "A condition".to_owned(),
        data: ContentData::Text,
        provenance: provenance(),
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    });
    assert_eq!(text.spell(), None);

    let mismatched = ContentEntryDto::from(ContentEntry {
        id: RefId::parse("srd2014:rule/fireball").expect("a valid reference"),
        kind: ContentKind::Rule,
        name: "Fireball".to_owned(),
        description: "A bright streak".to_owned(),
        data: ContentData::Spell(SpellData {
            level: 3,
            school: "Evocation".to_owned(),
            concentration: false,
            ritual: false,
            classes: Vec::new(),
            components: None,
            ..SpellData::default()
        }),
        provenance: provenance(),
        item: ItemFacts::default(),
        needs_review: false,
        review_notes: Vec::new(),
        ext: BTreeMap::new(),
    });
    assert_eq!(
        mismatched.spell(),
        None,
        "the kind gates the payload, not only its shape"
    );
}

#[test]
fn stream_events_round_trip_for_browser_clients() {
    let cases = [
        json!({"type": "entity_changed", "id": entity_id()}),
        json!({"type": "forgotten", "id": entity_id()}),
        json!({"type": "campaign_changed"}),
        json!({"type": "feed_appended", "id": 9}),
        json!({"type": "chat_appended", "id": 9}),
        json!({"type": "revoked"}),
        json!({"type": "lagged"}),
    ];
    for expected in cases {
        let event: StreamEventDto =
            serde_json::from_value(expected.clone()).expect("the stream event deserializes");
        assert_eq!(
            serde_json::to_value(event).expect("the stream event re-serializes"),
            expected
        );
    }

    let unknown: StreamEventDto = serde_json::from_value(json!({"type": "future_event"}))
        .expect("a newer event has a fallback");
    assert_eq!(unknown, StreamEventDto::Unknown);
}

#[test]
fn view_golden_json_is_per_viewer() {
    let entity = EntityView {
        id: entity_id(),
        kind: EntityKind::Note,
        owner: player_id(),
        parent: None,
        rev: 1,
        writable: true,
        acl: None,
        hidden: BTreeSet::new(),
        name: Some("Session note".to_owned()),
        ext: None,
        files: None,
        body: None,
    };
    assert_eq!(
        serde_json::to_value(EntityViewDto::from(entity)).expect("the entity view serializes"),
        json!({
            "id": entity_id(),
            "kind": "note",
            "owner": player_id(),
            "parent": null,
            "rev": 1,
            "writable": true,
            "hidden": [],
            "name": "Session note"
        })
    );

    let entry = FeedEntryView {
        id: FeedEntryId::new(7),
        ts: UnixTime::from_seconds(100),
        clock_s: CampaignTime::from_seconds(200),
        actor: Some(player_id()),
        entity: None,
        payload: FeedPayload::Hint {
            text: "hint".to_owned(),
        },
    };
    assert_eq!(
        serde_json::to_value(FeedEntryViewDto::from(entry)).expect("the feed view serializes"),
        json!({
            "id": 7,
            "ts": 100,
            "clock_s": 200,
            "actor": player_id(),
            "payload": {"type": "hint", "text": "hint"}
        })
    );

    let campaign = CampaignView {
        viewer: player_id(),
        id: campaign_id(),
        name: "The Vault".to_owned(),
        default_ruleset: RulesetId::parse("5e-2014").expect("a valid ruleset"),
        clock: CampaignTime::from_seconds(300),
        settings: CampaignSettingsView {
            player_roll_audience_default: Audience::RollerAndDm,
            feed_capacity: 1000,
            dawn_hour: 6,
            automatic_effects: false,
        },
        initiative: InitiativeView {
            entries: vec![InitiativeEntryView {
                entity: entity_id(),
                name: "Aria".to_owned(),
                owner: player_id(),
                value: 18,
                hidden: false,
                health: Some(localtt_core::types::Health::Bloodied),
                turn: Some(TurnUse::default()),
            }],
            current: Some(entity_id()),
            round: 2,
        },
        group: None,
        groups: Vec::new(),
        roster: vec![RosterEntryView {
            id: player_id(),
            display_name: "Dungeon Master".to_owned(),
            role: Role::Dm,
            agent: false,
        }],
    };
    assert_eq!(
        serde_json::to_value(CampaignViewDto::from(campaign))
            .expect("the campaign view serializes"),
        json!({
            "viewer": player_id(),
            "id": campaign_id(),
            "name": "The Vault",
            "default_ruleset": "5e-2014",
            "clock": 300,
            "settings": {
                "player_roll_audience_default": "roller_and_dm",
                "feed_capacity": 1000,
                "dawn_hour": 6
            },
            "initiative": {
                "entries": [{
                    "entity": entity_id(),
                    "name": "Aria",
                    "owner": player_id(),
                    "value": 18,
                    "health": "bloodied",
                    "turn": {
                        "attacks": {"used": 0, "of": 1},
                        "actions": {"used": 0, "of": 1},
                        "bonus_actions": {"used": 0, "of": 1},
                        "reactions": {"used": 0, "of": 1}
                    }
                }],
                "current": entity_id(),
                "round": 2
            },
            "roster": [{
                "id": player_id(),
                "display_name": "Dungeon Master",
                "role": "dm"
            }]
        })
    );
}

#[test]
fn sheet_golden_json_includes_contributions_and_warnings() {
    let sheet = DerivedSheet {
        values: BTreeMap::from([(
            StatKey::parse("ac").expect("a known stat"),
            DerivedValue {
                computed: Some(15),
                override_value: Some(OverrideValue::Int(17)),
                effective: Some(OverrideValue::Int(17)),
                breakdown: vec![
                    Contribution {
                        source: ContributionSource::Item(entry_id()),
                        label: "Shield".to_owned(),
                        op: ContributionOp::Add,
                        value: Some(2),
                    },
                    Contribution {
                        source: ContributionSource::Base,
                        label: "base".to_owned(),
                        op: ContributionOp::Set,
                        value: Some(10),
                    },
                    Contribution {
                        source: ContributionSource::Status(status_id()),
                        label: "Bless".to_owned(),
                        op: ContributionOp::Advantage,
                        value: None,
                    },
                    Contribution {
                        source: ContributionSource::Feature(feature_entry_id()),
                        label: "Defense".to_owned(),
                        op: ContributionOp::Max,
                        value: Some(18),
                    },
                ],
                hint: Some(RollHint::Advantage),
            },
        )]),
        resources: BTreeMap::from([(
            resource_id(),
            DerivedResource {
                max: Some(10),
                breakdown: vec![Contribution {
                    source: ContributionSource::Base,
                    label: "base".to_owned(),
                    op: ContributionOp::Set,
                    value: Some(10),
                }],
            },
        )]),
        slots: SlotMaxima {
            spell: BTreeMap::from([(1, 2)]),
            pact: Some(PactSlots { level: 3, count: 2 }),
        },
        hit_dice: BTreeMap::from([(8, 3)]),
        warnings: vec![Warning {
            code: WarningCode::NegativeHp,
            message: "HP is negative".to_owned(),
            entity: Some(entity_id()),
            element: Some(ElementRef::Resource(resource_id())),
        }],
        attacks: Vec::new(),
        defences: Vec::new(),
    };
    let view = SheetView {
        entity: entity_id(),
        rev: 7,
        sheet,
    };
    let dto = SheetViewDto::from(view);

    assert_eq!(
        serde_json::to_value(dto).expect("the sheet DTO serializes"),
        json!({
            "entity": entity_id(),
            "rev": 7,
            "sheet": {
                "values": {
                    "ac": {
                        "computed": 15,
                        "override_value": 17,
                        "effective": 17,
                        "breakdown": [
                            {
                                "source": {"type": "item", "id": entry_id()},
                                "label": "Shield",
                                "op": "add",
                                "value": 2
                            },
                            {
                                "source": {"type": "base"},
                                "label": "base",
                                "op": "set",
                                "value": 10
                            },
                            {
                                "source": {"type": "status", "id": status_id()},
                                "label": "Bless",
                                "op": "advantage",
                                "value": null
                            },
                            {
                                "source": {"type": "feature", "id": feature_entry_id()},
                                "label": "Defense",
                                "op": "max",
                                "value": 18
                            }
                        ],
                        "hint": "advantage"
                    }
                },
                "resources": {
                    resource_id().to_string(): {
                        "max": 10,
                        "breakdown": [{
                            "source": {"type": "base"},
                            "label": "base",
                            "op": "set",
                            "value": 10
                        }]
                    }
                },
                "slots": {
                    "spell": {"1": 2},
                    "pact": {"level": 3, "count": 2}
                },
                "hit_dice": {"8": 3},
                "warnings": [{
                    "code": "negative_hp",
                    "message": "HP is negative",
                    "entity": entity_id(),
                    "element": {"type": "resource", "id": resource_id()}
                }],
                "attacks": [],
                "defences": []
            }
        })
    );
}

#[test]
fn derived_attack_dto_maps_every_field_and_omits_absent_optionals() {
    let attack = DerivedAttack {
        entry: entry_id(),
        name: "Longsword".to_owned(),
        kind: WeaponAttackKind::Melee,
        ability: Ability::Strength,
        attack_bonus: 6,
        damage: DiceExpr::Roll {
            count: 1,
            sides: 8,
            keep: None,
        },
        damage_bonus: 3,
        versatile_damage: Some(DiceExpr::Roll {
            count: 1,
            sides: 10,
            keep: None,
        }),
        damage_type: Some(DamageType::Slashing),
        range_ft: Some((20, 60)),
        proficiency: WeaponProficiency::Proficient,
        shield_in_the_way: false,
        ammunition: None,
        qualities: BTreeSet::from([AttackQuality::Magical]),
        hint: RollHint::Advantage,
        breakdown: vec![
            Contribution {
                source: ContributionSource::Base,
                label: "Strength".to_owned(),
                op: ContributionOp::Set,
                value: Some(3),
            },
            Contribution {
                source: ContributionSource::Base,
                label: "Proficiency".to_owned(),
                op: ContributionOp::Add,
                value: Some(3),
            },
        ],
    };
    let dto = DerivedAttackDto::from(attack);
    let value = serde_json::to_value(&dto).expect("the attack DTO serializes");

    assert_eq!(
        value,
        json!({
            "entry": entry_id(),
            "name": "Longsword",
            "kind": "melee",
            "ability": "str",
            "attack_bonus": 6,
            "damage": {"type": "roll", "count": 1, "sides": 8},
            "damage_bonus": 3,
            "versatile_damage": {"type": "roll", "count": 1, "sides": 10},
            "damage_type": "slashing",
            "range_ft": [20, 60],
            "proficiency": "proficient",
            "shield_in_the_way": false,
            "qualities": ["magical"],
            "hint": "advantage",
            "breakdown": [
                {
                    "source": {"type": "base"},
                    "label": "Strength",
                    "op": "set",
                    "value": 3
                },
                {
                    "source": {"type": "base"},
                    "label": "Proficiency",
                    "op": "add",
                    "value": 3
                }
            ]
        })
    );
    assert_eq!(
        serde_json::from_value::<DerivedAttackDto>(value).expect("the attack DTO round-trips"),
        dto
    );

    let ranged = DerivedAttack {
        entry: entry_id(),
        name: "Longbow".to_owned(),
        kind: WeaponAttackKind::Ranged,
        ability: Ability::Dexterity,
        attack_bonus: 5,
        damage: DiceExpr::Roll {
            count: 1,
            sides: 8,
            keep: None,
        },
        damage_bonus: 2,
        versatile_damage: None,
        damage_type: None,
        range_ft: None,
        proficiency: WeaponProficiency::Missing,
        shield_in_the_way: false,
        ammunition: Some(Ammunition {
            entry: entry_id(),
            name: "Arrows".to_owned(),
            left: 20,
        }),
        qualities: BTreeSet::new(),
        hint: RollHint::Normal,
        breakdown: Vec::new(),
    };
    let value = serde_json::to_value(DerivedAttackDto::from(ranged))
        .expect("the ranged attack DTO serializes");

    assert_eq!(value["kind"], json!("ranged"));
    assert_eq!(
        value["ammunition"],
        json!({"entry": entry_id(), "name": "Arrows", "left": 20})
    );
    assert_eq!(value["proficiency"], json!("missing"));
    assert_eq!(value["ability"], json!("dex"));
    assert_eq!(value["hint"], json!("normal"));
    assert!(value.get("versatile_damage").is_none());
    assert!(value.get("damage_type").is_none());
    assert!(value.get("range_ft").is_none());
}

#[test]
fn sheet_golden_json_includes_derived_attacks_and_defaults_when_absent() {
    let sheet = DerivedSheet {
        values: BTreeMap::new(),
        resources: BTreeMap::new(),
        slots: SlotMaxima {
            spell: BTreeMap::new(),
            pact: None,
        },
        hit_dice: BTreeMap::new(),
        warnings: Vec::new(),
        attacks: vec![DerivedAttack {
            entry: entry_id(),
            name: "Dagger".to_owned(),
            kind: WeaponAttackKind::Melee,
            ability: Ability::Dexterity,
            attack_bonus: 5,
            damage: DiceExpr::Roll {
                count: 1,
                sides: 4,
                keep: None,
            },
            damage_bonus: 3,
            versatile_damage: None,
            damage_type: Some(DamageType::Piercing),
            range_ft: Some((20, 60)),
            proficiency: WeaponProficiency::Assumed,
            shield_in_the_way: false,
            ammunition: None,
            qualities: BTreeSet::new(),
            hint: RollHint::Normal,
            breakdown: Vec::new(),
        }],
        defences: vec![DerivedDefence {
            kind: DefenceKind::Resistance,
            text: "fire".to_owned(),
            source: ContributionSource::Base,
            label: Some("Ring of Warmth".to_owned()),
        }],
    };

    let dto = DerivedSheetDto::from(sheet);
    let value = serde_json::to_value(&dto).expect("the sheet DTO serializes");

    assert_eq!(value["attacks"][0]["name"], json!("Dagger"));
    assert_eq!(value["attacks"][0]["kind"], json!("melee"));
    assert_eq!(value["attacks"][0]["range_ft"], json!([20, 60]));
    assert_eq!(
        value["defences"],
        json!([{"kind": "resistance", "text": "fire", "label": "Ring of Warmth"}])
    );
    assert_eq!(
        serde_json::from_value::<DerivedSheetDto>(value).expect("the sheet DTO round-trips"),
        dto
    );

    let decoded: DerivedSheetDto = serde_json::from_value(json!({
        "values": {},
        "resources": {},
        "slots": {"spell": {}, "pact": null},
        "hit_dice": {},
        "warnings": []
    }))
    .expect("a sheet written before the field still deserializes");

    assert!(decoded.attacks.is_empty());
}

#[test]
fn health_names_the_campaign_and_clock() {
    let campaign = CampaignView {
        viewer: player_id(),
        id: campaign_id(),
        name: "The Vault".to_owned(),
        default_ruleset: RulesetId::parse("5e-2014").expect("a valid ruleset"),
        clock: CampaignTime::from_seconds(300),
        settings: CampaignSettingsView {
            player_roll_audience_default: Audience::RollerAndDm,
            feed_capacity: 1000,
            dawn_hour: 6,
            automatic_effects: false,
        },
        initiative: InitiativeView::default(),
        group: None,
        groups: Vec::new(),
        roster: Vec::new(),
    };

    let health = HealthDto::new(&CampaignViewDto::from(campaign));

    assert_eq!(health.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(health.protocol_version, PROTOCOL_VERSION);
    assert_eq!(health.campaign_id, campaign_id());
    assert_eq!(health.campaign_name, "The Vault");
    assert_eq!(health.clock, CampaignTime::from_seconds(300));
}

#[test]
fn a_group_of_a_split_party_shows_its_battle_only_when_it_has_one() {
    let [scout, goblin] = [(); 2].map(|()| EntityId::new());
    let group = GroupView {
        id: GroupId::new(),
        name: "Scouts".to_owned(),
        members: vec![scout],
        clock: CampaignTime::from_seconds(40),
        playing: false,
        initiative: Some(InitiativeView {
            entries: vec![InitiativeEntryView {
                entity: goblin,
                name: "Goblin".to_owned(),
                owner: player_id(),
                value: 9,
                hidden: false,
                health: None,
                turn: None,
            }],
            current: Some(goblin),
            round: 2,
        }),
    };
    let id = group.id;

    let mut dto = GroupViewDto::from(group);
    assert!(dto.holds(scout) && dto.holds(goblin));
    assert!(!dto.holds(EntityId::new()));
    let battle = dto.initiative.take().expect("the DM reads the battle");
    assert_eq!((battle.current, battle.round), (Some(goblin), 2));

    assert!(!dto.holds(goblin));
    let value = serde_json::to_value(&dto).expect("the DTO serializes");
    assert_eq!(
        value,
        json!({
            "id": id,
            "name": "Scouts",
            "members": [scout],
            "clock": 40,
            "playing": false
        })
    );
    let read: GroupViewDto = serde_json::from_value(value).expect("the shape reads back");
    assert_eq!(read, dto);
}

#[test]
fn diagnostics_pin_the_gated_telemetry_shape() {
    let campaign = CampaignView {
        viewer: player_id(),
        id: campaign_id(),
        name: "The Vault".to_owned(),
        default_ruleset: RulesetId::parse("5e-2014").expect("a valid ruleset"),
        clock: CampaignTime::from_seconds(300),
        settings: CampaignSettingsView {
            player_roll_audience_default: Audience::RollerAndDm,
            feed_capacity: 1000,
            dawn_hour: 6,
            automatic_effects: false,
        },
        initiative: InitiativeView::default(),
        group: None,
        groups: Vec::new(),
        roster: Vec::new(),
    };
    let actor = ActorStatsDto {
        requests: 12,
        errors: 1,
        commands: 4,
        reads: 6,
        saves: 1,
        subscribers: 2,
        queue_depth: 0,
        queue_capacity: 64,
    };

    let diagnostics = DiagnosticsDto::new(&CampaignViewDto::from(campaign), 42, actor);

    assert_eq!(
        serde_json::to_value(diagnostics).expect("the DTO serializes"),
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "campaign_id": campaign_id(),
            "campaign_name": "The Vault",
            "clock": 300,
            "uptime_s": 42,
            "actor": {
                "requests": 12,
                "errors": 1,
                "commands": 4,
                "reads": 6,
                "saves": 1,
                "subscribers": 2,
                "queue_depth": 0,
                "queue_capacity": 64
            }
        })
    );
}

#[test]
fn clients_share_the_engine_dice_grammar() {
    assert!(parse_dice("1d20+3").is_ok());
    assert!(parse_dice("4d6kh3").is_ok());
    assert!(parse_dice("").is_err());
    assert!(parse_dice("1d").is_err());
}

#[test]
fn content_kind_mirror_matches_the_engine_spelling() {
    assert_eq!(ContentKindDto::ALL.len(), ContentKind::ALL.len());
    for (dto, kind) in ContentKindDto::ALL.into_iter().zip(ContentKind::ALL) {
        assert_eq!(ContentKindDto::from(kind), dto, "priority order is shared");
        assert_eq!(ContentKind::from(dto), kind);
        assert_eq!(dto.as_str(), kind.as_str());
        assert_eq!(
            serde_json::to_value(dto).expect("the kind serializes"),
            serde_json::to_value(kind).expect("the engine kind serializes"),
            "the wire spelling of {kind:?} did not change"
        );
    }
}

#[test]
fn content_payload_mirrors_keep_the_engine_wire_shape() {
    let item = InlineItem {
        name: "Rope".to_owned(),
        description: String::new(),
        kind: ItemKind::Gear,
        requires_attunement: false,
        weight_oz: Some(160),
        value: None,
        properties: None,
        modifiers: Vec::new(),
        resource: None,
        ext: BTreeMap::new(),
    };
    let payloads = [
        ContentData::Spell(SpellData {
            level: 3,
            school: "Evocation".to_owned(),
            concentration: false,
            ritual: true,
            classes: vec!["Wizard".to_owned()],
            components: None,
            ..SpellData::default()
        }),
        ContentData::Item(item),
        ContentData::Monster(MonsterData {
            abilities: Abilities::all(10),
            challenge_rating: ChallengeRating::parse("1/4").expect("a valid rating"),
            armor_class: 15,
            hit_points: 7,
            attacks: vec![MonsterAttack {
                name: "Scimitar".to_owned(),
                bonus: 4,
                damage: "1d6 + 2 slashing".to_owned(),
            }],
            defences: Defences {
                immunities: "poison".to_owned(),
                ..Defences::default()
            },
        }),
        ContentData::Feature(FeatureData {
            category: FeatureCategory::Class,
            text: "Second Wind".to_owned(),
        }),
        ContentData::Class(ClassData {
            hit_die: 10,
            saves: vec![Ability::Wisdom, Ability::Charisma],
            skills: Some(SkillChoice {
                choose: 2,
                from: vec![Skill::AnimalHandling],
            }),
            spellcasting: Some(ClassSpellcasting {
                ability: Ability::Charisma,
                progression: CasterProgression::Half,
                cantrips: vec![2],
                spells: vec![4],
                spellbook: vec![6],
            }),
            features: [
                ClassFeatureKind::Feature,
                ClassFeatureKind::Improvement,
                ClassFeatureKind::Subclass,
                ClassFeatureKind::AbilityScores,
            ]
            .map(|kind| ClassFeature {
                level: 3,
                name: "Rage".to_owned(),
                kind,
            })
            .into(),
            choices: [
                ClassChoiceKind::Option,
                ClassChoiceKind::Skill,
                ClassChoiceKind::Expertise,
                ClassChoiceKind::Cantrip,
                ClassChoiceKind::Spell,
                ClassChoiceKind::AnyClass,
            ]
            .map(|kind| ClassChoice {
                feature: "Fighting Style".to_owned(),
                kind,
                counts: vec![0, 1],
                from: vec![ChoiceOption {
                    name: "Archery".to_owned(),
                    level: Some(5),
                    needs: Some("a bow".to_owned()),
                }],
            })
            .into(),
            multiclass: Some(Multiclass {
                requires: vec![ScoreRequirement {
                    any_of: vec![Ability::Strength, Ability::Dexterity],
                    minimum: 13,
                }],
                armor: vec!["light armor".to_owned()],
                weapons: vec!["simple weapons".to_owned()],
                tools: vec!["thieves' tools".to_owned()],
                skills: Some(SkillChoice {
                    choose: 1,
                    from: Vec::new(),
                }),
            }),
            training: Training::default(),
            equipment: Vec::new(),
        }),
        ContentData::Class(ClassData {
            hit_die: 12,
            saves: Vec::new(),
            skills: None,
            spellcasting: None,
            features: Vec::new(),
            choices: Vec::new(),
            multiclass: None,
            training: Training::default(),
            equipment: Vec::new(),
        }),
        ContentData::Subclass(SubclassData {
            class: "Fighter".to_owned(),
            features: vec![ClassFeature {
                level: 3,
                name: "Improved Critical".to_owned(),
                kind: ClassFeatureKind::Feature,
            }],
            choices: Vec::new(),
            spells: vec![SubclassSpells {
                level: 3,
                spells: vec!["Bless".to_owned()],
                option: Some("Arctic".to_owned()),
            }],
            spell_list: vec!["Command".to_owned()],
            training: Training::default(),
            hit_points: 0,
        }),
        ContentData::Text,
    ];
    for payload in payloads {
        let engine = serde_json::to_value(&payload).expect("the engine payload serializes");
        let dto = ContentDataDto::from(payload);
        assert_eq!(
            serde_json::to_value(&dto).expect("the DTO serializes"),
            engine
        );
        let decoded: ContentDataDto =
            serde_json::from_value(engine).expect("the engine shape deserializes into the DTO");
        assert_eq!(decoded, dto);
    }
}

#[test]
fn the_campaign_view_never_carries_token_material() {
    let mut builder = CampaignBuilder::new("Curse of the Vault");
    let dm = builder.dm("Dungeon Master");
    let player = builder.player("Aria");
    let mut campaign = builder.build();
    for seat in &mut campaign.players {
        seat.token_hash = Some(TokenHash::parse("deadbeef").expect("lowercase hex"));
        seat.last_seen = Some(UnixTime::from_seconds(99));
    }
    let view = localtt_engine::authz::view_of_campaign(&campaign, player)
        .expect("a member reads the campaign");
    assert_eq!(view.viewer, player);
    assert_ne!(view.viewer, dm);

    let json =
        serde_json::to_string(&CampaignViewDto::from(view)).expect("the campaign view serializes");

    assert!(!json.contains("token_hash"));
    assert!(!json.contains("deadbeef"));
    assert!(!json.contains("last_seen"));
}

#[test]
fn the_admin_roster_reports_invites_but_never_hashes() {
    let mut builder = CampaignBuilder::new("Curse of the Vault");
    let dm = builder.dm("Dungeon Master");
    let player = builder.player("Aria");
    let mut campaign = builder.build();
    for seat in &mut campaign.players {
        seat.token_hash = Some(TokenHash::parse("deadbeef").expect("lowercase hex"));
    }
    let entries =
        localtt_engine::authz::admin_roster(&campaign, dm).expect("the DM reads the admin roster");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].id, player);

    let json = serde_json::to_string(
        &entries
            .into_iter()
            .map(RosterAdminEntryDto::from)
            .collect::<Vec<_>>(),
    )
    .expect("the roster serializes");

    assert!(json.contains("\"has_invite\":true"));
    assert!(!json.contains("deadbeef"));
    assert!(!json.contains("token_hash"));
}

#[test]
fn health_json_carries_the_protocol_version_and_reads_older_servers() {
    let health = HealthDto {
        version: "0.1.0".to_owned(),
        protocol_version: PROTOCOL_VERSION,
        campaign_id: campaign_id(),
        campaign_name: "The Vault".to_owned(),
        clock: CampaignTime::from_seconds(300),
    };
    assert_eq!(
        serde_json::to_value(&health).expect("the DTO serializes"),
        json!({
            "version": "0.1.0",
            "protocol_version": PROTOCOL_VERSION,
            "campaign_id": campaign_id(),
            "campaign_name": "The Vault",
            "clock": 300
        })
    );

    let older: HealthDto = serde_json::from_value(json!({
        "version": "0.0.9",
        "campaign_id": campaign_id(),
        "campaign_name": "The Vault",
        "clock": 300
    }))
    .expect("a server without the field still deserializes");
    assert_eq!(older.protocol_version, 0);
}

fn look() -> ItemLook {
    ItemLook {
        name: "Plain ring".to_owned(),
        text: "It is warm.".to_owned(),
    }
}

#[test]
fn a_message_travels_as_a_command_an_event_and_a_page() {
    let (entity, player) = (entity_id(), PlayerId::new());
    let people = json!({"type": "people", "players": [player]});
    let table = json!({"type": "table"});
    for (voice, to, spoken) in [
        (json!({"type": "own"}), &table, Voice::Own),
        (
            json!({"type": "creature", "entity": entity}),
            &people,
            Voice::Creature { entity },
        ),
        (
            json!({"type": "name", "name": "A stranger"}),
            &people,
            Voice::Name {
                name: "A stranger".to_owned(),
            },
        ),
    ] {
        let wire = json!({"type": "say", "voice": voice, "to": to, "text": "Hm"});
        let command: CommandDto = serde_json::from_value(wire.clone()).expect("a command");
        assert_eq!(serde_json::to_value(&command).expect("serializes"), wire);
        assert_eq!(
            Command::try_from(command).expect("a known command"),
            Command::Say {
                voice: spoken,
                to: serde_json::from_value(to.clone()).expect("recipients"),
                text: "Hm".to_owned(),
            }
        );
    }

    let event = Event::ChatAppended {
        id: ChatMessageId::new(7),
    };
    assert_eq!(
        serde_json::to_value(EventDto::from(event)).expect("serializes"),
        json!({"type": "chat_appended", "id": 7})
    );

    let page = ChatPage {
        messages: vec![ChatMessageView {
            id: ChatMessageId::new(7),
            ts: UnixTime::from_seconds(5),
            clock_s: CampaignTime::from_seconds(60),
            by: player,
            speaker: None,
            to: Recipients::Table,
            text: "Hm".to_owned(),
        }],
        more: true,
    };
    let wire = serde_json::to_value(ChatPageDto::new(page, true)).expect("serializes");
    assert_eq!(
        wire,
        json!({
            "messages": [{
                "id": 7,
                "ts": 5,
                "clock_s": 60,
                "by": player,
                "to": {"type": "table"},
                "text": "Hm",
            }],
            "more": true,
            "inspected": true,
        })
    );
}
