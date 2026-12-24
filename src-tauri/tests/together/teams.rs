//! ChatGPT in a team (docs/TEAMS.md "Who runs a role"): Claude leads — the
//! fake `claude` —, ChatGPT runs a role — the fake Codex. What it does in a
//! turn stands in its task, in square brackets (`fake-codex.py`).

use std::path::PathBuf;
use std::time::Duration;

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::chatgpt;
use mother_claude_lib::orchestration::{launcher, runner};
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::chatgpt::chatgpt_on;
use crate::codex::Fake;
use crate::two::{machine, sessions_run, Machine};

struct Team {
    m: Machine,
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
    let start = json!({ "project": project, "template": "posts" });
    let (s, v) = m.call("POST", "/teams", Some(start)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    Team {
        m,
        codex,
        project,
        id,
    }
}

impl Team {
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
    for _ in 0..100 {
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
    let last = t.told().pop().unwrap();
    assert!(last.contains("A post"), "{last}");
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
