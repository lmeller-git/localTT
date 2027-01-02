//! How many attacks, actions, bonus actions and reactions a creature has in a
//! turn (see `docs/engine.md` section 3.16).

use localtt_core::types::{KnownStat, StatKey, StatblockEntity, Tally, TurnPart, TurnUse};

use super::{
    Contribution,
    ContributionOp,
    DerivedSheet,
    RulesContext,
    base_contribution,
    check::stat_value,
    tables::{class_data, subclass_data},
};

/// More than anybody has; a slip in a formula must not fill the screen.
const MOST: i32 = 20;

/// Where the number of `part` starts: one, or as many attacks as the sheet says.
pub(super) fn base(
    part: TurnPart,
    entity: &StatblockEntity,
    ctx: &RulesContext<'_>,
) -> Vec<Contribution> {
    let mut base = vec![base_contribution(ContributionOp::Set, 1)];
    if part == TurnPart::Attack
        && let Some((label, attacks)) = attacks(entity, ctx)
    {
        base.push(Contribution {
            label: label.to_owned(),
            ..base_contribution(ContributionOp::Add, attacks - 1)
        });
    }
    base
}

/// The turn of whoever has `sheet`, with nothing of it used.
pub(crate) fn of_sheet(sheet: &DerivedSheet) -> TurnUse {
    let mut turn = TurnUse::default();
    for part in TurnPart::EVERY {
        // An Attack action without an attack is none.
        let least = i32::from(part == TurnPart::Attack);
        let number = stat_value(sheet, KnownStat::PerTurn(part)).clamp(least, MOST);
        *turn.of_mut(part) = Tally::fresh(u8::try_from(number).unwrap_or(1));
    }
    turn
}

/// The stat that says how many there are of `part`.
pub(super) const fn key(part: TurnPart) -> StatKey {
    StatKey::Known(KnownStat::PerTurn(part))
}

/// The most attacks of one Attack action with what gives them. They do not add
/// up: a fighter who is a monk as well does not attack three times.
///
/// The better Extra Attack of a fighter is an improvement and not on the sheet,
/// so the class lines count besides the features.
fn attacks<'a>(entity: &'a StatblockEntity, ctx: &'a RulesContext<'_>) -> Option<(&'a str, i32)> {
    let written = entity.body.features.iter().filter_map(|feature| {
        let text = feature.text.as_deref().unwrap_or_default();
        let number = extra_attack(&feature.name).or_else(|| {
            let multiattack = feature.name.trim().to_lowercase();
            multiattack
                .starts_with("multiattack")
                .then(|| multiattack_of(text))
                .flatten()
        })?;
        Some((feature.name.as_str(), number))
    });
    let granted = entity.body.levels.iter().flat_map(|line| {
        let class = class_data(&line.class, ctx.content).ok();
        let class = class.into_iter().flat_map(|(_, data)| &data.features);
        let subclass = subclass_data(line, ctx.content);
        let subclass = subclass.into_iter().flat_map(|(_, data)| &data.features);
        class
            .chain(subclass)
            .filter(|feature| i32::from(feature.level) <= line.level)
            .filter_map(|feature| Some((feature.name.as_str(), extra_attack(&feature.name)?)))
    });
    written
        .chain(granted)
        .filter(|(_, number)| *number > 1)
        .max_by_key(|(_, number)| *number)
}

/// The attacks that a feature such as `Extra Attack (2)` or `Two Extra Attacks`
/// gives, with the first one.
fn extra_attack(name: &str) -> Option<i32> {
    let name = name.trim().to_lowercase();
    if name == "thirsting blade" {
        return Some(2);
    }
    if !name.starts_with("extra attack") && !name.ends_with("extra attacks") {
        return None;
    }
    let mut words = words(&name);
    Some(words.find_map(number).unwrap_or(1) + 1)
}

