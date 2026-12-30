# RFC-0007: spells and attacks on targets, applied by the DM

| | |
|---|---|
| **Status** | Draft (2026-12-30); nothing is built. Section 6 has the open questions |
| **Scope** | Core types, engine commands, one read, the cast and attack forms, the DM's battle screen |
| **Target test** | `crates/localtt-integration/tests/effects_target.rs`, on the branch `feat/effects-on-targets` until the skeleton makes it compile |
| **Afterwards** | As-built details move to `docs/`, decisions to `docs/decisions.md`, and this file goes away |

## 1. Goals

Today a cast rolls its dice and stops there (`ENG-98`): the DM hears the numbers, rolls the
saves, does the halving and types the damage in. This RFC closes that gap.

- A player says **what hits whom**. The engine rolls, and the DM gets the finished result.
- **Nothing happens to anybody until the DM applies it**, with one press for all targets.
  The DM can change every number first.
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
- Typing in an attack roll made with real dice. Say it aloud, as today. Damage and saves from
  real dice do work: a fixed number is a valid amount, and a save takes a total.

This stays inside RFC-0001 section 1.4 (no automated turn engine), because each change is
still a command of the DM. It reopens two items that `PROC-8` dropped: damage to several
targets in one step, because one press must not stop halfway, and critical hits in the
engine, because the engine now rolls the damage.

## 2. Client usage

The target test plays this through. In short:

```rust
// Aria: 8d6 fire, half after a Dexterity save against 15.
Command::ProposeEffect { entity: Some(aria), effect: fireball, targets: vec![goblin, ogre], audience: None }

// The DM reads what would happen ...
let waiting = services::effects(state, reference, dm)?;

// ... and applies it, as shown or changed.
Command::SettleEffect { effect: waiting[0].id, results }
```

On the screen:

1. **Player.** The form for a cast or an attack gets a list of names: the battle as the player
   sees it, and otherwise the creatures they can see. With names ticked, one press rolls
   everything and sends it. Without names, everything works as it does now.
2. **Everyone** sees the attack and damage rolls in the feed, as today.
3. **DM.** The battle screen shows what waits, for example "Aria: Fireball, 28 fire", with one
   line per target: the save, the result, and buttons for none, half, all and double. "Apply"
   settles all lines. The DM's own monsters use the same flow.
4. **A player whose character is hit** gets "Fireball: DEX save, DC 15" with a button that
   rolls and a box for a number.

`CastSpell` stays a command of its own and comes first: it spends the slot. If the proposal
fails, the spell is cast and can be sent again.

## 3. Public API sketch

### `localtt_core::types` (stored)

```rust
pub type EffectId = Id<PendingEffect>;

/// What hits somebody. The client fills it in from a cast plan, an attack line or by hand.
pub struct Effect {
    pub name: String,
    pub check: EffectCheck,
    /// All of them apply together, such as 2d8 bludgeoning and 4d6 cold.
    pub amounts: Vec<EffectAmount>,
}

/// What decides whether it lands. A bite that also asks for a save is two effects.
pub enum EffectCheck {
    /// It just happens. `each`: every entry of the targets has its own roll, like darts.
    None { each: bool },
    /// One attack and its own damage for every entry.
    Attack {
        kind: AttackKind,
        bonus: i32,
        mode: RollMode,
        /// One is taken for every entry, as `Roll` does it (ENG-97).
        ammunition: Option<InventoryEntryId>,
    },
    /// One roll for everybody; each target saves.
    Save { ability: Ability, dc: i32, half: bool },
}

pub enum RollMode { Normal, Advantage, Disadvantage }

pub struct EffectAmount {
    pub kind: AmountKind,
    pub damage_type: Option<DamageType>,
    pub dice: DiceExpr,
}

pub enum AmountKind { Damage, Healing, TempHp }

/// An effect that was rolled and waits for the DM.
pub struct PendingEffect {
    pub id: EffectId,
    pub by: PlayerId,
    pub entity: Option<EntityId>,
    pub effect: Effect,
    pub audience: Audience,
    /// The rolls that everybody shares; empty when each entry has its own.
    pub shared: Vec<RolledAmount>,
    pub targets: Vec<EffectTarget>,
}

pub struct EffectTarget {
    pub entity: EntityId,
    pub attack: Option<AttackResult>,
    /// The total of the save; `None` while it is open or when there is none.
    pub save: Option<i32>,
    /// The rolls of this entry alone.
    pub own: Vec<RolledAmount>,
}

pub struct AttackResult { pub total: i32, pub natural: i32 }
pub struct RolledAmount { pub kind: AmountKind, pub damage_type: Option<DamageType>, pub total: i32 }

// Campaign gets: pub effects: Vec<PendingEffect>   (schema 1.16, see question 1)
```

