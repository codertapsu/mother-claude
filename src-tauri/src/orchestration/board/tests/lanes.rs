//! Runs of a team's checks on several computers (docs/TEAMS.md "Checks on
//! other computers"): a lane for each, one commit, the first step that does
//! not pass ending the run.

use super::*;
use crate::orchestration::computers::CheckComputer;
use crate::orchestration::templates::Check;

const PC: &str = "0123456789abcdef0123456789abcdef";
const COMMIT: &str = "1111111111111111111111111111111111111111";

/// The gate and `lint` here, `windows` and `e2e` on DESKTOP-PC, for
/// impl-a's tasks, which its team reviews in one stage.
fn rule() -> ReviewRule {
    let mut rule = staged(&[("check", "checker")]);
    let mut gate = GateRule::gate("npm test", &["impl-a"]);
    for (id, cmd) in [
        ("lint", "npm run lint"),
        ("windows", "npm test"),
        ("e2e", "npm run e2e"),
    ] {
        gate.checks.push(Check {
            id: id.into(),
            cmd: cmd.into(),
            ..Default::default()
        });
        if id != "lint" {
            let on = CheckComputer {
                machine: Some(PC.into()),
                name: "DESKTOP-PC".into(),
                ..Default::default()
            };
            gate.computers.insert(id.into(), on);
        }
    }
    rule.gate = Some(gate);
    rule
}

/// Task 1, finished: its run waits.
fn finished(rule: &ReviewRule) -> Board {
    let mut b = Board::default();
    b.create(draft("Login", "impl-a"), &lead(), &crew(), 1)
        .unwrap();
    let a = worker("s-impl-a", "impl-a");
    b.claim(1, &a, &crew(), 2).unwrap();
    let c = b
        .finish_with(1, report(&[]), Outcome::Done, rule, &a, 3)
        .unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Review, ChangeKind::GateQueued]);
    b
}

fn ended(check: &str, state: GateState) -> GateStep {
    GateStep {
        state,
        exit: Some(i32::from(state != GateState::Passed)),
        tail: format!("{check} says so"),
        ..GateStep::new(check, "")
    }
}

fn run(b: &Board) -> &GateRun {
    b.get(1).unwrap().gate.as_ref().unwrap()
}

fn states(b: &Board) -> Vec<&'static str> {
    run(b).steps.iter().map(|s| s.state.as_str()).collect()
}

const OF: GateOf = GateOf::Task(1);

fn task(news: Option<GateNews>) -> Change {
    match news {
        Some(GateNews::Task(c)) => *c,
        other => panic!("{other:?}"),
    }
}

#[test]
fn each_computer_runs_its_steps_in_turn_beside_the_others() {
    let rule = rule();
    let mut b = finished(&rule);
    let pc = Some(PC.to_string());
    assert!(run(&b).split());
    assert_eq!(
        run(&b).named(),
        "the checks (`npm test`, then `npm run lint`, and `npm test` on DESKTOP-PC, then `npm \
         run e2e` on DESKTOP-PC)"
    );
    assert_eq!(run(&b).lanes_waiting(), [None, pc.clone()]);
    assert_eq!(b.gate_runs().len(), 1);

    // Both start, at one commit: the run's from its first step on.
    let c = task(b.step_started(OF, 1, "gate", Some(COMMIT), 4));
    assert!(c.kinds.is_empty());
    assert_eq!(run(&b).state, GateState::Running);
    assert_eq!(run(&b).lanes_waiting(), std::slice::from_ref(&pc));
    b.step_started(OF, 1, "windows", Some(&"2".repeat(40)), 5)
        .unwrap();
    assert_eq!(run(&b).commit.as_deref(), Some(COMMIT));
    assert_eq!(run(&b).lanes_running(), [None, pc.clone()]);
    assert!(run(&b).lanes_waiting().is_empty());
    assert!(b.step_started(OF, 1, "gate", None, 5).is_none(), "it runs");

    // Each lane goes on by itself.
    assert!(
        task(b.step_ended(OF, 1, ended("gate", GateState::Passed), &rule, 6))
            .kinds
            .is_empty()
    );
    assert_eq!(run(&b).lanes_waiting(), [None]);
    assert_eq!(run(&b).waiting_on(None)[0].check, "lint");
    b.step_ended(OF, 1, ended("windows", GateState::Passed), &rule, 7)
        .unwrap();
    assert_eq!(run(&b).state, GateState::Queued, "nothing runs now");
    b.step_started(OF, 1, "lint", None, 8).unwrap();
    b.step_started(OF, 1, "e2e", None, 8).unwrap();
    b.step_ended(OF, 1, ended("lint", GateState::Passed), &rule, 9)
        .unwrap();
    assert_eq!(states(&b), ["passed", "passed", "passed", "running"]);
    // This computer is done with its own: the run goes on all the same.
    assert_eq!(run(&b).lanes_running(), std::slice::from_ref(&pc));
    assert!(b.gate_goes_on(OF, 1) && !b.gate_goes_on(OF, 2));

    // The last one passing ends it: verified, with where each ran.
    let c = task(b.step_ended(OF, 1, ended("e2e", GateState::Passed), &rule, 10));
    assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Review]);
    assert_eq!(run(&b).state, GateState::Passed);
    let t = b.get(1).unwrap();
    let ran: Vec<(&str, &str, bool)> = t
        .result
        .as_ref()
        .unwrap()
        .evidence
        .iter()
        .map(|e| (e.cmd.as_str(), e.on.as_str(), e.verified))
        .collect();
    assert_eq!(
        ran,
        [
            ("npm test", "", true),
            ("npm run lint", "", true),
            ("npm test", "DESKTOP-PC", true),
            ("npm run e2e", "DESKTOP-PC", true),
        ]
    );
    assert!(b.gate_runs().is_empty() && !b.gate_goes_on(OF, 1));
}

