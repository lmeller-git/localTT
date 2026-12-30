//! Modifier collection: sources, condition gates, labels and warning scoping
//! (see `docs/engine.md` section 3).

use localtt_core::types::{
    Ability,
    ArmorProperties,
    AttackKind,
    CampaignTime,
    Condition,
    EntityId,
    InlineItem,
    InventoryEntry,
    InventoryItem,
    ItemProperties,
    KnownStat,
    Modifier,
    ModifierOp,
    Proficiencies,
    Skill,
    StatKey,
    StatblockEntity,
    StatusDuration,
};

use crate::{
    content::{ContentData, ContentKind, MAGIC_ITEM},
    error::{ElementRef, Warning, WarningCode},
    rules::{
        ContributionSource,
        RulesContext,
        armor_proficiency,
        element_for,
        tables::{SKILLS, skill_ability},
        vitality,
    },
};

/// One modifier that passed its condition gate, carrying its unevaluated
/// operand until the derivation stage it targets.
pub(super) struct Pending {
    /// The stat or group the modifier targets.
    pub(super) target: StatKey,
    /// The element the modifier came from.
    pub(super) source: ContributionSource,
    /// Display attribution: the modifier's note, else the source's name.
    pub(super) label: String,
    /// The operation, carrying the unevaluated operand.
    pub(super) op: ModifierOp,
}

/// One inventory entry with its resolved item definition.
pub(super) struct ItemSource<'a> {
    /// The entry itself.
    pub(super) entry: &'a InventoryEntry,
    /// The item definition; `None` when a reference did not resolve.
    pub(super) item: Option<&'a InlineItem>,
    /// Whether it is a magic item, as far as its source or its rules say.
    pub(super) magical: bool,
    /// Whether the entry's quantity lets it contribute (see `docs/engine.md` section 3).
    pub(super) usable: bool,
}

impl ItemSource<'_> {
    /// Whether it is in use: equipped and at least one of it.
    pub(super) fn is_worn(&self) -> bool {
        self.usable && self.entry.state.is_equipped()
    }

    /// Whether it is worn armor or a shield that `trained` leaves out.
    pub(super) fn is_untrained_armor(&self, trained: &Proficiencies) -> bool {
        self.is_worn()
            && self.item.is_some_and(|item| {
                item.properties.as_ref().is_some_and(|properties| {
                    armor_proficiency::is_missing(trained, &item.name, properties)
                })
            })
    }
}

/// Everything one collection pass yields: applicable modifiers in source
/// order, resolved inventory entries in document order, and the warnings the
/// gates raised.
pub(super) struct Collected<'a> {
    /// Applicable modifiers.
    pub(super) pendings: Vec<Pending>,
    /// Every inventory entry, resolved or not, in `inventory` order.
    pub(super) items: Vec<ItemSource<'a>>,
    /// Entity-scoped warnings raised while collecting.
    pub(super) warnings: Vec<Warning>,
}

/// Collects the applicable modifiers and resolved items of one entity at one
/// instant (see `docs/engine.md` section 3): features, then inventory, then statuses.
pub(super) fn collect<'a>(entity: &'a StatblockEntity, ctx: &'a RulesContext<'a>) -> Collected<'a> {
    let mut collector = Collector {
        entity,
        now: ctx.now,
        pendings: Vec::new(),
        items: Vec::with_capacity(entity.body.inventory.len()),
        warnings: Vec::new(),
    };
    collector.features();
    collector.inventory(ctx);
    collector.worn_armor();
    collector.statuses();
    collector.exhaustion();
    collector.attunement();
    Collected {
        pendings: collector.pendings,
        items: collector.items,
        warnings: collector.warnings,
    }
}

/// The applicable modifiers of features and statuses alone, for a value that
/// does not need the reference.
pub(super) fn without_items(entity: &StatblockEntity, now: CampaignTime) -> Vec<Pending> {
    let mut collector = Collector {
        entity,
        now,
        pendings: Vec::new(),
        items: Vec::new(),
        warnings: Vec::new(),
    };
    collector.features();
    collector.statuses();
    collector.pendings
}

