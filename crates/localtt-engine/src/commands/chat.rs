//! The `Say` command (see `docs/engine.md` section 4.12).

use std::collections::BTreeSet;

use localtt_core::types::{Campaign, ChatMessage, ChatMessageId, PlayerId, Recipients, Speaker};

use super::{CommandEnv, Event, MAX_DISPLAY_NAME, Transition, Voice, load_creature};
use crate::{
    chat::{MAX_MESSAGE, MESSAGES_KEPT},
    error::EngineError,
    state::WorkingSet,
};

/// Adds one message to the chat and drops the oldest one when it is full.
pub(super) fn say_command(
    state: &dyn WorkingSet,
    voice: &Voice,
    to: &Recipients,
    text: &str,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let Some(by) = actor else {
        return Err(malformed("a message needs an author"));
    };
    let campaign = state.campaign();
    let speaker = speaker_of(state, voice)?;
    let text = bounded(text, "message", MAX_MESSAGE)?;
    let to = without_author(campaign, to, by)?;
    let creature = speaker.as_ref().and_then(|speaker| speaker.entity);
    let position = state.next_chat_id();
    let message = ChatMessage {
        id: ChatMessageId::new(position),
        ts: env.now(),
        clock_s: creature.map_or(campaign.clock.now_s, |id| campaign.time_of(id)),
        by,
        speaker,
        to,
        text,
    };
    let kept = u64::try_from(MESSAGES_KEPT).expect("a small constant");
    Ok(Transition {
        events: vec![Event::ChatAppended { id: message.id }],
        chat_keep_from: position
            .checked_sub(kept)
            .map(|dropped| ChatMessageId::new(dropped.saturating_add(1))),
        chat_appends: vec![message],
        ..Transition::empty()
    })
}

fn malformed(reason: &str) -> EngineError {
    EngineError::Malformed {
        reason: reason.to_owned(),
    }
}

/// Who `voice` is in the game. The pre-check has asked whether the actor may.
fn speaker_of(state: &dyn WorkingSet, voice: &Voice) -> Result<Option<Speaker>, EngineError> {
    Ok(match voice {
        Voice::Own => None,
        Voice::Creature { entity } => Some(Speaker {
            entity: Some(*entity),
            name: load_creature(state, *entity, None)?.name.clone(),
        }),
        Voice::Name { name } => Some(Speaker {
            entity: None,
            name: bounded(name, "speaker name", MAX_DISPLAY_NAME)?,
        }),
    })
}

/// `text` without the space around it, if it says something and is not too long.
fn bounded(text: &str, what: &'static str, limit: usize) -> Result<String, EngineError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(malformed(&format!("a {what} must not be blank")));
    }
    if text.chars().count() > limit {
        let limit = u32::try_from(limit).expect("a small constant");
        return Err(EngineError::TooLarge { what, limit });
    }
    Ok(text.to_owned())
}