#[test]
fn the_first_step_that_does_not_pass_ends_the_run_on_every_computer() {
    let rule = rule();
    let mut b = finished(&rule);
    b.step_started(OF, 1, "gate", Some(COMMIT), 4).unwrap();
    b.step_started(OF, 1, "windows", None, 4).unwrap();
    let c = task(b.step_ended(OF, 1, ended("windows", GateState::Failed), &rule, 5));
    assert!(c.is(ChangeKind::GateFailed), "{:?}", c.kinds);
    assert_eq!(c.task.status, TaskStatus::Todo, "back to its role");
    let g = run(&b);
    assert_eq!((g.state, g.exit), (GateState::Failed, Some(1)));
    assert_eq!(g.tail, "windows says so");
    assert_eq!(g.shown(), "`npm test` on DESKTOP-PC");
    assert_eq!(
        states(&b),
        ["cancelled", "cancelled", "failed", "cancelled"]
    );
    let notes: Vec<&str> = g.steps.iter().filter_map(|s| s.note.as_deref()).collect();
    assert_eq!(notes, ["stopped: the run was over", "not run", "not run"]);
    // What still runs here for it finds nothing any more.
    assert!(b
        .step_ended(OF, 1, ended("gate", GateState::Passed), &rule, 6)
        .is_none());
    assert!(b.step_started(OF, 1, "lint", None, 6).is_none());
}

#[test]
fn a_step_waits_for_its_computer_and_says_since_when() {
    let rule = rule();
    let mut b = finished(&rule);
    let waits = |b: &Board| run(b).steps[2].waits.clone();
    let off = "DESKTOP-PC is offline.";
    let c = task(b.lane_waits(OF, 1, PC, off, 10));
    assert_eq!(
        c.task.history.last().unwrap().detail.as_deref(),
        Some("run 1 waits for DESKTOP-PC: DESKTOP-PC is offline.")
    );
    assert_eq!(waits(&b).unwrap().since, 10);
    assert_eq!(run(&b).state, GateState::Queued);
    // The same again says nothing; another reason keeps since when.
    assert!(b.lane_waits(OF, 1, PC, off, 20).is_none());
    let lines = b.get(1).unwrap().history.len();
    let c = task(b.lane_waits(OF, 1, PC, "It has no copy of the project.", 30));
    assert_eq!(c.task.history.len(), lines);
    let w = waits(&b).unwrap();
    assert_eq!(
        (w.why.as_str(), w.since),
        ("It has no copy of the project.", 10)
    );
    // A verdict waits for it, and says what for.
    let e = b
        .review(1, verdict("approve"), &lead(), &rule, 31)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("On DESKTOP-PC it waits: It has no copy of the project."),
        "{e}"
    );

    // Tried again: it waits until its command runs there.
    b.step_started(OF, 1, "windows", Some(COMMIT), 40).unwrap();
    b.step_there(OF, 1, "windows", "run_1", false, 41).unwrap();
    assert!(b.step_there(OF, 1, "windows", "run_1", false, 41).is_none());
    assert_eq!(waits(&b).unwrap().since, 10);
    b.lane_waits(OF, 1, PC, off, 50).unwrap();
    assert_eq!(states(&b), ["queued"; 4]);
    assert_eq!(waits(&b).unwrap().since, 10, "since the first time");
    assert_eq!(run(&b).steps[2].there, None);
    b.step_started(OF, 1, "windows", None, 60).unwrap();
    b.step_there(OF, 1, "windows", "run_2", true, 61).unwrap();
    assert_eq!(waits(&b), None, "it runs there");
}