/// The mutable state of one collection pass.
struct Collector<'a> {
    /// The entity being collected.
    entity: &'a StatblockEntity,
    /// The campaign instant used for status expiry.
    now: CampaignTime,
    /// Applicable modifiers so far, in source order.
    pendings: Vec<Pending>,
    /// Resolved inventory entries so far.
    items: Vec<ItemSource<'a>>,
    /// Warnings so far.
    warnings: Vec<Warning>,
}

impl<'a> Collector<'a> {
    /// Feature modifiers in `features` order.
    fn features(&mut self) {
        let entity = self.entity;
        for feature in &entity.body.features {
            for modifier in &feature.modifiers {
                self.push(
                    modifier,
                    Origin {
                        source: ContributionSource::Feature(feature.id),
                        name: &feature.name,
                        noted: true,
                        state: SourceState::Inert,
                    },
                );
            }
        }
    }

    /// Item modifiers in `inventory` order, resolving references through the
    /// context (see `docs/engine.md` section 3) and gating on quantity.
    fn inventory(&mut self, ctx: &'a RulesContext<'a>) {
        let entity = self.entity;
        for entry in &entity.body.inventory {
            let item = resolve_item(entry, ctx, entity.id, &mut self.warnings);
            let usable = quantity_usable(entry, item, entity.id, &mut self.warnings);
            self.items.push(ItemSource {
                entry,
                item,
                magical: item.is_some_and(|item| is_magical(entry, item, ctx)),
                usable,
            });
            let Some(item) = item else {
                continue;
            };
            if !usable {
                continue;
            }
            let state = SourceState::Item {
                equipped: entry.state.is_equipped(),
                attuned: entry.attuned,
            };
            for modifier in &item.modifiers {
                self.push(
                    modifier,
                    Origin {
                        source: ContributionSource::Item(entry.id),
                        name: entry.known_name(),
                        noted: entry.unidentified.is_none(),
                        state,
                    },
                );
            }
        }
    }

    /// What worn armor does to rolls: without the proficiency, disadvantage on
    /// everything with Strength or Dexterity; else what the armor itself does to
    /// Stealth. Disadvantage does not add up, so each roll gets one.
    fn worn_armor(&mut self) {
        let trained = &self.entity.body.proficiencies;
        let mut hindered = Vec::new();
        for source in &self.items {
            if source.is_untrained_armor(trained) {
                let name = source.entry.known_name();
                self.warnings.push(Warning {
                    code: WarningCode::ArmorProficiency,
                    message: format!(
                        "`{name}` is worn without the proficiency: disadvantage with Strength \
                         and Dexterity, and no spells"
                    ),
                    entity: Some(self.entity.id),
                    element: Some(ElementRef::Item(source.entry.id)),
                });
                if hindered.is_empty() {
                    hindered = strength_and_dexterity_rolls()
                        .map(|target| (target, source.entry, "not proficient"))
                        .collect();
                }
            }
        }
        let noisy = self.items.iter().find(|source| {
            source.is_worn()
                && matches!(
                    source.item.and_then(|item| item.properties.as_ref()),
                    Some(ItemProperties::Armor(ArmorProperties {
                        stealth_disadvantage: true,
                        ..
                    }))
                )
        });
        if let Some(source) = noisy.filter(|_| hindered.is_empty()) {
            let stealth = StatKey::Known(KnownStat::Skill(Skill::Stealth));
            hindered.push((stealth, source.entry, "noisy"));
        }
        let pendings = hindered.into_iter().map(|(target, entry, why)| Pending {
            target,
            source: ContributionSource::Item(entry.id),
            label: format!("{} ({why})", entry.known_name()),
            op: ModifierOp::Disadvantage,
        });
        self.pendings.extend(pendings);
    }

