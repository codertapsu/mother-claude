//! Background monitor: keeps the live roster, the transcript index, the agent
//! view and the session snapshot fresh, and feeds the WebSocket hub.
//!
//! * **Inputs**: a debounced filesystem watcher over `projects/`,
//!   `sessions/` and `jobs/` (batches are coalesced; only the files named in a
//!   batch are touched), a 2 s tick (pidfiles + the recently written files of
//!   live sessions), a 60 s sweep (discovery of new files, every file of live
//!   sessions) and the index worker's "file indexed" notifications.
//! * **Index worker**: one background task runs the full-pass / history jobs
//!   of the index (concurrency 1), most recent files first.
//! * **Outputs**: `ws::publish_sessions` (a content-hash diff: only changed
//!   sessions are sent), `transcript{session, agent?}` appends for the
//!   subscriptions the hub reports (bounded; `transcriptReset` when a burst is
//!   too large), `agents{…}` for subscribers of sessions whose agents changed,
//!   and `fleet{…}` when the fleet changed and someone watches it.
//! * No `claude agents --json` spawn: the roster comes from pidfiles.
//! * `index-cache.json` is written every 30 s when dirty and when the history
//!   bootstrap finishes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::claude::agents::{fleet_entry, AgentCtx};
use crate::claude::index::{classify_path, Advance};
use crate::claude::model::{FleetSummary, SessionStatus, SessionSummary};
use crate::claude::summaries::{self, BuildCtx};
use crate::claude::FsWatcher;
use crate::server::ws;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(2);
const SWEEP: Duration = Duration::from_secs(60);
const AGENTS_LIVE_EVERY: Duration = Duration::from_secs(10);
/// Watcher-triggered refreshes are at least this far apart.
const MIN_GAP: Duration = Duration::from_millis(250);
/// Subagent files written this recently are stat'ed on every tick.
const RECENT_MS: i64 = 15 * 60 * 1000;

/// What one refresh cycle should do.
#[derive(Debug, Default)]
struct Trigger {
    paths: Vec<PathBuf>,
    tick: bool,
    sweep: bool,
    indexed: HashSet<String>,
}

