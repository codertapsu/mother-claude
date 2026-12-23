//! The files the parts of an application share (docs/TEAMS.md "Shared
//! files"): the leading team's template names them
//! ([`super::super::templates::Template::shared`]), and once a commit on its
//! branch changes one, the teams with an open goal of it are told, once for
//! each change. What a team hands over without the last one says so to
//! whoever reviews it. Both are read with git, and neither refuses anything.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::*;
use crate::orchestration::board::names_it;
use crate::orchestration::delegation::{branch_tip, deliver, on_goal_change};
use crate::orchestration::merged::Refs;

/// The files a sentence names; the rest are counted.
const FILES_NAMED: usize = 3;

/// What changed of the shared files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Change {
    /// The newest commit of the leading team's branch that changed any.
    pub commit: String,
    /// The files that changed, by name.
    pub files: Vec<String>,
}

impl Change {
    /// "contracts/pay.md, contracts/ride.md and 2 more".
    pub fn named(&self) -> String {
        let named: Vec<&str> = self.files.iter().take(FILES_NAMED).map(|f| &**f).collect();
        match self.files.len() - named.len() {
            0 => named.join(", "),
            n => format!("{} and {n} more", named.join(", ")),
        }
    }
}

/// What `tip`, the leading team's code, changed of the files its parts share
/// since `since`; `None`: nothing, or it cannot be read.
pub(super) async fn changed(
    state: &AppState,
    leader: &Team,
    since: &str,
    tip: &str,
) -> Option<Change> {
    let globs = &leader.template.shared;
    if globs.is_empty() || since == tip {
        return None;
    }
    let git = state.machines.moves.git();
    let repo = PathBuf::from(&leader.project);
    let (a, b) = (since.to_string(), tip.to_string());
    let line = tokio::task::spawn_blocking(move || code::line_since(&git, &repo, &a, &b)).await;
    let line = match line {
        Ok(Ok(line)) => line,
        Ok(Err(e)) => {
            tracing::debug!(team = %leader.id, error = %e, "what the shared files are now could not be read");
            return None;
        }
        Err(e) => {
            tracing::warn!(error = %e, "looking for a change to the shared files failed");
            return None;
        }
    };
    let prefix = crate::orchestration::work::prefix_in(state, Path::new(&leader.project)).await;
    let shared = |p: &String| names_it(globs, p, prefix.as_deref(), cfg!(windows));
    let mut newest = None;
    let mut files = BTreeSet::new();
    for c in line {
        let theirs: Vec<String> = c.paths.into_iter().filter(shared).collect();
        if !theirs.is_empty() {
            newest.get_or_insert(c.commit);
            files.extend(theirs);
        }
    }
    Some(Change {
        commit: newest?,
        files: files.into_iter().collect(),
    })
}

/// One pass for `leader`: its branch is looked at when it moved, and each
/// team that works on a goal of it hears what changed of the shared files
/// since it last did — unless its own code has that already.
pub(super) async fn tell(state: &AppState, leader: &Team) {
    if leader.template.shared.is_empty() {
        return;
    }
    let boards = &state.teams.boards;
    let mut at_work: Vec<(Team, Goal)> = Vec::new();
    for team in led_teams(state, &leader.id) {
        if team.stopped || team.paused.is_some() {
            continue;
        }
        let goals = boards.read(&team.project, |b| b.goals_from(&leader.id));
        at_work.extend(goals.into_iter().map(|g| (team.clone(), g)));
    }
    let looked = at_work.iter().map(|(t, g)| format!("{}#{}", t.id, g.id));
    let refs = Refs::of(Path::new(&leader.project), leader.template.team_branch());
    let looks = &state.teams.shared_looks;
    if !looks.due(&leader.id, looked.collect(), vec![refs], now_ms()) {
        return;
    }
    let Some(tip) = branch_tip(state, leader).await else {
        return;
    };
    // (Goals given together start from the same commit.)
    let mut read: BTreeMap<String, Option<Change>> = BTreeMap::new();
    for (team, goal) in at_work {
        let known = goal.from.as_ref().and_then(|f| f.shared_at());
        let Some(since) = known.map(str::to_string) else {
            // A repository of its own, given before the template named any:
            // from here on.
            let _ = boards.mutate(&team.project, |b| b.shared_known(goal.id, &tip).ok_or(()));
            continue;
        };
        if !read.contains_key(&since) {
            let change = changed(state, leader, &since, &tip).await;
            read.insert(since.clone(), change);
        }
        if let Some(change) = read.get(&since).and_then(Option::as_ref) {
            say(state, leader, &team, &goal, change, &tip).await;
        }
    }
}

