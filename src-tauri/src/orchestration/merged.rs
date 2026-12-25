//! Whether finished work is in the team's code (docs/TEAMS.md "Merged"):
//! the lead merges it, by the commit Mother Claude names, and Mother Claude
//! finds that commit in the team's branch — read with git, never from
//! what a session says. What builds on the work waits until then
//! ([`super::board::Merge`]).
//!
//! The branch is looked at while something waits: at once when a task is
//! done, as its lead may have merged it before accepting it, at the next
//! pass of the launcher's loop once the repository's refs changed
//! ([`Refs`]: no git runs to see that), and every [`LOOK_EVERY_MS`]
//! whatever its files say.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::board::{short_commit, tasks_named, Board, BoardError, Task};
use super::teams::Team;
use crate::machines::code;
use crate::state::AppState;

/// How often a team's code is looked at when nothing says its refs changed
/// (a repository whose refs are kept elsewhere: a linked worktree).
const LOOK_EVERY_MS: i64 = 30_000;

/// When each team's code was last looked at (runtime only).
#[derive(Debug, Default)]
pub struct Looks(Mutex<HashMap<String, Look>>);

#[derive(Debug)]
struct Look {
    at: i64,
    /// What waited (the tasks whose work did), and the refs of the
    /// repositories it is merged in.
    waiting: Vec<String>,
    refs: Vec<Refs>,
}

impl Looks {
    /// Whether the code of `team` is looked at now, for what is `waiting`
    /// (the work of those tasks); the look is kept when it is.
    pub(super) fn due(&self, team: &str, waiting: Vec<String>, refs: Vec<Refs>, now: i64) -> bool {
        let mut looks = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.is_empty() {
            looks.remove(team);
            return false;
        }
        let due = looks
            .get(team)
            .is_none_or(|l| l.waiting != waiting || l.refs != refs || now - l.at >= LOOK_EVERY_MS);
        if due {
            let at = now;
            looks.insert(team.to_string(), Look { at, waiting, refs });
        }
        due
    }
}

/// When the files git keeps a repository's branches in were last written,
/// and how long they are: any commit, merge or reset there changes one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Refs(Vec<Option<(SystemTime, u64)>>);

impl Refs {
    /// The refs of the repository whose top is `folder`, for its `branch`.
    pub(super) fn of(folder: &Path, branch: Option<&str>) -> Self {
        let git = folder.join(".git");
        let own = branch.map(|b| format!("refs/heads/{b}"));
        let files = ["HEAD", "logs/HEAD", "packed-refs", "reftable/tables.list"];
        let stamp = |file: &str| {
            let m = std::fs::metadata(git.join(file)).ok()?;
            Some((m.modified().ok()?, m.len()))
        };
        Self(files.into_iter().chain(own.as_deref()).map(stamp).collect())
    }
}

impl Team {
    /// Whether its lead merges the workers' finished work: it may change
    /// files, and some worker's work comes as a branch of its own — its
    /// worktree's here, or what a role on another computer brings back (one
    /// that works there in place keeps its work there; one any computer may
    /// run counts before it was given one).
    pub fn merges(&self) -> bool {
        self.lead().is_some_and(|l| !l.read_only)
            && self
                .template
                .roles
                .iter()
                .filter(|r| !r.lead && self.folder_of(r).is_some())
                .filter(|r| self.in_place_on(r).is_none())
                .any(|r| r.worktree || self.runs_elsewhere(r) || self.open_to(r).is_some())
    }

    /// The folder here a task's work is merged in, when it is not the home
    /// folder: its role's.
    fn merged_in(&self, task: &Task) -> Option<String> {
        let folder = self.project_of(task.role.as_deref()?);
        (!crate::claude::paths::same_path(&folder, &self.project)).then_some(folder)
    }
}

/// One pass of the launcher's loop over `team` (not a stopped one): its
/// board follows merges while the team has any to make — also what is left
/// to merge once the team or the role it came from is gone, as long as the
/// lead may change files —, and the work that waits is looked for in its
/// code when that is due.
pub async fn follow(state: &AppState, team: &Team, now: i64) {
    let (follows, comes, unmerged) = state.teams.boards.read(&team.project, |b| {
        let follows = b.merges_since.is_some();
        (follows, b.reviews_handed_over(), b.unmerged())
    });
    let left = follows && (comes || !unmerged.is_empty());
    let writes = team.lead().is_some_and(|l| !l.read_only);
    let merges = super::links::merges(state, team) || left && writes;
    if follows != merges {
        let _ = state.teams.boards.mutate(&team.project, |b| {
            Ok::<_, BoardError>(b.keep_merges(merges, now))
        });
    }
    let folders: BTreeSet<String> = unmerged
        .iter()
        .map(|(_, _, role)| folder_for(team, role.as_deref()))
        .collect();
    let refs = folders
        .iter()
        .map(|f| Refs::of(Path::new(f), team.template.team_branch()))
        .collect();
    let waiting = unmerged.iter().map(|(id, ..)| id.to_string()).collect();
    if state.teams.merges.due(&team.id, waiting, refs, now) {
        look(state, team).await;
    }
}

/// The folder here the work of a task for `role` is merged in.
fn folder_for(team: &Team, role: Option<&str>) -> String {
    role.map_or_else(|| team.project.clone(), |r| team.project_of(r))
}

