//! ChatGPT in a team (docs/TEAMS.md "Who runs a role"): Claude leads — the
//! fake `claude` —, ChatGPT runs a role — the fake Codex. What it does in a
//! turn stands in its task, in square brackets (`fake-codex.py`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::{Path as At, State};
use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::chatgpt;
use mother_claude_lib::claude::{owned, usage, usage_guard};
use mother_claude_lib::machines::code::GitRunner;
use mother_claude_lib::mcp::{self, Caller, ToolCtx};
use mother_claude_lib::orchestration::sources::Source;
use mother_claude_lib::orchestration::{launcher, roster, runner, scheduler, stand_in};
use mother_claude_lib::pending::{self, PendingItem};
use mother_claude_lib::server::auth::ManageData;
use mother_claude_lib::server::context::{ClientContext, Principal};
use mother_claude_lib::server::monitor;
use mother_claude_lib::server::routes::Body;
use mother_claude_lib::server::ws::ServerEvent;
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::chatgpt::chatgpt_on;
use crate::codex::Fake;
use crate::two::{machine, pair, sessions_run, Machine};

/// What the two computers of one user let each other do.
const GRANTS: &[&str] = &["view", "control", "move", "run"];

struct Team {
    /// The team's computer.
    m: Machine,
    /// The one that has ChatGPT, when that is another.
    on: Option<Machine>,
    codex: Fake,
    project: PathBuf,
    id: String,
}

/// A lead and a writer in one folder, the writer ChatGPT's and held to
/// `copy/`; `more` of the writer's as a template says it.
async fn team(more: Value) -> Team {
    sessions_run();
    let m = machine(&MemoryLookup::new()).await;
    let codex = chatgpt_on(&m, json!({})).await;
    let project = m.folder("campaign");
    team_in(m, None, codex, project, more).await
}

/// The same team on a computer without ChatGPT, paired with one that has it;
/// the project is in git, and on both.
async fn team_apart() -> Team {
    team_apart_with(|_| json!({})).await
}

