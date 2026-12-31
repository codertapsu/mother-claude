//! ChatGPT in a team (docs/TEAMS.md "Who runs a role"): Claude leads — the
//! fake `claude` —, ChatGPT runs a role — the fake Codex. What it does in a
//! turn stands in its task, in square brackets (`fake-codex.py`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::chatgpt;
use mother_claude_lib::claude::{owned, usage, usage_guard};
use mother_claude_lib::machines::code::GitRunner;
use mother_claude_lib::mcp::{self, Caller, ToolCtx};
use mother_claude_lib::orchestration::sources::Source;
use mother_claude_lib::orchestration::{launcher, runner, scheduler};
use mother_claude_lib::pending::{self, PendingItem};
use mother_claude_lib::server::monitor;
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
    team_in(m, Some(on), codex, project, json!({})).await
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
        panic!("{what}: {:#}", self.board(task).await);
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
async fn claudes(m: &Machine, folder: &str, mode: &str) -> String {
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

fn uuid() -> String {
    "0f1e2d3c-4b5a-4968-8776-655443322110".into()
}
