//! A skill's files: read from its folder, checked, written into another one
//! (docs/SKILLS.md "What a skill may hold"). A skill is small and is held in
//! memory whole, so what the person was shown is what is written.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::claude::paths;

/// The file that makes a folder a skill.
pub const SKILL_MD: &str = "SKILL.md";
/// The most a skill may hold.
pub const FILES_MAX: usize = 200;
pub const BYTES_MAX: u64 = 10 * 1024 * 1024;
/// Folders in folders, at most.
const DEPTH_MAX: usize = 8;
/// The longest path inside a skill (Windows' whole path is short).
const PATH_MAX: usize = 180;

/// One file of a skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Its path in the skill, `/` between its parts.
    pub path: String,
    pub bytes: Vec<u8>,
    /// It may be run as a program.
    pub exec: bool,
}

/// What a skill's folder holds.
#[derive(Debug, Clone, Default)]
pub struct Content {
    /// By path.
    pub files: Vec<File>,
    /// Links in it: never followed.
    pub links: Vec<String>,
    /// What [`is_litter`] and may still matter to somebody: its repository,
    /// what its programs installed. A file manager's own files are not named.
    pub skipped: Vec<String>,
    /// Why it was not read whole.
    pub over: Option<String>,
}

/// What nobody means as part of a skill: a repository's own folder, what
/// tools and file managers leave behind.
pub fn is_litter(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | "__pycache__"
            | "__MACOSX"
            | ".venv"
            | ".DS_Store"
            | "Thumbs.db"
            | "desktop.ini"
    ) || name.ends_with(".pyc")
        || name.starts_with("._")
}

/// Litter nobody misses: a file manager's, and what comes again by itself.
fn is_dust(name: &str) -> bool {
    is_litter(name) && !matches!(name, ".git" | ".hg" | ".svn" | "node_modules" | ".venv")
}

/// Whether `path` is, or is in, something [`is_litter`].
pub fn holds_litter(path: &str) -> bool {
    path.split('/').any(is_litter)
}

/// A path in a skill that every system keeps as it is. `Err`: why not.
pub fn check_path(path: &str) -> Result<(), String> {
    let no = |why: &str| Err(format!("{path}: {why}"));
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return no("not a path inside a skill.");
    }
    if path.chars().count() > PATH_MAX {
        return no("its path is too long.");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > DEPTH_MAX {
        return no("too many folders in folders.");
    }
    for part in parts {
        if matches!(part, "" | "." | "..") {
            return no("not a path inside a skill.");
        }
        let kept = |c: char| !c.is_control() && !"<>:\"|?*".contains(c);
        if !part.chars().all(kept) || paths::portable_name(part) != part {
            return no("a name Windows cannot keep.");
        }
    }
    Ok(())
}

/// Everything about a skill's files that keeps it from being added.
pub fn check(files: &[File]) -> Result<(), String> {
    if !files.iter().any(|f| f.path == SKILL_MD) {
        return Err("It has no SKILL.md.".into());
    }
    if files.len() > FILES_MAX {
        return Err(format!(
            "It has {} files; a skill can have {FILES_MAX}.",
            files.len()
        ));
    }
    let bytes: u64 = files.iter().map(|f| f.bytes.len() as u64).sum();
    if bytes > BYTES_MAX {
        return Err(too_big());
    }
    let mut seen: Vec<String> = Vec::new();
    let mut plugin = false;
    for f in files {
        check_path(&f.path)?;
        // As a Mac's or Windows' disk reads it.
        let parts: Vec<String> = f.path.split('/').map(crate::pending::as_read).collect();
        plugin |= parts == [".claude-plugin", "plugin.json"];
        let key = parts.join("/");
        if seen.contains(&key) {
            return Err(format!(
                "{}: two files with this name, which a Mac or Windows takes for one.",
                f.path
            ));
        }
        seen.push(key);
    }
    if plugin {
        return Err(
            "It is a plugin, not only a skill: it could bring hooks and MCP servers. Install it \
             on the Plugins page."
                .into(),
        );
    }
    let text = files.iter().find(|f| f.path == SKILL_MD);
    if text.is_some_and(|f| std::str::from_utf8(&f.bytes).is_err()) {
        return Err("Its SKILL.md is not a text.".into());
    }
    Ok(())
}

pub fn too_big() -> String {
    format!(
        "It is larger than {} MB, the most a skill can have here.",
        BYTES_MAX / (1024 * 1024)
    )
}

#[cfg(unix)]
fn is_exec(m: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.permissions().mode() & 0o111 != 0
}
#[cfg(not(unix))]
fn is_exec(_m: &std::fs::Metadata) -> bool {
    false
}

