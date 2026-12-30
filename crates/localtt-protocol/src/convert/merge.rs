//! Conversions of an update from a file and its plan.

use std::collections::BTreeSet;

use localtt_engine::merge::{CharacterUpdate, MergeChoices, MergePlan, Part};

use crate::{CharacterUpdateDto, MergeChoicesDto, MergePlanDto, PartDto};

impl From<CharacterUpdateDto> for CharacterUpdate {
    #[inline]
    fn from(dto: CharacterUpdateDto) -> Self {
        Self {
            character: *dto.character,
            shared: dto.shared.map(|shared| *shared),
            choices: dto.choices.into(),
        }
    }
}

impl From<MergeChoicesDto> for MergeChoices {
    #[inline]
    fn from(dto: MergeChoicesDto) -> Self {
        Self {
            everything: dto.everything,
            from_file: dto.from_file.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<MergePlan> for MergePlanDto {
    #[inline]
    fn from(plan: MergePlan) -> Self {
        let parts = |parts: BTreeSet<Part>| parts.into_iter().map(Into::into);
        Self {
            rev: plan.rev,
            ours: Box::new(plan.ours),
            file: Box::new(plan.file),
            taken: parts(plan.taken).collect(),
            questions: parts(plan.questions).collect(),
            level: parts(plan.level).collect(),
        }
    }
}

impl From<PartDto> for Part {
    #[inline]
    fn from(part: PartDto) -> Self {
        match part {
            PartDto::Level => Self::Level,
            PartDto::Name => Self::Name,
            PartDto::Race => Self::Race,
            PartDto::Background => Self::Background,
            PartDto::Alignment => Self::Alignment,
            PartDto::Experience => Self::Experience,
            PartDto::Classes => Self::Classes,
            PartDto::HitPointMaximum => Self::HitPointMaximum,
            PartDto::CreatureType => Self::CreatureType,
            PartDto::Size => Self::Size,
            PartDto::Senses => Self::Senses,
            PartDto::Defences => Self::Defences,
            PartDto::Speed => Self::Speed,
            PartDto::Saves => Self::Saves,
            PartDto::Skills => Self::Skills,
            PartDto::Proficiencies => Self::Proficiencies,
            PartDto::Coins => Self::Coins,
            PartDto::Notes => Self::Notes,
            PartDto::Biography => Self::Biography,
            PartDto::Ability(it) => Self::Ability(it),
            PartDto::Override(it) => Self::Override(it),
            PartDto::Resource(it) => Self::Resource(it),
            PartDto::SpellBlock(it) => Self::SpellBlock(it),
            PartDto::Spell(it) => Self::Spell(it),
            PartDto::Item(it) => Self::Item(it),
            PartDto::Attack(it) => Self::Attack(it),
            PartDto::Feature(it) => Self::Feature(it),
        }
    }
}

impl From<Part> for PartDto {
    #[inline]
    fn from(part: Part) -> Self {
        match part {
            Part::Level => Self::Level,
            Part::Name => Self::Name,
            Part::Race => Self::Race,
            Part::Background => Self::Background,
            Part::Alignment => Self::Alignment,
            Part::Experience => Self::Experience,
            Part::Classes => Self::Classes,
            Part::HitPointMaximum => Self::HitPointMaximum,
            Part::CreatureType => Self::CreatureType,
            Part::Size => Self::Size,
            Part::Senses => Self::Senses,
            Part::Defences => Self::Defences,
            Part::Speed => Self::Speed,
            Part::Saves => Self::Saves,
            Part::Skills => Self::Skills,
            Part::Proficiencies => Self::Proficiencies,
            Part::Coins => Self::Coins,
            Part::Notes => Self::Notes,
            Part::Biography => Self::Biography,
            Part::Ability(it) => Self::Ability(it),
            Part::Override(it) => Self::Override(it),
            Part::Resource(it) => Self::Resource(it),
            Part::SpellBlock(it) => Self::SpellBlock(it),
            Part::Spell(it) => Self::Spell(it),
            Part::Item(it) => Self::Item(it),
            Part::Attack(it) => Self::Attack(it),
            Part::Feature(it) => Self::Feature(it),
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        Ability,
        AttackEntryId,
        FeatureEntryId,
        InventoryEntryId,
        KnownStat,
        ResourceId,
        SpellEntryId,
        SpellcastingBlockId,
        StatKey,
    };
    use serde_json::json;

    use super::*;

    #[test]
    fn parts_keep_their_name_and_what_they_point_at() {
        let resource = ResourceId::new();
        let cases = [
            (PartDto::HitPointMaximum, json!("hit_point_maximum")),
            (PartDto::Ability(Ability::Wisdom), json!({"ability": "wis"})),
            (
                PartDto::Override(StatKey::Known(KnownStat::Ac)),
                json!({"override": "ac"}),
            ),
            (PartDto::Resource(resource), json!({"resource": resource})),
        ];
        for (part, wire) in cases {
            assert_eq!(serde_json::to_value(&part).expect("it serializes"), wire);
            assert_eq!(
                serde_json::from_value::<PartDto>(wire).expect("it parses"),
                part
            );
        }
    }

    #[test]
    fn every_part_survives_the_way_to_the_engine_and_back() {
        let parts = [
            PartDto::Level,
            PartDto::Name,
            PartDto::Race,
            PartDto::Background,
            PartDto::Alignment,
            PartDto::Experience,
            PartDto::Classes,
            PartDto::HitPointMaximum,
            PartDto::CreatureType,
            PartDto::Size,
            PartDto::Senses,
            PartDto::Defences,
            PartDto::Speed,
            PartDto::Saves,
            PartDto::Skills,
            PartDto::Proficiencies,
            PartDto::Coins,
            PartDto::Notes,
            PartDto::Biography,
            PartDto::Ability(Ability::Wisdom),
            PartDto::Override(StatKey::Known(KnownStat::Ac)),
            PartDto::Resource(ResourceId::new()),
            PartDto::SpellBlock(SpellcastingBlockId::new()),
            PartDto::Spell(SpellEntryId::new()),
            PartDto::Item(InventoryEntryId::new()),
            PartDto::Attack(AttackEntryId::new()),
            PartDto::Feature(FeatureEntryId::new()),
        ];
        for part in parts {
            assert_eq!(PartDto::from(Part::from(part.clone())), part);
        }
    }

    #[test]
    fn choices_are_optional() {
        let choices: MergeChoicesDto = serde_json::from_value(json!({})).expect("it parses");
        assert_eq!(MergeChoices::from(choices), MergeChoices::default());
    }
}
