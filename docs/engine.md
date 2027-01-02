# localtt engine

As-built contract for `localtt-engine`: commands and the executor, rules
derivation, dice, authorization and the read services. Product intent is in
[`RFC-0001-localtt.md`](../RFC-0001-localtt.md); the corresponding decision
rationale is in [`decisions.md`](decisions.md). The code and tests are the
authority where this document and the implementation disagree.

## 1. Module map

- `executor` - the one `Executor`, which owns the working set and the command
  environment and takes the store per call, and the `Plan` it returns for one
  command (`plan -> persist -> commit`).
- `commands/` - `command` (the `Command` enum and its spec types), `env`
  (`CommandEnv`), `transition` (`Transition`, `Event`), `dispatch`, `support`
  (target loading, stamping, transition assembly) and one handler module per
  area (`clock`, `hp`, `inventory`, `trading`, `casting`, ...).
- `state` - `WorkingSet`, `WorkingSetMut`, `LoadedCampaign` and the expiry index.
- `clock` - exact campaign-clock arithmetic, including dawn crossings.
- `rules/` - `derive` and `roll_parts`; pure, no I/O.
- `dice/` - composition and roller. The notation parser and cap validation are
  `localtt_core::dice`; `dice::parse` and `dice::validate` map its `DiceError` onto
  `EngineError` with identical variants and messages.
- `authz/` - access predicates, entity/campaign views and feed visibility.
- `import` - reads the fields of a filled-in sheet into a draft (section 6.1), and takes a
  character that a file carried.
- `transfer` - what of a character leaves a campaign, and enters one (section 6.3).
- `merge` - a character from a file brought together with the one in the campaign
  (section 6.4).
- `casting` - what a spell takes and what the sheet has for it (section 4.5).
- `effects` - what waits for rolls and for the DM, as each person sees it (section 4.11).
- `level_up` - one more level: the choices, the new sheet and the plan (section 4.7).
- `creation` - a new character: the choices, its sheet and the plan (section 6.2).
- `chat` - the pages of the chat and its limits (section 4.12).
- `services` - list/get/campaign/roster/sheet/check/level-up/update/feed/chat reads over a
  `WorkingSet`.
- `content` - the engine-owned content model, the `ReferenceSource` port,
  `EmptyReference` and `materialize_content` (the content-resolution step
  of derivation, shared by the command handlers and the read services).
  `content::browse` lists entries with the facts they are filtered by
  (`CONTENT-34`).
- `error` - `EngineError`, `Warning`, `WarningCode` and `ElementRef`.
- `ports/` - `CampaignStore` (with `StatePatch::validate`, the patch-shape rules
  the engine asserts and every store re-checks) and `Rng`.
- `testing` (feature `testing`) - `BoundExecutor` and the bare-statblock helper
  functions the contract suites use; see section 2.

The engine depends on `localtt-core` only. The store, die and content ports are
object-safe traits owned by the engine and implemented by `localtt-adapter`;
`CommandEnv` bundles the clock, content, dice and id sources and is implemented
by the composition root. File concerns stay out of the engine: the export
envelope (`ExportBundle`) and the `StoreBackup` capability are adapter types.

## 2. Commands and the executor

A command is a typed intent, not a whole-document replacement. Handlers are
pure over the working set: they return a `Transition` containing the upserts,
feed appends, events and warnings. `Executor::plan_as(actor, command)` runs the
authorization pre-check and the handler and returns a `Plan`; building the plan
also:

1. asserts that every upsert advances `rev` by exactly one, or starts a created
   entity at `rev = 1`;
2. asserts the patch shape (upserts strictly ascending by id, plus
   `StatePatch::validate`: no duplicate or removed-and-upserted entity, feed
   appends strictly ascending and not below the trim cutoff).

The caller then writes `Plan::patch()` to its store and calls `Plan::commit()`,
which applies the patch to the in-memory working set and returns
`Executed { warnings, events }`. `Executor::execute_as(store, actor, command)`
runs the whole sequence against a `CampaignStore`.

This is durable-before-visible (`ENG-2`): a failed store write leaves the
working set untouched, and no event is published for an uncommitted command. A
`Plan` borrows its executor mutably, so a second command cannot be planned
until the first is committed or dropped, and a dropped plan changes nothing.
`Executor` owns the working set and the environment and takes the store per
call, so the server actor keeps one executor for the life of the process and
runs `StoreBackup::sync` between commands without taking it apart. It is `Send`
but deliberately not `Sync`; the server serializes access.

Every client mutation must come through `plan_as` or `execute_as`, which check
the actor first and record it for attribution and the audit trail. The
unauthenticated paths (`Executor::plan`/`execute`, `commands::apply`) and the
pre-command helper functions (`level_up`, `summon_from_template`,
`give_handout`, `begin_concentration`, and `testing::{apply_damage, heal,
set_temp_hp, spend_resource}`) exist only for the engine's own tests and behind
the `testing` feature, which the contract suites enable. `testing::BoundExecutor`
pairs an executor with a store so those suites keep a short call shape.

`CommandEnv` has four required methods: `now`, `reference`, `roll` and
`new_uuid`. A missing capability is a compile error; an environment with no dice
answers `roll` with `EngineError::Environment`. Handlers draw every element id
they create from `new_uuid` through `<dyn CommandEnv>::new_id`, so a command is
replayable over a deterministic environment. The production environment returns
UUID v7, so ids keep their time order.

Clock, group, roster, handout and initiative-order commands are DM-only, except
`SetInitiative`: the DM may add or update any statblock, while a player may only
update a queued row whose statblock they already own. Its optional `hidden` is for the
DM alone; without it a row keeps its state. `EndTurn` is for the owner of the creature and the
DM. It names whose turn it ends and then advances; when that turn is over already, or a hidden
creature acts, nothing happens (`ENG-110`). Warnings about the sheets of others, which a dawn
in a new round can bring, stay out of a player's answer. Advancing the initiative
queue selects the next participant who can act (section 4.8) without moving the clock; wrapping from the
last participant back to the first moves the clock by one round
(`SECONDS_PER_ROUND`, 6 seconds), reusing the clock transition path so status
expiry and dawn recharge run normally. Commands that mutate an
existing document take an optional `expected_rev: Option<u64>` compare-and-swap;
a mismatch is `Conflict`. `UpdateCharacter` requires it, because the player decided about
that version. Transfers carry one revision per side
(`expected_source_rev`, `expected_destination_rev`). `CreateEntity` has no
revision to compare, and `Roll` is append-only. The campaign document itself
has no revision in the current wire contract, so campaign-level CAS remains
deferred.

## 3. Rules derivation

### 3.1 Inputs and output

`rules::derive(&StatblockEntity, &RulesContext)` is pure. `RulesContext` carries
the campaign instant and a materialized `BTreeMap<RefId, ContentEntry>`; the
caller resolves references and missing entries degrade with warnings.
`DerivedSheet` contains:

- `values: BTreeMap<StatKey, DerivedValue>`;
- `resources: BTreeMap<ResourceId, DerivedResource>`;
- `slots: SlotMaxima` with regular spell slots and optional pact slots;
- `hit_dice: BTreeMap<u8, i32>`;
- `warnings: Vec<Warning>`.

`DerivedValue` keeps `computed`, `override_value` and `effective` separate, plus
the contribution `breakdown` and an optional advantage/disadvantage `hint`.
`effective` is the override when present, otherwise the computed integer. The
computed value is never replaced, so override drift stays visible. Group keys
expand into their members and are never stored as values themselves.

### 3.2 Formula evaluation

The full `Formula` language is supported: `Const`, `ProficiencyBonus`,
`AbilityMod`, `Level`, `ClassLevel`, `Add`, `Sub`, `Mul`, `Min`, `Max` and
`FloorDiv`. Arithmetic is saturating `i32`. `FloorDiv` by zero is unevaluable:
a resource maximum becomes `None` with `FormulaUnevaluated`, and a modifier
contributes nothing with a warning scoped to its source.

