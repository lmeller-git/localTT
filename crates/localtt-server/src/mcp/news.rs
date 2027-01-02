//! What a seat was told already, and what is new since.
//!
//! The server remembers this for every seat that comes through the door, in
//! memory only. So nothing is lost between two calls of an agent, while its
//! model thinks.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use localtt_core::types::{
    CampaignTime,
    ChatMessageId,
    Coins,
    EntityId,
    FeedEntryId,
    FeedPayload,
    Health,
    InventoryEntry,
    PlayerId,
    Roll,
    TokenHash,
};
use localtt_engine::{
    authz::{
        CampaignView,
        EntityView,
        EntityViewBody,
        FeedEntryView,
        InitiativeView,
        StatblockView,
    },
    chat::ChatCursor,
};

use super::{
    Mistake,
    Seat,
    Table,
    owed::{Owed, owed},
    tools::{
        Said,
        clock,
        people_by_name,
        said,
        spend_turn::{left, turn_of},
    },
};

/// How many lines of the log one answer has.
const LOG_LINES: usize = 30;

/// How many messages one answer has.
const MESSAGES: usize = 20;

/// The clock is news once it moved this far, in seconds. A round of a battle is
/// not.
const LONG: i64 = 3_600;

/// What every seat was told.
#[derive(Clone, Default)]
pub(super) struct Memory {
    seats: Arc<Mutex<HashMap<PlayerId, Told>>>,
}

#[derive(Clone)]
struct Told {
    /// Another token is another agent, which was told nothing.
    token_hash: TokenHash,
    read: Option<ChatMessageId>,
    /// What happened before the seat did something itself, and is still to tell.
    kept: Vec<String>,
    /// Lines of the log that the seat was told when it acted.
    own: BTreeSet<FeedEntryId>,
    /// The turn that the seat ended and still sees, because a creature acts
    /// that is hidden from it.
    ended: Option<Turn>,
    seen: Seen,
}

/// How things stood when the seat was last told.
#[derive(Clone)]
struct Seen {
    log: Option<FeedEntryId>,
    things: BTreeMap<EntityId, EntityView>,
    clock: CampaignTime,
    battle: bool,
    /// How hurt everybody in the battle looked.
    health: BTreeMap<EntityId, Health>,
    turn: Option<Turn>,
    to_roll: Vec<Owed>,
}

/// The turn of a creature of the seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Turn {
    round: u32,
    entity: EntityId,
    name: String,
}

/// What is new for a seat, and how things stand for it.
pub(super) struct News {
    /// What happened, one sentence each.
    pub(super) lines: Vec<String>,
    /// Whether some of it concerns the seat, so that it should not wait on.
    pub(super) matters: bool,
    /// What others said that it has not read.
    pub(super) messages: Vec<Said>,
    /// Whether they said more than that.
    pub(super) more_messages: bool,
    read: Option<ChatMessageId>,
    ended: Option<Turn>,
    you_have: Option<String>,
    seen: Seen,
}

impl News {
    /// What the creature whose turn it is can still do.
    pub(super) fn you_have(&self) -> Option<&str> {
        self.you_have.as_deref()
    }

    /// The creature of the seat whose turn it is.
    pub(super) fn turn(&self) -> Option<&str> {
        self.seen.turn.as_ref().map(|turn| turn.name.as_str())
    }

    /// What the seat has to roll.
    pub(super) fn to_roll(&self) -> Vec<String> {
        let rolls = self.seen.to_roll.iter();
        rolls.map(|roll| roll.text.clone()).collect()
    }
}

impl Memory {
    fn lock(&self) -> MutexGuard<'_, HashMap<PlayerId, Told>> {
        // Every change is a single assignment, so a panic leaves nothing half done.
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn told(&self, seat: &Seat) -> Option<Told> {
        let seats = self.lock();
        let told = seats.get(&seat.id)?;
        (told.token_hash == seat.token_hash).then(|| told.clone())
    }

    fn change(&self, seat: &Seat, change: impl FnOnce(&mut Told)) {
        if let Some(told) = self.lock().get_mut(&seat.id) {
            change(told);
        }
    }

