//! When a task was worked on, as its history tells it: the rounds somebody held
//! it in, and in each the times it waited for nothing: not set aside, nor for an
//! answer. A role that takes others while one of its tasks is set aside
//! ([`Wait::take_next`]) has several at a time: whose a moment was — what its
//! session used then, what it wrote then — is asked here.

use super::*;

/// One round of a task: from its assignment until it was handed in, ended or
/// given back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Round {
    pub from: i64,
    /// `None`: it is held.
    pub to: Option<i64>,
    /// When it was worked on: not while it was set aside or blocked. The last
    /// one is open while it still is.
    pub worked: Vec<(i64, Option<i64>)>,
}

impl Round {
    fn begun(at: i64) -> Self {
        Self {
            from: at,
            to: None,
            worked: vec![(at, None)],
        }
    }

    fn rests(&mut self, at: i64) {
        if let Some(open) = self.worked.last_mut().filter(|w| w.1.is_none()) {
            open.1 = Some(at.max(open.0));
        }
    }

    fn goes_on(&mut self, at: i64) {
        if self.worked.last().is_none_or(|w| w.1.is_some()) {
            self.worked.push((at, None));
        }
    }

    fn ends(&mut self, at: i64) {
        self.rests(at);
        self.to = Some(at.max(self.from));
    }

    fn holds(&self, at: i64) -> bool {
        self.from <= at && self.to.is_none_or(|to| at < to)
    }

    /// What its session was at, as of `at`, in this round: worked on (since
    /// when), or left (when last).
    fn standing(&self, at: i64) -> (bool, i64) {
        let begun = self.worked.iter().rev().find(|w| w.0 <= at);
        match begun {
            Some((from, to)) if to.is_none_or(|to| at < to) => (true, *from),
            Some((_, to)) => (false, to.unwrap_or(at)),
            None => (false, self.from),
        }
    }
}

impl Task {
    /// Its rounds, oldest first. (Of a very long history the first may be gone.)
    pub fn rounds(&self) -> Vec<Round> {
        let mut out: Vec<Round> = Vec::new();
        for h in &self.history {
            let said = h.detail.as_deref().unwrap_or_default();
            let moved = said.split_once(" → ").filter(|_| h.action == "status");
            let of_held = |s: &str| {
                let name = s.split_whitespace().next().unwrap_or_default();
                TaskStatus::parse(name).is_some_and(TaskStatus::held)
            };
            let left = moved.is_some_and(|(from, to)| of_held(from) && !of_held(to));
            let of_round = ["set aside", "looks again", "released", "unblocked"];
            let in_round = left || of_round.contains(&&*h.action);
            // (The line that began it is gone.)
            let first = self.started_at.filter(|at| out.is_empty() && *at <= h.at);
            if let Some(at) = first.filter(|_| in_round) {
                out.push(Round::begun(at));
            }
            let open = out.last_mut().filter(|r| r.to.is_none());
            match (h.action.as_str(), open) {
                ("claimed" | "assigned", None) => out.push(Round::begun(h.at)),
                ("set aside" | "blocked", Some(r)) => r.rests(h.at),
                ("looks again" | "unblocked", Some(r)) => r.goes_on(h.at),
                // (Given to another role, or to a kind.)
                ("released" | "role" | "kind", Some(r)) => r.ends(h.at),
                (_, Some(r)) if left => r.ends(h.at),
                _ => {}
            }
        }
        let open = out.last_mut().filter(|r| r.to.is_none());
        match (open, self.status.held()) {
            (Some(r), false) => r.ends(self.ended_at.unwrap_or(self.updated_at)),
            (None, true) => {
                let began = self.round_started_at.or(self.started_at);
                out.push(Round::begun(began.unwrap_or(self.created_at)));
            }
            _ => {}
        }
        out
    }

    /// The rounds of the role it is for now. (What another one did of it, before
    /// it was given to this one, is not this one's.)
    pub fn own_rounds(&self) -> Vec<Round> {
        let given = |h: &&HistoryEntry| matches!(h.action.as_str(), "role" | "kind");
        let since = self.history.iter().rfind(given).map(|h| h.at);
        let mut its = self.rounds();
        its.retain(|r| since.is_none_or(|at| r.from >= at));
        its
    }

    /// When whoever held it last let go of it: handed in, ended, given back.
    /// `None` while it is held, and for one nobody ever held.
    pub fn left_at(&self) -> Option<i64> {
        self.rounds().last()?.to
    }
}

/// The one of `tasks` that `session` is at now, of all it holds: what it was
/// handed, or what came back to it, last; while all of it waits, what it left
/// last.
pub fn at_now(tasks: &[Task], session: &str) -> Option<u64> {
    let held = tasks.iter().filter(|t| t.held_by(session));
    let last = held.max_by_key(|t| {
        let now = t.rounds().last().map(|r| r.standing(i64::MAX));
        (now, t.id)
    });
    last.map(|t| t.id)
}

/// [`at_now`], and since when: as it was handed that, or as that came back to it,
/// last.
pub fn at_since(tasks: &[Task], session: &str) -> Option<(u64, i64)> {
    let id = at_now(tasks, session)?;
    let task = tasks.iter().find(|t| t.id == id)?;
    let last = task.rounds().pop()?;
    let since = last.worked.last().map_or(last.from, |w| w.0);
    Some((id, since))
}

/// The times between `from` and `to` that the session of `task`'s role spent on
/// others of `tasks` while it had this one too. It is at one at a time: at what
/// it was handed, or what came back to it, last; and while all it has waits, at
/// what it left last.
pub fn at_others(tasks: &[Task], task: &Task, from: i64, to: i64) -> Vec<(i64, i64)> {
    let Some(role) = task.role.as_deref() else {
        return Vec::new();
    };
    let its = tasks.iter().filter(|t| t.role.as_deref() == Some(role));
    let rounds: Vec<(u64, Round)> = its
        .flat_map(|t| t.own_rounds().into_iter().map(|r| (t.id, r)))
        .filter(|(_, r)| r.from < to && r.to.is_none_or(|end| end > from))
        .collect();
    let mut marks: Vec<i64> = rounds
        .iter()
        .flat_map(|(_, r)| {
            let worked = r.worked.iter().flat_map(|w| [Some(w.0), w.1]);
            worked.chain([Some(r.from), r.to]).flatten()
        })
        .filter(|at| (from..to).contains(at))
        .chain([from, to])
        .collect();
    marks.sort_unstable();
    marks.dedup();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for w in marks.windows(2) {
        let (a, b) = (w[0], w[1]);
        let at = rounds.iter().filter(|(_, r)| r.holds(a));
        let last = at.max_by_key(|(id, r)| (r.standing(a), *id));
        if last.is_none_or(|(id, _)| *id == task.id) {
            continue;
        }
        match out.last_mut().filter(|o| o.1 == a) {
            Some(o) => o.1 = b,
            None => out.push((a, b)),
        }
    }
    out
}
