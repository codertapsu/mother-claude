//! An extension's files: unpacked from its `.mcpb` (a zip), or copied from
//! where the Claude app keeps them, into a new folder of Mother Claude's own.
//!
//! What comes out stays inside that folder: no link is followed or made, no
//! name climbs out, and none is one this computer takes for something else
//! (`C:` and `nul` on Windows, two in one but for their case on most disks).
//! What a zip says of a size is not believed: what is written counts.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use crate::claude::paths;

/// The most an extension may hold.
const FILES_MAX: usize = 100_000;
const BYTES_MAX: u64 = 2 * 1024 * 1024 * 1024;
const DEPTH_MAX: usize = 60;
const PATH_MAX: usize = 1000;
/// The most its manifest may be.
const MANIFEST_MAX: u64 = 4 * 1024 * 1024;
pub const MANIFEST: &str = "manifest.json";

/// What was written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    pub files: usize,
    pub bytes: u64,
}

fn too_much() -> String {
    format!(
        "It holds too much: {FILES_MAX} files and {} GB is the most Mother Claude takes.",
        BYTES_MAX / (1024 * 1024 * 1024)
    )
}

/// A path inside an extension; `Err` for one that is none on this computer.
fn own_path(raw: &str) -> Result<PathBuf, String> {
    let odd = || format!("It holds a file with a name Mother Claude does not take: {raw:.120}.");
    let path = raw.replace('\\', "/");
    if path.starts_with('/') || path.len() > PATH_MAX {
        return Err(odd());
    }
    let mut out = PathBuf::new();
    let mut depth = 0;
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        depth += 1;
        let here = !cfg!(windows)
            || (paths::portable_name(part) == part
                && !part.contains(['<', '>', ':', '"', '|', '?', '*']));
        if part == ".." || part.chars().any(char::is_control) || depth > DEPTH_MAX || !here {
            return Err(odd());
        }
        out.push(part);
    }
    if depth == 0 {
        return Err(odd());
    }
    Ok(out)
}

/// The folder being filled.
struct Filling<'a> {
    to: &'a Path,
    size: Size,
}

impl<'a> Filling<'a> {
    fn new(to: &'a Path) -> io::Result<Self> {
        std::fs::create_dir_all(to)?;
        Ok(Self {
            to,
            size: Size::default(),
        })
    }

    fn put(&mut self, path: &Path, exec: bool, from: &mut dyn io::Read) -> Result<(), String> {
        let at = |e: io::Error| match e.kind() {
            io::ErrorKind::AlreadyExists => {
                format!(
                    "It holds two files this computer takes for one: {}.",
                    path.display()
                )
            }
            _ => format!("{} could not be written: {e}", path.display()),
        };
        self.size.files += 1;
        if self.size.files > FILES_MAX {
            return Err(too_much());
        }
        let to = self.to.join(path);
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(at)?;
        }
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            o.mode(if exec { 0o755 } else { 0o644 });
        }
        #[cfg(not(unix))]
        let _ = exec;
        let mut file = o.open(&to).map_err(at)?;
        let left = BYTES_MAX - self.size.bytes;
        let n = io::copy(&mut from.take(left + 1), &mut file).map_err(at)?;
        if n > left {
            return Err(too_much());
        }
        self.size.bytes += n;
        file.flush().map_err(at)
    }
}

/// Unpack an `.mcpb` into `to`, a folder that is not there yet. One whose
/// files are all in one folder is taken from that folder.
pub fn unpack(file: &Path, to: &Path) -> Result<Size, String> {
    let broken = |e: zip::result::ZipError| format!("It is no readable .mcpb file: {e}.");
    let mut open = File::open(file).map_err(|e| e.to_string())?;
    // Before its index is read, which is as long as the zip likes.
    if entries_in(&mut open).is_ok_and(|n| n.is_some_and(|n| n > FILES_MAX as u64 * 2)) {
        return Err(too_much());
    }
    open.rewind().map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(open)).map_err(broken)?;
    if zip.len() > FILES_MAX * 2 {
        return Err(too_much());
    }
    let mut listed: Vec<(usize, String, bool)> = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(broken)?;
        // A link would lead somewhere else; what a Mac adds to its zips
        // belongs to nobody.
        let name = f.name().map_err(broken)?.replace('\\', "/");
        if f.is_dir() || f.is_symlink() || name.starts_with("__MACOSX/") {
            continue;
        }
        let exec = f.unix_mode().is_some_and(|m| m & 0o111 != 0);
        listed.push((i, name, exec));
    }
    let top = top_of(listed.iter().map(|(_, n, _)| n.as_str()))
        .ok_or("It holds no manifest.json, so it is no desktop extension.")?;
    let mut filling = Filling::new(to).map_err(|e| e.to_string())?;
    for (i, name, exec) in listed {
        let Some(name) = name.strip_prefix(top.as_str()) else {
            continue;
        };
        let path = own_path(name)?;
        let mut f = zip.by_index(i).map_err(broken)?;
        filling.put(&path, exec, &mut f)?;
    }
    Ok(filling.size)
}

