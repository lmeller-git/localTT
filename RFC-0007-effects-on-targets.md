# RFC-0007: spells and attacks on targets, applied by the DM

| | |
|---|---|
| **Status** | Direction agreed (2026-12-30); only the types exist. Section 6 has the answers |
| **Scope** | Core types, engine commands, one read, the cast and attack forms, the DM's battle screen |
| **Target test** | `crates/localtt-integration/tests/effects_target.rs` |
| **Afterwards** | As-built details move to `docs/`, decisions to `docs/decisions.md`, and this file goes away |

## 1. Goals

Today a cast rolls its dice and stops there (`ENG-98`): the DM hears the numbers, rolls the
saves, does the halving and types the damage in. This RFC closes that gap.

- A player says **what hits whom**, once. An attack goes as in the book: roll to hit, the DM
  says whether it hits, then the damage. The targets stay through all of it.
- **Every roll is asked for.** Whoever owes a roll gets a box for the number. Letting the
  engine roll is a choice, for one roll or as a setting (`PROC-14`).
- **Nothing happens to anybody until the DM applies it**, with one press for all targets.
  The DM can change every number first.
- An effect can have **further steps on some of the targets**, such as a poison save for
  those who were bitten.
- One flow for spells, weapons, monsters and traps, and for damage, healing and temporary
  hit points.
- **Targets are a list of creatures, never a place or a shape.** People tick names today. A
  battlemap or an agent can fill the same list later, and the engine does not notice.

Already decided: players do not change monsters directly; it goes through the DM.

### Non-goals

- The map itself, and the area of a spell as data. About 80 of the 319 SRD spells name one
  in their text, such as "20-foot-radius sphere". Reading it is an addition to `SpellEffect`
  that belongs to the map; nothing here waits for it.
- Actions, turns, range and cover. The app does not check whether somebody may act or reach.
- Conditions from a failed save. The DM's screen can select those who failed, and the status
  form that exists does the rest.
- Effects by themselves, such as damage at the start of every turn. The caster proposes them
  again; that costs no slot.
- Sleep and other "affects so many hit points" spells. They stay an ordinary roll.
- Rolls elsewhere in the app that still happen by themselves. They follow the same rule in
  work of their own (`TODO.md`).

This stays inside RFC-0001 section 1.4 (no automated turn engine), because each change is
still a command of the DM. It reopens two items that `PROC-8` dropped: damage to several
targets in one step, because one press must not stop halfway, and critical hits in the
engine, because it now says which dice to roll.

## 2. Client usage

The target test plays this through. In short:

```rust
// Aria shoots two goblins. Nothing is rolled yet.
Command::ProposeEffect { entity: Some(aria), effect: fire_bolts, targets: vec![one, two], audience: None }
// She types what her dice show, or sends `CheckRoll::Engine`.
Command::AnswerEffect { effect, answers: attacks }
// The DM sees 15 and 9 against the armor class and says who is hit.
Command::JudgeEffect { effect, verdicts }
// She is asked for the damage of the hits, without naming anybody again.
Command::AnswerEffect { effect, answers: damage }
// The DM applies what is shown, or something else.
Command::SettleEffect { effect, results, next: vec![] }
```

On the screen:

1. **Player.** The form for a cast or an attack gets a list of names: the battle as the player
   sees it, and otherwise the creatures they can see. "Send" starts the effect. Without
   names, everything works as it does now.
2. **Whoever owes a roll** gets a line such as "Fireball: DEX save, DC 15" or "Fire Bolt hits
   Goblin 1: 1d10 fire", with a box for the number and a "Roll" button next to it.
   A player owes attacks, damage and the saves of their characters. The DM owes the saves
   of the monsters, with one "Roll all" button for them.
3. **DM.** The battle screen shows what waits, one line per target. An attack has "Hit" and
   "Miss", set as the armor class suggests. A result has buttons for none, half, all and
   double. "Apply" settles all lines and, if there is a further step, starts it for those who
   were reached; the DM can tick others.
4. **Setting "Rolls"** in the menu: ask (the default), roll my monsters' saves, or roll
   everything of mine. It belongs to the person and their browser: the browser then sends
   `Engine` answers by itself, and the engine knows nothing of it.

A fireball needs no "hit" from the DM: the saves decide, and damage and saves can come in any
order. `CastSpell` stays a command of its own and comes first: it spends the slot.

## 3. Public API sketch

### `localtt_core::types` (stored)

