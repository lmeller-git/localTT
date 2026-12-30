//! Conversions between the engine's `sheet` types and their DTOs.

use localtt_engine::{
    import::{Carried, ImportedSheet, Unread},
    rules::{
        Contribution,
        ContributionOp,
        ContributionSource,
        Count,
        DerivedAttack,
        DerivedDefence,
        DerivedResource,
        DerivedSheet,
        DerivedValue,
        Finding,
        PactSlots,
        RollHint,
        SheetCheck,
        SlotMaxima,
        WeaponAttackKind,
        WeaponProficiency,
    },
    services::SheetView,
    transfer::LeftOut,
};

use crate::{
    AmmunitionDto,
    CarriedDto,
    ContributionDto,
    ContributionOpDto,
    ContributionSourceDto,
    CountDto,
    DerivedAttackDto,
    DerivedDefenceDto,
    DerivedResourceDto,
    DerivedSheetDto,
    DerivedValueDto,
    FindingDto,
    ImportedSheetDto,
    LeftOutDto,
    PactSlotsDto,
    RollHintDto,
    SheetCheckDto,
    SheetViewDto,
    SlotMaximaDto,
    UnreadDto,
    WarningDto,
    WeaponAttackKindDto,
    WeaponProficiencyDto,
};

impl From<SheetView> for SheetViewDto {
    #[inline]
    fn from(view: SheetView) -> Self {
        Self {
            entity: view.entity,
            rev: view.rev,
            sheet: view.sheet.into(),
        }
    }
}

