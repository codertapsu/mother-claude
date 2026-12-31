//! What a task nobody holds waits for: its goal's plan, the goals its goal comes after, the
//! tasks it depends on, an answer.

use super::*;

/// What a task's holder may say it needs to go on ([`Wait::need`]): context
/// it lacks, a decision that is not its own, or access (to a system, an
/// account, a secret), which only the user can give.
pub const NEEDS: [&str; 3] = ["context", "decision", ACCESS];

/// The need that goes to the user at once.
pub const ACCESS: &str = "access";

/// Why a task that nobody holds must not start yet, or why the session that
/// holds it cannot go on ([`WaitKind::Need`]). Mother Claude sets and
/// clears it ([`Board::settle`]) and writes it as the task's `blocked` text
/// too, which an older version honours as well — but for a need, whose
/// text is the question its holder wrote.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wait {
    pub kind: WaitKind,
    /// What it waits for: the goal whose plan is not approved yet, the
    /// goals its goal comes after that are not done, or the tasks it
    /// depends on that are not done (or whose work is not merged).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<u64>,
    /// Of those tasks (or goals), the ones that ended without being done
    /// (failed or cancelled): it starts only once they are done after all,
    /// or no longer named.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<u64>,
    /// What its holder needs to go on ([`NEEDS`]; [`WaitKind::Need`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    /// The need is the user's to answer: the lead passed it on, or it is
    /// for access.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ask_user: bool,
    /// The label of the team that does it ([`WaitKind::Team`]; `on`: the
    /// goal it is on that team's board).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// When it is looked at again, epoch ms ([`WaitKind::Later`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// What its holder set it aside for ([`WaitKind::Later`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// What the user has to do elsewhere for it meanwhile, in a line with its
    /// address ([`WaitKind::Later`]): theirs to see, and nothing to answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_user: Option<String>,
    /// Its role takes others meanwhile ([`WaitKind::Later`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub take_next: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What a task waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitKind {
    /// Its goal is still planning: it starts once the goal's plan is
    /// approved.
    Goal,
    /// Its goal comes after goals that are not done ([`Goal::after`]): it
    /// starts once they are. A kind of its own, never `goal`: an older
    /// version keeps a kind it does not know as it came, and its `blocked`
    /// text holds the task there.
    After,
    /// Tasks it depends on are not done: it starts once they are.
    Deps,
    /// The work of tasks it depends on is done and not merged yet
    /// ([`Merge`]): it starts once it is, as it builds on it.
    Merge,
    /// A worker proposed it: it starts once the lead or the user accepts it
    /// (unblocks it), and never when they decline it (cancel it).
    Proposal,
    /// Its holder cannot go on without an answer: what it needs
    /// ([`Wait::need`]) and its question (the task's `blocked` text), for
    /// the lead or the user ([`Wait::ask_user`]). It lasts while its question
    /// stands, and the answer (unblocking the task) ends it.
    Need,
    /// Its holder set it aside until a time ([`Wait::until`]), as it waits
    /// for something outside of the team ([`Wait::note`]). With a need, the
    /// waits a task that somebody holds may have. An older version keeps it
    /// waiting until somebody unblocks it.
    Later,
    /// It is another team's work ([`ForTeam`]): it waits for that team to
    /// take it, then to hand its work over. No role of this one starts it.
    Team,
    /// A kind a newer version wrote: kept as it came, and the wait with it
    /// (that version clears it).
    #[serde(untagged)]
    Other(String),
}

impl Default for WaitKind {
    fn default() -> Self {
        Self::Other(String::new())
    }
}

impl Wait {
    fn goal(id: u64) -> Self {
        Self {
            kind: WaitKind::Goal,
            on: vec![id],
            ..Default::default()
        }
    }

    fn after(on: Vec<u64>, ended: Vec<u64>) -> Self {
        Self {
            kind: WaitKind::After,
            on,
            ended,
            ..Default::default()
        }
    }

