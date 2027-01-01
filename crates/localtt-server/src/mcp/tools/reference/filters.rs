//! The filters of the reference browser, for `search_ref`.

use localtt_core::types::{
    Ability,
    AreaShape,
    ChallengeRating,
    DamageType,
    ItemKind,
    Rarity,
    Size,
};
use localtt_engine::content::{CatalogEntry, EntryFacts, ItemTraits, MonsterTraits, SpellTraits};
use rmcp::schemars;
use serde::Deserialize;

/// What entries have to be like. Every filter that is given has to fit, and an
/// entry that says nothing about one does not.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filters {
    /// The book or pack: the part of an id before the colon, such as "srd2014".
    source: Option<String>,
    /// Spells on the list of this class, or its subclasses, such as "Wizard".
    class: Option<String>,
    /// The level of a spell; 0 for cantrips.
    level: Option<u8>,
    /// The school of a spell, such as "evocation".
    school: Option<String>,
    /// Whether a spell deals damage.
    damage: Option<bool>,
    /// The damage of a spell: acid, bludgeoning, cold, fire, force, lightning,
    /// necrotic, piercing, poison, psychic, radiant, slashing or thunder.
    #[schemars(with = "Option<String>")]
    damage_type: Option<DamageType>,
    /// Whether a spell gives hit points back.
    healing: Option<bool>,
    /// Whether a spell covers an area.
    in_area: Option<bool>,
    /// The area of a spell: cone, cube, cylinder, line, sphere, square or
    /// circle. Some books do not say it; in_area finds those too.
    #[schemars(with = "Option<String>")]
    area_shape: Option<AreaShape>,
    /// The save against a spell: str, dex, con, int, wis or cha.
    #[schemars(with = "Option<String>")]
    save: Option<Ability>,
    /// How long casting a spell takes, such as "1 action", "1 bonus action",
    /// "1 reaction" or "10 minutes".
    casting_time: Option<String>,
    /// Whether a spell takes concentration.
    concentration: Option<bool>,
    /// Whether a spell can be cast as a ritual.
    ritual: Option<bool>,
    /// The type of an item: weapon, armor, shield, wondrous, gear or other.
    #[schemars(with = "Option<String>")]
    item_type: Option<ItemKind>,
    /// What rules call an item, or a part of it, such as "martial melee weapon",
    /// "melee weapon" or "magic item".
    item_group: Option<String>,
    /// The rarity of an item: common, uncommon, rare, very_rare, legendary or
    /// artifact.
    #[schemars(with = "Option<String>")]
    rarity: Option<Rarity>,
    /// Whether an item needs attunement.
    attunement: Option<bool>,
    /// The challenge rating of a creature as a text, such as "1/4" or "5".
    #[schemars(with = "Option<String>")]
    challenge_rating: Option<ChallengeRating>,
    /// The type of a creature, such as "undead" or "humanoid".
    creature_type: Option<String>,
    /// The size of a creature: tiny, small, medium, large, huge or gargantuan.
    #[schemars(with = "Option<String>")]
    size: Option<Size>,
    /// Subraces of this race, such as "Dwarf".
    race: Option<String>,
}

impl Filters {
    /// Whether an entry fits all of them.
    pub(super) fn fit(&self, entry: &CatalogEntry) -> bool {
        let spell = match &entry.facts {
            EntryFacts::Spell(spell) => Some(spell),
            _ => None,
        };
        let item = match &entry.facts {
            EntryFacts::Item(item) => Some(item),
            _ => None,
        };
        let monster = match &entry.facts {
            EntryFacts::Monster(monster) => Some(monster),
            _ => None,
        };
        holds(&self.source, |source| same(source, entry.id.namespace()))
            && holds(&self.class, |class| match &entry.facts {
                EntryFacts::Spell(spell) => spell.classes.iter().any(|known| same(class, known)),
                EntryFacts::Subclass { class: of } => same(class, of),
                _ => false,
            })
            && holds(
                &self.race,
                |race| matches!(&entry.facts, EntryFacts::Subrace { of } if same(race, of)),
            )
            && self.fit_spell(spell)
            && self.fit_item(item)
            && self.fit_monster(monster)
    }

