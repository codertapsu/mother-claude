//! Work goes where there is room (docs/MACHINES.md "Where there is room"):
//! a team's workers over the user's computers, and a role on the one that
//! has what it needs. Roles there are recorded, never started.

use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::machines::code::GitRunner;
use mother_claude_lib::machines::work::repos;
use mother_claude_lib::orchestration::limits::Limits;
use mother_claude_lib::orchestration::teams::Team;
use mother_claude_lib::orchestration::{charter, launcher};
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::resources::has;
use crate::two::{machine, pair, sessions_run, Machine};

/// What the two computers of one user let each other do.
const GRANTS: &[&str] = &["view", "control", "move", "run"];

fn git(at: &Path, args: &[&str]) -> String {
    let op = GitRunner::new().isolated().begin().unwrap();
    let out = op.git(at, args);
    out.unwrap_or_else(|e| panic!("git {} in {}: {e}", args.join(" "), at.display()))
}

/// At most `cap` workers of teams run on `m`.
fn limit(m: &Machine, cap: usize) {
    m.st.scheduler.set_limits(Limits {
        user_cap: cap,
        ..Default::default()
    });
}

/// The team's computer, the other one, and a project in git that only the
/// first has. At most so many workers run on each.
async fn two(here: usize, there: usize) -> (Machine, Machine, PathBuf) {
    sessions_run();
    let lookup = MemoryLookup::new();
    let (m, pc) = (machine(&lookup).await, machine(&lookup).await);
    has(&m, &["git"], 12);
    has(&pc, &["git"], 48);
    // (Before they pair: a computer says what it has with its first greeting.)
    limit(&m, here);
    limit(&pc, there);
    pc.st.machines.use_own_disk();
    pair(&m, &pc, GRANTS).await;
    let project = m.folder("app");
    git(&project, &["init", "-q", "."]);
    std::fs::write(project.join("README.md"), "The app.\n").unwrap();
    git(&project, &["add", "-A"]);
    git(&project, &["commit", "-q", "-m", "seed"]);
    m.trusts(&project);
    (m, pc, project)
}

