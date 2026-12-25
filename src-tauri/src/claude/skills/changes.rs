//! What a change to a skill did, step by step, and its undo
//! (docs/SKILLS.md "Undo"). Each change has a folder of its own beside the
//! data jobs' (`<app data dir>/undo/<id>/`, removed with theirs after seven
//! days): `skill.json` says the steps, and what a step took away is kept
//! there. The steps are written before they are taken, so a change that was
//! cut off can be undone too.
//!
//! An undo never loses anything either: what the change had put there goes
//! into the same folder, and it is refused once the skill changed since.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::files::{self, File};
use super::Place;
use crate::claude::temp;
use crate::claude::transfer::{is_job_id, new_job_id, private_dir};

const FILE: &str = "skill.json";
/// What the steps took away, in the change's folder.
const TAKEN: &str = "taken";

/// What happened to a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Added,
    Replaced,
    Edited,
    Removed,
    Moved,
    Copied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Step {
    /// A skill's folder written: what it held ([`files::rev`]) and the
    /// folders made for it.
    Put {
        dir: PathBuf,
        rev: String,
        #[serde(default)]
        made: Vec<PathBuf>,
    },
    /// A skill's folder, or the link to one, taken away.
    Took { dir: PathBuf, saved: PathBuf },
    /// A file written over: what it holds now (SHA-256).
    Wrote {
        file: PathBuf,
        sha: String,
        saved: PathBuf,
    },
}

/// One change, as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    /// Epoch ms.
    pub at: i64,
    pub what: What,
    /// The skill's.
    pub name: String,
    /// Where (a move's or a copy's: where to).
    pub place: Place,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Place>,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Every step was taken. Without it Mother Claude ended first, and the
    /// last one may not have been.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone_at: Option<i64>,
}

/// Why an undo cannot be done.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoUndo {
    #[error("That change can no longer be undone: its copy is gone.")]
    Gone,
    #[error("That change was already undone.")]
    Already,
    #[error("The skill was changed since. Remove it or change it back by hand.")]
    Changed,
    #[error("There is another skill with that name there now.")]
    Taken,
    #[error("{0}")]
    Io(String),
}

/// A change under way.
pub struct Work {
    dir: PathBuf,
    change: Change,
}

impl Step {
    /// The skills folder it is about.
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::Put { dir, .. } | Self::Took { dir, .. } => dir.parent(),
            Self::Wrote { file, .. } => file.parent()?.parent(),
        }
    }
}

impl Work {
    pub fn begin(
        root: &Path,
        what: What,
        name: &str,
        place: &Place,
        from: Option<&Place>,
    ) -> io::Result<Self> {
        let id = new_job_id();
        let dir = root.join(&id);
        std::fs::create_dir_all(&dir)?;
        private_dir(root);
        private_dir(&dir);
        let work = Self {
            change: Change {
                id,
                at: crate::claude::registry::now_ms(),
                what,
                name: name.to_string(),
                place: place.clone(),
                from: from.cloned(),
                steps: Vec::new(),
                finished: false,
                undone_at: None,
            },
            dir,
        };
        work.save()?;
        Ok(work)
    }

    fn save(&self) -> io::Result<()> {
        crate::persist::write_json_private(&self.dir.join(FILE), &self.change)
    }

    /// The next step's place in the change's own folder.
    fn saved(&self) -> PathBuf {
        PathBuf::from(TAKEN).join(self.change.steps.len().to_string())
    }

    /// `step` is written down, then done; when it fails it is forgotten.
    fn step(&mut self, step: Step, run: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        self.change.steps.push(step);
        let done = self.save().and_then(|()| run(&self.dir));
        if done.is_err() {
            self.change.steps.pop();
            let _ = self.save();
        }
        done
    }

    /// Take a skill's folder away, or the link to one (never what it leads
    /// to).
    pub fn take(&mut self, dir: &Path) -> io::Result<()> {
        let saved = self.saved();
        let step = Step::Took {
            dir: dir.to_path_buf(),
            saved: saved.clone(),
        };
        self.step(step, |own| {
            let kept = own.join(&saved);
            match temp::carry_off(dir, &kept)? {
                None => Ok(()),
                // A file in use stayed: all of it goes back. What does not is
                // still there for [`Self::give_up`].
                Some(e) => {
                    let _ = temp::put_back(&kept, dir);
                    Err(e)
                }
            }
        })
    }

