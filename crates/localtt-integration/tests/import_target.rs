//! Reads filled-in character sheets against the shipped content.
//!
//! The sheets are made up, but filled in the way players do it: scores and
//! modifiers swapped, several facts in one box, a bonus that was not updated.

use std::path::PathBuf;

use localtt_adapter::{
    pdf::{form_fields, sample::character_sheet},
    reference::{IndexedSources, SHIPPED_DATA_ROOT},
};
use localtt_core::{
    builders::literal::{ref_id, stat},
    types::{InventoryItem, PlayerId, RefOrText},
};
use localtt_engine::{
    import::{ImportedSheet, read_sheet},
    rules::Finding,
};

fn read(text: &[(&str, &str)], ticked: &[&str]) -> ImportedSheet {
    let source = IndexedSources::from_dirs(&[PathBuf::from(SHIPPED_DATA_ROOT)])
        .expect("the shipped snapshot loads");
    let fields = form_fields(&character_sheet(text, ticked)).expect("the sample is a PDF");
    read_sheet(fields, PlayerId::new(), &source)
        .expect("the shipped source answers")
        .expect("the sample is the official form")
}

fn linked(class: &RefOrText, id: &str) -> bool {
    matches!(class, RefOrText::Ref(link) if link.id == ref_id(id).expect("a literal reference"))
}

#[test]
fn a_multiclass_sheet_is_filled_and_its_slips_are_found() {
    // Act
    let imported = read(
        &[
            ("CharacterName", "Brakka"),
            ("ClassLevel", "Paladin 5 | Warlock 2"),
            ("Race ", "Orc"),
            ("STR", "+2"),
            ("STRmod", "15"),
            ("DEX", "+2"),
            ("DEXmod ", "15"),
            ("CON", "+4"),
            ("CONmod", "18"),
            ("INT", "+1"),
            ("INTmod", "12"),
            ("WIS", "+2"),
            ("WISmod", "14"),
            ("CHA", "+5"),
            ("CHamod", "20"),
            ("Initiative", "+3"),
            ("Athletics", "+5"),
            ("Insight", "+5"),
            ("Intimidation", "+8"),
            ("Persuasion", "+8"),
            ("HPMax", "76"),
            ("HPCurrent", "47"),
            ("HDTotal", "5d10 + 2d8"),
            ("SpellSaveDC  2", "16"),
            ("Equipment", "holy symbol, 5 javelins,\nchain mail"),
            ("Spells 1015", "command"),
        ],
        &[
            "Check Box 21",
            "Check Box 22",
            "Check Box 26",
            "Check Box 29",
            "Check Box 30",
            "Check Box 36",
            "Check Box 251",
        ],
    );

    // Assert
    let body = &imported.sheet.body;
    assert_eq!(imported.unread, []);
    assert_eq!(imported.check.unknown_classes, Vec::<String>::new());
    assert!(linked(&body.levels[0].class, "srd2014:class/paladin"));
    assert!(linked(&body.levels[1].class, "srd2014:class/warlock"));
    assert_eq!((body.hp.max, body.hp.current), (76, 47));
    assert!(
        body.features
            .iter()
            .any(|feature| feature.name == "Divine Smite"),
        "the class brings its features"
    );
    let items: Vec<_> = body
        .inventory
        .iter()
        .map(|entry| {
            let link = matches!(entry.item, InventoryItem::Ref(_));
            (entry.known_name(), entry.qty, link)
        })
        .collect();
    assert_eq!(
        items,
        [
            ("holy symbol", 1, false),
            ("Javelin", 5, true),
            ("Chain mail", 1, true),
        ]
    );
    let spell = &body.spellcasting[0].spells[0];
    assert!(spell.reference.is_some() && spell.prepared, "{spell:?}");
    let values: Vec<_> = imported
        .check
        .findings
        .iter()
        .filter(|finding| matches!(finding, Finding::Value { .. }))
        .collect();
    assert_eq!(
        values,
        [&Finding::Value {
            stat: stat("initiative").expect("a literal stat"),
            written: 3,
            calculated: 2,
        }]
    );
}
