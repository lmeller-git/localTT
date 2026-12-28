//! The rules, the free reference data and the PDF code work inside a page.

#![cfg(target_arch = "wasm32")]

use localtt_adapter::{
    character::{CharacterFile, ReadCharacter},
    pdf::PdfFile,
    reference::IndexedSources,
};
use localtt_core::{
    builders::{StatblockBuilder, literal::content_ref},
    types::{
        Abilities,
        Ability,
        CampaignTime,
        EntityId,
        EntityKind,
        PlayerId,
        RefOrText,
        SpellEntry,
        StatKey,
        StatblockEntity,
        UnixTime,
    },
};
use localtt_engine::{
    content::{ContentKind, ReferenceSource as _},
    services::detached_sheet,
};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

fn wizard() -> StatblockEntity {
    let fireball = content_ref("srd2014:spell/fireball", "Fireball").expect("a literal ref");
    let mut builder = StatblockBuilder::character();
    builder
        .abilities(Abilities {
            strength: 8,
            dexterity: 14,
            constitution: 14,
            intelligence: 18,
            wisdom: 12,
            charisma: 10,
        })
        .hp(32, 32)
        .class_level(
            RefOrText::Ref(content_ref("srd2014:class/wizard", "Wizard").expect("a literal ref")),
            5,
            None,
        )
        .spellcasting_block(
            RefOrText::Text("Wizard".to_owned()),
            Ability::Intelligence,
            vec![
                SpellEntry::new("Fireball")
                    .with_reference(fireball.id)
                    .with_level(3),
            ],
        );
    builder
        .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
        .expect("a character sheet belongs to a player character")
}

#[wasm_bindgen_test]
fn every_rule_entry_can_be_read() {
    let rules = IndexedSources::built_in().expect("the rules load");

    for kind in [ContentKind::Class, ContentKind::Spell, ContentKind::Item] {
        let entries = rules.list(kind).expect("the names read");
        assert!(!entries.is_empty(), "there is no {kind:?}");
        for summary in entries {
            let entry = rules.get(&summary.id).expect("the entry reads");
            assert!(entry.is_some(), "{} is missing", summary.id);
        }
    }
}

#[wasm_bindgen_test]
fn a_character_is_calculated_printed_and_read_back() {
    let rules = IndexedSources::built_in().expect("the rules load");
    let character = wizard();

    let sheet = detached_sheet(&character, &rules, CampaignTime::from_seconds(0))
        .expect("the sheet is calculated");
    let pdf = CharacterFile::new(character.clone(), UnixTime::from_seconds(1_750_000_000))
        .to_pdf(&rules)
        .expect("the pages are written");
    let opened = PdfFile::read(&pdf).expect("the export is a PDF");
    let read = CharacterFile::from_pdf(&opened).expect("the data is whole");

    let bonus = StatKey::parse("proficiency_bonus").expect("a literal stat");
    assert_eq!(sheet.values[&bonus].computed, Some(3));
    let ReadCharacter { file, .. } = read.expect("the PDF carries a character");
    assert_eq!(file.character(), &character);
}
