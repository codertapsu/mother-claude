//! Speaking to Codex (`codex app-server`): one child for the whole computer,
//! JSON lines over its own pipe, `initialize` first.
//!
//! * **Started by the first call**, never by looking at it, and ended when
//!   nothing has needed it for [`IDLE`]: closing its input is how it is asked
//!   to end. Codex lets one process write a conversation, so ending ours is
//!   what gives a conversation back to the ChatGPT app.
//! * **One reader** takes everything it says in order: answers wake their
//!   call, what it tells and asks goes to [`super::told`] and
//!   [`super::asked`]. Neither may wait for a call of this module (the
//!   reader that would bring its answer waits for them): they start a task.
//! * **Each call belongs to its process.** When that one ends, its calls
//!   fail with its last words; the next call starts another. What a
//!   conversation is open in is that process ([`Rpc::call_at`],
//!   [`Rpc::call_in`]), and what it tells, asks and leaves behind is told
//!   with its number: an old one may still be ending while a new one runs.
//! * **Nothing is left half done** when whoever asked goes away (a closed
//!   page drops its request): a start and each line written are tasks of
//!   their own.
//!
//! What Codex says is never logged: it carries conversations.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{oneshot, Mutex as AsyncMutex, Notify};

use super::install::{Install, Place};
use crate::state::AppState;

/// How long it may take to start and answer `initialize`.
const START_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// It ends once nothing has needed it for this long.
pub const IDLE: Duration = Duration::from_secs(90);
/// How often that is looked at.
const IDLE_CHECK: Duration = Duration::from_secs(15);
/// How long it may take to end once its input is closed.
const END_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest line taken (a generated picture comes inline, as base64).
const LINE_MAX: usize = 128 * 1024 * 1024;
/// Its last lines on stderr are kept, to say why it ended.
const STDERR_LINES: usize = 40;
const STDERR_LINE_MAX: usize = 400;

/// What it need not tell us about.
const NOT_TOLD: [&str; 6] = [
    "turn/moderationMetadata",
    "remoteControl/status/changed",
    "thread/readState/changed",
    "skills/changed",
    "app/list/updated",
    "hook/started",
];

/// Why a call has no answer.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RpcError {
    /// *Use ChatGPT in Mother Claude* is off (or this is no desktop).
    #[error("ChatGPT is turned off in Mother Claude.")]
    Off,
    /// No Codex that can be used, and why.
    #[error("{0}")]
    Unavailable(String),
    #[error("Codex did not start: {0}")]
    Start(String),
    #[error("Codex ended while it worked on this{}", .0.as_deref().map(|w| format!(": {w}")).unwrap_or_else(|| ".".into()))]
    Gone(Option<String>),
    #[error("Codex did not answer in time.")]
    Timeout,
    /// Its own answer: no.
    #[error("{message}")]
    Refused { code: i64, message: String },
}

impl RpcError {
    /// The API's error code for it.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Off => "chatgpt_off",
            Self::Unavailable(_) => "chatgpt_unavailable",
            Self::Start(_) | Self::Gone(_) => "chatgpt_stopped",
            Self::Timeout => "chatgpt_timeout",
            Self::Refused { .. } => "chatgpt_refused",
        }
    }
}

/// A question Codex waits for an answer to, and which process asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    generation: u64,
    id: Value,
}

impl Asked {
    /// The process that asked.
    pub(super) fn process(&self) -> u64 {
        self.generation
    }

    /// It is the question `id` of `process`.
    pub(super) fn is(&self, process: u64, id: &Value) -> bool {
        self.generation == process && &self.id == id
    }
}

type Answer = Result<Value, RpcError>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// One Codex process.
struct Running {
    generation: u64,
    pid: Option<u32>,
    /// `None` once it was asked to end.
    stdin: AsyncMutex<Option<ChildStdin>>,
    /// The calls it has not answered.
    waiting: Mutex<HashMap<u64, oneshot::Sender<Answer>>>,
    alive: AtomicBool,
    last_used: AtomicI64,
    stderr: Mutex<VecDeque<String>>,
    /// Ended (its output closed and the process reaped).
    done: Notify,
    ended: AtomicBool,
    kill: Notify,
    /// The folder it keeps its data in (`initialize`: `codexHome`).
    home: Mutex<Option<PathBuf>>,
}

