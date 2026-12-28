//! Things with a number of uses, such as Bardic Inspiration, and a maximum that
//! follows the sheet.

use localtt_core::types::{
    Ability,
    ClassLevel,
    EntityId,
    Formula,
    FormulaExpr,
    Recharge,
    RefOrText,
    ResourceKind,
};
use localtt_protocol::CommandDto;

use crate::{
    commands::{parse_number, parse_resource_max},
    editing::ABILITIES,
};

/// Marks the form value of a class, which can have any name.
const CLASS_PREFIX: &str = "class:";

/// What a maximum is counted from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MaxBase {
    /// A written number that nothing changes.
    #[default]
    Number,
    /// The modifier of an ability, and then at least one use.
    Ability(Ability),
    /// The proficiency bonus.
    Proficiency,
    /// The level of the character.
    Level,
    /// The level in one class.
    Class(String),
}

impl MaxBase {
    /// Everything a sheet with `classes` can count from.
    #[must_use]
    pub fn options(classes: &[String]) -> Vec<Self> {
        let abilities = ABILITIES.iter().map(|(ability, _)| Self::Ability(*ability));
        let mut options = vec![Self::Number];
        options.extend(abilities);
        options.extend([Self::Proficiency, Self::Level]);
        options.extend(classes.iter().cloned().map(Self::Class));
        options
    }

    /// The value in the form.
    #[must_use]
    pub fn value(&self) -> String {
        match self {
            Self::Number => "number".to_owned(),
            Self::Ability(ability) => ability_label(*ability).to_ascii_lowercase(),
            Self::Proficiency => "proficiency".to_owned(),
            Self::Level => "level".to_owned(),
            Self::Class(class) => format!("{CLASS_PREFIX}{class}"),
        }
    }

    /// Reads a value of the form.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if let Some(class) = value.strip_prefix(CLASS_PREFIX) {
            return Some(Self::Class(class.to_owned()));
        }
        Self::options(&[])
            .into_iter()
            .find(|option| option.value() == value)
    }

    /// What the form calls it.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Number => "A number".to_owned(),
            Self::Ability(ability) => format!("{} modifier", ability_label(*ability)),
            Self::Proficiency => "Proficiency bonus".to_owned(),
            Self::Level => "Character level".to_owned(),
            Self::Class(class) => format!("{class} level"),
        }
    }

    fn formula(&self) -> Option<Formula> {
        match self {
            Self::Number => None,
            Self::Ability(ability) => Some(Formula::ability_mod(*ability)),
            Self::Proficiency => Some(Formula::proficiency_bonus()),
            Self::Level => Some(Formula::Expr(FormulaExpr::Level)),
            Self::Class(class) => Some(Formula::Expr(FormulaExpr::ClassLevel {
                class: class.clone(),
            })),
        }
    }

    fn read(formula: &Formula) -> Option<Self> {
        match formula {
            Formula::Expr(FormulaExpr::AbilityMod { ability }) => Some(Self::Ability(*ability)),
            Formula::Expr(FormulaExpr::ProficiencyBonus) => Some(Self::Proficiency),
            Formula::Expr(FormulaExpr::Level) => Some(Self::Level),
            Formula::Expr(FormulaExpr::ClassLevel { class }) => Some(Self::Class(class.clone())),
            Formula::Const(_) | Formula::Expr(_) => None,
        }
    }
}

fn ability_label(ability: Ability) -> &'static str {
    ABILITIES
        .iter()
        .find(|(known, _)| *known == ability)
        .map_or("", |(_, label)| *label)
}

