//! A table for the tests of the tools.

use std::sync::Arc;

use localtt_adapter::{reference::FixtureSource, rng::ChaChaRng, store::SqliteStore};
use localtt_core::{
    builders::{CampaignBuilder, StatblockBuilder},
    types::{Abilities, AnyEntity, EntityId, EntityKind, PlayerId, Role, TokenHash},
};
use localtt_engine::{
    commands::Command,
    ports::{
        rng::Rng,
        store::{CampaignStore, StatePatch},
    },
};
use rmcp::handler::server::router::tool::ToolRouter;

use super::{CallLog, Seat, Table, news::Memory};
use crate::{app::AppHandle, compose::ServerEnv, identity::VerifiedSnapshot};

pub(super) struct Scene {
    pub(super) table: Table,
    pub(super) dm: PlayerId,
    pub(super) seat: Seat,
    pub(super) aria: EntityId,
    _files: tempfile::TempDir,
}

impl Scene {
    /// A table with Aria, whom the agent plays at 5 of 20 hit points.
    pub(super) async fn set() -> Self {
        Self::with_dice(Box::new(ChaChaRng::from_seed([7; 32])), 5).await
    }

    /// The same table with dice of its own, and with Aria at `hp`.
    pub(super) async fn with_dice(dice: Box<dyn Rng>, hp: i32) -> Self {
        let mut builder = CampaignBuilder::new("The vault");
        let (dm, me) = (builder.dm("Dana"), builder.player("The house"));
        let campaign = builder.build();
        let mut sheet = StatblockBuilder::character();
        sheet.abilities(Abilities::all(10)).hp(20, hp);
        let aria = sheet
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", me)
            .expect("abilities and hit points are set");
        let id = aria.id;
        let aria = AnyEntity::from(aria);
        let files = tempfile::tempdir().expect("a directory");
        let store = SqliteStore::open(&files.path().join("vault.db"));
        let mut store = store.expect("a new store");
        let patch = StatePatch {
            campaign: Some(&campaign),
            upserts: vec![&aria],
            ..StatePatch::default()
        };
        CampaignStore::apply(&mut store, &patch).expect("a valid patch");
        let snapshot = CampaignStore::load(&store).expect("it loads");
        let content = Arc::new(FixtureSource::new());
        let app = AppHandle::start(
            store,
            VerifiedSnapshot::new(snapshot).expect("a roster"),
            Box::new(ServerEnv::with_rng(content.clone(), dice)),
            content,
        );
        let scene = Self {
            table: Table {
                app: app.expect("the actor starts"),
                calls: CallLog::new(false),
                memory: Memory::default(),
                tools: ToolRouter::new(),
            },
            dm,
            seat: Seat {
                id: me,
                role: Role::Player,
                token_hash: TokenHash::parse("ab").expect("a digest"),
            },
            aria: id,
            _files: files,
        };
        scene.table.meet(&scene.seat).await.expect("a member");
        scene
    }

    pub(super) async fn run(&self, actor: PlayerId, command: Command) {
        let done = self.table.app.execute(actor, command).await;
        done.expect("the command is allowed");
    }

    /// A creature of the DM.
    pub(super) async fn creature(&self, name: &str) -> EntityId {
        let id = EntityId::new();
        let mut sheet = StatblockBuilder::character();
        sheet.abilities(Abilities::all(10)).hp(7, 7);
        let creature = sheet.build_entity(EntityKind::Npc, id, name, self.dm);
        let creature = creature.expect("abilities and hit points are set");
        let entity = Box::new(AnyEntity::from(creature));
        self.run(self.dm, Command::CreateEntity { entity }).await;
        id
    }

    /// What the seat is told now, and whether that ends a wait.
    pub(super) async fn hear(&self) -> (Vec<String>, bool) {
        let news = self.table.news(&self.seat).await.expect("a member");
        let heard = (news.lines.clone(), news.matters);
        self.table.memory.has_heard(&self.seat, news);
        heard
    }
}
