//! Document editing: names, free text, statblock fields, derived-value
//! overrides and deletion (see `docs/engine.md` section 4.6).

use std::collections::BTreeSet;

use localtt_core::types::{
    Abilities,
    AnyEntity,
    AttachedFile,
    DeathSaves,
    EntityId,
    FeatureEntryId,
    HandoutContent,
    KnownStat,
    OverrideValue,
    Proficiencies,
    Profile,
    StatKey,
    StatblockBody,
};

use super::{
    CommandEnv,
    Event,
    StatblockEdit,
    Transition,
    effects,
    files,
    groups,
    initiative,
    load_statblock,
    load_target,
    one_upsert,
    stamp,
    statuses::immunity_warning,
};
use crate::{
    content::materialize_content,
    error::EngineError,
    level_up::{self, LevelUp},
    merge::{self, CharacterUpdate},
    rules,
    state::WorkingSet,
};

/// The longest entity name, in characters after trimming.
pub(crate) const MAX_ENTITY_NAME: usize = 200;

/// The longest text override, in characters.
const MAX_OVERRIDE_TEXT: usize = 200;

fn malformed(reason: impl Into<String>) -> EngineError {
    EngineError::Malformed {
        reason: reason.into(),
    }
}

/// Trims an entity name and rejects an empty or overlong one.
pub(super) fn validate_name(name: &str) -> Result<&str, EngineError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(malformed("an entity name must not be empty"));
    }
    if name.chars().count() > MAX_ENTITY_NAME {
        return Err(malformed(format!(
            "an entity name must be at most {MAX_ENTITY_NAME} characters"
        )));
    }
    Ok(name)
}

/// The `RenameEntity` command: renames any document and its row in the
/// initiative order.
pub(super) fn rename_entity_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    name: &str,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut document = load_target(state, entity, expected_rev)?;
    let name = validate_name(name)?;
    if document.name() == name {
        return Ok(Transition::empty());
    }
    match &mut document {
        AnyEntity::Statblock(document) => name.clone_into(&mut document.name),
        AnyEntity::Note(document) => name.clone_into(&mut document.name),
        AnyEntity::Handout(document) => name.clone_into(&mut document.name),
    }
    stamp(&mut document, env.now());
    let mut transition = one_upsert(document, Vec::new());
    rename_in_order(&mut transition, state, entity, name);
    Ok(transition)
}

/// Adds the new name of a document to its row in the initiative order.
fn rename_in_order(
    transition: &mut Transition,
    state: &dyn WorkingSet,
    entity: EntityId,
    name: &str,
) {
    let mut campaign = state.campaign().clone();
    let queued = campaign
        .battles_mut()
        .flat_map(|battle| &mut battle.entries)
        .find(|entry| entry.entity == entity);
    if let Some(entry) = queued {
        name.clone_into(&mut entry.name);
        transition.campaign = Some(campaign);
        transition.events.push(Event::CampaignChanged);
    }
}

/// The `EditText` command: replaces a note's text, a text handout's text or a
/// statblock's notes. An item handout has no text and is `Malformed`.
pub(super) fn edit_text_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    text: &str,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut document = load_target(state, entity, expected_rev)?;
    let current = match &mut document {
        AnyEntity::Statblock(document) => &mut document.body.notes,
        AnyEntity::Note(document) => &mut document.body.text,
        AnyEntity::Handout(document) => match &mut document.body.content {
            HandoutContent::Text { text } => text,
            HandoutContent::Item { .. } | HandoutContent::Loot { .. } => {
                return Err(malformed(format!(
                    "handout {entity} holds an item, not text"
                )));
            }
        },
    };
    if current == text {
        return Ok(Transition::empty());
    }
    text.clone_into(current);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `EditStatblock` command: replaces the set fields and leaves the rest.
/// An edit that changes nothing is an empty transition.
pub(super) fn edit_statblock_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    edit: &StatblockEdit,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    validate_edit(edit)?;
    validate_creature_fields(statblock.body.profile, edit)?;
    let before = statblock.clone();
    apply_edit(&mut statblock.body, edit);
    let now = state.campaign().time_of(entity);
    let max = rules::hp_maximum(&statblock, now);
    match edit.hp_current {
        Some(current) if current > max => {
            return Err(malformed(format!(
                "{current} hit points are more than the maximum of {max}"
            )));
        }
        None if edit.hp_max.is_some() => {
            // An unhurt creature stays unhurt; a wounded one keeps its hit
            // points up to the new maximum.
            let unhurt = before.body.hp.current >= rules::hp_maximum(&before, now);
            let hp = &mut statblock.body.hp;
            hp.current = if unhurt { max } else { hp.current.min(max) };
        }
        Some(_) | None => {}
    }
    if edit.levels.is_some() {
        let content_before = materialize_content(&before, env.reference())?;
        let content_after = materialize_content(&statblock, env.reference())?;
        rules::follow_class_lines(&before, &content_before, &mut statblock, &content_after);
        rules::follow_class_features(
            &before.body.levels,
            &content_before,
            &mut statblock.body,
            &content_after,
            &mut || FeatureEntryId::from_uuid(env.new_uuid()),
        );
    }
    if statblock.body == before.body {
        return Ok(Transition::empty());
    }
    let more_exhausted = statblock.body.exhaustion > before.body.exhaustion;
    let immune = if more_exhausted {
        immunity_warning(&statblock, "exhaustion", now, env.reference())?
    } else {
        None
    };
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, immune.into_iter().collect()))
}

