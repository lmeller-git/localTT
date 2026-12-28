//! Reading the form fields and attached files of a PDF.
//!
//! A file comes from a player, so nothing in it is trusted: the library limits
//! nesting and reference chains, and a limit applies to what a stream may unpack
//! to.

use localtt_engine::import::FormFields;
use lopdf::{Dictionary, Document, LoadOptions, Object, Stream, decode_text_string};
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

impl From<lopdf::Error> for PdfFault {
    #[inline]
    fn from(error: lopdf::Error) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

/// A PDF that was opened for reading.
#[derive(Clone, Debug)]
pub struct PdfFile(Document);

impl PdfFile {
    /// Opens a PDF.
    ///
    /// # Errors
    ///
    /// [`PdfFault`] when the bytes are not a PDF, or one that is damaged or
    /// locked with a password.
    #[inline]
    pub fn read(pdf: &[u8]) -> Result<Self, PdfFault> {
        let options = LoadOptions::with_max_decompressed_size(MAX_UNPACKED);
        Ok(Self(Document::load_mem_with_options(pdf, options)?))
    }

    /// What is filled in on the form. A PDF without a form has no fields.
    #[must_use]
    #[inline]
    pub fn form_fields(&self) -> FormFields {
        let mut fields = FormFields::default();
        for object in self.0.objects.values() {
            if let Ok(field) = object.as_dict() {
                read_field(&self.0, field, &mut fields);
            }
        }
        fields
    }

    /// The contents of every attached file called `name`.
    ///
    /// The whole document is searched and not only its list of attachments,
    /// because programs that merge or rewrite files do not always keep the list.
    ///
    /// # Errors
    ///
    /// [`PdfFault`] when one cannot be unpacked, or is larger than `limit`.
    pub(crate) fn attachments(&self, name: &str, limit: usize) -> Result<Vec<Vec<u8>>, PdfFault> {
        let mut streams = Vec::new();
        for object in self.0.objects.values() {
            find_attachments(&self.0, object, name, &mut streams);
        }
        let unpacked = streams
            .into_iter()
            .map(|stream| stream.get_plain_content_with_limit(limit));
        Ok(unpacked.collect::<Result<_, _>>()?)
    }
}

/// Reads what is filled in on the form in `pdf`.
///
/// # Errors
///
/// As [`PdfFile::read`].
#[inline]
pub fn form_fields(pdf: &[u8]) -> Result<FormFields, PdfFault> {
    Ok(PdfFile::read(pdf)?.form_fields())
}

/// Collects the attached files called `name` that are described in `object`.
/// The library limits how deep objects nest.
fn find_attachments<'a>(
    document: &'a Document,
    object: &'a Object,
    name: &str,
    found: &mut Vec<&'a Stream>,
) {
    match object {
        Object::Array(items) => {
            for item in items {
                find_attachments(document, item, name, found);
            }
        }
        Object::Dictionary(entries) => {
            found.extend(attachment(document, entries, name));
            for (_, entry) in entries {
                find_attachments(document, entry, name, found);
            }
        }
        // Whatever a reference points to is visited on its own.
        Object::Reference(_)
        | Object::Stream(_)
        | Object::Null
        | Object::Boolean(_)
        | Object::Integer(_)
        | Object::Real(_)
        | Object::Name(_)
        | Object::String(..) => {}
    }
}

/// The attached file that `entries` describe, if it is called `name`.
fn attachment<'a>(
    document: &'a Document,
    entries: &'a Dictionary,
    name: &str,
) -> Option<&'a Stream> {
    let called = |key| {
        let title = entries.get_deref(key, document).ok();
        title
            .and_then(|title| decode_text_string(title).ok())
            .as_deref()
            == Some(name)
    };
    if !called(b"UF") && !called(b"F") {
        return None;
    }
    let files = entries.get_deref(b"EF", document).ok()?.as_dict().ok()?;
    let file = files
        .get_deref(b"F", document)
        .or_else(|_| files.get_deref(b"UF", document));
    file.ok()?.as_stream().ok()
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

/// PDFs for tests: the official form without its looks, and merged files.
#[cfg(any(test, feature = "testing"))]
pub mod sample {
    use lopdf::{Document, Object, Stream, dictionary, text_string};

    /// A PDF without pages, and with `data` attached as `name`.
    ///
    /// # Panics
    ///
    /// When the PDF cannot be written, which only a full memory can cause.
    #[must_use]
    #[inline]
    pub fn with_attachment(name: &str, data: Vec<u8>) -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let file = document.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, data));
        let attached = document.add_object(dictionary! {
            "Type" => "Filespec",
            "F" => text_string(name),
            "UF" => text_string(name),
            "EF" => dictionary! { "F" => file },
        });
        let pages = document.add_object(dictionary! {
            "Type" => "Pages",
            "Kids" => Vec::<Object>::new(),
            "Count" => 0,
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages,
            "Names" => dictionary! {
                "EmbeddedFiles" => dictionary! {
                    "Names" => vec![text_string(name), attached.into()],
                },
            },
        });
        document.trailer.set("Root", catalog);
        document.compress();
        let mut bytes = Vec::new();
        document
            .save_to(&mut bytes)
            .expect("writing to memory works");
        bytes
    }

    /// The objects of all `files` in one, with the pages of the first. The list
    /// of attachments is lost, as with some programs.
    ///
    /// # Panics
    ///
    /// When one of the files is not a PDF.
    #[must_use]
    #[inline]
    pub fn merged(files: &[&[u8]]) -> Vec<u8> {
        let mut merged = Document::with_version("1.7");
        for bytes in files {
            let mut file = Document::load_mem(bytes).expect("the file is a PDF");
            file.renumber_objects_with(merged.max_id + 1);
            merged.max_id = file.max_id;
            if merged.trailer.get(b"Root").is_err() {
                let root = file.catalog_mut().expect("a PDF has a catalog");
                root.remove(b"Names");
                merged.trailer = file.trailer;
            }
            merged.objects.extend(file.objects);
        }
        let mut bytes = Vec::new();
        merged.save_to(&mut bytes).expect("writing to memory works");
        bytes
    }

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
    use super::{
        sample::{character_sheet, with_attachment},
        *,
    };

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
    fn an_attached_file_is_found_by_name_and_limited() {
        let pdf = with_attachment("data.json", vec![b'x'; 5_000]);
        assert!(pdf.len() < 4_000, "the data is packed");
        let file = PdfFile::read(&pdf).expect("this is a PDF");

        assert_eq!(
            file.attachments("data.json", 5_000),
            Ok(vec![vec![b'x'; 5_000]])
        );
        assert_eq!(file.attachments("other.json", 5_000), Ok(Vec::new()));
        assert!(file.attachments("data.json", 4_999).is_err());
        assert_eq!(file.form_fields(), FormFields::default());
        for end in (0..pdf.len()).step_by(37) {
            if let Ok(file) = PdfFile::read(&pdf[..end]) {
                let _ = file.attachments("data.json", 5_000);
            }
        }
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
