//! A task's deliverables (docs/TEAMS.md "Deliverables"): the files its
//! packet names, relative to its role's folder, which Mother Claude checks
//! at its `task_done` — in the commit the board records when the role
//! commits its work, else as each file is in the folder
//! (`machines::code::in_commit`, `in_folder`). `done` needs each one there,
//! not empty and changed by the task; a check that could not run never
//! refuses.

use super::*;

/// How many files a task names to deliver, at most.
pub const MAX_DELIVERABLES: usize = crate::machines::code::MAX_DELIVERABLES;
/// The longest path a task names to deliver.
const DELIVERABLE_MAX: usize = 300;

/// What Mother Claude found of one file a task names to deliver.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeliveredState {
    /// There, not empty, and changed by the task's work.
    Ok,
    /// Not there.
    Missing,
    /// There, with nothing in it.
    Empty,
    /// The same as where the task's work started.
    Unchanged,
    /// A link, a folder or a submodule.
    NotAFile,
    /// Mother Claude could not check it (no commit or folder to read, a
    /// computer that cannot say). (A state a newer version writes reads
    /// as this: never as there.)
    #[default]
    #[serde(other)]
    NotChecked,
}

impl DeliveredState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Empty => "empty",
            Self::Unchanged => "unchanged",
            Self::NotAFile => "notAFile",
            Self::NotChecked => "notChecked",
        }
    }

    /// It keeps a task from being done.
    pub fn refuses(self) -> bool {
        matches!(
            self,
            Self::Missing | Self::Empty | Self::Unchanged | Self::NotAFile
        )
    }

    /// What became of a file, after its path: "is missing".
    pub fn words(self) -> &'static str {
        match self {
            Self::Ok => "is there",
            Self::Missing => "is missing",
            Self::Empty => "is empty",
            Self::Unchanged => "is unchanged since the task started",
            Self::NotAFile => "is a link or a folder, not a file",
            Self::NotChecked => "was not checked",
        }
    }
}

impl From<crate::machines::code::FileState> for DeliveredState {
    fn from(s: crate::machines::code::FileState) -> Self {
        use crate::machines::code::FileState as F;
        match s {
            F::Ok => Self::Ok,
            F::Missing => Self::Missing,
            F::Empty => Self::Empty,
            F::Unchanged => Self::Unchanged,
            F::NotAFile => Self::NotAFile,
            F::NotChecked => Self::NotChecked,
        }
    }
}

/// One file a task names to deliver, as Mother Claude found it at its
/// `task_done`: never its finisher's claim.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Delivered {
    /// As the task names it.
    pub path: String,
    pub state: DeliveredState,
    /// Its size.
    #[serde(skip_serializing_if = "is_zero_u64")]
    pub bytes: u64,
    /// Read in the commit the board recorded: its object there, which is
    /// what a later read of it reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    /// Read in its folder: its content's SHA-256, when it was known in time
    /// (a film takes seconds), so a later read says whether it changed since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

impl Delivered {
    /// `path`, not checked.
    pub fn unchecked(path: &str) -> Self {
        Self {
            path: path.to_string(),
            ..Self::default()
        }
    }

    /// What a check found, as the board keeps it: its object id and its
    /// hash only when they are one.
    pub fn from_check(c: crate::machines::code::FileCheck) -> Self {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        Self {
            path: c.path,
            state: c.state.into(),
            bytes: c.bytes,
            blob: c.blob.filter(|b| is_oid(b)),
            sha256: c.sha256.filter(|h| hex(h, 64)),
            extra: BTreeMap::new(),
        }
    }
}

/// The files a task names to deliver, as the board keeps them: each a path
/// relative to its role's folder, with `/` between folders, never leaving
/// it — at most [`MAX_DELIVERABLES`], each once — or why they cannot be.
pub fn deliverables_of(given: &[String]) -> Result<Vec<String>, BoardError> {
    let mut out: Vec<String> = Vec::new();
    for raw in given {
        let p = raw.trim();
        if p.is_empty() {
            continue;
        }
        let p = p.strip_prefix("./").unwrap_or(p);
        if p.contains('\\') {
            return Err(BoardError::Invalid(format!(
                "Deliverable {p:?}: write it with / between folders."
            )));
        }
        if p.chars().count() > DELIVERABLE_MAX
            || p.chars().any(char::is_control)
            || !crate::machines::code::safe_rel_path(p)
        {
            return Err(BoardError::Invalid(format!(
                "Deliverable {p:?} is no path in its role's folder: name a file relative to \
                 that folder, with / between folders (no .., no leading /, nothing in .git), \
                 at most {DELIVERABLE_MAX} characters."
            )));
        }
        if !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    if out.len() > MAX_DELIVERABLES {
        return Err(BoardError::Invalid(format!(
            "A task names at most {MAX_DELIVERABLES} files to deliver: split it, or name the \
             ones its review needs."
        )));
    }
    Ok(out)
}

/// What Mother Claude found of `task`'s deliverables, as the board keeps
/// it: one entry for each, in the task's order — not checked when the
/// check left it out — and nothing else.
pub(super) fn delivered_for(task: &Task, found: &[Delivered]) -> Vec<Delivered> {
    task.deliverables
        .iter()
        .map(|p| {
            found
                .iter()
                .find(|f| f.path == *p)
                .map(|f| Delivered {
                    extra: BTreeMap::new(),
                    ..f.clone()
                })
                .unwrap_or_else(|| Delivered::unchecked(p))
        })
        .collect()
}

/// What keeps `delivered` from making a task done, a sentence for each
/// file ("report.md is missing"). Empty: nothing does.
pub fn undelivered(delivered: &[Delivered]) -> Vec<String> {
    delivered
        .iter()
        .filter(|d| d.state.refuses())
        .map(|d| format!("{} {}", d.path, d.state.words()))
        .collect()
}

/// A line on the files a task delivered, for its reviewer and the lead:
/// "Delivered: report.md (12 KB); notes.md is missing." `None` when it
/// names none.
pub fn delivered_line(delivered: &[Delivered]) -> Option<String> {
    if delivered.is_empty() {
        return None;
    }
    let parts: Vec<String> = delivered
        .iter()
        .map(|d| match d.state {
            DeliveredState::Ok => format!("{} ({})", d.path, size_words(d.bytes)),
            s => format!("{} {}", d.path, s.words()),
        })
        .collect();
    Some(format!(
        "Files it delivers, as Mother Claude found them: {}.",
        parts.join("; ")
    ))
}

/// "12 KB", "3.4 MB", "512 bytes".
pub fn size_words(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} bytes"),
        1024..=1_048_575 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
