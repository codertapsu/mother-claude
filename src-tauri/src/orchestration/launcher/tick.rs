//! The launcher's loop: each running team's roles started, handed their next
//! task, woken and stopped when idle.

use std::future::Future;

use futures_util::future::BoxFuture;

use super::quiet::own_moves;
use super::*;
use crate::orchestration::capacity::Place;

/// How often the loop runs without being nudged.
pub const TICK: Duration = Duration::from_secs(3);

/// A role that waits this long for capacity is worth a push.
pub const WAIT_PUSH_AFTER_MS: i64 = 10 * 60_000;

/// A role that could not take its next task's code yet (its session works
/// there) is asked again after this.
const CODE_RETRY_MS: i64 = 5_000;

/// A lead whose session ran this long before it ended by itself starts again
/// for what waits for it; one that ended sooner would most likely end so
/// again.
const RAN_MS: i64 = 2 * 60_000;

/// `role`'s running session handed `task`: where its work starts and what
/// brings its worktree there are read before the packet that says so
/// reaches it.
pub(super) async fn dispatch(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    task: &Task,
) {
    match super::super::work::begin_of(state, team, role, task).await {
        Ok(begin) => hand(state, team, role, session, task, begin).await,
        Err(e) => {
            tracing::warn!(role = %role.id, task = task.id, "a task is not handed out: {e}")
        }
    }
}

/// [`dispatch`] to a role's session on another computer that sets its
/// worktree there to each task's code (`roles::lead::renew`). The code may
/// take a while to get there, so it goes beside the loop: the role counts
/// as starting meanwhile, and the task as handed out, but nobody is told of
/// it before its code is set up. What fails leaves the task on the board,
/// tried again a minute later.
fn hand_over(state: &AppState, team: &Team, role: &RoleDef, session: &str, task: &Task) {
    if claim(state, team, role, Some(task.id)).is_err() {
        return;
    }
    let (state, team, role) = (state.clone(), team.clone(), role.clone());
    let (session, task) = (session.to_string(), task.clone());
    tokio::spawn(async move {
        super::super::delegation::publish_team(&state, &team.id).await;
        let out = crate::machines::work::roles::lead::renew(&state, &team, &role, &task).await;
        if let Ok(start) = &out {
            let begin = start.clone().map(|start| board::Begin {
                start: Some(start),
                ..Default::default()
            });
            hand(&state, &team, &role, &session, &task, begin).await;
        }
        let now = now_ms();
        let repeated = state.teams.with_runtime(&team.id, &role.id, |r| {
            r.starting = false;
            r.handing = None;
            r.idle_since = None;
            match &out {
                Ok(_) => {
                    r.last_error = None;
                    r.retry_after = None;
                    true
                }
                Err(StartError::Waiting(_)) => {
                    r.retry_after = Some(now + CODE_RETRY_MS);
                    true
                }
                Err(e) => {
                    let text = e.to_string();
                    let repeated = r.last_error.as_deref() == Some(text.as_str());
                    r.last_error = Some(text);
                    r.retry_after = Some(now + RETRY_AFTER_MS);
                    repeated
                }
            }
        });
        if let (Err(e), false) = (&out, repeated) {
            let text = format!(
                "Task {} of {} could not be handed to the {} role on another computer: {e}",
                task.id, team.label, role.title
            );
            ws::publish_notice(&state, NoticeLevel::Error, text, None);
        }
        super::super::delegation::publish_team(&state, &team.id).await;
        state.teams.nudge();
    });
}

/// `role`'s running session takes `task`: claimed for it on the board, with
/// where its work starts (`begin`), then its packet sent.
async fn hand(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    task: &Task,
    begin: Option<board::Begin>,
) {
    // As its team is now: getting here may have taken a while.
    let now = state.teams.get(&team.id);
    let as_is = now.as_ref().and_then(|t| Some((t, t.role(&role.id)?)));
    let (team, role) = as_is.unwrap_or((team, role));
    let decision = choose(state, team, role, Some(task));
    let decision = super::tune::tune(state, team, role, session, Some(task), decision).await;
    let now = now_ms();
    let sid = session.to_string();
    let tid = task.id;
    let me = role.role_ref();
    let choice = decision.choice.clone();
    let reason = decision.reason.clone();
    let Ok((change, text)) = state.teams.boards.mutate(&team.project, |b| {
        let mut c = b.assign(tid, &sid, &me, now)?;
        b.set_model(tid, choice, &reason, now);
        if let Some(t) = begin.and_then(|x| b.begin(tid, &sid, x, now)) {
            c.task = t;
        }
        // Sent back past its rounds to a role whose session Mother Claude
        // does not start (the loop stops any other first): it goes on.
        if let Some(f) = b.took_fresh(tid, &sid, None, now) {
            c.task = f.task;
        }
        let text = packet(&c.task, b);
        Ok::<_, super::super::board::BoardError>((c, text))
    }) else {
        return;
    };
    super::super::delegation::on_change(state, &team.id, change).await;
    if super::super::delegation::hand_packet(state, team, &role.id, &text).await {
        task_started(state, team, role, session, tid);
    } else {
        // Nobody took it: back on the board.
        let why = "its session could not take it";
        let _ = state.teams.boards.mutate(&team.project, |b| {
            Ok::<_, super::super::board::BoardError>(b.release_one(tid, &sid, why, now_ms()))
        });
    }
}

/// How long a review waits for the work of a role on another computer that
/// is still on its way here before it opens on what is here.
pub(in crate::orchestration) const LANDING_GRACE_MS: i64 = 10 * 60_000;

/// Where a role stands with its own work in review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OwnReviews {
    /// None of it is: it takes whatever is for it.
    None,
    /// Some is, and it goes on meanwhile (`super::work::goes_on`): with what
    /// came back from its review first, then with a review of another's
    /// work, which others wait for, then with a new task — one written or
    /// changed since its lead heard (`since`, epoch ms) that a task names all
    /// it builds on: for an earlier one the order of the role's tasks was
    /// enough.
    Ahead { since: i64 },
    /// As much is as may be ([`board::REVIEWS_AHEAD`]): what came back, and
    /// reviews, but nothing new.
    Enough,
    /// It waits for the verdict: only reviews.
    Waits,
}