impl Running {
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn touch(&self) {
        self.last_used.store(now_ms(), Ordering::SeqCst);
    }

    /// Write one message. In a task of its own: a caller that goes away in
    /// the middle of it would leave half a line in the pipe, and the next
    /// one would be read as its end.
    async fn write(self: &Arc<Self>, message: &Value) -> Result<(), RpcError> {
        let mut line =
            serde_json::to_vec(message).map_err(|e| RpcError::Unavailable(e.to_string()))?;
        line.push(b'\n');
        let this = self.clone();
        let written = tokio::spawn(async move {
            let mut stdin = this.stdin.lock().await;
            match stdin.as_mut() {
                Some(pipe) => pipe.write_all(&line).await.is_ok() && pipe.flush().await.is_ok(),
                None => false,
            }
        });
        match written.await {
            Ok(true) => Ok(()),
            _ => Err(RpcError::Gone(self.last_words())),
        }
    }

    /// The last thing it said on stderr that reads like an error, else its
    /// last line there.
    fn last_words(&self) -> Option<String> {
        let tail = lock(&self.stderr);
        tail.iter()
            .rev()
            .find(|l| l.contains("Error:") || l.contains("error:"))
            .or_else(|| tail.back())
            .cloned()
    }

    fn fail_waiting(&self) {
        let waiting = std::mem::take(&mut *lock(&self.waiting));
        if waiting.is_empty() {
            return;
        }
        let why = RpcError::Gone(self.last_words());
        for (_, tx) in waiting {
            let _ = tx.send(Err(why.clone()));
        }
    }

    async fn call(
        self: &Arc<Self>,
        id: u64,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, RpcError> {
        let (tx, rx) = oneshot::channel();
        lock(&self.waiting).insert(id, tx);
        // Asked after it went in: an end in between has failed it already.
        if !self.alive() {
            self.fail_waiting();
        }
        self.touch();
        let sent = self
            .write(&json!({ "id": id, "method": method, "params": params }))
            .await;
        if let Err(e) = sent {
            lock(&self.waiting).remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(RpcError::Gone(self.last_words())),
            Err(_) => {
                lock(&self.waiting).remove(&id);
                Err(RpcError::Timeout)
            }
        }
    }

    /// Ask it to end (its input closes), and see to it.
    async fn close(&self) {
        self.stdin.lock().await.take();
        let ended = self.done.notified();
        tokio::pin!(ended);
        ended.as_mut().enable();
        if self.ended.load(Ordering::SeqCst) {
            return;
        }
        if tokio::time::timeout(END_TIMEOUT, ended).await.is_err() {
            self.kill.notify_one();
        }
    }
}

/// The connection: the running process, if one runs.
#[derive(Default)]
pub struct Rpc {
    running: AsyncMutex<Option<Arc<Running>>>,
    /// The same, for what must not wait for a start.
    current: Mutex<Option<Arc<Running>>>,
    ids: AtomicU64,
    generations: AtomicU64,
}

impl std::fmt::Debug for Rpc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rpc")
            .field("running", &self.is_running())
            .finish_non_exhaustive()
    }
}

impl Rpc {
    pub fn is_running(&self) -> bool {
        lock(&self.current).as_ref().is_some_and(|r| r.alive())
    }

    /// The process that runs now.
    pub fn pid(&self) -> Option<u32> {
        lock(&self.current)
            .as_ref()
            .filter(|r| r.alive())
            .and_then(|r| r.pid)
    }

    /// Which process runs now.
    pub fn process(&self) -> Option<u64> {
        lock(&self.current)
            .as_ref()
            .filter(|r| r.alive())
            .map(|r| r.generation)
    }

    /// The folder Codex keeps its data in, as the running one said.
    pub fn home(&self) -> Option<PathBuf> {
        lock(&self.current)
            .as_ref()
            .and_then(|r| lock(&r.home).clone())
    }

    /// Ask Codex, starting it when none runs.
    pub async fn call(
        &self,
        state: &AppState,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        self.call_within(state, method, params, CALL_TIMEOUT).await
    }

