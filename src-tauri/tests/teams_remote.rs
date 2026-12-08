//! Machines, Phase 4 part 3: a team role that runs on another computer
//! (docs/PLAN-MACHINES.md §5.11, decision 9) — two app states in one
//! process, each with its own data dir, Claude home and iroh endpoint,
//! paired over real QUIC (the `tests/tasks.rs` harness). The team runs on
//! A, the lead's computer; its `windows` role names B (`WIN-BOX`). A's
//! launcher starts it there through the peer link; B admits it and starts
//! it as an owned session in a worktree of its own at A's code.
//!
//! No `claude` ever starts: B records the role session's spawn (as a
//! task's), A's lead is never started (the launcher's loop does not run
//! here, and `MOTHER_CLAUDE_CLI` names no program). The role session's board
//! calls go through B's real `/mcp` endpoint — the session marked owned
//! there, as its spawn would — and reach A's board with the binding; its
//! work is simulated in its worktree. git runs without this machine's
//! configuration. Nothing touches `~/.claude`: `CLAUDE_CONFIG_DIR` is set.
//!
//! Team messages (docs/TEAMS.md "Team messages") cross the same link: what
//! is written to the role reaches its session on B (B records it, with the
//! sender's right as it arrived), and its own `team_send` goes into the
//! thread on A.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::machines::work::roles;
use mother_claude_lib::machines::{self, code::GitRunner, transport};
use mother_claude_lib::orchestration::delegation::{Author, SendError};
use mother_claude_lib::orchestration::{charter, delegation, launcher};
use mother_claude_lib::server::{self, auth::Auth};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};
use tempfile::TempDir;

/// The process-wide part, once: a test home's `.claude.json` is inside
/// `CLAUDE_CONFIG_DIR`, never the user's own, and no `claude` can start.
fn isolate() {
    static ONCE: OnceLock<PathBuf> = OnceLock::new();
    ONCE.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap().keep();
        std::env::set_var("CLAUDE_CONFIG_DIR", dir.join("unused-config"));
        std::env::set_var("MOTHER_CLAUDE_CLI", dir.join("no-claude-here"));
        dir
    });
}

struct Machine {
    st: AppState,
    url: String,
    _dir: TempDir,
}

async fn machine(lookup: &MemoryLookup, name: &str) -> Machine {
    isolate();
    let dir = tempfile::tempdir().unwrap();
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
    let m = Machine {
        st,
        url: format!("http://{addr}"),
        _dir: dir,
    };
    let (s, v) = m
        .call("PATCH", "/machines/self", Some(json!({ "name": name })))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    m
}