/// What `role` takes next in a pass of the loop, of `tasks`: a task to do
/// for it or its kind that it may take, that waits for nothing and that no
/// other role took in this pass, the most urgent first. With work of its own
/// in review ([`OwnReviews`]) not all of them, and in another order; while
/// the gate runs in its worktree (`gating`) nothing. On a computer whose team
/// tools do not review yet (`no_reviews`) a review comes after every other
/// task, and never to its running session (`alive`): its start waits instead,
/// for that computer's update.
pub(super) fn next_task<'a>(
    tasks: &'a [Task],
    role: &RoleDef,
    own: OwnReviews,
    gating: bool,
    no_reviews: bool,
    alive: bool,
    handed: &HashSet<u64>,
) -> Option<&'a Task> {
    let me = role.role_ref();
    // Finished once: its review, or a check, sent it back.
    let came_back = |t: &Task| t.work.as_ref().is_some_and(|w| w.head.is_some());
    // What a role proposed on the way follows the work it was at, whatever
    // the lead that accepted it said it builds on.
    let follows = |t: &Task| {
        let open = |x: &Task| x.role.as_deref() == Some(role.id.as_str()) && !x.status.ended();
        t.parent
            .is_some_and(|p| tasks.iter().any(|x| x.id == p && open(x)))
    };
    let allowed = |t: &Task| match own {
        OwnReviews::None => true,
        OwnReviews::Ahead { since } => {
            t.is_review() || came_back(t) || t.planned_at() >= since && !follows(t)
        }
        OwnReviews::Enough => t.is_review() || came_back(t),
        OwnReviews::Waits => t.is_review(),
    };
    let turn = |t: &Task| match own {
        OwnReviews::None => 0,
        _ if t.is_review() => 1,
        _ if came_back(t) => 0,
        _ => 2,
    };
    tasks
        .iter()
        .filter(|t| {
            t.status == TaskStatus::Todo
                && t.is_for(&me)
                && board::may_take(tasks, t, &me)
                && allowed(t)
                && !gating
                && !t.waits()
                && !handed.contains(&t.id)
                && !(no_reviews && alive && t.is_review())
        })
        .min_by_key(|t| (no_reviews && t.is_review(), turn(t), t.priority, t.id))
}

/// The tasks a role of `team` is about to be handed: no other takes them.
fn on_their_way(state: &AppState, team: &Team) -> HashSet<u64> {
    let handing = |r: &RoleDef| state.teams.runtime(&team.id, &r.id).handing;
    team.template.roles.iter().filter_map(handing).collect()
}

/// The task `role` starts with when somebody starts it now, as the loop would
/// have it: the one its session holds — while that is set aside none, as it
/// takes no other —, else what it takes next ([`next_task`]).
pub fn due(state: &AppState, team: &Team, role: &RoleDef) -> Option<u64> {
    let handed = on_their_way(state, team);
    let session = team.slot(&role.id).session_id;
    state.teams.boards.read(&team.project, |b| {
        if let Some(held) = session.as_deref().and_then(|s| b.held_by(s)) {
            return held.aside().is_none().then_some(held.id);
        }
        let own = own_reviews(team, role, &b.tasks);
        let gating = b.gating(&role.id).is_some();
        let next = next_task(&b.tasks, role, own, gating, false, false, &handed);
        next.filter(|_| !role.lead).map(|t| t.id)
    })
}

/// Where `role` stands with its own work in review. (Whatever builds on that
/// work is handed to nobody meanwhile: a task starts once all it builds on is
/// merged.)
fn own_reviews(team: &Team, role: &RoleDef, tasks: &[Task]) -> OwnReviews {
    let own = |t: &&Task| t.stage().is_some() && t.role.as_deref() == Some(role.id.as_str());
    let n = tasks.iter().filter(own).count();
    match super::super::work::goes_on(team, role) {
        _ if n == 0 => OwnReviews::None,
        None => OwnReviews::Waits,
        Some(_) if n >= board::REVIEWS_AHEAD => OwnReviews::Enough,
        Some(since) => OwnReviews::Ahead { since },
    }
}

/// Whether `task` waits for a review task to be opened: in review at a
/// stage a role or a kind gives, none open for it, and its work here to
/// read (or waited for long enough).
pub(super) fn review_due(task: &Task, now: i64) -> bool {
    let at_stage = task.stage().is_some_and(|s| {
        matches!(s.reviewer, Reviewer::Role | Reviewer::Kind) && s.child.is_none()
    });
    let on_its_way = task
        .remote
        .as_ref()
        .is_some_and(|r| r.pending && !r.in_place && now - r.at < LANDING_GRACE_MS);
    at_stage && !on_its_way && !task.gate_pending()
}

/// The idle-stop rule (docs/TEAMS.md "How a team runs", 5): a session that
/// sat idle with nothing to do since `since` (epoch ms) is stopped once
/// `minutes` went by (0: never). The loop applies it to role sessions; the
/// sessions of tasks another computer handed this one follow it too
/// (`machines::work::tasks::stop_idle`).
pub fn idle_stop_due(since: i64, now: i64, minutes: u32) -> bool {
    minutes > 0 && now - since >= i64::from(minutes) * 60_000
}

/// One pass of the loop over every team, then the sessions this computer
/// runs for others: tasks they handed it, and team roles whose lead went
/// quiet (the same idle-stop rule).
///
/// A pass awaits much of the app, one thing inside the other: its parts are
/// kept on the heap ([`on_heap`]), or a debug build runs out of stack.
pub async fn tick(state: &AppState) {
    on_heap(|| pass(state, false)).await;
}

