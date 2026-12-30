//! A role session that sits quiet with something of its own to do
//! (docs/TEAMS.md "A role that stops without a result"): a worker holding a
//! task is asked for its result once, then the task goes to the lead; the
//! lead is reminded of its own moves, each once. A role that sits quiet
//! long after that, or silent in its turn, stalls its team: a need, told
//! to the phone once ([`note_stall`]).

use std::collections::BTreeSet;

use super::*;
use crate::orchestration::moves::{self, Move};
use crate::orchestration::needs;
use crate::orchestration::teams::RoleState;

/// A worker that sits quiet this long holding a task that waits for
/// nothing is asked for its result; asked, quiet this long again without
/// one, its task waits for the lead's decision.
pub const RESULT_ASK_AFTER_MS: i64 = 2 * 60_000;

/// A lead that sits quiet this long with moves of its own is reminded of
/// them, each once.
pub const LEAD_REMIND_AFTER_MS: i64 = 5 * 60_000;

/// At most this many moves are named in one reminder.
const REMINDER_MOVES: usize = 8;

/// What Mother Claude asks the session that stopped holding task `t`
/// without a result.
pub fn result_asked(t: &Task) -> String {
    let id = t.id;
    // Its time to look again came, and it said nothing of it since: it may
    // wait still, or be done.
    let later = t.look.as_ref().map_or_else(String::new, |l| {
        format!(
            "while it still waits for what it was set aside for («{}»), set it aside again with \
             task_update {{\"id\": {id}, \"later\": \"30m\", \"note\": …}}{}; ",
            super::packet::whole(&l.note),
            super::packet::theirs(t)
        )
    });
    let need = format!(
        "{later}or, when you cannot go on, say what you need with task_update {{\"id\": {id}, \
         \"blocked\": \"your question\", \"need\": \"context\", \"decision\" or \"access\"}}"
    );
    let verdict = |of: String, args: String| {
        format!(
            "[Mother Claude · board] You hold review task {id} of {of}, and your session \
             stopped without a verdict. Give it with task_review {{{args}, \"verdict\": \
             \"approve\" or \"changes\", \"summary\": …}} — {need}. Go on from where your review \
             stands: do not start it again."
        )
    };
    match (t.review_of, t.review_of_goal) {
        (Some(w), _) => verdict(format!("task {w}'s work"), format!("\"id\": {w}")),
        (None, Some(g)) => verdict(format!("goal {g}'s whole change"), format!("\"goal\": {g}")),
        (None, None) => format!(
            "[Mother Claude · board] You hold task {id} «{}», and your session stopped without \
             a result. Finish it with task_done {{\"id\": {id}, \"summary\": …}} — {need}. Go \
             on from where its work stands: do not start it again.",
            t.title.split_whitespace().collect::<Vec<_>>().join(" ")
        ),
    }
}

/// `role`'s own moves on its team's board, oldest first.
pub(super) fn own_moves(state: &AppState, team: &Team, role: &RoleDef) -> Vec<Move> {
    let mut mine = moves::all(state, team);
    mine.retain(|m| m.is_for(&role.id, role.lead));
    mine
}

/// The lead's reminder of `moves` of its own that wait (oldest first).
pub fn lead_reminder(moves: &[&Move]) -> String {
    let mut lines: Vec<String> = moves
        .iter()
        .take(REMINDER_MOVES)
        .map(|m| format!("- {}", m.what))
        .collect();
    if moves.len() > REMINDER_MOVES {
        lines.push(format!("- and {} more", moves.len() - REMINDER_MOVES));
    }
    format!(
        "[Mother Claude · board] These wait for you, oldest first:\n{}\nteam_status lists \
         everything that waits for you (yourMoves).",
        lines.join("\n")
    )
}

