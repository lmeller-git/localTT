//! A sheet in short: what somebody needs to play, without where the numbers come
//! from.

use localtt_core::types::{
    Ability,
    Coins,
    DeathSaves,
    DefenceKind,
    DiceExpr,
    KnownStat,
    OverrideValue,
    RefOrText,
    ResourceKind,
    Skill,
    Speed,
    StatKey,
    StatusKind,
};
use localtt_engine::authz::{EntityView, StatblockView};
use serde::Serialize;

use super::attack::{Line, lines};
use crate::{
    mcp::news::{health, purse},
    protocol::{DerivedAttackDto, DerivedSheetDto},
};

/// What `look` shows of a creature or a chest.
#[derive(Debug, Default, Serialize)]
pub(super) struct Short {
    name: Option<String>,
    yours: bool,
    /// Race and classes, or type and challenge rating.
    #[serde(skip_serializing_if = "String::is_empty")]
    who: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit_points: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    death_saves: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    armor_class: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed: Option<String>,
    /// Such as darkvision.
    #[serde(skip_serializing_if = "Option::is_none")]
    senses: Option<String>,
    /// What hurts it less or more.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    defences: Vec<String>,
    /// Conditions and spells on it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    under: Vec<String>,
    /// Scores with their modifiers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    abilities: Vec<String>,
    /// Saves and skills with proficiency. The others are the bare modifier.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    good_at: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    passive_perception: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attacks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spell_save_dc: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    spells: Vec<String>,
    /// What gets less: slots, charges, hit dice and uses.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    features: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    carries: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    coins: Option<String>,
}

impl Short {
    /// Shortens a sheet. `derived` is missing where its numbers are closed to
    /// the seat.
    pub(super) fn of(
        thing: &EntityView,
        sheet: &StatblockView,
        derived: Option<&DerivedSheetDto>,
        yours: bool,
    ) -> Self {
        let number = |stat| number(derived?, stat);
        let attacks = derived.map_or(&[][..], |derived| &derived.attacks);
        let written = sheet.attacks.as_deref().unwrap_or_default();
        let features = sheet.features.iter().flatten();
        Self {
            name: thing.name.clone(),
            yours,
            who: who(sheet),
            hit_points: health(sheet),
            death_saves: sheet.death_saves.and_then(death_saves),
            armor_class: number(KnownStat::Ac),
            speed: sheet.speed.as_ref().map(speed),
            senses: sheet.senses.clone().filter(|senses| !senses.is_empty()),
            defences: derived.map(defences).unwrap_or_default(),
            under: under(sheet),
            abilities: abilities(sheet, derived),
            good_at: good_at(sheet, derived),
            passive_perception: number(KnownStat::PassiveScore(Skill::Perception)),
            attacks: lines(attacks, written)
                .into_iter()
                .map(|(name, line)| attack(&name, line))
                .collect(),
            spell_save_dc: sheet
                .spellcasting
                .as_ref()
                .filter(|blocks| !blocks.is_empty())
                .and_then(|_| number(KnownStat::SpellDc)),
            spells: spells(sheet),
            left: left(sheet, derived),
            features: features.map(|feature| feature.name.clone()).collect(),
            carries: carries(sheet),
            coins: sheet
                .coins
                .as_ref()
                .filter(|coins| **coins != Coins::default())
                .map(purse),
        }
    }
}

fn number(derived: &DerivedSheetDto, stat: KnownStat) -> Option<i32> {
    let value = derived.values.get(&StatKey::Known(stat))?;
    match value.effective.as_ref()? {
        OverrideValue::Int(number) => Some(*number),
        _ => None,
    }
}

fn who(sheet: &StatblockView) -> String {
    let called = |it: &RefOrText| match it {
        RefOrText::Ref(link) => link.name.clone(),
        RefOrText::Text(name) => name.clone(),
    };
    let race = sheet.identity.as_ref().and_then(|it| it.race.as_ref());
    let classes = sheet.levels.iter().flatten().map(|line| {
        let class = format!("{} {}", called(&line.class), line.level);
        match &line.subclass {
            Some(subclass) => format!("{class} ({})", called(subclass)),
            None => class,
        }
    });
    let rating = sheet.cr.map(|rating| format!("challenge {rating}"));
    let parts = race
        .map(called)
        .into_iter()
        .chain(sheet.creature_type.clone())
        .chain(classes)
        .chain(rating);
    parts.collect::<Vec<_>>().join(", ")
}

fn speed(speed: &Speed) -> String {
    let others = [
        ("fly", speed.fly_ft),
        ("swim", speed.swim_ft),
        ("climb", speed.climb_ft),
        ("burrow", speed.burrow_ft),
    ];
    let others = others.into_iter();
    let others = others.filter_map(|(how, feet)| Some(format!("{how} {} ft", feet?)));
    let walk = format!("{} ft", speed.walk_ft);
    let all: Vec<_> = [walk].into_iter().chain(others).collect();
    all.join(", ")
}

