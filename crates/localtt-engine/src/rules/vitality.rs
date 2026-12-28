//! What exhaustion does to a sheet, and the hit point maximum that counts at
//! the moment (see `docs/engine.md` section 3.12).

use localtt_core::types::{
    Ability,
    AttackKind,
    CampaignTime,
    KnownStat,
    Modifier,
    OverrideValue,
    StatKey,
    StatblockEntity,
};

use crate::{
    error::{Warning, WarningCode},
    rules::{
        ABILITIES,
        Contribution,
        ContributionOp,
        ContributionSource,
        Staged,
        base_contribution,
        collect::{self, Pending},
        element_for,
        formula,
        resolve,
        stage,
        stored_scores,
        tables::{self, SKILLS},
    },
};

/// The stat that is the hit point maximum.
pub(super) const HP_MAX: StatKey = StatKey::Known(KnownStat::HpMax);

/// The level that kills.
const DEADLY: u8 = 6;

/// How the breakdowns name exhaustion.
pub(super) const EXHAUSTION: &str = "Exhaustion";

/// The hit point maximum that counts at `now`: the written one with what
/// features and statuses add or take, and half of that from the fourth level of
/// exhaustion. The written maximum stays as it is, so it is back as soon as the
/// reason is gone.
///
/// Items do not count, because their text can be out of reach where hit points
/// are shown.
#[must_use]
#[inline]
pub fn hp_maximum(entity: &StatblockEntity, now: CampaignTime) -> i32 {
    let body = &entity.body;
    let overridden = body.overrides.get(&HP_MAX);
    if let Some(OverrideValue::Int(maximum)) = overridden {
        return (*maximum).max(0);
    }
    let concerned = |modifier: &Modifier| modifier.target == HP_MAX;
    let changed = body.exhaustion >= 4
        || body
            .features
            .iter()
            .any(|it| it.modifiers.iter().any(concerned))
        || body
            .statuses
            .iter()
            .any(|it| it.modifiers.iter().any(concerned));
    if !changed {
        return body.hp.max;
    }
    staged_hp_maximum(entity, now).computed.unwrap_or_default()
}

/// The hit point maximum with its breakdown, before an override.
pub(super) fn staged_hp_maximum(entity: &StatblockEntity, now: CampaignTime) -> Staged {
    let body = &entity.body;
    let classes = tables::class_snapshots(entity);
    let level = tables::total_level(&classes);
    let scores = stored_scores(&body.abilities);
    let env = formula::EvalEnv {
        abilities: &scores,
        proficiency_bonus: tables::proficiency_bonus(body.profile, body.cr, level),
        level,
        classes: &classes,
    };
    let mut contributions = vec![base_contribution(ContributionOp::Set, body.hp.max)];
    contributions.extend(
        collect::without_items(entity, now)
            .iter()
            .filter(|pending| pending.target == HP_MAX)
            .filter_map(|pending| resolve(pending, &env, entity.id).contribution),
    );
    let mut staged = stage(contributions);
    if body.exhaustion >= 4 {
        lose(&mut staged, |maximum| maximum - maximum / 2);
    }
    // A reduction can be larger than what there was.
    staged.computed = staged.computed.map(|maximum| maximum.max(0));
    staged
}

/// Halves the speed from the second level of exhaustion and takes all of it from
/// the fifth.
pub(super) fn slow_down(exhaustion: u8, speed: &mut Staged) {
    match exhaustion {
        0 | 1 => {}
        2..=4 => lose(speed, |feet| feet - feet / 2),
        5.. => lose(speed, |feet| feet),
    }
}

/// Takes a part of a value away because of exhaustion.
fn lose(staged: &mut Staged, part: impl Fn(i32) -> i32) {
    let Some(value) = staged.computed.filter(|value| *value > 0) else {
        return;
    };
    let lost = part(value);
    staged.computed = Some(value - lost);
    staged.breakdown.push(Contribution {
        label: EXHAUSTION.to_owned(),
        ..base_contribution(ContributionOp::Add, -lost)
    });
}

