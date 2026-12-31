//! When a task was worked on, and whose a moment of its role's session was.

use super::*;

const MIN: i64 = 60_000;

fn takes(time: &str) -> TaskPatch {
    TaskPatch {
        later: Some(time.into()),
        note: Some("a render".into()),
        take_next: Some(true),
        ..Default::default()
    }
}

fn to(status: TaskStatus) -> TaskPatch {
    TaskPatch {
        status: Some(status),
        ..Default::default()
    }
}

/// Tasks 1 and 2 for the frontend role, whose session is `w1`.
fn two() -> (Board, Actor) {
    let mut b = Board::new("/p");
    for title in ["Film", "Post"] {
        b.create(draft(title, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    (b, worker("w1", "frontend"))
}

fn round(from: i64, to: Option<i64>, worked: &[(i64, Option<i64>)]) -> Round {
    Round {
        from,
        to,
        worked: worked.to_vec(),
    }
}

#[test]
fn a_tasks_rounds_are_what_its_history_says() {
    let (mut b, w) = two();
    let rounds = |b: &Board| b.get(1).unwrap().rounds();
    assert_eq!(rounds(&b), [], "nobody had it");
    b.assign(1, "w1", &role_ref("frontend"), 10).unwrap();
    b.update(1, to(TaskStatus::InProgress), &w, &roles(), 11)
        .unwrap();
    assert_eq!(rounds(&b), [round(10, None, &[(10, None)])]);
    assert_eq!(b.get(1).unwrap().left_at(), None);
    // Set aside, looked at again, set aside: worked on in between.
    b.update(1, takes("30m"), &w, &roles(), 20).unwrap();
    assert_eq!(rounds(&b), [round(10, None, &[(10, Some(20))])]);
    let back = 20 + 30 * MIN;
    b.look_again(1, back).unwrap();
    let long = back + 11 * MIN;
    b.update(1, takes("30m"), &w, &roles(), long).unwrap();
    let so_far = [(10, Some(20)), (back, Some(long))];
    assert_eq!(rounds(&b), [round(10, None, &so_far)]);
    // Handed in while it is set aside, sent back, done again.
    let end = long + 5;
    b.finish(1, report(&[]), Outcome::Done, true, &w, end)
        .unwrap();
    assert_eq!(rounds(&b), [round(10, Some(end), &so_far)]);
    assert_eq!(b.get(1).unwrap().left_at(), Some(end));
    b.update(1, to(TaskStatus::Todo), &lead(), &roles(), end + 10)
        .unwrap();
    b.claim(1, &w, &roles(), end + 20).unwrap();
    b.finish(1, report(&[]), Outcome::Done, false, &w, end + 30)
        .unwrap();
    let again = round(end + 20, Some(end + 30), &[(end + 20, Some(end + 30))]);
    assert_eq!(rounds(&b), [round(10, Some(end), &so_far), again]);
}

#[test]
fn a_round_ends_however_its_holder_lets_go_of_the_task() {
    let given = |patch: TaskPatch| {
        let (mut b, w) = two();
        b.claim(1, &w, &roles(), 10).unwrap();
        b.update(1, patch, &lead(), &roles(), 20).unwrap();
        b.get(1).unwrap().rounds()
    };
    let to_role = |r: &str| TaskPatch {
        role: Some(r.into()),
        ..Default::default()
    };
    let once = [round(10, Some(20), &[(10, Some(20))])];
    assert_eq!(given(to(TaskStatus::Cancelled)), once);
    assert_eq!(given(to(TaskStatus::Todo)), once);
    assert_eq!(given(to_role("backend")), once);
    // Its session is gone.
    let (mut b, w) = two();
    b.claim(1, &w, &roles(), 10).unwrap();
    b.release("w1", "its session is gone", 20);
    assert_eq!(b.get(1).unwrap().rounds(), once);
    // One set aside goes back to nobody, and is looked at as somebody has it.
    b.claim(1, &w, &roles(), 30).unwrap();
    b.update(1, takes("30m"), &w, &roles(), 40).unwrap();
    b.release("w1", "its session is gone", 50);
    b.look_again(1, 40 + 30 * MIN).unwrap();
    b.claim(1, &w, &roles(), 40 + 31 * MIN).unwrap();
    let rounds = b.get(1).unwrap().rounds();
    assert_eq!(rounds[1], round(30, Some(50), &[(30, Some(40))]));
    let last = 40 + 31 * MIN;
    assert_eq!(rounds[2], round(last, None, &[(last, None)]));
}

/// Whoever waits for an answer is not at that task: it goes on with the other
/// one it holds, and comes back once it is answered.
#[test]
fn a_task_that_waits_for_an_answer_is_not_the_one_at_hand() {
    let (mut b, w) = two();
    let says = |b: &mut Board, id: u64, text: &str, by: &Actor, at: i64| {
        let patch = TaskPatch {
            blocked: Some(text.into()),
            ..Default::default()
        };
        b.update(id, patch, by, &roles(), at).unwrap();
    };
    b.claim(1, &w, &roles(), 0).unwrap();
    b.update(1, takes("30m"), &w, &roles(), 10 * MIN).unwrap();
    b.claim(2, &w, &roles(), 12 * MIN).unwrap();
    b.look_again(1, 40 * MIN).unwrap();
    assert_eq!(at_now(&b.tasks, "w1"), Some(1));
    says(&mut b, 1, "Which of the two logos?", &w, 45 * MIN);
    assert_eq!(at_since(&b.tasks, "w1"), Some((2, 12 * MIN)));
    says(&mut b, 1, "", &lead(), 60 * MIN);
    assert_eq!(at_now(&b.tasks, "w1"), Some(1));
    assert_eq!(at_since(&b.tasks, "w1"), Some((1, 60 * MIN)));
    let worked = [
        (0, Some(10 * MIN)),
        (40 * MIN, Some(45 * MIN)),
        (60 * MIN, None),
    ];
    assert_eq!(b.get(1).unwrap().rounds(), [round(0, None, &worked)]);
    let at_two = [(12 * MIN, 40 * MIN), (45 * MIN, 60 * MIN)];
    let others = at_others(&b.tasks, b.get(1).unwrap(), 0, 70 * MIN);
    assert_eq!(others, at_two);
    // One nobody holds has no round, whatever it waits for.
    let (mut b, _) = two();
    says(&mut b, 1, "The shop is not open yet", &lead(), 5);
    says(&mut b, 1, "", &lead(), 6);
    assert_eq!(b.get(1).unwrap().rounds(), []);
}

/// A task leaves its holder's hands as it is set aside, waits for an answer, is
/// given away or handed in: what is said of it before and after does not take
/// its session to another one.
#[test]
fn a_task_leaves_its_holders_hands_once() {
    let (mut b, w) = two();
    let mut at = 0;
    let mut says = |b: &mut Board, patch: TaskPatch, by: &Actor| {
        at += MIN;
        b.update(1, patch, by, &roles(), at).unwrap().leaves_hand()
    };
    let note = || TaskPatch {
        note: Some("Half of it".into()),
        ..Default::default()
    };
    let blocked = |text: &str| TaskPatch {
        blocked: Some(text.into()),
        ..Default::default()
    };
    let role = |r: &str| TaskPatch {
        role: Some(r.into()),
        ..Default::default()
    };
    assert!(!says(&mut b, blocked("Not yet"), &lead()), "nobody has it");
    assert!(!says(&mut b, blocked(""), &lead()));
    assert!(!b.claim(1, &w, &roles(), 1).unwrap().leaves_hand());
    assert!(!says(&mut b, note(), &w));
    assert!(says(&mut b, takes("30m"), &w));
    assert!(!b.look_again(1, 40 * MIN).unwrap().leaves_hand());
    assert!(says(&mut b, blocked("Which logo?"), &w));
    assert!(!says(&mut b, blocked(""), &lead()));
    assert!(says(&mut b, role("backend"), &lead()));
    says(&mut b, role("frontend"), &lead());
    b.claim(1, &w, &roles(), 50 * MIN).unwrap();
    let done = b.finish(1, report(&[]), Outcome::Done, false, &w, 60 * MIN);
    assert!(done.unwrap().leaves_hand());
    assert!(!says(&mut b, note(), &lead()), "it left long ago");
}

/// What another role did of a task, before it was given to this one, takes
/// nothing from this one's time.
#[test]
fn the_rounds_of_another_role_are_not_its_own() {
    let (mut b, w) = two();
    let other = worker("w9", "backend");
    let given = |r: &str| TaskPatch {
        role: Some(r.into()),
        ..Default::default()
    };
    b.update(2, given("backend"), &lead(), &roles(), 5).unwrap();
    b.claim(1, &w, &roles(), 10).unwrap();
    b.claim(2, &other, &roles(), 20).unwrap();
    b.update(2, given("frontend"), &lead(), &roles(), 60)
        .unwrap();
    let t = b.get(2).unwrap();
    assert_eq!((t.rounds().len(), t.own_rounds().len()), (1, 0));
    assert_eq!(at_others(&b.tasks, b.get(1).unwrap(), 10, 100), []);
    b.finish(1, report(&[]), Outcome::Done, false, &w, 70)
        .unwrap();
    b.claim(2, &w, &roles(), 80).unwrap();
    let t = b.get(2).unwrap();
    assert_eq!(t.own_rounds(), [round(80, None, &[(80, None)])]);
}

/// The first lines of a very long history are gone: it began as it was first
/// claimed. And one that is held is held, whatever is left to read.
#[test]
fn a_round_whose_first_line_is_gone_is_one_all_the_same() {
    let (mut b, w) = two();
    b.claim(1, &w, &roles(), 10).unwrap();
    b.update(1, takes("30m"), &w, &roles(), 20).unwrap();
    let mut t = b.get(1).unwrap().clone();
    t.history.retain(|h| h.action == "set aside");
    assert_eq!(t.rounds(), [round(10, None, &[(10, Some(20))])]);
    t.history.clear();
    assert_eq!(t.rounds(), [round(10, None, &[(10, None)])]);
    b.finish(1, report(&[]), Outcome::Done, false, &w, 30)
        .unwrap();
    let mut t = b.get(1).unwrap().clone();
    t.history.retain(|h| h.action == "status");
    assert_eq!(t.rounds(), [round(10, Some(30), &[(10, Some(30))])]);
}

/// Each moment of a session is one task's: of the one it was handed, or that
/// came back to it, last.
#[test]
fn a_moment_is_one_tasks_alone() {
    let (mut b, w) = two();
    let others =
        |b: &Board, id: u64, from: i64, to: i64| at_others(&b.tasks, b.get(id).unwrap(), from, to);
    b.claim(1, &w, &roles(), 0).unwrap();
    assert_eq!(others(&b, 1, 0, 9), [], "it has no other");
    // Its first is set aside at 10 min; the next one goes from 12 to 60 min,
    // and is set aside from 50; the first is looked at from 40 to 55.
    let at = |min: i64| min * MIN;
    b.update(1, takes("30m"), &w, &roles(), at(10)).unwrap();
    b.claim(2, &w, &roles(), at(12)).unwrap();
    b.look_again(1, at(40)).unwrap();
    b.update(2, takes("5m"), &w, &roles(), at(50)).unwrap();
    b.update(1, takes("1h"), &w, &roles(), at(55)).unwrap();
    b.finish(2, report(&[]), Outcome::Done, false, &w, at(60))
        .unwrap();
    b.look_again(1, at(115)).unwrap();
    b.finish(1, report(&[]), Outcome::Done, false, &w, at(120))
        .unwrap();
    assert_eq!(others(&b, 1, 0, at(120)), [(at(12), at(40))]);
    // (What the session did as both were set aside is of the one it was at.)
    assert_eq!(others(&b, 2, at(12), at(60)), [(at(40), at(60))]);
    // Whatever part is asked for, together they are the whole.
    let spent = |id: u64, from: i64, to: i64| {
        let without = others(&b, id, at(from), at(to));
        to - from - without.iter().map(|o| (o.1 - o.0) / MIN).sum::<i64>()
    };
    assert_eq!(spent(1, 0, 120) + spent(2, 12, 60), 120);
    assert_eq!(spent(1, 20, 45), 5);
    // Another role's work, or a round before or after it, takes nothing away.
    let mut there = b.clone();
    there.tasks[1].role = Some("backend".into());
    assert_eq!(others(&there, 1, 0, at(120)), []);
    assert_eq!(others(&b, 1, at(61), at(120)), []);
}