    fn deps(on: Vec<u64>, ended: Vec<u64>) -> Self {
        Self {
            kind: WaitKind::Deps,
            on,
            ended,
            ..Default::default()
        }
    }

    fn merge(on: Vec<u64>) -> Self {
        Self {
            kind: WaitKind::Merge,
            on,
            ..Default::default()
        }
    }

    pub(super) fn proposal() -> Self {
        Self {
            kind: WaitKind::Proposal,
            ..Default::default()
        }
    }

    pub(super) fn need(need: Option<&str>, ask_user: bool) -> Self {
        Self {
            kind: WaitKind::Need,
            need: need.map(str::to_string),
            ask_user,
            ..Default::default()
        }
    }

    fn team(team: &ForTeam) -> Self {
        Self {
            kind: WaitKind::Team,
            on: team.goal.into_iter().collect(),
            team: Some(team.label.clone()),
            ..Default::default()
        }
    }

    /// The same wait, whatever else a newer version added to it.
    fn same(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.on == other.on
            && self.ended == other.ended
            && self.need == other.need
            && self.ask_user == other.ask_user
            && self.team == other.team
            && self.until == other.until
            && self.note == other.note
            && self.for_user == other.for_user
    }

    /// The tasks it waits for that have not ended.
    fn open(&self) -> Vec<u64> {
        self.on
            .iter()
            .filter(|d| !self.ended.contains(d))
            .copied()
            .collect()
    }

    /// How the task's `blocked` text says it.
    pub fn text(&self) -> String {
        match (&self.kind, self.on.first()) {
            (WaitKind::Goal, Some(g)) => format!("Waits for the plan of goal {g} to be approved."),
            (WaitKind::Goal, None) => "Waits for its goal's plan to be approved.".into(),
            (WaitKind::After, _) if !self.ended.is_empty() => {
                let open = self.open();
                let also = match open.is_empty() {
                    true => String::new(),
                    false => format!(" It waits for {} too.", goals_named(&open)),
                };
                format!(
                    "Cannot start: its goal comes after {}, which {} cancelled (open {} again, \
                     or change what its goal comes after).{also}",
                    goals_named(&self.ended),
                    if self.ended.len() == 1 { "was" } else { "were" },
                    it_them(self.ended.len())
                )
            }
            (WaitKind::After, _) => format!(
                "Waits for {} to be done: its goal comes after {}.",
                goals_named(&self.on),
                it_them(self.on.len())
            ),
            (WaitKind::Deps, _) if !self.ended.is_empty() => {
                let open = self.open();
                let also = match open.is_empty() {
                    true => String::new(),
                    false => format!(" It waits for {} too.", tasks_named(&open)),
                };
                format!(
                    "Cannot start: {} ended without being done (reopen {}, or change \
                     dependsOn).{also}",
                    tasks_named(&self.ended),
                    it_them(self.ended.len())
                )
            }
            (WaitKind::Deps, _) => format!("Waits for {} to be done.", tasks_named(&self.on)),
            (WaitKind::Merge, _) => format!(
                "Waits for the work of {} to be merged.",
                tasks_named(&self.on)
            ),
            (WaitKind::Proposal, _) => {
                "Proposed: waits for the lead or the user to accept it.".into()
            }
            (WaitKind::Need, _) => format!(
                "Needs {}{} to go on.",
                need_words(self.need.as_deref()),
                if self.ask_user { " from the user" } else { "" }
            ),
            (WaitKind::Team, on) => {
                let team = self.team.as_deref().unwrap_or("other");
                match on {
                    Some(g) => format!("With the {team} team: its goal {g}."),
                    None => format!("Goes to the {team} team next."),
                }
            }
            (WaitKind::Later, _) => {
                let until = self.until.map_or_else(String::new, clock);
                match self.note.as_deref() {
                    None | Some("") => format!("Set aside until {until}."),
                    Some(note) => format!("Set aside until {until}: {note}"),
                }
            }
            (WaitKind::Other(_), _) => "Waits.".into(),
        }
    }
}

