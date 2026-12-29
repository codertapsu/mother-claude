//! A task for a whole team (docs/TEAMS.md "Teams that work for a team"):
//! on the leading team's board a task nobody of that team takes, on the
//! other team's board a goal of its own. Each side names the other
//! ([`ForTeam`], [`GoalFrom`]), and `orchestration::links` moves them, one
//! board at a time: every step here can be taken again.

use std::collections::BTreeSet;

use super::*;

/// The team a task is for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForTeam {
    /// Its id, and its label when the task was written.
    pub id: String,
    pub label: String,
    /// The goal it became on that team's board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    /// When that goal ended as this task last took what came of it: what
    /// it ended with is taken once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl ForTeam {
    /// "the shop-pay team".
    pub fn named(&self) -> String {
        format!("the {} team", self.label)
    }
}

/// The task of a leading team a goal came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalFrom {
    /// That team's id, and its label then.
    pub team: String,
    pub label: String,
    /// The task on its board.
    pub task: u64,
    /// The SHA-256 of the packet the goal says: the task's changes since
    /// reach the goal when it is another ([`packet_sha`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub packet: String,
    /// The application's code the goal starts from: the commit of the
    /// leading team's branch that Mother Claude put into this repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The files the application's teams share, as this one knows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
    /// What that team asked for as it sent the work back, while it stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<Asked>,
    /// That team cancelled its task, and the goal with it: should the task
    /// be opened again, so is the goal.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dropped: bool,
    /// When the goal ended as what it ended with was handed over: that
    /// team's from then on ([`Goal::with_leader`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handed: Option<i64>,
    /// One of the two teams was removed: nobody waits for the goal there,
    /// and it is as any goal here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Up to where a goal's team knows the files the application's teams share
/// (docs/TEAMS.md "Shared files"), and what it was told of last.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shared {
    /// The commit of the leading team's branch.
    pub commit: String,
    /// What changed when it was told last: at which commit, which files (the
    /// first [`SHARED_NAMES_MAX`]) of how many, and when it heard.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub changed: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_at: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The names of changed shared files a goal keeps.
const SHARED_NAMES_MAX: usize = 20;

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl GoalFrom {
    /// The commit of the leading team's branch up to which this goal's team
    /// knows the shared files: what it was told last, else the code it
    /// started from.
    pub fn shared_at(&self) -> Option<&str> {
        let told = self.shared.as_ref().map(|s| s.commit.as_str());
        told.or(self.code.as_deref())
    }
}

/// What the leading team asked for of work handed over to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Asked {
    pub at: i64,
    pub text: String,
}

/// What a team hands over ([`Board::handed_over`]).
#[derive(Debug, Clone, Default)]
pub struct HandOver {
    /// When its goal ended.
    pub ended_at: i64,
    pub report: TaskReport,
    /// Its work here: where it starts and ends, `None` when none came (it
    /// is in a repository of its own).
    pub work: Option<(String, String)>,
    /// The leading team's lead reviewed it there already.
    pub reviewed: bool,
    /// It was given up.
    pub failed: bool,
}

/// What of a goal's title and brief a packet is known by.
pub fn packet_sha(title: &str, brief: &str) -> String {
    crate::claude::secrets::sha256_hex(format!("{title}\n\n{brief}").as_bytes())
}

/// A team's task takes what a goal of that team can say, and nothing only a
/// role's session is given.
pub(super) fn check_team_draft(draft: &TaskDraft, proposed: bool) -> Result<(), BoardError> {
    let Some(name) = draft.team.as_deref().map(str::trim) else {
        return Ok(());
    };
    if draft.for_team.is_none() {
        return Err(BoardError::Invalid(format!(
            "No team {name:?} works for this one."
        )));
    }
    if proposed {
        return Err(BoardError::Denied(
            "Only the lead (or the user) gives another team work: say so to the lead instead \
             (team_send, to: \"lead\")."
                .into(),
        ));
    }
    let given = |x: &Option<String>| x.as_deref().is_some_and(|s| !s.trim().is_empty());
    if given(&draft.role) || given(&draft.kind) {
        return Err(BoardError::Invalid(
            "A task is for one role, any role of a kind, or a team: name one of them.".into(),
        ));
    }
    if draft.model.is_some() || !draft.deliverables.is_empty() {
        return Err(BoardError::Invalid(
            "A team chooses its own models, and says itself which files its tasks deliver: put \
             what its work must bring into the acceptance criteria."
                .into(),
        ));
    }
    Ok(())
}

impl Goal {
    /// What the team it is for asked for last, while it stands.
    pub fn asked_changes(&self) -> Option<&Asked> {
        self.from.as_ref().and_then(|f| f.asked.as_ref())
    }

