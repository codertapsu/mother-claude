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
//!
//! A role **in place** (docs/TEAMS.md "A role in a folder of another
//! computer"): the team names a folder of B, and the role's session is
//! recorded there in that folder itself — Claude Code would make its
//! worktree (`-w`), which a test makes by hand. No code crosses, and
//! nothing of B's folder is ever removed.

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::machines::grants::{Grant, GrantPair};
use mother_claude_lib::machines::work::roles;
use mother_claude_lib::machines::{self, code::GitRunner, transport};
use mother_claude_lib::orchestration::delegation::{Author, SendError};
use mother_claude_lib::orchestration::{
    board, charter, delegation, gate, launcher, needs, teams, work,
};
use mother_claude_lib::server::{self, auth::Auth, Ingress};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};
use tempfile::TempDir;

/// The process-wide part, once: a test home's `.claude.json` is inside
/// `CLAUDE_CONFIG_DIR`, never the user's own, and no `claude` can start.
fn isolate() {
    static ONCE: OnceLock<PathBuf> = OnceLock::new();
    ONCE.get_or_init(|| {
        let dir = kept::tempdir().unwrap().keep();
        std::env::set_var("CLAUDE_CONFIG_DIR", dir.join("unused-config"));
        std::env::set_var("MOTHER_CLAUDE_CLI", dir.join("no-claude-here"));
        dir
    });
}

/// How long to wait for what takes at most `secs` seconds on a Mac: a busy
/// PC takes its time to start each PowerShell and each git.
fn patience(secs: u64) -> Duration {
    Duration::from_secs(if cfg!(windows) { 3 * secs } else { secs })
}

struct Machine {
    st: AppState,
    url: String,
    _dir: TempDir,
}

async fn machine(lookup: &MemoryLookup, name: &str) -> Machine {
    isolate();
    machine_in(lookup, name, kept::tempdir().unwrap()).await
}