/// What `f` does, made and kept on the heap. (`Box::pin(f())` where it is awaited
/// makes it on the stack first, and a debug build keeps room for each of them there.)
#[inline(never)]
fn on_heap<'a, F>(f: impl FnOnce() -> F) -> BoxFuture<'a, F::Output>
where
    F: Future + Send + 'a,
{
    Box::pin(f())
}

/// [`tick`], as the loop makes it: a role that starts on another computer
/// starts there beside the pass, since a project's first way there may take
/// minutes, in which no other team would be served.
pub async fn tick_beside(state: &AppState) {
    on_heap(|| pass(state, true)).await;
}

async fn pass(state: &AppState, beside: bool) {
    let now = now_ms();
    // What the roles on other computers are doing (in the background: the
    // loop reads what was last heard).
    crate::machines::work::roles::lead::refresh_all(state);
    // The routines due now file their tasks, which this pass hands out.
    on_heap(|| super::super::routines::tick(state, now)).await;
    // What the teams that work for another have for each other.
    on_heap(|| super::super::links::tick(state)).await;
    let mut running = running_workers(state).await;
    let mut wants = Vec::new();
    let teams = state.teams.all();
    let ids: Vec<String> = teams.iter().map(|t| t.id.clone()).collect();
    for team in teams {
        on_heap(|| brief_to_goal(state, &team)).await;
        // Finished work the lead merged since: what builds on it may start.
        if !team.stopped {
            on_heap(|| super::super::merged::follow(state, &team, now)).await;
        }
        // Every task's wait as the board says now (a change elsewhere, or a
        // board an older version wrote).
        let settled = state.teams.boards.settle(&team.project);
        on_heap(|| super::super::delegation::on_changes(state, &team.id, settled)).await;
        if team.stopped {
            continue;
        }
        // (Before what was set aside until ChatGPT has room goes back to Claude.)
        let back = on_heap(|| back_to_chatgpt(state, &team, &mut running)).await;
        let team = match back {
            true => state.teams.get(&team.id).unwrap_or(team),
            false => team,
        };
        wants.extend(on_heap(|| tick_team(state, &team, now, &mut running)).await);
    }
    // Every team's roles that are to start, in the order this computer's
    // places are shared.
    let asks: Vec<StartRequest> = wants.iter().map(|w| w.ask.clone()).collect();
    capacity::only_wait(state, &ids, &asks);
    on_heap(|| start_wanted(state, wants, now, &mut running, beside)).await;
    // What still needs the user, once it has waited the time they chose.
    remind_needs(state, now).await;
    crate::machines::work::tasks::stop_idle(state, now).await;
    crate::machines::work::roles::host::stop_unattended(state, now).await;
    // The gate Mother Claude runs: the next one starts, a cut one waits
    // again (docs/TEAMS.md "The gate").
    on_heap(|| super::super::gate::pump(state)).await;
    // The teams whose board changed: their view, once for every change.
    for id in state.teams.views_to_send() {
        super::super::delegation::publish_team(state, &id).await;
    }
}

/// The brief of a team started before goals becomes a goal of its board,
/// active (its work began without one), once: the lead hears of it as of
/// any goal, and no longer with every start.
pub(super) async fn brief_to_goal(state: &AppState, team: &Team) {
    if team.brief_goal.is_some() {
        return;
    }
    let Some(brief) = team
        .brief
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    else {
        return;
    };
    let draft = super::super::board::GoalDraft {
        title: super::super::board::title_of(brief),
        brief: brief.to_string(),
        plan_ref: None,
        status: Some(GoalStatus::Active),
        after: Vec::new(),
        from: None,
    };
    let made = state.teams.boards.mutate(&team.project, |b| {
        b.create_goal(
            draft,
            &super::super::board::Actor::System,
            &super::super::board::GoalRule::default(),
            now_ms(),
        )
    });
    let change = match made {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(team = %team.id, "the team's brief did not become a goal: {e}");
            return;
        }
    };
    let id = change.goal.id;
    state.teams.update(&team.id, |t| t.brief_goal = Some(id));
    super::super::delegation::on_goal_change(state, &team.id, change).await;
}

/// A role that is to start: what the scheduler shares places by (its model
/// is chosen at the start itself), and what it would start for.
pub(super) struct Want {
    team: String,
    ask: StartRequest,
    task: Option<u64>,
    /// It runs on another computer, and takes no place here.
    elsewhere: bool,
}

impl Want {
    fn of(team: &Team, role: &RoleDef, task: Option<u64>, priority: u8) -> Self {
        Self {
            team: team.id.clone(),
            ask: StartRequest {
                project: team.project_of(&role.id),
                role: role.id.clone(),
                model: role.model.clone().unwrap_or_default(),
                priority,
                account: None,
                lead: role.lead,
                team: Some(team.id.clone()),
                assistant: role.assistant,
            },
            task,
            elsewhere: team.runs_elsewhere(role),
        }
    }
}

/// How long a task is left with a session that is no role's any more.
const ORPHANED_MS: i64 = 60_000;

/// Tasks held by a session that is no role's of `team` go back to the
/// board: Mother Claude was closed while a role's code was on its way to
/// another computer, say, and the task was claimed for the session that was
/// to start there. Not while a role starts, whose session claims its task
/// before it is the role's. Whether there were any.
async fn release_orphans(state: &AppState, team: &Team, tasks: &[Task], now: i64) -> bool {
    let left = |t: &&Task| t.status.held() && now - t.updated_at >= ORPHANED_MS;
    let holders: BTreeSet<&str> = tasks
        .iter()
        .filter(left)
        .filter_map(|t| t.claimed_by.as_deref())
        .collect();
    let mut roles = team.template.roles.iter();
    if holders.is_empty() || roles.any(|r| state.teams.runtime(&team.id, &r.id).starting) {
        return false;
    }
    // (Read after the starts: one that ended meanwhile has its session.)
    let Some(now_as) = state.teams.get(&team.id) else {
        return false;
    };
    let gone: Vec<String> = holders
        .into_iter()
        .filter(|s| now_as.role_of(s).is_none())
        .map(str::to_string)
        .collect();
    if gone.is_empty() {
        return false;
    }
    let released = state.teams.boards.mutate(&team.project, |b| {
        let each = gone.iter();
        let why = "the session that held it is gone";
        Ok::<_, board::BoardError>(
            each.flat_map(|s| b.release(s, why, now))
                .collect::<Vec<_>>(),
        )
    });
    let released = released.unwrap_or_default();
    let any = !released.is_empty();
    super::super::delegation::on_changes(state, &team.id, released).await;
    any
}