/// The names of the classes on a sheet, each once.
#[must_use]
pub fn class_names(levels: &[ClassLevel]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(levels.len());
    for level in levels {
        let name = match &level.class {
            RefOrText::Ref(class) => &class.name,
            RefOrText::Text(class) => class,
        };
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// A maximum as it is entered: a number, or `times` a value of the sheet `plus`
/// a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaxDraft {
    /// What it is counted from.
    pub base: MaxBase,
    /// The written number, for [`MaxBase::Number`].
    pub number: String,
    /// How many times the value of the sheet counts.
    pub times: String,
    /// What is added to it.
    pub plus: String,
}

impl Default for MaxDraft {
    #[inline]
    fn default() -> Self {
        Self {
            base: MaxBase::Number,
            number: "1".to_owned(),
            times: "1".to_owned(),
            plus: "0".to_owned(),
        }
    }
}

impl MaxDraft {
    /// The formula to store.
    ///
    /// # Errors
    ///
    /// A display message when a number is not one or out of range.
    pub fn formula(&self) -> Result<Formula, String> {
        let Some(mut formula) = self.base.formula() else {
            return parse_resource_max(&self.number).map(Formula::Const);
        };
        let times = parse_number(&self.times, "times", 1, 100)?;
        let plus = parse_number(&self.plus, "plus", -100, 100)?;
        if times != 1 {
            formula = Formula::Expr(FormulaExpr::Mul {
                lhs: Box::new(Formula::Const(times)),
                rhs: Box::new(formula),
            });
        }
        if plus != 0 {
            formula = Formula::Expr(FormulaExpr::Add {
                lhs: Box::new(formula),
                rhs: Box::new(Formula::Const(plus)),
            });
        }
        if matches!(self.base, MaxBase::Ability(_)) {
            formula = Formula::Expr(FormulaExpr::Max {
                lhs: Box::new(formula),
                rhs: Box::new(Formula::Const(1)),
            });
        }
        Ok(formula)
    }

    /// Reads a stored maximum; `None` for a formula this form cannot show in
    /// full, which must not be replaced by accident.
    #[must_use]
    pub fn read(stored: &Formula) -> Option<Self> {
        if let Formula::Const(number) = stored {
            return Some(Self {
                number: number.to_string(),
                ..Self::default()
            });
        }
        let mut draft = Self::default();
        let mut rest = stored;
        if let Formula::Expr(FormulaExpr::Max { lhs, .. }) = rest {
            rest = lhs;
        }
        if let Formula::Expr(FormulaExpr::Add { lhs, rhs }) = rest
            && let Formula::Const(plus) = **rhs
        {
            draft.plus = plus.to_string();
            rest = lhs;
        }
        if let Formula::Expr(FormulaExpr::Mul { lhs, rhs }) = rest
            && let Formula::Const(times) = **lhs
        {
            draft.times = times.to_string();
            rest = rhs;
        }
        draft.base = MaxBase::read(rest)?;
        (draft.formula().as_ref() == Ok(stored)).then_some(draft)
    }
}

/// The form for a new thing with uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsesDraft {
    /// Its name.
    pub name: String,
    /// How often it can be used.
    pub max: MaxDraft,
    /// What gives the uses back.
    pub recharge: Recharge,
}

impl Default for UsesDraft {
    #[inline]
    fn default() -> Self {
        Self {
            name: String::new(),
            max: MaxDraft::default(),
            recharge: Recharge::Long,
        }
    }
}