/// The `LevelUp` command: one more level with what the player chose for it.
pub(super) fn level_up_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    choices: &LevelUp,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let statblock = load_statblock(state, entity, expected_rev)?;
    let now = state.campaign().time_of(entity);
    let (after, _) = level_up::apply(&statblock, choices, now, env)?;
    let mut document = AnyEntity::from(after);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The version of a character that an update starts from.
pub(super) struct Before<'a> {
    pub(super) rev: u64,
    pub(super) backup: Option<&'a AttachedFile>,
}

/// The `UpdateCharacter` command: takes what changed in a file, and what the
/// player decided for it.
pub(super) fn update_character_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    update: &CharacterUpdate,
    start: &Before<'_>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let before = load_statblock(state, entity, Some(start.rev))?;
    let now = state.campaign().time_of(entity);
    let (mut after, _) = merge::apply(&before, update, now, env.reference())?;
    after.name = validate_name(&after.name)?.to_owned();
    if after == before {
        return Ok(Transition::empty());
    }
    let name = (after.name != before.name).then(|| after.name.clone());
    let mut document = AnyEntity::from(after);
    if let Some(backup) = start.backup {
        files::attach(document.files_mut(), backup)?;
    }
    stamp(&mut document, env.now());
    let mut transition = one_upsert(document, Vec::new());
    if let Some(name) = name {
        rename_in_order(&mut transition, state, entity, &name);
    }
    Ok(transition)
}

fn validate_edit(edit: &StatblockEdit) -> Result<(), EngineError> {
    if let Some(abilities) = &edit.abilities
        && let Some(score) = scores(abilities)
            .into_iter()
            .find(|score| !(1..=30).contains(score))
    {
        return Err(malformed(format!(
            "ability scores go from 1 to 30, got {score}"
        )));
    }
    if let Some(max) = edit.hp_max
        && max < 1
    {
        return Err(malformed(format!(
            "the hit point maximum must be at least 1, got {max}"
        )));
    }
    if let Some(temp) = edit.hp_temp
        && temp < 0
    {
        return Err(malformed("temporary hit points must not be negative"));
    }
    if let Some(speed) = &edit.speed
        && [
            Some(speed.walk_ft),
            speed.fly_ft,
            speed.swim_ft,
            speed.climb_ft,
            speed.burrow_ft,
        ]
        .into_iter()
        .flatten()
        .any(|feet| feet < 0)
    {
        return Err(malformed("a speed must not be negative"));
    }
    if let Some(level) = edit.exhaustion
        && level > 6
    {
        return Err(malformed(format!("exhaustion goes up to 6, got {level}")));
    }
    if let Some(levels) = &edit.levels {
        if let Some(level) = levels
            .iter()
            .map(|level| level.level)
            .find(|level| !(1..=20).contains(level))
        {
            return Err(malformed(format!(
                "class levels go from 1 to 20, got {level}"
            )));
        }
        if let Some(sides) = levels
            .iter()
            .filter_map(|level| level.hit_die)
            .find(|sides| !(2..=20).contains(sides))
        {
            return Err(malformed(format!(
                "a hit die has 2 to 20 sides, got {sides}"
            )));
        }
        let ids = levels.iter().map(|level| level.id).collect::<BTreeSet<_>>();
        if ids.len() != levels.len() {
            return Err(malformed("class level ids must be unique"));
        }
    }
    if let Some(coins) = &edit.coins
        && [coins.cp, coins.sp, coins.ep, coins.gp, coins.pp]
            .into_iter()
            .any(|amount| amount < 0)
    {
        return Err(malformed("a coin amount must not be negative"));
    }
    if let Some(attacks) = &edit.attacks {
        validate_entries(attacks.iter().map(|attack| (attack.id, &attack.name)))?;
    }
    if let Some(features) = &edit.features {
        validate_entries(features.iter().map(|feature| (feature.id, &feature.name)))?;
    }
    Ok(())
}