/// `team` hears of `change` for its `goal`: the application's code as it is
/// now comes into its copy first.
async fn say(
    state: &AppState,
    leader: &Team,
    team: &Team,
    goal: &Goal,
    change: &Change,
    tip: &str,
) {
    let boards = &state.teams.boards;
    let copy = in_a_copy(state, leader, team);
    if copy && has(state, team, &change.commit).await {
        let _ = boards.mutate(&team.project, |b| {
            b.shared_known(goal.id, &change.commit).ok_or(())
        });
        return;
    }
    if let Err(why) = bring_code(state, leader, team).await {
        tracing::warn!(team = %team.id, "a change to the shared files waits: {why}");
        return;
    }
    let by = Actor::Leading(leader.label.clone());
    let told = boards.mutate(&team.project, |b| {
        let (commit, files) = (&change.commit, &change.files);
        b.shared_changed(goal.id, tip, commit, files, &by, now_ms())
            .ok_or(())
    });
    let Ok(told) = told else {
        return;
    };
    on_goal_change(state, &team.id, told).await;
    if let Some(lead) = team.lead() {
        let text = words(leader, team, goal, change, copy.then_some(tip));
        deliver(state, team, &lead.id, &text).await;
    }
}

/// Whether the code of `team` holds `commit`.
async fn has(state: &AppState, team: &Team, commit: &str) -> bool {
    let Some(tip) = branch_tip(state, team).await else {
        return false;
    };
    let git = state.machines.moves.git();
    let (repo, commit) = (PathBuf::from(&team.project), commit.to_string());
    let held = tokio::task::spawn_blocking(move || code::contains(&git, &repo, &commit, &tip));
    matches!(held.await, Ok(Ok(true)))
}

/// What the lead of `team` reads: which files, where they changed, and how
/// it takes them. `tip`: the application's code as it is in its copy.
fn words(leader: &Team, team: &Team, goal: &Goal, change: &Change, tip: Option<&str>) -> String {
    let (label, id) = (&leader.label, goal.id);
    let title = goal.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let what = format!(
        "[Mother Claude · board] The {label} team changed files its teams share: {} (in {}). \
         Your goal {id} ({title}) was planned on what they said before.",
        change.named(),
        short_commit(&change.commit)
    );
    let take = match tip {
        Some(tip) => format!(
            "Bring the application's newest code into {}: git merge --no-edit {tip}, in this \
             team's home folder, by itself, as its own Bash call. Mother Claude put that commit \
             into this repository. What this team hands over without it says so to its reviewers.",
            branch_of(team)
        ),
        None => format!("They are in {}.", leader.project),
    };
    format!(
        "{what} {take} Then check the goal's plan and its open tasks against them, and ask that \
         team's lead what you cannot tell (team_send, to: \"{label}/lead\")."
    )
}

/// What a hand-over says when it was made without the last change to the
/// shared files: `commit` is what `team` hands over, `base` where it left
/// the application's code.
pub(super) async fn lacks(state: &AppState, leader: &Team, base: &str) -> Option<String> {
    let tip = branch_tip(state, leader).await?;
    let change = changed(state, leader, base, &tip).await?;
    Some(format!(
        "It was made without the last change to the files the teams share: {} (in {}). Check that \
         it still fits them.",
        change.named(),
        short_commit(&change.commit)
    ))
}
