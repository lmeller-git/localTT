//! Effects that go on by themselves, when the DM chose that
//! (`docs/engine.md`, section 4.11).
//!
//! Nothing here decides anything new. After a command has moved an effect, the
//! presses that the DM would make next are made for them, as commands of their
//! own, until somebody has to roll or to judge.

use std::collections::BTreeSet;

use localtt_core::types::{
    AnyEntity,
    Campaign,
    CampaignTime,
    ChatMessage,
    EffectCheck,
    EffectId,
    EntityHeader,
    EntityId,
    FeedEntry,
    FeedEntryId,
    FeedPayload,
    PlayerId,
    Role,
    StatusId,
};

use super::{
    Command,
    CommandEnv,
    Transition,
    campaign_change,
    dispatch::apply_one,
    load_statblock,
    notes_of,
};
use crate::{
    authz,
    effects::{self, CheckRoll, EffectAnswer, EffectTargetView, EffectView, RollView, Verdict},
    error::EngineError,
    state::WorkingSet,
};

/// The `SetAutomaticEffects` command.
pub(super) fn set_automatic_effects_command(state: &dyn WorkingSet, on: bool) -> Transition {
    let mut campaign = state.campaign().clone();
    if campaign.settings.automatic_effects == on {
        return Transition::empty();
    }
    campaign.settings.automatic_effects = on;
    campaign_change(campaign)
}

/// Goes on with every effect that waits, if the DM chose that and `command` can
/// have moved one. It all belongs to the transition of the command, so nobody
/// sees a state in between.
pub(super) fn follow_up(
    state: &dyn WorkingSet,
    command: &Command,
    mut done: Transition,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let campaign = done.campaign.as_ref().unwrap_or(state.campaign());
    if !campaign.settings.automatic_effects || !moves_effects(command) {
        return Ok(done);
    }
    let mut seats = campaign.players.iter();
    let Some(dm) = seats.find(|seat| seat.role == Role::Dm).map(|seat| seat.id) else {
        return Ok(done);
    };
    // What cannot go on waits for the DM, and is no reason to refuse the command.
    let mut stuck = BTreeSet::new();
    loop {
        let after = After { state, done: &done };
        let mut waiting = after.campaign().effects.iter().map(|effect| effect.id);
        let Some(effect) = waiting.find(|effect| !stuck.contains(effect)) else {
            return Ok(done);
        };
        let Some(mut more) = press(&after, effect, dm, env)? else {
            stuck.insert(effect);
            continue;
        };
        // What the sheet of a monster says is not for a player.
        let for_actor = |id| {
            let owner = after.entity(id).ok().flatten().map(|entity| entity.owner());
            actor.is_none_or(|actor| actor == dm || owner == Some(actor))
        };
        more.warnings
            .retain(|warning| warning.entity.is_none_or(for_actor));
        done = done.then(more, state.campaign().settings.feed_capacity);
    }
}

/// Whether a command starts an effect or brings one further.
const fn moves_effects(command: &Command) -> bool {
    matches!(
        command,
        Command::ProposeEffect { .. }
            | Command::AnswerEffect { .. }
            | Command::JudgeEffect { .. }
            | Command::AimEffect { .. }
            | Command::ExtendEffect { .. }
            | Command::SettleEffect { .. }
            | Command::SetAutomaticEffects { .. }
            | Command::Travel { .. }
    )
}

/// The next press for `effect`. `None` when it waits for a person, or when what
/// the DM would press is refused.
fn press(
    state: &After<'_>,
    effect: EffectId,
    dm: PlayerId,
    env: &mut dyn CommandEnv,
) -> Result<Option<Transition>, EngineError> {
    let Some(view) = effects::dm_view_of(state, env.reference(), effect, dm)? else {
        return Ok(None);
    };
    let Some(command) = next_press(state, &view)? else {
        return Ok(None);
    };
    let Ok(mut pressed) = apply_one(state, &command, env, Some(dm)) else {
        return Ok(None);
    };
    if let Command::SettleEffect { .. } = command {
        let after = After {
            state,
            done: &pressed,
        };
        let notes = tell(&after, &view, env)?;
        pressed = pressed.then(notes, state.campaign().settings.feed_capacity);
    }
    Ok(pressed.campaign.is_some().then_some(pressed))
}