```rust
pub type EffectId = Id<PendingEffect>;
pub type EffectTargetId = Id<EffectTarget>;

/// What hits somebody. The client fills it in from a cast plan, an attack line or by hand.
pub struct Effect {
    pub name: String,
    /// One after the other. A bite with poison has two: the attack, then the save.
    pub steps: Vec<EffectStep>,
}

pub struct EffectStep {
    pub check: EffectCheck,
    /// All of them apply together, such as 2d8 bludgeoning and 4d6 cold.
    pub amounts: Vec<EffectAmount>,
}

/// What decides whether a step reaches a target.
pub enum EffectCheck {
    /// It just happens. `each`: every entry of the targets has its own amounts, like darts.
    None { each: bool },
    /// One attack and its own amounts for every entry.
    Attack { kind: AttackKind, bonus: i32, ammunition: Option<InventoryEntryId> },
    /// The same amounts for everybody; each target saves.
    Save { ability: Ability, dc: i32, half: bool },
}

pub struct EffectAmount { pub kind: AmountKind, pub damage_type: Option<DamageType>, pub dice: DiceExpr }
pub enum AmountKind { Damage, Healing, TempHp }

/// One step of an effect that waits for rolls or for the DM.
pub struct PendingEffect {
    pub id: EffectId,
    pub by: PlayerId,
    pub entity: Option<EntityId>,
    pub name: String,
    pub audience: Audience,
    pub step: EffectStep,
    /// The steps after this one.
    pub further: Vec<EffectStep>,
    /// The amounts that everybody shares, once they are rolled.
    pub shared: Option<Vec<RolledAmount>>,
    pub targets: Vec<EffectTarget>,
}

pub struct EffectTarget {
    pub id: EffectTargetId,
    pub entity: EntityId,
    /// The attack on it or its save.
    pub roll: Option<D20Result>,
    /// What the DM said: it is reached, or not.
    pub landed: Option<bool>,
    /// The amounts of this entry alone.
    pub amounts: Option<Vec<RolledAmount>>,
}

/// `natural` is the die itself; `None` when a person typed only the total.
pub struct D20Result { pub total: i32, pub natural: Option<i32> }
pub struct RolledAmount { pub kind: AmountKind, pub damage_type: Option<DamageType>, pub total: i32 }

// Campaign gets: pub effects: Vec<PendingEffect>   (schema 1.16)
// DiceExpr gets: pub fn critical(&self) -> Self    (from the browser, which has it already)
```

### `localtt_engine::commands`

```rust
pub enum Command {
    /// Starts an effect. Needs write access to `entity`; without one, such as a trap, only
    /// the DM may.
    ProposeEffect { entity: Option<EntityId>, effect: Effect, targets: Vec<EntityId>, audience: Option<Audience> },
    /// Gives rolls. Its author answers attacks and amounts, who writes a target its save,
    /// and the DM everything.
    AnswerEffect { effect: EffectId, answers: Vec<EffectAnswer> },
    /// Says who is reached; a DM command.
    JudgeEffect { effect: EffectId, verdicts: Vec<Verdict> },
    /// Replaces the targets; a DM command. Whoever stays keeps their rolls.
    AimEffect { effect: EffectId, targets: Vec<EntityId> },
    /// Adds a step after the last one; for its author and the DM.
    ExtendEffect { effect: EffectId, step: EffectStep },
    /// Applies the results and ends the step; a DM command. The step after it starts for
    /// `next`; without anybody in it the effect is over.
    SettleEffect { effect: EffectId, results: Vec<HpResult>, next: Vec<EntityId> },
    /// Ends the effect without a result; for its author and the DM.
    WithdrawEffect { effect: EffectId },
}

// EngineError gets: EffectNotFound { effect: EffectId, target: Option<EffectTargetId> }   (HTTP 404)
```

### `localtt_engine::effects`

```rust
pub enum EffectAnswer {
    /// The attack on one target, or its save.
    Check { target: EffectTargetId, roll: CheckRoll },
    /// The amounts of one target, or without one those that everybody shares.
    Amounts { target: Option<EffectTargetId>, roll: AmountRoll },
}

pub enum CheckRoll {
    Typed(D20Result),
    /// `None` rolls with the advantage or disadvantage that the sheet gives.
    Engine { mode: Option<RollHint> },
}

pub enum AmountRoll {
    Typed(Vec<RolledAmount>),
    /// `extra` comes on top, such as a smite on this hit alone.
    Engine { extra: Vec<EffectAmount> },
}

pub struct Verdict { pub target: EffectTargetId, pub landed: bool }

/// What one hit does to one creature. A creature that is hit twice is in the list twice.
pub struct HpResult { pub entity: EntityId, pub damage: i32, pub healing: i32, pub temp_hp: i32 }

pub struct EffectView {
    pub id: EffectId,
    pub by: PlayerId,
    pub entity: Option<EntityId>,
    pub name: String,
    pub step: EffectStep,
    pub further: Vec<EffectStep>,
    /// The amounts that can be rolled now, for the author and the DM.
    pub asks: Vec<AmountAsk>,
    pub targets: Vec<EffectTargetView>,
}

/// A critical hit already has its dice doubled here.
pub struct AmountAsk { pub target: Option<EffectTargetId>, pub dice: Vec<EffectAmount> }

pub struct EffectTargetView {
    pub id: EffectTargetId,
    pub entity: EntityId,
    pub name: String,
    pub roll: Option<RollView>,
    /// What the rolls say, for the DM.
    pub suggested: Option<bool>,
    /// What the DM said.
    pub landed: Option<bool>,
    pub amounts: Vec<RolledAmount>,
    /// What the rules make of it. For the DM, and `None` while a roll or a verdict is open.
    pub result: Option<HpResult>,
}

pub enum RollView { Open, Rolled(D20Result), Secret }
```

