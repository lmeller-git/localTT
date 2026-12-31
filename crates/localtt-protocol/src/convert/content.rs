//! Conversions between the engine's `content` types and their DTOs.

use localtt_engine::content::{
    CatalogEntry,
    ChoiceOption,
    ClassChoice,
    ClassChoiceKind,
    ClassData,
    ClassFeature,
    ClassFeatureKind,
    ContentData,
    ContentEntry,
    ContentKind,
    ContentSummary,
    EntryFacts,
    FeatureData,
    ItemTraits,
    MonsterAttack,
    MonsterData,
    MonsterTraits,
    Multiclass,
    Provenance,
    ScoreRequirement,
    SkillChoice,
    SpellData,
    SpellSummary,
    SpellTraits,
    SubclassData,
    SubclassSpells,
};

use crate::{
    CatalogEntryDto,
    ChoiceOptionDto,
    ClassChoiceDto,
    ClassChoiceKindDto,
    ClassDataDto,
    ClassFeatureDto,
    ClassFeatureKindDto,
    ClassSpellcastingDto,
    ContentDataDto,
    ContentEntryDto,
    ContentKindDto,
    ContentSummaryDto,
    EntryFactsDto,
    FeatureDataDto,
    ItemTraitsDto,
    MonsterAttackDto,
    MonsterDataDto,
    MonsterTraitsDto,
    MulticlassDto,
    ScoreRequirementDto,
    SkillChoiceDto,
    SourceInfoDto,
    SpellDataDto,
    SpellSummaryDto,
    SpellTraitsDto,
    SubclassDataDto,
    SubclassSpellsDto,
};

impl From<ContentKind> for ContentKindDto {
    #[inline]
    fn from(kind: ContentKind) -> Self {
        match kind {
            ContentKind::Spell => Self::Spell,
            ContentKind::Item => Self::Item,
            ContentKind::Monster => Self::Monster,
            ContentKind::Condition => Self::Condition,
            ContentKind::Class => Self::Class,
            ContentKind::Subclass => Self::Subclass,
            ContentKind::Race => Self::Race,
            ContentKind::Background => Self::Background,
            ContentKind::Feat => Self::Feat,
            ContentKind::Feature => Self::Feature,
            ContentKind::Rule => Self::Rule,
        }
    }
}

impl From<ContentKindDto> for ContentKind {
    #[inline]
    fn from(kind: ContentKindDto) -> Self {
        match kind {
            ContentKindDto::Spell => Self::Spell,
            ContentKindDto::Item => Self::Item,
            ContentKindDto::Monster => Self::Monster,
            ContentKindDto::Condition => Self::Condition,
            ContentKindDto::Class => Self::Class,
            ContentKindDto::Subclass => Self::Subclass,
            ContentKindDto::Race => Self::Race,
            ContentKindDto::Background => Self::Background,
            ContentKindDto::Feat => Self::Feat,
            ContentKindDto::Feature => Self::Feature,
            ContentKindDto::Rule => Self::Rule,
        }
    }
}

impl From<ContentSummary> for ContentSummaryDto {
    #[inline]
    fn from(summary: ContentSummary) -> Self {
        Self {
            id: summary.id,
            kind: summary.kind.into(),
            name: summary.name,
        }
    }
}

impl From<Provenance> for SourceInfoDto {
    #[inline]
    fn from(provenance: Provenance) -> Self {
        Self {
            namespace: provenance.namespace,
            source: provenance.source,
            source_revision: provenance.source_revision,
            license: provenance.license,
            attribution: provenance.attribution,
            url: provenance.url,
        }
    }
}

impl From<ContentData> for ContentDataDto {
    #[inline]
    fn from(data: ContentData) -> Self {
        match data {
            ContentData::Spell(data) => Self::Spell(data.into()),
            ContentData::Item(item) => Self::Item(item),
            ContentData::Monster(data) => Self::Monster(data.into()),
            ContentData::Feature(data) => Self::Feature(data.into()),
            ContentData::Class(data) => Self::Class(data.into()),
            ContentData::Subclass(data) => Self::Subclass(data.into()),
            // The plan for a new character says what these give.
            ContentData::Race(_) | ContentData::Background(_) | ContentData::Text => Self::Text,
        }
    }
}

impl From<CatalogEntry> for CatalogEntryDto {
    #[inline]
    fn from(entry: CatalogEntry) -> Self {
        Self {
            id: entry.id,
            kind: entry.kind.into(),
            name: entry.name,
            facts: entry.facts.into(),
        }
    }
}

impl From<EntryFacts> for EntryFactsDto {
    #[inline]
    fn from(facts: EntryFacts) -> Self {
        match facts {
            EntryFacts::Spell(traits) => Self::Spell(traits.into()),
            EntryFacts::Item(traits) => Self::Item(traits.into()),
            EntryFacts::Monster(traits) => Self::Monster(traits.into()),
            EntryFacts::Subclass { class } => Self::Subclass { class },
            EntryFacts::Subrace { of } => Self::Subrace { of },
            EntryFacts::Plain => Self::Plain,
        }
    }
}