/// How many entries a zip says it has, from the record at its end (and the one
/// before that for a large one).
fn entries_in(file: &mut File) -> io::Result<Option<u64>> {
    // The record, the longest note behind it, and a signature after both.
    const TAIL: u64 = 256 * 1024;
    let length = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.take(TAIL).read_to_end(&mut tail)?;
    let last = |mark: &[u8]| tail.windows(mark.len()).rposition(|w| w == mark);
    let bytes = |at: usize, n: usize| tail.get(at..at + n);
    let Some(end) = last(b"PK\x05\x06") else {
        return Ok(None);
    };
    let few = bytes(end + 10, 2).map(|b| u64::from(u16::from_le_bytes([b[0], b[1]])));
    if few != Some(u64::from(u16::MAX)) {
        return Ok(few);
    }
    let many = last(b"PK\x06\x06").and_then(|at| bytes(at + 32, 8));
    let many = many.and_then(|b| b.try_into().ok()).map(u64::from_le_bytes);
    Ok(many.or(few))
}

/// The folder in a zip that is the extension: where its `manifest.json` is,
/// at the top or in the one folder there.
fn top_of<'a>(names: impl Iterator<Item = &'a str> + Clone) -> Option<String> {
    if names.clone().any(|n| n == MANIFEST) {
        return Some(String::new());
    }
    names
        .filter_map(|n| n.strip_suffix(MANIFEST))
        .find(|folder| folder.matches('/').count() == 1 && folder.ends_with('/'))
        .map(str::to_string)
}

/// What a program makes for itself beside its files: made again where it runs.
fn is_made(folder: &std::ffi::OsStr) -> bool {
    folder == ".venv" || folder == "__pycache__"
}

/// Copy an extension's folder into `to`, a folder that is not there yet.
/// Links in it are left out.
pub fn copy(from: &Path, to: &Path) -> Result<Size, String> {
    if !from.join(MANIFEST).is_file() {
        return Err("There is no manifest.json in its folder.".into());
    }
    let mut filling = Filling::new(to).map_err(|e| e.to_string())?;
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(from.join(&folder)).map_err(|e| e.to_string())?;
        for e in entries {
            let e = e.map_err(|e| e.to_string())?;
            let kind = e.file_type().map_err(|e| e.to_string())?;
            let name = e.file_name();
            let inside = folder.join(&name);
            if kind.is_dir() && is_made(&name) {
                continue;
            } else if kind.is_dir() {
                folders.push(inside);
            } else if kind.is_file() && name != ".DS_Store" {
                let path = own_path(&inside.to_string_lossy())?;
                let mut f = File::open(e.path()).map_err(|e| e.to_string())?;
                let exec = is_exec(&f);
                filling.put(&path, exec, &mut f)?;
            }
        }
    }
    Ok(filling.size)
}

#[cfg(unix)]
fn is_exec(f: &File) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    f.metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn is_exec(_: &File) -> bool {
    false
}

/// Make a program of the extension's one that may run: a zip made on Windows
/// says of no file that it does.
#[cfg(unix)]
pub fn may_run(program: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let Ok(m) = std::fs::symlink_metadata(program) else {
        return;
    };
    if m.is_file() {
        let mode = m.permissions().mode() | 0o755;
        let _ = std::fs::set_permissions(program, std::fs::Permissions::from_mode(mode));
    }
}
#[cfg(not(unix))]
pub fn may_run(_: &Path) {}