impl From<DerivedSheet> for DerivedSheetDto {
    #[inline]
    fn from(sheet: DerivedSheet) -> Self {
        Self {
            values: sheet
                .values
                .into_iter()
                .map(|(key, value)| (key, value.into()))
                .collect(),
            resources: sheet
                .resources
                .into_iter()
                .map(|(id, resource)| (id, resource.into()))
                .collect(),
            slots: sheet.slots.into(),
            hit_dice: sheet.hit_dice,
            warnings: sheet.warnings.into_iter().map(WarningDto::from).collect(),
            attacks: sheet.attacks.into_iter().map(Into::into).collect(),
            defences: sheet.defences.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<DerivedValue> for DerivedValueDto {
    #[inline]
    fn from(value: DerivedValue) -> Self {
        Self {
            computed: value.computed,
            override_value: value.override_value,
            effective: value.effective,
            breakdown: value.breakdown.into_iter().map(Into::into).collect(),
            hint: value.hint.map(RollHintDto::from),
        }
    }
}

impl From<Contribution> for ContributionDto {
    #[inline]
    fn from(contribution: Contribution) -> Self {
        Self {
            source: contribution.source.into(),
            label: contribution.label,
            op: contribution.op.into(),
            value: contribution.value,
        }
    }
}

impl From<ContributionSource> for ContributionSourceDto {
    #[inline]
    fn from(source: ContributionSource) -> Self {
        match source {
            ContributionSource::Base => Self::Base,
            ContributionSource::Item(id) => Self::Item { id },
            ContributionSource::Feature(id) => Self::Feature { id },
            ContributionSource::Status(id) => Self::Status { id },
        }
    }
}

impl From<ContributionOp> for ContributionOpDto {
    #[inline]
    fn from(op: ContributionOp) -> Self {
        match op {
            ContributionOp::Set => Self::Set,
            ContributionOp::Add => Self::Add,
            ContributionOp::Min => Self::Min,
            ContributionOp::Max => Self::Max,
            ContributionOp::Advantage => Self::Advantage,
            ContributionOp::Disadvantage => Self::Disadvantage,
        }
    }
}

impl From<DerivedResource> for DerivedResourceDto {
    #[inline]
    fn from(resource: DerivedResource) -> Self {
        Self {
            max: resource.max,
            breakdown: resource.breakdown.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<SlotMaxima> for SlotMaximaDto {
    #[inline]
    fn from(slots: SlotMaxima) -> Self {
        Self {
            spell: slots.spell,
            pact: slots.pact.map(PactSlotsDto::from),
        }
    }
}

impl From<PactSlots> for PactSlotsDto {
    #[inline]
    fn from(slots: PactSlots) -> Self {
        Self {
            level: slots.level,
            count: slots.count,
        }
    }
}

impl From<RollHintDto> for RollHint {
    #[inline]
    fn from(hint: RollHintDto) -> Self {
        match hint {
            RollHintDto::Normal => Self::Normal,
            RollHintDto::Advantage => Self::Advantage,
            RollHintDto::Disadvantage => Self::Disadvantage,
        }
    }
}

impl From<RollHint> for RollHintDto {
    #[inline]
    fn from(hint: RollHint) -> Self {
        match hint {
            RollHint::Normal => Self::Normal,
            RollHint::Advantage => Self::Advantage,
            RollHint::Disadvantage => Self::Disadvantage,
        }
    }
}

impl From<WeaponAttackKind> for WeaponAttackKindDto {
    #[inline]
    fn from(kind: WeaponAttackKind) -> Self {
        match kind {
            WeaponAttackKind::Melee => Self::Melee,
            WeaponAttackKind::Ranged => Self::Ranged,
        }
    }
}

impl From<WeaponProficiency> for WeaponProficiencyDto {
    #[inline]
    fn from(proficiency: WeaponProficiency) -> Self {
        match proficiency {
            WeaponProficiency::Proficient => Self::Proficient,
            WeaponProficiency::Assumed => Self::Assumed,
            WeaponProficiency::Missing => Self::Missing,
        }
    }
}

impl From<DerivedDefence> for DerivedDefenceDto {
    #[inline]
    fn from(defence: DerivedDefence) -> Self {
        Self {
            kind: defence.kind,
            text: defence.text,
            label: defence.label,
        }
    }
}

impl From<DerivedAttack> for DerivedAttackDto {
    #[inline]
    fn from(attack: DerivedAttack) -> Self {
        Self {
            entry: attack.entry,
            name: attack.name,
            kind: attack.kind.into(),
            ability: attack.ability,
            attack_bonus: attack.attack_bonus,
            damage: attack.damage,
            damage_bonus: attack.damage_bonus,
            versatile_damage: attack.versatile_damage,
            damage_type: attack.damage_type,
            range_ft: attack.range_ft,
            proficiency: attack.proficiency.into(),
            shield_in_the_way: attack.shield_in_the_way,
            ammunition: attack.ammunition.map(|found| AmmunitionDto {
                entry: found.entry,
                name: found.name,
                left: found.left,
            }),
            qualities: attack.qualities,
            hint: attack.hint.into(),
            breakdown: attack.breakdown.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<SheetCheck> for SheetCheckDto {
    #[inline]
    fn from(check: SheetCheck) -> Self {
        Self {
            findings: check.findings.into_iter().map(Into::into).collect(),
            unknown_classes: check.unknown_classes,
        }
    }
}

impl From<Finding> for FindingDto {
    #[inline]
    fn from(finding: Finding) -> Self {
        match finding {
            Finding::Value {
                stat,
                written,
                calculated,
            } => Self::Value {
                stat,
                written,
                calculated,
            },
            Finding::Tracker {
                kind,
                written,
                calculated,
            } => Self::Tracker {
                kind,
                written,
                calculated,
            },
            Finding::HitPoints {
                written,
                lowest,
                highest,
            } => Self::HitPoints {
                written,
                lowest,
                highest,
            },
            Finding::Attack {
                id,
                name,
                written,
                calculated,
            } => Self::Attack {
                id,
                name,
                written,
                calculated,
            },
            Finding::MissingSaves(saves) => Self::MissingSaves { saves },
            Finding::ExtraSaves(saves) => Self::ExtraSaves { saves },
            Finding::Skills(count) => Self::Skills {
                count: count.into(),
            },
            Finding::ClassSkills {
                class,
                written,
                given,
                from,
            } => Self::ClassSkills {
                class,
                written,
                given,
                from,
            },
            Finding::Expertise(count) => Self::Expertise {
                count: count.into(),
            },
            Finding::Subclass { class, choice } => Self::Subclass { class, choice },
            Finding::Choice {
                feature,
                written,
                given,
            } => Self::Choice {
                feature,
                written,
                given,
            },
            Finding::Cantrips(count) => Self::Cantrips {
                count: count.into(),
            },
            Finding::Spells(count) => Self::Spells {
                count: count.into(),
            },
            Finding::SpellLevel {
                name,
                level,
                highest,
            } => Self::SpellLevel {
                name,
                level,
                highest,
            },
            Finding::OtherSpells { spells, classes } => Self::OtherSpells { spells, classes },
        }
    }
}

impl From<Count> for CountDto {
    #[inline]
    fn from(count: Count) -> Self {
        Self {
            written: count.written,
            lowest: count.lowest,
            highest: count.highest,
        }
    }
}

impl From<ImportedSheet> for ImportedSheetDto {
    #[inline]
    fn from(imported: ImportedSheet) -> Self {
        Self {
            sheet: Box::new(imported.sheet),
            unread: imported.unread.into_iter().map(Into::into).collect(),
            check: imported.check.into(),
            carried: imported.carried.map(Into::into),
            update: None,
        }
    }
}

impl From<Carried> for CarriedDto {
    #[inline]
    fn from(carried: Carried) -> Self {
        Self {
            newer: carried.newer,
        }
    }
}

impl From<LeftOut> for LeftOutDto {
    #[inline]
    fn from(left_out: LeftOut) -> Self {
        Self {
            files: left_out.files,
            companions: left_out.companions,
            effects: left_out.effects,
        }
    }
}

impl From<Unread> for UnreadDto {
    #[inline]
    fn from(unread: Unread) -> Self {
        Self {
            label: unread.label,
            text: unread.text,
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Ability, AttackEntryId, KnownStat, ResourceKind, Skill, StatKey};
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_check_reaches_the_client_with_every_number() {
        let count = Count {
            written: 9,
            lowest: 3,
            highest: 7,
        };
        let sent = json!({"written": 9, "lowest": 3, "highest": 7});
        let attack = AttackEntryId::new();
        let cases: Vec<(Finding, Value)> = vec![
            (
                Finding::Value {
                    stat: StatKey::Known(KnownStat::Initiative),
                    written: 3,
                    calculated: 2,
                },
                json!({"type": "value", "stat": "initiative", "written": 3, "calculated": 2}),
            ),
            (
                Finding::Tracker {
                    kind: ResourceKind::PactSlot,
                    written: 1,
                    calculated: 2,
                },
                json!({
                    "type": "tracker",
                    "kind": {"type": "pact_slot"},
                    "written": 1,
                    "calculated": 2,
                }),
            ),
            (
                Finding::HitPoints {
                    written: 99,
                    lowest: 12,
                    highest: 30,
                },
                json!({"type": "hit_points", "written": 99, "lowest": 12, "highest": 30}),
            ),
            (
                Finding::Attack {
                    id: attack,
                    name: "Longbow".to_owned(),
                    written: 4,
                    calculated: 7,
                },
                json!({
                    "type": "attack",
                    "id": attack,
                    "name": "Longbow",
                    "written": 4,
                    "calculated": 7,
                }),
            ),
            (
                Finding::MissingSaves(vec![Ability::Strength]),
                json!({"type": "missing_saves", "saves": ["str"]}),
            ),
            (
                Finding::ExtraSaves(vec![Ability::Wisdom]),
                json!({"type": "extra_saves", "saves": ["wis"]}),
            ),
            (
                Finding::Skills(count),
                json!({"type": "skills", "count": &sent}),
            ),
            (
                Finding::Cantrips(count),
                json!({"type": "cantrips", "count": &sent}),
            ),
            (
                Finding::Spells(count),
                json!({"type": "spells", "count": &sent}),
            ),
            (
                Finding::SpellLevel {
                    name: "Web".to_owned(),
                    level: 2,
                    highest: 1,
                },
                json!({"type": "spell_level", "name": "Web", "level": 2, "highest": 1}),
            ),
            (
                Finding::ClassSkills {
                    class: "Rogue".to_owned(),
                    written: 1,
                    given: 4,
                    from: vec![Skill::Stealth],
                },
                json!({
                    "type": "class_skills",
                    "class": "Rogue",
                    "written": 1,
                    "given": 4,
                    "from": ["stealth"],
                }),
            ),
            (
                Finding::Expertise(count),
                json!({"type": "expertise", "count": &sent}),
            ),
            (
                Finding::Subclass {
                    class: "Paladin".to_owned(),
                    choice: "Sacred Oath".to_owned(),
                },
                json!({"type": "subclass", "class": "Paladin", "choice": "Sacred Oath"}),
            ),
            (
                Finding::Choice {
                    feature: "Metamagic".to_owned(),
                    written: 1,
                    given: 2,
                },
                json!({"type": "choice", "feature": "Metamagic", "written": 1, "given": 2}),
            ),
            (
                Finding::OtherSpells {
                    spells: vec!["Fireball".to_owned()],
                    classes: vec!["Paladin".to_owned()],
                },
                json!({"type": "other_spells", "spells": ["Fireball"], "classes": ["Paladin"]}),
            ),
        ];
        let (findings, expected): (Vec<_>, Vec<_>) = cases.into_iter().unzip();

        let dto = SheetCheckDto::from(SheetCheck {
            findings,
            unknown_classes: vec!["Gunslinger".to_owned()],
        });

        let sent = serde_json::to_value(&dto).expect("a check serializes");
        assert_eq!(
            sent,
            json!({"findings": expected, "unknown_classes": ["Gunslinger"]})
        );
        let read: SheetCheckDto = serde_json::from_value(sent).expect("a check deserializes");
        assert_eq!(read, dto);
    }
}
