//! Campaign files as each schema version wrote them (`fixtures/campaigns/`).
//!
//! The current version's bundle must equal what this build writes, so a change
//! to the stored shape cannot land unnoticed. Older bundles are never rewritten:
//! they are what a real campaign from that version looks like, and must load.

use std::{fs, path::PathBuf};

use localtt_adapter::store::{ExportBundle, MemoryStore, decode_bundle, import_into};
use localtt_core::types::{
    Audience,
    CampaignTime,
    FeedEntry,
    FeedEntryId,
    FeedPayload,
    SchemaVersion,
    UnixTime,
};
use localtt_engine::ports::store::{CampaignSnapshot, CampaignStore};
use localtt_integration::fixtures;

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
    let party = fixtures::party();
    let mut entities = party.entities();
    entities.sort_by_key(localtt_core::types::AnyEntity::id);
    let snapshot = CampaignSnapshot {
        entities,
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