    /// The last message that the seat read.
    pub(super) fn last_read(&self, seat: &Seat) -> Option<ChatMessageId> {
        self.told(seat)?.read
    }

    /// Notes that the seat read everything up to `message`.
    pub(super) fn has_read(&self, seat: &Seat, message: ChatMessageId) {
        self.change(seat, |told| told.read = told.read.max(Some(message)));
    }

    /// Notes the lines of the log that the seat made itself and was told.
    pub(super) fn has_done(&self, seat: &Seat, feed: &[FeedEntryView]) {
        self.change(seat, |told| {
            told.own.extend(feed.iter().map(|entry| entry.id));
        });
    }

    /// Whether the seat ended `turn`.
    pub(super) fn is_over(&self, seat: &Seat, turn: &Turn) -> bool {
        self.told(seat).and_then(|told| told.ended).as_ref() == Some(turn)
    }

    /// Notes that the seat ended `turn`.
    pub(super) fn has_ended(&self, seat: &Seat, turn: Turn) {
        self.change(seat, |told| told.ended = Some(turn));
    }

    /// Notes that the seat was told `news`.
    pub(super) fn has_heard(&self, seat: &Seat, news: News) {
        self.change(seat, |told| {
            told.kept.clear();
            told.read = told.read.max(news.read);
            told.ended = news.ended;
            told.seen = news.seen;
            let log = told.seen.log;
            told.own.retain(|entry| Some(*entry) > log);
        });
    }
}

impl Table {
    /// Starts to remember a seat at its first call: what happens from now on is
    /// news.
    pub(super) async fn meet(&self, seat: &Seat) -> Result<(), Mistake> {
        if self.memory.told(seat).is_some() {
            return Ok(());
        }
        let campaign = self.app.campaign(seat.id).await?;
        let log = self.app.feed_after(seat.id, None, 1).await?;
        let told = Told {
            token_hash: seat.token_hash.clone(),
            read: None,
            kept: Vec::new(),
            own: BTreeSet::new(),
            ended: None,
            seen: Seen {
                log: log.entries.last().map(|entry| entry.id),
                things: self.things(seat).await?,
                clock: campaign.clock,
                // These matter to somebody who just sat down.
                battle: false,
                health: health_of(&campaign.initiative),
                turn: None,
                to_roll: Vec::new(),
            },
        };
        self.memory.lock().insert(seat.id, told);
        Ok(())
    }

    /// Notes what happened to the creatures of a seat before it does something
    /// itself.
    pub(super) async fn before_acting(&self, seat: &Seat) -> Result<(), Mistake> {
        let things = self.things(seat).await?;
        self.memory.change(seat, |told| {
            let lines = changes(seat.id, &told.seen.things, &things);
            told.kept.extend(lines);
            told.seen.things = things;
        });
        Ok(())
    }

    /// Takes the creatures of a seat as told, because it changed them itself.
    pub(super) async fn after_acting(&self, seat: &Seat) -> Result<(), Mistake> {
        let things = self.things(seat).await?;
        self.memory.change(seat, |told| told.seen.things = things);
        Ok(())
    }