/// What a task's holder needs, in words ("a decision").
pub fn need_words(need: Option<&str>) -> &'static str {
    match need {
        Some("context") => "context",
        Some("decision") => "a decision",
        Some(ACCESS) => "access",
        _ => "an answer",
    }
}

/// Why task `id` cannot be unblocked by hand while it waits (`w`), and what
/// lets it start.
pub(super) fn still_waits(id: u64, w: &Wait) -> String {
    match &w.kind {
        WaitKind::Goal => format!(
            "Task {id} waits for the plan of goal {} to be approved, and starts once it is; or \
             give it another goal (goalId).",
            w.on.first().copied().unwrap_or_default()
        ),
        WaitKind::After if !w.ended.is_empty() => format!(
            "Task {id} cannot start: its goal comes after {}, which {} cancelled. Open {} again, \
             or change what its goal comes after (team_goal after).",
            goals_named(&w.ended),
            if w.ended.len() == 1 { "was" } else { "were" },
            it_them(w.ended.len())
        ),
        WaitKind::After => format!(
            "Task {id} waits for {} to be done, as its goal comes after {}, and starts once {}; \
             or change what its goal comes after (team_goal after).",
            goals_named(&w.on),
            it_them(w.on.len()),
            if w.on.len() == 1 { "it is" } else { "they are" }
        ),
        WaitKind::Merge => format!(
            "Task {id} waits for the work of {} to be merged, and starts once it is: the lead \
             merges it, or says it was merged as another commit or needs no merge (task_update \
             with merged true on that task); or change what it depends on (dependsOn).",
            tasks_named(&w.on)
        ),
        WaitKind::Team => format!(
            "Task {id} is with the {} team, and ends once that team hands its work over; cancel \
             it to take it back.",
            w.team.as_deref().unwrap_or("other")
        ),
        _ if !w.ended.is_empty() => format!(
            "Task {id} cannot start: {} ended without being done. Reopen {}, or change what it \
             depends on (dependsOn).",
            tasks_named(&w.ended),
            it_them(w.ended.len())
        ),
        _ => format!(
            "Task {id} waits for {} to be done, and starts once {}; or change what it depends \
             on (dependsOn).",
            tasks_named(&w.on),
            if w.on.len() == 1 { "it is" } else { "they are" }
        ),
    }
}

/// What a task's wait depends on: the goals still planning, the open goals
/// that come after goals not done, where every task of the board is, and
/// the done ones whose work is not merged yet.
pub(super) struct WaitFacts {
    planning: HashSet<u64>,
    /// For each open goal that waits: the goals it comes after that are not
    /// done ([`Board::waits_for`]), and the cancelled ones among them.
    after: HashMap<u64, (Vec<u64>, Vec<u64>)>,
    status: HashMap<u64, TaskStatus>,
    unmerged: HashSet<u64>,
}

impl WaitFacts {
    /// The wait task `t` should have. A need lasts while its question
    /// stands (the task's `blocked` text) and the task is open: the answer
    /// ends it, also one an older version gave. So does one set aside, until
    /// it is looked at again ([`Board::look_again`]).
    pub(super) fn wanted(&self, t: &Task) -> Option<Wait> {
        let said = |w: &&Wait| matches!(w.kind, WaitKind::Need | WaitKind::Later);
        if let Some(w) = t.wait.as_ref().filter(said) {
            if t.blocked.is_some() && !t.status.ended() {
                return Some(w.clone());
            }
        }
        let team = t.team.as_ref();
        self.wanted_for(t.status, t.is_proposal(), t.goal_id, &t.depends_on, team)
    }

