//! ChatGPT's account as Codex has it: who is signed in, the plan, its usage
//! windows — and signing in (docs/CHATGPT.md).
//!
//! * **Read through Codex** (`account/read`, `account/rateLimits/read`),
//!   never from its files: `auth.json` is none of our business. A running
//!   conversation tells its windows as they move
//!   (`account/rateLimits/updated`), merged into the last read.
//! * **Signing in** is Codex's own flow: it waits for the browser on this
//!   computer and gives a link, which `claude::browser` opens — only an
//!   `https` link to OpenAI's own sites. There is no signing out here: it
//!   would sign the ChatGPT app out too.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::rpc::RpcError;
use crate::claude::browser::{Browser, Link, OpenError};
use crate::claude::model::{PlanUsage, PlanUsageSource, PlanWindow};
use crate::machines::resources::ModelUsedUp;
use crate::state::AppState;

/// What was read is good this long while somebody looks.
pub const FRESH_MS: i64 = 60_000;
/// The longest anybody waits for a read somebody else began.
const READ_LIMIT: Duration = Duration::from_secs(60);
/// How often the plan is looked at again while it counts as used up and somebody
/// goes by that.
const LOOKS_AGAIN_MS: i64 = 10 * 60_000;
/// A sign-in nobody finishes is ended after this long.
const SIGN_IN_LIMIT: Duration = Duration::from_secs(10 * 60);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Who Codex is signed in as.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// OpenAI's name of the plan: `plus`, `pro`, `free`, ….
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The ChatGPT workspace, when one is selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
}

/// One of the plan's windows.
#[derive(Debug, Clone, PartialEq)]
struct Window {
    key: String,
    label: String,
    pct: f64,
    resets_at: Option<i64>,
    /// The plan's own: another one is a single model's or feature's.
    own: bool,
}

/// The plan's windows, and whether one is used up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Limits {
    windows: Vec<Window>,
    /// OpenAI says the plan's own usage is over for now.
    pub reached: bool,
    /// Whether OpenAI lets the plan be used, by its own word, and when it said so
    /// (only a whole read has it).
    allowed: Option<(bool, i64)>,
    /// The turns it refused for that, whatever the windows said: they are a
    /// little behind. Gone once a turn ran again.
    refused: Vec<Refused>,
    read_at: i64,
    source: Option<PlanUsageSource>,
}

/// Turns refused as a limit was reached.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Refused {
    /// When the last one was, and how many there were in a row.
    at: i64,
    times: u32,
    /// When the window opens again that was as good as full then.
    #[serde(skip_serializing_if = "Option::is_none")]
    opens: Option<i64>,
    /// The model whose own limit it was; none: the plan's.
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
}

/// A window this full is the one a refused turn was for.
const NEARLY_FULL: f64 = 90.0;
/// With no such window, a refusal holds for this long, and twice as long each
/// time it is refused again: then it is tried again.
const REFUSED_FOR_MS: i64 = 15 * 60_000;
/// OpenAI's word that the plan may be used is believed this long after a refusal:
/// what it says at once may be from before.
const SETTLES_MS: i64 = 60_000;
/// Refusals further apart than this have nothing to do with each other.
const IN_A_ROW_MS: i64 = 6 * 60 * 60_000;

impl Refused {
    /// How long it holds when nothing says when there is room again.
    fn holds_for(&self) -> i64 {
        REFUSED_FOR_MS << self.times.saturating_sub(1).min(4)
    }
}

impl Limits {
    fn used_up(&self, now: i64) -> Option<Option<i64>> {
        self.full(now).or_else(|| self.refused(None, now))
    }

    /// [`Self::used_up`], for a conversation that runs with `model`: that may have
    /// a limit of its own.
    fn used_up_for(&self, model: Option<&str>, now: i64) -> Option<Option<i64>> {
        let own = || self.refused(Some(model?), now);
        self.used_up(now).or_else(own)
    }

    /// When there is room again in the windows that are as good as full (the
    /// plan's `own`, or the others): the first of them that opens. Is another one
    /// still full then, the next refusal says so.
    fn nearly_full(&self, own: bool) -> Option<i64> {
        let full = |w: &&Window| w.own == own && w.pct >= NEARLY_FULL;
        let all = self.windows.iter().filter(full);
        all.filter_map(|w| w.resets_at).min()
    }

    /// By the turns that were refused, for the plan or for `model`'s own limit.
    fn refused(&self, model: Option<&str>, now: i64) -> Option<Option<i64>> {
        let r = self.refused.iter().find(|r| r.model.as_deref() == model)?;
        // (Opened early, as OpenAI says itself of the plan. Refused again all the
        // same, it is not taken at its word before the refusal has held.)
        let open = |(yes, at): (bool, i64)| yes && at >= r.at + SETTLES_MS;
        let said = model.is_none() && self.allowed.is_some_and(open);
        if said && (r.times < 2 || now - r.at >= r.holds_for()) {
            return None;
        }
        match r.opens.or_else(|| self.nearly_full(model.is_none())) {
            Some(opens) => (opens > now).then_some(Some(opens)),
            None => (now - r.at < r.holds_for()).then_some(None),
        }
    }

