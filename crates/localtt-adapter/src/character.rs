//! One character as a file (`docs/architecture.md` section 7).
//!
//! The data is JSON inside a PDF, as an attached file. Reading takes only this
//! data, never the pages. A file comes from a player, so its size is limited and
//! every document in it runs through the schema gate.

use localtt_core::types::{CampaignId, CampaignTime, SchemaVersion, StatblockEntity, UnixTime};
use localtt_engine::{content::ReferenceSource, error::EngineError, services::detached_sheet};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::{
    load::{LoadError, load_value, value_version},
    pages::{self, Attachment, Printed},
    pdf::PdfFile,
};

/// The name of the attached file with the data.
const ATTACHMENT: &str = "localtt-character.json";

/// The most bytes the data may unpack to. A file holds at most two versions of
/// a character, and the server takes no command above one megabyte.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// A character outside its campaign, and the version a campaign knows.
///
/// Serialize-only, like [`ExportBundle`](crate::store::ExportBundle): reading
/// goes through the schema gate in [`Self::from_pdf`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CharacterFile {
    format: String,
    format_version: u32,
    exported_at: UnixTime,
    character: StatblockEntity,
    #[serde(skip_serializing_if = "Option::is_none")]
    shared: Option<Shared>,
}

/// The last version that a campaign and the holder of the file both had.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Shared {
    campaign: CampaignId,
    /// Absent when it is the character of the file itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    character: Option<StatblockEntity>,
}

/// A character file as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadCharacter {
    /// The file.
    pub file: CharacterFile,
    /// Whether a newer version wrote it. What this one does not know is gone.
    pub newer: bool,
}

/// Why the character in a file cannot be used.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum CharacterFault {
    /// The file needs a newer version of the program.
    #[error("the character needs a newer version")]
    TooNew,
    /// The data is not a character.
    #[error("the character is damaged: {reason}")]
    Damaged {
        /// Diagnostic detail.
        reason: String,
    },
    /// Files were merged, and it is not clear which character is meant.
    #[error("the file holds more than one character")]
    Several,
}

impl CharacterFault {
    fn damaged(reason: impl ToString) -> Self {
        Self::Damaged {
            reason: reason.to_string(),
        }
    }
}

impl From<LoadError> for CharacterFault {
    #[inline]
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::Schema(_) => Self::TooNew,
            LoadError::Json(_) | LoadError::Migration { .. } => Self::damaged(error),
        }
    }
}

/// The wire shape. Private, and the documents stay raw values, so that each one
/// runs the schema gate before it is parsed.
#[derive(Deserialize)]
struct FileWire {
    format: String,
    format_version: u32,
    exported_at: UnixTime,
    character: Value,
    #[serde(default)]
    shared: Option<SharedWire>,
}

#[derive(Deserialize)]
struct SharedWire {
    campaign: CampaignId,
    #[serde(default)]
    character: Option<Value>,
}

impl CharacterFile {
    /// The envelope version this build writes, independent of the
    /// `schema_version` of the character.
    pub const CURRENT_FORMAT_VERSION: u32 = 1;
    /// The format identifier.
    pub const FORMAT: &'static str = "localtt.character";

    /// A character that no campaign knows.
    #[must_use]
    #[inline]
    pub fn new(character: StatblockEntity, exported_at: UnixTime) -> Self {
        Self {
            format: Self::FORMAT.to_owned(),
            format_version: Self::CURRENT_FORMAT_VERSION,
            exported_at,
            character,
            shared: None,
        }
    }

    /// A character on its way out of `campaign`, which has this very version.
    #[must_use]
    #[inline]
    pub fn from_campaign(
        character: StatblockEntity,
        campaign: CampaignId,
        exported_at: UnixTime,
    ) -> Self {
        Self {
            shared: Some(Shared {
                campaign,
                character: None,
            }),
            ..Self::new(character, exported_at)
        }
    }

    /// The same file after the character was changed outside the campaign.
    #[must_use]
    #[inline]
    pub fn changed(self, character: StatblockEntity, exported_at: UnixTime) -> Self {
        let before = self.character;
        let shared = self.shared.map(|shared| Shared {
            campaign: shared.campaign,
            character: Some(shared.character.unwrap_or(before)),
        });
        Self {
            shared,
            ..Self::new(character, exported_at)
        }
    }

    /// The character.
    #[must_use]
    #[inline]
    pub fn character(&self) -> &StatblockEntity {
        &self.character
    }

    /// Takes the character out of the file.
    #[must_use]
    #[inline]
    pub fn into_character(self) -> StatblockEntity {
        self.character
    }

    /// When the file was written.
    #[must_use]
    #[inline]
    pub fn exported_at(&self) -> UnixTime {
        self.exported_at
    }

    /// The last version that `campaign` and the holder of the file both had.
    ///
    /// Another campaign has other changes, so its version says nothing here.
    #[must_use]
    #[inline]
    pub fn shared_with(&self, campaign: CampaignId) -> Option<&StatblockEntity> {
        let shared = self.shared.as_ref()?;
        (shared.campaign == campaign).then(|| shared.character.as_ref().unwrap_or(&self.character))
    }