/// A computer whose data and Claude home are in `dir`: a new one, or one
/// that starts again.
async fn machine_in(lookup: &MemoryLookup, name: &str, dir: TempDir) -> Machine {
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
        let deadline = Instant::now() + patience(45);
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

/// `m` runs an older Mother Claude, one without `missing`: `peer` knows it
/// at once, and every hello of `m`'s says so — the presence loop greets
/// every 20 s, and would otherwise tell `peer` all `m` has again in the
/// middle of a test. [`updated`] ends it.
fn older(m: &Machine, peer: &Machine, missing: &[&str]) {
    let caps = machines::protocol::CAPABILITIES
        .iter()
        .filter(|c| !missing.contains(c))
        .map(|c| c.to_string())
        .collect();
    m.st.machines.advertise_capabilities(Some(caps));
    peer.st.machines.store_write(|f| {
        let r = f.peer_mut(&m.id()).expect("paired");
        r.capabilities.retain(|c| !missing.contains(&c.as_str()));
    });
}

/// `m` is updated: its hellos list all it has again (the next greet tells
/// its peer).
fn updated(m: &Machine) {
    m.st.machines.advertise_capabilities(None);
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

/// `m` lets `peer` run and not drive: grants no screen saves (saved ones
/// are normalized: running needs driving), as a `machines.json` written by
/// hand could hold. A `greet` afterwards tells `peer`.
fn run_without_control(m: &Machine, peer: &str) {
    m.st.machines.store_write(|f| {
        let p = f.peer_mut(peer).expect("paired");
        p.grants.control = GrantPair::both(false);
    });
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
    let tmp = kept::tempdir().unwrap();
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
    lookup: MemoryLookup,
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
    let deadline = Instant::now() + patience(45);
    while machines::roots::map_here(&b.st, &ida, &a_folder).is_none() {
        assert!(Instant::now() < deadline, "the root never reached B");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    World { a, b, r, lookup }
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

/// A template whose `windows` role works on `machine`, where its `checker`
/// role reviews that work (the stage `check`).
fn reviewed_template(machine: &str) -> Value {
    json!({
        "id": "cross-platform",
        "name": "Cross-platform",
        "roles": [
            {"id": "lead", "title": "Lead", "lead": true, "model": "opus",
             "paths": ["docs/**"]},
            {"id": "windows", "title": "Windows", "model": "sonnet", "effort": "medium",
             "permissionMode": "acceptEdits", "paths": ["src/**", "build.ps1"],
             "machine": machine},
            {"id": "checker", "title": "Checker", "model": "opus", "readOnly": true,
             "machine": machine}
        ],
        "review": {"stages": [{"id": "check", "by": "checker"}]},
        "integration": {"branch": "main", "mergeBy": "lead", "review": true},
        "idleStopMinutes": 30
    })
}

/// A template with two folders besides the home folder — `api` and an
/// optional `tools` — whose `windows` role works in `api` (in a worktree
/// of its own when `worktree`) and may also use `tools` and the home folder.
fn in_place_template(id: &str, worktree: bool) -> Value {
    json!({
        "id": id,
        "name": "Cross-platform",
        "folders": [
            {"id": "api", "title": "The API"},
            {"id": "tools", "title": "Tools", "optional": true}
        ],
        "roles": [
            {"id": "lead", "title": "Lead", "lead": true, "model": "opus",
             "paths": ["docs/**"]},
            {"id": "windows", "title": "Windows", "model": "sonnet", "effort": "medium",
             "permissionMode": "acceptEdits", "paths": ["src/**", "build.ps1"],
             "folder": "api", "worktree": worktree, "addFolders": ["tools", "home"]}
        ],
        "integration": {"branch": "main", "mergeBy": "lead", "review": true},
        "idleStopMinutes": 30
    })
}

/// Folders of B's own for a team: a repository with one commit (`api`) and
/// a plain folder (`tools`), both in B's projects folder.
struct There {
    api: PathBuf,
    tools: PathBuf,
}

/// A repository with one commit in `dir`.
fn repository(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    put(dir, "README.md", "The API.\n");
    put(dir, "src/main.rs", "fn main() {}\n");
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "the API"]);
}

fn folders_on_b(w: &World) -> There {
    let there = There {
        api: w.r.b_root.join("api"),
        tools: w.r.b_root.join("tools"),
    };
    repository(&there.api);
    put(&there.tools, "lint.ps1", "Write-Host ok\n");
    there
}

/// Claude Code was trusted in `folders` on `m`: its `.claude.json` says so
/// (the test home's own, never the user's).
fn trust(m: &Machine, folders: &[&Path]) {
    let file = m._dir.path().join("home").join(".claude.json");
    let mut v: Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({ "projects": {} }));
    for f in folders {
        v["projects"][f.to_string_lossy().as_ref()] = json!({ "hasTrustDialogAccepted": true });
    }
    std::fs::write(&file, v.to_string()).unwrap();
}

/// Every value `flag` has in `argv`.
fn flags(argv: &[Value], name: &str) -> Vec<String> {
    argv.windows(2)
        .filter(|w| w[0] == name)
        .filter_map(|w| w[1].as_str().map(str::to_string))
        .collect()
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl World {
    /// The template saved on A and a team started on A's project: its id.
    async fn team(&self, machine: &str) -> String {
        self.team_of(template(machine)).await
    }

    async fn save_template(&self, template: Value) {
        let (s, v) = self.a.call("POST", "/team-templates", Some(template)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }

    /// A team of `template` asked for on A's project, with these folders.
    async fn start_team(&self, template: &str, folders: Value) -> (StatusCode, Value) {
        self.a
            .call(
                "POST",
                "/teams",
                Some(json!({
                    "project": self.r.a.to_string_lossy(),
                    "template": template,
                    "folders": folders,
                })),
            )
            .await
    }

    /// The `windows` role of `team`, as A's Teams page shows it.
    async fn windows_role(&self, team: &str) -> Value {
        self.a.team(team).await["roles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "windows")
            .cloned()
            .unwrap()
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
    let deadline = Instant::now() + patience(30);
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

/// A task's diff, as the lead's Teams page reads it (`query`: `?file=…`).
async fn diff_of(a: &Machine, team: &str, task: u64, query: &str) -> Value {
    let (s, v) = a
        .call(
            "GET",
            &format!("/teams/{team}/tasks/{task}/diff{query}"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

/// The paths a diff lists, in its order.
fn paths_of(d: &Value) -> Vec<String> {
    d["files"]
        .as_array()
        .map(|f| {
            f.iter()
                .filter_map(|f| f["path"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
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
    // What the lead is writing in its folder stays there: a role elsewhere
    // works on the team's code.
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
    // The same options a local role gets: its name, its settings, the
    // team tools by exact name, the guard, the role definitions.
    let argv = spawn["argv"].as_array().unwrap().clone();
    assert_eq!(flag(&argv, "-n").as_deref(), Some("app/windows"));
    assert_eq!(
        flag(&argv, "--settings").as_deref(),
        Some(r#"{"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}"#)
    );
    let allowed = flag(&argv, "--allowedTools").unwrap();
    assert!(allowed.starts_with("mcp__plugin_mother-claude_mc__task_create,"));
    assert_eq!(allowed.split(',').count(), 17);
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
    // In a worktree of B's checkout at A's commit; both checkouts untouched.
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    assert_eq!(read(&folder, "a.txt"), "alpha\n");
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), a_head);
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
    // The board's rules hold as for a role here: holding two tasks, it names
    // the one a proposal comes from.
    let propose = |parent: Option<u64>| {
        let mut args = json!({ "title": "Sign the installer", "goal": "So SmartScreen trusts it.",
                               "role": "windows" });
        if let Some(p) = parent {
            args["parent"] = json!(p);
        }
        args
    };
    let r = w.b.tool(&session, "task_create", propose(None)).await;
    assert!(is_error(&r));
    assert!(
        text(&r).contains("name the one this comes from (parent)"),
        "{}",
        text(&r)
    );
    // The lead's messages reach its session there.
    let t = w.a.st.teams.get(&team).unwrap();
    assert!(delegation::deliver(&w.a.st, &t, "windows", "[Mother Claude · board] hello").await);
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said[0]["text"], "[Mother Claude · board] hello");
    // Its proposal waits on A's board; declined there, the role hears it
    // here.
    let r =
        w.b.tool(&session, "task_create", propose(Some(second)))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    let proposal = r["structuredContent"]["task"]["id"].as_u64().unwrap();
    let p = w.a.task(&team, proposal).await;
    assert_eq!(
        (&p["proposedBy"], &p["parent"], &p["wait"]["kind"]),
        (&json!("windows"), &json!(second), &json!("proposal")),
        "{p:#}"
    );
    let (s, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{proposal}"),
            Some(json!({ "status": "cancelled", "note": "Not yet." })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let declined = format!(
        "[Mother Claude · board] Task {proposal} that you proposed (Sign the installer) was \
         declined by user"
    );
    let said = w.b.st.machines.recorded_role_messages();
    assert!(
        said.iter()
            .any(|m| m["text"].as_str().is_some_and(|t| t.starts_with(&declined))),
        "{said:?}"
    );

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
    // Its work comes back to A, which reads its diff: B reads none of it.
    let (s, v) = transport::request(
        &w.a.st,
        &w.b.id(),
        "POST",
        &format!("/peer/teams/roles/{binding}/diff"),
        Some(json!({ "base": "a".repeat(40) })),
        Duration::from_secs(20),
    )
    .await
    .unwrap();
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["error"]["code"], "role_not_in_place");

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
    let of_task = |n: u64| format!("mother-claude/WIN-BOX/app/windows-{n}");
    let branch = of_task(first);
    let branch = branch.as_str();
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
    assert_eq!(show(branch, "a.txt"), "alpha");
    let tip1 = git(&w.r.a, &["rev-parse", branch]);
    // Its range here: from the code it got to the commit it brought back,
    // which holds what it left uncommitted too.
    assert_eq!(t["work"]["head"], tip1.as_str(), "{t:#}");
    let got = t["work"]["base"]
        .as_str()
        .expect("where it began")
        .to_string();
    assert!(git_ok(
        &w.r.a,
        &["merge-base", "--is-ancestor", &got, &tip1]
    ));
    let (s, d) =
        w.a.call("GET", &format!("/teams/{team}/tasks/{first}/diff"), None)
            .await;
    assert_eq!(s, StatusCode::OK, "{d}");
    assert_eq!(d["branch"], branch);
    assert_eq!(d["computer"], "WIN-BOX");
    assert_eq!(
        d["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["build.ps1", "src/main.rs"],
        "{d:#}"
    );
    // What it changed, A read at its task_done between the same commits.
    let changed = &t["result"]["changed"];
    assert_eq!(
        changed["names"],
        json!(["build.ps1", "src/main.rs"]),
        "{t:#}"
    );
    assert_eq!(changed["files"], 2);
    assert_eq!(
        (&changed["added"], &changed["removed"]),
        (&d["added"], &d["removed"])
    );
    assert!(
        changed.get("outside").is_none(),
        "its packet names no file: {changed}"
    );
    // Never checked out or merged: A's checkout is as it was.
    assert_eq!(git(&w.r.a, &["rev-parse", "HEAD"]), a_head);
    assert_eq!(git(&w.r.a, &["status", "--porcelain", "-uall"]), a_status);
    // The second task, handed to the same running session, goes on from the
    // first one's work: its own branch does too, and the first one's stays.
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
    let next = of_task(second);
    let tip2 = git(&w.r.a, &["rev-parse", &next]);
    assert_ne!(tip1, tip2);
    assert_eq!(git(&w.r.a, &["rev-parse", branch]), tip1);
    assert!(git_ok(
        &w.r.a,
        &["merge-base", "--is-ancestor", &tip1, &tip2]
    ));
    assert!(show(&next, "src/paths.rs").contains("SEP"));
    assert_eq!(
        w.a.task(&team, second).await["remote"]["branch"],
        next.as_str()
    );
    // The next task's range goes on from where the last one ended, and
    // its role reads it through its computer.
    assert_eq!(
        w.a.task(&team, second).await["work"],
        json!({ "base": tip1, "head": tip2 })
    );
    assert_eq!(
        w.a.task(&team, second).await["result"]["changed"]["names"],
        json!(["src/paths.rs"])
    );
    let r =
        w.b.tool(&session, "task_diff", json!({ "id": second }))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    let d = &r["structuredContent"];
    assert_eq!(d["files"].as_array().map(Vec::len), Some(1), "{d:#}");
    assert_eq!(d["files"][0]["path"], "src/paths.rs");
    assert!(d["files"][0]["patch"]
        .as_str()
        .is_some_and(|p| p.contains("+pub const SEP")));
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
    // worktree — at A's code as it is now: what the role did before is safe
    // on its branches here, merged or not.
    let third = w.task_for_windows(&team, "Windows icons").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(third), &[])
        .await
        .expect("started again");
    let spawn2 = spawned(&w.b, 2).await;
    assert_eq!(spawn2["session"], again.as_str());
    assert_eq!(spawn2["cwd"], spawn["cwd"]);
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), a_head);
    assert!(!folder.join("build.ps1").exists(), "A has not merged it");
    assert!(!folder.join("src/paths.rs").exists());
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert!(v["roles"][0]["keptNote"].is_null(), "{v:#}");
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
    // It finishes that task with nothing to bring back: no branch for it.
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
    assert!(!git_ok(
        &w.r.a,
        &["rev-parse", "-q", "--verify", &of_task(third)]
    ));
    // Nothing came back for it, which the task says: no range, no diff.
    let back = w.a.task(&team, third).await["remote"].clone();
    assert_eq!(back["nothing"], true, "{back}");
    assert!(back.get("tip").is_none() && back.get("branch").is_none());
    let (s, e) =
        w.a.call("GET", &format!("/teams/{team}/tasks/{third}/diff"), None)
            .await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["error"]["code"], "diff_not_recorded");
    assert!(e["error"]["message"]
        .as_str()
        .unwrap()
        .contains("brought no commit back"));
    launcher::stop_role(&w.a.st, &team, "windows", "between tasks").await;
    git(&w.r.a, &["stash", "-q"]);
    git(&w.r.a, &["merge", "-q", "--no-edit", &next]);
    put(&w.r.a, "docs/plan.md", "The lead's newer work.\n");
    git(&w.r.a, &["add", "-A"]);
    git(&w.r.a, &["commit", "-q", "-m", "the plan"]);
    git(&w.r.a, &["stash", "pop", "-q"]);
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

/// A role on another computer starts every task at the team's newest code,
/// also while its session runs: the commit goes there before the task is
/// handed out, its worktree is set to it, and its packet says so. Work of a
/// task taken from it half way comes back as that task's branch first, a
/// review is at the commit it is of — and a computer that sets no worktree
/// while a session runs hands the task over as it always did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_running_role_elsewhere_gets_each_tasks_code_before_the_task() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let of_task = |n: u64| format!("mother-claude/WIN-BOX/app/windows-{n}");
    let commit = |dir: &Path, path: &str, text: &str| {
        put(dir, path, text);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", path]);
        git(dir, &["rev-parse", "HEAD"])
    };
    let first = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(first), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    let at = git(&w.r.a, &["rev-parse", "HEAD"]);
    assert!(
        spawn["prompt"].as_str().unwrap().contains(&format!(
            "\n\nYour worktree is at the team's newest code ({}): Mother Claude set it there for \
             this task",
            &at[..12]
        )),
        "{}",
        spawn["prompt"]
    );
    w.b.st
        .mark_owned(&session, &folder.to_string_lossy(), 1)
        .await;
    // While a task's code is on its way to the session, its role says so.
    let on_its_way = |task: Option<u64>| {
        w.a.st
            .teams
            .with_runtime(&team, "windows", |r| r.handing = task)
    };
    on_its_way(Some(7));
    assert_eq!(w.windows_role(&team).await["handing"], 7);
    on_its_way(None);
    assert!(w.windows_role(&team).await.get("handing").is_none());
    let done = |id: u64| {
        let (w, session) = (&w, session.clone());
        async move {
            let args = json!({ "id": id, "summary": "Done." });
            let r = w.b.tool(&session, "task_done", args).await;
            assert!(!is_error(&r), "{}", text(&r));
        }
    };
    // The next task, handed to the session as it runs: what it was told.
    let handed = |id: u64| {
        let w = &w;
        async move {
            let start = format!("[Mother Claude · assignment] Task {id}:");
            let deadline = Instant::now() + patience(40);
            loop {
                launcher::tick(&w.a.st).await;
                let said = w.b.st.machines.recorded_role_messages();
                let packet = said.iter().find_map(|m| {
                    m["text"]
                        .as_str()
                        .filter(|t| t.starts_with(&start))
                        .map(str::to_string)
                });
                if let Some(p) = packet {
                    return p;
                }
                assert!(Instant::now() < deadline, "task {id} was not handed out");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };

    // ── merged on A, and more besides: all of it is there for the second ──
    commit(&folder, "build.ps1", "cargo build --release\n");
    done(first).await;
    git(
        &w.r.a,
        &["merge", "-q", "--no-ff", "-m", "build", &of_task(first)],
    );
    let newest = commit(&w.r.a, "docs/plan.md", "Next: the paths.\n");
    put(&w.r.a, "docs/plan.md", "half a thought\n");
    let second = w.task_for_windows(&team, "Windows paths").await;
    let packet = handed(second).await;
    assert!(
        packet.contains(&format!("the team's newest code ({})", &newest[..12])),
        "{packet}"
    );
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), newest, "its history");
    assert_eq!(read(&folder, "docs/plan.md"), "Next: the paths.\n");
    assert_eq!(read(&folder, "build.ps1"), "cargo build --release\n");
    let t = w.a.task(&team, second).await;
    assert_eq!(t["status"], "claimed", "{t:#}");
    assert_eq!(t["claimedBy"], session.as_str());
    assert_eq!(t["start"]["tip"], newest.as_str());
    assert_eq!(t["start"]["set"], true);
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 1, "still up");
    commit(&folder, "src/paths.rs", "pub const SEP: char = '/';\n");
    done(second).await;
    let two = of_task(second);
    assert_eq!(
        git(&w.r.a, &["rev-parse", &format!("{two}^")]),
        newest,
        "one commit on the team's own"
    );

    // ── taken from it half way: what it did comes back as that task's
    //    branch, and the next one starts without it ──
    let third = w.task_for_windows(&team, "Windows icons").await;
    handed(third).await;
    commit(&folder, "icons.txt", "half\n");
    put(&folder, "icons.txt", "more than half\n");
    let (st, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{third}"),
            Some(json!({ "status": "cancelled" })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let fourth = w.task_for_windows(&team, "Windows signing").await;
    handed(fourth).await;
    assert!(!folder.join("icons.txt").exists());
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), newest);
    let three = of_task(third);
    assert_eq!(
        git(&w.r.a, &["show", &format!("{three}:icons.txt")]),
        "more than half"
    );
    assert_eq!(
        w.a.task(&team, third).await["remote"]["branch"],
        three.as_str()
    );
    done(fourth).await;

    // ── one that sets nothing up while a session runs: as before ──
    older(&w.b, &w.a, &["teamFreshCode"]);
    commit(&w.r.a, "docs/more.md", "Later work.\n");
    let fifth = w.task_for_windows(&team, "Windows installer").await;
    let packet = handed(fifth).await;
    assert!(!packet.contains("Your worktree is at"), "{packet}");
    assert!(!folder.join("docs/more.md").exists());
    assert!(w.a.task(&team, fifth).await["start"].is_null());
    updated(&w.b);
}

/// A review by a role on another computer: its worktree there is at the
/// commit under review, not at the team's newest code.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reviewer_elsewhere_reads_the_commit_under_review() {
    let w = world_with(true).await;
    let team = w.team_of(reviewed_template("WIN-BOX")).await;
    let first = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(first), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    w.b.st
        .mark_owned(&session, &folder.to_string_lossy(), 1)
        .await;
    put(&folder, "build.ps1", "cargo build --release\n");
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-q", "-m", "build"]);
    let under = git(&folder, &["rev-parse", "HEAD"]);
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Built." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    // The team goes on meanwhile.
    put(&w.r.a, "docs/plan.md", "Next: the paths.\n");
    git(&w.r.a, &["add", "-A"]);
    git(&w.r.a, &["commit", "-q", "-m", "the plan"]);
    let deadline = Instant::now() + patience(40);
    let review = loop {
        launcher::tick(&w.a.st).await;
        let spawns = w.b.st.machines.recorded_role_spawns();
        if let Some(s) = spawns.iter().find(|s| s["role"] == "checker") {
            break s.clone();
        }
        assert!(Instant::now() < deadline, "the checker did not start");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let its = PathBuf::from(review["cwd"].as_str().unwrap());
    assert_ne!(its, folder, "a worktree of its own");
    assert_eq!(git(&its, &["rev-parse", "HEAD"]), under);
    assert!(its.join("build.ps1").is_file() && !its.join("docs").exists());
    assert!(
        review["prompt"].as_str().unwrap().contains(&format!(
            "Your worktree is at the commit you review ({}): Mother Claude set it there",
            &under[..12]
        )),
        "{}",
        review["prompt"]
    );

    // What its checks leave there is nobody's work: no branch of it, and
    // it is gone when the next review comes.
    put(&its, "test-output.txt", "passed\n");
    let checker = review["session"].as_str().unwrap().to_string();
    w.b.st.mark_owned(&checker, &its.to_string_lossy(), 2).await;
    let changes = json!({ "id": first, "verdict": "changes", "summary": "No test.",
        "findings": [{ "severity": "important", "text": "Nothing tests it." }] });
    let r = w.b.tool(&checker, "task_review", changes).await;
    assert!(!is_error(&r), "{}", text(&r));
    let told = |start: String| {
        let w = &w;
        async move {
            let deadline = Instant::now() + patience(40);
            loop {
                launcher::tick(&w.a.st).await;
                let said = w.b.st.machines.recorded_role_messages();
                let found = said
                    .iter()
                    .filter_map(|m| m["text"].as_str())
                    .find(|t| t.starts_with(&start));
                if let Some(t) = found {
                    return t.to_string();
                }
                assert!(Instant::now() < deadline, "{start}: {said:?}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };
    // Its role goes on from its own work, though the team moved on.
    let again = told(format!("[Mother Claude · assignment] Task {first}:")).await;
    assert!(again.contains("Sent back"), "{again}");
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), under);
    put(&folder, "build.test.ps1", "Invoke-Pester\n");
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Tested." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    told("[Mother Claude · review]".into()).await;
    assert!(its.join("build.test.ps1").is_file());
    assert!(!its.join("test-output.txt").exists());
    let branches = git(
        &w.r.a,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    );
    assert!(!branches.contains("checker"), "{branches}");
}

/// Nothing a role elsewhere did is thrown away, however it left it: a task
/// taken from it in the middle of a merge or a rebase, or changes it made
/// after a review — and none of that holds up what comes next.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_a_role_elsewhere_left_behind_comes_back_before_its_next_task() {
    let w = world_with(true).await;
    // One that reviews and writes.
    let mut t = reviewed_template("WIN-BOX");
    t["roles"][2]["readOnly"] = json!(false);
    let team = w.team_of(t).await;
    let first = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, first, 1).await;
    let commit = |dir: &Path, path: &str, text: &str| {
        put(dir, path, text);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", path]);
        git(dir, &["rev-parse", "HEAD"])
    };
    let cancel = |id: u64| {
        let (a, path) = (&w.a, format!("/teams/{team}/tasks/{id}"));
        async move {
            let body = json!({ "status": "cancelled" });
            let (s, v) = a.call("PATCH", &path, Some(body)).await;
            assert_eq!(s, StatusCode::OK, "{v}");
        }
    };
    let assignment = |id: u64| format!("[Mother Claude · assignment] Task {id}:");
    let branch = |id: u64| format!("mother-claude/WIN-BOX/app/windows-{id}");

    // ── a merge it never finished ──
    let start = git(&folder, &["rev-parse", "HEAD"]);
    let ours = commit(&folder, "a.txt", "one way\n");
    git(&folder, &["checkout", "-q", "--detach", &start]);
    let theirs = commit(&folder, "a.txt", "another way\n");
    git(&folder, &["checkout", "-q", "--detach", &ours]);
    assert!(!git_ok(&folder, &["merge", "-q", &theirs]), "a conflict");
    cancel(first).await;
    let second = w.task_for_windows(&team, "Windows paths").await;
    w.told(&assignment(second)).await;
    let half = git(&w.r.a, &["show", &format!("{}:a.txt", branch(first))]);
    assert!(half.contains("one way") && half.contains("another way"));
    assert_eq!(git(&folder, &["status", "--porcelain"]), "");

    // ── a rebase it never finished: the commits it began with ──
    let base = git(&folder, &["rev-parse", "HEAD"]);
    commit(&folder, "a.txt", "mine\n");
    let mine = commit(&folder, "later.txt", "later\n");
    git(&folder, &["checkout", "-q", "--detach", &base]);
    let onto = commit(&folder, "a.txt", "not mine\n");
    git(&folder, &["checkout", "-q", "--detach", &mine]);
    assert!(!git_ok(&folder, &["rebase", &onto]), "a conflict");
    cancel(second).await;
    let third = w.task_for_windows(&team, "Windows icons").await;
    w.told(&assignment(third)).await;
    assert_eq!(git(&w.r.a, &["rev-parse", &branch(second)]), mine);

    // ── what a role that writes did after a review ──
    commit(&folder, "icons.txt", "icons\n");
    finish(&w.b, &session, third).await;
    let review = w.told_at_start("checker").await;
    let its = PathBuf::from(review["cwd"].as_str().unwrap());
    let checker = review["session"].as_str().unwrap().to_string();
    w.b.st.mark_owned(&checker, &its.to_string_lossy(), 2).await;
    let ok = json!({ "id": third, "verdict": "approve" });
    let r = w.b.tool(&checker, "task_review", ok).await;
    assert!(!is_error(&r), "{}", text(&r));
    put(&its, "asked-for.txt", "a word of yours, no task\n");
    let (_, v) =
        w.a.call(
            "POST",
            &format!("/teams/{team}/tasks"),
            Some(json!({ "title": "Check the fonts", "goal": "Do.", "role": "checker" })),
        )
        .await;
    let fourth = v["id"].as_u64().or(v["task"]["id"].as_u64()).unwrap();
    w.told(&assignment(fourth)).await;
    assert!(!its.join("asked-for.txt").exists());
    let kept = "mother-claude/WIN-BOX/app/checker:asked-for.txt";
    assert_eq!(git(&w.r.a, &["show", kept]), "a word of yours, no task");
}

/// What the lead does with a finished task's branch is its own business: one
/// it turned down or merged as another commit holds nothing up, and work it
/// has not merged yet is not lost. Each task starts at the lead's code as it
/// is then, and its branch holds that task's work alone — through every
/// round of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_task_of_a_role_elsewhere_has_a_branch_that_nothing_else_waits_for() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let of_task = |n: u64| format!("mother-claude/WIN-BOX/app/windows-{n}");
    let show = |rev: &str, path: &str| git(&w.r.a, &["show", &format!("{rev}:{path}")]);
    let has = |rev: &str, path: &str| git_ok(&w.r.a, &["cat-file", "-e", &format!("{rev}:{path}")]);
    let commit = |dir: &Path, path: &str, text: &str| {
        put(dir, path, text);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", path]);
    };
    // The role's session for a new task, and its worktree.
    let start = |task: u64, n: usize| {
        let (w, team) = (&w, team.clone());
        async move {
            let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
                .await
                .expect("started on B");
            let spawn = spawned(&w.b, n).await;
            let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
            w.b.st
                .mark_owned(&session, &folder.to_string_lossy(), n as i64)
                .await;
            (session, folder)
        }
    };
    let done = |session: String, task: u64| {
        let w = &w;
        async move {
            let args = json!({ "id": task, "summary": "Done." });
            let r = w.b.tool(&session, "task_done", args).await;
            assert!(!is_error(&r), "{}", text(&r));
            text(&r)
        }
    };
    let stop = |why: &'static str| {
        let (w, team) = (&w, team.clone());
        async move { launcher::stop_role(&w.a.st, &team, "windows", why).await }
    };

    // ── turned down: nothing of it is merged, and A goes on ──
    let first = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = start(first, 1).await;
    commit(&folder, "build.ps1", "cargo build --release\n");
    let said = done(session, first).await;
    assert!(said.contains(&of_task(first)), "{said}");
    stop("between tasks").await;
    commit(&w.r.a, "docs/plan.md", "Without a build script.\n");

    let second = w.task_for_windows(&team, "Windows paths").await;
    let (session, _) = start(second, 2).await;
    assert_eq!(read(&folder, "docs/plan.md"), "Without a build script.\n");
    assert!(!folder.join("build.ps1").exists(), "not in the team's code");
    commit(&folder, "src/paths.rs", "pub const SEP: char = '/';\n");
    done(session.clone(), second).await;
    let (one, two) = (of_task(first), of_task(second));
    assert!(has(&one, "build.ps1") && !has(&one, "src/paths.rs"));
    assert!(has(&two, "src/paths.rs") && !has(&two, "build.ps1"));
    assert!(
        !git_ok(&w.r.a, &["merge-base", "--is-ancestor", &one, &two]),
        "merging the second never claims the first"
    );
    let t = w.a.task(&team, second).await;
    assert_eq!(
        t["result"]["changed"]["names"],
        json!(["src/paths.rs"]),
        "its range is its own work: {t:#}"
    );

    // ── a second round of the same task moves its branch forward ──
    let send_back = |task: u64| {
        let (w, team) = (&w, team.clone());
        async move {
            let path = format!("/teams/{team}/tasks/{task}");
            let back = json!({ "status": "todo", "note": "Not yet." });
            let (st, v) = w.a.call("PATCH", &path, Some(back)).await;
            assert_eq!(st, StatusCode::OK, "{v}");
        }
    };
    send_back(second).await;
    let r =
        w.b.tool(&session, "task_claim", json!({ "id": second }))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    let before = git(&w.r.a, &["rev-parse", &two]);
    commit(&folder, "src/paths.rs", "pub const SEP: char = '|';\n");
    done(session, second).await;
    assert!(git_ok(
        &w.r.a,
        &["merge-base", "--is-ancestor", &before, &two]
    ));
    assert_eq!(show(&two, "src/paths.rs"), "pub const SEP: char = '|';");
    stop("between tasks").await;

    // ── …also the first one's, in a new start, after other work: it goes on
    //    from its own work, not from the second one's ──
    send_back(first).await;
    let (session, _) = start(first, 3).await;
    assert_eq!(read(&folder, "build.ps1"), "cargo build --release\n");
    assert!(!folder.join("src/paths.rs").exists());
    commit(&folder, "build.ps1", "cargo build --release --locked\n");
    let before = git(&w.r.a, &["rev-parse", &one]);
    done(session, first).await;
    assert!(git_ok(
        &w.r.a,
        &["merge-base", "--is-ancestor", &before, &one]
    ));
    assert!(!has(&one, "src/paths.rs"));
    let t = w.a.task(&team, first).await;
    assert_eq!(
        t["result"]["changed"]["names"],
        json!(["build.ps1"]),
        "both rounds, from where it first began: {t:#}"
    );
    stop("between tasks").await;

    // ── squashed: its commit is in no history of A's, its files are ──
    git(&w.r.a, &["merge", "-q", "--squash", &one]);
    git(
        &w.r.a,
        &["commit", "-q", "-m", "The build script after all"],
    );
    let third = w.task_for_windows(&team, "Windows signing").await;
    let (session, _) = start(third, 4).await;
    assert_eq!(
        read(&folder, "build.ps1"),
        "cargo build --release --locked\n"
    );
    assert!(!folder.join("src/paths.rs").exists(), "not merged yet");
    commit(
        &folder,
        "build.ps1",
        "cargo build --release\nsigntool sign app.exe\n",
    );
    done(session, third).await;
    stop("done").await;

    // ── and what waited is merged later: nothing was lost on the way ──
    git(&w.r.a, &["merge", "-q", "--no-edit", &of_task(third)]);
    git(&w.r.a, &["merge", "-q", "--no-edit", &two]);
    assert!(read(&w.r.a, "build.ps1").contains("signtool"));
    assert!(read(&w.r.a, "src/paths.rs").contains("SEP"));
    assert_eq!(read(&w.r.a, "docs/plan.md"), "Without a build script.\n");
}

/// Setting the role's copy to the lead's code can stop half way: a file in
/// use, a full disk, a computer that went down. Nobody works in what that
/// leaves, however it looks: the next start gets the code again and sets the
/// copy anew, and so does one that finds the copy gone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_that_was_only_half_set_up_is_set_up_again_before_anybody_works_in_it() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let start = |task: u64| {
        let (st, team) = (w.a.st.clone(), team.clone());
        async move { launcher::start_role(&st, &team, "windows", Some(task), &[]).await }
    };
    let first = w.task_for_windows(&team, "Windows build").await;
    let session = start(first).await.expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    w.b.st
        .mark_owned(&session, &folder.to_string_lossy(), 1)
        .await;
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Nothing to change." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    launcher::stop_role(&w.a.st, &team, "windows", "between tasks").await;

    // ── something stands in git's way there: the copy can't be set ──
    put(&w.r.a, "a.txt", "alpha, newer\n");
    put(&w.r.a, "docs/plan.md", "The lead's newer plan.\n");
    git(&w.r.a, &["add", "-A"]);
    git(&w.r.a, &["commit", "-q", "-m", "the lead's newer work"]);
    let git_dir = PathBuf::from(git(&folder, &["rev-parse", "--absolute-git-dir"]));
    std::fs::create_dir(git_dir.join("index.lock")).unwrap();
    let second = w.task_for_windows(&team, "Windows paths").await;
    let e = start(second).await.unwrap_err().to_string();
    assert!(e.contains("could not be set up here"), "{e}");
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 1);
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(v["roles"][0]["state"], "error", "{v:#}");
    assert!(v["roles"][0].get("halfSet").is_none(), "kept, never shown");
    let binding = w.a.st.teams.get(&team).unwrap().slot("windows").remote;
    let record: Value = serde_json::from_str(&read(
        &w.b._dir
            .path()
            .join("data/machines/work/roles")
            .join(binding.unwrap().binding),
        "role.json",
    ))
    .unwrap();
    assert_eq!(record["halfSet"], true, "a restart remembers: {record:#}");

    // ── what it left looks like the role's own work: some files new ──
    put(&folder, "a.txt", "alpha, newer\n");
    put(&folder, "half.tmp", "half a file\n");
    start(second).await.expect("set up again, then started");
    spawned(&w.b, 2).await;
    assert_eq!(read(&folder, "a.txt"), "alpha, newer\n");
    assert_eq!(read(&folder, "docs/plan.md"), "The lead's newer plan.\n");
    assert!(!folder.join("half.tmp").exists());
    assert_eq!(git(&folder, &["status", "--porcelain", "-uall"]), "");
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(v["roles"][0]["state"], "running", "{v:#}");
    assert!(v["roles"][0]["error"].is_null(), "{v:#}");

    // ── the copy gone, while the role holds a task ──
    launcher::stop_role(&w.a.st, &team, "windows", "for the night").await;
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(w.a.task(&team, second).await["status"], "claimed");
    start(second).await.expect("made again, then started");
    spawned(&w.b, 3).await;
    assert_eq!(read(&folder, "docs/plan.md"), "The lead's newer plan.\n");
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
    let deadline = Instant::now() + patience(20);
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

/// A team in a copy of a project (docs/TEAMS.md "A copy of a project"): its
/// role on another computer works at that project's checkout there, which
/// knows nothing of copies, at the copy's code — and what it makes comes
/// back to the copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_elsewhere_of_a_team_in_a_copy_uses_the_projects_checkout_there() {
    let w = world_with(true).await;
    let ask = json!({ "project": w.r.a, "name": "app-pay" });
    let (s, made) = w.a.call("POST", "/teams/copies", Some(ask)).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let pay = PathBuf::from(made["path"].as_str().unwrap());
    put(&pay, "src/pay.rs", "pub fn pay() {}\n");
    git(&pay, &["add", "-A"]);
    git(&pay, &["commit", "-q", "-m", "pay"]);
    w.save_template(template("WIN-BOX")).await;
    let body = json!({ "project": pay, "template": "cross-platform" });
    let (s, v) = w.a.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
    assert_eq!(read(&folder, "src/pay.rs"), "pub fn pay() {}\n");
    assert_eq!(
        git(&folder, &["rev-parse", "HEAD"]),
        git(&pay, &["rev-parse", "HEAD"])
    );
    let role = w.a.st.teams.get(&team).unwrap().slot("windows");
    let there = w.a.st.teams.remote_status(&role.remote.unwrap().binding);
    assert!(there.is_some_and(|s| s.alive));

    w.b.st
        .mark_owned(&session, &folder.to_string_lossy(), 1)
        .await;
    put(&folder, "build.ps1", "cargo build\n");
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-q", "-m", "build"]);
    let args = json!({ "id": task, "summary": "Done." });
    let r = w.b.tool(&session, "task_done", args).await;
    assert!(!is_error(&r), "{}", text(&r));
    let branches = |top: &Path| git(top, &["branch", "--list", "mother-claude/*"]);
    let deadline = Instant::now() + patience(40);
    while branches(&pay).is_empty() {
        assert!(Instant::now() < deadline, "its work did not come back");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(branches(&w.r.a), "", "nothing lands in the project itself");
}

/// A role elsewhere of a team that works for another is held there to what
/// its team owns besides its own paths; a computer that does not know that
/// yet starts none that has both.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_elsewhere_keeps_to_what_its_team_owns() {
    use mother_claude_lib::orchestration::guard;
    let w = world_with(true).await;
    let leading = w.team("WIN-BOX").await;
    let ask = json!({ "project": w.r.a, "name": "app-pay" });
    let (s, made) = w.a.call("POST", "/teams/copies", Some(ask)).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let body = json!({
        "project": made["path"], "template": "cross-platform",
        "ledBy": { "team": leading, "owns": ["src/pay/**"] }
    });
    let (s, v) = w.a.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    older(&w.b, &w.a, &["teamOwns"]);
    let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .unwrap_err();
    assert!(
        e.to_string().contains(
            "Update Mother Claude on WIN-BOX: it does not hold a role to what its team owns yet."
        ),
        "{e}"
    );
    assert!(w.b.st.machines.recorded_role_spawns().is_empty());
    updated(&w.b);
    greet(&w.b, &w.a).await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["paths"], json!(["src/**", "build.ps1"]));
    assert_eq!(spawn["owns"], json!(["src/pay/**"]));
    let folder = spawn["cwd"].as_str().unwrap().to_string();
    let denied = |rel: &str| {
        let input = json!({ "file_path": format!("{folder}/{rel}"), "content": "x" });
        let (st, session, folder) = (w.b.st.clone(), session.clone(), folder.clone());
        async move { guard::decide(&st, &session, "Write", &input, Some(&folder)).await }
    };
    assert_eq!(denied("src/pay/win.rs").await, None);
    for theirs in ["src/main.rs", "build.ps1"] {
        let why = denied(theirs).await.expect("another team's");
        assert!(why.contains("this team owns only src/pay/**"), "{why}");
    }
    // Its folder there is a copy of its own: what git ignores in it is what its
    // own runs leave.
    let why = denied("out/app.exe").await.expect("not the role's");
    assert!(why.contains("out/app.exe is outside them"), "{why}");
    std::fs::write(PathBuf::from(&folder).join(".gitignore"), "out/\n").unwrap();
    assert_eq!(denied("out/app.exe").await, None);
}

/// The places of a computer are shared by the teams that run roles on it,
/// whichever computer leads them: that computer says when another team waits
/// for a role's place, and the lead's gives it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_elsewhere_gives_its_place_there_to_a_team_that_waits_for_it() {
    use mother_claude_lib::orchestration::capacity::{self, Admission, StartRequest};
    let w = world_with(true).await;
    let mut limits = w.b.st.scheduler.limits();
    limits.user_cap = 1;
    w.b.st.scheduler.set_limits(limits);
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    w.b.st
        .mark_owned(&session, spawn["cwd"].as_str().unwrap(), 1)
        .await;
    let binding = || {
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding
    };
    let binding = binding();
    let heard = || async {
        roles::lead::refresh(&w.a.st, &team, "windows").await;
        let s = w.a.st.teams.remote_status(&binding).unwrap();
        (s.place_wanted, s.place_due)
    };
    assert_eq!(heard().await, (false, false), "nobody waits there");
    // A team of B's own waits for the one place there is.
    let running = launcher::running_workers(&w.b.st).await;
    assert_eq!(running.len(), 1);
    assert_eq!(
        running[0].team.as_deref(),
        Some(&*roles::team_there(&w.a.id(), &team))
    );
    let ask = StartRequest {
        project: "/projects/blog".into(),
        role: "writer".into(),
        model: "sonnet".into(),
        priority: 2,
        account: None,
        lead: false,
        team: Some("tm_blog".into()),
        assistant: None,
    };
    let answer = capacity::admit(&w.b.st, &ask, &running);
    assert!(matches!(answer, Admission::Wait { .. }), "{answer:?}");
    assert_eq!(heard().await, (true, false));
    capacity::age_for_test(&w.b.st, capacity::SHARE_AFTER_MS);
    assert_eq!(
        heard().await,
        (true, true),
        "ten minutes: between two tasks too"
    );

    // Its task done, it has nothing to do: the lead's loop stops it there.
    let args = json!({ "id": task, "summary": "Done." });
    let r = w.b.tool(&session, "task_done", args).await;
    assert!(!is_error(&r), "{}", text(&r));
    let alive = || {
        let s = w.a.st.teams.remote_status(&binding);
        s.is_some_and(|s| s.alive)
    };
    let quiet = |yes: bool| {
        // (As B would say of a session of Claude Code's; no look of the
        // loop's own meanwhile.)
        w.a.st.teams.set_remote_status(&binding, |s| {
            s.quiet = Some(yes);
            s.refreshing = true;
        });
        let long = mother_claude_lib::claude::registry::now_ms() - 60_000;
        w.a.st
            .teams
            .with_runtime(&team, "windows", |r| r.idle_since = Some(long));
    };
    quiet(false);
    launcher::tick(&w.a.st).await;
    assert!(alive(), "something of its still runs");
    quiet(true);
    launcher::tick(&w.a.st).await;
    let slot = w.a.st.teams.get(&team).unwrap().slot("windows");
    assert!(slot.stopped_at.is_some(), "{slot:?}");
    assert!(!alive());
    assert!(
        launcher::running_workers(&w.b.st).await.is_empty(),
        "its place there is free"
    );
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
        Some(r#"{"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}"#)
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
    // (Its task is set aside meanwhile: it waits for its time, whoever wakes
    // the role.)
    let aside = json!({ "later": "1h", "note": "the certificate" });
    let path = format!("/teams/{team}/tasks/{task}");
    let (s, v) = w.a.call("PATCH", &path, Some(aside)).await;
    assert_eq!(
        (s, &v["wait"]["kind"]),
        (StatusCode::OK, &json!("later")),
        "{v}"
    );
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
    let prompt = spawn["prompt"].as_str().unwrap();
    assert!(!prompt.contains("You were working on this"), "{prompt}");
    assert_eq!(w.a.task(&team, task).await["wait"]["kind"], "later");
    assert!(
        flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt")
            .unwrap()
            .contains("You run on WIN-BOX")
    );
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.last().unwrap()["text"], "From here too.");

    // *Continue* there, as the page's composer sends it to a session that has
    // ended: the same way, never as a session of its own. Without a word there
    // is nothing to go on with.
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle once more").await;
    let path = format!("/sessions/{session}/continue");
    let (s, v) = w.b.call("POST", &path, Some(json!({}))).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "role_elsewhere", "{v}");
    let body = json!({ "prompt": "And once more." });
    let (s, v) = w.b.call("POST", &path, Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v, json!({ "id": session, "forked": false }));
    let spawn = spawned(&w.b, 4).await;
    assert_eq!(spawn["resume"], session.as_str());
    let said = w.b.st.machines.recorded_role_messages();
    assert_eq!(said.last().unwrap()["text"], "And once more.");
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A role that works in a folder of this computer in a worktree of its own goes
/// on in a new one when somebody deleted that, and hears where its commits are.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_in_place_whose_worktree_is_gone_goes_on_in_a_new_one() {
    let w = world_with(true).await;
    let there = folders_on_b(&w);
    trust(&w.b, &[&there.api]);
    w.save_template(in_place_template("cross-platform", true))
        .await;
    let folders = json!({ "api": { "path": s(&there.api), "machine": w.b.id() } });
    let (st, v) = w.start_team("cross-platform", folders).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    let start = || launcher::start_role(&w.a.st, &team, "windows", Some(task), &[]);
    let session = start().await.expect("started on B");
    let first = spawned(&w.b, 1).await;
    assert_eq!(first["worktree"], "windows", "{first:#}");
    // Claude Code makes it, the role commits in it, and somebody deletes it.
    let made = there.api.join(".claude/worktrees/windows");
    let add = ["worktree", "add", "-q", "-b", "worktree-windows"];
    git(&there.api, &[&add[..], &[&s(&made)]].concat());
    put(&made, "build.ps1", "cargo build\n");
    git(&made, &["add", "-A"]);
    git(&made, &["commit", "-q", "-m", "a build script"]);
    let tip = git(&made, &["rev-parse", "HEAD"]);
    leave_conversation(&w.b, &session, &s(&made)).await;
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    std::fs::remove_dir_all(&made).unwrap();

    assert_eq!(start().await.expect("started again"), session);
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["resume"], session.as_str(), "{spawn:#}");
    assert_eq!(spawn["worktree"], "windows", "{spawn:#}");
    assert_eq!(spawn["cwd"], s(&there.api));
    let prompt = spawn["prompt"].as_str().unwrap();
    assert!(prompt.starts_with("[Mother Claude] Somebody deleted your worktree"));
    assert!(
        prompt.contains(&format!("git merge --no-edit {tip}")),
        "{prompt}"
    );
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
        told.contains("team_roles, team_status, team_playbook and team_send.\n"),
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
    older(&w.a, &w.b, &[roles::MESSAGES]);
    assert_eq!(
        roles::guard_rule(&w.b.st, &session).unwrap().lead_name,
        None
    );
    updated(&w.a);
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

    // ── what its computer says of its session holds a message back, and whose
    // answer that waits for there shows here ──
    let question = mother_claude_lib::mcp::sessions::later::Open {
        id: "ask_1".into(),
        asker: session.clone(),
        asked_at: mother_claude_lib::claude::registry::now_ms() - 60_000,
        session: "b0b00000-1111-4222-8333-444455556666".into(),
        name: "Docs".into(),
        ..Default::default()
    };
    w.b.st.mcp.asks().add(question);
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    w.b.st.mcp.asks().remove("ask_1");
    let there = w.a.st.teams.remote_status(&binding).unwrap();
    assert!(
        there.alive && !there.paused && !there.unprompted,
        "{there:?}"
    );
    let awaited = &there.awaits[0];
    assert_eq!((there.awaits.len(), awaited.name.as_str()), (1, "Docs"));
    assert_eq!(awaited.machine, Some(w.b.id()));
    let ago = mother_claude_lib::claude::registry::now_ms() - awaited.since;
    assert!((60_000..90_000).contains(&ago), "{ago}");
    let team_now = w.a.st.teams.get(&team).unwrap();
    let view = mother_claude_lib::orchestration::teams::view(&w.a.st, &team_now).await;
    let role = view.roles.iter().find(|r| r.id == "windows").unwrap();
    assert_eq!(role.awaits, there.awaits);
    // ── quiet there holding its task: asked for its result only once its
    // computer says its session sits quiet (an older one says nothing) ──
    assert_eq!(
        there.quiet,
        Some(false),
        "a session B only records never sits quiet"
    );
    let windows = t.role("windows").unwrap().clone();
    let held = || {
        w.a.st
            .teams
            .boards
            .read(&t.project, |b| b.get(task).cloned())
            .unwrap()
    };
    let asked = format!("[Mother Claude · board] You hold task {task} «Windows build»");
    let asks = || {
        w.b.st
            .machines
            .recorded_role_messages()
            .iter()
            .filter(|m| m["text"].as_str().is_some_and(|x| x.starts_with(&asked)))
            .count()
    };
    let now = mother_claude_lib::claude::registry::now_ms();
    for quiet in [None, Some(false), Some(true)] {
        w.a.st
            .teams
            .set_remote_status(&binding, |s| s.quiet = quiet);
        w.a.st.teams.with_runtime(&team, "windows", |r| {
            r.quiet_since = Some(now - launcher::RESULT_ASK_AFTER_MS - 60_000);
        });
        let nudged = launcher::nudge_quiet(&w.a.st, &t, &windows, Some(&held()), now).await;
        assert_eq!(nudged, quiet == Some(true), "{quiet:?}");
        assert_eq!(asks(), usize::from(quiet == Some(true)), "{quiet:?}");
    }
    assert!(held().result_asked_at.is_some());
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.quiet = Some(false));
    // ── silent in its turn there for long: the team stalls on it, told
    // once; a computer that does not say stalls nothing ──
    assert_eq!(
        there.silent_since, None,
        "a session B only records is never in a turn"
    );
    let stalled = |v: &teams::TeamView| {
        v.needs
            .iter()
            .filter(|n| n.kind == needs::NeedKind::Stalled)
            .cloned()
            .collect::<Vec<_>>()
    };
    let since = mother_claude_lib::claude::registry::now_ms() - needs::STALL_SILENT_MS - 60_000;
    w.a.st.teams.set_remote_status(&binding, |s| {
        s.busy = true;
        s.silent_since = Some(since);
    });
    let v = teams::view(&w.a.st, &t).await;
    let role = v.roles.iter().find(|r| r.id == "windows").unwrap();
    assert_eq!(role.silent_since, Some(since));
    let found = stalled(&v);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].role.as_deref(), found[0].task, found[0].since),
        (Some("windows"), Some(task), Some(since))
    );
    let now = mother_claude_lib::claude::registry::now_ms();
    assert!(launcher::note_stall(&w.a.st, &t, &windows, now).await);
    assert_eq!(w.a.st.teams.runtime(&team, "windows").stalled, Some(since));
    // Its next look moves the start a little: still the same stall.
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.silent_since = Some(since + 3));
    assert!(
        !launcher::note_stall(&w.a.st, &t, &windows, now).await,
        "told once"
    );
    w.a.st
        .teams
        .set_remote_status(&binding, |s| s.silent_since = None);
    assert!(stalled(&teams::view(&w.a.st, &t).await).is_empty());
    assert!(
        launcher::note_stall(&w.a.st, &t, &windows, now).await,
        "it ended"
    );
    assert_eq!(w.a.st.teams.runtime(&team, "windows").stalled, None);
    w.a.st.teams.set_remote_status(&binding, |s| s.busy = false);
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
    // B's hello listed no `teamMessages` (an older Mother Claude there),
    // and so none of what came after it.
    older(
        &w.b,
        &w.a,
        &[roles::MESSAGES, roles::BOARD2, roles::REVIEW, roles::BOARD3],
    );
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
    updated(&w.b);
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

