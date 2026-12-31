//! The chat as the browser keeps and reads it.

use std::collections::BTreeSet;

use localtt_core::types::{ChatMessageId, EntityId, PlayerId, Recipients, Role};
use localtt_protocol::{
    ChatCursorDto,
    ChatMessageDto,
    ChatPageDto,
    CommandDto,
    EntityViewDto,
    RosterEntryViewDto,
    VoiceDto,
};

use crate::format;

/// Who is meant by an id that the roster no longer has.
const GONE: &str = "somebody who left";

/// The messages this browser has, without a gap between them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatLog {
    /// Oldest first.
    pub messages: Vec<ChatMessageDto>,
    /// Whether there are earlier ones on the server.
    pub earlier: bool,
    /// Whether the DM can read whispers on this server.
    pub inspected: bool,
    /// Whether the server was asked at all.
    loaded: bool,
}

impl ChatLog {
    /// What to ask for to see what is new.
    #[must_use]
    pub fn next(&self) -> ChatCursorDto {
        if !self.loaded {
            return ChatCursorDto::Latest;
        }
        let newest = self.messages.last().map(|message| message.id);
        ChatCursorDto::After(newest.unwrap_or_else(|| ChatMessageId::new(0)))
    }

    /// What to ask for to look further back.
    #[must_use]
    pub fn before(&self) -> ChatCursorDto {
        let oldest = self.messages.first();
        oldest.map_or(ChatCursorDto::Latest, |oldest| {
            ChatCursorDto::Before(oldest.id)
        })
    }

    /// Takes the newest page. Earlier messages stay if they reach up to it.
    ///
    /// `asked` is what [`Self::next`] was when the page was asked for. If
    /// something arrived since, the page is out of date: nothing changes and
    /// the answer is `false`.
    pub fn restart(&mut self, asked: ChatCursorDto, page: ChatPageDto) -> bool {
        if asked != self.next() {
            return false;
        }
        let first = page.messages.first().map(|message| message.id);
        let newest = self.messages.last().map(|message| message.id);
        let joined = first.is_some_and(|first| newest.is_some_and(|newest| newest >= first));
        self.messages
            .retain(|message| joined && Some(message.id) < first);
        if self.messages.is_empty() {
            self.earlier = page.more;
        }
        self.messages.extend(page.messages);
        self.inspected = page.inspected;
        self.loaded = true;
        true
    }

    /// Takes the page that follows, and returns what this browser had not seen.
    pub fn follow(&mut self, page: ChatPageDto) -> Vec<ChatMessageDto> {
        let newest = self.messages.last().map(|message| message.id);
        let mut new = page.messages;
        new.retain(|message| Some(message.id) > newest);
        self.messages.extend(new.iter().cloned());
        self.inspected = page.inspected;
        new
    }

    /// Takes the page that [`Self::before`] asked for, unless the first message
    /// is another one by now.
    pub fn look_back(&mut self, asked: ChatCursorDto, page: ChatPageDto) {
        if asked != self.before() {
            return;
        }
        self.messages.splice(0..0, page.messages);
        self.earlier = page.more;
    }

    /// How many messages of others came after `read`.
    #[must_use]
    pub fn unread(&self, read: Option<ChatMessageId>, viewer: PlayerId) -> usize {
        let others = self.messages.iter().filter(|message| message.by != viewer);
        others.filter(|message| Some(message.id) > read).count()
    }
}

/// Who speaks, as the form has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceChoice {
    /// The person.
    #[default]
    Own,
    /// A creature.
    Creature(EntityId),
    /// The name that is typed beside it.
    Name,
}

impl VoiceChoice {
    /// The value of its option.
    #[must_use]
    pub fn value(self) -> String {
        match self {
            Self::Own => "own".to_owned(),
            Self::Creature(id) => id.to_string(),
            Self::Name => "name".to_owned(),
        }
    }

    /// Reads the value of an option.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "own" => Some(Self::Own),
            "name" => Some(Self::Name),
            id => serde_json::from_value(id.into()).ok().map(Self::Creature),
        }
    }
}

/// The creatures that this person may speak for, by name.
#[must_use]
pub fn speakers(entities: &[EntityViewDto]) -> Vec<(EntityId, String)> {
    let mine = entities
        .iter()
        .filter(|entity| entity.writable && entity.kind.is_creature());
    let mut speakers: Vec<_> = mine
        .map(|entity| (entity.id, format::entity_name(entity)))
        .collect();
    speakers.sort_by_key(|(id, name)| (name.to_lowercase(), *id));
    speakers
}