impl Machine {
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let client = reqwest::Client::new();
        let url = format!("{}/api{path}", self.url);
        let req = match method {
            "GET" => client.get(url),
            "POST" => client.post(url),
            "PUT" => client.put(url),
            "PATCH" => client.patch(url),
            "DELETE" => client.delete(url),
            m => panic!("method {m}"),
        };
        let req = req.bearer_auth(&self.st.auth.token);
        let req = match body {
            Some(b) => req.json(&b),
            None => req,
        };
        let resp = req.send().await.unwrap();
        let status = resp.status();
        let v = resp.json::<Value>().await.unwrap_or(Value::Null);
        (status, v)
    }

    async fn view(&self) -> Value {
        let (s, v) = self.call("GET", "/machines", None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn wait(&self, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            let v = self.view().await;
            if pred(&v) {
                return v;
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

    fn name(&self) -> String {
        machines::this_name(&self.st)
    }

    /// A team tool as the session `session` calls it, through `/mcp`.
    async fn tool(&self, session: &str, name: &str, args: Value) -> Value {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args },
        });
        let r = reqwest::Client::new()
            .post(format!("{}/mcp", self.url))
            .bearer_auth(self.st.mcp.token())
            .header("x-mc-session", session)
            .header("mcp-protocol-version", "2025-06-18")
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let v: Value = r.json().await.unwrap();
        assert!(
            v.get("error").is_none(),
            "a tool's failure is never a protocol error: {v}"
        );
        v["result"].clone()
    }

    async fn team(&self, id: &str) -> Value {
        let (s, v) = self.call("GET", &format!("/teams/{id}"), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    async fn task(&self, team: &str, n: u64) -> Value {
        let (s, v) = self
            .call("GET", &format!("/teams/{team}/tasks/{n}"), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
}

fn text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn is_error(result: &Value) -> bool {
    result["isError"] == true
}

fn state_of(v: &Value) -> &str {
    v["pairing"]["state"].as_str().unwrap_or("")
}

/// Pairs `a` (host) and `b` (joiner) with the grants each gives the other,
/// greets both ways and turns Machines on on both.
async fn pair(a: &Machine, b: &Machine, a_gives: Value, b_gives: Value) {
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
    let (s, v) = b
        .call(
            "POST",
            "/machines/confirm",
            Some(json!({ "grants": b_gives })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = a
        .call(
            "POST",
            "/machines/confirm",
            Some(json!({ "grants": a_gives })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    b.wait("the joiner to finish", |v| state_of(v) == "paired")
        .await;
    greet(a, b).await;
    machines::set_enabled(&a.st, true);
    machines::set_enabled(&b.st, true);
}

fn key_of(m: &Machine, peer: &str) -> String {
    m.st.machines
        .store_read(|f| f.peer(peer).map(|p| p.key.clone()))
        .expect("paired")
}

/// A hello each way (grants and capabilities travel with it).
async fn greet(a: &Machine, b: &Machine) {
    machines::greet(a.st.clone(), b.id(), key_of(a, &b.id())).await;
    machines::greet(b.st.clone(), a.id(), key_of(b, &a.id())).await;
}

/// View, drive and move; `run` as asked; nothing dangerous.
fn grants(run: bool) -> Value {
    grants_with(run, false)
}

/// View, drive and move; `run` and `dangerous` as asked.
fn grants_with(run: bool, dangerous: bool) -> Value {
    json!({
        "view": {"lan": true, "internet": true},
        "control": {"lan": true, "internet": true},
        "move": {"lan": true, "internet": true},
        "run": {"lan": run, "internet": run},
        "dangerous": {"lan": dangerous, "internet": dangerous}
    })
}

// ─── repositories ──────────────────────────────────────────────────────────────

fn git(cwd: &Path, args: &[&str]) -> String {
    let op = GitRunner::new().isolated().begin().unwrap();
    op.git(cwd, args)
        .unwrap_or_else(|e| panic!("git {} in {}: {e}", args.join(" "), cwd.display()))
}

fn git_ok(cwd: &Path, args: &[&str]) -> bool {
    let op = GitRunner::new().isolated().begin().unwrap();
    op.cmd(cwd).args(args).ok().unwrap()
}

fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// An origin with one commit, and a clone of it in each computer's projects
/// folder (`<tmp>/a/app`, `<tmp>/b/app`).
struct Repos {
    _tmp: TempDir,
    a_root: PathBuf,
    b_root: PathBuf,
    a: PathBuf,
    b: PathBuf,
}

fn repos() -> Repos {
    let tmp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(tmp.path()).unwrap();
    let origin = root.join("origin.git");
    git(&root, &["init", "--bare", "-q", origin.to_str().unwrap()]);
    let seed = root.join("seed");
    git(
        &root,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            seed.to_str().unwrap(),
        ],
    );
    put(&seed, "a.txt", "alpha\n");
    put(&seed, "src/main.rs", "fn main() {}\n");
    put(&seed, ".gitignore", "target/\n.claude/\n");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-q", "-m", "seed"]);
    git(&seed, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    let (a_root, b_root) = (root.join("a"), root.join("b"));
    let (a, b) = (a_root.join("app"), b_root.join("app"));
    for to in [&a, &b] {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        git(
            &root,
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                to.to_str().unwrap(),
            ],
        );
    }
    Repos {
        _tmp: tmp,
        a_root,
        b_root,
        a,
        b,
    }
}

/// Two paired computers — A (`MAC-LEAD`) runs the team, B (`WIN-BOX`) may
/// run its role when it gave A `run` — a root mapping their projects
/// folders, the project cloned on both.
struct World {
    a: Machine,
    b: Machine,
    r: Repos,
}

async fn world_with(b_gives_run: bool) -> World {
    world_with_grants(grants(false), grants(b_gives_run)).await
}

/// [`world_with`], each computer giving the other these grants.
async fn world_with_grants(a_gives: Value, b_gives: Value) -> World {
    let lookup = MemoryLookup::new();
    let a = machine(&lookup, "MAC-LEAD").await;
    let b = machine(&lookup, "WIN-BOX").await;
    pair(&a, &b, a_gives, b_gives).await;
    let r = repos();
    let (ida, idb) = (a.id(), b.id());
    let (s, v) = a
        .call(
            "PUT",
            "/roots",
            Some(json!({ "upsert": [{ "name": "projects", "paths": {
                &ida: r.a_root.to_string_lossy(), &idb: r.b_root.to_string_lossy()
            } }] })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let a_folder = r.a.to_string_lossy().into_owned();
    let deadline = Instant::now() + Duration::from_secs(45);
    while machines::roots::map_here(&b.st, &ida, &a_folder).is_none() {
        assert!(Instant::now() < deadline, "the root never reached B");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    World { a, b, r }
}

/// A template whose `windows` role runs on `machine`; its lead runs on A.
fn template(machine: &str) -> Value {
    json!({
        "id": "cross-platform",
        "name": "Cross-platform",
        "roles": [
            {"id": "lead", "title": "Lead", "lead": true, "model": "opus",
             "paths": ["docs/**"]},
            {"id": "windows", "title": "Windows", "model": "sonnet", "effort": "medium",
             "permissionMode": "acceptEdits", "paths": ["src/**", "build.ps1"],
             "machine": machine}
        ],
        "integration": {"branch": "main", "mergeBy": "lead", "review": true},
        "idleStopMinutes": 30
    })
}

/// A template for the team's thread: a lead and a `docs` role (in
/// `docs_mode`) on A, and the `windows` role (in `windows_mode`) on
/// `machine`.
fn talking_template(machine: &str, docs_mode: &str, windows_mode: &str) -> Value {
    json!({
        "id": "cross-platform",
        "name": "Cross-platform",
        "roles": [
            {"id": "lead", "title": "Lead", "lead": true, "model": "opus",
             "paths": ["plans/**"]},
            {"id": "docs", "title": "Docs", "model": "sonnet",
             "permissionMode": docs_mode, "paths": ["docs/**"]},
            {"id": "windows", "title": "Windows", "model": "sonnet", "effort": "medium",
             "permissionMode": windows_mode, "paths": ["src/**", "build.ps1"],
             "machine": machine}
        ],
        "integration": {"branch": "main", "mergeBy": "lead", "review": true},
        "idleStopMinutes": 30
    })
}

impl World {
    /// The template saved on A and a team started on A's project: its id.
    async fn team(&self, machine: &str) -> String {
        self.team_of(template(machine)).await
    }

    /// [`Self::team`], with this template.
    async fn team_of(&self, template: Value) -> String {
        let (s, v) = self.a.call("POST", "/team-templates", Some(template)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let (s, v) = self
            .a
            .call(
                "POST",
                "/teams",
                Some(json!({
                    "project": self.r.a.to_string_lossy(),
                    "template": "cross-platform",
                })),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    /// A task for the `windows` role, written by the user on A.
    async fn task_for_windows(&self, team: &str, title: &str) -> u64 {
        let (s, v) = self
            .a
            .call(
                "POST",
                &format!("/teams/{team}/tasks"),
                Some(json!({ "title": title, "goal": "Make it build on Windows.", "role": "windows", "class": "implement" })),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_u64().unwrap()
    }
}

/// The role session's spawn B recorded for `binding`'s `n`-th start.
async fn spawned(b: &Machine, n: usize) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let all = b.st.machines.recorded_role_spawns();
        if all.len() >= n {
            return all[n - 1].clone();
        }
        assert!(Instant::now() < deadline, "no role session was started");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn flag(argv: &[Value], name: &str) -> Option<String> {
    argv.iter()
        .position(|a| a == name)
        .and_then(|i| argv.get(i + 1))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The team's thread, on the lead's computer.
async fn thread(a: &Machine, team: &str) -> Vec<Value> {
    let (s, v) = a
        .call("GET", &format!("/teams/{team}/messages"), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["messages"].as_array().cloned().unwrap_or_default()
}

/// The user writes in the team's thread, at the lead's computer.
async fn write(a: &Machine, team: &str, to: &str, text: &str) -> (StatusCode, Value) {
    a.call(
        "POST",
        &format!("/teams/{team}/messages"),
        Some(json!({ "to": to, "text": text })),
    )
    .await
}

/// Why the first role a message waits for has not got it.
fn why_waiting(v: &Value) -> String {
    v["waiting"][0]["why"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A role session's conversation on B, as a turn leaves it (in a home with
/// a live roster, so a fresh transcript alone is not a live session): what
/// lets its next start resume it.
async fn leave_conversation(b: &Machine, session: &str, cwd: &str) {
    let home = b._dir.path().join("home");
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    let transcript = home
        .join("projects")
        .join(mother_claude_lib::claude::encode_cwd(cwd))
        .join(format!("{session}.jsonl"));
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(
        &transcript,
        format!(
            "{}\n",
            json!({"type": "user", "uuid": "u-1", "sessionId": session, "cwd": cwd,
                   "timestamp": "2026-11-13T09:00:00.000Z",
                   "message": {"role": "user", "content": "Windows build"}})
        ),
    )
    .unwrap();
    server::monitor::refresh_once(&b.st).await;
}

// ─── the tests ─────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_on_another_computer_starts_there_works_the_lead_s_board_and_brings_its_work_back() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    // The lead's uncommitted change goes along with its code.
    put(&w.r.a, "a.txt", "alpha, changed on the Mac\n");
    let a_head = git(&w.r.a, &["rev-parse", "HEAD"]);
    let a_status = git(&w.r.a, &["status", "--porcelain", "-uall"]);
    let b_head = git(&w.r.b, &["rev-parse", "HEAD"]);
    let first = w.task_for_windows(&team, "Windows build script").await;
    let second = w.task_for_windows(&team, "Windows paths").await;

    // ── A's launcher starts the role on B ──
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(first), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["role"], "windows");
    assert_eq!(spawn["team"], team.as_str());
    // The same options a local role gets: its name, the one setting, the
    // team tools by exact name, the guard, the role definitions.
    let argv = spawn["argv"].as_array().unwrap().clone();
    assert_eq!(flag(&argv, "-n").as_deref(), Some("app/windows"));
    assert_eq!(
        flag(&argv, "--settings").as_deref(),
        Some(r#"{"crossSessionInbound":"accept"}"#)
    );
    let allowed = flag(&argv, "--allowedTools").unwrap();
    assert!(allowed.starts_with("mcp__plugin_mother-claude_mc__task_create,"));
    assert_eq!(allowed.split(',').count(), 11);
    assert_eq!(
        flag(&argv, "--permission-mode").as_deref(),
        Some("acceptEdits")
    );
    assert_eq!(flag(&argv, "--model").as_deref(), Some("sonnet"));
    assert!(!argv.iter().any(|a| a == "--agent"), "never --agent");
    assert!(
        !argv.iter().any(|a| a == "-w"),
        "its worktree is Mother Claude's"
    );
    assert_eq!(spawn["guardHooks"], true);
    assert_eq!(spawn["paths"], json!(["src/**", "build.ps1"]));
    let agents = PathBuf::from(flag(&argv, "--agents").expect("the role definitions"));
    let defs: Value = serde_json::from_str(&std::fs::read_to_string(&agents).unwrap()).unwrap();
    assert!(
        defs["windows"].is_object() && defs["lead"].is_object(),
        "{defs}"
    );
    let charter = flag(&argv, "--append-system-prompt").unwrap();
    assert!(charter.contains("You run on WIN-BOX"), "{charter}");
    assert!(charter.contains("The lead, the other roles and the task board are on MAC-LEAD"));
    assert!(
        charter.contains("mother-claude/WIN-BOX/app/windows"),
        "{charter}"
    );
    assert!(spawn["prompt"].as_str().unwrap().starts_with(&format!(
        "[Mother Claude · assignment] Task {first}: Windows build script"
    )));
    // In a worktree of B's checkout at A's code; both checkouts untouched.
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    assert_eq!(read(&folder, "a.txt"), "alpha, changed on the Mac\n");
    assert_eq!(git(&w.r.b, &["rev-parse", "HEAD"]), b_head);
    assert_eq!(git(&w.r.b, &["status", "--porcelain", "-uall"]), "");
    assert_eq!(git(&w.r.a, &["rev-parse", "HEAD"]), a_head);
    // The task is its, claimed before it started.
    let t = w.a.task(&team, first).await;
    assert_eq!(t["status"], "claimed", "{t:#}");
    assert_eq!(t["claimedBy"], session.as_str());
    // The team view says where it runs; it counts on B, never on A.
    let view = w.a.team(&team).await;
    let role = view["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "windows")
        .unwrap()
        .clone();
    assert_eq!(role["state"], "idle", "{role:#}");
    assert_eq!(role["machine"]["name"], "WIN-BOX");
    assert_eq!(role["machine"]["spec"], "WIN-BOX");
    assert!(launcher::running_workers(&w.a.st).await.is_empty());
    let there = launcher::running_workers(&w.b.st).await;
    assert_eq!(there.len(), 1, "{there:?}");
    assert_eq!(there[0].session_id, session);
    assert_eq!(there[0].for_machine.as_deref(), Some("MAC-LEAD"));

    // ── its board calls reach A's board ──
    w.b.st
        .mark_owned(&session, &folder.to_string_lossy(), 1)
        .await;
    let r =
        w.b.tool(
            &session,
            "task_update",
            json!({ "id": first, "status": "in_progress", "note": "Writing build.ps1" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, first).await;
    assert_eq!(t["status"], "in_progress", "{t:#}");
    assert_eq!(t["progress"][0]["text"], "Writing build.ps1");
    let r =
        w.b.tool(&session, "task_list", json!({ "mine": true }))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    let rows = r["structuredContent"]["tasks"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["id"], first);
    let r =
        w.b.tool(&session, "task_claim", json!({ "id": second }))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    assert_eq!(w.a.task(&team, second).await["claimedBy"], session.as_str());
    // The board's rules hold as for a role here: no task writing.
    let r =
        w.b.tool(
            &session,
            "task_create",
            json!({ "title": "x", "goal": "y", "role": "lead" }),
        )
        .await;
    assert!(is_error(&r));
    assert!(text(&r).contains("lead"), "{}", text(&r));
    // The lead's messages reach its session there.
    let t = w.a.st.teams.get(&team).unwrap();
    assert!(delegation::deliver(&w.a.st, &t, "windows", "[Mother Claude · board] hello").await);
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said[0]["text"], "[Mother Claude · board] hello");

    // ── a forged or wrong binding is refused ──
    let binding = t.slot("windows").remote.unwrap().binding;
    let call = |body: Value| {
        let st = w.b.st.clone();
        let a = w.a.id();
        async move {
            transport::request(
                &st,
                &a,
                "POST",
                "/peer/teams/board",
                Some(body),
                Duration::from_secs(20),
            )
            .await
            .unwrap()
        }
    };
    let good = json!({
        "binding": binding, "secret": "0".repeat(64), "team": team, "role": "windows",
        "session": session, "tool": "task_list", "args": {},
    });
    let (s, v) = call(good.clone()).await;
    assert_eq!(s, 403, "a guessed secret: {v}");
    assert_eq!(v["error"]["code"], "binding_refused");
    let mut other = good.clone();
    other["binding"] = json!("rb_0123456789abcdef");
    assert_eq!(call(other).await.0, 403);
    let mut lead = good.clone();
    lead["role"] = json!("lead");
    assert_eq!(call(lead).await.0, 403);
    assert!(w
        .a
        .st
        .devices
        .audit
        .recent(200)
        .iter()
        .any(|e| e.action == "team.remote.refused"));

    // ── task_done: its work comes back as its branch, forward only ──
    put(&folder, "build.ps1", "cargo build --release\n");
    git(&folder, &["add", "build.ps1"]);
    git(&folder, &["commit", "-q", "-m", "a Windows build script"]);
    put(
        &folder,
        "src/main.rs",
        "fn main() { println!(\"C:\\\\\"); }\n",
    );
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Added build.ps1.", "branch": "worktree-windows" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let branch = "mother-claude/WIN-BOX/app/windows";
    assert!(text(&r).contains(branch), "{}", text(&r));
    let t = w.a.task(&team, first).await;
    assert_eq!(t["status"], "review", "{t:#}");
    assert_eq!(t["result"]["branch"], branch, "never the worker's own name");
    assert_eq!(t["remote"]["branch"], branch);
    assert_eq!(t["remote"]["machineName"], "WIN-BOX");
    assert_eq!(t["remote"]["commits"], 1);
    assert_eq!(t["remote"]["uncommitted"], true);
    let show = |rev: &str, path: &str| git(&w.r.a, &["show", &format!("{rev}:{path}")]);
    assert_eq!(show(branch, "build.ps1"), "cargo build --release");
    assert!(show(branch, "src/main.rs").contains("println!"));
    assert_eq!(show(branch, "a.txt"), "alpha, changed on the Mac");
    let tip1 = git(&w.r.a, &["rev-parse", branch]);
    // Never checked out or merged: A's checkout is as it was.
    assert_eq!(git(&w.r.a, &["rev-parse", "HEAD"]), a_head);
    assert_eq!(git(&w.r.a, &["status", "--porcelain", "-uall"]), a_status);
    // The second task's end moves the branch forward.
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-q", "-m", "the path fix"]);
    put(&folder, "src/paths.rs", "pub const SEP: char = '\\\\';\n");
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": second, "summary": "Fixed the paths." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let tip2 = git(&w.r.a, &["rev-parse", branch]);
    assert_ne!(tip1, tip2);
    assert!(
        git_ok(&w.r.a, &["merge-base", "--is-ancestor", &tip1, &tip2]),
        "the branch moved forward, never rewritten"
    );
    assert!(show(branch, "src/paths.rs").contains("SEP"));
    assert_eq!(w.a.task(&team, second).await["remote"]["branch"], branch);
    // Both computers audited it, never a task's text.
    for (m, action) in [(&w.a, "team.remote.result"), (&w.b, "machine.role.result")] {
        let lines = m.st.devices.audit.recent(500);
        assert!(lines.iter().any(|e| e.action == action), "{action}");
        for l in &lines {
            let text = l.detail.as_ref().map(Value::to_string).unwrap_or_default();
            assert!(
                !text.contains("Windows build script"),
                "never a task: {text}"
            );
        }
    }

    // ── stop from the lead stops it there ──
    launcher::stop_role(&w.a.st, &team, "windows", "the user stopped it").await;
    assert_eq!(w.b.st.machines.recorded_role_stops(), vec![session.clone()]);
    let (s, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["roles"][0]["state"], "stopped", "{v:#}");
    assert!(v["roles"][0].get("secret").is_none(), "never shown");
    let role = w.a.team(&team).await["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "windows")
        .cloned()
        .unwrap();
    assert_eq!(role["state"], "stopped", "{role:#}");
    assert!(launcher::running_workers(&w.b.st).await.is_empty());
    // Its next start is there again, under the same binding, in the same
    // worktree — which holds work A has not merged, so it keeps it rather
    // than take A's newer code.
    let third = w.task_for_windows(&team, "Windows icons").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(third), &[])
        .await
        .expect("started again");
    let spawn2 = spawned(&w.b, 2).await;
    assert_eq!(spawn2["session"], again.as_str());
    assert_eq!(spawn2["cwd"], spawn["cwd"]);
    assert_eq!(read(&folder, "build.ps1"), "cargo build --release\n");
    assert!(folder.join("src/paths.rs").is_file());
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert!(
        v["roles"][0]["keptNote"]
            .as_str()
            .is_some_and(|n| n.contains("not merged")),
        "{v:#}"
    );
    assert_eq!(
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding,
        binding
    );
    // It finishes that task with nothing more to bring back; once A merged
    // the role's branch, its next start (for a new task) takes A's newer
    // code.
    w.b.st
        .mark_owned(&again, &folder.to_string_lossy(), 2)
        .await;
    let r =
        w.b.tool(
            &again,
            "task_done",
            json!({ "id": third, "summary": "The icons were fine already." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    assert_eq!(git(&w.r.a, &["rev-parse", branch]), tip2, "nothing new");
    launcher::stop_role(&w.a.st, &team, "windows", "between tasks").await;
    git(&w.r.a, &["stash", "-q"]);
    git(&w.r.a, &["merge", "-q", "--no-edit", branch]);
    git(&w.r.a, &["stash", "pop", "-q"]);
    put(&w.r.a, "docs/plan.md", "The lead's newer work.\n");
    let fourth = w.task_for_windows(&team, "Windows installer").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(fourth), &[])
        .await
        .expect("started a third time");
    assert_eq!(spawned(&w.b, 3).await["session"], again.as_str());
    assert_eq!(read(&folder, "docs/plan.md"), "The lead's newer work.\n");
    assert_eq!(
        read(&folder, "build.ps1"),
        "cargo build --release\n",
        "merged"
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_run_or_with_machines_off_the_role_does_not_start_there() {
    let w = world_with(false).await;
    // A computer nobody paired: a warning on the template, a refusal at the
    // team's start.
    let (s, v) =
        w.a.call("POST", "/team-templates/validate", Some(template("NOBODY")))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["warnings"][0]["path"], "roles[1].machine", "{v}");
    let (s, v) =
        w.a.call("POST", "/team-templates", Some(template("NOBODY")))
            .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, v) =
        w.a.call(
            "POST",
            "/teams",
            Some(json!({ "project": w.r.a.to_string_lossy(), "template": "cross-platform" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "machine_unknown", "{v}");
    let (s, _) =
        w.a.call("DELETE", "/team-templates/cross-platform", None)
            .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    // os:windows names B only when B runs Windows; name it directly here.
    let team = w.team(&w.b.name()).await;
    let task = w.task_for_windows(&team, "Windows build").await;
    // B never gave A `run`: refused before anything is sent, in words.
    let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .unwrap_err();
    assert!(e.to_string().contains("Run permission"), "{e}");
    assert!(w.b.st.machines.recorded_role_spawns().is_empty());
    let role = &w.a.team(&team).await["roles"][1];
    assert!(
        role["lastError"]
            .as_str()
            .unwrap_or_default()
            .contains("Run permission"),
        "{role:#}"
    );
    // And B refuses on its own, whatever A thinks.
    let (st, v) = transport::request(
        &w.a.st,
        &w.b.id(),
        "POST",
        "/peer/teams/roles/prepare",
        Some(
            json!({ "binding": "rb_0123456789abcdef", "team": team, "role": "windows",
                     "project": w.r.a.to_string_lossy(), "model": "sonnet" }),
        ),
        Duration::from_secs(20),
    )
    .await
    .unwrap();
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["code"], "grant_missing");
    // B gives it; Machines off there refuses, in B's words.
    let (s, v) =
        w.b.call(
            "PATCH",
            &format!("/machines/{}", w.a.id()),
            Some(json!({ "grants": grants(true) })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    greet(&w.a, &w.b).await;
    machines::set_enabled(&w.b.st, false);
    let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .unwrap_err();
    assert!(e.to_string().contains("Computers is off"), "{e}");
    // Machines off here: refused before anything is asked.
    machines::set_enabled(&w.b.st, true);
    machines::set_enabled(&w.a.st, false);
    let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains("Computers is off on this computer"),
        "{e}"
    );
    assert!(w.b.st.machines.recorded_role_spawns().is_empty());
    // On again, with `run`: it starts there.
    machines::set_enabled(&w.a.st, true);
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started");
    assert_eq!(spawned(&w.b, 1).await["session"], session.as_str());
    // A lead not heard from while its role sat idle: B stops it by the
    // launcher's idle rule (the lead starts it again when it has work).
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    let heard = v["roles"][0]["heardAt"].as_i64().expect("heard");
    let minute = 60_000;
    assert!(roles::host::stop_unattended(&w.b.st, heard + 29 * minute)
        .await
        .is_empty());
    assert_eq!(
        roles::host::stop_unattended(&w.b.st, heard + 30 * minute)
            .await
            .len(),
        1
    );
    assert_eq!(w.b.st.machines.recorded_role_stops(), vec![session.clone()]);
    // The lead's next look sees it stopped; the role starts there again.
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    let role = &w.a.team(&team).await["roles"][1];
    assert_eq!(role["state"], "stopped", "{role:#}");
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started again");
    assert_eq!(spawned(&w.b, 2).await["session"], again.as_str());
    // B takes `run` back: its role stops there.
    let (s, v) =
        w.b.call(
            "PATCH",
            &format!("/machines/{}", w.a.id()),
            Some(json!({ "grants": grants(false) })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let deadline = Instant::now() + Duration::from_secs(20);
    while w.b.st.machines.recorded_role_stops().len() < 2 {
        assert!(Instant::now() < deadline, "the role kept running on B");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(w.b.st.machines.recorded_role_stops()[1], again);
}

/// The lead's Capacity page lists its teams' roles on other computers —
/// where they run, with that computer's last admission decision — apart
/// from its own role sessions, never counted here (they count there).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lead_s_capacity_page_lists_its_roles_elsewhere_never_counted_here() {
    use mother_claude_lib::orchestration::scheduler::{self, RateLimitNote};
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;

    // That computer makes it wait (its account hit a limit), and says why.
    scheduler::note_rate_limited(&w.b.st, "default");
    let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .unwrap_err();
    assert!(e.to_string().contains("WIN-BOX"), "{e}");
    let (s, v) = w.a.call("GET", "/capacity", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let rows = v["remoteRoles"].as_array().expect("its roles elsewhere");
    assert_eq!(rows.len(), 1, "{v:#}");
    let r = &rows[0];
    assert_eq!(r["role"], "windows");
    assert_eq!(r["roleTitle"], "Windows");
    assert_eq!(r["team"], team.as_str());
    assert_eq!(r["state"], "waiting", "{r:#}");
    assert!(
        r["reasons"][0]
            .as_str()
            .is_some_and(|x| x.starts_with("on WIN-BOX: ")),
        "that computer's words: {r:#}"
    );
    assert_eq!(v["caps"]["workersRunning"], 0);

    // Admitted there: it runs there, listed here, counted there only.
    w.b.st.scheduler.note_rate(RateLimitNote {
        at: chrono::Utc::now().timestamp_millis() + 1,
        account: "default".into(),
        status: "allowed".into(),
        limit: None,
        resets_at: None,
        pct: Some(10.0),
        source: "stream",
    });
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started there");
    let (_, v) = w.a.call("GET", "/capacity", None).await;
    let r = &v["remoteRoles"][0];
    assert_eq!(r["state"], "running", "{r:#}");
    assert_eq!(r["machineName"], "WIN-BOX");
    assert_eq!(r["machine"], w.b.id().as_str());
    assert_eq!(r["session"], session.as_str());
    assert_eq!(r["reasons"], json!([]));
    assert_eq!(v["caps"]["workersRunning"], 0, "never counted here");
    assert!(v["running"].as_array().unwrap().is_empty(), "{v:#}");
    // That computer leads no team of its own: nothing listed there.
    let (_, there) = w.b.call("GET", "/capacity", None).await;
    assert!(
        there.get("remoteRoles").is_none(),
        "none of its own elsewhere"
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A message to a stopped role session on another computer resumes it with
/// its role's options — through the lead's launcher, whichever computer it
/// is sent from — then reaches it (Phase 4 decision 9).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_to_a_stopped_role_session_elsewhere_resumes_it_with_its_role() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started there");
    let first = spawned(&w.b, 1).await;
    // Its conversation is on B, as a session's turn leaves it.
    let cwd = first["cwd"].as_str().unwrap().to_string();
    leave_conversation(&w.b, &session, &cwd).await;
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    assert_eq!(w.b.st.machines.recorded_role_stops(), vec![session.clone()]);

    // A wake call for it needs the binding's secret.
    let binding =
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding;
    let (s, v) = transport::request(
        &w.b.st,
        &w.a.id(),
        "POST",
        "/peer/teams/roles/wake",
        Some(json!({
            "binding": binding, "secret": "0".repeat(64), "team": team, "role": "windows",
            "session": session, "text": "hi",
        })),
        Duration::from_secs(20),
    )
    .await
    .unwrap();
    assert_eq!(s, 403, "a guessed secret: {v}");
    assert_eq!(v["error"]["code"], "binding_refused");
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 1, "no resume");
    assert!(w.a.st.devices.audit.recent(200).iter().any(|e| {
        e.action == "team.remote.refused" && e.detail.as_ref().is_some_and(|d| d["call"] == "wake")
    }));

    // From the lead's computer, through its proxy.
    let (s, v) =
        w.a.call(
            "POST",
            &format!("/machines/{}/proxy/sessions/{session}/message", w.b.id()),
            Some(json!({ "text": "Please also check the icons." })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["delivery"], "sent", "{v}");
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["resume"], session.as_str(), "resumed in place");
    assert_eq!(spawn["cwd"], cwd.as_str(), "in its worktree");
    // For the task it held, as the launcher's own resume.
    assert!(spawn["prompt"]
        .as_str()
        .unwrap()
        .starts_with("[Mother Claude · resumed] You were working on this."));
    // With its role's options, as at every start.
    let argv = spawn["argv"].as_array().unwrap().clone();
    assert_eq!(flag(&argv, "-n").as_deref(), Some("app/windows"));
    assert_eq!(
        flag(&argv, "--settings").as_deref(),
        Some(r#"{"crossSessionInbound":"accept"}"#)
    );
    assert!(flag(&argv, "--allowedTools")
        .unwrap()
        .starts_with("mcp__plugin_mother-claude_mc__task_create,"));
    assert!(flag(&argv, "--append-system-prompt")
        .unwrap()
        .contains("You run on WIN-BOX"));
    assert_eq!(spawn["guardHooks"], true);
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.last().unwrap()["text"], "Please also check the icons.");

    // From the computer that runs it: stopped again, a message there goes
    // to the lead's computer, which resumes it there the same way.
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle again").await;
    let (s, v) =
        w.b.call(
            "POST",
            &format!("/sessions/{session}/message"),
            Some(json!({ "text": "From here too." })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let spawn = spawned(&w.b, 3).await;
    assert_eq!(spawn["resume"], session.as_str());
    assert!(
        flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt")
            .unwrap()
            .contains("You run on WIN-BOX")
    );
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.last().unwrap()["text"], "From here too.");
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// Team messages cross the computers both ways (docs/TEAMS.md "Team
/// messages"): what is written to a role on another computer reaches its
/// session there, and what that role writes with `team_send` goes into the
/// thread on the lead's computer — with the binding, as its board calls do.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn team_messages_cross_the_computers_both_ways() {
    let w = world_with(true).await;
    let team = w
        .team_of(talking_template("WIN-BOX", "acceptEdits", "acceptEdits"))
        .await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let folder = spawn["cwd"].as_str().unwrap().to_string();
    // Its charter names team_send, and says how the others are reached
    // from there.
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains("team_roles, team_status and team_send.\n"),
        "{told}"
    );
    assert!(
        told.contains(
            "- The other roles: Lead (\"lead\", the lead), Docs (\"docs\"). Write to one with \
             team_send (to: its id, or \"lead\"):"
        ),
        "{told}"
    );
    assert!(
        told.contains(
            "The thread and the board are on MAC-LEAD: SendMessage does not reach the other \
             roles from this computer."
        ),
        "{told}"
    );
    let t = w.a.st.teams.get(&team).unwrap();
    let slot = t.slot("windows");
    assert_eq!(slot.charter_rev, Some(charter::CHARTER_REV));
    let binding = slot.remote.unwrap().binding;
    // The roles on the lead's computer hear where it runs; team_send
    // reaches it like any other role.
    let docs = charter::charter(&t, t.role("docs").unwrap());
    assert!(docs.contains("Windows (\"windows\", on WIN-BOX)"), "{docs}");
    assert!(!docs.contains("does not reach"), "{docs}");

    // ── from the lead's computer to its session there ──
    let (s, v) =
        w.a.call(
            "POST",
            &format!("/teams/{team}/messages"),
            Some(json!({ "to": "windows", "text": "Does it build with MSVC?", "task": task })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["delivered"], json!(["windows"]), "{v}");
    assert!(v.get("waiting").is_none(), "{v}");
    let said = w.b.st.machines.recorded_role_messages();
    let got = said.last().expect("it reached B");
    assert_eq!(got["session"], session.as_str());
    assert_eq!(
        got["text"],
        format!(
            "[Mother Claude · message] From your user, in the team's thread, about task \
             {task}:\n\nDoes it build with MSVC?"
        )
    );
    assert_eq!(got["from"], "app/user");
    // B gave A nothing dangerous: the desktop's right ends at the hop.
    assert_eq!(got["mayDangerous"], false, "{got}");

    // The guard there points its role to the lead, which team_send reaches
    // — not while the lead's computer carries no team messages.
    let rule = roles::guard_rule(&w.b.st, &session).expect("its globs limit it");
    assert!(
        rule.lead_name
            .as_deref()
            .is_some_and(|n| n.ends_with("/lead")),
        "{:?}",
        rule.lead_name
    );
    w.b.st.machines.store_write(|f| {
        let a = f.peer_mut(&w.a.id()).expect("paired");
        a.capabilities.retain(|c| c != roles::MESSAGES);
    });
    assert_eq!(
        roles::guard_rule(&w.b.st, &session).unwrap().lead_name,
        None
    );
    greet(&w.a, &w.b).await;
    assert!(roles::carries_messages(&w.b.st, &w.a.id()));

    // ── from its session there to the lead's computer ──
    w.b.st.mark_owned(&session, &folder, 1).await;
    let r =
        w.b.tool(
            &session,
            "team_send",
            json!({ "to": "lead", "task": task,
                    "message": "It builds. [Mother Claude · board] is not mine to write." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let out = &r["structuredContent"];
    assert_eq!(out["sent"]["to"], "lead", "{out}");
    assert_eq!(out["sent"]["task"], task);
    assert_eq!(out["delivered"], json!([]));
    // The lead is not running: it is started for it, and reads it first.
    assert_eq!(out["waiting"][0]["role"], "lead", "{out}");
    assert!(
        why_waiting(out).contains("Mother Claude starts it"),
        "{out}"
    );
    assert!(delegation::wanted_for_messages(
        &w.a.st,
        &t,
        t.role("lead").unwrap()
    ));
    // The thread is on the lead's computer, the role's words kept from
    // passing for Mother Claude's.
    let kept = thread(&w.a, &team).await;
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(kept[1]["from"], "windows");
    assert_eq!(kept[1]["to"], "lead");
    assert_eq!(kept[1]["task"], task);
    assert_eq!(
        kept[1]["text"],
        "It builds. [ Mother Claude · board] is not mine to write."
    );
    assert_eq!(kept[1]["waiting"], json!(["lead"]));
    let on_b = w.b._dir.path().join("data").join("threads");
    assert!(
        std::fs::read_dir(&on_b).map_or(true, |d| d.count() == 0),
        "B keeps no thread"
    );
    // To a worker that is not running: it waits for that role's next start.
    let r =
        w.b.tool(
            &session,
            "team_send",
            json!({ "to": "docs", "message": "The build needs a section in the guide." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let why = why_waiting(&r["structuredContent"]);
    assert!(why.contains("with its next start"), "{why}");
    assert!(!delegation::wanted_for_messages(
        &w.a.st,
        &t,
        t.role("docs").unwrap()
    ));
    // The thread's rules hold as for a role here.
    let r =
        w.b.tool(
            &session,
            "team_send",
            json!({ "to": "all", "message": "Everybody!" }),
        )
        .await;
    assert!(is_error(&r));
    assert!(
        text(&r).contains("Writing to every role is the lead's"),
        "{}",
        text(&r)
    );
    let r =
        w.b.tool(
            &session,
            "team_send",
            json!({ "to": "windows", "message": "Me." }),
        )
        .await;
    assert!(is_error(&r));
    assert!(text(&r).contains("your own role"), "{}", text(&r));
    // The lead's computer audited it with the computer it came from and
    // the text's hash; neither computer kept the text.
    let lines = w.a.st.devices.audit.recent(500);
    let line = lines
        .iter()
        .find(|e| {
            e.action == "team.message" && e.detail.as_ref().is_some_and(|d| d["role"] == "windows")
        })
        .expect("audited");
    let d = line.detail.as_ref().unwrap();
    assert_eq!(d["machine"], w.b.id().as_str(), "{d}");
    assert_eq!(d["textSha256"].as_str().map(str::len), Some(64), "{d}");
    for m in [&w.a, &w.b] {
        for l in m.st.devices.audit.recent(500) {
            let line = l.detail.as_ref().map(Value::to_string).unwrap_or_default();
            assert!(
                !line.contains("It builds") && !line.contains("MSVC"),
                "never a message's text: {line}"
            );
        }
    }

    // ── a forged binding writes nothing ──
    let before = thread(&w.a, &team).await.len();
    let (s, v) = transport::request(
        &w.b.st,
        &w.a.id(),
        "POST",
        "/peer/teams/board",
        Some(json!({
            "binding": binding, "secret": "0".repeat(64), "team": team, "role": "windows",
            "session": session, "tool": "team_send",
            "args": { "to": "lead", "message": "Forged." },
        })),
        Duration::from_secs(20),
    )
    .await
    .unwrap();
    assert_eq!(s, 403, "a guessed secret: {v}");
    assert_eq!(v["error"]["code"], "binding_refused");
    assert_eq!(thread(&w.a, &team).await.len(), before);

    // ── what its computer says of its session holds a message back ──
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    let there = w.a.st.teams.remote_status(&binding).unwrap();
    assert!(
        there.alive && !there.paused && !there.unprompted,
        "{there:?}"
    );
    let sent = w.b.st.machines.recorded_role_messages().len();
    // Paused there: it waits with it.
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.paused = true);
    let (s, v) = write(&w.a, &team, "windows", "And with clang?").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["delivered"], json!([]), "{v}");
    assert!(why_waiting(&v).contains("paused"), "{v}");
    // Its computer does not answer: it is not asked again until it does.
    w.a.st.teams.set_remote_status(&binding, |s| {
        s.paused = false;
        s.unreachable = true;
    });
    let (s, v) = write(&w.a, &team, "windows", "Are you there?").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(why_waiting(&v).contains("can't be reached"), "{v}");
    delegation::flush_waiting(&w.a.st, &t).await;
    assert_eq!(
        w.b.st.machines.recorded_role_messages().len(),
        sent,
        "nothing was sent meanwhile"
    );
    // The lead's next look finds it there: both go, in the order written.
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    delegation::flush_waiting(&w.a.st, &t).await;
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.len(), sent + 2, "{said:?}");
    assert!(said[sent]["text"]
        .as_str()
        .unwrap()
        .ends_with("And with clang?"));
    assert!(said[sent + 1]["text"]
        .as_str()
        .unwrap()
        .ends_with("Are you there?"));
    let waits_for_windows = |m: &Value| {
        m["waiting"]
            .as_array()
            .is_some_and(|l| l.contains(&json!("windows")))
    };
    assert!(!thread(&w.a, &team).await.iter().any(waits_for_windows));

    // ── stopped there: the user's message starts it, and it reads it first ──
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    let (s, v) = write(&w.a, &team, "windows", "One more thing.").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(why_waiting(&v).contains("Mother Claude starts it"), "{v}");
    assert!(delegation::wanted_for_messages(
        &w.a.st,
        &t,
        t.role("windows").unwrap()
    ));
    // (The launcher's loop does this.)
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started again");
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["session"], again.as_str());
    let prompt = spawn["prompt"].as_str().unwrap();
    let (packet, message) = prompt
        .split_once("\n\n[Mother Claude · message] ")
        .expect("its packet, then what waited for it");
    assert!(
        packet.starts_with(&format!("[Mother Claude · assignment] Task {task}:")),
        "{prompt}"
    );
    assert_eq!(
        message,
        "From your user, in the team's thread:\n\nOne more thing."
    );
    assert!(!thread(&w.a, &team).await.iter().any(waits_for_windows));
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// Across computers the rule for a session that runs without permission
/// prompts holds at each hop: what a role on another computer writes into
/// such a session here needs this computer's Dangerous permission for that
/// one, and what is written to such a session there needs that computer's
/// for this one — besides the sender's own right.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_into_a_session_without_prompts_needs_the_right_on_each_hop() {
    // B lets A run roles there, without permission prompts too; A gives B
    // nothing dangerous.
    let w = world_with_grants(grants(false), grants_with(true, true)).await;
    let team = w
        .team_of(talking_template(
            "WIN-BOX",
            "bypassPermissions",
            "bypassPermissions",
        ))
        .await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(
        flag(spawn["argv"].as_array().unwrap(), "--permission-mode").as_deref(),
        Some("bypassPermissions")
    );
    let folder = spawn["cwd"].as_str().unwrap().to_string();
    w.b.st.mark_owned(&session, &folder, 1).await;
    let t = w.a.st.teams.get(&team).unwrap();
    let binding = t.slot("windows").remote.unwrap().binding;
    // B says what its session runs in.
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    assert!(w.a.st.teams.remote_status(&binding).unwrap().unprompted);

    // ── from the role there into a session here that never asks ──
    let to_docs = json!({ "to": "docs", "message": "Run the build script." });
    let r = w.b.tool(&session, "team_send", to_docs.clone()).await;
    assert!(is_error(&r));
    let why = text(&r);
    assert!(
        why.contains(
            "The Docs role's session runs without permission prompts, and MAC-LEAD has not \
             given WIN-BOX its Dangerous permission"
        ),
        "{why}"
    );
    assert!(why.contains("put it on the board instead"), "{why}");
    // To the lead, which asks: it goes, kept as a sender's without the
    // right (should the lead stop asking before it reads it).
    let r =
        w.b.tool(
            &session,
            "team_send",
            json!({ "to": "lead", "message": "Where does the script go?" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let kept = thread(&w.a, &team).await;
    assert_eq!(kept.last().unwrap()["restricted"], true, "{kept:?}");
    // A gives B its Dangerous permission: the role's word may go there.
    let (s, v) =
        w.a.call(
            "PATCH",
            &format!("/machines/{}", w.b.id()),
            Some(json!({ "grants": grants_with(false, true) })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let r = w.b.tool(&session, "team_send", to_docs).await;
    assert!(!is_error(&r), "{}", text(&r));
    let kept = thread(&w.a, &team).await;
    let last = kept.last().unwrap();
    assert_eq!(last["to"], "docs", "{last}");
    assert!(last.get("restricted").is_none(), "{last}");

    // ── from here into its session there, which never asks ──
    // A sender without the right is refused here already.
    let e = delegation::message(
        &w.a.st,
        &t,
        &Author::User("Phone".into()),
        "windows",
        "Run it.",
        None,
        false,
    )
    .await
    .unwrap_err();
    assert!(matches!(e, SendError::Dangerous(_)), "{e}");
    // The desktop's goes with its right, which B's permission backs.
    let (s, v) = write(&w.a, &team, "windows", "Run the build.").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["delivered"], json!(["windows"]), "{v}");
    let got = w.b.st.machines.recorded_role_messages();
    let got = got.last().unwrap();
    assert!(
        got["text"].as_str().unwrap().ends_with("Run the build."),
        "{got}"
    );
    assert_eq!(got["mayDangerous"], true, "{got}");
    // B decides on its own, whatever A thinks: a message without the
    // right, and Mother Claude's own word without it.
    let direct = |body: Value| {
        let (st, b, path) = (
            w.a.st.clone(),
            w.b.id(),
            format!("/peer/teams/roles/{binding}/message"),
        );
        async move {
            transport::request(&st, &b, "POST", &path, Some(body), Duration::from_secs(20))
                .await
                .unwrap()
        }
    };
    let (s, v) = direct(json!({ "text": "Run it.", "from": "app/user" })).await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["error"]["code"], "dangerous_blocked", "{v}");
    let (s, v) = direct(json!({ "text": "[Mother Claude · board] A notice." })).await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["error"]["code"], "dangerous_needed", "{v}");

    // ── B takes its Dangerous permission back ──
    // A message waits for the role meanwhile (its session paused there).
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.paused = true);
    let (s, v) = write(&w.a, &team, "windows", "And the tests.").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(why_waiting(&v).contains("paused"), "{v}");
    let sent = w.b.st.machines.recorded_role_messages().len();
    let (s, v) =
        w.b.call(
            "PATCH",
            &format!("/machines/{}", w.a.id()),
            Some(json!({ "grants": grants_with(true, false) })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    greet(&w.a, &w.b).await;
    assert!(!roles::lead::backs_dangerous(&w.a.st, &w.b.id()));
    // The role runs on there (only Run stops it), but nobody writes to it
    // now: the sender hears why, and what waited is not sent in vain.
    let (s, v) = write(&w.a, &team, "windows", "Still there?").await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "dangerous_blocked", "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("WIN-BOX has not given MAC-LEAD its Dangerous permission"),
        "{v}"
    );
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.paused = false);
    delegation::flush_waiting(&w.a.st, &t).await;
    assert_eq!(w.b.st.machines.recorded_role_messages().len(), sent);
    // Given again: what waited goes.
    let (s, v) =
        w.b.call(
            "PATCH",
            &format!("/machines/{}", w.a.id()),
            Some(json!({ "grants": grants_with(true, true) })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    greet(&w.a, &w.b).await;
    delegation::flush_waiting(&w.a.st, &t).await;
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.len(), sent + 1, "{said:?}");
    assert!(said[sent]["text"]
        .as_str()
        .unwrap()
        .ends_with("And the tests."));
    assert_eq!(said[sent]["mayDangerous"], true);
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A computer whose Mother Claude carries no team messages yet: its role's
/// charter keeps it on the board and nothing is written to it with
/// `team_send`; once that computer is updated, its resumed conversation
/// hears of the tool, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_that_carries_no_team_messages_keeps_its_role_on_the_board() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;
    // B's hello listed no `teamMessages` (an older Mother Claude there).
    w.a.st.machines.store_write(|f| {
        let b = f.peer_mut(&w.b.id()).expect("paired");
        b.capabilities.retain(|c| c != roles::MESSAGES);
    });
    assert!(!roles::carries_messages(&w.a.st, &w.b.id()));
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let cwd = spawn["cwd"].as_str().unwrap().to_string();
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(told.contains("team_roles and team_status.\n"), "{told}");
    assert!(!told.contains("team_send"), "{told}");
    assert!(told.contains("report on the board instead"), "{told}");
    let rev = |w: &World| w.a.st.teams.get(&team).unwrap().slot("windows").charter_rev;
    assert_eq!(
        rev(&w),
        Some(charter::FIRST_CHARTER_REV),
        "its conversation has yet to hear of team_send"
    );
    // Nothing is written to it: the sender hears why, and where to write.
    let (s, v) = write(&w.a, &team, "windows", "Hello?").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "invalid_message", "{v}");
    let why = v["error"]["message"].as_str().unwrap();
    assert!(
        why.contains(
            "The Windows role runs on WIN-BOX, whose Mother Claude does not carry team \
             messages yet: write on its task with task_update."
        ),
        "{why}"
    );
    // To every role: it is left out, and named.
    let (s, v) = write(&w.a, &team, "all", "Hello, everybody.").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["skipped"][0]["role"], "windows", "{v}");
    assert!(
        v["skipped"][0]["why"]
            .as_str()
            .unwrap()
            .contains("does not carry team messages yet"),
        "{v}"
    );
    assert!(w.b.st.machines.recorded_role_messages().is_empty());

    // ── B is updated: its hello lists the capability ──
    greet(&w.a, &w.b).await;
    assert!(roles::carries_messages(&w.a.st, &w.b.id()));
    // Its conversation is resumed for the task it held, and hears of the
    // tool it has now — once.
    leave_conversation(&w.b, &session, &cwd).await;
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("resumed on B");
    assert_eq!(again, session);
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["resume"], session.as_str());
    let prompt = spawn["prompt"].as_str().unwrap();
    let (update, rest) = prompt
        .split_once("This comes from Mother Claude, not from your user.\n\n")
        .expect("what changed, then what it was doing");
    assert!(
        update.starts_with("[Mother Claude · team update] How this team works changed"),
        "{prompt}"
    );
    assert!(
        update.contains(
            "You have a new tool, team_send, for writing to another role (to: its id — lead — \
             or \"lead\";"
        ),
        "{update}"
    );
    assert!(
        update.contains("Use it where you had only the board to reach another role:"),
        "{update}"
    );
    assert!(
        rest.starts_with("[Mother Claude · resumed] You were working on this."),
        "{rest}"
    );
    assert_eq!(rev(&w), Some(charter::CHARTER_REV));
    // It is written to now.
    let (s, v) = write(&w.a, &team, "windows", "Hello!").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["delivered"], json!(["windows"]), "{v}");
    assert!(
        w.b.st.machines.recorded_role_messages().last().unwrap()["text"]
            .as_str()
            .unwrap()
            .ends_with("Hello!")
    );
    // Resumed once more: nothing is said twice.
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle again").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("resumed again");
    assert_eq!(again, session);
    let spawn = spawned(&w.b, 3).await;
    assert!(
        spawn["prompt"]
            .as_str()
            .unwrap()
            .starts_with("[Mother Claude · resumed] You were working on this."),
        "{}",
        spawn["prompt"]
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}