/// What the DM would press for an effect, as the rules suggest it: the saves of
/// their creatures, then hits and misses, then what comes of it.
fn next_press(state: &dyn WorkingSet, view: &EffectView) -> Result<Option<Command>, EngineError> {
    let effect = view.id;
    if let EffectCheck::Save { .. } = view.step.check {
        let mut answers = Vec::new();
        for target in &view.targets {
            if target.roll == Some(RollView::Open) && is_only_the_dms(state, target.entity)? {
                answers.push(EffectAnswer::Check {
                    target: target.id,
                    roll: CheckRoll::Engine {
                        mode: None,
                        extra: None,
                    },
                });
            }
        }
        if !answers.is_empty() {
            return Ok(Some(Command::AnswerEffect { effect, answers }));
        }
    }
    if let EffectCheck::Attack { .. } = view.step.check {
        let open = view.targets.iter().filter(|it| it.landed.is_none());
        let verdicts: Vec<_> = open
            .filter_map(|target| {
                Some(Verdict {
                    target: target.id,
                    landed: target.suggested?,
                })
            })
            .collect();
        if !verdicts.is_empty() {
            return Ok(Some(Command::JudgeEffect { effect, verdicts }));
        }
    }
    if view
        .targets
        .iter()
        .any(|target| needs_judging(view, target))
    {
        return Ok(None);
    }
    let results = view.targets.iter().map(|target| target.result);
    Ok(results.collect::<Option<Vec<_>>>().map(|results| {
        let next = next_targets(view);
        Command::SettleEffect {
            effect,
            results,
            next,
        }
    }))
}

/// Whether nobody but the DM rolls for a creature. One that a player may write
/// to waits for that player.
fn is_only_the_dms(state: &dyn WorkingSet, entity: EntityId) -> Result<bool, EngineError> {
    let Some(document) = state.entity(entity)? else {
        return Ok(false);
    };
    let campaign = state.campaign();
    let mut players = campaign.players.iter().filter(|seat| seat.role != Role::Dm);
    Ok(authz::dm(campaign, document.owner())
        && !players.any(|seat| authz::can_write(campaign, &document, seat.id)))
}

/// Whether the rules do not say what happens to a target: its sheet has a
/// defence that nobody can read, or a hit has no dice.
fn needs_judging(view: &EffectView, target: &EffectTargetView) -> bool {
    let hurt = target.result.is_some_and(|result| result.damage > 0);
    let hits = matches!(view.step.check, EffectCheck::Attack { .. }) && target.landed == Some(true);
    let does_nothing =
        view.step.amounts.is_empty() && view.step.exhaustion == 0 && target.amounts.is_empty();
    (hurt && !target.remarks.is_empty()) || (hits && does_nothing)
}

/// Whom the following step is for: those who were reached, or everybody.
fn next_targets(view: &EffectView) -> Vec<EntityId> {
    let Some(following) = view.further.first() else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    let targets = view.targets.iter();
    targets
        .filter(|it| following.everybody || it.landed.or(it.suggested) == Some(true))
        .map(|target| target.entity)
        .filter(|entity| seen.insert(*entity))
        .collect()
}

/// Notes for the owner of each creature and the DM, who saw no card with the
/// numbers.
fn tell(
    state: &dyn WorkingSet,
    view: &EffectView,
    env: &dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut lines = Vec::new();
    for target in &view.targets {
        let Some(text) = line(view, target) else {
            continue;
        };
        let creature = load_statblock(state, target.entity, None)?;
        let note = [FeedPayload::Hint { text }].into_iter();
        lines.extend(notes_of(state, &creature, env.now(), note));
    }
    Ok(Transition {
        feed_appends: (state.next_feed_id()..)
            .zip(lines)
            .map(|(id, line)| FeedEntry {
                id: FeedEntryId::new(id),
                ..line
            })
            .collect(),
        ..Transition::empty()
    })
}