    /// A turn with `model` was refused as a limit is reached: the plan's, unless
    /// only a single model's window is that full. (Several that ran as it was
    /// reached are refused one after the other: that is once.)
    fn note_refused(&mut self, model: Option<&str>, now: i64) {
        let plans = self.nearly_full(true);
        let models = self.nearly_full(false).filter(|_| plans.is_none());
        let its = model.filter(|_| models.is_some()).map(str::to_string);
        let of = |r: &Refused| r.model == its;
        let before = self
            .refused
            .iter()
            .find(|r| of(r) && now - r.at < IN_A_ROW_MS);
        let times = before.map_or(1, |r| match now - r.at < r.holds_for() {
            true => r.times,
            false => r.times + 1,
        });
        let again = Refused {
            at: now,
            times,
            opens: plans.or(models),
            model: its.clone(),
        };
        self.refused.retain(|r| r.model != its);
        self.refused.push(again);
    }

    /// A turn with `model` that began at `began` ran to its end: there is room.
    /// Whether that is news.
    fn note_ran(&mut self, model: Option<&str>, began: i64) -> bool {
        let before = self.refused.len();
        let others = |r: &Refused| r.model.is_some() && r.model.as_deref() != model;
        self.refused.retain(|r| r.at >= began || others(r));
        self.refused.len() != before
    }

    /// By what the windows say.
    fn full(&self, now: i64) -> Option<Option<i64>> {
        let full = || self.windows.iter().filter(|w| w.own && w.pct >= 100.0);
        let closed = full()
            .filter(|w| w.resets_at.is_none_or(|t| t > now))
            .max_by_key(|w| w.resets_at.unwrap_or(i64::MAX));
        match closed {
            Some(w) => Some(w.resets_at),
            // With a full window it was that one, which has opened again.
            None if !self.reached || full().next().is_some() => None,
            // Said a little before the window does; without one that is as good
            // as full (a workspace's own limit), until the next read says
            // otherwise.
            None => match self.nearly_full(true) {
                Some(opens) => (opens > now).then_some(Some(opens)),
                None => Some(None),
            },
        }
    }
}

/// How a sign-in stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignInState {
    /// The browser has the page; Codex waits for its answer.
    Waiting,
    Done,
    Failed,
    Cancelled,
}

/// A sign-in, as the desktop shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInView {
    pub state: SignInState,
    pub started_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct SignIn {
    /// Codex's id of it.
    id: String,
    /// The Codex process it waits in.
    process: u64,
    link: Link,
    view: SignInView,
}

/// What is known.
#[derive(Debug, Clone, Default)]
struct Known {
    /// `Some(None)`: nobody is signed in.
    account: Option<Option<Account>>,
    limits: Limits,
    /// The plan makes pictures.
    images: Option<bool>,
    read_at: i64,
    reading: bool,
    error: Option<String>,
    sign_in: Option<SignIn>,
}

/// The account as last read (`state.chatgpt.account`).
#[derive(Debug, Default)]
pub struct AccountState {
    known: Mutex<Known>,
    /// A read ended.
    read: tokio::sync::Notify,
}