/// The tasks of `team` that were set aside and whose time has come: each
/// goes back to its holder, which is told — or started again, as for any task
/// it holds, with the note in its packet.
async fn look_again_due(state: &AppState, team: &Team, now: i64) {
    let due = state.teams.boards.read(&team.project, |b| b.looks_due(now));
    for id in due {
        let changed = state
            .teams
            .boards
            .mutate(&team.project, |b| b.look_again(id, now));
        if let Ok(c) = changed {
            super::super::delegation::on_change(state, &team.id, c).await;
        }
    }
}

/// The roles of `team` that Claude has for ChatGPT, and that are between two
/// tasks, are ChatGPT's again once that has room. Whether one is: the team is
/// another one from then on.
async fn back_to_chatgpt(state: &AppState, team: &Team, running: &mut Vec<RunningWorker>) -> bool {
    let mut any = false;
    if team.paused.is_some() {
        return any;
    }
    for role in &team.template.roles {
        let slot = team.slot(&role.id);
        let starting = || state.teams.runtime(&team.id, &role.id).starting;
        if slot.stand_in.is_none() || starting() {
            continue;
        }
        // (Nor while it works on in a process from before a restart.)
        let sid = slot.session_id.as_deref();
        let held = |s| state.control.switches.holding(s).is_some() || runner::left_over(state, s);
        if sid.is_some_and(held) || super::super::teams::liveness(state, &slot).await.1 {
            continue;
        }
        if super::super::stand_in::end(state, team, role).await {
            running.retain(|w| Some(w.session_id.as_str()) != sid);
            any = true;
        }
    }
    any
}