    /// Status modifiers in `statuses` order. An expired `Timed` status stays
    /// on the sheet but contributes nothing (soft expiry; see `docs/engine.md` section 3).
    fn statuses(&mut self) {
        let entity = self.entity;
        for status in &entity.body.statuses {
            if is_expired(&status.duration, self.now) {
                continue;
            }
            for modifier in &status.modifiers {
                self.push(
                    modifier,
                    Origin {
                        source: ContributionSource::Status(status.id),
                        name: &status.name,
                        noted: true,
                        state: SourceState::Inert,
                    },
                );
            }
        }
    }

    /// The disadvantage that exhaustion brings, on each roll that has none yet:
    /// disadvantage does not add up.
    fn exhaustion(&mut self) {
        for target in vitality::hindered_rolls(self.entity.body.exhaustion) {
            let hindered = self
                .pendings
                .iter()
                .any(|pending| pending.target == target && pending.op == ModifierOp::Disadvantage);
            if !hindered {
                self.pendings.push(Pending {
                    target,
                    source: ContributionSource::Base,
                    label: vitality::EXHAUSTION.to_owned(),
                    op: ModifierOp::Disadvantage,
                });
            }
        }
    }

    /// The attunement warnings: more than three attuned entries warn once per
    /// derivation, element-less, and so does every item in use that still needs
    /// attunement (see `docs/engine.md` section 3).
    fn attunement(&mut self) {
        for source in &self.items {
            let needs_it = source.item.is_some_and(|item| item.requires_attunement);
            if needs_it && source.is_worn() && !source.entry.attuned {
                self.warnings.push(Warning {
                    code: WarningCode::NotAttuned,
                    message: format!(
                        "`{}` is equipped without attunement, so its magic does not work",
                        source.entry.known_name()
                    ),
                    entity: Some(self.entity.id),
                    element: Some(ElementRef::Item(source.entry.id)),
                });
            }
        }
        let attuned = self
            .entity
            .body
            .inventory
            .iter()
            .filter(|entry| entry.attuned)
            .count();
        if attuned > 3 {
            self.warnings.push(Warning {
                code: WarningCode::OverAttunement,
                message: format!("{attuned} attuned entries exceed the limit of 3"),
                entity: Some(self.entity.id),
                element: None,
            });
        }
    }

    /// Applies one modifier's condition gate and records it when it applies.
    fn push(&mut self, modifier: &Modifier, origin: Origin<'_>) {
        match condition_outcome(&modifier.when, origin.state, self.entity, self.now) {
            ConditionOutcome::Applies => self.pendings.push(Pending {
                target: modifier.target.clone(),
                source: origin.source,
                label: label_for(modifier, &origin),
                op: modifier.op.clone(),
            }),
            ConditionOutcome::Skipped => {}
            ConditionOutcome::Unmodeled => self.warnings.push(Warning {
                code: WarningCode::UnmodeledCondition,
                message: format!("the condition on {} is not modeled", origin.name),
                entity: Some(self.entity.id),
                element: element_for(origin.source),
            }),
        }
    }
}

/// Where a candidate modifier comes from.
struct Origin<'a> {
    /// The element the modifier came from.
    source: ContributionSource,
    /// The source's display name.
    name: &'a str,
    /// Whether a modifier's note may show; the note of an unidentified item could
    /// say what it is.
    noted: bool,
    /// What the source's own state can satisfy.
    state: SourceState,
}

/// What a source can satisfy `Equipped`/`Attuned` conditions against
/// (see `docs/engine.md` section 3).
#[derive(Clone, Copy)]
enum SourceState {
    /// A feature or status: neither condition is ever satisfiable.
    Inert,
    /// An inventory entry and its state flags.
    Item {
        /// Whether the entry is equipped.
        equipped: bool,
        /// Whether the entry is attuned.
        attuned: bool,
    },
}

/// How a condition gate resolved (see `docs/engine.md` section 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConditionOutcome {
    /// The modifier applies.
    Applies,
    /// The modifier is skipped silently.
    Skipped,
    /// The condition is unmodeled: skip and warn.
    Unmodeled,
}

