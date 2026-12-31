//! Campaign files as each schema version wrote them (`fixtures/campaigns/`).
//!
//! The current version's bundle must equal what this build writes, so a change
//! to the stored shape cannot land unnoticed. Older bundles are never rewritten:
//! they are what a real campaign from that version looks like, and must load.

use std::{collections::BTreeSet, fs, path::PathBuf};

use localtt_adapter::store::{ExportBundle, MemoryStore, decode_bundle, import_into};
use localtt_core::{
    builders::literal::dice_pool,
    types::{
        Ability,
        AmountKind,
        AttachedFile,
        AttackKind,
        AttackQuality,
        Audience,
        CampaignTime,
        ChatMessage,
        ChatMessageId,
        D20Result,
        DamageType,
        Defences,
        EffectAmount,
        EffectCheck,
        EffectId,
        EffectStep,
        EffectTarget,
        EffectTargetId,
        FeedEntry,
        FeedEntryId,
        FeedPayload,
        FileId,
        PendingEffect,
        Recipients,
        SchemaVersion,
        Speaker,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::ports::store::{CampaignSnapshot, CampaignStore};
use localtt_integration::fixtures::{self, Party};

/// The fixed wall-clock stamp the fixture cast uses.
const FIXED_TIME: i64 = 1_750_000_000;

/// The bundle file inside each version directory.
const BUNDLE: &str = "party.json";

/// The committed fixture tree.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/campaigns")
}

/// The bundle of the schema version this build writes.
fn current_path() -> PathBuf {
    let SchemaVersion { major, minor } = SchemaVersion::CURRENT;
    root().join(format!("v{major}.{minor}")).join(BUNDLE)
}

/// The golden party as an export bundle.
fn party_bundle() -> ExportBundle {
    let mut party = fixtures::party();
    party.campaign.effects.push(fire_bolt(&party));
    party.campaign.players[1].agent = true;
    party.pc.body.defences = Defences {
        vulnerabilities: "thunder".to_owned(),
        resistances: "cold; slashing from nonmagical attacks".to_owned(),
        immunities: "poison".to_owned(),
        conditions: "poisoned, disease".to_owned(),
    };
    let portrait = AttachedFile {
        id: FileId::from_uuid(Uuid::from_u128(0xFACE)),
        name: "portrait.png".to_owned(),
        size: 2048,
    };
    party.pc.body.portrait = Some(portrait.id);
    party.pc.files.push(portrait);
    let mut entities = party.entities();
    entities.sort_by_key(localtt_core::types::AnyEntity::id);
    let snapshot = CampaignSnapshot {
        entities,
        chat: chat_of(&party),
        feed: vec![FeedEntry {
            id: FeedEntryId::new(1),
            ts: UnixTime::from_seconds(FIXED_TIME),
            clock_s: CampaignTime::from_seconds(0),
            actor: Some(party.dm),
            entity: None,
            audience: Audience::Public,
            payload: FeedPayload::Hint {
                text: "The party enters the vault.".to_owned(),
            },
        }],
        campaign: party.campaign,
    };
    ExportBundle::from_snapshot(&snapshot, UnixTime::from_seconds(FIXED_TIME))
}

/// A line of the DM to the table and a whisper of the character to the DM.
fn chat_of(party: &Party) -> Vec<ChatMessage> {
    let message = |id, by, speaker, to, text: &str| ChatMessage {
        id: ChatMessageId::new(id),
        ts: UnixTime::from_seconds(FIXED_TIME),
        clock_s: CampaignTime::from_seconds(0),
        by,
        speaker,
        to,
        text: text.to_owned(),
    };
    let stranger = Speaker {
        entity: None,
        name: "A hooded stranger".to_owned(),
    };
    let aria = Speaker {
        entity: Some(party.pc.id),
        name: party.pc.name.clone(),
    };
    let to_the_dm = Recipients::People {
        players: BTreeSet::from([party.dm]),
    };
    vec![
        message(1, party.dm, Some(stranger), Recipients::Table, "Turn back."),
        message(2, party.player, Some(aria), to_the_dm, "I know that voice."),
        message(3, party.player, None, Recipients::Table, "Back in five."),
    ]
}

/// An attack of the DM on the character that waits for the verdict.
fn fire_bolt(party: &Party) -> PendingEffect {
    PendingEffect {
        id: EffectId::from_uuid(Uuid::from_u128(0xEF)),
        by: party.dm,
        entity: None,
        name: "Fire Bolt".to_owned(),
        qualities: BTreeSet::from([AttackQuality::Magical]),
        audience: Audience::Public,
        step: EffectStep {
            check: EffectCheck::Attack {
                kind: AttackKind::Spell,
                bonus: 5,
                ammunition: None,
            },
            amounts: vec![EffectAmount {
                kind: AmountKind::Damage,
                damage_type: Some(DamageType::Fire),
                dice: dice_pool(1, 10),
            }],
            exhaustion: 0,
            everybody: false,
        },
        further: vec![EffectStep {
            check: EffectCheck::Save {
                ability: Ability::Constitution,
                dc: 11,
                half: false,
            },
            amounts: Vec::new(),
            exhaustion: 1,
            everybody: true,
        }],
        shared: None,
        targets: vec![EffectTarget {
            id: EffectTargetId::from_uuid(Uuid::from_u128(0xEF1)),
            entity: party.pc.id,
            roll: Some(D20Result {
                total: 17,
                natural: Some(12),
            }),
            landed: None,
            amounts: None,
        }],
    }
}

/// The bundle text as committed: indented, with a final newline.
fn render(bundle: &ExportBundle) -> String {
    let mut text = serde_json::to_string_pretty(bundle).expect("a bundle serializes");
    text.push('\n');
    text
}

#[test]
fn the_current_fixture_is_what_this_build_writes() {
    let path = current_path();

    let committed = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; after a schema version bump, run `just campaign-fixture`",
            path.display()
        )
    });

    assert!(
        committed == render(&party_bundle()),
        "{} differs from what this build writes; see fixtures/campaigns/README.md",
        path.display()
    );
}

#[test]
fn every_committed_version_loads() {
    let mut versions = 0;
    for entry in fs::read_dir(root()).expect("the fixture tree is listable") {
        let directory = entry.expect("entries are readable").path();
        if !directory.is_dir() {
            continue;
        }
        let path = directory.join(BUNDLE);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));

        let bundle =
            decode_bundle(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut store = MemoryStore::new();
        import_into(&mut store, &bundle).expect("an empty store takes the bundle");
        let loaded = store.load().expect("the campaign was just imported");

        assert_eq!(loaded.campaign.schema_version, SchemaVersion::CURRENT);
        assert_eq!(loaded.campaign, bundle.campaign);
        assert_eq!(loaded.entities, bundle.entities);
        assert_eq!(loaded.feed, bundle.feed);
        assert_eq!(loaded.chat, bundle.chat);
        versions += 1;
    }
    assert!(versions > 0, "at least one version is committed");
}

#[test]
#[ignore = "writes the current version's fixture; run through `just campaign-fixture`"]
fn write_the_current_fixture() {
    let path = current_path();
    fs::create_dir_all(path.parent().expect("the bundle has a directory"))
        .expect("the version directory is creatable");
    fs::write(&path, render(&party_bundle())).expect("the bundle is writable");
}