/// … with more of the writer's, as it is said of the one that has ChatGPT.
async fn team_apart_with(more: impl FnOnce(&Machine) -> Value) -> Team {
    sessions_run();
    let lookup = MemoryLookup::new();
    let (m, on) = (machine(&lookup).await, machine(&lookup).await);
    let codex = chatgpt_on(&on, json!({})).await;
    pair(&m, &on, GRANTS).await;
    let origin = m.folder("origin.git");
    git(&origin, &["init", "--bare", "-q", "."]);
    let (here, there) = (m.folder("projects"), on.folder("projects"));
    let url = origin.to_string_lossy().into_owned();
    git(&here, &["clone", "-q", &url, "campaign"]);
    let project = here.join("campaign");
    std::fs::write(project.join("README.md"), "The campaign.\n").unwrap();
    git(&project, &["add", "-A"]);
    git(&project, &["commit", "-q", "-m", "seed"]);
    git(&project, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    git(&there, &["clone", "-q", &url, "campaign"]);
    let paths = json!({ m.id(): here, on.id(): there });
    let root = json!({ "upsert": [{ "name": "projects", "paths": paths }] });
    let (s, v) = m.call("PUT", "/roots", Some(root)).await;
    assert!(s.is_success(), "{v}");
    on.wait("/roots", "the root", |v| {
        v.to_string().contains("\"projects\"")
    })
    .await;
    // What the other one has is known.
    m.wait("/machines/resources", "its ChatGPT", |v| {
        v["machines"][0]["has"]["chatgpt"]["state"] == "ready"
    })
    .await;
    let more = more(&on);
    team_in(m, Some(on), codex, project, more).await
}

fn git(at: &Path, args: &[&str]) -> String {
    let op = GitRunner::new().isolated().begin().unwrap();
    let out = op.git(at, args);
    out.unwrap_or_else(|e| panic!("git {} in {}: {e}", args.join(" "), at.display()))
}

async fn team_in(
    m: Machine,
    on: Option<Machine>,
    codex: Fake,
    project: PathBuf,
    more: Value,
) -> Team {
    team_asking(m, on, codex, project, more, json!([])).await
}

/// … started with the sessions it may ask (`sources`).
async fn team_asking(
    m: Machine,
    on: Option<Machine>,
    codex: Fake,
    project: PathBuf,
    more: Value,
    sources: Value,
) -> Team {
    m.trusts(&project);
    let mut writer = json!({
        "id": "writer", "title": "Writer", "assistant": "chatgpt",
        "charter": "You write the posts.", "paths": ["copy/**"],
    });
    let own = writer.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    let template = json!({
        "id": "posts", "name": "Posts",
        "roles": [{ "id": "lead", "title": "Lead", "lead": true }, writer],
    });
    let (s, v) = m
        .call(
            "POST",
            "/team-templates",
            Some(json!({ "template": template })),
        )
        .await;
    assert!(s.is_success(), "{v}");
    let start = json!({ "project": project, "template": "posts", "sources": sources });
    let (s, v) = m.call("POST", "/teams", Some(start)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    Team {
        m,
        on,
        codex,
        project,
        id,
    }
}

impl Team {
    /// The computer the writer runs on.
    fn there(&self) -> &Machine {
        self.on.as_ref().unwrap_or(&self.m)
    }

    /// The user writes a task for the writer; the loop starts it.
    async fn task(&self, title: &str, goal: &str) -> u64 {
        let task = json!({ "title": title, "goal": goal, "role": "writer" });
        let path = format!("/teams/{}/tasks", self.id);
        let (s, v) = self.m.call("POST", &path, Some(task)).await;
        assert!(s.is_success(), "{v}");
        v["id"].as_u64().unwrap_or_else(|| panic!("{v}"))
    }

    async fn board(&self, task: u64) -> Value {
        let v = self.m.get(&format!("/teams/{}/tasks", self.id)).await;
        let tasks = v["tasks"].as_array().cloned().unwrap_or_default();
        let one = tasks.into_iter().find(|t| t["id"] == task);
        one.unwrap_or_else(|| panic!("no task {task}: {v:#}"))
    }

    /// Passes of the loop until `ok` says so of the task.
    async fn until(&self, task: u64, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            launcher::tick(&self.m.st).await;
            let t = self.board(task).await;
            if ok(&t) {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (task, role) = (self.board(task).await, self.role().await);
        panic!("{what}: {task:#}\n{role:#}");
    }

    fn slot(&self) -> mother_claude_lib::orchestration::teams::RoleSlot {
        self.m.st.teams.get(&self.id).unwrap().slot("writer")
    }

    fn session(&self) -> String {
        self.slot().session_id.expect("the writer has a session")
    }

    async fn role(&self) -> Value {
        let v = self.m.get(&format!("/teams/{}", self.id)).await;
        let roles = v["roles"].as_array().unwrap().clone();
        roles.into_iter().find(|r| r["id"] == "writer").unwrap()
    }

    /// What the conversation was sent, in order.
    fn told(&self) -> Vec<String> {
        let text = |m: &Value| m["params"]["input"][0]["text"].as_str().map(str::to_string);
        self.codex
            .log("in")
            .iter()
            .filter(|m| m["method"] == "turn/start" || m["method"] == "turn/steer")
            .filter_map(text)
            .collect()
    }

    fn calls(&self, method: &str) -> usize {
        self.codex.called().iter().filter(|m| *m == method).count()
    }

    /// The writer at work on a first task, then between turns.
    async fn works(&self) -> String {
        let task = self.task("A post", "Write it. [say On it.]").await;
        self.until(task, "claimed", |t| t["claimedBy"].is_string())
            .await;
        let id = self.session();
        self.quiet(&id).await;
        id
    }

    async fn quiet(&self, id: &str) {
        let st = &self.there().st;
        for _ in 0..1000 {
            if runner::quiet(st, id).await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("it is still at work: {:?}", st.pending.all());
    }

    /// The user writes to a conversation, which does what stands there.
    async fn say(&self, id: &str, text: &str) {
        let path = format!("/sessions/{id}/message");
        let body = json!({ "text": text });
        let (s, v) = self.there().call("POST", &path, Some(body)).await;
        assert!(s.is_success(), "{v}");
    }

    /// … and is done with it, which nobody was asked about.
    async fn unasked(&self, id: &str, text: &str) {
        let before = self.calls("turn/start");
        self.say(id, text).await;
        for _ in 0..1000 {
            if self.calls("turn/start") > before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        self.quiet(id).await;
    }

    /// What the lead, Claude Code's stand-in in the project, was told that
    /// says `what`, and what waits for its next start.
    async fn lead_told(&self, what: &str) -> Vec<String> {
        let log = std::fs::read_to_string(self.project.join("fake-claude.log"));
        let lines = log.unwrap_or_default();
        let lines = lines.lines().filter_map(|l| serde_json::from_str(l).ok());
        let text = |v: Value| {
            let content = &v["in"]["message"]["content"];
            let first = content[0]["text"].as_str().or(content.as_str());
            first.map(str::to_string)
        };
        let kept = self.m.st.teams.runtime(&self.id, "lead").pending_notices;
        let all = lines.filter_map(text).chain(kept);
        all.filter(|t| t.contains(what)).collect()
    }

    /// [`Self::lead_told`], once somebody was told it.
    async fn heard(&self, what: &str) -> Vec<String> {
        for _ in 0..400 {
            let told = self.lead_told(what).await;
            if !told.is_empty() {
                return told;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("nobody was told «{what}»: {:#}", self.role().await);
    }

    /// The lead calls one of its team tools; what it answered.
    async fn lead_calls(&self, tool: &str, args: Value) -> Value {
        let lead = self.m.st.teams.get(&self.id).unwrap().slot("lead");
        let ctx = ToolCtx {
            state: self.m.st.clone(),
            caller: Caller {
                session_id: lead.session_id,
                cwd: Some(self.project.to_string_lossy().into_owned()),
                owned: true,
                ..Default::default()
            },
        };
        let out = mcp::registry().call(tool, ctx, args).await.unwrap();
        assert!(!out.is_error, "{:?}", out.content);
        out.structured_content.unwrap()
    }

    /// The last thing the conversation was told.
    fn last_told(&self) -> String {
        self.told().pop().unwrap_or_default()
    }

    /// ChatGPT says how full its 5-hour window is.
    fn plan_at(&self, pct: u64) {
        let soon = mother_claude_lib::claude::registry::now_ms() / 1000 + 3600;
        let window = |pct: u64, mins: u64| json!({ "usedPercent": pct, "windowDurationMins": mins, "resetsAt": soon });
        let limits = json!({ "rateLimits": {
            "limitId": "codex", "primary": window(pct, 300), "secondary": window(4, 10_080),
        } });
        chatgpt::account::told(&self.there().st, "account/rateLimits/updated", &limits);
    }

    /// ChatGPT has room again: a turn of another conversation ran to its end, and
    /// what its computer said of it before is old.
    async fn answers_again(&self) {
        let there = self.there();
        let folder = there.folder("another");
        let ask = json!({ "assistant": "chatgpt", "cwd": folder, "prompt": "[say Yes.] Hello?" });
        let (s, v) = there.call("POST", "/sessions", Some(ask)).await;
        assert!(s.is_success(), "{v}");
        self.quiet(v["id"].as_str().unwrap()).await;
        assert!(there.st.chatgpt.account.used_up().is_none());
        self.forgets();
    }

    /// What the other computer said that it has was said long ago.
    fn forgets(&self) {
        if let Some(on) = &self.on {
            self.m.st.machines.resources.peers.forget(&on.id());
        }
    }

    /// Passes of the loop until `ok` says so of the writer's slot.
    async fn slot_is(
        &self,
        what: &str,
        ok: impl Fn(&mother_claude_lib::orchestration::teams::RoleSlot) -> bool,
    ) {
        for _ in 0..200 {
            launcher::tick(&self.m.st).await;
            if ok(&self.slot()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what}: {:#}", self.role().await);
    }

    async fn ticks(&self, n: usize) {
        for _ in 0..n {
            launcher::tick(&self.m.st).await;
        }
    }

    /// Until Claude has the task, which `theirs` had: its session.
    async fn claude_has(&self, task: u64, theirs: &str) -> String {
        let another = |b: &Value| b["claimedBy"].as_str().is_some_and(|s| s != theirs);
        self.until(task, "Claude has the task", another).await;
        self.session()
    }

    /// The user changes the writer.
    async fn change(&self, role: Value) {
        let path = format!("/teams/{}/roles/writer", self.id);
        let body = json!({ "role": role });
        let (s, v) = self.m.call("PATCH", &path, Some(body)).await;
        assert!(s.is_success(), "{v}");
    }

    /// `POST path` with the token a script on this computer has: nobody with a
    /// right to what asks no one.
    async fn script(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let r = reqwest::Client::new()
            .post(format!("{}/api{path}", self.there().url))
            .bearer_auth(&self.there().st.auth.script_token)
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    /// The writer's task is done, whoever has it.
    async fn is_done(&self, task: u64) {
        let done = json!({ "id": task, "summary": "There." });
        self.writer_calls("task_done", done).await;
    }

    /// The lead writes to the writer, which starts for that.
    async fn is_told_to_go_on(&self) {
        let says = json!({ "to": "writer", "message": "Go on." });
        self.lead_calls("team_send", says).await;
    }

    /// The writer's session is stopped.
    async fn stops(&self) {
        let id = self.session();
        let stop = format!("/teams/{}/roles/writer/stop", self.id);
        assert!(self.m.call("POST", &stop, None).await.0.is_success());
        while self.m.st.control.controls(&id) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// What the other computer would have started of Claude Code as `session` (it
    /// only notes it).
    fn started_there(&self, session: &str) -> Value {
        let all = self.there().st.machines.recorded_role_spawns();
        let its = all.into_iter().rfind(|v| v["session"] == json!(session));
        its.unwrap_or_else(|| panic!("no Claude started there as {session}"))
    }

    /// … which runs there from now on, for its tools.
    async fn runs_there(&self, session: &str) {
        let start = self.started_there(session);
        let cwd = start["cwd"].as_str().unwrap();
        self.there().st.mark_owned(session, cwd, 1).await;
    }

    /// How often Claude Code's stand-in was started as `session`.
    fn starts_of(&self, session: &str) -> usize {
        let log = std::fs::read_to_string(self.project.join("fake-claude.log"));
        let log = log.unwrap_or_default();
        let all = log.lines().filter_map(|l| serde_json::from_str(l).ok());
        all.filter(|v: &Value| v["argv"].to_string().contains(session))
            .count()
    }

    /// Whether Claude goes on where ChatGPT's plan is used up.
    async fn falls_back(&self, on: bool) {
        let set = json!({ "on": on, "model": "opus", "effort": "max",
            "permissionMode": "bypassPermissions" });
        let set = json!({ "fallback": set });
        let (s, v) = self.m.call("PUT", "/chatgpt", Some(set)).await;
        assert_eq!(
            (s, &v["fallback"]["on"]),
            (StatusCode::OK, &json!(on)),
            "{v}"
        );
    }

    /// The writer, whoever has it, calls one of its team tools.
    async fn writer_calls(&self, tool: &str, args: Value) -> Value {
        let out = self.m.tool(&self.session(), tool, args).await;
        out.unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    /// What Claude Code's stand-in was started with as `session`.
    async fn started_with(&self, session: &str) -> Vec<String> {
        for _ in 0..400 {
            let log = std::fs::read_to_string(self.project.join("fake-claude.log"));
            let lines = log.unwrap_or_default();
            let all = lines.lines().filter_map(|l| serde_json::from_str(l).ok());
            let argv = |v: Value| serde_json::from_value::<Vec<String>>(v["argv"].clone()).ok();
            let its = |a: &Vec<String>| a.iter().any(|x| x == session);
            if let Some(argv) = all.filter_map(argv).rfind(its) {
                return argv;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("no Claude started as {session}");
    }

    /// One turn of it runs.
    async fn in_a_turn(&self, id: &str) {
        for _ in 0..1000 {
            if self.there().st.chatgpt.threads.is_working(id) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no turn began");
    }
}

/// A role that prefers ChatGPT is ChatGPT's where a computer has it as its
/// team starts, and Claude's, as the template sets it, where none has or its
/// starter says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_that_prefers_chatgpt_gets_it_where_there_is_one() {
    sessions_run();
    let m = machine(&MemoryLookup::new()).await;
    let template = json!({
        "id": "posts", "name": "Posts",
        "roles": [
            { "id": "lead", "title": "Lead", "lead": true },
            { "id": "writer", "title": "Writer", "prefers": "chatgpt", "model": "sonnet",
              "paths": ["copy/**"] },
        ],
    });
    let body = json!({ "template": template });
    let (s, v) = m.call("POST", "/team-templates", Some(body)).await;
    assert!(s.is_success(), "{v}");
    assert_eq!(v["roles"][1]["prefers"], "chatgpt", "{v}");
    let start = |folder: &'static str, overrides: Value| {
        let m = &m;
        async move {
            let project = m.folder(folder);
            m.trusts(&project);
            let body = json!({ "project": project, "template": "posts", "overrides": overrides });
            let (s, v) = m.call("POST", "/teams", Some(body)).await;
            assert_eq!(s, StatusCode::CREATED, "{v}");
            m.st.teams.get(v["id"].as_str().unwrap()).unwrap()
        }
    };
    let writer = |t: &mother_claude_lib::orchestration::teams::Team| {
        let r = t.role("writer").unwrap();
        assert!(r.prefers.is_none(), "a team's role says who runs it");
        (r.is_chatgpt(), r.model.clone())
    };
    let claudes = (false, Some("sonnet".to_string()));

    // No computer has it.
    assert_eq!(writer(&start("one", json!({})).await), claudes);

    // This one has it now.
    let _codex = chatgpt_on(&m, json!({})).await;
    // Unsaid, nobody's words go to OpenAI: whoever starts it is asked.
    let project = m.folder("two");
    m.trusts(&project);
    let unsaid = json!({ "project": project, "template": "posts" });
    let (s, v) = m.call("POST", "/teams", Some(unsaid.clone())).await;
    let error = &v["error"];
    assert_eq!(
        (s, &error["code"]),
        (StatusCode::CONFLICT, &json!("confirm_assistants")),
        "{v}"
    );
    assert_eq!(error["roles"], json!(["writer"]));
    assert!(
        error["message"].as_str().unwrap().contains("run Writer"),
        "{v}"
    );
    let (s, v) = m.call("POST", "/teams/assistants", Some(unsaid)).await;
    assert_eq!(
        (s, &v["assistants"]["writer"]),
        (StatusCode::OK, &json!("chatgpt")),
        "{v}"
    );
    let said = json!({ "writer": { "assistant": "chatgpt" } });
    let team = start("two", said).await;
    assert_eq!(writer(&team), (true, None));
    let said = json!({ "writer": { "assistant": "claude" } });
    assert_eq!(writer(&start("three", said).await), claudes);

    // One that joins a running team is settled as it does.
    let role = json!({ "id": "designer", "title": "Designer", "prefers": "chatgpt" });
    let path = format!("/teams/{}/roles", team.id);
    let (s, v) = m.call("POST", &path, Some(json!({ "role": role }))).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let team = m.st.teams.get(&team.id).unwrap();
    let designer = team.role("designer").unwrap();
    assert!(designer.is_chatgpt() && designer.prefers.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chatgpt_runs_a_role_from_its_start_to_its_stop() {
    let t = team(json!({})).await;
    let first = t.task("A post", "Write it. [say On it.]").await;
    t.until(first, "claimed", |t| t["claimedBy"].is_string())
        .await;
    let id = t.session();
    assert!(t.m.st.chatgpt.threads.has(&id), "a ChatGPT conversation");
    assert_eq!(t.board(first).await["claimedBy"], json!(id));
    // Told who it is as it began, its task as its first message.
    let start = t
        .codex
        .log("in")
        .into_iter()
        .find(|m| m["method"] == "thread/start")
        .unwrap();
    let told = start["params"]["developerInstructions"].as_str().unwrap();
    assert!(told.contains("You write the posts."), "{told}");
    assert_eq!(start["params"]["sandbox"], "read-only");
    assert!(t.told()[0].contains("A post"), "{:?}", t.told());
    let named = t
        .codex
        .log("in")
        .into_iter()
        .find(|m| m["method"] == "thread/name/set")
        .unwrap();
    assert_eq!(named["params"]["name"], "campaign/writer");

    // Between turns it is up and quiet; its team shows who runs it.
    for _ in 0..400 {
        if runner::quiet(&t.m.st, &id).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(runner::quiet(&t.m.st, &id).await);
    let role = t.role().await;
    assert_eq!(
        (&role["assistant"], &role["state"]),
        (&json!("chatgpt"), &json!("idle"))
    );
    assert_eq!(role["model"], "gpt-6.3-astra");
    // Nobody lets go of it while its team runs.
    chatgpt::threads::sweep(&t.m.st, Duration::ZERO).await;
    assert_eq!(t.calls("thread/unsubscribe"), 0);

    // Stopped by hand: closed, and its next start goes on in it.
    let path = format!("/teams/{}/roles/writer/stop", t.id);
    let (s, v) = t.m.call("POST", &path, None).await;
    assert!(s.is_success(), "{v}");
    assert!(!runner::quiet(&t.m.st, &id).await);
    assert_eq!(t.role().await["state"], "stopped");
    let path = format!("/teams/{}/roles/writer/start", t.id);
    let (s, v) = t.m.call("POST", &path, None).await;
    assert!(s.is_success(), "{v}");
    assert_eq!(t.session(), id, "the same conversation");
    assert_eq!(t.calls("thread/start"), 1);
    assert_eq!(t.calls("thread/resume"), 1);
    // Its task went back to the board with the stop, and comes again.
    t.until(first, "handed out again", |t| t["claimedBy"].is_string())
        .await;
    assert!(t.last_told().contains("A post"), "{}", t.last_told());
}

/// Another model or effort for a role of ChatGPT's goes in with the next turn
/// of the conversation that runs, here and on the computer that has ChatGPT.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_of_chatgpts_takes_another_model_with_its_next_turn() {
    for t in [team(json!({})).await, team_apart().await] {
        let id = t.works().await;
        let path = format!("/teams/{}/roles/writer", t.id);
        let chosen = json!({ "role": { "model": "gpt-6-luna", "effort": "low" } });
        let (s, v) = t.m.call("PATCH", &path, Some(chosen)).await;
        assert!(s.is_success(), "{v}");
        let runs = || t.slot().model.map(|m| (m.model, m.effort));
        let luna = Some(("gpt-6-luna".to_string(), Some("low".to_string())));
        for _ in 0..400 {
            if runs() == luna {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(runs(), luna);
        let why = t.slot().model_reason;
        assert_eq!(why.as_deref(), Some("chosen by you for this role"));
        t.say(&id, "Go on. [say Fine.]").await;
        t.quiet(&id).await;
        let turns = t.codex.log("in");
        let last = turns.iter().rfind(|m| m["method"] == "turn/start").unwrap();
        assert_eq!(last["params"]["model"], "gpt-6-luna", "{last}");
        assert_eq!(last["params"]["effort"], "low", "{last}");
        assert_eq!(t.session(), id, "the same conversation");
    }
}

/// What is chosen for a role while it starts finds no session to change yet,
/// and while a task's code is on its way there the loop holds the team as it
/// was: its session runs with it all the same, and so says the board.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_choice_made_while_a_role_starts_is_its_sessions_too() {
    let team = team_apart().await;
    let t = &team;
    let path = &format!("/teams/{}/roles/writer", t.id);
    let under_way = &|| t.m.st.teams.runtime(&t.id, "writer").starting;
    // A pass of the loop, and an edit while it has the writer under way.
    let meanwhile = |model: &'static str| async move {
        let st = t.m.st.clone();
        let pass = tokio::spawn(async move { launcher::tick(&st).await });
        for _ in 0..5000 {
            if under_way() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        assert!(under_way(), "it starts, or is handed something");
        let chosen = json!({ "role": { "model": model } });
        let (s, v) = t.m.call("PATCH", path, Some(chosen)).await;
        assert!(s.is_success(), "{v}");
        assert!(under_way(), "the edit came in time");
        pass.await.unwrap();
    };
    let runs_with = |model: &'static str, task: u64| async move {
        let of = |v: &Value| (v["model"]["model"].clone(), v["modelReason"].clone());
        let mine = (json!(model), json!("chosen by you for this role"));
        t.until(task, "it runs with what was chosen meanwhile", |v| {
            v["claimedBy"].is_string() && of(v) == mine
        })
        .await;
        assert_eq!(t.slot().model.unwrap().model, model);
    };
    let first = t.task("A post", "Write it. [say On it.]").await;
    meanwhile("gpt-6-luna").await;
    runs_with("gpt-6-luna", first).await;
    let id = t.session();
    t.quiet(&id).await;

    // Its next task, for whose code its copy there is set anew.
    let done = r#"[mc task_done {"id": 1, "summary": "Nothing to do.", "outcome": "done"}]"#;
    t.unasked(&id, done).await;
    let ends = json!({ "status": "done" });
    let task = format!("/teams/{}/tasks/{first}", t.id);
    let (s, v) = t.m.call("PATCH", &task, Some(ends)).await;
    assert!(s.is_success(), "{v}");
    std::fs::write(t.project.join("brief.md"), "Shorter.\n").unwrap();
    git(&t.project, &["add", "-A"]);
    git(&t.project, &["commit", "-q", "-m", "a shorter brief"]);
    let second = t.task("Another post", "Then this. [say Fine.]").await;
    meanwhile("gpt-6.3-astra").await;
    runs_with("gpt-6.3-astra", second).await;
    assert_eq!(t.session(), id, "the same conversation");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_of_chatgpts_waits_for_chatgpt_and_never_becomes_claudes() {
    let t = team(json!({})).await;
    chatgpt::set_enabled(&t.m.st, false).await.unwrap();
    let task = t.task("A post", "Write it.").await;
    for _ in 0..3 {
        launcher::tick(&t.m.st).await;
    }
    let role = t.role().await;
    assert!(t.slot().session_id.is_none(), "{role:#}");
    let why = role["waitReasons"][0].as_str().unwrap_or_default();
    assert!(why.contains("ChatGPT is not turned on"), "{role:#}");
    assert_eq!(t.board(task).await["status"], "todo");
    // Its lead hears of it once it has waited long, and can go on without.
    let long = launcher::WAIT_PUSH_AFTER_MS + 1_000;
    let mut told = t.lead_told("cannot start").await;
    assert_eq!(told, Vec::<String>::new());
    t.m.st.teams.with_runtime(&t.id, "writer", |r| {
        r.waiting.as_mut().unwrap().since -= long;
    });
    for _ in 0..200 {
        launcher::tick(&t.m.st).await;
        told = t.lead_told("cannot start").await;
        if !told.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let one = &told[0];
    assert!(
        one.contains("The Writer role cannot start: ChatGPT is not turned on"),
        "{one}"
    );
    assert!(one.contains("Task 1 «A post» waits for it"), "{one}");
    assert_eq!(told.len(), 1, "once: {told:#?}");
    chatgpt::set_enabled(&t.m.st, true).await.unwrap();
    t.until(task, "started", |t| t["claimedBy"].is_string())
        .await;

    // Codex ends in the middle: its team starts it again where it was.
    let id = t.session();
    let crash = t.task("Another", "Then this. [crash]").await;
    let _ = crash;
    for _ in 0..200 {
        launcher::tick(&t.m.st).await;
        if t.codex.starts() > 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(t.session(), id);

    // A session cannot take it, nor one of ChatGPT's another role.
    let path = format!("/teams/{}/roles/writer/take", t.id);
    let claude = t.m.session(&t.project).await;
    let body = json!({ "sessionId": claude });
    let (s, v) = t.m.call("POST", &path, Some(body)).await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("role_chatgpts"))
    );
    let path = format!("/teams/{}/roles/lead/take", t.id);
    let (s, v) =
        t.m.call("POST", &path, Some(json!({ "sessionId": id })))
            .await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("not_supported"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_it_changes_passes_its_teams_guard() {
    let t = team(json!({})).await;
    let id = t.works().await;
    let at = |file: &str| t.project.join(file).to_string_lossy().into_owned();

    // Its own files: written, and nobody is asked.
    t.unasked(&id, &format!("[askpatch {}]", at("copy/post.md")))
        .await;
    assert!(t.project.join("copy/post.md").is_file());
    assert!(t.m.audited("team.guard.deny").is_empty());

    // Another's: refused, with the reason, which it hears with the refusal.
    let refused = |n: usize| {
        let lines = t.m.audited("team.guard.deny");
        assert_eq!(lines.len(), n, "{lines:?}");
        lines[n - 1]["detail"].clone()
    };
    t.unasked(&id, &format!("[askpatch {}]", at("notes.md")))
        .await;
    assert!(!t.project.join("notes.md").exists());
    let why = t.last_told();
    assert!(
        why.contains("the Writer role may change only copy/**") && why.contains("notes.md"),
        "{why}"
    );
    let line = refused(1);
    assert_eq!(line["target"], json!(at("notes.md")));
    assert_eq!(
        (&line["role"], &line["tool"]),
        (&json!("writer"), &json!("change"))
    );
    let answers = |last: &str| {
        let out = t.codex.log("in");
        let said = out.iter().rfind(|m| m["result"]["decision"].is_string());
        assert_eq!(said.unwrap()["result"]["decision"], last);
        let at = out
            .iter()
            .rposition(|m| m["result"]["decision"].is_string());
        let told = out.iter().rposition(|m| m["method"] == "turn/steer");
        assert!(told < at, "why comes before the no");
    };
    answers("decline");

    // One of several, or one end of a move, refuses the whole change.
    let both = format!("[askpatch {},{}]", at("copy/b.md"), at("notes.md"));
    t.unasked(&id, &both).await;
    assert!(!t.project.join("copy/b.md").exists());
    let why = t.last_told();
    assert!(why.contains("None of the files was changed"), "{why}");
    let moved = format!("[askmove {},{}]", at("copy/post.md"), at("notes.md"));
    t.unasked(&id, &moved).await;
    refused(3);

    // Nor a place it could change what it likes in, nor a command that
    // writes there.
    t.unasked(&id, &format!("[access {}]", at("copy"))).await;
    let why = t.last_told();
    assert!(why.contains("checked file by file"), "{why}");
    assert_eq!(refused(4)["tool"], "access");
    t.unasked(&id, "[run touch notes.md]").await;
    let line = refused(5);
    assert_eq!(
        (&line["tool"], &line["target"]),
        (&json!("command"), &json!(at("notes.md")))
    );
    assert_eq!(t.role().await["guardDenials"], 5);

    // What goes further than its work is the user's: a command, a file that
    // is dangerous to change.
    for (does, dangerous) in [
        ("[run ls -la]".to_string(), false),
        (
            format!("[askpatch {}]", at("copy/.git/hooks/pre-commit")),
            true,
        ),
    ] {
        t.say(&id, &does).await;
        let card = t.m.card().await;
        assert_eq!(card["sessionId"], json!(id), "{card}");
        assert_eq!(card["dangerous"] == true, dangerous, "{card}");
        t.m.answer(&card, json!({ "decision": "deny" })).await;
        t.quiet(&id).await;
    }
    // … and so is everything while they paused what is allowed unasked.
    t.m.st.rules.set_paused(true);
    t.say(&id, &format!("[askpatch {}]", at("copy/c.md"))).await;
    let card = t.m.card().await;
    assert_eq!(card["toolName"], "Edit");
    t.m.answer(&card, json!({ "decision": "allow" })).await;
    t.quiet(&id).await;
    assert!(t.project.join("copy/c.md").is_file());
    t.m.st.rules.set_paused(false);
    refused(5);

    // It keeps asking: its access is not anybody's to widen while it is a
    // role. Once its team is stopped it is a conversation like any other.
    let path = format!("/sessions/{id}/access");
    let body = json!({ "access": "folder" });
    let (s, v) = t.m.call("POST", &path, Some(body.clone())).await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("role_session")),
        "{v}"
    );
    let (s, v) =
        t.m.call("POST", &format!("/teams/{}/stop", t.id), None)
            .await;
    assert!(s.is_success(), "{v}");
    let (s, v) = t.m.call("POST", &path, Some(body)).await;
    assert!(s.is_success(), "{v}");

    // The team runs again while it is still open: a role's from then on,
    // whatever it was let do meanwhile, also in the turn that runs.
    t.say(&id, "[wait]").await;
    t.in_a_turn(&id).await;
    let cut = t.calls("turn/interrupt");
    let (s, v) =
        t.m.call("POST", &format!("/teams/{}/resume", t.id), None)
            .await;
    assert!(s.is_success(), "{v}");
    assert!(t.calls("turn/interrupt") > cut);
    let kept = t.m.get(&format!("/sessions/{id}")).await;
    assert_eq!(kept["access"], "read", "{kept:#}");
    // The user had opened it, without a role's tools: it starts again as the
    // role, in the same conversation, and goes on with its task.
    t.until(1, "at work again", |_| {
        t.m.st.chatgpt.threads.busy(&id).is_some()
    })
    .await;
    t.quiet(&id).await;
    assert_eq!(t.session(), id);
    t.unasked(&id, "[mc list]").await;
    let tools = t.answered().to_string();
    assert!(tools.contains("task_done"), "{tools}");
    t.unasked(&id, &format!("[askpatch {}]", at("notes.md")))
        .await;
    refused(6);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_without_paths_of_its_own_works_in_its_folder() {
    let t = team(json!({ "paths": [] })).await;
    let id = t.works().await;
    let at = |file: &str| t.project.join(file).to_string_lossy().into_owned();
    t.unasked(&id, &format!("[askpatch {}]", at("anywhere/post.md")))
        .await;
    assert!(t.project.join("anywhere/post.md").is_file());
    // Outside it, and through a link that leads there, the user decides.
    let out = t.m.folder("elsewhere");
    std::os::unix::fs::symlink(&out, t.project.join("link")).unwrap();
    for file in [
        out.join("a.md").to_string_lossy().into_owned(),
        at("link/a.md"),
    ] {
        t.say(&id, &format!("[askpatch {file}]")).await;
        let card = t.m.card().await;
        assert_eq!(card["input"]["file_path"], json!(file), "{card}");
        t.m.answer(&card, json!({ "decision": "deny" })).await;
        t.quiet(&id).await;
    }
    assert!(!out.join("a.md").exists());
}

/// OpenAI refuses a turn in the middle of a task, its window at 99 %: Claude has
/// the role from then on, goes on with the task, and gives the role back between
/// two tasks once there is room.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_has_the_role_while_the_plan_is_used_up() {
    let t = team(json!({ "model": "gpt-6.3-astra", "effort": "high" })).await;
    let theirs = t.works().await;
    t.say(&theirs, "[limit]").await;
    let claudes = t.claude_has(1, &theirs).await;
    let task = t.board(1).await;
    assert_eq!(task["claimedBy"], json!(claudes));
    assert!(task.get("resultAskedAt").is_none() && task.get("blocked").is_none());
    let role = t.role().await;
    assert!(role.get("assistant").is_none(), "{role:#}");
    assert!(role["standIn"]["until"].is_i64(), "{role:#}");
    let argv = t.started_with(&claudes).await;
    let flag = |name: &str| {
        let at = argv.iter().position(|a| a == name);
        at.and_then(|i| argv.get(i + 1)).map(String::as_str)
    };
    assert_eq!(flag("--model"), Some("opus"), "{argv:?}");
    assert_eq!(flag("--effort"), Some("max"));
    assert_eq!(flag("--permission-mode"), Some("bypassPermissions"));

    // Whose role it has, what is to do, and what ChatGPT said of it last.
    let first = t.heard("You have the Writer role for now").await;
    assert_eq!(first.len(), 1, "{first:#?}");
    for part in [
        "Task 1: A post",
        "Of task 1 it said last: «On it.»",
        "used up until ",
        // (The user's word it never answered.)
        "not answered yet:\n\n[limit]",
    ] {
        assert!(first[0].contains(part), "{part}: {}", first[0]);
    }
    // The lead hears of it once, and what it means for a task it writes now.
    let heard = t.lead_told("Claude has the Writer role until then").await;
    assert_eq!(heard.len(), 1, "{heard:#?}");
    assert!(t.lead_told("stands still").await.is_empty());
    let next =
        json!({ "title": "Another post", "goal": "Write it. [say Fine.]", "role": "writer" });
    let v = t.lead_calls("task_create", next).await;
    assert!(v.get("roleWaits").is_none(), "Claude has it: {v:#}");

    // Its conversation says where the role is, and what the user writes in it
    // goes there.
    let there = format!("/sessions/{theirs}");
    let says = |v: &Value| v["wentOn"]["session"] == json!(claudes);
    t.m.wait(&there, "it says where the role is", says).await;
    let turns = t.calls("turn/start");
    t.say(&theirs, "Keep it to three lines.").await;
    let heard = || t.lead_told("Keep it to three lines.");
    for _ in 0..200 {
        if !heard().await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!((heard().await.len(), t.calls("turn/start")), (1, turns));

    // ── there is room again: first it finishes what it has in hand ──
    t.answers_again().await;
    t.ticks(3).await;
    assert_eq!(t.session(), claudes);
    let done = json!({ "id": 1, "summary": "The post." });
    t.writer_calls("task_done", done).await;
    let is_theirs = |b: &Value| b["claimedBy"] == json!(theirs);
    t.until(2, "the next task is ChatGPT's", is_theirs).await;
    let role = t.role().await;
    assert_eq!(role["assistant"], "chatgpt", "{role:#}");
    assert!(role.get("standIn").is_none(), "{role:#}");
    assert_eq!(role["model"], "gpt-6.3-astra");
    // (Another one is the conversation that found room again.)
    assert_eq!((t.session(), t.calls("thread/start")), (theirs.clone(), 2));
    t.quiet(&theirs).await;
    let told = t.last_told();
    for part in [
        "Another post",
        "It did task 1 «A post»: that is not yours any more",
    ] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert_eq!(t.lead_told("ChatGPT has room again").await.len(), 1);
    assert_eq!(t.m.audited("team.role.stand_in").len(), 1);

    // What Claude did is accepted only now: it is Claude's work all the same.
    let path = format!("/teams/{}/tasks/1", t.id);
    let done = json!({ "status": "done" });
    let (s, v) = t.m.call("PATCH", &path, Some(done)).await;
    assert!(s.is_success(), "{v}");
    let kept = std::fs::read_to_string(t.m.dir.join("data/outcomes.jsonl")).unwrap();
    let end: Value = serde_json::from_str(kept.lines().last().unwrap()).unwrap();
    assert_eq!(end["sessionId"], json!(claudes), "{end:#}");
    assert!(end.get("assistant").is_none(), "{end:#}");
}

/// What Claude set aside until ChatGPT is back, and what waits for an answer,
/// keeps nobody from giving the role back, and goes on with ChatGPT.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_waits_goes_back_to_chatgpt_with_the_role() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let has_another = |b: &Value| b["claimedBy"].as_str().is_some_and(|s| s != theirs);
    t.until(1, "Claude has the task", has_another).await;
    let aside = json!({ "id": 1, "later": "30m", "takeNext": true,
                        "note": "Its picture needs ChatGPT." });
    t.writer_calls("task_update", aside).await;
    t.task("A slogan", "Write one.").await;
    t.until(2, "Claude takes the next one", has_another).await;
    let asks = json!({ "id": 2, "blocked": "For which country?" });
    t.writer_calls("task_update", asks).await;
    t.plan_at(20);
    t.until(2, "nobody has it", |b| b["claimedBy"].is_null())
        .await;
    let role = t.role().await;
    assert_eq!(role["assistant"], "chatgpt", "{role:#}");
    assert_eq!(t.session(), theirs);
    let (film, slogan) = (t.board(1).await, t.board(2).await);
    assert!(film["claimedBy"].is_null() && film["wait"]["kind"] == "later");
    assert_eq!(slogan["blocked"], "For which country?");
    // What is answered, or looked at again, is ChatGPT's.
    let now = json!({ "id": 1, "later": "now" });
    t.lead_calls("task_update", now).await;
    t.until(1, "ChatGPT has it", |b| b["claimedBy"] == json!(theirs))
        .await;
    t.quiet(&theirs).await;
    let told = t.last_told();
    assert!(told.contains("Its picture needs ChatGPT."), "{told}");
}

/// Whether Claude has a role meanwhile, and whether it keeps it, is the user's
/// to say; what the team's settings keep is the team as they set it up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_user_says_whether_claude_has_the_role_and_keeps_it() {
    let t = team(json!({ "awaitsChatgpt": true })).await;
    t.plan_at(100);
    t.task("A post", "Write it.").await;
    t.ticks(4).await;
    let role = t.role().await;
    assert_eq!(role["state"], "waiting", "{role:#}");
    assert!(role.get("standIn").is_none());
    t.change(json!({ "awaitsChatgpt": false })).await;
    t.until(1, "Claude has the task", |b| b["claimedBy"].is_string())
        .await;
    assert!(t.role().await["standIn"].is_object());

    // What the user edits is the team as they set it up: ChatGPT's role.
    let now = t.m.get(&format!("/teams/{}/template", t.id)).await;
    let writer = &now["roles"][1];
    assert_eq!(writer["assistant"], "chatgpt", "{writer:#}");
    assert!(writer.get("model").is_none() && writer.get("permissionMode").is_none());

    // An edit meanwhile holds, and what it replaced is ChatGPT's role.
    t.change(json!({ "charter": "You write short posts." }))
        .await;
    let all = t.m.get(&format!("/teams/{}/revisions", t.id)).await;
    let n = &all["revisions"][0]["n"];
    let before = t.m.get(&format!("/teams/{}/revisions/{n}", t.id)).await;
    let writer = &before["template"]["roles"][1];
    assert_eq!(writer["assistant"], "chatgpt", "{writer:#}");
    assert!(writer.get("model").is_none() && writer.get("permissionMode").is_none());
    assert!(t.role().await["standIn"].is_object());

    // Claude keeps it: room for ChatGPT changes nothing any more.
    let keep = format!("/teams/{}/roles/writer/keep", t.id);
    let (s, v) = t.m.call("POST", &keep, None).await;
    assert!(s.is_success(), "{v}");
    let claudes = t.session();
    t.plan_at(20);
    let done = json!({ "id": 1, "summary": "The post." });
    t.writer_calls("task_done", done).await;
    t.ticks(4).await;
    let role = t.role().await;
    assert!(role.get("standIn").is_none() && role.get("assistant").is_none());
    assert_eq!(t.session(), claudes);
    let (s, v) = t.m.call("POST", &keep, None).await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("not_for_now"))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn its_pictures_become_files_of_its_own() {
    let t = team(json!({})).await;
    let id = t.works().await;
    let answered = || t.answered().to_string();
    // Its own folder, though the usual one is not its to write in.
    t.unasked(&id, "[picture A red kite][mc image_save {}]")
        .await;
    assert!(answered().contains("copy/a-red-kite.png"), "{}", answered());
    assert!(t.project.join("copy/a-red-kite.png").is_file());
    let to = r#"[mc image_save {"folder": "copy/pictures", "name": "launch.png"}]"#;
    t.unasked(&id, to).await;
    assert!(t.project.join("copy/pictures/launch.png").is_file());
    // Elsewhere: refused, as its other changes are.
    t.unasked(&id, r#"[mc image_save {"folder": "art"}]"#).await;
    let why = answered();
    assert!(
        why.contains("the Writer role may change only copy/**"),
        "{why}"
    );
    assert!(why.contains("(not_yours)"), "{why}");
    assert!(!t.project.join("art").exists());
    assert_eq!(t.m.audited("team.guard.deny").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_waits_for_its_plan_and_goes_on_when_there_is_room() {
    let t = team(json!({})).await;
    t.falls_back(false).await;
    let id = t.works().await;
    let told = t.told().len();
    // Used up while it holds a task: its team says what it waits for, and it
    // keeps no place that another role could have.
    let runs = || async { launcher::running_workers(&t.m.st).await.len() };
    let before = runs().await;
    t.plan_at(100);
    for _ in 0..3 {
        launcher::tick(&t.m.st).await;
    }
    let role = t.role().await;
    let why = role["waitReasons"][0].as_str().unwrap_or_default();
    // (`plan_at`: the window opens again in an hour.)
    let hour = |text: &str| {
        text.contains("has used up its plan until ")
            && (text.contains("(in 1 h)") || text.contains("(in 59 min)"))
    };
    assert!(hour(why), "{role:#}");
    assert_eq!(role["state"], "waiting");
    assert!(role.get("quietSince").is_none(), "{role:#}");
    assert_eq!(runs().await, before - 1);
    assert_eq!(
        t.board(1).await["claimedBy"],
        json!(id),
        "its task stays its own"
    );
    assert_eq!(t.told().len(), told);
    // Its lead heard of it at once, a single time: what waits, and until when.
    let heard = t.lead_told("The Writer role stands still").await;
    assert_eq!(heard.len(), 1, "{heard:#?}");
    assert!(hour(&heard[0]), "{heard:#?}");
    assert!(heard[0].contains("Task 1 «A post» waits"), "{heard:#?}");
    // So does whoever writes to it meanwhile, or gives it more to do.
    let path = format!("/teams/{}/messages", t.id);
    let body = json!({ "to": "writer", "text": "The product is called Kite." });
    let (s, v) = t.m.call("POST", &path, Some(body)).await;
    assert!(s.is_success(), "{v}");
    assert!(hour(&v["waiting"][0]["why"].to_string()), "{v:#}");
    let next = json!({ "title": "A film", "goal": "Then this.", "role": "writer" });
    let v = t.lead_calls("task_create", next).await;
    let note = v["roleWaits"].as_str().unwrap_or_default();
    assert!(note.starts_with("The Writer role stands still: "), "{v:#}");
    assert!(hour(note), "{v:#}");
    // (Given to nobody again, there is nothing to say.)
    let task = v["task"]["id"].clone();
    let v = t
        .lead_calls("task_update", json!({ "id": task, "role": "lead" }))
        .await;
    assert!(v.get("roleWaits").is_none(), "{v:#}");
    let gone = json!({ "id": task, "status": "cancelled", "note": "Not now." });
    t.lead_calls("task_update", gone).await;
    // Long after, only the user hears of the wait again.
    t.m.st.teams.with_runtime(&t.id, "writer", |r| {
        let wait = r.waiting.as_mut().expect("it waits");
        assert!(!wait.pushed);
        wait.since -= 11 * 60_000;
    });
    for _ in 0..2 {
        launcher::tick(&t.m.st).await;
    }
    let rt = t.m.st.teams.runtime(&t.id, "writer");
    assert!(rt.told_lead && rt.waiting.is_some_and(|w| w.pushed));
    // (What it hears waits for its session to be between turns.)
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(t.lead_told("cannot start").await.is_empty());
    // Room again: it goes on with its task, in the same conversation.
    t.plan_at(20);
    for _ in 0..200 {
        launcher::tick(&t.m.st).await;
        if runs().await == before && t.told().len() > told {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(t.session(), id);
    assert_eq!(t.calls("thread/start"), 1);
    t.quiet(&id).await;
    assert!(
        t.last_told().contains("You were working on this"),
        "{}",
        t.last_told()
    );
    assert_eq!(t.told().len(), told + 1, "{:#?}", t.told());
    assert!(t.last_told().contains("A post"), "{}", t.last_told());
    let role = t.role().await;
    let waits = role.get("waitReasons");
    assert!(waits.is_none_or(|w| w == &json!([])), "{role:#}");

    // Nor does one start meanwhile, though Claude's limits say nothing.
    let stop = format!("/teams/{}/roles/writer/stop", t.id);
    assert!(t.m.call("POST", &stop, None).await.0.is_success());
    t.plan_at(100);
    let start = format!("/teams/{}/roles/writer/start", t.id);
    let (_, v) = t.m.call("POST", &start, None).await;
    assert_eq!(v["state"], "waiting", "{v}");
    let why = v["reasons"][0].as_str().unwrap();
    assert!(why.contains("has used up its plan"), "{v}");
    t.plan_at(20);
    // What Claude's plan and the memory left would hold back does not.
    scheduler::note_rate_limited(&t.m.st, "default");
    let (_, v) = t.m.call("POST", &start, None).await;
    assert_eq!(v["state"], "started", "{v}");
    let queue = t.m.get("/capacity").await;
    let writer = |q: &Value| {
        let all = q["queue"].as_array().unwrap().clone();
        all.into_iter().find(|e| e["role"] == "writer").unwrap()
    };
    assert_eq!(writer(&queue)["assistant"], "chatgpt", "{queue:#}");
    assert!(writer(&queue).get("account").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_team_lets_it_finish_its_step_or_cuts_it_off() {
    let t = team(json!({})).await;
    let id = t.works().await;
    let team = |does: &str, body: Value| {
        let path = format!("/teams/{}/{does}", t.id);
        let m = &t.m;
        async move {
            let (s, v) = m.call("POST", &path, Some(body)).await;
            assert!(s.is_success(), "{v}");
        }
    };
    t.say(&id, "[wait]").await;
    t.in_a_turn(&id).await;
    team("pause", json!({ "confirmed": true })).await;
    t.quiet(&id).await;
    let told = t.last_told();
    assert!(told.contains("The user paused the team"), "{told}");
    assert_eq!(t.role().await["paused"], "told");
    assert_eq!(t.calls("turn/interrupt"), 0);
    // Handed nothing meanwhile.
    let before = t.told().len();
    launcher::tick(&t.m.st).await;
    assert_eq!(t.told().len(), before);
    team("unpause", json!({})).await;
    t.quiet(&id).await;
    assert!(t.last_told().contains("The team goes on"));

    // At once: its turn is cut off, and it hears of it when the team goes on.
    // What it had not read by then starts no turn of its own meanwhile.
    t.say(&id, "[busy]").await;
    t.in_a_turn(&id).await;
    t.say(&id, "[say Read.]").await;
    let turns = t.calls("turn/start");
    team("pause", json!({ "now": true, "confirmed": true })).await;
    let still = || t.there().st.chatgpt.threads.is_working(&id);
    for _ in 0..1000 {
        if !still() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!still());
    assert_eq!(t.calls("turn/interrupt"), 1);
    assert_eq!(t.calls("turn/start"), turns, "{:#?}", t.told());
    team("unpause", json!({})).await;
    t.quiet(&id).await;
    let last = t.told().split_off(t.told().len() - 2);
    assert_eq!(last[0], "[say Read.]", "{last:#?}");
    assert!(last[1].contains("The team goes on"), "{last:#?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn its_work_is_on_the_chatgpt_plan() {
    let t = team(json!({})).await;
    let id = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "Wrote it.", "outcome": "done"}]"#;
    t.unasked(&id, done).await;
    let task = t.board(1).await;
    assert_eq!(task["status"], "review", "{task:#}");
    let path = format!("/teams/{}/tasks/1", t.id);
    let (s, v) =
        t.m.call("PATCH", &path, Some(json!({ "status": "done" })))
            .await;
    assert!(s.is_success(), "{v}");
    let kept = std::fs::read_to_string(t.m.dir.join("data/outcomes.jsonl")).unwrap();
    let end: Value = serde_json::from_str(kept.lines().last().unwrap()).unwrap();
    assert_eq!(end["assistant"], "chatgpt", "{end:#}");
    assert_eq!(end["note"], "on the ChatGPT plan");
    assert!(end.get("costUsd").is_none() && end["joined"] == true);
    let costs = t.m.get(&format!("/teams/{}/costs", t.id)).await;
    assert_eq!(costs["total"]["chatgpt"], 1, "{costs:#}");
    assert_eq!(costs["total"]["costUsd"], 0.0);
}

/// It commits nothing, and its review sees what each of its tasks changed
/// all the same: in the user's repository nothing moved.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn its_change_is_read_though_it_commits_nothing() {
    let t = team(json!({})).await;
    git(&t.project, &["init", "-q", "."]);
    std::fs::write(t.project.join("brief.md"), "Short.\n").unwrap();
    git(&t.project, &["add", "-A"]);
    git(&t.project, &["commit", "-q", "-m", "seed"]);
    let id = t.works().await;
    let finishes = |task: u64, file: &str| {
        let done = json!({ "id": task, "summary": "Wrote it.", "outcome": "done" });
        format!("[askpatch {file}][mc task_done {done}]")
    };
    let post = t.project.join("copy/post.md");
    t.unasked(&id, &finishes(1, &post.to_string_lossy())).await;
    // Somebody else's, in the same folder.
    std::fs::write(t.project.join("notes.md"), "Mine.\n").unwrap();
    let task = t.board(1).await;
    assert_eq!(task["status"], "review", "{task:#}");
    let changed = |task: &Value| task["result"]["changed"].clone();
    assert_eq!(changed(&task)["files"], 1, "{task:#}");
    assert_eq!(changed(&task)["names"], json!(["copy/post.md"]));
    // (The lead's stand-in writes a log there.)
    let status = git(&t.project, &["status", "--porcelain=v1", "-uall"]);
    let mine = |l: &&str| !l.contains("fake-claude.log");
    let left: Vec<&str> = status.lines().filter(mine).collect();
    assert_eq!(left, ["?? copy/post.md", "?? notes.md"]);
    let diff = t.m.get(&format!("/teams/{}/tasks/1/diff", t.id)).await;
    assert!(diff.to_string().contains("+hello"), "{diff:#}");

    // Its next task is told apart from the first, which nobody committed.
    let second = t.task("Another", "Then this. [say Fine.]").await;
    t.until(second, "claimed", |t| t["claimedBy"].is_string())
        .await;
    t.quiet(&id).await;
    let other = t.project.join("copy/other.md");
    t.unasked(&id, &finishes(second, &other.to_string_lossy()))
        .await;
    let task = t.board(second).await;
    assert_eq!(
        changed(&task)["names"],
        json!(["copy/other.md"]),
        "{task:#}"
    );

    // What was kept goes with the team.
    let ours = || git(&t.project, &["for-each-ref", "refs/mother-claude/work"]);
    assert!(ours().contains("/writer"), "{}", ours());
    for (does, path) in [("POST", "/stop"), ("DELETE", "")] {
        let path = format!("/teams/{}{path}", t.id);
        let (s, v) = t.m.call(does, &path, None).await;
        assert!(s.is_success(), "{v}");
    }
    assert_eq!(ours(), "");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_of_chatgpts_runs_on_the_computer_that_has_it() {
    let t = team_apart().await;
    let there = t.there();
    let id = t.works().await;
    // Nobody named a computer: it was given the one that has ChatGPT, and
    // its conversation is that one's.
    assert!(there.st.chatgpt.threads.has(&id), "a conversation there");
    assert!(!t.m.st.chatgpt.threads.has(&id), "none here");
    let kept = t.slot().remote.expect("where it runs");
    assert_eq!(kept.machine, there.id());
    assert_eq!(t.board(1).await["claimedBy"], json!(id));
    let start = t
        .codex
        .log("in")
        .into_iter()
        .find(|m| m["method"] == "thread/start");
    let start = start.unwrap()["params"].clone();
    assert_eq!(start["sandbox"], "read-only");
    assert_eq!(
        start["cwd"],
        json!(kept.folder),
        "a copy of the project there"
    );
    let told = start["developerInstructions"].as_str().unwrap();
    assert!(told.contains("You write the posts."), "{told}");
    assert!(told.contains("You run on"), "{told}");
    assert!(t.told()[0].contains("A post"), "{:?}", t.told());
    // Whose ChatGPT it is, is written down there.
    let line = &there.audited("machine.role.start")[0];
    assert_eq!(line["deviceId"], json!(t.m.id()), "{line}");
    assert_eq!(line["detail"]["assistant"], "chatgpt");
    let role = t.role().await;
    assert_eq!(role["machine"]["id"], json!(there.id()), "{role:#}");
    assert_eq!(role["assistant"], "chatgpt");

    // Its team's guard holds there: its own files are written, another's
    // refused with the reason.
    let copy = Path::new(&kept.folder);
    t.unasked(&id, "[askpatch copy/post.md][askpatch notes.md]")
        .await;
    assert!(copy.join("copy/post.md").is_file());
    assert!(!copy.join("notes.md").exists());
    let why = t.last_told();
    assert!(
        why.contains("the Writer role may change only copy/**"),
        "{why}"
    );
    assert_eq!(there.audited("team.guard.deny").len(), 1);
    // So is a picture it made, though its folder there is in Mother
    // Claude's own data.
    t.unasked(&id, "[picture A red kite][mc image_save {}]")
        .await;
    assert!(copy.join("copy/a-red-kite.png").is_file());

    // Its team may read a session here, named while it runs: it does from
    // there, and asks first once that one is taken out again.
    let knows = claudes(&t.m, "shop", "default").await;
    let here = t.m.name();
    let sources = format!("/teams/{}/sources", t.id);
    let named = json!({ "sources": [{ "session": knows }] });
    let (s, v) = t.m.call("PUT", &sources, Some(named)).await;
    assert!(s.is_success(), "{v}");
    t.quiet(&id).await;
    let read = json!({ "session": knows, "computer": here });
    t.unasked(&id, &format!("[mc session_read {read}]")).await;
    let said = t.answered().to_string();
    assert!(said.contains("Session “shop”"), "{said}");
    let none = json!({ "sources": [] });
    let (s, v) = t.m.call("PUT", &sources, Some(none)).await;
    assert!(s.is_success(), "{v}");
    t.quiet(&id).await;
    t.asked_first(&id, &knows, Some(&here)).await;

    // It works on its team's board from there, and what it finished comes
    // back as its task's own branch.
    let done = r#"[mc task_done {"id": 1, "summary": "Wrote it.", "outcome": "done"}]"#;
    t.unasked(&id, done).await;
    let task = t.board(1).await;
    assert_eq!(task["status"], "review", "{task:#}");
    let branch = task["remote"]["branch"]
        .as_str()
        .unwrap_or_else(|| panic!("{task:#}"));
    assert_eq!(
        git(&t.project, &["show", &format!("{branch}:copy/post.md")]),
        "hello"
    );
    assert!(
        !t.project.join("copy").exists(),
        "nothing is checked out here"
    );

    // The next task's code is set there while its conversation stays open,
    // and then the task goes to it.
    git(&t.project, &["merge", "-q", "--no-edit", branch]);
    let path = format!("/teams/{}/tasks/1", t.id);
    let body = json!({ "status": "done" });
    let (s, v) = t.m.call("PATCH", &path, Some(body)).await;
    assert!(s.is_success(), "{v}");
    std::fs::write(t.project.join("brief.md"), "Shorter.\n").unwrap();
    git(&t.project, &["add", "-A"]);
    git(&t.project, &["commit", "-q", "-m", "a shorter brief"]);
    let second = t.task("Another post", "Then this. [say Fine.]").await;
    t.until(second, "handed over", |t| t["claimedBy"].is_string())
        .await;
    for _ in 0..200 {
        if t.last_told().contains("Another post") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(t.last_told().contains("Another post"), "{}", t.last_told());
    assert_eq!(t.session(), id, "the same conversation");
    assert!(copy.join("brief.md").is_file(), "at the newest code");
    t.quiet(&id).await;

    // Its plan there is used up: its team here says so, and so does the
    // end of the wait.
    t.falls_back(false).await;
    t.plan_at(100);
    let mut role = Value::Null;
    for _ in 0..200 {
        launcher::tick(&t.m.st).await;
        role = t.role().await;
        if role["waitReasons"][0].is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let why = role["waitReasons"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{role:#}"));
    assert!(why.contains("has used up its plan until "), "{why}");
    let heard = t.lead_told("The Writer role stands still").await;
    assert_eq!(heard.len(), 1, "{heard:#?}");
    assert!(
        heard[0].contains(&there.name()) && heard[0].contains("Task 2 «Another post» waits"),
        "{heard:#?}"
    );

    // Stopped from here: closed there.
    let stop = format!("/teams/{}/roles/writer/stop", t.id);
    let (s, v) = t.m.call("POST", &stop, None).await;
    assert!(s.is_success(), "{v}");
    assert!(!runner::quiet(&there.st, &id).await);
    assert_eq!(t.role().await["state"], "stopped");
}

/// Its ChatGPT is on another computer, whose plan is used up: Claude has the
/// role on the team's own computer meanwhile, and what it had in hand.
/// Its place stays: a role ChatGPT runs on another computer is Claude's there
/// meanwhile, in the same copy of the project, with what stands in it, and
/// ChatGPT's again after that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_has_the_role_where_chatgpt_had_it() {
    let t = team_apart().await;
    let theirs = t.works().await;
    let bound = t.slot().remote.expect("it runs there");
    // What it has begun and not handed in.
    let begun = PathBuf::from(&bound.folder).join("copy/draft.md");
    std::fs::create_dir_all(begun.parent().unwrap()).unwrap();
    std::fs::write(&begun, "Half a post.").unwrap();
    // OpenAI refuses what its user writes to it, there.
    t.say(&theirs, "[limit] Which town?").await;
    let claudes = t.claude_has(1, &theirs).await;
    let role = t.role().await;
    let there = t.there();
    assert!(role["standIn"]["until"].is_i64(), "{role:#}");
    assert_eq!(role["machine"]["name"], json!(there.name()), "{role:#}");
    assert_eq!(t.slot().remote.unwrap().binding, bound.binding);
    let start = t.started_there(&claudes);
    assert_eq!(start["cwd"], json!(bound.folder), "{start:#}");
    let first = start["prompt"].as_str().unwrap();
    for part in [
        "You have the Writer role for now",
        "Task 1: A post",
        "Of task 1 it said last: «On it.»",
        "not answered yet:\n\n[limit] Which town?",
    ] {
        assert!(first.contains(part), "{part}: {first}");
    }
    assert_eq!(std::fs::read_to_string(&begun).unwrap(), "Half a post.");
    // Its conversation there says where the role is.
    let s = there.get(&format!("/sessions/{theirs}")).await;
    assert_eq!(
        (&s["wentOn"]["session"], &s["wentOn"]["now"]),
        (&json!(claudes), &json!(true)),
        "{s:#}"
    );

    // Claude does what it can, and sets it aside for the picture: with the role
    // that goes back to ChatGPT, as it stands.
    t.runs_there(&claudes).await;
    let at = mother_claude_lib::claude::registry::now_ms() + 3_600_000;
    let later = json!({ "prompt": "What is new?", "repeat": { "kind": "once", "at": at } });
    let of = |id: &str| format!("/sessions/{id}/schedules");
    let (s, v) = there.call("POST", &of(&claudes), Some(later)).await;
    assert!(s.is_success(), "{v}");
    std::fs::write(&begun, "A whole post.").unwrap();
    let aside = json!({ "id": 1, "later": "30m", "note": "Its picture needs ChatGPT." });
    there.tool(&claudes, "task_update", aside).await.unwrap();
    t.answers_again().await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
    assert_eq!(t.slot().remote.unwrap().binding, bound.binding);
    let now = json!({ "id": 1, "later": "now" });
    t.lead_calls("task_update", now).await;
    let is_theirs = |b: &Value| b["claimedBy"] == json!(theirs);
    t.until(1, "ChatGPT goes on with it", is_theirs).await;
    t.quiet(&theirs).await;
    assert_eq!(std::fs::read_to_string(&begun).unwrap(), "A whole post.");
    let told = t.last_told();
    assert!(told.contains("Its picture needs ChatGPT."), "{told}");
    assert!(told.contains("What it did stands in the folder"), "{told}");
    let role = t.role().await;
    assert_eq!(role["machine"]["name"], json!(there.name()), "{role:#}");
    // What was scheduled for the role's session is for the one it has now.
    let v = there.get(&of(&theirs)).await;
    assert_eq!(v["schedules"][0]["prompt"], "What is new?", "{v:#}");
}

/// ChatGPT is on another computer, and has never had the role: Claude is to have it
/// there. While that one takes nobody it waits, and says why; and where the project
/// cannot go there at all it is the user's to settle, as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_waits_where_chatgpt_would_have_it() {
    // (What ChatGPT was told there is kept with the role here, and told by nobody
    // there any more, also while no Claude can start.)
    let t = team_apart().await;
    let there = t.there();
    let theirs = t.works().await;
    there.st.mcp.set_enabled(false).unwrap();
    t.say(&theirs, "[limit] Which town?").await;
    t.slot_is("Claude is to have it", |s| s.stand_in.is_some())
        .await;
    let told = t.slot().stand_in.unwrap().told.written;
    assert_eq!(told[0].text, "[limit] Which town?");
    let left = chatgpt::fallback::unanswered(&there.st, &theirs);
    assert!(left.0.is_empty(), "{left:?}");

    let t = team_apart().await;
    let there = t.there();
    there.st.mcp.set_enabled(false).unwrap();
    t.plan_at(100);
    t.forgets();
    t.task("A post", "Write it.").await;
    t.slot_is("Claude is to have it", |s| s.stand_in.is_some())
        .await;
    for _ in 0..100 {
        t.ticks(1).await;
        if t.role().await["state"] == "waiting" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let role = t.role().await;
    let why = role["waitReasons"][0].as_str().unwrap_or_default();
    let no = format!("{} cannot take it: ", there.name());
    assert!(
        role["state"] == "waiting" && why.starts_with(&no),
        "{role:#}"
    );
    t.ticks(3).await;
    assert_eq!(t.role().await["state"], "waiting", "it is not asked again");

    // (In no git repository.)
    sessions_run();
    let lookup = MemoryLookup::new();
    let (m, on) = (machine(&lookup).await, machine(&lookup).await);
    let codex = chatgpt_on(&on, json!({})).await;
    pair(&m, &on, GRANTS).await;
    m.wait("/machines/resources", "its ChatGPT", |v| {
        v["machines"][0]["has"]["chatgpt"]["state"] == "ready"
    })
    .await;
    let project = m.folder("plain");
    let t = team_in(m, Some(on), codex, project, json!({})).await;
    t.plan_at(100);
    t.forgets();
    t.task("A post", "Write it.").await;
    t.ticks(4).await;
    let role = t.role().await;
    assert!(role.get("standIn").is_none(), "{role:#}");
    let why = role["waitReasons"][0].as_str().unwrap_or_default();
    assert!(why.contains("git"), "{role:#}");
}

/// A role that names the computer its ChatGPT is on: Claude has it there, as that
/// computer lets it, also when it never ran there; it goes back once that one says
/// that it has room, and what was begun by the next time goes along.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_that_names_its_computer_is_claudes_there_meanwhile() {
    let t = team_apart_with(|on| json!({ "machine": on.name() })).await;
    let there = t.there();
    // (The other computer only notes what it would start of Claude Code.)
    let started = |session: &str| {
        let last = there.st.machines.recorded_role_spawns().pop().unwrap();
        assert_eq!(last["session"], json!(session), "{last:#}");
        last
    };
    t.plan_at(100);
    t.forgets();
    let first = t.task("A post", "Write it. [say On it.]").await;
    let claudes = t.claude_has(first, "").await;
    let role = t.role().await;
    assert!(role["standIn"]["until"].is_i64(), "{role:#}");
    assert_eq!(role["machine"]["name"], json!(there.name()), "{role:#}");
    // That computer lets nobody work there without asking.
    assert_eq!(started(&claudes)["permissionMode"], "acceptEdits");
    // Between two tasks it stays so: nobody has heard of room there.
    let cwd = started(&claudes)["cwd"].as_str().unwrap().to_string();
    there.st.mark_owned(&claudes, &cwd, 1).await;
    let done = json!({ "id": first, "summary": "The post." });
    there.tool(&claudes, "task_done", done).await.unwrap();
    t.ticks(4).await;
    assert_eq!(t.session(), claudes);
    assert!(t.lead_told("ChatGPT has room again").await.is_empty());

    t.plan_at(20);
    t.forgets();
    let next = t.task("Another post", "Write it. [say On it.]").await;
    let is_there = |b: &Value| b["claimedBy"].as_str().is_some_and(|s| s != claudes);
    t.until(next, "ChatGPT has it", is_there).await;
    let theirs = t.session();
    let role = t.role().await;
    assert_eq!(role["assistant"], "chatgpt", "{role:#}");
    assert_eq!(t.lead_told("ChatGPT has room again").await.len(), 1);

    t.quiet(&theirs).await;
    let bound = t.slot().remote.expect("it runs there");
    let copy = PathBuf::from(&bound.folder).join("copy");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::write(copy.join("draft.md"), "Half a post.").unwrap();
    t.plan_at(100);
    t.forgets();
    let claudes = t.claude_has(next, &theirs).await;
    assert_eq!(started(&claudes)["cwd"], json!(bound.folder));
    let draft = std::fs::read_to_string(copy.join("draft.md"));
    assert_eq!(draft.unwrap_or_default(), "Half a post.");
}

/// What ChatGPT was told as its plan ran out, and never answered, is for Claude;
/// what it said of another task is not told of this one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_hears_what_chatgpt_was_told_and_never_answered() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "The post."}][say Task one is done.]"#;
    t.unasked(&theirs, done).await;
    // Refused at the very start of the next one.
    t.task("A slogan", "[limit] Write one.").await;
    let claudes = t.claude_has(2, &theirs).await;
    t.started_with(&claudes).await;
    let first = t.heard("You have the Writer role for now").await;
    assert!(first[0].contains("Task 2: A slogan"), "{}", first[0]);
    assert!(!first[0].contains("it said last"), "{}", first[0]);
    assert!(!first[0].contains("not answered yet"), "{}", first[0]);
    t.writer_calls("task_done", json!({ "id": 2, "summary": "Fly." }))
        .await;
    t.answers_again().await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;

    // With nothing on the board for it, somebody still has to answer.
    let turns = t.calls("turn/start");
    let asks = json!({ "to": "writer", "message": "[limit] Which tone do you take?" });
    t.lead_calls("team_send", asks).await;
    t.slot_is("Claude has it, to answer", |s| s.claudes().is_some())
        .await;
    assert_eq!(t.calls("turn/start"), turns + 1, "ChatGPT was asked once");
    t.started_with(&t.session()).await;
    let heard = t.heard("Which tone do you take?").await;
    assert_eq!(heard.len(), 1, "{heard:#?}");
    assert!(heard[0].starts_with("[Mother Claude · team] You have the Writer role for now"));
}

/// What was written to the role together with its task goes along, without the
/// words Mother Claude has for ChatGPT; what somebody wrote who may not write to
/// a session that asks nobody does not, and is ChatGPT's to hear.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_what_may_reach_claude_is_told_it() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "The post."}][say Task one is done.]"#;
    t.unasked(&theirs, done).await;
    t.stops().await;
    t.change(json!({ "charter": "You write short posts." }))
        .await;
    let path = format!("/teams/{}/messages", t.id);
    let says = json!({ "to": "writer", "text": "Name the town." });
    let (s, v) = t.m.call("POST", &path, Some(says)).await;
    assert!(s.is_success(), "{v}");
    t.task("A slogan", "Write one. [limit]").await;
    let claudes = t.claude_has(2, &theirs).await;
    let began = t.last_told();
    assert!(
        began.contains("Name the town.") && began.contains("You write short posts."),
        "{began}"
    );
    t.started_with(&claudes).await;
    let first = t.heard("You have the Writer role for now").await.remove(0);
    let (_, written) = first.split_once("not answered yet:").expect("it was told");
    assert!(written.contains("Name the town."), "{first}");
    assert_eq!(first.matches("Task 2: A slogan").count(), 1, "{first}");
    assert!(!written.contains("You write short posts."), "{first}");

    t.is_done(2).await;
    t.answers_again().await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
    // To ChatGPT, which changes nothing by itself, anybody may write.
    let path = format!("/sessions/{theirs}/message");
    let (s, v) = t
        .script(&path, json!({ "text": "[limit] Which country?" }))
        .await;
    assert!(s.is_success(), "{v}");
    t.task("A title", "Write one.").await;
    let claudes = t.claude_has(3, &theirs).await;
    t.started_with(&claudes).await;
    assert!(t.heard("Task 3: A title").await.len() == 1);
    assert!(t.lead_told("Which country?").await.is_empty());
    // Nor is it told that when the plan runs out again before ChatGPT was. (While
    // Mother Claude's tools are off no role starts.)
    t.is_done(3).await;
    t.m.st.mcp.set_enabled(false).unwrap();
    t.answers_again().await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
    t.plan_at(100);
    t.task("A second title", "Write one.").await;
    t.slot_is("Claude is to have it", |s| s.stand_in.is_some())
        .await;
    t.m.st.mcp.set_enabled(true).unwrap();
    let claudes = t.claude_has(4, &theirs).await;
    t.started_with(&claudes).await;
    assert!(t.heard("Task 4: A second title").await.len() == 1);
    for its_own in ["Which country?", "The role is yours again"] {
        assert!(t.lead_told(its_own).await.is_empty(), "{its_own}");
    }
    // ChatGPT starts for it once it can, and stays the one it was written to when it
    // is refused once more.
    t.is_done(4).await;
    let told = || {
        let its = t.told().into_iter();
        let its = its.filter(|m| m.contains("Written to you, and not answered yet:"));
        its.filter(|m| m.contains("Which country?")).count()
    };
    for times in 1..3 {
        t.answers_again().await;
        t.slot_is("ChatGPT hears it itself", |_| told() == times)
            .await;
        t.slot_is("it is kept once more", |s| {
            s.stand_in.as_ref().is_some_and(|w| !w.held.is_empty())
        })
        .await;
    }
    let first = "The role is yours again. Since ";
    let all: Vec<String> = t.told().into_iter().filter(|m| m.contains(first)).collect();
    assert!(
        all.iter().all(|m| m.matches(first).count() == 1),
        "{all:#?}"
    );
    assert!(
        all[0].contains("It did tasks 2 «A slogan», 3 «A title» and 4"),
        "{all:#?}"
    );
    // Claude keeps the role: nobody answers that, which the user hears.
    let mut bus = t.m.st.bus.subscribe();
    let keep = format!("/teams/{}/roles/writer/keep", t.id);
    let (s, v) = t.m.call("POST", &keep, None).await;
    assert!(s.is_success(), "{v}");
    let mut said = Vec::new();
    while let Ok(e) = bus.try_recv() {
        if let ServerEvent::Notice { text, .. } = &*e {
            said.push(text.clone());
        }
    }
    let unanswered = "1 message(s) to the Writer role stay unanswered";
    assert!(said.iter().any(|n| n.starts_with(unanswered)), "{said:#?}");
}

/// Claude could not start before ChatGPT had room again: the lead hears that the work
/// waits, and what was written to the role is ChatGPT's to answer, which starts for
/// that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_claude_never_got_to_hear_is_chatgpts_again() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "The post."}][say Task one is done.]"#;
    t.unasked(&theirs, done).await;
    t.m.st.mcp.set_enabled(false).unwrap();
    t.say(&theirs, "[limit] Which town?").await;
    t.slot_is("Claude is to have it", |s| s.stand_in.is_some())
        .await;
    t.task("A slogan", "Write one.").await;
    t.ticks(2).await;
    let long = launcher::WAIT_PUSH_AFTER_MS + 1_000;
    t.m.st.teams.with_runtime(&t.id, "writer", |r| {
        r.waiting.as_mut().expect("it waits").since -= long;
    });
    t.ticks(2).await;
    t.heard("The Writer role cannot start: ").await;

    t.answers_again().await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
    t.m.st.mcp.set_enabled(true).unwrap();
    let asked = "not answered yet:\n\n[limit] Which town?";
    let hears = || t.told().iter().any(|m| m.contains(asked));
    t.slot_is("it is asked again", |_| hears()).await;
    assert!(t.slot().stood_in.is_empty(), "Claude never began");
}

/// The user has Claude keep the role before that began in it: what was written to the
/// role it is told all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claude_that_keeps_the_role_hears_what_was_written_to_it() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "The post."}][say Task one is done.]"#;
    t.unasked(&theirs, done).await;
    t.m.st.mcp.set_enabled(false).unwrap();
    t.say(&theirs, "[limit] Which town?").await;
    t.slot_is("Claude is to have it", |s| s.stand_in.is_some())
        .await;
    let keep = format!("/teams/{}/roles/writer/keep", t.id);
    let (s, v) = t.m.call("POST", &keep, None).await;
    assert!(s.is_success(), "{v}");
    t.m.st.mcp.set_enabled(true).unwrap();
    t.slot_is("Claude has it", |s| {
        s.session_id.as_deref().is_some_and(|s| s != theirs)
    })
    .await;
    let heard = t.heard("Which town?").await;
    assert!(
        heard[0].contains("not answered yet:\n\n[limit] Which town?"),
        "{heard:#?}"
    );
}

/// The team goes by what it heard a moment ago: ChatGPT's conversation was told
/// something more since, and is cut off in that turn. Nothing of it is lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_that_is_cut_off_for_claude_loses_no_word() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.say(&theirs, "[limit] Which town?").await;
    for _ in 0..500 {
        if t.m.st.chatgpt.account.used_up().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    t.say(&theirs, "[wait] And the year?").await;
    t.in_a_turn(&theirs).await;
    let now = t.m.st.teams.get(&t.id).unwrap();
    let writer = now.role("writer").unwrap();
    assert!(stand_in::begin(&t.m.st, &now, writer).await);
    let told = t.slot().stand_in.unwrap().told.written;
    let texts: Vec<&str> = told.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["[limit] Which town?", "[wait] And the year?"]);
    assert!(!t.m.st.chatgpt.threads.is_working(&theirs), "it is closed");
}

/// In a stopped team the conversation is the user's: what they say in it takes nothing
/// along that Mother Claude had told the role.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_teams_conversation_leaves_the_roles_words_behind() {
    let t = team(json!({ "awaitsChatgpt": true })).await;
    let theirs = t.works().await;
    let done = r#"[mc task_done {"id": 1, "summary": "The post."}][say Task one is done.]"#;
    t.unasked(&theirs, done).await;
    let turns = t.calls("turn/start");
    t.task("A slogan", "Write one. [limit]").await;
    t.slot_is("it was refused", |_| {
        t.calls("turn/start") > turns && t.m.st.chatgpt.account.used_up().is_some()
    })
    .await;
    let stop = format!("/teams/{}/stop", t.id);
    let (s, v) = t.m.call("POST", &stop, Some(json!({}))).await;
    assert!(s.is_success(), "{v}");
    let path = format!("/sessions/{theirs}/message");
    let body = json!({ "text": "And what do you think?" });
    let (s, v) = t.m.call("POST", &path, Some(body)).await;
    assert!(s.is_success() && v["session"].is_string(), "{v}");
    let first = t.heard("goes on from ChatGPT").await.remove(0);
    let (_, asked) = first.split_once("You are asked now:").expect("it is asked");
    assert_eq!(asked.trim(), "And what do you think?", "{first}");
}

/// What waited for the end of a turn that is refused then is for Claude, too.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_waited_behind_a_refused_turn_goes_along() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.say(&theirs, "[busy] [limit] Which tone?").await;
    t.in_a_turn(&theirs).await;
    t.say(&theirs, "Name the town.").await;
    std::fs::write(t.codex.dir.join("go-on"), "").unwrap();
    let claudes = t.claude_has(1, &theirs).await;
    t.started_with(&claudes).await;
    let first = t.heard("You have the Writer role for now").await.remove(0);
    let (_, written) = first.split_once("not answered yet:").expect("it was told");
    let both = "[busy] [limit] Which tone?\n\nName the town.";
    assert!(written.contains(both), "{first}");
}

/// A limit that only the role's model has is one for the role all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limit_of_the_roles_model_alone_gives_it_to_claude() {
    let t = team(json!({ "model": "gpt-6.3-astra" })).await;
    let theirs = t.works().await;
    t.say(&theirs, "[limit gpt-6.3-astra]").await;
    let claudes = t.claude_has(1, &theirs).await;
    assert!(t.there().st.chatgpt.account.used_up().is_none());
    // It stays with Claude while that lasts, and the plan has room.
    t.is_done(1).await;
    t.ticks(4).await;
    assert_eq!(t.session(), claudes);
    assert!(t.role().await["standIn"]["until"].is_i64());
}

/// A limit of Claude's own plan holds the session that has the role: with room
/// again it is ChatGPT's, in the middle of its task.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_goes_back_when_claude_is_held_too() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let claudes = t.claude_has(1, &theirs).await;
    // (Scheduled for the role's session, it is for whoever has the role.)
    let at = mother_claude_lib::claude::registry::now_ms() + 3_600_000;
    let later = json!({ "prompt": "What is new?", "repeat": { "kind": "once", "at": at } });
    let path = |id: &str| format!("/sessions/{id}/schedules");
    let (s, v) = t.m.call("POST", &path(&claudes), Some(later)).await;
    assert!(s.is_success(), "{v}");
    t.say(&claudes, "long").await;
    for _ in 0..1000 {
        if owned::live_state(&t.m.st, &claudes).is_some_and(|l| l.turn_active) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // (What waits behind that turn the pause holds for it.)
    t.say(&claudes, "Name the town.").await;
    let full = usage::StreamUpdate {
        windows: vec![("five_hour".into(), 95.0, Some(at))],
        rejected: false,
    };
    usage::merge_stream_for(&t.m.st, "default", full);
    let held = || usage_guard::paused_summary(&t.m.st, &claudes).is_some();
    for _ in 0..1000 {
        monitor::refresh_once(&t.m.st).await;
        usage_guard::tick(&t.m.st).await;
        if held() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(held());
    t.ticks(3).await;
    assert_eq!(t.session(), claudes, "ChatGPT has no room yet");
    t.plan_at(20);
    let is_theirs = |b: &Value| b["claimedBy"] == json!(theirs);
    t.until(1, "ChatGPT goes on with it", is_theirs).await;
    assert!(!held(), "nothing goes on with that session any more");
    let hears = || t.told().iter().any(|m| m.contains("Name the town."));
    t.slot_is("what that held is ChatGPT's", |_| hears()).await;
    let v = t.m.get(&path(&theirs)).await;
    assert_eq!(v["schedules"][0]["prompt"], "What is new?", "{v:#}");
    let kept = t.m.get(&format!("/sessions/{theirs}")).await;
    assert_eq!(kept["access"], "read", "{kept:#}");
}

/// Whoever changes a role changes what Claude does in it, which may ask nobody;
/// and what Claude's session is switched to for its role holds for its next start.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_the_role_is_one_of_the_claude_that_has_it() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let claudes = t.claude_has(1, &theirs).await;
    let flags = t.started_with(&claudes).await;
    assert!(flags.contains(&"bypassPermissions".to_string()));
    let phone = || {
        let mut ctx = ClientContext::unknown();
        ctx.principal = Principal::Device {
            id: "phone".into(),
            allow_dangerous: false,
        };
        ctx
    };
    let change = |body: Value| {
        let at = At((t.id.clone(), "writer".to_string()));
        roster::change_role(ManageData(phone()), State(t.m.st.clone()), at, Body(body))
    };
    let e = change(json!({ "role": { "paths": ["**"] } })).await;
    assert_eq!(e.err().map(|e| e.code), Some("dangerous_blocked".into()));
    let mode = |mode: &'static str| {
        let (st, id) = (t.m.st.clone(), claudes.clone());
        async move { roster::keep_mode(&st, &phone(), &id, mode).await }
    };
    let e = mode("bypassPermissions").await.expect("it plays the role");
    assert_eq!(e.err().map(|e| e.code), Some("dangerous_blocked".into()));

    // One that asks they may choose, and change then.
    assert!(mode("acceptEdits")
        .await
        .expect("it plays the role")
        .is_ok());
    let made = change(json!({ "role": { "charter": "You write short posts." } })).await;
    assert!(made.is_ok(), "{:?}", made.err().map(|e| e.message));
    assert_eq!(t.role().await["permissionMode"], "acceptEdits");

    // Somebody without the right had the last word on it: once more it asks.
    t.is_done(1).await;
    t.plan_at(20);
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
    t.plan_at(100);
    let next = t.task("Another post", "Write it.").await;
    let claudes = t.claude_has(next, &theirs).await;
    let flags = t.started_with(&claudes).await;
    assert!(flags.contains(&"acceptEdits".to_string()), "{flags:?}");

    // The team's starter had no right to what asks nobody: whoever switches the
    // role to that has.
    t.m.st
        .teams
        .update(&t.id, |t| t.starter.may_dangerous = false);
    let path = format!("/sessions/{claudes}/mode");
    let body = json!({ "mode": "bypassPermissions", "forRole": true });
    let (s, v) = t.m.call("POST", &path, Some(body)).await;
    assert!(s.is_success() && v["role"]["kept"] == true, "{v}");
    leaves_words(&t, &claudes);
    t.stops().await;
    let starts = t.starts_of(&claudes);
    t.is_told_to_go_on().await;
    for _ in 0..200 {
        launcher::tick(&t.m.st).await;
        if t.starts_of(&claudes) > starts {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let flags = t.started_with(&claudes).await;
    assert!(
        t.starts_of(&claudes) > starts && flags.contains(&"bypassPermissions".to_string()),
        "{flags:?} {:#}",
        t.role().await
    );
    // As its user set it up, the role is ChatGPT's, with no mode of its own.
    let now = t.m.get(&format!("/teams/{}/template", t.id)).await;
    assert!(now["roles"][1].get("permissionMode").is_none(), "{now:#}");
}

/// Claude's session of the role has stopped: what is said to ChatGPT's
/// conversation has it go on as the role, with the team's tools and rules. In a
/// stopped team that conversation is ChatGPT's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_word_to_its_conversation_wakes_the_role_as_a_role() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let claudes = t.claude_has(1, &theirs).await;
    let flags = t.started_with(&claudes).await;
    let tools = |argv: &[String]| {
        let at = argv.iter().position(|a| a == "--allowedTools");
        at.and_then(|i| argv.get(i + 1)).cloned()
    };
    assert!(tools(&flags).is_some_and(|t| t.contains("task_done")));
    leaves_words(&t, &claudes);
    let stop = format!("/teams/{}/roles/writer/stop", t.id);
    assert!(t.m.call("POST", &stop, None).await.0.is_success());
    while t.m.st.control.controls(&claudes) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let path = format!("/sessions/{theirs}/message");
    let body = json!({ "text": "Keep it short." });
    let (s, sent) = t.m.call("POST", &path, Some(body)).await;
    assert!(s.is_success(), "{sent}");
    for _ in 0..200 {
        if t.starts_of(&claudes) == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        t.starts_of(&claudes),
        2,
        "{sent}\n{:?}\n{}\n{:?}",
        t.slot(),
        t.role().await,
        t.told()
    );
    let again = t.started_with(&claudes).await;
    assert!(again.contains(&"--resume".to_string()), "{again:?}");
    assert_eq!(tools(&again), tools(&flags), "as the role");
    assert_eq!(t.heard("Keep it short.").await.len(), 1);
    t.is_done(1).await;

    let stop = format!("/teams/{}/stop", t.id);
    let (s, v) = t.m.call("POST", &stop, Some(json!({}))).await;
    assert!(s.is_success(), "{v}");
    t.plan_at(20);
    let turns = t.calls("turn/start");
    t.unasked(&theirs, "[say Fine.] And what do you think?")
        .await;
    assert_eq!(t.calls("turn/start"), turns + 1);
    assert_eq!(t.starts_of(&claudes), 2);
    let s = t.m.get(&format!("/sessions/{theirs}")).await;
    assert_ne!(s["wentOn"]["now"], true, "{s:#}");
    let may = format!("/sessions/{theirs}/access");
    let body = json!({ "access": "folder" });
    let (s, v) = t.m.call("POST", &may, Some(body)).await;
    assert!(s.is_success(), "{v}");

    // Whoever may resume the team as it was set up may do so now, too: how Claude
    // goes on in it is the desktop's choice.
    let resumed = reqwest::Client::new()
        .post(format!("{}/api/teams/{}/resume", t.m.url, t.id))
        .bearer_auth(&t.m.st.auth.script_token)
        .json(&json!({}))
        .send();
    let resumed = resumed.await.unwrap();
    assert!(resumed.status().is_success(), "{:?}", resumed.text().await);

    // ChatGPT has room: the conversation its user went on with is the role's again,
    // with a role's tools, and changes nothing by itself.
    let next = t.task("Another post", "Write it. [say Fine.]").await;
    let is_theirs = |b: &Value| b["claimedBy"] == json!(theirs);
    t.until(next, "ChatGPT has the next one", is_theirs).await;
    t.quiet(&theirs).await;
    let s = t.m.get(&format!("/sessions/{theirs}")).await;
    assert_eq!(s["access"], "read", "{s:#}");
    t.unasked(&theirs, "[mc list]").await;
    let tools = t.answered().to_string();
    assert!(tools.contains("task_done"), "{tools}");
}

/// Claude's session of the role still works in a process that an earlier run of
/// Mother Claude left: the role goes back once that is over, not beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_does_not_go_back_beside_a_claude_that_still_works() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let claudes = t.claude_has(1, &theirs).await;
    t.started_with(&claudes).await;
    t.is_done(1).await;
    t.stops().await;
    leaves_words(&t, &claudes);
    let left = LeftOver::of(&t.m, &t.project, &claudes).await;
    t.plan_at(20);
    t.ticks(4).await;
    assert!(t.slot().stand_in.is_some(), "it still works there");
    drop(left);
    monitor::refresh_once(&t.m.st).await;
    t.slot_is("ChatGPT has it again", |s| s.stand_in.is_none())
        .await;
}

/// The user would rather have the roles wait, or gives the role to somebody:
/// that holds for one Claude has already.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_the_user_decides_meanwhile_holds_for_the_role_claude_has() {
    let t = team(json!({})).await;
    let theirs = t.works().await;
    t.plan_at(100);
    let claudes = t.claude_has(1, &theirs).await;
    // It finishes what it has in hand; then the role waits for ChatGPT.
    t.falls_back(false).await;
    t.ticks(3).await;
    assert_eq!(t.session(), claudes);
    t.writer_calls("task_done", json!({ "id": 1, "summary": "The post." }))
        .await;
    t.task("Another post", "Write it.").await;
    t.slot_is("it waits for ChatGPT", |s| s.stand_in.is_none())
        .await;
    t.ticks(3).await;
    let role = t.role().await;
    assert_eq!(role["assistant"], "chatgpt", "{role:#}");
    assert_eq!(role["state"], "waiting", "{role:#}");
    let told = "would have the Writer role wait for ChatGPT";
    assert_eq!(t.lead_told(told).await.len(), 1);

    // Said of this role alone, it is the same.
    t.falls_back(true).await;
    let claudes = t.claude_has(2, &theirs).await;
    t.change(json!({ "awaitsChatgpt": true })).await;
    t.writer_calls("task_done", json!({ "id": 2, "summary": "Too." }))
        .await;
    t.slot_is("it waits for ChatGPT", |s| s.stand_in.is_none())
        .await;
    assert_ne!(t.session(), claudes);
    t.change(json!({ "awaitsChatgpt": false })).await;

    // A session the user gives the role is not taken away once there is room.
    t.task("A slogan", "Write one.").await;
    t.claude_has(3, &theirs).await;
    let stop = format!("/teams/{}/roles/writer/stop", t.id);
    assert!(t.m.call("POST", &stop, None).await.0.is_success());
    let own = claudes_own(&t).await;
    let take = format!("/teams/{}/roles/writer/take", t.id);
    let (s, v) =
        t.m.call("POST", &take, Some(json!({ "sessionId": own })))
            .await;
    assert!(s.is_success(), "{v}");
    t.plan_at(20);
    t.ticks(4).await;
    assert_eq!(t.session(), own);
    let role = t.role().await;
    assert!(role.get("standIn").is_none() && role.get("assistant").is_none());
}

/// A process that an earlier run of Mother Claude left with a session of Claude's:
/// its marker in the environment, its plugin folder in the argv.
pub struct LeftOver {
    process: std::process::Child,
    pidfile: PathBuf,
}

impl LeftOver {
    /// … works on with session `id` in `folder`, as the list of `m` has it.
    pub async fn of(m: &Machine, folder: &Path, id: &str) -> Self {
        let fake = std::env::var("MOTHER_CLAUDE_CLI").unwrap();
        #[allow(clippy::disallowed_methods)]
        let process = std::process::Command::new(fake)
            .args(["-p", "--permission-mode", "default", "--resume", id])
            .args(["--input-format", "stream-json"])
            .args(["--plugin-dir", "/tmp/earlier/mcp-plugin/mother-claude"])
            .env("MOTHER_CLAUDE_OWNED", "1")
            .current_dir(folder)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let sessions = m.st.home.base().join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let pidfile = sessions.join(format!("{}.json", process.id()));
        let its = json!({ "pid": process.id(), "sessionId": id, "cwd": folder,
                          "status": "busy", "kind": "interactive", "entrypoint": "sdk-cli" });
        std::fs::write(&pidfile, its.to_string()).unwrap();
        let left = Self { process, pidfile };
        for _ in 0..200 {
            monitor::refresh_once(&m.st).await;
            let s = m.st.find_session(id).await;
            if s.is_some_and(|s| s.live && s.control.take_over) {
                return left;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("it is not known as left over");
    }
}

impl Drop for LeftOver {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_file(&self.pidfile);
    }
}

/// A session of the user's in the team's folder, with a conversation.
async fn claudes_own(t: &Team) -> String {
    let id = claudes(&t.m, "campaign", "acceptEdits").await;
    leaves_words(t, &id);
    id
}

/// Claude Code's stand-in writes down no conversation: that of session `id` in the
/// team's folder.
fn leaves_words(t: &Team, id: &str) {
    let cwd = t.project.to_string_lossy().into_owned();
    let path = t.m.st.home.transcript_path(&cwd, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let user = json!({ "type": "user", "sessionId": id, "cwd": cwd, "uuid": "u-1",
        "timestamp": "2026-12-31T09:00:00.000Z",
        "message": { "role": "user", "content": "hello" } });
    std::fs::write(path, format!("{user}\n")).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_computer_never_runs_chatgpts_role_as_claude() {
    use mother_claude_lib::machines::protocol::CAPABILITIES;
    let t = team_apart().await;
    let there = t.there();
    let without: Vec<String> = CAPABILITIES
        .iter()
        .filter(|c| **c != "teamChatGpt")
        .map(|c| c.to_string())
        .collect();
    there.st.machines.advertise_capabilities(Some(without));
    there.allows(&t.m, GRANTS).await;
    let task = t.task("A post", "Write it.").await;
    for _ in 0..3 {
        launcher::tick(&t.m.st).await;
    }
    assert_eq!(t.board(task).await["status"], "todo");
    let role = t.role().await;
    let why = role["waitReasons"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{role:#}"));
    assert!(why.contains("ChatGPT is not turned on"), "{why}");
    // The one that has it, and what it lacks.
    let update = format!("Update Mother Claude on {}", there.name());
    assert!(why.contains(&update), "{why}");
    assert!(t.slot().session_id.is_none() && t.slot().remote.is_none());
    assert!(there.audited("machine.role.start").is_empty());
}

/// A session of Claude's on `m` that runs, its first turn over; `mode`: how.
pub async fn claudes(m: &Machine, folder: &str, mode: &str) -> String {
    let cwd = m.folder(folder);
    let body = json!({ "cwd": cwd, "prompt": "hello", "permissionMode": mode });
    let (s, v) = m.call("POST", "/sessions", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    for _ in 0..400 {
        if runner::quiet(&m.st, &id).await {
            return id;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the Claude session does not answer");
}

impl Team {
    /// The writer asks session `of`; what the tool answered.
    async fn asks(&self, id: &str, of: &str, on: Option<&str>) -> Value {
        let mut args = json!({ "session": of, "question": "What is new?", "timeout_s": 20 });
        if let Some(on) = on {
            args["computer"] = json!(on);
        }
        self.unasked(id, &format!("[mc session_ask {args}]")).await;
        self.answered()
    }

    /// What the last call of Mother Claude's tools answered.
    fn answered(&self) -> Value {
        let ended = self.codex.log("out").into_iter().rfind(|m| {
            m["method"] == "item/completed" && m["params"]["item"]["type"] == "mcpToolCall"
        });
        let text = ended.unwrap()["params"]["item"]["result"]["content"][0]["text"].clone();
        let text = text.as_str().unwrap();
        serde_json::from_str(text).unwrap_or_else(|_| json!(text))
    }

    /// … about something somebody is asked first: refused here.
    async fn asked_first(&self, id: &str, of: &str, on: Option<&str>) {
        let mut args = json!({ "session": of, "question": "What is new?", "timeout_s": 20 });
        if let Some(on) = on {
            args["computer"] = json!(on);
        }
        self.say(id, &format!("[mc session_ask {args}]")).await;
        let card = self.there().card().await;
        assert_eq!(card["toolName"], "session_ask", "{card}");
        let no = json!({ "decision": "deny" });
        self.there().answer(&card, no).await;
        self.quiet(id).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_team_asks_the_sessions_it_was_started_with() {
    sessions_run();
    let m = machine(&MemoryLookup::new()).await;
    let codex = chatgpt_on(&m, json!({})).await;
    // One that knows the product, one that runs without permission prompts,
    // and one nobody named.
    let knows = claudes(&m, "shop", "default").await;
    let free = claudes(&m, "tools", "bypassPermissions").await;
    let other = claudes(&m, "diary", "default").await;
    let named = json!([{ "session": knows }, { "session": free }]);
    let project = m.folder("campaign");
    let t = team_asking(m, None, codex, project, json!({}), named).await;
    let view = t.m.get(&format!("/teams/{}", t.id)).await;
    assert_eq!(view["sources"][0]["session"], json!(knows), "{view:#}");
    assert_eq!(view["sources"][0]["projectName"], "shop");
    let id = t.works().await;
    let start = t
        .codex
        .log("in")
        .into_iter()
        .find(|m| m["method"] == "thread/start");
    let told = start.unwrap()["params"]["developerInstructions"].clone();
    let told = told.as_str().unwrap().to_string();
    assert!(
        told.contains("sessions this team may ask") && told.contains(&knows),
        "{told}"
    );

    // Asked, and nobody has to allow it: the user named it.
    let v = t.asks(&id, &knows, None).await;
    assert_eq!(v["answer"], "You asked: What is new?", "{v}");
    let by = v["approvedBy"].as_str().unwrap_or_default();
    assert!(by.contains("a session it may ask"), "{v}");
    let v = t.asks(&id, &free, None).await;
    assert_eq!(v["answer"], "You asked: What is new?", "{v}");
    assert_eq!(t.m.audited("session.ask").len(), 2);
    // Anything else is asked about as ever: another session, a message, and
    // everything while the user paused what is allowed without asking.
    t.asked_first(&id, &other, None).await;
    t.say(
        &id,
        &format!(r#"[mc session_send {{"session": "{knows}", "message": "Do it."}}]"#),
    )
    .await;
    let card = t.m.card().await;
    assert_eq!(card["toolName"], "session_send", "{card}");
    t.m.answer(&card, json!({ "decision": "deny" })).await;
    t.quiet(&id).await;
    t.m.st.rules.set_paused(true);
    t.asked_first(&id, &knows, None).await;
    t.m.st.rules.set_paused(false);
    // What it said may be read too; what its tools did is more than that.
    let read = |more: &str| format!(r#"[mc session_read {{"session": "{knows}"{more}}}]"#);
    t.unasked(&id, &read("")).await;
    let said = t.answered().to_string();
    assert!(said.contains("Session “shop”"), "{said}");
    t.say(&id, &read(r#", "include_tools": true"#)).await;
    let card = t.m.card().await;
    assert_eq!(card["toolName"], "session_read", "{card}");
    t.m.answer(&card, json!({ "decision": "deny" })).await;
    t.quiet(&id).await;

    // The lead is Claude's: Claude Code's own prompt for these two tools
    // needs nobody either, as the call itself is decided here.
    let team = t.m.st.teams.get(&t.id).unwrap();
    let lead = team.slot("lead").session_id.expect("the lead runs");
    let asks = |session: &str, tool: &str| {
        let prompt = PendingItem {
            session_id: session.into(),
            tool_name: Some(format!("mcp__plugin_mother-claude_mc__{tool}")),
            input: Some(json!({ "session": knows })),
            ..Default::default()
        };
        !pending::would_be_allowed(&t.m.st, &prompt, None)
    };
    assert!(!asks(&lead, "session_ask") && !asks(&lead, "session_read"));
    assert!(asks(&lead, "session_send") && asks(&other, "session_ask"));
    t.m.st.rules.set_paused(true);
    assert!(asks(&lead, "session_ask"));
    t.m.st.rules.set_paused(false);

    // One that is paused near a limit of the plan stays so: nobody is asked
    // whether a question may end the pause.
    let path = format!("/sessions/{knows}/message");
    let (s, v) =
        t.m.call("POST", &path, Some(json!({ "text": "long" })))
            .await;
    assert!(s.is_success(), "{v}");
    for _ in 0..2000 {
        if owned::live_state(&t.m.st, &knows).is_some_and(|l| l.turn_active) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    monitor::refresh_once(&t.m.st).await;
    let resets = mother_claude_lib::claude::registry::now_ms() + 3_600_000;
    let full = usage::StreamUpdate {
        windows: vec![("five_hour".into(), 95.0, Some(resets))],
        rejected: false,
    };
    usage::merge_stream_for(&t.m.st, "default", full);
    let paused = || usage_guard::paused_summary(&t.m.st, &knows).is_some();
    // (As the guard's own loop, which looks again as a session changes: its
    // first look may come before this one shows as working.)
    for _ in 0..1000 {
        usage_guard::tick(&t.m.st).await;
        monitor::refresh_once(&t.m.st).await;
        if paused() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(paused());
    let v = t.asks(&id, &knows, None).await.to_string();
    assert!(v.contains("is paused near a limit"), "{v}");
    assert!(v.contains("session_paused") && paused(), "{v}");
    usage_guard::resume_now(&t.m.st, None).await.unwrap();

    // Changed while it runs: it hears of it, and it holds at once.
    let path = format!("/teams/{}/sources", t.id);
    let only = json!({ "sources": [{ "session": other }] });
    let (s, v) = t.m.call("PUT", &path, Some(only)).await;
    assert!(s.is_success(), "{v}");
    assert_eq!(v["sources"].as_array().unwrap().len(), 1, "{v:#}");
    t.quiet(&id).await;
    let heard = t.last_told();
    assert!(
        heard.contains("changed the sessions this team may ask"),
        "{heard}"
    );
    let v = t.asks(&id, &other, None).await;
    assert_eq!(v["finished"], true, "{v}");
    t.asked_first(&id, &knows, None).await;

    // The ones that stay are as they were named, also while the computer of
    // one is off; and one is taken out though it is.
    let off = Source {
        session: uuid(),
        machine: Some("0123456789abcdef0123456789abcdef".into()),
        machine_name: Some("Old PC".into()),
        name: "Archive".into(),
        ..Default::default()
    };
    t.m.st.teams.update(&t.id, |x| x.sources.push(off.clone()));
    let both = json!({ "sources": [
        { "session": knows }, { "session": uuid(), "machine": "old pc" },
    ] });
    let (s, v) = t.m.call("PUT", &path, Some(both)).await;
    assert!(s.is_success(), "{v}");
    let now = t.m.st.teams.get(&t.id).unwrap().sources;
    assert_eq!((now.len(), &now[1]), (2, &off));
    let one = json!({ "sources": [{ "session": knows }] });
    let (s, v) = t.m.call("PUT", &path, Some(one)).await;
    assert!(s.is_success(), "{v}");
    assert_eq!(t.m.st.teams.get(&t.id).unwrap().sources.len(), 1);

    // What no session may be asked for is refused by name.
    for (session, code) in [(id.clone(), "session_is_role"), (uuid(), "not_found")] {
        let body = json!({ "sources": [{ "session": session }] });
        let (s, v) = t.m.call("PUT", &path, Some(body)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert_eq!(v["error"]["code"], code, "{v}");
        assert_eq!(v["error"]["session"], json!(session));
    }
}

/// A conversation of ChatGPT's that a team may ask is the one that was named, also
/// while Claude has it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_a_team_may_ask_is_one_whoever_has_it() {
    sessions_run();
    let m = machine(&MemoryLookup::new()).await;
    let codex = chatgpt_on(&m, json!({})).await;
    let shop = m.folder("shop");
    m.trusts(&shop);
    let talk = |text: &str| json!({ "assistant": "chatgpt", "cwd": shop, "prompt": text });
    let (s, v) = m
        .call("POST", "/sessions", Some(talk("[limit] What is it?")))
        .await;
    assert!(s.is_success(), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let went = |v: &Value| v["wentOn"]["session"].is_string();
    let path = format!("/sessions/{id}");
    let claudes = m.wait(&path, "Claude has it", went).await["wentOn"]["session"].clone();
    let project = m.folder("campaign");
    let named = json!([{ "session": id }]);
    let t = team_asking(m, None, codex, project, json!({}), named).await;
    let view = t.m.get(&format!("/teams/{}", t.id)).await;
    assert_eq!(view["sources"][0]["session"], json!(id), "{view:#}");
    assert_eq!(view["sources"][0]["assistant"], "chatgpt");
    t.works().await;
    let asks = json!({ "session": id, "question": "What is new?", "timeout_s": 20 });
    let asked = t.lead_calls("session_ask", asks);
    let v = tokio::time::timeout(Duration::from_secs(40), asked).await;
    let v = v.unwrap_or_else(|_| panic!("somebody is asked: {:?}", t.m.st.pending.all()));
    assert_eq!(
        (&v["answer"], &v["session"]),
        (&json!("You asked: What is new?"), &claudes),
        "{v}"
    );
    let by = v["approvedBy"].as_str().unwrap_or_default();
    assert!(by.contains("a session it may ask"), "{v}");
    let note = v["note"].as_str().unwrap_or_default();
    assert!(note.contains("ChatGPT's plan is used up"), "{v}");
}

fn uuid() -> String {
    "0f1e2d3c-4b5a-4968-8776-655443322110".into()
}