/// Everybody who can get a whisper, with the creatures they are seen to play.
#[must_use]
pub fn listeners(
    viewer: PlayerId,
    roster: &[RosterEntryViewDto],
    entities: &[EntityViewDto],
) -> Vec<(PlayerId, String)> {
    let others = roster.iter().filter(|seat| seat.id != viewer);
    others
        .map(|seat| {
            let plays = entities.iter().filter(|entity| {
                seat.role == Role::Player && entity.owner == seat.id && entity.kind.is_creature()
            });
            let plays: Vec<_> = plays.filter_map(|entity| entity.name.clone()).collect();
            (seat.id, format::seat_name_with(seat, &plays))
        })
        .collect()
}

/// Builds the message of the form. `whom` is `None` for the whole table.
///
/// # Errors
///
/// Says what is missing.
pub fn say_command(
    voice: VoiceChoice,
    name: &str,
    whom: Option<BTreeSet<PlayerId>>,
    text: &str,
) -> Result<CommandDto, String> {
    if text.trim().is_empty() {
        return Err("Write something first.".to_owned());
    }
    let voice = match voice {
        VoiceChoice::Own => VoiceDto::Own,
        VoiceChoice::Creature(entity) => VoiceDto::Creature { entity },
        VoiceChoice::Name if name.trim().is_empty() => {
            return Err("Type the name of who speaks.".to_owned());
        }
        VoiceChoice::Name => VoiceDto::Name {
            name: name.to_owned(),
        },
    };
    let to = match whom {
        None => Recipients::Table,
        Some(players) if players.is_empty() => {
            return Err("Tick who hears it.".to_owned());
        }
        Some(players) => Recipients::People { players },
    };
    Ok(CommandDto::Say {
        voice,
        to,
        text: text.to_owned(),
    })
}

/// One message as the screen shows it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatLine {
    /// Position in the chat.
    pub id: ChatMessageId,
    /// Who speaks: the character, or the person who talks as themselves.
    pub speaker: String,
    /// The person behind a character.
    pub person: Option<String>,
    /// Whom a whisper is for.
    pub whisper: Option<String>,
    /// The time in the game.
    pub time: String,
    /// What was said.
    pub text: String,
    /// Whom an answer to this whisper goes to; nobody for the table.
    pub answer: BTreeSet<PlayerId>,
}

fn name(id: PlayerId, roster: &[RosterEntryViewDto]) -> String {
    let seat = roster.iter().find(|seat| seat.id == id);
    seat.map_or_else(|| GONE.to_owned(), format::seat_name)
}

/// Several names as one reads them out.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// Reads a message for `viewer`.
#[must_use]
pub fn line(message: &ChatMessageDto, viewer: PlayerId, roster: &[RosterEntryViewDto]) -> ChatLine {
    let person = name(message.by, roster);
    let (speaker, person) = match &message.speaker {
        Some(speaker) => (speaker.name.clone(), Some(person)),
        None => (person, None),
    };
    let (whisper, answer) = match &message.to {
        Recipients::Table => (None, BTreeSet::new()),
        Recipients::People { players } => {
            let you = players.contains(&viewer).then(|| "you".to_owned());
            let others = players.iter().filter(|player| **player != viewer);
            let names = you
                .into_iter()
                .chain(others.map(|player| name(*player, roster)))
                .collect::<Vec<_>>();
            let answer = players
                .iter()
                .chain([&message.by])
                .filter(|player| **player != viewer)
                .filter(|player| roster.iter().any(|seat| seat.id == **player))
                .copied()
                .collect();
            (Some(format!("whispers to {}", listed(&names))), answer)
        }
    };
    ChatLine {
        id: message.id,
        speaker,
        person,
        whisper,
        time: format::clock(message.clock_s),
        text: message.text.clone(),
        answer,
    }
}

/// What a new message says on another screen. A whisper keeps its text to
/// itself, because somebody may look on.
#[must_use]
pub fn notice(line: &ChatLine) -> String {
    if line.whisper.is_some() {
        return format!("{} whispers to you", line.speaker);
    }
    let text = line.text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}: {text}", line.speaker)
}

