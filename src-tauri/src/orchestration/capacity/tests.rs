//! Admission control with synthetic signals: each rule and its reason, the
//! queue the Capacity page reads, and the plan's Phase 3 exit criterion as a
//! simulation (12 tasks across 4 roles never exceed the user cap or admit
//! workers above 85 % of the 5-hour window; two failed gates escalate a task
//! with the reason recorded).

use super::*;
use crate::claude::model::{PlanUsageSource, PlanWindow};
use crate::claude::usage::UsageData;
use crate::orchestration::host::{SessionMemory, GIB, MIB};
use crate::orchestration::metrics::{TaskOutcome, TaskResult};
use crate::orchestration::outcomes::Learned;
use crate::orchestration::policy::Policy;
use crate::orchestration::router::{self, ModelChoice, RouteSignals, TaskClass, TaskFacts};
use crate::orchestration::scheduler::{note_rate_limit_event, parse_rate_limit_event};
use serde_json::json;

const T0: i64 = 1_790_000_000_000;
const MIN: i64 = 60_000;

fn req(project: &str, role: &str, priority: u8, lead: bool) -> StartRequest {
    StartRequest {
        project: project.into(),
        role: role.into(),
        model: "sonnet".into(),
        priority,
        account: None,
        lead,
        team: None,
        assistant: None,
    }
}

fn run(id: &str, project: &str, role: &str, lead: bool) -> RunningWorker {
    RunningWorker {
        session_id: id.into(),
        project: project.into(),
        role: role.into(),
        model: "sonnet".into(),
        lead,
        for_machine: None,
        team: None,
    }
}

fn plenty(now: i64) -> Signals {
    Signals {
        now,
        memory: Some(MemoryFacts {
            available: 16 * GIB,
            reserve: 2 * GIB,
            estimate: 600 * MIB,
            measured: false,
        }),
        five_hour: Some((10.0, None)),
        rate: None,
        budget: None,
        paused: None,
    }
}

fn reasons(v: &Verdict) -> Vec<String> {
    match &v.admission {
        Admission::Admit => Vec::new(),
        Admission::Wait { reasons } => reasons.clone(),
    }
}

fn workers(n: usize) -> Vec<RunningWorker> {
    (0..n)
        .map(|i| {
            run(
                &format!("w{i}"),
                "/Users/me/app",
                &format!("role{i}"),
                false,
            )
        })
        .collect()
}

#[test]
fn your_cap_counts_workers_and_never_the_lead() {
    let l = Limits::default();
    let s = plenty(T0);
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "backend", 1, false),
        &workers(3),
        &[],
    );
    assert_eq!(
        reasons(&v),
        ["3 role sessions run already (your limit is 3)"]
    );
    assert!(v.slot_bound);
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "ceo", 0, true),
        &workers(3),
        &[]
    )
    .admission
    .is_admit());
    let mut running = workers(2);
    running.push(run("lead", "/Users/me/app", "ceo", true));
    assert!(
        decide(&l, &s, &req("/Users/me/app", "x", 1, false), &running, &[])
            .admission
            .is_admit()
    );
    let one = Limits {
        user_cap: 1,
        ..Limits::default()
    };
    let v = decide(
        &one,
        &s,
        &req("/Users/me/app", "x", 1, false),
        &workers(1),
        &[],
    );
    assert_eq!(
        reasons(&v),
        ["1 role session run already (your limit is 1)"]
    );
}

#[test]
fn the_five_hour_window_admits_only_the_lead_then_nothing() {
    let l = Limits::default();
    let mut s = plenty(T0);
    s.five_hour = Some((91.0, Some(T0 + 42 * MIN)));
    let v = decide(&l, &s, &req("/Users/me/app", "backend", 1, false), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["the 5-hour usage window is at 91 % (at 85 % or more only the lead starts, it resets in 42 min)"]
    );
    assert!(!v.slot_bound, "a freed slot does not help");
    assert!(
        decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[])
            .admission
            .is_admit()
    );
    s.five_hour = Some((85.0, None));
    assert!(
        !decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[])
            .admission
            .is_admit()
    );
    s.five_hour = Some((95.5, None));
    let v = decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["the 5-hour usage window is at 95.5 % (nothing starts at 95 % or more)"]
    );
    s.five_hour = Some((84.9, None));
    assert!(
        decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[])
            .admission
            .is_admit()
    );
}

#[test]
fn an_account_paused_near_its_limit_starts_nothing_the_lead_neither() {
    let l = Limits::default();
    let why = "Mother Claude paused this account's sessions at 91 % of the 5-hour limit (it \
               resumes in 1 h 16 min)";
    let s = Signals {
        paused: Some(why.into()),
        ..plenty(T0)
    };
    for lead in [false, true] {
        let v = decide(&l, &s, &req("/Users/me/app", "backend", 1, lead), &[], &[]);
        assert_eq!(reasons(&v), [why], "lead: {lead}");
    }
}

#[test]
fn memory_headroom_waits_but_a_lone_session_always_starts() {
    let l = Limits::default();
    let mut s = plenty(T0);
    s.memory = Some(MemoryFacts {
        available: GIB + GIB / 10,
        reserve: 2 * GIB,
        estimate: 600 * MIB,
        measured: false,
    });
    assert!(
        decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[])
            .admission
            .is_admit()
    );
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "b", 1, false),
        &workers(1),
        &[],
    );
    assert_eq!(
        reasons(&v),
        ["only 1.1 GB of memory free (a role session needs about 600 MB, and 2.0 GB stay free)"]
    );
    assert!(v.slot_bound);
    // The lead waits for memory too once others run.
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "ceo", 0, true),
        &workers(1),
        &[],
    );
    assert!(!v.admission.is_admit());
    // 3.5 GB free with 2 GB reserved: 2 more of 600 MB (measured).
    s.memory = Some(MemoryFacts {
        available: 3 * GIB + GIB / 2,
        reserve: 2 * GIB,
        estimate: 600 * MIB,
        measured: true,
    });
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "b", 1, false),
        &workers(2),
        &[]
    )
    .admission
    .is_admit());
    // Unsampled: the memory rule does not hold anything up.
    s.memory = None;
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "b", 1, false),
        &workers(2),
        &[]
    )
    .admission
    .is_admit());
    // The facts come from the sample and the settings.
    let sample = HostSample {
        sampled_at: T0,
        total_memory: 24 * GIB,
        available_memory: 5 * GIB,
        sessions: vec![SessionMemory {
            session_id: "s".into(),
            pid: 1,
            rss_bytes: 450 * MIB,
        }],
        ..Default::default()
    };
    let f = memory_facts(&sample, &l).unwrap();
    assert_eq!((f.estimate, f.measured), (450 * MIB, true));
    let fixed = Limits {
        session_mb: Some(1000),
        ..Limits::default()
    };
    assert_eq!(memory_facts(&sample, &fixed).unwrap().estimate, 1000 * MIB);
    assert!(memory_facts(&HostSample::default(), &l).is_none());
}

