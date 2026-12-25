//! Each task a line of its own (docs/TEAMS.md "Where a task's code comes
//! from", "Review stages"): what the worktree of a role here holds as a task
//! of its begins, what is left of that when its session starts again, and
//! what its finished work brings along. Worked out from what the board says
//! of the other work ([`Other`]) and from git, which is only read: the role
//! runs the commands itself.
//!
//! One rule holds it together: who merges a task by its commit gets that task
//! and what was accepted before it — or hears what else comes with it.
//!
//! * What nobody accepted yet, at a review stage or sent back, is left as the
//!   task begins ([`begin`]), and a finish that holds it all the same is
//!   refused, with the commands that move its own commits off it ([`end`]).
//! * What waits for the lead's look without a review stage stays under the
//!   role's next task, and whatever else a finished work holds that the
//!   team's code does not is kept with it ([`Work::along`]): the lead hears
//!   which of it is not accepted before it merges ([`brings`]).

use std::collections::BTreeSet;
use std::path::Path;

use super::board::{
    short_commit, Apart, Begin, Board, Other, OtherState, Start, Task, TaskStatus, Work,
};
use crate::machines::code::{self, Bring, BringUp, CodeError, GitRunner, MoveOff};

/// The worktree of a role here, and the team's newest code.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub git: &'a GitRunner,
    pub path: &'a Path,
    /// Claude Code has not made the worktree yet: `path` is the folder it
    /// makes it from.
    pub unmade: bool,
    pub newest: Option<&'a str>,
}

/// What the board says of a task its role is handed.
#[derive(Debug, Clone)]
pub struct Ask {
    task: Task,
    /// The commit a review reads.
    reviewed: Option<String>,
    /// Where the role's finished work ended that stays in its worktree.
    standing: Vec<String>,
    others: Vec<Other>,
    /// The role was handed nothing else since this task.
    last: bool,
    /// The branch that keeps what the worktree leaves.
    keep_as: String,
}

impl Ask {
    pub fn of(board: &Board, task: &Task, role: &str) -> Self {
        let ended = |t: &Task| t.work.as_ref().and_then(|w| w.head.clone());
        let reviewed = match (task.review_of, task.review_of_goal) {
            (Some(w), _) => board.get(w).and_then(ended),
            (None, Some(g)) => board
                .goal(g)
                .and_then(|g| g.review.as_ref())
                .and_then(|r| r.head.clone()),
            (None, None) => None,
        };
        Self {
            reviewed,
            standing: board.standing(role),
            others: board.others(role, task.id),
            last: board.last_of_role(task.id, role),
            keep_as: keep_as(role, task.id),
            task: task.clone(),
        }
    }

    /// Whether the role has other work that nobody accepted yet.
    pub fn leaves(&self) -> bool {
        let open = |o: &Other| o.mine && o.state == OtherState::Open;
        !self.task.is_review() && self.others.iter().any(open)
    }
}

/// The branch that keeps what `role`'s worktree leaves for task `id`.
fn keep_as(role: &str, id: u64) -> String {
    format!("mother-claude/kept/{}-{id}", code::safe_name(role))
}