`DiceExpr::critical` moves here from the browser, which already has it.

### `localtt_engine::commands`

```rust
pub enum Command {
    /// Rolls an effect and leaves it for the DM. Needs write access to `entity`; without one,
    /// such as a trap, only the DM may.
    ProposeEffect { entity: Option<EntityId>, effect: Effect, targets: Vec<EntityId>, audience: Option<Audience> },
    /// Replaces the targets; a DM command. Whoever stays keeps their rolls.
    AimEffect { effect: EffectId, targets: Vec<EntityId> },
    /// Answers or replaces a save. Needs write access to `target`. `None` rolls it.
    SaveAgainstEffect { effect: EffectId, target: EntityId, total: Option<i32> },
    /// Applies the results and ends the effect; a DM command.
    SettleEffect { effect: EffectId, results: Vec<HpResult> },
    /// Ends the effect without a result; for its author and the DM.
    WithdrawEffect { effect: EffectId },
}

/// What one hit does to one creature. A creature that is hit twice is in the list twice.
#[derive(Clone, Copy)]
pub struct HpResult { pub entity: EntityId, pub damage: i32, pub healing: i32, pub temp_hp: i32 }

// EngineError gets: EffectNotFound { effect: EffectId }   (HTTP 404)
```

### `localtt_engine::services`

```rust
/// The waiting effects that concern `viewer`, oldest first.
pub fn effects(state: &dyn WorkingSet, reference: &dyn ReferenceSource, viewer: PlayerId)
    -> Result<Vec<EffectView>, EngineError>;

pub struct EffectView {
    pub id: EffectId,
    pub by: PlayerId,
    pub entity: Option<EntityId>,
    pub name: String,
    pub check: EffectCheck,
    pub targets: Vec<EffectTargetView>,
}

pub struct EffectTargetView {
    pub entity: EntityId,
    pub name: String,
    pub attack: Option<AttackResult>,
    pub save: Option<SaveView>,
    /// What was rolled, before the save; empty for the owner of a target.
    pub amounts: Vec<RolledAmount>,
    /// What the rules make of it. Only for the DM, and `None` while a save is open.
    pub result: Option<HpResult>,
}

pub enum SaveView { Open, Rolled(i32), Secret }
```

`by`, `entity`, `check` and `attack` are not in the test. The DM's line needs them: "Aria,
17 to hit". The protocol mirrors all of it, with `GET /api/v1/effects` for the read.

## 4. Guarantees

**Rolls**
- The order of the dice is fixed: shared amounts first, then target by target the attack, its
  own damage and the save.
- Damage is rolled for a miss too, because hit or miss is decided when the DM looks. An armor
  class that changes in between counts, so the Shield spell works.
- An attack gets the same extra dice as `RollSpec::Check` with a bonus, such as Bless. The
  client suggests advantage from the sheet, and the person who rolls decides.
- `AimEffect` rolls only for entries that are new, and never takes an arrow.
- A natural 20 hits and doubles the damage dice, a natural 1 misses. Half is rounded down for
  each hit, over all its damage.
- Creatures that the DM owns save at once, with the advantage or disadvantage that the sheet
  gives. All others are open until somebody with write access answers.
- Too many targets for a spell, such as five darts for three, is not checked. The DM sees it.

**Who sees what**

| | DM | Author | Owner of a target |
|---|---|---|---|
| Effect | all | their own | those that ask their creature for a save |
| Targets | all | those they can see | their own |
| Attack and amounts | all | all | no |
| Saves | all | their own creatures; else `Secret` | their own |
| Result | yes | no | no |

- A target that the actor cannot see answers `NotFound`, the same as one that does not exist.
  "See" means a visible row in the actor's battle, or read access to the creature.