/// State kept between cycles.
#[derive(Debug, Default)]
struct Cycle {
    started: bool,
    last_agents_live: Option<Instant>,
    previous_status: HashMap<String, SessionStatus>,
    live_prev: HashSet<String>,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The session a path under `projects/` belongs to.
fn session_of_path(projects: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(projects).ok()?;
    let mut it = rel.iter().filter_map(|c| c.to_str());
    let _enc = it.next()?;
    let second = it.next()?;
    let sid = second.strip_suffix(".jsonl").unwrap_or(second);
    crate::claude::ids::is_session_id(sid).then(|| sid.to_string())
}

/// A workflow run's `<sid>/workflows/<run>.json` (written when the run
/// finishes) or `<sid>/subagents/workflows/<run>/journal.jsonl` (written when
/// it starts): `(run id, is the run file)`. These are not transcripts, so
/// [`classify_path`] does not name them, but the session's file list must
/// learn them for the agents recompute to see the run start or end.
fn run_file_of(projects: &Path, path: &Path, sid: &str) -> Option<(String, bool)> {
    let rel = path.strip_prefix(projects).ok()?;
    let parts: Vec<&str> = rel.iter().map(|c| c.to_str()).collect::<Option<_>>()?;
    let (run, is_run_file) = match parts.as_slice() {
        [_, s, "workflows", name] if *s == sid => (name.strip_suffix(".json")?, true),
        [_, s, "subagents", "workflows", run, "journal.jsonl"] if *s == sid => (*run, false),
        _ => return None,
    };
    crate::claude::ids::is_run_id(run).then(|| (run.to_string(), is_run_file))
}

/// What the watcher watches: every home's `projects/`, `sessions/`, `jobs/`
/// that exists. One that appears later — a new account's `projects/` with its
/// first transcript, the first background job's `jobs/` — changes the list,
/// and the watcher is re-made to watch it too.
fn watch_paths(homes: &[(String, crate::claude::ClaudeHome)]) -> Vec<PathBuf> {
    homes
        .iter()
        .flat_map(|(_, h)| [h.projects_dir(), h.sessions_dir(), h.jobs_dir()])
        .filter(|p| p.is_dir())
        .collect()
}

fn spawn_watcher(paths: &[PathBuf], tx: &mpsc::UnboundedSender<Vec<PathBuf>>) -> Option<FsWatcher> {
    match FsWatcher::spawn(paths, tx.clone()) {
        Ok(w) => Some(w),
        Err(e) => {
            tracing::warn!(error = %e, "filesystem watcher unavailable; polling only");
            None
        }
    }
}

pub async fn run(state: AppState) {
    let (idx_tx, mut idx_rx) = mpsc::unbounded_channel::<String>();
    let (tx, mut rx) = mpsc::unbounded_channel();
    // Every account's directory (docs/ACCOUNTS.md §5.3); re-watched when the
    // set of directories changes.
    let mut watched = watch_paths(&state.accounts.homes());
    let mut watcher = spawn_watcher(&watched, &tx);

    let mut cycle = Cycle::default();
    run_cycle(
        &state,
        &mut cycle,
        Trigger {
            sweep: true,
            tick: true,
            ..Default::default()
        },
    )
    .await;
    state.first_look.send_replace(true);
    tokio::spawn(index_worker(state.clone(), idx_tx));

    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut sweep = tokio::time::interval(SWEEP);
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick.tick().await;
    sweep.tick().await;
    let mut last_run = Instant::now();
    let mut worker_alive = true;
    loop {
        let mut trigger = Trigger::default();
        tokio::select! {
            _ = tick.tick() => trigger.tick = true,
            _ = sweep.tick() => trigger.sweep = true,
            batch = rx.recv() => match batch {
                Some(paths) => trigger.paths = paths,
                None => {
                    // Watcher gone: keep polling.
                    tick.tick().await;
                    trigger.tick = true;
                }
            },
            sid = idx_rx.recv(), if worker_alive => match sid {
                Some(sid) => {
                    trigger.indexed.insert(sid);
                }
                None => {
                    tracing::warn!("index worker stopped");
                    worker_alive = false;
                }
            },
        }
        // Coalesce: wait out the minimum gap, then drain everything queued.
        let since = last_run.elapsed();
        if since < MIN_GAP {
            tokio::time::sleep(MIN_GAP - since).await;
        }
        while let Ok(more) = rx.try_recv() {
            trigger.paths.extend(more);
        }
        while let Ok(sid) = idx_rx.try_recv() {
            trigger.indexed.insert(sid);
        }
        run_cycle(&state, &mut cycle, trigger).await;
        last_run = Instant::now();
        let st = state.clone();
        let _ = tokio::task::spawn_blocking(move || st.index.persist(false)).await;
        let now_watched = watch_paths(&state.accounts.homes());
        if now_watched != watched {
            drop(watcher.take());
            watcher = spawn_watcher(&now_watched, &tx);
            watched = now_watched;
            // A directory joined, left or appeared: discover it now, not at
            // the next sweep.
            run_cycle(
                &state,
                &mut cycle,
                Trigger {
                    sweep: true,
                    tick: true,
                    ..Default::default()
                },
            )
            .await;
        }
    }
}

/// The index's background worker: full passes of live transcripts first,
/// then history, one file at a time.
async fn index_worker(state: AppState, done: mpsc::UnboundedSender<String>) {
    let mut was_busy = false;
    loop {
        let Some(job) = state.index.next_job() else {
            if was_busy {
                was_busy = false;
                let st = state.clone();
                let _ = tokio::task::spawn_blocking(move || st.index.persist(true)).await;
                tracing::info!("transcript index bootstrap complete");
            }
            let _ = tokio::time::timeout(Duration::from_secs(5), state.index.job_notified()).await;
            continue;
        };
        was_busy = true;
        let sid = job.session_id.clone();
        let st = state.clone();
        let res = tokio::task::spawn_blocking(move || {
            let fi = crate::claude::index::run_job(&job);
            st.index.install(fi);
        })
        .await;
        if let Err(e) = res {
            tracing::warn!(error = %e, "index job failed");
        }
        let _ = done.send(sid);
    }
}

/// Run a single full refresh cycle synchronously: every discovered file is
/// indexed inline (no background worker). Exposed for integration tests.
pub async fn refresh_once(state: &AppState) {
    let st = state.clone();
    let _ = tokio::task::spawn_blocking(move || {
        st.index.load_cache();
        st.index.discover_homes(&st.accounts.homes());
        st.index.queue_all();
        st.index.drain_jobs_blocking();
    })
    .await;
    let mut cycle = Cycle::default();
    run_cycle(
        state,
        &mut cycle,
        Trigger {
            sweep: true,
            tick: true,
            ..Default::default()
        },
    )
    .await;
}

/// One steady-state refresh (what the 2 s tick does once the index is
/// warm): pidfiles, recent live files, summaries and the snapshot diff — no
/// discovery. Exposed for measurements and tests.
pub async fn tick_once(state: &AppState) {
    let mut cycle = Cycle {
        started: true,
        last_agents_live: Some(Instant::now()),
        ..Default::default()
    };
    run_cycle(
        state,
        &mut cycle,
        Trigger {
            tick: true,
            ..Default::default()
        },
    )
    .await;
}

async fn gather_ctx(state: &AppState) -> BuildCtx {
    let owned_ids = state.owned.read().await.clone();
    let mut owned_meta = HashMap::new();
    let mut bridge_ids = HashSet::new();
    for m in state.control.live() {
        owned_meta.insert(m.id, (m.cwd, m.started_at));
    }
    for m in state.bridge.live_sessions().await {
        bridge_ids.insert(m.id.clone());
        owned_meta.insert(m.id, (m.cwd, m.started_at));
    }
    let previous: HashMap<String, SessionSummary> = state
        .sessions()
        .await
        .into_iter()
        .filter(|s| s.owned && s.is_claude())
        .map(|s| (s.id.clone(), s))
        .collect();
    BuildCtx {
        now: now_ms(),
        owned_ids,
        bridge_ids,
        owned_meta,
        previous,
        accounts: crate::claude::accounts::view::account_refs(state),
    }
}

async fn run_cycle(state: &AppState, cycle: &mut Cycle, trigger: Trigger) {
    let ctx = gather_ctx(state).await;
    let subs = state.hub.subscriptions();
    let st = state.clone();
    let first = !cycle.started;
    cycle.started = true;
    let live_prev = cycle.live_prev.clone();
    let agents_live_due = cycle
        .last_agents_live
        .is_none_or(|t| t.elapsed() >= AGENTS_LIVE_EVERY);
    if agents_live_due {
        cycle.last_agents_live = Some(Instant::now());
    }
    let owned_ids: HashSet<String> = ctx
        .owned_ids
        .iter()
        .chain(ctx.owned_meta.keys())
        .cloned()
        .collect();

    // Blocking part: roster, discovery, index updates, agents, summaries.
    let work = tokio::task::spawn_blocking(move || {
        let state = st;
        let homes = state.accounts.homes();
        let projects: Vec<PathBuf> = homes.iter().map(|(_, h)| h.projects_dir()).collect();
        let change = state.live.refresh_homes(&homes);
        for gone in &change.gone {
            state.activity.forget(gone);
        }
        // Discovery: on start, on sweeps, and when a watcher path names a
        // file the index does not know.
        let mut discover = first || trigger.sweep;
        let mut touched_sessions: HashSet<String> = trigger.indexed.clone();
        let mut rediscover: HashSet<String> = HashSet::new();
        for p in &trigger.paths {
            let Some((projects, sid)) = projects
                .iter()
                .find_map(|dir| session_of_path(dir, p).map(|sid| (dir, sid)))
            else {
                continue;
            };
            touched_sessions.insert(sid.clone());
            if classify_path(projects, p).is_some() && state.index.with_file(p, |_| ()).is_none() {
                match state.index.session_files(&sid) {
                    Some(_) => {
                        rediscover.insert(sid);
                    }
                    None => discover = true,
                }
            } else if let Some((run, is_run_file)) = run_file_of(projects, p, &sid) {
                // A finished run's file otherwise waits for the next sweep,
                // and the run keeps showing as running until then.
                let known = state.index.session_files(&sid).is_some_and(|f| {
                    if is_run_file {
                        f.run_files.contains_key(&run)
                    } else {
                        f.journals.contains_key(&run)
                    }
                });
                if !known && !rediscover.contains(&sid) {
                    rediscover.insert(sid);
                }
            }
        }
        if first {
            // Checkpoints from the previous run (no-op after the first call).
            state.index.load_cache();
        }
        if discover {
            let changed = state.index.discover_homes(&homes);
            touched_sessions.extend(changed);
            // The token-account sessions remembered across restarts whose
            // transcript is gone (pruned by Claude Code, deleted).
            state.accounts.prune_remembered_sessions(|sid| {
                state.index.home_account_of(sid).is_some() || state.live.get(sid).is_some()
            });
        }
        for sid in &rediscover {
            state.index.rediscover_session(sid);
        }
        // Live sessions (and watched ones) are indexed now.
        let mut live: HashSet<String> = state
            .live
            .all()
            .into_iter()
            .filter_map(|s| s.session_id)
            .collect();
        live.extend(owned_ids.iter().cloned());
        let watched: HashSet<String> = subs.iter().map(|(s, _)| s.clone()).collect();
        for sid in live.iter().chain(watched.iter()) {
            state.index.ensure(sid, true);
        }
        if first {
            // History goes to the background worker, most recent first.
            state.index.queue_all();
        }
        for sid in &touched_sessions {
            if !live.contains(sid) {
                state.index.ensure(sid, false);
            }
        }
        // Which files to stat: watcher paths, plus (tick) the recent files of
        // live sessions, plus (sweep) all files of live sessions.
        let mut paths: Vec<PathBuf> = trigger
            .paths
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .cloned()
            .collect();
        if trigger.tick || trigger.sweep || first {
            let targets: Vec<String> = live.iter().chain(watched.iter()).cloned().collect();
            let window = (!trigger.sweep).then_some(RECENT_MS);
            paths.extend(state.index.tick_paths(&targets, now_ms(), window));
        }
        let advances = state.index.update(&paths);
        // Filter appends against the subscriptions as they are *now*, not
        // the snapshot taken before this cycle: `update` consumes the bytes
        // for good, so a first subscriber that registered (and replayed up
        // to the then-EOF) in between would otherwise never see them. A
        // subscriber registered after `update` replays past these bytes,
        // and any overlap is deduped by event id on the client.
        let subs_now = state.hub.subscriptions();
        for a in &advances {
            touched_sessions.insert(a.session_id.clone());
        }
        // Journals / metas / run files change agents without a jsonl advance.
        let liveness_changed: HashSet<String> =
            live.symmetric_difference(&live_prev).cloned().collect();
        let mut agents_due: HashSet<String> = touched_sessions.clone();
        agents_due.extend(liveness_changed);
        if agents_live_due || first {
            agents_due.extend(live.iter().cloned());
        }
        agents_due.extend(
            watched
                .iter()
                .filter(|s| !state.agents.has_session(s))
                .cloned(),
        );
        let now = now_ms();
        let mut agents_changed: Vec<String> = Vec::new();
        for sid in &agents_due {
            if state.index.session_files(sid).is_none() && !live.contains(sid) {
                continue;
            }
            let pid = state.live.get(sid);
            let actx = AgentCtx {
                live: live.contains(sid),
                process_started: pid.as_ref().and_then(|p| p.started_at),
                owned: owned_ids.contains(sid),
                now,
            };
            if state.agents.recompute(&state.index, sid, &actx) {
                agents_changed.push(sid.clone());
            }
        }
        // Transcript appends for subscriptions.
        let mut appends: Vec<(Advance, crate::claude::uievents::RangeRead)> = Vec::new();
        for a in advances {
            if !subs_now
                .iter()
                .any(|(s, ag)| *s == a.session_id && *ag == a.agent_id)
            {
                continue;
            }
            match crate::claude::uievents::read_range(
                &a.session_id,
                &a.path,
                a.from,
                Some(a.to),
                a.agent_id.as_deref(),
            ) {
                Ok(r) => appends.push((a, r)),
                Err(e) => tracing::debug!(error = %e, "transcript append read failed"),
            }
        }
        let mut summaries = summaries::build_all(&state, &ctx);
        // What runs, and what a restart stopped (the first cycle decides).
        crate::claude::restarts::note_cycle(
            &state,
            &mut summaries,
            &ctx.bridge_ids,
            trigger.sweep && !first,
        );
        // ChatGPT's conversations, beside Claude's sessions.
        summaries.extend(crate::chatgpt::threads::summaries(&state));
        (summaries, appends, agents_changed, live)
    })
    .await;
    let (summaries, appends, agents_changed, live) = match work {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!(error = %e, "refresh cycle failed");
            return;
        }
    };
    cycle.live_prev = live;

