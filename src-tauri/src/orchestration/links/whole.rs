//! An application whose parts have repositories of their own, as a whole
//! (docs/TEAMS.md "Separate repositories, checked together"): which folder
//! of it each team's repository belongs at ([`LedBy::mount`]), and the
//! version of each that the checks on a goal's whole change run with — the
//! last one the leading lead accepted. Mother Claude puts them together in
//! a repository of its own (`crate::machines::code::compose`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;
use crate::machines::code::Piece;
use crate::orchestration::board::Version;
use crate::orchestration::delegation::branch_tip;

/// The folder of the whole `given` names, as it is kept; empty: none.
pub(super) fn check_mount(led: &[&Team], given: Option<&str>) -> ApiResult<Option<String>> {
    let Some(given) = given.map(str::trim).filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    let Some(mount) = crate::orchestration::templates::mount_folder(given) else {
        return Err(bad(format!(
            "{given:?} is no folder inside the application: use one such as apps/pay."
        )));
    };
    let within = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/"));
    for t in led {
        let theirs = t.led_by.as_ref().and_then(|l| l.mount.as_deref());
        if let Some(m) = theirs.filter(|m| within(&mount, m) || within(m, &mount)) {
            return Err(bad(format!(
                "{mount} and {m}, where {} belongs, cannot both have a repository of their own.",
                t.label
            )));
        }
    }
    Ok(Some(mount))
}

/// The teams of `leader`'s application whose repository belongs at a folder
/// of the whole.
fn mounted(state: &AppState, leader: &Team) -> Vec<(Team, String)> {
    let at = |t: Team| {
        let l = t.led_by.as_ref().filter(|l| !l.copy)?;
        let mount = l.mount.clone()?;
        Some((t, mount))
    };
    led_teams(state, &leader.id)
        .into_iter()
        .filter_map(at)
        .collect()
}

/// Whether the application `leader` leads is put together from several
/// repositories to be checked as a whole.
pub fn puts_together(state: &AppState, leader: &Team) -> bool {
    !mounted(state, leader).is_empty()
}

/// What the whole application is put together from besides the leading
/// team's own code at `tip`: each part's files, and every version by its
/// folder — the leading team's first, and the parts nobody started, which
/// are not in it. `None`: it is one repository.
pub async fn parts_of(
    state: &AppState,
    leader: &Team,
    tip: &str,
) -> Result<Option<(Vec<Piece>, Vec<Version>)>, String> {
    let teams = mounted(state, leader);
    if teams.is_empty() {
        return Ok(None);
    }
    let boards = &state.teams.boards;
    // Which of its tasks for other teams it accepted.
    let accepted: BTreeMap<u64, bool> = boards.read(&leader.project, |b| {
        let theirs = b.tasks.iter().filter(|t| t.team.is_some());
        theirs
            .map(|t| (t.id, t.status == TaskStatus::Done))
            .collect()
    });
    let mut pieces = Vec::new();
    let mut versions = vec![Version {
        mount: String::new(),
        team: leader.label.clone(),
        commit: Some(tip.to_string()),
        accepted: true,
        ..Default::default()
    }];
    for (team, mount) in teams {
        let (done, before) = boards.read(&team.project, |b| {
            let ours = |g: &&Goal| g.from.as_ref().is_some_and(|f| f.team == leader.id);
            let took = |g: &&Goal| {
                let task = g.from.as_ref().map(|f| f.task);
                g.status == GoalStatus::Done && task.and_then(|t| accepted.get(&t)) == Some(&true)
            };
            let done = b.goals.iter().filter(ours).filter(took);
            let done = done.max_by_key(|g| g.ended_at).and_then(finished_at);
            // Else as it was before its first goal of this application.
            let first = b.goals.iter().filter(ours).min_by_key(|g| g.created_at);
            (done, first.and_then(|g| g.base.clone()))
        });
        let commit = match (&done, before) {
            (Some(c), _) => Some(c.clone()),
            (None, Some(c)) => Some(c),
            (None, None) => branch_tip(state, &team).await,
        };
        let Some(commit) = commit else {
            return Err(format!(
                "{}, which belongs at {mount}, has no commit to put there",
                team.project
            ));
        };
        pieces.push(Piece {
            repo: PathBuf::from(&team.project),
            commit: commit.clone(),
            at: mount.clone(),
        });
        versions.push(Version {
            mount,
            team: team.label.clone(),
            commit: Some(commit),
            accepted: done.is_some(),
            ..Default::default()
        });
    }
    // The ones its template names that nobody has started.
    let there: Vec<String> = versions.iter().map(|v| v.mount.clone()).collect();
    let named = leader.template.teams.iter();
    let missing = named.filter_map(|s| {
        let mount = crate::orchestration::templates::mount_folder(s.mount.as_deref()?)?;
        (!there.contains(&mount)).then(|| Version {
            mount,
            team: s.title.clone(),
            ..Default::default()
        })
    });
    versions.extend(missing.collect::<Vec<_>>());
    Ok(Some((pieces, versions)))
}

/// The commit a finished goal's review approved.
fn finished_at(g: &Goal) -> Option<String> {
    let finish = g.finish.as_ref().and_then(|f| f.commit.clone());
    let approved = g
        .review
        .as_ref()
        .filter(|r| r.state == FinalState::Approved);
    finish.or_else(|| approved.and_then(|r| r.head.clone()))
}