    /// [`Rpc::call`] with its own limit.
    pub async fn call_within(
        &self,
        state: &AppState,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, RpcError> {
        let running = self.ensure(state).await?;
        running.call(self.next_id(), method, params, limit).await
    }

    /// [`Rpc::call`], and which process answered.
    pub async fn call_at(
        &self,
        state: &AppState,
        method: &str,
        params: Value,
    ) -> Result<(u64, Value), RpcError> {
        let running = self.ensure(state).await?;
        let answer = running
            .call(self.next_id(), method, params, CALL_TIMEOUT)
            .await?;
        Ok((running.generation, answer))
    }

    /// Ask `process`, which has the conversation open. [`RpcError::Gone`]
    /// when another runs by now, or none.
    pub async fn call_in(
        &self,
        process: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let running = lock(&self.current)
            .clone()
            .filter(|r| r.alive() && r.generation == process)
            .ok_or(RpcError::Gone(None))?;
        running
            .call(self.next_id(), method, params, CALL_TIMEOUT)
            .await
    }

    /// Answer a question it asked. `false`: the process that asked has ended.
    pub async fn answer(&self, asked: &Asked, result: Value) -> bool {
        self.reply(asked, json!({ "id": asked.id, "result": result }))
            .await
    }

    /// Refuse a question it asked.
    pub async fn refuse(&self, asked: &Asked, message: &str) -> bool {
        self.reply(
            asked,
            json!({ "id": asked.id, "error": { "code": -32601, "message": message } }),
        )
        .await
    }

    async fn reply(&self, asked: &Asked, message: Value) -> bool {
        let running = lock(&self.current)
            .clone()
            .filter(|r| r.generation == asked.generation);
        match running {
            Some(r) => {
                r.touch();
                r.write(&message).await.is_ok()
            }
            None => false,
        }
    }

    /// End it, if one runs.
    pub async fn stop(&self) {
        let running = self.running.lock().await.take();
        if let Some(r) = running {
            r.close().await;
        }
    }

    fn next_id(&self) -> u64 {
        self.ids.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The running process, or a new one. A type of its own: what the reader
    /// of a process does can ask for one again.
    fn ensure<'a>(&'a self, state: &'a AppState) -> BoxFuture<'a, Result<Arc<Running>, RpcError>> {
        Box::pin(async move {
            if let Some(r) = self.running.lock().await.as_ref().filter(|r| r.alive()) {
                return Ok(r.clone());
            }
            // In a task of its own: a caller that goes away meanwhile would
            // leave a Codex that nobody looks after, and that never ends.
            let state = state.clone();
            let started = tokio::spawn(async move {
                let rpc = &state.chatgpt.rpc;
                let mut slot = rpc.running.lock().await;
                if let Some(r) = slot.as_ref().filter(|r| r.alive()) {
                    return Ok(r.clone());
                }
                slot.take();
                let install = state.chatgpt.usable().await?;
                let running = rpc.start(&state, &install).await?;
                *slot = Some(running.clone());
                Ok(running)
            });
            started
                .await
                .unwrap_or_else(|e| Err(RpcError::Start(e.to_string())))
        })
    }

    async fn start(&self, state: &AppState, install: &Install) -> Result<Arc<Running>, RpcError> {
        let folder = work_folder(state);
        let mut child = command(install, &folder)
            .spawn()
            .map_err(|e| RpcError::Start(e.to_string()))?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            return Err(RpcError::Start("it has no pipes".into()));
        };
        let running = Arc::new(Running {
            generation: self.generations.fetch_add(1, Ordering::Relaxed),
            pid: child.id(),
            stdin: AsyncMutex::new(Some(stdin)),
            waiting: Mutex::default(),
            alive: AtomicBool::new(true),
            last_used: AtomicI64::new(now_ms()),
            stderr: Mutex::default(),
            done: Notify::new(),
            ended: AtomicBool::new(false),
            kill: Notify::new(),
            home: Mutex::default(),
        });
        *lock(&self.current) = Some(running.clone());

        let said = {
            let running = running.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr);
                let mut line = Vec::new();
                while let Ok(true) = next_line(&mut lines, &mut line, 64 * 1024).await {
                    let text = plain(&String::from_utf8_lossy(&line));
                    if text.is_empty() {
                        continue;
                    }
                    let mut tail = lock(&running.stderr);
                    if tail.len() == STDERR_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(text);
                }
            })
        };
        {
            let (state, running) = (state.clone(), running.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::with_capacity(256 * 1024, stdout);
                let mut line = Vec::new();
                while let Ok(true) = next_line(&mut reader, &mut line, LINE_MAX).await {
                    if line.is_empty() {
                        continue;
                    }
                    match serde_json::from_slice::<Value>(&line) {
                        Ok(message) => take(&state, &running, message).await,
                        Err(e) => tracing::warn!(error = %e, "Codex wrote a line that is not JSON"),
                    }
                }
                running.alive.store(false, Ordering::SeqCst);
                // Its last words may still be on their way.
                let _ = tokio::time::timeout(Duration::from_millis(1500), said).await;
                running.fail_waiting();
                state.chatgpt.rpc.forget(&running);
                super::ended(&state, running.generation, running.last_words()).await;
            });
        }
        {
            let running = running.clone();
            tokio::spawn(async move {
                let status = tokio::select! {
                    s = child.wait() => s,
                    () = running.kill.notified() => {
                        let _ = child.start_kill();
                        child.wait().await
                    }
                };
                tracing::info!(status = ?status.ok().and_then(|s| s.code()), "Codex ended");
                running.ended.store(true, Ordering::SeqCst);
                running.done.notify_waiters();
            });
        }

        let hello = running
            .call(self.next_id(), "initialize", hello(), START_TIMEOUT)
            .await;
        let hello = match hello {
            Ok(h) => h,
            Err(e) => {
                running.kill.notify_one();
                self.forget(&running);
                return Err(RpcError::Start(match e {
                    RpcError::Gone(Some(why)) => why,
                    RpcError::Gone(None) => "it ended at once".into(),
                    RpcError::Timeout => "it did not answer".into(),
                    other => other.to_string(),
                }));
            }
        };
        *lock(&running.home) = hello
            .get("codexHome")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        running.write(&json!({ "method": "initialized" })).await?;
        tracing::info!(version = %install.version, "Codex started");
        self.end_when_idle(state, &running);
        Ok(running)
    }

    /// It is not the current one any more.
    fn forget(&self, running: &Arc<Running>) {
        let mut current = lock(&self.current);
        if current.as_ref().is_some_and(|r| Arc::ptr_eq(r, running)) {
            current.take();
        }
    }

    /// End this process once nothing has needed it for a while.
    fn end_when_idle(&self, state: &AppState, running: &Arc<Running>) {
        let (state, running) = (Arc::downgrade(state), Arc::downgrade(running));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(IDLE_CHECK).await;
                let (Some(state), Some(running)) = (state.upgrade(), running.upgrade()) else {
                    return;
                };
                if !running.alive() {
                    return;
                }
                if state.chatgpt.is_needed() || !lock(&running.waiting).is_empty() {
                    running.touch();
                    continue;
                }
                let idle = now_ms() - running.last_used.load(Ordering::SeqCst);
                if idle >= IDLE.as_millis() as i64 {
                    // Under the start's lock, so a call that starts now finds
                    // no process rather than one that ends.
                    let mut slot = state.chatgpt.rpc.running.lock().await;
                    if slot.as_ref().is_some_and(|r| Arc::ptr_eq(r, &running)) {
                        slot.take();
                    }
                    drop(slot);
                    running.close().await;
                    return;
                }
            }
        });
    }
}