impl From<bool> for ConditionOutcome {
    fn from(holds: bool) -> Self {
        if holds { Self::Applies } else { Self::Skipped }
    }
}

/// Evaluates a condition gate for one source; no condition always applies.
fn condition_outcome(
    when: &Option<Condition>,
    state: SourceState,
    entity: &StatblockEntity,
    now: CampaignTime,
) -> ConditionOutcome {
    when.as_ref()
        .map_or(ConditionOutcome::Applies, |condition| {
            evaluate(condition, state, entity, now)
        })
}

/// Evaluates one condition. An unmodeled part only matters while the others
/// leave the answer open.
fn evaluate(
    condition: &Condition,
    state: SourceState,
    entity: &StatblockEntity,
    now: CampaignTime,
) -> ConditionOutcome {
    let part = |condition: &Condition| evaluate(condition, state, entity, now);
    match condition {
        Condition::Equipped => {
            ConditionOutcome::from(matches!(state, SourceState::Item { equipped: true, .. }))
        }
        Condition::Attuned => {
            ConditionOutcome::from(matches!(state, SourceState::Item { attuned: true, .. }))
        }
        Condition::StatusActive { name } => {
            ConditionOutcome::from(has_active_status(entity, name, now))
        }
        Condition::Custom { .. } => ConditionOutcome::Unmodeled,
        Condition::All { of } => decide(
            of.iter().map(part),
            ConditionOutcome::Skipped,
            ConditionOutcome::Applies,
        ),
        Condition::Any { of } => decide(
            of.iter().map(part),
            ConditionOutcome::Applies,
            ConditionOutcome::Skipped,
        ),
        Condition::Not { of } => match part(of) {
            ConditionOutcome::Applies => ConditionOutcome::Skipped,
            ConditionOutcome::Skipped => ConditionOutcome::Applies,
            ConditionOutcome::Unmodeled => ConditionOutcome::Unmodeled,
        },
    }
}

/// Combines the parts of a condition: one `deciding` part settles it, else an
/// unmodeled one leaves it unmodeled, else it is `otherwise`.
fn decide(
    parts: impl Iterator<Item = ConditionOutcome>,
    deciding: ConditionOutcome,
    otherwise: ConditionOutcome,
) -> ConditionOutcome {
    let mut outcome = otherwise;
    for part in parts {
        if part == deciding {
            return deciding;
        }
        if part == ConditionOutcome::Unmodeled {
            outcome = part;
        }
    }
    outcome
}

/// Whether an item is magical: its source lists it among the magic items, it
/// needs attunement, it is a +1 weapon, or its text calls it so.
fn is_magical(entry: &InventoryEntry, item: &InlineItem, ctx: &RulesContext<'_>) -> bool {
    let listed = match &entry.item {
        InventoryItem::Ref(reference) => ctx
            .content
            .get(&reference.id)
            .is_some_and(|content| content.item.group == MAGIC_ITEM),
        InventoryItem::Inline(_) => false,
    };
    let better =
        matches!(&item.properties, Some(ItemProperties::Weapon(weapon)) if weapon.bonus > 0);
    let called = ["this magic ", "This magic "]
        .iter()
        .any(|words| item.description.contains(words));
    listed || better || item.requires_attunement || called
}

/// Every roll that uses Strength or Dexterity.
fn strength_and_dexterity_rolls() -> impl Iterator<Item = StatKey> {
    let concerned = [Ability::Strength, Ability::Dexterity];
    let skills = SKILLS
        .into_iter()
        .filter(move |skill| concerned.contains(&skill_ability(*skill)))
        .map(KnownStat::Skill);
    concerned
        .into_iter()
        .flat_map(|ability| {
            [
                KnownStat::AbilityModifier(ability),
                KnownStat::Save(ability),
            ]
        })
        .chain(skills)
        .chain([
            KnownStat::Initiative,
            KnownStat::Attack(AttackKind::Melee),
            KnownStat::Attack(AttackKind::Ranged),
        ])
        .map(StatKey::Known)
}

