//! What is left to do by hand after a sheet was read from a PDF.

use localtt_core::types::{EntityId, Formula, OverrideValue, Resource};
use localtt_protocol::{CommandDto, FindingDto, ImportedSheetDto, SheetCheckDto, UnreadDto};

use crate::{check::stat_number, trackers::TrackerLine};

/// The list above a new sheet, until its reader is done with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportNotes {
    /// The boxes that were not understood.
    pub unread: Vec<UnreadDto>,
    /// How the written numbers compare with the rules.
    pub check: SheetCheckDto,
}

impl ImportNotes {
    /// Takes the notes of an imported sheet.
    #[must_use]
    pub fn of(imported: &ImportedSheetDto) -> Self {
        Self {
            unread: imported.unread.clone(),
            check: imported.check.clone(),
        }
    }

    /// Takes a finding off the list once it is settled.
    pub fn settle(&mut self, finding: &FindingDto) {
        self.check.findings.retain(|known| known != finding);
    }
}

/// One box that was not understood, with what is written in it.
#[must_use]
pub fn unread_text(unread: &UnreadDto) -> String {
    let UnreadDto { label, text } = unread;
    if text.is_empty() {
        format!("{label}: empty")
    } else {
        format!("{label}: {text}")
    }
}

/// The written number, for a finding where the sheet shows the calculated one.
#[must_use]
pub fn keepable(finding: &FindingDto) -> Option<String> {
    match finding {
        FindingDto::Value { stat, written, .. } => Some(stat_number(stat, *written)),
        FindingDto::Tracker { written, .. } => Some(written.to_string()),
        // These are on the sheet as they were written.
        FindingDto::HitPoints { .. }
        | FindingDto::Attack { .. }
        | FindingDto::MissingSaves { .. }
        | FindingDto::ExtraSaves { .. }
        | FindingDto::Skills { .. }
        | FindingDto::Cantrips { .. }
        | FindingDto::Spells { .. }
        | FindingDto::SpellLevel { .. }
        | FindingDto::ClassSkills { .. }
        | FindingDto::Expertise { .. }
        | FindingDto::Subclass { .. }
        | FindingDto::Choice { .. }
        | FindingDto::OtherSpells { .. } => None,
    }
}

/// Puts the written number on the sheet in place of the calculated one.
///
/// `resources` are the trackers the sheet has now. `None` when the finding has
/// no number to keep.
#[must_use]
pub fn keep_command(
    entity: EntityId,
    finding: &FindingDto,
    resources: &[Resource],
) -> Option<CommandDto> {
    match finding {
        FindingDto::Value { stat, written, .. } => Some(CommandDto::SetOverride {
            entity,
            stat: stat.clone(),
            value: Some(OverrideValue::Int(*written)),
            expected_rev: None,
        }),
        FindingDto::Tracker { kind, written, .. } => {
            let stored = resources.iter().find(|resource| resource.kind == *kind);
            Some(match stored {
                Some(stored) => CommandDto::EditResource {
                    entity,
                    resource: stored.id,
                    name: None,
                    max: Some(Formula::Const(*written)),
                    current: None,
                    recharge: None,
                    expected_rev: None,
                },
                None => TrackerLine {
                    key: (0, 0),
                    kind: *kind,
                    tracker: None,
                    maximum: Some(*written),
                }
                .start(entity, *written),
            })
        }
        FindingDto::HitPoints { .. }
        | FindingDto::Attack { .. }
        | FindingDto::MissingSaves { .. }
        | FindingDto::ExtraSaves { .. }
        | FindingDto::Skills { .. }
        | FindingDto::Cantrips { .. }
        | FindingDto::Spells { .. }
        | FindingDto::SpellLevel { .. }
        | FindingDto::ClassSkills { .. }
        | FindingDto::Expertise { .. }
        | FindingDto::Subclass { .. }
        | FindingDto::Choice { .. }
        | FindingDto::OtherSpells { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use localtt_core::types::{KnownStat, Recharge, ResourceId, ResourceKind, StatKey};

    use super::*;

    const SLOTS: ResourceKind = ResourceKind::SpellSlot { level: 2 };

    fn initiative() -> FindingDto {
        FindingDto::Value {
            stat: StatKey::Known(KnownStat::Initiative),
            written: 3,
            calculated: 2,
        }
    }

    fn slots() -> FindingDto {
        FindingDto::Tracker {
            kind: SLOTS,
            written: 3,
            calculated: 2,
        }
    }

    #[test]
    fn a_kept_number_becomes_an_override() {
        let entity = EntityId::new();

        assert_eq!(keepable(&initiative()).as_deref(), Some("+3"));
        assert_eq!(
            keep_command(entity, &initiative(), &[]),
            Some(CommandDto::SetOverride {
                entity,
                stat: StatKey::Known(KnownStat::Initiative),
                value: Some(OverrideValue::Int(3)),
                expected_rev: None,
            })
        );
    }

    #[test]
    fn kept_slots_start_a_full_tracker() {
        let entity = EntityId::new();

        assert_eq!(keepable(&slots()).as_deref(), Some("3"));
        assert_eq!(
            keep_command(entity, &slots(), &[]),
            Some(CommandDto::AddResource {
                entity,
                name: "Level 2 slots".to_owned(),
                kind: SLOTS,
                max: Formula::Const(3),
                current: Some(3),
                recharge: Recharge::Long,
                expected_rev: None,
            })
        );
    }

    #[test]
    fn kept_slots_leave_the_spent_ones_spent() {
        let entity = EntityId::new();
        let stored = Resource {
            id: ResourceId::new(),
            name: "Level 2 slots".to_owned(),
            kind: SLOTS,
            max: Formula::Const(2),
            current: 1,
            recharge: Recharge::Long,
        };

        let command = keep_command(entity, &slots(), std::slice::from_ref(&stored));

        assert_eq!(
            command,
            Some(CommandDto::EditResource {
                entity,
                resource: stored.id,
                name: None,
                max: Some(Formula::Const(3)),
                current: None,
                recharge: None,
                expected_rev: None,
            })
        );
    }

    #[test]
    fn a_number_that_is_already_on_the_sheet_is_not_kept_again() {
        let finding = FindingDto::HitPoints {
            written: 99,
            lowest: 12,
            highest: 30,
        };

        assert_eq!(keepable(&finding), None);
        assert_eq!(keep_command(EntityId::new(), &finding, &[]), None);
    }

    #[test]
    fn a_settled_finding_leaves_the_list() {
        let mut notes = ImportNotes {
            unread: Vec::new(),
            check: SheetCheckDto {
                findings: vec![initiative(), slots()],
                unknown_classes: Vec::new(),
            },
        };

        notes.settle(&initiative());

        assert_eq!(notes.check.findings, [slots()]);
    }

    #[test]
    fn an_unread_box_shows_what_is_in_it() {
        let unread = |text: &str| UnreadDto {
            label: "Level 1 slots".to_owned(),
            text: text.to_owned(),
        };

        assert_eq!(unread_text(&unread("3p | 2w")), "Level 1 slots: 3p | 2w");
        assert_eq!(unread_text(&unread("")), "Level 1 slots: empty");
    }
}