#[test]
fn a_rate_limit_rejection_stops_everyone_and_a_warning_the_workers() {
    let l = Limits::default();
    let mut s = plenty(T0);
    s.rate = parse_rate_limit_event(
        "default",
        &json!({ "type": "rate_limit_event", "rate_limit_info": {
            "status": "rejected", "rateLimitType": "five_hour",
            "resetsAt": (T0 + 75 * MIN) / 1000 } }),
        T0 - 2 * MIN,
    );
    let v = decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["Claude refused a request 2 min ago on the 5-hour limit (it resets in 1 h 15 min)"]
    );
    // After the reset it no longer holds.
    s.now = T0 + 76 * MIN;
    assert!(
        decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[])
            .admission
            .is_admit()
    );
    // Without a reset time: five minutes.
    s.rate = Some(RateLimitNote {
        at: T0,
        account: "default".into(),
        status: "rejected".into(),
        limit: None,
        resets_at: None,
        pct: None,
        source: "hook",
    });
    s.now = T0 + 4 * MIN;
    let v = decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["Claude refused a request 4 min ago on a usage limit"]
    );
    s.now = T0 + 6 * MIN;
    assert!(
        decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[])
            .admission
            .is_admit()
    );
    // A warning about the 5-hour limit holds workers, not the lead.
    s.rate = parse_rate_limit_event(
        "default",
        &json!({ "type": "rate_limit_event", "rate_limit_info": {
            "status": "allowed_warning", "rateLimitType": "five_hour", "utilization": 0.9 } }),
        T0,
    );
    s.now = T0 + MIN;
    let v = decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["Claude warned 1 min ago that the 5-hour limit is near; only the lead starts for 5 minutes"]
    );
    assert!(
        decide(&l, &s, &req("/Users/me/app", "ceo", 0, true), &[], &[])
            .admission
            .is_admit()
    );
    // A weekly warning feeds the router, not admission.
    s.rate.as_mut().unwrap().limit = Some("seven_day".into());
    assert!(
        decide(&l, &s, &req("/Users/me/app", "b", 1, false), &[], &[])
            .admission
            .is_admit()
    );
}

#[test]
fn a_project_cap_and_a_spent_budget_hold_workers_of_that_project() {
    let l = Limits::default()
        .patched(&json!({ "projectCaps": { "/Users/me/app": 2 } }))
        .unwrap();
    let s = plenty(T0);
    let running = vec![
        run("a", "/Users/me/app", "frontend", false),
        run("b", "/Users/me/app/", "backend", false),
    ];
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 1, false),
        &running,
        &[],
    );
    assert_eq!(
        reasons(&v),
        ["2 role sessions run in app already (its limit is 2)"]
    );
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/site", "scout", 1, false),
        &running,
        &[]
    )
    .admission
    .is_admit());
    let mut s = plenty(T0);
    s.budget = Some((20.4, 20.0));
    let v = decide(&l, &s, &req("/Users/me/site", "scout", 1, false), &[], &[]);
    assert_eq!(
        reasons(&v),
        ["site's daily budget is spent ($20.40 of $20.00, estimated)"]
    );
    assert!(
        decide(&l, &s, &req("/Users/me/site", "ceo", 0, true), &[], &[])
            .admission
            .is_admit()
    );
    s.budget = Some((19.99, 20.0));
    assert!(
        decide(&l, &s, &req("/Users/me/site", "scout", 1, false), &[], &[])
            .admission
            .is_admit()
    );
}

#[test]
fn every_reason_that_holds_is_listed() {
    let l = Limits::default();
    let mut s = plenty(T0);
    s.five_hour = Some((90.0, None));
    s.budget = Some((30.0, 20.0));
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "b", 1, false),
        &workers(3),
        &[],
    );
    let r = reasons(&v);
    assert_eq!(r.len(), 3, "{r:?}");
    assert!(r[0].starts_with("the 5-hour usage window"));
    assert!(r[1].starts_with("3 role sessions run already"));
    assert!(r[2].starts_with("app's daily budget is spent"));
    assert!(!v.slot_bound);
}

fn waiting(project: &str, role: &str, priority: u8, lead: bool, at: i64) -> QueueEntry {
    QueueEntry {
        project: project.into(),
        role: role.into(),
        model: "sonnet".into(),
        priority,
        lead,
        team: None,
        account: None,
        assistant: None,
        admitted: false,
        reasons: vec!["3 role sessions run already (your limit is 3)".into()],
        waiting_since: Some(at),
        at,
        asks: 1,
        share_at: None,
        slot_bound: true,
        memory_bound: false,
    }
}

#[test]
fn a_worker_leaves_a_free_slot_to_a_higher_priority_waiter() {
    let l = Limits::default();
    let s = plenty(T0);
    let running = workers(2); // one slot left
    let ahead = vec![waiting("/Users/me/app", "reviewer", 0, false, T0 - 10_000)];
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 2, false),
        &running,
        &ahead,
    );
    assert_eq!(
        reasons(&v),
        ["reviewer in app (P0) waits for the same slot and goes first"]
    );
    // The waiter itself, asking again, is admitted.
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "reviewer", 0, false),
        &running,
        &ahead
    )
    .admission
    .is_admit());
    // Same priority does not yield; two slots for one waiter do not either.
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 0, false),
        &running,
        &ahead
    )
    .admission
    .is_admit());
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 2, false),
        &workers(1),
        &ahead
    )
    .admission
    .is_admit());
    // A waiter that stopped asking does not hold the slot.
    let stale = vec![waiting("/Users/me/app", "reviewer", 0, false, T0 - 2 * MIN)];
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 2, false),
        &running,
        &stale
    )
    .admission
    .is_admit());
    // A waiting lead goes ahead of any worker.
    let lead = vec![waiting("/Users/me/site", "ceo", 3, true, T0 - 1_000)];
    let v = decide(
        &l,
        &s,
        &req("/Users/me/app", "scout", 0, false),
        &running,
        &lead,
    );
    assert_eq!(
        reasons(&v),
        ["the lead of site waits for the same slot and goes first"]
    );
    // The lead never yields.
    assert!(decide(
        &l,
        &s,
        &req("/Users/me/app", "ceo", 0, true),
        &running,
        &ahead
    )
    .admission
    .is_admit());
}

