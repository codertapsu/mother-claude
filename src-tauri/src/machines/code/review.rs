//! What a task's work changed, read for its review (docs/PLAN-TEAMS.md M3,
//! "The diff"): where a role's checkout stands when its work starts and
//! ends ([`head_state`]), and the diff between two commits Mother Claude
//! recorded there ([`range_diff`]): every file it changed, then each file's
//! patch as far as a byte budget allows.
//!
//! Git plumbing only, through [`GitRunner`] (argv only, the hooks never
//! run), and nothing a model wrote reaches git's argv unchecked: the two
//! commits are ones we recorded, checked as full object ids all the same; a
//! path a reviewer asks for must name a file the range changed, passes
//! [`safe_rel_path`], follows `--` and is matched literally
//! (`--literal-pathspecs`). Every diff runs with `--no-ext-diff
//! --no-textconv`: the repository's configuration is the role's to change,
//! and `diff.external`, a diff driver's `command` or a `textconv` filter
//! there would have Mother Claude run a program of the role's choosing. For
//! the same reason [`head_state`]'s `git status` runs with every clean,
//! smudge and process filter the configuration defines turned off.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::check::{is_oid, safe_rel_path};
use super::git::{GitOp, GitRunner};
use super::repo::{lossy, parse_status, repo_info};
use super::types::CodeError;

/// The patches' byte budget when the caller names none.
pub const DEFAULT_BUDGET: usize = 60_000;
/// The largest budget a caller may ask for.
pub const MAX_BUDGET: usize = 200_000;
/// How many files a caller may ask the patches of.
pub const MAX_ASKED: usize = 20;
/// How many changed files the summary lists (`filesTotal` counts them all).
pub const MAX_FILES: usize = 1_000;
/// How many of a checkout's uncommitted files [`HeadState`] names.
pub const DIRTY_LISTED: usize = 20;
/// Lines of context around each change.
const CONTEXT: &str = "-U10";
/// How much of git's patch output is read at most: what comes after is
/// never read (a generated file can make it hundreds of megabytes).
const PATCH_READ_MAX: usize = 16 << 20;

/// Where a checkout stands: when a task's work starts there, and when it
/// ends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadState {
    /// HEAD's commit; none on an unborn branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The branch HEAD points at (`refs/heads/…`); none when detached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Tracked files changed and not committed, staged or not: the first
    /// [`DIRTY_LISTED`] of them. Untracked files are not counted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dirty: Vec<String>,
    /// How many there are in all.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dirty_count: usize,
    /// What git is in the middle of there, in words ("a cherry-pick"): a
    /// commit made now may be only a part of the work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under_way: Option<String>,
}

impl HeadState {
    /// Work is left uncommitted: a diff between commits would not hold it.
    pub fn is_dirty(&self) -> bool {
        self.dirty_count > 0
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// `-c` settings that turn off every clean, smudge and process filter the
/// configuration defines (its own, the user's, the system's). `git status`
/// runs a file's clean filter to compare its content once its stat
/// information changed, and the repository's configuration is the role's
/// to change: a filter it defined there would run as Mother Claude. A file
/// a real filter keeps (Git LFS) may then read as changed until git
/// refreshes the index. A driver whose name `-c` cannot carry (an `=` in
/// it) fails the read rather than run.
pub(super) fn no_filters(op: &GitOp, top: &Path) -> Result<Vec<String>, CodeError> {
    let out = op
        .cmd(top)
        .args([
            "config",
            "-z",
            "--name-only",
            "--get-regexp",
            r"^filter\..+\.(clean|smudge|process)$",
        ])
        .output()?;
    // 1: none is defined.
    if !out.success && out.code != 1 {
        return Err(CodeError::Git {
            command: "config --get-regexp filter".to_string(),
            code: out.code,
            stderr: out.stderr.trim().to_string(),
        });
    }
    let mut drivers = std::collections::BTreeSet::new();
    for key in out.stdout.split(|b| *b == 0) {
        let key = String::from_utf8_lossy(key);
        let Some((driver, _)) = key
            .strip_prefix("filter.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        if driver.contains('=') {
            return Err(CodeError::Invalid {
                what: "filter driver's name",
                value: driver.to_string(),
            });
        }
        drivers.insert(driver.to_string());
    }
    Ok(drivers
        .iter()
        .flat_map(|d| {
            ["clean", "smudge", "process"]
                .map(|k| format!("filter.{d}.{k}="))
                .into_iter()
                .chain([format!("filter.{d}.required=false")])
        })
        .collect())
}

/// The checkout `path` is in: its HEAD, its branch and the tracked files
/// changed there and not committed. Read without changing it (no index
/// refresh is written: `GIT_OPTIONAL_LOCKS=0`), and with no filter of the
/// repository's run ([`no_filters`]).
pub fn head_state(git: &GitRunner, path: &Path) -> Result<HeadState, CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, path)?;
    let changed = tracked_changes(&op, &info.top)?;
    // (Commits still to pick stay in `sequencer` once the one that stopped
    // was committed by hand: git goes on calling that under way.)
    let picks = info.git_dir.join("sequencer").is_dir();
    let under_way = match super::work::under_way(&op, &info)? {
        None => picks.then_some("a cherry-pick"),
        what => what,
    };
    Ok(HeadState {
        under_way: under_way.map(str::to_string),
        head: info.head,
        branch: info.sym,
        dirty: changed.iter().take(DIRTY_LISTED).cloned().collect(),
        dirty_count: changed.len(),
    })
}