`AbilityMod` reads the final computed score, except in the two bootstrap stages:
a proficiency-bonus contribution sees the stored scores and the pre-contribution
bonus; an ability contribution sees the staged proficiency bonus but still the
stored scores. Nothing after the score stage reads a stored score.

A `Dice` leaf in a static context evaluates to zero. A resource maximum
containing one is unevaluable; a modifier value containing one contributes zero
and warns `DiceInStaticContext`.

### 3.3 Contribution pipeline

Sources are collected in this order: the rules base, features in document
order, inventory item modifiers in document order, then status modifiers in
document order. Within one source, modifier order is preserved. Staging then
groups by operation, so the ordering below decides the arithmetic.

For one value, `Set` operations apply first (last wins), then `Add`, then
`Min`/`Max` clamps. `Min` raises the running value to its operand; `Max` lowers
it. An `Add` with no running value starts at zero. A clamp with no running
value is recorded in the breakdown and changes nothing. The breakdown records
every applied contribution in application order, including replaced `Set`s.

Advantage and disadvantage never change `computed`; they cancel pairwise and
the remainder becomes `hint`. `None` means no hint contribution applied;
`Some(Normal)` means equal counts cancelled. Overrides win for `effective` but
never replace `computed`, and downstream bases use `computed`.

Evaluation stages, in order: proficiency bonus; ability scores; ability
modifiers; saves; skills; passive scores; AC; initiative; speed; spell DC and
spell attack; weapon attacks; custom keys; resources; slots; hit dice.

### 3.4 Derived keys

Every statblock derives `proficiency_bonus`, the six `ability.*`, the six
`ability_mod.*`, the six `save.*`, all `skill.*`, all `passive.*`, `hp.max`, `ac`,
`initiative`, `speed` and the four `turn.*` (section 3.16). `spell.dc` and `attack.spell` exist only when the
entity has a spellcasting block; the first block's ability drives both.
`attack.melee` and `attack.ranged` appear only when a contribution targets them,
directly or through the `Attack` group.

Structural bases:

- ability score = the stored score;
- ability modifier = `floor((final score - 10) / 2)`;
- save = ability modifier plus proficiency when the save is proficient;
- skill = ability modifier plus proficiency, doubled with expertise;
- passive = 10 plus the skill, and 5 more or less with advantage or disadvantage on it;
- initiative = dexterity modifier;
- `turn.attacks`, `turn.actions`, `turn.bonus_actions`, `turn.reactions` = 1, and more attacks
  from Extra Attack or Multiattack (section 3.16);
- speed = `speed.walk_ft`, less 10 in armor that is too heavy (section 3.5);
- spell DC = 8 + proficiency + casting ability modifier;
- spell attack = proficiency + casting ability modifier.

These bases read the score-derived modifier, not the `ability_mod.*` value. A
contribution to `ability_mod.*` moves that key only.

Proficiency bonus uses total character level clamped to 1..=20, or challenge
rating for creatures (CR 0-4: 2, 5-8: 3, 9-12: 4, 13-16: 5, 17-20: 6, 21-24: 7,
25-28: 8, 29-30: 9). A sheet with neither levels nor CR gets 2.

Group contributions are resolved once against the settled environment and the
result is copied to every member; they are not re-evaluated per member. A
warning is emitted once per contribution, not once per member. The `Attack`
group reaches the deferred melee/ranged keys too; `attack.spell` stays gated on
a spellcasting block.

### 3.5 Armor and AC

Equipped, usable body armor candidates contribute `base_ac + dex`, where
`max_dex_bonus` clamps the modifier, `Some(0)` means the armor ignores Dexterity
entirely and `None` is uncapped; the highest wins and ties keep the earliest
entry. Without body armor, AC starts from base 10 plus the dexterity modifier.
The highest equipped shield bonus wins, ties keeping the earliest. More than one
body armor warns `OverArmored` once; likewise more than one shield. Both warnings
are element-less. An equipped body armor whose strength requirement exceeds the
final Strength score warns `StrengthRequirement` and takes 10 feet of speed, unless the
race is a dwarf, but still applies.

Worn armor also changes rolls (`ENG-92`). The kind of an armor follows from its Dexterity
cap: none is light, zero is heavy, anything else is medium. Armor or a shield that the
armor proficiencies on the sheet leave out warns `ArmorProficiency` and gives
disadvantage on `ability_mod`, `save` and `skill` with Strength or Dexterity, on
`initiative`, `attack.melee` and `attack.ranged`, and it hinders casting. What the text
does not settle counts as proficient, and so does an empty armor box unless the weapon box
is filled. Otherwise an armor with `stealth_disadvantage` gives it on `skill.stealth`. Two
reasons on one roll count once.

### 3.6 Attunement, quantity and conditions

Every entry with `attuned == true` counts, whether or not the item requires
attunement. More than three warns `OverAttunement` once per derivation; the
over-limit entries still contribute. An equipped item that requires attunement and has
none warns `NotAttuned`, and a weapon does not add its own `bonus` until then; its other
modifiers follow their conditions. An entry with `qty <= 0` that would
contribute is excluded and warns `ZeroQuantity`; an entry that could not
contribute anyway is silent.

`when: None` applies unconditionally. `Equipped` and `Attuned` gate inventory
entries only and are never satisfied by features or statuses.
`StatusActive { name }` matches an unexpired status by name, case-insensitively;
a timed status is expired when `now >= expires_at` but stays on the sheet (soft
expiry). `Custom` is unmodeled, is skipped, and warns `UnmodeledCondition`.
An entry with an `unidentified` look contributes as usual, but its labels and warnings
name the look, and modifier notes are dropped (`ENG-75`).
`All`, `Any` and `Not` combine conditions and nest. A `Custom` part only makes the
whole unmodeled while the other parts leave the answer open.

Warning messages are human text, not a contract. Warnings caused by a source's
contribution carry that source's element; `OverArmored`, `OverAttunement` and
`UnmodeledClass` carry none. Every derive warning carries the entity id.

### 3.7 Resources, slots and hit dice

Every stored resource gets a `DerivedResource` whose `max` is the evaluated
formula, or `None` with `FormulaUnevaluated`. `current` is not clamped during
derivation; command spend/restore semantics still apply.

The engine knows no class by name. A class line gets its hit die and caster
progression from a `ContentData::Class` entry: a linked class by id, a typed name
from the best-ranked class entry of that name, ignoring case; a subclass is found the
same way. The caller resolves
both before deriving (`materialize_content`).

Regular spell slots come from the 2014 multiclass table. One spellcasting class
uses its own progression, rounded up: every level of a full caster, half the levels
of a half caster, a third of a third caster's. Several add up the levels of each
progression and round down. A half caster below level 2 or a third caster below
level 3 does not count yet. Pact classes stay out of that sum; their slots come from
the Pact Magic table. Levels above 20 clamp to the table end.

Hit-dice pools sum class levels by die. When `EditStatblock` changes the class
lines, a stored slot or hit-die tracker whose constant maximum equals what the old
lines granted moves to what the new lines grant, and what was spent stays spent. A
maximum set by hand, and a tracker of a kind the new lines no longer grant, stay as
they are.

Class features follow the lines the same way (`ENG-79`). When `EditStatblock` changes
the lines, features that are newly granted are added as entries that refer to the class,
and those no longer granted are removed, unless someone wrote on them. A name that is on
the sheet is not added twice, and a feature removed by hand does not return. A subclass
brings its own features in the same way. The choice of a subclass, ability score
increases and improvements of an earlier feature are in the class data but not put on the
sheet. `CreateEntity` does the same for a sheet that lists no
features, and gives a sheet without saves those of its first class.