// ─────────────────────────── several teams, one computer ──────────────────────

/// `role` of team `team`, in a project of its own.
fn ask_of(team: &str, role: &str, priority: u8) -> StartRequest {
    StartRequest {
        team: Some(team.into()),
        ..req(&format!("/Users/me/{team}"), role, priority, false)
    }
}

/// `n` workers of `team` that run.
fn run_of(team: &str, n: usize) -> Vec<RunningWorker> {
    (0..n)
        .map(|i| RunningWorker {
            team: Some(team.into()),
            ..run(
                &format!("{team}{i}"),
                &format!("/Users/me/{team}"),
                &format!("r{i}"),
                false,
            )
        })
        .collect()
}

/// It waits for a slot since `since`, and asked a moment ago.
fn waits(team: &str, role: &str, priority: u8, since: i64) -> QueueEntry {
    QueueEntry {
        team: Some(team.into()),
        at: T0 - 1_000,
        ..waiting(&format!("/Users/me/{team}"), role, priority, false, since)
    }
}

#[test]
fn between_teams_the_fewest_workers_go_first_then_the_longest_wait() {
    let l = Limits::default();
    let s = plenty(T0);
    // One slot left. "shop" runs two and asks for its most urgent work;
    // "blog" runs none: it goes first, whatever its priority.
    let queue = [waits("blog", "writer", 3, T0 - MIN)];
    let v = decide(
        &l,
        &s,
        &ask_of("shop", "dev", 0),
        &run_of("shop", 2),
        &queue,
    );
    assert_eq!(
        reasons(&v),
        ["writer in blog waits for the same slot and goes first: its team runs fewer role sessions"]
    );
    assert!(v.slot_bound, "it waits for the slot all the same");
    // …and the other way round it takes the slot, however long shop waits.
    let queue = [waits("shop", "dev", 0, T0 - 60 * MIN)];
    let first = decide(
        &l,
        &s,
        &ask_of("blog", "writer", 3),
        &run_of("shop", 2),
        &queue,
    );
    assert!(first.admission.is_admit(), "{first:?}");

    // As many each: the one that has waited longest.
    let mut both = run_of("shop", 1);
    both.extend(run_of("blog", 1));
    let queue = [
        waits("blog", "writer", 3, T0 - 5 * MIN),
        waits("shop", "dev", 0, T0 - 4 * MIN),
    ];
    let v = decide(&l, &s, &ask_of("shop", "dev", 0), &both, &queue);
    assert_eq!(
        reasons(&v),
        ["writer in blog waits for the same slot and goes first: its team has waited longer"]
    );
    assert!(
        decide(&l, &s, &ask_of("blog", "writer", 3), &both, &queue)
            .admission
            .is_admit(),
        "one of the two always starts"
    );

    // Priorities count inside a team: its own more urgent work goes first.
    let queue = [
        waits("blog", "writer", 1, T0 - 5 * MIN),
        waits("blog", "editor", 2, T0 - 9 * MIN),
    ];
    let v = decide(&l, &s, &ask_of("blog", "editor", 2), &both, &queue);
    assert_eq!(
        reasons(&v),
        ["writer in blog (P1) waits for the same slot and goes first"]
    );

    // Two slots for three teams: the first two of the order start, and the
    // third hears who goes before it.
    let one = run_of("shop", 1);
    let queue = [
        waits("shop", "dev", 0, T0 - 30 * MIN),
        waits("blog", "writer", 3, T0 - 2 * MIN),
        waits("docs", "writer", 3, T0 - MIN),
    ];
    let start = |team: &str, role: &str, p| decide(&l, &s, &ask_of(team, role, p), &one, &queue);
    assert!(start("blog", "writer", 3).admission.is_admit());
    assert!(start("docs", "writer", 3).admission.is_admit());
    assert_eq!(
        reasons(&start("shop", "dev", 0)),
        [
            "2 role sessions wait for the same slots and go before it (writer in blog first: its \
             team runs fewer role sessions)"
        ]
    );

    // A role of another computer's team has its own share, whatever its
    // project's folder; one without a team goes by its project.
    let away = RunningWorker {
        team: Some("mch_1/tm_1".into()),
        ..run("x", "/Users/me/shop", "tester", false)
    };
    assert_eq!(workers_of(&[away])["mch_1/tm_1"], 1);
    let bare = workers_of(&[run("y", "/Users/me/shop/", "tester", false)]);
    assert_eq!(bare[&paths::path_key("/Users/me/shop")], 1);
}

#[test]
fn a_place_goes_to_another_team_that_waits_for_it() {
    let mut running = run_of("shop", 3);
    let place = |idle: bool, running: &[RunningWorker], queue: &[QueueEntry]| {
        let place = if idle { Place::Idle } else { Place::Between };
        place_for("shop", place, running, queue, T0).map(|w| w.role.clone())
    };
    // Nothing to do: whoever of another team waits, from its first minute.
    let blog = |min: i64| vec![waits("blog", "writer", 3, T0 - min * MIN)];
    assert_eq!(place(true, &running, &blog(0)).as_deref(), Some("writer"));
    // Between two tasks: only one that has waited ten minutes.
    assert_eq!(place(false, &running, &blog(9)), None);
    assert_eq!(place(false, &running, &blog(10)).as_deref(), Some("writer"));
    // Its own team's roles take no place from it.
    let own = [waits("shop", "tester", 0, T0 - 60 * MIN)];
    assert_eq!(place(true, &running, &own), None);
    assert_eq!(place(false, &running, &own), None);
    // One each and a third place: two to one is as even as three get.
    running.truncate(2);
    running.extend(run_of("blog", 1));
    assert_eq!(place(false, &running, &blog(60)), None);
    // Two teams, one place: they take turns.
    let one = run_of("shop", 1);
    assert_eq!(place(false, &one, &blog(10)).as_deref(), Some("writer"));
    // One that waits for something else, or stopped asking, takes none.
    let mut held = blog(60);
    held[0].slot_bound = false;
    assert_eq!(place(true, &one, &held), None);
    let mut gone = blog(60);
    gone[0].at = T0 - 2 * MIN;
    assert_eq!(place(true, &one, &gone), None);

    // One place at a time: the next only once the one who waits has asked
    // again, and the last place shows.
    let mut q = Queue::default();
    let wait = Verdict {
        admission: Admission::Wait {
            reasons: vec!["x".into()],
        },
        slot_bound: true,
        memory_bound: false,
    };
    let running = run_of("shop", 3);
    q.remember(&ask_of("blog", "writer", 3), "default", &wait, T0);
    let give = |q: &mut Queue, at: i64| q.give_back("shop", Place::Idle, &running, at);
    assert_eq!(give(&mut q, T0 + 1).as_deref(), Some("writer in blog"));
    assert_eq!(give(&mut q, T0 + 2), None);
    assert_eq!(give(&mut q, T0 + 20_000), None, "it has not asked since");
    q.remember(&ask_of("blog", "writer", 3), "default", &wait, T0 + 21_000);
    assert_eq!(give(&mut q, T0 + 22_000).as_deref(), Some("writer in blog"));
    // It asks no more (paused, stopped): it leaves the queue. Another
    // computer's team is not this pass's to know.
    q.remember(&ask_of("mch_1/tm_1", "tester", 3), "default", &wait, T0);
    q.only_wait(&["blog".into(), "shop".into()], &[ask_of("shop", "dev", 0)]);
    let left: Vec<String> = q.entries().into_iter().filter_map(|e| e.team).collect();
    assert_eq!(left, ["mch_1/tm_1"]);
}