/// A role on a computer whose team tools take no need, concerns or evidence
/// (no `teamBoard2`: an older Mother Claude there) gets the charter it had
/// and reports as before. Once that computer has them, its conversation
/// hears of them — once — and what it says it needs, its concerns and its
/// evidence reach the lead's board.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_without_the_newer_board_keeps_its_role_s_reports_as_they_were() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;
    older(&w.b, &w.a, &[roles::BOARD2, roles::REVIEW, roles::BOARD3]);
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let cwd = spawn["cwd"].as_str().unwrap().to_string();
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains("team_send"),
        "it carries team messages: {told}"
    );
    assert!(
        told.contains("mark it blocked with task_update (blocked: your question;"),
        "{told}"
    );
    for newer in ["doneWithConcerns", "need: context", "evidence"] {
        assert!(!told.contains(newer), "{newer}: {told}");
    }
    let rev = |w: &World| w.a.st.teams.get(&team).unwrap().slot("windows").charter_rev;
    assert_eq!(rev(&w), Some(3), "its conversation has yet to hear of them");

    // ── B is updated: its hello lists the capability ──
    updated(&w.b);
    greet(&w.a, &w.b).await;
    leave_conversation(&w.b, &session, &cwd).await;
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("resumed on B");
    assert_eq!(again, session);
    let spawn = spawned(&w.b, 2).await;
    let prompt = spawn["prompt"].as_str().unwrap();
    let (update, rest) = prompt
        .split_once("This comes from Mother Claude, not from your user.\n\n")
        .expect("what changed, then what it was doing");
    assert!(
        update.contains("When you cannot go on, task_update now takes what you need"),
        "{update}"
    );
    assert!(!update.contains("team_send"), "it knew of it: {update}");
    assert!(
        rest.starts_with("[Mother Claude · resumed] You were working on this."),
        "{rest}"
    );
    assert_eq!(rev(&w), Some(charter::CHARTER_REV));

    // ── what it needs, its concerns and its evidence reach A's board ──
    w.b.st.mark_owned(&session, &cwd, 1).await;
    let r =
        w.b.tool(
            &session,
            "task_update",
            json!({ "id": task, "blocked": "The signing certificate's password", "need": "access" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, task).await;
    assert_eq!(t["blocked"], "The signing certificate's password", "{t:#}");
    assert_eq!(
        t["wait"],
        json!({ "kind": "need", "need": "access", "askUser": true })
    );
    // The user answers at the lead's computer.
    let (s, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{task}"),
            Some(json!({ "blocked": "", "note": "It is in the vault." })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let t = w.a.task(&team, task).await;
    assert!(
        t.get("wait").is_none() && t.get("blocked").is_none(),
        "{t:#}"
    );
    let said = w.b.st.machines.recorded_role_messages();
    assert!(
        said.iter()
            .any(|m| m["text"].as_str().unwrap().contains("It is in the vault.")),
        "the role hears the answer there: {said:?}"
    );
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": task, "summary": "Builds on Windows.", "outcome": "doneWithConcerns",
                    "concerns": ["The installer is not signed yet."],
                    "evidence": [{ "cmd": "pwsh build.ps1", "exit": 0, "tail": "Build succeeded." }] }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, task).await;
    assert_eq!(t["status"], "review", "{t:#}");
    assert_eq!(
        t["result"]["concerns"],
        json!(["The installer is not signed yet."])
    );
    assert_eq!(
        t["result"]["evidence"],
        json!([{ "cmd": "pwsh build.ps1", "exit": 0, "tail": "Build succeeded." }])
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A role on a computer whose team tools take no answers to a task's
/// acceptance criteria (no `teamBoard3`: an older Mother Claude there)
/// keeps the charter it had and finishes as before. Once that computer has
/// them, its conversation hears of them — once — and its done needs each
/// criterion answered as passed, the answers kept on the lead's board.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_without_acceptance_answers_keeps_its_role_s_finish_as_it_was() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let with_criteria = |title: &'static str| {
        let (a, team) = (&w.a, team.clone());
        async move {
            let (s, v) = a
                .call(
                    "POST",
                    &format!("/teams/{team}/tasks"),
                    Some(json!({ "title": title, "goal": "Make it build on Windows.",
                                 "role": "windows", "class": "implement",
                                 "acceptance": ["It builds", "It is signed"] })),
                )
                .await;
            assert_eq!(s, StatusCode::CREATED, "{v}");
            v["id"].as_u64().unwrap()
        }
    };
    let first = with_criteria("Windows build").await;
    let second = with_criteria("Windows installer").await;
    older(&w.b, &w.a, &[roles::BOARD3]);
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(first), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let cwd = spawn["cwd"].as_str().unwrap().to_string();
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains("Finish with task_done: summary, branch, changed files, evidence"),
        "{told}"
    );
    assert!(!told.contains("acceptance ("), "{told}");
    let rev = |w: &World| w.a.st.teams.get(&team).unwrap().slot("windows").charter_rev;
    assert_eq!(rev(&w), Some(6), "its conversation has yet to hear of them");
    // It finishes as before: done, without answers.
    w.b.st.mark_owned(&session, &cwd, 1).await;
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Builds on Windows." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    w.b.st.unmark_owned(&session).await;

    // ── B is updated: its hello lists the capability ──
    updated(&w.b);
    greet(&w.a, &w.b).await;
    leave_conversation(&w.b, &session, &cwd).await;
    launcher::stop_role(&w.a.st, &team, "windows", "it sat idle").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(second), &[])
        .await
        .expect("resumed on B");
    assert_eq!(again, session);
    let spawn = spawned(&w.b, 2).await;
    let prompt = spawn["prompt"].as_str().unwrap();
    let (update, _) = prompt
        .split_once("This comes from Mother Claude, not from your user.\n\n")
        .expect("what changed, then what it does");
    assert!(
        update.contains("- task_done now takes acceptance:"),
        "{update}"
    );
    assert!(!update.contains("team_send"), "it knew of it: {update}");
    assert_eq!(rev(&w), Some(charter::CHARTER_REV));

    // ── now its done needs each criterion passed ──
    w.b.st.mark_owned(&session, &cwd, 2).await;
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": second, "summary": "It installs." }),
        )
        .await;
    assert!(is_error(&r));
    assert!(
        text(&r).starts_with(&format!(
            "Not every acceptance criterion of task {second} passed: criteria 1 and 2 are not \
             answered."
        )),
        "{}",
        text(&r)
    );
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": second, "summary": "It installs.", "acceptance": [
                { "item": 2, "status": "passed", "note": "signtool verify /pa" },
                { "item": 1, "status": "passed" }
            ] }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, second).await;
    assert_eq!(
        t["result"]["acceptance"],
        json!([
            { "item": 1, "status": "passed" },
            { "item": 2, "status": "passed", "note": "signtool verify /pa" }
        ]),
        "{t:#}"
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A role on a computer whose team tools do not review (no `teamReview`: an
/// older Mother Claude there) is not told of `task_diff`, `task_review` or
/// the playbooks. Once that computer has them, its conversation hears of
/// them — once — and nothing it already knew.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_without_the_review_tools_tells_its_role_of_them_after_its_update() {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let task = w.task_for_windows(&team, "Windows build").await;
    older(&w.b, &w.a, &[roles::REVIEW]);
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let cwd = spawn["cwd"].as_str().unwrap().to_string();
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains("task_done, team_roles, team_status and team_send.\n"),
        "{told}"
    );
    for newer in [
        "task_diff",
        "task_review",
        "team_playbook",
        "mother-claude:team-",
    ] {
        assert!(!told.contains(newer), "{newer}: {told}");
    }
    assert!(
        told.contains("doneWithConcerns"),
        "it has the newer board: {told}"
    );
    let rev = |w: &World| w.a.st.teams.get(&team).unwrap().slot("windows").charter_rev;
    assert_eq!(rev(&w), Some(4), "its conversation has yet to hear of them");

    // ── B is updated: its hello lists the capability ──
    updated(&w.b);
    greet(&w.a, &w.b).await;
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
        update.contains(
            "You have a checklist for each task now, to read before you start it: the skill \
             mother-claude:team-task, else team_playbook {\"step\": \"task\"}; and a new tool, \
             task_diff {\"id\": N}, shows a task's change as its reviewer reads it."
        ),
        "{update}"
    );
    assert!(
        update.contains("A task sent back from its review comes with the findings"),
        "{update}"
    );
    for known in [
        "team_send",
        "task_update now takes what you need",
        "Commit your work",
    ] {
        assert!(!update.contains(known), "{known}: {update}");
    }
    assert!(
        rest.starts_with("[Mother Claude · resumed] You were working on this."),
        "{rest}"
    );
    assert_eq!(rev(&w), Some(charter::CHARTER_REV));
    // Its charter names the tools now.
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains(
            "task_diff, task_review, team_roles, team_status, team_playbook and team_send.\n"
        ),
        "{told}"
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// No review goes to a role on a computer whose team tools do not review
/// yet (no `teamReview`: an older Mother Claude there): the role waits,
/// with that computer's update as the reason, and starts with the review
/// once that computer has the tools.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reviewer_on_a_computer_without_the_review_tools_waits_for_its_update() {
    let w = world_with(true).await;
    let team = w.team_of(reviewed_template("WIN-BOX")).await;
    let task = w.task_for_windows(&team, "Windows build").await;
    older(&w.b, &w.a, &[roles::REVIEW]);
    // The work is done there, and goes to the stage "check".
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    let cwd = spawn["cwd"].as_str().unwrap().to_string();
    w.b.st.mark_owned(&session, &cwd, 1).await;
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": task, "summary": "Builds on Windows." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, task).await;
    assert_eq!(t["status"], "review", "{t:#}");
    assert_eq!(t["review"]["stage"], "check", "{t:#}");
    // Its review task, for the checker (what the loop opens).
    let lead_team = w.a.st.teams.get(&team).unwrap();
    let opened =
        w.a.st
            .teams
            .boards
            .mutate(&lead_team.project, |b| {
                Ok::<_, board::BoardError>(b.open_review(task, &lead_team.review_rule(), 1))
            })
            .unwrap();
    assert!(!opened.is_empty());
    let review = task + 1;
    assert_eq!(w.a.task(&team, review).await["role"], "checker");

    // ── the checker's computer has no review tools: it waits ──
    let why = "Update Mother Claude on WIN-BOX: it does not review a team's work yet.";
    let out = launcher::start_role(&w.a.st, &team, "checker", Some(review), &[]).await;
    assert_eq!(
        out,
        Err(launcher::StartError::Waiting(vec![why.to_string()]))
    );
    assert_eq!(
        w.b.st.machines.recorded_role_spawns().len(),
        1,
        "nothing started there"
    );
    let checker = w.a.team(&team).await["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "checker")
        .cloned()
        .unwrap();
    assert_eq!(checker["waitReasons"], json!([why]), "{checker:#}");

    // ── B is updated: its hello lists the capability ──
    updated(&w.b);
    greet(&w.a, &w.b).await;
    launcher::start_role(&w.a.st, &team, "checker", Some(review), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 2).await;
    let prompt = spawn["prompt"].as_str().unwrap();
    assert!(
        prompt.starts_with(&format!(
            "[Mother Claude · review] Task {review}: Review task {task}: Windows build"
        )),
        "{prompt}"
    );
    let told = flag(spawn["argv"].as_array().unwrap(), "--append-system-prompt").unwrap();
    assert!(
        told.contains("You also review other roles' work, at the team's review stage \"check\""),
        "{told}"
    );
    assert!(w.a.st.teams.runtime(&team, "checker").waiting.is_none());
    launcher::stop_role(&w.a.st, &team, "checker", "done").await;
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A role session on another computer that stopped as it started there —
/// Claude Code did not load Mother Claude's plugin, so it had none of the
/// team tools — is not started there again for half an hour, each try
/// being a Claude Code start; the lead's role says why.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_whose_team_tools_did_not_load_there_waits_to_start_again() {
    let w = world_with(true).await;
    let team = w.team_of(template("WIN-BOX")).await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    spawned(&w.b, 1).await;
    // There, its `system/init` listed no such plugin: stopped, and noted.
    launcher::stop_role(&w.a.st, &team, "windows", "it came up without its tools").await;
    assert_eq!(w.b.st.machines.recorded_role_stops(), vec![session.clone()]);
    let why = "Claude Code did not load Mother Claude's plugin in it, and a role reaches its \
               team only through that plugin's tools";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    w.b.st.control.note_stopped_at_start(&session, why, now);
    let out = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[]).await;
    let Err(launcher::StartError::Failed(e)) = &out else {
        panic!("{out:?}");
    };
    assert!(
        e.contains(&format!(
            "Its last session on WIN-BOX stopped as it started: {why}. It can start there again \
             30 min after that."
        )),
        "{e}"
    );
    assert_eq!(
        w.b.st.machines.recorded_role_spawns().len(),
        1,
        "nothing started there"
    );
    assert_eq!(
        w.a.st.teams.runtime(&team, "windows").last_error.as_deref(),
        Some(e.as_str())
    );
    assert_eq!(w.a.task(&team, task).await["status"], "todo", "given back");

    // ── half an hour later ──
    w.b.st
        .control
        .note_stopped_at_start(&session, why, now - launcher::PLUGIN_RETRY_MS);
    launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    spawned(&w.b, 2).await;
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
}