    /// Whether `campaign` got the character with this file, and `later` was made
    /// from it.
    ///
    /// For a file attached to a character: it can stand in for the shared version
    /// that `later` does not hold. A file that `campaign` itself wrote shows what
    /// happened there, which the holder of `later` never saw.
    #[must_use]
    #[inline]
    pub fn came_before(&self, later: &Self, campaign: CampaignId) -> bool {
        self.character.id == later.character.id
            && self.exported_at <= later.exported_at
            && self.shared_with(campaign).is_none()
    }

    /// The character as a PDF that carries this file. Its pages show the values
    /// that `reference` gives.
    ///
    /// # Errors
    ///
    /// [`EngineError::Content`] when the reference source fails.
    #[inline]
    pub fn to_pdf(&self, reference: &dyn ReferenceSource) -> Result<Vec<u8>, EngineError> {
        let character = &self.character;
        // Outside a campaign no time has passed.
        let sheet = detached_sheet(character, reference, CampaignTime::from_seconds(0))?;
        let spells = pages::known_spells(character, reference).map_err(EngineError::Content)?;
        let printed = Printed {
            character,
            sheet: &sheet,
            spells: &spells,
            saved_at: self.exported_at,
        };
        let attachment = Attachment {
            name: ATTACHMENT,
            data: self.to_json(),
        };
        Ok(pages::write(&printed, attachment))
    }

    /// The data of the file without the pages, for a place that keeps characters.
    ///
    /// # Panics
    ///
    /// Never: a character has only text keys, so it always serializes.
    #[must_use]
    #[inline]
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a character has only text keys")
    }

    /// Reads what [`Self::to_json`] wrote.
    ///
    /// # Errors
    ///
    /// [`CharacterFault::TooNew`] and [`CharacterFault::Damaged`].
    #[inline]
    pub fn from_json(data: &[u8]) -> Result<ReadCharacter, CharacterFault> {
        read(data)
    }

    /// Reads the character that `pdf` carries; `None` when it carries none.
    ///
    /// # Errors
    ///
    /// [`CharacterFault`] when there is one that cannot be used.
    #[inline]
    pub fn from_pdf(pdf: &PdfFile) -> Result<Option<ReadCharacter>, CharacterFault> {
        let mut attached = pdf
            .attachments(ATTACHMENT, MAX_BYTES)
            .map_err(CharacterFault::damaged)?;
        // Merging a file with itself or saving it twice repeats the data.
        attached.sort_unstable();
        attached.dedup();
        match attached.as_slice() {
            [] => Ok(None),
            [data] => Self::from_json(data).map(Some),
            _ => Err(CharacterFault::Several),
        }
    }
}