/// One team's part of a pass: its board's reviews opened, its sessions
/// handed their next task, asked or stopped. What is to start is returned:
/// the teams share this computer's places ([`start_wanted`]).
async fn tick_team(
    state: &AppState,
    team: &Team,
    now: i64,
    running: &mut Vec<RunningWorker>,
) -> Vec<Want> {
    // Paused (docs/TEAMS.md "Pausing a team"): nothing of it starts, is
    // handed out, stops as idle or is written to; what the board itself
    // does (a review, a final review opened) goes on.
    let paused = team.paused.as_ref();
    // What waits in the thread for a session that takes messages now.
    if paused.is_none() {
        on_heap(|| super::super::delegation::flush_waiting(state, team)).await;
    }
    // What was set aside until now goes back to its holder.
    if paused.is_none() {
        on_heap(|| look_again_due(state, team, now)).await;
    }
    let mut tasks: Vec<Task> = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    if on_heap(|| release_orphans(state, team, &tasks, now)).await {
        tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    }
    // A task in review at a stage a role or a kind gives gets its review
    // task here, so one lost to a restart or a cancel comes back.
    let due: Vec<u64> = tasks
        .iter()
        .filter(|t| review_due(t, now))
        .map(|t| t.id)
        .collect();
    if !due.is_empty() {
        let rule = team.review_rule();
        let opened = state
            .teams
            .boards
            .mutate(&team.project, |b| {
                Ok::<_, board::BoardError>(
                    due.iter()
                        .flat_map(|id| b.open_review(*id, &rule, now))
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        if !opened.is_empty() {
            on_heap(|| super::super::delegation::on_changes(state, &team.id, opened)).await;
            tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
        }
    }
    // A goal whose work has ended gets its final review here — a round, or
    // its stage's review task again — so one lost to a restart comes back
    // (docs/TEAMS.md "Finishing a goal").
    let rule = team.review_rule();
    let goals = state
        .teams
        .boards
        .read(&team.project, |b| b.final_reviews_due(&rule));
    if !goals.is_empty() {
        for g in goals {
            // The change it reads ends where the team's branch is now.
            let head = super::super::delegation::branch_tip(state, team).await;
            // What it touched, for the checks on the whole change that name
            // files — unless what it changed is in other repositories too,
            // where nobody reads it: all of them run then.
            let named = rule.gate.as_ref().is_some_and(|x| x.whole_reads_changes());
            let changed = match named && !super::super::links::puts_together(state, team) {
                true => {
                    let base = state
                        .teams
                        .boards
                        .read(&team.project, |b| b.goal(g).and_then(|x| x.base.clone()));
                    super::super::work::goal_changed(state, team, base.as_deref(), head.as_deref())
                        .await
                }
                false => None,
            };
            let opened = state.teams.boards.mutate(&team.project, |b| {
                Ok::<_, board::BoardError>(b.open_final_review_with(
                    g,
                    &rule,
                    head,
                    changed.as_ref(),
                    now_ms(),
                ))
            });
            if let Ok(Some(change)) = opened {
                let told = || super::super::delegation::on_goal_change(state, &team.id, change);
                on_heap(told).await;
            }
        }
        tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    }
    let open = tasks.iter().any(|t| !t.status.ended());
    let mut wants: Vec<Want> = Vec::new();
    let mut changed = false;
    let mut live = Vec::new();
    for role in &team.template.roles {
        live.push((role, liveness(state, &team.slot(&role.id)).await));
    }
    // A role on a computer whose team tools do not review yet: its session
    // there is handed no review, and it takes one only while stopped — its
    // start then waits, with that computer's update as the reason
    // (`roles::lead::start`).
    let reviews_open = tasks
        .iter()
        .any(|t| t.is_review() && t.status == TaskStatus::Todo);
    let no_review: HashSet<String> = if reviews_open {
        team.template
            .roles
            .iter()
            .filter(|r| !r.lead && team.runs_elsewhere(r))
            .filter(|r| {
                crate::machines::work::roles::lead::review_waits(state, team, r, &team.slot(&r.id))
                    .is_some()
            })
            .map(|r| r.id.clone())
            .collect()
    } else {
        HashSet::new()
    };
    // A session that runs with nothing to do first: of the roles of one
    // kind, the one that sits idle takes a task before a stopped one starts
    // for it — one with no work in review before one that has some, which
    // may come back to it — and one that cannot review comes after the others.
    let has_own = |r: &RoleDef| own_reviews(team, r, &tasks) != OwnReviews::None;
    live.sort_by_key(|(r, (up, busy))| (!(*up && !*busy), no_review.contains(&r.id), has_own(r)));
    // The tasks handed out (or wanted for a start) in this pass, and those
    // whose code is on its way to a role: a task for a kind goes to one role
    // of it.
    let mut handed = on_their_way(state, team);
    for (role, (alive, busy)) in live {
        if team.folder_of(role).is_none() {
            // Its folder was left out: it never starts.
            continue;
        }
        let slot = team.slot(&role.id);
        let rt = state.teams.runtime(&team.id, &role.id);
        let sid = slot.session_id.clone();
        // Between its stop and its resume under another account, or with other
        // settings: left alone until that is over.
        let restarts = |s| state.control.switches.holding(s).is_some();
        if sid.as_deref().is_some_and(restarts) {
            continue;
        }
        // Goals the lead's conversation has not heard of.
        let untold = role.lead
            && !super::super::delegation::untold_goals(state, team, &slot.goals_told).is_empty();
        let held = sid.as_deref().and_then(|s| board::held_of(&tasks, s));
        let held = held.cloned();
        // Set aside until later: its role keeps it, takes no other, and need
        // not run meanwhile. (One that takes others is free for the next.)
        let aside = held.as_ref().is_some_and(|t| t.aside().is_some());
        // While its task is in review it takes only reviews, or a task on
        // a line of its own: its next commits would blur that task's diff.
        // While Mother Claude's checks of it have yet to end it takes
        // nothing: a review would move the worktree they run in.
        let own = own_reviews(team, role, &tasks);
        let mut checked = tasks
            .iter()
            .filter(|t| t.gate_pending() && t.role.as_deref() == Some(role.id.as_str()));
        let gating = checked.clone().next().is_some();
        // One that runs here is over in minutes, and its failure comes back
        // to it: its session is kept for that. Not for one that waits its
        // turn, or for another computer, which may be off for days: no
        // check needs the session, and a failure starts it again.
        let checked_now = checked.any(|t| t.gate.as_ref().is_some_and(GateRun::runs_here));
        let next = next_task(
            &tasks,
            role,
            own,
            gating,
            no_review.contains(&role.id),
            alive,
            &handed,
        )
        .cloned();
        if !alive {
            // Down: a session that comes up starts its quiet wait afresh,
            // and stalls nothing.
            if rt.quiet_since.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.quiet_since = None);
            }
            changed |= end_stall(state, team, role);
            if sid.is_some() && slot.stopped_at.is_none() && !rt.starting {
                // Its session ended (by itself, a crash, or with a Mother
                // Claude that closed): stopped. What waits for the lead
                // starts it again, as a held task does its role — not one
                // that ended as it started.
                state.teams.update(&team.id, |t| {
                    if let Some(s) = t.roles.get_mut(&role.id) {
                        s.stopped_at = Some(now);
                        s.rests = role.lead
                            && !s.foreign
                            && s.started_at.is_some_and(|at| now - at >= RAN_MS);
                    }
                });
                changed = true;
                // It stopped as it started: Claude Code ended before it took
                // its first message, or Mother Claude stopped it, as its team
                // tools did not load. Started again only after a while, or by
                // someone — not at each pass.
                if let Some(stop) = sid
                    .as_deref()
                    .and_then(|s| state.control.stopped_at_start(s))
                {
                    let why = match stop.by_itself {
                        true => stop.why.clone(),
                        false => plugin_missing(&stop.why),
                    };
                    state.teams.with_runtime(&team.id, &role.id, |r| {
                        r.last_error = Some(why.clone());
                        r.retry_after = Some(stop.at + retry_ms(&stop));
                    });
                    super::super::delegation::push_failed(state, team, &role.id, &why);
                    if stop.by_itself {
                        // (It goes on with what it holds.)
                        continue;
                    }
                    // Nobody works on what it held meanwhile.
                    let held_by = sid.as_deref().unwrap_or_default();
                    let released = state
                        .teams
                        .boards
                        .mutate(&team.project, |b| {
                            Ok::<_, board::BoardError>(b.release(
                                held_by,
                                "its session stopped as it started, without Mother Claude's \
                                 plugin",
                                now,
                            ))
                        })
                        .unwrap_or_default();
                    let told = || super::super::delegation::on_changes(state, &team.id, released);
                    on_heap(told).await;
                    continue;
                }
            }
            if paused.is_some() {
                // Nothing starts: nothing waits for room either.
                if rt.waiting.is_some() {
                    state
                        .teams
                        .with_runtime(&team.id, &role.id, |r| r.waiting = None);
                    changed = true;
                }
                continue;
            }
            if rt.starting || rt.retry_after.is_some_and(|r| r > now) {
                continue;
            }
            if slot.foreign && sid.is_some() {
                // A foreign session's role: Mother Claude never starts it.
                // Once it has ended, work for the role starts an owned one.
                if state
                    .find_session(sid.as_deref().unwrap_or_default())
                    .await
                    .is_some_and(|s| s.live)
                {
                    continue;
                }
            }
            // A message that waits for it and starts its session.
            let woken = super::super::delegation::wanted_for_messages(state, team, role);
            if role.lead {
                let wanted = slot.session_id.is_none() && role.autostart
                    || !rt.pending_notices.is_empty()
                    || slot.wanted
                    || woken
                    || untold
                    || (slot.session_id.is_none() && open)
                    || slot.rests
                        && (held.is_none() && next.is_some()
                            || !own_moves(state, team, role).is_empty());
                if wanted {
                    wants.push(Want::of(team, role, None, 0));
                }
            } else if let Some(t) = held.as_ref().or(next.as_ref()).filter(|_| !aside) {
                handed.insert(t.id);
                wants.push(Want::of(team, role, Some(t.id), t.priority));
            } else if slot.wanted || woken || (slot.session_id.is_none() && role.autostart) {
                wants.push(Want::of(team, role, None, 3));
            } else if rt.waiting.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.waiting = None);
                changed = true;
            }
            continue;
        }
        // Up, and being given to a session that runs already (`take`):
        // left alone until that is over, as the role may be as it was again.
        if rt.starting {
            continue;
        }
        if let Some(p) = paused {
            // Held as its team is: handed nothing, never stopped as idle nor
            // asked anything. A session that came up after the pause (a
            // start under way then) is held too.
            if rt.idle_since.is_some() || rt.quiet_since.is_some() {
                state.teams.with_runtime(&team.id, &role.id, |r| {
                    r.idle_since = None;
                    r.quiet_since = None;
                });
            }
            changed |= end_stall(state, team, role);
            let held = p
                .roles
                .get(&role.id)
                .is_some_and(|r| sid.as_deref() == Some(r.session.as_str()));
            let hold = || super::super::pause::hold(state, &team.id, &role.id);
            if !held && on_heap(hold).await {
                changed = true;
            }
            continue;
        }
        if untold {
            // Queued behind a turn that runs, as a notice is.
            let tells = || super::super::delegation::tell_goals(state, &team.id, Told::Since);
            on_heap(tells).await;
        }
        // ChatGPT's plan is used up: it takes nothing until there is room
        // again, and keeps nobody from starting meanwhile.
        if !busy && on_heap(|| gives_up_place(state, team, role, running)).await {
            changed = true;
            continue;
        }
        if rt.told_lead {
            state
                .teams
                .with_runtime(&team.id, &role.id, |r| r.told_lead = false);
        }
        // Up: hand it the next task when it sits idle with nothing.
        if busy {
            if rt.idle_since.is_some() || rt.quiet_since.is_some() {
                state.teams.with_runtime(&team.id, &role.id, |r| {
                    r.idle_since = None;
                    r.quiet_since = None;
                });
            }
            // Silent in its turn for long: stalled.
            changed |= note_stall(state, team, role, now).await;
            continue;
        }
        // (The lead too: what it writes itself is a task of its own role.)
        if held.is_none() {
            if let (Some(t), Some(s)) = (next.as_ref(), sid.as_deref()) {
                // Between two tasks: a team that has waited long and runs
                // fewer gets its place, and the task waits for its next one.
                let taker = match role.lead {
                    true => None,
                    false => place_taker(state, team, role, &slot, true, running).await,
                };
                if let Some(who) = taker {
                    let why = format!(
                        "{who} has waited long for a place, and its team runs fewer role \
                         sessions. Task {} waits for the next one",
                        t.id
                    );
                    on_heap(|| give_place(state, team, role, s, &why, running)).await;
                    continue;
                }
                handed.insert(t.id);
                if t.wants_fresh() && !slot.foreign {
                    // Sent back past its role's rounds: a new session takes
                    // it, so this one stops (the next pass starts that one,
                    // once it is down).
                    if slot.stopped_at.is_none() {
                        let why = "a new session of the role takes its task";
                        on_heap(|| stop_role(state, &team.id, &role.id, why)).await;
                        ws::publish_notice(
                            state,
                            NoticeLevel::Info,
                            format!(
                                "Task {} of {} was sent back {}: a new session of the {} role \
                                 takes it",
                                t.id,
                                team.label,
                                board::times(t.review.as_ref().map_or(0, |r| r.round)),
                                role.title
                            ),
                            Some(s),
                        );
                        running.retain(|w| w.session_id != s);
                    }
                } else if slot.remote.as_ref().is_some_and(|r| {
                    !r.in_place && crate::machines::work::roles::sets_fresh_code(state, &r.machine)
                }) {
                    // (One that could not be handed its code a moment ago
                    // waits its time.)
                    if rt.retry_after.is_none_or(|r| r <= now) {
                        hand_over(state, team, role, s, t);
                    }
                } else {
                    on_heap(|| dispatch(state, team, role, s, t)).await;
                }
                changed = true;
                continue;
            }
        }
        // Quiet with something of its own to do: asked for it, and long
        // after, stalled.
        changed |= on_heap(|| nudge_quiet(state, team, role, held.as_ref(), now)).await;
        changed |= note_stall(state, team, role, now).await;
        // Idle with nothing to do (the lead: nothing waits for it, whoever
        // works): stopped after the template's minutes.
        let nothing = if role.lead {
            own_moves(state, team, role).is_empty()
        } else {
            aside || held.is_none() && next.is_none() && !checked_now
        };
        if !nothing || slot.wanted || slot.foreign {
            if rt.idle_since.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = None);
            }
            continue;
        }
        let since = match rt.idle_since {
            Some(s) => s,
            None => {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = Some(now));
                now
            }
        };
        // Another team waits for its place.
        if now - since >= capacity::GIVE_BACK_AFTER_MS {
            if let Some(who) = place_taker(state, team, role, &slot, false, running).await {
                let what = if role.lead { "its memory" } else { "its place" };
                let why = format!("it had nothing to do, and {who} waits for {what}");
                let sid = sid.as_deref().unwrap_or_default();
                on_heap(|| give_place(state, team, role, sid, &why, running)).await;
                rest(state, team, role);
                continue;
            }
        }
        let minutes = team.template.idle_stop_minutes();
        if idle_stop_due(since, now, minutes) {
            let why = "the role was idle with nothing to do";
            on_heap(|| stop_role(state, &team.id, &role.id, why)).await;
            rest(state, team, role);
            ws::publish_notice(
                state,
                NoticeLevel::Info,
                format!(
                    "Stopped the {} role of {}: idle for {minutes} min with nothing to do",
                    role.title, team.label
                ),
                sid.as_deref(),
            );
            running.retain(|w| Some(w.session_id.as_str()) != sid.as_deref());
            changed = true;
        }
    }
    if changed {
        on_heap(|| super::super::delegation::publish_team(state, &team.id)).await;
    }
    wants
}

