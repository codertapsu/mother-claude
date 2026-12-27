//! Work goes where there is room (docs/MACHINES.md "Where there is room"):
//! a team's workers over the user's computers, and a role on the one that
//! has what it needs. Roles there are recorded, never started.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::claude::secrets::Secret;
use mother_claude_lib::machines::code::GitRunner;
use mother_claude_lib::machines::work::repos;
use mother_claude_lib::machines::work::roles::lead;
use mother_claude_lib::machines::{self, transport};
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
    started(m, project, more).await
}

/// Another one of the same template.
async fn started(m: &Machine, project: &Path, more: Value) -> String {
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

/// One pass of the loop, until `role` has a session.
async fn starts(m: &Machine, team: &str, who: &str) -> Value {
    for _ in 0..200 {
        launcher::tick(&m.st).await;
        if now(m, team).slot(who).session_id.is_some() {
            return role(m, team, who).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{who} did not start: {:#}", role(m, team, who).await);
}

/// A task of the team's, as `more` says it: its id.
async fn task(m: &Machine, team: &str, more: Value) -> u64 {
    let mut task = json!({ "title": "A task", "goal": "Do it." });
    let own = task.as_object_mut().unwrap();
    own.extend(more.as_object().unwrap().clone());
    let path = format!("/teams/{team}/tasks");
    let (s, v) = m.call("POST", &path, Some(task)).await;
    assert!(s.is_success(), "{v}");
    v["id"].as_u64().unwrap()
}

/// The session that holds a task.
fn held_by(m: &Machine, team: &str, task: u64) -> Option<String> {
    let project = now(m, team).project;
    let read = m.st.teams.boards.read(&project, |b| b.get(task).cloned());
    read.unwrap().claimed_by
}

/// Passes of the loop until `ok`.
async fn until(m: &Machine, team: &str, what: &str, ok: impl Fn() -> bool) {
    for _ in 0..200 {
        launcher::tick(&m.st).await;
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}: {:#}", m.get(&format!("/teams/{team}")).await);
}

/// The starts that go on beside the loop have ended.
async fn settled(m: &Machine, team: &str) {
    for _ in 0..400 {
        let roles = now(m, team).template.roles;
        let mut rt = roles.iter().map(|r| m.st.teams.runtime(team, &r.id));
        if !rt.any(|r| r.starting) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("a role starts for ever");
}

async fn starts_by_hand(m: &Machine, team: &str, who: &str) -> Value {
    let path = format!("/teams/{team}/roles/{who}/start");
    m.call("POST", &path, None).await.1
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_that_turns_a_role_down_leaves_it_to_the_next() {
    let (m, pc, project) = two(1, 5).await;
    let workers = json!([{ "id": "one", "title": "One" }, { "id": "two", "title": "Two" }]);
    let id = team(&m, &project, workers, json!({ "spread": true })).await;
    // It has the most room, and its Claude Code tools are off.
    pc.st.mcp.set_enabled(false).unwrap();
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "started", "{v}");
    let one = role(&m, &id, "one").await;
    assert!(one.get("machine").is_none(), "{one:#}");
    assert!(one.get("lastError").is_none(), "nobody is told: {one:#}");
    // This one is full now, and that one is not asked again for a while:
    // it waits, and says what each of them said.
    let v = starts_by_hand(&m, &id, "two").await;
    assert_eq!(v["state"], "waiting", "{v}");
    let why = v["reasons"][0].as_str().unwrap();
    let full = format!("{}: 1 role session run already", m.name());
    let off = format!("{}: ", pc.name());
    assert!(why.contains(&full), "{why}");
    assert!(why.contains(&off) && why.contains("tools are off"), "{why}");
    assert!(now(&m, &id).slot("two").remote.is_none(), "tied to none");
    // Once it can, it goes there.
    pc.st.mcp.set_enabled(true).unwrap();
    m.st.teams
        .with_runtime(&id, "two", |r| r.turned_down.clear());
    let task = task(&m, &id, json!({ "role": "two" })).await;
    let two = starts(&m, &id, "two").await;
    assert_eq!(two["machine"]["id"], json!(pc.id()), "{two:#}");
    let was = now(&m, &id).slot("two").session_id.unwrap();
    until(&m, &id, "it holds its task", || {
        held_by(&m, &id, task).as_deref() == Some(was.as_str())
    })
    .await;

    // That computer is not paired any more: its conversation is gone with
    // it, and what that held is on the board again while there is no room
    // here.
    let path = format!("/machines/{}", pc.id());
    let (s, v) = m.call("DELETE", &path, None).await;
    assert!(s.is_success(), "{v}");
    until(&m, &id, "nobody holds its task", || {
        held_by(&m, &id, task).is_none()
    })
    .await;
    assert!(now(&m, &id).slot("two").session_id.is_none());
    // The role begins again where it can.
    limit(&m, 3);
    for _ in 0..200 {
        launcher::tick(&m.st).await;
        if now(&m, &id)
            .slot("two")
            .session_id
            .is_some_and(|s| s != was)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let slot = now(&m, &id).slot("two");
    assert_eq!(slot.previous, [was]);
    let new = slot.session_id.expect("a session here");
    assert!(slot.remote.is_none());
    assert_eq!(held_by(&m, &id, task), Some(new));

    // A task claimed for a session that never was — Mother Claude was closed
    // while its code was on the way — is nobody's after a while.
    let ghost = "0f1e2d3c-4b5a-4968-8776-655443322110";
    let team = now(&m, &id);
    let lead = team.lead().unwrap().role_ref();
    let long_ago = mother_claude_lib::claude::registry::now_ms() - 120_000;
    let lost = self::task(&m, &id, json!({ "role": "lead" })).await;
    let claimed =
        m.st.teams
            .boards
            .mutate(&team.project, |b| b.assign(lost, ghost, &lead, long_ago));
    claimed.unwrap();
    assert_eq!(held_by(&m, &id, lost).as_deref(), Some(ghost));
    until(&m, &id, "nobody holds it", || {
        held_by(&m, &id, lost).as_deref() != Some(ghost)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn some_roles_stay_though_there_is_more_room_elsewhere() {
    let (m, pc, project) = two(3, 9).await;
    let workers = json!([{ "id": "one", "title": "One" }, { "id": "two", "title": "Two" }]);
    // Its starter keeps one here.
    let more = json!({ "spread": true, "overrides": { "one": { "machine": "" } } });
    let id = team(&m, &project, workers, more).await;
    let one = starts_by_hand(&m, &id, "one").await;
    assert_eq!(one["state"], "started", "{one}");
    let one = role(&m, &id, "one").await;
    assert!(one.get("machine").is_none(), "{one:#}");
    assert!(one.get("wants").is_none(), "{one:#}");
    let two = starts_by_hand(&m, &id, "two").await;
    assert_eq!(two["state"], "started", "{two}");
    let there = role(&m, &id, "two").await;
    assert_eq!(there["machine"]["id"], json!(pc.id()), "{there:#}");
    // The project is cloned there meanwhile: the role goes on where its
    // work is.
    let kept = |pc: &Machine| pc.st.machines.work.roles.all()[0].record().checkout;
    let first = kept(&pc);
    assert!(repos::is_ours(&pc.st, Path::new(&first)), "{first}");
    let clone = pc.folder("projects/app");
    let from = project.to_string_lossy().into_owned();
    git(&clone, &["clone", "-q", &from, "."]);
    let folders = |p: &Path| p.parent().unwrap().to_path_buf();
    let paths = json!({ m.id(): folders(&project), pc.id(): folders(&clone) });
    let root = json!({ "upsert": [{ "name": "projects", "paths": paths }] });
    let (s, v) = m.call("PUT", "/roots", Some(root)).await;
    assert!(s.is_success(), "{v}");
    pc.wait("/roots", "the root", |v| {
        v.to_string().contains("\"projects\"")
    })
    .await;
    let stop = format!("/teams/{id}/roles/two/stop");
    assert!(m.call("POST", &stop, None).await.0.is_success());
    let again = starts_by_hand(&m, &id, "two").await;
    assert_eq!(again["state"], "started", "{again}");
    assert_eq!(kept(&pc), first);
    // Taken back here by hand: it leaves its conversation there.
    assert!(m.call("POST", &stop, None).await.0.is_success());
    let edit = json!({ "role": { "stays": true } });
    let path = format!("/teams/{id}/roles/two");
    let (s, v) = m.call("PATCH", &path, Some(edit)).await;
    assert!(s.is_success(), "{v}");
    assert!(now(&m, &id).slot("two").remote.is_none());

    // A part of a repository goes nowhere: a role there would work at its
    // top, and be held to the wrong files.
    let part = project.join("apps/web");
    std::fs::create_dir_all(&part).unwrap();
    m.trusts(&part);
    for (how, path) in [
        ("POST", format!("/teams/{id}/stop")),
        ("DELETE", format!("/teams/{id}")),
    ] {
        let (s, v) = m.call(how, &path, None).await;
        assert!(s.is_success(), "{path}: {v}");
    }
    let id = started(&m, &part, json!({ "spread": true })).await;
    limit(&m, 0);
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "waiting", "{v}");
    let why = v["reasons"][0].as_str().unwrap();
    assert!(why.contains("is a part of a git repository"), "{why}");
    limit(&m, 3);
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "started", "{v}");
    assert!(role(&m, &id, "one").await.get("machine").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_that_waits_elsewhere_leaves_the_loop_alone_and_is_told_of() {
    let (m, pc, project) = two(3, 0).await;
    let workers = json!([{ "id": "one", "title": "One", "machine": pc.name() }]);
    let id = team(&m, &project, workers, json!({})).await;
    task(&m, &id, json!({ "role": "one" })).await;
    let waits = || m.st.teams.runtime(&id, "one").waiting;
    for _ in 0..2 {
        launcher::tick_beside(&m.st).await;
        settled(&m, &id).await;
        let why = waits().expect("it waits").reasons.join("; ");
        assert!(why.contains(&pc.name()), "{why}");
        m.st.teams.was_nudged_for_test().await;
    }
    // One more try, in its own time: that it still waits wakes nobody.
    launcher::tick_beside(&m.st).await;
    settled(&m, &id).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!m.st.teams.was_nudged_for_test().await);
    // Long enough: its user hears of it.
    assert!(!waits().unwrap().pushed);
    m.st.teams.with_runtime(&id, "one", |r| {
        r.waiting.as_mut().unwrap().since -= launcher::WAIT_PUSH_AFTER_MS + 1_000;
    });
    launcher::tick_beside(&m.st).await;
    assert!(waits().unwrap().pushed);
    settled(&m, &id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_holds_a_team_back_here_does_not_send_it_away() {
    let (m, pc, project) = two(9, 9).await;
    has(&m, &["git"], 60);
    has(&pc, &["git"], 12);
    m.st.machines.resources.peers.forget(&pc.id());
    let kind = |id: &str| json!({ "id": id, "title": id, "kind": "writer" });
    let workers = json!([kind("one"), kind("two"), kind("three")]);
    let id = team(&m, &project, workers, json!({ "spread": true })).await;
    // A task for any of them starts one, also when the loop looks again
    // before that one has it.
    task(&m, &id, json!({ "kind": "writer" })).await;
    for _ in 0..3 {
        launcher::tick_beside(&m.st).await;
    }
    settled(&m, &id).await;
    let up = |who: &&str| now(&m, &id).slot(who).session_id.is_some();
    let started = ["one", "two", "three"].iter().filter(|w| up(w)).count();
    assert_eq!(started, 1);
    // Its user lets one of them work in this project: the next waits for
    // that here, though the other computer has room.
    let key = project.to_string_lossy().into_owned();
    m.st.scheduler.set_limits(Limits {
        user_cap: 9,
        project_caps: [(key, 1)].into(),
        ..Default::default()
    });
    let next = ["one", "two", "three"].into_iter().find(|w| !up(w));
    let next = next.unwrap();
    for free in [60, 8] {
        // … also once that one has more.
        has(&m, &["git"], free);
        let v = starts_by_hand(&m, &id, next).await;
        assert_eq!(v["state"], "waiting", "{v}");
        let why = v["reasons"][0].as_str().unwrap();
        assert!(why.contains("its limit is 1"), "{why}");
        assert!(pc.st.machines.work.roles.all().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_team_stopped_while_a_role_goes_elsewhere_runs_nothing_there() {
    let (m, pc, project) = two(1, 5).await;
    let workers = json!([{ "id": "one", "title": "One" }, { "id": "two", "title": "Two" }]);
    let id = team(&m, &project, workers, json!({ "spread": true })).await;
    task(&m, &id, json!({ "role": "one" })).await;
    launcher::tick_beside(&m.st).await;
    // Stopped at once, as when the project's first way there takes long.
    m.st.teams.stop(&id);
    settled(&m, &id).await;
    let slot = now(&m, &id).slot("one");
    assert!(slot.session_id.is_none() || slot.stopped_at.is_some());
    for h in pc.st.machines.work.roles.all() {
        let r = h.record();
        assert!(r.session.is_none() || r.stopped_at.is_some(), "{r:?}");
    }
    m.st.teams.closed(&id);

    // One that never worked there runs here once its team spreads no more.
    m.st.teams.update(&id, |t| t.stopped = false);
    pc.st.mcp.set_enabled(false).unwrap();
    limit(&m, 0);
    let v = starts_by_hand(&m, &id, "two").await;
    assert_eq!(v["state"], "waiting", "{v}");
    limit(&m, 5);
    m.st.teams.update(&id, |t| t.spread = false);
    let v = starts_by_hand(&m, &id, "two").await;
    assert_eq!(v["state"], "started", "{v}");
    let slot = now(&m, &id).slot("two");
    assert!(slot.remote.is_none() && slot.placed.is_none(), "{slot:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_list_reaches_a_computer_that_was_off() {
    let (m, pc, project) = two(1, 5).await;
    let workers = json!([{ "id": "one", "title": "One", "machine": pc.name() }]);
    let id = team(&m, &project, workers, json!({})).await;
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "started", "{v}");
    let knows = m.session(&m.folder("shop")).await;
    let sources = format!("/teams/{id}/sources");
    let body = json!({ "sources": [{ "session": knows }] });
    let (s, v) = m.call("PUT", &sources, Some(body)).await;
    assert!(s.is_success(), "{v}");
    let there = || {
        let r = pc.st.machines.work.roles.all()[0].record();
        r.spec.unwrap().sources.len()
    };
    assert_eq!(there(), 1);
    // Taken out while that computer is off: it hears of it once it is back.
    transport::go_offline(&pc.st).await;
    let (s, v) = m
        .call("PUT", &sources, Some(json!({ "sources": [] })))
        .await;
    assert!(s.is_success(), "{v}");
    assert!(now(&m, &id).slot("one").sources_due);
    assert_eq!(there(), 1);
    transport::come_back(&pc.st);
    machines::greet(
        pc.st.clone(),
        m.id(),
        machines::machine_info(&m.st).key.clone(),
    )
    .await;
    for _ in 0..400 {
        lead::refresh(&m.st, &id, "one").await;
        if there() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(there(), 0);
    assert!(!now(&m, &id).slot("one").sources_due);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_team_under_an_account_of_its_own_goes_where_that_account_is() {
    let (m, pc, project) = two(0, 5).await;
    let token = Secret::new("sk-ant-oat01-AccountWTokenValue0123456789abcdefghij");
    let work = m.st.accounts.add_token("Work", Some(&token), None).unwrap();
    let workers = json!([{ "id": "one", "title": "One" }]);
    let more = json!({ "spread": true, "account": work.id });
    let id = team(&m, &project, workers, more).await;
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "waiting", "{v}");
    let why = v["reasons"][0].as_str().unwrap();
    let none = format!("{} has no account called Work", pc.name());
    assert!(why.contains(&none), "{why}");
    // It has one by that name now, as it says the next time it is asked.
    pc.st
        .accounts
        .add_token("Work", Some(&token), None)
        .unwrap();
    m.st.machines.resources.peers.forget(&pc.id());
    let v = starts_by_hand(&m, &id, "one").await;
    assert_eq!(v["state"], "started", "{v}");
    let one = role(&m, &id, "one").await;
    assert_eq!(one["machine"]["id"], json!(pc.id()), "{one:#}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_role_that_goes_elsewhere_holds_up_no_pass_and_starts_once() {
    let (m, pc, project) = two(1, 5).await;
    let workers = json!([{ "id": "one", "title": "One" }]);
    let id = team(&m, &project, workers, json!({ "spread": true })).await;
    let task = json!({ "title": "One", "goal": "Do it.", "role": "one" });
    let (s, v) = m
        .call("POST", &format!("/teams/{id}/tasks"), Some(task))
        .await;
    assert!(s.is_success(), "{v}");
    // (Many small programs, one after the other: a busy computer needs several
    // times as long to start them.)
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(45) {
        launcher::tick_beside(&m.st).await;
        let slot = now(&m, &id).slot("one");
        if slot.session_id.is_some() && !m.st.teams.runtime(&id, "one").starting {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let one = role(&m, &id, "one").await;
    assert_eq!(one["machine"]["id"], json!(pc.id()), "{one:#}");
    assert_eq!(pc.st.machines.work.roles.all().len(), 1);
    assert_eq!(m.audited("team.remote.start").len(), 1);

    // The workers that are elsewhere stay there when the team stops
    // spreading; who may turn it on again is who may give a role another
    // computer.
    let path = format!("/teams/{id}/spread");
    let (s, v) = m.call("PUT", &path, Some(json!({ "spread": false }))).await;
    assert!(s.is_success(), "{v}");
    let script = m.st.auth.script_token.clone();
    let on = json!({ "spread": true });
    let resp = reqwest::Client::new()
        .put(format!("{}/api{path}", m.url))
        .bearer_auth(script)
        .json(&on)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_for_any_computer_goes_where_its_account_is() {
    let (m, pc, project) = two(3, 3).await;
    has(&m, &["git"], 4);
    let session = m.session(&project).await;
    let hands_over = |machine: String| {
        let ask = json!({ "machine": machine, "task": "Look around." });
        m.tool(&session, "machine_task", ask)
    };
    // The user is asked where it goes, and told why there.
    let asked = |machine: String| async {
        let mut call = std::pin::pin!(hands_over(machine));
        let card = tokio::select! {
            card = m.card() => card,
            out = &mut call => panic!("it asked nobody: {out:?}"),
        };
        m.answer(&card, json!({ "decision": "deny" })).await;
        let why = call.await.unwrap_err();
        assert!(why.contains("denied"), "{why}");
        card.to_string()
    };
    let card = asked("any".into()).await;
    assert!(card.contains("has the most room now"), "{card}");
    // Under an account that one does not have, it goes there only when the
    // session names it.
    let token = Secret::new("sk-ant-oat01-AccountWTokenValue0123456789abcdefghij");
    let work = m.st.accounts.add_token("Work", Some(&token), None).unwrap();
    m.st.accounts.remember_session(&session, &work.id);
    let why = hands_over("any".into()).await.unwrap_err();
    assert!(why.contains("do it here"), "{why}");
    let card = asked(pc.name()).await;
    assert!(card.contains(&pc.name()), "{card}");
}
