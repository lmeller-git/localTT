//! Spell slots, hit dice and other uses as rows of boxes.
//!
//! The class tables say how many slots and hit dice a sheet has. A tracker is
//! stored only once a box is spent; until then the row is simply full. Other
//! uses are always stored.

use localtt_core::types::{EntityId, Formula, Recharge, Resource, ResourceKind};
use localtt_protocol::{CommandDto, SheetViewDto};

/// The most boxes one row draws.
const MAX_BOXES: i32 = 20;

/// One row of boxes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackerLine {
    /// Orders the rows and names each one: its rank, then its place among rows
    /// of the same kind.
    pub key: (i32, usize),
    /// What the row counts.
    pub kind: ResourceKind,
    /// The stored tracker; `None` while nothing was spent.
    pub tracker: Option<Resource>,
    /// How many boxes there are, unless the stored formula cannot be read.
    pub maximum: Option<i32>,
}

impl TrackerLine {
    /// The unspent count.
    #[must_use]
    pub fn current(&self) -> i32 {
        self.tracker
            .as_ref()
            .map(|tracker| tracker.current)
            .or(self.maximum)
            .unwrap_or_default()
    }

    /// The boxes of the row; `true` is filled, meaning still available.
    #[must_use]
    pub fn boxes(&self) -> Vec<bool> {
        let current = self.current();
        let count = self.maximum.unwrap_or(current).clamp(0, MAX_BOXES);
        (0..count).map(|index| index < current).collect()
    }

    /// The row's name on the sheet.
    #[must_use]
    pub fn label(&self) -> String {
        match self.kind {
            ResourceKind::SpellSlot { level } => format!("Level {level}"),
            ResourceKind::PactSlot => "Pact magic".to_owned(),
            ResourceKind::HitDie { sides } => format!("d{sides}"),
            ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => self
                .tracker
                .as_ref()
                .map(|tracker| tracker.name.clone())
                .unwrap_or_default(),
        }
    }

    /// A stable name of the row's kind for the page, such as `spell-1`.
    #[must_use]
    pub fn slug(&self) -> String {
        match self.kind {
            ResourceKind::SpellSlot { level } => format!("spell-{level}"),
            ResourceKind::PactSlot => "pact".to_owned(),
            ResourceKind::HitDie { sides } => format!("hit-{sides}"),
            ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => "other".to_owned(),
        }
    }

    /// Spends one. The first box spent starts the tracker.
    #[must_use]
    pub fn spend(&self, entity: EntityId) -> CommandDto {
        match &self.tracker {
            Some(tracker) => CommandDto::SpendResource {
                entity,
                resource: tracker.id,
                amount: 1,
                expected_rev: None,
            },
            None => self.start(entity, self.current() - 1),
        }
    }

    /// Stores a tracker for this row with `current` left.
    #[must_use]
    pub fn start(&self, entity: EntityId, current: i32) -> CommandDto {
        let (name, recharge) = match self.kind {
            ResourceKind::SpellSlot { level } => (format!("Level {level} slots"), Recharge::Long),
            ResourceKind::PactSlot => ("Pact slots".to_owned(), Recharge::Short),
            ResourceKind::HitDie { sides } => (format!("Hit dice (d{sides})"), Recharge::Long),
            ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => {
                (self.label(), Recharge::Manual)
            }
        };
        CommandDto::AddResource {
            entity,
            name,
            kind: self.kind,
            max: Formula::Const(self.maximum.unwrap_or(current)),
            current: Some(current),
            recharge,
            expected_rev: None,
        }
    }
}

/// The spell slots of a sheet in level order, pact magic last.
#[must_use]
pub fn slot_lines(resources: &[Resource], sheet: Option<&SheetViewDto>) -> Vec<TrackerLine> {
    let mut granted = Vec::new();
    if let Some(sheet) = sheet {
        let slots = &sheet.sheet.slots;
        granted.extend(slots.spell.iter().map(|(level, count)| {
            let level = i32::from(*level);
            (ResourceKind::SpellSlot { level }, *count)
        }));
        granted.extend(slots.pact.map(|pact| (ResourceKind::PactSlot, pact.count)));
    }
    lines(resources, sheet, &granted, |kind| match kind {
        ResourceKind::SpellSlot { level } => Some(level),
        ResourceKind::PactSlot => Some(i32::MAX),
        _ => None,
    })
}

/// The hit dice of a sheet, smallest die first.
#[must_use]
pub fn hit_die_lines(resources: &[Resource], sheet: Option<&SheetViewDto>) -> Vec<TrackerLine> {
    let granted = sheet.map_or_else(Vec::new, |sheet| {
        sheet
            .sheet
            .hit_dice
            .iter()
            .map(|(sides, count)| {
                let sides = i32::from(*sides);
                (ResourceKind::HitDie { sides }, *count)
            })
            .collect()
    });
    lines(resources, sheet, &granted, |kind| match kind {
        ResourceKind::HitDie { sides } => Some(sides),
        _ => None,
    })
}

/// Everything else with a number of uses, in the order it was added.
#[must_use]
pub fn use_lines(resources: &[Resource], sheet: Option<&SheetViewDto>) -> Vec<TrackerLine> {
    lines(resources, sheet, &[], |kind| match kind {
        ResourceKind::Feature | ResourceKind::Item | ResourceKind::Other => Some(0),
        ResourceKind::SpellSlot { .. } | ResourceKind::PactSlot | ResourceKind::HitDie { .. } => {
            None
        }
    })
}