    /// What is new for a seat. It stays new until [`Memory::has_heard`].
    pub(super) async fn news(&self, seat: &Seat) -> Result<News, Mistake> {
        let Some(Told {
            kept,
            own,
            ended,
            seen,
            ..
        }) = self.memory.told(seat)
        else {
            return Err(Mistake("Another agent took your seat.".to_owned()));
        };
        let campaign = self.app.campaign(seat.id).await?;
        let things = self.things(seat).await?;
        let effects = self.app.effects(seat.id).await?;
        let log = self.app.feed_after(seat.id, seen.log, LOG_LINES).await?;
        let read = self.memory.last_read(seat);
        let cursor = read.map_or(ChatCursor::Latest, ChatCursor::After);
        let chat = self.app.chat(seat.id, cursor, MESSAGES).await?;
        let people = people_by_name(&campaign);

        let mut lines = kept;
        lines.extend(changes(seat.id, &seen.things, &things));
        let battle = !campaign.initiative.entries.is_empty();
        match (seen.battle, battle) {
            (false, true) => lines.push("There is a battle.".to_owned()),
            (true, false) => lines.push("The battle is over.".to_owned()),
            _ => {}
        }
        // Short steps add up until they are worth a word.
        let passed = campaign.clock.seconds() - seen.clock.seconds();
        let long = passed.abs() >= LONG;
        if long {
            lines.push(format!("It is now {}.", clock(campaign.clock)));
        }
        let now = turn(seat.id, &campaign);
        let ended = ended.filter(|ended| now.as_ref() == Some(ended));
        let turn = now.filter(|_| ended.is_none());
        let to_roll = owed(seat.id, &effects, &things);
        let last = chat.messages.last().map(|message| message.id);
        // What is older than all that somebody new hears is no news.
        let more_messages = read.is_some() && chat.more;
        let others = chat.messages.into_iter().filter(|it| it.by != seat.id);
        let messages: Vec<_> = others.map(|message| said(message, &people)).collect();
        let mut matters = !lines.is_empty()
            || !messages.is_empty()
            || more_messages
            || (turn.is_some() && turn != seen.turn)
            || to_roll.iter().any(|roll| !seen.to_roll.contains(roll));

        // Its own creatures have told their hit points already.
        let health = health_of(&campaign.initiative);
        for entry in &campaign.initiative.entries {
            let (then, now) = (seen.health.get(&entry.entity), entry.health);
            if let (Some(then), Some(now)) = (then, now)
                && *then != now
                && entry.owner != seat.id
            {
                lines.push(format!("{} is {}.", entry.name, now.label()));
            }
        }
        // The outcome of its own attack comes later, when the DM has judged it.
        let is_new = |entry: &&FeedEntryView| {
            entry.actor != Some(seat.id)
                || (matches!(entry.payload, FeedPayload::Hint { .. }) && !own.contains(&entry.id))
        };
        for entry in log.entries.iter().filter(is_new) {
            let about = entry.entity;
            let own = about
                .and_then(|id| things.get(&id))
                .is_some_and(|thing| thing.owner == seat.id);
            // The change of the sheet says it already.
            if own && matches!(entry.payload, FeedPayload::StatusExpired { .. }) {
                continue;
            }
            let who = entry.actor.and_then(|id| people.of(id));
            let name = about.and_then(|id| name_of(id, &things, &campaign));
            lines.push(log_line(entry, who.as_deref(), name.as_deref()));
            matters |= own;
        }

        Ok(News {
            lines,
            matters,
            messages,
            more_messages,
            read: last,
            ended,
            you_have: turn
                .as_ref()
                .and_then(|turn| turn_of(&campaign.initiative, turn.entity))
                .map(|turn| left(&turn)),
            seen: Seen {
                log: log.entries.last().map(|entry| entry.id).or(seen.log),
                things,
                clock: if long { campaign.clock } else { seen.clock },
                battle,
                health,
                turn,
                to_roll,
            },
        })
    }

    /// Everything that a seat sees.
    pub(super) async fn things(
        &self,
        seat: &Seat,
    ) -> Result<BTreeMap<EntityId, EntityView>, Mistake> {
        let things = self.app.list_entities(seat.id).await?.into_iter();
        Ok(things.map(|thing| (thing.id, thing)).collect())
    }
}

fn health_of(order: &InitiativeView) -> BTreeMap<EntityId, Health> {
    let entries = order.entries.iter();
    entries
        .filter_map(|entry| Some((entry.entity, entry.health?)))
        .collect()
}

/// The turn of a creature that `me` plays.
pub(super) fn turn(me: PlayerId, campaign: &CampaignView) -> Option<Turn> {
    let order = &campaign.initiative;
    let mut entries = order.entries.iter();
    let now = entries.find(|entry| order.current == Some(entry.entity))?;
    (now.owner == me).then(|| Turn {
        round: order.round,
        entity: now.entity,
        name: now.name.clone(),
    })
}