/// The path of `at` below `root`, `/` between its parts.
fn relative(root: &Path, at: &Path) -> String {
    let rest = at.strip_prefix(root).unwrap_or(at);
    let parts: Vec<_> = rest
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// Read a skill's folder (a link to one: where it leads), up to what a skill
/// may hold. Links in it are named, never followed.
pub fn read(dir: &Path) -> io::Result<Content> {
    let mut out = Content::default();
    let mut left = BYTES_MAX;
    read_into(dir, dir, 0, &mut left, &mut out)?;
    out.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn read_into(
    root: &Path,
    dir: &Path,
    depth: usize,
    left: &mut u64,
    out: &mut Content,
) -> io::Result<()> {
    if depth > DEPTH_MAX {
        out.over = Some("It has too many folders in folders.".into());
        return Ok(());
    }
    let mut entries = std::fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.over.is_some() {
            return Ok(());
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if is_litter(&name) {
            if !is_dust(&name) {
                out.skipped.push(relative(root, &e.path()));
            }
            continue;
        }
        let (path, kind) = (e.path(), e.file_type()?);
        if kind.is_symlink() {
            out.links.push(relative(root, &path));
        } else if kind.is_dir() {
            read_into(root, &path, depth + 1, left, out)?;
        } else if kind.is_file() {
            if out.files.len() >= FILES_MAX {
                out.over = Some(format!("It has more than {FILES_MAX} files."));
                return Ok(());
            }
            let meta = e.metadata()?;
            let mut bytes = Vec::new();
            // One more than may be: a file that grew meanwhile shows too.
            std::fs::File::open(&path)?
                .take(*left + 1)
                .read_to_end(&mut bytes)?;
            let n = bytes.len() as u64;
            if n > *left {
                out.over = Some(too_big());
                return Ok(());
            }
            *left -= n;
            out.files.push(File {
                path: relative(root, &path),
                bytes,
                exec: is_exec(&meta),
            });
        }
    }
    Ok(())
}

/// How many files a skill's folder holds, their size, and when it last
/// changed (epoch ms) — without reading them, up to a thousand.
pub fn measure(dir: &Path) -> (usize, u64, Option<i64>) {
    let (mut files, mut bytes, mut changed) = (0usize, 0u64, None);
    let mut folders = vec![(dir.to_path_buf(), 0usize)];
    while let Some((folder, depth)) = folders.pop() {
        for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            if is_litter(&e.file_name().to_string_lossy()) {
                continue;
            }
            if kind.is_dir() && depth < DEPTH_MAX {
                folders.push((e.path(), depth + 1));
            } else if kind.is_file() {
                files += 1;
                if let Ok(m) = e.metadata() {
                    bytes += m.len();
                    let at = m
                        .modified()
                        .ok()
                        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp_millis());
                    changed = changed.max(at);
                }
            }
            if files >= 1000 {
                return (files, bytes, changed);
            }
        }
    }
    (files, bytes, changed)
}

/// What a skill's files are, in one digest: another one once anything in
/// them changed.
pub fn rev(files: &[File]) -> String {
    let mut sorted: Vec<&File> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut h = Sha256::new();
    for f in sorted {
        h.update((f.path.len() as u64).to_le_bytes());
        h.update(f.path.as_bytes());
        h.update((f.bytes.len() as u64).to_le_bytes());
        h.update(&f.bytes);
    }
    hex(&h.finalize())
}

/// SHA-256 of some bytes.
pub fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 of a file, when it can be read.
pub fn read_sha(file: &Path) -> Option<String> {
    std::fs::read(file).ok().map(|b| sha(&b))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Write a new skill's folder: the folder, its files and `SKILL.md` last —
/// until then it is no skill, so nobody loads half of one. What was made is
/// taken away again when a file cannot be written. `dir` must not exist.
pub fn write_new(dir: &Path, files: &[File]) -> io::Result<()> {
    std::fs::create_dir(dir)?;
    let (last, first): (Vec<&File>, Vec<&File>) = files.iter().partition(|f| f.path == SKILL_MD);
    let written = first.into_iter().chain(last).try_for_each(|f| {
        let mut at = dir.to_path_buf();
        at.extend(f.path.split('/'));
        if let Some(parent) = at.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_one(&at, f)
    });
    if written.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    written
}

fn write_one(at: &Path, f: &File) -> io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(at)?;
    file.write_all(&f.bytes)?;
    #[cfg(unix)]
    if f.exec {
        use std::os::unix::fs::PermissionsExt;
        let mode = file.metadata()?.permissions().mode();
        // Whoever may read it may run it.
        let run = (mode & 0o444) >> 2;
        file.set_permissions(std::fs::Permissions::from_mode(mode | run))?;
    }
    crate::persist::sync_file(&file)
}

