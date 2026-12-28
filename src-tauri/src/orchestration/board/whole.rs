//! The checks on a goal's whole change (docs/TEAMS.md "Checks"): once a
//! goal's work has ended, a round of its final review runs the team's
//! checks marked `whole` on the team's branch first, in a work folder of
//! Mother Claude's own; the round's review task opens once the run has
//! ended — a pass is the goal's verified evidence, a failure asks for
//! changes, which the lead's fix tasks make.

use super::*;

/// What a reviewer, the lead or the user is told while the checks on goal
/// `g`'s whole change wait for their turn or run (`user`: what they may do
/// meanwhile).
pub(super) fn checks_run(g: u64, r: &GoalReview, user: bool) -> String {
    let run = r.gate.as_ref();
    let what = match run.map(|x| x.state) {
        Some(GateState::Running) => "runs",
        _ => "waits for its turn",
    };
    format!(
        "Mother Claude's run of {} on goal {g}'s whole change {what}: its final review opens at \
         stage {} once they pass.{}{}",
        run.map(GateRun::named).unwrap_or_default(),
        r.at.stage,
        run.map(GateRun::waits_words).unwrap_or_default(),
        match user {
            true => " You can cancel the run: the review then goes on without it.",
            false => "",
        }
    )
}

/// How the checks on the whole change went, as a final review's task says
/// it: " Mother Claude ran the checks (`a`, then `b`) on it at 1a2b3c4d:
/// they passed."
pub(super) fn checks_words(run: &GateRun) -> String {
    let at = run.on_words();
    match run.state {
        GateState::Passed => format!(" Mother Claude ran {} on it{at}: they passed.", run.named()),
        _ if run.went_without() => format!(
            " Mother Claude's run of the checks on it{at}: {}.",
            run.told_without()
        ),
        _ => format!(
            " Mother Claude's run of {} on it {}: it goes on without them.",
            run.named(),
            run.line()
        ),
    }
}

impl Board {
    /// The goals whose final review has a run of the checks on its whole
    /// change pending (an active goal, its review open): each with it.
    pub(super) fn whole_pending(&self) -> impl Iterator<Item = (&Goal, &GateRun)> {
        self.goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .filter_map(|g| {
                let r = g.review.as_ref().filter(|r| r.state == FinalState::Open)?;
                let run = r.gate.as_ref().filter(|x| x.state.pending())?;
                Some((g, run))
            })
    }

    /// The runs on goals' whole changes that wait for their turn, the
    /// longest waiting first: each goal's id, its run and when it was
    /// queued.
    pub fn whole_queued(&self) -> Vec<(u64, u32, i64)> {
        let mut out: Vec<(u64, u32, i64)> = self
            .whole_pending()
            .filter(|(_, run)| run.state == GateState::Queued)
            .map(|(g, run)| (g.id, run.run, run.queued_at))
            .collect();
        out.sort_by_key(|(id, _, at)| (*at, *id));
        out
    }

    /// The runs on goals' whole changes the board says run: each goal's id
    /// and its run (after a restart, runs nobody runs any more).
    pub fn whole_running(&self) -> Vec<(u64, u32)> {
        self.whole_pending()
            .filter(|(_, run)| run.state == GateState::Running)
            .map(|(g, run)| (g.id, run.run))
            .collect()
    }

    /// Goal `g`'s run of the checks on its whole change, when it is
    /// pending.
    pub fn whole_run(&self, g: u64) -> Option<&GateRun> {
        self.whole_pending()
            .find(|(x, _)| x.id == g)
            .map(|(_, run)| run)
    }

