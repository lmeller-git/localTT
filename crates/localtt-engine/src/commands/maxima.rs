//! What a tracked resource refills to, also when its maximum is calculated
//! from the sheet, such as "as often as your Charisma modifier".

use std::collections::BTreeMap;

use localtt_core::types::{CampaignTime, EntityId, Formula, Resource, ResourceId, StatblockEntity};

use crate::{
    content::{ReferenceSource, materialize_content},
    error::{ElementRef, EngineError, Warning, WarningCode},
    rules::{self, RulesContext},
};

/// The maxima of the resources on one sheet, as the sheet shows them.
pub(super) struct Maxima {
    calculated: BTreeMap<ResourceId, i32>,
}

impl Maxima {
    /// Calculates the maxima that are formulas; without one there is nothing
    /// to derive.
    ///
    /// # Errors
    ///
    /// [`EngineError::Content`] when the reference source fails.
    pub(super) fn read(
        statblock: &StatblockEntity,
        now: CampaignTime,
        reference: &dyn ReferenceSource,
    ) -> Result<Self, EngineError> {
        let any = statblock
            .body
            .resources
            .iter()
            .any(|resource| matches!(resource.max, Formula::Expr(_)));
        if !any {
            return Ok(Self {
                calculated: BTreeMap::new(),
            });
        }
        let content = materialize_content(statblock, reference)?;
        let context = RulesContext {
            now,
            content: &content,
        };
        let calculated = rules::derive(statblock, &context)
            .resources
            .into_iter()
            .filter_map(|(id, resource)| Some((id, resource.max?.max(0))))
            .collect();
        Ok(Self { calculated })
    }

    /// The maximum of `resource`; `None` when its formula has no value, such
    /// as a division by zero.
    pub(super) fn of(&self, resource: &Resource) -> Option<i32> {
        match resource.max {
            Formula::Const(max) => Some(max),
            Formula::Expr(_) => self.calculated.get(&resource.id).copied(),
        }
    }
}

/// Says that a resource was left alone because its maximum has no value.
pub(super) fn no_maximum(entity: EntityId, resource: &Resource, outcome: &str) -> Warning {
    Warning {
        code: WarningCode::FormulaUnevaluated,
        message: format!(
            "{} {outcome}: its maximum cannot be calculated",
            resource.name
        ),
        entity: Some(entity),
        element: Some(ElementRef::Resource(resource.id)),
    }
}
