//! A file the person saves from the desktop window through the system's
//! Save dialog (`save_file` in `lib.rs`, an OS concern as the folder picker
//! is: the window's own downloads go nowhere on macOS): a team template
//! exported to a file (docs/TEAMS.md "A template to and from a file"), a
//! text, a picture or a film a team delivered ("A goal's results"). What it
//! holds comes from the window — of a film only the address Mother Claude gave
//! it ([`copy`]) — and its place from the dialog — never inside
//! an account's config directory or Mother Claude's data folder — and it is
//! written through a temporary file beside it, so a cut write never leaves
//! half a file.

use std::path::{Path, PathBuf};

/// The most text one file may hold.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// The largest picture saved.
pub const MAX_PICTURE: usize = 32 * 1024 * 1024;
/// The longest name the dialog suggests.
const NAME_MAX: usize = 120;

/// The name the dialog suggests: the last part of `name`, without what a
/// file name may not hold on any system; `file.json` when nothing is left.
pub fn suggested_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .take(NAME_MAX)
        .collect();
    let kept = kept.trim().trim_matches('.').trim();
    if kept.is_empty() {
        "file.json".into()
    } else {
        kept.to_string()
    }
}

/// Why `path` is no place for the file: not a full path, or inside one of
/// `reserved` — compared as given and by where its folder leads, there or
/// not, so a link to a config directory is no way in, nor is a new folder
/// behind one.
pub fn check_place(path: &Path, reserved: &[PathBuf]) -> Result<(), String> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(format!("{} is not a file's place.", path.display()));
    };
    if !path.is_absolute() {
        return Err(format!("{} is not a full path.", path.display()));
    }
    let mut seen = vec![path.to_path_buf()];
    if let Some(real) = crate::claude::paths::leads_to(folder) {
        seen.push(real.join(name));
    }
    let inside = seen.iter().any(|p| {
        reserved
            .iter()
            .any(|r| !r.as_os_str().is_empty() && p.starts_with(r))
    });
    if inside {
        return Err(format!(
            "{} is inside a folder Mother Claude never writes to (a Claude Code \
             configuration folder or its own data folder): choose another place.",
            path.display()
        ));
    }
    Ok(())
}

/// What the window sends to save: text, or a picture's bytes in base64.
pub fn content(text: Option<String>, data: Option<String>) -> Result<Vec<u8>, String> {
    use base64::Engine as _;
    let too_large = || "This is too large to save as a file.".to_string();
    match (text, data) {
        (Some(t), None) if t.len() <= MAX_BYTES => Ok(t.into_bytes()),
        (None, Some(d)) if d.len() <= MAX_PICTURE / 3 * 4 + 4 => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(d);
            let bytes = bytes.map_err(|_| "The picture is not readable.".to_string())?;
            match crate::claude::uievents::sniff_image(&bytes) {
                Some(_) => Ok(bytes),
                None => Err("This is not a picture.".into()),
            }
        }
        (None, None) | (Some(_), Some(_)) => Err("There is nothing to save.".into()),
        _ => Err(too_large()),
    }
}

/// Write `bytes` to `path` (a temporary file beside it, renamed over it), in
/// a folder that is there: none is made for it.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if !path.parent().is_some_and(Path::is_dir) {
        return Err(format!(
            "Could not save {}: its folder is not there.",
            path.display()
        ));
    }
    crate::persist::write_private(path, bytes)
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

