//! Finished work on its way into the team's code: which work takes a merge,
//! what waits for it, and how it is found or said to be merged.

use super::goal::{done_by, goal_board};
use super::*;

const BASE: &str = "1111111111111111111111111111111111111111";
const HEAD: &str = "2222222222222222222222222222222222222222";
const LATER: &str = "3333333333333333333333333333333333333333";

/// Work of a role in a worktree of its own: from `BASE` to `head`.
fn own_work(head: &str) -> Work {
    Work {
        base: Some(BASE.into()),
        head: Some(head.into()),
        ..Default::default()
    }
}

/// Task 1 (frontend) done with work of its own, task 2 (backend) building
/// on it, on a board whose team merges.
fn building_on() -> Board {
    let mut b = Board::new("/p");
    assert!(b.keep_merges(true, 1));
    b.create(draft("Form", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    let on = TaskDraft {
        depends_on: vec![1],
        ..draft("API", "backend")
    };
    b.create(on, &lead(), &roles(), 1).unwrap();
    b.settle(1);
    b
}

fn finish(b: &mut Board, id: u64, role: &str, work: Option<Work>, now: i64) {
    let w = worker("w1", role);
    b.claim(id, &w, &roles(), now).unwrap();
    b.finish(id, report(&[]), Outcome::Done, false, &w, now)
        .unwrap();
    b.get_mut(id).unwrap().work = work;
}

fn wait_of(b: &Board, id: u64) -> Option<(WaitKind, Vec<u64>)> {
    b.get(id)
        .unwrap()
        .wait
        .as_ref()
        .map(|w| (w.kind.clone(), w.on.clone()))
}

fn merged() -> TaskPatch {
    TaskPatch {
        merged: Some(true),
        ..Default::default()
    }
}

#[test]
fn work_on_a_branch_of_its_own_takes_a_merge_and_no_other_does() {
    let with = |work: Option<Work>, remote: Option<RemoteWork>| Task {
        work,
        remote,
        ..Default::default()
    };
    let needs = |t: Task| t.to_merge().map(str::to_string);
    assert_eq!(
        needs(with(Some(own_work(HEAD)), None)).as_deref(),
        Some(HEAD)
    );
    // Its start was not read: its end alone says enough.
    let unread = Work {
        base: None,
        ..own_work(HEAD)
    };
    assert_eq!(needs(with(Some(unread), None)).as_deref(), Some(HEAD));
    // Brought back from another computer.
    let back = RemoteWork {
        tip: Some(HEAD.into()),
        ..Default::default()
    };
    assert_eq!(
        needs(with(Some(own_work(HEAD)), Some(back))).as_deref(),
        Some(HEAD)
    );
    // It changed nothing; it was made in a shared folder; there is no git;
    // it stays in a folder of another computer; it is a review.
    let shared = Work {
        shared: true,
        ..own_work(HEAD)
    };
    let nowhere = Work {
        head: None,
        ..own_work(HEAD)
    };
    let there = RemoteWork {
        in_place: true,
        tip: Some(HEAD.into()),
        ..Default::default()
    };
    for t in [
        with(None, None),
        with(Some(own_work(BASE)), None),
        with(Some(shared), None),
        with(Some(nowhere), None),
        with(Some(own_work(HEAD)), Some(there)),
        Task {
            review_of: Some(3),
            ..with(Some(own_work(HEAD)), None)
        },
    ] {
        assert_eq!(needs(t.clone()), None, "{t:?}");
    }
}

#[test]
fn what_builds_on_a_task_waits_until_its_work_is_found_merged() {
    let mut b = building_on();
    assert_eq!(wait_of(&b, 2), Some((WaitKind::Deps, vec![1])));
    finish(&mut b, 1, "frontend", Some(own_work(HEAD)), 5);
    let changes = b.settle(6);
    // Done is not enough: its work is not in the team's code.
    let m = b.get(1).unwrap().merge.clone().unwrap();
    assert_eq!(
        (m.state, m.commit.as_str(), m.at),
        (MergeState::Waiting, HEAD, 6)
    );
    assert_eq!(wait_of(&b, 2), Some((WaitKind::Merge, vec![1])));
    assert_eq!(
        b.get(2).unwrap().blocked.as_deref(),
        Some("Waits for the work of task 1 to be merged."),
        "an older version holds it by its text"
    );
    assert_eq!(b.next_for(&role_ref("backend")), None);
    assert!(changes
        .iter()
        .any(|c| c.task.id == 1 && c.is(ChangeKind::Merge)));
    assert!(b.get(1).unwrap().row().unmerged);
    assert_eq!(b.waiting_for_merge(1), vec![2]);
    assert_eq!(
        b.unmerged(),
        vec![(1, HEAD.to_string(), Some("frontend".to_string()))]
    );
    // Nobody clears that by hand, the lead neither.
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    for who in [lead(), user()] {
        let e = b.update(2, unblock.clone(), &who, &roles(), 7).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string()
                .starts_with("Task 2 waits for the work of task 1 to be merged"),
            "{e}"
        );
    }
    // Settled again, nothing changes; another commit found says nothing.
    assert!(b.settle(8).is_empty());
    assert!(b.merges_found(&[(1, LATER.into())], 9).is_empty());
    // Found in the team's code: it starts.
    let found = b.merges_found(&[(1, HEAD.into())], 9);
    assert_eq!(found.len(), 1);
    assert!(found[0].is(ChangeKind::Merge) && !found[0].ended());
    let settled = b.settle(9);
    assert!(settled
        .iter()
        .any(|c| c.task.id == 2 && c.is(ChangeKind::Unblocked)));
    assert!(!b.get(2).unwrap().waits());
    assert_eq!(b.next_for(&role_ref("backend")).map(|t| t.id), Some(2));
    let t = b.get(1).unwrap();
    assert_eq!(t.merge.as_ref().unwrap().state, MergeState::Found);
    assert!(logged(t, "merged", "found at 222222222222"));
    assert!(b.settle(10).is_empty() && b.unmerged().is_empty());
}

#[test]
fn a_merge_git_cannot_tell_is_said_by_the_lead_or_the_user() {
    let mut b = building_on();
    let e = b.update(1, merged(), &lead(), &roles(), 3).unwrap_err();
    assert_eq!(e.code(), "conflict", "not done yet: {e}");
    finish(&mut b, 1, "frontend", Some(own_work(HEAD)), 5);
    b.settle(5);
    let e = b
        .update(1, merged(), &worker("w1", "frontend"), &roles(), 6)
        .unwrap_err();
    assert_eq!(e.code(), "denied", "{e}");
    let no = TaskPatch {
        merged: Some(false),
        ..Default::default()
    };
    let e = b.update(1, no, &lead(), &roles(), 6).unwrap_err();
    assert_eq!(e.code(), "invalid_arguments", "{e}");
    let c = b.update(1, merged(), &lead(), &roles(), 7).unwrap();
    assert!(c.is(ChangeKind::Merge));
    assert_eq!(c.task.merge.as_ref().unwrap().state, MergeState::Said);
    let said = c.task.history.last().unwrap();
    assert_eq!(
        (said.by.as_str(), said.action.as_str()),
        ("lead (lead)", "merged")
    );
    b.settle(7);
    assert!(!b.get(2).unwrap().waits());
    // Said twice says nothing new.
    let c = b.update(1, merged(), &user(), &roles(), 8).unwrap();
    assert!(!c.is(ChangeKind::Merge));
    // Opened again it has nothing merged; done again, its new work waits.
    b.update(1, status(TaskStatus::Todo), &lead(), &roles(), 9)
        .unwrap();
    b.settle(9);
    assert_eq!(b.get(1).unwrap().merge, None);
    assert_eq!(wait_of(&b, 2), Some((WaitKind::Deps, vec![1])));
    finish(&mut b, 1, "frontend", Some(own_work(LATER)), 11);
    b.settle(11);
    assert_eq!(b.get(1).unwrap().unmerged(), Some(LATER));
    assert_eq!(wait_of(&b, 2), Some((WaitKind::Merge, vec![1])));
    // Accepting a task and saying so is one call.
    b.update(1, status(TaskStatus::Todo), &lead(), &roles(), 12)
        .unwrap();
    let w = worker("w1", "frontend");
    b.claim(1, &w, &roles(), 13).unwrap();
    b.finish(1, report(&[]), Outcome::Done, true, &w, 14)
        .unwrap();
    let both = TaskPatch {
        status: Some(TaskStatus::Done),
        ..merged()
    };
    b.update(1, both, &lead(), &roles(), 15).unwrap();
    b.settle(15);
    assert_eq!(
        b.get(1).unwrap().merge.as_ref().unwrap().state,
        MergeState::Said
    );
}

#[test]
fn nothing_waits_where_nothing_is_merged() {
    // Work that changed nothing lets what builds on it start at once.
    let mut b = building_on();
    finish(&mut b, 1, "frontend", Some(own_work(BASE)), 5);
    b.settle(5);
    assert_eq!(b.get(1).unwrap().merge, None);
    assert!(!b.get(2).unwrap().waits());
    // Said of it: nothing to say.
    let c = b.update(1, merged(), &lead(), &roles(), 6).unwrap();
    assert!(c.kinds.is_empty() && c.task.merge.is_none());

    // A team that merges nothing (its lead changes no files).
    let mut b = building_on();
    assert!(b.keep_merges(false, 2) && !b.keep_merges(false, 2));
    finish(&mut b, 1, "frontend", Some(own_work(HEAD)), 5);
    b.settle(5);
    assert!(!b.get(2).unwrap().waits());

    // One that stops merging leaves nothing waiting behind.
    let mut b = building_on();
    finish(&mut b, 1, "frontend", Some(own_work(HEAD)), 5);
    b.settle(5);
    assert!(b.get(2).unwrap().waits());
    b.keep_merges(false, 6);
    b.settle(6);
    assert!(!b.get(2).unwrap().waits());
    assert_eq!(b.get(1).unwrap().merge, None);
}

#[test]
fn a_board_from_before_merges_were_kept_goes_on_as_it_was() {
    // As v0.21.0 wrote it: task 1 done with work of its own, nobody knows
    // whether it was merged, and task 2 ready.
    let mut b = building_on();
    finish(&mut b, 1, "frontend", Some(own_work(HEAD)), 5);
    b.merges_since = None;
    b.settle(5);
    let old = serde_json::to_value(&b).unwrap();
    assert!(old.get("mergesSince").is_none());
    assert!(old["tasks"][0].get("merge").is_none(), "{old}");
    // This version reads it, its team merges: nothing of before waits.
    let mut b: Board = serde_json::from_value(old).unwrap();
    assert!(b.keep_merges(true, 9));
    assert!(b.settle(9).is_empty());
    assert!(!b.get(2).unwrap().waits());
    // What is done from now on does.
    finish(&mut b, 2, "backend", Some(own_work(LATER)), 10);
    b.settle(10);
    assert_eq!(b.get(2).unwrap().unmerged(), Some(LATER));
    // Work a newer version noted in its own words waits for nothing here.
    let mut v = serde_json::to_value(&b).unwrap();
    v["tasks"][1]["merge"]["state"] = "queued".into();
    let mut b: Board = serde_json::from_value(v).unwrap();
    assert_eq!(b.get(2).unwrap().unmerged(), None);
    assert!(b.settle(11).is_empty());
    assert_eq!(
        serde_json::to_value(&b).unwrap()["tasks"][1]["merge"]["state"],
        "queued"
    );
}

#[test]
fn work_that_comes_in_after_its_task_was_done_waits_too() {
    let mut b = building_on();
    finish(&mut b, 1, "frontend", None, 5);
    let coming = RemoteWork {
        pending: true,
        ..Default::default()
    };
    b.set_remote(1, coming.clone(), 5);
    b.settle(5);
    assert_eq!(b.get(1).unwrap().merge, None, "no commit is known yet");
    let landed = RemoteWork {
        base: Some(BASE.into()),
        tip: Some(HEAD.into()),
        branch: Some("mother-claude/PC/app/frontend-1".into()),
        ..Default::default()
    };
    b.set_remote(1, landed.clone(), 7);
    b.settle(7);
    assert_eq!(b.get(1).unwrap().unmerged(), Some(HEAD));
    assert_eq!(wait_of(&b, 2), Some((WaitKind::Merge, vec![1])));

    // Said to need no merge while it was on its way: that holds for it.
    let mut b = building_on();
    finish(&mut b, 1, "frontend", None, 5);
    b.set_remote(1, coming, 5);
    b.update(1, merged(), &lead(), &roles(), 6).unwrap();
    b.set_remote(1, landed, 7);
    b.settle(7);
    assert_eq!(b.get(1).unwrap().unmerged(), None);
    assert!(!b.get(2).unwrap().waits());
}

#[test]
fn a_goals_final_review_its_checks_and_its_close_wait_for_every_merge() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = goal_board();
    b.keep_merges(true, 1);
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    b.get_mut(1).unwrap().work = Some(own_work(HEAD));
    b.get_mut(2).unwrap().work = Some(own_work(LATER));
    b.settle(6);
    // The review and the checks on the whole change read the team's branch:
    // they open once it holds all of it.
    assert!(b.final_reviews_due(&rule).is_empty());
    b.merges_found(&[(1, HEAD.into())], 7);
    assert!(b.final_reviews_due(&rule).is_empty());
    // Nor does the goal close over work that is nowhere.
    let close = GoalPatch {
        report: Some("Done.".into()),
        ..to(GoalStatus::Done)
    };
    let e = b
        .update_goal(1, close.clone(), &lead(), &GoalRule::default(), 8)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string()
            .starts_with("The work of task 2 is not merged yet"),
        "{e}"
    );
    b.merges_found(&[(2, LATER.into())], 9);
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    b.update_goal(1, close, &lead(), &GoalRule::default(), 10)
        .unwrap();
}
