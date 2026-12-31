//! `read_chat` and `say`: the talk at the table.

use std::time::Duration;

use localtt_core::types::{ChatMessageId, PlayerId, Recipients};
use localtt_engine::{
    chat::{ChatCursor, ChatMessageView, ChatPage},
    commands::{Command, Event, Voice},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout_at};

use super::look::{people_by_name, things_by_name};
use crate::{
    app::{EventStream, StreamEvent},
    mcp::{Answer, Mistake, Reply, Seat, Table, names::Names},
};

/// The longest wait. Common clients give up after 60 seconds, and a client that
/// hangs up does not end the wait here.
const LONGEST_WAIT: Duration = Duration::from_secs(50);

/// How many messages one answer has.
const PAGE: usize = 50;

/// Which messages to read.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadChat {
    /// Only what came after the message with this id. Leave it out for the
    /// newest messages.
    after: Option<u64>,
    /// How many seconds to wait until somebody else says something, at most 50.
    /// Leave it out to get an answer at once.
    wait_seconds: Option<u64>,
}

/// What to say, and how.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Say {
    /// What is said, at most 4000 characters.
    text: String,
    /// The name of one of your creatures, to speak in character. Leave it out
    /// to speak as yourself.
    speak_as: Option<String>,
    /// Only for the DM: any name, for a voice that has no sheet.
    made_up_name: Option<String>,
    /// The names of the people who hear it, for a whisper. Leave it out for the
    /// whole table.
    to: Option<Vec<String>>,
}

#[derive(Serialize)]
struct Heard {
    messages: Vec<Line>,
    /// Whether there are newer ones already.
    more: bool,
}

#[derive(Serialize)]
struct Line {
    id: u64,
    from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<Vec<String>>,
    text: String,
}

#[derive(Serialize)]
struct Said {
    id: u64,
}

#[tool_router(router = chat_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Reads what was said at the table, oldest first, and can wait for
    /// something new. "from" is the person, "speaker" the character that speaks
    /// if there is one, and "to" is there only for a whisper. To follow the
    /// talk, pass the id of the last message you read as "after".
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn read_chat(
        &self,
        seat: Seat,
        Parameters(ReadChat {
            after,
            wait_seconds,
        }): Parameters<ReadChat>,
    ) -> Reply<Heard> {
        let cursor = after.map_or(ChatCursor::Latest, |id| {
            ChatCursor::After(ChatMessageId::new(id))
        });
        let wait = Duration::from_secs(wait_seconds.unwrap_or(0)).min(LONGEST_WAIT);
        let deadline = Instant::now() + wait;
        // Before the first read, so that nothing falls in between.
        let token = seat.token_hash.clone();
        let mut events = self.app.subscribe_with_token(seat.id, token).await?;
        let mut page = self.app.chat(seat.id, cursor, PAGE).await?;
        if page.messages.is_empty() {
            self.check_position(&seat, after).await?;
        }
        while !has_news(&page, seat.id) {
            match timeout_at(deadline, somebody_spoke(&mut events)).await {
                Ok(spoke) => spoke?,
                Err(_) => break,
            }
            page = self.app.chat(seat.id, cursor, PAGE).await?;
        }
        let campaign = self.app.campaign(seat.id).await?;
        let people = people_by_name(&campaign);
        let lines = page.messages.into_iter();
        Ok(Answer(Heard {
            messages: lines.map(|message| line(message, &people)).collect(),
            more: after.is_some() && page.more,
        }))
    }

    /// Says something to the table, or whispers to some people. You speak as
    /// yourself unless you name one of your creatures.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn say(&self, seat: Seat, Parameters(said): Parameters<Say>) -> Reply<Said> {
        let command = Command::Say {
            voice: self.voice(&seat, said.speak_as, said.made_up_name).await?,
            to: self.listeners(&seat, said.to).await?,
            text: said.text,
        };
        let outcome = self.app.execute(seat.id, command).await?;
        let mut events = outcome.executed.events.into_iter();
        let id = events.find_map(|event| match event {
            Event::ChatAppended { id } => Some(id.get()),
            _ => None,
        });
        let id = id.ok_or_else(|| Mistake("The message was not kept.".to_owned()))?;
        Ok(Answer(Said { id }))
    }
}

impl Table {
    /// Refuses a position that the chat has not reached. A model that makes one
    /// up would never hear anything.
    async fn check_position(&self, seat: &Seat, after: Option<u64>) -> Result<(), Mistake> {
        let page = self.app.chat(seat.id, ChatCursor::Latest, 1).await?;
        let newest = page.messages.last().map_or(0, |message| message.id.get());
        match after {
            Some(after) if after > newest => Err(Mistake(format!(
                "There is no message {after} yet. The newest one for you is {newest}."
            ))),
            _ => Ok(()),
        }
    }

    async fn voice(
        &self,
        seat: &Seat,
        creature: Option<String>,
        name: Option<String>,
    ) -> Result<Voice, Mistake> {
        match (creature, name) {
            (None, None) => Ok(Voice::Own),
            (None, Some(name)) => Ok(Voice::Name { name }),
            (Some(creature), None) => {
                let things = self.app.list_entities(seat.id).await?;
                let entity = things_by_name(&things).find(&creature)?;
                Ok(Voice::Creature { entity })
            }
            (Some(_), Some(_)) => Err(Mistake(
                "Use either speak_as or made_up_name, not both.".to_owned(),
            )),
        }
    }

    async fn listeners(&self, seat: &Seat, to: Option<Vec<String>>) -> Result<Recipients, Mistake> {
        let Some(to) = to else {
            return Ok(Recipients::Table);
        };
        if to.is_empty() {
            return Err(Mistake(
                "Nobody would hear that. Name somebody, or leave \"to\" out to speak to the \
                 whole table."
                    .to_owned(),
            ));
        }
        let campaign = self.app.campaign(seat.id).await?;
        let people = people_by_name(&campaign);
        let players = to.iter().map(|name| people.find(name));
        Ok(Recipients::People {
            players: players.collect::<Result<_, _>>()?,
        })
    }
}

/// Whether there is something to answer with: a message of somebody else, or so
/// many that the answer is full.
fn has_news(page: &ChatPage, me: PlayerId) -> bool {
    page.more || page.messages.iter().any(|message| message.by != me)
}

/// Waits until the chat may have something new.
async fn somebody_spoke(events: &mut EventStream) -> Result<(), Mistake> {
    loop {
        match events.recv().await {
            Some(StreamEvent::ChatAppended(_) | StreamEvent::Lagged) => return Ok(()),
            Some(StreamEvent::Revoked) => {
                return Err(Mistake("Your seat was taken away. Stop here.".to_owned()));
            }
            None => return Err(Mistake("The server stops.".to_owned())),
            Some(_) => {}
        }
    }
}

fn line(message: ChatMessageView, people: &Names<PlayerId>) -> Line {
    let name = |id| {
        let name = people.of(id);
        name.unwrap_or_else(|| "somebody who left".to_owned())
    };
    Line {
        id: message.id.get(),
        from: name(message.by),
        speaker: message.speaker.map(|speaker| speaker.name),
        to: match message.to {
            Recipients::Table => None,
            Recipients::People { players } => Some(players.into_iter().map(name).collect()),
        },
        text: message.text,
    }
}
