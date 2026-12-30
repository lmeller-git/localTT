//! The `Roll` command: specs, context, audience and feed entry (see `docs/engine.md` section 4).

use localtt_core::types::{
    Audience,
    DiceExpr,
    EntityId,
    FeedEntry,
    FeedEntryId,
    FeedPayload,
    InventoryEntryId,
    PlayerId,
    Roll,
    RollContext,
    RollKind,
    StatKey,
    StatblockEntity,
};

use super::{CommandEnv, Event, RollSpec, Transition, cap_feed, load_statblock, stamped_with_feed};
use crate::{
    content::materialize_content,
    dice::{self, RollPlan, TermPlan},
    error::{ElementRef, EngineError},
    rules::{self, RollParts, RulesContext},
    state::WorkingSet,
};

/// The fields of one [`super::Command::Roll`].
pub(super) struct RollRequest<'a> {
    pub(super) entity: Option<EntityId>,
    pub(super) spec: &'a RollSpec,
    pub(super) audience: Option<Audience>,
    pub(super) ammunition: Option<InventoryEntryId>,
}

/// The `Roll` command (see `docs/engine.md` section 4): validates the spec, rolls the plan
/// through the environment and appends exactly one feed entry. The actor is
/// required; a roll is always attributed. A shot takes its ammunition along.
pub(super) fn roll_command(
    state: &dyn WorkingSet,
    request: &RollRequest<'_>,
    actor: Option<PlayerId>,
    env: &mut dyn CommandEnv,
) -> Result<Transition, EngineError> {
    let RollRequest {
        entity,
        spec,
        audience,
        ammunition,
    } = *request;
    let Some(actor) = actor else {
        return Err(EngineError::Malformed {
            reason: "a roll requires an actor".to_owned(),
        });
    };
    if let Some(id) = entity
        && state.entity(id)?.is_none()
    {
        return Err(EngineError::NotFound {
            entity: id,
            element: None,
        });
    }
    let (plan, context) = match spec {
        RollSpec::Expression { expr, target } => {
            let context = target.as_ref().map(|target| RollContext {
                kind: stat_family(target),
                stat: Some(target.clone()),
                target_dc: None,
            });
            let plan = RollPlan {
                terms: vec![TermPlan {
                    expr: expr.clone(),
                    source: None,
                }],
                expression: expr.clone(),
            };
            (plan, context)
        }
        RollSpec::Check {
            stat,
            target_dc,
            bonus,
        } => {
            let Some(id) = entity else {
                return Err(EngineError::Malformed {
                    reason: "a check requires an entity to derive from".to_owned(),
                });
            };
            let plan = d20(&parts_of(state, id, stat, *bonus, env)?);
            let context = RollContext {
                kind: stat_family(stat),
                stat: Some(stat.clone()),
                target_dc: *target_dc,
            };
            (plan, Some(context))
        }
    };
    let shooter = match ammunition {
        Some(entry) => {
            let Some(id) = entity else {
                return Err(EngineError::Malformed {
                    reason: "a shot requires an entity that has the ammunition".to_owned(),
                });
            };
            let mut statblock = load_statblock(state, id, None)?;
            shoot(&mut statblock, entry)?.then_some(statblock)
        }
        None => None,
    };
    // One gate for both specs: the wire expression and the sheet-derived dice
    // meet the same caps, and no draw happens before the plan is validated.
    dice::validate(&plan.expression)?;
    let result = env.roll(&plan)?;
    let now = env.now();
    let audience = audience.unwrap_or(state.campaign().settings.player_roll_audience_default);
    let roll = Roll {
        id: env.new_id(),
        roller: actor,
        entity,
        ts: now,
        expr: plan.expression,
        result,
        context,
        audience,
    };
    let entry = roll_entry(state, roll);
    let (feed_appends, feed_keep_from) =
        cap_feed(state.campaign().settings.feed_capacity, vec![entry]);
    if let Some(shooter) = shooter {
        return Ok(stamped_with_feed(
            shooter,
            now,
            feed_appends,
            feed_keep_from,
            Vec::new(),
        ));
    }
    let events = vec![Event::FeedAppended {
        ids: feed_appends.iter().map(|entry| entry.id).collect(),
    }];
    Ok(Transition {
        campaign: None,
        upserts: Vec::new(),
        removals: Vec::new(),
        feed_appends,
        feed_keep_from,
        warnings: Vec::new(),
        events,
    })
}