/// `role`'s session was stopped as it had nothing to do: a lead starts
/// again at its next move ([`RoleSlot::rests`]), a worker with its next
/// task.
fn rest(state: &AppState, team: &Team, role: &RoleDef) {
    state.teams.update(&team.id, |t| {
        if let Some(s) = t.roles.get_mut(&role.id) {
            s.rests = role.lead;
        }
    });
}

/// Who gets the place of `role`'s session, which has nothing to do or is
/// `between` two tasks: whoever waits for it on the computer it runs on
/// ([`capacity::gives_back`]), in the user's words. Nobody while something
/// of the session's still runs, waits or is paused.
async fn place_taker(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    between: bool,
    running: &[RunningWorker],
) -> Option<String> {
    if super::super::teams::quiet(state, slot).await != Some(true) {
        return None;
    }
    let Some(r) = &slot.remote else {
        let place = match (role.lead, between) {
            (true, _) => Place::Lead,
            (false, true) => Place::Between,
            (false, false) => Place::Idle,
        };
        return capacity::gives_back(state, &team.id, place, running);
    };
    let there = state.teams.remote_status(&r.binding)?;
    let wanted = there.place_due || (!between && there.place_wanted);
    wanted.then(|| {
        let name = crate::machines::peer_name(state, &r.machine);
        format!("another team on {name}")
    })
}