/// Copy the file `from` to `path`, whole or not at all: beside it first, then
/// in its place, in a folder that is there — unless it is no longer the file
/// that was to be saved once it is copied (`still`): then nothing is.
pub fn copy(from: &Path, path: &Path, still: impl Fn() -> bool) -> Result<(), String> {
    let said = |e: std::io::Error| format!("Could not save {}: {e}", path.display());
    let folder = path.parent().filter(|f| f.is_dir()).ok_or_else(|| {
        format!(
            "Could not save {}: its folder is not there.",
            path.display()
        )
    })?;
    let beside = folder.join(format!(".mc-save-{}", uuid::Uuid::new_v4().simple()));
    let copied = std::fs::copy(from, &beside).map_err(said).and_then(|_| {
        let changed = format!(
            "{} was not saved: the file changed meanwhile. Save it again.",
            path.display()
        );
        still().then_some(()).ok_or(changed)
    });
    copied
        .and_then(|()| std::fs::rename(&beside, path).map_err(said))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&beside);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suggested_name_is_one_safe_part() {
        assert_eq!(
            suggested_name("software-delivery.team-template.json"),
            "software-delivery.team-template.json"
        );
        assert_eq!(suggested_name("../../etc/passwd"), "passwd");
        assert_eq!(suggested_name(r"..\..\x\y.json"), "y.json");
        assert_eq!(suggested_name("a<b>:c\"d|e?f*g.json"), "abcdefg.json");
        assert_eq!(suggested_name(".."), "file.json");
        assert_eq!(suggested_name("  "), "file.json");
        assert_eq!(suggested_name("x/"), "file.json");
        assert_eq!(suggested_name(&"n".repeat(500)).len(), NAME_MAX);
    }

    #[test]
    fn a_file_never_goes_into_a_reserved_folder() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("claude-config");
        std::fs::create_dir_all(config.join("plugins")).unwrap();
        let elsewhere = dir.path().join("Documents");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let reserved = vec![config.clone(), PathBuf::new()];

        assert!(check_place(&elsewhere.join("t.json"), &reserved).is_ok());
        let refused = check_place(&config.join("plugins/t.json"), &reserved).unwrap_err();
        assert!(refused.contains("never writes to"), "{refused}");
        assert!(check_place(&config.join("t.json"), &reserved).is_err());
        assert!(check_place(Path::new("t.json"), &reserved).is_err());
        assert!(check_place(Path::new("/"), &reserved).is_err());

        // A link that leads into one is seen through.
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&config, &link).unwrap();
            let real = std::fs::canonicalize(&config).unwrap();
            let reserved = vec![real];
            assert!(check_place(&link.join("t.json"), &reserved).is_err());
            // So is a folder behind it that is not there yet.
            let new = link.join("new/deeper/t.json");
            assert!(check_place(&new, &reserved).is_err());
        }
    }

    #[test]
    fn it_saves_text_or_a_picture_and_nothing_else() {
        use base64::Engine as _;
        let in64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = b"\x89PNG\r\n\x1a\n rest";
        assert_eq!(content(Some("hi".into()), None).unwrap(), b"hi");
        assert_eq!(content(None, Some(in64(png))).unwrap(), png);
        for (text, data) in [
            (None, None),
            (Some("x".into()), Some(in64(png))),
            (None, Some(in64(b"#!/bin/sh"))),
            (None, Some("not base64!".into())),
            (Some("x".repeat(MAX_BYTES + 1)), None),
        ] {
            assert!(content(text, data).is_err());
        }
    }

    #[test]
    fn a_copy_replaces_the_file_whole_and_leaves_nothing_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("film.mp4"), dir.path().join("saved.mp4"));
        std::fs::write(&from, vec![7u8; 300_000]).unwrap();
        std::fs::write(&to, "older").unwrap();
        let same = || true;
        copy(&from, &to, same).unwrap();
        assert_eq!(std::fs::read(&to).unwrap().len(), 300_000);
        assert!(copy(&dir.path().join("none.mp4"), &to, same).is_err());
        let missing = copy(&from, &dir.path().join("gone/film.mp4"), same).unwrap_err();
        assert!(missing.contains("not there"), "{missing}");
        // Made again while it was copied: half of it may be the new one.
        std::fs::write(&from, "another").unwrap();
        let changed = copy(&from, &to, || false).unwrap_err();
        assert!(changed.contains("changed meanwhile"), "{changed}");
        assert_eq!(std::fs::read(&to).unwrap().len(), 300_000, "as it was");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn writing_replaces_the_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.json");
        std::fs::write(&path, "old and longer than the new text").unwrap();
        write(&path, b"{\"new\":true}\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"new\":true}\n");
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["t.json".to_string()],
            "no temporary file is left"
        );
        let missing = write(&dir.path().join("gone/t.json"), b"x").unwrap_err();
        assert!(missing.contains("not there"), "{missing}");
        assert!(!dir.path().join("gone").exists(), "no folder is made");
    }
}
