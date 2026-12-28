//! Conversions of the level-up choices and their plan.

use localtt_engine::{
    level_up::{
        HitPointGain,
        KeptNumber,
        Learns,
        LevelIn,
        LevelUp,
        LevelUpPlan,
        Missing,
        NumberChange,
        Offers,
        OptionPick,
        Requirement,
        SpellOffer,
        SpellPool,
        SubclassOffer,
        TrackerChange,
    },
    rules::OptionPool,
};

use crate::{
    HitPointGainDto,
    KeptNumberDto,
    LearnsDto,
    LevelInDto,
    LevelUpDto,
    LevelUpPlanDto,
    MissingDto,
    NumberChangeDto,
    OffersDto,
    OptionPickDto,
    OptionPoolDto,
    RequirementDto,
    SpellOfferDto,
    SpellPoolDto,
    SubclassOfferDto,
    TrackerChangeDto,
};

fn all<T, D: From<T>>(items: Vec<T>) -> Vec<D> {
    items.into_iter().map(D::from).collect()
}

impl From<LevelUpDto> for LevelUp {
    #[inline]
    fn from(dto: LevelUpDto) -> Self {
        Self {
            class: dto.class.into(),
            hit_die_roll: dto.hit_die_roll,
            subclass: dto.subclass,
            abilities: dto.abilities,
            feat: dto.feat,
            skills: dto.skills,
            expertise: dto.expertise,
            options: all(dto.options),
            spells: all(dto.spells),
            forget: dto.forget,
            release: dto.release,
        }
    }
}

impl From<LevelInDto> for LevelIn {
    #[inline]
    fn from(dto: LevelInDto) -> Self {
        match dto {
            LevelInDto::Line { id } => Self::Line(id),
            LevelInDto::Class { class, hit_die } => Self::Class { class, hit_die },
        }
    }
}

impl From<LevelUpPlan> for LevelUpPlanDto {
    #[inline]
    fn from(plan: LevelUpPlan) -> Self {
        Self {
            class: plan.class,
            class_level: plan.class_level,
            total_level: plan.total_level,
            hit_points: plan.hit_points.into(),
            numbers: all(plan.numbers),
            kept: all(plan.kept),
            trackers: all(plan.trackers),
            pact_level: plan.pact_level,
            features: plan.features,
            improvements: plan.improvements,
            proficiencies: plan.proficiencies,
            requirements: all(plan.requirements),
            offers: plan.offers.into(),
            spells: plan.spells.map(Into::into),
            missing: all(plan.missing),
        }
    }
}

impl From<HitPointGain> for HitPointGainDto {
    #[inline]
    fn from(gain: HitPointGain) -> Self {
        Self {
            die: gain.die,
            first: gain.first,
            constitution: gain.constitution,
            earlier_levels: gain.earlier_levels,
            average: gain.average,
            rolled: gain.rolled,
            gained: gain.gained,
            maximum: gain.maximum,
        }
    }
}

impl From<NumberChange> for NumberChangeDto {
    #[inline]
    fn from(change: NumberChange) -> Self {
        Self {
            stat: change.stat,
            before: change.before,
            after: change.after,
        }
    }
}

impl From<KeptNumber> for KeptNumberDto {
    #[inline]
    fn from(kept: KeptNumber) -> Self {
        Self {
            stat: kept.stat,
            written: kept.written,
            calculated: kept.calculated,
        }
    }
}

impl From<TrackerChange> for TrackerChangeDto {
    #[inline]
    fn from(change: TrackerChange) -> Self {
        Self {
            kind: change.kind,
            before: change.before,
            after: change.after,
        }
    }
}

impl From<Requirement> for RequirementDto {
    #[inline]
    fn from(needed: Requirement) -> Self {
        Self {
            met: needed.met(),
            class: needed.class,
            any_of: needed.any_of,
            minimum: needed.minimum,
            score: needed.score,
        }
    }
}

impl From<Offers> for OffersDto {
    #[inline]
    fn from(offers: Offers) -> Self {
        Self {
            subclass: offers.subclass.map(Into::into),
            ability_points: offers.ability_points,
            feats: all(offers.feats),
            skills: offers.skills.map(Into::into),
            expertise: offers.expertise,
            options: all(offers.options),
        }
    }
}

impl From<OptionPickDto> for OptionPick {
    #[inline]
    fn from(dto: OptionPickDto) -> Self {
        Self {
            feature: dto.feature,
            name: dto.name,
        }
    }
}

