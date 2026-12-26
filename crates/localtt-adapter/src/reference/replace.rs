//! Which entry stands in for another one (`docs/packs.md`).

use std::collections::{BTreeMap, BTreeSet};

use localtt_core::types::RefId;

/// Settles who replaces what.
///
/// `claims` holds each replaced id with the entries that claim it, and `order`
/// the pack names from most to least important. A pack that is not in `order`
/// comes after, by name. Returns the last entry of each chain; what a person
/// should fix goes into `notes`.
pub(crate) fn settle(
    claims: &BTreeMap<RefId, Vec<RefId>>,
    order: &[String],
    notes: &mut Vec<String>,
) -> BTreeMap<RefId, RefId> {
    let next: BTreeMap<&RefId, &RefId> = claims
        .iter()
        .filter_map(|(target, by)| Some((target, winner(target, by, order, notes)?)))
        .collect();
    let mut circles = BTreeSet::new();
    let mut settled = BTreeMap::new();
    for target in next.keys().copied() {
        match follow(target, &next) {
            Ok(last) => {
                settled.insert(target.clone(), last.clone());
            }
            Err(circle) => {
                circles.insert(circle);
            }
        }
    }
    for circle in circles {
        let names: Vec<&str> = circle.iter().map(|id| id.as_str()).collect();
        notes.push(format!(
            "these entries replace each other in a circle, so none of them does: {}",
            names.join(", ")
        ));
    }
    settled
}

/// The entry that replaces `target`, when one can be named.
fn winner<'a>(
    target: &RefId,
    by: &'a [RefId],
    order: &[String],
    notes: &mut Vec<String>,
) -> Option<&'a RefId> {
    let mut packs: BTreeMap<&str, Vec<&RefId>> = BTreeMap::new();
    for id in by {
        packs.entry(id.namespace()).or_default().push(id);
    }
    packs.retain(|pack, ids| {
        let single = ids.len() == 1;
        if !single {
            notes.push(format!(
                "{pack} replaces {target} more than once, so it does not replace it at all"
            ));
        }
        single
    });
    let place = |pack: &str| order.iter().position(|name| name == pack);
    let first = packs
        .keys()
        .copied()
        .min_by_key(|pack| (place(pack).unwrap_or(usize::MAX), *pack))?;
    if packs.len() > 1 && place(first).is_none() {
        let names: Vec<&str> = packs.keys().copied().collect();
        notes.push(format!(
            "{} each replace {target}; {first} wins. Name the one you want first in order.toml",
            names.join(" and ")
        ));
    }
    packs.get(first).and_then(|ids| ids.first().copied())
}

/// The last entry in the chain from `target`, or the circle it runs into.
fn follow<'a>(
    target: &'a RefId,
    next: &BTreeMap<&'a RefId, &'a RefId>,
) -> Result<&'a RefId, BTreeSet<&'a RefId>> {
    let mut seen = vec![target];
    let mut last = target;
    while let Some(after) = next.get(last) {
        if let Some(start) = seen.iter().position(|id| id == after) {
            return Err(seen.split_off(start).into_iter().collect());
        }
        seen.push(after);
        last = after;
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRD: &str = "srd2014:item/ring";
    const HOME: &str = "pack.home:item/ring";
    const TOME: &str = "pack.tome:item/ring";

    fn id(raw: &str) -> RefId {
        RefId::parse(raw).expect("a literal id")
    }

    /// Settles `(replaced, by)` pairs and returns what stands in for the SRD ring.
    fn ring(claims: &[(&str, &str)], order: &[&str]) -> (Option<String>, Vec<String>) {
        let mut table: BTreeMap<RefId, Vec<RefId>> = BTreeMap::new();
        for (target, by) in claims {
            table.entry(id(target)).or_default().push(id(by));
        }
        let order: Vec<String> = order.iter().map(|name| (*name).to_owned()).collect();
        let mut notes = Vec::new();
        let settled = settle(&table, &order, &mut notes);
        (settled.get(&id(SRD)).map(ToString::to_string), notes)
    }

    #[test]
    fn a_single_claim_wins_silently() {
        assert_eq!(ring(&[(SRD, HOME)], &[]), (Some(HOME.to_owned()), vec![]));
    }

    #[test]
    fn the_order_decides_between_packs_without_a_note() {
        let claims = [(SRD, HOME), (SRD, TOME)];

        assert_eq!(
            ring(&claims, &["pack.tome"]),
            (Some(TOME.to_owned()), vec![])
        );
        assert_eq!(
            ring(&claims, &["pack.home", "pack.tome"]),
            (Some(HOME.to_owned()), vec![])
        );
    }

    #[test]
    fn packs_without_an_order_go_by_name_and_are_noted() {
        let (winner, notes) = ring(&[(SRD, TOME), (SRD, HOME)], &["pack.other"]);

        assert_eq!(winner.as_deref(), Some(HOME));
        assert_eq!(notes.len(), 1);
        assert!(
            notes[0].contains("pack.home and pack.tome") && notes[0].contains("pack.home wins"),
            "{notes:?}"
        );
    }

    #[test]
    fn a_pack_that_claims_twice_loses_its_claim() {
        let twice = [(SRD, HOME), (SRD, "pack.home:item/other-ring")];
        let (winner, notes) = ring(&twice, &["pack.home"]);
        assert_eq!(winner, None);
        assert_eq!(notes.len(), 1);

        let (winner, _) = ring(&[twice[0], twice[1], (SRD, TOME)], &["pack.home"]);
        assert_eq!(winner.as_deref(), Some(TOME), "another pack still counts");
    }

    #[test]
    fn a_chain_ends_at_its_last_entry() {
        assert_eq!(
            ring(&[(SRD, TOME), (TOME, HOME)], &[]),
            (Some(HOME.to_owned()), vec![])
        );
    }

    #[test]
    fn a_circle_is_noted_once_and_replaces_nothing() {
        let (winner, notes) = ring(&[(SRD, TOME), (TOME, HOME), (HOME, TOME)], &[]);

        assert_eq!(winner, None);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(!notes[0].contains(SRD), "{notes:?}");
    }
}
