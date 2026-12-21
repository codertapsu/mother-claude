//! Goals in order: a goal that comes after others ([`Goal::after`]), whose
//! tasks start once each of them is done ([`WaitKind::After`]), from where
//! their work left the team's branch.

use super::*;

/// How a goal's history names what it comes after.
pub(super) fn after_detail(after: &[u64]) -> String {
    match after.is_empty() {
        true => "no other goal".into(),
        false => goals_named(after),
    }
}

/// "was" for one, "were" for more.
fn was_were(n: usize) -> &'static str {
    if n == 1 {
        "was"
    } else {
        "were"
    }
}

impl Board {
    /// The goals goal `g` comes after that are not done: still open, or
    /// cancelled. One no longer on the board is not waited for, as a task
    /// does not wait for a task no longer there.
    pub fn waits_for(&self, g: &Goal) -> Vec<u64> {
        g.after
            .iter()
            .copied()
            .filter(|a| self.goal(*a).is_some_and(|x| x.status != GoalStatus::Done))
            .collect()
    }

    /// Of those, the cancelled ones: its work cannot start until they are
    /// open again and done, or it no longer comes after them.
    pub fn cancelled_after(&self, g: &Goal) -> Vec<u64> {
        g.after
            .iter()
            .copied()
            .filter(|a| {
                self.goal(*a)
                    .is_some_and(|x| x.status == GoalStatus::Cancelled)
            })
            .collect()
    }

    /// The open goals that come after goal `id`.
    pub fn comes_after(&self, id: u64) -> Vec<&Goal> {
        self.open_goals()
            .filter(|g| g.after.contains(&id))
            .collect()
    }

    /// Whether what goal `after` names is done: its work may start.
    pub(super) fn after_done(&self, after: &[u64]) -> bool {
        after
            .iter()
            .all(|a| self.goal(*a).is_none_or(|x| x.status == GoalStatus::Done))
    }

    /// The active goals whose work starts once goal `id` is done: they come
    /// after it, have no base yet and wait for nothing else.
    pub(super) fn starting_after(&self, id: u64) -> Vec<u64> {
        self.comes_after(id)
            .into_iter()
            .filter(|g| g.status == GoalStatus::Active && g.base.is_none())
            .filter(|g| self.waits_for(g).iter().all(|a| *a == id))
            .map(|g| g.id)
            .collect()
    }

    /// What goal `id` (none: a new one) may come after, from what was
    /// asked: each goal once, at most [`MAX_AFTER`], every one on this board,
    /// not itself and not cancelled, and none that comes after it already,
    /// through others or not (a cycle would never start).
    pub(super) fn check_after(
        &self,
        id: Option<u64>,
        asked: &[u64],
    ) -> Result<Vec<u64>, BoardError> {
        let mut after: Vec<u64> = Vec::new();
        for a in asked {
            if !after.contains(a) {
                after.push(*a);
            }
        }
        if after.len() > MAX_AFTER {
            return Err(BoardError::Invalid(format!(
                "A goal comes after at most {MAX_AFTER} others."
            )));
        }
        for a in &after {
            if Some(*a) == id {
                return Err(BoardError::Invalid(format!(
                    "Goal {a} cannot come after itself."
                )));
            }
            match self.goal(*a) {
                None => {
                    return Err(BoardError::Invalid(format!(
                        "No goal {a} on this board: a goal comes after goals already set."
                    )))
                }
                Some(g) if g.status == GoalStatus::Cancelled => {
                    return Err(BoardError::Conflict(format!(
                        "Goal {a} was cancelled: a goal does not come after a cancelled one. \
                         Open it again first, or leave it out."
                    )))
                }
                Some(_) => {}
            }
        }
        if let Some(cycle) = id.and_then(|id| self.goal_cycle(id, &after)) {
            let path: Vec<String> = cycle.iter().map(|g| format!("goal {g}")).collect();
            return Err(BoardError::Invalid(format!(
                "That would be a cycle, which never starts: {} (each comes after the next).",
                path.join(" → ")
            )));
        }
        Ok(after)
    }