    fn fit_spell(&self, spell: Option<&SpellTraits>) -> bool {
        let has = |test: &dyn Fn(&SpellTraits) -> bool| spell.is_some_and(test);
        holds(&self.level, |level| has(&|spell| spell.level == *level))
            && holds(&self.school, |school| {
                has(&|spell| same(school, &spell.school))
            })
            && holds(&self.damage, |damage| has(&|spell| spell.damage == *damage))
            && holds(&self.damage_type, |kind| {
                has(&|spell| spell.damage_types.contains(kind))
            })
            && holds(&self.healing, |healing| {
                has(&|spell| spell.healing == *healing)
            })
            && holds(&self.in_area, |in_area| {
                has(&|spell| spell.in_area == *in_area)
            })
            && holds(&self.area_shape, |shape| {
                has(&|spell| spell.area.is_some_and(|area| area.shape == *shape))
            })
            && holds(&self.save, |save| has(&|spell| spell.saves.contains(save)))
            && holds(&self.casting_time, |time| {
                has(&|spell| {
                    let known = spell.casting_time.as_deref();
                    known.is_some_and(|known| same(without_one(time), without_one(known)))
                })
            })
            && holds(&self.concentration, |needed| {
                has(&|spell| spell.concentration == *needed)
            })
            && holds(&self.ritual, |ritual| has(&|spell| spell.ritual == *ritual))
    }

    fn fit_item(&self, item: Option<&ItemTraits>) -> bool {
        let has = |test: &dyn Fn(&ItemTraits) -> bool| item.is_some_and(test);
        holds(&self.item_type, |kind| has(&|item| item.kind == *kind))
            && holds(&self.item_group, |group| {
                let group = group.trim().to_lowercase();
                has(&|item| item.group.to_lowercase().contains(&group))
            })
            && holds(&self.rarity, |rarity| {
                has(&|item| item.rarity.contains(rarity))
            })
            && holds(&self.attunement, |needed| {
                has(&|item| item.attunement == *needed)
            })
    }

    fn fit_monster(&self, monster: Option<&MonsterTraits>) -> bool {
        let has = |test: &dyn Fn(&MonsterTraits) -> bool| monster.is_some_and(test);
        holds(&self.challenge_rating, |rating| {
            has(&|monster| monster.challenge_rating == *rating)
        }) && holds(&self.creature_type, |kind| {
            has(&|monster| {
                let known = monster.creature_type.as_deref();
                known.is_some_and(|known| same(kind, known))
            })
        }) && holds(&self.size, |size| {
            has(&|monster| monster.size == Some(*size))
        })
    }
}

/// Whether a filter fits, as one that is not given always does.
fn holds<T>(filter: &Option<T>, fits: impl FnOnce(&T) -> bool) -> bool {
    filter.as_ref().is_none_or(fits)
}

/// Whether two texts are the same, whatever their case.
fn same(said: &str, known: &str) -> bool {
    said.trim().to_lowercase() == known.trim().to_lowercase()
}