/// The stored trackers `rank` accepts, plus a full row for every granted kind
/// without one.
fn lines(
    resources: &[Resource],
    sheet: Option<&SheetViewDto>,
    granted: &[(ResourceKind, i32)],
    rank: impl Fn(ResourceKind) -> Option<i32>,
) -> Vec<TrackerLine> {
    let mut lines = resources
        .iter()
        .filter_map(|resource| {
            Some(TrackerLine {
                key: (rank(resource.kind)?, 0),
                kind: resource.kind,
                tracker: Some(resource.clone()),
                maximum: resource_max(resource, sheet),
            })
        })
        .collect::<Vec<_>>();
    for (kind, count) in granted {
        if !lines.iter().any(|line| line.kind == *kind) {
            lines.extend(rank(*kind).map(|rank| TrackerLine {
                key: (rank, 0),
                kind: *kind,
                tracker: None,
                maximum: Some(*count),
            }));
        }
    }
    lines.sort_by_key(|line| line.key.0);
    for index in 1..lines.len() {
        if lines[index].key.0 == lines[index - 1].key.0 {
            lines[index].key.1 = lines[index - 1].key.1 + 1;
        }
    }
    lines
}

/// The maximum of a stored resource: the derived one, else its constant.
#[must_use]
pub fn resource_max(resource: &Resource, sheet: Option<&SheetViewDto>) -> Option<i32> {
    sheet
        .and_then(|sheet| sheet.sheet.resources.get(&resource.id))
        .and_then(|derived| derived.max)
        .or(match &resource.max {
            Formula::Const(max) => Some(*max),
            Formula::Expr(_) => None,
        })
}

#[cfg(test)]
mod tests {
    use localtt_core::types::ResourceId;
    use localtt_protocol::DerivedResourceDto;

    use super::*;

    fn wizard() -> SheetViewDto {
        serde_json::from_value(serde_json::json!({
            "entity": EntityId::new(),
            "rev": 1,
            "sheet": {
                "values": {},
                "resources": {},
                "slots": { "spell": { "1": 4, "2": 3 }, "pact": { "level": 1, "count": 2 } },
                "hit_dice": { "6": 5 },
                "warnings": [],
                "attacks": [],
            },
        }))
        .expect("the sheet parses")
    }

    fn slot(level: i32, max: i32, current: i32) -> Resource {
        Resource {
            id: ResourceId::new(),
            name: "slots".to_owned(),
            kind: ResourceKind::SpellSlot { level },
            max: Formula::Const(max),
            current,
            recharge: Recharge::Long,
        }
    }

    #[test]
    fn granted_slots_are_full_rows_in_order_until_one_is_spent() {
        let sheet = wizard();
        let labels = |lines: &[TrackerLine]| {
            lines
                .iter()
                .map(|line| format!("{} {}", line.label(), line.current()))
                .collect::<Vec<_>>()
        };

        let untouched = slot_lines(&[], Some(&sheet));
        assert_eq!(
            labels(&untouched),
            ["Level 1 4", "Level 2 3", "Pact magic 2"]
        );

        // A tracker takes the place of its row, so nothing jumps.
        let spent = slot_lines(&[slot(2, 3, 1)], Some(&sheet));
        assert_eq!(labels(&spent), ["Level 1 4", "Level 2 1", "Pact magic 2"]);
        assert_eq!(spent[1].boxes(), [true, false, false]);
        assert_eq!(spent[1].key, untouched[1].key);
    }

    #[test]
    fn two_trackers_of_one_level_keep_separate_keys() {
        let lines = slot_lines(&[slot(1, 4, 4), slot(1, 1, 1)], None);
        assert_eq!(lines.len(), 2);
        assert_ne!(lines[0].key, lines[1].key);
    }

    #[test]
    fn uses_are_rows_of_their_own_with_the_calculated_maximum() {
        let uses = |name: &str| Resource {
            name: name.to_owned(),
            kind: ResourceKind::Feature,
            max: Formula::proficiency_bonus(),
            ..slot(1, 0, 1)
        };
        let stored = [uses("Ki"), slot(1, 4, 4), uses("Luck")];
        let mut sheet = wizard();
        let derived = DerivedResourceDto {
            max: Some(3),
            breakdown: Vec::new(),
        };
        sheet.sheet.resources.insert(stored[0].id, derived);

        let lines = use_lines(&stored, Some(&sheet));

        let labels: Vec<_> = lines.iter().map(TrackerLine::label).collect();
        assert_eq!(labels, ["Ki", "Luck"]);
        assert_eq!(lines[0].boxes(), [true, false, false]);
        assert_eq!(lines[1].maximum, None, "nothing calculated it");
        assert_ne!(lines[0].key, lines[1].key);
    }

    #[test]
    fn the_first_spent_box_starts_the_tracker() {
        let entity = EntityId::new();
        let lines = hit_die_lines(&[], Some(&wizard()));
        let CommandDto::AddResource {
            kind, max, current, ..
        } = lines[0].spend(entity)
        else {
            panic!("a new tracker");
        };
        assert_eq!(kind, ResourceKind::HitDie { sides: 6 });
        assert_eq!((max, current), (Formula::Const(5), Some(4)));

        let stored = slot(1, 4, 3);
        let id = stored.id;
        let line = &slot_lines(&[stored], None)[0];
        assert!(matches!(
            line.spend(entity),
            CommandDto::SpendResource { resource, amount: 1, .. } if resource == id
        ));
    }

    #[test]
    fn an_overspent_tracker_has_only_empty_boxes() {
        let line = &slot_lines(&[slot(1, 2, -1)], None)[0];
        assert_eq!(line.boxes(), [false, false]);
    }
}