/// The attacks in a text such as `The ogre makes two attacks: one with its fist
/// and one with its club.` or `It makes one bite attack and two claw attacks.`
fn multiattack_of(text: &str) -> Option<i32> {
    let text = text.to_lowercase();
    let (_, said) = text
        .split_once(" makes ")
        .or_else(|| text.split_once(" make "))?;
    // What follows is a choice, or the next thought.
    let end = [". ", " or ", ":", ";"]
        .iter()
        .filter_map(|end| said.find(end))
        .min();
    let said: Vec<_> = words(&said[..end.unwrap_or(said.len())]).collect();
    let counts = said.iter().enumerate().filter_map(|(at, word)| {
        let number = number(word)?;
        let mut next = said[at + 1..].iter().take(4);
        let attack =
            next.find(|next| next.starts_with("attack") || self::number(next).is_some())?;
        attack.starts_with("attack").then_some(number)
    });
    let sum = counts.sum();
    (sum > 0).then_some(sum)
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// A small number in words or digits.
fn number(word: &str) -> Option<i32> {
    Some(match word {
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        _ => word
            .parse()
            .ok()
            .filter(|number| (1..=MOST).contains(number))?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use localtt_core::{
        builders::StatblockBuilder,
        types::{
            Abilities,
            CampaignTime,
            ClassLevel,
            ClassLevelId,
            EntityId,
            EntityKind,
            Ext,
            FeatureCategory,
            FeatureEntry,
            FeatureEntryId,
            Formula,
            Modifier,
            OverrideValue,
            PlayerId,
            RefOrText,
            Status,
            StatusDuration,
            StatusId,
            StatusKind,
        },
    };

    use super::*;
    use crate::{content::test_classes, rules::derive};

    fn creature(class: Option<(&str, i32)>) -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(10)).hp(10, 10);
        let id = EntityId::new();
        let mut creature = builder
            .build_entity(EntityKind::Pc, id, "Borin", PlayerId::new())
            .expect("abilities and hp are set");
        creature
            .body
            .levels
            .extend(class.map(|(class, level)| ClassLevel {
                id: ClassLevelId::new(),
                class: RefOrText::Text(class.to_owned()),
                level,
                subclass: None,
                hit_die: None,
                caster: None,
            }));
        creature
    }

    fn feature(name: &str, text: &str) -> FeatureEntry {
        FeatureEntry {
            id: FeatureEntryId::new(),
            category: FeatureCategory::Action,
            name: name.to_owned(),
            reference: None,
            text: Some(text.to_owned()),
            resource_id: None,
            modifiers: Vec::new(),
            ext: Ext::default(),
        }
    }

    fn turn(creature: &StatblockEntity) -> TurnUse {
        let content = test_classes::entries();
        let ctx = RulesContext {
            now: CampaignTime::from_seconds(0),
            content: &content,
        };
        of_sheet(&derive(creature, &ctx))
    }

    #[test]
    fn everybody_has_one_of_everything() {
        assert!(turn(&creature(None)).is_default());
        assert!(turn(&creature(Some(("Fighter", 4)))).is_default());
    }

    #[test]
    fn a_class_line_brings_its_extra_attacks_and_they_do_not_add_up() {
        let attacks = |creature: &StatblockEntity| turn(creature).attacks.of;
        let mut fighter = creature(Some(("Fighter", 5)));
        assert_eq!(attacks(&fighter), 2);

        fighter.body.features.push(feature("Extra Attack", ""));
        assert_eq!(attacks(&fighter), 2, "the same feature on the sheet");
        fighter.body.levels[0].level = 11;
        assert_eq!(attacks(&fighter), 3, "an improvement is not on the sheet");

        let mut homebrew = creature(None);
        homebrew.body.features = vec![feature("Three Extra Attacks", "")];
        assert_eq!(attacks(&homebrew), 4);
        homebrew.body.features = vec![feature("Thirsting Blade", "")];
        assert_eq!(attacks(&homebrew), 2);
    }

    #[test]
    fn the_multiattack_of_a_monster_is_read_from_its_text() {
        for (text, attacks) in [
            (
                "The ogre makes two attacks: one with its fist and one with its club.",
                Some(2),
            ),
            (
                "The bear makes one bite attack and two claw attacks.",
                Some(3),
            ),
            (
                "The captain makes three melee attacks or two ranged attacks.",
                Some(3),
            ),
            (
                "The dragon can use its Frightful Presence. It then makes 3 attacks: one bite.",
                Some(3),
            ),
            (
                "The hydra makes as many bite attacks as it has heads.",
                None,
            ),
            ("You can use your action to attack any number.", None),
            ("", None),
        ] {
            assert_eq!(multiattack_of(text), attacks, "{text}");
        }
        let mut ogre = creature(None);
        ogre.body.features = vec![feature("Multiattack", "The ogre makes two attacks.")];
        assert_eq!(turn(&ogre).attacks.of, 2);
        ogre.body.features[0].name = "Multiattack Defense".to_owned();
        ogre.body.features[0].text = Some("You gain a +4 bonus to AC.".to_owned());
        assert_eq!(turn(&ogre).attacks.of, 1);
    }

    #[test]
    fn modifiers_and_overrides_change_the_numbers() {
        // Arrange
        let mut hasty = creature(None);
        hasty.body.statuses.push(Status {
            id: StatusId::new(),
            kind: StatusKind::Effect,
            name: "Haste".to_owned(),
            reference: None,
            text: None,
            started_at: CampaignTime::from_seconds(0),
            duration: StatusDuration::Indefinite,
            source: None,
            modifiers: vec![Modifier::add(key(TurnPart::Action), Formula::Const(1))],
        });
        let overrides = &mut hasty.body.overrides;
        overrides.insert(key(TurnPart::Attack), OverrideValue::Int(0));
        overrides.insert(key(TurnPart::Reaction), OverrideValue::Int(900));
        overrides.insert(key(TurnPart::BonusAction), OverrideValue::Int(-1));

        // Act
        let turn = turn(&hasty);

        // Assert
        let of = TurnPart::EVERY.map(|part| turn.of(part).of);
        assert_eq!(of, [1, 2, 0, 20]);
        let missing = DerivedSheet {
            values: BTreeMap::new(),
            ..derive(
                &hasty,
                &RulesContext {
                    now: CampaignTime::from_seconds(0),
                    content: &BTreeMap::new(),
                },
            )
        };
        assert_eq!(of_sheet(&missing).attacks.of, 1);
    }
}