/// What the sheet of `entity` adds to a roll of `stat`; `bonus` replaces the flat
/// part.
pub(super) fn parts_of(
    state: &dyn WorkingSet,
    entity: EntityId,
    stat: &StatKey,
    bonus: Option<i32>,
    env: &dyn CommandEnv,
) -> Result<RollParts, EngineError> {
    let statblock = load_statblock(state, entity, None)?;
    let content = materialize_content(&statblock, env.reference())?;
    let ctx = RulesContext {
        now: state.campaign().time_of(entity),
        content: &content,
    };
    match bonus {
        Some(bonus) => rules::roll_parts_with_bonus(&statblock, stat, bonus, &ctx),
        None => rules::roll_parts(&statblock, stat, &ctx),
    }
}

/// A d20 with everything that is added to it.
pub(super) fn d20(parts: &RollParts) -> RollPlan {
    let die = DiceExpr::Roll {
        count: 1,
        sides: 20,
        keep: None,
    };
    dice::compose(die, parts)
}

/// A roll as the next feed entry.
pub(super) fn roll_entry(state: &dyn WorkingSet, roll: Roll) -> FeedEntry {
    let campaign = state.campaign();
    FeedEntry {
        id: FeedEntryId::new(state.next_feed_id()),
        ts: roll.ts,
        clock_s: roll
            .entity
            .map_or(campaign.clock.now_s, |id| campaign.time_of(id)),
        actor: Some(roll.roller),
        entity: roll.entity,
        audience: roll.audience,
        payload: FeedPayload::Roll { roll },
    }
}

/// Takes one of `entry` for a shot. `false` when there is nothing left to
/// shoot, which the roll does not care about.
pub(super) fn shoot(
    statblock: &mut StatblockEntity,
    entry: InventoryEntryId,
) -> Result<bool, EngineError> {
    let mut inventory = statblock.body.inventory.iter_mut();
    let Some(stored) = inventory.find(|stored| stored.id == entry) else {
        return Err(EngineError::NotFound {
            entity: statblock.id,
            element: Some(ElementRef::Item(entry)),
        });
    };
    if stored.qty < 1 {
        return Ok(false);
    }
    stored.qty -= 1;
    stored.shot = stored.shot.saturating_add(1);
    Ok(true)
}

/// The stat-family map (see `docs/engine.md` section 4): the key's prefix decides the
/// roll kind; anything else is `Other`.
pub(super) fn stat_family(stat: &StatKey) -> RollKind {
    let key = stat.to_string();
    if key.starts_with("save.") {
        RollKind::Save
    } else if ["skill.", "ability.", "ability_mod."]
        .iter()
        .any(|prefix| key.starts_with(prefix))
    {
        RollKind::Check
    } else if key.starts_with("attack.") {
        RollKind::Attack
    } else if key.starts_with("damage.") {
        RollKind::Damage
    } else {
        RollKind::Other
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::builders::literal::stat;

    use super::*;

    #[test]
    fn the_stat_family_map_follows_the_prefixes() {
        let family = |key: &str| stat_family(&stat(key).expect("a literal stat key"));
        assert_eq!(family("save.wis"), RollKind::Save);
        assert_eq!(family("skill.arcana"), RollKind::Check);
        assert_eq!(family("ability.str"), RollKind::Check);
        assert_eq!(family("ability_mod.str"), RollKind::Check);
        assert_eq!(family("attack.spell"), RollKind::Attack);
        assert_eq!(family("damage.fire"), RollKind::Damage);
        assert_eq!(family("passive.perception"), RollKind::Other);
        assert_eq!(family("hp"), RollKind::Other);
        assert_eq!(family("save"), RollKind::Other);
    }
}