/// The folders from the first missing one down to `dir`, made; the ones that
/// were made, outermost first.
pub fn make_dirs(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut missing: Vec<PathBuf> = dir
        .ancestors()
        .take_while(|d| !d.exists())
        .map(Path::to_path_buf)
        .collect();
    missing.reverse();
    for (i, d) in missing.iter().enumerate() {
        match std::fs::create_dir(d) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                for made in missing[..i].iter().rev() {
                    let _ = std::fs::remove_dir(made);
                }
                return Err(e);
            }
            _ => {}
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str) -> File {
        File {
            path: path.into(),
            bytes: text.as_bytes().to_vec(),
            exec: false,
        }
    }

    #[test]
    fn a_skill_is_written_and_read_the_same() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("skills/pdf");
        let made = make_dirs(dir.parent().unwrap()).unwrap();
        assert_eq!(made, [tmp.path().join("skills")]);
        assert!(make_dirs(dir.parent().unwrap()).unwrap().is_empty());
        let mut files = vec![
            file("SKILL.md", "---\nname: pdf\n---\n"),
            file("references/forms/a.md", "ä"),
            file("scripts/run.sh", "#!/bin/sh\n"),
        ];
        files[2].exec = cfg!(unix);
        write_new(&dir, &files).unwrap();
        let back = read(&dir).unwrap();
        assert_eq!(back.files, files);
        assert!(back.links.is_empty() && back.over.is_none());
        assert_eq!(rev(&back.files), rev(&files));
        let (n, bytes, changed) = measure(&dir);
        assert_eq!((n, bytes), (3, 18 + 2 + 10));
        assert!(changed.is_some());
        // Never over another one.
        assert!(write_new(&dir, &files).is_err());
        assert_eq!(read(&dir).unwrap().files, files);
    }

    #[test]
    fn what_tools_leave_behind_is_no_part_of_a_skill() {
        let tmp = tempfile::tempdir().unwrap();
        for p in ["SKILL.md", ".git/config", "node_modules/a/b.js", "a.pyc"] {
            let at = tmp.path().join(p);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, "x").unwrap();
        }
        let got = read(tmp.path()).unwrap();
        assert_eq!(got.files, [file("SKILL.md", "x")]);
        assert_eq!(got.skipped, [".git", "node_modules"]);
        assert_eq!(measure(tmp.path()).0, 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_a_skill_is_named_and_never_followed() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("secret"), "s").unwrap();
        let dir = tmp.path().join("skill");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), "x").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("secret"), dir.join("notes.md")).unwrap();
        let got = read(&dir).unwrap();
        assert_eq!(got.links, ["notes.md"]);
        assert_eq!(got.files.len(), 1);
    }

    #[test]
    fn what_cannot_be_a_skill_says_why() {
        let good = file("SKILL.md", "x");
        assert!(check(std::slice::from_ref(&good)).is_ok());
        let why = |files: &[File]| check(files).unwrap_err();
        assert!(why(&[file("README.md", "x")]).contains("no SKILL.md"));
        let two = [good.clone(), file("a.md", "1"), file("A.md", "2")];
        assert!(why(&two).contains("two files"));
        for path in [
            ".claude-plugin/plugin.json",
            ".Claude-Plugin/plugin.j\u{17f}on",
        ] {
            let plugin = [good.clone(), file(path, "{}")];
            assert!(why(&plugin).contains("Plugins page"), "{path}");
        }
        let many: Vec<File> = (0..=FILES_MAX).map(|i| file(&format!("{i}"), "")).collect();
        let many = [vec![good.clone()], many].concat();
        assert!(why(&many).contains("files"));
        let big = File {
            bytes: vec![0; BYTES_MAX as usize],
            ..file("a.bin", "")
        };
        assert!(why(&[good, big]).contains("larger than 10 MB"));
        let latin = File {
            bytes: vec![0xff, 0xfe],
            ..file("SKILL.md", "")
        };
        assert!(why(&[latin]).contains("not a text"));
    }

    #[test]
    fn a_path_stays_in_the_skill_and_on_every_system() {
        for good in ["SKILL.md", "a/b c/ü.md", ".hidden", "a/.b/c"] {
            assert!(check_path(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "/etc/x",
            "../x",
            "a/../../x",
            "a//b",
            "./a",
            "a\\b",
            "C:x",
            "a/nul",
            "con.txt",
            "a.",
            "a /b",
            "q?.md",
            "a\nb",
            "a/b/c/d/e/f/g/h/i",
        ] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
        assert!(check_path(&"x".repeat(181)).is_err());
    }

    #[test]
    fn a_folder_too_big_to_be_a_skill_is_not_read_whole() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("SKILL.md"), "x").unwrap();
        let big = std::fs::File::create(tmp.path().join("big.bin")).unwrap();
        big.set_len(BYTES_MAX + 1).unwrap();
        let got = read(tmp.path()).unwrap();
        assert!(got.over.unwrap().contains("larger"));
    }

    #[test]
    fn half_a_skill_is_never_left_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("x");
        // A file where the second one needs a folder.
        let files = [file("a", "1"), file("a/b", "2"), file("SKILL.md", "x")];
        assert!(write_new(&dir, &files).is_err());
        assert!(!dir.exists());
    }
}