/// What the task of `ask` begins with in its role's worktree: the code its
/// work starts from, and the commands that bring the worktree there. `None`:
/// nothing to bring (no commit there, or none to bring it to).
pub fn begin(at: &Place<'_>, ask: &Ask) -> Result<Option<Begin>, CodeError> {
    let task = &ask.task;
    let review = task.is_review();
    // The role's other work nobody accepted — but what the team has already.
    let open = ask
        .others
        .iter()
        .filter(|o| o.mine && o.state == OtherState::Open);
    let mut open: Vec<Apart> = open.map(apart).collect();
    if let (Some(newest), false) = (at.newest, open.is_empty()) {
        let commits: Vec<String> = open.iter().map(|a| a.commit.clone()).collect();
        let had = code::held_in(at.git, at.path, &commits, newest)?;
        open.retain(|a| !had.contains(&a.commit));
    }
    // What the worktree holds beyond the task's code is this task's: its role
    // was handed nothing else since, and ran what it was given with it.
    let mine = ask.last
        && match &task.start {
            Some(s) if !at.unmade => nothing_left(at, s)?,
            _ => true,
        };
    let so_far = task.work.as_ref().and_then(|w| w.head.clone());
    let mut wanted: Vec<(Bring, String)> = Vec::new();
    match (&so_far, &task.start) {
        _ if review => wanted.extend(ask.reviewed.clone().map(|c| (Bring::Exact, c))),
        (Some(head), _) => wanted.push((Bring::Held, head.clone())),
        // Given back with nothing finished: what it began goes on, when it
        // did begin.
        (None, Some(s)) if mine && !at.unmade => {
            wanted.push((Bring::Begun, s.tip.clone()));
        }
        _ => {}
    }
    if !review {
        wanted.extend(at.newest.map(|c| (Bring::Clean, c.to_string())));
    }
    let apart_at: Vec<String> = open.iter().map(|a| a.commit.clone()).collect();
    let theirs = ask.others.iter().filter(|o| !o.mine);
    let theirs: Vec<String> = theirs.map(|o| o.commit.clone()).collect();
    for (how, target) in wanted {
        let req = BringUp {
            target: &target,
            how,
            standing: &ask.standing,
            apart: &apart_at,
            newest: at.newest,
            mine,
            theirs: &theirs,
            keep_as: &ask.keep_as,
            unmade: at.unmade,
        };
        // Its work so far may be in another repository (its role was
        // changed): the newest code then.
        let Some(steps) = code::bring_up(at.git, at.path, &req)? else {
            continue;
        };
        // (A review reads one commit, and makes none.)
        let (mut left, mut under) = (Vec::new(), Vec::new());
        if !review {
            let mut held = BTreeSet::new();
            for c in [Some(target.as_str()), steps.stays.as_deref()] {
                let newest: Vec<&str> = at.newest.into_iter().collect();
                if let Some(c) = c {
                    held.extend(code::new_in(at.git, at.path, c, &newest)?);
                }
            }
            let below = ask.others.iter().filter(|o| held.contains(&o.commit));
            under = below.map(apart).collect();
            left = open;
            // The worktree is at what it reviewed last: no part of this one.
            let known = [Some(target.as_str()), at.newest, steps.stays.as_deref()];
            let known: Vec<&str> = known.into_iter().flatten().collect();
            let there = code::new_in(at.git, at.path, &steps.from, &known)?;
            let theirs = |o: &&Other| {
                let open = matches!(o.state, OtherState::Open | OtherState::Waiting);
                !o.mine && open && there.contains(&o.commit)
            };
            left.extend(ask.others.iter().filter(theirs).map(apart));
        }
        return Ok(Some(Begin {
            base: steps.base.filter(|_| !review),
            shared: false,
            start: Some(Start {
                tip: target,
                from: steps.from,
                busy: steps.busy.is_some(),
                commands: steps.commands,
                stays: steps.stays,
                apart: left,
                under,
                ..Default::default()
            }),
        }));
    }
    Ok(None)
}

fn apart(o: &Other) -> Apart {
    Apart {
        task: o.task,
        commit: o.commit.clone(),
    }
}

/// Whether nothing of what `start` had the role run is left to run.
fn nothing_left(at: &Place<'_>, start: &Start) -> Result<bool, CodeError> {
    if start.commands.is_empty() {
        return Ok(true);
    }
    let left = code::left_to_run(at.git, at.path, start.given_at(), &start.commands)?;
    Ok(left.is_none_or(|l| l.is_empty()))
}

