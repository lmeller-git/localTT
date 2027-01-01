//! `read_chat` and `say`: the talk at the table.

use localtt_core::types::{ChatMessageId, PlayerId, Recipients};
use localtt_engine::{
    chat::{ChatCursor, ChatMessageView},
    commands::{Command, Event, Voice},
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::look::{people_by_name, things_by_name};
use crate::mcp::{Answer, Mistake, Reply, Seat, Table, names::Names};

/// How many messages one answer has.
const PAGE: usize = 50;

/// Which messages to read.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadChat {
    /// Only to read something again: everything after the message with this id.
    /// Leave it out for what you have not read yet.
    after: Option<u64>,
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
    messages: Vec<Said>,
    /// Whether there are newer ones already.
    more: bool,
}

/// A message as an agent reads it.
#[derive(Clone, Debug, Serialize)]
pub(in crate::mcp) struct Said {
    id: u64,
    from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<Vec<String>>,
    text: String,
}

#[derive(Serialize)]
struct Sent {
    id: u64,
}

#[tool_router(router = chat_tools, vis = "pub(in crate::mcp)")]
impl Table {
    /// Reads the messages of others that you have not read yet, oldest first.
    /// You need it only now and then, because `wait` brings new messages by
    /// itself. "from" is the person, "speaker" the character that speaks if there
    /// is one, and "to" is there only for a whisper. If "more" is true, call it
    /// again for the rest. With "after" it reads again, and your own words too.
    #[tool(annotations(read_only_hint = true, open_world_hint = false))]
    async fn read_chat(
        &self,
        seat: Seat,
        Parameters(ReadChat { after }): Parameters<ReadChat>,
    ) -> Reply<Heard> {
        // No message has this number, and small models like to fill in every field.
        let after = after.filter(|id| *id != 0).map(ChatMessageId::new);
        let from = after.or_else(|| self.memory.last_read(&seat));
        let cursor = from.map_or(ChatCursor::Latest, ChatCursor::After);
        let page = self.app.chat(seat.id, cursor, PAGE).await?;
        match page.messages.last() {
            Some(last) => self.memory.has_read(&seat, last.id),
            None => self.check_position(&seat, after).await?,
        }
        let campaign = self.app.campaign(seat.id).await?;
        let people = people_by_name(&campaign);
        let others = |message: &ChatMessageView| after.is_some() || message.by != seat.id;
        let lines = page.messages.into_iter().filter(others);
        Ok(Answer(Heard {
            messages: lines.map(|message| said(message, &people)).collect(),
            more: from.is_some() && page.more,
        }))
    }

    /// Says something to the table, or whispers to some people. You speak as
    /// yourself unless you name one of your creatures.
    #[tool(annotations(destructive_hint = false, open_world_hint = false))]
    async fn say(&self, seat: Seat, Parameters(said): Parameters<Say>) -> Reply<Sent> {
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
        Ok(Answer(Sent { id }))
    }
}

impl Table {
    /// Refuses a position that the chat has not reached. A model that makes one
    /// up would never hear anything.
    async fn check_position(
        &self,
        seat: &Seat,
        after: Option<ChatMessageId>,
    ) -> Result<(), Mistake> {
        let page = self.app.chat(seat.id, ChatCursor::Latest, 1).await?;
        let newest = page.messages.last().map_or(0, |message| message.id.get());
        match after {
            Some(after) if after.get() > newest => Err(Mistake(format!(
                "There is no message {} yet. The newest one for you is {newest}.",
                after.get()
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

/// Puts names to a message.
pub(in crate::mcp) fn said(message: ChatMessageView, people: &Names<PlayerId>) -> Said {
    let name = |id| {
        let name = people.of(id);
        name.unwrap_or_else(|| "somebody who left".to_owned())
    };
    Said {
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