#[test]
fn a_restart_cuts_what_ran_here_and_picks_up_what_goes_on_there() {
    let rule = rule();
    let mut b = finished(&rule);
    for (check, at) in [("gate", 4), ("windows", 4)] {
        b.step_started(OF, 1, check, Some(COMMIT), at).unwrap();
        b.step_ended(OF, 1, ended(check, GateState::Passed), &rule, 5)
            .unwrap();
    }
    b.step_started(OF, 1, "lint", None, 6).unwrap();
    b.step_started(OF, 1, "e2e", None, 6).unwrap();
    b.step_there(OF, 1, "e2e", "run_7", true, 6).unwrap();
    // Here a step builds on the ones before it, in one folder.
    let c = task(b.lane_cut(OF, 1, None, "Mother Claude stopped", false, 7));
    assert_eq!(
        c.task.history.last().unwrap().detail.as_deref(),
        Some("run 1 was cut (Mother Claude stopped): it runs again")
    );
    assert_eq!(states(&b), ["queued", "queued", "passed", "running"]);
    // There each is a run of its own: what passed stays, and the one that
    // goes on is picked up.
    let c = task(b.lane_cut(OF, 1, Some(PC), "Mother Claude stopped", false, 7));
    assert_eq!(
        c.task.history.last().unwrap().detail.as_deref(),
        Some("run 1 was cut on DESKTOP-PC (Mother Claude stopped): it runs again")
    );
    assert_eq!(states(&b), ["queued", "queued", "passed", "queued"]);
    assert_eq!(run(&b).steps[3].there.as_deref(), Some("run_7"));
    assert_eq!(run(&b).commit.as_deref(), Some(COMMIT), "still that commit");
    assert!(b.lane_cut(OF, 1, Some(PC), "again", false, 8).is_none());
    // Its team stopped: the run there is let go of.
    b.step_started(OF, 1, "e2e", None, 9).unwrap();
    b.lane_cut(OF, 1, Some(PC), "its team was stopped", true, 9)
        .unwrap();
    assert_eq!(run(&b).steps[3].there, None);
}

#[test]
fn going_on_without_a_computer_is_somebodys_decision_and_never_a_pass() {
    let rule = rule();
    let mut b = finished(&rule);
    let desk = "user (desktop)";
    let refused = |r: Result<GateNews, BoardError>| r.unwrap_err().to_string();
    b.step_started(OF, 1, "gate", Some(COMMIT), 4).unwrap();
    b.step_started(OF, 1, "windows", None, 4).unwrap();
    assert!(
        refused(b.go_on_without(OF, PC, desk, &rule, 5)).contains("stop the checks instead"),
        "it runs there now"
    );
    b.lane_waits(OF, 1, PC, "DESKTOP-PC is offline.", 5)
        .unwrap();
    let c = task(b.go_on_without(OF, PC, desk, &rule, 6).ok());
    assert_eq!(
        c.task.history.last().unwrap().detail.as_deref(),
        Some("run 1 goes on without DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is offline)")
    );
    assert_eq!(states(&b), ["running", "queued", "cancelled", "cancelled"]);
    assert_eq!(run(&b).steps[2].skipped_by.as_deref(), Some(desk));
    assert!(run(&b).steps[2].waits.is_none());
    assert_eq!(run(&b).lanes_waiting(), Vec::<Option<String>>::new());
    assert!(refused(b.go_on_without(OF, PC, desk, &rule, 6)).contains("Nothing of task 1"));

    // What is left passes: no pass of the run, and its review goes on.
    b.step_ended(OF, 1, ended("gate", GateState::Passed), &rule, 7)
        .unwrap();
    b.step_started(OF, 1, "lint", None, 7).unwrap();
    let c = task(b.step_ended(OF, 1, ended("lint", GateState::Passed), &rule, 8));
    assert_eq!(c.kinds, vec![ChangeKind::GateSkipped, ChangeKind::Review]);
    let g = run(&b);
    assert_eq!(g.state, GateState::Cancelled);
    assert!(g.went_without());
    assert_eq!(
        g.line(),
        "went on without DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is offline)"
    );
    let r = b.get(1).unwrap().result.as_ref().unwrap();
    assert_eq!(r.gate_passed, None, "never a pass");
    let ran: Vec<&str> = r.evidence.iter().map(|e| e.cmd.as_str()).collect();
    assert_eq!(
        ran,
        ["npm test", "npm run lint"],
        "what did run is verified"
    );
    let opened = b.open_review(1, &rule, 9).remove(0);
    assert!(
        opened.task.goal.contains(
            "Mother Claude's run of the gate: `npm test`, then `npm run lint` passed; `npm test` \
             on DESKTOP-PC, then `npm run e2e` on DESKTOP-PC never ran: it went on without \
             DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is offline)."
        ),
        "{}",
        opened.task.goal
    );
}