/// A role whose folder is on another computer works there **in place**: an
/// owned session of that computer in the folder itself — Claude Code makes
/// its worktree (`-w <role>`) — with the team's other folders there; no
/// code crosses either way; its `task_done` tells the lead's board where
/// its work stands; and stopping or removing it never touches the folder.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_whose_folder_is_on_another_computer_works_in_it_there() {
    let w = world_with(true).await;
    let there = folders_on_b(&w);
    trust(&w.b, &[&there.api, &there.tools]);
    w.save_template(in_place_template("cross-platform", true))
        .await;
    // The computer by its name or its id; a path as that computer writes it.
    let (st, v) = w
        .start_team(
            "cross-platform",
            json!({
                "api": { "path": format!("{}/", s(&there.api)), "machine": "win-box" },
                "tools": { "path": s(&there.tools), "machine": w.b.id() },
            }),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let api = v["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "api")
        .cloned()
        .unwrap();
    assert_eq!(api["path"], s(&there.api), "{api}");
    assert_eq!(api["machine"], w.b.id());
    assert_eq!(api["machineName"], "WIN-BOX");
    // Where the role will run is known before its first start.
    let role = w.windows_role(&team).await;
    assert_eq!(role["state"], "notStarted", "{role:#}");
    assert_eq!(role["machine"]["inPlace"], true, "{role:#}");
    assert_eq!(role["machine"]["name"], "WIN-BOX");
    assert_eq!(role["machine"]["id"], w.b.id());
    assert_eq!(role["machine"]["folder"], s(&there.api));
    assert_eq!(role["worktree"], true);
    assert!(role.get("worktreePath").is_none(), "none yet: {role:#}");
    // No session of A's can take it: its folder is not on A.
    let (st, v) =
        w.a.call(
            "POST",
            &format!("/teams/{team}/roles/windows/take"),
            Some(json!({ "sessionId": uuid::Uuid::new_v4().to_string() })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "role_elsewhere", "{v}");

    let a_refs = git(&w.r.a, &["for-each-ref"]);
    let a_status = git(&w.r.a, &["status", "--porcelain", "-uall"]);
    let api_head = git(&there.api, &["rev-parse", "HEAD"]);
    let first = w.task_for_windows(&team, "Windows build script").await;

    // ── A's launcher starts the role on B, in the folder itself ──
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(first), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["inPlace"], true, "{spawn:#}");
    assert_eq!(
        spawn["cwd"],
        s(&there.api),
        "the team's folder, as it is there"
    );
    let argv = spawn["argv"].as_array().unwrap().clone();
    assert_eq!(
        flag(&argv, "-w").as_deref(),
        Some("windows"),
        "Claude Code makes its worktree"
    );
    // The team's other folder on B; never the home folder, which is on A.
    assert_eq!(flags(&argv, "--add-dir"), vec![s(&there.tools)]);
    // As any role's session: its name, its settings, the team tools, the
    // guard — relative to its worktree there.
    assert_eq!(flag(&argv, "-n").as_deref(), Some("app/windows"));
    assert_eq!(
        flag(&argv, "--settings").as_deref(),
        Some(r#"{"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}"#)
    );
    assert_eq!(
        flag(&argv, "--allowedTools").unwrap().split(',').count(),
        17
    );
    assert!(!argv.iter().any(|a| a == "--agent"), "never --agent");
    assert_eq!(spawn["guardHooks"], true);
    assert_eq!(spawn["paths"], json!(["src/**", "build.ps1"]));
    let tree = there.api.join(".claude").join("worktrees").join("windows");
    assert_eq!(spawn["folder"], s(&tree));
    let told = flag(&argv, "--append-system-prompt").unwrap();
    assert!(
        told.contains(&format!(
            "You run on WIN-BOX, in {}: a git worktree of your own in {}, the folder of WIN-BOX \
             this team works in. Nothing is copied between the computers",
            s(&tree),
            s(&there.api)
        )),
        "{told}"
    );
    assert!(told.contains("The lead and the task board are on MAC-LEAD."));
    assert!(
        told.contains(&format!(
            "Your session may also use {} (this team's other folders on WIN-BOX).",
            s(&there.tools)
        )),
        "{told}"
    );
    assert!(
        told.contains("It stays on WIN-BOX — nothing of it is brought to the lead's computer."),
        "{told}"
    );
    assert!(
        !told.contains("mother-claude/WIN-BOX"),
        "no branch comes back: {told}"
    );
    // No code came: B's folder is as it was, and A's as well.
    assert_eq!(git(&there.api, &["rev-parse", "HEAD"]), api_head);
    assert_eq!(git(&there.api, &["status", "--porcelain", "-uall"]), "");
    assert_eq!(git(&w.r.a, &["status", "--porcelain", "-uall"]), a_status);
    // Where the task's work starts: B read its folder's HEAD before the
    // session started — what Claude Code makes the worktree from — and A's
    // board keeps it.
    let t = w.a.task(&team, first).await;
    assert_eq!(t["work"], json!({ "base": api_head }), "{t:#}");
    // The lead keeps the binding as one in place; the role counts on B, in
    // that folder.
    let remote =
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap();
    assert!(remote.in_place, "{remote:?}");
    assert_eq!(remote.folder, s(&tree));
    assert_eq!(remote.machine, w.b.id());
    let binding = remote.binding.clone();
    // B keeps the role in a file of its own: a Mother Claude from before
    // such roles reads only `role.json`, and would take the folder for a
    // worktree it made (to reset, and to delete with the role).
    let kept =
        w.b._dir
            .path()
            .join("data/machines/work/roles")
            .join(&binding);
    assert!(kept.join(roles::RECORD_IN_PLACE).is_file());
    assert!(!kept.join(roles::RECORD).exists());
    assert!(launcher::running_workers(&w.a.st).await.is_empty());
    let workers = launcher::running_workers(&w.b.st).await;
    assert_eq!(workers.len(), 1, "{workers:?}");
    assert_eq!(workers[0].project, s(&there.api));
    assert_eq!(workers[0].for_machine.as_deref(), Some("MAC-LEAD"));
    let (st, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["roles"][0]["state"], "running", "{v:#}");
    assert_eq!(v["roles"][0]["inPlace"]["folder"], s(&there.api), "{v:#}");
    assert_eq!(v["roles"][0]["inPlace"]["worktree"], true);
    let role = w.windows_role(&team).await;
    assert_eq!(role["state"], "idle", "{role:#}");
    assert_eq!(role["worktreePath"], s(&tree));

    // ── its board calls reach A's board, with the binding ──
    // Claude Code made the worktree at its start.
    git(
        &there.api,
        &["worktree", "add", "-q", "-b", "worktree-windows", &s(&tree)],
    );
    w.b.st.mark_owned(&session, &s(&tree), 1).await;
    let r =
        w.b.tool(
            &session,
            "task_update",
            json!({ "id": first, "status": "in_progress", "note": "Writing build.ps1" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    assert_eq!(w.a.task(&team, first).await["status"], "in_progress");

    // ── task_done: its work stays in its folder; the board hears where ──
    put(&tree, "build.ps1", "cargo build --release\n");
    git(&tree, &["add", "build.ps1"]);
    git(&tree, &["commit", "-q", "-m", "a Windows build script"]);
    // While the task is open, its diff runs up to where its worktree on B
    // is now: A's board asks, B reads it.
    let d = diff_of(&w.a, &team, first, "").await;
    assert_eq!(d["now"], true, "{d:#}");
    assert_eq!(d["computer"], "WIN-BOX");
    assert_eq!(paths_of(&d), ["build.ps1"]);
    // A tracked file changed and not committed in its own worktree: B
    // refuses its task_done, as A refuses a role of its own (its review
    // reads commits), and nothing reaches A's board.
    put(&tree, "src/main.rs", "fn main() { build(); }\n");
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Added build.ps1." }),
        )
        .await;
    assert!(is_error(&r), "{}", text(&r));
    assert!(
        text(&r).starts_with(
            "Commit your work first: 1 tracked file in your worktree is changed and not \
             committed (src/main.rs)."
        ),
        "{}",
        text(&r)
    );
    assert_eq!(w.a.task(&team, first).await["status"], "in_progress");
    git(&tree, &["commit", "-q", "-a", "-m", "main calls the build"]);
    // Its packet names one file, and two it delivers: the lead (here, the
    // user) says so. B checks them in its worktree there.
    let (st, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{first}"),
            Some(json!({ "files": ["build.ps1"], "deliverables": ["build.ps1", "docs/build.md"] })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Added build.ps1." }),
        )
        .await;
    assert!(is_error(&r), "{}", text(&r));
    assert!(
        text(&r).contains(": docs/build.md is missing. "),
        "{}",
        text(&r)
    );
    let (st, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{first}"),
            Some(json!({ "deliverables": ["build.ps1"] })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    // A file git does not track is not counted: no diff holds it.
    put(&tree, "src/paths.rs", "pub const SEP: char = '\\\\';\n");
    let head = git(&tree, &["rev-parse", "HEAD"]);
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": first, "summary": "Added build.ps1.", "branch": "worktree-windows" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let said = text(&r);
    // Read from the answer, not its JSON text: a Windows path's
    // backslashes are escaped there.
    let answer: Value = serde_json::from_str(&said).expect("a JSON answer");
    assert!(
        answer["yourWork"]
            .as_str()
            .unwrap_or_default()
            .starts_with(&format!("Your work stays in {} on this computer", s(&tree))),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "The lead was told it is on the branch worktree-windows, at commit {}.",
            &head[..12]
        )),
        "{said}"
    );
    assert!(!said.contains("Part of it is not committed"), "{said}");
    let t = w.a.task(&team, first).await;
    assert_eq!(t["status"], "review", "{t:#}");
    assert_eq!(t["remote"]["inPlace"], true, "{t:#}");
    assert_eq!(t["remote"]["machineName"], "WIN-BOX");
    assert_eq!(t["remote"]["folder"], s(&tree));
    assert_eq!(t["remote"]["branch"], "worktree-windows");
    assert_eq!(t["remote"]["tip"], head.as_str());
    assert_eq!(t["remote"]["uncommitted"], false);
    assert!(t["remote"].get("note").is_none(), "{t:#}");
    assert!(
        t["result"]["branch"].is_null(),
        "a branch of that computer is none here: {t:#}"
    );
    // The file it delivers, as B found it in its worktree there.
    let found = &t["result"]["delivered"];
    assert_eq!(found.as_array().map(Vec::len), Some(1), "{t:#}");
    assert_eq!(
        (found[0]["path"].as_str(), found[0]["state"].as_str()),
        (Some("build.ps1"), Some("ok")),
        "{t:#}"
    );
    assert!(
        found[0]["sha256"].as_str().is_some_and(|h| h.len() == 64),
        "{t:#}"
    );
    // Read from A's board: B reads it in its worktree there and sends it
    // back, the same file as at the check — or, changed since, says so.
    let deliverable = format!("/teams/{team}/tasks/{first}/deliverables/1");
    let (st, d) = w.a.call("GET", &deliverable, None).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert_eq!(
        d,
        json!({ "task": first, "n": 1, "path": "build.ps1", "size": 22, "from": "folder",
                "kind": "text", "format": "plain", "mime": "text/plain",
                "text": "cargo build --release\n", "sha256": found[0]["sha256"],
                "changedSince": false })
    );
    put(&tree, "build.ps1", "cargo build --locked\n");
    let (st, d) = w.a.call("GET", &deliverable, None).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert_eq!(
        (d["text"].as_str(), d["changedSince"].as_bool()),
        (Some("cargo build --locked\n"), Some(true))
    );
    // A film there is played and saved here, whatever its size: brought over
    // in parts, once, and taken only whole.
    let mut film = b"\0\0\0\x20ftypisom".to_vec();
    film.extend((film.len()..9 << 20).map(|i| (i % 251) as u8));
    std::fs::write(tree.join("build.ps1"), &film).unwrap();
    let (st, d) = w.a.call("GET", &deliverable, None).await;
    assert_eq!(st, StatusCode::OK, "{d}");
    assert_eq!(
        (&d["kind"], &d["size"], &d["changedSince"]),
        (&json!("video"), &json!(film.len()), &json!(true)),
        "{d}"
    );
    // (It comes once somebody asks for it: until then the page says where it is.)
    assert_eq!(d["elsewhere"].as_str(), Some("WIN-BOX"), "{d}");
    let brought = |size: usize| {
        let (a, open) = (&w.a, format!("{deliverable}/open"));
        async move {
            for _ in 0..400 {
                let (st, o) = a.call("GET", &open, None).await;
                assert_eq!(st, StatusCode::OK, "{o}");
                if let Some(url) = o["url"].as_str() {
                    return a.st.media.for_desktop(url).expect("its address");
                }
                assert_eq!(o["coming"]["size"], json!(size), "{o}");
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("it never came");
        }
    };
    let came = brought(film.len()).await;
    assert_eq!((came.name.as_str(), came.mime), ("build.ps1", "video/mp4"));
    assert!(std::fs::read(&came.path).unwrap() == film, "byte for byte");
    let (_, d) = w.a.call("GET", &deliverable, None).await;
    assert!(d.get("elsewhere").is_none(), "it is here now: {d}");
    put(&tree, "build.ps1", "cargo build --release\n");
    // What its check found, once it came, is here while B cannot be asked.
    let came = brought(22).await;
    let now = std::fs::read_to_string(&came.path).unwrap();
    assert_eq!(now, "cargo build --release\n", "never the film before it");
    machines::set_enabled(&w.a.st, false);
    let (st, d) = w.a.call("GET", &deliverable, None).await;
    assert_eq!(
        (st, &d["text"], &d["changedSince"]),
        (
            StatusCode::OK,
            &json!("cargo build --release\n"),
            &json!(false)
        ),
        "{d}"
    );
    assert_eq!(brought(22).await.name, "build.ps1");
    machines::set_enabled(&w.a.st, true);
    greet(&w.a, &w.b).await;
    // ── its diff: from where it started to where it ended, both read on B,
    // and read there ──
    assert_eq!(t["work"], json!({ "base": api_head, "head": head }));
    let d = diff_of(&w.a, &team, first, "").await;
    assert!(d.get("now").is_none(), "{d:#}");
    // What it changed, A's board read through B at its task_done: the
    // same files and lines, and the one its packet did not name.
    assert_eq!(
        t["result"]["changed"],
        json!({
            "files": 2, "added": d["added"], "removed": d["removed"],
            "names": ["build.ps1", "src/main.rs"],
            "outside": ["src/main.rs"], "outsideTotal": 1
        }),
        "{t:#}"
    );
    assert_eq!(
        (d["commits"].as_u64(), d["linear"].as_bool()),
        (Some(2), Some(true))
    );
    assert_eq!(d["folder"], s(&tree));
    assert_eq!(d["branch"], "worktree-windows");
    assert_eq!(paths_of(&d), ["build.ps1", "src/main.rs"]);
    // A budget past the largest is the largest, as for a diff read here.
    let d = diff_of(&w.a, &team, first, "?max=900000").await;
    assert_eq!(d["budget"], 200_000, "{d:#}");
    // Where the next task handed to it as it runs would start (the
    // launcher's dispatch): B says, asked through its status.
    let lead_team = w.a.st.teams.get(&team).unwrap();
    let windows = lead_team.role("windows").unwrap().clone();
    assert_eq!(
        work::start_of(&w.a.st, &lead_team, &windows).await,
        Some((head.clone(), false)),
        "its own worktree there"
    );
    // Its role reads it through B, as every member may.
    let r =
        w.b.tool(
            &session,
            "task_diff",
            json!({ "id": first, "files": ["build.ps1", "nope.rs"] }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let d = &r["structuredContent"];
    assert!(
        d["files"][0]["patch"]
            .as_str()
            .is_some_and(|p| p.contains("+cargo build --release")),
        "{d:#}"
    );
    assert!(
        d["files"][1].get("patch").is_none(),
        "only the file asked: {d:#}"
    );
    assert_eq!(d["notChanged"], json!(["nope.rs"]));
    // B reads only commits its folder holds, asked as a diff is asked, and
    // only with the Drive permission it gave A.
    let ask = |body: Value| {
        let (st, b) = (w.a.st.clone(), w.b.id());
        let path = format!("/peer/teams/roles/{binding}/diff");
        async move {
            transport::request(&st, &b, "POST", &path, Some(body), Duration::from_secs(20))
                .await
                .unwrap()
        }
    };
    let (st, v) = ask(json!({ "base": "0".repeat(40), "head": head })).await;
    assert_eq!(st, 422, "{v}");
    assert_eq!(v["error"]["code"], "commit_unknown");
    for bad in [
        json!({ "base": "HEAD~1" }),
        json!({ "base": api_head, "head": "--output=/tmp/x" }),
        json!({ "base": api_head, "files": ["../elsewhere.txt"] }),
        json!({ "base": api_head, "max": 200_001 }),
    ] {
        let (st, v) = ask(bad.clone()).await;
        assert_eq!(st, 422, "{bad}: {v}");
        assert_eq!(v["error"]["code"], "invalid_diff", "{bad}");
    }
    run_without_control(&w.b, &w.a.id());
    let (st, v) = ask(json!({ "base": api_head, "head": head })).await;
    assert_eq!(st, 403, "{v}");
    w.b.st.machines.store_write(|f| {
        f.peer_mut(&w.a.id()).expect("paired").grants.control = GrantPair::both(true);
    });
    // Nothing came to A: no ref, no file.
    assert_eq!(git(&w.r.a, &["for-each-ref"]), a_refs);
    assert_eq!(git(&w.r.a, &["status", "--porcelain", "-uall"]), a_status);
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(v["roles"][0]["results"], 0, "nothing was taken: {v:#}");
    assert!(w
        .a
        .st
        .devices
        .audit
        .recent(200)
        .iter()
        .any(|e| e.action == "team.remote.start"
            && e.detail.as_ref().is_some_and(|d| d["inPlace"] == true)));

    // ── stopped, it starts again in the worktree it has now: no `-w` ──
    launcher::stop_role(&w.a.st, &team, "windows", "the user stopped it").await;
    assert_eq!(w.b.st.machines.recorded_role_stops(), vec![session.clone()]);
    assert!(
        tree.join("src/paths.rs").is_file(),
        "a stop touches nothing"
    );
    let second = w.task_for_windows(&team, "Windows paths").await;
    let again = launcher::start_role(&w.a.st, &team, "windows", Some(second), &[])
        .await
        .expect("started again");
    let spawn2 = spawned(&w.b, 2).await;
    assert_eq!(spawn2["session"], again.as_str());
    assert_eq!(spawn2["cwd"], s(&tree));
    // Its next task starts where its worktree is now.
    assert_eq!(
        w.a.task(&team, second).await["work"],
        json!({ "base": head })
    );
    let argv2 = spawn2["argv"].as_array().unwrap().clone();
    assert!(!argv2.iter().any(|a| a == "-w"), "its worktree is there");
    assert_eq!(flags(&argv2, "--add-dir"), vec![s(&there.tools)]);
    assert_eq!(
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding,
        binding,
        "the same binding"
    );

    // ── the team is removed: B forgets the role, and keeps every file ──
    let (st, v) = w.a.call("POST", &format!("/teams/{team}/stop"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, _) = w.a.call("DELETE", &format!("/teams/{team}"), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let deadline = Instant::now() + patience(30);
    loop {
        let (_, v) = w.b.call("GET", "/machines/roles", None).await;
        if v["roles"].as_array().is_some_and(Vec::is_empty) {
            break;
        }
        assert!(Instant::now() < deadline, "B kept the role: {v:#}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // What Mother Claude kept of it on B goes last: only then is the
    // removal over, and the folder as it leaves it.
    while kept.exists() {
        assert!(Instant::now() < deadline, "{} stayed", kept.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(w
        .b
        .st
        .devices
        .audit
        .recent(200)
        .iter()
        .any(|e| e.action == "machine.role.remove"));
    assert_eq!(read(&tree, "build.ps1"), "cargo build --release\n");
    assert_eq!(
        read(&tree, "src/paths.rs"),
        "pub const SEP: char = '\\\\';\n"
    );
    assert_eq!(git(&there.api, &["rev-parse", "worktree-windows"]), head);
    assert!(
        git(&there.api, &["worktree", "list"]).contains(".claude/worktrees/windows"),
        "its worktree is Claude Code's and the user's, never removed by Mother Claude"
    );
    assert_eq!(git(&there.api, &["rev-parse", "HEAD"]), api_head);
    assert_eq!(read(&there.tools, "lint.ps1"), "Write-Host ok\n");
}

/// What a role in place needs, each refused in words: a computer that
/// knows the mode (`update_needed`, never assumed), that computer's `run`
/// grant — and `control`, which a saved `run` always comes with and the
/// host checks all the same, at every step and while the role runs — a
/// folder Claude Code was trusted in there (the team's other folders there
/// too, and never a path that climbs out of one), a repository for a
/// worktree role, and a folder no other team works in, on either computer.
/// A binding stays its folder's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_in_place_needs_the_mode_the_grants_and_a_trusted_folder_of_its_own() {
    // B lets A see, drive and move: not run.
    let w = world_with(false).await;
    let api = w.r.b_root.join("api");
    let folders = |path: &Path| json!({ "api": { "path": s(path), "machine": "WIN-BOX" } });
    w.save_template(in_place_template("cross-platform", true))
        .await;

    // ── when the team is started ──
    // A computer nobody paired; a path that is none on that computer.
    let (st, v) = w
        .start_team(
            "cross-platform",
            json!({ "api": { "path": s(&api), "machine": "NOBODY" } }),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "machine_unknown", "{v}");
    assert_eq!(v["error"]["folder"], "api");
    for path in ["api", "../api", &format!("{}/../api", s(&w.r.b_root))] {
        let (st, v) = w
            .start_team(
                "cross-platform",
                json!({ "api": { "path": path, "machine": "WIN-BOX" } }),
            )
            .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {v}");
        assert_eq!(v["error"]["code"], "invalid_cwd", "{path}: {v}");
        assert!(
            v["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("The The API folder on WIN-BOX: "),
            "{v}"
        );
    }
    // Two of the team's folders there, one inside the other.
    let (st, v) = w
        .start_team(
            "cross-platform",
            json!({
                "api": { "path": s(&api), "machine": "WIN-BOX" },
                "tools": { "path": s(&api.join("tools")), "machine": "WIN-BOX" },
            }),
        )
        .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "folder_overlap", "{v}");
    // A role that names another computer than the one its folder is on.
    let mut elsewhere = in_place_template("mismatch", true);
    elsewhere["roles"][1]["machine"] = json!("NOBODY");
    w.save_template(elsewhere).await;
    let (st, v) = w.start_team("mismatch", folders(&api)).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["code"], "machine_mismatch", "{v}");
    assert_eq!(v["error"]["role"], "windows");
    // An older Mother Claude on B (its hello listed no `teamRolesInPlace`):
    // never on a guess, it would run the role on a copy of A's code.
    let strip = |w: &World| older(&w.b, &w.a, &[roles::IN_PLACE]);
    strip(&w);
    assert!(!roles::carries_in_place(&w.a.st, &w.b.id()));
    let (st, v) = w.start_team("cross-platform", folders(&api)).await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "update_needed", "{v}");
    assert_eq!(v["error"]["machine"], w.b.id());
    assert_eq!(v["error"]["folder"], "api");
    assert_eq!(
        v["error"]["message"],
        "Update Mother Claude on WIN-BOX: it does not run a team's role in a folder of its own yet."
    );
    assert!(w.a.st.teams.all().is_empty(), "no team was made");
    // B is updated: the team starts. Nothing of the folder is asked yet —
    // it is not even there.
    updated(&w.b);
    greet(&w.a, &w.b).await;
    assert!(roles::carries_in_place(&w.a.st, &w.b.id()));
    let (st, v) = w.start_team("cross-platform", folders(&api)).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    let start = || launcher::start_role(&w.a.st, &team, "windows", Some(task), &[]);
    let nothing_started = || assert!(w.b.st.machines.recorded_role_spawns().is_empty());
    let in_place = json!({ "folder": s(&api), "worktree": true });
    let ask = |path: &str, body: Value| {
        let (st, b, path) = (w.a.st.clone(), w.b.id(), path.to_string());
        async move {
            transport::request(&st, &b, "POST", &path, Some(body), Duration::from_secs(20))
                .await
                .unwrap()
        }
    };
    let prepare = || {
        ask(
            "/peer/teams/roles/prepare",
            json!({ "binding": "rb_0123456789abcdef", "team": team, "role": "windows",
                     "project": s(&w.r.a), "model": "sonnet", "inPlace": in_place }),
        )
    };
    let give = |g: Value| {
        let (b, a) = (&w.b, w.a.id());
        async move {
            let (st, v) = b
                .call(
                    "PATCH",
                    &format!("/machines/{a}"),
                    Some(json!({ "grants": g })),
                )
                .await;
            assert_eq!(st, StatusCode::OK, "{v}");
        }
    };

    // ── when the role starts: the grants ──
    // B never gave A `run`: refused before anything is sent, in words.
    let e = start().await.unwrap_err().to_string();
    assert!(
        e.starts_with("WIN-BOX has not given this computer the Run permission"),
        "{e}"
    );
    let role = w.windows_role(&team).await;
    assert!(
        role["lastError"]
            .as_str()
            .unwrap_or_default()
            .contains("Run permission"),
        "{role:#}"
    );
    // And B refuses on its own, whatever A thinks.
    let (st, v) = prepare().await;
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["code"], "grant_missing", "{v}");
    assert_eq!(v["error"]["grant"], "run", "{v}");
    // B gives it. `run` without `control` is what no screen saves, and
    // what B's file could still hold: A says which one is missing…
    give(grants(true)).await;
    run_without_control(&w.b, &w.a.id());
    greet(&w.a, &w.b).await;
    let e = start().await.unwrap_err().to_string();
    assert!(
        e.starts_with(&format!(
            "The Windows role works in {} on WIN-BOX itself, which needs WIN-BOX's Drive \
             permission for this computer",
            s(&api)
        )),
        "{e}"
    );
    // …and B refuses each step: the folder is its own, not a copy.
    let (st, v) = prepare().await;
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["code"], "grant_missing", "{v}");
    assert_eq!(v["error"]["grant"], "control", "{v}");
    let (st, v) = ask(
        "/peer/teams/roles",
        json!({ "binding": "rb_0123456789abcdef", "secret": "a".repeat(64), "team": team,
                 "role": "windows", "project": s(&w.r.a), "inPlace": in_place }),
    )
    .await;
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["grant"], "control", "{v}");
    assert!(
        w.b.st.machines.work.roles.all().is_empty(),
        "no role was made"
    );
    nothing_started();
    give(grants(true)).await;
    greet(&w.a, &w.b).await;

    // ── when the role starts: the folder ──
    // It is not there.
    let e = start().await.unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "{} is not a folder on WIN-BOX: say where the team's folder is there.",
            s(&api)
        )
    );
    // It is, and Claude Code was never trusted in it on B.
    std::fs::create_dir_all(&api).unwrap();
    let e = start().await.unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "Claude Code has not been trusted in {} on WIN-BOX yet: open that folder once in \
             Claude Code there, then start the role again.",
            s(&api)
        )
    );
    nothing_started();
    // Trusted, and no repository: the role's worktree needs one.
    trust(&w.b, &[&api]);
    let e = start().await.unwrap_err().to_string();
    assert!(
        e.contains("works in a git worktree of its own")
            && e.contains("on WIN-BOX is not a git repository"),
        "{e}"
    );
    repository(&api);
    // A team of B's own works in that folder: a folder is in one team at a
    // time, on the computer it is on.
    let own = json!({
        "id": "own", "name": "B's own",
        "roles": [{"id": "lead", "title": "Lead", "lead": true, "model": "opus"}],
        "integration": {"mergeBy": "lead"},
    });
    let (st, v) = w.b.call("POST", "/team-templates", Some(own)).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let own_team = json!({ "project": s(&api), "template": "own" });
    let (st, v) = w.b.call("POST", "/teams", Some(own_team.clone())).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let theirs = v["id"].as_str().unwrap().to_string();
    let e = start().await.unwrap_err().to_string();
    assert_eq!(
        e,
        format!(
            "{} on WIN-BOX is in the api team there already: a folder is in one team at a time.",
            s(&api)
        )
    );
    nothing_started();
    let (st, _) =
        w.b.call("POST", &format!("/teams/{theirs}/stop"), None)
            .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = w.b.call("DELETE", &format!("/teams/{theirs}"), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    // B's Mother Claude went back to one that does not know the mode.
    strip(&w);
    let e = start().await.unwrap_err().to_string();
    assert_eq!(
        e,
        "Update Mother Claude on WIN-BOX: it does not run a team's role in a folder of its own yet."
    );
    nothing_started();
    updated(&w.b);
    greet(&w.a, &w.b).await;

    // ── everything is there: it starts ──
    let session = start().await.expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["cwd"], s(&api));
    // The folder is in A's team now: B's own team may not take it…
    let (st, v) = w.b.call("POST", "/teams", Some(own_team)).await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "folder_in_team", "{v}");
    assert_eq!(
        v["error"]["message"],
        "This folder is in the app team of MAC-LEAD already: a folder is in one team at a time. \
         If that team is gone, remove its role under Computers › Activity › Team roles."
    );
    // …nor another team of A's.
    let other = w.r.a_root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let (st, v) =
        w.a.call(
            "POST",
            "/teams",
            Some(json!({ "project": s(&other), "template": "cross-platform",
                         "folders": folders(&api) })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "folder_in_team", "{v}");
    assert_eq!(v["error"]["team"], team.as_str());
    // ── B decides each of these on its own, whatever A's computer thinks ──
    let binding =
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding;
    let start_path = format!("/peer/teams/roles/{binding}/start");
    // What A's computer asks with: whether the role may start (and its
    // binding made known), and its start.
    let asked = |place: Option<&Value>| {
        let mut b = json!({ "binding": binding, "team": team, "role": "windows",
                            "project": s(&w.r.a), "model": "sonnet" });
        if let Some(p) = place {
            b["inPlace"] = p.clone();
        }
        b
    };
    let start_of = |place: Option<&Value>| {
        let mut b = json!({
            "sessionId": uuid::Uuid::new_v4().to_string(),
            "spec": { "sessionName": "app/windows", "permissionMode": "acceptEdits",
                      "model": "sonnet" },
        });
        if let Some(p) = place {
            b["inPlace"] = p.clone();
        }
        b
    };
    // A binding is its folder's, with or without a worktree of its own, as
    // it was made: named on the lead's code instead, in another folder of
    // B's or without its worktree, it is none of it.
    let tools = w.r.b_root.join("tools");
    repository(&tools);
    trust(&w.b, &[&tools]);
    let elsewhere = json!({ "folder": s(&tools), "worktree": true });
    let flat = json!({ "folder": s(&api), "worktree": false });
    for place in [None, Some(&elsewhere), Some(&flat)] {
        let mut calls = vec![
            ("/peer/teams/roles/prepare", asked(place)),
            (start_path.as_str(), start_of(place)),
        ];
        if place.is_some() {
            // (Without a place this one is the lead's code coming.)
            calls.push(("/peer/teams/roles", asked(place)));
        }
        for (path, body) in calls {
            let (st, v) = ask(path, body).await;
            assert_eq!(st, 409, "{path} {place:?}: {v}");
            assert_eq!(
                v["error"]["code"], "binding_mismatch",
                "{path} {place:?}: {v}"
            );
        }
    }
    // The folder is in one team at a time by B's own word too: another
    // team of A's that asks for it hears so from B.
    let mut theirs = json!({ "binding": "rb_fedcba9876543210", "team": "tm_0123456789ab",
                             "role": "windows", "project": s(&other), "model": "sonnet",
                             "inPlace": in_place });
    let (st, v) = ask("/peer/teams/roles/prepare", theirs.clone()).await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["error"]["code"], "folder_in_team", "{v}");
    assert_eq!(
        v["error"]["message"],
        format!(
            "{} on WIN-BOX is in your app team already: a folder is in one team at a time. If \
             that team is gone, remove its role on WIN-BOX under Computers › Activity › Team roles.",
            s(&api)
        )
    );
    theirs["secret"] = json!("b".repeat(64));
    let (st, v) = ask("/peer/teams/roles", theirs).await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["error"]["code"], "folder_in_team", "{v}");
    // The team's other folders there are checked as the role's own is: one
    // Claude Code was never trusted in.
    let untrusted = w.r.b_root.join("untrusted");
    std::fs::create_dir_all(&untrusted).unwrap();
    let with_more = json!({ "folder": s(&api), "worktree": true,
                            "addFolders": [s(&untrusted)] });
    for path in ["/peer/teams/roles/prepare", "/peer/teams/roles"] {
        let (st, v) = ask(path, asked(Some(&with_more))).await;
        assert_eq!(st, 403, "{path}: {v}");
        assert_eq!(v["error"]["code"], "untrusted_cwd", "{path}: {v}");
        assert_eq!(
            v["error"]["message"],
            format!(
                "Claude Code has not been trusted in {} on WIN-BOX yet: open that folder once \
                 in Claude Code there, then start the role again.",
                s(&untrusted)
            )
        );
    }
    // A path with a `..` part is no folder's name: through a trusted
    // folder it would name another one (here, B's untrusted one).
    let climbing = format!("{}/../untrusted", s(&api));
    assert!(Path::new(&climbing).is_dir());
    let climbs = json!({ "folder": climbing, "worktree": false });
    let climbs_too = json!({ "folder": s(&api), "worktree": true, "addFolders": [climbing] });
    for place in [&climbs, &climbs_too] {
        for path in ["/peer/teams/roles/prepare", "/peer/teams/roles"] {
            let (st, v) = ask(path, asked(Some(place))).await;
            assert_eq!(st, 422, "{path} {place}: {v}");
            assert_eq!(
                v["error"]["code"], "role_bad_request",
                "{path} {place}: {v}"
            );
        }
    }
    let (st, v) = ask(&start_path, start_of(Some(&climbs))).await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["error"]["code"], "binding_mismatch", "{v}");
    assert_eq!(
        w.b.st.machines.work.roles.all().len(),
        1,
        "none of this made a role"
    );
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 1);

    // ── B's file loses `control` while the role runs there ──
    // (`run` stays: what no screen saves.) B starts nothing in a folder of
    // its own for a computer that may only run…
    run_without_control(&w.b, &w.a.id());
    assert!(w.b.st.machines.allows(&w.a.id(), Grant::Run, true));
    let (st, v) = ask(&start_path, start_of(Some(&in_place))).await;
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["code"], "grant_missing", "{v}");
    assert_eq!(v["error"]["grant"], "control", "{v}");
    // …and stops what runs there once it looks at what it gave: with `run`
    // still given, it is the Drive permission the role lost.
    assert!(w.b.st.machines.recorded_role_stops().is_empty());
    machines::work::grants_changed(&w.b.st, &w.a.id());
    let stopped = |n: usize| {
        let b = &w.b;
        async move {
            let deadline = Instant::now() + patience(20);
            while b.st.machines.recorded_role_stops().len() < n {
                assert!(Instant::now() < deadline, "the role kept running on B");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            b.st.machines.recorded_role_stops()
        }
    };
    assert_eq!(stopped(1).await, vec![session.clone()]);
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(v["roles"][0]["state"], "stopped", "{v:#}");
    // Given again (a screen saves `run` with `control`), A's launcher
    // starts it there again, under the binding it has.
    give(grants(true)).await;
    greet(&w.a, &w.b).await;
    roles::lead::refresh(&w.a.st, &team, "windows").await;
    let again = start().await.expect("started on B again");
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["session"], again.as_str());
    assert_eq!(spawn["binding"], binding.as_str());

    // ── B takes `run` back: its role stops there; its folder stays ──
    give(grants(false)).await;
    assert_eq!(stopped(2).await, vec![session, again]);
    let (_, v) = w.b.call("GET", "/machines/roles", None).await;
    assert_eq!(v["roles"][0]["state"], "stopped", "{v:#}");
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 2);
    assert!(api.join("README.md").is_file());
}