    /// The task of the leading team that decides, once the goal has ended,
    /// whether it goes on: its work was handed over, or it was cancelled
    /// with that task. Opened again here, what it then ended with would
    /// reach nobody.
    pub fn with_leader(&self) -> Option<&GoalFrom> {
        let handed = |f: &&GoalFrom| f.dropped || f.handed.is_some() && f.handed == self.ended_at;
        let from = self.from.as_ref().filter(|f| !f.gone);
        from.filter(|_| self.status.ended()).filter(handed)
    }
}

/// Why `goal`, which is with its leading team ([`Goal::with_leader`]), does
/// not open again here, as `actor` reads it.
pub(super) fn with_leader_words(goal: &Goal, f: &GoalFrom, actor: &Actor) -> String {
    let (id, task, label) = (goal.id, f.task, &f.label);
    let (was, then) = match (f.dropped, goal.status) {
        (true, _) => (
            format!("was cancelled with task {task} of the {label} team"),
            "is opened again",
        ),
        (false, GoalStatus::Cancelled) => (
            format!("was given up, and task {task} of the {label} team failed with it"),
            "is opened again",
        ),
        (false, _) => (
            format!("was handed over to the {label} team, whose task {task} it is"),
            "is sent back",
        ),
    };
    let how = match actor {
        Actor::User(_) => " on that team's board.".to_string(),
        _ => format!(". Write to its lead about it: team_send, to: \"{label}/lead\"."),
    };
    format!("Goal {id} {was}: it goes on once that task {then}{how}")
}

impl Board {
    /// The tasks for team `team` that have not ended, by number.
    pub fn team_tasks(&self, team: &str) -> Vec<Task> {
        let theirs = |t: &&Task| t.team.as_ref().is_some_and(|x| x.id == team);
        let open = |t: &&Task| !t.status.ended();
        let tasks = self.tasks.iter().filter(theirs).filter(open);
        tasks.cloned().collect()
    }

    /// The goal that came from task `task` of team `team`: at most one.
    pub fn goal_from(&self, team: &str, task: u64) -> Option<&Goal> {
        self.goals.iter().find(|g| {
            let from = g.from.as_ref().filter(|f| !f.gone);
            from.is_some_and(|f| f.team == team && f.task == task)
        })
    }

    /// The goals that came from team `team` and have not ended.
    pub fn goals_from(&self, team: &str) -> Vec<Goal> {
        let theirs = |g: &&Goal| {
            let from = g.from.as_ref().filter(|f| !f.gone);
            from.is_some_and(|f| f.team == team)
        };
        let open = |g: &&Goal| !g.status.ended();
        let goals = self.goals.iter().filter(theirs).filter(open);
        goals.cloned().collect()
    }

    /// The tasks of goal `goal` that have not ended.
    pub fn open_tasks_of(&self, goal: u64) -> usize {
        let open = |t: &&Task| t.goal_id == Some(goal) && !t.status.ended();
        self.tasks.iter().filter(open).count()
    }

    /// The teams the tasks to do are for.
    pub fn teams_waited_for(&self) -> BTreeSet<String> {
        let to_do = self.tasks.iter().filter(|t| t.status == TaskStatus::Todo);
        to_do
            .filter_map(|t| t.team.as_ref().map(|x| x.id.clone()))
            .collect()
    }

    /// Work a team handed over is in review here: it takes a merge once it
    /// is accepted.
    pub fn reviews_handed_over(&self) -> bool {
        let theirs = |t: &&Task| t.team.is_some() && t.status == TaskStatus::Review;
        let mut tasks = self.tasks.iter().filter(theirs);
        tasks.any(|t| t.to_merge().is_some())
    }

    /// Team `team` is gone, or no longer works for this one: the tasks that
    /// wait for it fail, and the lead decides what becomes of them.
    pub fn team_gone(&mut self, team: &str, now: i64) -> Vec<Change> {
        let mut out = Vec::new();
        let waits = |t: &&mut Task| {
            t.status == TaskStatus::Todo && t.team.as_ref().is_some_and(|x| x.id == team)
        };
        for task in self.tasks.iter_mut().filter(waits) {
            let label = task.team.as_ref().map(|t| t.label.clone());
            let label = label.unwrap_or_default();
            let before = task.status;
            task.result = Some(TaskReport {
                summary: format!("The {label} team is gone: it works for this one no more."),
                ..Default::default()
            });
            task.log(now, SYSTEM, "status", Some("todo → failed".into()));
            task.status = TaskStatus::Failed;
            task.ended_at = Some(now);
            task.blocked = None;
            set_wait(task, None, now);
            out.push(Change {
                task: task.clone(),
                kinds: vec![ChangeKind::Failed],
                actor: Actor::Led(label),
                before,
                held_by: None,
            });
        }
        out
    }