    // Failed transitions → push.
    for s in &summaries {
        let prev = cycle.previous_status.insert(s.id.clone(), s.status);
        if s.status == SessionStatus::Failed && prev.is_some_and(|p| p != SessionStatus::Failed) {
            let text = s
                .last_error
                .as_ref()
                .map(|e| e.text.clone())
                .unwrap_or_else(|| "The session failed.".into());
            crate::server::push::on_session_failed(state, &s.id, &text);
        }
    }

    // What sessions that have ended used alone is free.
    let runs = |id: &str| summaries.iter().any(|s| s.live && s.id == id);
    crate::machines::holds::sweep(state, &runs);

    // Fleet.
    let names: HashMap<&str, &str> = summaries
        .iter()
        .map(|s| (s.id.as_str(), s.name.as_str()))
        .collect();
    let mut fleet = Vec::new();
    let mut summary = FleetSummary::default();
    for s in &summaries {
        let working = s.live && s.status == SessionStatus::Working;
        // Not done either: it resumes by itself.
        let background = s.live && s.status == SessionStatus::Background;
        let need_you = s.pending.iter().any(|p| p.answerable);
        if working {
            summary.working += 1;
        }
        summary.background += u32::from(background);
        if need_you {
            summary.need_you += 1;
        }
        summary.cost_today += s.cost_today.unwrap_or(0.0);
        summary.agents_running += s.agents.running;
        summary.workflows_running += s.agents.workflows_running;
        summary.background_running += s.agents.background_running;
        // Per account, once there is more than the Default (every session
        // then names its account).
        if let Some(account) = &s.account {
            let a = summary.accounts.entry(account.id.clone()).or_default();
            a.working += u32::from(working);
            a.background += u32::from(background);
            a.need_you += u32::from(need_you);
            a.live += u32::from(s.live);
            a.cost_today += s.cost_today.unwrap_or(0.0);
        }
        if s.live {
            let (agents, workflows) = state.agents.for_session(&s.id);
            if let Some(mut f) = fleet_entry(
                &s.id,
                names.get(s.id.as_str()).copied().unwrap_or(""),
                &agents,
                &workflows,
            ) {
                f.account = s.account.clone();
                fleet.push(f);
            }
        }
    }
    summary.cost_today = (summary.cost_today * 100.0).round() / 100.0;
    for a in summary.accounts.values_mut() {
        a.cost_today = (a.cost_today * 100.0).round() / 100.0;
    }
    let fleet_changed = state.agents.set_fleet(fleet.clone(), summary);

