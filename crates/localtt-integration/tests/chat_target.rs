//! Target test for the chat (`ENG-109`), as a client uses it.
//!
//! People talk as themselves or in character, to the table or to somebody. A
//! whisper reaches whom it names and nobody else, not even the DM, unless the
//! chat is inspected.

use std::collections::BTreeSet;

use localtt_adapter::store::memory::MemoryStore;
use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        AnyEntity,
        ChatMessageId,
        DiceResult,
        Entity,
        EntityId,
        EntityKind,
        Player,
        PlayerId,
        Recipients,
        Role,
        UnixTime,
        Uuid,
    },
};
use localtt_engine::{
    chat::{ChatCursor, ChatMessageView, ChatPage, MAX_MESSAGE, MESSAGES_KEPT},
    commands::{Command, CommandEnv, Event, Voice},
    content::{EmptyReference, ReferenceSource},
    dice::RollPlan,
    error::EngineError,
    ports::store::{CampaignStore, StatePatch},
    services,
    state::LoadedCampaign,
    testing::BoundExecutor,
};
use localtt_integration::fixtures;

fn now() -> UnixTime {
    UnixTime::from_seconds(1_750_000_000)
}

/// Talking needs a clock and nothing else.
struct QuietEnv;

impl CommandEnv for QuietEnv {
    fn now(&self) -> UnixTime {
        now()
    }

    fn reference(&self) -> &dyn ReferenceSource {
        &EmptyReference
    }

    fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
        Err(EngineError::Environment {
            reason: "nobody rolls here".to_owned(),
        })
    }

    fn new_uuid(&mut self) -> Uuid {
        Uuid::now_v7()
    }
}

/// Who sits at the table.
#[derive(Clone, Copy)]
struct Cast {
    dm: PlayerId,
    alex: PlayerId,
    bea: PlayerId,
    /// The seat of an agent, which owns the innkeeper.
    agent: PlayerId,
    /// The character of Alex.
    aria: EntityId,
    /// The innkeeper.
    grim: EntityId,
    /// A note of the DM.
    note: EntityId,
}

fn seat(name: &str) -> Player {
    Player {
        id: PlayerId::new(),
        display_name: name.to_owned(),
        role: Role::Player,
        agent: false,
        token_hash: None,
        created_at: now(),
        last_seen: None,
    }
}

fn innkeeper(owner: PlayerId) -> AnyEntity {
    let mut body = StatblockBuilder::character();
    body.abilities(Abilities::all(10)).hp(8, 8);
    let body = body.build().expect("abilities and hit points are set");
    let grim = Entity::builder(EntityKind::Npc, EntityId::new(), "Grim", owner, body);
    AnyEntity::from(grim.build().expect("an NPC has a statblock"))
}

/// A table with a DM, two players and an agent.
fn table() -> (Cast, MemoryStore) {
    let mut party = fixtures::party();
    let (bea, agent) = (seat("Bea"), seat("Grim's player"));
    let grim = innkeeper(agent.id);
    let cast = Cast {
        dm: party.dm,
        alex: party.player,
        bea: bea.id,
        agent: agent.id,
        aria: party.pc.id,
        grim: grim.id(),
        note: party.note.id,
    };
    party.campaign.players.extend([bea, agent]);
    let mut entities = party.entities();
    entities.push(grim);
    entities.sort_by_key(AnyEntity::id);

    let mut store = MemoryStore::new();
    store
        .apply(&StatePatch {
            campaign: Some(&party.campaign),
            upserts: entities.iter().collect(),
            ..StatePatch::default()
        })
        .expect("a fresh store accepts the seed");
    (cast, store)
}

struct Talk<'a>(BoundExecutor<'a>);

impl<'a> Talk<'a> {
    /// Sits down at the table as the store has it, so calling it again is a restart.
    fn open(store: &'a mut MemoryStore) -> Self {
        let state = LoadedCampaign::from_snapshot(store.load().expect("the store has a campaign"));
        Self(BoundExecutor::new(
            Box::new(state),
            store,
            Box::new(QuietEnv),
        ))
    }

    fn say(
        &mut self,
        actor: PlayerId,
        voice: Voice,
        to: Recipients,
        text: &str,
    ) -> Result<ChatMessageId, EngineError> {
        let command = Command::Say {
            voice,
            to,
            text: text.to_owned(),
        };
        let executed = self.0.execute_as(actor, &command)?;
        let [Event::ChatAppended { id }] = executed.events.as_slice() else {
            panic!("a message is the only thing that happens");
        };
        Ok(*id)
    }