impl AccountState {
    fn lock(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Who is signed in; `None` when nobody is, or it was not read yet.
    pub fn account(&self) -> Option<Account> {
        self.lock().account.clone().flatten()
    }

    /// It was read, and nobody is signed in.
    pub fn signed_out(&self) -> bool {
        matches!(self.lock().account, Some(None))
    }

    /// Something was read since the start.
    pub fn is_known(&self) -> bool {
        self.lock().account.is_some()
    }

    pub fn images(&self) -> Option<bool> {
        self.lock().images
    }

    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    pub fn is_reading(&self) -> bool {
        self.lock().reading
    }

    /// Codex must stay: a sign-in waits for the browser.
    pub fn is_signing_in(&self) -> bool {
        self.lock()
            .sign_in
            .as_ref()
            .is_some_and(|s| s.view.state == SignInState::Waiting)
    }

    pub fn sign_in(&self) -> Option<SignInView> {
        self.lock().sign_in.as_ref().map(|s| s.view.clone())
    }

    /// The plan's usage, in the shape Claude's has; `None` before a read.
    pub fn usage(&self) -> Option<PlanUsage> {
        let known = self.lock();
        known.account.as_ref()?.as_ref()?;
        let now = now_ms();
        let limits = &known.limits;
        Some(PlanUsage {
            available: !limits.windows.is_empty(),
            windows: limits
                .windows
                .iter()
                .map(|w| {
                    let over = w.resets_at.is_some_and(|t| t <= now);
                    PlanWindow {
                        key: w.key.clone(),
                        label: w.label.clone(),
                        pct: if over { 0.0 } else { w.pct },
                        resets_at: w.resets_at.filter(|_| !over),
                        severity: None,
                    }
                })
                .collect(),
            fetched_at: (limits.read_at > 0).then_some(limits.read_at),
            source: limits.source,
            refreshing: known.reading,
            ..PlanUsage::default()
        })
    }

    /// The plan is used up, and when it opens again, if it is. A single
    /// model's own window says nothing about the others.
    pub fn used_up(&self) -> Option<Option<i64>> {
        self.lock().limits.used_up(now_ms())
    }

    /// … or `model`'s own limit is reached.
    pub(super) fn used_up_for(&self, model: Option<&str>) -> Option<Option<i64>> {
        self.lock().limits.used_up_for(model, now_ms())
    }

    /// The models whose own limit is reached.
    pub fn models_used_up(&self) -> Vec<ModelUsedUp> {
        let (now, known) = (now_ms(), self.lock());
        let limits = &known.limits;
        let own = limits.refused.iter().filter_map(|r| r.model.clone());
        own.filter_map(|model| {
            let until = limits.refused(Some(&model), now)?;
            Some(ModelUsedUp { model, until })
        })
        .collect()
    }

    /// How full the plan is was read since the start.
    pub(super) fn says_room(&self) -> bool {
        self.lock().limits.read_at > 0
    }

    /// The refusals that hold, to be kept over a restart: the windows alone may
    /// say 99 % then.
    pub(super) fn refusals(&self) -> Vec<Refused> {
        self.lock().limits.refused.clone()
    }

    /// … as they were kept.
    pub(super) fn with_refusals(kept: Vec<Refused>) -> Self {
        let state = Self::default();
        state.lock().limits.refused = kept;
        state
    }

    /// Forget it all (ChatGPT turned off).
    pub fn clear(&self) {
        *self.lock() = Known::default();
    }
}

/// `account/read`'s answer: the ChatGPT account, `None` when nobody is
/// signed in with one.
fn parse_account(answer: &Value) -> Option<Account> {
    let account = answer.get("account")?;
    if account.get("type").and_then(Value::as_str) != Some("chatgpt") {
        return None;
    }
    let text = |key: &str| {
        account
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .map(str::to_string)
    };
    Some(Account {
        email: text("email"),
        plan: text("planType").filter(|p| p != "unknown"),
        workspace: text("workspaceName"),
    })
}

/// One limit's windows (`primary`, `secondary`). `codex` is the plan's own;
/// another one names itself.
fn windows_of(id: &str, limit: &Value) -> Vec<Window> {
    let own = id == "codex";
    let name = limit
        .get("limitName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 60)
        .unwrap_or(id);
    ["primary", "secondary"]
        .iter()
        .filter_map(|which| {
            let w = limit.get(which)?;
            let pct = w.get("usedPercent").and_then(Value::as_f64)?;
            let mins = w.get("windowDurationMins").and_then(Value::as_i64);
            // The same names Claude's windows have, so every screen that
            // shows a plan knows them.
            let (key, label) = match mins {
                Some(300) => ("five_hour".to_string(), "5 hours".to_string()),
                Some(10_080) => ("seven_day".into(), "Weekly".into()),
                Some(m) => (format!("window_{m}"), span(m)),
                None => ((*which).to_string(), "Plan".into()),
            };
            let resets_at = w
                .get("resetsAt")
                .and_then(Value::as_i64)
                .filter(|s| *s > 0)
                .map(|s| s.saturating_mul(1000));
            Some(Window {
                key: if own { key } else { format!("{id}_{key}") },
                label: if own {
                    label
                } else {
                    format!("{name} · {label}")
                },
                pct: (pct.clamp(0.0, 1000.0) * 10.0).round() / 10.0,
                resets_at,
                own,
            })
        })
        .collect()
}

fn span(mins: i64) -> String {
    match mins {
        m if m > 0 && m % 1440 == 0 => format!("{} days", m / 1440),
        m if m > 0 && m % 60 == 0 => format!("{} hours", m / 60),
        m => format!("{m} minutes"),
    }
}

fn is_reached(limit: &Value) -> bool {
    limit
        .get("rateLimitReachedType")
        .is_some_and(|v| !v.is_null())
        || limit.get("spendControlReached").and_then(Value::as_bool) == Some(true)
}

/// `account/rateLimits/read`'s answer.
fn parse_limits(answer: &Value, at: i64) -> Limits {
    let mut windows = Vec::new();
    let allowed = answer.get("ordinaryUsageAllowed").and_then(Value::as_bool);
    let mut reached = allowed == Some(false);
    let by_id = answer
        .get("rateLimitsByLimitId")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty());
    match by_id {
        Some(map) => {
            // The plan's own first, the others by name.
            let mut ids: Vec<_> = map.keys().filter(|id| id.len() <= 60).collect();
            ids.sort_by_key(|id| (id.as_str() != "codex", id.to_string()));
            for id in ids {
                windows.extend(windows_of(id, &map[id]));
                reached |= id == "codex" && is_reached(&map[id]);
            }
        }
        None => {
            let own = answer.get("rateLimits").unwrap_or(&Value::Null);
            windows = windows_of("codex", own);
            reached |= is_reached(own);
        }
    }
    Limits {
        windows,
        reached,
        allowed: allowed.map(|yes| (yes, at)),
        refused: Vec::new(),
        read_at: at,
        source: Some(PlanUsageSource::Live),
    }
}

/// `account/rateLimits/updated`: one limit's windows as a conversation saw
/// them, merged into what was read. What it leaves out stays. `true` when
/// something a person sees moved.
fn merge_limits(limits: &mut Limits, told: &Value, at: i64) -> bool {
    let Some(limit) = told.get("rateLimits") else {
        return false;
    };
    let id = limit
        .get("limitId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 60)
        .unwrap_or("codex");
    let before = (limits.windows.clone(), limits.reached);
    for w in windows_of(id, limit) {
        match limits.windows.iter_mut().find(|have| have.key == w.key) {
            Some(have) => *have = w,
            None => limits.windows.push(w),
        }
    }
    if id == "codex" {
        // Only what it says: an update without the field changes nothing.
        if is_reached(limit) {
            limits.reached = true;
        } else if limits.windows.iter().all(|w| !w.own || w.pct < 100.0) {
            limits.reached = false;
        }
    }
    limits.read_at = at;
    limits.source.get_or_insert(PlanUsageSource::Stream);
    before != (limits.windows.clone(), limits.reached)
}

/// Read the account and its limits now, or wait for a read that runs. Its
/// failure is kept for the view. In a task of its own: when who asked goes
/// away, it would stay *being read* for good.
pub async fn read(state: &AppState) {
    let account = &state.chatgpt.account;
    let ended = account.read.notified();
    let runs = std::mem::replace(&mut account.lock().reading, true);
    if runs {
        // (A read ends with its calls' own limits; this is for the turn of a
        // process that is gone.)
        let _ = tokio::time::timeout(READ_LIMIT, ended).await;
        return;
    }
    let state = state.clone();
    let _ = tokio::spawn(async move { read_now(&state).await }).await;
}

async fn read_now(state: &AppState) {
    super::publish(state, "status");
    let outcome = ask(state).await;
    {
        let mut known = state.chatgpt.account.lock();
        known.reading = false;
        known.read_at = now_ms();
        match outcome {
            Ok((account, limits, images)) => {
                known.error = None;
                // (Of the same person's plan what it refused still holds; before
                // the first read since the start it is taken for theirs.)
                let same = known.account.as_ref().is_none_or(|a| a == &account);
                let refused = std::mem::take(&mut known.limits.refused);
                let refused = if same { refused } else { Vec::new() };
                known.limits.refused.clone_from(&refused);
                known.limits = match limits {
                    Some(l) => Limits { refused, ..l },
                    // Kept for the same person when only the limits failed.
                    None if account.is_some() => std::mem::take(&mut known.limits),
                    None => Limits::default(),
                };
                known.images = images.or(known.images);
                known.account = Some(account);
            }
            Err(RpcError::Off) => *known = Known::default(),
            Err(e) => known.error = Some(e.to_string()),
        }
    }
    state.chatgpt.account.read.notify_waiters();
    super::publish(state, "status");
}

type Read = (Option<Account>, Option<Limits>, Option<bool>);

async fn ask(state: &AppState) -> Result<Read, RpcError> {
    let rpc = &state.chatgpt.rpc;
    let account = parse_account(&rpc.call(state, "account/read", json!({})).await?);
    if account.is_none() {
        return Ok((None, None, None));
    }
    let (limits, can) = tokio::join!(
        rpc.call(state, "account/rateLimits/read", json!({})),
        rpc.call(state, "modelProvider/capabilities/read", json!({})),
    );
    let limits = limits
        .map(|l| parse_limits(&l, now_ms()))
        .map_err(|e| tracing::debug!(error = %e, "ChatGPT's limits could not be read"))
        .ok();
    let images = can
        .ok()
        .and_then(|c| c.get("imageGeneration").and_then(Value::as_bool));
    Ok((account, limits, images))
}

/// Read it in the background when what is known is old.
pub fn refresh_if_old(state: &AppState) {
    refresh_if_older(state, FRESH_MS);
}

/// [`refresh_if_old`], for one who asks less of it than somebody looking.
pub fn refresh_if_older(state: &AppState, than_ms: i64) {
    let old = {
        let known = state.chatgpt.account.lock();
        !known.reading && now_ms() - known.read_at >= than_ms
    };
    if old && state.chatgpt.is_on() {
        let state = state.clone();
        tokio::spawn(async move { read(&state).await });
    }
}

/// A turn with `model` was refused as the plan is used up: known at once, and
/// read anew for when it opens again. Whoever waits for ChatGPT looks at it again.
pub(super) fn refused(state: &AppState, model: Option<&str>) {
    let account = &state.chatgpt.account;
    account.lock().limits.note_refused(model, now_ms());
    state.chatgpt.save_soon(state);
    refresh_if_older(state, 0);
    super::publish(state, "status");
    state.teams.nudge();
}

/// A turn with `model` that began at `began` ran to its end.
pub(super) fn ran(state: &AppState, model: Option<&str>, began: i64) {
    let news = state.chatgpt.account.lock().limits.note_ran(model, began);
    if news {
        state.chatgpt.save_soon(state);
        super::publish(state, "status");
    }
}

/// Somebody goes by it that the plan is used up: it may have been opened early,
/// which only a new look says.
pub(crate) fn look_again(state: &AppState) {
    if state.chatgpt.account.used_up().is_some() {
        refresh_if_older(state, LOOKS_AGAIN_MS);
    }
}

/// `account/…` from Codex.
pub fn told(state: &AppState, method: &str, params: &Value) {
    match method {
        "account/rateLimits/updated" => {
            let moved = {
                let mut known = state.chatgpt.account.lock();
                merge_limits(&mut known.limits, params, now_ms())
            };
            if moved {
                super::publish(state, "status");
            }
        }
        // Someone signed in or out: ask who it is now.
        "account/updated" => {
            let first = state.chatgpt.account.lock().account.is_none();
            if !first {
                let state = state.clone();
                tokio::spawn(async move { read(&state).await });
            }
        }
        "account/login/completed" => {
            let id = params.get("loginId").and_then(Value::as_str);
            let good = params.get("success").and_then(Value::as_bool) == Some(true);
            let error = params
                .get("error")
                .and_then(Value::as_str)
                .map(|e| e.chars().take(300).collect::<String>());
            let ended = end_sign_in(
                state,
                id,
                if good {
                    SignInState::Done
                } else {
                    SignInState::Failed
                },
                error,
            );
            if ended && good {
                let state = state.clone();
                tokio::spawn(async move { read(&state).await });
            }
        }
        _ => {}
    }
}

/// End the waiting sign-in (`id`: only that one). `false`: none waited.
fn end_sign_in(
    state: &AppState,
    id: Option<&str>,
    how: SignInState,
    error: Option<String>,
) -> bool {
    let ended = {
        let mut known = state.chatgpt.account.lock();
        match known.sign_in.as_mut() {
            Some(s) if s.view.state == SignInState::Waiting && id.is_none_or(|id| id == s.id) => {
                s.view.state = how;
                s.view.error = error;
                s.view.link = None;
                true
            }
            _ => false,
        }
    };
    if ended {
        super::publish(state, "status");
    }
    ended
}

/// A Codex process ended: so did a sign-in that waited in it.
pub fn ended(state: &AppState, process: u64, why: Option<&str>) {
    let known = state.chatgpt.account.lock().sign_in.clone();
    let Some(in_it) = known.filter(|s| s.process == process) else {
        return;
    };
    let error = why.map_or_else(
        || "Codex ended before the sign-in was finished.".to_string(),
        |w| format!("Codex ended before the sign-in was finished: {w}"),
    );
    end_sign_in(state, Some(&in_it.id), SignInState::Failed, Some(error));
}

/// Why a sign-in did not start, open or end.
#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error(transparent)]
    Codex(#[from] RpcError),
    #[error(transparent)]
    Browser(#[from] OpenError),
    #[error("Codex gave a sign-in link Mother Claude does not open.")]
    Link,
    #[error("No ChatGPT sign-in is running.")]
    NotRunning,
}

impl SignInError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Codex(e) => e.code(),
            Self::Browser(e) => e.code(),
            Self::Link => "sign_in_link",
            Self::NotRunning => "sign_in_not_running",
        }
    }
}