#[test]
fn a_lead_with_nothing_to_do_makes_room_only_for_what_waits_for_memory() {
    let l = Limits::default();
    let tight = Signals {
        memory: Some(MemoryFacts {
            available: 2 * GIB + 100 * MIB,
            reserve: 2 * GIB,
            estimate: 600 * MIB,
            measured: false,
        }),
        ..plenty(T0)
    };
    let lead = RunningWorker {
        lead: true,
        ..run_of("shop", 1).remove(0)
    };
    let mut q = Queue::default();
    let ask = |q: &mut Queue, s: &Signals, team: &str, running: &[RunningWorker]| {
        let r = ask_of(team, "dev", 1);
        let v = decide(&l, s, &r, running, &q.entries());
        q.remember(&r, "default", &v, T0);
        v.memory_bound
    };
    // Its own team's worker waits for the memory it takes: with room for one
    // session alone, the two take turns.
    let only = [lead];
    assert!(ask(&mut q, &tight, "shop", &only));
    let place = |place, running: &[RunningWorker], q: &Queue| {
        place_for("shop", place, running, &q.entries(), T0).map(|w| w.project.clone())
    };
    assert_eq!(
        place(Place::Lead, &only, &q).as_deref(),
        Some("/Users/me/shop")
    );
    // …and the worker, done, makes room for its lead.
    let r = StartRequest {
        lead: true,
        ..ask_of("shop", "ceo", 0)
    };
    let mut q = Queue::default();
    let worker = run_of("shop", 1);
    let v = decide(&l, &tight, &r, &worker, &[]);
    assert!(v.memory_bound && v.slot_bound, "{v:?}");
    q.remember(&r, "default", &v, T0);
    assert!(place(Place::Idle, &worker, &q).is_some());
    assert!(place(Place::Between, &worker, &q).is_none(), "not at once");
    // What waits for your cap gains nothing by a lead that stops.
    let mut q = Queue::default();
    assert!(!ask(&mut q, &plenty(T0), "blog", &run_of("shop", 3)));
    assert!(q.entries()[0].slot_bound);
    assert!(place(Place::Lead, &only, &q).is_none());
    // Nor does what waits for the cap and memory both.
    let mut q = Queue::default();
    assert!(!ask(&mut q, &tight, "blog", &run_of("shop", 3)));
    assert!(q.entries()[0].slot_bound);
}

/// A team of the simulation below: how many workers it has, how long a task
/// takes each, and how long after its last one the next is there.
#[derive(Clone, Copy)]
struct SimTeam {
    name: &'static str,
    workers: usize,
    task: i64,
    gap: i64,
}

/// What a worker of the simulation does.
#[derive(Clone, Copy, PartialEq)]
enum SimWorker {
    /// No session; its next task is there from then on.
    Down(i64),
    Works(i64),
    /// Between two tasks since, the next there from then on.
    Idle(i64, i64),
}

