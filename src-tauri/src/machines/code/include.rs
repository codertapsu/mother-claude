//! What git ignores in a checkout, and which of it a fresh one wants
//! (`.worktreeinclude`, in `.gitignore`'s syntax: a `.env`, a local
//! certificate). Claude Code reads that file for the worktrees it makes;
//! a copy of a project ([`super::copy`]) reads it the same way: only files
//! that match *and* that git ignores, and out of a folder ignored as a whole
//! only what a pattern names by that folder — `.env` never finds the ones
//! inside `node_modules`.
//!
//! Nothing is read through a link: a link itself is carried as it is, when
//! it is relative and stays inside the checkout.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use super::git::GitOp;
use super::repo::at;
use super::types::CodeError;
use crate::orchestration::guard::glob_matches;

/// The file that names them, at the repository's top.
pub const WORKTREE_INCLUDE: &str = ".worktreeinclude";
/// The user's own settings of Claude Code for the project: what they
/// allowed there. A worktree reads the main checkout's; a copy its own.
pub const LOCAL_SETTINGS: &str = ".claude/settings.local.json";
/// Where Claude Code keeps its worktrees: never part of a copy.
const WORKTREES: &str = ".claude/worktrees";
/// The most of [`WORKTREE_INCLUDE`] that is read.
const MAX_INCLUDE_BYTES: u64 = 64 << 10;
/// The files and folders one look visits at most.
const MAX_WALK: usize = 1_000_000;

/// The files (and links) of a checkout that travel to a copy of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// Under the top, `/`-separated, with their sizes.
    pub files: Vec<(String, u64)>,
    /// Links, with where they point.
    pub links: Vec<(String, PathBuf)>,
}

impl Carried {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|(_, n)| n).sum()
    }
}

/// One line of [`WORKTREE_INCLUDE`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pattern {
    /// `!…`: what it names stays behind after all.
    not: bool,
    /// `…/`: it names folders only.
    folder: bool,
    glob: String,
}

impl Pattern {
    fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end_matches(['\r', '\n']);
        let kept = line.trim_end();
        // (A space at the end counts when it is escaped.)
        let line = if kept.ends_with('\\') && kept.len() < line.len() {
            format!("{} ", kept.trim_end_matches('\\'))
        } else {
            kept.to_string()
        };
        let (not, rest) = match line.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, line.as_str()),
        };
        let rest = match rest {
            r if !not && r.starts_with('#') => return None,
            r if r.starts_with("\\#") || r.starts_with("\\!") => &r[1..],
            r => r,
        };
        let glob = rest.trim_end_matches('/');
        if glob.trim_start_matches('/').is_empty() {
            return None;
        }
        Some(Self {
            not,
            folder: glob.len() < rest.len(),
            glob: glob.to_string(),
        })
    }

    /// Whether it names `path` (`folder`: a folder) or a folder it is in.
    fn names(&self, path: &[String], folder: bool) -> bool {
        let fold = cfg!(any(windows, target_os = "macos"));
        if !self.folder || folder {
            return glob_matches(&self.glob, path, fold);
        }
        path.split_last()
            .is_some_and(|(_, above)| glob_matches(&self.glob, above, fold))
    }

    /// Whether it may name something inside `folder`, a folder git ignores
    /// as a whole that it does not name itself: it leads there by name.
    fn reaches_into(&self, folder: &[String]) -> bool {
        if self.not {
            return false;
        }
        let glob = self.glob.trim_start_matches('/');
        match glob.strip_prefix("**/") {
            Some(rest) => {
                let first = rest.split('/').next().unwrap_or_default();
                rest.contains('/') && folder.iter().any(|c| c == first)
            }
            // (Without a `/` it names a file at any depth.)
            None => {
                let named: Vec<&str> = glob.split('/').collect();
                (named.len() > folder.len())
                    && folder.iter().zip(&named).all(|(c, g)| {
                        glob_matches(&format!("/{g}"), std::slice::from_ref(c), cfg!(windows))
                    })
            }
        }
    }
}

/// The last pattern that names it decides, as in `.gitignore`.
fn wanted(patterns: &[Pattern], path: &[String], folder: bool) -> bool {
    let last = patterns.iter().rev().find(|p| p.names(path, folder));
    last.is_some_and(|p| !p.not)
}

fn parts(path: &str) -> Vec<String> {
    path.split('/').map(str::to_string).collect()
}

/// What git ignores at `top`: files, and the folders it ignores as a whole
/// (they end in `/`; nothing inside them is listed). Role worktrees are
/// none of it.
pub(super) fn ignored(op: &GitOp, top: &Path) -> Result<Vec<String>, CodeError> {
    let out = op
        .cmd(top)
        .args([
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ])
        .raw()?;
    let listed: Vec<String> = out
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .filter(|p| !p.starts_with(&format!("{WORKTREES}/")))
        .collect();
    // A folder that merely holds nothing but ignored files is listed too,
    // with what it holds.
    let folders: Vec<&String> = listed.iter().filter(|p| p.ends_with('/')).collect();
    if folders.is_empty() {
        return Ok(listed);
    }
    let input: Vec<u8> = folders
        .iter()
        .flat_map(|p| p.bytes().chain(std::iter::once(0)))
        .collect();
    let out = op
        .cmd(top)
        .args(["check-ignore", "-z", "--stdin"])
        .input(input)
        .output()?;
    let whole: Vec<String> = out
        .stdout
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect();
    let inside = |p: &str| {
        whole
            .iter()
            .any(|w| p != w && !w.is_empty() && p.starts_with(w))
    };
    Ok(listed
        .iter()
        .filter(|p| (!p.ends_with('/') || whole.contains(*p)) && !inside(p))
        .cloned()
        .collect())
}