A line can also set its own `hit_die` (2 to 20 sides) and `caster` progression. They
win over the class, which covers homebrew classes and subclasses that cast.

A linked class that is not loaded warns `UnresolvedReference`; a typed name with
neither class data nor its own hit die warns `UnmodeledClass`. Its levels still count
toward total level and proficiency bonus. Subclasses and unarmored defense are
deferred.

### 3.8 Rest recovery

`ShortRest` refills `Recharge::Short` resources and clears
`UntilRest { rest: Short }` statuses. `LongRest` does the same for long
recharges and additionally:

- reduces exhaustion by one (saturating), unless the creature had to go without food;
  too many days without it add a level instead;
- sets `hp.current` to the hit point maximum of section 3.12, once the statuses that the
  rest ends are gone, leaving temporary HP untouched;
- resets death saves to 0/0;
- regains `max(1, max / 2)` dice per hit-die resource, clamped to its maximum.

A maximum that is a formula counts with the value the sheet shows for it, never below
zero (`ENG-85`). One without a value, such as a division by zero, is skipped with
`FormulaUnevaluated`.

An optional clock advance is applied as part of the same transition. A rest
target that is also dawn-refilled stays one revision.

`Rest` is the same for the whole table and what the browser sends (`ENG-77`): a DM
command with a kind, the creatures that rest and a duration above zero. The clock
moves once, with expiries and dawn recharges, and then each creature named recovers.
One unknown creature refuses the whole rest. With `rations`, every character among them
eats one on a long rest, and a `Hint` says who had none (`ENG-96`) and so stays exhausted.
`AdvanceClock` never counts as a rest.

A character without a ration gets a status `Without food: 1 day`, which counts on with every
such rest (`ENG-101`). After `max(1, 3 + ability_mod.con)` days, each one more is a level of
exhaustion, up to 6. A ration ends the count, on a rest or with `UseItem`, and so does a long
rest that does not count food. The count is in the name of the status (`localtt_core::tally`),
so the DM can end it, or start one by hand.

### 3.9 `roll_parts`

`roll_parts` derives the sheet, reads the stat's effective integer as `flat`,
and collects dice terms from the same collection pipeline. A dice leaf is
representable when it sits in an `Add`/`Sub` chain over otherwise
integer-evaluable operands. A dice leaf under `Mul`, `FloorDiv`, `Min` or `Max`
makes `roll_parts` return `Malformed`, because the roller cannot express a
scaled die as terms. `Malformed` also when the stat has no value or its
effective value is not an integer override. The flat value and dice terms agree:
every dice leaf contributes zero to `computed`.

### 3.10 Weapon attacks

`DerivedSheet.attacks` lists one line per inventory entry that is equipped,
usable, resolves to an item, carries `ItemProperties::Weapon` and has damage
dice. Lines keep inventory order; quantity gates the line rather than repeating
it. An unresolved reference, a carried or stowed weapon, a damage-less weapon
and a non-positive quantity produce no line. A weapon with a non-positive
quantity warns `ZeroQuantity` like any other contributing item.

Ammunition weapons are ranged and use the Dexterity modifier; other weapons are
melee. A finesse weapon uses the higher of the final Strength and Dexterity
modifiers, with a tie keeping Strength; every other melee weapon uses Strength.
The proficiency bonus is left out when the sheet lists weapon proficiencies and none
covers the weapon by name or category; what the text does not settle counts as proficient,
and `proficiency` says which it was (`ENG-84`).
The attack bonus is `Set(ability modifier)` plus `Add(proficiency bonus)` staged
against `attack.melee` or `attack.ranged`, so matching modifiers and the
`Attack` group apply with the usual staging rules, and advantage or disadvantage
contributions become the line's hint. The generic attack keys and their
overrides do not feed a weapon line: a per-weapon key is out of scope. The
damage bonus is the same ability modifier. A weapon in the state `BothHands` counts as
equipped and deals its versatile damage as its damage (`ENG-95`). Versatile dice, damage type and
range are copied from the weapon for display. A weapon's own `bonus` counts for the attack
and damage of that weapon alone (`ENG-76`). `shield_in_the_way` says that the attack, or
its versatile damage, takes the hand of an equipped shield (`ENG-93`). `ammunition` is
the line of the inventory that a bow, crossbow, sling or blowgun shoots, by the names of
both, and how many are left; without such a line it is absent (`ENG-97`).

`IdentifyItem`, and adding an entry with an `unidentified` look, are for the DM.

The add-inventory command accepts a reference only when its `RefId` kind is
`item`; any other kind is `Malformed`. A missing item entry is still accepted and
degrades with `UnresolvedReference` during derivation.

### 3.11 Checking a sheet

`rules::check` compares a character with the rules and returns `Finding`s (`ENG-80`).
`services::check_sheet` runs it for a viewer who may read the whole sheet;
`services::check_draft` runs it for a character that is not in the campaign, together
with numbers someone wrote down.

| Compared | How |
|---|---|
| Written values, slots and hit dice | must equal the calculated ones |
| To-hit bonus of a written attack | the weapon with exactly that name, with the proficiency bonus unless the sheet does not cover it, plus up to 3 for magic |
| Maximum hit points | must be possible with the hit dice, Constitution and what the race and subclass add |
| Saves | those of one of the classes; more are expected from level 14 |
| Skills | class, subclass and two from the background, plus 2 for species and feats; as many from the list of one class as it lets one choose |
| Expertise | as many skills as the classes give, less one for the thieves' tools |
| Subclass | chosen once the class has the level for it |
| Options, such as fighting styles | as many as the classes give (see below) |
| Cantrips and spells | what the class knows or can prepare, plus 2 cantrips and the spells a subclass has always prepared; a class that prepares may list more than it has ready, but not fewer than it could; a spell without a level may be the missing one |
| Spell levels | no higher than the highest slot, except with Pact Magic |
| Spell lists | a spell that the reference knows is on the list of a class here or its subclass, less those that may come from any class |

The spells in a block named after the race are not compared: they are on no class's list.

A sheet has no box for a chosen option, so `rules::choices` looks for it among the
features: an entry with its name (`Defense`), or one that names the feature and the option
in its name or text (`Fighting Style: Defense`). What follows the name of the feature counts
too when no source lists it. Two classes that give the same choice share one total.

An overridden stat was changed on purpose and is not reported. Damage is not compared,
because fighting styles and feats change it. When a class has no data, only written
values and attacks are compared, and `unknown_classes` names it.

### 3.12 Exhaustion and the hit point maximum

`hp.max` on the sheet is what is written. What counts is `rules::hp_maximum`, the derived
`hp.max` (`ENG-100`): the written number, plus what features and statuses add or take,
halved from the fourth level of exhaustion, never below zero. An override wins. Items do
not change it and warn `UnmodeledCondition`, so that a view, which has no reference at
hand, shows the same number. An ability modifier in such a formula reads the stored score.

Healing, hit dice, rests, the check for a killing blow and a written number of hit points
all use it. When a command makes it fall, the current hit points fall with it; when it
rises again, nobody is healed. Hit points that were above the maximum before stay. A
status that runs out with the clock counts as such a command. `StatblockView.hp_maximum`
has it when it differs from the written one.

The levels of exhaustion add up (`ENG-99`):

| Level | Effect on the sheet |
|---|---|
| 1 | disadvantage on `ability_mod`, `skill` and `initiative`, so passive scores lose 5 |
| 2 | `speed` halved, after everything else |
| 3 | disadvantage on `save` and `attack` |
| 4 | `hp.max` halved |
| 5 | `speed` 0 |
| 6 | warns `Deadly`, as does a maximum of 0; nothing else happens |

A roll that has disadvantage from armor does not get it twice.

### 3.13 Travel

`Travel` is time passing for the table, like `Rest` (`ENG-102`): a DM command with the
creatures that go under their own power, 1 to 24 hours, and optionally the number of saves.
The clock moves once, with expiries and dawn recharges. One unknown creature refuses it.