/// The tracked files changed in the working tree at `top` and not
/// committed, read as [`head_state`] reads them.
pub(super) fn tracked_changes(op: &GitOp, top: &Path) -> Result<Vec<String>, CodeError> {
    let mut cmd = op.cmd(top);
    for setting in no_filters(op, top)? {
        cmd = cmd.arg("-c").arg(setting);
    }
    let out = cmd
        .args([
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=no",
            "--ignore-submodules=dirty",
        ])
        .raw()?;
    Ok(parse_status(&lossy(&out)).into_keys().collect())
}

/// How a file changed between the two commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChange {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// A file became a link, a submodule or the other way round.
    TypeChanged,
    #[serde(other)]
    Other,
}

impl FileChange {
    fn from_status(s: &str) -> Self {
        match s.as_bytes().first() {
            Some(b'A') => Self::Added,
            Some(b'M') => Self::Modified,
            Some(b'D') => Self::Deleted,
            Some(b'R') => Self::Renamed,
            Some(b'T') => Self::TypeChanged,
            _ => Self::Other,
        }
    }
}

/// One file the range changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffFile {
    /// Its path at the head (where it was, when the range deleted it).
    pub path: String,
    /// Its path at the base, when the range renamed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub change: FileChange,
    /// Lines added and removed; none for a binary file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
    /// Its patch, when it fit the budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    /// The patch was cut at the budget: the one file asked for, or the
    /// first of them, was larger than all of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// The diff between two recorded commits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeDiff {
    pub base: String,
    pub head: String,
    /// The commits `head` has that `base` has not.
    pub commits: u64,
    /// `base` is in `head`'s history. Not after a rebase or a reset: the
    /// diff then still compares the two commits' files.
    pub linear: bool,
    /// Every file the range changed, in git's order (the first
    /// [`MAX_FILES`]).
    pub files: Vec<DiffFile>,
    /// How many files it changed in all.
    pub files_total: usize,
    /// Lines added and removed in all its text files.
    pub added: u64,
    pub removed: u64,
    /// The files whose patch was wanted and did not fit the budget.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted: Vec<String>,
    /// The budget the patches were held to, in bytes.
    pub budget: usize,
}

/// Which of the files a range changed are asked for, by their path from the
/// repository's top: the others are no part of the answer.
#[derive(Clone, Copy)]
pub struct Only<'a>(pub &'a dyn Fn(&str) -> bool);

impl std::fmt::Debug for Only<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Only(…)")
    }
}

/// What [`range_diff`] is asked.
#[derive(Clone, Copy, Debug)]
pub struct DiffRequest<'a> {
    pub base: &'a str,
    pub head: &'a str,
    /// Only these files' patches: paths at the base or the head of files
    /// the range changed (at most [`MAX_ASKED`]). Every file's when empty.
    pub files: &'a [String],
    /// The patches' byte budget: [`DEFAULT_BUDGET`] when none, at most
    /// [`MAX_BUDGET`]; 0 for the summary alone.
    pub max: Option<usize>,
    /// Of the files the range changed, these alone (a renamed one by either of
    /// its names); every one when none.
    pub only: Option<Only<'a>>,
}

/// One entry of `diff-tree --name-status -z`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    change: FileChange,
    path: String,
    from: Option<String>,
}

impl Entry {
    /// The paths a pathspec names it by: both of a rename's, so git pairs
    /// them again.
    fn paths(&self) -> impl Iterator<Item = &str> {
        self.from.as_deref().into_iter().chain([self.path.as_str()])
    }