/// Checks that listed entries have names and that no two share an id.
fn validate_entries<'a, I: Ord>(
    entries: impl Iterator<Item = (I, &'a String)>,
) -> Result<(), EngineError> {
    let mut ids = BTreeSet::new();
    for (id, name) in entries {
        if name.trim().is_empty() {
            return Err(malformed("an attack or feature needs a name"));
        }
        if !ids.insert(id) {
            return Err(malformed("attack and feature ids must be unique"));
        }
    }
    Ok(())
}

/// Challenge rating and creature type have no box on a character sheet.
fn validate_creature_fields(profile: Profile, edit: &StatblockEdit) -> Result<(), EngineError> {
    let creature_only = edit.cr.is_some() || edit.creature_type.is_some();
    if creature_only && profile == Profile::Character {
        return Err(malformed(
            "only creatures have a challenge rating or a creature type",
        ));
    }
    Ok(())
}

fn scores(abilities: &Abilities) -> [i32; 6] {
    [
        abilities.strength,
        abilities.dexterity,
        abilities.constitution,
        abilities.intelligence,
        abilities.wisdom,
        abilities.charisma,
    ]
}

fn apply_edit(body: &mut StatblockBody, edit: &StatblockEdit) {
    if let Some(abilities) = edit.abilities {
        body.abilities = abilities;
    }
    if let Some(max) = edit.hp_max {
        body.hp.max = max;
    }
    if let Some(current) = edit.hp_current {
        body.hp.current = current;
        if current > 0 {
            body.death_saves = DeathSaves::default();
        }
    }
    if let Some(temp) = edit.hp_temp {
        body.hp.temp = temp;
    }
    if let Some(speed) = edit.speed {
        body.speed = speed;
    }
    if let Some(levels) = &edit.levels {
        body.levels.clone_from(levels);
    }
    if let Some(saves) = &edit.saves {
        body.proficiencies.saves.clone_from(saves);
    }
    if let Some(skills) = &edit.skills {
        body.proficiencies.skills.clone_from(skills);
    }
    if let Some(senses) = &edit.senses {
        body.senses.clone_from(senses);
    }
    if let Some(defences) = &edit.defences {
        body.defences.clone_from(defences);
    }
    if let Some(exhaustion) = edit.exhaustion {
        body.exhaustion = exhaustion;
    }
    if let Some(inspiration) = edit.inspiration {
        body.inspiration = inspiration;
    }
    if let Some(coins) = edit.coins {
        body.coins = coins;
    }
    if let Some(biography) = &edit.biography {
        body.biography.clone_from(biography);
    }
    if let Some(attacks) = &edit.attacks {
        body.attacks.clone_from(attacks);
    }
    if let Some(features) = &edit.features {
        body.features.clone_from(features);
    }
    apply_identity(body, edit);
    apply_proficiency_text(&mut body.proficiencies, edit);
}

fn apply_identity(body: &mut StatblockBody, edit: &StatblockEdit) {
    if let Some(identity) = &edit.identity {
        body.identity.clone_from(identity);
    }
    if let Some(size) = edit.size {
        body.size = size;
    }
    if let Some(kind) = &edit.creature_type {
        let kind = kind.trim();
        body.creature_type = (!kind.is_empty()).then(|| kind.to_owned());
    }
    if let Some(cr) = edit.cr {
        body.cr = Some(cr);
    }
}

fn apply_proficiency_text(proficiencies: &mut Proficiencies, edit: &StatblockEdit) {
    for (text, field) in [
        (&edit.armor, &mut proficiencies.armor),
        (&edit.weapons, &mut proficiencies.weapons),
        (&edit.tools, &mut proficiencies.tools),
        (&edit.languages, &mut proficiencies.languages),
    ] {
        if let Some(text) = text {
            field.clone_from(text);
        }
    }
}

/// The `SetOverride` command: sets one derived-value override, or clears it
/// with `None`.
///
/// Group keys are rejected: they are never stored as values, so an override on
/// one would silently do nothing.
pub(super) fn set_override_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    stat: &StatKey,
    value: Option<&OverrideValue>,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let mut statblock = load_statblock(state, entity, expected_rev)?;
    if matches!(stat, StatKey::Known(KnownStat::Group(_))) {
        return Err(malformed(format!(
            "{stat} is a group of stats and cannot be overridden"
        )));
    }
    if let Some(OverrideValue::Text(text)) = value
        && text.chars().count() > MAX_OVERRIDE_TEXT
    {
        return Err(malformed(format!(
            "a text override must be at most {MAX_OVERRIDE_TEXT} characters"
        )));
    }
    let overrides = &mut statblock.body.overrides;
    if overrides.get(stat) == value {
        return Ok(Transition::empty());
    }
    match value {
        Some(value) => {
            overrides.insert(stat.clone(), value.clone());
        }
        None => {
            overrides.remove(stat);
        }
    }
    let mut document = AnyEntity::from(statblock);
    stamp(&mut document, env.now());
    Ok(one_upsert(document, Vec::new()))
}