/// What happened to one target, such as `Fire Bolt: 3 damage (Damage
/// resistances: fire)`.
fn line(view: &EffectView, target: &EffectTargetView) -> Option<String> {
    let result = target.result?;
    let numbers = [
        (result.damage, "damage"),
        (result.healing, "healing"),
        (result.temp_hp, "temporary hit points"),
    ];
    let numbers = numbers.iter().filter(|(number, _)| *number > 0);
    let numbers: Vec<_> = numbers
        .map(|(number, what)| format!("{number} {what}"))
        .collect();
    let because = target.defences.iter().flat_map(|it| &it.because);
    let because: BTreeSet<_> = because.map(String::as_str).collect();
    let was_hit = target.landed.or(target.suggested) == Some(true);
    if numbers.is_empty() && (because.is_empty() || !was_hit) {
        return None;
    }
    let numbers = if numbers.is_empty() {
        "no damage".to_owned()
    } else {
        numbers.join(", ")
    };
    let because = because.into_iter().collect::<Vec<_>>().join("; ");
    let because = if because.is_empty() {
        because
    } else {
        format!(" ({because})")
    };
    Some(format!("{}: {numbers}{because}", view.name))
}

/// The working set as it is after a transition that nobody has applied yet.
struct After<'a> {
    state: &'a dyn WorkingSet,
    done: &'a Transition,
}

