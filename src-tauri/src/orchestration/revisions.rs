//! Earlier versions of what the user saves: a template's
//! (`<app data dir>/workflows/.history/<id>/`) and a running team's
//! settings. One file a version (`<n>.json`, 0600, atomic), numbered from 1
//! up and never reused while the folder lives; the newest [`KEEP`] (or a
//! caller's own count) are kept. History is only added to: bringing a
//! version back saves it as the newest.

use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The versions a template keeps.
pub const KEEP: usize = 20;

/// One earlier version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision<T> {
    pub n: u32,
    /// When this version was saved (ms), 0 when nobody knows.
    #[serde(default)]
    pub saved_at: i64,
    /// When a later save replaced it (ms).
    #[serde(default)]
    pub replaced_at: i64,
    pub value: T,
}

/// The numbers a folder holds, oldest first (a file that is no `<n>.json`
/// is not one).
pub fn numbers(dir: &Path) -> Vec<u32> {
    let mut out: Vec<u32> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let stem = name.to_str()?.strip_suffix(".json")?;
            let n: u32 = stem.parse().ok()?;
            (n > 0 && stem == n.to_string() && e.path().is_file()).then_some(n)
        })
        .collect();
    out.sort_unstable();
    out
}

/// Keep `value` as the next version, then let the oldest go past `keep`.
/// Its number.
pub fn push<T: Serialize>(
    dir: &Path,
    keep: usize,
    saved_at: i64,
    replaced_at: i64,
    value: &T,
) -> std::io::Result<u32> {
    let n = numbers(dir).last().copied().unwrap_or(0).saturating_add(1);
    let revision = Revision {
        n,
        saved_at,
        replaced_at,
        value,
    };
    crate::persist::write_json_private(&dir.join(format!("{n}.json")), &revision)?;
    let all = numbers(dir);
    for old in &all[..all.len().saturating_sub(keep.max(1))] {
        if let Err(e) = std::fs::remove_file(dir.join(format!("{old}.json"))) {
            tracing::warn!(dir = %dir.display(), n = old, error = %e, "an old version stays");
        }
    }
    Ok(n)
}

/// One version, when it is kept and readable.
pub fn read<T: DeserializeOwned>(dir: &Path, n: u32) -> Option<Revision<T>> {
    let r: Revision<T> = crate::persist::read_json(&dir.join(format!("{n}.json")))?;
    (r.n == n).then_some(r)
}

/// Every version kept, the newest first; an unreadable one is skipped.
pub fn list<T: DeserializeOwned>(dir: &Path) -> Vec<Revision<T>> {
    numbers(dir)
        .into_iter()
        .rev()
        .filter_map(|n| read(dir, n))
        .collect()
}

/// Forget every version (the folder goes); none kept is no error.
pub fn remove_all(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// When a file was last written (ms), 0 when it cannot be told.
pub fn written_at(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbered_up_the_oldest_let_go_and_the_rest_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("h");
        assert!(numbers(&at).is_empty(), "no folder: no version");
        for i in 1..=5u32 {
            assert_eq!(
                push(&at, 3, 10, 20 + i64::from(i), &format!("v{i}")).unwrap(),
                i
            );
        }
        assert_eq!(numbers(&at), vec![3, 4, 5]);
        let all: Vec<Revision<String>> = list(&at);
        assert_eq!(
            all.iter().map(|r| r.value.as_str()).collect::<Vec<_>>(),
            vec!["v5", "v4", "v3"]
        );
        assert_eq!((all[0].n, all[0].saved_at, all[0].replaced_at), (5, 10, 25));
        assert!(read::<String>(&at, 1).is_none(), "let go");
        // Other files are no versions; an unreadable one is skipped.
        std::fs::write(at.join("notes.json"), "{}").unwrap();
        std::fs::write(at.join("007.json"), "{}").unwrap();
        std::fs::write(at.join("6.json"), "{nope").unwrap();
        assert_eq!(numbers(&at), vec![3, 4, 5, 6]);
        assert_eq!(list::<String>(&at).len(), 3);
        // A version claiming another number is not that one.
        std::fs::copy(at.join("4.json"), at.join("9.json")).unwrap();
        assert!(read::<String>(&at, 9).is_none());
        // The next number follows the highest, whatever it holds.
        assert_eq!(push(&at, 20, 0, 0, &"v10".to_string()).unwrap(), 10);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(at.join("10.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        remove_all(&at).unwrap();
        assert!(!at.exists());
        remove_all(&at).unwrap();
        assert!(written_at(&at) == 0 && written_at(dir.path()) > 0);
    }
}
