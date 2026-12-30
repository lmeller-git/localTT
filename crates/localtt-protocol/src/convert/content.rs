//! Conversions between the engine's `content` types and their DTOs.

use localtt_engine::content::{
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
    FeatureData,
    MonsterAttack,
    MonsterData,
    Multiclass,
    Provenance,
    ScoreRequirement,
    SkillChoice,
    SpellData,
    SpellSummary,
    SubclassData,
    SubclassSpells,
};

use crate::{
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
    FeatureDataDto,
    MonsterAttackDto,
    MonsterDataDto,
    MulticlassDto,
    ScoreRequirementDto,
    SkillChoiceDto,
    SourceInfoDto,
    SpellDataDto,
    SpellSummaryDto,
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
        Self {
            id: entry.id,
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