impl UsesDraft {
    /// Adds the tracker to `entity`, with every use left.
    ///
    /// # Errors
    ///
    /// A display message when the name is missing or a number is not valid.
    pub fn add_command(&self, entity: EntityId) -> Result<CommandDto, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("the tracker needs a name".to_owned());
        }
        Ok(CommandDto::AddResource {
            entity,
            name: name.to_owned(),
            kind: ResourceKind::Feature,
            max: self.max.formula()?,
            current: None,
            recharge: self.recharge,
            expected_rev: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{ClassLevelId, ContentRef, RefId};

    use super::*;

    fn draft(base: MaxBase, times: &str, plus: &str) -> MaxDraft {
        MaxDraft {
            base,
            times: times.to_owned(),
            plus: plus.to_owned(),
            ..MaxDraft::default()
        }
    }

    #[test]
    fn a_maximum_reads_back_as_it_was_entered() {
        let charisma = MaxBase::Ability(Ability::Charisma);
        let paladin = MaxBase::Class("Paladin".to_owned());
        for entered in [
            MaxDraft::default(),
            draft(charisma.clone(), "1", "0"),
            draft(charisma, "1", "1"),
            draft(MaxBase::Proficiency, "2", "0"),
            draft(MaxBase::Level, "2", "-3"),
            draft(paladin, "5", "0"),
        ] {
            let formula = entered.formula().expect("the numbers are valid");
            assert_eq!(MaxDraft::read(&formula), Some(entered));
        }
    }

    #[test]
    fn an_ability_gives_at_least_one_use() {
        let formula = draft(MaxBase::Ability(Ability::Charisma), "1", "0").formula();

        let expected = Formula::Expr(FormulaExpr::Max {
            lhs: Box::new(Formula::ability_mod(Ability::Charisma)),
            rhs: Box::new(Formula::Const(1)),
        });
        assert_eq!(formula, Ok(expected));
        assert_eq!(
            draft(MaxBase::Proficiency, "1", "0").formula(),
            Ok(Formula::proficiency_bonus())
        );
    }

    #[test]
    fn a_formula_from_elsewhere_is_not_shown_as_something_else() {
        let half_level = Formula::Expr(FormulaExpr::FloorDiv {
            lhs: Box::new(Formula::Expr(FormulaExpr::Level)),
            rhs: Box::new(Formula::Const(2)),
        });
        let at_least_two = Formula::Expr(FormulaExpr::Max {
            lhs: Box::new(Formula::ability_mod(Ability::Wisdom)),
            rhs: Box::new(Formula::Const(2)),
        });

        assert_eq!(MaxDraft::read(&half_level), None);
        assert_eq!(MaxDraft::read(&at_least_two), None);
        assert_eq!(
            MaxDraft::read(&Formula::ability_mod(Ability::Wisdom)),
            None,
            "saving it would add the minimum"
        );
    }

    #[test]
    fn numbers_out_of_range_are_refused() {
        for refused in [
            draft(MaxBase::Level, "0", "0"),
            draft(MaxBase::Level, "x", "0"),
            draft(MaxBase::Level, "1", "101"),
            MaxDraft {
                number: "-1".to_owned(),
                ..MaxDraft::default()
            },
        ] {
            assert!(refused.formula().is_err(), "{refused:?}");
        }
    }

    #[test]
    fn every_option_reads_back_from_its_form_value() {
        let options = MaxBase::options(&["Blood Hunter".to_owned()]);

        assert_eq!(options.len(), 10);
        for option in &options {
            assert_eq!(MaxBase::parse(&option.value()).as_ref(), Some(option));
        }
        let labels: Vec<_> = options.iter().map(MaxBase::label).collect();
        assert_eq!(labels[6], "CHA modifier");
        assert_eq!(labels[9], "Blood Hunter level");
        assert_eq!(MaxBase::parse("luck"), None);
    }

    #[test]
    fn a_class_is_named_once() {
        let level = |class| ClassLevel {
            id: ClassLevelId::new(),
            class,
            level: 1,
            subclass: None,
            hit_die: None,
            caster: None,
        };
        let bard = || {
            RefOrText::Ref(ContentRef {
                id: RefId::parse("srd2014:class/bard").expect("a literal reference"),
                name: "Bard".to_owned(),
            })
        };
        let seer = RefOrText::Text("Seer".to_owned());

        let names = class_names(&[level(bard()), level(seer), level(bard())]);

        assert_eq!(names, ["Bard", "Seer"]);
    }

    #[test]
    fn a_new_tracker_starts_full_and_needs_a_name() {
        let entity = EntityId::new();
        let mut uses = UsesDraft::default();
        assert!(uses.add_command(entity).is_err());

        uses.name = " Bardic Inspiration ".to_owned();
        uses.max = draft(MaxBase::Level, "1", "0");

        assert_eq!(
            uses.add_command(entity),
            Ok(CommandDto::AddResource {
                entity,
                name: "Bardic Inspiration".to_owned(),
                kind: ResourceKind::Feature,
                max: Formula::Expr(FormulaExpr::Level),
                current: None,
                recharge: Recharge::Long,
                expected_rev: None,
            })
        );
    }
}