/// What the checkout at `top` wants in a copy of it: what its
/// [`WORKTREE_INCLUDE`] names of the files git ignores, and
/// [`LOCAL_SETTINGS`].
pub fn carried(op: &GitOp, top: &Path) -> Result<Carried, CodeError> {
    let patterns: Vec<Pattern> = include_file(top)
        .lines()
        .filter_map(Pattern::parse)
        .collect();
    let mut out = Carried::default();
    let mut seen = 0usize;
    for entry in ignored(op, top)? {
        if entry == LOCAL_SETTINGS {
            take(top, &entry, &mut out);
            continue;
        }
        let Some(folder) = entry.strip_suffix('/') else {
            if wanted(&patterns, &parts(&entry), false) {
                take(top, &entry, &mut out);
            }
            continue;
        };
        let path = parts(folder);
        if wanted(&patterns, &path, true) {
            walk(top, folder, &mut seen, &mut |_| true, &mut out);
        } else if patterns.iter().any(|p| p.reaches_into(&path)) {
            let reach: Vec<Pattern> = patterns
                .iter()
                .filter(|p| p.not || p.reaches_into(&path))
                .cloned()
                .collect();
            let mut only = |p: &str| wanted(&reach, &parts(p), false);
            walk(top, folder, &mut seen, &mut only, &mut out);
        }
        if folder == ".claude" && !out.files.iter().any(|(p, _)| p == LOCAL_SETTINGS) {
            take(top, LOCAL_SETTINGS, &mut out);
        }
    }
    Ok(out)
}