impl From<OptionPool> for OptionPoolDto {
    #[inline]
    fn from(pool: OptionPool) -> Self {
        Self {
            feature: pool.feature,
            source: pool.source,
            total: pool.total,
            chosen: pool.chosen,
            open: all(pool.open),
        }
    }
}

impl From<SubclassOffer> for SubclassOfferDto {
    #[inline]
    fn from(offer: SubclassOffer) -> Self {
        Self {
            name: offer.name,
            known: all(offer.known),
        }
    }
}

impl From<SpellOffer> for SpellOfferDto {
    #[inline]
    fn from(offer: SpellOffer) -> Self {
        Self {
            ability: offer.ability,
            class: offer.class,
            also: offer.also,
            highest_level: offer.highest_level,
            cantrips: offer.cantrips.into(),
            spells: offer.spells.into(),
            learns: match offer.learns {
                Learns::Known => LearnsDto::Known,
                Learns::Spellbook => LearnsDto::Spellbook,
                Learns::Prepared => LearnsDto::Prepared,
            },
            prepared: offer.prepared,
            any_class: offer.any_class,
            always: offer.always,
            trade: offer.trade,
        }
    }
}

impl From<SpellPool> for SpellPoolDto {
    #[inline]
    fn from(pool: SpellPool) -> Self {
        Self {
            have: pool.have,
            total: pool.total,
        }
    }
}

