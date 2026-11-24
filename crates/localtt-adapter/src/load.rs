//! Loading persisted core documents behind the schema gate (RFC-0001 section
//! 5.9; `crates/localtt-integration/DESIGN.md` section 5).
//!
//! This is the one document pipeline: the schema gate, then the registered
//! document migrations, then the gate again on the migrated document, then the
//! full parse. The stores (`sqlite`, `memory`, the export importer) and
//! [`load_checked`] all run it, so a document is accepted or refused the same
//! way wherever it comes from.

use localtt_core::types::SchemaVersion;
use localtt_engine::ports::store::StoreFault;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::store::doc_migrations::{self, DocMigration};

/// Loads a document from its JSON text through the schema-gated pipeline
/// (RFC-0001 5.9): a newer major is refused rather than partially loaded, and
/// a registered migration runs before the parse.
///
/// # Errors
///
/// [`LoadError::Schema`] for a version this build cannot load,
/// [`LoadError::Migration`] for a migration that broke its contract, and
/// [`LoadError::Json`] for text that does not parse as `T`.
#[inline]
pub fn load_checked<T: DeserializeOwned>(text: &str) -> Result<T, LoadError> {
    let value: Value = serde_json::from_str(text)?;
    load_value(&value)
}

/// Loads one document already decoded into a JSON value.
///
/// The gate runs on the document's own `schema_version` before anything else
/// (docs/decisions.md ARCH-6), so a newer major is refused without migrating
/// or parsing. A registered migration runs next; the gate is re-checked after
/// it, so a migration can never carry a document past what this build accepts.
pub(crate) fn load_value<T: DeserializeOwned>(value: &Value) -> Result<T, LoadError> {
    load_value_with(doc_migrations::DOC_MIGRATIONS, value)
}

/// [`load_value`] against an explicit migration registry.
///
/// The registry is a parameter so the whole gate -> migrate -> re-gate -> parse
/// sequence runs in a unit test without a public registration seam (see
/// `docs/architecture.md` section 7; S3).
fn load_value_with<T: DeserializeOwned>(
    registry: &[((u16, u16), DocMigration)],
    value: &Value,
) -> Result<T, LoadError> {
    let version = value_version(value)?;
    check_version(version)?;

    let migrated;
    let source = match version {
        Some(version)
            if doc_migrations::find_step(registry, version.major, version.minor).is_some() =>
        {
            migrated = doc_migrations::apply_with(registry, value.clone())?;
            check_version(value_version(&migrated)?)?;
            &migrated
        }
        _ => value,
    };

    Ok(T::deserialize(source)?)
}

/// Reads a document's `schema_version` out of an already-parsed JSON value.
///
/// Store implementations gate on the document itself, through this function;
/// extracted version columns are a projection, never the gate.
pub(crate) fn value_version(value: &Value) -> Result<Option<SchemaVersion>, LoadError> {
    let probe = SchemaProbe::deserialize(value)?;
    Ok(probe.schema_version)
}

/// Refuses a document version this build cannot load.
///
/// `None` (a document without a version field, e.g. a feed entry) always
/// passes.
pub(crate) fn check_version(version: Option<SchemaVersion>) -> Result<(), LoadError> {
    if let Some(file) = version
        && !SchemaVersion::CURRENT.accepts(file)
    {
        return Err(LoadError::Schema(file));
    }
    Ok(())
}

/// Minimal view of a document used to read the version gate before the full
/// parse.
#[derive(Deserialize)]
struct SchemaProbe {
    #[serde(default)]
    schema_version: Option<SchemaVersion>,
}

/// Failure loading a persisted document.
///
/// `#[non_exhaustive]`: more kinds are expected and adding one must not break
/// matchers. A typed "parsed but invalid" (`EntityError`) variant is deliberately
/// absent: the kind/body family check lives in `Entity`'s `Deserialize`, so
/// serde reports it through the deserializer's own error type, which is not
/// recoverable here (`crates/localtt-core/DESIGN.md` section 9).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// The file's major version is newer than this build supports.
    #[error("file schema {0:?} is newer than this build")]
    Schema(SchemaVersion),
    /// The document did not parse, or failed a semantic check inside a
    /// `Deserialize` impl.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A registered document migration broke its contract.
    #[error("document migration {from:?} -> {to:?} failed: {message}")]
    Migration {
        /// The version being migrated from.
        from: SchemaVersion,
        /// The version the migration produced, or `from` when it dropped the
        /// version.
        to: SchemaVersion,
        /// Diagnostic detail.
        message: String,
    },
}