/// What is left of a task's start for the role that holds it, as its session
/// starts again: nothing once its worktree holds the code; what it did not
/// run of the commands, also when it stopped in the middle of them; and a
/// merge when it went on without that code. `None`: as the board says.
pub fn left(at: &Place<'_>, task: &Task) -> Result<Option<Vec<String>>, CodeError> {
    let Some(start) = task.start.as_ref().filter(|s| !s.commands.is_empty()) else {
        return Ok(None);
    };
    let given = &start.commands;
    if let Some(left) = code::left_to_run(at.git, at.path, start.given_at(), given)? {
        return Ok(Some(left));
    }
    let Some(head) = code::head_of(at.git, at.path)? else {
        return Ok(None);
    };
    if task.is_review() {
        return Ok((head == start.tip).then(Vec::new));
    }
    Ok(Some(match came_in(at, start, &head)? {
        CameIn::At(_) => Vec::new(),
        CameIn::Missing => vec![code::merge_command(at.git, at.path, &start.tip)?],
    }))
}

/// Whether a task's work, at one commit, holds the code it was to start
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameIn {
    /// It does: its own changes start at this commit.
    At(String),
    Missing,
}

/// Whether the work at `head` holds the code of `start`
/// ([`code::came_in`]).
pub fn came_in(at: &Place<'_>, start: &Start, head: &str) -> Result<CameIn, CodeError> {
    let from = [Some(start.from.as_str()), start.stays.as_deref()];
    let from: Vec<&str> = from.into_iter().flatten().collect();
    let found = code::came_in(at.git, at.path, &from, &start.tip, head)?;
    Ok(found.map_or(CameIn::Missing, CameIn::At))
}

/// What a finished work holds besides its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct End {
    /// Whether it holds the code it was to start from; `None`: a task no code
    /// was read for.
    pub came_in: Option<CameIn>,
    /// The work nobody accepted that it was not to hold.
    pub carries: Vec<Apart>,
    /// What its role runs before it is finished: what moves its own commits
    /// off that, or brings the code in that is missing.
    pub commands: Vec<String>,
    /// All other work it holds that the team's code does not
    /// ([`Work::along`]).
    pub along: Vec<Apart>,
}

/// What the work of `task`, of the role `role`, holds at `head`, beside the
/// `others` of its board.
pub fn end(
    at: &Place<'_>,
    role: &str,
    task: &Task,
    others: &[Other],
    head: &str,
) -> Result<End, CodeError> {
    if task.is_review() {
        return Ok(End::default());
    }
    let newest: Vec<&str> = at.newest.into_iter().collect();
    let new = code::new_in(at.git, at.path, head, &newest)?;
    // Each other task's work as it is, else as it was when this one began, or
    // was finished before: a task done again may have gone on elsewhere.
    let mut end = End::default();
    let before = task.start.iter().flat_map(|s| s.under.iter().cloned());
    let last = task.work.iter().flat_map(|w| w.along.iter().cloned());
    for a in others.iter().map(apart).chain(before).chain(last) {
        let known = |k: &Apart| k.task == a.task && (a.task > 0 || k.commit == a.commit);
        if new.contains(&a.commit) && !end.along.iter().any(known) {
            end.along.push(a);
        }
    }
    let Some(start) = &task.start else {
        return Ok(end);
    };
    end.came_in = Some(came_in(at, start, head)?);
    // What it may hold: the code it began with, and what stayed under that.
    let may = [Some(start.tip.as_str()), start.stays.as_deref()];
    let may: Vec<&str> = newest
        .into_iter()
        .chain(may.into_iter().flatten())
        .collect();
    let besides = code::new_in(at.git, at.path, head, &may)?;
    if besides.contains(&start.from) && !end.along.iter().any(|a| a.commit == start.from) {
        end.along.push(Apart {
            task: 0,
            commit: start.from.clone(),
        });
    }
    let accepted = |id: u64| {
        let of = others.iter().find(|o| o.task == id);
        of.is_some_and(|o| o.state == OtherState::Accepted)
    };
    let carried = start.apart.iter();
    let carried = carried.filter(|a| besides.contains(&a.commit) && !accepted(a.task));
    end.carries = carried.cloned().collect();
    if end.carries.is_empty() {
        if end.came_in == Some(CameIn::Missing) {
            end.commands = vec![code::merge_command(at.git, at.path, &start.tip)?];
        }
    } else {
        // All that is apart, not only what it holds by that very commit.
        let apart: Vec<String> = start.apart.iter().map(|a| a.commit.clone()).collect();
        end.commands = code::move_off(
            at.git,
            at.path,
            &MoveOff {
                head,
                tip: &start.tip,
                stays: start.stays.as_deref(),
                from: &start.from,
                newest: at.newest,
                apart: &apart,
                keep_as: &keep_as(role, task.id),
            },
        )?;
    }
    Ok(end)
}