/// [`WORKTREE_INCLUDE`]'s text; empty when there is none that is a plain
/// file.
fn include_file(top: &Path) -> String {
    let path = top.join(WORKTREE_INCLUDE);
    let plain =
        std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_INCLUDE_BYTES);
    if !plain {
        return String::new();
    }
    std::fs::read(&path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

/// The plain file or the link at `rel`, reached through plain folders.
fn take(top: &Path, rel: &str, out: &mut Carried) {
    let comps = parts(rel);
    let mut cur = top.to_path_buf();
    for (i, c) in comps.iter().enumerate() {
        cur.push(c);
        let Ok(meta) = std::fs::symlink_metadata(&cur) else {
            return;
        };
        if i + 1 < comps.len() {
            if !meta.is_dir() {
                return;
            }
        } else if meta.is_file() {
            out.files.push((rel.to_string(), meta.len()));
        } else if meta.file_type().is_symlink() {
            if let Some(to) = std::fs::read_link(&cur)
                .ok()
                .filter(|to| stays_inside(rel, to))
            {
                out.links.push((rel.to_string(), to));
            }
        }
    }
}

/// Whether a link at `rel` that points to `to` stays inside the checkout.
fn stays_inside(rel: &str, to: &Path) -> bool {
    let mut depth = rel.split('/').count() as i64 - 1;
    for c in to.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// Every plain file and link below `folder` that `only` takes.
fn walk(
    top: &Path,
    folder: &str,
    seen: &mut usize,
    only: &mut dyn FnMut(&str) -> bool,
    out: &mut Carried,
) {
    let mut stack = vec![folder.to_string()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(at(top, &dir)) else {
            continue;
        };
        for e in entries.flatten() {
            *seen += 1;
            if *seen > MAX_WALK {
                return;
            }
            let Ok(kind) = e.file_type() else {
                continue;
            };
            let rel = format!("{dir}/{}", e.file_name().to_string_lossy());
            if kind.is_dir() {
                if rel != WORKTREES {
                    stack.push(rel);
                }
            } else if only(&rel) {
                take(top, &rel, out);
            }
        }
    }
}

/// About how much what git ignores at `top` takes on the disk (dependencies,
/// build output), looked at for `budget` at most once git has named it;
/// whether there is more.
pub fn ignored_bytes(op: &GitOp, top: &Path, budget: Duration) -> Result<(u64, bool), CodeError> {
    let mut stack: Vec<PathBuf> = ignored(op, top)?
        .iter()
        .map(|p| at(top, p.trim_end_matches('/')))
        .collect();
    let until = Instant::now() + budget;
    let mut bytes = 0u64;
    while let Some(path) = stack.pop() {
        if Instant::now() > until {
            return Ok((bytes, true));
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() && path != at(top, WORKTREES) {
            let entries = std::fs::read_dir(&path).into_iter().flatten().flatten();
            stack.extend(entries.map(|e| e.path()));
        } else if meta.is_file() {
            bytes += meta.len();
        }
    }
    Ok((bytes, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::code::GitRunner;

    fn put(top: &Path, rel: &str, text: &str) {
        let p = at(top, rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// The paths a project's `.worktreeinclude` of `lines` carries.
    fn names(lines: &str, prepare: impl Fn(&Path)) -> Vec<String> {
        let tmp = tempfile::tempdir().unwrap();
        let top = tmp.path().join("shop");
        std::fs::create_dir(&top).unwrap();
        let op = GitRunner::new().isolated().begin().unwrap();
        op.git(&top, &["init", "-q"]).unwrap();
        put(
            &top,
            ".gitignore",
            "node_modules/\n.env*\n!.env.example\nvendor/\nconfig/secrets.json\n\
             .claude/settings.local.json\n",
        );
        put(&top, "src/main.ts", "1\n");
        put(&top, ".env.example", "KEY=\n");
        op.git(&top, &["add", "-A"]).unwrap();
        op.git(&top, &["commit", "-q", "-m", "x"]).unwrap();
        for (rel, text) in [
            (".env", "KEY=1\n"),
            ("apps/pay/.env.local", "KEY=2\n"),
            ("config/secrets.json", "{}\n"),
            ("node_modules/x/index.js", "1\n"),
            ("node_modules/x/.env", "no\n"),
            ("vendor/a/config.json", "{}\n"),
            ("vendor/a/b/other.json", "{}\n"),
            ("notes.txt", "not ignored\n"),
            (".claude/worktrees/dev/.env", "a role's\n"),
        ] {
            put(&top, rel, text);
        }
        if !lines.is_empty() {
            put(&top, WORKTREE_INCLUDE, lines);
        }
        prepare(&top);
        let c = carried(&op, &top).unwrap();
        let links = c.links.into_iter().map(|(p, _)| p);
        let mut out: Vec<String> = c.files.into_iter().map(|(p, _)| p).chain(links).collect();
        out.sort();
        out
    }

    #[test]
    fn a_copy_takes_the_ignored_files_the_project_names() {
        let none = |_: &Path| {};
        assert!(names("", none).is_empty(), "nothing without the file");
        // At any depth, but never out of a folder ignored as a whole.
        assert_eq!(
            names("# local\n.env*\n\nconfig/secrets.json\n", none),
            [".env", "apps/pay/.env.local", "config/secrets.json"]
        );
        // Only what git ignores: a tracked and a new file are no part of it.
        assert!(names("src/main.ts\nnotes.txt\n", none).is_empty());
        assert_eq!(
            names(".env*\n!apps/pay/.env.local\n", none),
            [".env"],
            "the last line that names it decides"
        );
        // A folder named is taken whole; one a pattern leads into, in part.
        assert_eq!(
            names("vendor/\n", none),
            ["vendor/a/b/other.json", "vendor/a/config.json"]
        );
        assert_eq!(
            names("vendor/**/config.json\n", none),
            ["vendor/a/config.json"]
        );
        assert_eq!(names("/vendor/a/*.json\n", none), ["vendor/a/config.json"]);
        assert!(names("**/config.json\n", none).is_empty());
        assert_eq!(
            names("**/vendor/**/other.json\n", none),
            ["vendor/a/b/other.json"]
        );
    }

    #[test]
    fn what_the_user_allowed_in_the_project_travels_and_no_link_leads_out() {
        let with = |top: &Path| {
            put(top, LOCAL_SETTINGS, "{}\n");
            #[cfg(unix)]
            {
                use std::os::unix::fs::symlink;
                std::fs::create_dir_all(top.join("node_modules/.bin")).unwrap();
                symlink("../x/index.js", top.join("node_modules/.bin/x")).unwrap();
                symlink("/etc/hosts", top.join("node_modules/.bin/hosts")).unwrap();
                symlink("../../../out", top.join("node_modules/.bin/out")).unwrap();
            }
        };
        assert_eq!(names("", with), [LOCAL_SETTINGS]);
        let all = names("node_modules/\n", with);
        let mut want = vec![
            LOCAL_SETTINGS,
            "node_modules/x/.env",
            "node_modules/x/index.js",
        ];
        if cfg!(unix) {
            want.insert(1, "node_modules/.bin/x");
        }
        assert_eq!(all, want);
    }

    #[test]
    fn patterns_read_as_gitignore_reads_them() {
        let p = |line: &str| Pattern::parse(line);
        assert_eq!(p("# x"), None);
        assert_eq!(p("  "), None);
        assert_eq!(p("/"), None);
        let of = |not, folder, glob: &str| Pattern {
            not,
            folder,
            glob: glob.into(),
        };
        assert_eq!(p("\\#x"), Some(of(false, false, "#x")));
        assert_eq!(p("!dist/"), Some(of(true, true, "dist")));
        assert_eq!(p("a.txt  \r"), Some(of(false, false, "a.txt")));
        // A folder's pattern names no file of that name.
        let folder = p("cache/").unwrap();
        assert!(!folder.names(&parts("cache"), false));
        assert!(folder.names(&parts("cache"), true));
        assert!(folder.names(&parts("cache/a"), false));
    }
}
