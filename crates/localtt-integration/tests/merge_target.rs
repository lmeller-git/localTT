//! A character is changed in a campaign and outside it, and comes back.

mod choices;

use std::{collections::BTreeSet, sync::LazyLock};

use choices::{complete, level_in, shipped};
use localtt_adapter::{
    character::{CharacterFile, ReadCharacter},
    pdf::PdfFile,
    reference::IndexedSources,
    store::MemoryStore,
};
use localtt_core::types::{
    AnyEntity,
    Campaign,
    CampaignTime,
    Coins,
    DiceResult,
    EntityId,
    Formula,
    InitiativeEntry,
    InventoryEntryId,
    PlayerId,
    Recharge,
    ResourceId,
    ResourceKind,
    SpellEntryId,
    StatblockEntity,
    TurnUse,
    UnixTime,
    Uuid,
};
use localtt_engine::{
    commands::{Command, CommandEnv},
    content::ReferenceSource,
    dice::RollPlan,
    error::EngineError,
    level_up::LevelUp,
    merge::{CharacterUpdate, MergeChoices, MergePlan, Part},
    ports::store::{CampaignSnapshot, CampaignStore, StatePatch},
    services::{level_up_draft, update_plan, update_target},
    state::LoadedCampaign,
    testing::BoundExecutor,
    transfer::{copy_of, export_character},
};
use localtt_integration::fixtures::{
    golden_fighter,
    golden_multiclass,
    golden_warlock,
    golden_wizard,
    party,
};
use proptest::prelude::*;

/// Loading it takes longer than a merge.
static REFERENCE: LazyLock<IndexedSources> = LazyLock::new(shipped);

struct Env;

impl CommandEnv for Env {
    fn now(&self) -> UnixTime {
        now()
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &*REFERENCE
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "an update needs no dice".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

fn now() -> UnixTime {
    UnixTime::from_seconds(1_750_000_000)
}

fn holding(campaign: &Campaign, sheet: &StatblockEntity) -> LoadedCampaign {
    LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign: campaign.clone(),
        entities: vec![AnyEntity::from(sheet.clone())],
        feed: Vec::new(),
        chat: Vec::new(),
    })
}

/// Runs a command of the owner, and gives the campaign and the sheet after it.
fn run(
    campaign: &Campaign,
    sheet: &StatblockEntity,
    command: &Command,
) -> Result<(Campaign, StatblockEntity), EngineError> {
    let entity = AnyEntity::from(sheet.clone());
    let mut store = MemoryStore::new();
    store
        .apply(&StatePatch {
            campaign: Some(campaign),
            upserts: vec![&entity],
            ..StatePatch::default()
        })
        .expect("an empty store takes a campaign");
    let state = Box::new(holding(campaign, sheet));
    let mut executor = BoundExecutor::new(state, &mut store, Box::new(Env));
    executor.execute_as(sheet.owner, command)?;
    let campaign = executor.state().campaign().clone();
    match executor.state().entity(sheet.id) {
        Ok(Some(AnyEntity::Statblock(sheet))) => Ok((campaign, sheet)),
        other => panic!("the character is a sheet, got {other:?}"),
    }
}

/// Writes the file as a PDF and reads it again.
fn print(file: &CharacterFile) -> CharacterFile {
    let pdf = file.to_pdf(&*REFERENCE).expect("the reference works");
    let pdf = PdfFile::read(&pdf).expect("this is a PDF");
    let read = CharacterFile::from_pdf(&pdf).expect("the data is whole");
    let ReadCharacter { file, .. } = read.expect("the PDF carries a character");
    file
}

/// One more level with everything chosen.
fn next_level(sheet: &StatblockEntity, class: &str) -> LevelUp {
    let mut choices = level_in(class);
    for _ in 0..4 {
        let plan = level_up_draft(sheet, &choices, &*REFERENCE, CampaignTime::from_seconds(0))
            .expect("the plan is made");
        if plan.missing.is_empty() {
            break;
        }
        choices = complete(sheet, &plan, &REFERENCE, choices);
    }
    choices
}

fn level_up(campaign: &Campaign, sheet: &StatblockEntity, class: &str) -> StatblockEntity {
    let command = Command::LevelUp {
        entity: sheet.id,
        choices: Box::new(next_level(sheet, class)),
        expected_rev: None,
    };
    run(campaign, sheet, &command)
        .expect("the level is added")
        .1
}

fn update(sheet: &StatblockEntity, update: &CharacterUpdate) -> Command {
    Command::UpdateCharacter {
        entity: sheet.id,
        update: Box::new(update.clone()),
        backup: None,
        expected_rev: sheet.rev,
    }
}