Each creature has a status `Travelled: 6 hours` until its next long rest
(`localtt_core::tally`). For every hour past the eighth it owes a `save.con` against
`10 + 1` per hour past the eighth, and a failure is a level of exhaustion. The engine rolls
none of them (`PROC-14`): they wait as an effect "Forced march" (section 4.11) with one step
for each hour, so a level counts for the next save. Creatures that start with different hours
behind them get an effect each. Whoever is immune to exhaustion or has six levels owes none.

`saves` replaces the number that the hours ask for: more for hours of swimming, 0 for a
cart, whose hours are then not counted. Distance, pace, terrain and mounts are not modelled.

### 3.14 Split party

`Campaign.clock` and `Campaign.initiative` belong to the group that is played. Every other
group is in `Campaign.split` with its members, its own clock and its own battle, and stands
still (`ENG-103`). Whoever is in no group, such as a monster, belongs to the paused battle
that lists it, else to the group that is played. `Campaign::time_of` is the time for one
creature; statuses, sheets and rolls use it.

- `SplitParty` takes a name and the creatures that leave. The first split makes the group
  `Party` of all characters and what the players own. Whoever leaves is out of the running
  battle. Someone has to stay, and nobody can leave a group that is paused.
- `SwitchGroup` swaps clock and battle. No time passes for anyone.
- `MeetGroup` lets a paused group join the one that is played. Whoever is behind catches up:
  their statuses run out and their dawns happen now. It is refused while the group that is
  behind is in a battle, because its rounds have to be played first. Two battles become one,
  sorted by initiative, in the turn and round of the one that is played. After the last
  meeting `split` is gone.

`Rest`, `Travel`, `SetInitiative` and a rest of one creature that takes time are refused for
someone who is paused. Everything else works on them. The feed keeps the order in which
things were played, so its in-game times can jump back.

### 3.15 Resistances and immunities

`StatblockBody.defences` has the four boxes of a stat block as text: damage vulnerabilities,
resistances and immunities, and condition immunities. `DerivedSheet.defences` reads them and
what else protects the creature, each line with its source (`ENG-107`):

- its features: their own text, else the section of the race, class or subclass with that name;
- items that it uses, and is attuned to where they ask for it: their description. A type that
  the text leaves open ("one damage type") comes from the notes of the entry, such as `fire`;
- its statuses: their text, such as `resistance to fire damage`. Petrified and Rage need none.