    /// Write a new skill's folder, and the folders above it that are missing.
    pub fn put(&mut self, dir: &Path, content: &[File]) -> io::Result<()> {
        let made = match dir.parent() {
            Some(parent) => files::make_dirs(parent)?,
            None => Vec::new(),
        };
        let step = Step::Put {
            dir: dir.to_path_buf(),
            rev: files::rev(content),
            made: made.clone(),
        };
        let done = self.step(step, |_| files::write_new(dir, content));
        if done.is_err() {
            remove_made(&made);
        }
        done
    }

    /// Write over a file, atomically.
    pub fn write(&mut self, file: &Path, bytes: &[u8]) -> io::Result<()> {
        let saved = self.saved();
        let step = Step::Wrote {
            file: file.to_path_buf(),
            sha: files::sha(bytes),
            saved: saved.clone(),
        };
        self.step(step, |own| {
            let kept = own.join(&saved);
            if let Some(parent) = kept.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(file, &kept)?;
            crate::claude::transfer::rewrite(file, bytes)
                .map_err(|e| io::Error::other(e.to_string()))
        })
    }

    /// Everything back as it was: a later step failed.
    pub fn give_up(self) {
        let back = revert(&self.dir, &self.change);
        // What was taken and is not back is only in the change's folder: it
        // stays.
        let left = back.err().map(|e| e.to_string()).or_else(|| {
            let left = holds_a_file(&self.dir.join(TAKEN));
            left.then(|| "a file in use could not go back".to_string())
        });
        match left {
            None => {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
            Some(why) => {
                tracing::error!(change = %self.change.id, why, "a skill's change stopped halfway; its copy stays")
            }
        }
    }

    pub fn done(mut self) -> Change {
        self.change.finished = true;
        if let Err(e) = self.save() {
            tracing::warn!(change = %self.change.id, error = %e, "a skill's change could not be marked finished");
        }
        self.change
    }
}

fn remove_made(made: &[PathBuf]) {
    for d in made.iter().rev() {
        // Only an empty one goes.
        let _ = std::fs::remove_dir(d);
    }
}

fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Whether anything but folders is in `dir`.
fn holds_a_file(dir: &Path) -> bool {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.into_iter().any(|e| match e.file_type() {
        Ok(k) if k.is_dir() => holds_a_file(&e.path()),
        _ => true,
    })
}

/// Whether a skill's folder still holds what a change put there.
fn holds(dir: &Path, rev: &str) -> bool {
    // (A repository made in it since is somebody's, too.)
    let same = |c: files::Content| {
        c.links.is_empty()
            && c.skipped.is_empty()
            && c.over.is_none()
            && files::rev(&c.files) == rev
    };
    files::read(dir).is_ok_and(same)
}

/// There is nothing of step `i` to take back: it put a folder there that is
/// gone since, or it was written down and never taken — the last one of a
/// change that was cut off, when nothing says it was.
fn nothing_of(own: &Path, change: &Change, i: usize) -> bool {
    let last = !change.finished && i + 1 == change.steps.len();
    match &change.steps[i] {
        Step::Put { dir, .. } => !is_there(dir),
        Step::Took { dir, saved } => last && is_there(dir) && !is_there(&own.join(saved)),
        Step::Wrote { file, sha, saved } => {
            last && !is_there(&own.join(saved)) && files::read_sha(file).as_ref() != Some(sha)
        }
    }
}

/// Whether undoing `change` would lose or write over anything.
fn may_revert(own: &Path, change: &Change) -> Result<(), NoUndo> {
    let mut freed: Vec<&Path> = Vec::new();
    for (i, step) in change.steps.iter().enumerate().rev() {
        if nothing_of(own, change, i) {
            if let Step::Put { dir, .. } = step {
                freed.push(dir);
            }
            continue;
        }
        match step {
            Step::Put { dir, rev, .. } => {
                // One without its `SKILL.md` was never finished.
                if is_there(&dir.join(files::SKILL_MD)) && !holds(dir, rev) {
                    return Err(NoUndo::Changed);
                }
                freed.push(dir);
            }
            Step::Took { dir, saved } => {
                if !is_there(&own.join(saved)) {
                    return Err(NoUndo::Gone);
                }
                if is_there(dir) && !freed.contains(&dir.as_path()) {
                    return Err(NoUndo::Taken);
                }
            }
            Step::Wrote { file, sha, saved } => {
                if !is_there(&own.join(saved)) {
                    return Err(NoUndo::Gone);
                }
                if files::read_sha(file).as_ref() != Some(sha) {
                    return Err(NoUndo::Changed);
                }
            }
        }
    }
    Ok(())
}

/// Take the steps of `change` back, the last one first.
fn revert(own: &Path, change: &Change) -> io::Result<()> {
    for (i, step) in change.steps.iter().enumerate().rev() {
        if !matches!(step, Step::Put { .. }) && nothing_of(own, change, i) {
            continue;
        }
        match step {
            Step::Put { dir, made, .. } => {
                if is_there(dir) {
                    let kept = own.join("undone").join(i.to_string());
                    if let Some(e) = temp::carry_off(dir, &kept)? {
                        let _ = temp::put_back(&kept, dir);
                        return Err(e);
                    }
                }
                remove_made(made);
            }
            Step::Took { dir, saved } => {
                if let Some(parent) = dir.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                temp::put_back(&own.join(saved), dir)?;
            }
            Step::Wrote { file, saved, .. } => {
                let old = std::fs::read(own.join(saved))?;
                crate::claude::transfer::rewrite(file, &old)
                    .map_err(|e| io::Error::other(e.to_string()))?;
            }
        }
    }
    Ok(())
}

fn load(root: &Path, id: &str) -> Option<Change> {
    is_job_id(id)
        .then(|| crate::persist::read_json(&root.join(id).join(FILE)))
        .flatten()
}

/// A change that is kept, by its id.
pub fn get(root: &Path, id: &str) -> Option<Change> {
    load(root, id)
}

/// Take a change back.
pub fn undo(root: &Path, id: &str) -> Result<Change, NoUndo> {
    let mut change = load(root, id).ok_or(NoUndo::Gone)?;
    if change.undone_at.is_some() {
        return Err(NoUndo::Already);
    }
    let own = root.join(id);
    may_revert(&own, &change)?;
    let failed = |e: io::Error| NoUndo::Io(format!("Not all of it could be undone: {e}"));
    revert(&own, &change).map_err(failed)?;
    change.undone_at = Some(crate::claude::registry::now_ms());
    crate::persist::write_json_private(&own.join(FILE), &change).map_err(failed)?;
    Ok(change)
}

/// The latest changes that did something, the newest first.
pub fn recent(root: &Path, max: usize) -> Vec<Change> {
    let mut out: Vec<Change> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(root, &e.file_name().to_string_lossy()))
        .filter(|c| !c.steps.is_empty())
        .collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.at));
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(text: &str) -> Vec<File> {
        let file = |path: &str, text: &str| File {
            path: path.into(),
            bytes: text.into(),
            exec: false,
        };
        vec![file("SKILL.md", text), file("notes/a.md", "a")]
    }

    fn everywhere() -> Place {
        Place::Everywhere { account: None }
    }

    fn text(dir: &Path) -> Option<String> {
        std::fs::read_to_string(dir.join("SKILL.md")).ok()
    }

    struct Place2 {
        _tmp: tempfile::TempDir,
        undo: PathBuf,
        skills: PathBuf,
    }

    fn place() -> Place2 {
        let tmp = tempfile::tempdir().unwrap();
        Place2 {
            undo: tmp.path().join("undo"),
            skills: tmp.path().join("config/skills"),
            _tmp: tmp,
        }
    }

    #[test]
    fn an_added_skill_goes_again_with_the_folders_made_for_it() {
        let p = place();
        let dir = p.skills.join("pdf");
        let mut w = Work::begin(&p.undo, What::Added, "pdf", &everywhere(), None).unwrap();
        w.put(&dir, &skill("one")).unwrap();
        let change = w.done();
        assert_eq!(text(&dir).as_deref(), Some("one"));
        assert_eq!(recent(&p.undo, 5), std::slice::from_ref(&change));
        let undone = undo(&p.undo, &change.id).unwrap();
        assert!(undone.undone_at.is_some());
        assert!(!p.skills.parent().unwrap().exists());
        assert_eq!(undo(&p.undo, &change.id), Err(NoUndo::Already));
    }

    #[test]
    fn a_replaced_skill_comes_back_as_it_was() {
        let p = place();
        let dir = p.skills.join("pdf");
        std::fs::create_dir_all(&p.skills).unwrap();
        files::write_new(&dir, &skill("old")).unwrap();
        let mut w = Work::begin(&p.undo, What::Replaced, "pdf", &everywhere(), None).unwrap();
        w.take(&dir).unwrap();
        assert!(!dir.exists() && p.skills.is_dir(), "the folder stays");
        w.put(&dir, &skill("new")).unwrap();
        let id = w.done().id;
        assert_eq!(text(&dir).as_deref(), Some("new"));
        undo(&p.undo, &id).unwrap();
        assert_eq!(text(&dir).as_deref(), Some("old"));
        assert_eq!(files::read(&dir).unwrap().files, skill("old"));
    }

    #[test]
    fn an_edit_is_taken_back_only_while_nobody_went_on() {
        let p = place();
        let dir = p.skills.join("pdf");
        std::fs::create_dir_all(&p.skills).unwrap();
        files::write_new(&dir, &skill("old")).unwrap();
        let edit = |to: &str| {
            let mut w = Work::begin(&p.undo, What::Edited, "pdf", &everywhere(), None).unwrap();
            w.write(&dir.join("SKILL.md"), to.as_bytes()).unwrap();
            w.done().id
        };
        let first = edit("new");
        undo(&p.undo, &first).unwrap();
        assert_eq!(text(&dir).as_deref(), Some("old"));
        let second = edit("newer");
        std::fs::write(dir.join("SKILL.md"), "by hand").unwrap();
        assert_eq!(undo(&p.undo, &second), Err(NoUndo::Changed));
        assert_eq!(text(&dir).as_deref(), Some("by hand"));
    }

    #[test]
    fn an_undo_writes_over_nothing() {
        let p = place();
        let dir = p.skills.join("pdf");
        std::fs::create_dir_all(&p.skills).unwrap();
        files::write_new(&dir, &skill("old")).unwrap();
        let mut w = Work::begin(&p.undo, What::Removed, "pdf", &everywhere(), None).unwrap();
        w.take(&dir).unwrap();
        let id = w.done().id;
        files::write_new(&dir, &skill("another")).unwrap();
        assert_eq!(undo(&p.undo, &id), Err(NoUndo::Taken));
        assert_eq!(text(&dir).as_deref(), Some("another"));
        std::fs::remove_dir_all(&dir).unwrap();
        undo(&p.undo, &id).unwrap();
        assert_eq!(text(&dir).as_deref(), Some("old"));
        assert_eq!(undo(&p.undo, "20260101T000000-00000000"), Err(NoUndo::Gone));
        assert_eq!(undo(&p.undo, "../x"), Err(NoUndo::Gone));
    }

    #[test]
    fn a_change_that_fails_halfway_leaves_everything_as_it_was() {
        let p = place();
        let dir = p.skills.join("pdf");
        std::fs::create_dir_all(&p.skills).unwrap();
        files::write_new(&dir, &skill("old")).unwrap();
        let mut w = Work::begin(&p.undo, What::Replaced, "pdf", &everywhere(), None).unwrap();
        w.take(&dir).unwrap();
        let mut broken = skill("new");
        broken.push(File {
            path: "notes".into(),
            bytes: vec![],
            exec: false,
        });
        assert!(w.put(&dir, &broken).is_err());
        w.give_up();
        assert_eq!(text(&dir).as_deref(), Some("old"));
        assert!(recent(&p.undo, 5).is_empty());
    }

    /// As Mother Claude left it when it ended in the middle of a replace.
    #[test]
    fn a_change_that_was_cut_off_can_be_undone() {
        let begun = |p: &Place2| {
            let dir = p.skills.join("pdf");
            std::fs::create_dir_all(&p.skills).unwrap();
            files::write_new(&dir, &skill("old")).unwrap();
            let work = Work::begin(&p.undo, What::Replaced, "pdf", &everywhere(), None);
            (dir, work.unwrap())
        };
        // Before the old one was taken away.
        let p = place();
        let (dir, mut w) = begun(&p);
        w.change.steps.push(Step::Took {
            dir: dir.clone(),
            saved: "taken/0".into(),
        });
        w.save().unwrap();
        undo(&p.undo, &w.change.id).unwrap();
        assert_eq!(text(&dir).as_deref(), Some("old"));

        // While the new one was written: half of it is there, no SKILL.md.
        let p = place();
        let (dir, mut w) = begun(&p);
        w.take(&dir).unwrap();
        w.change.steps.push(Step::Put {
            dir: dir.clone(),
            rev: files::rev(&skill("new")),
            made: vec![],
        });
        w.save().unwrap();
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("notes/a.md"), "a").unwrap();
        undo(&p.undo, &w.change.id).unwrap();
        assert_eq!(files::read(&dir).unwrap().files, skill("old"));
    }

    /// Its copy is gone (a clean-up that stopped halfway): nothing is taken
    /// away for a skill that cannot come back.
    #[test]
    fn a_finished_change_without_its_copy_is_not_undone() {
        let p = place();
        let dir = p.skills.join("pdf");
        std::fs::create_dir_all(&p.skills).unwrap();
        files::write_new(&dir, &skill("old")).unwrap();
        let mut w = Work::begin(&p.undo, What::Replaced, "pdf", &everywhere(), None).unwrap();
        w.take(&dir).unwrap();
        w.put(&dir, &skill("new")).unwrap();
        let id = w.done().id;
        std::fs::remove_dir_all(p.undo.join(&id).join(TAKEN)).unwrap();
        assert_eq!(undo(&p.undo, &id), Err(NoUndo::Gone));
        assert_eq!(text(&dir).as_deref(), Some("new"));
        // The same for one that only took something away.
        let mut w = Work::begin(&p.undo, What::Removed, "pdf", &everywhere(), None).unwrap();
        w.take(&dir).unwrap();
        let id = w.done().id;
        std::fs::remove_dir_all(p.undo.join(&id).join(TAKEN)).unwrap();
        files::write_new(&dir, &skill("another")).unwrap();
        assert_eq!(undo(&p.undo, &id), Err(NoUndo::Gone));
        assert_eq!(text(&dir).as_deref(), Some("another"));
    }

    #[test]
    fn what_could_not_go_back_is_never_deleted() {
        let p = place();
        let w = Work::begin(&p.undo, What::Removed, "pdf", &everywhere(), None).unwrap();
        // A step that failed and left something in the change's folder.
        let left = w.dir.join("taken/0/notes");
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("a.md"), "only here").unwrap();
        w.give_up();
        assert!(left.join("a.md").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_skill_loses_only_its_link() {
        let p = place();
        let own = p.skills.parent().unwrap().join("elsewhere/pdf");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        files::write_new(&own, &skill("theirs")).unwrap();
        std::fs::create_dir_all(&p.skills).unwrap();
        let link = p.skills.join("pdf");
        std::os::unix::fs::symlink("../elsewhere/pdf", &link).unwrap();
        let mut w = Work::begin(&p.undo, What::Removed, "pdf", &everywhere(), None).unwrap();
        w.take(&link).unwrap();
        assert!(!is_there(&link));
        assert_eq!(text(&own).as_deref(), Some("theirs"));
        let id = w.done().id;
        undo(&p.undo, &id).unwrap();
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            PathBuf::from("../elsewhere/pdf")
        );
        assert_eq!(text(&link).as_deref(), Some("theirs"));
    }
}