### `localtt_engine::services`

```rust
/// The waiting effects that concern `viewer`, oldest first.
pub fn effects(state: &dyn WorkingSet, reference: &dyn ReferenceSource, viewer: PlayerId)
    -> Result<Vec<EffectView>, EngineError>;
```

`by`, `entity` and `step` of the view are not in the test. The lines on the screen need them:
"Aria, Fireball: DEX save, DC 15". The protocol mirrors all of it, with `GET
/api/v1/effects` for the read.

## 4. Guarantees

**Rolls**
- `ProposeEffect` rolls nothing. A die falls only for an `Engine` answer.
- The engine rolls what is open and leaves what is answered, so nobody rolls until they like
  the number, and two windows cannot roll twice. A typed number replaces an older one.
- Answers are rolled in the order they are given, and one command takes all of them or none.
- The amounts of an attack are asked for once the DM said that it hits. Earlier they are
  `Malformed`. Everything else can come in any order.
- An attack gets the same extra dice as `RollSpec::Check` with a bonus, such as Bless. Its
  first answer takes the arrow (`ENG-97`).
- An armor class that changes before the verdict counts, so the Shield spell works.
- A natural 20 is suggested as a hit and doubles the damage dice, a natural 1 as a miss.
  The verdict of the DM beats every roll, also for a save (Legendary Resistance).
- Half is rounded down for each hit, over all its damage.
- Too many targets for a spell, such as five darts for three, is not checked. The DM sees it.

**Who sees what**

| | DM | Author | Owner of a target |
|---|---|---|---|
| Effect | all | their own | those that ask their creature for a save |
| Targets | all | those they can see | their own |
| Attacks and amounts | all | all | no |
| Saves | all | their own creatures; else `Secret` | their own |
| Verdict | all | on their attacks | no |
| Suggestion and result | yes | no | no |

- A target that the actor cannot see answers `NotFound`, the same as one that does not exist.
  "See" means a visible row in the actor's battle, or read access to the creature.
- Engine rolls go to the feed like any other. Saves of the DM's creatures are for the DM
  only, whatever the campaign default. Typed numbers make no feed entry of their own.
- When the DM applies a step, the feed gets one public line: who was hit, missed, failed or
  saved. No totals and no hidden creatures.

**All or nothing**
- `SettleEffect` changes every creature and ends the step in one transition. A further step
  is a new effect with a new id, so a second press, a second window or a retry gets
  `EffectNotFound` and hurts nobody twice.
- There is no revision check on the targets: damage is relative, and a goblin that was healed
  in between is hurt from where it is now.
- Every entry goes through the same code as `ApplyDamage`, `Heal` and `SetTempHp`, so death
  saves, temporary hit points and concentration behave as they do today. Two darts are two
  hits and two concentration saves.

**Errors**
- `Malformed`: no steps, no targets, a creature twice where the amounts are shared, a step
  without amounts and without a save, a negative result, `next` without a further step, a
  party chest or a paper as a target.
- `TooLarge`: more than 64 targets, 8 steps, 8 amounts, or 50 effects that wait.
- Everything about the rules is a warning or nothing, as RFC-0001 section 2 asks.

**Life of an effect**
- It stays until it is settled or withdrawn, also across a restart, the end of a battle and a
  switch between groups.
- Deleting a creature takes it off the targets, and the last one ends the effect. Removing a
  player ends theirs.

The types are plain data and `Send + Sync`. Commands run one after another on the campaign's
actor as before, so there is no new concurrency.

## 5. Internal structure

- `commands/effects.rs` has the seven commands. It shares the arithmetic of `hp.rs` and the
  dice and the arrow of `dice_cmd.rs` instead of repeating them.
- `effects/mod.rs` has the types above and the one function that makes a `HpResult` out of
  rolls, verdict and armor class. The armor class comes from `rules::derive`.
- `authz` answers "can the actor see this creature", with the battle rows and read access.
- A change is a `CampaignChanged` event, so open browsers learn of it without a new message.
  The DM's browser also asks again when a target changes.
- Browser: a target list that the cast form and the attack lines share. It keeps
  `Vec<EntityId>` and knows nothing about where the names come from. This is where a map
  plugs in.

Suggested order: core and engine; protocol and server; the lines that ask for rolls and the
DM's panel; the target list in the cast form; attack lines and monsters; the setting.

## 6. Answers

1. **A waiting effect lives in the campaign document** (schema 1.16). It survives a restart.
   Older builds drop the field when they save.
2. **Attack and damage are two parts**, with the DM's verdict in between, as in the book.
   The targets stay, and a further step can go to some of them.
3. **Every roll is asked for**, also the DM's. Rolling by the app is a choice.
4. **Healing goes through the DM too.** A player who heals themselves can still use the hit
   point box.
5. **One public line** in the feed says who was hit, missed, failed or saved.
6. **Resistance is up to the DM**, with the damage type shown and buttons for none, half and
   double. Reading it from the monster's text can fill in the same result later.
7. **The target list and the lines that ask for a roll are in both views**, and the list is
   optional. This widens `PROC-12` from casting to attacks.
