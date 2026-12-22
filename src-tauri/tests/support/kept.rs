//! Test folders that outlive their fixture (`TempDir::keep`, for state a
//! test's server holds after the fixture returns) are made under one parent
//! in the system's temp folder, `mc-t`, and each test binary removes the
//! ones older than six hours there the first time it makes one: earlier runs
//! leave nothing behind for long. (Short, for the Unix socket paths a test
//! may make inside.)

use std::path::Path;
use std::sync::Once;
use std::time::{Duration, SystemTime};

/// A new temporary folder under the shared parent; `keep()` it as before.
pub fn tempdir() -> std::io::Result<tempfile::TempDir> {
    static SWEEP: Once = Once::new();
    let parent = std::env::temp_dir().join("mc-t");
    std::fs::create_dir_all(&parent)?;
    SWEEP.call_once(|| sweep(&parent));
    tempfile::Builder::new().prefix(".tmp").tempdir_in(&parent)
}

/// Remove what earlier runs kept: folders not changed for six hours.
fn sweep(parent: &Path) {
    let Some(old) = SystemTime::now().checked_sub(Duration::from_secs(6 * 3600)) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for e in entries.flatten() {
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t < old);
        if stale {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