#[test]
fn a_level_from_outside_comes_into_a_running_campaign() {
    // Arrange: the character leaves, and the campaign plays on.
    let mut party = party();
    let start = party.pc.clone();
    let id = start.id;
    party.campaign.initiative.entries = vec![InitiativeEntry {
        entity: id,
        name: start.name.clone(),
        owner: start.owner,
        value: 12,
        hidden: false,
        turn: TurnUse::default(),
    }];
    let campaign = party.campaign;
    let export =
        export_character(&holding(&campaign, &start), id, start.owner).expect("the owner exports");
    let file = print(&CharacterFile::from_campaign(
        export.character,
        campaign.id,
        now(),
    ));
    let (_, hurt) = run(
        &campaign,
        &start,
        &Command::ApplyDamage {
            entity: id,
            amount: 5,
            expected_rev: None,
        },
    )
    .expect("the owner may");

    // Outside, a copy gets a level and another name.
    let mut outside = file.character().clone();
    outside.owner = start.owner;
    outside = level_up(&campaign, &outside, "Wizard");
    outside = copy_of(outside, EntityId::new());
    outside.name = "Lyra the Wise".to_owned();
    let file = print(&file.changed(outside.clone(), now()));

    // Act
    let request = CharacterUpdate {
        character: file.character().clone(),
        shared: file.shared_with(campaign.id).cloned(),
        choices: MergeChoices::default(),
    };
    let state = holding(&campaign, &hurt);
    assert_eq!(
        update_target(&state, &request.character, hurt.owner),
        Some(id)
    );
    let preview =
        update_plan(&state, &*REFERENCE, id, &request, hurt.owner).expect("the owner may");
    let (after, merged) = run(&campaign, &hurt, &update(&hurt, &request)).expect("it fits");

    // Assert
    assert!(preview.questions.is_empty(), "{:?}", preview.questions);
    for part in [Part::Name, Part::Classes, Part::HitPointMaximum] {
        assert!(preview.taken.contains(&part), "{part:?}");
    }
    assert_eq!(
        (merged.id, merged.origin, merged.rev),
        (id, start.origin, hurt.rev + 1)
    );
    assert_eq!(merged.body.levels, outside.body.levels);
    assert_eq!(merged.body.features, outside.body.features);
    assert_eq!(merged.body.spellcasting, outside.body.spellcasting);
    assert_eq!(merged.body.hp.max, outside.body.hp.max);
    assert_eq!(merged.body.hp.current, hurt.body.hp.current);
    assert_eq!(merged.body.statuses, hurt.body.statuses);
    assert_eq!(after.initiative.entries[0].name, "Lyra the Wise");

    // The same file again brings nothing, and an old view is refused.
    let (_, again) = run(&campaign, &merged, &update(&merged, &request)).expect("it fits");
    assert_eq!(again, merged);
    assert!(matches!(
        run(&campaign, &merged, &update(&hurt, &request)),
        Err(EngineError::Conflict { .. })
    ));
}

#[test]
fn a_tracker_the_file_does_not_know_follows_the_new_level() {
    // The first slot is spent after the file was made, which starts a tracker.
    let party = party();
    let mut start = golden_wizard(party.player);
    start.body.resources.clear();
    let mut ours = start.clone();
    let spent = Command::AddResource {
        entity: ours.id,
        name: "Level 3".to_owned(),
        kind: ResourceKind::SpellSlot { level: 3 },
        max: Formula::Const(2),
        current: Some(1),
        recharge: Recharge::Long,
        expected_rev: None,
    };
    ours = run(&party.campaign, &ours, &spent)
        .expect("the owner may")
        .1;
    let outside = level_up(&party.campaign, &start, "Wizard");

    let request = CharacterUpdate {
        character: outside,
        shared: Some(start),
        choices: MergeChoices::default(),
    };
    let (_, merged) = run(&party.campaign, &ours, &update(&ours, &request)).expect("it fits");

    let slots = &merged.body.resources[0];
    assert_eq!((&slots.max, slots.current), (&Formula::Const(3), 2));
}