/// `teams` on one computer with `cap` places for twelve hours, driven as the
/// loop drives them (`launcher::tick`): how long each was without any
/// session while it had work, at the longest, and the hours its workers
/// worked.
fn share(cap: usize, teams: &[SimTeam]) -> HashMap<&'static str, (i64, f64)> {
    const STEP: i64 = 5_000;
    let limits = Limits {
        user_cap: cap,
        ..Limits::default()
    };
    let mut queue = Queue::default();
    let mut workers: Vec<(SimTeam, usize, SimWorker)> = teams
        .iter()
        .flat_map(|t| (0..t.workers).map(|i| (*t, i, SimWorker::Down(T0))))
        .collect();
    let mut dry: HashMap<&str, i64> = teams.iter().map(|t| (t.name, T0)).collect();
    let mut out: HashMap<&'static str, (i64, f64)> =
        teams.iter().map(|t| (t.name, (0, 0.0))).collect();
    let up = |workers: &[(SimTeam, usize, SimWorker)]| -> Vec<RunningWorker> {
        workers
            .iter()
            .filter(|(_, _, w)| !matches!(w, SimWorker::Down(_)))
            .map(|(t, i, _)| RunningWorker {
                role: format!("r{i}"),
                session_id: format!("{}{i}", t.name),
                ..run_of(t.name, 1).remove(0)
            })
            .collect()
    };
    let mut now = T0;
    while now < T0 + 12 * 60 * MIN {
        now += STEP;
        for i in 0..workers.len() {
            let (t, _, w) = workers[i];
            if let SimWorker::Works(until) = w {
                if until <= now {
                    workers[i].2 = SimWorker::Idle(now, now + t.gap);
                }
            }
            let SimWorker::Idle(since, next) = workers[i].2 else {
                continue;
            };
            let running = up(&workers);
            let idle = next > now;
            let place = if idle { Place::Idle } else { Place::Between };
            queue.note_shares(&running, now);
            let gives = (!idle || now - since >= GIVE_BACK_AFTER_MS)
                && queue.give_back(t.name, place, &running, now).is_some();
            if gives {
                workers[i].2 = SimWorker::Down(next);
            } else if !idle {
                workers[i].2 = SimWorker::Works(now + t.task);
            }
        }
        let mut asks: Vec<(usize, StartRequest)> = workers
            .iter()
            .enumerate()
            .filter(|(_, (_, _, w))| matches!(w, SimWorker::Down(next) if *next <= now))
            .map(|(k, (t, i, _))| (k, ask_of(t.name, &format!("r{i}"), (i % 3) as u8)))
            .collect();
        let names: Vec<String> = teams.iter().map(|t| t.name.to_string()).collect();
        let all: Vec<StartRequest> = asks.iter().map(|(_, a)| a.clone()).collect();
        queue.only_wait(&names, &all);
        while !asks.is_empty() {
            let running = up(&workers);
            queue.note_shares(&running, now);
            let left: Vec<StartRequest> = asks.iter().map(|(_, a)| a.clone()).collect();
            let next = first_ask(&left, &running, &queue.entries(), now).expect("one asks");
            let (k, ask) = asks.remove(next);
            let v = decide(&limits, &plenty(now), &ask, &running, &queue.entries());
            queue.remember(&ask, "default", &v, now);
            if v.admission.is_admit() {
                workers[k].2 = SimWorker::Works(now + workers[k].0.task);
            } else {
                assert_eq!(running.len(), cap, "a place stays free: {:?}", reasons(&v));
            }
        }
        let running = up(&workers);
        assert!(running.len() <= cap, "over your cap");
        for t in teams {
            let of = |f: fn(&SimWorker, i64) -> bool| {
                workers
                    .iter()
                    .filter(|(x, _, w)| x.name == t.name && f(w, now))
                    .count()
            };
            let works = of(|w, _| matches!(w, SimWorker::Works(_)));
            let wants = of(|w, now| matches!(w, SimWorker::Down(next) if *next <= now));
            let seen = out.get_mut(t.name).expect("its team");
            seen.1 += (works as f64) * (STEP as f64) / (60.0 * MIN as f64);
            if works > 0 || wants == 0 {
                dry.insert(t.name, now);
            } else {
                seen.0 = seen.0.max(now - dry[t.name]);
            }
        }
    }
    out
}

#[test]
fn no_team_starves_on_a_shared_computer() {
    let team = |name, workers, task: i64, gap: i64| SimTeam {
        name,
        workers,
        task: task * MIN,
        gap: gap * MIN,
    };
    // A big team, a small one and one with a task now and then; the big one
    // is first in the list and never out of work.
    let teams = [
        team("shop", 5, 20, 0),
        team("blog", 2, 12, 0),
        team("docs", 1, 8, 25),
    ];
    // Three places: one waits for the end of a task at the most, and the
    // ten minutes before a team gives a place up between two tasks.
    let three = share(3, &teams);
    for (name, (dry, _)) in &three {
        assert!(*dry <= 32 * MIN, "{name} went {} min without", dry / MIN);
    }
    assert!(three["blog"].1 >= 11.0, "one place all day: {three:?}");
    assert!(three["shop"].1 >= 11.0, "{three:?}");
    // One place: they take turns, each for the ten minutes or its task.
    let one = share(1, &teams);
    for (name, (dry, hours)) in &one {
        assert!(*dry <= 52 * MIN, "{name} went {} min without", dry / MIN);
        assert!(*hours > 1.0, "{name} worked {hours:.1} h");
    }
    // Alone it has the computer to itself, as before.
    let alone = share(3, &teams[..1]);
    assert_eq!(alone["shop"].0, 0);
    assert!((alone["shop"].1 - 36.0).abs() < 0.1, "{alone:?}");
}

#[test]
fn one_team_alone_shares_its_places_as_before() {
    // What a worker left a free slot to before teams shared a computer.
    let old = |req: &StartRequest, waiting: &[QueueEntry]| -> usize {
        waiting
            .iter()
            .filter(|w| !w.admitted && w.slot_bound && T0 - w.at <= YIELD_TTL_MS)
            .filter(|w| w.role != req.role && (w.lead || w.priority < req.priority))
            .count()
    };
    // Every mix of a few numbers that a small generator gives.
    let mut seed = 7u64;
    let mut roll = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % n
    };
    let limits = Limits::default();
    for case in 0..2_000 {
        let running = run_of("shop", roll(3) as usize);
        let queue: Vec<QueueEntry> = (0..roll(6))
            .map(|i| QueueEntry {
                lead: roll(8) == 0,
                admitted: roll(6) == 0,
                slot_bound: roll(4) != 0,
                at: T0 - (roll(120) as i64) * 1_000,
                ..waits("shop", &format!("w{i}"), roll(4) as u8, T0 - 200_000)
            })
            .collect();
        let asks = ask_of("shop", &format!("w{}", roll(7)), roll(4) as u8);
        let v = decide(&limits, &plenty(T0), &asks, &running, &queue);
        let ahead = old(&asks, &queue);
        let free = limits.user_cap - running.len();
        assert_eq!(
            v.admission.is_admit(),
            ahead == 0 || ahead < free,
            "case {case}: {asks:?} {queue:?}"
        );
    }
}

#[test]
fn the_queue_keeps_the_last_decision_and_forgets_stale_ones() {
    let mut q = Queue::default();
    let wait = Verdict {
        admission: Admission::Wait {
            reasons: vec!["x".into()],
        },
        slot_bound: true,
        memory_bound: false,
    };
    let admit = Verdict {
        admission: Admission::Admit,
        slot_bound: false,
        memory_bound: false,
    };
    let r = req("/Users/me/app", "backend", 1, false);
    q.remember(&r, "default", &wait, T0);
    q.remember(&r, "default", &wait, T0 + MIN);
    let e = &q.entries()[0];
    assert_eq!((e.asks, e.waiting_since, e.at), (2, Some(T0), T0 + MIN));
    assert!(!e.admitted && e.slot_bound);
    // Another role waits too; waiting entries sort first, longest first.
    q.remember(
        &req("/Users/me/app", "scout", 2, false),
        "default",
        &wait,
        T0 + 2 * MIN,
    );
    q.remember(&r, "default", &admit, T0 + 3 * MIN);
    let entries = q.entries();
    assert_eq!(entries[0].role, "scout");
    assert!(entries[1].admitted && entries[1].reasons.is_empty());
    assert_eq!(entries[1].waiting_since, None);
    // A started entry shows two minutes, a waiting one ten.
    q.forget_stale(T0 + 3 * MIN + STARTED_TTL_MS + 1, |_| None);
    assert_eq!(q.entries().len(), 1);
    q.forget_stale(T0 + 2 * MIN + WAIT_TTL_MS + 1, |_| None);
    assert!(q.entries().is_empty());
    // Role sessions: registered with what they had spent, gone when ended.
    let sid = "11111111-2222-3333-4444-555555555555";
    q.note_running(
        &[
            run(sid, "/Users/me/app", "backend", false),
            run("nope", "/p", "r", false),
        ],
        T0,
        |_| Some(1.25),
    );
    let roles = q.roles();
    assert_eq!(roles.len(), 1, "an id that is not a session id is not kept");
    assert_eq!(roles[0].baseline_usd, Some(1.25));
    q.forget_stale(T0 + 30_000, |_| Some(false));
    assert_eq!(q.roles().len(), 1, "ended a moment ago: kept a minute");
    q.forget_stale(T0 + 2 * MIN, |_| Some(false));
    assert!(q.roles().is_empty());
}

