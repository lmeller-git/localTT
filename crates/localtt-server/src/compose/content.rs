//! Where the content that comes with the program lies
//! (`docs/architecture.md` section 8).

use std::{
    env,
    path::{Path, PathBuf},
};

use localtt_adapter::reference::SHIPPED_DATA_ROOT;

/// Where an installed binary has the shipped snapshot, seen from the directory
/// it is in: `/usr/local/bin` belongs to `/usr/local/share/localtt/reference`.
const INSTALLED_DATA: &str = "../share/localtt/reference";

/// The shipped snapshot of this program.
pub(super) fn shipped() -> PathBuf {
    shipped_root(env::current_exe().ok().as_deref())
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

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn an_installed_binary_reads_the_snapshot_beside_it() {
        let prefix = tempdir().expect("a temporary directory");
        let bin = prefix.path().join("bin");
        fs::create_dir_all(&bin).expect("a binary directory");
        let binary = bin.join("localtt");

        let checkout = Path::new(SHIPPED_DATA_ROOT);
        assert_eq!(shipped_root(Some(&binary)), checkout);
        assert_eq!(shipped_root(None), checkout);
        assert_eq!(shipped(), checkout);

        let data = prefix.path().join("share/localtt/reference");
        fs::create_dir_all(&data).expect("a data directory");
        let found = shipped_root(Some(&binary));
        assert_eq!(
            found.canonicalize().expect("it exists"),
            data.canonicalize().expect("it exists")
        );
    }
}
