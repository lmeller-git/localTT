//! Runtime content-source loading (`docs/architecture.md` section 8).
//!
//! The namespaces in the data root's `reference` directory are layered over the
//! shipped `srd2014` snapshot. A source that does not load is left out with a
//! startup warning, and the others keep working.

use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
};

use localtt_adapter::reference::{
    IndexedSources,
    LayeredSources,
    SHIPPED_DATA_ROOT,
    SkippedSource,
};
use localtt_engine::content::ReferenceSource;

/// The loaded content source plus its startup warnings.
pub(super) struct RuntimeContent {
    /// The shared source handed to [`super::ServerEnv`].
    pub(super) source: Arc<dyn ReferenceSource>,
    /// One line per thing that was left out or needs a look.
    pub(super) warnings: Vec<String>,
}

/// Where an installed binary has the shipped snapshot, seen from the directory
/// it is in: `/usr/local/bin` belongs to `/usr/local/share/localtt/reference`.
const INSTALLED_DATA: &str = "../share/localtt/reference";

/// Loads the runtime reference source.
#[must_use]
#[inline]
pub(super) fn load(reference_dir: &Path) -> RuntimeContent {
    load_over(
        &shipped_root(env::current_exe().ok().as_deref()),
        reference_dir,
    )
}

/// The shipped snapshot of an installed binary, else that of the checkout the
/// binary was built in.
fn shipped_root(binary: Option<&Path>) -> PathBuf {
    binary
        .and_then(Path::parent)
        .map(|dir| dir.join(INSTALLED_DATA))
        .filter(|installed| installed.is_dir())
        .unwrap_or_else(|| PathBuf::from(SHIPPED_DATA_ROOT))
}

/// Layers `reference_dir` over `shipped`.
fn load_over(shipped: &Path, reference_dir: &Path) -> RuntimeContent {
    let LayeredSources {
        source,
        skipped,
        notes,
    } = IndexedSources::layered(shipped, reference_dir);
    RuntimeContent {
        source: Arc::new(source),
        warnings: skipped
            .iter()
            .map(warning)
            .chain(notes.into_iter().map(|note| format!("content: {note}")))
            .collect(),
    }
}

fn warning(skipped: &SkippedSource) -> String {
    format!(
        "content left out: {}: {}",
        skipped.path.display(),
        skipped.fault
    )
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use tempfile::tempdir;

    use super::{SHIPPED_DATA_ROOT, load, load_over, shipped_root};

    #[test]
    fn an_installed_binary_reads_the_snapshot_beside_it() {
        let prefix = tempdir().expect("a temporary directory");
        let bin = prefix.path().join("bin");
        fs::create_dir_all(&bin).expect("a binary directory");
        let binary = bin.join("localtt");

        let checkout = Path::new(SHIPPED_DATA_ROOT);
        assert_eq!(shipped_root(Some(&binary)), checkout);
        assert_eq!(shipped_root(None), checkout);

        let data = prefix.path().join("share/localtt/reference");
        fs::create_dir_all(&data).expect("a data directory");
        let found = shipped_root(Some(&binary));
        assert_eq!(
            found.canonicalize().expect("it exists"),
            data.canonicalize().expect("it exists")
        );
    }

    #[test]
    fn an_empty_runtime_root_leaves_the_shipped_snapshot() {
        let dir = tempdir().expect("a temporary directory");
        let content = load(dir.path());
        assert!(content.warnings.is_empty());
        assert!(!content.source.sources().is_empty());
    }

    #[test]
    fn a_broken_pack_is_named_and_the_srd_stays() {
        let dir = tempdir().expect("a temporary directory");
        fs::create_dir_all(dir.path().join("pack.broken")).expect("a namespace directory");

        let content = load(dir.path());

        assert_eq!(content.warnings.len(), 1);
        assert!(
            content.warnings[0].contains("pack.broken"),
            "{:?}",
            content.warnings
        );
        assert_eq!(content.source.sources().len(), 1);
    }

    #[test]
    fn no_source_at_all_is_an_empty_source_with_warnings() {
        let dir = tempdir().expect("a temporary directory");

        let content = load_over(&dir.path().join("gone"), dir.path());

        assert_eq!(content.warnings.len(), 1);
        assert!(content.source.sources().is_empty());
    }
}