/// The saves against dying, while there are any.
fn death_saves(saves: DeathSaves) -> Option<String> {
    let DeathSaves {
        successes,
        failures,
    } = saves;
    (successes + failures > 0).then(|| format!("{successes} successes, {failures} failures"))
}

fn defences(derived: &DerivedSheetDto) -> Vec<String> {
    let lines = derived.defences.iter().map(|line| {
        let kind = match line.kind {
            DefenceKind::Vulnerability => "vulnerable to",
            DefenceKind::Resistance => "resists",
            DefenceKind::Immunity | DefenceKind::Condition => "immune to",
        };
        format!("{kind} {}", line.text)
    });
    lines.collect()
}

fn under(sheet: &StatblockView) -> Vec<String> {
    let statuses = sheet.statuses.iter().flatten();
    let statuses = statuses.map(|status| match status.kind {
        StatusKind::Concentration => format!("concentrates on {}", status.name),
        StatusKind::Condition | StatusKind::Effect | StatusKind::Custom => status.name.clone(),
    });
    let worn_out = (sheet.exhaustion > 0).then(|| format!("exhaustion {}", sheet.exhaustion));
    let inspired = sheet.inspiration.then(|| "inspiration".to_owned());
    statuses.chain(worn_out).chain(inspired).collect()
}

const ABILITIES: [Ability; 6] = [
    Ability::Strength,
    Ability::Dexterity,
    Ability::Constitution,
    Ability::Intelligence,
    Ability::Wisdom,
    Ability::Charisma,
];

fn abilities(sheet: &StatblockView, derived: Option<&DerivedSheetDto>) -> Vec<String> {
    let Some(derived) = derived.filter(|_| sheet.abilities.is_some()) else {
        return Vec::new();
    };
    let texts = ABILITIES.into_iter().filter_map(|ability| {
        let score = number(derived, KnownStat::AbilityScore(ability))?;
        let modifier = number(derived, KnownStat::AbilityModifier(ability))?;
        Some(format!("{ability} {score} ({modifier:+})"))
    });
    texts.collect()
}

fn good_at(sheet: &StatblockView, derived: Option<&DerivedSheetDto>) -> Vec<String> {
    let (Some(trained), Some(derived)) = (&sheet.proficiencies, derived) else {
        return Vec::new();
    };
    let saves = trained.saves.iter().flatten().filter_map(|ability| {
        let bonus = number(derived, KnownStat::Save(*ability))?;
        Some(format!("{ability} save {bonus:+}"))
    });
    let skills = trained.skills.iter().flatten().filter_map(|(skill, _)| {
        let bonus = number(derived, KnownStat::Skill(*skill))?;
        Some(format!("{} {bonus:+}", skill_name(*skill)))
    });
    saves.chain(skills).collect()
}

/// A skill as somebody says it, such as `sleight of hand`.
pub(super) fn skill_name(skill: Skill) -> String {
    let key = StatKey::Known(KnownStat::Skill(skill)).to_string();
    key.trim_start_matches("skill.").replace('_', " ")
}

fn attack(name: &str, line: Line<'_>) -> String {
    match line {
        Line::Weapon(line) => {
            let damage = damage(line).map(|damage| format!(", {damage}"));
            let range = line.range_ft;
            let range = range.map(|(normal, long)| format!(", {normal}/{long} ft"));
            format!(
                "{name}: {:+} to hit{}{}",
                line.attack_bonus,
                damage.unwrap_or_default(),
                range.unwrap_or_default()
            )
        }
        Line::Written(line) => {
            let bonus = line.bonus.map(|bonus| format!("{bonus:+} to hit, "));
            format!("{name}: {}{}", bonus.unwrap_or_default(), line.damage_text)
        }
    }
}

/// The damage of a weapon, such as `1d8+3 slashing`. Dice of any other shape
/// are left to the full sheet.
fn damage(line: &DerivedAttackDto) -> Option<String> {
    let DiceExpr::Roll {
        count,
        sides,
        keep: None,
    } = line.damage
    else {
        return None;
    };
    let bonus = match line.damage_bonus {
        0 => String::new(),
        bonus => format!("{bonus:+}"),
    };
    let kind = line.damage_type.and_then(|kind| {
        let kind = serde_json::to_value(kind).ok()?;
        Some(format!(" {}", kind.as_str()?))
    });
    Some(format!(
        "{count}d{sides}{bonus}{}",
        kind.unwrap_or_default()
    ))
}

fn spells(sheet: &StatblockView) -> Vec<String> {
    let spells = sheet.spellcasting.iter().flatten();
    let spells = spells.flat_map(|block| &block.spells).map(|spell| {
        let level = match spell.level {
            Some(0) => return format!("{} (cantrip)", spell.name),
            Some(level) => format!("level {level}"),
            None => "level unknown".to_owned(),
        };
        let ready = if spell.prepared { "" } else { ", not prepared" };
        format!("{} ({level}{ready})", spell.name)
    });
    spells.collect()
}