/// The work a merge of `task`'s brings along that nobody accepted, for the
/// one who merges it, in a sentence; empty: none.
pub fn brings(board: &Board, task: &Task) -> String {
    let along: &[Apart] = task.work.as_ref().map_or(&[], |w: &Work| &w.along);
    let mut named: Vec<String> = Vec::new();
    for a in along {
        let at = short_commit(&a.commit);
        if a.task == 0 {
            named.push(format!(
                "commits up to {at} that its role's worktree held before and no task has"
            ));
            continue;
        }
        let what = match board.get(a.task) {
            Some(t) => match t.status {
                TaskStatus::Done => continue,
                TaskStatus::Review if t.stage().is_none() => "which waits for your look",
                TaskStatus::Review => "which is in review",
                TaskStatus::Cancelled => "which was cancelled",
                TaskStatus::Failed => "which failed",
                _ => "which was sent back",
            },
            None => "which is gone from the board",
        };
        named.push(format!("task {} ({at}), {what}", a.task));
    }
    if named.is_empty() {
        return String::new();
    }
    format!(
        "Its commit brings along work nobody accepted: {}. Look at that first: a merge of the one \
         takes the other in. ",
        named.join("; ")
    )
}

/// What a worker whose work lacks the code it was to start from is told
/// when it says its task is done.
pub fn bring_in_first(start: &Start, end: &End) -> String {
    format!(
        "Your work does not hold the code this task starts from ({}): what you wrote and checked \
         was without it. Bring it in: {}, as its own Bash call (a conflict is yours to \
         resolve: keep what both sides mean, and commit the merge). Then check your work again \
         and call task_done again (outcome \"failed\" is never refused).",
        short_commit(&start.tip),
        end.commands.join(", then ")
    )
}

/// What a worker whose work holds other work that nobody accepted is told
/// when it says its task is done.
pub fn move_off_first(end: &End) -> String {
    let tasks: Vec<String> = end
        .carries
        .iter()
        .map(|a| format!("task {} ({})", a.task, short_commit(&a.commit)))
        .collect();
    let steps: String = end.commands.iter().map(|c| format!("    {c}\n")).collect();
    format!(
        "Your work holds that of {}, which nobody accepted yet: merging yours would bring it \
         along. Move your own commits off it: run these in order, each by itself, as its own Bash \
         call, exactly as written:\n{steps}Nothing is lost by them. A conflict is yours to \
         resolve: keep what this task means, git add it, then git cherry-pick --continue. Then \
         check your work again and call task_done again (outcome \"failed\" is never refused).",
        tasks.join(" and ")
    )
}

/// What a worker is told that says its task is done while git is in the
/// middle of `what` in its worktree ("a cherry-pick").
pub fn end_first(what: &str) -> String {
    let how = match what {
        "a cherry-pick" => {
            "resolve what it stopped at and git add it, then git cherry-pick --continue until it is \
             through (git cherry-pick --quit when nothing of it is left to do)"
        }
        "a rebase" => "resolve what it stopped at and git add it, then git rebase --continue",
        "a merge" => "resolve its conflicts, git add them and git commit",
        _ => "finish it, or abort it",
    };
    format!(
        "{}{} is under way in your worktree, so your work may be there only in part. End it first: \
         {how}. Then check your work again and call task_done again (outcome \"failed\" is never \
         refused).",
        what[..1].to_uppercase(),
        &what[1..]
    )
}

#[cfg(test)]
mod tests;