/// One line of the debug panel: who, as whom, to whom and what.
#[must_use]
pub fn inspected(message: &ChatMessageDto, roster: &[RosterEntryViewDto]) -> String {
    let by = name(message.by, roster);
    let who = message
        .speaker
        .as_ref()
        .map_or_else(|| by.clone(), |speaker| format!("{by} as {}", speaker.name));
    let to = match &message.to {
        Recipients::Table => "the table".to_owned(),
        Recipients::People { players } => {
            let names: Vec<_> = players.iter().map(|player| name(*player, roster)).collect();
            listed(&names)
        }
    };
    format!("#{} {who} to {to}: {}", message.id.get(), message.text)
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{CampaignTime, Speaker, UnixTime};

    use super::*;

    fn message(id: u64, by: PlayerId, to: Recipients) -> ChatMessageDto {
        ChatMessageDto {
            id: ChatMessageId::new(id),
            ts: UnixTime::from_seconds(0),
            clock_s: CampaignTime::from_seconds(0),
            by,
            speaker: None,
            to,
            text: format!("text {id}"),
        }
    }

    fn page(ids: &[u64], more: bool) -> ChatPageDto {
        let by = PlayerId::new();
        ChatPageDto {
            messages: ids
                .iter()
                .map(|id| message(*id, by, Recipients::Table))
                .collect(),
            more,
            inspected: false,
        }
    }

    fn ids(log: &ChatLog) -> Vec<u64> {
        log.messages
            .iter()
            .map(|message| message.id.get())
            .collect()
    }

    fn seat(name: &str, role: Role) -> RosterEntryViewDto {
        RosterEntryViewDto {
            id: PlayerId::new(),
            display_name: name.to_owned(),
            role,
            agent: false,
        }
    }

    fn people(players: &[PlayerId]) -> Recipients {
        Recipients::People {
            players: players.iter().copied().collect(),
        }
    }

    #[test]
    fn the_log_grows_at_both_ends_without_a_gap() {
        let mut log = ChatLog::default();
        assert_eq!(log.next(), ChatCursorDto::Latest);

        assert!(log.restart(log.next(), page(&[5, 7], true)));
        assert_eq!(log.next(), ChatCursorDto::After(ChatMessageId::new(7)));
        assert_eq!(log.before(), ChatCursorDto::Before(ChatMessageId::new(5)));

        // Two answers to the same question bring a message only once.
        assert_eq!(log.follow(page(&[8, 9], false)).len(), 2);
        assert!(log.follow(page(&[8, 9], false)).is_empty());
        let asked = log.before();
        log.look_back(asked, page(&[2, 3], false));
        log.look_back(asked, page(&[2, 3], false));
        assert_eq!(ids(&log), [2, 3, 5, 7, 8, 9]);
        assert!(!log.earlier);

        // After an outage the newest page joins what is here, or replaces it.
        assert!(log.restart(log.next(), page(&[8, 9, 11], true)));
        assert_eq!(ids(&log), [2, 3, 5, 7, 8, 9, 11]);
        assert!(!log.earlier, "there is still nothing before the first one");
        assert!(log.restart(log.next(), page(&[40, 41], true)));
        assert_eq!(ids(&log), [40, 41]);
        assert!(log.earlier);
        assert!(log.restart(log.next(), page(&[], false)));
        assert!(ids(&log).is_empty() && !log.earlier);
    }

    #[test]
    fn an_answer_that_was_overtaken_changes_nothing() {
        let mut log = ChatLog::default();
        assert!(log.restart(log.next(), page(&[5, 6], true)));
        let (newest, earlier) = (log.next(), log.before());

        log.follow(page(&[7], false));
        assert!(!log.restart(newest, page(&[5, 6], true)));
        assert_eq!(ids(&log), [5, 6, 7], "the new message stays");

        assert!(log.restart(log.next(), page(&[40], true)));
        log.look_back(earlier, page(&[3, 4], false));
        assert_eq!(ids(&log), [40], "no gap opens before the first message");
        assert!(log.earlier);
    }

    #[test]
    fn the_first_message_of_an_empty_chat_is_news() {
        let mut log = ChatLog::default();
        assert!(log.restart(log.next(), page(&[], false)));

        assert_eq!(log.next(), ChatCursorDto::After(ChatMessageId::new(0)));
        assert_eq!(log.follow(page(&[1], false)).len(), 1);
    }

    #[test]
    fn own_messages_are_never_unread() {
        let (me, bea) = (PlayerId::new(), PlayerId::new());
        let mut log = ChatLog::default();
        let page = ChatPageDto {
            messages: vec![
                message(1, bea, Recipients::Table),
                message(2, me, Recipients::Table),
                message(3, bea, people(&[me])),
            ],
            ..ChatPageDto::default()
        };
        assert!(log.restart(log.next(), page));

        assert_eq!(log.unread(None, me), 2);
        assert_eq!(log.unread(Some(ChatMessageId::new(1)), me), 1);
        assert_eq!(log.unread(Some(ChatMessageId::new(3)), me), 0);
    }

    #[test]
    fn a_whisper_names_its_people_and_whom_to_answer() {
        let roster = [
            seat("Alex", Role::Player),
            seat("Bea", Role::Player),
            seat("Dana", Role::Dm),
        ];
        let [alex, bea, dana] = [roster[0].id, roster[1].id, roster[2].id];
        let gone = PlayerId::new();
        let mut whisper = message(1, bea, people(&[alex, dana]));
        whisper.speaker = Some(Speaker {
            entity: None,
            name: "Grim".to_owned(),
        });

        let heard = line(&whisper, alex, &roster);
        assert_eq!(
            (heard.speaker.as_str(), heard.person.as_deref()),
            ("Grim", Some("Bea"))
        );
        assert_eq!(heard.whisper.as_deref(), Some("whispers to you and Dana"));
        assert_eq!(heard.answer, BTreeSet::from([bea, dana]));
        assert_eq!(notice(&heard), "Grim whispers to you");
        assert_eq!(
            line(&whisper, bea, &roster).answer,
            BTreeSet::from([alex, dana])
        );

        let old = line(&message(2, gone, people(&[alex])), alex, &roster);
        assert_eq!(old.speaker, GONE);
        assert!(old.answer.is_empty(), "nobody is left to answer");
    }

    #[test]
    fn an_agent_is_called_one_wherever_it_talks_or_listens() {
        let mut roster = [seat("Alex", Role::Player), seat("The house", Role::Player)];
        roster[1].agent = true;
        let [alex, house] = [roster[0].id, roster[1].id];

        let own = line(&message(1, house, Recipients::Table), alex, &roster);
        let whisper = line(&message(2, alex, people(&[house])), alex, &roster);

        assert_eq!(own.speaker, "The house (agent)");
        assert_eq!(
            whisper.whisper.as_deref(),
            Some("whispers to The house (agent)")
        );
        let grim = serde_json::json!({
            "id": EntityId::new(), "kind": "npc", "owner": house, "rev": 1, "hidden": [],
            "writable": false, "name": "Grim",
        });
        let grim: EntityViewDto = serde_json::from_value(grim).expect("a view");
        assert_eq!(
            listeners(alex, &roster, &[grim]),
            [(house, "The house (agent, Grim)".to_owned())]
        );
        assert_eq!(
            listeners(alex, &roster, &[]),
            [(house, "The house (agent)".to_owned())]
        );
    }

    #[test]
    fn a_notice_of_the_table_is_one_line() {
        let roster = [seat("Alex", Role::Player)];
        let mut said = message(1, roster[0].id, Recipients::Table);
        said.text = "Two\n\n ales".to_owned();

        let line = line(&said, PlayerId::new(), &roster);

        assert_eq!((line.whisper.as_ref(), line.answer.len()), (None, 0));
        assert_eq!(notice(&line), "Alex: Two ales");
    }

    #[test]
    fn the_debug_line_says_who_talks_to_whom() {
        let roster = [seat("Alex", Role::Player), seat("Bea", Role::Player)];
        let mut whisper = message(4, roster[0].id, people(&[roster[1].id]));
        whisper.speaker = Some(Speaker {
            entity: None,
            name: "Aria".to_owned(),
        });

        assert_eq!(
            inspected(&whisper, &roster),
            "#4 Alex as Aria to Bea: text 4"
        );
        assert_eq!(
            inspected(&message(5, roster[1].id, Recipients::Table), &roster),
            "#5 Bea to the table: text 5"
        );
    }

    #[test]
    fn a_whisper_without_a_listener_never_reaches_the_table() {
        let nobody = Some(BTreeSet::new());
        assert!(say_command(VoiceChoice::Own, "", nobody, "Psst").is_err());
        assert!(say_command(VoiceChoice::Own, "", None, " \n").is_err());
        assert!(say_command(VoiceChoice::Name, " ", None, "Kneel").is_err());

        let bea = PlayerId::new();
        let command = say_command(
            VoiceChoice::Name,
            "The king",
            Some(BTreeSet::from([bea])),
            "Kneel",
        );
        assert_eq!(
            command,
            Ok(CommandDto::Say {
                voice: VoiceDto::Name {
                    name: "The king".to_owned(),
                },
                to: people(&[bea]),
                text: "Kneel".to_owned(),
            })
        );
    }

    #[test]
    fn a_voice_keeps_its_choice_as_the_value_of_an_option() {
        for voice in [
            VoiceChoice::Own,
            VoiceChoice::Name,
            VoiceChoice::Creature(EntityId::new()),
        ] {
            assert_eq!(VoiceChoice::parse(&voice.value()), Some(voice));
        }
        assert_eq!(VoiceChoice::parse("somebody"), None);
    }
}