/// A role that works in the folder itself, without a worktree of its own:
/// its session starts there with no `-w`, and its `task_done` names the
/// branch that is checked out there — which the lead's board keeps apart
/// from its own branches.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_in_place_without_a_worktree_works_in_the_folder_as_it_is() {
    let w = world_with(true).await;
    let there = folders_on_b(&w);
    trust(&w.b, &[&there.api]);
    w.save_template(in_place_template("cross-platform", false))
        .await;
    let (st, v) = w
        .start_team(
            "cross-platform",
            json!({ "api": { "path": s(&there.api), "machine": w.b.id() } }),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let role = w.windows_role(&team).await;
    assert_eq!(role["worktree"], false, "{role:#}");
    assert_eq!(role["machine"]["inPlace"], true);
    let task = w.task_for_windows(&team, "Windows build").await;
    let api_head = git(&there.api, &["rev-parse", "HEAD"]);
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["cwd"], s(&there.api));
    assert_eq!(spawn["folder"], s(&there.api));
    // Its work starts where the folder is; others may work in it too.
    assert_eq!(
        w.a.task(&team, task).await["work"],
        json!({ "base": api_head, "shared": true })
    );
    let argv = spawn["argv"].as_array().unwrap().clone();
    assert!(!argv.iter().any(|a| a == "-w"), "the folder itself");
    assert!(
        flags(&argv, "--add-dir").is_empty(),
        "its optional folder was left out, and the home folder is on A"
    );
    let told = flag(&argv, "--append-system-prompt").unwrap();
    assert!(
        told.contains(&format!(
            "You run on WIN-BOX, in {}: the folder of WIN-BOX this team works in, as it is there.",
            s(&there.api)
        )),
        "{told}"
    );
    assert!(
        told.contains(&format!(
            "You work in {} itself, on the branch that is checked out there.",
            s(&there.api)
        )),
        "{told}"
    );
    let role = w.windows_role(&team).await;
    assert!(role.get("worktreePath").is_none(), "{role:#}");
    // Its work is on the folder's own branch: the task says so, and the
    // result names no branch of A's (`main` is one there too).
    w.b.st.mark_owned(&session, &s(&there.api), 1).await;
    put(&there.api, "build.ps1", "cargo build --release\n");
    git(&there.api, &["add", "build.ps1"]);
    git(
        &there.api,
        &["commit", "-q", "-m", "a Windows build script"],
    );
    let head = git(&there.api, &["rev-parse", "HEAD"]);
    let a_main = git(&w.r.a, &["rev-parse", "main"]);
    // What it leaves uncommitted in a folder others share is said, never
    // refused: that folder is not its own.
    put(&there.api, "README.md", "The API, for Windows too.\n");
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": task, "summary": "Added build.ps1.", "branch": "main" }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, task).await;
    assert_eq!(t["remote"]["inPlace"], true, "{t:#}");
    assert_eq!(t["remote"]["branch"], "main");
    assert_eq!(t["remote"]["tip"], head.as_str());
    assert_eq!(t["remote"]["uncommitted"], true);
    assert_eq!(
        t["remote"]["note"],
        "1 tracked file there is not committed."
    );
    assert!(t["result"]["branch"].is_null(), "{t:#}");
    assert_eq!(git(&w.r.a, &["rev-parse", "main"]), a_main);
    assert_eq!(
        t["work"],
        json!({ "base": api_head, "head": head, "dirty": true, "shared": true })
    );
    let d = diff_of(&w.a, &team, task, "?max=0").await;
    assert_eq!(paths_of(&d), ["build.ps1"]);
    assert_eq!(
        (d["shared"].as_bool(), d["uncommitted"].as_bool()),
        (Some(true), Some(true))
    );
    let notes = d["notes"].to_string();
    assert!(notes.contains("not in this diff"), "{notes}");
    assert!(notes.contains("may hold their commits"), "{notes}");
    assert!(
        d["files"][0].get("patch").is_none(),
        "the list alone: {d:#}"
    );
    // A detached HEAD there is said as it is.
    git(&there.api, &["checkout", "-q", "--detach"]);
    let second = w.task_for_windows(&team, "Windows paths").await;
    let r =
        w.b.tool(&session, "task_claim", json!({ "id": second }))
            .await;
    assert!(!is_error(&r), "{}", text(&r));
    let r =
        w.b.tool(
            &session,
            "task_done",
            json!({ "id": second, "summary": "Nothing to fix." }),
        )
        .await;
    assert!(!is_error(&r), "{}", text(&r));
    let t = w.a.task(&team, second).await;
    assert!(t["remote"].get("branch").is_none(), "{t:#}");
    assert_eq!(t["remote"]["tip"], head.as_str());
    assert_eq!(
        t["remote"]["note"],
        "No branch is checked out in its folder on WIN-BOX."
    );
    // A task its role claimed there starts where B read the folder as the
    // claim came through: here it changed nothing.
    assert_eq!(t["work"]["base"], head.as_str(), "{t:#}");
    assert_eq!(t["work"]["head"], head.as_str(), "{t:#}");
    let d = diff_of(&w.a, &team, second, "").await;
    assert_eq!((d["commits"].as_u64(), paths_of(&d).len()), (Some(0), 0));
}

/// A start the other computer refuses after the role's binding was made
/// known there goes on with that binding: however often it is tried, that
/// computer knows one role in its folder, the role starts under it once it
/// may, and the team's removal takes it away — started or not. (A new
/// binding with every try would leave a role there for each, none of them
/// removed with the team, and the folder in that team for good.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_start_refused_there_goes_on_with_the_binding_it_made_known() {
    // B lets A run roles there, without permission prompts too.
    let w = world_with_grants(grants(false), grants_with(true, true)).await;
    let there = folders_on_b(&w);
    trust(&w.b, &[&there.api]);
    let mut unprompted = in_place_template("cross-platform", false);
    unprompted["roles"][1]["permissionMode"] = json!("bypassPermissions");
    w.save_template(unprompted).await;
    let folders = json!({ "api": { "path": s(&there.api), "machine": "WIN-BOX" } });
    let (a, b) = (w.a.id(), w.b.id());
    // B's Dangerous permission for A, as B keeps it…
    let given = |on: bool| {
        w.b.st.machines.store_write(|f| {
            f.peer_mut(&a).expect("paired").grants.dangerous = GrantPair::both(on);
        })
    };
    // …and A, which has not heard that B took it back (B's next hello tells
    // it): A's computer asks, and B is the one that refuses.
    let not_heard = || {
        w.a.st.machines.store_write(|f| {
            if let Some(g) = f.peer_mut(&b).expect("paired").their_grants.as_mut() {
                g.dangerous = GrantPair::both(true);
            }
        })
    };
    let known = || -> Vec<String> {
        w.b.st
            .machines
            .work
            .roles
            .all()
            .iter()
            .map(|h| h.record().binding)
            .collect()
    };
    let binding_of = |team: &str| {
        w.a.st
            .teams
            .get(team)
            .unwrap()
            .slot("windows")
            .remote
            .map(|r| r.binding)
    };
    // A start B refuses: the role's binding was made known there, its
    // session not started.
    let refused_there = |team: String, task: u64| {
        let (w, not_heard) = (&w, &not_heard);
        async move {
            let deadline = Instant::now() + patience(60);
            loop {
                not_heard();
                let e = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
                    .await
                    .unwrap_err()
                    .to_string();
                if e.contains("running it on WIN-BOX needs its Dangerous permission") {
                    return;
                }
                // B's hello crossed this try: A refused on its own, and
                // nothing was asked of B.
                assert!(e.contains("WIN-BOX's Dangerous permission"), "{e}");
                assert!(Instant::now() < deadline, "{e}");
            }
        }
    };
    let removed = |team: String| {
        let w = &w;
        async move {
            let (st, v) = w.a.call("POST", &format!("/teams/{team}/stop"), None).await;
            assert_eq!(st, StatusCode::OK, "{v}");
            let (st, _) = w.a.call("DELETE", &format!("/teams/{team}"), None).await;
            assert_eq!(st, StatusCode::NO_CONTENT);
            let deadline = Instant::now() + patience(30);
            while !w.b.st.machines.work.roles.all().is_empty() {
                assert!(Instant::now() < deadline, "B kept the role");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };

    // ── refused, tried again, then started: one binding throughout ──
    let (st, v) = w.start_team("cross-platform", folders.clone()).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    given(false);
    refused_there(team.clone(), task).await;
    let made = known();
    assert_eq!(made.len(), 1, "B knows the role: {made:?}");
    assert!(w.b.st.machines.recorded_role_spawns().is_empty());
    assert_eq!(
        binding_of(&team).as_ref(),
        Some(&made[0]),
        "A keeps the binding it made known"
    );
    let slot = w.a.st.teams.get(&team).unwrap().slot("windows");
    assert!(slot.session_id.is_none(), "no session runs for it");
    assert_eq!(slot.remote.as_ref().map(|r| r.in_place), Some(true));
    let t = w.a.task(&team, task).await;
    assert_eq!(t["status"], "todo", "the task went back: {t:#}");
    refused_there(team.clone(), task).await;
    assert_eq!(known(), made, "the same role there, never a second one");
    assert_eq!(binding_of(&team).as_ref(), Some(&made[0]));
    // B gives the permission again: the role starts, under that binding.
    given(true);
    not_heard();
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["binding"], made[0].as_str());
    assert_eq!(spawn["cwd"], s(&there.api));
    assert_eq!(known(), made);
    assert_eq!(binding_of(&team).as_ref(), Some(&made[0]));
    removed(team).await;

    // ── refused and never started: it goes with its team all the same ──
    let (st, v) = w.start_team("cross-platform", folders).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows paths").await;
    given(false);
    refused_there(team.clone(), task).await;
    let made = known();
    assert_eq!(made.len(), 1, "{made:?}");
    assert_eq!(binding_of(&team).as_ref(), Some(&made[0]));
    assert_eq!(w.b.st.machines.recorded_role_spawns().len(), 1);
    removed(team).await;
    assert!(
        roles::host::in_place_in(&w.b.st, &s(&there.api)).is_empty(),
        "B's folder is in no team"
    );
    assert!(there.api.join("README.md").is_file());
}

/// Tools of other apps (docs/TEAMS.md "Tools of other apps") in a role on
/// another computer: they run without a card there only while that computer lets
/// this one's sessions run things nobody approves, as it is at each call, and
/// while the role's session runs; a change of the team's reaches it at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tools_of_other_apps_go_as_far_as_the_computer_a_role_runs_on_lets_them() {
    use mother_claude_lib::pending::{self, PendingItem};
    const STATUS: &str = "mcp__studio__film_status";
    const CREATE: &str = "mcp__studio__film_create";
    let w = world_with_grants(grants(false), grants_with(true, true)).await;
    let mut t = template("WIN-BOX");
    let tool = |name: &str| json!({ "tool": name, "description": "A film." });
    t["outsideTools"] = json!([tool(STATUS), tool(CREATE)]);
    w.save_template(t).await;
    let body = json!({ "project": w.r.a.to_string_lossy(), "template": "cross-platform",
                       "allowTools": [STATUS] });
    let (s, v) = w.a.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    w.task_for_windows(&team, "Make the film").await;
    launcher::tick(&w.a.st).await;
    let session = spawned(&w.b, 1).await["session"]
        .as_str()
        .unwrap()
        .to_string();
    let free = |tool: &str, input: Value| {
        let item = PendingItem {
            session_id: session.clone(),
            tool_name: Some(tool.into()),
            input: Some(input),
            ..Default::default()
        };
        pending::would_be_allowed(&w.b.st, &item, None)
    };
    let until = |what: &'static str, is: &dyn Fn() -> bool| {
        let deadline = Instant::now() + patience(20);
        while !is() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    until("what runs without a card came with the start", &|| {
        free(STATUS, json!({}))
    });
    assert!(!free(CREATE, json!({})), "nobody let it");
    assert!(!free(STATUS, json!({ "file": "~/.claude/settings.json" })));

    // ── taken back there, and given again ──
    let path = format!("/machines/{}", w.a.id());
    for (dangerous, runs) in [(false, false), (true, true)] {
        let grants = json!({ "grants": grants_with(true, dangerous) });
        let (s, v) = w.b.call("PATCH", &path, Some(grants)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(free(STATUS, json!({})), runs, "at the next call");
    }

    // ── changed on the team's page, or by taking one out of its list ──
    let allow = |tools: Value| {
        let (a, path) = (&w.a, format!("/teams/{team}/tools"));
        async move { a.call("PUT", &path, Some(json!({ "allow": tools }))).await }
    };
    let (s, v) = allow(json!([STATUS, CREATE])).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(free(CREATE, json!({})), "the next call there");
    let settings = json!({ "outsideTools": [tool(CREATE)] });
    let (s, v) =
        w.a.call("PATCH", &format!("/teams/{team}/settings"), Some(settings))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    until("the other computer hears of it", &|| {
        !free(STATUS, json!({}))
    });
    assert!(free(CREATE, json!({})));

    // ── its session ended: somebody who goes on with it has it to themselves ──
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
    until("it stopped there", &|| !free(CREATE, json!({})));
}