/// The manifest in an extension's folder.
pub fn manifest(folder: &Path) -> Result<super::manifest::Manifest, String> {
    let file = File::open(folder.join(MANIFEST))
        .map_err(|e| format!("Its manifest.json could not be read: {e}."))?;
    let mut bytes = Vec::new();
    file.take(MANIFEST_MAX)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Its manifest.json could not be read: {e}."))?;
    super::manifest::parse(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip with these files; one with `!` before its name may be run.
    fn zip_of(files: &[(&str, &str)]) -> tempfile::NamedTempFile {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut z = zip::ZipWriter::new(out.reopen().unwrap());
        for (name, text) in files {
            let mode = if name.starts_with('!') { 0o755 } else { 0o644 };
            let o = zip::write::SimpleFileOptions::default().unix_permissions(mode);
            z.start_file(name.trim_start_matches('!'), o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        out
    }

    fn text(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn a_bundle_unpacks_as_it_was_packed() {
        let dir = tempfile::tempdir().unwrap();
        let zip = zip_of(&[
            ("manifest.json", "{}"),
            ("server/index.js", "go()"),
            ("!server/bin/tool", "#!/bin/sh"),
            ("__MACOSX/server/._index.js", "x"),
        ]);
        let to = dir.path().join("a");
        let size = unpack(zip.path(), &to).unwrap();
        assert_eq!((size.files, size.bytes), (3, 15));
        assert_eq!(text(&to, "server/index.js"), "go()");
        assert!(!to.join("__MACOSX").exists());
        #[cfg(unix)]
        {
            let f = |n: &str| is_exec(&File::open(to.join(n)).unwrap());
            assert!(f("server/bin/tool") && !f("server/index.js"));
        }
        // Packed with the folder around it.
        let zip = zip_of(&[("x/manifest.json", "{}"), ("x/a.js", "1"), ("read.me", "")]);
        let to = dir.path().join("b");
        assert_eq!(unpack(zip.path(), &to).unwrap().files, 2);
        assert_eq!(text(&to, "a.js"), "1");
    }

    #[test]
    fn a_zip_that_says_it_is_endless_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let zip = zip_of(&[("manifest.json", "{}"), ("a", "1")]);
        let count =
            |f: &tempfile::NamedTempFile| entries_in(&mut File::open(f.path()).unwrap()).unwrap();
        assert_eq!(count(&zip), Some(2));
        // Signed, it has more behind its end.
        let mut signed = zip.reopen().unwrap();
        signed.seek(SeekFrom::End(0)).unwrap();
        signed.write_all(&[7; 3000]).unwrap();
        assert_eq!(count(&zip), Some(2));
        let mut endless = tempfile::NamedTempFile::new().unwrap();
        let mut large = b"PK\x06\x06".to_vec();
        large.extend([0; 28]);
        large.extend(9_000_000u64.to_le_bytes());
        let mut end = b"PK\x05\x06".to_vec();
        end.extend([0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        end.extend([0; 10]);
        endless.write_all(&[large, end].concat()).unwrap();
        assert_eq!(count(&endless), Some(9_000_000));
        let why = unpack(endless.path(), &dir.path().join("a")).unwrap_err();
        assert!(why.contains("holds too much"), "{why}");
        let mut other = tempfile::NamedTempFile::new().unwrap();
        other.write_all(b"not a zip").unwrap();
        assert_eq!(count(&other), None);
    }

    #[test]
    fn nothing_leaves_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let climbs = [
            "../out.txt",
            "a/../../out.txt",
            "/etc/out.txt",
            "a\\..\\..\\out.txt",
        ];
        // Names Windows takes for a drive, a device or another file.
        let odd = ["C:/out.txt", "nul", "a/con.txt", "a./b"];
        let odd = odd.iter().filter(|_| cfg!(windows));
        for (i, name) in climbs.iter().chain(odd).enumerate() {
            let zip = zip_of(&[("manifest.json", "{}"), (name, "x")]);
            let to = dir.path().join(i.to_string());
            let why = unpack(zip.path(), &to).unwrap_err();
            assert!(
                why.contains("a name Mother Claude does not take"),
                "{name}: {why}"
            );
        }
        assert!(!dir.path().join("out.txt").exists());
        // Whether two names are one is for the disk to say.
        let two = zip_of(&[("manifest.json", "{}"), ("a/B.js", ""), ("a/b.js", "")]);
        std::fs::write(dir.path().join("CASE"), "").unwrap();
        let one = dir.path().join("case").exists();
        match unpack(two.path(), &dir.path().join("two")) {
            Err(why) => assert!(one && why.contains("takes for one"), "{why}"),
            Ok(size) => assert_eq!((one, size.files), (false, 3)),
        }
    }

    #[test]
    fn what_is_no_extension_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let zip = zip_of(&[("readme.md", "hi"), ("a/b/manifest.json", "{}")]);
        let why = unpack(zip.path(), &dir.path().join("a")).unwrap_err();
        assert!(why.contains("no manifest.json"), "{why}");
        let mut other = tempfile::NamedTempFile::new().unwrap();
        other.write_all(b"not a zip").unwrap();
        let why = unpack(other.path(), &dir.path().join("b")).unwrap_err();
        assert!(why.contains("no readable .mcpb"), "{why}");
        assert!(copy(dir.path(), &dir.path().join("c")).is_err());
    }

    #[test]
    fn a_folder_of_the_claude_app_is_copied_without_its_links() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        std::fs::create_dir_all(from.join("node_modules/x")).unwrap();
        std::fs::write(from.join("manifest.json"), r#"{"name":"x"}"#).unwrap();
        std::fs::write(from.join("node_modules/x/i.js"), "1").unwrap();
        std::fs::write(from.join(".DS_Store"), "").unwrap();
        std::fs::create_dir_all(from.join(".venv/bin")).unwrap();
        std::fs::write(from.join(".venv/bin/python"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", from.join("hosts")).unwrap();
        let to = dir.path().join("to");
        assert_eq!(copy(&from, &to).unwrap().files, 2);
        assert_eq!(text(&to, "node_modules/x/i.js"), "1");
        assert!(!to.join("hosts").exists() && !to.join(".venv").exists());
    }

    #[cfg(unix)]
    #[test]
    fn its_program_may_run_and_a_link_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tool");
        std::fs::write(&program, "").unwrap();
        assert!(!is_exec(&File::open(&program).unwrap()));
        may_run(&program);
        assert!(is_exec(&File::open(&program).unwrap()));
        let other = dir.path().join("other");
        std::fs::write(&other, "").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        may_run(&link);
        assert!(!is_exec(&File::open(&other).unwrap()));
        may_run(&dir.path().join("none"));
    }
}