#[test]
fn labels_read_naturally() {
    assert_eq!(bytes_label(GIB + GIB / 10), "1.1 GB");
    assert_eq!(bytes_label(600 * MIB), "600 MB");
    assert_eq!(span_label(10_000), "less than a minute");
    assert_eq!(span_label(4 * MIN), "4 min");
    assert_eq!(span_label(60 * MIN), "1 h");
    assert_eq!(span_label(65 * MIN), "1 h 5 min");
    assert_eq!(project_name("/Users/me/mother-claude/"), "mother-claude");
    assert_eq!(project_name("C:\\dev\\app"), "app");
    assert_eq!(limit_label(Some("seven_day_opus")), "the Opus weekly limit");
}

// ─────────────────────────── the Phase 3 exit criterion ───────────────────────

struct SimTask {
    id: &'static str,
    role: &'static str,
    class: TaskClass,
    priority: u8,
    minutes: i64,
    /// Gates it fails before it passes.
    gate_failures: u8,
    escalation: u8,
    done: bool,
}

/// 12 tasks across 4 roles (a lead and three workers), one session per
/// role, your cap at 2 so it binds; the 5-hour window climbs with the work
/// and starts over after five hours; Claude rejects a request once and warns
/// once. At every decision: never more workers than your cap, no worker
/// admitted at or above 85 % of the window, nothing at or above 95 %, and
/// nothing while a rejection holds. Two failed gates escalate a task with
/// the reason recorded, and the router then routes it a step up.
#[test]
fn phase_3_exit_criterion_a_synthetic_load_of_12_tasks_across_4_roles() {
    const PROJECT: &str = "/Users/me/mother-claude";
    let limits = Limits {
        user_cap: 2,
        ..Limits::default()
    };
    let policy = Policy::default();
    let mut learned = Learned::default();
    let mut tasks: Vec<SimTask> = [
        ("p1", "ceo", TaskClass::Plan, 0, 30, 0),
        ("p2", "ceo", TaskClass::Review, 0, 25, 0),
        ("p3", "ceo", TaskClass::Review, 1, 20, 0),
        ("f1", "frontend", TaskClass::Implement, 1, 40, 0),
        ("f2", "frontend", TaskClass::Test, 2, 25, 0),
        ("f3", "frontend", TaskClass::Fix, 1, 20, 0),
        ("b1", "backend", TaskClass::Implement, 1, 35, 0),
        ("b2", "backend", TaskClass::Implement, 0, 30, 2),
        ("b3", "backend", TaskClass::Test, 2, 20, 0),
        ("s1", "scout", TaskClass::Search, 2, 15, 0),
        ("s2", "scout", TaskClass::Summarize, 3, 15, 0),
        ("s3", "scout", TaskClass::Search, 2, 10, 0),
    ]
    .into_iter()
    .map(
        |(id, role, class, priority, minutes, gate_failures)| SimTask {
            id,
            role,
            class,
            priority,
            minutes,
            gate_failures,
            escalation: 0,
            done: false,
        },
    )
    .collect();
    assert_eq!(tasks.len(), 12);
    let roles = ["ceo", "frontend", "backend", "scout"];

    // (task index, the session, its end)
    let mut running: Vec<(usize, RunningWorker, i64)> = Vec::new();
    let mut queue = Queue::default();
    let mut five_hour = 50.0_f64;
    let mut resets_at = T0 + 150 * MIN;
    let mut rate: Option<RateLimitNote> = None;
    let mut max_workers = 0;
    let mut waits_on = std::collections::BTreeSet::new();
    let mut escalation_reason = None;
    let mut escalated_route = None;
    let mut session_seq = 0;
    let (mut rejected_sent, mut warned) = (false, false);

    for step in 0..900 {
        let now = T0 + step * MIN;
        // The window climbs with the work, and starts over.
        let workers_now = running.iter().filter(|(_, w, _)| !w.lead).count();
        let leads_now = running.len() - workers_now;
        five_hour += 0.45 * workers_now as f64 + 0.1 * leads_now as f64;
        if now >= resets_at {
            five_hour = 5.0;
            resets_at += 300 * MIN;
        }
        // Tasks end: a failed gate sends the task back; two escalate it.
        let (ended, still): (Vec<_>, Vec<_>) =
            running.drain(..).partition(|(_, _, end)| *end <= now);
        running = still;
        for (i, w, _) in ended {
            let t = &mut tasks[i];
            let failed_gate = t.gate_failures > 0;
            let outcome = TaskOutcome {
                task_id: t.id.into(),
                project: PROJECT.into(),
                role: Some(t.role.into()),
                class: Some(t.class),
                choice: ModelChoice::new(&w.model, None),
                session_id: Some(w.session_id.clone()),
                started_at: now - t.minutes * MIN,
                ended_at: now,
                handed_in_at: None,
                without: Vec::new(),
                result: if failed_gate {
                    TaskResult::Failed
                } else {
                    TaskResult::Done
                },
                gate_passed: Some(!failed_gate),
                escalations: t.escalation,
                review_round: None,
                assistant: None,
            };
            if let Some(why) = learned.note(&outcome, &policy, now) {
                escalation_reason = Some((t.id, why));
            }
            if failed_gate {
                t.gate_failures -= 1;
                t.escalation = learned.task_steps(t.id, &policy);
            } else {
                t.done = true;
            }
        }

        // The teams side: each idle role asks for its most urgent task,
        // the most urgent role first.
        let mut asks: Vec<usize> = roles
            .iter()
            .filter(|r| !running.iter().any(|(_, w, _)| w.role == **r))
            .filter_map(|r| {
                tasks
                    .iter()
                    .enumerate()
                    .filter(|(i, t)| {
                        t.role == *r && !t.done && !running.iter().any(|(j, _, _)| j == i)
                    })
                    .min_by_key(|(_, t)| t.priority)
                    .map(|(i, _)| i)
            })
            .collect();
        asks.sort_by_key(|i| (tasks[*i].role != "ceo", tasks[*i].priority));
        // Claude rejects a request once (10 minutes) and later warns once,
        // each the first time a worker asks after a point in the run.
        let worker_asks = asks.iter().any(|i| tasks[*i].role != "ceo");
        if step >= 20 && !rejected_sent && worker_asks {
            rejected_sent = true;
            rate = parse_rate_limit_event(
                "default",
                &json!({ "type": "rate_limit_event", "rate_limit_info": {
                    "status": "rejected", "rateLimitType": "five_hour",
                    "resetsAt": (now + 10 * MIN) / 1000 } }),
                now,
            );
        }
        if step >= 200 && !warned && worker_asks {
            warned = true;
            rate = parse_rate_limit_event(
                "default",
                &json!({ "type": "rate_limit_event", "rate_limit_info": {
                    "status": "allowed_warning", "rateLimitType": "five_hour" } }),
                now,
            );
        }
        for i in asks {
            let t = &tasks[i];
            let lead = t.role == "ceo";
            let facts = TaskFacts {
                project: PROJECT.into(),
                role: Some(t.role.into()),
                class: Some(t.class),
                escalation: t.escalation,
                priority: t.priority,
                ..Default::default()
            };
            let route = router::decide_route(&policy, &limits, &RouteSignals::default(), &facts);
            let mut r = req(PROJECT, t.role, t.priority, lead);
            r.model = route.choice.model.clone();
            let signals = Signals {
                now,
                five_hour: Some((five_hour, Some(resets_at))),
                rate: rate.clone(),
                ..plenty(now)
            };
            let current: Vec<RunningWorker> = running.iter().map(|(_, w, _)| w.clone()).collect();
            let v = decide(&limits, &signals, &r, &current, &queue.entries());
            queue.remember(&r, "default", &v, now);
            match &v.admission {
                Admission::Admit => {
                    let workers = current.iter().filter(|w| !w.lead).count();
                    let held = rate.as_ref().is_some_and(|n| rejection_holds(n, now));
                    assert!(
                        !held,
                        "step {step}: admitted {} while a rejection holds",
                        t.id
                    );
                    assert!(
                        five_hour < limits.stop_pct,
                        "step {step}: {} at {five_hour} %",
                        t.id
                    );
                    if !lead {
                        assert!(
                            five_hour < limits.lead_only_pct,
                            "step {step}: worker {} admitted at {five_hour:.1} %",
                            t.id
                        );
                        assert!(workers < limits.user_cap, "step {step}: over your cap");
                    }
                    if t.escalation > 0 {
                        escalated_route = Some(route.clone());
                    }
                    session_seq += 1;
                    let w = RunningWorker {
                        session_id: format!("00000000-0000-4000-8000-{session_seq:012}"),
                        project: PROJECT.into(),
                        role: t.role.into(),
                        model: route.choice.model,
                        lead,
                        for_machine: None,
                        team: None,
                    };
                    running.push((i, w, now + t.minutes * MIN));
                }
                Admission::Wait { reasons } => {
                    for reason in reasons {
                        let kind = if reason.starts_with("Claude refused") {
                            "rejected"
                        } else if reason.starts_with("Claude warned") {
                            "warning"
                        } else if reason.contains("your limit") {
                            "cap"
                        } else if reason.contains("nothing starts") {
                            "stop"
                        } else if reason.contains("only the lead starts") {
                            "lead-only"
                        } else {
                            "other"
                        };
                        waits_on.insert(kind);
                    }
                }
            }
        }
        let workers = running.iter().filter(|(_, w, _)| !w.lead).count();
        assert!(workers <= limits.user_cap, "step {step}: {workers} workers");
        max_workers = max_workers.max(workers);
        if tasks.iter().all(|t| t.done) && running.is_empty() {
            break;
        }
    }

    assert!(tasks.iter().all(|t| t.done), "every task completed");
    assert_eq!(
        max_workers, limits.user_cap,
        "the cap was reached, never passed"
    );
    for kind in ["cap", "lead-only", "stop", "rejected", "warning"] {
        assert!(
            waits_on.contains(kind),
            "a request waited on {kind}: {waits_on:?}"
        );
    }
    assert!(!waits_on.contains("other"), "{waits_on:?}");
    // Two failed gates escalated b2, with the reason recorded…
    assert_eq!(
        escalation_reason,
        Some(("b2", "2 failed gates: escalated to 1 step".to_string()))
    );
    let note = learned
        .notes()
        .into_iter()
        .find(|n| n.direction == "up")
        .expect("an escalation note");
    assert_eq!((note.task_id.as_str(), note.steps), ("b2", 1));
    // …and the router sent it a step up the ladder, saying so.
    let route = escalated_route.expect("the escalated task ran again");
    assert_eq!(route.choice, ModelChoice::new("sonnet", Some("high")));
    assert_eq!(route.reason, "escalated 1 step from Sonnet · medium");
}