/// Start signing in, and open the page. One that waits already is opened
/// again.
pub async fn sign_in(state: &AppState) -> Result<SignInView, SignInError> {
    if state.chatgpt.account.is_signing_in() {
        return open(state, Browser::Default);
    }
    let (process, answer) = state
        .chatgpt
        .rpc
        .call_at(state, "account/login/start", json!({ "type": "chatgpt" }))
        .await?;
    let id = answer.get("loginId").and_then(Value::as_str).unwrap_or("");
    let link = answer
        .get("authUrl")
        .and_then(Value::as_str)
        .and_then(Link::parse_openai);
    let Some(link) = link.filter(|_| !id.is_empty()) else {
        cancel_at_codex(state, id).await;
        return Err(SignInError::Link);
    };
    let view = SignInView {
        state: SignInState::Waiting,
        started_at: now_ms(),
        link: Some(link.as_str().to_string()),
        error: None,
    };
    state.chatgpt.account.lock().sign_in = Some(SignIn {
        id: id.to_string(),
        process,
        link,
        view,
    });
    super::publish(state, "status");
    {
        let (state, id) = (state.clone(), id.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(SIGN_IN_LIMIT).await;
            let late = "The sign-in was not finished within 10 minutes.";
            if end_sign_in(&state, Some(&id), SignInState::Failed, Some(late.into())) {
                cancel_at_codex(&state, &id).await;
            }
        });
    }
    open(state, Browser::Default)
}

