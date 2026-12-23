//! What an update leaves behind on Windows (docs/AUTOUPDATE.md "What an
//! update leaves behind").
//!
//! The updater puts the installer it downloaded into a folder of its own in
//! the temp folder (`Mother Claude-0.22.0-updater-U7yoVO`), starts it and
//! ends the app: nobody takes that folder away again, about 130 MB for each
//! update. The app does, a while after it started ([`sweep_later`], which
//! only `lib.rs` calls: no test touches this computer's temp folder).
//!
//! Only what the updater makes is taken: a folder named exactly so, never
//! through a link, with nothing in it but that version's installer. It goes
//! once that version, or a newer one, runs; the installer of one that does
//! not run yet may still be at work, and goes once it is a day old.

use std::ffi::OsStr;
use std::fs::DirEntry;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::machines::setup::checks::{older, version_numbers};

/// How long the installer of a version that does not run is kept.
const UNFINISHED: Duration = Duration::from_secs(24 * 3600);

/// The version the updater made the folder `name` for, updating `app`;
/// `None`: it is none of its folders.
fn update_of<'a>(app: &str, name: &'a str) -> Option<&'a str> {
    let rest = name.strip_prefix(app)?.strip_prefix('-')?;
    let (version, mark) = rest.rsplit_once("-updater-")?;
    let marked = mark.len() == 6 && mark.bytes().all(|b| b.is_ascii_alphanumeric());
    (marked && !version_numbers(version).is_empty()).then_some(version)
}

/// Take away what updates of `app`, now `running` that version, left in
/// `temp`: how many folders, and how many bytes were in them.
pub fn sweep(temp: &Path, app: &str, running: &str, now: SystemTime) -> (usize, u64) {
    let (mut folders, mut bytes) = (0, 0);
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(version) = name.to_str().and_then(|n| update_of(app, n)) else {
            continue;
        };
        // (Of the entry itself: a link is no folder.)
        let Some(meta) = entry.metadata().ok().filter(|m| m.is_dir()) else {
            continue;
        };
        let age = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok());
        if older(running, version) && age.is_none_or(|a| a < UNFINISHED) {
            continue;
        }
        if let Some(n) = take(&entry.path(), &format!("{app}-{version}-installer")) {
            folders += 1;
            bytes += n;
        }
    }
    (folders, bytes)
}

/// The folder `dir` gone, with the `installer` in it: its size. `None`: it
/// holds something else, or its installer runs (Windows keeps the file; the
/// next start tries again).
fn take(dir: &Path, installer: &str) -> Option<u64> {
    let files: Vec<DirEntry> = std::fs::read_dir(dir)
        .ok()?
        .collect::<Result<_, _>>()
        .ok()?;
    let mut bytes = 0;
    for f in &files {
        let (path, meta) = (f.path(), f.metadata().ok()?);
        let kind = path.extension().and_then(OsStr::to_str);
        let ours = path.file_stem() == Some(OsStr::new(installer))
            && matches!(kind, Some("exe" | "msi"))
            && meta.is_file();
        if !ours {
            return None;
        }
        bytes += meta.len();
    }
    for f in &files {
        std::fs::remove_file(f.path()).ok()?;
    }
    std::fs::remove_dir(dir).ok()?;
    Some(bytes)
}

/// [`sweep`] this computer's temp folder for the app that runs, two minutes
/// from now: the installer that started it has ended by then.
#[cfg(windows)]
pub fn sweep_later(app: &tauri::PackageInfo) {
    let (name, version) = (app.name.clone(), app.version.to_string());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        let swept = tokio::task::spawn_blocking(move || {
            sweep(&std::env::temp_dir(), &name, &version, SystemTime::now())
        });
        if let Ok((folders @ 1.., bytes)) = swept.await {
            tracing::info!(
                folders,
                bytes,
                "took away what updates had left in the temp folder"
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "Mother Claude";

    #[test]
    fn only_the_updaters_folders_are_known() {
        let of = |name| update_of(APP, name);
        assert_eq!(of("Mother Claude-0.21.0-updater-U7yoVO"), Some("0.21.0"));
        assert_eq!(
            of("Mother Claude-1.0.0-beta.2-updater-aB3xY9"),
            Some("1.0.0-beta.2")
        );
        for other in [
            "Mother Claude",
            "Mother Claude-0.21.0-updater-",
            "Mother Claude-0.21.0-updater-U7yoVOx",
            "Mother Claude-0.21.0-updater-U7yo.O",
            "Mother Claude-latest-updater-U7yoVO",
            "Mother Claude Notes-0.21.0-updater-U7yoVO",
            "VideoDubber-0.36.0-updater-EarhFI",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    #[test]
    fn an_updates_download_goes_once_its_version_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let temp = tmp.path();
        let folder = |name: &str, files: &[&str]| {
            let dir = temp.join(name);
            std::fs::create_dir(&dir).unwrap();
            for f in files {
                std::fs::write(dir.join(f), "installer").unwrap();
            }
            dir
        };
        let of = |v: &str, mark: &str, ext: &str| {
            let file = format!("{APP}-{v}-installer.{ext}");
            folder(&format!("{APP}-{v}-updater-{mark}"), &[&file])
        };
        let gone = [
            of("0.20.0", "ATVxjr", "exe"),
            of("0.21.0", "U7yoVO", "msi"),
            folder("Mother Claude-0.19.2-updater-I1nFQA", &[]),
        ];
        let next = of("0.22.0", "Qk2LmZ", "exe");
        let kept = [
            // Somebody put something else there.
            folder(
                "Mother Claude-0.18.0-updater-aaaaaa",
                &["Mother Claude-0.18.0-installer.exe", "notes.txt"],
            ),
            folder("Mother Claude-0.17.0-updater-bbbbbb", &["setup.exe"]),
            folder(
                "VideoDubber-0.36.0-updater-EarhFI",
                &["VideoDubber-0.36.0-installer.exe"],
            ),
        ];
        let file = temp.join("Mother Claude-0.16.0-updater-cccccc");
        std::fs::write(&file, "no folder").unwrap();
        let now = SystemTime::now();
        assert_eq!(sweep(temp, APP, "0.21.0", now), (3, 18));
        assert!(gone.iter().all(|d| !d.exists()));
        assert!(next.exists(), "its installer may be at work");
        assert_eq!(sweep(temp, APP, "0.21.0", now), (0, 0));
        // Never installed, and a day old.
        let later = now + UNFINISHED + Duration::from_secs(60);
        assert_eq!(sweep(temp, APP, "0.21.0", later), (1, 9));
        assert!(!next.exists() && file.is_file());
        assert!(kept.iter().all(|d| d.is_dir()));
        assert!(kept[0].join("Mother Claude-0.18.0-installer.exe").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_by_such_a_name_is_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let theirs = tmp.path().join("theirs");
        std::fs::create_dir(&theirs).unwrap();
        let file = theirs.join("Mother Claude-0.20.0-installer.exe");
        std::fs::write(&file, "theirs").unwrap();
        let temp = tmp.path().join("temp");
        std::fs::create_dir(&temp).unwrap();
        let link = temp.join("Mother Claude-0.20.0-updater-ATVxjr");
        std::os::unix::fs::symlink(&theirs, &link).unwrap();
        assert_eq!(sweep(&temp, APP, "0.21.0", SystemTime::now()), (0, 0));
        assert!(file.is_file() && link.exists());
    }
}