/// Changes one thing; which one depends on `pick`.
fn change(sheet: &mut StatblockEntity, pick: u8, value: u8) {
    let number = i32::from(value);
    let body = &mut sheet.body;
    match pick % 14 {
        0 => sheet.name = format!("Name {value}"),
        1 => {
            body.coins = Coins {
                gp: number,
                ..Coins::default()
            }
        }
        2 => body.abilities.strength = 8 + number,
        3 => body.hp.max = 10 + number,
        4 => body.biography.age = value.to_string(),
        5 => body
            .levels
            .iter_mut()
            .take(1)
            .for_each(|line| line.level = 1 + number),
        6 => body.inventory.truncate(usize::from(value)),
        7 => body
            .inventory
            .iter_mut()
            .take(1)
            .for_each(|item| item.qty = number),
        8 => {
            if let Some(mut twin) = body.inventory.first().cloned() {
                twin.id = InventoryEntryId::new();
                body.inventory.push(twin);
            }
        }
        9 => body.spellcasting.truncate(usize::from(value)),
        10 => {
            for block in &mut body.spellcasting {
                if let Some(mut twin) = block.spells.first().cloned() {
                    twin.id = SpellEntryId::new();
                    twin.name = format!("Spell {value}");
                    twin.reference = None;
                    block.spells.push(twin);
                }
            }
        }
        11 => body.features.truncate(usize::from(value)),
        12 => {
            for resource in &mut body.resources {
                resource.id = ResourceId::new();
                resource.max = Formula::Const(number);
            }
        }
        _ => body.hp.current = number,
    }
}

fn starts() -> Vec<StatblockEntity> {
    let owner = PlayerId::new();
    vec![
        golden_wizard(owner),
        golden_fighter(owner),
        golden_warlock(owner),
        golden_multiclass(owner),
    ]
}

/// Previews a merge and does it.
fn merge(ours: &StatblockEntity, request: &CharacterUpdate) -> (StatblockEntity, MergePlan) {
    let campaign = party().campaign;
    let mut ours = ours.clone();
    ours.owner = campaign.players[0].id;
    let state = holding(&campaign, &ours);
    let plan = update_plan(&state, &*REFERENCE, ours.id, request, ours.owner).expect("it fits");
    let merged = run(&campaign, &ours, &update(&ours, request))
        .expect("it fits")
        .1;
    (merged, plan)
}

/// Everything on the sheet that a file can change, with the same order.
fn compared(sheet: &StatblockEntity) -> (String, String) {
    let mut body = sheet.body.clone();
    body.hp.current = 0;
    body.statuses.clear();
    for resource in &mut body.resources {
        resource.current = 0;
    }
    body.inventory.sort_by_key(|entry| entry.id);
    body.features.sort_by_key(|entry| entry.id);
    body.resources.sort_by_key(|entry| entry.id);
    body.spellcasting.sort_by_key(|entry| entry.id);
    for block in &mut body.spellcasting {
        block.spells.sort_by_key(|entry| entry.id);
    }
    (sheet.name.clone(), format!("{body:?}"))
}

fn changes() -> impl Strategy<Value = Vec<(u8, u8)>> {
    prop::collection::vec((any::<u8>(), 1u8..8), 0..6)
}

proptest! {
    #[test]
    fn a_merge_loses_nothing_and_settles(
        start in 0usize..4,
        here in changes(),
        there in changes(),
        with_shared in any::<bool>(),
    ) {
        let start = starts().swap_remove(start);
        let mut ours = start.clone();
        for (pick, value) in &here {
            change(&mut ours, *pick, *value);
        }
        let mut file = start.clone();
        for (pick, value) in &there {
            change(&mut file, *pick, *value);
        }
        let request = |choices| CharacterUpdate {
            character: file.clone(),
            shared: with_shared.then(|| start.clone()),
            choices,
        };

        let (undecided, first) = merge(&ours, &request(MergeChoices::default()));
        if here.is_empty() && with_shared {
            prop_assert!(first.questions.is_empty());
            prop_assert_eq!(compared(&undecided), compared(&first.file));
        }
        if there.is_empty() && with_shared {
            prop_assert_eq!(compared(&undecided), compared(&ours));
        }
        if !with_shared {
            prop_assert!(first.taken.is_empty());
            prop_assert_eq!(compared(&undecided), compared(&ours));
        }

        // The answers change the sheet and not the questions.
        let all: BTreeSet<Part> = first.questions.clone();
        let answers = MergeChoices { everything: false, from_file: all };
        let (decided, second) = merge(&ours, &request(answers.clone()));
        prop_assert_eq!(&first, &second);
        if !with_shared {
            prop_assert_eq!(compared(&decided), compared(&first.file));
        }

        let everything = MergeChoices { everything: true, from_file: BTreeSet::new() };
        let (whole, _) = merge(&ours, &request(everything));
        prop_assert_eq!(compared(&whole), compared(&first.file));

        for merged in [undecided, decided, whole] {
            // Once merged, the file brings nothing without a question.
            let (settled, plan) = merge(&merged, &request(MergeChoices::default()));
            prop_assert!(plan.taken.is_empty(), "{:?}", plan.taken);
            prop_assert_eq!(compared(&settled), compared(&merged));
            let items: BTreeSet<_> = merged.body.inventory.iter().map(|entry| entry.id).collect();
            prop_assert_eq!(items.len(), merged.body.inventory.len());
        }
    }
}
