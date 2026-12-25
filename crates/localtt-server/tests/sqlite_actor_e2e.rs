//! End-to-end coverage for the SQLite store behind the actor.

use std::sync::Arc;

use localtt_adapter::{reference::FixtureSource, store::SqliteStore};
use localtt_engine::{commands::Command, ports::store::CampaignStore};
use localtt_server::compose::{CreateCampaign, SessionOptions, open_session};
use tempfile::TempDir;

#[tokio::test]
async fn the_sqlite_store_commits_through_the_actor_and_reopens() {
    let directory = TempDir::new().expect("a temporary directory");
    let path = directory.path().join("campaign.sqlite");
    let session = open_session(
        SessionOptions::new()
            .data(directory.path())
            .campaign(&path)
            .backup(false)
            .create(CreateCampaign::new("Actor campaign", "DM"))
            .content(Arc::new(FixtureSource::new())),
    )
    .expect("the campaign is created and the actor starts");
    let app = session.app().clone();

    app.execute(session.actor(), Command::AdvanceClock { by_seconds: 3_600 })
        .await
        .expect("the DM advances the clock");
    app.save().await.expect("the WAL checkpoints");
    app.shutdown().await.expect("the actor stops");
    drop(session);

    let reopened = SqliteStore::open(&path).expect("the write reopens");
    let snapshot = CampaignStore::load(&reopened).expect("the campaign is durable");
    assert_eq!(snapshot.campaign.clock.now_s.seconds(), 3_600);
}
