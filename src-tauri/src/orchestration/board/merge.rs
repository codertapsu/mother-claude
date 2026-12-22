//! Whether a finished task's work is in the team's code (docs/TEAMS.md
//! "Merged"). Work that comes as a branch of its own — a role's worktree
//! here, or what a role on another computer brought back — is in it once
//! the lead merged it. Until then what builds on it waits: the tasks that
//! depend on the task, its goal's checks on the whole change and its final
//! review.

use super::*;

/// How a finished task's work got into the team's code, or that it waits to
/// be merged. A done task without one has nothing that waits: its work
/// changed nothing, was made in a folder its team shares, in none git
/// knows or in place on another computer — or it ended before its team's
/// merges were kept ([`Board::merges_since`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Merge {
    pub state: MergeState,
    /// The commit its work ended at ([`Work::head`]).
    pub commit: String,
    /// Since when it waits, or when it was found or said to be merged.
    pub at: i64,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeState {
    /// The lead has not merged it yet.
    #[default]
    Waiting,
    /// Mother Claude found its commit in the team's code.
    Found,
    /// The lead or the user said so: merged as another commit (a squash, a
    /// rebase), which git cannot tell, or not to be merged at all.
    Said,
    /// A state a newer version wrote: kept as it came, and nothing waits
    /// for it here.
    #[serde(untagged)]
    Other(String),
}

impl Task {
    /// The commit its work ended at, when that work is on a branch of its
    /// own and takes a merge to be in the team's code.
    pub fn to_merge(&self) -> Option<&str> {
        let there = self.remote.as_ref().is_some_and(|r| r.in_place);
        if self.is_review() || there {
            return None;
        }
        let w = self.work.as_ref().filter(|w| !w.shared)?;
        let head = w.head.as_deref().filter(|h| is_oid(h))?;
        (w.base.as_deref() != Some(head)).then_some(head)
    }

    /// The commit of its work that waits to be merged, once it is done.
    pub fn unmerged(&self) -> Option<&str> {
        let m = self.merge.as_ref()?;
        (self.status == TaskStatus::Done && m.state == MergeState::Waiting)
            .then_some(m.commit.as_str())
    }
}

impl Board {
    /// Whether the team at work here merges each finished task's work, as
    /// of `now`: what ended before that counts as merged. Whether anything
    /// changed.
    pub fn keep_merges(&mut self, on: bool, now: i64) -> bool {
        if self.merges_since.is_some() == on {
            return false;
        }
        self.merges_since = on.then_some(now);
        true
    }

    /// The done tasks whose work waits to be merged: each with its commit
    /// and the role that did it.
    pub fn unmerged(&self) -> Vec<(u64, String, Option<String>)> {
        self.tasks
            .iter()
            .filter_map(|t| t.unmerged().map(|c| (t.id, c.to_string(), t.role.clone())))
            .collect()
    }

    /// The open tasks that wait for task `id`'s work to be merged.
    pub fn waiting_for_merge(&self, id: u64) -> Vec<u64> {
        self.tasks
            .iter()
            .filter(|t| {
                t.wait
                    .as_ref()
                    .is_some_and(|w| w.kind == WaitKind::Merge && w.on.contains(&id))
            })
            .map(|t| t.id)
            .collect()
    }

    /// Mother Claude found these commits in the team's code: the tasks whose
    /// work that was, merged now.
    pub fn merges_found(&mut self, found: &[(u64, String)], now: i64) -> Vec<Change> {
        let mut out = Vec::new();
        for (id, commit) in found {
            let Some(task) = self.tasks.iter_mut().find(|t| t.id == *id) else {
                continue;
            };
            if task.unmerged() != Some(commit.as_str()) {
                continue;
            }
            task.set_merge(MergeState::Found, commit.clone(), now);
            task.log(
                now,
                SYSTEM,
                "merged",
                Some(format!("found at {}", short_commit(commit))),
            );
            out.push(Change::of_merge(task));
        }
        out
    }

    /// Bring every task's [`Merge`] in line with the board: a task that is
    /// done with work of its own waits to be merged, one that is open again
    /// has nothing to merge until it is done again, and work that came in
    /// after its task was done waits too. The tasks that changed.
    pub(super) fn settle_merges(&mut self, now: i64) -> Vec<Change> {
        let since = self.merges_since;
        let mut out = Vec::new();
        for task in &mut self.tasks {
            let done = task.status == TaskStatus::Done;
            let counts = done && since.is_some_and(|s| task.ended_at.is_some_and(|e| e >= s));
            let commit = task.to_merge().filter(|_| counts).map(str::to_string);
            let stands = match (&task.merge, &commit) {
                (None, None) => true,
                (None, Some(_)) => false,
                (Some(m), None) => done && m.state != MergeState::Waiting,
                // Said of work that had not come in yet: said of this one.
                (Some(m), Some(c)) => {
                    m.commit == *c || m.state == MergeState::Said && m.commit.is_empty()
                }
            };
            if stands {
                continue;
            }
            match commit {
                Some(c) => task.set_merge(MergeState::Waiting, c, now),
                None => task.merge = None,
            }
            out.push(Change::of_merge(task));
        }
        out
    }
}

impl Task {
    /// The lead or the user (`by`) says its work is merged, or needs no
    /// merge — also work that is still on its way from another computer.
    /// Whether that says anything new.
    pub(super) fn say_merged(&mut self, by: &str, now: i64) -> bool {
        let coming = self.remote.as_ref().is_some_and(|r| r.pending);
        let commit = self.to_merge().map(str::to_string);
        let known = self
            .merge
            .as_ref()
            .is_some_and(|m| m.state != MergeState::Waiting && Some(&m.commit) == commit.as_ref());
        if known || (commit.is_none() && !coming) {
            return false;
        }
        self.set_merge(MergeState::Said, commit.unwrap_or_default(), now);
        self.log(now, by, "merged", Some("said so".into()));
        true
    }

    fn set_merge(&mut self, state: MergeState, commit: String, now: i64) {
        let extra = self.merge.take().map(|m| m.extra).unwrap_or_default();
        self.merge = Some(Merge {
            state,
            commit,
            at: now,
            extra,
        });
    }
}

impl Change {
    /// Mother Claude's note of where `task`'s work is on its way into the
    /// team's code.
    fn of_merge(task: &Task) -> Self {
        Self {
            task: task.clone(),
            kinds: vec![ChangeKind::Merge],
            actor: Actor::System,
            before: task.status,
            held_by: None,
        }
    }
}