/// Whether an unexpired status matches `name` case-insensitively.
fn has_active_status(entity: &StatblockEntity, name: &str, now: CampaignTime) -> bool {
    entity
        .body
        .statuses
        .iter()
        .any(|status| status.name.eq_ignore_ascii_case(name) && !is_expired(&status.duration, now))
}

/// Soft expiry: only `Timed` statuses expire, at `now >= expires_at`.
pub(crate) fn is_expired(duration: &StatusDuration, now: CampaignTime) -> bool {
    match duration {
        StatusDuration::Timed { expires_at } => now >= *expires_at,
        StatusDuration::UntilRest { .. }
        | StatusDuration::Indefinite
        | StatusDuration::Manual { .. } => false,
    }
}

/// Resolves an entry's item definition: an inline payload as-is, a reference
/// through `ContentData::Item`. A reference that does not resolve to an item
/// warns `UnresolvedReference` scoped to the entry and yields nothing.
fn resolve_item<'a>(
    entry: &'a InventoryEntry,
    ctx: &'a RulesContext<'a>,
    entity: EntityId,
    warnings: &mut Vec<Warning>,
) -> Option<&'a InlineItem> {
    match &entry.item {
        InventoryItem::Inline(item) => Some(item),
        InventoryItem::Ref(reference) => {
            let resolved = ctx.content.get(&reference.id).and_then(|content| {
                if content.kind != ContentKind::Item {
                    return None;
                }
                match &content.data {
                    ContentData::Item(item) => Some(item),
                    _ => None,
                }
            });
            if resolved.is_none() {
                warnings.push(Warning {
                    code: WarningCode::UnresolvedReference,
                    message: format!("`{}` does not resolve to an item", entry.known_name()),
                    entity: Some(entity),
                    element: Some(ElementRef::Item(entry.id)),
                });
            }
            resolved
        }
    }
}

/// Whether an entry's quantity lets it contribute. A non-positive entry that
/// carries modifiers or weapon/armor/shield properties warns `ZeroQuantity`;
/// one that could not contribute anyway stays silent (see `docs/engine.md`
/// section 3).
fn quantity_usable(
    entry: &InventoryEntry,
    item: Option<&InlineItem>,
    entity: EntityId,
    warnings: &mut Vec<Warning>,
) -> bool {
    if entry.qty > 0 {
        return true;
    }
    if let Some(item) = item {
        let carries_contribution = !item.modifiers.is_empty()
            || matches!(
                item.properties,
                Some(
                    ItemProperties::Weapon(_)
                        | ItemProperties::Armor(_)
                        | ItemProperties::Shield(_)
                )
            );
        if carries_contribution {
            warnings.push(Warning {
                code: WarningCode::ZeroQuantity,
                message: format!(
                    "`{}` has quantity {} and contributes nothing",
                    entry.known_name(),
                    entry.qty
                ),
                entity: Some(entity),
                element: Some(ElementRef::Item(entry.id)),
            });
        }
    }
    false
}