    /// Task `id` is goal `goal` on its team's board now: what it waits for
    /// says so. `None`: it knew, or is no task for a team that is open.
    pub fn taken_by_team(&mut self, id: u64, goal: u64, now: i64) -> Option<Change> {
        let task = self.get_mut(id).ok()?;
        if task.status.ended() {
            return None;
        }
        let team = task.team.as_mut().filter(|t| t.goal != Some(goal))?;
        team.goal = Some(goal);
        let detail = format!("{} (its goal {goal})", team.named());
        let before = task.status;
        task.started_at = task.started_at.or(Some(now));
        task.log(now, SYSTEM, "handed to", Some(detail));
        let want = self.get(id).and_then(|t| self.wait_facts().wanted(t));
        let task = self.get_mut(id).ok()?;
        set_wait(task, want, now);
        Some(Change {
            task: task.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before,
            held_by: None,
        })
    }

    /// The team task `id` is for ended its goal: its work comes into this
    /// team's review — its gate and its stages, as a worker's finished task
    /// does — or the task failed with it. Work that is not here is done
    /// when the lead reviewed it where it is, and else waits for the lead.
    /// Once for each time that goal ends.
    pub fn handed_over(
        &mut self,
        id: u64,
        hand: HandOver,
        rule: &ReviewRule,
        now: i64,
    ) -> Result<Change, BoardError> {
        let task = self.get_mut(id)?;
        let team = task
            .team
            .as_mut()
            .filter(|_| task.status == TaskStatus::Todo);
        let Some(team) = team.filter(|t| t.taken_at != Some(hand.ended_at)) else {
            return Err(BoardError::Conflict(format!(
                "Task {id} waits for no other team's work now."
            )));
        };
        team.taken_at = Some(hand.ended_at);
        let by = Actor::Led(team.label.clone());
        task.merge = None;
        task.work = hand.work.map(|(base, head)| Work {
            base: Some(base),
            head: Some(head),
            ..Default::default()
        });
        let outcome = match (hand.failed, hand.report.concerns.is_empty()) {
            (true, _) => Outcome::Failed,
            (false, true) => Outcome::Done,
            (false, false) => Outcome::DoneWithConcerns,
        };
        let elsewhere = ReviewRule::plain(!hand.reviewed);
        let rule = match hand.reviewed || self.get(id).is_some_and(|t| t.work.is_none()) {
            true => &elsewhere,
            false => rule,
        };
        self.finish_as(id, hand.report, outcome, false, rule, &by, now)
    }

    /// What goal `id` ended with at `ended_at` is handed over now
    /// ([`GoalFrom::handed`]). `None`: it was opened again since.
    pub fn hand(&mut self, id: u64, ended_at: i64) -> Option<()> {
        let goal = self.goal_mut(id).ok()?;
        let ended = goal.ended_at.unwrap_or(goal.updated_at);
        if !goal.status.ended() || ended != ended_at {
            return None;
        }
        goal.ended_at = Some(ended);
        goal.from.as_mut()?.handed = Some(ended);
        Some(())
    }

    /// The link to team `team` is gone, as one of the two was removed: its
    /// goals here are as any others from now on — the open ones cancelled
    /// when nobody is left to do them (`why`).
    pub fn link_gone(&mut self, team: &str, why: Option<&str>, now: i64) {
        let open = match why {
            Some(_) => self.goals_from(team),
            None => Vec::new(),
        };
        for goal in open {
            let patch = GoalPatch {
                status: Some(GoalStatus::Cancelled),
                report: why.map(str::to_string),
                ..Default::default()
            };
            let rule = GoalRule::default();
            if let Err(e) = self.update_goal(goal.id, patch, &Actor::System, &rule, now) {
                tracing::warn!(goal = goal.id, "it could not be cancelled: {e}");
            }
        }
        let from = self.goals.iter_mut().filter_map(|g| g.from.as_mut());
        from.filter(|f| f.team == team).for_each(|f| f.gone = true);
    }

    /// The leading team sends goal `id`'s work back, or opens its task
    /// again: the goal is open once more, with what is asked (`text`).
    pub fn handed_back(
        &mut self,
        id: u64,
        text: &str,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        if !goal.status.ended() || goal.from.is_none() {
            return Err(BoardError::Conflict(format!(
                "Goal {id} is {}: its team has not handed it over.",
                goal.status.as_str()
            )));
        }
        // It goes on where it stopped: in planning until its plan was
        // approved once.
        let to = match goal.base.is_some() || goal.status == GoalStatus::Done {
            true => GoalStatus::Active,
            false => GoalStatus::Planning,
        };
        let patch = GoalPatch {
            status: Some(to),
            ..Default::default()
        };
        let mut change = self.update_goal(id, patch, actor, &GoalRule::default(), now)?;
        let goal = self.goal_mut(id)?;
        if let Some(f) = goal.from.as_mut() {
            f.dropped = false;
            f.handed = None;
            f.asked = Some(Asked {
                at: now,
                text: clean(text, usize::MAX),
            });
        }
        change.goal = goal.clone();
        change.kinds.push(GoalChangeKind::HandedBack);
        Ok(change)
    }