impl From<SpellTraits> for SpellTraitsDto {
    #[inline]
    fn from(traits: SpellTraits) -> Self {
        Self {
            level: traits.level,
            school: traits.school,
            classes: traits.classes,
            concentration: traits.concentration,
            ritual: traits.ritual,
            casting_time: traits.casting_time,
            damage: traits.damage,
            damage_types: traits.damage_types,
            healing: traits.healing,
            saves: traits.saves,
            in_area: traits.in_area,
            area: traits.area,
        }
    }
}

impl From<ItemTraits> for ItemTraitsDto {
    #[inline]
    fn from(traits: ItemTraits) -> Self {
        Self {
            kind: traits.kind,
            group: traits.group,
            rarity: traits.rarity,
            attunement: traits.attunement,
        }
    }
}

impl From<MonsterTraits> for MonsterTraitsDto {
    #[inline]
    fn from(traits: MonsterTraits) -> Self {
        Self {
            challenge_rating: traits.challenge_rating,
            creature_type: traits.creature_type,
            size: traits.size,
        }
    }
}

impl From<SpellData> for SpellDataDto {
    #[inline]
    fn from(data: SpellData) -> Self {
        Self {
            level: data.level,
            concentration: data.concentration,
            school: data.school,
            ritual: data.ritual,
            classes: data.classes,
        }
    }
}

impl From<SpellSummary> for SpellSummaryDto {
    #[inline]
    fn from(spell: SpellSummary) -> Self {
        Self {
            id: spell.id,
            name: spell.name,
            data: spell.data.into(),
        }
    }
}

impl From<MonsterData> for MonsterDataDto {
    #[inline]
    fn from(data: MonsterData) -> Self {
        Self {
            abilities: data.abilities,
            challenge_rating: data.challenge_rating,
            armor_class: data.armor_class,
            hit_points: data.hit_points,
            attacks: data.attacks.into_iter().map(Into::into).collect(),
            defences: data.defences,
        }
    }
}

impl From<MonsterAttack> for MonsterAttackDto {
    #[inline]
    fn from(attack: MonsterAttack) -> Self {
        Self {
            name: attack.name,
            bonus: attack.bonus,
            damage: attack.damage,
        }
    }
}

impl From<ClassData> for ClassDataDto {
    #[inline]
    fn from(data: ClassData) -> Self {
        Self {
            hit_die: data.hit_die,
            saves: data.saves,
            skills: data.skills.map(Into::into),
            spellcasting: data.spellcasting.map(|casting| ClassSpellcastingDto {
                ability: casting.ability,
                progression: casting.progression,
                cantrips: casting.cantrips,
                spells: casting.spells,
                spellbook: casting.spellbook,
            }),
            features: data.features.into_iter().map(Into::into).collect(),
            choices: data.choices.into_iter().map(Into::into).collect(),
            multiclass: data.multiclass.map(Into::into),
        }
    }
}

impl From<SkillChoice> for SkillChoiceDto {
    #[inline]
    fn from(skills: SkillChoice) -> Self {
        Self {
            choose: skills.choose,
            from: skills.from,
        }
    }
}

impl From<SubclassData> for SubclassDataDto {
    #[inline]
    fn from(data: SubclassData) -> Self {
        Self {
            class: data.class,
            features: data.features.into_iter().map(Into::into).collect(),
            choices: data.choices.into_iter().map(Into::into).collect(),
            spells: data.spells.into_iter().map(Into::into).collect(),
            spell_list: data.spell_list,
        }
    }
}

impl From<SubclassSpells> for SubclassSpellsDto {
    #[inline]
    fn from(spells: SubclassSpells) -> Self {
        Self {
            level: spells.level,
            spells: spells.spells,
            option: spells.option,
        }
    }
}

