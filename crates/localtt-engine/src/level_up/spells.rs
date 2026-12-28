//! The spells of a level-up: how many the class has, which are there, and the
//! ones a subclass brings by itself.

use std::collections::BTreeMap;

use localtt_core::types::{
    Ability,
    ClassLevel,
    Id,
    RefId,
    SpellEntry,
    SpellEntryId,
    SpellcastingBlock,
    StatblockBody,
};

use super::malformed;
use crate::{
    commands::{CommandEnv, NewSpell, validated_spell_name},
    content::{ClassChoiceKind, ContentEntry},
    error::EngineError,
    rules::{self, ClassLookup, DerivedSheet, SpellTotals},
};

/// The spells a class has at its new level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellOffer {
    /// The spellcasting ability.
    pub ability: Ability,
    /// The class whose spell list counts, by its name in the reference.
    pub class: String,
    /// Names of spells that the subclass adds to that list.
    pub also: Vec<String>,
    /// The highest spell level of the class; 0 before it has any.
    pub highest_level: u8,
    /// The cantrips.
    pub cantrips: SpellPool,
    /// The spells from level 1 on.
    pub spells: SpellPool,
    /// What the class does with them.
    pub learns: Learns,
    /// How many can be ready at once, for a class that prepares them.
    pub prepared: Option<usize>,
    /// How many of the new ones may come from the list of another class.
    pub any_class: usize,
    /// Names of the spells that the subclass adds to the sheet with this level.
    pub always: Vec<String>,
    /// Whether the class may trade a spell it knows for another one.
    pub trade: bool,
}

/// How many spells there are, and how many there can be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellPool {
    /// How many are on the sheet, with those chosen now.
    pub have: usize,
    /// How many the class has at the new level.
    pub total: usize,
}

impl SpellPool {
    /// How many are still to choose.
    #[must_use]
    #[inline]
    pub fn missing(self) -> usize {
        self.total.saturating_sub(self.have)
    }
}

/// What a class does with its spells from level 1 on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learns {
    /// It knows them for good.
    Known,
    /// It writes them into a book, and prepares some of them each day.
    Spellbook,
    /// It prepares them each day from its whole list.
    Prepared,
}

/// One side of the level: the sheet with the line that gets it.
#[derive(Clone, Copy)]
pub(super) struct Side<'a> {
    pub(super) body: &'a StatblockBody,
    pub(super) line: &'a ClassLevel,
    pub(super) content: &'a BTreeMap<RefId, ContentEntry>,
    pub(super) derived: &'a DerivedSheet,
}

impl<'a> Side<'a> {
    fn totals(self) -> Option<SpellTotals> {
        rules::spell_totals(self.line, self.body, self.content, self.derived)
    }

    fn given(self, kind: ClassChoiceKind) -> usize {
        rules::given(self.line, self.content, kind)
    }

    /// The spells of the class, but not those it has always prepared.
    fn own<'b>(
        self,
        totals: &'b SpellTotals,
    ) -> impl Iterator<Item = &'a SpellEntry> + use<'a, 'b> {
        let block = block_of(self.body, self.line, ClassLookup::new(self.content));
        let spells = block.map_or(&[][..], |index| &self.body.spellcasting[index].spells);
        spells
            .iter()
            .filter(|spell| !has_name(&totals.always, &spell.name))
    }
}

fn has_name(names: &[String], name: &str) -> bool {
    names
        .iter()
        .any(|known| known.eq_ignore_ascii_case(name.trim()))
}

/// The spells of the class at its new level; `None` when it casts none.
///
/// `before` is absent for a new class line. A spell that a scroll or a feat
/// brought does not use up what the level gives.
pub(super) fn offer(before: Option<Side<'_>>, after: Side<'_>) -> Option<SpellOffer> {
    let totals = after.totals()?;
    let old = before.and_then(|side| Some((side, side.totals()?)));
    let pool = |kind: Learns, count: fn(&SpellTotals) -> usize, own: fn(&SpellEntry) -> bool| {
        let have = |side: Side<'_>, totals| side.own(totals).filter(|spell| own(spell)).count();
        let total = count(&totals);
        let grown = old.as_ref().map_or(0, |(side, old)| {
            have(*side, old) + total.saturating_sub(count(old))
        });
        SpellPool {
            have: have(after, &totals),
            total: if kind == Learns::Prepared {
                total
            } else {
                total.max(grown)
            },
        }
    };
    let learns = if totals.spellbook.is_some() {
        Learns::Spellbook
    } else if totals.known.is_some() {
        Learns::Known
    } else {
        Learns::Prepared
    };
    let leveled: fn(&SpellEntry) -> bool = |spell| spell.level != Some(0);
    let spells = match learns {
        Learns::Known => pool(learns, |totals| totals.known.unwrap_or(0), leveled),
        Learns::Spellbook => pool(learns, |totals| totals.spellbook.unwrap_or(0), leveled),
        Learns::Prepared => pool(
            learns,
            |totals| totals.prepared.unwrap_or(0),
            |spell| spell.prepared && spell.level != Some(0),
        ),
    };
    let classes = ClassLookup::new(after.content);
    let subclass = classes.subclass(after.line);
    let any = ClassChoiceKind::AnyClass;
    Some(SpellOffer {
        ability: totals.ability,
        class: classes
            .name(&after.line.class)
            .unwrap_or_default()
            .to_owned(),
        also: subclass.map_or_else(Vec::new, |data| data.spell_list.clone()),
        highest_level: totals.highest_level,
        cantrips: pool(
            Learns::Known,
            |totals| totals.cantrips,
            |spell| spell.level == Some(0),
        ),
        spells,
        learns,
        prepared: totals.prepared,
        any_class: after
            .given(any)
            .saturating_sub(before.map_or(0, |side| side.given(any))),
        always: totals
            .always
            .iter()
            .filter(|name| {
                old.as_ref()
                    .is_none_or(|(_, old)| !has_name(&old.always, name))
            })
            .cloned()
            .collect(),
        trade: learns == Learns::Known
            && old.is_some_and(|(side, old)| side.own(&old).any(leveled)),
    })
}