/// `role`'s session stopped for another team that waits for its place;
/// `why` in the user's words.
async fn give_place(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    why: &str,
    running: &mut Vec<RunningWorker>,
) {
    stop_role(state, &team.id, &role.id, why).await;
    ws::publish_notice(
        state,
        NoticeLevel::Info,
        format!("Stopped the {} role of {}: {why}", role.title, team.label),
        Some(session),
    );
    running.retain(|w| w.session_id != session);
}

/// Start what the teams' roles are to start in this pass, one after the
/// other in the order this computer's places are shared
/// ([`capacity::asks_first`]): each start asks for its own place, and one
/// that gets none waits. Those on other computers come last: they take no
/// place here, and may take a while to get there (`beside`: beside the
/// pass, which goes on without them).
async fn start_wanted(
    state: &AppState,
    wants: Vec<Want>,
    now: i64,
    running: &mut Vec<RunningWorker>,
    beside: bool,
) {
    let mut changed: BTreeSet<String> = BTreeSet::new();
    let (there, here): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| w.elsewhere);
    for mut wants in [here, there] {
        while !wants.is_empty() {
            let asks: Vec<StartRequest> = wants.iter().map(|w| w.ask.clone()).collect();
            let next = capacity::asks_first(state, &asks, running).unwrap_or_default();
            let want = wants.remove(next);
            changed.extend(start_wanted_one(state, want, now, running, beside).await);
        }
    }
    for id in changed {
        super::super::delegation::publish_team(state, &id).await;
    }
}

/// What waits for `role` alone on its team's board: what it works on, and what
/// it is to do next. Not what waits for something else besides (an answer, a
/// time, another task), nor a task for its kind that a role of Claude's may
/// take.
fn waits_for_it(state: &AppState, team: &Team, role: &RoleDef) -> Vec<Task> {
    let me = role.role_ref();
    let another = |t: &Task| {
        let mut roles = team.template.roles.iter();
        t.role.is_none() && roles.any(|r| !r.is_chatgpt() && t.is_for(&r.role_ref()))
    };
    let its = |t: &&Task| match t.status {
        _ if t.waits() => false,
        TaskStatus::Todo => t.is_for(&me) && !another(t),
        s => s.held() && t.role.as_ref() == Some(&role.id),
    };
    state.teams.boards.read(&team.project, |b| {
        b.tasks.iter().filter(its).cloned().collect()
    })
}

/// "Task 3 «A post» waits", "Tasks … and … wait".
fn they_wait(waits: &[Task]) -> String {
    let named = |t: &Task| {
        let title: Vec<&str> = t.title.split_whitespace().collect();
        format!("{} «{}»", t.id, title.join(" "))
    };
    let tasks: Vec<String> = waits.iter().map(named).collect();
    match tasks.as_slice() {
        [one] => format!("Task {one} waits"),
        all => format!(
            "Tasks {} wait",
            super::super::charter::and_list(all.to_vec())
        ),
    }
}

/// What the lead is told of a role ChatGPT runs that cannot start.
fn cannot_start(role: &RoleDef, reasons: &[String], waits: &[Task]) -> String {
    format!(
        "[Mother Claude · team] The {} role cannot start: {}. {} for it. Your user was told. \
         When the goal can do without that work, go on: give it to another role, or cancel the \
         task (task_update, status cancelled, saying why) and tell your user what is missing.",
        role.title,
        reasons.join("; ").trim_end_matches('.'),
        they_wait(waits)
    )
}

/// What the lead is told as a role ChatGPT runs stops with work of its own: at
/// once, with the hour it goes on when that is known, as it plans by that.
fn stands_still(role: &RoleDef, why: &str, waits: &[Task]) -> String {
    format!(
        "[Mother Claude · team] The {} role stands still: {}. {} for it: it goes on by itself \
         once there is room, in the same conversation. When the goal cannot wait so long, give \
         that to another role (task_update, role), or order the rest of the work otherwise.",
        role.title,
        why.trim_end_matches('.'),
        they_wait(waits)
    )
}