/// A team of a lead and `workers` on `project`, started with `more`.
async fn team(m: &Machine, project: &Path, workers: Value, more: Value) -> String {
    let mut roles = vec![json!({ "id": "lead", "title": "Lead", "lead": true })];
    roles.extend(workers.as_array().unwrap().clone());
    let template = json!({ "id": "crew", "name": "Crew", "roles": roles });
    let body = json!({ "template": template });
    let (s, v) = m.call("POST", "/team-templates", Some(body)).await;
    assert!(s.is_success(), "{v}");
    let mut start = json!({ "project": project, "template": "crew" });
    let own = start.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    let (s, v) = m.call("POST", "/teams", Some(start)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_string()
}

fn now(m: &Machine, team: &str) -> Team {
    m.st.teams.get(team).unwrap()
}

async fn role(m: &Machine, team: &str, role: &str) -> Value {
    let v = m.get(&format!("/teams/{team}")).await;
    let roles = v["roles"].as_array().unwrap().clone();
    roles.into_iter().find(|r| r["id"] == role).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_team_spreads_its_workers_where_there_is_room() {
    let (m, pc, project) = two(1, 2).await;
    let workers = json!([
        { "id": "one", "title": "One" },
        { "id": "two", "title": "Two" },
        { "id": "three", "title": "Three" },
    ]);
    let id = team(&m, &project, workers, json!({ "spread": true })).await;
    let v = m.get(&format!("/teams/{id}")).await;
    assert_eq!(v["spread"], true, "{v:#}");
    let before = role(&m, &id, "one").await;
    assert_eq!(before["wants"], "any");
    assert!(before.get("machine").is_none(), "none is chosen yet");

    // The other computer has more room; with one there it has as much as
    // this one; and then this one is full.
    let there = |r: &str| now(&m, &id).slot(r).remote.map(|s| s.machine);
    for (who, on) in [
        ("one", Some(pc.id())),
        ("two", None),
        ("three", Some(pc.id())),
    ] {
        let task = json!({ "title": who, "goal": "Do it.", "role": who });
        let path = format!("/teams/{id}/tasks");
        let (s, v) = m.call("POST", &path, Some(task)).await;
        assert!(s.is_success(), "{v}");
        for _ in 0..200 {
            launcher::tick(&m.st).await;
            if now(&m, &id).slot(who).session_id.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let seen = role(&m, &id, who).await;
        assert!(seen["sessionId"].is_string(), "{seen:#}");
        assert_eq!(there(who), on, "{who}: {seen:#}");
        assert!(seen["placed"].is_string(), "{seen:#}");
    }
    let one = role(&m, &id, "one").await;
    assert_eq!(one["machine"]["id"], json!(pc.id()));
    let why = one["placed"].as_str().unwrap();
    assert!(
        why.contains("the most room now (2 more fit there, 1 here)"),
        "{why}"
    );

    // The other computer did not have the project: its code came with the
    // work, into Mother Claude's own folder there.
    let kept = pc.st.machines.work.roles.all();
    assert_eq!(kept.len(), 2);
    for h in kept {
        let r = h.record();
        assert!(
            repos::is_ours(&pc.st, Path::new(&r.checkout)),
            "{}",
            r.checkout
        );
        let readme = Path::new(&r.folder).join("README.md");
        assert_eq!(std::fs::read_to_string(readme).unwrap(), "The app.\n");
    }

    // The lead is told where its workers run, and stays where it is.
    let t = now(&m, &id);
    let told = charter::charter(&t, t.lead().unwrap());
    assert!(
        told.contains("Mother Claude chooses which of your user's computers your workers run on")
    );
    assert!(t.merges(), "what comes back is the lead's to merge");
    assert!(there("lead").is_none());

    // No longer: for the ones that have not started yet.
    let body = json!({ "spread": false });
    let (s, v) = m
        .call("PUT", &format!("/teams/{id}/spread"), Some(body))
        .await;
    assert!(s.is_success(), "{v}");
    assert!(v.get("spread").is_none(), "{v:#}");
    assert_eq!(there("one"), Some(pc.id()));
    assert_eq!(m.audited("team.spread").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_goes_to_the_computer_that_has_what_it_needs_or_waits_and_says_why() {
    let (m, pc, project) = two(3, 3).await;
    let workers = json!([{ "id": "tester", "title": "Tester", "machine": "has:docker" }]);
    let id = team(&m, &project, workers, json!({})).await;
    let start = format!("/teams/{id}/roles/tester/start");
    let (_, v) = m.call("POST", &start, None).await;
    assert_eq!(v["state"], "waiting", "{v}");
    let why = v["reasons"][0].as_str().unwrap();
    for part in [
        format!("{} has no Docker", m.name()),
        format!("{} has no Docker", pc.name()),
        "a computer with Docker".into(),
    ] {
        assert!(why.contains(&part), "{why}");
    }
    assert!(now(&m, &id).slot("tester").remote.is_none());

    // It has Docker now, as it says the next time it is asked.
    has(&pc, &["git", "docker"], 48);
    m.st.machines.resources.peers.forget(&pc.id());
    let (_, v) = m.call("POST", &start, None).await;
    assert_eq!(v["state"], "started", "{v}");
    let seen = role(&m, &id, "tester").await;
    assert_eq!(seen["machine"]["id"], json!(pc.id()), "{seen:#}");
    let why = seen["placed"].as_str().unwrap();
    assert!(
        why.contains("is the only one that can take it now"),
        "{why}"
    );

    // It stays where its conversation is, whatever has room later.
    has(&m, &["git", "docker"], 60);
    let stop = format!("/teams/{id}/roles/tester/stop");
    assert!(m.call("POST", &stop, None).await.0.is_success());
    let (_, v) = m.call("POST", &start, None).await;
    assert_eq!(v["state"], "started", "{v}");
    assert_eq!(
        role(&m, &id, "tester").await["machine"]["id"],
        json!(pc.id())
    );
}