/// `to` as it is stored: the author is never named, and somebody else is.
fn without_author(
    campaign: &Campaign,
    to: &Recipients,
    author: PlayerId,
) -> Result<Recipients, EngineError> {
    let Recipients::People { players } = to else {
        return Ok(Recipients::Table);
    };
    let players: BTreeSet<PlayerId> = players
        .iter()
        .copied()
        .filter(|player| *player != author)
        .collect();
    if players.is_empty() {
        return Err(malformed("a whisper needs somebody who hears it"));
    }
    match players.iter().find(|id| campaign.player(**id).is_none()) {
        Some(player) => Err(EngineError::PlayerNotFound { player: *player }),
        None => Ok(Recipients::People { players }),
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            Abilities,
            AnyEntity,
            CampaignTime,
            Clock,
            EntityId,
            EntityKind,
            GroupId,
            Initiative,
            PausedGroup,
            PlayGroup,
            Split,
            UnixTime,
        },
    };

    use super::*;
    use crate::{
        commands::tests::{FIXED_TIME, FixedEnv},
        ports::store::{CampaignSnapshot, StatePatch},
        state::{LoadedCampaign, WorkingSetMut},
    };

    /// A DM and a player with a character, whose id comes last.
    fn table(kind: EntityKind) -> (LoadedCampaign, PlayerId, PlayerId, EntityId) {
        let mut campaign = CampaignBuilder::new("Talk");
        let dm = campaign.dm("Dana");
        let player = campaign.player("Alex");
        let mut sheet = StatblockBuilder::character();
        sheet.abilities(Abilities::all(10)).hp(9, 9);
        let id = EntityId::new();
        let sheet = sheet
            .build_entity(kind, id, "Aria", player)
            .expect("abilities and hit points are set");
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: campaign.build(),
            entities: vec![AnyEntity::from(sheet)],
            feed: Vec::new(),
            chat: Vec::new(),
        });
        (state, dm, player, id)
    }

    /// `entity` waits alone at `seconds` while others are played.
    fn paused_with(entity: EntityId, seconds: i64) -> Split {
        let group = |name: &str, members: BTreeSet<EntityId>| PlayGroup {
            id: GroupId::new(),
            name: name.to_owned(),
            members,
        };
        Split {
            playing: group("The others", BTreeSet::new()),
            paused: vec![PausedGroup {
                group: group("Alone", BTreeSet::from([entity])),
                clock: Clock {
                    now_s: CampaignTime::from_seconds(seconds),
                },
                initiative: Initiative::default(),
            }],
        }
    }

    fn said(
        state: &LoadedCampaign,
        voice: &Voice,
        to: &Recipients,
        text: &str,
        by: PlayerId,
    ) -> Result<ChatMessage, EngineError> {
        let transition = say_command(state, voice, to, text, Some(by), &mut FixedEnv)?;
        let [message] = transition.chat_appends.as_slice() else {
            panic!("one message");
        };
        Ok(message.clone())
    }

    #[test]
    fn a_message_is_stored_trimmed_and_without_its_author_among_the_recipients() {
        let (state, dm, player, _) = table(EntityKind::Pc);
        let to = Recipients::People {
            players: BTreeSet::from([dm, player]),
        };

        let message = said(&state, &Voice::Own, &to, "  Psst\n\nyou \n", player)
            .expect("a player whispers to the DM");

        assert_eq!(message.text, "Psst\n\nyou");
        assert_eq!(message.by, player);
        assert_eq!(message.ts, UnixTime::from_seconds(FIXED_TIME));
        assert_eq!(
            message.to,
            Recipients::People {
                players: BTreeSet::from([dm]),
            }
        );
    }

    #[test]
    fn a_message_needs_an_author_and_a_whisper_a_known_listener() {
        let (state, _, player, _) = table(EntityKind::Pc);
        let whisper = |to| Recipients::People {
            players: BTreeSet::from([to]),
        };

        let nobody = say_command(
            &state,
            &Voice::Own,
            &Recipients::Table,
            "Hm",
            None,
            &mut FixedEnv,
        );
        assert!(matches!(nobody, Err(EngineError::Malformed { .. })));
        assert!(matches!(
            said(&state, &Voice::Own, &whisper(player), "Hm", player),
            Err(EngineError::Malformed { .. })
        ));
        let gone = PlayerId::new();
        assert!(matches!(
            said(&state, &Voice::Own, &whisper(gone), "Hm", player),
            Err(EngineError::PlayerNotFound { player }) if player == gone
        ));
    }

    #[test]
    fn lengths_count_characters_after_trimming() {
        let (state, dm, _, _) = table(EntityKind::Pc);
        let table = Recipients::Table;
        let name = |name: String| Voice::Name { name };
        let longest = format!(" {} ", "ß".repeat(MAX_MESSAGE));

        assert!(said(&state, &Voice::Own, &table, &longest, dm).is_ok());
        assert!(
            said(
                &state,
                &name("ß".repeat(MAX_DISPLAY_NAME)),
                &table,
                "Hm",
                dm
            )
            .is_ok()
        );
        assert!(matches!(
            said(
                &state,
                &Voice::Own,
                &table,
                &"ß".repeat(MAX_MESSAGE + 1),
                dm
            ),
            Err(EngineError::TooLarge {
                what: "message",
                ..
            })
        ));
        assert!(matches!(
            said(
                &state,
                &name("ß".repeat(MAX_DISPLAY_NAME + 1)),
                &table,
                "Hm",
                dm
            ),
            Err(EngineError::TooLarge {
                what: "speaker name",
                ..
            })
        ));
        assert!(matches!(
            said(&state, &name(" ".to_owned()), &table, "Hm", dm),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn only_creatures_speak() {
        let (state, _, player, chest) = table(EntityKind::Chest);
        let voice = Voice::Creature { entity: chest };
        assert!(matches!(
            said(&state, &voice, &Recipients::Table, "Creak", player),
            Err(EngineError::Malformed { .. })
        ));

        let (state, _, player, _) = table(EntityKind::Pc);
        let gone = EntityId::new();
        let voice = Voice::Creature { entity: gone };
        assert!(matches!(
            said(&state, &voice, &Recipients::Table, "Boo", player),
            Err(EngineError::NotFound { .. })
        ));
    }

    #[test]
    fn a_creature_speaks_at_the_time_of_its_group() {
        let (mut state, _, player, aria) = table(EntityKind::Pc);
        let mut campaign = state.campaign().clone();
        campaign.clock.now_s = CampaignTime::from_seconds(500);
        campaign.split = Some(paused_with(aria, 40));
        state.apply(&StatePatch {
            campaign: Some(&campaign),
            ..StatePatch::default()
        });
        let voice = Voice::Creature { entity: aria };

        let aside = said(&state, &voice, &Recipients::Table, "Alone.", player);
        let aloud = said(&state, &Voice::Own, &Recipients::Table, "Hm.", player);

        assert_eq!(
            aside.expect("Aria speaks").clock_s,
            CampaignTime::from_seconds(40)
        );
        assert_eq!(
            aloud.expect("Alex speaks").clock_s,
            CampaignTime::from_seconds(500)
        );
    }

    #[test]
    fn the_oldest_messages_make_room() {
        let (mut state, _, player, _) = table(EntityKind::Pc);
        for _ in 0..MESSAGES_KEPT + 3 {
            let transition = say_command(
                &state,
                &Voice::Own,
                &Recipients::Table,
                "Hm",
                Some(player),
                &mut FixedEnv,
            )
            .expect("a player talks");
            state.apply(&transition.patch());
        }

        let chat = state.chat();
        assert_eq!(chat.len(), MESSAGES_KEPT);
        assert_eq!(chat[0].id, ChatMessageId::new(4));
    }
}