/// The `DeleteEntity` command: removes a document for good.
///
/// The entity leaves the initiative order as `RemoveInitiative` would, and
/// documents that named it as their parent lose that link. Feed entries keep
/// their text.
pub(super) fn delete_entity_command(
    state: &dyn WorkingSet,
    entity: EntityId,
    expected_rev: Option<u64>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    load_target(state, entity, expected_rev)?;
    let now = env.now();
    let mut transition = Transition::empty();
    transition.removals.push(entity);

    for header in state.headers() {
        if header.parent != Some(entity) || header.id == entity {
            continue;
        }
        let Some(mut child) = state.entity(header.id)? else {
            continue;
        };
        match &mut child {
            AnyEntity::Statblock(document) => document.parent = None,
            AnyEntity::Note(document) => document.parent = None,
            AnyEntity::Handout(document) => document.parent = None,
        }
        stamp(&mut child, now);
        transition.upserts.push(child);
    }
    transition.upserts.sort_by_key(AnyEntity::id);
    transition
        .events
        .extend(transition.upserts.iter().map(|child| Event::EntityChanged {
            id: child.id(),
            rev: child.rev(),
            kind: child.kind(),
        }));
    transition.events.push(Event::EntityRemoved { id: entity });

    let mut campaign = state.campaign().clone();
    let mut fought = false;
    for battle in campaign.battles_mut() {
        fought |= initiative::remove_entry(battle, entity);
    }
    let targeted = effects::forget_creature(&mut campaign, entity);
    if groups::forget(&mut campaign, entity) || fought || targeted {
        transition.campaign = Some(campaign);
        transition.events.push(Event::CampaignChanged);
    }
    Ok(transition)
}

#[cfg(test)]
mod tests {
    use std::slice;

    use localtt_core::{
        builders::{CampaignBuilder, StatblockBuilder},
        types::{
            AttackEntry,
            AttackEntryId,
            Biography,
            Campaign,
            ChallengeRating,
            ClassLevel,
            ClassLevelId,
            Coins,
            Defences,
            DiceResult,
            Entity,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntry,
            FeatureEntryId,
            Formula,
            HandoutBody,
            Hp,
            Identity,
            InlineItem,
            ItemKind,
            NoteBody,
            PlayerId,
            Recharge,
            RefOrText,
            Resource,
            ResourceId,
            ResourceKind,
            Size,
            StatGroup,
            StatblockEntity,
            UnixTime,
            Uuid,
        },
    };

    use super::*;
    use crate::{
        commands::{Command, apply},
        content::{ReferenceSource, test_classes::TestClasses},
        dice::RollPlan,
        error::WarningCode,
        ports::store::CampaignSnapshot,
        state::LoadedCampaign,
    };

    const NOW: i64 = 1_750_000_000;

    struct FixedEnv;

    impl CommandEnv for FixedEnv {
        fn now(&self) -> UnixTime {
            UnixTime::from_seconds(NOW)
        }

        fn reference(&self) -> &dyn ReferenceSource {
            &TestClasses
        }

        fn roll(&mut self, _plan: &RollPlan) -> Result<DiceResult, EngineError> {
            Err(EngineError::Environment {
                reason: "no dice source is configured".to_owned(),
            })
        }

        fn new_uuid(&mut self) -> Uuid {
            Uuid::now_v7()
        }
    }

    fn campaign() -> (Campaign, PlayerId) {
        let mut builder = CampaignBuilder::new("Editing");
        let dm = builder.dm("DM");
        (builder.build(), dm)
    }

