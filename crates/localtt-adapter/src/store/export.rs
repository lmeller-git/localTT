//! Bundle decode and import over the engine's store port (`docs/architecture.md` section 7;
//! STORE-5, STORE-9).

use localtt_core::types::{AnyEntity, Campaign, ChatMessage, FeedEntry, UnixTime};
use localtt_engine::ports::store::{CampaignSnapshot, CampaignStore, StatePatch, StoreFault};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::parse_value;

/// Versioned envelope for sharing a campaign as JSON (RFC-0001 5.9).
///
/// Serialize-only by design: writing a bundle is plain `serde_json`
/// serialization, while reading goes through the gated [`decode_bundle`], so the
/// un-gated parse path cannot be reached by accident.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExportBundle {
    /// Always [`ExportBundle::FORMAT`].
    pub format: String,
    /// Envelope version, independent of document `schema_version`.
    pub format_version: u32,
    /// Excluded from round-trip comparisons (see `docs/architecture.md` section 7).
    pub exported_at: UnixTime,
    /// The campaign document.
    pub campaign: Campaign,
    /// Entities, ascending `EntityId`.
    pub entities: Vec<AnyEntity>,
    /// Feed entries, ascending `FeedEntryId`.
    pub feed: Vec<FeedEntry>,
    /// Messages, whispers included, ascending `ChatMessageId`.
    pub chat: Vec<ChatMessage>,
}

impl ExportBundle {
    /// The envelope version this build writes.
    pub const CURRENT_FORMAT_VERSION: u32 = 1;
    /// The bundle format identifier stored in `format`.
    pub const FORMAT: &'static str = "localtt.campaign";

    /// Wraps a loaded snapshot; the documents are cloned, not transformed.
    ///
    /// `exported_at` is the wall-clock stamp for the envelope.
    #[must_use]
    #[inline]
    pub fn from_snapshot(snapshot: &CampaignSnapshot, exported_at: UnixTime) -> Self {
        Self {
            format: Self::FORMAT.to_owned(),
            format_version: Self::CURRENT_FORMAT_VERSION,
            exported_at,
            campaign: snapshot.campaign.clone(),
            entities: snapshot.entities.clone(),
            feed: snapshot.feed.clone(),
            chat: snapshot.chat.clone(),
        }
    }
}

/// The bundle wire shape. Private: [`ExportBundle`] deliberately does not
/// derive `Deserialize`, and the documents stay raw JSON values so each can run
/// the schema gate before it is parsed.
#[derive(Deserialize)]
struct BundleWire {
    format: String,
    format_version: u32,
    exported_at: UnixTime,
    campaign: Value,
    entities: Vec<Value>,
    feed: Vec<Value>,
    /// Absent before schema `1.20`.
    #[serde(default)]
    chat: Vec<Value>,
}

/// Decodes a bundle text: envelope format/version, then every document through
/// the same schema gate as `load` (same-or-older major accepted and re-stamped,
/// newer refused).
///
/// A foreign `format` is `Corrupt`; a newer `format_version` is
/// `FormatRefused`. Entities, feed entries and messages come out sorted ascending, the
/// order [`ExportBundle`] documents.
#[inline]
pub fn decode_bundle(text: &str) -> Result<ExportBundle, StoreFault> {
    let wire: BundleWire = serde_json::from_str(text).map_err(|error| StoreFault::Corrupt {
        message: format!("the bundle did not parse: {error}"),
    })?;
    if wire.format != ExportBundle::FORMAT {
        return Err(StoreFault::Corrupt {
            message: format!(
                "bundle format {:?} is not {}",
                wire.format,
                ExportBundle::FORMAT
            ),
        });
    }
    if wire.format_version > ExportBundle::CURRENT_FORMAT_VERSION {
        return Err(StoreFault::FormatRefused {
            found: wire.format_version,
            supported: ExportBundle::CURRENT_FORMAT_VERSION,
        });
    }
    if wire.format_version < ExportBundle::CURRENT_FORMAT_VERSION {
        return Err(StoreFault::Corrupt {
            message: format!(
                "bundle format version {} is not a format this build knows",
                wire.format_version
            ),
        });
    }

    let campaign = parse_value::<Campaign>(&wire.campaign)?;
    let mut entities = wire
        .entities
        .iter()
        .map(parse_value::<AnyEntity>)
        .collect::<Result<Vec<_>, _>>()?;
    entities.sort_by_key(AnyEntity::id);
    let mut feed = wire
        .feed
        .iter()
        .map(parse_value::<FeedEntry>)
        .collect::<Result<Vec<_>, _>>()?;
    feed.sort_by_key(|entry| entry.id);
    let mut chat = wire
        .chat
        .iter()
        .map(parse_value::<ChatMessage>)
        .collect::<Result<Vec<_>, _>>()?;
    chat.sort_by_key(|message| message.id);

    Ok(ExportBundle {
        format: wire.format,
        format_version: wire.format_version,
        exported_at: wire.exported_at,
        campaign,
        entities,
        feed,
        chat,
    })
}

/// Imports a decoded bundle into an empty store: one `apply`, all-or-nothing.
///
/// A store that already holds a campaign is refused with `StoreNotEmpty`; the
/// emptiness check matches `Err(NoCampaign)` from `load` and lets every other
/// fault through.
#[inline]
pub fn import_into(store: &mut dyn CampaignStore, bundle: &ExportBundle) -> Result<(), StoreFault> {
    match store.load() {
        Ok(_) => return Err(StoreFault::StoreNotEmpty),
        Err(StoreFault::NoCampaign) => {}
        Err(other) => return Err(other),
    }

    let patch = StatePatch {
        campaign: Some(&bundle.campaign),
        upserts: bundle.entities.iter().collect(),
        feed_appends: bundle.feed.iter().collect(),
        chat_appends: bundle.chat.iter().collect(),
        ..StatePatch::default()
    };
    store.apply(&patch)
}