    /// The change a run's step makes to goal `g` (its review's run as
    /// `f` leaves it), logged; `None` when `f` finds nothing to change.
    fn whole_step(
        &mut self,
        g: u64,
        now: i64,
        f: impl FnOnce(&mut GateRun) -> Option<String>,
    ) -> Option<GoalChange> {
        let goal = self.goal_mut(g).ok()?;
        let run = goal.review.as_mut()?.gate.as_mut()?;
        let line = f(run)?;
        goal.log(now, SYSTEM, "checks", Some(line));
        goal.updated_at = now;
        Some(GoalChange {
            goal: goal.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// Run `run` on goal `g`'s whole change starts, at `commit` (the team's
    /// branch as its work folder was set to it). `None`: that run waits
    /// for nothing any more.
    pub fn whole_started(
        &mut self,
        g: u64,
        run: u32,
        commit: Option<String>,
        now: i64,
    ) -> Option<GoalChange> {
        let queued = self
            .whole_run(g)
            .is_some_and(|x| x.run == run && x.state == GateState::Queued);
        if !queued {
            return None;
        }
        self.whole_step(g, now, |x| {
            x.state = GateState::Running;
            x.started_at = Some(now);
            x.commit = commit.filter(|c| is_oid(c));
            Some(format!("run {run} started on the whole change"))
        })
    }

    /// Run `run` on goal `g`'s whole change is of the application put
    /// together from `versions` ([`GateRun::together`]), before any of it
    /// started. `None`: it knew, or started already.
    pub fn whole_together(
        &mut self,
        g: u64,
        run: u32,
        versions: &[Version],
        now: i64,
    ) -> Option<GoalChange> {
        self.whole_run(g)
            .filter(|x| x.run == run && x.commit.is_none() && x.together != versions)?;
        self.whole_step(g, now, |x| {
            x.together = versions.to_vec();
            Some(format!("run {run}:{}", x.on_words()))
        })
    }

    /// Run `run` on goal `g`'s whole change was cut before it ended (Mother
    /// Claude stopped, or its team was stopped): it waits for its turn
    /// again.
    pub fn whole_cut(&mut self, g: u64, run: u32, why: &str, now: i64) -> Option<GoalChange> {
        let running = self
            .whole_run(g)
            .is_some_and(|x| x.run == run && x.state == GateState::Running);
        if !running {
            return None;
        }
        self.whole_step(g, now, |x| {
            x.state = GateState::Queued;
            x.started_at = None;
            x.commit = None;
            x.together.clear();
            Some(format!("run {run} was cut ({why}): it runs again"))
        })
    }

    /// How run `run` on goal `g`'s whole change ended ([`GateEnd`]).
    /// Passed: the run is the goal's verified evidence, and the round's
    /// review task opens (a role's or a kind's stage). Failed or out of
    /// time: its final review asks for changes, at the stage the round is
    /// at — the lead writes the fix tasks, and the round after them runs
    /// the checks again. Cancelled, or it could not run: the round goes on
    /// without it. `None` when that run is not the goal's pending one.
    pub fn whole_ended(
        &mut self,
        g: u64,
        run: u32,
        end: GateEnd,
        rule: &ReviewRule,
        now: i64,
    ) -> Option<GoalChange> {
        let goal = self.whole_pending().find(|(x, _)| x.id == g)?.0.clone();
        let mut review = goal.review.clone()?;
        let x = review.gate.as_mut().filter(|x| x.run == run)?;
        x.record(end, now);
        let ran = x.clone();
        let mut kinds = Vec::new();
        let mut tasks = Vec::new();
        if ran.state.failed() {
            review.state = FinalState::Changes;
            review.at.child = None;
            review.at.needs_ruling = false;
            kinds.push(GoalChangeKind::ChecksFailed);
        } else {
            kinds.push(match ran.state {
                GateState::Passed => GoalChangeKind::ChecksPassed,
                _ => GoalChangeKind::ChecksSkipped,
            });
            if matches!(review.at.reviewer, Reviewer::Role | Reviewer::Kind) {
                let stages = self.final_stages(&goal, rule);
                let stage = stages.iter().find(|s| s.id == review.at.stage);
                let child = self.final_child(&goal, &review.at, stage, Some(&ran), now);
                review.at.child = Some(child.id);
                tasks.push(Change {
                    task: child,
                    kinds: vec![ChangeKind::Created],
                    actor: Actor::System,
                    before: TaskStatus::Todo,
                    held_by: None,
                });
            }
        }
        let line = match ran.state {
            s if s.failed() => format!(
                "run {run} on the whole change {}: changes asked for at stage {}, the lead writes \
                 the fix tasks",
                ran.line(),
                review.at.stage
            ),
            _ => format!("run {run} on the whole change {}", ran.line()),
        };
        let goal = self.goal_mut(g).ok()?;
        goal.log(now, SYSTEM, "checks", Some(line));
        goal.review = Some(review);
        goal.updated_at = now;
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: Actor::System,
            before: GoalStatus::Active,
            tasks,
            questions: Vec::new(),
        };
        self.prune();
        Some(change)
    }

    /// A run on the whole change that waits for a goal no longer in its
    /// final review's round (the goal closed or cancelled, its review gone
    /// on) is cancelled: nothing waits for it.
    pub(super) fn settle_whole(&mut self, now: i64) {
        for goal in &mut self.goals {
            let open = goal.status == GoalStatus::Active;
            let Some(r) = goal.review.as_mut() else {
                continue;
            };
            if open && r.state == FinalState::Open {
                continue;
            }
            let Some(x) = r.gate.as_mut().filter(|x| x.state.pending()) else {
                continue;
            };
            x.state = GateState::Cancelled;
            x.ended_at = Some(now);
            x.note = Some(match open {
                true => "as its review went on".to_string(),
                false => format!("as its goal is {} now", goal.status.as_str()),
            });
            let line = format!("run {} {}", x.run, x.line());
            goal.log(now, SYSTEM, "checks", Some(line));
        }
    }
}