- Saves of the DM's creatures go to the feed for the DM only, whatever the campaign default.

**All or nothing**
- A refused proposal rolls nothing and spends no arrow.
- `SettleEffect` changes every creature and removes the effect in one transition. A second
  press, a second window or a retry gets `EffectNotFound` and hurts nobody twice.
- There is no revision check on the targets: damage is relative, and a goblin that was healed
  in between is hurt from where it is now.
- Every entry goes through the same code as `ApplyDamage`, `Heal` and `SetTempHp`, so death
  saves, temporary hit points and concentration behave as they do today. Two darts are two
  hits and two concentration saves.

**Errors**
- `Malformed`: no targets, a creature twice where one roll is shared, no amounts and no save,
  a negative result, a party chest or a paper as a target.
- `TooLarge`: more than 64 targets, 8 amounts, or 50 effects that wait.
- Everything about the rules is a warning or nothing, as RFC-0001 section 2 asks.

**Life of an effect**
- It stays until it is settled or withdrawn, also across a restart, the end of a battle and a
  switch between groups.
- Deleting a creature takes it off the targets, and the last one ends the effect. Removing a
  player ends theirs.

The types are plain data and `Send + Sync`. Commands run one after another on the campaign's
actor as before, so there is no new concurrency.

## 5. Internal structure

- `commands/effects.rs` has the five commands. It shares the arithmetic of `hp.rs` and the
  arrow of `dice_cmd.rs` instead of repeating them.
- `effects/mod.rs` has the one function that makes a `HpResult` out of rolls, save and armor
  class, and the views. The armor class comes from `rules::derive`.
- `authz` answers "can the actor see this creature", with the battle rows and read access.
- A change is a `CampaignChanged` event, so open browsers learn of it without a new message.
  The DM's browser also asks again when a target changes.
- Browser: a target list that the cast form and the attack lines share. It keeps
  `Vec<EntityId>` and knows nothing about where the names come from. This is where a map
  plugs in.

Suggested order: core and engine; protocol and server; the DM's panel; the target list in the
cast form; attack lines and monsters; the save prompt for players.

## 6. Open questions

Questions 1 to 3 block the skeleton, because they shape the types.

**1. Where does a waiting effect live?**
- A: in the campaign document, schema 1.16. Survives a restart, and open browsers are told
  already. Older builds drop the field when they save.
- B: in the server's memory. No schema change, but a restart loses it, and the engine would
  hold state outside the store for the first time.
- **Recommended: A.**

**2. Attack and damage in one press, or in two?**
- A: one press. The DM applies once per attack. A smite after a hit is a second effect without
  a roll to hit. A critical range of 19 and 20 needs the DM's "double" button, which also
  doubles the fixed part.
- B: the attack first, the DM says "hit", then the damage. Closer to the book for smites, but
  the DM presses twice for every attack, and the player waits in between.
- **Recommended: A.**

**3. Who rolls the save of a player's character?**
- A: the player is asked, and the DM can answer for somebody who is away. The effect waits.
- B: the engine rolls for everybody at once. Faster, but takes away a roll that people enjoy.
- **Recommended: A.**

**4. Does healing go through the DM as well?**
- A: yes, one rule for everything. A player who heals themselves can still use the hit point
  box as today.
- B: applied at once when the actor may write to every target. Saves a press, but the same
  button then sometimes waits and sometimes does not.
- **Recommended: A**, and B later if the presses annoy.

**5. What do players hear when the DM applies it?**
- A: one public line in the feed: "Fireball: Goblin 1 failed, Goblin 2 saved" or "hit" and
  "missed". No totals, no hit points, and hidden creatures are left out.
- B: nothing; the DM says it.
- **Recommended: A.** The DM would say the same words.

**6. Resistance and immunity?**
- A: the damage type is shown, and the DM has the buttons for none, half and double.
- B: read them from the monster's text. Often fails on phrases such as "from nonmagical
  attacks", and needs new fields on the sheet.
- **Recommended: A** now. B can fill in the same result later.

**7. Simple or expanded view?**
- A: the target list and the save prompt are in both views, and the list is optional. Naming a
  target is what one does at a table, and a save that waits already affects play.
- B: the target list only in the expanded view.
- **Recommended: A**, which widens `PROC-12` from casting to attacks.