impl From<ClassChoice> for ClassChoiceDto {
    #[inline]
    fn from(choice: ClassChoice) -> Self {
        Self {
            feature: choice.feature,
            kind: match choice.kind {
                ClassChoiceKind::Option => ClassChoiceKindDto::Option,
                ClassChoiceKind::Skill => ClassChoiceKindDto::Skill,
                ClassChoiceKind::Expertise => ClassChoiceKindDto::Expertise,
                ClassChoiceKind::Cantrip => ClassChoiceKindDto::Cantrip,
                ClassChoiceKind::Spell => ClassChoiceKindDto::Spell,
                ClassChoiceKind::AnyClass => ClassChoiceKindDto::AnyClass,
            },
            counts: choice.counts,
            from: choice.from.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<ChoiceOption> for ChoiceOptionDto {
    #[inline]
    fn from(option: ChoiceOption) -> Self {
        Self {
            name: option.name,
            level: option.level,
            needs: option.needs,
        }
    }
}

impl From<Multiclass> for MulticlassDto {
    #[inline]
    fn from(multiclass: Multiclass) -> Self {
        Self {
            requires: multiclass.requires.into_iter().map(Into::into).collect(),
            armor: multiclass.armor,
            weapons: multiclass.weapons,
            tools: multiclass.tools,
            skills: multiclass.skills.map(Into::into),
        }
    }
}

impl From<ScoreRequirement> for ScoreRequirementDto {
    #[inline]
    fn from(requirement: ScoreRequirement) -> Self {
        Self {
            any_of: requirement.any_of,
            minimum: requirement.minimum,
        }
    }
}

impl From<ClassFeature> for ClassFeatureDto {
    #[inline]
    fn from(feature: ClassFeature) -> Self {
        Self {
            level: feature.level,
            name: feature.name,
            kind: match feature.kind {
                ClassFeatureKind::Feature => ClassFeatureKindDto::Feature,
                ClassFeatureKind::Improvement => ClassFeatureKindDto::Improvement,
                ClassFeatureKind::Subclass => ClassFeatureKindDto::Subclass,
                ClassFeatureKind::AbilityScores => ClassFeatureKindDto::AbilityScores,
            },
        }
    }
}

impl From<FeatureData> for FeatureDataDto {
    #[inline]
    fn from(data: FeatureData) -> Self {
        Self {
            category: data.category,
            text: data.text,
        }
    }
}

impl From<ContentEntry> for ContentEntryDto {
    #[inline]
    fn from(entry: ContentEntry) -> Self {
        let facts = EntryFacts::from(&entry).into();
        Self {
            id: entry.id,
            facts,
            kind: entry.kind.into(),
            name: entry.name,
            description: entry.description,
            data: entry.data.into(),
            provenance: entry.provenance.into(),
            needs_review: entry.needs_review,
            review_notes: entry.review_notes,
            ext: entry.ext,
        }
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        Ability,
        AreaShape,
        ChallengeRating,
        DamageType,
        ItemKind,
        Rarity,
        RefId,
        Size,
        SpellArea,
    };

    use super::*;

    #[test]
    fn the_facts_of_an_entry_survive_the_trip() {
        let spell = SpellTraits {
            level: 3,
            school: "Evocation".to_owned(),
            classes: vec!["Wizard".to_owned()],
            concentration: true,
            ritual: true,
            casting_time: Some("1 action".to_owned()),
            damage: true,
            damage_types: vec![DamageType::Fire],
            healing: true,
            saves: vec![Ability::Dexterity],
            in_area: true,
            area: Some(SpellArea {
                shape: AreaShape::Sphere,
                feet: 20,
            }),
        };
        let item = ItemTraits {
            kind: ItemKind::Weapon,
            group: "martial melee weapon".to_owned(),
            rarity: vec![Rarity::VeryRare],
            attunement: true,
        };
        let monster = MonsterTraits {
            challenge_rating: ChallengeRating::parse("1/4").expect("a rating"),
            creature_type: Some("humanoid".to_owned()),
            size: Some(Size::Small),
        };
        let class = "Fighter".to_owned();
        let of = "Dwarf".to_owned();
        for (facts, expected) in [
            (
                EntryFacts::Spell(spell),
                serde_json::json!({
                    "type": "spell", "level": 3, "school": "Evocation", "classes": ["Wizard"],
                    "concentration": true, "ritual": true, "casting_time": "1 action",
                    "damage": true, "damage_types": ["fire"], "healing": true, "saves": ["dex"],
                    "in_area": true, "area": { "shape": "sphere", "feet": 20 },
                }),
            ),
            (
                EntryFacts::Item(item),
                serde_json::json!({
                    "type": "item", "kind": "weapon", "group": "martial melee weapon",
                    "rarity": ["very_rare"], "attunement": true,
                }),
            ),
            (
                EntryFacts::Monster(monster),
                serde_json::json!({
                    "type": "monster", "challenge_rating": "1/4",
                    "creature_type": "humanoid", "size": "small",
                }),
            ),
            (
                EntryFacts::Subclass { class },
                serde_json::json!({ "type": "subclass", "class": "Fighter" }),
            ),
            (
                EntryFacts::Subrace { of },
                serde_json::json!({ "type": "subrace", "of": "Dwarf" }),
            ),
            (EntryFacts::Plain, serde_json::json!({ "type": "plain" })),
        ] {
            let entry = CatalogEntry {
                id: RefId::parse("srd2014:rule/x").expect("a reference"),
                kind: ContentKind::Rule,
                name: "X".to_owned(),
                facts,
            };

            let sent = CatalogEntryDto::from(entry);
            let json = serde_json::to_value(&sent).expect("it is written");

            assert_eq!(json["facts"], expected);
            let read: CatalogEntryDto = serde_json::from_value(json).expect("it is read");
            assert_eq!(read, sent);
        }
    }
}