fn name_of(
    id: EntityId,
    things: &BTreeMap<EntityId, EntityView>,
    campaign: &CampaignView,
) -> Option<String> {
    let known = things.get(&id).and_then(|thing| thing.name.clone());
    known.or_else(|| {
        let mut order = campaign.initiative.entries.iter();
        let row = order.find(|entry| entry.entity == id)?;
        Some(row.name.clone())
    })
}

/// One line of the log; `about` is the creature it is about.
pub(super) fn log_line(entry: &FeedEntryView, who: Option<&str>, about: Option<&str>) -> String {
    let who = who.unwrap_or("Somebody");
    let whose = about.map_or_else(String::new, |name| format!("{name}: "));
    match &entry.payload {
        FeedPayload::Roll { roll } => {
            let whom = about.map_or_else(String::new, |name| format!(" for {name}"));
            format!("{who} rolled {}{whom}{}.", roll.result.total, purpose(roll))
        }
        FeedPayload::StatusExpired { name, .. } => format!("{whose}{name} is over."),
        FeedPayload::ConcentrationEnded { name } => {
            format!("{whose}concentration on {name} ended.")
        }
        // The line about an attack names the attacker already.
        FeedPayload::Hint { text } if text.starts_with(&whose) => text.clone(),
        FeedPayload::Hint { text } => format!("{whose}{text}"),
    }
}

/// What a roll was for, such as ` (skill.stealth, DC 15)`.
fn purpose(roll: &Roll) -> String {
    let Some(context) = &roll.context else {
        return String::new();
    };
    let stat = context.stat.as_ref().map(ToString::to_string);
    let dc = context.target_dc.map(|dc| format!("DC {dc}"));
    let said: Vec<_> = stat.into_iter().chain(dc).collect();
    if said.is_empty() {
        String::new()
    } else {
        format!(" ({})", said.join(", "))
    }
}

/// What changed for `me` between two looks at what it sees.
pub(super) fn changes(
    me: PlayerId,
    before: &BTreeMap<EntityId, EntityView>,
    after: &BTreeMap<EntityId, EntityView>,
) -> Vec<String> {
    let mut lines = Vec::new();
    for (id, now) in after {
        match before.get(id) {
            None => lines.push(format!("New for you: {}.", called(now))),
            Some(then) if now.owner == me && then != now => lines.extend(change(then, now)),
            Some(_) => {}
        }
    }
    let gone = before.iter().filter(|(id, _)| !after.contains_key(id));
    lines.extend(gone.map(|(_, thing)| format!("You no longer see {}.", called(thing))));
    lines
}

fn called(thing: &EntityView) -> String {
    let name = thing.name.clone();
    name.unwrap_or_else(|| format!("something without a name ({})", thing.id))
}

/// What changed on something that the seat owns.
fn change(then: &EntityView, now: &EntityView) -> Vec<String> {
    let name = called(now);
    let mut lines = Vec::new();
    if then.name != now.name {
        lines.push(format!("{} is now called {name}.", called(then)));
    }
    let other = match (&then.body, &now.body) {
        (Some(EntityViewBody::Statblock(then)), Some(EntityViewBody::Statblock(now))) => {
            lines.extend(hit_points(&name, then, now));
            lines.extend(belongings(&name, then, now));
            lines.extend(statuses(&name, then, now));
            lines.extend(trackers(&name, then, now));
            remaining(then) != remaining(now)
        }
        (then, now) => then != now,
    };
    if other || then.files != now.files || then.owner != now.owner {
        lines.push(format!("{name} changed. `look` shows how."));
    }
    lines
}

fn hit_points(name: &str, then: &StatblockView, now: &StatblockView) -> Option<String> {
    let was = then.hp.as_ref()?.current;
    let (then, now) = (health(then)?, health(now)?);
    (then != now).then(|| format!("{name} has {now} hit points, and had {was}."))
}

