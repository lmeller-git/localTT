//! Conversions of the choices for a new character and their plan.

use localtt_engine::{
    content::{EquipmentOption, RaceCantrip, Supply, TrainingKind, TraitOptions},
    creation::{
        BackgroundOffer,
        CharacterDraft,
        CreationPlan,
        EquipmentOffer,
        EquipmentPick,
        KnownRace,
        NewCharacter,
        Origin,
        Person,
        RaceOffer,
        StartingEquipment,
        TrainingOffer,
        TrainingPick,
        Undecided,
    },
};

use crate::{
    BackgroundOfferDto,
    CharacterDraftDto,
    CreationPlanDto,
    EquipmentOfferDto,
    EquipmentOptionDto,
    EquipmentPickDto,
    KnownRaceDto,
    NewCharacterDto,
    OriginDto,
    PersonDto,
    RaceCantripDto,
    RaceOfferDto,
    StartingEquipmentDto,
    SupplyDto,
    TrainingKindDto,
    TrainingOfferDto,
    TrainingPickDto,
    TraitOptionsDto,
    UndecidedDto,
    convert::all,
};

impl From<NewCharacterDto> for NewCharacter {
    #[inline]
    fn from(dto: NewCharacterDto) -> Self {
        Self {
            name: dto.name,
            scores: dto.scores,
            race: dto.race,
            race_abilities: dto.race_abilities,
            race_options: all(dto.race_options),
            race_cantrips: all(dto.race_cantrips),
            feat: dto.feat,
            class: dto.class.map(Into::into),
            background: dto.background,
            background_feature: dto.background_feature,
            skills: dto.skills,
            tools: all(dto.tools),
            languages: all(dto.languages),
            equipment: dto.equipment.into(),
            person: dto.person.into(),
        }
    }
}

impl From<OriginDto> for Origin {
    #[inline]
    fn from(dto: OriginDto) -> Self {
        match dto {
            OriginDto::Race => Self::Race,
            OriginDto::Class => Self::Class,
            OriginDto::Background => Self::Background,
        }
    }
}

impl From<Origin> for OriginDto {
    #[inline]
    fn from(origin: Origin) -> Self {
        match origin {
            Origin::Race => Self::Race,
            Origin::Class => Self::Class,
            Origin::Background => Self::Background,
        }
    }
}

impl From<TrainingPickDto> for TrainingPick {
    #[inline]
    fn from(dto: TrainingPickDto) -> Self {
        Self {
            origin: dto.origin.into(),
            name: dto.name,
        }
    }
}

impl From<StartingEquipmentDto> for StartingEquipment {
    #[inline]
    fn from(dto: StartingEquipmentDto) -> Self {
        match dto {
            StartingEquipmentDto::Items { picks } => Self::Items(all(picks)),
            StartingEquipmentDto::Coins { coins } => Self::Coins(coins),
        }
    }
}

impl From<EquipmentPickDto> for EquipmentPick {
    #[inline]
    fn from(dto: EquipmentPickDto) -> Self {
        Self {
            origin: dto.origin.into(),
            line: dto.line,
            option: dto.option,
            items: dto.items,
        }
    }
}

impl From<PersonDto> for Person {
    #[inline]
    fn from(dto: PersonDto) -> Self {
        Self {
            alignment: dto.alignment,
            personality: dto.personality,
            ideals: dto.ideals,
            bonds: dto.bonds,
            flaws: dto.flaws,
        }
    }
}

impl From<CharacterDraft> for CharacterDraftDto {
    #[inline]
    fn from(draft: CharacterDraft) -> Self {
        Self {
            sheet: Box::new(draft.sheet),
            derived: draft.derived.into(),
            plan: draft.plan.into(),
        }
    }
}

impl From<CreationPlan> for CreationPlanDto {
    #[inline]
    fn from(plan: CreationPlan) -> Self {
        Self {
            races: all(plan.races),
            classes: all(plan.classes),
            backgrounds: all(plan.backgrounds),
            race: plan.race.into(),
            class: plan.class.map(Into::into),
            background: plan.background.into(),
            score_order: plan.score_order,
            fixed_skills: plan.fixed_skills,
            skills: plan.skills.map(Into::into),
            training: all(plan.training),
            equipment: all(plan.equipment),
            groups: plan
                .groups
                .into_iter()
                .map(|(group, items)| (group, all(items)))
                .collect(),
            missing: all(plan.missing),
        }
    }
}

impl From<KnownRace> for KnownRaceDto {
    #[inline]
    fn from(race: KnownRace) -> Self {
        Self {
            entry: race.entry.into(),
            of: race.of,
        }
    }
}

impl From<RaceOffer> for RaceOfferDto {
    #[inline]
    fn from(offer: RaceOffer) -> Self {
        Self {
            entries: all(offer.entries),
            abilities: offer.abilities,
            free_abilities: offer.free_abilities,
            traits: offer.traits,
            options: all(offer.options),
            cantrips: all(offer.cantrips),
            feats: all(offer.feats),
        }
    }
}

