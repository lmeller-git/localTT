//! Target test for agents at the table (RFC-0009), as an MCP client uses it.
//!
//! An agent has a seat like a person. It hears what is said, answers in
//! character, and may do what its seat may and nothing else.

use std::{collections::BTreeSet, net::SocketAddr, sync::Arc, time::Duration};

use localtt_adapter::reference::FixtureSource;
use localtt_core::{
    builders::StatblockBuilder,
    types::{
        Abilities,
        AnyEntity,
        EntityId,
        EntityKind,
        Ext,
        InlineItem,
        InventoryItem,
        ItemKind,
        ItemState,
        KnownStat,
        OverrideValue,
        PlayerId,
        Recipients,
        StatKey,
    },
};
use localtt_engine::{
    chat::{ChatCursor, ChatMessageView},
    commands::{Command, Voice},
    content::ReferenceSource,
};
use localtt_server::{
    compose::{
        CreateCampaign,
        DmKeyMode,
        HttpOptions,
        HttpSession,
        Session,
        SessionOptions,
        open_session,
        start_http,
    },
    identity::ServerToken,
};
use rmcp::{
    RoleClient,
    ServiceExt,
    model::CallToolRequestParams,
    service::RunningService,
    transport::{
        StreamableHttpClientTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

#[path = "mcp_target/battle.rs"]
mod battle;
#[path = "mcp_target/growth.rs"]
mod growth;
#[path = "mcp_target/sheet.rs"]
mod sheet;

/// The people at the table and what they play.
struct Table {
    session: Session,
    http: HttpSession,
    alex: PlayerId,
    /// The seat of the agent, which plays the innkeeper.
    agent: PlayerId,
    /// The innkeeper.
    grim: EntityId,
    assassin: EntityId,
    _data: TempDir,
}

const DM: &str = "the key of the DM";
const ALEX: &str = "the token of Alex";
const BEA: &str = "the token of Bea";
const AGENT: &str = "the token of the agent";

/// An agent that is connected.
struct Agent(RunningService<RoleClient, ()>);

/// What a tool said: the answer, or the sentence that tells what is wrong.
type Answer = Result<Value, String>;

impl Table {
    async fn set(mcp: bool) -> Self {
        Self::with(mcp, Arc::new(FixtureSource::new())).await
    }

    async fn with(mcp: bool, content: Arc<dyn ReferenceSource>) -> Self {
        let data = TempDir::new().expect("a directory for the campaign");
        let options = SessionOptions::new()
            .data(data.path())
            .campaign(data.path().join("inn.db"))
            .backup(false)
            .content(content)
            .create(CreateCampaign {
                name: "The inn".to_owned(),
                dm_name: "Dana".to_owned(),
            });
        let session = open_session(options).expect("a new campaign opens");
        let options = HttpOptions::new(SocketAddr::from(([127, 0, 0, 1], 0)))
            .dm_key(DmKeyMode::Fixed(ServerToken::from_secret(DM)))
            .mcp(mcp);
        let http = start_http(&session, options)
            .await
            .expect("the server starts");
        let mut table = Self {
            session,
            http,
            alex: PlayerId::new(),
            agent: PlayerId::new(),
            grim: EntityId::new(),
            assassin: EntityId::new(),
            _data: data,
        };
        let dm = table.session.actor();
        for (id, name, token) in [
            (table.alex, "Alex", ALEX),
            (PlayerId::new(), "Bea", BEA),
            (table.agent, "The house", AGENT),
        ] {
            table.seat(id, name, token).await;
        }
        table.creature(table.alex, EntityKind::Pc, "Aria").await;
        table.grim = table.creature(table.agent, EntityKind::Npc, "Grim").await;
        table.assassin = table.creature(dm, EntityKind::Npc, "The assassin").await;
        table
    }

    async fn run(&self, actor: PlayerId, command: Command) {
        let done = self.session.app().execute(actor, command).await;
        done.expect("the command is allowed");
    }

    async fn seat(&self, id: PlayerId, name: &str, token: &str) {
        let command = Command::AddPlayer {
            id,
            display_name: name.to_owned(),
            token_hash: Some(ServerToken::from_secret(token).hash()),
        };
        self.run(self.session.actor(), command).await;
    }

    async fn creature(&self, owner: PlayerId, kind: EntityKind, name: &str) -> EntityId {
        let mut sheet = StatblockBuilder::character();
        sheet.abilities(Abilities::all(10)).hp(8, 8);
        let sheet = sheet
            .build_entity(kind, EntityId::new(), name, owner)
            .expect("abilities and hit points are set");
        let id = sheet.id;
        let entity = Box::new(AnyEntity::from(sheet));
        self.run(owner, Command::CreateEntity { entity }).await;
        id
    }

    /// Somebody talks in the browser.
    async fn say(&self, by: PlayerId, to: Recipients, text: &str) {
        let command = Command::Say {
            voice: Voice::Own,
            to,
            text: text.to_owned(),
        };
        self.run(by, command).await;
    }

    /// What `viewer` reads in the browser.
    async fn chat(&self, viewer: PlayerId) -> Vec<ChatMessageView> {
        let page = self.session.app().chat(viewer, ChatCursor::Latest, 100);
        page.await.expect("members read the chat").messages
    }

    /// The seats that `viewer` sees agents play.
    async fn agents(&self, viewer: PlayerId) -> Vec<String> {
        let campaign = self.session.app().campaign(viewer).await;
        let roster = campaign.expect("members read the campaign").roster;
        let agents = roster.into_iter().filter(|seat| seat.agent);
        agents.map(|seat| seat.display_name).collect()
    }

    async fn connect(&self, token: &str) -> Result<Agent, String> {
        let url = format!("http://{}/mcp", self.http.server.local_addr());
        let config = StreamableHttpClientTransportConfig::with_uri(url).auth_header(token);
        let client = ().serve(StreamableHttpClientTransport::from_config(config));
        client.await.map(Agent).map_err(|error| error.to_string())
    }

    async fn agent(&self, token: &str) -> Agent {
        self.connect(token).await.expect("the token opens a seat")
    }
}

impl Agent {
    async fn call(&self, tool: &'static str, arguments: Value) -> Answer {
        let Value::Object(arguments) = arguments else {
            panic!("arguments are an object");
        };
        let request = CallToolRequestParams::new(tool).with_arguments(arguments);
        let result = self.0.call_tool(request).await;
        let result = result.map_err(|error| error.to_string())?;
        if result.is_error == Some(true) {
            let text = result.content.first().and_then(|block| block.as_text());
            return Err(text.expect("a mistake is explained").text.clone());
        }
        Ok(result.structured_content.expect("an answer has a shape"))
    }

    /// What a call of `wait` answers with.
    async fn wait(&self, seconds: u64) -> Value {
        let happened = self.call("wait", json!({"seconds": seconds})).await;
        happened.expect("a seat may wait")
    }

    /// The texts that a call of `read_chat` answers with.
    async fn hears(&self, arguments: Value) -> Vec<String> {
        let heard = self.call("read_chat", arguments).await;
        let heard = heard.expect("a seat may read the chat");
        let messages = heard["messages"].as_array().expect("a list");
        let texts = messages.iter().map(|line| line["text"].as_str());
        texts.map(|text| text.expect("a text").to_owned()).collect()
    }
}

fn whisper(to: PlayerId) -> Recipients {
    Recipients::People {
        players: BTreeSet::from([to]),
    }
}

fn inline_item(name: &str) -> InventoryItem {
    InventoryItem::Inline(InlineItem {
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
    })
}

/// The names in a list of an answer.
fn names(list: &Value) -> Vec<&str> {
    let list = list.as_array().expect("a list").iter();
    list.map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

#[tokio::test]
async fn an_agent_hears_the_table_and_answers_in_character() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;

    let around = agent.call("look", json!({})).await.expect("the overview");
    assert_eq!(around["you"]["name"], "The house");
    assert_eq!(
        names(&around["people"]),
        ["Dana", "Alex", "Bea", "The house"]
    );
    assert_eq!(names(&around["things"]), ["Grim"], "and no assassin");

    // It is waiting when Alex speaks.
    let (happened, ()) = tokio::join!(agent.wait(20), async {
        sleep(Duration::from_millis(200)).await;
        table
            .say(table.alex, Recipients::Table, "Any rooms left?")
            .await;
    });
    let line = &happened["messages"][0];
    assert_eq!(line["text"], "Any rooms left?");
    assert_eq!(line["from"], "Alex");
    assert!(line.get("to").is_none(), "it was for everybody");
    assert_eq!(agent.hears(json!({})).await, [""; 0], "it has read that");

    let said = agent
        .call(
            "say",
            json!({"text": "One. Mind the stairs.", "speak_as": "Grim", "to": ["Alex"]}),
        )
        .await
        .expect("Grim is the agent's");

    let chat = table.chat(table.alex).await;
    let answer = chat.last().expect("Alex hears it");
    assert_eq!(said["id"], answer.id.get());
    assert_eq!(answer.by, table.agent);
    assert_eq!(answer.speaker.as_ref().expect("in character").name, "Grim");
    assert_eq!(answer.to, whisper(table.alex));
}

#[tokio::test]
async fn nothing_is_lost_between_two_calls() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    table.say(table.alex, Recipients::Table, "One").await;
    let heard = agent.call("read_chat", json!({})).await.expect("a message");
    let last = heard["messages"][0]["id"].clone();

    table.say(table.alex, Recipients::Table, "Two").await;
    let own = agent.call("say", json!({"text": "Three"})).await;
    own.expect("everybody may talk");

    assert_eq!(agent.hears(json!({})).await, ["Two"], "without its own");
    let again = json!({"after": last});
    assert_eq!(agent.hears(again).await, ["Two", "Three"]);

    // Its own words do not end a wait, and a wait ends by itself.
    let own = agent.call("say", json!({"text": "Four"})).await;
    own.expect("everybody may talk");
    let alone = timeout(Duration::from_secs(10), agent.wait(1)).await;
    let alone = alone.expect("it does not wait for ever");
    assert_eq!(alone, json!({"news": []}));
    assert_eq!(agent.hears(json!({})).await, [""; 0]);

    // Many messages come in parts.
    for number in 0..25 {
        let text = number.to_string();
        table.say(table.alex, Recipients::Table, &text).await;
    }
    let first = agent.wait(20).await;
    let second = agent.wait(20).await;
    assert_eq!(first["more_messages"], true);
    assert_eq!(first["messages"][0]["text"], "0");
    assert!(second.get("more_messages").is_none(), "{second}");
    let rest = second["messages"].as_array().expect("a list");
    assert_eq!(rest.last().expect("a message")["text"], "24");
}

#[tokio::test]
async fn an_agent_waits_for_whatever_concerns_it() {
    let table = Table::set(true).await;
    let dm = table.session.actor();
    let (agent, bea) = (table.agent(AGENT).await, table.agent(BEA).await);
    agent.call("look", json!({})).await.expect("the overview");
    bea.call("look", json!({})).await.expect("the overview");
    let ring = |entity| Command::AddInventoryItem {
        entity,
        item: Box::new(inline_item("Silver ring")),
        qty: 1,
        state: ItemState::Carried,
        attuned: false,
        notes: String::new(),
        unidentified: None,
        expected_rev: None,
    };

    // The DM hands over what was promised, and that ends the wait.
    let (happened, ()) = tokio::join!(agent.wait(20), async {
        sleep(Duration::from_millis(200)).await;
        table.run(dm, ring(table.grim)).await;
    });
    let news = happened["news"].to_string();
    assert!(
        news.contains("Grim") && news.contains("Silver ring"),
        "{news}"
    );

    // What happens between two calls is told by the next one, and once.
    let damage = Command::ApplyDamage {
        entity: table.grim,
        amount: 3,
        expected_rev: None,
    };
    table.run(dm, damage).await;
    let initiative = Command::SetInitiative {
        entity: table.grim,
        value: 12,
        hidden: None,
    };
    table.run(dm, initiative).await;
    table.run(dm, Command::AdvanceInitiative).await;
    let talk = agent.call("say", json!({"text": "Ouch!"})).await;
    talk.expect("everybody may talk");
    let happened = agent.wait(20).await;
    assert!(happened["news"].to_string().contains("hit points"));
    assert_eq!(happened["your_turn"], "Grim");
    let happened = agent.wait(1).await;
    let left = "1 action, 1 bonus action and 1 reaction";
    assert_eq!(
        happened,
        json!({"news": [], "your_turn": "Grim", "you_have": left})
    );

    // What a seat may not see does not show, and does not end a wait.
    table.run(dm, ring(table.assassin)).await;
    let happened = bea.wait(1).await;
    assert!(happened.get("your_turn").is_none(), "{happened}");
    let news = happened["news"].to_string();
    assert!(
        !news.contains("ring") && !news.contains("hit points"),
        "{news}"
    );
}

#[tokio::test]
async fn an_agent_has_the_rights_of_its_seat() {
    let table = Table::set(true).await;
    let dm = table.session.actor();
    table.say(table.alex, whisper(dm), "I steal the ring").await;
    let (agent, bea, master) = (
        table.agent(AGENT).await,
        table.agent(BEA).await,
        table.agent(DM).await,
    );

    // Whispers reach whom they name.
    assert!(agent.hears(json!({})).await.is_empty());
    assert_eq!(master.hears(json!({})).await, ["I steal the ring"]);
    table.say(table.alex, whisper(table.agent), "Psst").await;
    assert_eq!(agent.hears(json!({})).await, ["Psst"]);
    assert_eq!(master.hears(json!({})).await, [""; 0]);

    // Sheets of others are as closed as in the browser.
    let assassin = json!({"what": "The assassin"});
    assert!(agent.call("look", assassin.clone()).await.is_err());
    assert!(master.call("look", assassin).await.is_ok());
    let grim = agent.call("look", json!({"what": "Grim"})).await;
    assert_eq!(grim.expect("its own sheet")["name"], "Grim");
    let full = json!({"what": "Grim", "full": true});
    let full = agent.call("look", full).await.expect("its own sheet");
    assert_eq!(full["entity"]["name"], "Grim");

    // Nobody speaks as somebody else's creature, or as the king.
    for (who, arguments) in [
        (&bea, json!({"text": "Free ale!", "speak_as": "Grim"})),
        (
            &agent,
            json!({"text": "Kneel!", "made_up_name": "The king"}),
        ),
    ] {
        assert!(who.call("say", arguments).await.is_err());
    }
    let king = json!({"text": "Kneel!", "made_up_name": "The king"});
    assert!(master.call("say", king).await.is_ok());
}

#[tokio::test]
async fn everybody_sees_which_seats_agents_play() {
    let table = Table::set(true).await;
    assert_eq!(table.agents(table.alex).await, [""; 0]);

    let agent = table.agent(AGENT).await;
    let around = agent.call("look", json!({})).await.expect("the overview");

    assert_eq!(table.agents(table.alex).await, ["The house"]);
    assert_eq!(around["you"]["agent"], true);
    assert!(
        around["people"][1].get("agent").is_none(),
        "Alex is a person"
    );

    // It cannot take the mark off, and coming back brings it back.
    let clear = Command::MarkAgent {
        player: table.agent,
        agent: false,
    };
    let own = table.session.app().execute(table.agent, clear.clone());
    assert!(own.await.is_err());
    table.run(table.session.actor(), clear).await;
    assert_eq!(table.agents(table.alex).await, [""; 0]);
    agent.call("look", json!({})).await.expect("the overview");
    assert_eq!(table.agents(table.alex).await, ["The house"]);
}

#[tokio::test]
async fn a_mistake_is_explained_and_says_nothing() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;
    let double = PlayerId::new();
    table.seat(double, "Alex", "the token of the other").await;

    let unknown = agent
        .call("say", json!({"text": "Psst", "to": ["Axel"]}))
        .await;
    assert!(unknown.expect_err("nobody is called that").contains("Bea"));

    // Two people share a name: the answer has what tells them apart.
    let both = agent
        .call("say", json!({"text": "Psst", "to": ["Alex"]}))
        .await;
    let both = both.expect_err("it could be either");
    assert!(both.contains(&double.to_string()) && both.contains(&table.alex.to_string()));

    for wrong in [
        json!({"text": "Hello", "to": []}),
        json!({"text": " "}),
        json!({"txt": "Hello"}),
    ] {
        assert!(agent.call("say", wrong).await.is_err());
    }
    assert!(table.chat(table.agent).await.is_empty());

    let exact = json!({"text": "Psst", "to": [double.to_string()]});
    agent.call("say", exact).await.expect("an id is exact");
    assert_eq!(table.chat(double).await.len(), 1);
    assert!(table.chat(table.alex).await.is_empty());
}

#[tokio::test]
async fn a_token_that_is_taken_away_ends_it() {
    let table = Table::set(true).await;
    let agent = table.agent(AGENT).await;

    let (waiting, ()) = tokio::join!(
        timeout(
            Duration::from_secs(10),
            agent.call("wait", json!({"seconds": 40})),
        ),
        async {
            sleep(Duration::from_millis(200)).await;
            let command = Command::SetPlayerToken {
                player: table.agent,
                token_hash: None,
            };
            table.run(table.session.actor(), command).await;
        }
    );

    assert!(waiting.expect("the wait ends at once").is_err());
    assert!(agent.call("look", json!({})).await.is_err());
    assert!(table.connect(AGENT).await.is_err());
    assert!(table.connect(ALEX).await.is_ok(), "others stay");
}

#[tokio::test]
async fn there_is_no_door_unless_it_was_opened() {
    let closed = Table::set(false).await;
    assert!(closed.connect(AGENT).await.is_err());
}