fn read(data: &[u8]) -> Result<ReadCharacter, CharacterFault> {
    let wire: FileWire = serde_json::from_slice(data).map_err(CharacterFault::damaged)?;
    if wire.format != CharacterFile::FORMAT || wire.format_version == 0 {
        return Err(CharacterFault::damaged("this is another format"));
    }
    if wire.format_version > CharacterFile::CURRENT_FORMAT_VERSION {
        return Err(CharacterFault::TooNew);
    }
    let version = value_version(&wire.character)?;
    let character = load_value(&wire.character)?;
    let shared = wire
        .shared
        .map(|shared| {
            let character = shared.character.as_ref().map(load_value).transpose()?;
            Ok::<_, LoadError>(Shared {
                campaign: shared.campaign,
                character,
            })
        })
        .transpose()?;
    Ok(ReadCharacter {
        file: CharacterFile {
            shared,
            ..CharacterFile::new(character, wire.exported_at)
        },
        newer: version.is_some_and(|version| version > SchemaVersion::CURRENT),
    })
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::StatblockBuilder,
        types::{Abilities, EntityId, EntityKind, PlayerId},
    };
    use localtt_engine::content::EmptyReference;
    use serde_json::json;

    use super::*;
    use crate::pdf::sample::{character_sheet, merged, with_attachment};

    fn now() -> UnixTime {
        UnixTime::from_seconds(1_750_000_000)
    }

    fn aria() -> StatblockEntity {
        let mut builder = StatblockBuilder::character();
        builder.abilities(Abilities::all(12)).hp(12, 7);
        builder
            .build_entity(EntityKind::Pc, EntityId::new(), "Aria", PlayerId::new())
            .expect("abilities and hp are set")
    }

    fn from_pdf(pdf: &[u8]) -> Result<Option<ReadCharacter>, CharacterFault> {
        CharacterFile::from_pdf(&PdfFile::read(pdf).expect("this is a PDF"))
    }

    fn to_pdf(file: &CharacterFile) -> Vec<u8> {
        file.to_pdf(&EmptyReference)
            .expect("no reference cannot fail")
    }

    /// The file with its JSON changed.
    fn tampered(change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let file = CharacterFile::from_campaign(aria(), CampaignId::new(), now());
        let mut wire = serde_json::to_value(file).expect("the file serializes");
        change(&mut wire);
        with_attachment(ATTACHMENT, wire.to_string().into_bytes())
    }

    #[test]
    fn a_pdf_carries_the_whole_file() {
        let campaign = CampaignId::new();
        let changed = CharacterFile::from_campaign(aria(), campaign, now()).changed(aria(), now());
        for file in [
            CharacterFile::new(aria(), now()),
            CharacterFile::from_campaign(aria(), campaign, now()),
            changed,
        ] {
            let read = from_pdf(&to_pdf(&file));

            assert_eq!(read, Ok(Some(ReadCharacter { file, newer: false })));
        }
    }

    #[test]
    fn the_shared_version_stays_while_the_character_changes() {
        let campaign = CampaignId::new();
        let [first, second, third] = [aria(), aria(), aria()];

        let file = CharacterFile::from_campaign(first.clone(), campaign, now());
        assert_eq!(file.shared_with(campaign), Some(&first));
        let file = file.changed(second, now()).changed(third.clone(), now());

        assert_eq!(file.character(), &third);
        assert_eq!(file.shared_with(campaign), Some(&first));
        assert_eq!(file.shared_with(CampaignId::new()), None);
        let alone = CharacterFile::new(first, now()).changed(third, now());
        assert_eq!(alone.shared_with(campaign), None);
    }

    #[test]
    fn a_newer_file_is_read_with_a_warning_or_refused() {
        let SchemaVersion { major, minor } = SchemaVersion::CURRENT;

        let next = tampered(|wire| {
            wire["character"]["schema_version"] = json!({"major": major, "minor": minor + 1});
            wire["character"]["aura"] = json!("blue");
        });
        let read = from_pdf(&next).expect("the major is known");
        assert!(read.expect("it carries a character").newer);

        for path in ["/character/schema_version/major", "/format_version"] {
            let refused = tampered(|wire| {
                *wire.pointer_mut(path).expect("the field is there") = json!(major + 1);
            });
            assert_eq!(from_pdf(&refused), Err(CharacterFault::TooNew), "{path}");
        }
    }

    #[test]
    fn a_merged_pdf_counts_only_with_one_character() {
        let [aria, borin] = [aria(), aria()].map(|sheet| to_pdf(&CharacterFile::new(sheet, now())));

        let twice = from_pdf(&merged(&[&aria, &aria])).expect("it is one character");
        assert_eq!(twice, from_pdf(&aria).expect("it carries a character"));
        assert!(twice.is_some());
        let both = from_pdf(&merged(&[&aria, &borin]));
        assert_eq!(both, Err(CharacterFault::Several));
    }

    #[test]
    fn a_pdf_without_data_carries_no_character() {
        let sheet = character_sheet(&[("CharacterName", "Aria")], &[]);
        assert_eq!(from_pdf(&sheet), Ok(None));
        let other = with_attachment("notes.json", b"{}".to_vec());
        assert_eq!(from_pdf(&other), Ok(None));
    }

    #[test]
    fn damaged_data_is_refused() {
        let pdf = |data: &[u8]| with_attachment(ATTACHMENT, data.to_vec());
        let nested = "[".repeat(100_000);
        for (what, bytes) in [
            ("nothing", pdf(b"")),
            ("text", pdf(b"not JSON")),
            ("deep nesting", pdf(nested.as_bytes())),
            ("too much", pdf(&vec![b' '; MAX_BYTES + 1])),
            (
                "another format",
                tampered(|wire| wire["format"] = json!("other")),
            ),
            ("no sheet", tampered(|wire| wire["character"] = json!({}))),
            (
                "a broken shared version",
                tampered(|wire| wire["shared"]["character"] = json!(1)),
            ),
        ] {
            let read = from_pdf(&bytes);
            assert!(
                matches!(read, Err(CharacterFault::Damaged { .. })),
                "{what}: {read:?}"
            );
        }
    }

    #[test]
    fn only_an_older_file_from_elsewhere_came_before() {
        let campaign = CampaignId::new();
        let at = UnixTime::from_seconds;
        let known = aria();
        let later = CharacterFile::new(known.clone(), at(20));
        let came_before = |file: &CharacterFile| file.came_before(&later, campaign);

        assert!(came_before(&CharacterFile::new(known.clone(), at(10))));
        assert!(came_before(&CharacterFile::new(known.clone(), at(20))));
        assert!(!came_before(&CharacterFile::new(known.clone(), at(21))));
        assert!(!came_before(&CharacterFile::new(aria(), at(10))));
        let elsewhere = CampaignId::new();
        let from = |campaign| CharacterFile::from_campaign(known.clone(), campaign, at(10));
        assert!(came_before(&from(elsewhere)));
        assert!(
            !came_before(&from(campaign)),
            "it shows what happened in the campaign"
        );
    }
}