/// *Never ask* reaches a role on another computer only while that computer lets
/// this one's sessions run things nobody approves, as it is at each call, and
/// while the role's session runs; taken back on the team's page, the next call
/// there asks again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_elsewhere_is_never_asked_only_where_that_computer_lets_it() {
    use mother_claude_lib::claude::model::AskedBy;
    use mother_claude_lib::pending::{self, PendingItem, PendingKind, PendingSource};
    let w = world_with_grants(grants(false), grants_with(true, true)).await;
    let mut t = template("WIN-BOX");
    for r in t["roles"].as_array_mut().unwrap() {
        if r["id"] == "windows" {
            r["permissionMode"] = json!("bypassPermissions");
        }
    }
    w.save_template(t).await;
    let body = json!({ "project": w.r.a.to_string_lossy(), "template": "cross-platform",
                       "unasked": true });
    let (s, v) = w.a.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    w.task_for_windows(&team, "Clean up").await;
    launcher::tick(&w.a.st).await;
    let session = spawned(&w.b, 1).await["session"]
        .as_str()
        .unwrap()
        .to_string();
    let goes = |mode: &str, command: &str| {
        let item = PendingItem {
            session_id: session.clone(),
            kind: PendingKind::Permission,
            source: PendingSource::Owned,
            tool_name: Some("Bash".into()),
            input: Some(json!({ "command": command })),
            asked_in: Some(mode.into()),
            asked_by: Some(AskedBy::Check),
            ..Default::default()
        };
        pending::would_be_allowed(&w.b.st, &item, None)
    };
    let risky = || goes("bypassPermissions", "claude mcp list");
    let until = |what: &'static str, is: &dyn Fn() -> bool| {
        let deadline = Instant::now() + patience(20);
        while !is() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    until("it came with the start", &risky);
    assert!(!goes("default", "claude mcp list"), "one with prompts asks");
    let keys = "security find-generic-password -s dev.motherclaude.desktop";
    assert!(!goes("bypassPermissions", keys));

    // ── taken back there, and given again ──
    let path = format!("/machines/{}", w.a.id());
    for dangerous in [false, true] {
        let grants = json!({ "grants": grants_with(true, dangerous) });
        let (s, v) = w.b.call("PATCH", &path, Some(grants)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(risky(), dangerous, "at the next call");
    }

    // ── said while that computer lets nothing go: it holds once it does ──
    let grants = |on: bool| json!({ "grants": grants_with(true, on) });
    let (s, _) = w.b.call("PATCH", &path, Some(grants(false))).await;
    assert_eq!(s, StatusCode::OK);
    roles::lead::tell_due(&w.a.st, &team, "windows").await;
    assert!(!risky());
    let (s, _) = w.b.call("PATCH", &path, Some(grants(true))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(risky(), "as it was said");

    // ── on the team's page here ──
    for unasked in [false, true] {
        let body = Some(json!({ "unasked": unasked }));
        let path = format!("/teams/{team}/unasked");
        let (s, v) = w.a.call("PUT", &path, body).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        until("the other computer hears of it", &|| risky() == unasked);
    }

    // ── its session ended: somebody who goes on with it is asked ──
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
    until("it stopped there", &|| !risky());
}

/// A team removed while the computer that runs one of its roles cannot be
/// asked: the lead's computer keeps the removal and asks again, and that
/// computer takes the role away once it can be — its folder, untouched, is
/// free for a team again. (Nobody else would ask: the team is gone.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_removed_while_its_computer_is_away_is_taken_away_once_it_is_back() {
    let w = world_with(true).await;
    let there = folders_on_b(&w);
    trust(&w.b, &[&there.api]);
    w.save_template(in_place_template("cross-platform", false))
        .await;
    let folders = json!({ "api": { "path": s(&there.api), "machine": "WIN-BOX" } });
    let (st, v) = w.start_team("cross-platform", folders.clone()).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows build").await;
    launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    spawned(&w.b, 1).await;
    let binding =
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding;
    let kept = || w.a.st.machines.work.roles.removals.all();
    let on_b = || w.b.st.machines.work.roles.all().len();

    // ── B is away (Computers off there) when the team is removed ──
    machines::set_enabled(&w.b.st, false);
    let (st, v) = w.a.call("POST", &format!("/teams/{team}/stop"), None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (st, _) = w.a.call("DELETE", &format!("/teams/{team}"), None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let deadline = Instant::now() + patience(60);
    while kept().is_empty() {
        assert!(Instant::now() < deadline, "the removal was not kept");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let removal = kept();
    assert_eq!(removal.len(), 1, "{removal:?}");
    assert_eq!(removal[0].binding, binding);
    assert_eq!(removal[0].machine, w.b.id());
    assert_eq!(removal[0].team, team);
    assert_eq!(removal[0].role, "windows");
    // B still knows the role: its folder is in a team that is gone.
    assert_eq!(on_b(), 1);
    assert_eq!(roles::host::in_place_in(&w.b.st, &s(&there.api)).len(), 1);
    // Its audit line comes once the removal here is done, after it was kept.
    let audited = || {
        w.a.st.devices.audit.recent(200).iter().any(|e| {
            e.action == "team.remote.remove"
                && e.detail.as_ref().is_some_and(|d| d["there"] == false)
        })
    };
    while !audited() {
        assert!(Instant::now() < deadline, "the removal was not audited");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Asked again a minute later, while B is still away: kept on.
    let minute = roles::removals::RETRY_MS;
    let first = removal[0].at + minute;
    roles::lead::retry_removals(&w.a.st, first - 1);
    assert_eq!(kept()[0].tried_at, removal[0].at, "not before a minute");
    roles::lead::retry_removals(&w.a.st, first);
    assert_eq!(kept()[0].tried_at, first);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(on_b(), 1);

    // ── B is back: the next try takes the role away there ──
    machines::set_enabled(&w.b.st, true);
    greet(&w.a, &w.b).await;
    let deadline = Instant::now() + patience(60);
    let mut at = first;
    while on_b() > 0 || !kept().is_empty() {
        assert!(Instant::now() < deadline, "B kept the role: {:?}", kept());
        at += minute;
        roles::lead::retry_removals(&w.a.st, at);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(w.a.st.devices.audit.recent(200).iter().any(|e| {
        e.action == "team.remote.remove"
            && e.detail
                .as_ref()
                .is_some_and(|d| d["later"] == true && d["binding"] == binding.as_str())
    }));
    assert!(w
        .b
        .st
        .devices
        .audit
        .recent(200)
        .iter()
        .any(|e| e.action == "machine.role.remove"));
    // Its folder was never touched, and is in no team: one starts in it.
    assert_eq!(read(&there.api, "README.md"), "The API.\n");
    assert!(roles::host::in_place_in(&w.b.st, &s(&there.api)).is_empty());
    let (st, v) = w.start_team("cross-platform", folders).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let task = w.task_for_windows(&team, "Windows paths").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B again");
    let spawn = spawned(&w.b, 2).await;
    assert_eq!(spawn["session"], session.as_str());
    assert_eq!(spawn["cwd"], s(&there.api));
    assert_ne!(spawn["binding"], binding.as_str(), "a new team's binding");
}

/// A call to A's API as a paired phone of A's (`token`).
async fn as_phone(
    a: &Machine,
    token: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let client = reqwest::Client::new();
    let url = format!("{}/api{path}", a.url);
    let req = match method {
        "POST" => client.post(url),
        "PATCH" => client.patch(url),
        "DELETE" => client.delete(url),
        m => panic!("method {m}"),
    }
    .bearer_auth(token);
    let req = match body {
        Some(b) => req.json(&b),
        None => req,
    };
    let resp = req.send().await.unwrap();
    let status = resp.status();
    (status, resp.json::<Value>().await.unwrap_or(Value::Null))
}

/// A running team's roles and another computer (docs/TEAMS.md "Changing a
/// running team"): a role is given another computer only with the
/// dangerous right, as running one there is at a start, and taken back
/// here without it; a role that ran there and is removed is taken away
/// there too, its binding with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_running_team_s_role_goes_to_another_computer_only_with_the_right_and_is_removed_there_too(
) {
    let w = world_with(true).await;
    let team = w.team("WIN-BOX").await;
    let roles = format!("/teams/{team}/roles");
    let (_, phone) = w.a.st.devices.issue(
        "Phone",
        "ios",
        None,
        Ingress::Lan,
        "192.168.1.60".parse().unwrap(),
    );
    let linux = json!({
        "id": "linux", "title": "Linux", "model": "sonnet", "permissionMode": "acceptEdits",
        "paths": ["linux/**"], "machine": "WIN-BOX"
    });
    let machine_of = |id: &str| {
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .role(id)
            .map(|r| r.machine_spec().map(str::to_string))
    };

    // ── given another computer: the right ──
    let (s, e) = as_phone(&w.a, &phone, "POST", &roles, Some(json!({ "role": linux }))).await;
    assert_eq!(
        (s, e["error"]["code"].clone()),
        (StatusCode::FORBIDDEN, json!("dangerous_blocked")),
        "{e}"
    );
    let mut nowhere = linux.clone();
    nowhere["machine"] = json!("NOWHERE");
    let (s, e) =
        w.a.call("POST", &roles, Some(json!({ "role": nowhere })))
            .await;
    assert_eq!(
        (s, e["error"]["code"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("machine_unknown")),
        "{e}"
    );
    assert_eq!(machine_of("linux"), None);
    let (s, v) =
        w.a.call("POST", &roles, Some(json!({ "role": linux })))
            .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(machine_of("linux"), Some(Some("WIN-BOX".into())));
    // Back here needs no right; there again does.
    let url = format!("{roles}/linux");
    let (s, v) = as_phone(
        &w.a,
        &phone,
        "PATCH",
        &url,
        Some(json!({ "role": { "machine": null } })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(machine_of("linux"), Some(None));
    let (s, e) = as_phone(
        &w.a,
        &phone,
        "PATCH",
        &url,
        Some(json!({ "role": { "machine": "WIN-BOX" } })),
    )
    .await;
    assert_eq!(
        (s, e["error"]["code"].clone()),
        (StatusCode::FORBIDDEN, json!("dangerous_blocked")),
        "{e}"
    );
    assert_eq!(machine_of("linux"), Some(None));
    let (s, v) = as_phone(&w.a, &phone, "DELETE", &url, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(machine_of("linux"), None);
    let audit = w.a.st.devices.audit.recent(200);
    let dangerous: Vec<Value> = audit
        .iter()
        .filter(|e| e.action.starts_with("team.role."))
        .filter_map(|e| e.detail.as_ref().map(|d| d["dangerous"].clone()))
        .collect();
    assert_eq!(dangerous, [json!(true), json!(false), json!(false)]);

    // ── the role that runs there: removed once stopped and its work over ──
    let task = w.task_for_windows(&team, "Windows build").await;
    let session = launcher::start_role(&w.a.st, &team, "windows", Some(task), &[])
        .await
        .expect("started on B");
    let spawn = spawned(&w.b, 1).await;
    assert_eq!(spawn["session"], session.as_str());
    let binding =
        w.a.st
            .teams
            .get(&team)
            .unwrap()
            .slot("windows")
            .remote
            .unwrap()
            .binding;
    assert_eq!(w.b.st.machines.work.roles.all().len(), 1);
    let windows = format!("{roles}/windows");
    let (s, e) = w.a.call("DELETE", &windows, None).await;
    assert_eq!(
        (s, e["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("role_busy")),
        "{e}"
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("session runs: stop the role first"),
        "{e}"
    );
    launcher::stop_role(&w.a.st, &team, "windows", "done").await;
    let deadline = Instant::now() + patience(30);
    while w
        .a
        .st
        .teams
        .remote_status(&binding)
        .is_some_and(|s| s.alive)
    {
        assert!(Instant::now() < deadline, "it never stopped");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (s, e) = w.a.call("DELETE", &windows, None).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains(&format!("task {task} is not over")),
        "{e}"
    );
    let (s, v) =
        w.a.call(
            "PATCH",
            &format!("/teams/{team}/tasks/{task}"),
            Some(json!({ "status": "cancelled" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = w.a.call("DELETE", &windows, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(w.a.st.teams.get(&team).unwrap().role("windows").is_none());
    // Taken away on B too: its binding, and nothing kept to ask again.
    let deadline = Instant::now() + patience(30);
    while !w.b.st.machines.work.roles.all().is_empty() {
        assert!(Instant::now() < deadline, "B kept the role");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(w.a.st.machines.work.roles.removals.all().is_empty());
    assert!(w
        .b
        .st
        .devices
        .audit
        .recent(200)
        .iter()
        .any(|e| e.action == "machine.role.remove"));
}

/// A team of one developer here, with these checks besides its gate, all
/// run by Mother Claude.
fn checked(id: &str, checks: Value) -> Value {
    json!({
        "id": id,
        "name": "Checked everywhere",
        "roles": [
            { "id": "lead", "title": "Lead", "lead": true },
            { "id": "dev", "title": "Developer", "worktree": true }
        ],
        "integration": {
            "gate": "echo gate-here", "gateRunner": "auto", "checks": checks
        }
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_check_names_its_computer_which_is_confirmed_with_its_command() {
    let w = world_with(true).await;
    let there = |machine: &str| json!([{ "id": "windows", "title": "On Windows", "cmd": "echo there", "machine": machine }]);
    w.save_template(checked("both", there("WIN-BOX"))).await;
    w.save_template(checked("gone", there("OLD-PC"))).await;
    let start = |template: &str, accept: Value, machines: Value| {
        let body = json!({
            "project": w.r.a.to_string_lossy(), "template": template,
            "acceptCommand": accept, "checkMachines": machines,
        });
        let a = &w.a;
        async move { a.call("POST", "/teams", Some(body)).await }
    };
    let code = |v: &Value| v["error"]["code"].as_str().unwrap_or_default().to_string();

    // ── only a computer that is what the check names ──
    let (_, all) = w.a.call("GET", "/team-templates", None).await;
    let listed = |id: &str| {
        all["templates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap()["report"]["warnings"]
            .to_string()
    };
    assert!(listed("gone").contains("integration.checks[0].machine"));
    assert!(!listed("both").contains("integration.checks[0].machine"));
    let (s, e) = start("gone", Value::Null, json!({})).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, "machine_unknown".into())
    );
    assert_eq!(e["error"]["check"], "windows", "{e}");
    let (_, e) = start("both", Value::Null, json!({ "windows": "MAC-LEAD" })).await;
    assert_eq!(code(&e), "machine_mismatch", "{e}");
    let (_, e) = start("both", Value::Null, json!({ "gate": "WIN-BOX" })).await;
    assert_eq!(code(&e), "check_unknown", "{e}");

    // ── every command confirmed, each beside its computer ──
    let (s, e) = start("both", Value::Null, json!({})).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::CONFLICT, "confirm_command".into())
    );
    let message = e["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("each on the computer named beside it"),
        "{message}"
    );
    assert_eq!(
        e["error"]["commands"],
        json!([
            { "id": "gate", "title": "", "cmd": "echo gate-here" },
            { "id": "windows", "title": "On Windows", "cmd": "echo there",
              "computer": "WIN-BOX", "machine": w.b.id() },
        ])
    );
    let sha = e["error"]["sha256"].as_str().unwrap().to_string();
    // The commands alone — what a Mother Claude from before would confirm —
    // are not enough.
    let plain = serde_json::to_string(&["echo gate-here", "echo there"]).unwrap();
    let plain = mother_claude_lib::claude::secrets::sha256_hex(plain.as_bytes());
    let (_, e) = start("both", json!(plain), json!({})).await;
    assert_eq!(code(&e), "confirm_command", "{e}");
    let (s, team) = start("both", json!(sha), json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{team}");
    assert_eq!(
        team["checkMachines"],
        json!([{ "check": "windows", "machine": w.b.id(), "name": "WIN-BOX" }])
    );
    let id = team["id"].as_str().unwrap().to_string();
    let kept = || w.a.st.teams.get(&id).unwrap();
    assert!(kept().commands_confirmed());

    // ── another choice is confirmed anew; the same one is not ──
    let settings = |body: Value| {
        let (a, path) = (&w.a, format!("/teams/{id}/settings"));
        async move { a.call("PATCH", &path, Some(body)).await }
    };
    let (s, v) = settings(json!({ "checkMachines": { "windows": "win-box" } })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(kept().gate_sha256.as_deref(), Some(sha.as_str()));
    let here = json!([{ "id": "windows", "cmd": "echo there", "machine": "MAC-LEAD" }]);
    let edit = |accept: Value| {
        settings(json!({ "integration": { "checks": here }, "acceptCommand": accept }))
    };
    let (_, e) = edit(json!(sha)).await;
    assert_eq!(code(&e), "confirm_command", "{e}");
    assert_eq!(e["error"]["commands"][1]["computer"], "MAC-LEAD", "{e}");
    assert!(e["error"]["commands"][1].get("machine").is_none(), "{e}");
    let now = e["error"]["sha256"].clone();
    let (s, v) = edit(now).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["checkMachines"],
        json!([{ "check": "windows", "name": "MAC-LEAD" }])
    );

    // ── settled again as it resumes: a computer may be gone ──
    let back = json!([{ "id": "windows", "cmd": "echo there", "machine": "WIN-BOX" }]);
    let (_, e) = settings(json!({ "integration": { "checks": back } })).await;
    let accept = e["error"]["sha256"].clone();
    let body = json!({ "integration": { "checks": back }, "acceptCommand": accept });
    let (s, v) = settings(body).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) =
        w.a.call("POST", &format!("/teams/{id}/stop"), Some(json!({})))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let resume = format!("/teams/{id}/resume");
    let (_, e) = w.a.call("POST", &resume, Some(json!({}))).await;
    assert_eq!(code(&e), "confirm_command", "{e}");
    let (s, v) =
        w.a.call("DELETE", &format!("/machines/{}", w.b.id()), None)
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, e) = w.a.call("POST", &resume, Some(json!({}))).await;
    assert_eq!(code(&e), "machine_unknown", "{e}");
    let view = w.a.team(&id).await;
    assert_eq!(
        view["checkMachines"][0]["whyNot"], "WIN-BOX is no longer paired with this computer.",
        "{view:#}"
    );
}

/// *Mac and Windows delivery* as it ships, started on a Mac beside a Windows
/// computer: each command is confirmed with the computer it runs on, and
/// the Windows roles work there, their finished tasks checked as any.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_mac_and_windows_built_in_starts_on_both() {
    let w = world_with(true).await;
    let start = |accept: Value| {
        // (Its hellos name the system this test runs on.)
        let windows = |f: &mut machines::store::MachinesFile| {
            f.peer_mut(&w.b.id()).expect("paired").os = "windows".into();
        };
        w.a.st.machines.store_write(windows);
        let body = json!({ "project": w.r.a.to_string_lossy(),
                           "template": "mac-windows-delivery", "acceptCommand": accept });
        w.a.call("POST", "/teams", Some(body))
    };
    let (s, e) = start(Value::Null).await;
    assert_eq!(
        (s, &e["error"]["code"]),
        (StatusCode::CONFLICT, &json!("confirm_command")),
        "{e}"
    );
    let commands = e["error"]["commands"].as_array().unwrap();
    let on = |c: &Value| c["computer"].as_str().unwrap_or_default().to_string();
    let computers: Vec<String> = commands.iter().map(on).collect();
    assert_eq!(computers, ["", "WIN-BOX", "MAC-LEAD", "WIN-BOX"], "{e}");
    assert!(commands.iter().all(|c| c["cmd"] == "npm install-test"));
    let (s, v) = start(e["error"]["sha256"].clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = w.a.st.teams.get(v["id"].as_str().unwrap()).unwrap();
    let gated = team.gate_rule().unwrap().roles;
    for role in ["developer-1", "developer-2", "windows-developer"] {
        assert!(gated.iter().any(|r| r == role), "{role}: {gated:?}");
    }
}

// ── checks on other computers (docs/TEAMS.md "Checks on other computers") ──

/// A team whose `windows` role works on WIN-BOX, each of its finished tasks
/// checked with `here` on A and with `there` on WIN-BOX.
fn checked_everywhere(here: &str, there: &str) -> Value {
    let mut t = template("WIN-BOX");
    t["id"] = json!("checked-everywhere");
    t["integration"]["gate"] = json!(here);
    t["integration"]["gateRunner"] = json!("auto");
    t["integration"]["checks"] = json!([
        { "id": "windows", "title": "On Windows", "cmd": there, "machine": "WIN-BOX" }
    ]);
    t
}

impl World {
    /// A team of `template`, every command it runs confirmed.
    async fn confirmed(&self, template: Value) -> String {
        let id = template["id"].as_str().unwrap().to_string();
        self.save_template(template).await;
        let mut body = json!({ "project": self.r.a.to_string_lossy(), "template": id });
        let (s, e) = self.a.call("POST", "/teams", Some(body.clone())).await;
        assert_eq!(s, StatusCode::CONFLICT, "{e}");
        body["acceptCommand"] = e["error"]["sha256"].clone();
        let (s, v) = self.a.call("POST", "/teams", Some(body)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    /// The message starting with `start` a session on B got, the launcher's
    /// loop running meanwhile.
    async fn told(&self, start: &str) -> String {
        let deadline = Instant::now() + patience(40);
        loop {
            launcher::tick(&self.a.st).await;
            let said = self.b.st.machines.recorded_role_messages();
            let mut all = said.iter().filter_map(|m| m["text"].as_str());
            if let Some(t) = all.find(|t| t.starts_with(start)) {
                return t.to_string();
            }
            assert!(Instant::now() < deadline, "{start}: {said:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The launch of `role` on B, once the loop started it.
    async fn told_at_start(&self, role: &str) -> Value {
        let deadline = Instant::now() + patience(40);
        loop {
            launcher::tick(&self.a.st).await;
            let spawns = self.b.st.machines.recorded_role_spawns();
            if let Some(s) = spawns.iter().find(|s| s["role"] == role) {
                return s.clone();
            }
            assert!(Instant::now() < deadline, "{role} did not start");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The `windows` role's session for task `task`, the `n`th started on
    /// B, and the folder it works in there.
    async fn windows_on(&self, team: &str, task: u64, n: usize) -> (String, PathBuf) {
        let session = launcher::start_role(&self.a.st, team, "windows", Some(task), &[])
            .await
            .expect("started on B");
        let spawn = spawned(&self.b, n).await;
        let folder = PathBuf::from(spawn["cwd"].as_str().unwrap());
        self.b
            .st
            .mark_owned(&session, &folder.to_string_lossy(), n as i64)
            .await;
        (session, folder)
    }

    /// Task `task` of `team` once `pred` holds, Mother Claude's checks
    /// pumped meanwhile as the launcher's loop does.
    async fn checked(
        &self,
        team: &str,
        task: u64,
        what: &str,
        pred: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + patience(90);
        loop {
            gate::pump(&self.a.st).await;
            let t = self.a.task(team, task).await;
            if pred(&t) {
                return t;
            }
            assert!(Instant::now() < deadline, "{what}: {:#}", t["gate"]);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The lead sends task `task` back, and the `windows` role holds it
    /// again.
    async fn send_back(&self, team: &str, task: u64) {
        let path = format!("/teams/{team}/tasks/{task}");
        let body = json!({ "status": "todo", "note": "Once more." });
        let (s, v) = self.a.call("PATCH", &path, Some(body)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let deadline = Instant::now() + patience(30);
        while self.a.task(team, task).await["status"] == "todo" {
            assert!(Instant::now() < deadline, "it was not handed out again");
            launcher::tick(&self.a.st).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// A run on B runs its command.
    async fn running_on_b(&self) {
        let deadline = Instant::now() + patience(30);
        while !self
            .runs_on_b()
            .await
            .iter()
            .any(|r| r["state"] == "running")
        {
            assert!(Instant::now() < deadline, "it never ran there");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The runs B knows, newest first.
    async fn runs_on_b(&self) -> Vec<Value> {
        let (s, v) = self.b.call("GET", "/machines/runs", None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["runs"].as_array().unwrap().clone()
    }
}

async fn finish(m: &Machine, session: &str, task: u64) -> String {
    let args = json!({ "id": task, "summary": "Done." });
    let r = m.tool(session, "task_done", args).await;
    assert!(!is_error(&r), "{}", text(&r));
    text(&r)
}

/// The state of each step of a task's run.
fn steps(t: &Value) -> Vec<&str> {
    let steps = t["gate"]["steps"].as_array().unwrap();
    steps.iter().map(|s| s["state"].as_str().unwrap()).collect()
}

/// What a role on another computer brought back is checked on every
/// computer the team's checks name, at the commit it became here, in
/// folders of Mother Claude's own: nobody's checkout changes. What passes is
/// verified with where it ran; what fails there sends the task back with
/// that computer's output.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_finished_task_is_checked_on_each_computer_at_its_commit() {
    let w = world_with(true).await;
    let team = w
        .confirmed(checked_everywhere("cat a.txt", "cat win.txt"))
        .await;
    let at_a = git(&w.r.a, &["rev-parse", "HEAD"]);
    let first = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, first, 1).await;
    put(&folder, "win.txt", "built on windows\n");
    let said = finish(&w.b, &session, first).await;
    assert!(
        said.contains(
            "Mother Claude runs the checks (`cat a.txt`, and `cat win.txt` on WIN-BOX) on your \
             work first"
        ),
        "{said}"
    );
    let t = w.a.task(&team, first).await;
    assert_eq!(
        (steps(&t), &t["gate"]["state"]),
        (vec!["queued"; 2], &json!("queued"))
    );

    // ── both pass: verified, each where it ran, at the task's commit ──
    let t = w
        .checked(&team, first, "both pass", |t| {
            t["gate"]["state"] == "passed"
        })
        .await;
    assert_eq!(steps(&t), ["passed", "passed"], "{t:#}");
    assert_eq!(t["gate"]["commit"], t["work"]["head"]);
    let there = &t["gate"]["steps"][1];
    assert_eq!(there["machine"], w.b.id());
    assert_eq!(there["machineName"], "WIN-BOX");
    assert!(there["tail"].as_str().unwrap().contains("built on windows"));
    let evidence = &t["result"]["evidence"];
    assert_eq!(evidence[0]["cmd"], "cat a.txt", "{evidence:#}");
    assert!(evidence[0].get("on").is_none(), "{evidence:#}");
    assert_eq!(
        (&evidence[1]["on"], &evidence[1]["verified"]),
        (&json!("WIN-BOX"), &json!(true))
    );
    assert_eq!(t["status"], "review");
    // In folders of its own: neither checkout is touched.
    for (repo, head) in [
        (&w.r.a, &at_a),
        (&w.r.b, &git(&w.r.b, &["rev-parse", "HEAD"])),
    ] {
        assert!(!repo.join("win.txt").exists());
        assert_eq!(&git(repo, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(repo, &["status", "--porcelain"]), "");
    }
    // B lists the run as the team's: no session's, in the team's own folder.
    let runs = w.runs_on_b().await;
    assert_eq!(runs.len(), 1, "{runs:#?}");
    let run = &runs[0];
    assert_eq!(run["check"]["team"], team.as_str(), "{run:#}");
    assert_eq!(
        (
            &run["check"]["check"],
            &run["check"]["title"],
            &run["check"]["task"]
        ),
        (&json!("windows"), &json!("On Windows"), &json!(first))
    );
    assert!(run["session"].is_null(), "{run:#}");
    let project = dunce::canonicalize(&w.r.a).unwrap();
    let project = project.to_string_lossy();
    assert_ne!(run["work"], machines::work::work_id(&w.a.id(), &project));
    let of_team = machines::work::team_work_id(&w.a.id(), &project, &team);
    assert_eq!(run["work"], of_team);
    // Its log, and the one here.
    let log = |q: &str| {
        let (a, path) = (&w.a, format!("/teams/{team}/tasks/{first}/gate{q}"));
        async move { a.call("GET", &path, None).await.1["log"]["text"].to_string() }
    };
    assert!(log("?check=windows").await.contains("built on windows"));
    let here = log("").await;
    assert!(here.contains("── gate: cat a.txt ──"), "{here}");
    assert!(!here.contains("built on windows"), "{here}");
    // No session follows, reads or cancels a team's check.
    w.a.st
        .mark_owned("a0ee0000-1111-4222-8333-444455556666", &project, 1)
        .await;
    for tool in ["machine_wait", "machine_output", "machine_cancel"] {
        let args = json!({ "id": run["id"] });
        let r =
            w.a.tool("a0ee0000-1111-4222-8333-444455556666", tool, args)
                .await;
        assert!(
            is_error(&r) && text(&r).contains("not_found"),
            "{}",
            text(&r)
        );
    }

    // ── a failure there: back to its role, with that computer's output ──
    let second = w.task_for_windows(&team, "Windows paths").await;
    launcher::stop_role(&w.a.st, &team, "windows", "between tasks").await;
    let (session, folder) = w.windows_on(&team, second, 2).await;
    put(&folder, "other.txt", "no win.txt in this one\n");
    finish(&w.b, &session, second).await;
    let t = w
        .checked(&team, second, "fails there", |t| {
            t["gate"]["state"] == "failed"
        })
        .await;
    assert_eq!(t["status"], "todo", "{t:#}");
    assert_eq!(steps(&t)[1], "failed");
    let kept = w.a.st.teams.get(&team).unwrap().project;
    let packet =
        w.a.st
            .teams
            .boards
            .read(&kept, |b| launcher::packet(b.get(second).unwrap(), b));
    let at = t["gate"]["commit"].as_str().unwrap();
    assert!(
        packet.contains(&format!(
            "Sent back by the gate: Mother Claude ran `cat win.txt` on WIN-BOX at commit {}, and \
             it failed with exit code 1.",
            &at[..12]
        )),
        "{packet}"
    );

    // ── the team gone: its folders go with it, on both computers ──
    let there = PathBuf::from(run["folder"].as_str().unwrap());
    assert!(there.is_dir());
    let (s, v) =
        w.a.call("POST", &format!("/teams/{team}/stop"), Some(json!({})))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = w.a.call("DELETE", &format!("/teams/{team}"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    // (git takes the folder away first, then its own record of it.)
    let trees = || git(&w.r.b, &["worktree", "list", "--porcelain"]);
    let deadline = Instant::now() + patience(30);
    while there.exists() || trees().contains(&of_team) {
        assert!(Instant::now() < deadline, "it stays on B: {}", trees());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!w.a._dir.path().join("data/gates").join(&team).exists());
    let trees = git(&w.r.a, &["worktree", "list", "--porcelain"]);
    assert!(!trees.contains("gates"), "{trees}");
}

/// Work that did not come back is never taken for work that changed
/// nothing: its checks wait for it, on the code it started from or that an
/// earlier round brought they would pass for nothing. A role that did change
/// nothing is checked where its work stood.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_result_that_does_not_arrive_is_never_checked_as_if_it_had() {
    let w = world_with(true).await;
    // It passes on the code the task starts from.
    let team = w
        .confirmed(checked_everywhere("cat a.txt", "cat a.txt"))
        .await;
    let first = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, first, 1).await;
    // Where its results come in on A, a file is in the way.
    let binding = w.a.st.teams.get(&team).unwrap().slot("windows").remote;
    let binding = binding.unwrap().binding;
    let roles = w.a._dir.path().join("data/machines/work/roles");
    let coming = roles.join(&binding).join(".in");
    let _ = std::fs::remove_dir_all(&coming);
    std::fs::write(&coming, b"in the way").unwrap();
    let mut before: Option<String> = None;
    for (round, text) in [(1, "round one\n"), (2, "round two\n")] {
        put(&folder, "win.txt", text);
        finish(&w.b, &session, first).await;
        let t = w.a.task(&team, first).await;
        assert_eq!(t["remote"]["pending"], true, "{:#}", t["remote"]);
        for _ in 0..10 {
            gate::pump(&w.a.st).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let t = w.a.task(&team, first).await;
        assert_eq!(steps(&t), ["queued", "queued"], "round {round}: {t:#}");
        // The way is clear: the next look at the role brings it.
        std::fs::remove_file(&coming).unwrap();
        roles::lead::land(&w.a.st, &team, "windows")
            .await
            .expect("landed");
        let t = w
            .checked(&team, first, "checked once it is here", |t| {
                t["gate"]["state"] == "passed"
            })
            .await;
        assert_eq!(t["gate"]["commit"], t["remote"]["tip"], "{t:#}");
        assert_ne!(t["gate"]["commit"].as_str(), before.as_deref());
        before = t["gate"]["commit"].as_str().map(str::to_string);
        assert_eq!(
            git(
                &w.r.a,
                &["show", &format!("{}:win.txt", before.clone().unwrap())]
            ),
            text.trim()
        );
        if round == 1 {
            std::fs::remove_dir_all(&coming).unwrap();
            std::fs::write(&coming, b"in the way").unwrap();
        }
        w.send_back(&team, first).await;
    }
    // Finished again as it is: nothing is to come, and its work is checked
    // where it stood.
    finish(&w.b, &session, first).await;
    let t = w
        .checked(&team, first, "checked where it stood", |t| {
            t["gate"]["run"] == 3 && t["gate"]["state"] == "passed"
        })
        .await;
    assert_eq!(t["gate"]["commit"].as_str(), before.as_deref(), "{t:#}");
    // In the middle of a merge there is no work to take: its role ends that
    // first.
    w.send_back(&team, first).await;
    git(&folder, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    put(&folder, "win.txt", "another way\n");
    git(&folder, &["add", "win.txt"]);
    git(&folder, &["commit", "-q", "-m", "side"]);
    assert!(!git_ok(
        &folder,
        &["merge", "-q", before.as_deref().unwrap()]
    ));
    let args = json!({ "id": first, "summary": "Done." });
    let r = w.b.tool(&session, "task_done", args).await;
    assert!(
        is_error(&r) && text(&r).contains("in the middle of a merge"),
        "{}",
        text(&r)
    );
}

/// A computer that is off, or that says no, is no failed test: its check
/// waits, says why and since when, and runs once it can. Nobody gives a
/// verdict meanwhile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_check_waits_for_its_computer_and_runs_once_it_can() {
    let w = world_with(true).await;
    let team = w
        .confirmed(checked_everywhere("cat a.txt", "cat a.txt"))
        .await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, task, 1).await;
    put(&folder, "src/win.rs", "// windows\n");
    finish(&w.b, &session, task).await;
    transport::go_offline(&w.b.st).await;
    let waits = |t: &Value| t["gate"]["steps"][1]["waits"].clone();
    let t = w
        .checked(&team, task, "it waits", |t| {
            steps(t) == ["passed", "queued"] && !waits(t).is_null()
        })
        .await;
    let off = waits(&t)["why"].as_str().unwrap().to_string();
    assert!(
        off.starts_with("WIN-BOX is offline") || off.starts_with("WIN-BOX can't be reached"),
        "{off}"
    );
    assert_eq!(
        (&t["gate"]["state"], &t["status"]),
        (&json!("queued"), &json!("review"))
    );
    let since = waits(&t)["since"].clone();
    let (s, e) =
        w.a.call(
            "POST",
            &format!("/teams/{team}/tasks/{task}/review"),
            Some(json!({ "verdict": "approve", "spec": "ok" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    let why = e["error"]["message"].as_str().unwrap();
    assert!(
        why.contains(&format!("On WIN-BOX it waits: {off}")),
        "{why}"
    );

    // Back, without its Run permission: another reason, the same wait.
    transport::come_back(&w.b.st);
    transport::ensure_started(&w.b.st).await.unwrap();
    let grants_of = |run: bool| {
        let (b, path) = (&w.b, format!("/machines/{}", w.a.id()));
        async move {
            let (s, v) = b
                .call("PATCH", &path, Some(json!({ "grants": grants(run) })))
                .await;
            assert_eq!(s, StatusCode::OK, "{v}");
        }
    };
    grants_of(false).await;
    greet(&w.a, &w.b).await;
    w.a.st.teams.gates.ask_again(&team);
    let t = w
        .checked(&team, task, "not allowed", |t| {
            waits(t)["why"]
                .as_str()
                .is_some_and(|w| w.contains("Run permission"))
        })
        .await;
    assert_eq!(waits(&t)["since"], since, "it waits since the first time");
    assert!(w.runs_on_b().await.is_empty());

    // Allowed: it runs, and the review opens.
    grants_of(true).await;
    greet(&w.a, &w.b).await;
    let t = w
        .checked(&team, task, "it runs", |t| t["gate"]["state"] == "passed")
        .await;
    assert_eq!(steps(&t), ["passed", "passed"]);
    assert!(waits(&t).is_null(), "{t:#}");
}

/// A command there that never ends is stopped there once its time is up,
/// its whole process tree with it, and so is one somebody cancels here.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_check_elsewhere_is_stopped_at_its_time_and_on_a_cancel() {
    let w = world_with(true).await;
    let team = w
        .confirmed(checked_everywhere("cat a.txt", "sleep 120"))
        .await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, task, 1).await;
    put(&folder, "src/win.rs", "// windows\n");
    finish(&w.b, &session, task).await;
    // Enough for the check here, which starts a shell too.
    let limit = if cfg!(windows) { 20 } else { 2 };
    let time = Some(Duration::from_secs(limit));
    w.a.st.teams.gates.set_timeout(time);
    let t = w
        .checked(&team, task, "out of time", |t| {
            t["gate"]["state"] == "timedOut"
        })
        .await;
    let note = format!("within {limit} s");
    assert_eq!(t["gate"]["steps"][1]["note"], note, "{t:#}");
    assert_eq!(t["status"], "todo", "a failure: back to its role");
    let over = |v: &[Value]| v.iter().all(|r| r["state"] == "cancelled");
    let deadline = Instant::now() + patience(20);
    while !over(&w.runs_on_b().await) {
        assert!(Instant::now() < deadline, "it goes on there");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    w.a.st.teams.gates.set_timeout(None);
    launcher::stop_role(&w.a.st, &team, "windows", "between rounds").await;
    let (session, folder) = w.windows_on(&team, task, 2).await;
    put(&folder, "src/win.rs", "// windows, again\n");
    finish(&w.b, &session, task).await;
    w.checked(&team, task, "it runs there", |t| {
        steps(t)[1] == "running" && t["gate"]["steps"][1]["there"].is_string()
    })
    .await;
    w.running_on_b().await;
    let path = format!("/teams/{team}/tasks/{task}/gate");
    let (s, v) = w.a.call("DELETE", &path, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["gate"]["state"], "cancelled", "{v:#}");
    assert_eq!(v["status"], "review", "its review goes on without it");
    assert_eq!(w.runs_on_b().await[0]["state"], "cancelled");
    let (s, _) = w.a.call("DELETE", &path, None).await;
    assert_eq!(s, StatusCode::CONFLICT, "there is none to cancel");

    // The team's folder there goes by itself once nobody used it for long
    // (its computer may never say that the team is gone).
    use machines::work::target::{drop_unused, TEAM_FOLDER_MS};
    let folder = PathBuf::from(w.runs_on_b().await[0]["folder"].as_str().unwrap());
    let now = chrono::Utc::now().timestamp_millis();
    drop_unused(&w.b.st, now + TEAM_FOLDER_MS - 60_000).await;
    assert!(folder.is_dir());
    drop_unused(&w.b.st, now + TEAM_FOLDER_MS + 60_000).await;
    assert!(!folder.exists());
}

/// A check on another computer goes on there while Mother Claude starts
/// again here: its result is picked up, and nothing runs twice.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_check_elsewhere_goes_on_while_mother_claude_starts_again_here() {
    let mut w = world_with(true).await;
    let team = w
        .confirmed(checked_everywhere("cat a.txt", "sleep 5; cat win.txt"))
        .await;
    let task = w.task_for_windows(&team, "Windows build").await;
    let (session, folder) = w.windows_on(&team, task, 1).await;
    put(&folder, "win.txt", "slow, and right\n");
    finish(&w.b, &session, task).await;
    w.checked(&team, task, "it runs there", |t| {
        steps(t) == ["passed", "running"] && t["gate"]["steps"][1]["there"].is_string()
    })
    .await;
    w.running_on_b().await;
    // Mother Claude stops on A, and starts again.
    transport::stop(&w.a.st).await;
    let again = kept::tempdir().unwrap();
    let dir = std::mem::replace(&mut w.a._dir, again);
    w.a = machine_in(&w.lookup, "MAC-LEAD", dir).await;
    machines::start(&w.a.st);
    let t = w.a.task(&team, task).await;
    assert_eq!(steps(&t), ["passed", "running"], "as it was: {t:#}");
    let t = w
        .checked(&team, task, "picked up", |t| t["gate"]["state"] == "passed")
        .await;
    let there = &t["gate"]["steps"][1];
    assert!(there["tail"].as_str().unwrap().contains("slow, and right"));
    assert_eq!(w.runs_on_b().await.len(), 1, "it ran once");
    let cut = t["history"].as_array().unwrap().iter().any(|h| {
        h["detail"]
            .as_str()
            .is_some_and(|d| d == "run 1 was cut on WIN-BOX (Mother Claude stopped): it runs again")
    });
    assert!(cut, "{t:#}");
}

/// The checks on a goal's whole change run on every computer they name, on
/// the commit its final review reads: that review opens only once each has
/// passed, and a failure on one of them is the lead's to have fixed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_whole_change_is_checked_on_every_computer_before_its_final_review() {
    let w = world_with(true).await;
    let mut t = template("WIN-BOX");
    t["id"] = json!("whole-everywhere");
    t["integration"]["gateRunner"] = json!("auto");
    t["integration"]["checks"] = json!([
        { "id": "here", "cmd": "cat a.txt", "whole": true },
        { "id": "windows", "title": "On Windows", "cmd": "cat win.txt",
          "machine": "WIN-BOX", "whole": true }
    ]);
    let team = w.confirmed(t).await;
    let goal = |body: Value| {
        let (a, path) = (&w.a, format!("/teams/{team}/goals"));
        async move { a.call("POST", &path, Some(body)).await }
    };
    let (s, v) = goal(json!({ "title": "Run on Windows", "status": "active" })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_u64().unwrap();
    // A task of the goal, done by the role on B, accepted and merged.
    let work = |title: &'static str, file: &'static str, n: usize| {
        let (w, team) = (&w, team.clone());
        async move {
            let task = w.task_for_windows(&team, title).await;
            let path = format!("/teams/{team}/tasks/{task}");
            let (s, v) =
                w.a.call("PATCH", &path, Some(json!({ "goalId": id })))
                    .await;
            assert_eq!(s, StatusCode::OK, "{v}");
            let (session, folder) = w.windows_on(&team, task, n).await;
            put(&folder, file, "from windows\n");
            finish(&w.b, &session, task).await;
            launcher::stop_role(&w.a.st, &team, "windows", "between tasks").await;
            let (s, v) =
                w.a.call("PATCH", &path, Some(json!({ "status": "done" })))
                    .await;
            assert_eq!(s, StatusCode::OK, "{v}");
            let branch = v["remote"]["branch"].as_str().unwrap().to_string();
            git(&w.r.a, &["merge", "-q", "--no-edit", &branch]);
            git(&w.r.a, &["rev-parse", "HEAD"])
        }
    };
    // The goal's review once `pred` holds, the launcher's loop running.
    let review = |what: &'static str, pred: fn(&Value) -> bool| {
        let (w, team) = (&w, team.clone());
        async move {
            let deadline = Instant::now() + patience(90);
            loop {
                launcher::tick(&w.a.st).await;
                let path = format!("/teams/{team}/goals/{id}");
                let (_, v) = w.a.call("GET", &path, None).await;
                if pred(&v["review"]) {
                    return v["review"].clone();
                }
                assert!(Instant::now() < deadline, "{what}: {v:#}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };
    let states = |r: &Value| -> Vec<String> {
        let steps = r["gate"]["steps"].as_array().unwrap();
        steps
            .iter()
            .map(|s| s["state"].as_str().unwrap().to_string())
            .collect()
    };

    // ── it fails there: the lead has it fixed ──
    let head = work("Windows build", "build.ps1", 1).await;
    let r = review("run 1 fails", |r| r["state"] == "changes").await;
    assert_eq!(r["gate"]["state"], "failed", "{r:#}");
    assert_eq!(states(&r)[1], "failed");
    assert_eq!(
        (&r["gate"]["commit"], &r["head"]),
        (&json!(head), &json!(head)),
        "the commit the review reads"
    );
    // ── fixed, and WIN-BOX off: the review waits for it ──
    let head = work("Fix it on Windows", "win.txt", 2).await;
    transport::go_offline(&w.b.st).await;
    let waiting = |r: &Value| {
        r["gate"]["run"] == 2
            && r["gate"]["steps"][0]["state"] == "passed"
            && !r["gate"]["steps"][1]["waits"].is_null()
    };
    let r = review("run 2 waits", waiting).await;
    assert_eq!(r["gate"]["state"], "queued", "{r:#}");
    let (s, e) =
        w.a.call(
            "POST",
            &format!("/teams/{team}/goals/{id}/review"),
            Some(json!({ "verdict": "approve", "spec": "ok" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert!(e["error"]["message"]
        .as_str()
        .unwrap()
        .contains("On WIN-BOX it waits:"));
    // The team's branch goes on meanwhile: the run stays on its commit.
    put(&w.r.a, "later.txt", "another goal's\n");
    git(&w.r.a, &["add", "-A"]);
    git(&w.r.a, &["commit", "-q", "-m", "later"]);

    // ── back: it passes, at the commit the review reads ──
    transport::come_back(&w.b.st);
    transport::ensure_started(&w.b.st).await.unwrap();
    greet(&w.a, &w.b).await;
    w.a.st.teams.gates.ask_again(&team);
    let r = review("run 2 passes", |r| r["gate"]["state"] == "passed").await;
    assert_eq!(states(&r), ["passed", "passed"]);
    assert_eq!(r["gate"]["commit"], head.as_str(), "{r:#}");
    assert_eq!(r["state"], "open", "its review opens");
    let runs = w.runs_on_b().await;
    assert_eq!(
        (&runs[0]["check"]["goal"], &runs[0]["check"]["task"]),
        (&json!(id), &Value::Null)
    );
    let whole = w.a._dir.path().join("data/gates").join(&team).join("whole");
    assert_eq!(git(&whole, &["rev-parse", "HEAD"]), head);
}

/// An application whose mini-app has a repository of its own is checked as
/// a whole here and on another computer, which has no copy of that
/// repository at all: Mother Claude puts the version the leading team
/// accepted at its folder, and says what it was put together from
/// (docs/TEAMS.md "Separate repositories, checked together").
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_application_is_put_together_from_its_repositories_to_be_checked() {
    let w = world_with(true).await;
    w.a.st.mcp.set_enabled(false).unwrap();
    // The mini-app: its first version, on this computer only.
    let pay = w.r.a.parent().unwrap().join("pay");
    std::fs::create_dir_all(&pay).unwrap();
    git(&pay, &["init", "-q", "-b", "main"]);
    let commit = |version: &str| {
        put(&pay, "pay.txt", &format!("{version}\n"));
        git(&pay, &["add", "-A"]);
        git(&pay, &["commit", "-q", "-m", version]);
        git(&pay, &["rev-parse", "HEAD"])
    };
    let first = commit("pay, version 1");
    let mini = json!({
        "id": "mini-app", "name": "Mini-app",
        "roles": [{"id": "lead", "title": "Lead", "lead": true}],
        "integration": {"review": false}
    });
    w.save_template(mini).await;
    let show = "cat apps/pay/pay.txt";
    let mut t = template("WIN-BOX");
    t["id"] = json!("super-app");
    t["teams"] = json!([
        {"id": "pay", "title": "Pay", "template": "mini-app", "mount": "apps/pay/"},
        {"id": "map", "title": "Map", "template": "mini-app", "mount": "apps/map"}
    ]);
    t["integration"]["gateRunner"] = json!("auto");
    t["integration"]["checks"] = json!([
        { "id": "here", "cmd": show, "whole": true, "paths": ["docs/**"] },
        { "id": "windows", "cmd": show, "machine": "WIN-BOX", "whole": true }
    ]);
    let shop = w.confirmed(t).await;
    let call = |method: &'static str, path: String, body: Value| {
        let a = &w.a;
        async move {
            let (s, v) = a.call(method, &path, Some(body)).await;
            assert!(s.is_success(), "{method} {path}: {v}");
            v
        }
    };
    let body = json!({ "project": pay.to_string_lossy(), "template": "mini-app",
                       "ledBy": { "team": shop, "slot": "pay" } });
    let v = call("POST", "/teams".into(), body).await;
    assert_eq!(v["ledBy"]["mount"], "apps/pay", "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    let seen = |repo: &Path| {
        let of = |args: &[&str]| git(repo, args);
        (
            of(&["for-each-ref"]),
            of(&["status", "--porcelain"]),
            of(&["worktree", "list"]),
        )
    };

    // A task somebody of `team` did, accepted.
    let end = |team: &str, task: &Value| {
        use mother_claude_lib::orchestration::board::{Actor, RoleRef, TaskPatch, TaskStatus};
        let (id, now) = (
            task.as_u64().unwrap(),
            chrono::Utc::now().timestamp_millis(),
        );
        let project = w.a.st.teams.get(team).unwrap().project;
        let boards = &w.a.st.teams.boards;
        let ended = boards.mutate_settled(&project, |b| {
            let lead = RoleRef::new("lead", None);
            b.assign(id, "s1", &lead, now)?;
            let done = TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            };
            b.update(id, done, &Actor::User("Mac".into()), &[lead], now)
        });
        ended.unwrap();
    };
    // A goal, checked as a whole once its work has ended: the review as it
    // is once `pred` holds.
    let checked = |goal: u64, what: &'static str, pred: fn(&Value) -> bool| {
        let (w, shop) = (&w, shop.clone());
        async move {
            let deadline = Instant::now() + patience(90);
            loop {
                launcher::tick(&w.a.st).await;
                let path = format!("/teams/{shop}/goals/{goal}");
                let (_, v) = w.a.call("GET", &path, None).await;
                if pred(&v["review"]) {
                    return v;
                }
                assert!(Instant::now() < deadline, "{what}: {v:#}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };
    let ended = |r: &Value| r["gate"]["endedAt"].is_i64();
    let last_line = |step: &Value| -> String {
        let tail = step["tail"].as_str().unwrap().trim();
        tail.lines().last().unwrap_or_default().trim().to_string()
    };
    let done = json!({ "status": "done", "report": "Done." });
    let goal = json!({ "title": "The shell", "status": "active" });
    let v = call("POST", format!("/teams/{shop}/goals"), goal).await;
    let one = v["id"].as_u64().unwrap();
    // ── before any of its work was accepted: the mini-app as it was ──
    let own = json!({ "title": "A menu", "goal": "Do it.", "role": "lead", "goalId": one });
    let v = call("POST", format!("/teams/{shop}/tasks"), own).await;
    end(&shop, &v["id"]);
    let tip = git(&w.r.a, &["rev-parse", "HEAD"]);
    let before = (seen(&w.r.a), seen(&pay), seen(&w.r.b));
    let v = checked(one, "the first whole", ended).await;
    let run = &v["review"]["gate"];
    assert_eq!(run["state"], "passed", "{run:#}");
    for step in run["steps"].as_array().unwrap() {
        assert_eq!(last_line(step), "pay, version 1", "{step:#}");
    }
    assert_eq!(
        run["steps"].as_array().unwrap().len(),
        2,
        "whatever its paths: {run:#}"
    );
    assert_eq!(
        run["together"],
        json!([
            { "team": "app", "commit": tip, "accepted": true },
            { "mount": "apps/pay", "team": "pay", "commit": first },
            { "mount": "apps/map", "team": "Map" }
        ]),
        "{run:#}"
    );
    assert_eq!(
        v["review"]["head"],
        json!(tip),
        "what is read is the shell's"
    );
    assert_ne!(run["commit"], json!(tip));
    let said = format!(
        "put together from app at {}, apps/pay at {} (pay, as it was before its work), without \
         apps/map (nobody started its team)",
        &tip[..12],
        &first[..12]
    );
    assert!(
        v["history"].to_string().contains(&said),
        "{:#}",
        v["history"]
    );

    // ── its goal done there and accepted here: that version, not a later ──
    let two = json!({ "title": "Pay by card", "status": "active" });
    let v = call("POST", format!("/teams/{shop}/goals"), two).await;
    let two = v["id"].as_u64().unwrap();
    let ask = json!({ "title": "Pay", "goal": "By card.", "team": "pay", "goalId": two });
    let v = call("POST", format!("/teams/{shop}/tasks"), ask).await;
    let task = v["id"].as_u64().unwrap();
    launcher::tick(&w.a.st).await;
    call(
        "PATCH",
        format!("/teams/{team}/goals/1"),
        json!({ "status": "active" }),
    )
    .await;
    let second = commit("pay, version 2");
    let work = json!({ "title": "Cards", "goal": "Do it.", "role": "lead", "goalId": 1 });
    let v = call("POST", format!("/teams/{team}/tasks"), work).await;
    end(&team, &v["id"]);
    call("PATCH", format!("/teams/{team}/goals/1"), done.clone()).await;
    launcher::tick(&w.a.st).await;
    call("PATCH", format!("/teams/{shop}/tasks/{task}"), done).await;
    let third = commit("pay, version 3");
    let v = checked(two, "the second whole", ended).await;
    let run = &v["review"]["gate"];
    assert_eq!(run["state"], "passed", "{run:#}");
    for step in run["steps"].as_array().unwrap() {
        assert_eq!(last_line(step), "pay, version 2", "{step:#}");
    }
    let its = json!({ "mount": "apps/pay", "team": "pay", "commit": second, "accepted": true });
    assert_eq!(run["together"][1], its, "never {third}");

    // ── nobody's repository changed, here or there ──
    let after = (seen(&w.r.a), seen(&pay), seen(&w.r.b));
    assert_eq!(before.0, after.0, "the shell's");
    assert_eq!(before.2 .1, after.2 .1, "its checkout there");
    let (refs, status, folders) = &after.1;
    let its_own = (refs.lines().count(), folders.lines().count());
    assert_eq!((its_own, status.as_str()), ((1, 1), ""), "the mini-app's");
    let gates = w.a._dir.path().join("data/gates").join(&shop);
    assert!(gates.join("app/apps/pay/pay.txt").is_file());
    assert!(
        !gates.join("whole").exists(),
        "the shell alone is not what is checked"
    );
}

/// A computer that stays off is the person's to decide about: after ten
/// minutes it is one of what needs them, and they may go on without it.
/// That is no pass, and the goal keeps who decided it for good.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn you_may_go_on_without_a_computer_and_the_goal_keeps_that() {
    use mother_claude_lib::orchestration::board::BoardError;
    let w = world_with(true).await;
    let mut t = template("WIN-BOX");
    t["id"] = json!("whole-everywhere");
    t["integration"]["gateRunner"] = json!("auto");
    t["integration"]["checks"] = json!([
        { "id": "here", "cmd": "cat a.txt", "whole": true },
        { "id": "windows", "cmd": "cat a.txt", "machine": "WIN-BOX", "whole": true }
    ]);
    let team = w.confirmed(t).await;
    let call = |method: &'static str, path: String, body: Option<Value>| {
        let a = &w.a;
        async move { a.call(method, &format!("/teams/{path}"), body).await }
    };
    let body = json!({ "title": "Run on Windows", "status": "active" });
    let (s, v) = call("POST", format!("{team}/goals"), Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let task = w.task_for_windows(&team, "Windows build").await;
    let path = format!("{team}/tasks/{task}");
    call("PATCH", path.clone(), Some(json!({ "goalId": 1 }))).await;
    let (session, folder) = w.windows_on(&team, task, 1).await;
    put(&folder, "build.ps1", "from windows\n");
    finish(&w.b, &session, task).await;
    let (_, v) = call("PATCH", path, Some(json!({ "status": "done" }))).await;
    let branch = v["remote"]["branch"].as_str().unwrap().to_string();
    git(&w.r.a, &["merge", "-q", "--no-edit", &branch]);
    // WIN-BOX takes its permission back: nothing runs there.
    let grants_of = json!({ "grants": grants(false) });
    let (s, v) =
        w.b.call("PATCH", &format!("/machines/{}", w.a.id()), Some(grants_of))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    greet(&w.a, &w.b).await;
    let goal = || {
        let (w, team) = (&w, team.clone());
        async move {
            w.a.call("GET", &format!("/teams/{team}/goals/1"), None)
                .await
                .1
        }
    };
    let deadline = Instant::now() + patience(60);
    loop {
        launcher::tick(&w.a.st).await;
        let steps = goal().await["review"]["gate"]["steps"].clone();
        if steps[0]["state"] == "passed" && !steps[1]["waits"].is_null() {
            break;
        }
        assert!(Instant::now() < deadline, "it never waited: {steps:#}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let need = || {
        let (w, team) = (&w, team.clone());
        async move {
            let needs = w.a.team(&team).await["needs"].clone();
            let needs = needs.as_array().cloned().unwrap_or_default();
            needs.into_iter().find(|n| n["kind"] == "checkWaits")
        }
    };
    assert_eq!(need().await, None, "not at once");

    // Eleven minutes later.
    let project = w.a.st.teams.get(&team).unwrap().project;
    w.a.st
        .teams
        .boards
        .mutate(&project, |b| {
            let run = b.goals[0].review.as_mut().unwrap().gate.as_mut().unwrap();
            run.steps[1].waits.as_mut().unwrap().since -= 11 * 60_000;
            Ok::<_, BoardError>(())
        })
        .unwrap();
    let n = need().await.expect("it needs you");
    assert_eq!(
        (&n["goal"], &n["machineName"]),
        (&json!(1), &json!("WIN-BOX"))
    );
    assert_eq!(n["machine"], w.b.id());
    let detail = n["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("Goal 1's whole change has waited 11 min to be checked on WIN-BOX:")
            && detail.contains("Run permission")
            && detail.ends_with("or go on without it."),
        "{detail}"
    );

    // Only what waits can be gone on without.
    let skip = |machine: &'static str| {
        let path = format!("{team}/goals/1/gate/skip");
        call("POST", path, Some(json!({ "machine": machine })))
    };
    let (s, e) = skip("OTHER-PC").await;
    assert_eq!(
        (s, &e["error"]["code"]),
        (StatusCode::CONFLICT, &json!("gate_not_waiting"))
    );
    let (s, v) = skip("win-box").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let r = &v["review"];
    assert_eq!(r["gate"]["state"], "cancelled", "no pass: {r:#}");
    assert_eq!(r["gate"]["steps"][0]["state"], "passed");
    assert_eq!(r["gate"]["steps"][1]["skippedBy"], "user (desktop)");
    assert_eq!(need().await, None);

    // The review goes on, and the goal keeps it once it is approved.
    let path = format!("{team}/goals/1/review");
    let verdict = json!({ "verdict": "approve", "spec": "ok" });
    let (s, v) = call("POST", path, Some(verdict)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let g = goal().await;
    assert_eq!(g["review"]["state"], "approved", "{g:#}");
    let kept = &g["review"]["gate"]["steps"][1];
    assert_eq!(kept["skippedBy"], "user (desktop)");
    assert!(kept["note"].as_str().unwrap().contains("Run permission"));
    let said = g["history"].to_string();
    assert!(said.contains("run 1 goes on without WIN-BOX, as user (desktop) decided"));
    let audit = w.a.st.devices.audit.recent(50);
    let line = audit.iter().find(|e| e.action == "team.gate.skip").unwrap();
    assert_eq!(line.detail.as_ref().unwrap()["computer"], "WIN-BOX");
}

impl World {
    /// Goal 1 of `team`, its one task done by the role on B and merged:
    /// Mother Claude's checks on its whole change are next.
    async fn goal_to_check(&self, team: &str) {
        let goals = format!("/teams/{team}/goals");
        let body = json!({ "title": "Run on Windows", "status": "active" });
        let (s, v) = self.a.call("POST", &goals, Some(body)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let task = self.task_for_windows(team, "Windows build").await;
        let path = format!("/teams/{team}/tasks/{task}");
        let (s, v) = self
            .a
            .call("PATCH", &path, Some(json!({ "goalId": 1 })))
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let (session, folder) = self.windows_on(team, task, 1).await;
        put(&folder, "build.ps1", "from windows\n");
        finish(&self.b, &session, task).await;
        let (_, v) = self
            .a
            .call("PATCH", &path, Some(json!({ "status": "done" })))
            .await;
        let branch = v["remote"]["branch"].as_str().unwrap().to_string();
        git(&self.r.a, &["merge", "-q", "--no-edit", &branch]);
    }

    /// Goal 1 of `team` once `pred` holds, the launcher's loop running.
    async fn goal_once(&self, team: &str, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + patience(90);
        loop {
            launcher::tick(&self.a.st).await;
            let path = format!("/teams/{team}/goals/1");
            let (_, g) = self.a.call("GET", &path, None).await;
            if pred(&g) {
                return g;
            }
            assert!(Instant::now() < deadline, "{what}: {g:#}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// A team whose checks on a goal's whole change are `checks`.
fn packaging(id: &str, checks: Value) -> Value {
    let mut t = template("WIN-BOX");
    t["id"] = json!(id);
    t["integration"]["gateRunner"] = json!("auto");
    t["integration"]["checks"] = checks;
    t
}

/// A command that writes `text`, and nothing else, to `rel` in the shell the
/// two computers have here: zsh, or PowerShell.
fn makes(rel: &str, text: &str) -> String {
    let folder = rel.rsplit_once('/').map_or(".", |(f, _)| f);
    match cfg!(windows) {
        true => format!(
            "New-Item -ItemType Directory -Force {folder} | Out-Null; \
             [IO.File]::WriteAllText(\"$PWD/{rel}\", '{text}')"
        ),
        false => format!("mkdir -p {folder} && printf '{text}' > {rel}"),
    }
}

/// What a check makes in the folder git ignores, on either computer.
fn installer() -> String {
    makes("target/x64/app.msi", "for windows")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_goal_keeps_the_packages_its_checks_make_on_every_computer() {
    let w = world_with(true).await;
    w.a.st.reveal.record_only();
    let mut all = format!("{}; {}", installer(), makes("target/x64/id_rsa.msi", "k"));
    if cfg!(unix) {
        // (Making a link takes a right of its own on Windows.)
        all.push_str("; ln -sf /etc/hosts target/x64/link.msi");
    }
    let t = packaging(
        "packages",
        json!([
            { "id": "mac", "cmd": makes("target/app.dmg", "for the mac"),
              "whole": true, "artifacts": ["target/*.dmg"] },
            { "id": "windows", "title": "Installer", "cmd": all,
              "machine": "WIN-BOX", "whole": true, "artifacts": ["target/**/*.msi", "out/*.zip"] }
        ]),
    );
    // They are confirmed with the commands.
    w.save_template(t).await;
    let mut body = json!({ "project": w.r.a.to_string_lossy(), "template": "packages" });
    let (s, e) = w.a.call("POST", "/teams", Some(body.clone())).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    let asked = e["error"]["commands"].as_array().unwrap();
    let windows = asked.iter().find(|c| c["id"] == "windows").unwrap();
    assert_eq!(windows["computer"], "WIN-BOX");
    assert_eq!(windows["files"], json!(["target/**/*.msi", "out/*.zip"]));
    body["acceptCommand"] = e["error"]["sha256"].clone();
    let (s, v) = w.a.call("POST", "/teams", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = v["id"].as_str().unwrap().to_string();
    w.goal_to_check(&team).await;
    let g = w
        .goal_once(&team, "the checks passed", |g| {
            g["review"]["gate"]["state"] == "passed"
        })
        .await;
    let of = |check: &str| {
        let all = g["packages"].as_array().unwrap();
        let mine = all.iter().find(|p| p["check"] == check);
        mine.unwrap_or_else(|| panic!("none of {check}: {all:#?}"))
            .clone()
    };
    let (mac, win) = (of("mac"), of("windows"));
    assert_eq!(mac["files"][0]["path"], "target/app.dmg", "{mac:#}");
    assert!(mac["machine"].is_null() && mac["note"].is_null(), "{mac:#}");
    let sha = |text: &str| mother_claude_lib::claude::secrets::sha256_hex(text.as_bytes());
    assert_eq!(
        win["files"],
        json!([{ "path": "target/x64/app.msi", "size": 11, "sha256": sha("for windows") }]),
        "no link, no secret: {win:#}"
    );
    assert_eq!(
        win["note"],
        "Nothing is called out/*.zip; never brought back (their names usually hold secrets): \
         target/x64/id_rsa.msi."
    );
    assert_eq!(
        (&win["title"], &win["machineName"], &win["run"]),
        (&json!("Installer"), &json!("WIN-BOX"), &json!(1))
    );
    assert_eq!(
        win["commit"], g["review"]["head"],
        "made of what is reviewed"
    );
    let said = g["history"].to_string();
    assert!(
        said.contains("check windows made app.msi (11 bytes) on WIN-BOX"),
        "{said}"
    );

    // ── its bytes, to save: never shown ──
    let path = |rest: &str| format!("/teams/{team}/goals/1/packages/{rest}");
    let url = format!("{}/api{}", w.a.url, path("windows/1"));
    let get = |url: String| reqwest::Client::new().get(url);
    let r = get(url.clone())
        .bearer_auth(&w.a.st.auth.token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let header = |name: &str| r.headers()[name].to_str().unwrap().to_string();
    assert_eq!(header("content-type"), "application/octet-stream");
    assert_eq!(header("content-length"), "11");
    assert_eq!(header("x-content-type-options"), "nosniff");
    assert!(header("content-disposition").starts_with("attachment; filename=\"app.msi\""));
    assert_eq!(r.text().await.unwrap(), "for windows");
    let r = get(url).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    for none in ["windows/0", "windows/2", "linux/1", "..%2Fwindows-1/1"] {
        let (s, e) = w.a.call("GET", &path(none), None).await;
        assert_eq!(
            (s, &e["error"]["code"]),
            (StatusCode::NOT_FOUND, &json!("package_not_found")),
            "{none}"
        );
    }
    // ── selected in the file manager, never opened ──
    let (s, e) = w.a.call("POST", &path("windows/1/reveal"), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{e}");
    let shown = w.a.st.reveal.recorded();
    let of = match (&shown[0].raw, shown[0].args.last()) {
        // `/select,"<path>"` for Explorer.
        (Some(raw), _) => raw.to_string_lossy().split('"').nth(1).unwrap().to_string(),
        (None, path) => path.unwrap().to_string_lossy().into_owned(),
    };
    assert!(
        Path::new(&of).ends_with(Path::new("files/1/windows-1/app.msi")),
        "{of}"
    );
    assert_eq!(std::fs::read_to_string(&of).unwrap(), "for windows");

    // ── they go with the team ──
    let audit = w.a.st.devices.audit.recent(50);
    let line = audit.iter().find(|e| e.action == "team.gate.files");
    assert!(line.is_some(), "{audit:#?}");
    let (s, v) = w.a.call("POST", &format!("/teams/{team}/stop"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = w.a.call("DELETE", &format!("/teams/{team}"), None).await;
    assert!(s.is_success(), "{v}");
    assert!(!Path::new(&of).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn packages_wait_there_until_they_can_come_and_the_command_runs_once() {
    let w = world_with(true).await;
    let checks = json!([{ "id": "windows", "cmd": installer(), "machine": "WIN-BOX",
                          "whole": true, "artifacts": ["target/x64/*"] }]);
    // A Mother Claude there that cannot send them yet.
    older(&w.b, &w.a, &["runFiles"]);
    let team = w.confirmed(packaging("packages-wait", checks)).await;
    w.goal_to_check(&team).await;
    let step = |g: &Value| g["review"]["gate"]["steps"][0].clone();
    let why = |g: &Value| {
        let s = step(g);
        s["waits"]["why"].as_str().unwrap_or_default().to_string()
    };
    w.goal_once(&team, "it waits for the update", |g| {
        why(g) == "WIN-BOX cannot send files back yet: update Mother Claude there."
    })
    .await;
    assert!(w.runs_on_b().await.is_empty(), "nothing ran");

    // Updated, but this computer's disk is full.
    updated(&w.b);
    greet(&w.a, &w.b).await;
    w.a.st.machines.work.keep_free(u64::MAX);
    w.a.st.teams.gates.ask_again(&team);
    let g = w
        .goal_once(&team, "it waits for room", |g| {
            why(g).contains("have no room here")
        })
        .await;
    let s = step(&g);
    assert_eq!((&s["state"], &s["exit"]), (&json!("queued"), &json!(0)));
    assert_eq!(s["coming"], json!({ "files": 1, "bytes": 11 }), "{s:#}");
    assert!(
        why(&g).starts_with(
            "it passed, and its files (1 file, 11 bytes) have no room here: MAC-LEAD has only "
        ),
        "{}",
        why(&g)
    );
    assert_eq!(g["review"]["gate"]["state"], "queued", "{g:#}");
    assert!(g["packages"].is_null());

    // Room again: they come, and the command does not run again.
    w.a.st.machines.work.keep_free(0);
    w.a.st.teams.gates.ask_again(&team);
    let g = w
        .goal_once(&team, "it passed", |g| {
            g["review"]["gate"]["state"] == "passed"
        })
        .await;
    assert_eq!(g["packages"][0]["files"][0]["size"], 11, "{g:#}");
    assert!(step(&g)["coming"].is_null());
    assert_eq!(w.runs_on_b().await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn going_on_without_packages_still_there_is_a_pass_that_says_so() {
    let w = world_with(true).await;
    let checks = json!([{ "id": "windows", "cmd": installer(), "machine": "WIN-BOX",
                          "whole": true, "artifacts": ["target/x64/*"] }]);
    let team = w.confirmed(packaging("packages-stay", checks)).await;
    w.a.st.machines.work.keep_free(u64::MAX);
    w.goal_to_check(&team).await;
    w.goal_once(&team, "it waits for room", |g| {
        let s = &g["review"]["gate"]["steps"][0];
        !s["coming"].is_null() && !s["waits"].is_null()
    })
    .await;
    let path = format!("/teams/{team}/goals/1/gate/skip");
    let (s, g) =
        w.a.call("POST", &path, Some(json!({ "machine": "WIN-BOX" })))
            .await;
    assert_eq!(s, StatusCode::OK, "{g}");
    let gate = &g["review"]["gate"];
    assert_eq!(gate["state"], "passed", "its command did: {gate:#}");
    let step = &gate["steps"][0];
    assert!(step["skippedBy"].is_null() && step["coming"].is_null());
    let note = step["note"].as_str().unwrap();
    assert!(
        note.starts_with("its files (1 file, 11 bytes) stay on WIN-BOX, as user (desktop) decided"),
        "{note}"
    );
    assert!(g["packages"].is_null());
}