    fn creature(owner: PlayerId, name: &str) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(20, 20);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), name, owner)
            .expect("abilities and hp are set")
    }

    fn note(owner: PlayerId, text: &str) -> AnyEntity {
        let body = NoteBody {
            text: text.to_owned(),
        };
        AnyEntity::from(
            Entity::builder(EntityKind::Note, EntityId::new(), "Plot", owner, body)
                .build()
                .expect("a note body fits its kind"),
        )
    }

    fn state_with(campaign: Campaign, entities: Vec<AnyEntity>) -> LoadedCampaign {
        LoadedCampaign::from_snapshot(CampaignSnapshot {
            campaign,
            entities,
            feed: Vec::new(),
            chat: Vec::new(),
        })
    }

    fn run(state: &LoadedCampaign, command: &Command) -> Result<Transition, EngineError> {
        apply(state, command, &mut FixedEnv)
    }

    fn queue(state: &mut LoadedCampaign, entity: EntityId, value: i32) {
        let queued = run(
            state,
            &Command::SetInitiative {
                entity,
                value,
                hidden: None,
            },
        )
        .expect("it is queued");
        crate::state::WorkingSetMut::apply(state, &queued.patch());
    }

    fn edited(transition: &Transition) -> &StatblockBody {
        match transition.upserts.as_slice() {
            [AnyEntity::Statblock(document)] => &document.body,
            other => panic!("expected one statblock, got {other:?}"),
        }
    }

    #[test]
    fn a_rename_trims_the_name_and_follows_into_the_initiative_order() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Goblin 1");
        let id = target.id;
        let mut state = state_with(campaign, vec![target.into()]);
        queue(&mut state, id, 12);

        let renamed = run(
            &state,
            &Command::RenameEntity {
                entity: id,
                name: "  Snikk ".to_owned(),
                expected_rev: Some(0),
            },
        )
        .expect("the rename is accepted");

        assert_eq!(renamed.upserts[0].name(), "Snikk");
        assert_eq!(renamed.upserts[0].rev(), 1);
        let order = &renamed
            .campaign
            .as_ref()
            .expect("the order changed")
            .initiative;
        assert_eq!(order.entries[0].name, "Snikk");
        assert_eq!(renamed.events.last(), Some(&Event::CampaignChanged));
    }

    #[test]
    fn a_rename_outside_the_order_leaves_the_campaign_alone() {
        let (campaign, dm) = campaign();
        let target = note(dm, "text");
        let id = target.id();
        let state = state_with(campaign, vec![target]);

        let rename = |name: &str| {
            run(
                &state,
                &Command::RenameEntity {
                    entity: id,
                    name: name.to_owned(),
                    expected_rev: None,
                },
            )
        };

        assert!(
            rename("Secrets")
                .expect("a note can be renamed")
                .campaign
                .is_none()
        );
        assert!(rename("Plot").expect("same name").upserts.is_empty());
        assert!(matches!(rename("  "), Err(EngineError::Malformed { .. })));
        assert!(matches!(
            rename(&"x".repeat(201)),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn text_edits_reach_notes_and_sheets_but_not_item_handouts() {
        let (campaign, dm) = campaign();
        let page = note(dm, "old");
        let sheet = creature(dm, "Aria");
        let item = Entity::builder(
            EntityKind::Handout,
            EntityId::new(),
            "Ring",
            dm,
            HandoutBody {
                content: HandoutContent::Item {
                    item: InlineItem {
                        name: "Ring".to_owned(),
                        description: String::new(),
                        kind: ItemKind::Gear,
                        requires_attunement: false,
                        weight_oz: None,
                        value: None,
                        properties: None,
                        modifiers: Vec::new(),
                        resource: None,
                        ext: Ext::new(),
                    },
                },
            },
        )
        .build()
        .expect("a handout body fits its kind");
        let (page_id, sheet_id, item_id) = (page.id(), sheet.id, item.id);
        let state = state_with(campaign, vec![page, sheet.into(), item.into()]);

        let edit = |entity| {
            run(
                &state,
                &Command::EditText {
                    entity,
                    text: "new".to_owned(),
                    expected_rev: None,
                },
            )
        };

        let page = edit(page_id).expect("a note has text");
        assert!(matches!(&page.upserts[0], AnyEntity::Note(note) if note.body.text == "new"));
        assert_eq!(
            edited(&edit(sheet_id).expect("a sheet has notes")).notes,
            "new"
        );
        assert!(matches!(edit(item_id), Err(EngineError::Malformed { .. })));
    }

    #[test]
    fn a_stale_revision_is_a_conflict() {
        let (campaign, dm) = campaign();
        let page = note(dm, "old");
        let id = page.id();
        let state = state_with(campaign, vec![page]);

        for command in [
            Command::EditText {
                entity: id,
                text: "new".to_owned(),
                expected_rev: Some(4),
            },
            Command::DeleteEntity {
                entity: id,
                expected_rev: Some(4),
            },
        ] {
            assert!(matches!(
                run(&state, &command),
                Err(EngineError::Conflict {
                    expected: 4,
                    actual: 0,
                    ..
                })
            ));
        }
    }

    #[test]
    fn a_new_maximum_keeps_wounds_and_fills_the_unhurt() {
        for (current, max, expected) in [
            (20, 30, 30),
            (20, 8, 8),
            (12, 30, 12),
            (12, 8, 8),
            (-3, 8, -3),
        ] {
            let (campaign, dm) = campaign();
            let mut target = creature(dm, "Aria");
            target.body.hp.current = current;
            let id = target.id;
            let state = state_with(campaign, vec![target.into()]);

            let transition = run(
                &state,
                &Command::EditStatblock {
                    entity: id,
                    edit: Box::new(StatblockEdit {
                        hp_max: Some(max),
                        ..StatblockEdit::default()
                    }),
                    expected_rev: None,
                },
            )
            .expect("the maximum is valid");

            let hp = edited(&transition).hp;
            assert_eq!((hp.current, hp.max), (expected, max));
        }
    }

    #[test]
    fn written_hit_points_replace_the_number_and_nothing_else() {
        let (campaign, dm) = campaign();
        let mut target = creature(dm, "Aria");
        target.body.hp = Hp {
            max: 20,
            current: -2,
            temp: 5,
        };
        target.body.death_saves.failures = 2;
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let write = |hp_max, hp_current, hp_temp| {
            run(
                &state,
                &Command::EditStatblock {
                    entity: id,
                    edit: Box::new(StatblockEdit {
                        hp_max,
                        hp_current: Some(hp_current),
                        hp_temp,
                        ..StatblockEdit::default()
                    }),
                    expected_rev: None,
                },
            )
        };

        let up = write(None, 7, None).expect("7 of 20 is valid");
        let body = edited(&up);
        assert_eq!((body.hp.current, body.hp.temp), (7, 5));
        assert_eq!(body.death_saves.failures, 0, "it is up again");

        let down = write(None, 0, Some(0)).expect("0 is valid");
        let body = edited(&down);
        assert_eq!((body.hp.current, body.hp.temp), (0, 0));
        assert_eq!(body.death_saves.failures, 2, "it is still down");

        assert!(write(None, 21, None).is_err(), "more than the maximum");
        assert!(write(None, 1, Some(-1)).is_err(), "negative temporary");
        let raised = write(Some(30), 25, None).expect("the new maximum counts");
        assert_eq!(edited(&raised).hp.current, 25);
    }

    #[test]
    fn an_edit_replaces_only_the_set_fields() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Aria");
        let id = target.id;
        let before = target.body.clone();
        let state = state_with(campaign, vec![target.into()]);
        let edit = |edit| {
            run(
                &state,
                &Command::EditStatblock {
                    entity: id,
                    edit: Box::new(edit),
                    expected_rev: None,
                },
            )
            .expect("the edit is valid")
        };

        let changed = edit(StatblockEdit {
            abilities: Some(Abilities::all(14)),
            exhaustion: Some(2),
            ..StatblockEdit::default()
        });
        let mut expected = before;
        expected.abilities = Abilities::all(14);
        expected.exhaustion = 2;
        assert_eq!(edited(&changed), &expected);

        assert!(edit(StatblockEdit::default()).upserts.is_empty());
        assert!(
            edit(StatblockEdit {
                abilities: Some(Abilities::all(10)),
                ..StatblockEdit::default()
            })
            .events
            .is_empty()
        );
    }

    #[test]
    fn every_paper_box_is_editable() {
        let (campaign, dm) = campaign();
        let mut target = creature(dm, "Aria");
        target.body.profile = Profile::Creature;
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let identity = Identity {
            race: Some(RefOrText::Text("High Elf".to_owned())),
            experience: Some(6_500),
            ..Identity::default()
        };
        let coins = Coins {
            gp: 12,
            ..Coins::default()
        };
        let biography = Biography {
            bonds: "The temple library".to_owned(),
            ..Biography::default()
        };

        let defences = Defences {
            resistances: "cold".to_owned(),
            ..Defences::default()
        };

        let transition = run(
            &state,
            &Command::EditStatblock {
                entity: id,
                edit: Box::new(StatblockEdit {
                    identity: Some(identity.clone()),
                    size: Some(Size::Small),
                    creature_type: Some(" fey ".to_owned()),
                    cr: Some(ChallengeRating::from_eighths(2).expect("a quarter")),
                    armor: Some("Light".to_owned()),
                    weapons: Some("Daggers".to_owned()),
                    tools: Some("Dice set".to_owned()),
                    languages: Some("Elvish".to_owned()),
                    coins: Some(coins),
                    biography: Some(biography.clone()),
                    defences: Some(defences.clone()),
                    ..StatblockEdit::default()
                }),
                expected_rev: None,
            },
        )
        .expect("the edit is valid");

        let body = edited(&transition);
        assert_eq!(body.identity, identity);
        assert_eq!(body.size, Size::Small);
        assert_eq!(body.creature_type.as_deref(), Some("fey"));
        assert_eq!(body.cr.map(|cr| cr.to_string()).as_deref(), Some("1/4"));
        assert_eq!(body.proficiencies.armor, "Light");
        assert_eq!(body.proficiencies.weapons, "Daggers");
        assert_eq!(body.proficiencies.tools, "Dice set");
        assert_eq!(body.proficiencies.languages, "Elvish");
        assert_eq!(body.coins, coins);
        assert_eq!(body.biography, biography);
        assert_eq!(body.defences, defences);
    }

    #[test]
    fn exhausting_an_immune_creature_is_warned_about() {
        let (campaign, dm) = campaign();
        let mut target = creature(dm, "Golem");
        target.body.defences.conditions = "exhaustion".to_owned();
        target.body.exhaustion = 2;
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let set = |exhaustion| {
            let edit = StatblockEdit {
                exhaustion: Some(exhaustion),
                ..StatblockEdit::default()
            };
            let command = Command::EditStatblock {
                entity: id,
                edit: Box::new(edit),
                expected_rev: None,
            };
            run(&state, &command).expect("a warning blocks nothing")
        };

        let more = set(3);

        assert_eq!(more.warnings[0].code, WarningCode::Immune);
        assert_eq!(edited(&more).exhaustion, 3);
        assert!(set(1).warnings.is_empty());
    }

    #[test]
    fn a_new_level_moves_trackers_that_follow_the_class() {
        let (campaign, dm) = campaign();
        let mut target = creature(dm, "Aria");
        let line = ClassLevel {
            id: ClassLevelId::new(),
            class: RefOrText::Text("Wizard".to_owned()),
            level: 3,
            subclass: None,
            hit_die: None,
            caster: None,
        };
        target.body.levels = vec![line.clone()];
        let tracker = |kind, max, current| Resource {
            id: ResourceId::new(),
            name: "tracker".to_owned(),
            kind,
            max: Formula::Const(max),
            current,
            recharge: Recharge::Long,
        };
        target.body.resources = vec![
            tracker(ResourceKind::SpellSlot { level: 2 }, 2, 1),
            tracker(ResourceKind::HitDie { sides: 6 }, 3, 3),
            tracker(ResourceKind::SpellSlot { level: 1 }, 7, 2),
        ];
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);

        let transition = run(
            &state,
            &Command::EditStatblock {
                entity: id,
                edit: Box::new(StatblockEdit {
                    levels: Some(vec![ClassLevel { level: 4, ..line }]),
                    ..StatblockEdit::default()
                }),
                expected_rev: None,
            },
        )
        .expect("the level is valid");

        let counts = edited(&transition)
            .resources
            .iter()
            .map(|resource| (resource.max.clone(), resource.current))
            .collect::<Vec<_>>();
        assert_eq!(
            counts,
            [
                (Formula::Const(3), 2),
                (Formula::Const(4), 4),
                (Formula::Const(7), 2),
            ],
            "one spent slot stays spent, and a maximum set by hand stays"
        );
    }

    #[test]
    fn a_hit_die_set_by_hand_needs_a_real_die() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Aria");
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let edit = |hit_die| Command::EditStatblock {
            entity: id,
            edit: Box::new(StatblockEdit {
                levels: Some(vec![ClassLevel {
                    id: ClassLevelId::new(),
                    class: RefOrText::Text("Gunslinger".to_owned()),
                    level: 1,
                    subclass: None,
                    hit_die: Some(hit_die),
                    caster: None,
                }]),
                ..StatblockEdit::default()
            }),
            expected_rev: None,
        };

        assert!(run(&state, &edit(10)).is_ok());
        for sides in [0, 1, 21] {
            assert!(
                matches!(
                    run(&state, &edit(sides)),
                    Err(EngineError::Malformed { .. })
                ),
                "d{sides}"
            );
        }
    }

    #[test]
    fn attacks_and_features_need_names_and_unique_ids() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Aria");
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let attack = |name: &str| AttackEntry {
            id: AttackEntryId::new(),
            name: name.to_owned(),
            bonus: Some(4),
            damage_text: "1d6+2 slashing".to_owned(),
            from_inventory: None,
        };
        let feature = |name: &str| FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Class,
            name: name.to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        };
        let edit = |attacks, features| {
            run(
                &state,
                &Command::EditStatblock {
                    entity: id,
                    edit: Box::new(StatblockEdit {
                        attacks: Some(attacks),
                        features: Some(features),
                        ..StatblockEdit::default()
                    }),
                    expected_rev: None,
                },
            )
        };

        let (claw, sculpt) = (attack("Claw"), feature("Sculpt Spells"));
        let written = edit(vec![claw.clone()], vec![sculpt.clone()]).expect("both are valid");
        assert_eq!(edited(&written).attacks, slice::from_ref(&claw));
        assert_eq!(edited(&written).features, slice::from_ref(&sculpt));

        for refused in [
            edit(vec![claw.clone(), claw], Vec::new()),
            edit(vec![attack(" ")], Vec::new()),
            edit(Vec::new(), vec![sculpt.clone(), sculpt]),
            edit(Vec::new(), vec![feature("")]),
        ] {
            assert!(matches!(refused, Err(EngineError::Malformed { .. })));
        }
    }

    #[test]
    fn a_character_sheet_has_no_creature_boxes() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Aria");
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);

        for edit in [
            StatblockEdit {
                cr: Some(ChallengeRating::from_eighths(8).expect("one")),
                ..StatblockEdit::default()
            },
            StatblockEdit {
                creature_type: Some("fey".to_owned()),
                ..StatblockEdit::default()
            },
        ] {
            let command = Command::EditStatblock {
                entity: id,
                edit: Box::new(edit),
                expected_rev: None,
            };
            assert!(matches!(
                run(&state, &command),
                Err(EngineError::Malformed { .. })
            ));
        }
    }

    #[test]
    fn edits_outside_the_rules_are_malformed() {
        let (campaign, dm) = campaign();
        let target = creature(dm, "Aria");
        let id = target.id;
        let speed = localtt_core::types::Speed {
            walk_ft: -5,
            ..target.body.speed
        };
        let state = state_with(campaign, vec![target.into()]);
        let edits = [
            StatblockEdit {
                abilities: Some(Abilities::all(0)),
                ..StatblockEdit::default()
            },
            StatblockEdit {
                hp_max: Some(0),
                ..StatblockEdit::default()
            },
            StatblockEdit {
                speed: Some(speed),
                ..StatblockEdit::default()
            },
            StatblockEdit {
                exhaustion: Some(7),
                ..StatblockEdit::default()
            },
            StatblockEdit {
                coins: Some(Coins {
                    gp: -1,
                    ..Coins::default()
                }),
                ..StatblockEdit::default()
            },
        ];
        for edit in edits {
            let command = Command::EditStatblock {
                entity: id,
                edit: Box::new(edit),
                expected_rev: None,
            };
            assert!(matches!(
                run(&state, &command),
                Err(EngineError::Malformed { .. })
            ));
        }
    }

    #[test]
    fn an_override_is_set_cleared_and_refused_on_groups() {
        let (campaign, dm) = campaign();
        let ac = StatKey::Known(KnownStat::Ac);
        let mut target = creature(dm, "Aria");
        target
            .body
            .overrides
            .insert(ac.clone(), OverrideValue::Int(12));
        let id = target.id;
        let state = state_with(campaign, vec![target.into()]);
        let set = |stat: &StatKey, value: Option<i32>| {
            run(
                &state,
                &Command::SetOverride {
                    entity: id,
                    stat: stat.clone(),
                    value: value.map(OverrideValue::Int),
                    expected_rev: None,
                },
            )
        };

        assert_eq!(
            edited(&set(&ac, Some(17)).expect("ac can be set"))
                .overrides
                .get(&ac),
            Some(&OverrideValue::Int(17))
        );
        assert!(
            edited(&set(&ac, None).expect("ac can be cleared"))
                .overrides
                .is_empty()
        );
        assert!(set(&ac, Some(12)).expect("no change").upserts.is_empty());
        assert!(matches!(
            set(&StatKey::Known(KnownStat::Group(StatGroup::Save)), Some(1)),
            Err(EngineError::Malformed { .. })
        ));
    }

    #[test]
    fn a_deletion_leaves_the_order_and_frees_the_children() {
        let (campaign, dm) = campaign();
        let caster = creature(dm, "Mirelle");
        let other = creature(dm, "Borin");
        let mut summon = creature(dm, "Wolf");
        summon.parent = Some(caster.id);
        let (caster_id, other_id, summon_id) = (caster.id, other.id, summon.id);
        let mut state = state_with(campaign, vec![caster.into(), other.into(), summon.into()]);
        queue(&mut state, caster_id, 18);
        queue(&mut state, other_id, 9);
        let started = run(&state, &Command::AdvanceInitiative).expect("the battle starts");
        crate::state::WorkingSetMut::apply(&mut state, &started.patch());

        let deleted = run(
            &state,
            &Command::DeleteEntity {
                entity: caster_id,
                expected_rev: None,
            },
        )
        .expect("the caster is deleted");

        assert_eq!(deleted.removals, vec![caster_id]);
        assert_eq!(deleted.upserts.len(), 1);
        assert_eq!(deleted.upserts[0].id(), summon_id);
        assert_eq!(deleted.upserts[0].parent(), None);
        let order = &deleted
            .campaign
            .as_ref()
            .expect("the order changed")
            .initiative;
        assert_eq!(order.entries.len(), 1);
        assert_eq!(order.current, Some(other_id));
        assert!(
            deleted
                .events
                .contains(&Event::EntityRemoved { id: caster_id })
        );
        assert!(deleted.events.contains(&Event::CampaignChanged));

        crate::state::WorkingSetMut::apply(&mut state, &deleted.patch());
        assert!(matches!(
            run(
                &state,
                &Command::DeleteEntity {
                    entity: caster_id,
                    expected_rev: None,
                },
            ),
            Err(EngineError::NotFound { .. })
        ));
    }
}