// ─────────────────────────── the contract, end to end ─────────────────────────

fn state() -> AppState {
    crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-capacity-no-home")),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    )
}

fn five_hour_at(st: &AppState, pct: f64) {
    let now = now_ms();
    st.usage.set_data_for_test(UsageData {
        windows: vec![
            PlanWindow {
                key: "five_hour".into(),
                label: "Current session".into(),
                pct,
                resets_at: Some(now + 60 * MIN),
                severity: None,
            },
            PlanWindow {
                key: "seven_day_opus".into(),
                label: "Opus weekly".into(),
                pct: 90.0,
                resets_at: Some(now + 3 * 24 * 60 * MIN),
                severity: None,
            },
        ],
        extra_usage: None,
        fetched_at: now,
        source: PlanUsageSource::Live,
    });
}

#[test]
fn the_contract_reads_the_real_signals_and_remembers_why() {
    let st = state();
    let now = now_ms();
    st.scheduler.host.set(HostSample {
        sampled_at: now,
        total_memory: 24 * GIB,
        available_memory: 16 * GIB,
        cpus: 12,
        ..Default::default()
    });
    five_hour_at(&st, 91.0);
    let worker = req("/Users/me/app", "backend", 1, false);
    match admit(&st, &worker, &[]) {
        Admission::Wait { reasons } => {
            assert!(
                reasons[0].starts_with("the 5-hour usage window is at 91 % (at 85 % or more"),
                "{reasons:?}"
            )
        }
        Admission::Admit => panic!("a worker above 85 %"),
    }
    assert!(admit(&st, &req("/Users/me/app", "ceo", 0, true), &[]).is_admit());
    let q = lock(&st.scheduler.queue).entries();
    assert_eq!(q.len(), 2);
    assert_eq!(q[0].role, "backend");
    assert_eq!(q[0].account.as_deref(), Some("default"));
    assert!(q[1].admitted);

    // An owned session's rejection stops even the lead.
    five_hour_at(&st, 10.0);
    note_rate_limit_event(
        &st,
        "default",
        &json!({ "type": "rate_limit_event", "rate_limit_info": {
            "status": "rejected", "rateLimitType": "seven_day",
            "resetsAt": (now + 30 * MIN) / 1000 } }),
    );
    match admit(&st, &req("/Users/me/app", "ceo", 0, true), &[]) {
        Admission::Wait { reasons } => {
            assert!(reasons[0].contains("on the weekly limit"), "{reasons:?}")
        }
        Admission::Admit => panic!("admitted during a rejection"),
    }

    // The router reads the Opus weekly window (90 %): plan work on Sonnet.
    let d = router::choose(
        &st,
        &TaskFacts {
            project: "/Users/me/app".into(),
            class: Some(TaskClass::Plan),
            ..Default::default()
        },
    );
    assert_eq!(d.choice, ModelChoice::new("sonnet", Some("high")));
    assert!(
        d.reason.starts_with("the Opus weekly window is at 90 %"),
        "{}",
        d.reason
    );
    assert_eq!(lock(&st.scheduler.routes).len(), 1, "kept for the page");
    assert_eq!(
        router::fallback_for(&st, &ModelChoice::new("opus", None)),
        Some("sonnet".into())
    );
}