    ws::publish_sessions(state, summaries).await;

    for (a, r) in appends {
        if r.reset {
            ws::publish_transcript_reset(state, &a.session_id, a.agent_id.as_deref());
        } else {
            ws::publish_agent_transcript(
                state,
                &a.session_id,
                a.agent_id.as_deref(),
                r.events,
                r.tail.to_string(),
            );
        }
    }
    for sid in agents_changed {
        if state.hub.subscriptions().iter().any(|(s, _)| *s == sid) {
            let (agents, workflows) = state.agents.for_session(&sid);
            ws::publish_agents(state, &sid, agents, workflows);
        }
    }
    if fleet_changed && state.hub.fleet_subscribed() {
        ws::publish_fleet(state, fleet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new account's `projects/` appears with its first transcript: the
    /// watch list changes then, so the watcher is re-made to watch it (not
    /// only the 60 s sweep).
    #[test]
    fn a_directory_that_appears_is_watched_once_it_does() {
        let dir = tempfile::tempdir().unwrap();
        let home = crate::claude::ClaudeHome::for_account_dir(dir.path());
        let homes = vec![("acc_000000000001".to_string(), home.clone())];
        let before = watch_paths(&homes);
        assert!(before.is_empty());
        std::fs::create_dir_all(home.projects_dir()).unwrap();
        let after = watch_paths(&homes);
        assert_eq!(after, vec![home.projects_dir()]);
        assert_ne!(before, after, "the watcher is re-made");
    }

    #[test]
    fn workflow_run_files_are_recognised() {
        let projects = Path::new("/h/projects");
        let sid = "e2b6972f-7126-4f6e-a490-5ce75cb6a9f9";
        assert_eq!(
            run_file_of(
                projects,
                &projects.join(format!("-p/{sid}/workflows/wf_abc-1.json")),
                sid
            ),
            Some(("wf_abc-1".to_string(), true))
        );
        assert_eq!(
            run_file_of(
                projects,
                &projects.join(format!(
                    "-p/{sid}/subagents/workflows/wf_abc-1/journal.jsonl"
                )),
                sid
            ),
            Some(("wf_abc-1".to_string(), false))
        );
        // Not a run id, another session, or another file.
        for p in [
            format!("-p/{sid}/workflows/notarun.json"),
            format!("-p/{sid}/workflows/wf_abc-1.txt"),
            format!("-p/{sid}/subagents/workflows/wf_abc-1/agent-a1.jsonl"),
            "-p/11111111-1111-4111-8111-111111111111/workflows/wf_abc-1.json".to_string(),
        ] {
            assert_eq!(run_file_of(projects, &projects.join(&p), sid), None, "{p}");
        }
    }

    #[test]
    fn paths_map_to_sessions() {
        let projects = Path::new("/h/projects");
        let sid = "e2b6972f-7126-4f6e-a490-5ce75cb6a9f9";
        assert_eq!(
            session_of_path(projects, &projects.join(format!("-p/{sid}.jsonl"))).as_deref(),
            Some(sid)
        );
        assert_eq!(
            session_of_path(
                projects,
                &projects.join(format!("-p/{sid}/subagents/workflows/wf_x/journal.jsonl"))
            )
            .as_deref(),
            Some(sid)
        );
        assert_eq!(
            session_of_path(projects, &projects.join("-p/memory/x.md")),
            None
        );
        assert_eq!(
            session_of_path(projects, Path::new("/h/sessions/1.json")),
            None
        );
    }
}