/// The rolls that `exhaustion` gives disadvantage on: checks from the first
/// level, attacks and saves from the third.
pub(super) fn hindered_rolls(exhaustion: u8) -> impl Iterator<Item = StatKey> {
    let checks = ABILITIES
        .map(KnownStat::AbilityModifier)
        .into_iter()
        .chain(SKILLS.map(KnownStat::Skill))
        .chain([KnownStat::Initiative]);
    let attacks = [AttackKind::Melee, AttackKind::Ranged, AttackKind::Spell];
    let fights = ABILITIES
        .map(|ability: Ability| KnownStat::Save(ability))
        .into_iter()
        .chain(attacks.map(KnownStat::Attack));
    checks
        .filter(move |_| exhaustion >= 1)
        .chain(fights.filter(move |_| exhaustion >= 3))
        .map(StatKey::Known)
}

/// What is wrong with the hit points: a creature that the rules let die, and
/// items that would change the maximum. The app only says so.
pub(super) fn warnings(
    entity: &StatblockEntity,
    maximum: Option<i32>,
    pendings: &[Pending],
) -> Vec<Warning> {
    let exhausted = entity.body.exhaustion >= DEADLY;
    let deadly = if exhausted {
        Some("the sixth level of exhaustion")
    } else if maximum == Some(0) && entity.body.hp.max > 0 {
        Some("a hit point maximum of 0")
    } else {
        None
    };
    let mut warnings = Vec::new();
    warnings.extend(deadly.map(|reason| Warning {
        code: WarningCode::Deadly,
        message: format!("{} dies of {reason}", entity.name),
        entity: Some(entity.id),
        element: None,
    }));
    let items = pendings.iter().filter(|pending| {
        pending.target == HP_MAX && matches!(pending.source, ContributionSource::Item(_))
    });
    warnings.extend(items.map(|pending| Warning {
        code: WarningCode::UnmodeledCondition,
        message: format!(
            "`{}` does not change the hit point maximum: only features and statuses do",
            pending.label
        ),
        entity: Some(entity.id),
        element: element_for(pending.source),
    }));
    warnings
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            Abilities,
            EntityId,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntry,
            FeatureEntryId,
            Formula,
            FormulaExpr,
            InlineItem,
            InventoryItem,
            ItemKind,
            ItemState,
            PlayerId,
            RefOrText,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
        },
    };

    use super::*;
    use crate::rules::{DerivedSheet, RollHint, RulesContext, derive};

    fn now() -> CampaignTime {
        CampaignTime::from_seconds(100)
    }

    /// A fighter of the fifth level with 27 of 27 hit points and 30 feet.
    fn fighter(exhaustion: u8) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder
            .abilities(Abilities::all(10))
            .hp(27, 27)
            .exhaustion(exhaustion)
            .class_level(RefOrText::Text("Fighter".to_owned()), 5, None);
        let mut entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set");
        entity.body.speed.walk_ft = 30;
        entity
    }

    fn with_status(mut entity: StatblockEntity, value: Formula) -> StatblockEntity {
        entity.body.statuses.push(Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: "Life drain".to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Timed {
                expires_at: CampaignTime::from_seconds(200),
            },
            source: None,
            modifiers: vec![Modifier::add(HP_MAX, value)],
        });
        entity
    }

    fn sheet(entity: &StatblockEntity) -> DerivedSheet {
        let content = BTreeMap::new();
        derive(
            entity,
            &RulesContext {
                now: now(),
                content: &content,
            },
        )
    }

    fn number(sheet: &DerivedSheet, key: &str) -> Option<i32> {
        let key = StatKey::parse(key).expect("a literal key");
        sheet.values[&key].computed
    }

    #[test]
    fn every_level_adds_its_effect_to_the_ones_before() {
        for (level, speed, maximum, checks, saves) in [
            (0, 30, 27, false, false),
            (1, 30, 27, true, false),
            (2, 15, 27, true, false),
            (3, 15, 27, true, true),
            (4, 15, 13, true, true),
            (5, 0, 13, true, true),
            (6, 0, 13, true, true),
        ] {
            let sheet = sheet(&fighter(level));

            let hindered = |key: &str| {
                let key = StatKey::parse(key).expect("a literal key");
                sheet.values.get(&key).and_then(|value| value.hint) == Some(RollHint::Disadvantage)
            };
            assert_eq!(number(&sheet, "speed"), Some(speed), "level {level}");
            assert_eq!(number(&sheet, "hp.max"), Some(maximum), "level {level}");
            for key in ["ability_mod.int", "skill.stealth", "initiative"] {
                assert_eq!(hindered(key), checks, "{key} at level {level}");
            }
            for key in ["save.con", "attack.melee", "attack.ranged"] {
                assert_eq!(hindered(key), saves, "{key} at level {level}");
            }
            let deadly = sheet
                .warnings
                .iter()
                .any(|it| it.code == WarningCode::Deadly);
            assert_eq!(deadly, level == 6, "level {level}");
        }
    }

    #[test]
    fn a_passive_score_follows_the_check() {
        let rested = number(&sheet(&fighter(0)), "passive.perception");
        let tired = number(&sheet(&fighter(1)), "passive.perception");

        assert_eq!(rested.zip(tired).map(|(a, b)| a - b), Some(5));
    }

    #[test]
    fn the_spell_attack_is_hindered_only_where_there_is_one() {
        let spell = StatKey::Known(KnownStat::Attack(AttackKind::Spell));

        assert!(!sheet(&fighter(3)).values.contains_key(&spell));
    }

    #[test]
    fn a_status_lowers_the_maximum_until_it_ends_and_exhaustion_halves_the_rest() {
        let drained = with_status(fighter(0), Formula::Const(-7));
        let both = with_status(fighter(4), Formula::Const(-7));
        let later = CampaignTime::from_seconds(200);

        assert_eq!(hp_maximum(&drained, now()), 20);
        assert_eq!(hp_maximum(&drained, later), 27, "it has ended");
        assert_eq!(hp_maximum(&both, now()), 10);
        assert_eq!(drained.body.hp.max, 27, "what is written stays");
        let key = HP_MAX;
        let sheet = sheet(&both);
        let labels: Vec<_> = sheet.values[&key]
            .breakdown
            .iter()
            .map(|part| (part.label.as_str(), part.value))
            .collect();
        assert_eq!(
            labels[1..],
            [("Life drain", Some(-7)), (EXHAUSTION, Some(-10))]
        );
    }

    #[test]
    fn a_feature_can_raise_it_by_the_level() {
        let mut entity = fighter(0);
        entity.body.features.push(FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Feat,
            name: "Tough".to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers: vec![Modifier::add(HP_MAX, Formula::Expr(FormulaExpr::Level))],
            ext: Ext::default(),
        });

        assert_eq!(hp_maximum(&entity, now()), 32);
        assert_eq!(number(&sheet(&entity), "hp.max"), Some(32));
    }

    #[test]
    fn it_never_falls_below_zero_and_zero_is_deadly() {
        let entity = with_status(fighter(0), Formula::Const(-40));

        assert_eq!(hp_maximum(&entity, now()), 0);
        let warnings = sheet(&entity).warnings;
        assert!(warnings.iter().any(|it| it.code == WarningCode::Deadly));
    }

    #[test]
    fn an_override_wins() {
        let mut entity = with_status(fighter(4), Formula::Const(-7));
        entity.body.overrides.insert(HP_MAX, OverrideValue::Int(25));

        assert_eq!(hp_maximum(&entity, now()), 25);
        assert_eq!(
            sheet(&entity).values[&HP_MAX].effective,
            Some(OverrideValue::Int(25))
        );
    }

    #[test]
    fn an_item_does_not_change_it_and_the_sheet_says_so() {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(27, 27);
        let ring = InventoryItem::Inline(InlineItem {
            name: "Ring of Vigor".to_owned(),
            description: String::new(),
            kind: ItemKind::Other,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers: vec![Modifier::add(HP_MAX, Formula::Const(5))],
            resource: None,
            ext: Ext::default(),
        });
        builder.item(ring, 1, ItemState::Equipped, false);
        let entity = builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set");

        let sheet = sheet(&entity);

        assert_eq!(number(&sheet, "hp.max"), Some(27));
        assert_eq!(hp_maximum(&entity, now()), 27);
        assert_eq!(sheet.warnings[0].code, WarningCode::UnmodeledCondition);
    }
}