/// Looks for the work that waits to be merged in the code of `team` now:
/// the tasks whose commit it holds are merged, and what waited for them
/// may start.
pub async fn look(state: &AppState, team: &Team) {
    let boards = &state.teams.boards;
    // Work that has just been accepted waits from here on.
    let settled = boards.settle(&team.project);
    super::delegation::on_changes(state, &team.id, settled).await;
    let mut by_folder: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
    for (id, commit, role) in boards.read(&team.project, Board::unmerged) {
        let folder = folder_for(team, role.as_deref());
        by_folder.entry(folder).or_default().push((id, commit));
    }
    let mut found = Vec::new();
    for (folder, items) in by_folder {
        let git = state.machines.moves.git();
        let branch = team
            .template
            .team_branch()
            .map(|b| format!("refs/heads/{b}"));
        // The team's branch is the home folder's; in another repository the
        // lead may merge into the branch that is checked out there.
        let or_head = !crate::claude::paths::same_path(&folder, &team.project);
        let commits: Vec<String> = items.iter().map(|(_, c)| c.clone()).collect();
        let repo = PathBuf::from(&folder);
        let held = tokio::task::spawn_blocking(move || {
            code::held_by(&git, &repo, branch.as_deref(), or_head, &commits)
        })
        .await;
        match held {
            Ok(Ok(held)) => found.extend(items.into_iter().filter(|(_, c)| held.contains(c))),
            Ok(Err(e)) => {
                tracing::debug!(team = %team.id, %folder, error = %e, "what the team merged could not be read")
            }
            Err(e) => tracing::warn!(error = %e, "looking for merged work failed"),
        }
    }
    if found.is_empty() {
        return;
    }
    let now = crate::claude::registry::now_ms();
    let merged = boards.mutate_settled(&team.project, |b| {
        Ok::<_, BoardError>(b.merges_found(&found, now))
    });
    if let Ok((merged, settled)) = merged {
        super::delegation::on_changes(state, &team.id, merged).await;
        super::delegation::on_changes(state, &team.id, settled).await;
    }
}

/// What the lead does with the finished work of task `t` that waits to be
/// merged, in a sentence or three: which commit, where, what waits for it,
/// and what to say when git cannot tell. `None`: nothing of it waits.
pub fn words(team: &Team, board: &Board, t: &Task) -> Option<String> {
    let commit = short_commit(t.unmerged()?);
    let into = match (team.merged_in(t), team.template.team_branch()) {
        (Some(folder), _) => format!(" in {folder}"),
        (None, Some(branch)) => format!(" into {branch}"),
        (None, None) => String::new(),
    };
    let waiting = match board.waiting_for_merge(t.id) {
        w if w.is_empty() => String::new(),
        w => format!(" What builds on it waits for that: {}.", tasks_named(&w)),
    };
    let first = super::lines::brings(board, t);
    Some(format!(
        "{first}Merge its work{into}: git merge {commit}, as its own Bash call.{waiting} Merged as \
         another commit (a squash, a rebase), or not to be merged at all: task_update {{\"id\": \
         {}, \"merged\": true}}.",
        t.id
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_teams_code_is_looked_at_when_its_refs_change_and_now_and_then_besides() {
        let looks = Looks::default();
        let refs = |n: u64| vec![Refs(vec![Some((SystemTime::UNIX_EPOCH, n)), None])];
        let ids = |waiting: &[u64]| waiting.iter().map(u64::to_string).collect();
        let due = |waiting: &[u64], n: u64, now: i64| looks.due("tm_1", ids(waiting), refs(n), now);
        // Nothing waits: never.
        assert!(!due(&[], 1, 0));
        assert!(due(&[7], 1, 1_000), "work that waits now");
        assert!(!due(&[7], 1, 4_000));
        assert!(due(&[7], 2, 7_000), "somebody committed");
        assert!(!due(&[7], 2, 10_000));
        // More work waits: at once; else twice a minute.
        assert!(due(&[7, 8], 2, 13_000));
        assert!(!due(&[7, 8], 2, 42_999));
        assert!(due(&[7, 8], 2, 43_000));
        // Another team's look is its own.
        assert!(looks.due("tm_2", ids(&[1]), refs(2), 43_000));
        assert!(!due(&[], 2, 44_000));
        assert!(due(&[7, 8], 2, 44_001), "it starts afresh");
    }

    #[test]
    fn a_commit_a_merge_and_packed_refs_each_change_a_repositorys_refs() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let op = code::GitRunner::new().isolated().begin().unwrap();
        let git = |args: &[&str]| op.git(top, args).unwrap();
        assert_eq!(Refs::of(top, Some("main")), Refs(vec![None; 5]), "no git");
        git(&["init", "-q", "-b", "main"]);
        let commit = |name: &str| {
            std::fs::write(top.join(name), name).unwrap();
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", name]);
        };
        let mut last = Refs::of(top, Some("main"));
        let mut changed = |what: &str| {
            let now = Refs::of(top, Some("main"));
            assert_ne!(now, last, "{what}");
            assert_eq!(now, Refs::of(top, Some("main")), "and stays");
            last = now;
        };
        commit("a");
        changed("a commit");
        git(&["switch", "-q", "-c", "work"]);
        commit("b");
        git(&["switch", "-q", "main"]);
        changed("another branch");
        git(&["merge", "-q", "--no-ff", "-m", "merged", "work"]);
        changed("a merge");
        git(&["pack-refs", "--all"]);
        changed("packed");
    }
}