impl From<TraitOptions> for TraitOptionsDto {
    #[inline]
    fn from(options: TraitOptions) -> Self {
        Self {
            name: options.name,
            from: options.from,
        }
    }
}

impl From<RaceCantrip> for RaceCantripDto {
    #[inline]
    fn from(cantrip: RaceCantrip) -> Self {
        Self {
            name: cantrip.name,
            class: cantrip.class,
            ability: cantrip.ability,
        }
    }
}

impl From<BackgroundOffer> for BackgroundOfferDto {
    #[inline]
    fn from(offer: BackgroundOffer) -> Self {
        Self {
            entry: offer.entry.map(Into::into),
            feature: offer.feature,
            coins: offer.coins,
            personality: offer.characteristics.personality,
            ideals: offer.characteristics.ideals,
            bonds: offer.characteristics.bonds,
            flaws: offer.characteristics.flaws,
        }
    }
}

impl From<TrainingOffer> for TrainingOfferDto {
    #[inline]
    fn from(offer: TrainingOffer) -> Self {
        Self {
            origin: offer.origin.into(),
            kind: offer.kind.into(),
            choose: offer.choose,
            tools: offer.tools,
            languages: offer.languages,
        }
    }
}

impl From<TrainingKind> for TrainingKindDto {
    #[inline]
    fn from(kind: TrainingKind) -> Self {
        match kind {
            TrainingKind::Tool => Self::Tool,
            TrainingKind::Language => Self::Language,
            TrainingKind::ToolOrLanguage => Self::ToolOrLanguage,
        }
    }
}

impl From<EquipmentOffer> for EquipmentOfferDto {
    #[inline]
    fn from(offer: EquipmentOffer) -> Self {
        Self {
            origin: offer.origin.into(),
            line: offer.line,
            options: all(offer.options),
            chosen: offer.chosen,
        }
    }
}

impl From<EquipmentOption> for EquipmentOptionDto {
    #[inline]
    fn from(option: EquipmentOption) -> Self {
        Self {
            items: all(option.items),
            if_proficient: option.if_proficient,
        }
    }
}

impl From<Supply> for SupplyDto {
    #[inline]
    fn from(supply: Supply) -> Self {
        Self {
            name: supply.name,
            count: supply.count,
            any: supply.any,
        }
    }
}