#[cfg(test)]
mod tests {
    use localtt_core::{
        builders::CampaignBuilder,
        types::{
            Audience,
            CampaignTime,
            Entity,
            EntityId,
            EntityKind,
            FeedEntryId,
            FeedPayload,
            NoteBody,
            PlayerId,
        },
    };
    use localtt_engine::ports::store::CampaignSnapshot;
    use serde::Serialize;
    use serde_json::json;

    use super::*;
    use crate::store::MemoryStore;

    const FIXED_TIME: i64 = 1_750_000_000;

    /// A bundle with one campaign, one note, and one feed entry.
    fn bundle() -> ExportBundle {
        let campaign = CampaignBuilder::new("Curse of the Vault").build();
        let note = AnyEntity::from(
            Entity::builder(
                EntityKind::Note,
                EntityId::new(),
                "Session 4",
                PlayerId::new(),
                NoteBody {
                    text: "The party opened the vault.".to_owned(),
                },
            )
            .created_at(UnixTime::from_seconds(FIXED_TIME))
            .updated_at(UnixTime::from_seconds(FIXED_TIME))
            .build()
            .expect("a note kind pairs with a note body"),
        );
        let feed = FeedEntry {
            id: FeedEntryId::new(1),
            ts: UnixTime::from_seconds(FIXED_TIME),
            clock_s: CampaignTime::from_seconds(0),
            actor: None,
            entity: None,
            audience: Audience::Public,
            payload: FeedPayload::Hint {
                text: "The innkeeper is lying".to_owned(),
            },
        };
        ExportBundle::from_snapshot(
            &CampaignSnapshot {
                campaign,
                entities: vec![note],
                feed: vec![feed],
                chat: Vec::new(),
            },
            UnixTime::from_seconds(FIXED_TIME),
        )
    }

    fn bytes<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).expect("documents serialize")
    }

    /// The bundle's wire JSON with one envelope field replaced.
    fn tampered(rewrite: impl FnOnce(&mut Value)) -> String {
        let mut wire: Value = serde_json::from_str(&bytes(&bundle())).expect("the bundle is JSON");
        rewrite(&mut wire);
        wire.to_string()
    }

    #[test]
    fn from_snapshot_wraps_the_documents_with_the_format_header() {
        let source = bundle();
        let snapshot = CampaignSnapshot {
            campaign: source.campaign.clone(),
            entities: source.entities.clone(),
            feed: source.feed.clone(),
            chat: Vec::new(),
        };

        let wrapped = ExportBundle::from_snapshot(&snapshot, UnixTime::from_seconds(FIXED_TIME));

        assert_eq!(wrapped.format, ExportBundle::FORMAT);
        assert_eq!(wrapped.format_version, ExportBundle::CURRENT_FORMAT_VERSION);
        assert_eq!(wrapped.exported_at, UnixTime::from_seconds(FIXED_TIME));
        assert_eq!(wrapped, source);
    }

    #[test]
    fn a_round_trip_through_the_wire_reproduces_the_bundle() {
        let first = bundle();

        let decoded = decode_bundle(&bytes(&first)).expect("bundles are portable JSON");

        assert_eq!(decoded, first);
    }

    #[test]
    fn a_foreign_format_is_refused() {
        let text = tampered(|wire| wire["format"] = json!("some.other.tool"));

        match decode_bundle(&text) {
            Err(StoreFault::Corrupt { .. }) => {}
            other => panic!("a foreign format must be Corrupt, got {other:?}"),
        }
    }

    #[test]
    fn a_newer_format_version_is_refused() {
        let text = tampered(|wire| wire["format_version"] = json!(2));

        match decode_bundle(&text) {
            Err(StoreFault::FormatRefused { found, supported }) => {
                assert_eq!(found, 2);
                assert_eq!(supported, ExportBundle::CURRENT_FORMAT_VERSION);
            }
            other => panic!("a newer format version must be FormatRefused, got {other:?}"),
        }
    }

    #[test]
    fn a_newer_document_major_is_refused() {
        let text = tampered(|wire| {
            wire["campaign"]["schema_version"] = json!({ "major": 2, "minor": 0 });
        });

        match decode_bundle(&text) {
            Err(StoreFault::VersionRefused { found, .. }) => {
                assert_eq!(found.major, 2);
            }
            other => panic!("a newer document major must be VersionRefused, got {other:?}"),
        }
    }

    #[test]
    fn import_round_trips_into_an_empty_store() {
        let bundle = bundle();
        let mut store = MemoryStore::new();

        import_into(&mut store, &bundle).expect("an empty store accepts the bundle");

        let loaded = store.load().expect("the import just persisted");
        let reexported = ExportBundle::from_snapshot(&loaded, bundle.exported_at);
        assert_eq!(bytes(&reexported), bytes(&bundle));
    }

    #[test]
    fn import_refuses_a_store_that_already_holds_a_campaign() {
        let bundle = bundle();
        let mut store = MemoryStore::new();
        import_into(&mut store, &bundle).expect("an empty store accepts the bundle");

        match import_into(&mut store, &bundle) {
            Err(StoreFault::StoreNotEmpty) => {}
            other => panic!("a non-empty store must be StoreNotEmpty, got {other:?}"),
        }
    }
}