    /// The `diff --git` sections git prints for it: a type change is a
    /// deletion and a creation.
    fn sections(&self) -> usize {
        if self.change == FileChange::TypeChanged {
            2
        } else {
            1
        }
    }
}

/// The diff from `req.base` to `req.head` in the repository `repo` is in:
/// the files it changed, with their lines added and removed, then their
/// patches (ten lines of context, renames found) as far as the budget
/// allows. Files are taken in git's order: each patch that fits whole is
/// given whole, the ones that do not are named in `omitted`; only when none
/// fits is the first one given cut at the budget, at a line's end.
pub fn range_diff(
    git: &GitRunner,
    repo: &Path,
    req: &DiffRequest<'_>,
) -> Result<RangeDiff, CodeError> {
    range_diff_reading(git, repo, req, PATCH_READ_MAX)
}

/// [`range_diff`], reading at most `read_max` bytes of git's patches.
pub(super) fn range_diff_reading(
    git: &GitRunner,
    repo: &Path,
    req: &DiffRequest<'_>,
    read_max: usize,
) -> Result<RangeDiff, CodeError> {
    for id in [req.base, req.head] {
        if !is_oid(id) {
            return Err(CodeError::Invalid {
                what: "commit",
                value: id.to_string(),
            });
        }
    }
    if req.files.len() > MAX_ASKED {
        return Err(CodeError::Invalid {
            what: "number of files",
            value: req.files.len().to_string(),
        });
    }
    if let Some(bad) = req.files.iter().find(|p| !safe_rel_path(p)) {
        return Err(CodeError::Invalid {
            what: "path",
            value: bad.clone(),
        });
    }
    let budget = req.max.unwrap_or(DEFAULT_BUDGET).min(MAX_BUDGET);
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    for id in [req.base, req.head] {
        if op.rev(&top, &format!("{id}^{{commit}}"))?.is_none() {
            return Err(CodeError::Invalid {
                what: "commit (not in this repository)",
                value: id.to_string(),
            });
        }
    }
    let range = format!("{}..{}", req.base, req.head);
    let commits = op
        .git(&top, &["rev-list", "--count", &range])?
        .trim()
        .parse::<u64>()
        .unwrap_or(0);
    let linear = op
        .cmd(&top)
        .args(["merge-base", "--is-ancestor", req.base, req.head])
        .ok()?;

    let entries = name_status(&op, &top, req, &[])?;
    let counts = numstat(&op, &top, req)?;
    let counts_fit =
        counts.len() == entries.len() && counts.iter().zip(&entries).all(|(c, e)| c.path == e.path);
    if !counts_fit {
        tracing::warn!(
            entries = entries.len(),
            counts = counts.len(),
            "git's numstat did not line up with its name-status: lines left uncounted"
        );
    }
    let mut files: Vec<DiffFile> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (added, removed) = if counts_fit {
                (counts[i].added, counts[i].removed)
            } else {
                (None, None)
            };
            DiffFile {
                path: e.path.clone(),
                from: e.from.clone(),
                change: e.change,
                added,
                removed,
                patch: None,
                cut: false,
            }
        })
        .collect();
    let is_asked = |e: &Entry| req.only.is_none_or(|only| e.paths().any(only.0));
    let mut shown: Vec<usize> = (0..files.len())
        .filter(|&i| is_asked(&entries[i]))
        .collect();
    let (added, removed) = shown.iter().fold((0, 0), |(a, r), &i| {
        let f = &files[i];
        (a + f.added.unwrap_or(0), r + f.removed.unwrap_or(0))
    });
    let files_total = shown.len();
    shown.truncate(MAX_FILES);

    // The files whose patches are wanted: the asked ones, else every one.
    let mut wanted = shown.clone();
    if !req.files.is_empty() {
        wanted.retain(|&i| entries[i].paths().any(|p| req.files.iter().any(|f| f == p)));
    }
    let mut omitted = Vec::new();
    if !wanted.is_empty() && budget > 0 {
        let read = &wanted[..named_at_once(req, &entries, &wanted)];
        let mut patches = patches(&op, &top, req, &entries, read, read_max)?;
        let mut left = budget;
        for &i in &wanted {
            match patches.of.remove(&i) {
                Some(p) if p.len() <= left => {
                    left -= p.len();
                    files[i].patch = Some(p);
                }
                Some(p) => {
                    patches.of.insert(i, p);
                    omitted.push(i);
                }
                None => omitted.push(i),
            }
        }
        // None fit: the first one, cut at the budget.
        if left == budget {
            if let Some(&i) = omitted.iter().find(|i| patches.of.contains_key(i)) {
                let p = cut_at(&patches.of[&i], budget);
                if !p.is_empty() {
                    files[i].patch = Some(p);
                    files[i].cut = true;
                    omitted.retain(|&o| o != i);
                }
            }
        }
    }
    let omitted = omitted.iter().map(|&i| files[i].path.clone()).collect();
    let each = files.into_iter().enumerate();
    Ok(RangeDiff {
        base: req.base.to_string(),
        head: req.head.to_string(),
        commits,
        linear,
        omitted,
        files: each
            .filter(|(i, _)| shown.binary_search(i).is_ok())
            .map(|(_, f)| f)
            .collect(),
        files_total,
        added,
        removed,
        budget,
    })
}