    /// The wait a task in `status` (a `proposal` nobody accepted yet), for
    /// `goal`, depending on `deps` should have: one that nobody holds waits
    /// to be accepted, then for its goal's plan, then for the goals its goal
    /// comes after, then for what it depends on, then for that work to be
    /// merged — and one for a `team` for that team, all the time it works on
    /// it. A task done and merged lets it start — and so does one no
    /// longer on the board, which keeps every task an open one depends on.
    pub(super) fn wanted_for(
        &self,
        status: TaskStatus,
        proposal: bool,
        goal: Option<u64>,
        deps: &[u64],
        team: Option<&ForTeam>,
    ) -> Option<Wait> {
        if status != TaskStatus::Todo {
            return None;
        }
        if proposal {
            return Some(Wait::proposal());
        }
        if let Some(g) = goal.filter(|g| self.planning.contains(g)) {
            return Some(Wait::goal(g));
        }
        if let Some((on, ended)) = goal.and_then(|g| self.after.get(&g)) {
            return Some(Wait::after(on.clone(), ended.clone()));
        }
        let mut on = Vec::new();
        let mut ended = Vec::new();
        for d in deps {
            match self.status.get(d) {
                None | Some(TaskStatus::Done) => {}
                Some(s) => {
                    on.push(*d);
                    if s.ended() {
                        ended.push(*d);
                    }
                }
            }
        }
        if !on.is_empty() {
            return Some(Wait::deps(on, ended));
        }
        let merges: Vec<u64> = deps
            .iter()
            .filter(|d| self.unmerged.contains(d))
            .copied()
            .collect();
        if !merges.is_empty() {
            return Some(Wait::merge(merges));
        }
        team.map(Wait::team)
    }
}

/// Give a task the wait it should have, its `blocked` text with it — unless
/// that text says something somebody wrote, which stays. Whether anything
/// changed.
pub(super) fn set_wait(task: &mut Task, want: Option<Wait>, now: i64) -> bool {
    let have = task.wait.clone();
    if have
        .as_ref()
        .is_some_and(|h| matches!(h.kind, WaitKind::Other(_)))
    {
        return false;
    }
    let ours = |w: &Wait, blocked: &Option<String>| blocked.as_deref() == Some(w.text().as_str());
    match (have, want) {
        (None, None) => false,
        (Some(h), Some(w)) if h.same(&w) => {
            // Its text went (an older version cleared it): it waits all the
            // same.
            if task.blocked.is_some() {
                return false;
            }
            let text = w.text();
            task.log(now, SYSTEM, "waits", Some(text.clone()));
            task.blocked = Some(text);
            true
        }
        (have, Some(w)) => {
            let text = w.text();
            if task.blocked.is_none() || have.is_some_and(|h| ours(&h, &task.blocked)) {
                task.blocked = Some(text.clone());
            }
            task.wait = Some(w);
            task.log(now, SYSTEM, "waits", Some(text));
            true
        }
        (Some(h), None) => {
            if ours(&h, &task.blocked) {
                task.blocked = None;
            }
            task.wait = None;
            if task.status == TaskStatus::Todo {
                task.log(now, SYSTEM, "ready", None);
            } else {
                task.updated_at = now;
            }
            true
        }
    }
}

impl Board {
    /// The task of `role` whose gate runs (or waits to): its role takes no
    /// task meanwhile.
    pub fn gating(&self, role: &str) -> Option<u64> {
        self.tasks
            .iter()
            .find(|t| t.gate_pending() && t.role.as_deref() == Some(role))
            .map(|t| t.id)
    }

    /// What the tasks' waits depend on now.
    pub(super) fn wait_facts(&self) -> WaitFacts {
        WaitFacts {
            planning: self.planning_goals(),
            after: self
                .open_goals()
                .filter_map(|g| {
                    let on = self.waits_for(g);
                    (!on.is_empty()).then(|| (g.id, (on, self.cancelled_after(g))))
                })
                .collect(),
            status: self.tasks.iter().map(|t| (t.id, t.status)).collect(),
            unmerged: self
                .tasks
                .iter()
                .filter(|t| t.unmerged().is_some())
                .map(|t| t.id)
                .collect(),
        }
    }