/// What we say first.
fn hello() -> Value {
    json!({
        "clientInfo": {
            "name": "mother_claude",
            "title": "Mother Claude",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "capabilities": {
            "experimentalApi": true,
            "requestAttestation": false,
            "optOutNotificationMethods": NOT_TOLD,
        },
    })
}

/// `codex app-server`, as Mother Claude starts it: only a ChatGPT sign-in
/// counts (never an API key saved in Codex), kept where the ChatGPT app
/// keeps it when it is that app's own copy.
fn command(install: &Install, folder: &Path) -> tokio::process::Command {
    let mut cmd = crate::proc::command(&install.program);
    super::scrub(&mut cmd);
    cmd.args(["app-server", "--forced-login-method", "chatgpt"]);
    if install.place == Place::App {
        cmd.args(["--enable", "secret_auth_storage"]);
    }
    // A conversation let go here is free for the ChatGPT app at once (Codex
    // keeps it half an hour otherwise).
    cmd.args(["-c", "thread_unload_delay_secs=2"]);
    cmd.current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

/// Where it runs: a folder without a project's settings. Each conversation
/// has its own folder.
fn work_folder(state: &AppState) -> PathBuf {
    state
        .auth
        .config_dir
        .clone()
        .filter(|d| d.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

/// One message of it.
async fn take(state: &AppState, running: &Arc<Running>, mut message: Value) {
    running.touch();
    let id = message.get("id").cloned().filter(|v| !v.is_null());
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_string);
    let params = |m: &mut Value| m.get_mut("params").map(Value::take).unwrap_or(Value::Null);
    match (id, method) {
        (Some(id), None) => {
            let Some(tx) = id
                .as_u64()
                .and_then(|id| lock(&running.waiting).remove(&id))
            else {
                return;
            };
            let _ = tx.send(match message.get_mut("error").map(Value::take) {
                Some(e) => Err(RpcError::Refused {
                    code: e.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: e
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Codex refused.")
                        .to_string(),
                }),
                None => Ok(message
                    .get_mut("result")
                    .map(Value::take)
                    .unwrap_or(Value::Null)),
            });
        }
        (Some(id), Some(method)) => {
            let asked = Asked {
                generation: running.generation,
                id,
            };
            super::asked(state, asked, &method, params(&mut message)).await;
        }
        (None, Some(method)) => {
            super::told(state, running.generation, &method, params(&mut message)).await;
        }
        (None, None) => {}
    }
}

/// The next line into `line`, without its end; `false` when there is none.
/// One longer than `max` is passed over (`line` stays empty).
async fn next_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    line: &mut Vec<u8>,
    max: usize,
) -> std::io::Result<bool> {
    line.clear();
    let mut any = false;
    let mut too_long = false;
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return Ok(any);
        }
        any = true;
        let end = chunk.iter().position(|b| *b == b'\n');
        let part = &chunk[..end.unwrap_or(chunk.len())];
        if too_long || line.len() + part.len() > max {
            too_long = true;
            line.clear();
        } else {
            line.extend_from_slice(part);
        }
        let used = end.map_or(chunk.len(), |i| i + 1);
        reader.consume(used);
        if end.is_some() {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return Ok(true);
        }
    }
}