    fn latest(&self, viewer: PlayerId) -> Vec<ChatMessageView> {
        self.page(viewer, ChatCursor::Latest, 100).messages
    }

    fn page(&self, viewer: PlayerId, cursor: ChatCursor, limit: usize) -> ChatPage {
        services::chat_page(self.0.state(), viewer, cursor, limit)
    }
}

fn whisper(to: &[PlayerId]) -> Recipients {
    Recipients::People {
        players: to.iter().copied().collect(),
    }
}

fn texts(messages: &[ChatMessageView]) -> Vec<&str> {
    messages
        .iter()
        .map(|message| message.text.as_str())
        .collect()
}

#[test]
fn everyone_hears_what_is_said_to_the_table() {
    let (cast, mut store) = table();
    let mut talk = Talk::open(&mut store);

    talk.say(
        cast.dm,
        Voice::Own,
        Recipients::Table,
        "You enter the Gilded Goose.",
    )
    .expect("the DM narrates");
    let aria = Voice::Creature { entity: cast.aria };
    talk.say(cast.alex, aria, Recipients::Table, "Two ales, please!")
        .expect("Alex plays Aria");
    let stranger = Voice::Name {
        name: "A hooded stranger".to_owned(),
    };
    talk.say(cast.dm, stranger, Recipients::Table, "Make it three.")
        .expect("the DM speaks for anybody");

    for viewer in [cast.dm, cast.alex, cast.bea, cast.agent] {
        let heard = talk.latest(viewer);
        assert_eq!(
            texts(&heard),
            [
                "You enter the Gilded Goose.",
                "Two ales, please!",
                "Make it three."
            ]
        );
        // Who typed it is always there, so nobody passes for somebody else.
        assert_eq!(
            heard.iter().map(|message| message.by).collect::<Vec<_>>(),
            [cast.dm, cast.alex, cast.dm]
        );
        assert_eq!(heard[0].speaker, None);
        let aria = heard[1].speaker.as_ref().expect("in character");
        assert_eq!((aria.entity, aria.name.as_str()), (Some(cast.aria), "Aria"));
        let stranger = heard[2].speaker.as_ref().expect("in character");
        assert_eq!(
            (stranger.entity, stranger.name.as_str()),
            (None, "A hooded stranger")
        );
    }
    assert!(talk.latest(PlayerId::new()).is_empty());
}

#[test]
fn a_whisper_reaches_whom_it_names_and_an_inspection() {
    let (cast, mut store) = table();
    let mut talk = Talk::open(&mut store);

    let aria = Voice::Creature { entity: cast.aria };
    talk.say(
        cast.alex,
        aria,
        whisper(&[cast.agent]),
        "Who is the stranger?",
    )
    .expect("Alex whispers to the innkeeper");
    let grim = Voice::Creature { entity: cast.grim };
    talk.say(cast.agent, grim, whisper(&[cast.alex]), "Trouble.")
        .expect("the innkeeper answers");

    for viewer in [cast.alex, cast.agent] {
        assert_eq!(
            texts(&talk.latest(viewer)),
            ["Who is the stranger?", "Trouble."]
        );
    }
    assert_eq!(
        talk.latest(cast.agent)[0].to,
        Recipients::People {
            players: BTreeSet::from([cast.agent]),
        }
    );
    assert!(talk.latest(cast.bea).is_empty());
    assert!(talk.latest(cast.dm).is_empty(), "the DM is not named");

    let everything = services::inspect_chat(talk.0.state(), cast.dm, ChatCursor::Latest, 100)
        .expect("the DM may debug");
    assert_eq!(
        texts(&everything.messages),
        ["Who is the stranger?", "Trouble."]
    );
    assert!(matches!(
        services::inspect_chat(talk.0.state(), cast.bea, ChatCursor::Latest, 100),
        Err(EngineError::Unauthorized { .. })
    ));
}