/// A diff-tree call over the range, renames found, no program of the
/// repository's run.
fn diff_tree<'a>(op: &'a GitOp, top: &Path, req: &DiffRequest<'_>) -> super::git::Git<'a> {
    op.cmd(top).args([
        "--literal-pathspecs",
        "diff-tree",
        "-r",
        "-M",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        req.base,
        req.head,
    ])
}

/// The files the range changed (under `paths`, when there are any).
fn name_status(
    op: &GitOp,
    top: &Path,
    req: &DiffRequest<'_>,
    paths: &[&str],
) -> Result<Vec<Entry>, CodeError> {
    let mut cmd = diff_tree(op, top, req).args(["--name-status", "-z"]);
    if !paths.is_empty() {
        cmd = cmd.arg("--").args(paths);
    }
    let out = cmd.raw()?;
    let mut parts = out
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned());
    let mut entries = Vec::new();
    while let Some(status) = parts.next() {
        if status.is_empty() {
            continue;
        }
        let Some(first) = parts.next() else { break };
        let entry = if status.starts_with('R') || status.starts_with('C') {
            let Some(second) = parts.next() else { break };
            Entry {
                change: FileChange::from_status(&status),
                path: second,
                from: Some(first),
            }
        } else {
            Entry {
                change: FileChange::from_status(&status),
                path: first,
                from: None,
            }
        };
        entries.push(entry);
    }
    Ok(entries)
}

/// A changed file's lines added and removed; none for a binary file.
struct Count {
    /// Its path at the head.
    path: String,
    added: Option<u64>,
    removed: Option<u64>,
}

/// Each changed file's path (at the head) and lines added and removed, in
/// the same order; none for a binary file.
fn numstat(op: &GitOp, top: &Path, req: &DiffRequest<'_>) -> Result<Vec<Count>, CodeError> {
    let out = diff_tree(op, top, req).args(["--numstat", "-z"]).raw()?;
    let mut parts = out
        .split(|b| *b == 0)
        .map(|p| String::from_utf8_lossy(p).into_owned());
    let mut rows = Vec::new();
    while let Some(row) = parts.next() {
        if row.is_empty() {
            continue;
        }
        let mut cols = row.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (cols.next(), cols.next(), cols.next()) else {
            break;
        };
        // A rename: an empty path, then the old and the new one.
        let path = if path.is_empty() {
            let _from = parts.next();
            match parts.next() {
                Some(to) => to,
                None => break,
            }
        } else {
            path.to_string()
        };
        rows.push(Count {
            path,
            added: a.parse().ok(),
            removed: r.parse().ok(),
        });
    }
    Ok(rows)
}

/// Whether the files whose patches git is asked for are named to it.
fn named(req: &DiffRequest<'_>) -> bool {
    !req.files.is_empty() || req.only.is_some()
}

/// How many of `wanted`, the first ones, git is asked the patches of: as many
/// as their names fit one command line (Windows'), all when none is named.
fn named_at_once(req: &DiffRequest<'_>, entries: &[Entry], wanted: &[usize]) -> usize {
    const NAMES_MAX: usize = 20_000;
    let mut long = 0;
    let fits = |i: &&usize| {
        long += entries[**i].paths().map(|p| p.len() + 3).sum::<usize>();
        !named(req) || long <= NAMES_MAX
    };
    wanted.iter().take_while(fits).count()
}

/// The patches git printed, by the index of their file.
#[derive(Default)]
struct Patches {
    of: std::collections::BTreeMap<usize, String>,
}

