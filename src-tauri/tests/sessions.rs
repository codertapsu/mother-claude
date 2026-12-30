//! Sessions working together (docs/MCP.md "Sessions working together"): a
//! session reads, messages, asks and continues another through Mother
//! Claude's `session_*` tools — here, against a FAKE `claude`
//! (`tests/fixtures/fake-claude.py`, selected with `MOTHER_CLAUDE_CLI`),
//! and on another computer: two app states in one process, each with its
//! own data dir, Claude home and iroh endpoint, paired over real QUIC (the
//! `tests/work.rs` harness). Approvals are answered as a dashboard answers
//! them (`pending::respond`). Nothing touches `~/.claude` or
//! `~/.claude.json` (`CLAUDE_CONFIG_DIR` is set) or runs the real CLI.

// Tests start their programs directly; the app's own code goes through
// `proc`, which keeps console windows from flashing up on Windows.
#![allow(clippy::disallowed_methods)]
#![cfg(unix)]

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::claude::model::{PendingItem, PendingSource, RuleScope};
use mother_claude_lib::claude::owned::{self, Caller, SpawnRequest};
use mother_claude_lib::claude::{encode_cwd, ClaudeHome};
use mother_claude_lib::machines;
use mother_claude_lib::mcp::{self, ToolCtx};
use mother_claude_lib::pending::{self, Decision, Remember};
use mother_claude_lib::server::context::{ClientContext, Principal};
use mother_claude_lib::server::{self, auth::Auth, monitor};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};
use tempfile::TempDir;

/// The process-wide part, once: the fake CLI, and with `CLAUDE_CONFIG_DIR`
/// set, a test home's `.claude.json` is inside it, never the user's own.
fn setup() {
    static ONCE: OnceLock<PathBuf> = OnceLock::new();
    ONCE.get_or_init(|| {
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-claude.py");
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755));
        }
        std::env::set_var("MOTHER_CLAUDE_CLI", &fake);
        std::env::remove_var("MOTHER_CLAUDE_SIDECAR");
        let dir = kept::tempdir().unwrap().keep();
        std::env::set_var("CLAUDE_CONFIG_DIR", dir.join("unused-config"));
        dir
    });
}

/// The asking session (owned, as an owned session names itself to `/mcp`).
const SID: &str = "a0ee0000-1111-4222-8333-444455556666";

const DESKTOP: Caller = Caller {
    may_dangerous: true,
    desktop: true,
};

fn desktop() -> ClientContext {
    let mut c = ClientContext::unknown();
    c.principal = Principal::Desktop;
    c
}

fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn read_log(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("fake-claude.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// The texts of the user messages the fake read in `dir`.
fn received_texts(dir: &Path) -> Vec<String> {
    read_log(dir)
        .into_iter()
        .filter_map(|l| l.get("in").cloned())
        .filter(|m| m["type"] == "user")
        .filter_map(|m| {
            m["message"]["content"][0]["text"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

async fn wait_for<F: FnMut() -> bool>(what: &str, mut f: F) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn turn_done(st: &AppState, id: &str) {
    wait_for("the turn to end", || {
        owned::live_state(st, id).is_some_and(|l| l.started && !l.turn_active)
    })
    .await;
}

/// A transcript Claude Code would have written for `id` in `cwd`.
fn transcript(home: &Path, cwd: &str, id: &str, prompt: &str, answer: &str) {
    let dir = home.join("projects").join(encode_cwd(cwd));
    std::fs::create_dir_all(&dir).unwrap();
    let text = turn(cwd, id, 1, now() - 60_000, prompt, answer);
    std::fs::write(dir.join(format!("{id}.jsonl")), text).unwrap();
}

/// The lines of a turn (its number: `n`) as Claude Code writes them.
fn turn(cwd: &str, id: &str, n: u32, at: i64, prompt: &str, answer: &str) -> String {
    let lines = [
        json!({"type":"user","uuid":format!("u-{n}"),"timestamp":iso(at),"cwd":cwd,"sessionId":id,
               "message":{"role":"user","content":prompt}}),
        json!({"type":"assistant","uuid":format!("a-{n}"),"timestamp":iso(at+1000),"cwd":cwd,
               "sessionId":id,
               "message":{"id":format!("msg_{n}"),"model":"claude-haiku-4-5","role":"assistant",
                          "content":[{"type":"text","text":answer}],
                          "usage":{"input_tokens":10,"output_tokens":5}}}),
    ];
    lines.iter().map(|l| l.to_string() + "\n").collect()
}

/// The session card waiting on the asking session.
async fn card(st: &AppState) -> PendingItem {
    let mut found = None;
    wait_for("a session card", || {
        found = st
            .pending
            .list(SID)
            .into_iter()
            .find(|i| i.source == PendingSource::Session);
        found.is_some()
    })
    .await;
    found.unwrap()
}

/// The answers a session got by itself (`dir`: the folder it works in).
fn answers(dir: &Path) -> Vec<String> {
    let mut got = received_texts(dir);
    got.retain(|t| t.starts_with("[Answer from the "));
    got
}

async fn allow(st: &AppState, item: &PendingItem, remember: Option<RuleScope>) {
    let d = Decision {
        remember: remember.map(|scope| Remember {
            scope,
            patterns: Vec::new(),
            never: false,
        }),
        ..Decision::allow()
    };
    pending::respond(st, SID, &item.id, d, &desktop())
        .await
        .unwrap();
}

/// A tool call of the asking session, running on its own.
fn tool(
    st: &AppState,
    cwd: &str,
    name: &'static str,
    args: Value,
) -> tokio::task::JoinHandle<Value> {
    tool_of(st, SID, cwd, name, args)
}

/// One of session `id`.
fn tool_of(
    st: &AppState,
    id: &str,
    cwd: &str,
    name: &'static str,
    args: Value,
) -> tokio::task::JoinHandle<Value> {
    let ctx = ToolCtx {
        state: st.clone(),
        caller: mcp::Caller {
            session_id: Some(id.into()),
            cwd: Some(cwd.into()),
            owned: true,
            ..Default::default()
        },
    };
    tokio::spawn(async move {
        let out = mcp::registry().call(name, ctx, args).await.unwrap();
        serde_json::to_value(out).unwrap()
    })
}

fn text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

// ─── on this computer ──────────────────────────────────────────────────────────

struct Here {
    st: AppState,
    home: TempDir,
    /// The asking session's folder, and the other session's.
    a: TempDir,
    b: TempDir,
}

impl Here {
    async fn new() -> Self {
        setup();
        let home = kept::tempdir().unwrap();
        // A home with a roster (`sessions/`): a fresh transcript alone is
        // not a running session.
        std::fs::create_dir_all(home.path().join("sessions")).unwrap();
        let st = Inner::new(
            ClaudeHome::with_base(home.path()),
            ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            Auth::ephemeral(),
        );
        let a = kept::tempdir().unwrap();
        let b = kept::tempdir().unwrap();
        st.mark_owned(SID, &a.path().to_string_lossy(), 1).await;
        Self { st, home, a, b }
    }

    fn a(&self) -> String {
        self.a.path().to_string_lossy().into_owned()
    }

    fn b(&self) -> String {
        self.b.path().to_string_lossy().into_owned()
    }

    /// The other session: Mother Claude runs it, its first turn done.
    async fn other(&self) -> String {
        running(&self.st, self.b()).await
    }

    fn tool(&self, name: &'static str, args: Value) -> tokio::task::JoinHandle<Value> {
        tool(&self.st, &self.a(), name, args)
    }

    /// Any session here may talk to any other without a card.
    fn no_cards(&self) {
        let all = pending::rules::sessions_everywhere(false, false, "test");
        self.st.rules.add(all);
    }

    /// `asker`, a session in the first folder, asks `other` without waiting.
    async fn asked(&self, asker: &str, other: &str, question: &str) -> Value {
        let args = json!({ "session": other, "question": question, "wait": false });
        let call = tool_of(&self.st, asker, &self.a(), "session_ask", args);
        let out = call.await.unwrap();
        assert!(out.get("isError").is_none(), "{out}");
        out["structuredContent"].clone()
    }

    /// Session `id` is over, and nobody holds it.
    async fn end(&self, id: &str) {
        owned::kill(&self.st, id).await.unwrap();
        wait_for("the reaper", || !owned::has_handle(&self.st, id)).await;
        wait_for("unmark", || !owned::is_owned(&self.st, id)).await;
        monitor::refresh_once(&self.st).await;
    }
}

/// A session Mother Claude runs in `cwd`, its first turn done.
async fn running(st: &AppState, cwd: String) -> String {
    let req = SpawnRequest {
        cwd,
        prompt: Some("hello".into()),
        ..Default::default()
    };
    let id = owned::spawn_as(st, DESKTOP, req).await.unwrap();
    turn_done(st, &id).await;
    id
}

#[tokio::test]
async fn a_session_messages_and_asks_another_once_the_user_allows_it() {
    let h = Here::new().await;
    let b = h.other().await;

    // A message: a card on the asking session first.
    let call = h.tool(
        "session_send",
        json!({ "session": b, "message": "Please update the docs." }),
    );
    let item = card(&h.st).await;
    assert_eq!(item.tool_name.as_deref(), Some("session_send"));
    let input = item.input.clone().unwrap();
    assert_eq!(input["session"], b.as_str());
    assert_eq!(input["message"], "Please update the docs.");
    assert_eq!(
        serde_json::to_value(item.grant.as_ref().unwrap()).unwrap()["kind"],
        "sessions"
    );
    allow(&h.st, &item, None).await;
    let out = call.await.unwrap();
    assert!(out.get("isError").is_none(), "{out}");
    let v = &out["structuredContent"];
    assert_eq!(v["delivered"], "sent", "{v}");
    assert_eq!(v["session"], b.as_str());

    // It got the message, saying who from and how to answer.
    let b_dir = h.b.path().to_path_buf();
    let mut got = String::new();
    wait_for("the message", || {
        got = received_texts(&b_dir)
            .into_iter()
            .find(|t| t.contains("Please update the docs."))
            .unwrap_or_default();
        !got.is_empty()
    })
    .await;
    assert!(got.starts_with("[Message from the session"), "{got}");
    assert!(got.contains(&format!("session_send to {SID} on ")), "{got}");
    assert!(got.ends_with("\n\nPlease update the docs."), "{got}");

    // The audit keeps the text's hash, never the text.
    let entries = h.st.devices.audit.recent(50);
    let sent = entries
        .iter()
        .find(|e| e.action == "session.send")
        .expect("audited");
    let line = serde_json::to_string(sent).unwrap();
    assert!(!line.contains("update the docs"), "{line}");
    assert_eq!(
        sent.detail.as_ref().unwrap()["textSha256"],
        mother_claude_lib::claude::secrets::sha256_hex(b"Please update the docs.")
    );

    // A question, allowed for this session from now on: its answer comes
    // back once its turn ends.
    let call = h.tool(
        "session_ask",
        json!({ "session": b, "question": "What is 2+2?", "timeout_s": 20 }),
    );
    let item = card(&h.st).await;
    assert_eq!(item.tool_name.as_deref(), Some("session_ask"));
    allow(&h.st, &item, Some(RuleScope::Session)).await;
    let out = call.await.unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["finished"], true, "{out}");
    assert_eq!(v["answer"], "You asked: What is 2+2?");

    // The next one needs no card: the permission covers it (named by the
    // first characters of its id).
    let out = h
        .tool(
            "session_ask",
            json!({ "session": &b[..8], "question": "slow", "timeout_s": 20 }),
        )
        .await
        .unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["answer"], "You asked: slow", "{out}");
    assert!(
        v["approvedBy"]
            .as_str()
            .unwrap()
            .starts_with("your permission (talking to other sessions"),
        "{v}"
    );
    assert!(h.st.pending.list(SID).is_empty());

    // Too short a wait: what it knows. Meanwhile it shows whose answer it waits
    // for.
    let call = h.tool(
        "session_ask",
        json!({ "session": b, "question": "slow", "timeout_s": 1 }),
    );
    let waits = || h.st.mcp.asks().awaited(SID);
    wait_for("the wait to show", || !waits().is_empty()).await;
    let shown = waits().remove(0);
    assert_eq!((shown.session, shown.question), (b.clone(), "slow".into()));
    let out = call.await.unwrap();
    assert!(waits().is_empty(), "with the call it is over");
    let v = &out["structuredContent"];
    assert_eq!(v["finished"], false, "{out}");
    assert!(v["note"].as_str().unwrap().contains("session_read"), "{v}");

    // Never itself.
    let out = h
        .tool("session_send", json!({ "session": SID, "message": "hi" }))
        .await
        .unwrap();
    assert_eq!(out["isError"], true);
    assert!(text(&out).ends_with("(self)"), "{out}");
    owned::kill(&h.st, &b).await.unwrap();
}

/// A question asked in the background: the call is over once the other session
/// has it, and the answer comes to the one that asked as a message of its own —
/// to one that has ended meanwhile, once it goes on.
#[tokio::test]
async fn an_answer_comes_by_itself_to_a_session_that_does_not_wait() {
    let h = Here::new().await;
    h.no_cards();
    let (a, b) = (running(&h.st, h.a()).await, h.other().await);
    let v = h.asked(&a, &b, "slow").await;
    assert_eq!(v["delivered"], "sent", "{v}");
    let note = v["note"].as_str().unwrap();
    assert!(note.contains("comes to you by itself"), "{v}");
    assert!(v.get("finished").is_none(), "{v}");
    let here = h.a.path().to_path_buf();
    assert!(answers(&here).is_empty());
    assert_eq!(h.st.mcp.asks().awaited(&a).len(), 1);
    // A role that ends its turn now has not stopped without a result.
    assert!(h.st.mcp.asks().waits(&a, now()) && !h.st.mcp.asks().waits(&b, now()));

    wait_for("the answer", || !answers(&here).is_empty()).await;
    let got = answers(&here).remove(0);
    let (head, said) = got.split_once("\n\n").unwrap();
    let id = v["ask"].as_str().unwrap();
    let ends = format!("— to what you asked it less than a minute ago: «slow» · {id}]");
    assert!(head.ends_with(&ends), "{got}");
    assert_eq!(said, "You asked: slow");
    let question = received_texts(h.b.path()).pop().unwrap();
    assert!(
        question.contains("your answer goes to it by itself"),
        "{question}"
    );
    wait_for("nothing to be open", || h.st.mcp.asks().all().is_empty()).await;
    let entries = h.st.devices.audit.recent(50);
    let noted = entries.iter().find(|e| e.action == "session.answer");
    let line = serde_json::to_string(noted.expect("audited")).unwrap();
    assert!(line.contains(&a) && !line.contains("You asked"), "{line}");

    // It ends before the answer is there: nobody starts it for that.
    transcript(h.home.path(), &h.a(), &a, "hello", "Hello there.");
    h.asked(&a, &b, "slow").await;
    h.end(&a).await;
    let kept = || h.st.mcp.asks().all().iter().any(|o| o.answer.is_some());
    wait_for("the answer to be kept", kept).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!owned::has_handle(&h.st, &a) && answers(&here).len() == 1);
    let req = owned::ContinueRequest::default();
    let again = owned::continue_as(&h.st, DESKTOP, &a, &h.a(), req).await;
    assert_eq!(again.unwrap(), a);
    wait_for("the second answer", || answers(&here).len() == 2).await;
    for id in [&a, &b] {
        owned::kill(&h.st, id).await.unwrap();
    }
}

/// What an answer says of itself when its turn was not for the question alone.
const OTHERS: &str = "(Mother Claude: It had other things to do or to answer in the same turn, so \
                      part of this may be about those.)";

/// A question that comes while the other session is at work is answered in the
/// middle of that turn: all it said since comes back, not its last words alone.
#[tokio::test]
async fn an_answer_in_the_middle_of_a_turn_comes_back_with_what_follows() {
    let h = Here::new().await;
    h.no_cards();
    let (a, b) = (running(&h.st, h.a()).await, h.other().await);
    transcript(h.home.path(), &h.b(), &b, "hello", "Hello there.");
    monitor::refresh_once(&h.st).await;
    // (It takes a message into this turn, whose last words are "folded".)
    owned::send(&h.st, &b, "slow-fold", &[]).await.unwrap();
    let works = || owned::live_state(&h.st, &b).is_some_and(|l| l.started && l.turn_active);
    wait_for("the turn to start", works).await;
    let v = h.asked(&a, &b, "Which colour?").await;
    assert_eq!(v["delivered"], "queued", "{v}");
    let question = received_texts(h.b.path()).pop().unwrap();
    let says = |n: u32, text: &str, stop: &str| {
        json!({"type":"assistant","uuid":format!("a-{n}"),"timestamp":iso(now()),"cwd":h.b(),
            "sessionId":b,"message":{"id":format!("msg_{n}"),"role":"assistant","stop_reason":stop,
            "content":[{"type":"text","text":text}]}})
    };
    let took = json!({"type":"attachment","uuid":"q-1","timestamp":iso(now()),"cwd":h.b(),
        "sessionId":b,"attachment":{"type":"queued_command","commandMode":"prompt","prompt":question}});
    let lines = [
        took,
        says(2, "The button is blue. Back to the tests.", "tool_use"),
        says(3, "folded", "end_turn"),
    ];
    let file = h.home.path().join("projects").join(encode_cwd(&h.b()));
    let file = file.join(format!("{b}.jsonl"));
    let mut said = std::fs::read_to_string(&file).unwrap();
    said.extend(lines.iter().map(|l| l.to_string() + "\n"));
    std::fs::write(&file, said).unwrap();

    let here = h.a.path().to_path_buf();
    wait_for("the answer", || !answers(&here).is_empty()).await;
    let got = answers(&here).remove(0);
    let (_, said) = got.split_once("\n\n").unwrap();
    let words = "The button is blue. Back to the tests.\n\nfolded";
    assert_eq!(said, format!("{words}\n\n{OTHERS}"));
    for id in [&a, &b] {
        owned::kill(&h.st, id).await.unwrap();
    }
}

/// An answer that waits behind a turn of the session that asked is not lost with
/// that turn's process: it is given again once the session goes on.
#[tokio::test]
async fn an_answer_is_handed_over_when_it_was_taken_not_when_it_waits() {
    let h = Here::new().await;
    h.no_cards();
    let (a, b) = (running(&h.st, h.a()).await, h.other().await);
    transcript(h.home.path(), &h.a(), &a, "hello", "Hello there.");
    h.asked(&a, &b, "slow").await;
    owned::send(&h.st, &a, "long", &[]).await.unwrap();
    let waits = || !owned::queued(&h.st, &a).is_empty();
    wait_for("the answer to wait behind the turn", waits).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let here = h.a.path().to_path_buf();
    assert!(waits() && h.st.mcp.asks().all().len() == 1, "still open");
    h.end(&a).await;
    let req = owned::ContinueRequest::default();
    let again = owned::continue_as(&h.st, DESKTOP, &a, &h.a(), req).await;
    assert_eq!(again.unwrap(), a);
    wait_for("nothing to be open", || h.st.mcp.asks().all().is_empty()).await;
    wait_for("the answer", || !answers(&here).is_empty()).await;
    assert!(answers(&here)[0].ends_with("\n\nYou asked: slow"));
    for id in [&a, &b] {
        owned::kill(&h.st, id).await.unwrap();
    }
}

/// What Claude Code writes of a turn that was interrupted (`n`: its number).
fn cut_off(cwd: &str, id: &str, n: u32, prompt: &str, said: &str) -> String {
    let stop = json!({"type":"user","uuid":format!("i-{n}"),"timestamp":iso(now()),"cwd":cwd,
        "sessionId":id,
        "message":{"role":"user","content":"[Request interrupted by user]"}});
    turn(cwd, id, n, now(), prompt, said) + &stop.to_string() + "\n"
}

/// Session A asks B in the background, and both are paused: nothing B said until
/// then is an answer, nothing starts A meanwhile, and the answer it gets then
/// is what B says to that question, never what it says next. What it got.
///
/// `held`: the question waits with the pause (one that may go to a session without
/// permission prompts), and the resume brings it; else the pause cuts off the turn
/// that answers it, and the resume goes on with that.
async fn asked_across_a_pause(held: bool) -> String {
    use mother_claude_lib::claude::usage_guard::{self, PauseRequest};
    let h = Here::new().await;
    let all = pending::rules::sessions_everywhere(true, false, "test");
    h.st.rules.add(all);
    let a = running(&h.st, h.a()).await;
    let mode = if held { "bypassPermissions" } else { "default" };
    let req = SpawnRequest {
        cwd: h.b(),
        prompt: Some("long".into()),
        permission_mode: Some(mode.into()),
        ..Default::default()
    };
    let b = owned::spawn_as(&h.st, DESKTOP, req).await.unwrap();
    let works = || owned::live_state(&h.st, &b).is_some_and(|l| l.started && l.turn_active);
    wait_for("the turn to start", works).await;
    transcript(h.home.path(), &h.b(), &b, "hello", "Hello there.");
    let file = h.home.path().join("projects").join(encode_cwd(&h.b()));
    let file = file.join(format!("{b}.jsonl"));
    let write = |more: String| {
        let said = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, said + &more).unwrap();
    };
    monitor::refresh_once(&h.st).await;
    let v = h.asked(&a, &b, "long").await;
    assert_eq!(v["delivered"], "queued", "{v}");
    let now = PauseRequest {
        now: true,
        confirmed: true,
        ..Default::default()
    };
    for id in [&b, &a] {
        let paused = usage_guard::pause_session(&h.st, "Studio Mac", id, &now).await;
        paused.unwrap();
    }
    // (The app looks by itself; a turn that starts while paused is stopped.)
    let mut quiet = 0;
    while quiet < 10 {
        monitor::refresh_once(&h.st).await;
        usage_guard::tick(&h.st).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        quiet = if works() { 0 } else { quiet + 1 };
    }
    let told = || received_texts(h.b.path()).pop().unwrap();
    let question = told();
    assert!(question.starts_with("[Question from"), "{question}");
    let pause = usage_guard::paused_summary(&h.st, &b).unwrap();
    assert_eq!(pause.messages, u32::from(held), "what waits with it");
    if !held {
        // (And something that ran in its background ends.)
        let done = json!({"type":"queue-operation","operation":"enqueue","timestamp":iso(self::now()),
            "sessionId":b,"content":"<task-notification>\n<task-id>b1</task-id>\n<status>completed\
            </status>\n<summary>Build done</summary>\n</task-notification>"});
        write(cut_off(&h.b(), &b, 2, &question, "Let me look.") + &done.to_string() + "\n");
    }
    let open = || h.st.mcp.asks().all();
    tokio::time::sleep(Duration::from_millis(5000)).await;
    assert!(open()[0].answer.is_none(), "{:?}", open());

    usage_guard::resume_session(&h.st, &b).await.unwrap();
    wait_for("the resume", || told() != question).await;
    assert_eq!(told().contains("[Question from"), held, "{}", told());
    // (Its first words take a while: what it said before is not all.)
    let on = turn(&h.b(), &b, 3, self::now(), &told(), "Blue.");
    let (resume, blue) = on.split_once('\n').unwrap();
    write(format!("{resume}\n"));
    tokio::time::sleep(Duration::from_millis(6000)).await;
    assert!(open()[0].answer.is_none(), "{:?}", open());
    let next = turn(
        &h.b(),
        &b,
        4,
        self::now(),
        "Now the icons",
        "They are done.",
    );
    write(blue.to_string() + &next);
    wait_for("the answer to be kept", || open()[0].answer.is_some()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let here = h.a.path().to_path_buf();
    assert!(answers(&here).is_empty());
    assert!(usage_guard::paused_summary(&h.st, &a).is_some());
    usage_guard::resume_session(&h.st, &a).await.unwrap();
    wait_for("the answer", || !answers(&here).is_empty()).await;
    for id in [&a, &b] {
        owned::kill(&h.st, id).await.unwrap();
    }
    let got = answers(&here).remove(0);
    let (head, said) = got.split_once("\n\n").unwrap();
    assert!(head.contains("«long» · ask_"), "{got}");
    said.to_string()
}

#[tokio::test]
async fn a_question_that_waits_with_a_pause_is_answered_after_it() {
    let said = asked_across_a_pause(true).await;
    assert_eq!(said, format!("Blue.\n\n{OTHERS}"));
}

#[tokio::test]
async fn an_answer_that_a_pause_cut_off_is_finished_after_it() {
    let said = asked_across_a_pause(false).await;
    assert_eq!(said, format!("Let me look.\n\nBlue.\n\n{OTHERS}"));
}

/// What was open when Mother Claude stopped goes on after its start: an answer
/// that was there is handed over, another is read from what was said since.
#[tokio::test]
async fn a_question_in_the_background_outlives_a_restart() {
    use mother_claude_lib::mcp::sessions::later::{self, Open};
    const OTHER: &str = "b0b00000-1111-4222-8333-444455556666";
    let h = Here::new().await;
    let a = running(&h.st, h.a()).await;
    let (plan, friday) = ("What is the plan?", "Ship it on Friday.");
    // Asked and answered while Mother Claude was closed; then its user went on.
    let sent = format!(
        "[Question from the session “Docs” (on Studio Mac) through Mother Claude — answer it in \
         this turn: your answer goes to it by itself (to write to it later, use session_send to \
         {a} on Studio Mac) · ask_2]\n\n{plan}"
    );
    transcript(h.home.path(), &h.b(), OTHER, "Hello", "Hello there.");
    let file = h.home.path().join("projects").join(encode_cwd(&h.b()));
    let file = file.join(format!("{OTHER}.jsonl"));
    let mut said = std::fs::read_to_string(&file).unwrap();
    said += &turn(&h.b(), OTHER, 2, now() - 50_000, &sent, friday);
    said += &turn(
        &h.b(),
        OTHER,
        3,
        now() - 40_000,
        "Now the icons",
        "They are done.",
    );
    std::fs::write(&file, said).unwrap();
    monitor::refresh_once(&h.st).await;
    let open = |id: &str, answer: Option<&str>| Open {
        id: id.into(),
        asker: a.clone(),
        asked_at: now() - 180_000,
        name: "Planner".into(),
        computer: "Studio Mac".into(),
        session: OTHER.into(),
        question: plan.into(),
        answer: answer.map(str::to_string),
        answered_at: answer.map(|_| now()),
        ..Default::default()
    };
    h.st.mcp
        .asks()
        .add(open("ask_1", Some("[Answer from the x]\n\nIt was there.")));
    h.st.mcp.asks().add(open("ask_2", None));
    // Given to it before, behind the turn it was in: it has read that one.
    let had = "[Answer from the session “Planner” … · ask_3]\n\nRead already.";
    transcript(h.home.path(), &h.a(), &a, had, "Good.");
    let given = Open {
        given: true,
        ..open("ask_3", Some(had))
    };
    h.st.mcp.asks().add(given);
    later::resume(&h.st, h.st.mcp.asks().all());
    let here = h.a.path().to_path_buf();
    wait_for("both answers", || answers(&here).len() == 2).await;
    let got = answers(&here).join("\n---\n");
    assert!(got.contains("It was there."), "{got}");
    let read =
        "[Answer from the session “Planner” (on Studio Mac) through Mother Claude — to what \
                you asked it 3 min ago: «What is the plan?» · ask_2]\n\nShip it on Friday.";
    assert!(got.contains(read), "{got}");
    for not in ["They are done.", "Read already."] {
        assert!(!got.contains(not), "{not}: {got}");
    }
    wait_for("nothing to be open", || h.st.mcp.asks().all().is_empty()).await;
    owned::kill(&h.st, &a).await.unwrap();
}

#[tokio::test]
async fn a_session_reads_another_and_continues_one_that_ended() {
    let h = Here::new().await;
    let b = h.other().await;
    // What Claude Code wrote for it: the folder is one it was used in.
    transcript(
        h.home.path(),
        &h.b(),
        &b,
        "Plan the release",
        "Ship it on Friday.",
    );
    owned::kill(&h.st, &b).await.unwrap();
    wait_for("the reaper", || !owned::has_handle(&h.st, &b)).await;
    wait_for("unmark", || !owned::is_owned(&h.st, &b)).await;
    monitor::refresh_once(&h.st).await;

    // Reading: a card, then its last messages.
    let call = h.tool("session_read", json!({ "session": b, "last": 5 }));
    let item = card(&h.st).await;
    assert_eq!(item.tool_name.as_deref(), Some("session_read"));
    allow(&h.st, &item, None).await;
    let out = call.await.unwrap();
    let read = text(&out);
    assert!(read.contains("not running"), "{read}");
    assert!(read.contains("[user"), "{read}");
    assert!(read.contains("Plan the release"), "{read}");
    assert!(read.contains("Ship it on Friday."), "{read}");

    // A message to it continues it, as a session Mother Claude runs.
    let call = h.tool(
        "session_send",
        json!({ "session": b, "message": "Pick it up again." }),
    );
    let item = card(&h.st).await;
    allow(&h.st, &item, None).await;
    let out = call.await.unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["delivered"], "started", "{out}");
    assert_eq!(v["session"], b.as_str(), "resumed in place");
    let b_dir = h.b.path().to_path_buf();
    wait_for("the resume", || {
        received_texts(&b_dir)
            .iter()
            .any(|t| t.ends_with("\n\nPick it up again."))
    })
    .await;
    let argv: Vec<String> = read_log(&b_dir)
        .into_iter()
        .filter_map(|l| l.get("argv").cloned())
        .filter_map(|a| serde_json::from_value::<Vec<String>>(a).ok())
        .map(|a| a.join(" "))
        .collect();
    assert!(
        argv.iter().any(|a| a.contains(&format!("--resume {b}"))),
        "{argv:?}"
    );
    assert!(owned::has_handle(&h.st, &b));
    owned::kill(&h.st, &b).await.unwrap();
}

#[tokio::test]
async fn a_session_starts_another_in_a_project_and_waits_for_its_answer() {
    let h = Here::new().await;
    // The folder Claude Code was used in.
    transcript(
        h.home.path(),
        &h.b(),
        "b0b00000-1111-4222-8333-444455556666",
        "hi",
        "hello",
    );
    monitor::refresh_once(&h.st).await;
    let call = h.tool(
        "session_start",
        json!({ "folder": h.b(), "prompt": "What is 2+2?", "wait": true, "timeout_s": 20 }),
    );
    let item = card(&h.st).await;
    assert_eq!(item.tool_name.as_deref(), Some("session_start"));
    assert_eq!(item.input.as_ref().unwrap()["folder"], h.b().as_str());
    allow(&h.st, &item, None).await;
    let out = call.await.unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["started"], true, "{out}");
    assert_eq!(v["finished"], true, "{out}");
    // Its first message starts with who started it.
    assert_eq!(v["answer"], "You asked: What is 2+2?", "{out}");
    let id = v["session"].as_str().unwrap().to_string();
    assert!(owned::has_handle(&h.st, &id));
    owned::kill(&h.st, &id).await.unwrap();

    // A folder Claude Code was never used in is refused (after the card).
    let fresh = kept::tempdir().unwrap();
    let call = h.tool(
        "session_start",
        json!({ "folder": fresh.path().to_string_lossy(), "prompt": "hi" }),
    );
    let item = card(&h.st).await;
    allow(&h.st, &item, None).await;
    let out = call.await.unwrap();
    assert_eq!(out["isError"], true);
    assert!(text(&out).ends_with("(untrusted_cwd)"), "{out}");
}

// ─── on another computer ───────────────────────────────────────────────────────

struct Machine {
    st: AppState,
    url: String,
    dir: TempDir,
}

async fn machine(lookup: &MemoryLookup) -> Machine {
    setup();
    let dir = kept::tempdir().unwrap();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(dir.path().join("data"));
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::create_dir_all(dir.path().join("home")).unwrap();
    let st = Inner::new(
        ClaudeHome::with_base(dir.path().join("home")),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        auth,
    );
    st.machines.use_test_lookup(lookup.clone());
    st.machines.use_isolated_git();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = server::router(st.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Machine {
        st,
        url: format!("http://{addr}"),
        dir,
    }
}

impl Machine {
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let client = reqwest::Client::new();
        let url = format!("{}/api{path}", self.url);
        let req = match method {
            "GET" => client.get(url),
            "POST" => client.post(url),
            "PATCH" => client.patch(url),
            m => panic!("method {m}"),
        };
        let req = req.bearer_auth(&self.st.auth.token);
        let req = match body {
            Some(b) => req.json(&b),
            None => req,
        };
        let resp = req.send().await.unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap_or(Value::Null))
    }

    async fn wait(&self, what: &str, pred: impl Fn(&Value) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            let (s, v) = self.call("GET", "/machines", None).await;
            assert_eq!(s, StatusCode::OK, "{v}");
            if pred(&v) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {v:#}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    fn id(&self) -> String {
        machines::machine_info(&self.st).id
    }
}

fn state_of(v: &Value) -> &str {
    v["pairing"]["state"].as_str().unwrap_or("")
}

fn key_of(m: &Machine, peer: &str) -> String {
    m.st.machines
        .store_read(|f| f.peer(peer).map(|p| p.key.clone()))
        .expect("paired")
}

/// View and drive, both ways; Machines on on both.
async fn pair(a: &Machine, b: &Machine) {
    let grants = json!({
        "view": {"lan": true, "internet": true},
        "control": {"lan": true, "internet": true},
        "move": {"lan": false, "internet": false},
        "run": {"lan": false, "internet": false},
        "dangerous": {"lan": false, "internet": false}
    });
    let (s, v) = a.call("POST", "/machines/pair", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let code = v["pairing"]["code"].as_str().expect("a code").to_string();
    let (s, v) = b
        .call("POST", "/machines/join", Some(json!({ "code": code })))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    b.wait("the joiner's digits", |v| state_of(v) == "confirm")
        .await;
    a.wait("the host's digits", |v| state_of(v) == "confirm")
        .await;
    for m in [b, a] {
        let (s, v) = m
            .call(
                "POST",
                "/machines/confirm",
                Some(json!({ "grants": grants })),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    b.wait("the joiner to finish", |v| state_of(v) == "paired")
        .await;
    machines::greet(a.st.clone(), b.id(), key_of(a, &b.id())).await;
    machines::greet(b.st.clone(), a.id(), key_of(b, &a.id())).await;
    machines::set_enabled(&a.st, true);
    machines::set_enabled(&b.st, true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_reads_and_messages_one_on_another_computer() {
    let lookup = MemoryLookup::new();
    let a = machine(&lookup).await;
    let b = machine(&lookup).await;
    for (m, name) in [(&a, "Studio"), (&b, "Tower")] {
        let (s, v) = m
            .call("PATCH", "/machines/self", Some(json!({ "name": name })))
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    pair(&a, &b).await;
    let a_folder = a.dir.path().join("work");
    std::fs::create_dir_all(&a_folder).unwrap();
    let a_folder = a_folder.to_string_lossy().into_owned();
    a.st.mark_owned(SID, &a_folder, 1).await;

    // On B: a session Mother Claude runs there, with what it said so far.
    let b_folder = kept::tempdir().unwrap();
    let b_cwd = b_folder.path().to_string_lossy().into_owned();
    let t = owned::spawn_as(
        &b.st,
        DESKTOP,
        SpawnRequest {
            cwd: b_cwd.clone(),
            prompt: Some("hello".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    turn_done(&b.st, &t).await;
    transcript(
        &b.dir.path().join("home"),
        &b_cwd,
        &t,
        "Dub the trailer",
        "The French track is done.",
    );
    monitor::refresh_once(&b.st).await;
    let b_name = machines::this_name(&b.st);

    // Read from A: a card on A, then B's transcript.
    let call = tool(
        &a.st,
        &a_folder,
        "session_read",
        json!({ "session": t, "computer": b_name }),
    );
    let item = card(&a.st).await;
    let input = item.input.clone().unwrap();
    assert_eq!(input["here"], false);
    assert_eq!(input["machine"], b.id().as_str());
    assert!(
        item.title.ends_with(&format!(" on {b_name}")),
        "{}",
        item.title
    );
    allow(&a.st, &item, None).await;
    let out = call.await.unwrap();
    let read = text(&out);
    assert!(read.contains(&format!("on {b_name})")), "{read}");
    assert!(read.contains("The French track is done."), "{read}");

    // A message from A reaches it on B, saying it comes from A.
    let call = tool(
        &a.st,
        &a_folder,
        "session_send",
        json!({ "session": t, "computer": b_name, "message": "Start on the German track." }),
    );
    let item = card(&a.st).await;
    allow(&a.st, &item, None).await;
    let out = call.await.unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["delivered"], "sent", "{out}");
    assert_eq!(v["computer"], b_name.as_str());
    let a_name = machines::this_name(&a.st);
    let dir = b_folder.path().to_path_buf();
    let mut got = String::new();
    wait_for("the message on B", || {
        got = received_texts(&dir)
            .into_iter()
            .find(|t| t.contains("German track"))
            .unwrap_or_default();
        !got.is_empty()
    })
    .await;
    assert!(
        got.contains(&format!("session_send to {SID} on {a_name}]")),
        "{got}"
    );

    // Asked in the background: what it said since comes from there by itself.
    let all = pending::rules::sessions_everywhere(false, false, "test");
    a.st.rules.add(all);
    let asker = running(&a.st, a_folder.clone()).await;
    let args = json!({ "session": t, "computer": b_name, "question": "And the Italian one?",
        "wait": false });
    let out = tool_of(&a.st, &asker, &a_folder, "session_ask", args);
    let out = out.await.unwrap();
    assert_eq!(out["structuredContent"]["delivered"], "sent", "{out}");
    let file = b.dir.path().join("home/projects").join(encode_cwd(&b_cwd));
    let file = file.join(format!("{t}.jsonl"));
    let mut question = String::new();
    wait_for("the question on B", || {
        let got = received_texts(&dir);
        question = got
            .last()
            .filter(|t| t.ends_with("one?"))
            .cloned()
            .unwrap_or_default();
        !question.is_empty()
    })
    .await;
    let mut said = std::fs::read_to_string(&file).unwrap();
    said += &turn(&b_cwd, &t, 2, now(), &question, "Not begun.");
    said += &turn(
        &b_cwd,
        &t,
        3,
        now(),
        "Then begin it",
        "The Italian one is done.",
    );
    std::fs::write(&file, said).unwrap();
    let here = PathBuf::from(&a_folder);
    wait_for("the answer from B", || !answers(&here).is_empty()).await;
    let got = answers(&here).remove(0);
    assert!(got.contains(&format!("(on {b_name})")), "{got}");
    assert!(got.contains("«And the Italian one?» · ask_"), "{got}");
    assert!(got.ends_with("]\n\nNot begun."), "{got}");
    owned::kill(&a.st, &asker).await.unwrap();
    owned::kill(&b.st, &t).await.unwrap();
}

/// The stopped session of a team's role on another computer goes on with a
/// message only when whoever sends it asked for that — and then as that role.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_role_on_another_computer_goes_on_only_when_that_was_asked_for() {
    use mother_claude_lib::orchestration::launcher;
    let lookup = MemoryLookup::new();
    let a = machine(&lookup).await;
    let b = machine(&lookup).await;
    for (m, name) in [(&a, "Studio"), (&b, "Tower")] {
        let name = json!({ "name": name });
        let (s, v) = m.call("PATCH", "/machines/self", Some(name)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    pair(&a, &b).await;
    let a_folder = a.dir.path().join("work");
    std::fs::create_dir_all(&a_folder).unwrap();
    let a_folder = a_folder.to_string_lossy().into_owned();
    a.st.mark_owned(SID, &a_folder, 1).await;
    a.st.rules
        .add(pending::rules::sessions_everywhere(false, false, "test"));

    // On B: a team whose lead has stopped.
    let folder = kept::tempdir().unwrap();
    let home = b.dir.path().join("home");
    // (Without that folder a conversation written just now counts as live.)
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    let project = folder.path().canonicalize().unwrap();
    let cwd = project.to_string_lossy().into_owned();
    let body = json!({ "project": cwd, "template": "research", "brief": "Look around." });
    let (s, team) = b.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{team}");
    let team = team["id"].as_str().unwrap().to_string();
    launcher::tick(&b.st).await;
    let slot = b.st.teams.get(&team).unwrap().slot("lead");
    let lead = slot.session_id.expect("the lead started");
    turn_done(&b.st, &lead).await;
    transcript(&home, &cwd, &lead, "Look around.", "Nothing yet.");
    let stop = format!("/teams/{team}/roles/lead/stop");
    let (s, v) = b.call("POST", &stop, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    wait_for("the lead to stop", || !b.st.control.controls(&lead)).await;
    monitor::refresh_once(&b.st).await;

    let computer = machines::this_name(&b.st);
    let send = |start: bool| {
        let args = json!({ "session": lead, "computer": computer, "message": "What did you find?",
            "start_if_ended": start });
        tool(&a.st, &a_folder, "session_send", args)
    };
    let launches = || {
        let of = |l: &Value| l["argv"].to_string().contains(&lead);
        read_log(&project).into_iter().filter(of).count()
    };
    let out = send(false).await.unwrap();
    assert_eq!(out["isError"], true, "{out}");
    assert!(text(&out).contains("(ended)"), "{out}");
    assert!(!b.st.control.controls(&lead) && launches() == 1);

    let out = send(true).await.unwrap();
    let v = &out["structuredContent"];
    assert_eq!(v["delivered"], "started", "{out}");
    assert_eq!(v["session"], lead.as_str(), "{out}");
    wait_for("the lead's launch", || launches() == 2).await;
    let log = read_log(&project);
    let argv = log.iter().rev().find_map(|l| l["argv"].as_array()).unwrap();
    let charter = argv.iter().any(|x| x == "--append-system-prompt");
    assert!(charter, "as the lead: {argv:?}");
    let got = received_texts(&project).pop().unwrap();
    assert!(got.ends_with("What did you find?"), "{got}");
    owned::kill(&b.st, &lead).await.unwrap();
}

/// Serves `st`'s routes and calls them as the desktop: status and body.
async fn desktop_api(
    st: &AppState,
) -> impl Fn(
    &'static str,
    String,
    Option<Value>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = (StatusCode, Value)> + Send>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = server::router(st.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let token = st.auth.token.clone();
    move |method: &'static str, path: String, body: Option<Value>| {
        let token = token.clone();
        Box::pin(async move {
            let client = reqwest::Client::new();
            let url = format!("http://{addr}/api{path}");
            let req = match method {
                "GET" => client.get(url),
                "POST" => client.post(url),
                "PATCH" => client.patch(url),
                "DELETE" => client.delete(url),
                m => panic!("method {m}"),
            };
            let req = req.bearer_auth(token);
            let req = match body {
                Some(b) => req.json(&b),
                None => req,
            };
            let resp = req.send().await.unwrap();
            let status = resp.status();
            (status, resp.json::<Value>().await.unwrap_or(Value::Null))
        })
    }
}

#[tokio::test]
async fn a_scheduled_prompt_reaches_its_session_at_its_time_with_no_model_asked() {
    use mother_claude_lib::claude::schedule;
    let h = Here::new().await;
    let b = h.other().await;
    monitor::refresh_once(&h.st).await;
    let api = desktop_api(&h.st).await;
    const HOUR: i64 = 3600 * 1000;
    let at = now() + 2 * HOUR;

    // In two hours, through the routes.
    let (s, v) = api(
        "POST",
        format!("/sessions/{b}/schedules"),
        Some(json!({ "prompt": "Run the nightly check.", "repeat": { "kind": "once", "at": at } })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["nextAt"], at);
    assert_eq!(v["enabled"], true);
    let sid = v["id"].as_str().unwrap().to_string();
    let (s, v) = api("GET", format!("/sessions/{b}/schedules"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["schedules"].as_array().unwrap().len(), 1);
    assert!(v["zone"]["offsetMinutes"].is_i64());
    // Its summary says so.
    let sum = h.st.schedules.summary(&b).unwrap();
    assert_eq!((sum.count, sum.next_at), (1, Some(at)));

    // A preview of a cron's next times; what is wrong is said.
    let (s, v) = api(
        "POST",
        format!("/sessions/{b}/schedules/preview"),
        Some(json!({ "repeat": { "kind": "cron", "expr": "*/30 * * * *" } })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let next = v["next"].as_array().unwrap();
    assert_eq!(next.len(), 3);
    assert_eq!(
        next[1].as_i64().unwrap() - next[0].as_i64().unwrap(),
        30 * 60_000
    );
    let (s, v) = api(
        "POST",
        format!("/sessions/{b}/schedules/preview"),
        Some(json!({ "repeat": { "kind": "cron", "expr": "0 9 * *" } })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("five fields"));
    // A time already gone is refused.
    let (s, _) = api(
        "POST",
        format!("/sessions/{b}/schedules"),
        Some(json!({ "prompt": "late", "repeat": { "kind": "once", "at": now() - HOUR } })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // An hour from now: not yet.
    assert_eq!(schedule::tick(&h.st, now() + HOUR).await, 0);
    assert!(!received_texts(h.b.path())
        .iter()
        .any(|t| t.contains("nightly")));
    // At its time: the session gets it, as a plain message of yours.
    assert_eq!(schedule::tick(&h.st, at).await, 1);
    wait_for("the scheduled prompt", || {
        received_texts(h.b.path())
            .iter()
            .any(|t| t == "Run the nightly check.")
    })
    .await;
    let done = h.st.schedules.get(&sid).unwrap();
    assert_eq!(done.last.as_ref().unwrap().outcome, schedule::Outcome::Sent);
    assert_eq!((done.next_at, done.runs), (None, 1));
    assert!(h.st.schedules.summary(&b).is_none(), "nothing left to send");
    turn_done(&h.st, &b).await;

    // Every day at a time, paused, then *Send now*.
    let (s, v) = api(
        "POST",
        format!("/sessions/{b}/schedules"),
        Some(json!({ "prompt": "Morning summary, please.", "repeat": { "kind": "daily", "time": "9:00" } })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["repeat"]["time"], "09:00");
    let daily = v["id"].as_str().unwrap().to_string();
    let (s, v) = api(
        "PATCH",
        format!("/sessions/{b}/schedules/{daily}"),
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["enabled"], false);
    let (s, v) = api("POST", format!("/sessions/{b}/schedules/{daily}/run"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["last"]["outcome"], "sent");
    assert!(v["nextAt"].is_i64(), "a daily one keeps its next time");
    wait_for("the prompt sent now", || {
        received_texts(h.b.path())
            .iter()
            .any(|t| t == "Morning summary, please.")
    })
    .await;
    // Removed; another session's id finds nothing.
    let (s, _) = api("DELETE", format!("/sessions/{SID}/schedules/{daily}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = api("DELETE", format!("/sessions/{b}/schedules/{daily}"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["schedules"].as_array().unwrap().len(),
        1,
        "the one that ran stays a week"
    );
    // Recorded without its text.
    let audit = serde_json::to_string(&h.st.devices.audit.recent(200)).unwrap();
    assert!(audit.contains("schedule.add") && audit.contains("schedule.run"));
    assert!(!audit.contains("nightly check") && !audit.contains("Morning summary"));
    owned::kill(&h.st, &b).await.unwrap();
}
