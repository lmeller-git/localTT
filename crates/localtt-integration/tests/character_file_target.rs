//! Characters leave one campaign as a PDF and arrive in another.

mod choices;

use choices::{ALL_SKILLS, complete, level_in, shipped};
use localtt_adapter::{
    character::{CharacterFile, ReadCharacter},
    pdf::PdfFile,
    reference::IndexedSources,
    store::MemoryStore,
};
use localtt_core::{
    builders::CampaignBuilder,
    types::{
        Abilities,
        AnyEntity,
        Campaign,
        DiceResult,
        PlayerId,
        RefOrText,
        StatblockEntity,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    commands::{Command, CommandEnv},
    content::ReferenceSource,
    creation::{NewCharacter, create},
    dice::RollPlan,
    error::EngineError,
    import::{Carried, take_character},
    ports::store::{CampaignSnapshot, CampaignStore, StatePatch},
    state::LoadedCampaign,
    testing::BoundExecutor,
    transfer::{LeftOut, export_character},
};
use localtt_integration::fixtures::{
    golden_fighter,
    golden_multiclass,
    golden_warlock,
    golden_wizard,
    party,
};

struct Env(IndexedSources);

impl CommandEnv for Env {
    fn now(&self) -> UnixTime {
        UnixTime::from_seconds(1_750_000_000)
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &self.0
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "an import needs no dice".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// A campaign with one player.
fn table() -> (Campaign, PlayerId) {
    let mut builder = CampaignBuilder::new("Table");
    builder.dm("DM");
    let player = builder.player("Player");
    (builder.build(), player)
}

fn holding(campaign: &Campaign, entities: Vec<AnyEntity>) -> LoadedCampaign {
    LoadedCampaign::from_snapshot(CampaignSnapshot {
        campaign: campaign.clone(),
        entities,
        feed: Vec::new(),
    })
}

/// Sends a character through a PDF into an empty campaign, and gives it as it
/// is there with what stayed behind.
fn travel(character: &StatblockEntity, home: &Campaign) -> (StatblockEntity, LeftOut) {
    let state = holding(home, vec![AnyEntity::from(character.clone())]);
    let export = export_character(&state, character.id, character.owner).expect("the owner may");
    let now = UnixTime::from_seconds(1_750_000_000);
    let pdf = CharacterFile::from_campaign(export.character, home.id, now)
        .to_pdf(&shipped())
        .expect("the reference works");

    let pdf = PdfFile::read(&pdf).expect("the export is a PDF");
    let read = CharacterFile::from_pdf(&pdf).expect("the data is whole");
    let ReadCharacter { file, newer } = read.expect("the PDF carries a character");
    assert_eq!(file.shared_with(home.id), Some(file.character()));

    let (campaign, player) = table();
    let env = Env(shipped());
    let carried = Carried { newer };
    let imported = take_character(file.into_character(), carried, player, None, &env.0)
        .expect("it is a player character");
    let id = imported.sheet.id;
    let mut store = MemoryStore::new();
    store
        .apply(&StatePatch {
            campaign: Some(&campaign),
            upserts: Vec::new(),
            removals: Vec::new(),
            feed_appends: Vec::new(),
            feed_keep_from: None,
        })
        .expect("an empty store takes a campaign");
    let state = Box::new(holding(&campaign, Vec::new()));
    let mut executor = BoundExecutor::new(state, &mut store, Box::new(env));
    executor
        .execute_as(
            player,
            &Command::ImportCharacter {
                character: Box::new(imported.sheet),
            },
        )
        .expect("the player may bring it");
    let arrived = executor.state().entity(id).expect("the state answers");
    match arrived {
        Some(AnyEntity::Statblock(sheet)) => {
            assert_eq!(sheet.owner, player);
            (sheet, export.left_out)
        }
        other => panic!("the character is a sheet, got {other:?}"),
    }
}

#[test]
fn every_golden_character_survives_the_journey() {
    let party = party();
    let owner = party.player;
    for character in [
        golden_wizard(owner),
        golden_fighter(owner),
        golden_warlock(owner),
        golden_multiclass(owner),
    ] {
        let (arrived, left_out) = travel(&character, &party.campaign);

        // Only Lyra's Hex ends at a time of the clock she leaves.
        let mut expected = character.clone();
        let effects = std::mem::take(&mut expected.body.statuses);
        assert_eq!(arrived.body, expected.body, "{}", character.name);
        assert_eq!(
            (arrived.id, arrived.name, arrived.ruleset),
            (character.id, character.name, character.ruleset)
        );
        let names: Vec<String> = effects.into_iter().map(|status| status.name).collect();
        assert_eq!(left_out.effects, names);
    }
}

#[test]
fn a_new_character_of_every_class_survives_the_journey() {
    let source = shipped();
    let (home, owner) = table();
    for class in [
        "Barbarian",
        "Bard",
        "Cleric",
        "Druid",
        "Fighter",
        "Monk",
        "Paladin",
        "Ranger",
        "Rogue",
        "Sorcerer",
        "Warlock",
        "Wizard",
    ] {
        let mut choices = NewCharacter {
            name: class.to_owned(),
            scores: Abilities::all(14),
            race: Some(RefOrText::Text("Half-Elf".to_owned())),
            class: Some(level_in(class)),
            skills: ALL_SKILLS.into_iter().take(2).collect(),
            ..NewCharacter::default()
        };
        let open = create(&choices, owner, false, &source).expect("the draft is made");
        let plan = open.plan.class.expect("there is a class");
        choices.class = Some(complete(&open.sheet, &plan, &source, level_in(class)));
        let made = create(&choices, owner, false, &source).expect("the character is made");
        assert!(!made.sheet.body.features.is_empty(), "{class}");

        let (arrived, left_out) = travel(&made.sheet, &home);

        assert_eq!(arrived.body, made.sheet.body, "{class}");
        assert_eq!(left_out, LeftOut::default());
    }
}