impl From<Undecided> for UndecidedDto {
    #[inline]
    fn from(missing: Undecided) -> Self {
        match missing {
            Undecided::Name => Self::Name,
            Undecided::Race => Self::Race,
            Undecided::Subrace(race) => Self::Subrace { race },
            Undecided::Abilities(count) => Self::Abilities { count },
            Undecided::TraitOption(name) => Self::TraitOption { name },
            Undecided::RaceCantrips(count) => Self::RaceCantrips { count },
            Undecided::Feat => Self::Feat,
            Undecided::Class => Self::Class,
            Undecided::Background => Self::Background,
            Undecided::BackgroundFeature => Self::BackgroundFeature,
            Undecided::Skills(count) => Self::Skills { count },
            Undecided::Training {
                origin,
                kind,
                count,
            } => Self::Training {
                origin: origin.into(),
                kind: kind.into(),
                count,
            },
            Undecided::Equipment { origin, line } => Self::Equipment {
                origin: origin.into(),
                line,
            },
            Undecided::Item { group, count } => Self::Item { group, count },
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{Abilities, Ability, Coins, PlayerId, RefOrText, Skill};
    use localtt_engine::{commands::NewSpell, content::EmptyReference, creation::create};
    use serde_json::json;

    use super::*;

    #[test]
    fn every_choice_reaches_the_engine() {
        let sent = json!({
            "name": "Ada",
            "scores": { "str": 15, "dex": 14, "con": 13, "int": 12, "wis": 10, "cha": 8 },
            "race": "Half-Elf",
            "race_abilities": ["str"],
            "race_options": [{ "feature": "Court", "name": "Winter" }],
            "race_cantrips": [{ "name": "Light", "level": 0, "prepared": true }],
            "feat": "Tough",
            "class": { "class": { "type": "class", "class": "Fighter" } },
            "background": "Lighthouse Keeper",
            "background_feature": "Nobody Drowns",
            "skills": ["nature"],
            "tools": [{ "origin": "background", "name": "drum" }],
            "languages": [{ "origin": "race", "name": "Elvish" }],
            "equipment": {
                "type": "items",
                "picks": [{ "origin": "class", "line": 1, "option": 1, "items": [null, "Axe"] }],
            },
            "person": { "alignment": "Neutral", "flaws": "Late." },
        });
        let dto: NewCharacterDto = serde_json::from_value(sent.clone()).expect("it is read");
        assert_eq!(serde_json::to_value(&dto).expect("and written"), sent);
        let choices = NewCharacter::from(dto);

        assert_eq!(choices.scores.strength, 15);
        assert_eq!(choices.race_abilities, [Ability::Strength].into());
        assert_eq!(choices.race_options[0].name, "Winter");
        let cantrip = NewSpell {
            name: "Light".to_owned(),
            reference: None,
            level: Some(0),
            prepared: true,
        };
        assert_eq!(choices.race_cantrips, [cantrip]);
        assert_eq!(choices.skills, [Skill::Nature].into());
        assert_eq!(choices.tools[0].origin, Origin::Background);
        assert_eq!(choices.languages[0].origin, Origin::Race);
        assert_eq!(
            choices.equipment,
            StartingEquipment::Items(vec![EquipmentPick {
                origin: Origin::Class,
                line: 1,
                option: 1,
                items: vec![None, Some(RefOrText::Text("Axe".to_owned()))],
            }])
        );
        assert_eq!(choices.person.flaws, "Late.");
        assert!(choices.class.is_some() && choices.feat.is_some());
    }

    #[test]
    fn a_form_with_scores_alone_is_enough() {
        let sent = json!({
            "scores": { "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10 },
            "equipment": { "type": "coins", "coins": { "cp": 0, "sp": 0, "ep": 0, "gp": 5, "pp": 0 } },
        });
        let dto: NewCharacterDto = serde_json::from_value(sent).expect("it is read");
        let choices = NewCharacter::from(dto);

        let coins = Coins {
            gp: 5,
            ..Coins::default()
        };
        let expected = NewCharacter {
            scores: Abilities::all(10),
            equipment: StartingEquipment::Coins(coins),
            ..NewCharacter::default()
        };
        assert_eq!(choices, expected);
    }

    #[test]
    fn the_plan_says_what_is_open() {
        let draft = create(
            &NewCharacter::default(),
            PlayerId::new(),
            false,
            &EmptyReference,
        )
        .expect("the draft is made");
        let sent = serde_json::to_value(CharacterDraftDto::from(draft)).expect("it is written");

        assert_eq!(
            sent["plan"]["missing"],
            json!([
                { "type": "name" },
                { "type": "race" },
                { "type": "background" },
                { "type": "class" },
            ])
        );
        assert_eq!(sent["sheet"]["name"], "Unnamed");
        let bonus = &sent["derived"]["values"]["proficiency_bonus"]["effective"];
        assert!(!bonus.is_null(), "{sent}");
    }

    #[test]
    fn every_open_choice_has_a_name() {
        let training = |kind| Undecided::Training {
            origin: Origin::Race,
            kind,
            count: 2,
        };
        let open = [
            (Undecided::Subrace("Elf".to_owned()), "subrace"),
            (Undecided::Abilities(1), "abilities"),
            (Undecided::TraitOption("Court".to_owned()), "trait_option"),
            (Undecided::RaceCantrips(1), "race_cantrips"),
            (Undecided::Feat, "feat"),
            (Undecided::BackgroundFeature, "background_feature"),
            (Undecided::Skills(1), "skills"),
            (training(TrainingKind::Tool), "training"),
            (training(TrainingKind::Language), "training"),
            (training(TrainingKind::ToolOrLanguage), "training"),
            (
                Undecided::Equipment {
                    origin: Origin::Class,
                    line: 0,
                },
                "equipment",
            ),
            (
                Undecided::Item {
                    group: "holy symbol".to_owned(),
                    count: 1,
                },
                "item",
            ),
        ];
        for (missing, name) in open {
            let dto = UndecidedDto::from(missing);
            let sent = serde_json::to_value(&dto).expect("it is written");
            assert_eq!(sent["type"], name);
            let read: UndecidedDto = serde_json::from_value(sent).expect("it is read");
            assert_eq!(read, dto);
        }
    }

    #[test]
    fn what_a_race_and_equipment_offer_is_sent_whole() {
        let offer = RaceOfferDto::from(RaceOffer {
            abilities: [(Ability::Charisma, 2)].into(),
            free_abilities: 2,
            traits: vec!["Court".to_owned()],
            options: vec![TraitOptions {
                name: "Court".to_owned(),
                from: vec!["Summer".to_owned()],
            }],
            cantrips: vec![RaceCantrip {
                name: None,
                class: Some("Wizard".to_owned()),
                ability: Ability::Charisma,
            }],
            ..RaceOffer::default()
        });
        assert_eq!(offer.options[0].from, ["Summer"]);
        assert_eq!(offer.cantrips[0].class.as_deref(), Some("Wizard"));
        assert_eq!((offer.free_abilities, offer.abilities.len()), (2, 1));

        let line = EquipmentOfferDto::from(EquipmentOffer {
            origin: Origin::Class,
            line: 1,
            options: vec![EquipmentOption {
                items: vec![Supply {
                    name: "martial weapon".to_owned(),
                    count: 2,
                    any: true,
                }],
                if_proficient: true,
            }],
            chosen: Some(0),
        });
        assert_eq!(
            serde_json::to_value(line).expect("it is written"),
            json!({
                "origin": "class",
                "line": 1,
                "options": [{
                    "items": [{ "name": "martial weapon", "count": 2, "any": true }],
                    "if_proficient": true,
                }],
                "chosen": 0,
            })
        );
    }
}