impl WorkingSet for After<'_> {
    fn campaign(&self) -> &Campaign {
        let changed = self.done.campaign.as_ref();
        changed.unwrap_or_else(|| self.state.campaign())
    }

    fn entity(&self, id: EntityId) -> Result<Option<AnyEntity>, EngineError> {
        if self.done.removals.contains(&id) {
            return Ok(None);
        }
        let mut upserts = self.done.upserts.iter();
        match upserts.find(|entity| entity.id() == id) {
            Some(entity) => Ok(Some(entity.clone())),
            None => self.state.entity(id),
        }
    }

    fn headers(&self) -> Vec<EntityHeader> {
        let upserts = &self.done.upserts;
        let mut headers = self.state.headers();
        headers.retain(|header| {
            !self.done.removals.contains(&header.id)
                && !upserts.iter().any(|entity| entity.id() == header.id)
        });
        headers.extend(upserts.iter().map(AnyEntity::header));
        headers.sort_by_key(|header| header.id);
        headers
    }

    fn feed(&self) -> Vec<FeedEntry> {
        let mut feed = self.state.feed();
        feed.extend(self.done.feed_appends.iter().cloned());
        feed.retain(|entry| self.done.feed_keep_from.is_none_or(|from| entry.id >= from));
        feed
    }

    fn next_feed_id(&self) -> u64 {
        let last = self.done.feed_appends.last();
        last.map_or_else(
            || self.state.next_feed_id(),
            |entry| entry.id.get().saturating_add(1),
        )
    }

    fn chat(&self) -> Vec<&ChatMessage> {
        let mut chat = self.state.chat();
        chat.extend(&self.done.chat_appends);
        chat.retain(|message| {
            self.done
                .chat_keep_from
                .is_none_or(|from| message.id >= from)
        });
        chat
    }

    fn next_chat_id(&self) -> u64 {
        let last = self.done.chat_appends.last();
        last.map_or_else(
            || self.state.next_chat_id(),
            |message| message.id.get().saturating_add(1),
        )
    }

    fn expiry_candidates_until(&self, until: CampaignTime) -> Vec<(EntityId, StatusId)> {
        // May name too many, and no effect ends a status or starts one.
        self.state.expiry_candidates_until(until)
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{Abilities, Audience, ChatMessageId, EntityKind, Recipients, UnixTime, Uuid},
    };

    use super::*;
    use crate::{
        commands::{Event, one_upsert, stamp, support::set_rev},
        ports::store::CampaignSnapshot,
        state::LoadedCampaign,
    };

    fn creature(name: &str, owner: PlayerId, id: u128) -> AnyEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(7, 7);
        let id = EntityId::from_uuid(Uuid::from_u128(id));
        builder
            .build_entity(EntityKind::Monster, id, name, owner)
            .expect("abilities and hp are set")
            .into()
    }

    fn note(id: u64) -> FeedEntry {
        FeedEntry {
            id: FeedEntryId::new(id),
            ts: UnixTime::from_seconds(0),
            clock_s: CampaignTime::from_seconds(0),
            actor: None,
            entity: None,
            audience: Audience::Public,
            payload: FeedPayload::Hint {
                text: format!("line {id}"),
            },
        }
    }

    fn message(id: u64) -> ChatMessage {
        ChatMessage {
            id: ChatMessageId::new(id),
            ts: UnixTime::from_seconds(0),
            clock_s: CampaignTime::from_seconds(0),
            by: PlayerId::new(),
            speaker: None,
            to: Recipients::Table,
            text: format!("message {id}"),
        }
    }

    fn with_feed(ids: impl Iterator<Item = u64>) -> Transition {
        Transition {
            feed_appends: ids.map(note).collect(),
            ..Transition::empty()
        }
    }

    #[test]
    fn a_transition_shows_before_it_is_applied() {
        // Arrange: one creature changes, one goes, one comes and one stays.
        let owner = PlayerId::new();
        let old = [1, 2, 3].map(|id| creature("Old", owner, id));
        let state = LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign: CampaignBuilder::new("Test").build(),
            entities: old.to_vec(),
            feed: vec![note(1), note(2)],
            chat: vec![message(1), message(2)],
        });
        let changed = creature("New", owner, 1);
        let added = creature("Added", owner, 4);
        let done = Transition {
            upserts: vec![changed, added],
            removals: vec![old[1].id()],
            feed_appends: vec![note(3)],
            feed_keep_from: Some(FeedEntryId::new(2)),
            chat_appends: vec![message(3)],
            chat_keep_from: Some(ChatMessageId::new(3)),
            ..Transition::empty()
        };

        // Act
        let after = After {
            state: &state,
            done: &done,
        };

        // Assert
        let names = after.headers().into_iter().map(|header| header.name);
        assert_eq!(names.collect::<Vec<_>>(), ["New", "Old", "Added"]);
        let gone = after.entity(old[1].id()).expect("no store");
        assert!(gone.is_none());
        let changed = after.entity(old[0].id()).expect("no store");
        assert_eq!(changed.expect("it is there").name(), "New");
        let feed = after.feed().into_iter().map(|entry| entry.id.get());
        assert_eq!(feed.collect::<Vec<_>>(), [2, 3]);
        assert_eq!(after.next_feed_id(), 4);
        let chat = after.chat().into_iter().map(|message| message.id.get());
        assert_eq!(chat.collect::<Vec<_>>(), [3]);
        assert_eq!(after.next_chat_id(), 4);
        let soon = CampaignTime::from_seconds(60);
        assert!(after.expiry_candidates_until(soon).is_empty());
        assert_eq!(after.campaign(), state.campaign());
    }

    #[test]
    fn two_transitions_write_a_document_once() {
        // Arrange
        let owner = PlayerId::new();
        let now = UnixTime::from_seconds(1);
        let mut first = creature("First", owner, 2);
        set_rev(&mut first, 8);
        let mut second = creature("Second", owner, 2);
        set_rev(&mut second, 8);
        stamp(&mut second, now);
        let other = creature("Other", owner, 1);

        // Act
        let both = one_upsert(first, Vec::new())
            .then(one_upsert(second, Vec::new()), 10)
            .then(one_upsert(other, Vec::new()), 10);

        // Assert: in the order of the ids, with the first revision.
        let written = both.upserts.iter().map(|it| (it.name(), it.rev()));
        assert_eq!(written.collect::<Vec<_>>(), [("Other", 0), ("Second", 8)]);
        assert_eq!(both.events.len(), 2);
    }

    #[test]
    fn two_transitions_share_the_ring_of_the_feed() {
        // Act
        let both = with_feed(1..=3).then(with_feed(4..=6), 4);

        // Assert
        let kept = both.feed_appends.iter().map(|entry| entry.id.get());
        assert_eq!(kept.collect::<Vec<_>>(), [3, 4, 5, 6]);
        assert_eq!(both.feed_keep_from, Some(FeedEntryId::new(3)));
        let [Event::FeedAppended { ids }] = &both.events[..] else {
            panic!("one event for the feed, not {:?}", both.events);
        };
        assert_eq!(ids.len(), 4);
    }
}