fn left(sheet: &StatblockView, derived: Option<&DerivedSheetDto>) -> Vec<String> {
    let trackers = sheet.resources.iter().flatten().map(|tracker| {
        let most = derived.and_then(|derived| derived.resources.get(&tracker.id)?.max);
        let most = most.map(|most| format!(" of {most}")).unwrap_or_default();
        let die = match tracker.kind {
            ResourceKind::HitDie { sides } => format!(" (d{sides})"),
            _ => String::new(),
        };
        format!("{}{die}: {}{most}", tracker.name, tracker.current)
    });
    trackers.collect()
}

fn carries(sheet: &StatblockView) -> Vec<String> {
    let entries = sheet.inventory.iter().flatten();
    let entries = entries.map(|entry| {
        let count = match entry.qty {
            1 => String::new(),
            many => format!("{many} x "),
        };
        let worn = if entry.state.is_equipped() {
            " (equipped)"
        } else {
            ""
        };
        format!("{count}{}{worn}", entry.known_name())
    });
    entries.collect()
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{
        AttackEntry,
        AttackEntryId,
        CampaignTime,
        ClassLevel,
        ClassLevelId,
        SpellEntry,
        SpellEntryId,
        SpellcastingBlock,
        SpellcastingBlockId,
        Status,
        StatusDuration,
        StatusId,
    };

    use super::*;

    /// A sheet of which the seat may see nothing.
    fn closed() -> StatblockView {
        StatblockView {
            profile: None,
            identity: None,
            levels: None,
            cr: None,
            creature_type: None,
            size: None,
            senses: None,
            defences: None,
            abilities: None,
            proficiencies: None,
            hp: None,
            hp_maximum: None,
            speed: None,
            death_saves: None,
            coins: None,
            overrides: None,
            resources: None,
            spellcasting: None,
            inventory: None,
            attacks: None,
            features: None,
            statuses: None,
            notes: None,
            biography: None,
            portrait: None,
            exhaustion: 0,
            inspiration: false,
        }
    }

    fn text(name: &str) -> RefOrText {
        RefOrText::Text(name.to_owned())
    }

    #[test]
    fn a_homebrew_class_says_its_subclass() {
        let level = ClassLevel {
            id: ClassLevelId::new(),
            class: text("Tinker"),
            level: 3,
            subclass: Some(text("Clockmaker")),
            hit_die: None,
            caster: None,
        };
        let sheet = StatblockView {
            levels: Some(vec![level]),
            creature_type: Some("construct".to_owned()),
            ..closed()
        };
        assert_eq!(who(&sheet), "construct, Tinker 3 (Clockmaker)");
        assert_eq!(who(&closed()), "");
    }

    #[test]
    fn concentration_differs_from_what_lies_on_the_creature() {
        let status = |kind, name: &str| Status {
            id: StatusId::new(),
            kind,
            name: name.to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: Vec::new(),
        };
        let sheet = StatblockView {
            statuses: Some(vec![
                status(StatusKind::Concentration, "Bless"),
                status(StatusKind::Condition, "Prone"),
            ]),
            exhaustion: 2,
            inspiration: true,
            ..closed()
        };
        let told = [
            "concentrates on Bless",
            "Prone",
            "exhaustion 2",
            "inspiration",
        ];
        assert_eq!(under(&sheet), told);
    }

    #[test]
    fn a_spell_says_whether_it_can_be_cast() {
        let spell = |name: &str, level, prepared| SpellEntry {
            id: SpellEntryId::new(),
            name: name.to_owned(),
            reference: None,
            level,
            prepared,
        };
        let block = SpellcastingBlock {
            id: SpellcastingBlockId::new(),
            source: text("Wizard"),
            ability: Ability::Intelligence,
            spells: vec![
                spell("Light", Some(0), false),
                spell("Sleep", Some(1), true),
                spell("Fly", Some(3), false),
                spell("Odd Spell", None, true),
            ],
        };
        let sheet = StatblockView {
            spellcasting: Some(vec![block]),
            ..closed()
        };
        let told = [
            "Light (cantrip)",
            "Sleep (level 1)",
            "Fly (level 3, not prepared)",
            "Odd Spell (level unknown)",
        ];
        assert_eq!(spells(&sheet), told);
    }

    #[test]
    fn a_written_attack_keeps_its_words() {
        let claw = AttackEntry {
            id: AttackEntryId::new(),
            name: "Claw".to_owned(),
            bonus: Some(4),
            damage_text: "2d4+2 slashing, and the target is grappled".to_owned(),
            from_inventory: None,
        };
        let told = "Claw: +4 to hit, 2d4+2 slashing, and the target is grappled";
        assert_eq!(attack("Claw", Line::Written(&claw)), told);
        let unknown = AttackEntry {
            bonus: None,
            ..claw
        };
        let told = attack("Claw", Line::Written(&unknown));
        assert!(
            told.starts_with("Claw: 2d4+2"),
            "no bonus is made up: {told}"
        );
    }

    #[test]
    fn death_saves_are_told_only_while_there_are_any() {
        let saves = |successes, failures| {
            death_saves(DeathSaves {
                successes,
                failures,
            })
        };
        assert_eq!(saves(0, 0), None);
        assert_eq!(saves(1, 2).as_deref(), Some("1 successes, 2 failures"));
    }
}