fn belongings(name: &str, then: &StatblockView, now: &StatblockView) -> Vec<String> {
    let mut counts = BTreeMap::<&str, i32>::new();
    let entries = |sheet| -> &[InventoryEntry] { inventory(sheet) };
    for entry in entries(now) {
        *counts.entry(entry.known_name()).or_default() += entry.qty;
    }
    for entry in entries(then) {
        *counts.entry(entry.known_name()).or_default() -= entry.qty;
    }
    let list = |sign: i32| {
        let moved = counts.iter().filter(|(_, count)| count.signum() == sign);
        let moved = moved.map(|(item, count)| match count.abs() {
            1 => (*item).to_owned(),
            many => format!("{many} x {item}"),
        });
        moved.collect::<Vec<_>>().join(", ")
    };
    let mut lines = Vec::new();
    for (what, items) in [("got", list(1)), ("no longer has", list(-1))] {
        if !items.is_empty() {
            lines.push(format!("{name} {what}: {items}."));
        }
    }
    if let (true, Some(coins)) = (then.coins != now.coins, &now.coins) {
        lines.push(format!("{name} now has {}.", purse(coins)));
    }
    lines
}

fn inventory(sheet: &StatblockView) -> &[InventoryEntry] {
    sheet.inventory.as_deref().unwrap_or_default()
}

/// Hit points, such as `12 of 20 and 3 temporary`.
pub(super) fn health(sheet: &StatblockView) -> Option<String> {
    let hp = sheet.hp.as_ref()?;
    let max = sheet.hp_maximum.unwrap_or(hp.max);
    let extra = match hp.temp {
        0 => String::new(),
        temp => format!(" and {temp} temporary"),
    };
    Some(format!("{} of {max}{extra}", hp.current))
}

/// Coins, such as `5 gp, 3 sp`.
pub(super) fn purse(coins: &Coins) -> String {
    let all = [
        (coins.pp, "pp"),
        (coins.gp, "gp"),
        (coins.ep, "ep"),
        (coins.sp, "sp"),
        (coins.cp, "cp"),
    ];
    let some = all.iter().filter(|(count, _)| *count != 0);
    let some: Vec<_> = some
        .map(|(count, coin)| format!("{count} {coin}"))
        .collect();
    if some.is_empty() {
        "no coins".to_owned()
    } else {
        some.join(", ")
    }
}

fn statuses(name: &str, then: &StatblockView, now: &StatblockView) -> Vec<String> {
    let (then, now) = (
        then.statuses.as_deref().unwrap_or_default(),
        now.statuses.as_deref().unwrap_or_default(),
    );
    let begun = now
        .iter()
        .filter(|status| then.iter().all(|old| old.id != status.id));
    let ended = then
        .iter()
        .filter(|status| now.iter().all(|new| new.id != status.id));
    let begun = begun.map(|status| format!("{name} is now under: {}.", status.name));
    let ended = ended.map(|status| format!("{name} is no longer under: {}.", status.name));
    begun.chain(ended).collect()
}

fn trackers(name: &str, then: &StatblockView, now: &StatblockView) -> Vec<String> {
    let old = then.resources.as_deref().unwrap_or_default();
    let new = now.resources.as_deref().unwrap_or_default().iter();
    let changed = new.filter_map(|tracker| {
        let was = old.iter().find(|old| old.id == tracker.id)?.current;
        let (what, left) = (&tracker.name, tracker.current);
        (was != left).then(|| format!("{name} has {left} left of {what}, and had {was}."))
    });
    changed.collect()
}

