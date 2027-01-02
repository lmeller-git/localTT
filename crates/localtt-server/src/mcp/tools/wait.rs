//! `wait`: until something happens that concerns the seat.

use std::time::Duration;

use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep, timeout_at};

use crate::{
    app::StreamEvent,
    mcp::{Answer, Mistake, Reply, Seat, Table, tools::Said},
};

/// The longest wait. Common clients give up after 60 seconds, and a client that
/// hangs up does not end the wait here.
const LONGEST: Duration = Duration::from_secs(50);

/// How long to let things settle, so that three gifts are one answer.
const SETTLE: Duration = Duration::from_millis(200);

/// How long to wait.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Wait {
    /// How many seconds at most; 50 if you leave it out, which is also the limit.
    seconds: Option<u64>,
}

/// What happened, and how things stand.
#[derive(Serialize)]
struct Happened {
    news: Vec<String>,
    /// What others said since the last time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    messages: Vec<Said>,
    /// Whether more was said than fits here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    more_messages: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    your_turn: Option<String>,
    /// What that creature can still do.
    #[serde(skip_serializing_if = "Option::is_none")]
    you_have: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    to_roll: Vec<String>,
}

#[tool_router(router = wait_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Waits until something happens that concerns you, and tells what: somebody
    /// talks, your turn comes, you have to roll, or something changes for your
    /// creatures, such as an item, hit points or a rest. What happened since you
    /// last waited counts too. Without news, wait again. "your_turn" is the
    /// creature of yours whose turn it is, until you end it with `end_turn`, and
    /// "you_have" is what it can still do. "messages" is what others said, so
    /// there is no need for `read_chat` unless "more_messages" is true. Roll what is under "to_roll"
    /// with `answer`.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn wait(
        &self,
        seat: Seat,
        Parameters(Wait { seconds }): Parameters<Wait>,
    ) -> Reply<Happened> {
        let longest = seconds.map_or(LONGEST, Duration::from_secs).min(LONGEST);
        let deadline = Instant::now() + longest;
        // Before the first look, so that nothing falls in between.
        let token = seat.token_hash.clone();
        let mut events = self.app.subscribe_with_token(seat.id, token).await?;
        loop {
            let news = self.news(&seat).await?;
            if news.matters || Instant::now() >= deadline {
                let happened = Happened {
                    news: news.lines.clone(),
                    messages: news.messages.clone(),
                    more_messages: news.more_messages,
                    your_turn: news.turn().map(str::to_owned),
                    you_have: news.you_have().map(str::to_owned),
                    to_roll: news.to_roll(),
                };
                self.memory.has_heard(&seat, news);
                return Ok(Answer(happened));
            }
            if let Ok(event) = timeout_at(deadline, events.recv()).await {
                go_on(event)?;
                sleep(SETTLE).await;
                while let Ok(event) = timeout_at(Instant::now(), events.recv()).await {
                    go_on(event)?;
                }
            }
        }
    }
}

/// Whether there is still something to wait for after an event.
fn go_on(event: Option<StreamEvent>) -> Result<(), Mistake> {
    match event {
        Some(StreamEvent::Revoked) => {
            Err(Mistake("Your seat was taken away. Stop here.".to_owned()))
        }
        None => Err(Mistake("The server stops.".to_owned())),
        Some(_) => Ok(()),
    }
}