/// Takes a spell off the sheet that is traded for another one.
pub(super) fn forget(body: &mut StatblockBody, spell: SpellEntryId) -> Result<(), EngineError> {
    for block in &mut body.spellcasting {
        if let Some(index) = block.spells.iter().position(|known| known.id == spell) {
            block.spells.remove(index);
            return Ok(());
        }
    }
    Err(malformed("the spell to trade is not on the sheet"))
}

/// Writes new spells into the block of the class. One that is noted down there
/// already is only prepared.
pub(super) fn learn(
    body: &mut StatblockBody,
    line: &ClassLevel,
    classes: ClassLookup<'_>,
    spells: &[NewSpell],
    env: &mut dyn CommandEnv,
) -> Result<(), EngineError> {
    let mut entries = Vec::with_capacity(spells.len());
    let block = block_of(body, line, classes);
    for spell in spells {
        let name = validated_spell_name(&spell.name, spell.reference.as_ref(), spell.level)?;
        let noted = block.and_then(|index| {
            let mut spells = body.spellcasting[index].spells.iter_mut();
            spells.find(|noted| noted.name.trim().eq_ignore_ascii_case(&name))
        });
        if let Some(noted) = noted {
            noted.prepared |= spell.prepared;
            continue;
        }
        entries.push(SpellEntry {
            id: Id::from_uuid(env.new_uuid()),
            name,
            reference: spell.reference.clone(),
            level: spell.level,
            prepared: spell.prepared,
        });
    }
    write(body, line, classes, entries, env)
}

/// Writes down the spells that the subclass has always prepared, and says which
/// were not on the sheet.
pub(super) fn add_always(
    body: &mut StatblockBody,
    line: &ClassLevel,
    classes: ClassLookup<'_>,
    names: &[String],
    env: &mut dyn CommandEnv,
) -> Result<Vec<String>, EngineError> {
    let mut entries = Vec::with_capacity(names.len());
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let known = env.reference().spells().map_err(EngineError::Content)?;
    for name in names {
        let mut written = body
            .spellcasting
            .iter_mut()
            .flat_map(|block| &mut block.spells);
        if let Some(spell) = written.find(|spell| spell.name.trim().eq_ignore_ascii_case(name)) {
            spell.prepared = true;
            continue;
        }
        let found = known.iter().find(|spell| spell.name == *name);
        entries.push(SpellEntry {
            id: Id::from_uuid(env.new_uuid()),
            name: name.clone(),
            reference: found.map(|spell| spell.id.clone()),
            level: found.map(|spell| spell.data.level),
            prepared: true,
        });
    }
    let added = entries.iter().map(|spell| spell.name.clone()).collect();
    write(body, line, classes, entries, env)?;
    Ok(added)
}

/// Adds entries to the block of the class, which is started when there is
/// none.
fn write(
    body: &mut StatblockBody,
    line: &ClassLevel,
    classes: ClassLookup<'_>,
    entries: Vec<SpellEntry>,
    env: &mut dyn CommandEnv,
) -> Result<(), EngineError> {
    if entries.is_empty() {
        return Ok(());
    }
    if let Some(index) = block_of(body, line, classes) {
        body.spellcasting[index].spells.extend(entries);
        return Ok(());
    }
    let casting = classes
        .class(&line.class)
        .and_then(|data| data.spellcasting.as_ref());
    let Some(casting) = casting else {
        return Err(malformed(format!(
            "`{}` has no spellcasting ability; add its spells on the sheet",
            rules::class_name(&line.class)
        )));
    };
    body.spellcasting.push(SpellcastingBlock {
        id: Id::from_uuid(env.new_uuid()),
        source: line.class.clone(),
        ability: casting.ability,
        spells: entries,
    });
    Ok(())
}

/// The block with the spells of a class: the one named after it, or the only
/// one when no other class can have written it. The cantrips of a race have
/// their own.
fn block_of(body: &StatblockBody, line: &ClassLevel, classes: ClassLookup<'_>) -> Option<usize> {
    let class = rules::class_name(&line.class);
    let of_class = |block: &&SpellcastingBlock| !rules::is_of_race(block, body);
    let own = body.spellcasting.iter().position(|block| {
        rules::class_name(&block.source)
            .trim()
            .eq_ignore_ascii_case(class.trim())
    });
    let casts = |line: &ClassLevel| {
        let data = classes.class(&line.class);
        line.caster.is_some() || data.is_none_or(|data| data.spellcasting.is_some())
    };
    let alone = || {
        // A subclass or a homebrew class may cast without saying how.
        let unclear = classes
            .class(&line.class)
            .is_none_or(|data| data.spellcasting.is_none());
        let others = body.levels.iter().filter(|other| other.id != line.id);
        let blocks = body.spellcasting.iter().filter(of_class).count();
        blocks == 1 && (unclear || !others.into_iter().any(casts))
    };
    own.or_else(|| {
        let first = body.spellcasting.iter().position(|block| of_class(&block));
        first.filter(|_| alone())
    })
}