/// A sheet without what has a sentence of its own.
fn remaining(sheet: &StatblockView) -> StatblockView {
    let mut sheet = sheet.clone();
    sheet.hp = None;
    sheet.hp_maximum = None;
    sheet.coins = None;
    sheet.statuses = None;
    for tracker in sheet.resources.iter_mut().flatten() {
        tracker.current = 0;
    }
    // What is worn is not said elsewhere. Lines come and go with the items.
    let inventory = sheet.inventory.iter_mut().flatten();
    for entry in inventory {
        entry.qty = 0;
    }
    if let Some(inventory) = &mut sheet.inventory {
        inventory.retain(|entry| entry.state.is_equipped() || entry.attuned);
    }
    sheet
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        Ability,
        AmountKind,
        AnyEntity,
        AttackKind,
        Audience,
        DiceExpr,
        DiceResult,
        Effect,
        EffectAmount,
        EffectCheck,
        EffectStep,
        Entity,
        EntityKind,
        Formula,
        NoteBody,
        Recharge,
        Recipients,
        ResourceKind,
        RollContext,
        RollId,
        RollKind,
        StatusDuration,
        StatusId,
        StatusKind,
        UnixTime,
    };
    use localtt_engine::commands::{Command, RollSpec, StatusSpec, Voice};

    use super::*;
    use crate::mcp::testing::Scene;

    fn bless() -> StatusSpec {
        StatusSpec {
            kind: StatusKind::Custom,
            name: "Bless".to_owned(),
            reference: None,
            text: None,
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_rest_and_what_the_dm_writes_are_told_once() {
        let scene = Scene::set().await;
        let (dm, entity) = (scene.dm, scene.aria);
        assert_eq!(scene.hear().await, (Vec::new(), false));
        let tracker = Command::AddResource {
            entity,
            name: "Second Wind".to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::Const(1),
            current: Some(0),
            recharge: Recharge::Long,
            expected_rev: None,
        };
        scene.run(dm, tracker).await;
        let status = Command::AddStatus {
            entity,
            status: bless(),
            expected_rev: None,
        };
        scene.run(dm, status).await;
        let (lines, matters) = scene.hear().await;
        assert!(matters);
        assert_eq!(
            lines,
            [
                "Aria is now under: Bless.",
                "Aria changed. `look` shows how."
            ]
        );

        let rest = Command::LongRest {
            entity,
            advance_seconds: Some(8 * 3_600),
            expected_rev: None,
        };
        scene.run(dm, rest).await;
        let (lines, _) = scene.hear().await;
        for told in [
            "Aria has 20 of 20 hit points, and had 5.",
            "Aria has 1 left of Second Wind, and had 0.",
            "It is now Day 0, 08:00.",
        ] {
            assert!(lines.iter().any(|line| line == told), "{told} in {lines:?}");
        }
        assert_eq!(scene.hear().await, (Vec::new(), false));
    }

    #[tokio::test]
    async fn papers_come_and_go() {
        let scene = Scene::set().await;
        let note = NoteBody {
            text: "Meet me at the mill.".to_owned(),
        };
        let letter = Entity::builder(
            EntityKind::Note,
            EntityId::new(),
            "Letter",
            scene.seat.id,
            note,
        );
        let letter = letter.build().expect("a note");
        let entity = letter.id;
        let create = Command::CreateEntity {
            entity: Box::new(AnyEntity::from(letter)),
        };
        scene.run(scene.seat.id, create).await;
        assert_eq!(scene.hear().await.0, ["New for you: Letter."]);

        let rename = Command::RenameEntity {
            entity,
            name: "Torn letter".to_owned(),
            expected_rev: None,
        };
        scene.run(scene.dm, rename).await;
        let edit = Command::EditText {
            entity,
            text: "Meet me".to_owned(),
            expected_rev: None,
        };
        scene.run(scene.dm, edit).await;
        assert_eq!(
            scene.hear().await.0,
            [
                "Letter is now called Torn letter.",
                "Torn letter changed. `look` shows how."
            ]
        );

        let delete = Command::DeleteEntity {
            entity,
            expected_rev: None,
        };
        scene.run(scene.dm, delete).await;
        assert_eq!(scene.hear().await.0, ["You no longer see Torn letter."]);
    }

    #[tokio::test]
    async fn rolls_of_others_and_short_steps_do_not_end_a_wait() {
        let scene = Scene::set().await;
        let roll = |entity| Command::Roll {
            entity,
            spec: RollSpec::Expression {
                expr: DiceExpr::Const { value: 7 },
                target: None,
            },
            audience: Some(Audience::Public),
            ammunition: None,
        };
        scene.run(scene.dm, roll(None)).await;
        scene.run(scene.seat.id, roll(None)).await;
        let half = Command::AdvanceClock { by_seconds: 1_800 };
        scene.run(scene.dm, half.clone()).await;
        let lines = vec!["Dana rolled 7.".to_owned()];
        assert_eq!(scene.hear().await, (lines, false), "one's own is known");

        // Two halves are an hour, and a roll for Aria is about the seat.
        scene.run(scene.dm, half).await;
        assert_eq!(scene.hear().await.0, ["It is now Day 0, 01:00."]);
        scene.run(scene.dm, roll(Some(scene.aria))).await;
        let lines = vec!["Dana rolled 7 for Aria.".to_owned()];
        assert_eq!(scene.hear().await, (lines, true));
    }

    #[tokio::test]
    async fn a_save_is_asked_for_until_it_is_rolled() {
        let scene = Scene::set().await;
        let check = EffectCheck::Save {
            ability: Ability::Dexterity,
            dc: 15,
            half: true,
        };
        let fire = EffectAmount {
            kind: AmountKind::Damage,
            damage_type: None,
            dice: DiceExpr::Const { value: 3 },
        };
        let effect = Effect {
            name: "Fireball".to_owned(),
            qualities: Default::default(),
            steps: vec![EffectStep::new(check, vec![fire])],
        };
        let propose = |by: Option<EntityId>| Command::ProposeEffect {
            entity: by,
            effect: effect.clone(),
            targets: vec![scene.aria],
            audience: None,
            spends: None,
        };
        scene.run(scene.dm, propose(None)).await;

        let save = ["Aria: DEX save, DC 15 (Fireball)"];
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert!(news.matters);
        assert_eq!(news.to_roll(), save);
        scene.table.memory.has_heard(&scene.seat, news);
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert!(!news.matters, "it was told");
        assert_eq!(news.to_roll(), save, "and is still open");

        // Of its own spell it also owes the amount.
        scene.run(scene.seat.id, propose(Some(scene.aria))).await;
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert!(
            news.to_roll()
                .contains(&"Fireball: the amount for everybody".to_owned())
        );
    }

    #[tokio::test]
    async fn what_a_seat_does_itself_is_no_news() {
        let scene = Scene::set().await;
        let hurt = Command::ApplyDamage {
            entity: scene.aria,
            amount: 1,
            expected_rev: None,
        };
        let (table, seat) = (&scene.table, &scene.seat);
        scene.run(scene.dm, hurt).await;
        table.before_acting(seat).await.expect("a member");
        let heal = Command::Heal {
            entity: scene.aria,
            amount: 6,
            expected_rev: None,
        };
        scene.run(seat.id, heal).await;
        table.after_acting(seat).await.expect("a member");

        let hurt = "Aria has 4 of 20 hit points, and had 5.";
        assert_eq!(scene.hear().await.0, [hurt], "only what the DM did");
    }

    #[tokio::test]
    async fn another_token_starts_from_how_things_are() {
        let mut scene = Scene::set().await;
        let hello = Command::Say {
            voice: Voice::Own,
            to: Recipients::Table,
            text: "Hello".to_owned(),
        };
        scene.run(scene.dm, hello).await;
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert_eq!(news.messages.len(), 1);
        let first = ChatMessageId::new(1);
        scene.table.memory.has_read(&scene.seat, first);
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert_eq!(news.messages.len(), 0);

        let old = scene.seat.clone();
        scene.seat.token_hash = TokenHash::parse("cd").expect("a digest");
        scene.table.meet(&scene.seat).await.expect("a member");
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert_eq!(news.messages.len(), 1, "it read nothing yet");
        assert!(news.lines.is_empty());
        assert!(scene.table.news(&old).await.is_err());
    }

    #[tokio::test]
    async fn an_attack_of_ones_own_is_to_roll() {
        let scene = Scene::set().await;
        let check = EffectCheck::Attack {
            kind: AttackKind::Melee,
            bonus: 3,
            ammunition: None,
        };
        let claws = Effect {
            name: "Claws".to_owned(),
            qualities: Default::default(),
            steps: vec![EffectStep::new(check, Vec::new())],
        };
        let attack = |by| Command::ProposeEffect {
            entity: by,
            effect: claws.clone(),
            targets: vec![scene.aria],
            audience: None,
            spends: None,
        };
        scene.run(scene.dm, attack(None)).await;
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert!(news.to_roll().is_empty(), "the DM rolls that");

        scene.run(scene.seat.id, attack(Some(scene.aria))).await;
        let news = scene.table.news(&scene.seat).await.expect("a member");
        assert_eq!(news.to_roll(), ["Claws: the attack on Aria"]);
    }

    #[tokio::test]
    async fn a_battle_is_told_from_its_start_to_its_end() {
        let scene = Scene::set().await;
        let entity = scene.aria;
        let join = Command::SetInitiative {
            entity,
            value: 12,
            hidden: None,
        };
        scene.run(scene.dm, join).await;
        assert_eq!(scene.hear().await.0, ["There is a battle."]);
        scene.run(scene.dm, Command::ClearInitiative).await;
        assert_eq!(scene.hear().await.0, ["The battle is over."]);
    }

    #[tokio::test]
    async fn a_hidden_creature_does_not_give_the_turn_back() {
        // Arrange: a goblin in hiding comes after Aria.
        let scene = Scene::set().await;
        let goblin = scene.creature("Goblin").await;
        for (entity, value, hidden) in [(scene.aria, 12, false), (goblin, 5, true)] {
            let join = Command::SetInitiative {
                entity,
                value,
                hidden: Some(hidden),
            };
            scene.run(scene.dm, join).await;
        }
        scene.run(scene.dm, Command::AdvanceInitiative).await;
        let (table, seat) = (&scene.table, &scene.seat);
        let shown = async || {
            let campaign = table.app.campaign(seat.id).await.expect("a member");
            turn(seat.id, &campaign).expect("the turn stays with Aria")
        };
        scene.hear().await;

        // Act
        let end = Command::EndTurn { entity: scene.aria };
        scene.run(seat.id, end).await;
        table.memory.has_ended(seat, shown().await);

        // Assert
        for _ in 0..2 {
            let news = table.news(seat).await.expect("a member");
            assert!(news.turn().is_none() && !news.matters);
            table.memory.has_heard(seat, news);
        }
        scene.run(scene.dm, Command::AdvanceInitiative).await;
        let news = table.news(seat).await.expect("a member");
        assert_eq!(news.turn(), Some("Aria"), "the next round");
        assert!(news.matters);
        table.memory.has_heard(seat, news);
        assert!(!table.memory.is_over(seat, &shown().await));
    }

    #[test]
    fn the_log_is_told_in_sentences() {
        let roll = Roll {
            id: RollId::new(),
            roller: PlayerId::new(),
            entity: None,
            ts: UnixTime::from_seconds(0),
            expr: DiceExpr::Const { value: 17 },
            result: DiceResult {
                terms: Vec::new(),
                total: 17,
            },
            context: Some(RollContext {
                kind: RollKind::Save,
                stat: None,
                target_dc: Some(15),
            }),
            audience: Audience::Public,
        };
        let named = |name: &str| name.to_owned();
        let status = StatusId::new();
        for (payload, line) in [
            (
                FeedPayload::Roll { roll },
                "Somebody rolled 17 for Aria (DC 15).",
            ),
            (
                FeedPayload::StatusExpired {
                    status,
                    name: named("Bless"),
                },
                "Aria: Bless is over.",
            ),
            (
                FeedPayload::ConcentrationEnded {
                    name: named("Haste"),
                },
                "Aria: concentration on Haste ended.",
            ),
            (
                FeedPayload::Hint {
                    text: named("roll a save"),
                },
                "Aria: roll a save",
            ),
        ] {
            let entry = FeedEntryView {
                id: FeedEntryId::new(1),
                ts: UnixTime::from_seconds(0),
                clock_s: CampaignTime::from_seconds(0),
                actor: None,
                entity: None,
                payload,
            };
            assert_eq!(log_line(&entry, None, Some("Aria")), line);
        }
    }

    #[test]
    fn a_purse_names_only_what_is_in_it() {
        let coins = Coins {
            gp: 12,
            cp: 3,
            ..Coins::default()
        };
        assert_eq!(purse(&coins), "12 gp, 3 cp");
        assert_eq!(purse(&Coins::default()), "no coins");
    }
}