`DerivedDefence::against` says what a line means for a damage type and the `AttackQuality` of
the hit: magical, silvered, adamantine. `from nonmagical attacks`, `that aren't silvered` and
`all damage except force` are read. A part with any other word covers nothing and is a
remark for the DM; two SRD monsters have one. Grants with a condition ("while you are below
half your hit points") are not read either.

`DerivedAttack.qualities` comes from the weapon and its ammunition: a magic item, a bonus of
its own, attunement, or the words `magical`, `silvered` or `adamantine` in its name or notes.
An unidentified weapon gives nothing away. A written attack line says it in the damage, such
as `1d8+3 slashing (magical)`. Spells are always magical.

A status that the creature is immune to is put on it all the same, with the warning `Immune`;
so is exhaustion. Diseases are statuses whose name says so. Whoever is immune to exhaustion
takes none from hunger, and owes no saves on a forced march.

### 3.16 What a turn costs

Each row of the initiative order counts the attacks, actions, bonus actions and reactions of
its creature as `used` of `of` (`ENG-112`). The counts are bookkeeping and refuse nothing:
whoever acts without one left gets the warning `TurnOverspent`.

- **How many there are** is derived. Attacks start from the best of Extra Attack (the class
  lines count, and so do the features on the sheet), Thirsting Blade and the Multiattack text
  of a monster; these do not add up. Where that text offers a choice, the first one counts.
  Modifiers and overrides of `turn.*` change each number, such as an extra action from Haste.
- **They come back** when the turn of the creature begins, as many as the sheet says then.
  A change of the sheet in the middle of a turn counts from the next one.
- **The first attack takes an action** and opens its other attacks; those take nothing more.
  When they are used up, the next attack takes another action. An attack counts once per target.
- **A spell** takes what its casting time says; longer times take an action.
- **Out of its own turn** whatever a creature does is one reaction. Before the battle has begun
  nothing counts.
- **A refill** is for this turn alone. Using a tracker whose name starts with `Action Surge` in
  one's own turn gives one more action. Anything else is added by hand.
- `SetTurnUse` writes one count, `used` of `of`, up to 20. Withdrawing an effect gives
  nothing back; that is a press on the box.

## 4. Dice

### 4.1 Grammar

Tokens are non-negative integer literals, the pool token, `adv`, `dis`, `+`,
`-`, `*`, `(`, `)`. ASCII whitespace between tokens is ignored; `adv`/`dis` may
be separated from their `(`. A pool token is a contiguous `N d M` with an
optional `khN`/`klN` suffix. Whitespace inside a pool token is a syntax error.
Keywords are lowercase only; `D`, `KH`/`KL` and a bare `d20` are refused.

```
expr   = term (("+" | "-") term)*
term   = factor ("*" factor)*
factor = "adv" "(" expr ")" | "dis" "(" expr ")" | pool | number | "(" expr ")"
pool   = number "d" number keep?
keep   = ("kh" | "kl") number
number = DIGIT+
```

Parentheses are transparent to the AST. There is no unary minus and no constant
folding. A numeric literal that does not fit `i32` is `Malformed`.

### 4.2 Caps

| Cap | Limit | Exceeded | Illegal below/inside |
|---|---|---|---|
| `Roll.count` | 100 | `TooLarge { what: "dice count", limit: 100 }` | `Malformed` |
| `Roll.sides` | 1000 | `TooLarge { what: "dice sides", limit: 1000 }` | `Malformed` |
| `Keep` count | pool `count` | - | `Malformed` |
| Expression depth | 16 | `TooLarge { what: "expression depth", limit: 16 }` | - |
| Expression terms | 32 | `TooLarge { what: "expression terms", limit: 32 }` | - |

Count is `1..=100`, sides `2..=1000`, keep count `1..=count`. Depth is the node
count on the longest root-to-leaf path; a bare die is 1. Terms count every AST
node, with parentheses transparent. `parse` never returns an AST that
`validate` would reject. Composed plans are validated before rolling, so
sheet-derived dice meet the same caps as client input.

### 4.3 Composition and roller

`dice::compose(base, &RollParts)` wraps the base in the hint, adds the flat part
when non-zero, then appends one attributed term per `DiceTerm`. The result is a
`RollPlan`; `roll` is infallible once the plan is valid.

Roller semantics:

- one `TermResult` per `TermPlan`, in order, with `source` copied;
- `Roll` draws `count` dice in order; `kh`/`kl` keep the requested count, ties
  keeping the earliest die in roll order;
- `Add`/`Sub`/`Mul` operate on term totals and concatenate dice left-then-right;
- `adv`/`dis` evaluate the inner expression twice, first draw first; the higher
  (or lower) total wins and equal totals keep the first evaluation; the loser's
  dice stay visible with `kept: false`;
- a kept d20 carries its own face, so a client can still spot a natural 1 or 20;
- all arithmetic saturates, so `roll` cannot panic;
- the roller draws exactly as many dice as the plan requires and never draws
  ahead.

### 4.4 RNG

`ports::rng::Rng` is the die source. Randomness is always injected, never read
from a global source in engine code. `localtt-adapter::rng::ChaChaRng` provides
seeded replay. A seeded bounded test in the adapter checks face coverage; the
integration target suite stays exact and offline-fast.

### 4.5 Roll, casting, spell and resource commands

`RollSpec::Expression` rolls a client expression and records an optional target
stat for context only. `RollSpec::Check` derives the flat part, attributed dice
and hint, then rolls `1d20` composed with them. Its optional `bonus` replaces the
flat part, so an attack line rolls with its own number and still gets the dice and
hint of `attack.melee` or `attack.ranged`. `ability_mod.*` rolls a plain ability
check; the `check` group covers skills only and does not reach it. The actor comes from
`execute_as`; the feed entry records the composed expression, the result,
context and audience. A `None` audience uses the campaign default.

`CastSpell` (`ENG-90`) resolves the spell entry, spends the slot, takes the material and
starts concentration when the resolved spell requires it or the client requested it.

- The slot is a tracker, or a kind of slot that a class gives; the first one spent starts
  its tracker. Without a slot it is a cantrip, a ritual or paid by something else.
- A slot below the spell and a cantrip with a slot are `Malformed`, and so is a declared
  upcast that does not fit. An empty slot warns `ResourceOverspent`.
- The level is the one of the resolved content, else the stored `SpellEntry.level`. An
  unresolved reference casts with `UnresolvedReference`.
- A material with a price, or one that the spell uses up, is an inventory line that the
  client names; one of it is gone if the spell uses it up. For any other material a
  component pouch or a focus of the spell's class has to be carried or equipped.
  Otherwise it warns `MissingMaterial`. A focus that does not say its kind and a class
  outside the 2014 rules match anything.
- Conditions that take away actions, or the voice of a spell with a spoken part, warn
  `CastHindered`, and so does worn armor without the proficiency (section 3.5) and a
  spell with gestures or a material when both hands are full: with a shield and a weapon,
  or with two light melee weapons (`ENG-93`) while nothing is held with both hands. An
  equipped focus or a holy symbol is in hand already and makes the gestures of a spell
  with a material; War Caster makes any.
- A `Hint` in the feed says who cast what with which slot. What the spell does to whom is
  up to the table.

`services::cast_plan` says all of this before the cast and stores nothing: the slots of at
least the level with what is left, the components, the focus and the likely material, what
is in the way and which concentration ends. Both use the check in `casting`.

The plan also has what there is to roll (`ENG-98`), if the reference knows it: the bonus of
the spell attack, the saves with the DC, and the damage or healing at each level that a slot
can pay. The numbers are those of the block that has the spell, so a second class casts with
its own ability. A step is one or two slot levels, as the spell says; for a cantrip it is
reaching character level 5, 11 and 17. A step adds dice, a fixed number, or one more dart.
The client rolls them as `RollSpec::Check` with the bonus and as `RollSpec::Expression`.

`AddSpell`, `EditSpell` and `RemoveSpell` manage the sheet's spell list. A name is
trimmed and must be non-empty, a level above 9 is `Malformed`, and a reference
whose kind is not `spell` is `Malformed`. `AddSpell` appends to an existing block
or creates a new one from a source and ability. `EditSpell` is a full replacement
of the client-editable fields, so clearing the reference or level stores `None`.
`RemoveSpell` keeps the block, because the block carries the source and ability.

`AddResource`, `EditResource` and `RemoveResource` manage tracked resources. A
name is trimmed and must be non-empty; a spell-slot level must be `1..=9`, a hit
die's sides `4..=12`, and a constant maximum non-negative. A new resource starts
at its maximum, calculated or not. `EditResource` is partial, cannot change the kind,
and clamps `current` to a new maximum unless `current` is supplied too.

`BeginConcentration` replaces every existing concentration status and appends
the new one from the `StatusSpec`. `EndConcentration` removes every
concentration status. Each replaced or ended status appends a
`ConcentrationEnded` feed entry.

`SpendHitDie` reads the CON modifier through `rules::derive`, takes the number that a person
gives in `roll` or rolls the die, heals `max(0, total)`, allows overspending with a warning, and appends a roll
feed entry. A long rest regains `max(1, max / 2)` hit dice per hit-die pool.

`ApplyDamage` appends a concentration-save hint when the entity has an
unexpired concentration status: DC `max(10, damage / 2)`, using the damage
operand before temporary-HP absorption. Damage that leaves the entity at 0 hit
points or below ends the concentration instead, with a `ConcentrationEnded` entry.

`UseItem` (`ENG-96`) takes one of an inventory entry, removes the entry with the last one
and says so in a `Hint`. None left is `Malformed`. A torch or a candle also becomes a
status that burns for an hour on the campaign clock, and lamp oil burns for six with a
lamp or lantern at hand. Any other effect is up to the table.

`Roll.ammunition` (`ENG-97`) names the entry a shot takes one from, and the roll and the
arrow are one transition. The entry stays at zero with the number shot in `shot`; with
none left the roll is made all the same. `CollectAmmunition` puts half of `shot`, rounded
down, back into the amount and forgets the rest.

An item is in one place (`ENG-104`). `GiveHandout` moves `qty` of a prepared item, or all
of it, into an inventory. With the last one the handout is removed and its files go along.
More of the same thing joins the line that is there, unless it is unidentified, in use or
has other notes. `TransferItems` follows the same rule.

A `Chest` (`ENG-105`) is what the party carries together: at most one, created by anyone,
owned by the DM and writable for every member. Anyone may name it as the destination of a
transfer. It cannot fight, rest, travel, be hurt or use an item; those commands are
`Malformed`.

### 4.6 Document editing

`RenameEntity` works on every kind and also updates the name in the initiative
order. A name follows the `CreateEntity` rule: trimmed, non-empty, at most 200
characters.

`EditText` replaces a note's text, a text handout's text or a statblock's notes.
A handout that holds an item is `Malformed`.

`EditStatblock` replaces the fields set in `StatblockEdit`: ability scores
(1 to 30), hit point maximum (at least 1), current and temporary hit points, speeds, class levels (1 to 20, unique
ids), save and skill proficiencies, armor, weapon, tool and language text, senses,
size, the identity box with experience, coins (none negative), the biography, manual
attack lines and features (each with a name and a unique id, replaced as a list),
exhaustion (up to 6) and inspiration. Challenge rating and creature type are for
creature sheets only; a character sheet refuses them as `Malformed`.
Current and temporary hit points are overwritten: no temporary points absorb
anything and no concentration save follows. Current goes up to the maximum of section 3.12, and above
zero it clears the death saves.
With a new maximum, a creature at full hit points stays at full, and a wounded one
keeps its hit points up to the new maximum.

`SetOverride` sets or clears one entry of `StatblockBody::overrides`. A group key
is `Malformed`, because derivation ignores it (section 3.1).

`DeleteEntity` removes the document for good. The entity leaves the initiative
order as `RemoveInitiative` would, and documents that name it as `parent` lose the
link. Feed entries are kept, and so is a `StatusSource.entity` that points at it.

An edit that changes nothing is an empty transition: no revision, no event.

### 4.7 Level-up

`LevelUp` adds one level to a character with the choices in `level_up::LevelUp`, as one
revision (`ENG-83`). `services::level_up_plan` takes the same choices, stores nothing and
answers with what would change. Both run the same function, so the preview cannot promise
something else than the command does.

- The level goes to a class line, or to a class by name. A name that is on the sheet
  already means that line. 20 levels are the end, in one class or together.
- Hit points: the die (the average, rounded up, or a given roll; all of it at the first
  level) plus the Constitution modifier, at least 1, and what the race and the subclass
  add. A higher Constitution modifier also counts for every earlier level. Current hit
  points rise with the maximum, except at 0.
- Features and trackers follow the class lines as in `EditStatblock`. The first class
  brings its saves, armor, weapons, tools and languages; a second class adds its
  multiclassing proficiencies, and a subclass its own. A box only gets the names it does
  not have.
- Choices: a subclass, up to two points on ability scores (not above 20), a feat, skills,
  expertise, options of class features, spells, a spell to trade, and overrides to give up.
  Any level takes them; the plan says which ones this level offers. A subclass or option
  that was skipped stays on offer.
- Skills come from the list of the class at the first level of all, from the multiclassing
  rule for another class, and from a subclass that gives some.
- An option becomes a feature such as `Fighting Style: Defense`, linked to the class that
  describes it. When there is one to choose in all, it replaces the plain entry. What is
  open is counted by the rule that the check uses (section 3.11).
- Spells go into the block of the class, which starts with the ability of the class. The
  plan counts cantrips and spells apart, each as "have" and "total". Known spells and those
  in a spellbook grow by what the level brings, so one from a scroll or a feat does not use
  that up; prepared spells are counted against what the class can prepare. A class that
  knows its spells may trade one.
- Spells that the subclass has always prepared are written down by themselves at the level
  that brings them, and count apart.
- The plan lists what is still missing and the scores that multiclassing asks for, met or
  not. Neither stops the command. Overridden numbers stay and are listed with what the
  rules now give.

`Malformed` is left for what cannot be meant: a creature, a line that is not on the sheet,
a roll the die cannot show, a reference of another kind.

### 4.8 Life state

`LifeState::of(kind, hp, death_saves)` in core is derived and never stored, so the
engine and the clients cannot disagree. Above 0 hit points a creature is `Up`. At 0
or below, a `Pc` is `Dead` with three failures, `Stable` with three successes and
otherwise `Dying`; every other kind is `Dead`.

- `ApplyDamage` stops at 0 and warns when there was more damage than hit points. What
  somebody wrote below 0 stays. It starts a fresh tally when a `Pc` drops. A hit that gets past
  temporary hit points adds one failure while it is dying, and starts over at one
  failure when it was stable. An overflow of at least the maximum sets three
  failures. The engine is not told about critical hits, so the second failure of
  one is marked by hand.
- `Heal` and `SpendHitDie` heal from zero, whatever the overflow, and clear the
  tally. Nothing blocks healing a dead creature: that is how a DM records a
  revival.
- `AdvanceInitiative` and `EndTurn` pass over `Stable` and `Dead` participants. When nobody can
  act it moves on by one. `SetInitiativeTurn` still accepts anyone.

### 4.9 Sharing

`SetAcl` replaces a document's whole grant list, so sharing and withdrawing are the
same command. Every grantee must be on the roster, as for `CreateEntity`; anyone
else is `Malformed`. Only the owner or the DM may send it: a write grant does not
include sharing further. Grants survive a `TransferEntity`. The same list again is an
empty transition.

A subscriber who gains access receives `EntityChanged`, and one who loses it
`Forgotten`.

### 4.10 Attached files

`AttachFile` adds an uploaded file to a sheet, page or handout and `RemoveFile` takes
one off. The engine sees id, name and size, never the bytes. A document has at most 50
files. Folders and control characters are cut from a name, which is then 1 to 120
characters long; a name already taken gets `-2`, `-3` and so on, since text refers to
files by name.

Naming a file id gives access to that file, so clients cannot (`ENG-78`): `AttachFile`
is not on the wire and only the upload route builds it, `UpdateCharacter` has its own route
because it attaches the old version, and `CreateEntity` with files is `Malformed`.
`ImportCharacter` drops them.

`SetPortrait` names one of the files of a character or creature as its portrait
(`DATA-24`), or none; whoever may write the sheet can send it. Removing the file removes the
mark. A view has `portrait` only while the file is attached, and under `Notes` like the
files. It does not travel in a character file, and an update keeps the campaign's.

### 4.11 Effects on targets

An effect (`ENG-106`) is a spell, an attack, a trap or a potion that hits creatures. It waits
in the campaign document until the DM applies it. The engine gets **a list of creatures,
never a place or a shape**; a map can fill that list later.

An `Effect` has a name, one to eight steps, and says whether it is magical, silvered or
adamantine. A step has amounts (damage with a type,
healing, temporary hit points) and one check:

| `EffectCheck` | Amounts | Reaches a target when |
|---|---|---|
| `None { each }` | shared, or with `each` one roll per entry, like darts | always |
| `Attack` | one roll per entry, once the DM said that it hits | the DM says so; suggested by the armor class, a natural 20 or 1 |
| `Save { half }` | shared | the save is below the DC; with `half` a success takes half |

The commands, in the order of play:

1. `ProposeEffect` starts it and rolls nothing. `CastSpell` stays separate and comes first.
   `spends` says what it takes of the turn (section 3.16), and nothing when it is left out,
   as for the rays of a spell that is paid for.
2. `AnswerEffect` gives rolls. A person types a number, or the engine rolls because they asked
   it to (`PROC-14`). The engine rolls only what is open, so nobody rolls until they like the
   number; a typed number replaces an older one. An attack takes its arrow with the first
   answer and gets the dice of `attack.*` such as Bless; a save uses the sheet of the target.
   Either can get `extra` dice for that roll alone, such as a d4 that a bard gives.
3. `JudgeEffect` is the verdict of the DM and beats every roll. A critical hit then asks for
   double dice. The armor class of that moment counts, so Shield works.
4. `SettleEffect` applies one `HpResult` per hit, with the code of `ApplyDamage`, `Heal` and
   `SetTempHp`, and ends the step, all in one transition. The next step starts for whoever the
   DM names, under a new id. A second press therefore finds `EffectNotFound` and hurts nobody
   twice. There is no revision check on the targets, because damage is relative.

A step can also cost levels of `exhaustion`, which are not rolled and stop at the sixth; an
immunity to exhaustion makes the suggestion 0. A step for `everybody` follows whether or not
the one before reached a target; the browser ticks everyone for it.

`AimEffect` replaces the targets and keeps the rolls of whoever stays. `ExtendEffect` adds a
step, such as the poison of a bite. `WithdrawEffect` ends the effect without a result.

**By themselves.** With `SetAutomaticEffects` the DM lets effects go on without them
(`ENG-113`, `commands/automatic.rs`). Confirming every one is the default. After a command that
starts an effect or moves one, and when the choice is made, the engine makes the presses that the
DM would make next, as the commands above and within the same transition:

1. It rolls the open saves of the DM's creatures. One that a player may write to waits for that
   player. Attacks and damage are still rolled by whoever started the effect.
2. It accepts hits and misses as suggested.
3. It settles the step when nothing is open, and goes on with whoever was reached.

The owner of each creature and the DM read in the log what it lost and which defences counted.
A warning about a sheet reaches only its owner and the DM. An effect still waits for the DM when
the rules cannot say what it does: the armor class is no number, the sheet has a defence that
does not read, or a hit has no dice. What the engine refuses waits as well, and never fails the
command of the player. Nothing takes a result back; hit points are corrected by hand.

- The view has a suggested result (`damage_taken`). A save halves first. Then each damage type
  that the target has something against counts alone: a resistance halves it, a vulnerability
  doubles it after that, an immunity leaves nothing, each once. The rest is halved together.
  Every half is rounded down.
- What a target has against the damage (section 3.15) and why goes to the DM only. The DM may
  say otherwise for each damage type in the browser, and may send any number.
- Too many targets for a spell is not checked.
- `Malformed`: no steps, no targets, one creature twice where the amounts are shared, a step
  with neither amounts, exhaustion nor a check, more than 6 levels, a name over 200 characters, a paper or the chest as a
  target, a negative result, somebody named for a further step that does not exist.
  `TooLarge`: over 64 targets, 8 steps, 8 amounts or 50 effects.
- Deleting a creature takes it off the targets, and the last one ends the effect. Removing a
  player ends theirs.
- Engine rolls go to the feed. Saves of the DM's creatures are for the DM only. A settled
  step adds one public line with who was hit, missed, failed or saved and by whom, without
  totals and without creatures the players cannot see.

`services::effects` reads what concerns the viewer, oldest first:

| | DM | Author | Owner of a target |
|---|---|---|---|
| Effect | all | their own | those that ask their creature for a save |
| Targets | all | those they can see | their own |
| Attacks and amounts | all | all | no |
| Saves | all | of their creatures; else `Secret` | their own |
| Verdict | all | on their attacks | no |
| Qualities of the attack | yes | yes | no |
| Defences, suggestion and result | yes | no | no |

To see a creature is to have a visible row for it in one's battle, or read access to it. A
target that the actor cannot see answers `NotFound`, like one that does not exist.

### 4.12 Chat

`Say { voice, to, text }` adds one message and nothing else: no document changes, and the feed
stays as it is.

- `Voice::Own` is the person. `Voice::Creature` needs write access and takes the name the
  creature has at that time, and the time of its group. `Voice::Name` is a typed name for the
  DM; it tells nobody whether there is a sheet. The seat behind a voice (`by`) is always in
  the view, so nobody passes for somebody else.
- `Recipients` is the table or some people. The author is taken out of them, and somebody has
  to be left. Creatures are no recipients: who should hear a whisper is a seat, also when an
  agent plays.
- Text is trimmed, not blank and at most 4000 characters; a name at most 80. Papers and the
  chest do not speak.
- Refusals come in this order: `NotFound` for the creature, `Unauthorized`, then `Malformed` or
  `TooLarge` for the voice, the text and the recipients, and `PlayerNotFound`.
- The newest 2000 messages stay, whispers included. Ids are never used again. The messages of
  a removed seat stay.

`authz::message_visible` lets a member read a message they wrote, that names them or that is for
the table. **The DM is no exception.** `services::chat_page` and the stream of the server both ask
it. A page has the newest messages, those after an id or those before one, always oldest first.
`services::inspect_chat` returns everything to the DM; the server offers it with `--diagnostics`
only (`ENG-109`).

## 5. Authorization and views

### 5.1 Access algebra

Membership is the first gate of every predicate. A non-member is denied even
when named owner or granted access. The DM reads and writes every entity and
sees every feed entry except a `RollerOnly` entry they did not roll.

For one entity and one member viewer:

- `write` is true when the viewer is the DM, the owner, or holds any `Write`
  grant. A `Write` grant implies full read and ignores its mask entirely.
- Otherwise the visible set `V` is the union over the viewer's `Read` entries of
  `mask == None ? ALL : mask`. An empty mask contributes nothing; an empty union
  denies.
- `can_read` is `write || V != {}`; `can_write` is `write`.
- Grants combine permissively; nothing subtracts. Masks are honored on every
  entity, not only DM-owned shares.
- `hidden` is exactly `ALL \ V`; `writable` is `can_write`. `ALL` is the 20
  core `ViewField` variants, matched exhaustively in the engine.

### 5.2 View construction

`view_of` mirrors the headers (`id`, `kind`, `owner`, `parent`, `rev`) and
materializes sections from `V`. `acl` is present only when the viewer is the DM or
the owner; a grantee does not learn who else has access.

| `ViewField` | Carrier |
|---|---|
| `Name` | `view.name` |
| `Ext` | `view.ext` |
| `Identity` | `profile`, `identity`, `levels`, `cr`, `creature_type`, `size`, `senses` |
| `Abilities` | `abilities` |
| `Saves` | `proficiencies.saves` |
| `Skills` | `proficiencies.skills` |
| `Proficiencies` | `proficiencies.tools`, `proficiencies.languages` |
| `Hp` | `hp` |
| `Ac` | no carrier yet; maskable only |
| `Speed` | `speed` |
| `DeathSaves` | `death_saves` |
| `Coins` | `coins` |
| `Overrides` | `overrides` |
| `Resources` | `resources` |
| `Spells` | `spellcasting` |
| `Inventory` | `inventory`; outside the DM's view an unidentified entry is replaced by its look |
| `Attacks` | `attacks` |
| `Features` | `features` |
| `Statuses` | `statuses` |
| `Notes` | `notes` on a statblock; `NoteView.text`; `HandoutView.content`; `EntityView.files` and `portrait` |

The body is present when at least one carrier field other than `Name`, `Ac` or
`Ext` is visible. The variant follows the entity kind: the six statblock kinds
map to `Statblock`, `Note` to `Note`, `Handout` to `Handout`. Within a statblock
view, each carrier is present only when its field is visible. `exhaustion` and
`inspiration` are always present when the body exists.

`view_of_campaign` requires membership and returns the campaign header, the
shared initiative order and the roster. The order lists entity, name
snapshot, owner snapshot, value, current turn and round. An entry marked `hidden`
reaches only the DM and its owner. While it has its turn, everyone else sees the
order as it stood at the last turn they could see, in that turn's round; before any
such turn the battle reads as not started. Each row says whether the creature looks unhurt,
hurt, bloodied (half of its hit points or less) or down, also to those who cannot read its
sheet, and no numbers (`ENG-111`). What is used of its turn reaches the owner and the DM
(`ENG-112`). Only the campaign clock, which moves when
the round wraps, runs ahead. Every member sees the same roster (id, display
name, role, whether an agent plays the seat). The join-token hash and last-seen stamp never enter the view.

While the party is split, the clock and the order are those of the group that holds a
creature of the viewer, and `group` names it. `groups` lists what the viewer may know: the
DM sees every group and its battle, a player those with a creature they can read, without
the battle.

### 5.3 Deny and serialization

The deny stub has `hidden == ALL`, no `name`/`ext`/`body`, `writable: false`,
and mirrored headers. It is byte-identical for "no grant" and "empty mask".
Hidden sections are absent keys, not `null`s. No value from a hidden section may
reach the wire; the serialized marker sweep checks the whole JSON string.

The engine's view types are serde-free (ARCH-31). The wire shape is the
`localtt-protocol` `*ViewDto` mirror of each view, built by `From`, and the
marker sweep and the serialization assertions run over that DTO's JSON
(`crates/localtt-integration/tests/authz_target.rs`,
`crates/localtt-protocol/src/tests.rs`).

`EntityViewBodyDto` is internally tagged `type` with `statblock`, `note` or
`handout`. `FeedEntryViewDto` serializes exactly `id`, `ts`, `clock_s`, `actor`,
`entity` and `payload`; it never carries `audience`.

### 5.4 Feed visibility

`entry_visible` applies membership first, then:

- `Public` - any member;
- `RollerAndDm` - the actor, or the DM; with no actor, the DM only;
- `RollerOnly` - the actor only; with no actor, nobody. The DM is deliberately
  excluded.

`feed_after` walks the feed in ascending id, keeps visible entries with
`id > cursor`, takes `limit`, and projects each to a `FeedEntryView`.
`limit == 0` returns nothing. Visibility is a read-side derivation only; stored
entries keep their audience.

### 5.5 Pre-check

The authorization pre-check runs before all command work, including input
validation, CAS, element lookup inside a present entity and content resolution.
An unauthorized request never learns whether the rest of the request was well
formed. An absent target entity defers to the command's own `NotFound`, for any
actor. A denial produces no transition, no events, no warnings and no writes.

| Command | Requirement | Denial payload |
|---|---|---|
| `AdvanceClock`, `SetClock`, `SplitParty`, `SwitchGroup`, `MeetGroup`, `SetAutomaticEffects`, roster commands, `GiveHandout`, `IdentifyItem`, `AddInventoryItem` with a look | `Dm` | `entity: None` |
| `RemoveInitiative`, `ClearInitiative`, `AdvanceInitiative`, `SetInitiativeTurn` | `Dm` | `entity: None` |
| `SetInitiative`, `EndTurn`, `SetTurnUse` | `Owner(entity)` | `entity: Some(id)` |
| `CreateEntity`, `ImportCharacter` | `Member` | `entity: None` |
| `Roll { entity: None, .. }` | `Member` | `entity: None` |
| `MarkAgent` | `Member`; the handler then asks for the DM, unless a seat marks itself | `entity: None` |
| `Say` | `Member` as oneself, `Write(entity)` as a creature, `Dm` under a typed name | `entity` |
| `Roll { entity: Some(id), .. }` | `Read(id)`, with `ammunition` `Write(id)` | `entity: Some(id)` |
| `TransferItems`, `TransferCoins` | `Write(source)`, which every member has on the party chest | `entity: Some(source)` |
| `TransferEntity`, `SetAcl`, `DeleteEntity` | `Owner(id)` | `entity: Some(id)` |
| `ProposeEffect` | `Write(entity)`; without an entity `Dm` | `entity` |
| `JudgeEffect`, `AimEffect`, `SettleEffect` | `Dm` | `entity: None` |
| `AnswerEffect`, `ExtendEffect`, `WithdrawEffect` | `Member`; the handler then asks for the author, the DM or, for a save, write access to the target | `entity: None` |
| every other entity command | `Write(entity)` | `entity: Some(id)` |

## 6. Read services

- `list_entities` iterates `WorkingSet::headers()` in ascending id, builds each
  view and keeps it iff `can_read`. It is infallible; an unresolvable header is
  skipped as an invariant violation.
- `get_entity` returns `NotFound` for an absent id and `Unauthorized` for a
  present but unreadable id. Missing beats unauthorized.
- `campaign_view` requires membership.
- `admin_roster` requires the DM and is the only roster read that reports
  `has_invite`.
- `derived_sheet` requires full field visibility: a masked read is denied
  because derivation recomputes from hidden sections. It also refuses non-
  statblocks and materializes inventory references through the `ReferenceSource`.
- `cast_plan` has the access of `derived_sheet`. An unidentified item counts as what it
  looks like, also for the DM, because the player sees the answer.
- `level_up_plan` has the access of `derived_sheet`. Subclasses that only the DM may look
  up are not offered to a player.
- `update_plan` needs full field visibility and write access (section 6.4).
- `effects` lists what waits, as described in section 4.11.
- `feed_after` is described in section 5.4. `feed_page` is the page that
  clients get: without a cursor the newest entries, still ascending. It adds the oldest kept
  id when the ring dropped entries after the cursor.
- `outcome` gives an actor what a committed command changed for them: the views they can
  still read, the campaign if it changed, and the visible new feed entries.

The read services take `&dyn WorkingSet`, not the store or the executor.

### 6.1 Reading a filled-in sheet

`import::read_sheet` turns the form fields of the official 2014 sheet into a character
that is not yet in the campaign (`ENG-81`). The adapter reads the fields out of the PDF
(`pdf::form_fields`); any other form gives `None`.

- A box is taken over where it can be read. Every filled box that is not, and every
  missing essential, is in `unread`.
- Score and modifier may be in either box; the larger number is the score. A lone number
  up to 5, or one with a sign, is a modifier.
- The class line is split into classes, subclasses and levels. The classes bring their
  features; the feature boxes become one text entry each.
- A ticked circle is a proficiency. On a sheet without any tick the bonuses tell. Twice
  the proficiency bonus is expertise.
- Calculated numbers go into `check_draft` (section 3.11), and the sheet uses the
  calculated ones. Armor class is stored as an override and attacks as written lines.
- Spent slots and hit dice become trackers with the calculated maximum.
- Races, backgrounds, spells and items are linked by exact name. `5 javelins` is a count
  only because a javelin is an item; long sentences in the equipment box go to the notes.

### 6.2 A new character

`creation::create` turns the choices in `NewCharacter` into a sheet that is not yet in the
campaign, its calculated numbers and a `CreationPlan` (`ENG-87`). Everything can stay open,
so the same call serves the empty form and the finished one.

- A subrace brings what its race has. Fixed and freely chosen points go on top of the
  scores that were sent. Traits become features linked to the entry that describes them,
  and a chosen option goes into the name: `Draconic Ancestry: Black (acid)`.
- The first level is `level_up` (section 4.7) on that sheet, with the plan inside this one.
- Skills of race and background are one count. A skill or tool that two sources give may be
  another one instead. A class skill that is there already does not use up a choice.
- Tools and languages are chosen for each source that gives them. A name that is there
  already does not count.
- Equipment has lines with options, and an option can leave the item open (`any martial
  weapon`); `groups` lists what fits. A line with one option needs no choice. Packs are
  written as what is inside them. Weapons, the first armor and the first shield are
  equipped. Coins can take the place of all of it.
- The cantrips of a race get a spell block of their own behind the one of the class,
  because the first block gives the spell save DC.
- A background without data is the player's own: two skills, two tools or languages, a
  feature by name. A race or class without data takes whatever is written in.
- `score_order` names the scores from the one the class needs most, as a suggestion.
- `missing` lists what is open. A choice that is not offered, such as one left over from
  another race, does not count and is no error.

`Malformed` is left for a score outside 1 to 30, a reference of another kind, and what
`level_up` refuses.

### 6.3 A character outside its campaign

`transfer::export_character` gives a player character as it leaves the campaign, and a
`LeftOut` with the names of what stays behind (`ENG-88`). Access is that of the derived
sheet: whoever reads all of it.

- It holds what the player knows, also when the DM exports: an unidentified item is the
  plain item it looks like, under the same entry id.
- Files, companions, access grants, the parent and every status with a time of the
  campaign clock stay behind. The other statuses lose a source on another sheet.
- The character keeps its id. `copy_of` gives it another one and sets `origin` to the old
  one (`DATA-16`).
- `import::take_character` cleans a character from a file in the same way, gives it to the
  person who brings it, and makes a copy when the id is taken.
- `services::detached_sheet` derives a character that is in no campaign, for the pages of
  its PDF.
- `ImportCharacter` adds it, and cleans once more, since the client sends it. It takes the
  sheet as it is, while `CreateEntity` fills in the features and saves of the classes.

### 6.4 Updating a character from a file

`UpdateCharacter` merges a character from a file into the one in the campaign, as one
revision (`ENG-89`), and attaches `backup`, the version before. `services::update_plan` takes
the same `merge::CharacterUpdate`, stores nothing and says what is taken and what is a
question, with both sides as an export shows them and the revision it is about.
`services::update_target` finds the character of the same ruleset to update: the one with the
file's id, else its origin.

Three versions are compared: the campaign's, the file's, and `shared`, the last one both had.

| Situation | Result |
|---|---|
| Only the file changed it | taken, listed in `taken` |
| Only the campaign changed it, or both the same way | stays, not listed |
| Both changed it, or there is no shared version | listed in `questions`; the campaign's side stays until `from_file` names it |
| Removed on one side, changed on the other | a question |
| Both changed the class lines | everything a level can change is one question, `Part::Level`; `level` lists what it covers |

- `Part::Level` covers the class lines, hit point maximum, abilities, proficiencies, spells,
  class features and feats, and the slot and hit-die trackers.
- Hit points, death saves, exhaustion, inspiration, statuses and what is spent of a tracker
  are always the campaign's. So are the id, owner, grants, files and portrait. A lower maximum
  takes the hit points above it. A changed tracker keeps what was spent; a new one is full.
- `everything` takes the file's side of every difference, within these limits.
- Entries are paired by id. An entry without a partner is paired by its reference, or by
  its name if one side has no reference; features and attacks always by name. Two entries
  that were both in the shared version are never paired. `MergePlan::file` has the
  campaign's ids.
- An item is merged field by field, so fewer arrows here and a note there both stay.
- The definition of an unidentified item is not compared, stays as it is, and is not in the
  plan. An item identified after the file was made stays identified. `everything` removes
  items that the file does not have, but not an unidentified one that was handed out after
  the file was made: its definition is nowhere else. A player can notice that it stayed.
- A slot or hit-die tracker that only the campaign has follows a new level (section 3.7).

## 7. Deferred engine work

Next steps and deferred work are in [`TODO.md`](../TODO.md).
Dropped ideas are in the decision log (`PROC-8`).