/// `role` has waited long: told to the phone, once a wait — and to the lead
/// when ChatGPT runs it, or Claude for that: what it waits for may not come today,
/// and the lead can finish without.
async fn push_long_wait(state: &AppState, team: &Team, role: &str, now: i64) {
    let long = state.teams.with_runtime(&team.id, role, |r| {
        let wait = r.waiting.as_mut()?;
        let first = !wait.pushed;
        wait.pushed |= now - wait.since >= WAIT_PUSH_AFTER_MS;
        let long = wait.pushed.then(|| wait.reasons.clone())?;
        Some((long, first))
    });
    let Some((reasons, first)) = long else {
        return;
    };
    if first {
        super::super::delegation::push_waiting(state, team, role, &reasons);
    }
    let of_chatgpts = |r: &&RoleDef| r.is_chatgpt() || team.slot(&r.id).stand_in.is_some();
    if let Some(role) = team.role(role).filter(of_chatgpts) {
        let text = |waits: &[Task]| cannot_start(role, &reasons, waits);
        tell_lead_once(state, team, role, text).await;
    }
}

/// The lead hears that `role`, which ChatGPT runs, cannot go on: once until it
/// runs again, and only while something waits for it (`text`: said with that).
async fn tell_lead_once(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    text: impl Fn(&[Task]) -> String,
) {
    if state.teams.runtime(&team.id, &role.id).told_lead {
        return;
    }
    let waits = waits_for_it(state, team, role);
    let Some(lead) = team.lead().filter(|_| !waits.is_empty()) else {
        return;
    };
    let tell = |r: &mut super::super::teams::RoleRuntime| r.told_lead = true;
    state.teams.with_runtime(&team.id, &role.id, tell);
    super::super::delegation::deliver(state, team, &lead.id, &text(&waits)).await;
}

/// `role`'s session is up and between turns: while ChatGPT runs it and its
/// plan is used up, it gives its place back. Its conversation is closed, and
/// it waits with the reason a start waits with; the task it holds stays its
/// own unless its lead gives it to another role, and the lead hears of it at
/// once. When there is room again it goes on in the same conversation. Whether
/// it gave it back.
async fn gives_up_place(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    running: &mut Vec<RunningWorker>,
) -> bool {
    if !role.is_chatgpt() {
        return false;
    }
    let slot = team.slot(&role.id);
    let why = match &slot.remote {
        // As the computer it runs on last said.
        Some(there) => {
            let said = state.teams.remote_status(&there.binding);
            said.and_then(|s| s.waits)
        }
        None => {
            let model = super::super::stand_in::model_of(state, role, &slot);
            crate::chatgpt::elsewhere::used_up_here(state, model.as_deref())
        }
    };
    let Some(why) = why else {
        return false;
    };
    // Claude goes on with what it has to do, where the user wants that.
    use super::super::stand_in;
    let owes = || stand_in::owes_an_answer(state, team, role);
    let due = !waits_for_it(state, team, role).is_empty() || owes();
    if due && stand_in::begin(state, team, role).await {
        running.retain(|w| Some(&w.session_id) != slot.session_id.as_ref());
        return true;
    }
    stop_role(state, &team.id, &role.id, &why).await;
    running.retain(|w| Some(&w.session_id) != slot.session_id.as_ref());
    state.teams.with_runtime(&team.id, &role.id, |r| {
        r.waits_for(vec![why.clone()], now_ms());
    });
    tell_lead_once(state, team, role, |waits| stands_still(role, &why, waits)).await;
    true
}

/// One of them: the team whose view changed as it waits.
async fn start_wanted_one(
    state: &AppState,
    want: Want,
    now: i64,
    running: &mut Vec<RunningWorker>,
    beside: bool,
) -> Option<String> {
    let role = want.ask.role.as_str();
    match start_as(state, &want.team, role, want.task, running, beside, None).await {
        Ok(sid) => {
            // (One nobody named a computer for may have been given one now.)
            let away = |t: Team| t.slot(role).remote.is_some();
            if !want.elsewhere && !state.teams.get(&want.team).is_some_and(away) {
                running.push(RunningWorker {
                    session_id: sid,
                    project: want.ask.project,
                    role: want.ask.role,
                    model: want.ask.model,
                    lead: want.ask.lead,
                    for_machine: None,
                    team: want.ask.team,
                });
            }
            None
        }
        Err(StartError::Waiting(_)) => {
            if let Some(team) = state.teams.get(&want.team) {
                // (One of ChatGPT's whose plan is used up is Claude's for now.)
                let def = team.role(role).filter(|r| r.is_chatgpt());
                let goes_on = match def {
                    Some(def) => super::super::stand_in::begin(state, &team, def).await,
                    None => false,
                };
                if !goes_on {
                    push_long_wait(state, &team, role, now).await;
                }
            }
            Some(want.team)
        }
        // Its own end says how it went — how long it has waited there, this
        // pass does.
        Err(StartError::UnderWay) => {
            if let Some(team) = state.teams.get(&want.team) {
                push_long_wait(state, &team, role, now).await;
            }
            Some(want.team)
        }
        Err(e) => {
            tracing::debug!(team = %want.team, role = %role, error = %e, "role not started");
            None
        }
    }
}

/// Run the loop: every [`TICK`] and whenever something nudges it. Called
/// once from `server::serve`; later calls do nothing.
pub fn start(state: &AppState) {
    use std::sync::atomic::Ordering;
    if state.teams.started.swap(true, Ordering::SeqCst) {
        return;
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let weak = std::sync::Arc::downgrade(state);
    let wake = state.teams.wake.clone();
    tokio::spawn(async move {
        if let Some(state) = weak.upgrade() {
            state.sessions_read().await;
        }
        loop {
            let Some(state) = weak.upgrade() else {
                break;
            };
            tick_beside(&state).await;
            drop(state);
            let _ = tokio::time::timeout(TICK, wake.notified()).await;
        }
    });
}
