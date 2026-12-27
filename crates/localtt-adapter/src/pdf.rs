//! Reading the form fields of a PDF.
//!
//! The file comes from a player, so nothing in it is trusted: the library limits
//! nesting and reference chains, and a limit applies to what a stream may unpack
//! to.

use localtt_engine::import::FormFields;
use lopdf::{Dictionary, Document, LoadOptions, Object, decode_text_string};
use thiserror::Error;

/// The most bytes one compressed part of a file may unpack to. The fields of the
/// official sheet take less than one megabyte.
const MAX_UNPACKED: usize = 16 * 1024 * 1024;

/// Why a file could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("this is not a readable PDF: {reason}")]
pub struct PdfFault {
    reason: String,
}

/// Reads what is filled in on the form in `pdf`. A PDF without a form has no
/// fields.
///
/// # Errors
///
/// [`PdfFault`] when the bytes are not a PDF, or one that is damaged or locked
/// with a password.
#[inline]
pub fn form_fields(pdf: &[u8]) -> Result<FormFields, PdfFault> {
    let options = LoadOptions::with_max_decompressed_size(MAX_UNPACKED);
    let document = Document::load_mem_with_options(pdf, options).map_err(|error| PdfFault {
        reason: error.to_string(),
    })?;
    let mut fields = FormFields::default();
    for object in document.objects.values() {
        if let Ok(field) = object.as_dict() {
            read_field(&document, field, &mut fields);
        }
    }
    Ok(fields)
}

/// Adds one field, if `field` is one. A value of another kind than the field
/// counts as empty.
fn read_field(document: &Document, field: &Dictionary, fields: &mut FormFields) {
    let value = |key| field.get_deref(key, document).ok();
    let (Some(name), Some(Object::Name(kind))) = (value(b"T"), value(b"FT")) else {
        return;
    };
    let Ok(name) = decode_text_string(name) else {
        return;
    };
    match (kind.as_slice(), value(b"V")) {
        (b"Tx", text) => {
            let text = text.and_then(|text| decode_text_string(text).ok());
            fields.set_text(&name, &text.unwrap_or_default());
        }
        (b"Btn", Some(Object::Name(state))) if state != b"Off" => fields.check(&name),
        _ => {}
    }
}

/// Character sheets for tests: the official form without its looks.
#[cfg(any(test, feature = "testing"))]
pub mod sample {
    use lopdf::{Document, Object, dictionary, text_string};

    /// Field names of the official form that every sample has, spelled as there.
    const ALWAYS: [&str; 5] = [
        "CharacterName",
        "ClassLevel",
        "CHamod",
        "ProficienciesLang",
        "SpellSaveDC  2",
    ];

    /// A character sheet with these boxes filled and these circles ticked.
    ///
    /// # Panics
    ///
    /// When the PDF cannot be written, which only a full memory can cause.
    #[must_use]
    #[inline]
    pub fn character_sheet(text: &[(&str, &str)], ticked: &[&str]) -> Vec<u8> {
        let empty = ALWAYS
            .iter()
            .filter(|name| !text.iter().any(|(filled, _)| filled == *name))
            .map(|name| (*name, ""));
        let boxes = text.iter().copied().chain(empty).map(|(name, value)| {
            dictionary! {
                "Type" => "Annot",
                "Subtype" => "Widget",
                "FT" => "Tx",
                "T" => text_string(name),
                "V" => text_string(value),
            }
        });
        let circles = ticked.iter().map(|name| {
            dictionary! {
                "Type" => "Annot",
                "Subtype" => "Widget",
                "FT" => "Btn",
                "T" => text_string(name),
                "V" => "Yes",
            }
        });
        let mut document = Document::with_version("1.5");
        let fields: Vec<Object> = boxes
            .chain(circles)
            .map(|field| document.add_object(field).into())
            .collect();
        let pages = document.new_object_id();
        let page = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 603.into(), 774.into()],
            "Annots" => fields.clone(),
        });
        document.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page.into()],
                "Count" => 1,
            }
            .into(),
        );
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages,
            "AcroForm" => dictionary! { "Fields" => fields },
        });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document
            .save_to(&mut bytes)
            .expect("writing to memory works");
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::{sample::character_sheet, *};

    #[test]
    fn text_and_circles_are_read() {
        let pdf = character_sheet(
            &[("ClassLevel", "Fighter 3"), ("Backstory", "Zoë – ends")],
            &["Check Box 11"],
        );

        let mut expected = FormFields::default();
        for (name, text) in [
            ("ClassLevel", "Fighter 3"),
            ("Backstory", "Zoë – ends"),
            ("CharacterName", ""),
            ("CHamod", ""),
            ("ProficienciesLang", ""),
            ("SpellSaveDC 2", ""),
        ] {
            expected.set_text(name, text);
        }
        expected.check("Check Box 11");
        assert_eq!(form_fields(&pdf), Ok(expected));
    }

    #[test]
    fn a_circle_that_is_off_is_not_ticked() {
        let pdf = character_sheet(&[], &["Check Box 11"]);
        let off: Vec<u8> = String::from_utf8_lossy(&pdf)
            .replace("/V/Yes", "/V/Off")
            .into_bytes();
        assert_ne!(pdf, off, "the sample is written as expected");

        assert_eq!(form_fields(&off), form_fields(&character_sheet(&[], &[])));
    }

    #[test]
    fn anything_else_is_refused_without_harm() {
        let sheet = character_sheet(&[("ClassLevel", "Fighter 3")], &[]);
        let nested = format!("%PDF-1.5\n1 0 obj\n{}", "[".repeat(200_000));
        for (what, bytes) in [
            ("nothing", Vec::new()),
            ("text", b"not a PDF".to_vec()),
            ("a picture", b"\x89PNG\r\n\x1a\n".to_vec()),
            ("deep nesting", nested.into_bytes()),
        ] {
            assert!(form_fields(&bytes).is_err(), "{what}");
        }
        // Damaged files may still give some fields, but never a crash.
        for end in (0..sheet.len()).step_by(37) {
            let _ = form_fields(&sheet[..end]);
        }
    }
}