/// A casting time as people say it: "1 action" is "action".
fn without_one(time: &str) -> &str {
    let time = time.trim();
    time.strip_prefix("1 ").unwrap_or(time)
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{RefId, SpellArea};
    use localtt_engine::content::ContentKind;
    use serde_json::{Value, json};

    use super::*;

    fn entry(kind: ContentKind, facts: EntryFacts) -> CatalogEntry {
        CatalogEntry {
            id: RefId::parse(&format!("srd2014:{}/x", kind.as_str())).expect("a literal id"),
            kind,
            name: "X".to_owned(),
            facts,
        }
    }

    /// One entry of each sort that filters know, and one that is only a text.
    fn shelf() -> [CatalogEntry; 6] {
        let fireball = SpellTraits {
            level: 3,
            school: "Evocation".to_owned(),
            classes: vec!["Sorcerer".to_owned(), "Wizard".to_owned()],
            casting_time: Some("1 action".to_owned()),
            damage: true,
            damage_types: vec![DamageType::Fire],
            saves: vec![Ability::Dexterity],
            in_area: true,
            area: Some(SpellArea {
                shape: AreaShape::Sphere,
                feet: 20,
            }),
            ..SpellTraits::default()
        };
        let sword = ItemTraits {
            kind: ItemKind::Weapon,
            group: "martial melee weapon".to_owned(),
            rarity: vec![Rarity::Rare, Rarity::VeryRare],
            attunement: true,
        };
        let goblin = MonsterTraits {
            challenge_rating: ChallengeRating::parse("1/4").expect("a rating"),
            creature_type: Some("humanoid".to_owned()),
            size: Some(Size::Small),
        };
        let class = "Wizard".to_owned();
        let of = "Dwarf".to_owned();
        [
            entry(ContentKind::Spell, EntryFacts::Spell(fireball)),
            entry(ContentKind::Item, EntryFacts::Item(sword)),
            entry(ContentKind::Monster, EntryFacts::Monster(goblin)),
            entry(ContentKind::Subclass, EntryFacts::Subclass { class }),
            entry(ContentKind::Race, EntryFacts::Subrace { of }),
            entry(ContentKind::Rule, EntryFacts::Plain),
        ]
    }

    /// The kinds of the entries that fit.
    fn fitting(filters: Value) -> Vec<&'static str> {
        let filters: Filters = serde_json::from_value(filters).expect("known filters");
        let shelf = shelf().into_iter().filter(|entry| filters.fit(entry));
        shelf.map(|entry| entry.kind.as_str()).collect()
    }

    #[test]
    fn a_filter_keeps_only_what_says_so() {
        for (filters, kinds) in [
            (json!({"class": "wizard"}), vec!["spell", "subclass"]),
            (json!({"level": 3}), vec!["spell"]),
            (json!({"school": "evocation"}), vec!["spell"]),
            (json!({"damage": true}), vec!["spell"]),
            (json!({"damage_type": "fire"}), vec!["spell"]),
            (json!({"healing": false}), vec!["spell"]),
            (json!({"in_area": true}), vec!["spell"]),
            (json!({"area_shape": "sphere"}), vec!["spell"]),
            (json!({"save": "dex"}), vec!["spell"]),
            (json!({"casting_time": "1 action"}), vec!["spell"]),
            (json!({"casting_time": "Action"}), vec!["spell"]),
            (json!({"concentration": false}), vec!["spell"]),
            (json!({"ritual": false}), vec!["spell"]),
            (json!({"item_type": "weapon"}), vec!["item"]),
            (json!({"item_group": "Melee weapon"}), vec!["item"]),
            (json!({"rarity": "very_rare"}), vec!["item"]),
            (json!({"attunement": true}), vec!["item"]),
            (json!({"challenge_rating": "1/4"}), vec!["monster"]),
            (json!({"creature_type": "Humanoid"}), vec!["monster"]),
            (json!({"size": "small"}), vec!["monster"]),
            (json!({"race": "dwarf"}), vec!["race"]),
        ] {
            assert_eq!(fitting(filters.clone()), kinds, "{filters}");
        }
        assert_eq!(fitting(json!({})).len(), 6);
        assert_eq!(fitting(json!({"source": "srd2014"})).len(), 6);
    }

    #[test]
    fn what_differs_in_one_filter_is_out() {
        for filters in [
            json!({"source": "pack.home"}),
            json!({"class": "Druid"}),
            json!({"level": 0}),
            json!({"school": "illusion"}),
            json!({"damage": false}),
            json!({"damage_type": "cold"}),
            json!({"healing": true}),
            json!({"in_area": false}),
            json!({"area_shape": "cone"}),
            json!({"save": "wis"}),
            json!({"casting_time": "1 bonus action"}),
            json!({"concentration": true}),
            json!({"ritual": true}),
            json!({"item_type": "armor"}),
            json!({"item_group": "ranged weapon"}),
            json!({"rarity": "common"}),
            json!({"attunement": false}),
            json!({"challenge_rating": "4"}),
            json!({"creature_type": "undead"}),
            json!({"size": "large"}),
            json!({"race": "Elf"}),
            // Each fits something, and nothing fits both.
            json!({"level": 3, "save": "str"}),
            json!({"level": 3, "rarity": "rare"}),
        ] {
            assert!(fitting(filters.clone()).is_empty(), "{filters}");
        }
    }
}