    /// The goals still planning.
    pub(super) fn planning_goals(&self) -> HashSet<u64> {
        self.goals
            .iter()
            .filter(|g| g.status == GoalStatus::Planning)
            .map(|g| g.id)
            .collect()
    }

    /// Bring every task's wait in line with the board, after a change that
    /// may have set or cleared others' (a goal's plan approved or put back
    /// to planning, a task done, failed, cancelled or opened again): the
    /// tasks that changed, as Mother Claude's changes — `blocked` when one
    /// waits now (and `stuck` when a task it depends on ended without being
    /// done since: a goal its goal comes after that was cancelled is told
    /// to the lead once, by the goal's change), `unblocked` when one nobody
    /// holds may start.
    pub fn settle(&mut self, now: i64) -> Vec<Change> {
        let mut out = self.settle_gates(now);
        out.extend(self.settle_reviews(now));
        out.extend(self.settle_merges(now));
        out.extend(self.settle_final_reviews(now));
        self.settle_whole(now);
        let facts = self.wait_facts();
        for task in &mut self.tasks {
            let had: Vec<u64> = task
                .wait
                .as_ref()
                .filter(|w| w.kind == WaitKind::Deps)
                .map(|w| w.ended.clone())
                .unwrap_or_default();
            let want = facts.wanted(task);
            if !set_wait(task, want, now) {
                continue;
            }
            let mut kinds = if task.wait.is_some() {
                vec![ChangeKind::Blocked]
            } else if task.status == TaskStatus::Todo {
                vec![ChangeKind::Unblocked]
            } else {
                Vec::new()
            };
            if task.wait.as_ref().is_some_and(|w| {
                w.kind == WaitKind::Deps && w.ended.iter().any(|d| !had.contains(d))
            }) {
                kinds.push(ChangeKind::Stuck);
            }
            out.push(Change {
                task: task.clone(),
                kinds,
                actor: Actor::System,
                before: task.status,
                held_by: None,
            });
        }
        out
    }

    /// What task `id` may depend on, from what was asked: each task once, at
    /// most [`MAX_DEPENDS`], every one on this board and not itself, and
    /// none that already depends on it, through others or not (a cycle
    /// would never start).
    pub(super) fn check_depends(&self, id: u64, asked: &[u64]) -> Result<Vec<u64>, BoardError> {
        let mut deps: Vec<u64> = Vec::new();
        for d in asked {
            if !deps.contains(d) {
                deps.push(*d);
            }
        }
        if deps.len() > MAX_DEPENDS {
            return Err(BoardError::Invalid(format!(
                "A task depends on at most {MAX_DEPENDS} others."
            )));
        }
        for d in &deps {
            if *d == id {
                return Err(BoardError::Invalid(format!(
                    "Task {id} cannot depend on itself."
                )));
            }
            if self.get(*d).is_none() {
                return Err(BoardError::Invalid(format!(
                    "No task {d} on this board: a task depends on tasks already written."
                )));
            }
        }
        if let Some(cycle) = self.cycle_through(id, &deps) {
            let path: Vec<String> = cycle.iter().map(|t| format!("task {t}")).collect();
            return Err(BoardError::Invalid(format!(
                "That would be a cycle, which never starts: {} (each waits for the next).",
                path.join(" → ")
            )));
        }
        Ok(deps)
    }

    /// How one of `deps` already depends on task `id`, if one does: the
    /// tasks from `id` back to itself.
    pub(super) fn cycle_through(&self, id: u64, deps: &[u64]) -> Option<Vec<u64>> {
        let by_id: HashMap<u64, &Task> = self.tasks.iter().map(|t| (t.id, t)).collect();
        let mut seen = HashSet::new();
        let mut stack: Vec<Vec<u64>> = deps.iter().rev().map(|d| vec![id, *d]).collect();
        while let Some(path) = stack.pop() {
            let at = *path.last()?;
            if at == id {
                return Some(path);
            }
            if !seen.insert(at) {
                continue;
            }
            for next in by_id
                .get(&at)
                .map(|t| t.depends_on.as_slice())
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
}