/// A stderr line without its colours, cut to a length worth keeping.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // `ESC [ … letter`
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out.trim().chars().take(STDERR_LINE_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn lines_of(text: &[u8], max: usize) -> Vec<String> {
        let mut reader = BufReader::with_capacity(4, text);
        let (mut line, mut out) = (Vec::new(), Vec::new());
        while next_line(&mut reader, &mut line, max).await.unwrap() {
            out.push(String::from_utf8(line.clone()).unwrap());
        }
        out
    }

    #[tokio::test]
    async fn lines_come_whole_and_one_too_long_is_passed_over() {
        assert_eq!(
            lines_of(b"first\r\nsecond line\n\nlast", 100).await,
            ["first", "second line", "", "last"]
        );
        assert_eq!(
            lines_of(b"ok\n12345678901234\nafter\n", 10).await,
            ["ok", "", "after"]
        );
        assert!(lines_of(b"", 10).await.is_empty());
    }

    #[test]
    fn stderr_lines_lose_their_colours() {
        assert_eq!(
            plain("\u{1b}[31mError\u{1b}[0m: no sign-in\u{7}"),
            "Error: no sign-in"
        );
        assert_eq!(plain(&"x".repeat(1000)).len(), STDERR_LINE_MAX);
    }

    #[test]
    fn only_the_apps_own_copy_reads_the_apps_store() {
        let install = |place| Install {
            place,
            program: PathBuf::from("/codex"),
            version: "0.180.0".into(),
        };
        let args = |place| {
            command(&install(place), Path::new("/"))
                .as_std()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let same = ["app-server", "--forced-login-method", "chatgpt"];
        let quick = ["-c", "thread_unload_delay_secs=2"];
        assert_eq!(args(Place::Command), [&same[..], &quick].concat());
        assert_eq!(
            args(Place::App),
            [&same[..], &["--enable", "secret_auth_storage"], &quick].concat()
        );
    }

    #[test]
    fn an_error_says_what_happened() {
        assert_eq!(
            RpcError::Gone(None).to_string(),
            "Codex ended while it worked on this."
        );
        assert_eq!(
            RpcError::Gone(Some("out of memory".into())).to_string(),
            "Codex ended while it worked on this: out of memory"
        );
    }
}
