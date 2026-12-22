//! A task for a whole team (docs/TEAMS.md "Teams that work for a team"):
//! on the leading team's board a task nobody of that team takes, on the
//! other team's board a goal of its own. Each side names the other
//! ([`ForTeam`], [`GoalFrom`]), and `orchestration::links` moves them, one
//! board at a time: every step here can be taken again.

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
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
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
            let from = g.from.as_ref();
            from.is_some_and(|f| f.team == team && f.task == task)
        })
    }

    /// The goals that came from team `team` and have not ended.
    pub fn goals_from(&self, team: &str) -> Vec<Goal> {
        let theirs = |g: &&Goal| g.from.as_ref().is_some_and(|f| f.team == team);
        let open = |g: &&Goal| !g.status.ended();
        let goals = self.goals.iter().filter(theirs).filter(open);
        goals.cloned().collect()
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