/// `role`'s session is up and between turns (`held`: the task it holds,
/// the most urgent): a worker holding a task that waits for nothing is
/// asked for its result once it sat quiet for [`RESULT_ASK_AFTER_MS`], once
/// a round, and quiet as long again without one, its task waits for the
/// lead's decision; the lead is reminded of its own moves once it sat
/// quiet for [`LEAD_REMIND_AFTER_MS`], each move once. Whether the team's
/// view changed.
pub async fn nudge_quiet(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    held: Option<&Task>,
    now: i64,
) -> bool {
    let slot = team.slot(&role.id);
    // (One that asked another session in the background goes on with its answer.)
    let id = slot.session_id.as_deref();
    let asked = id.is_some_and(|s| state.mcp.asks().waits(s, now));
    let held = held.filter(|t| !role.lead && !t.waits() && !asked);
    let mut fresh: Vec<Move> = Vec::new();
    let mut own = false;
    // A foreign session is a person's own: never asked anything.
    if role.lead && !slot.foreign {
        let mine = own_moves(state, team, role);
        own = !mine.is_empty();
        // A move that no longer waits is forgotten: should it come back, it
        // is reminded of again.
        let keys: BTreeSet<String> = mine.iter().map(Move::key).collect();
        let reminded = state.teams.with_runtime(&team.id, &role.id, |r| {
            r.reminded.retain(|k| keys.contains(k));
            r.reminded.clone()
        });
        fresh = mine
            .into_iter()
            .filter(|m| !reminded.contains(&m.key()))
            .collect();
    }
    // The lead is watched while any move of its own waits, reminded or not:
    // how long it sits quiet after its reminders says whether it stalls its
    // team ([`note_stall`]).
    let watch = held.is_some() || own;
    let quiet = watch && super::super::teams::quiet(state, &slot).await == Some(true);
    let rt = state.teams.runtime(&team.id, &role.id);
    if !quiet {
        if rt.quiet_since.is_some() {
            state
                .teams
                .with_runtime(&team.id, &role.id, |r| r.quiet_since = None);
        }
        return false;
    }
    let since = match rt.quiet_since {
        Some(s) => s,
        None => {
            state
                .teams
                .with_runtime(&team.id, &role.id, |r| r.quiet_since = Some(now));
            now
        }
    };
    // Its turn on what it is told starts the wait again; a message that
    // did not reach it is tried again after as long.
    let restart = || {
        state
            .teams
            .with_runtime(&team.id, &role.id, |r| r.quiet_since = None);
    };
    if let (Some(t), Some(sid)) = (held, slot.session_id.as_deref()) {
        match t.result_asked_at {
            None if now - since >= RESULT_ASK_AFTER_MS => {
                restart();
                if !super::super::delegation::deliver(state, team, &role.id, &result_asked(t)).await
                {
                    return false;
                }
                let asked = state
                    .teams
                    .boards
                    .mutate(&team.project, |b| b.ask_result(t.id, sid, now));
                if let Ok(c) = asked {
                    super::super::delegation::on_change(state, &team.id, c).await;
                    return true;
                }
            }
            Some(asked) if now - since.max(asked) >= RESULT_ASK_AFTER_MS => {
                restart();
                let blocked = state
                    .teams
                    .boards
                    .mutate(&team.project, |b| b.no_result(t.id, sid, now));
                if let Ok(c) = blocked {
                    super::super::delegation::on_change(state, &team.id, c).await;
                    return true;
                }
            }
            _ => {}
        }
        return false;
    }
    if fresh.is_empty() || now - since < LEAD_REMIND_AFTER_MS {
        return false;
    }
    restart();
    let these: Vec<&Move> = fresh.iter().collect();
    if !super::super::delegation::deliver(state, team, &role.id, &lead_reminder(&these)).await {
        return false;
    }
    state.teams.with_runtime(&team.id, &role.id, |r| {
        r.reminded.extend(fresh.iter().map(Move::key));
        r.reminded_at = Some(now);
    });
    true
}