    /// How one of `after` already comes after goal `id`, if one does: the
    /// goals from `id` back to itself.
    fn goal_cycle(&self, id: u64, after: &[u64]) -> Option<Vec<u64>> {
        let mut seen = HashSet::new();
        let mut stack: Vec<Vec<u64>> = after.iter().rev().map(|a| vec![id, *a]).collect();
        while let Some(path) = stack.pop() {
            let at = *path.last()?;
            if at == id {
                return Some(path);
            }
            if !seen.insert(at) {
                continue;
            }
            for next in self
                .goal(at)
                .map(|g| g.after.as_slice())
                .unwrap_or_default()
                .iter()
                .rev()
            {
                let mut p = path.clone();
                p.push(*next);
                stack.push(p);
            }
        }
        None
    }

    /// How goal `g`'s place in the order reads while it waits: what it
    /// comes after, and when its tasks start. None when it waits for
    /// nothing.
    pub fn order_line(&self, g: &Goal) -> Option<String> {
        let waits = self.waits_for(g);
        if waits.is_empty() || g.status.ended() {
            return None;
        }
        let gone = self.cancelled_after(g);
        if !gone.is_empty() {
            let keep: Vec<String> = g
                .after
                .iter()
                .filter(|a| !gone.contains(a))
                .map(u64::to_string)
                .collect();
            let (they, them) = match gone.len() {
                1 => (goals_named(&gone), "it"),
                _ => ("they".to_string(), "them"),
            };
            return Some(format!(
                "It comes after {}, which {} cancelled: its work cannot start until {they} {} \
                 open again and done, or it no longer comes after {them} (team_goal {{\"id\": \
                 {}, \"after\": [{}]}}).",
                goals_named(&gone),
                was_were(gone.len()),
                if gone.len() == 1 { "is" } else { "are" },
                g.id,
                keep.join(", ")
            ));
        }
        Some(match waits.as_slice() {
            [one] => format!("It comes after goal {one}: its tasks start once that goal is done."),
            _ => format!(
                "It comes after {}: its tasks start once they are done.",
                goals_named(&waits)
            ),
        })
    }

    /// What goal `g` closing, being cancelled or opening again does to the
    /// open goals that come after it. None when none does.
    pub fn after_line(&self, g: &Goal, before: GoalStatus) -> Option<String> {
        let next = self.comes_after(g.id);
        if next.is_empty() {
            return None;
        }
        let id = g.id;
        let ids: Vec<u64> = next.iter().map(|x| x.id).collect();
        let which = |ids: &[u64]| match ids.len() {
            1 => format!("The work of goal {}, which comes after it,", ids[0]),
            _ => format!("The work of {}, which come after it,", goals_named(ids)),
        };
        match g.status {
            GoalStatus::Done => {
                let free: Vec<u64> = next
                    .iter()
                    .filter(|x| x.status == GoalStatus::Active && self.waits_for(x).is_empty())
                    .map(|x| x.id)
                    .collect();
                (!free.is_empty()).then(|| format!("{} may start now.", which(&free)))
            }
            GoalStatus::Cancelled => {
                let change = match ids.as_slice() {
                    [one] => format!(
                        "what goal {one} comes after (team_goal {{\"id\": {one}, \"after\": […]}})"
                    ),
                    _ => "what they come after (team_goal {\"id\": …, \"after\": […]})".to_string(),
                };
                Some(format!(
                    "{} cannot start now: open goal {id} again, or change {change}.",
                    which(&ids)
                ))
            }
            _ if before.ended() => Some(format!(
                "{} waits for it again: what of it has not started starts once goal {id} is done.",
                which(&ids)
            )),
            _ => None,
        }
    }

    /// What a change to a goal says of the order, from the board as it is
    /// after it: where the goal itself stands when it was set, approved or
    /// given what it comes after ([`Self::order_line`]), and what its close,
    /// cancel or opening again does to the goals after it
    /// ([`Self::after_line`]).
    pub fn order_words(&self, change: &GoalChange) -> Option<String> {
        let g = self.goal(change.goal.id).unwrap_or(&change.goal);
        let status = change.is(GoalChangeKind::Status);
        let own = (change.is(GoalChangeKind::Created)
            || change.is(GoalChangeKind::Ordered)
            || status && g.status == GoalStatus::Active)
            .then(|| self.order_line(g))
            .flatten();
        let next = status.then(|| self.after_line(g, change.before)).flatten();
        match (own, next) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        }
    }
}