impl From<LoadError> for StoreFault {
    /// Maps the document-pipeline failure onto the fault the store port
    /// exposes: a refused version, a corrupt document or a failed migration.
    #[inline]
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::Schema(found) => Self::VersionRefused {
                found,
                supported: SchemaVersion::CURRENT,
            },
            LoadError::Json(error) => Self::Corrupt {
                message: error.to_string(),
            },
            LoadError::Migration { from, to, message } => {
                Self::DocumentMigration { from, to, message }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    /// A minimal gated document, so the test does not depend on a core type.
    #[derive(Debug, Deserialize, PartialEq)]
    struct Doc {
        schema_version: SchemaVersion,
        body: String,
    }

    /// Test-only step: renames `legacy_body`, moving (0, 9) to (1, 0).
    fn to_1_0(mut value: Value) -> Value {
        value["body"] = value["legacy_body"].take();
        if let Some(object) = value.as_object_mut() {
            object.remove("legacy_body");
        }
        value["schema_version"] = json!({ "major": 1, "minor": 0 });
        value
    }

    /// Test-only step that overshoots the supported version.
    fn to_2_0(mut value: Value) -> Value {
        value["schema_version"] = json!({ "major": 2, "minor": 0 });
        value
    }

    #[test]
    fn a_registered_migration_runs_before_the_parse() {
        let registry: &[((u16, u16), DocMigration)] = &[((0, 9), to_1_0)];
        let legacy = json!({
            "schema_version": { "major": 0, "minor": 9 },
            "legacy_body": "session 4"
        });

        let parsed: Doc =
            load_value_with(registry, &legacy).expect("the migration renames the field");

        assert_eq!(
            parsed,
            Doc {
                schema_version: SchemaVersion { major: 1, minor: 0 },
                body: "session 4".to_owned(),
            }
        );
    }

    #[test]
    fn a_migration_that_overshoots_the_gate_is_refused() {
        let registry: &[((u16, u16), DocMigration)] = &[((0, 9), to_2_0)];
        let legacy = json!({
            "schema_version": { "major": 0, "minor": 9 },
            "legacy_body": "session 4"
        });

        match load_value_with::<Doc>(registry, &legacy) {
            Err(LoadError::Schema(found)) => {
                assert_eq!(found, SchemaVersion { major: 2, minor: 0 });
            }
            other => panic!("a migration past the gate must be refused, got {other:?}"),
        }
    }

    #[test]
    fn a_newer_major_is_refused_before_the_parse() {
        let future = json!({ "schema_version": { "major": 99, "minor": 0 } });

        match load_value::<Doc>(&future) {
            Err(LoadError::Schema(found)) => assert_eq!(found.major, 99),
            other => panic!("a newer major must be refused, got {other:?}"),
        }
    }

    #[test]
    fn load_checked_runs_the_same_pipeline_from_text() {
        let text = r#"{"schema_version":{"major":1,"minor":0},"body":"note"}"#;

        let parsed: Doc = load_checked(text).expect("a current document loads");

        assert_eq!(parsed.body, "note");
        assert!(matches!(
            load_checked::<Doc>("not json"),
            Err(LoadError::Json(_))
        ));
    }

    #[test]
    fn load_errors_map_onto_store_faults() {
        let refused = StoreFault::from(LoadError::Schema(SchemaVersion { major: 9, minor: 0 }));
        assert!(matches!(refused, StoreFault::VersionRefused { .. }));

        let corrupt = StoreFault::from(LoadError::Json(
            serde_json::from_str::<Value>("{").expect_err("truncated JSON"),
        ));
        assert!(matches!(corrupt, StoreFault::Corrupt { .. }));
    }
}