#[test]
fn a_failure_ends_a_run_that_went_on_without_a_computer_all_the_same() {
    let rule = rule();
    let mut b = finished(&rule);
    b.go_on_without(OF, PC, "user (phone)", &rule, 4).unwrap();
    b.step_started(OF, 1, "gate", Some(COMMIT), 5).unwrap();
    let c = task(b.step_ended(OF, 1, ended("gate", GateState::Failed), &rule, 6));
    assert!(c.is(ChangeKind::GateFailed), "{:?}", c.kinds);
    assert_eq!(run(&b).state, GateState::Failed);
    assert_eq!(run(&b).shown(), "`npm test`");
}

/// Files of check `windows` that are on their way here.
fn coming() -> Coming {
    Coming {
        files: 2,
        bytes: 3 << 20,
        ..Default::default()
    }
}

#[test]
fn files_on_their_way_wait_for_their_computer_and_the_command_is_over() {
    const THERE: &str = "run_0123456789abcdef";
    let rule = rule();
    let mut b = finished(&rule);
    let start = |b: &mut Board, now: i64| {
        b.step_started(OF, 1, "windows", Some(COMMIT), now).unwrap();
        b.step_there(OF, 1, "windows", THERE, false, now);
    };
    let kept = |b: &Board| {
        let s = &run(b).steps[2];
        (s.there.clone(), s.exit, s.coming.is_some())
    };
    start(&mut b, 4);
    assert!(b.step_brings(OF, 1, "windows", coming(), 5).is_some());
    assert!(
        b.step_brings(OF, 1, "windows", coming(), 5).is_none(),
        "told once"
    );
    assert_eq!(kept(&b), (Some(THERE.into()), Some(0), true));
    // Out of reach: its run there is asked again, not run again.
    b.lane_waits(OF, 1, PC, "DESKTOP-PC is offline.", 6)
        .unwrap();
    assert_eq!(states(&b)[2], "queued");
    assert_eq!(kept(&b), (Some(THERE.into()), Some(0), true));
    // Mother Claude starts again here meanwhile: the same.
    start(&mut b, 7);
    b.lane_cut(OF, 1, Some(PC), "Mother Claude started again", false, 8)
        .unwrap();
    assert_eq!(kept(&b), (Some(THERE.into()), Some(0), true));
    // Here: it ends as any step does.
    start(&mut b, 9);
    let passed = |b: &mut Board| {
        b.step_ended(OF, 1, ended("windows", GateState::Passed), &rule, 10)
            .unwrap();
    };
    let mut here = b.clone();
    passed(&mut here);
    let s = &run(&here).steps[2];
    assert_eq!((s.state, s.coming.is_some()), (GateState::Passed, false));
    // That run is forgotten there: another one has all of it to do.
    let mut again = b.clone();
    again
        .step_there(OF, 1, "windows", "run_fedcba9876543210", false, 10)
        .unwrap();
    assert_eq!(
        kept(&again),
        (Some("run_fedcba9876543210".into()), None, false)
    );
    // Its team is stopped: it runs again from the start.
    b.lane_cut(OF, 1, Some(PC), "its team was stopped", true, 10)
        .unwrap();
    assert_eq!(kept(&b), (None, None, false));
}

#[test]
fn going_on_without_files_that_stay_there_keeps_their_check_s_pass() {
    let rule = rule();
    let mut b = finished(&rule);
    b.step_started(OF, 1, "windows", Some(COMMIT), 4).unwrap();
    b.step_brings(OF, 1, "windows", coming(), 5).unwrap();
    b.lane_waits(OF, 1, PC, "DESKTOP-PC is offline.", 6)
        .unwrap();
    let c = task(b.go_on_without(OF, PC, "user (desktop)", &rule, 7).ok());
    let left = "its files (2 files, 3.0 MB) stay on DESKTOP-PC, as user (desktop) decided \
                (DESKTOP-PC is offline)";
    assert_eq!(
        c.task.history.last().unwrap().detail.as_deref(),
        Some(
            format!(
                "run 1 goes on without DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is \
                 offline): {left}"
            )
            .as_str()
        ),
        "the other one there never ran"
    );
    assert_eq!(states(&b), ["queued", "queued", "passed", "cancelled"]);
    let s = &run(&b).steps[2];
    assert_eq!((s.exit, s.note.as_deref()), (Some(0), Some(left)));
    assert!(s.skipped_by.is_none() && s.coming.is_none() && s.waits.is_none());
}