/// The display attribution: the modifier's note, else the source's name.
fn label_for(modifier: &Modifier, origin: &Origin<'_>) -> String {
    match &modifier.note {
        Some(note) if origin.noted => note.clone(),
        _ => origin.name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use localtt_core::{
        builders::{
            StatblockBuilder,
            literal::{content_ref, stat},
        },
        types::{
            Abilities,
            EntityId,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntry,
            FeatureEntryId,
            Formula,
            InventoryEntry,
            InventoryEntryId,
            InventoryItem,
            ItemKind,
            ItemLook,
            ItemState,
            Modifier,
            ModifierOp,
            PlayerId,
            RefId,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
        },
    };

    use super::*;
    use crate::{content::ContentEntry, rules::RulesContext};

    fn context(content: &BTreeMap<RefId, ContentEntry>) -> RulesContext<'_> {
        RulesContext {
            now: CampaignTime::from_seconds(0),
            content,
        }
    }

    fn hero() -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(20, 20);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Tester", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn feature(name: &str, modifiers: Vec<Modifier>) -> FeatureEntry {
        FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Feat,
            name: name.to_owned(),
            reference: None,
            text: None,
            resource_id: None,
            modifiers,
            ext: Ext::default(),
        }
    }

    fn modifier(when: Option<Condition>, note: Option<&str>) -> Modifier {
        Modifier {
            target: stat("ability_mod.str").expect("a literal stat key"),
            op: ModifierOp::Add {
                value: Formula::Const(1),
            },
            when,
            note: note.map(ToOwned::to_owned),
        }
    }

    fn inline(name: &str, modifiers: Vec<Modifier>) -> InventoryItem {
        InventoryItem::Inline(InlineItem {
            name: name.to_owned(),
            description: String::new(),
            kind: ItemKind::Wondrous,
            requires_attunement: false,
            weight_oz: None,
            value: None,
            properties: None,
            modifiers,
            resource: None,
            ext: Ext::default(),
        })
    }

    fn entry(
        id: InventoryEntryId,
        item: InventoryItem,
        qty: i32,
        state: ItemState,
        attuned: bool,
    ) -> InventoryEntry {
        InventoryEntry {
            id,
            item,
            qty,
            state,
            attuned,
            notes: String::new(),
            unidentified: None,
            shot: 0,
        }
    }

    fn status(name: &str, duration: StatusDuration, modifiers: Vec<Modifier>) -> Status {
        Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: name.to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration,
            source: None,
            modifiers,
        }
    }

    #[test]
    fn modifiers_from_all_three_sources_are_collected_in_order() {
        let mut entity = hero();
        let brave = feature("Brave", vec![modifier(None, None)]);
        let brave_id = brave.id;
        entity.body.features.push(brave);
        let blade = InventoryEntryId::new();
        entity.body.inventory.push(entry(
            blade,
            inline("Lucky Blade", vec![modifier(None, None)]),
            1,
            ItemState::Carried,
            false,
        ));
        let bless = status(
            "Bless",
            StatusDuration::Indefinite,
            vec![modifier(None, None)],
        );
        let bless_id = bless.id;
        entity.body.statuses.push(bless);
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        assert!(collected.warnings.is_empty());
        let sources: Vec<_> = collected
            .pendings
            .iter()
            .map(|pending| pending.source)
            .collect();
        assert_eq!(
            sources,
            vec![
                ContributionSource::Feature(brave_id),
                ContributionSource::Item(blade),
                ContributionSource::Status(bless_id),
            ]
        );
    }

    #[test]
    fn item_equipped_and_attuned_conditions_gate_on_the_entry_state() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Ring of War",
                vec![
                    modifier(Some(Condition::Equipped), None),
                    modifier(Some(Condition::Attuned), None),
                ],
            ),
            1,
            ItemState::Carried,
            false,
        ));
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);
        assert!(collected.pendings.is_empty());

        entity.body.inventory[0].state = ItemState::Equipped;
        entity.body.inventory[0].attuned = true;
        let ctx = context(&content);
        let collected = collect(&entity, &ctx);
        assert_eq!(collected.pendings.len(), 2);
    }

    #[test]
    fn an_unidentified_item_counts_under_its_look_and_hides_notes() {
        let mut entity = hero();
        let mut ring = entry(
            InventoryEntryId::new(),
            inline("Ring of War", vec![modifier(None, Some("War"))]),
            1,
            ItemState::Carried,
            false,
        );
        ring.unidentified = Some(ItemLook {
            name: "Plain ring".to_owned(),
            text: String::new(),
        });
        entity.body.inventory.push(ring);
        let content = BTreeMap::new();

        let ctx = context(&content);
        let label = |entity: &StatblockEntity| collect(entity, &ctx).pendings[0].label.clone();
        assert_eq!(label(&entity), "Plain ring");

        entity.body.inventory[0].unidentified = None;
        assert_eq!(label(&entity), "War");
    }

    #[test]
    fn feature_and_status_equipped_conditions_gate_silently() {
        let mut entity = hero();
        entity.body.features.push(feature(
            "Armored",
            vec![
                modifier(Some(Condition::Equipped), None),
                modifier(Some(Condition::Attuned), None),
            ],
        ));
        entity.body.statuses.push(status(
            "Warded",
            StatusDuration::Indefinite,
            vec![modifier(Some(Condition::Equipped), None)],
        ));
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        assert!(collected.warnings.is_empty());
        assert!(collected.pendings.is_empty());
    }

    #[test]
    fn status_active_matches_case_insensitively_and_ignores_expiry() {
        let mut entity = hero();
        entity.body.features.push(feature(
            "Blessed",
            vec![modifier(
                Some(Condition::StatusActive {
                    name: "bless".to_owned(),
                }),
                None,
            )],
        ));
        entity.body.statuses.push(status(
            "Bless",
            StatusDuration::Timed {
                expires_at: CampaignTime::from_seconds(100),
            },
            Vec::new(),
        ));
        let content = BTreeMap::new();

        let before = context(&content);
        assert_eq!(collect(&entity, &before).pendings.len(), 1);

        let after = RulesContext {
            now: CampaignTime::from_seconds(100),
            content: &content,
        };
        assert!(collect(&entity, &after).pendings.is_empty());
    }

    #[test]
    fn expired_status_modifiers_stop_counting() {
        let mut entity = hero();
        entity.body.statuses.push(status(
            "Bless",
            StatusDuration::Timed {
                expires_at: CampaignTime::from_seconds(100),
            },
            vec![modifier(None, None)],
        ));
        let content = BTreeMap::new();

        let before = context(&content);
        assert_eq!(collect(&entity, &before).pendings.len(), 1);

        let after = RulesContext {
            now: CampaignTime::from_seconds(100),
            content: &content,
        };
        assert!(collect(&entity, &after).pendings.is_empty());
    }

    #[test]
    fn combined_conditions_follow_their_parts() {
        let all = |of: &[Condition]| Condition::All { of: of.to_vec() };
        let any = |of: &[Condition]| Condition::Any { of: of.to_vec() };
        let not = |of: Condition| Condition::Not { of: Box::new(of) };
        let custom = Condition::Custom {
            name: "in moonlight".to_owned(),
        };
        let (yes, no) = (Condition::Equipped, Condition::Attuned);
        let state = SourceState::Item {
            equipped: true,
            attuned: false,
        };
        let entity = hero();
        let cases = [
            (all(&[yes.clone(), no.clone()]), ConditionOutcome::Skipped),
            (all(&[yes.clone(), yes.clone()]), ConditionOutcome::Applies),
            (any(&[no.clone(), yes.clone()]), ConditionOutcome::Applies),
            (any(&[no.clone(), no.clone()]), ConditionOutcome::Skipped),
            (not(yes.clone()), ConditionOutcome::Skipped),
            (not(no.clone()), ConditionOutcome::Applies),
            (all(&[]), ConditionOutcome::Applies),
            (any(&[]), ConditionOutcome::Skipped),
            (
                all(&[yes.clone(), not(any(&[no.clone(), not(yes.clone())]))]),
                ConditionOutcome::Applies,
            ),
            (
                all(&[custom.clone(), no.clone()]),
                ConditionOutcome::Skipped,
            ),
            (
                all(&[custom.clone(), yes.clone()]),
                ConditionOutcome::Unmodeled,
            ),
            (
                any(&[custom.clone(), yes.clone()]),
                ConditionOutcome::Applies,
            ),
            (any(&[custom.clone(), no]), ConditionOutcome::Unmodeled),
            (not(custom), ConditionOutcome::Unmodeled),
        ];

        for (condition, expected) in cases {
            assert_eq!(
                evaluate(&condition, state, &entity, CampaignTime::from_seconds(0)),
                expected,
                "{condition:?}"
            );
        }
    }

    #[test]
    fn custom_conditions_warn_scoped_to_their_source() {
        let mut entity = hero();
        entity.body.features.push(feature(
            "Raging",
            vec![modifier(
                Some(Condition::Custom {
                    name: "while raging".to_owned(),
                }),
                None,
            )],
        ));
        let rage = status(
            "Raging",
            StatusDuration::Indefinite,
            vec![modifier(
                Some(Condition::Custom {
                    name: "while raging".to_owned(),
                }),
                None,
            )],
        );
        let rage_id = rage.id;
        entity.body.statuses.push(rage);
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        assert!(collected.pendings.is_empty());
        assert_eq!(collected.warnings.len(), 2);
        assert!(
            collected
                .warnings
                .iter()
                .all(|warning| warning.code == WarningCode::UnmodeledCondition)
        );
        assert!(
            collected
                .warnings
                .iter()
                .any(|warning| warning.element == Some(ElementRef::Status(rage_id)))
        );
    }

    #[test]
    fn labels_fall_back_from_note_to_source_name() {
        let mut entity = hero();
        entity.body.inventory.push(entry(
            InventoryEntryId::new(),
            inline(
                "Lucky Blade",
                vec![modifier(None, None), modifier(None, Some("Charm"))],
            ),
            1,
            ItemState::Carried,
            false,
        ));
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        let labels: Vec<&str> = collected
            .pendings
            .iter()
            .map(|pending| pending.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Lucky Blade", "Charm"]);
    }

    #[test]
    fn unresolved_references_warn_once_per_entry() {
        let mut entity = hero();
        let missing = InventoryEntryId::new();
        entity.body.inventory.push(entry(
            missing,
            InventoryItem::Ref(
                content_ref("fixture:item/ring-of-protection", "Ring of Protection")
                    .expect("a literal reference"),
            ),
            1,
            ItemState::Equipped,
            true,
        ));
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        assert!(collected.items[0].item.is_none());
        assert_eq!(collected.warnings.len(), 1);
        assert_eq!(collected.warnings[0].code, WarningCode::UnresolvedReference);
        assert_eq!(
            collected.warnings[0].element,
            Some(ElementRef::Item(missing))
        );
    }

    #[test]
    fn zero_quantity_warns_only_when_the_entry_could_contribute() {
        let mut entity = hero();
        let empty = InventoryEntryId::new();
        entity.body.inventory.push(entry(
            empty,
            inline("Empty Vial", Vec::new()),
            0,
            ItemState::Carried,
            false,
        ));
        let ghost = InventoryEntryId::new();
        entity.body.inventory.push(entry(
            ghost,
            inline("Phantom Ring", vec![modifier(None, None)]),
            0,
            ItemState::Equipped,
            false,
        ));
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        assert!(collected.pendings.is_empty());
        assert!(collected.items.iter().all(|source| !source.usable));
        assert_eq!(collected.warnings.len(), 1);
        assert_eq!(collected.warnings[0].code, WarningCode::ZeroQuantity);
        assert_eq!(collected.warnings[0].element, Some(ElementRef::Item(ghost)));
    }

    #[test]
    fn over_attunement_warns_once_element_less() {
        let mut entity = hero();
        for index in 0..4 {
            entity.body.inventory.push(entry(
                InventoryEntryId::new(),
                inline(&format!("Charm {index}"), Vec::new()),
                1,
                ItemState::Carried,
                true,
            ));
        }
        let content = BTreeMap::new();

        let ctx = context(&content);
        let collected = collect(&entity, &ctx);

        let over_attunement: Vec<_> = collected
            .warnings
            .iter()
            .filter(|warning| warning.code == WarningCode::OverAttunement)
            .collect();
        assert_eq!(over_attunement.len(), 1);
        assert_eq!(over_attunement[0].element, None);
    }
}