/// Whether `role` stalls its team now ([`needs::stall`]), told to the
/// phone once, when the stall begins. Whether the team's view changed: a
/// stall began or ended.
pub async fn note_stall(state: &AppState, team: &Team, role: &RoleDef, now: i64) -> bool {
    let slot = team.slot(&role.id);
    let rt = state.teams.runtime(&team.id, &role.id);
    let silent_since = super::super::teams::role_silent_since(state, &slot).await;
    // Its moves matter only once it sat quiet that long.
    let moves = match rt.quiet_since.filter(|s| now - s >= needs::STALL_QUIET_MS) {
        Some(_) => own_moves(state, team, role),
        None => Vec::new(),
    };
    let facts = needs::RoleFacts {
        id: &role.id,
        title: &role.title,
        state: match silent_since {
            Some(_) => RoleState::Running,
            None => RoleState::Idle,
        },
        wait_reasons: &[],
        waiting_since: None,
        last_error: None,
        quiet_since: rt.quiet_since,
        silent_since,
        current_task: None,
        moves: &moves,
    };
    // Told when it begins, not again while it lasts: its start, read from
    // another computer's span, moves a little at each look.
    match (needs::stall(&facts, now), rt.stalled) {
        (Some(n), None) => {
            let since = n.since.unwrap_or(now);
            state
                .teams
                .with_runtime(&team.id, &role.id, |r| r.stalled = Some(since));
            super::super::delegation::push_stalled(state, team, &role.id, &n.detail);
            true
        }
        (None, Some(_)) => {
            state
                .teams
                .with_runtime(&team.id, &role.id, |r| r.stalled = None);
            true
        }
        _ => false,
    }
}

/// `role`'s session is not up, or a pause holds it: it stalls nothing.
/// Whether a stall it was told for ended.
pub(super) fn end_stall(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    let rt = state.teams.runtime(&team.id, &role.id);
    if rt.stalled.is_none() {
        return false;
    }
    state
        .teams
        .with_runtime(&team.id, &role.id, |r| r.stalled = None);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::moves::{MoveKind, Who};

    fn task(id: u64, title: &str) -> Task {
        Task {
            id,
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_holder_is_asked_for_what_its_task_waits_for() {
        let t = task(3, "Login\n  form");
        assert_eq!(
            result_asked(&t),
            "[Mother Claude · board] You hold task 3 «Login form», and your session stopped \
             without a result. Finish it with task_done {\"id\": 3, \"summary\": …} — or, when \
             you cannot go on, say what you need with task_update {\"id\": 3, \"blocked\": \
             \"your question\", \"need\": \"context\", \"decision\" or \"access\"}. Go on from \
             where its work stands: do not start it again."
        );
        let review = Task {
            review_of: Some(3),
            ..task(5, "Review")
        };
        let text = result_asked(&review);
        assert!(
            text.starts_with(
                "[Mother Claude · board] You hold review task 5 of task 3's work, and your \
                 session stopped without a verdict. Give it with task_review {\"id\": 3, \
                 \"verdict\": \"approve\" or \"changes\", \"summary\": …} — or,"
            ),
            "{text}"
        );
        assert!(
            text.contains("task_update {\"id\": 5, \"blocked\""),
            "{text}"
        );
        let final_review = Task {
            review_of_goal: Some(2),
            ..task(6, "Final review")
        };
        let text = result_asked(&final_review);
        assert!(
            text.contains("review task 6 of goal 2's whole change")
                && text.contains("task_review {\"goal\": 2, \"verdict\""),
            "{text}"
        );
    }

    #[test]
    fn the_leads_reminder_names_its_moves_oldest_first_and_counts_the_rest() {
        let m = |n: i64| Move {
            who: Who::Lead,
            kind: MoveKind::Work,
            role: None,
            team: None,
            what: format!("Move {n}."),
            goal: None,
            task: Some(n as u64),
            since: n,
        };
        let two = [m(1), m(2)];
        assert_eq!(
            lead_reminder(&two.iter().collect::<Vec<_>>()),
            "[Mother Claude · board] These wait for you, oldest first:\n- Move 1.\n- Move 2.\n\
             team_status lists everything that waits for you (yourMoves)."
        );
        let many: Vec<Move> = (1..=11).map(m).collect();
        let text = lead_reminder(&many.iter().collect::<Vec<_>>());
        assert!(text.contains("- Move 8.\n- and 3 more\n"), "{text}");
        assert!(!text.contains("Move 9."), "{text}");
        // Each move is told apart by its goal, its task and what it asks.
        assert_ne!(m(1).key(), m(2).key());
        assert_eq!(m(1).key(), m(1).key());
    }
}