/// Open the waiting sign-in's page (again).
pub fn open(state: &AppState, browser: Browser) -> Result<SignInView, SignInError> {
    let (link, view) = {
        let known = state.chatgpt.account.lock();
        let waiting = known
            .sign_in
            .as_ref()
            .filter(|s| s.view.state == SignInState::Waiting)
            .ok_or(SignInError::NotRunning)?;
        (waiting.link.clone(), waiting.view.clone())
    };
    state.opener.open(browser, &link)?;
    Ok(view)
}

/// Stop the waiting sign-in.
pub async fn cancel(state: &AppState) -> Result<SignInView, SignInError> {
    let id = state
        .chatgpt
        .account
        .lock()
        .sign_in
        .as_ref()
        .map(|s| s.id.clone())
        .ok_or(SignInError::NotRunning)?;
    if !end_sign_in(state, Some(&id), SignInState::Cancelled, None) {
        return Err(SignInError::NotRunning);
    }
    cancel_at_codex(state, &id).await;
    state
        .chatgpt
        .account
        .sign_in()
        .ok_or(SignInError::NotRunning)
}

async fn cancel_at_codex(state: &AppState, id: &str) {
    if id.is_empty() || !state.chatgpt.rpc.is_running() {
        return;
    }
    let done = state
        .chatgpt
        .rpc
        .call(state, "account/login/cancel", json!({ "loginId": id }))
        .await;
    if let Err(e) = done {
        tracing::debug!(error = %e, "ChatGPT's sign-in could not be cancelled in Codex");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Codex 0.180 answered, without what is private.
    fn answer() -> Value {
        json!({
            "ordinaryUsageAllowed": true,
            "rateLimits": { "limitId": "codex" },
            "rateLimitsByLimitId": {
                "other_model": {
                    "limitId": "other_model", "limitName": "Other model",
                    "primary": { "usedPercent": 7, "windowDurationMins": 1440, "resetsAt": 1798045839 },
                    "secondary": null,
                },
                "codex": {
                    "limitId": "codex", "limitName": null,
                    "primary": { "usedPercent": 12.34, "windowDurationMins": 300, "resetsAt": 1798045839 },
                    "secondary": { "usedPercent": 4, "windowDurationMins": 10080, "resetsAt": 1798452825 },
                    "spendControlReached": false, "planType": "plus", "rateLimitReachedType": null,
                },
            },
        })
    }

    #[test]
    fn the_plans_own_windows_come_first_and_others_say_their_name() {
        let limits = parse_limits(&answer(), 1);
        let shown: Vec<_> = limits
            .windows
            .iter()
            .map(|w| (w.key.as_str(), w.label.as_str(), w.pct))
            .collect();
        assert_eq!(
            shown,
            [
                ("five_hour", "5 hours", 12.3),
                ("seven_day", "Weekly", 4.0),
                ("other_model_window_1440", "Other model · 1 days", 7.0),
            ]
        );
        assert_eq!(limits.windows[0].resets_at, Some(1_798_045_839_000));
        assert!(!limits.reached);
    }

    #[test]
    fn an_answer_without_the_map_still_shows_the_plan() {
        let limits = parse_limits(
            &json!({ "rateLimits": { "primary": { "usedPercent": 100, "windowDurationMins": 300 },
                                      "rateLimitReachedType": "rate_limit_reached" } }),
            1,
        );
        assert_eq!(limits.windows.len(), 1);
        assert!(limits.reached);
        assert_eq!(parse_limits(&json!({}), 1).windows.len(), 0);
        assert!(parse_limits(&json!({ "ordinaryUsageAllowed": false }), 1).reached);
    }

    #[test]
    fn an_update_moves_only_what_it_names() {
        let mut limits = parse_limits(&answer(), 1);
        let told = json!({ "rateLimits": { "limitId": "codex",
            "primary": { "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1798045839 },
            "secondary": null, "rateLimitReachedType": "rate_limit_reached" } });
        assert!(merge_limits(&mut limits, &told, 2));
        assert_eq!(limits.windows[0].pct, 100.0);
        assert_eq!(limits.windows[1].pct, 4.0);
        assert!(limits.reached);
        // The same again moves nothing.
        assert!(!merge_limits(&mut limits, &told, 3));
        // The window opened again.
        let told = json!({ "rateLimits": {
            "primary": { "usedPercent": 1, "windowDurationMins": 300, "resetsAt": 1798063839 } } });
        assert!(merge_limits(&mut limits, &told, 4));
        assert!(!limits.reached);
        assert!(!merge_limits(&mut limits, &json!({}), 5));
    }

    #[test]
    fn the_plan_is_used_up_only_by_its_own_windows_and_until_they_open_again() {
        let window = |pct: i64, mins: i64, at: i64| json!({ "usedPercent": pct, "windowDurationMins": mins, "resetsAt": at });
        let read = |own: Value, model: Value| {
            let by_id = json!({ "codex": own, "one_model": model });
            parse_limits(&json!({ "rateLimitsByLimitId": by_id }), 1)
        };
        // Another model's window is full: the plan is not.
        let open = json!({ "primary": window(40, 300, 1_000) });
        let full = json!({ "primary": window(100, 300, 1_000),
                           "rateLimitReachedType": "rate_limit_reached" });
        assert_eq!(read(open.clone(), full.clone()).used_up(5), None);
        // Its own is: until it opens again, whatever was said of it before.
        let limits = read(full, open);
        assert!(limits.reached);
        assert_eq!(limits.used_up(999_999), Some(Some(1_000_000)));
        assert_eq!(limits.used_up(1_000_000), None);
        // Said without a full window: nobody knows until when.
        let said = json!({ "primary": window(40, 300, 1_000), "spendControlReached": true });
        assert_eq!(read(said, json!({})).used_up(2_000_000), Some(None));
    }

    const MIN: i64 = 60_000;

    /// The plan's two windows this full (they open at 9,000 s and 90,000 s), and
    /// another model's day (at 50,000 s), read at one minute.
    fn full(five_hours: i64, week: i64, others: i64) -> Limits {
        let window = |pct: i64, mins: i64, at: i64| json!({ "usedPercent": pct, "windowDurationMins": mins, "resetsAt": at });
        let own = json!({ "primary": window(five_hours, 300, 9_000),
                          "secondary": window(week, 10_080, 90_000) });
        let other = json!({ "primary": window(others, 1440, 50_000) });
        let by_id = json!({ "codex": own, "one_model": other });
        parse_limits(&json!({ "rateLimitsByLimitId": by_id }), MIN)
    }

    /// OpenAI refuses a turn while the windows still say 99 %.
    #[test]
    fn a_refused_turn_says_that_the_plan_is_used_up() {
        let refused = |mut limits: Limits| {
            limits.note_refused(Some("m"), MIN);
            limits
        };
        assert_eq!(full(99, 52, 0).used_up(2 * MIN), None, "it says so itself");
        // Until the window opens that was as good as full then, whatever is
        // read of it since.
        let (until, week) = (Some(9_000_000), Some(90_000_000));
        let first = refused(full(99, 52, 0));
        assert_eq!(first.used_up(2 * MIN), Some(until));
        let read = |now: Limits| Limits {
            refused: first.refused.clone(),
            ..now
        };
        assert_eq!(read(full(100, 52, 0)).used_up(2 * MIN), Some(until));
        assert_eq!(read(full(3, 52, 0)).used_up(2 * MIN), Some(until));
        assert_eq!(read(full(3, 52, 0)).used_up(9_000_000), None);
        // Of two that are nearly full the first that opens: is it the other one,
        // the next refusal says so.
        let mut both = refused(full(95, 97, 0));
        assert_eq!(both.used_up(2 * MIN), Some(until));
        assert_eq!(both.used_up(9_000_000), None);
        both.windows[0].pct = 0.0;
        both.note_refused(Some("m"), 9_000_001);
        assert_eq!(both.used_up(9_000_002), Some(week));
        // OpenAI says so before its windows do.
        let says = Limits {
            reached: true,
            ..full(99, 52, 0)
        };
        assert_eq!(says.used_up(2 * MIN), Some(until));
        assert_eq!(says.used_up(9_000_000), None);
    }

    /// For a reason no window shows it is tried again, less and less often.
    #[test]
    fn a_refusal_nobody_can_explain_holds_longer_each_time() {
        let mut limits = full(40, 52, 0);
        let mut at = MIN;
        for minutes in [15, 30, 60, 120, 240, 240] {
            limits.note_refused(None, at);
            let over = at + minutes * MIN;
            assert_eq!(limits.used_up(over - 1), Some(None), "{minutes}");
            assert_eq!(limits.used_up(over), None, "{minutes}");
            at = over;
        }
        // Long after the last one it is another matter.
        limits.note_refused(None, at + IN_A_ROW_MS);
        assert_eq!(limits.refused[0].times, 1);
        // Several that ran as the plan ended are refused once.
        let mut limits = full(40, 52, 0);
        for at in [MIN, MIN + 5, 3 * MIN] {
            limits.note_refused(None, at);
        }
        assert_eq!(limits.used_up(3 * MIN + REFUSED_FOR_MS), None);
    }

    #[test]
    fn a_turn_that_ran_or_openais_own_word_ends_a_refusal() {
        let refused = |times: u32| {
            let mut limits = full(99, 52, 0);
            // (Each once the one before it held no more.)
            for n in (0..i64::from(times)).rev() {
                limits.note_refused(None, 10 * MIN - n * REFUSED_FOR_MS);
            }
            limits
        };
        // One that began after it: another one's may have begun before.
        let mut limits = refused(1);
        assert!(!limits.note_ran(None, 9 * MIN));
        assert!(limits.used_up(11 * MIN).is_some());
        assert!(limits.note_ran(None, 10 * MIN + 1));
        assert_eq!(limits.used_up(11 * MIN), None);
        // Opened early, as a read says that is not from before.
        let says = |times: u32, yes: bool, at: i64| Limits {
            allowed: Some((yes, at)),
            ..refused(times)
        };
        assert!(says(1, true, 10 * MIN + 1).used_up(12 * MIN).is_some());
        assert!(says(1, false, 11 * MIN).used_up(12 * MIN).is_some());
        assert_eq!(says(1, true, 11 * MIN).used_up(12 * MIN), None);
        // Refused again all the same, that is not believed at once any more.
        assert!(says(2, true, 11 * MIN).used_up(39 * MIN).is_some());
        assert_eq!(says(2, true, 11 * MIN).used_up(40 * MIN), None);
    }

    #[test]
    fn a_models_own_limit_is_not_the_plans() {
        let mut limits = full(40, 52, 99);
        limits.note_refused(Some("small"), MIN);
        let used_up = |l: &Limits, model: &str| l.used_up_for(Some(model), 2 * MIN);
        assert_eq!(limits.used_up(2 * MIN), None);
        assert_eq!(used_up(&limits, "large"), None);
        assert_eq!(used_up(&limits, "small"), Some(Some(50_000_000)));
        // Nor does it open as the plan may be used: that is said of the others.
        limits.allowed = Some((true, 5 * MIN));
        assert!(limits.used_up_for(Some("small"), 6 * MIN).is_some());
        // Another model's turn says nothing about it; its own does.
        assert!(!limits.note_ran(Some("large"), 3 * MIN));
        assert!(limits.note_ran(Some("small"), 3 * MIN));
        // Nearly full itself, it is the plan.
        let mut limits = full(95, 52, 99);
        limits.note_refused(Some("small"), MIN);
        assert!(limits.used_up(2 * MIN).is_some() && used_up(&limits, "large").is_some());
    }

    #[test]
    fn refusals_are_kept_over_a_restart_as_they_were() {
        let mut limits = full(99, 52, 0);
        limits.note_refused(Some("m"), now_ms());
        let kept = serde_json::to_value(&limits.refused).unwrap();
        let state = AccountState::with_refusals(serde_json::from_value(kept).unwrap());
        assert_eq!(state.refusals(), limits.refused);
        assert!(!state.says_room(), "it was not read yet");
    }

    #[test]
    fn only_a_chatgpt_account_counts() {
        let a = parse_account(&json!({ "account": { "type": "chatgpt", "email": "a@b.c",
            "planType": "plus", "workspaceName": null } }))
        .unwrap();
        assert_eq!(a.plan.as_deref(), Some("plus"));
        assert_eq!(a.email.as_deref(), Some("a@b.c"));
        for other in [
            json!({ "account": null, "requiresOpenaiAuth": true }),
            json!({ "account": { "type": "apiKey" } }),
            json!({}),
        ] {
            assert_eq!(parse_account(&other), None);
        }
        let unknown = json!({ "account": { "type": "chatgpt", "planType": "unknown" } });
        assert_eq!(parse_account(&unknown).unwrap().plan, None);
    }
}