    /// The leading team cancelled its task: goal `id` goes with it
    /// ([`GoalFrom::dropped`]).
    pub fn drop_goal(
        &mut self,
        id: u64,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        let patch = GoalPatch {
            status: Some(GoalStatus::Cancelled),
            ..Default::default()
        };
        let mut change = self.update_goal(id, patch, actor, &GoalRule::default(), now)?;
        let goal = self.goal_mut(id)?;
        if let Some(f) = goal.from.as_mut() {
            f.dropped = true;
        }
        change.goal = goal.clone();
        Ok(change)
    }

    /// The leading lead passes what goal `id` waits for — its plan's
    /// approval, its questions — on to the user ([`Goal::for_user`]).
    pub fn pass_on(&mut self, id: u64, actor: &Actor, now: i64) -> Result<GoalChange, BoardError> {
        let goal = self.goal_mut(id)?;
        if goal.asked_at.is_none() && goal.asking_since().is_none() {
            return Err(BoardError::Conflict(format!(
                "Goal {id} waits for no answer now: there is nothing to pass on."
            )));
        }
        if goal.for_user {
            return Err(BoardError::Conflict(format!(
                "Goal {id} waits for the user already."
            )));
        }
        goal.for_user = true;
        goal.log(now, &actor.label(), "passed on", Some("to the user".into()));
        Ok(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::PassedOn],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// Goal `id`'s team has the shared files as they are at `commit`:
    /// nothing to tell it. `None`: it knew.
    pub fn shared_known(&mut self, id: u64, commit: &str) -> Option<()> {
        let from = self.goal_mut(id).ok()?.from.as_mut()?;
        if from.shared_at() == Some(commit) {
            return None;
        }
        from.shared.get_or_insert_with(Shared::default).commit = commit.to_string();
        Some(())
    }

    /// `files`, which the application's teams share, changed at `changed`:
    /// goal `id`'s team hears of it with the application's code as it is now
    /// (`commit`). `None`: it did, or the goal is over.
    pub fn shared_changed(
        &mut self,
        id: u64,
        commit: &str,
        changed: &str,
        files: &[String],
        actor: &Actor,
        now: i64,
    ) -> Option<GoalChange> {
        let goal = self.goal_mut(id).ok()?;
        if goal.status.ended() {
            return None;
        }
        let from = goal.from.as_mut()?;
        if from.shared.as_ref().is_some_and(|s| s.changed == changed) {
            return None;
        }
        from.shared = Some(Shared {
            commit: commit.to_string(),
            changed: changed.to_string(),
            files: files.iter().take(SHARED_NAMES_MAX).cloned().collect(),
            count: files.len(),
            told_at: Some(now),
            extra: from.shared.take().map(|s| s.extra).unwrap_or_default(),
        });
        let more = match files.len().saturating_sub(3) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        let named = files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let detail = format!("{named}{more} ({})", short_commit(changed));
        goal.log(now, &actor.label(), "shared files changed", Some(detail));
        Some(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::SharedChanged],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// Why task `id` is not with its team yet, told once in its history.
    pub fn note_trouble(&mut self, id: u64, why: &str, now: i64) -> Option<()> {
        let task = self.get_mut(id).ok()?;
        let why = clean(why, NOTE_MAX);
        let last = task.history.iter().rfind(|h| h.action == "not handed over");
        if last.is_some_and(|h| h.detail.as_deref() == Some(why.as_str())) {
            return None;
        }
        task.log(now, SYSTEM, "not handed over", Some(why));
        Some(())
    }

    /// The task goal `id` came from says something else now: its title and
    /// brief, as the leading team gives them.
    pub fn from_changed(
        &mut self,
        id: u64,
        title: &str,
        brief: &str,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        let patch = GoalPatch {
            title: Some(title.to_string()),
            brief: Some(brief.to_string()),
            ..Default::default()
        };
        let mut change = self.update_goal(id, patch, actor, &GoalRule::default(), now)?;
        let goal = self.goal_mut(id)?;
        if let Some(f) = goal.from.as_mut() {
            f.packet = packet_sha(title, brief);
        }
        change.goal = goal.clone();
        Ok(change)
    }
}