impl From<Missing> for MissingDto {
    #[inline]
    fn from(missing: Missing) -> Self {
        match missing {
            Missing::HitPoints => Self::HitPoints,
            Missing::Subclass(name) => Self::Subclass { name },
            Missing::SubclassFeature(name) => Self::SubclassFeature { name },
            Missing::AbilityPoints(count) => Self::AbilityPoints { count },
            Missing::Skills(count) => Self::Skills { count },
            Missing::Cantrips(count) => Self::Cantrips { count },
            Missing::Spells(count) => Self::Spells { count },
            Missing::Prepared(count) => Self::Prepared { count },
            Missing::Expertise(count) => Self::Expertise { count },
            Missing::Options { feature, count } => Self::Options { feature, count },
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        Ability,
        ClassLevelId,
        RefId,
        RefOrText,
        ResourceKind,
        Skill,
        SpellEntryId,
        StatKey,
    };
    use localtt_engine::{
        commands::{Command, NewSpell},
        content::{ChoiceOption, ContentKind, ContentSummary, SkillChoice},
    };

    use super::*;
    use crate::CommandDto;

    fn stat(name: &str) -> StatKey {
        StatKey::parse(name).expect("a literal stat")
    }

    #[test]
    fn every_choice_reaches_the_engine() {
        let line = ClassLevelId::new();
        let traded = SpellEntryId::new();
        let sent = serde_json::json!({
            "type": "level_up",
            "entity": localtt_core::types::EntityId::new(),
            "choices": {
                "class": { "type": "line", "id": line },
                "hit_die_roll": 7,
                "subclass": "Champion",
                "abilities": { "str": 1, "wis": 1 },
                "feat": "Grappler",
                "skills": ["nature"],
                "expertise": ["stealth"],
                "options": [{ "feature": "Fighting Style", "name": "Defense" }],
                "spells": [{ "name": "Light", "level": 0, "prepared": true }],
                "forget": traded,
                "release": ["proficiency_bonus"],
            },
        });

        let dto: CommandDto = serde_json::from_value(sent.clone()).expect("a level-up is read");
        assert_eq!(serde_json::to_value(&dto).expect("and written"), sent);
        let Ok(Command::LevelUp { choices, .. }) = Command::try_from(dto) else {
            panic!("a level-up stays one");
        };
        assert_eq!(
            *choices,
            LevelUp {
                class: LevelIn::Line(line),
                hit_die_roll: Some(7),
                subclass: Some(RefOrText::Text("Champion".to_owned())),
                abilities: [(Ability::Strength, 1), (Ability::Wisdom, 1)].into(),
                feat: Some(RefOrText::Text("Grappler".to_owned())),
                skills: [Skill::Nature].into(),
                expertise: [Skill::Stealth].into(),
                options: vec![OptionPick {
                    feature: "Fighting Style".to_owned(),
                    name: "Defense".to_owned(),
                }],
                spells: vec![NewSpell {
                    name: "Light".to_owned(),
                    reference: None,
                    level: Some(0),
                    prepared: true,
                }],
                forget: Some(traded),
                release: [stat("proficiency_bonus")].into(),
            }
        );
    }

    #[test]
    fn a_new_class_needs_only_its_name() {
        let sent = serde_json::json!({ "class": { "type": "class", "class": "Wizard" } });

        let dto: LevelUpDto = serde_json::from_value(sent.clone()).expect("a level-up is read");
        assert_eq!(serde_json::to_value(&dto).expect("and written"), sent);

        let class = RefOrText::Text("Wizard".to_owned());
        assert_eq!(
            LevelUp::from(dto).class,
            LevelIn::Class {
                class,
                hit_die: None
            }
        );
    }

    #[test]
    fn a_plan_survives_the_way_to_the_client() {
        let plan = LevelUpPlan {
            class: "Ranger".to_owned(),
            class_level: 1,
            total_level: 6,
            hit_points: HitPointGain {
                die: Some(10),
                first: false,
                constitution: 2,
                earlier_levels: 5,
                average: Some(6),
                rolled: Some(9),
                gained: 16,
                maximum: 60,
            },
            numbers: vec![NumberChange {
                stat: stat("proficiency_bonus"),
                before: 2,
                after: 3,
            }],
            kept: vec![KeptNumber {
                stat: stat("ac"),
                written: 18,
                calculated: 17,
            }],
            trackers: vec![TrackerChange {
                kind: ResourceKind::PactSlot,
                before: 1,
                after: 2,
            }],
            pact_level: Some(2),
            features: vec!["Favored Enemy".to_owned()],
            improvements: vec!["Extra Attack (2)".to_owned()],
            proficiencies: vec!["shields".to_owned()],
            requirements: vec![Requirement {
                class: "Ranger".to_owned(),
                any_of: vec![Ability::Dexterity],
                minimum: 13,
                score: 12,
            }],
            offers: Offers {
                subclass: Some(SubclassOffer {
                    name: "Ranger Archetype".to_owned(),
                    known: Vec::new(),
                }),
                ability_points: 2,
                feats: vec![ContentSummary {
                    id: RefId::parse("srd2014:feat/grappler").expect("a literal reference"),
                    kind: ContentKind::Feat,
                    name: "Grappler".to_owned(),
                }],
                expertise: 2,
                options: vec![OptionPool {
                    feature: "Fighting Style".to_owned(),
                    source: RefId::parse("srd2014:class/ranger").expect("a literal reference"),
                    total: 2,
                    chosen: vec!["Archery".to_owned()],
                    open: vec![ChoiceOption {
                        name: "Defense".to_owned(),
                        level: Some(2),
                        needs: Some("a shield".to_owned()),
                    }],
                }],
                skills: Some(SkillChoice {
                    choose: 1,
                    from: vec![Skill::Nature],
                }),
            },
            spells: Some(SpellOffer {
                ability: Ability::Wisdom,
                class: "Ranger".to_owned(),
                also: vec!["Command".to_owned()],
                highest_level: 1,
                cantrips: SpellPool { have: 1, total: 2 },
                spells: SpellPool { have: 2, total: 3 },
                learns: Learns::Known,
                prepared: Some(3),
                any_class: 1,
                always: vec!["Bless".to_owned()],
                trade: true,
            }),
            missing: vec![
                Missing::HitPoints,
                Missing::Subclass("Ranger Archetype".to_owned()),
                Missing::SubclassFeature("Archetype feature".to_owned()),
                Missing::AbilityPoints(2),
                Missing::Skills(1),
                Missing::Cantrips(1),
                Missing::Spells(2),
                Missing::Prepared(2),
                Missing::Expertise(1),
                Missing::Options {
                    feature: "Fighting Style".to_owned(),
                    count: 1,
                },
            ],
        };

        let dto = LevelUpPlanDto::from(plan);
        let sent = serde_json::to_value(&dto).expect("a plan is written");

        assert_eq!(sent["requirements"][0]["met"], false);
        assert_eq!(sent["hit_points"]["gained"], 16);
        assert_eq!(sent["offers"]["skills"]["choose"], 1);
        assert_eq!(sent["offers"]["options"][0]["open"][0]["name"], "Defense");
        assert_eq!(sent["spells"]["learns"], "known");
        assert_eq!(
            sent["missing"][3],
            serde_json::json!({ "type": "ability_points", "count": 2 })
        );
        let read: LevelUpPlanDto = serde_json::from_value(sent).expect("and read again");
        assert_eq!(read, dto);
    }
}