/// The patches of the `wanted` files (indexes into `entries`), reading at
/// most `read_max` bytes of git's output.
fn patches(
    op: &GitOp,
    top: &Path,
    req: &DiffRequest<'_>,
    entries: &[Entry],
    wanted: &[usize],
    read_max: usize,
) -> Result<Patches, CodeError> {
    // Every file: one call over the range. The ones asked for: those files
    // by name, and the list git gives for those names, so each section is
    // matched to the file git printed it for (a rename found among fewer
    // files may pair differently).
    let paths: Vec<&str> = match named(req) {
        false => Vec::new(),
        true => wanted.iter().flat_map(|&i| entries[i].paths()).collect(),
    };
    let listed = if paths.is_empty() {
        entries.to_vec()
    } else {
        name_status(op, top, req, &paths)?
    };
    let mut cmd = diff_tree(op, top, req).args(["-p", CONTEXT, "--submodule=short"]);
    if !paths.is_empty() {
        cmd = cmd.arg("--").args(&paths);
    }
    let (out, read_cut) = cmd.raw_capped(read_max)?;
    let sections = split_sections(&out);
    let wanted_sections: usize = listed.iter().map(Entry::sections).sum();
    if !read_cut && sections.len() != wanted_sections {
        tracing::warn!(
            sections = sections.len(),
            files = listed.len(),
            "git's patch did not line up with its file list: no patches given"
        );
        return Ok(Patches::default());
    }
    let mut by_path = std::collections::BTreeMap::new();
    let mut at = 0;
    for e in &listed {
        let n = e.sections();
        // The last section of a cut read is not whole.
        let whole = if read_cut {
            at + n < sections.len()
        } else {
            at + n <= sections.len()
        };
        if !whole {
            break;
        }
        let text: String = sections[at..at + n]
            .iter()
            .map(|s| String::from_utf8_lossy(s))
            .collect();
        by_path.insert(e.path.clone(), text);
        at += n;
    }
    let mut of = std::collections::BTreeMap::new();
    for &i in wanted {
        if let Some(p) = by_path.remove(&entries[i].path) {
            of.insert(i, p);
        }
    }
    Ok(Patches { of })
}

/// The `diff --git` sections of a patch. A line of a file's content never
/// starts with it: every one has a ` `, `+`, `-` or `\` first.
fn split_sections(out: &[u8]) -> Vec<&[u8]> {
    const HEAD: &[u8] = b"diff --git ";
    let mut starts = Vec::new();
    let mut line = 0;
    while line < out.len() {
        if out[line..].starts_with(HEAD) {
            starts.push(line);
        }
        match out[line..].iter().position(|b| *b == b'\n') {
            Some(n) => line += n + 1,
            None => break,
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(k, &s)| &out[s..starts.get(k + 1).copied().unwrap_or(out.len())])
        .collect()
}

/// `text` cut to at most `max` bytes, at the end of a line when one ends
/// within them, else at a character's.
fn cut_at(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    match head.rfind('\n') {
        Some(n) => head[..=n].to_string(),
        None => head.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_start_at_each_diff_header_only() {
        let out = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-diff --git a/y b/y\n+ok\ndiff --git a/z b/z\nBinary files a/z and b/z differ\n";
        let s = split_sections(out);
        assert_eq!(s.len(), 2);
        assert!(s[0].ends_with(b"+ok\n"));
        assert!(s[1].starts_with(b"diff --git a/z b/z\n"));
        assert!(split_sections(b"").is_empty());
    }

    #[test]
    fn a_cut_ends_a_line_or_a_character() {
        assert_eq!(cut_at("ab\ncd\nef\n", 7), "ab\ncd\n");
        assert_eq!(cut_at("ab\n", 7), "ab\n");
        assert_eq!(cut_at("abcdef", 4), "abcd");
        // Never inside a character: é is two bytes.
        assert_eq!(cut_at("aé", 2), "a");
    }

    #[test]
    fn a_status_letter_names_the_change() {
        assert_eq!(FileChange::from_status("R086"), FileChange::Renamed);
        assert_eq!(FileChange::from_status("T"), FileChange::TypeChanged);
        assert_eq!(FileChange::from_status("X"), FileChange::Other);
        let e = Entry {
            change: FileChange::Renamed,
            path: "new".into(),
            from: Some("old".into()),
        };
        assert_eq!(e.paths().collect::<Vec<_>>(), ["old", "new"]);
        assert_eq!(e.sections(), 1);
    }
}