#[test]
fn a_refused_message_is_not_kept() {
    let (cast, mut store) = table();
    let mut talk = Talk::open(&mut store);
    let grim = || Voice::Creature { entity: cast.grim };
    let named = || Voice::Name {
        name: "The king".to_owned(),
    };
    let nobody = PlayerId::new();

    assert!(matches!(
        talk.say(cast.alex, grim(), Recipients::Table, "Free ale!"),
        Err(EngineError::Unauthorized { entity: Some(entity), .. }) if entity == cast.grim
    ));
    assert!(matches!(
        talk.say(cast.alex, named(), Recipients::Table, "Kneel!"),
        Err(EngineError::Unauthorized { entity: None, .. })
    ));
    assert!(matches!(
        talk.say(nobody, Voice::Own, Recipients::Table, "Hello?"),
        Err(EngineError::Unauthorized { .. })
    ));
    assert!(matches!(
        talk.say(cast.alex, Voice::Own, whisper(&[nobody]), "Psst"),
        Err(EngineError::PlayerNotFound { player }) if player == nobody
    ));
    let paper = Voice::Creature { entity: cast.note };
    for (voice, to, text) in [
        (Voice::Own, whisper(&[]), "To nobody"),
        (Voice::Own, whisper(&[cast.dm]), "To myself"),
        (Voice::Own, Recipients::Table, " \n "),
        (paper, Recipients::Table, "I am a note"),
    ] {
        assert!(
            matches!(
                talk.say(cast.dm, voice, to, text),
                Err(EngineError::Malformed { .. })
            ),
            "{text:?} is refused"
        );
    }
    let speech = "a".repeat(MAX_MESSAGE + 1);
    assert!(matches!(
        talk.say(cast.alex, Voice::Own, Recipients::Table, &speech),
        Err(EngineError::TooLarge { .. })
    ));

    let everything = services::inspect_chat(talk.0.state(), cast.dm, ChatCursor::Latest, 100)
        .expect("the DM may debug");
    assert!(everything.messages.is_empty());
}

#[test]
fn a_client_reads_the_newest_page_and_goes_both_ways() {
    let (cast, mut store) = table();
    let mut talk = Talk::open(&mut store);
    let mut ids = Vec::new();
    for text in ["one", "two", "three", "four", "five"] {
        ids.push(
            talk.say(cast.bea, Voice::Own, Recipients::Table, text)
                .expect("Bea counts"),
        );
        // What others whisper neither shows nor uses up the page.
        talk.say(cast.alex, Voice::Own, whisper(&[cast.dm]), "She counts.")
            .expect("Alex whispers");
    }
    let read = |cursor| {
        let page = talk.page(cast.agent, cursor, 2);
        (
            texts(&page.messages).join(" "),
            page.more,
            page.messages.len(),
        )
    };

    assert_eq!(read(ChatCursor::Latest), ("four five".to_owned(), true, 2));
    assert_eq!(
        read(ChatCursor::Before(ids[3])),
        ("two three".to_owned(), true, 2)
    );
    assert_eq!(
        read(ChatCursor::Before(ids[1])),
        ("one".to_owned(), false, 1)
    );
    assert_eq!(
        read(ChatCursor::After(ids[1])),
        ("three four".to_owned(), true, 2)
    );
    assert_eq!(
        read(ChatCursor::After(ids[3])),
        ("five".to_owned(), false, 1)
    );
    assert_eq!(read(ChatCursor::After(ids[4])), (String::new(), false, 0));
}

#[test]
fn the_newest_messages_are_kept_and_survive_a_restart() {
    let (cast, mut store) = table();
    let mut talk = Talk::open(&mut store);
    for number in 1..=MESSAGES_KEPT + 3 {
        talk.say(cast.bea, Voice::Own, Recipients::Table, &number.to_string())
            .expect("Bea keeps talking");
    }
    assert!(
        services::feed_after(talk.0.state(), cast.bea, None, 10).is_empty(),
        "the log stays free for rolls"
    );
    drop(talk);

    let mut talk = Talk::open(&mut store);
    let kept = talk.page(cast.dm, ChatCursor::Latest, MESSAGES_KEPT + 3);
    assert_eq!(kept.messages.len(), MESSAGES_KEPT);
    assert_eq!(kept.messages[0].text, "4");

    let last = kept.messages.last().expect("there are messages").id;
    let next = talk
        .say(cast.dm, Voice::Own, Recipients::Table, "Enough!")
        .expect("the DM has the last word");
    assert!(next > last, "a number is never used twice");
}