#[test]
fn recorded_outcomes_escalate_through_the_contract() {
    // No runtime: the usage join runs inline (the task names no session).
    let st = state();
    let of = |task: &str, result, gate| TaskOutcome {
        task_id: task.into(),
        project: "/Users/me/app".into(),
        role: Some("backend".into()),
        class: Some(TaskClass::Fix),
        choice: ModelChoice::new("sonnet", Some("medium")),
        session_id: None,
        started_at: 1_000,
        ended_at: 2_000,
        handed_in_at: None,
        without: Vec::new(),
        result,
        gate_passed: gate,
        escalations: 0,
        review_round: None,
        assistant: None,
    };
    let outcome = |result, gate| of("task-7", result, gate);
    crate::orchestration::metrics::record_outcome(&st, &outcome(TaskResult::Failed, Some(false)));
    assert_eq!(router::escalation_for(&st, "task-7"), 0);
    crate::orchestration::metrics::record_outcome(&st, &outcome(TaskResult::Failed, Some(false)));
    assert_eq!(router::escalation_for(&st, "task-7"), 1);
    let records = st.scheduler.outcomes.all();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[1].escalation.as_deref(),
        Some("2 failed gates: escalated to 1 step")
    );
    assert!(records[1].joined);
    assert_eq!(
        records[1].note.as_deref(),
        Some("no session named, so no usage")
    );
    assert_eq!(records[1].account.as_deref(), Some("default"));
    // Other fix tasks in the project start as the policy says, …
    let another = || {
        let facts = TaskFacts {
            project: "/Users/me/app".into(),
            class: Some(TaskClass::Fix),
            ..Default::default()
        };
        router::choose(&st, &facts)
    };
    assert_eq!(
        another().choice,
        ModelChoice::new("sonnet", Some("medium")),
        "one hard task"
    );
    // … until a second one escalates: a step up then, and they say why.
    for _ in 0..2 {
        let failed = of("task-8", TaskResult::Failed, Some(false));
        crate::orchestration::metrics::record_outcome(&st, &failed);
    }
    let d = another();
    assert_eq!(d.choice, ModelChoice::new("sonnet", Some("high")));
    assert!(
        d.reason
            .starts_with("fix tasks in this project escalated recently"),
        "{}",
        d.reason
    );
}

#[test]
fn a_role_session_reported_early_gets_its_cost_baseline_from_the_loop() {
    use crate::orchestration::budget::{SessionSpend, Spend};
    let st = state();
    let sid = "11111111-2222-3333-4444-555555555555";
    let now = now_ms();
    // Reported before the snapshot knew the session: no baseline yet.
    let _ = admit(
        &st,
        &req("/Users/me/app", "scout", 2, false),
        &[run(sid, "/Users/me/app", "backend", false)],
    );
    assert_eq!(lock(&st.scheduler.queue).roles()[0].baseline_usd, None);
    // A resumed session that had spent $2 before: the loop takes that as
    // its baseline.
    let at = |cost| SessionSpend {
        cwd: "/Users/me/app".into(),
        account: "default".into(),
        cost_today: cost,
        cost_usd: cost,
        live: true,
    };
    let mut spend = Spend::default();
    spend.insert(sid, at(2.0));
    st.scheduler.set_spend(spend.clone());
    forget_stale(&st, now);
    assert_eq!(lock(&st.scheduler.queue).roles()[0].baseline_usd, Some(2.0));
    // It spends $1.50 more: its $5 session budget counts only that.
    spend.insert(sid, at(3.5));
    st.scheduler.set_spend(spend);
    let states = crate::orchestration::budget::states(&st);
    let s = states
        .iter()
        .find(|s| s.scope == "session")
        .expect("a session budget");
    assert_eq!((s.spent_usd, s.limit_usd, s.level), (1.5, 5.0, "ok"));
    assert!(
        !s.applies,
        "not known to pay per token: shown, not enforced"
    );
    // A task reported now starts from the session's cost.
    crate::orchestration::metrics::task_started(&st, "t-9", "/Users/me/app", Some("backend"), sid);
    assert_eq!(lock(&st.scheduler.tasks)["t-9"].baseline_usd, Some(3.5));
}
