//! Text as the board keeps it.

use super::*;

#[test]
fn text_is_cleaned() {
    let mut b = Board::new("/p");
    let c = b
        .create(
            TaskDraft {
                title: "  bell\u{7} rings ".into(),
                acceptance: vec!["".into(), " one ".into()],
                priority: Some(1),
                class: Some("implement".into()),
                ..Default::default()
            },
            &Actor::User("mac".into()),
            &roles(),
            1,
        )
        .unwrap();
    assert_eq!(c.task.title, "bell rings");
    assert_eq!(c.task.acceptance, vec!["one".to_string()]);
    assert_eq!(
        b.create(
            TaskDraft {
                title: "x".into(),
                class: Some("dance".into()),
                ..Default::default()
            },
            &lead(),
            &roles(),
            1
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
    assert_eq!(
        b.create(
            TaskDraft {
                title: "x".into(),
                priority: Some(9),
                ..Default::default()
            },
            &lead(),
            &roles(),
            1
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
}

/// A board with goal 1 in planning, whose task 1 (two criteria) the session
/// `s-impl-a` holds, and task 2, which `s-impl-b` finished and waits for the
/// lead's review.
fn at_work() -> Board {
    let mut b = Board::new("/p");
    let set = set("Login");
    b.create_goal(set, &user(), &GoalRule::default(), 1)
        .unwrap();
    for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
        let d = TaskDraft {
            acceptance: vec!["It builds.".into(), "It runs.".into()],
            ..draft("Part", role)
        };
        b.create(d, &lead(), &crew(), 1).unwrap();
        b.claim(id, &by(role), &crew(), 2).unwrap();
    }
    let outcome = Outcome::DoneWithConcerns;
    b.finish_with(2, answered(""), outcome, &reviewed(), &by("impl-b"), 3)
        .unwrap();
    b
}

fn by(role: &str) -> Actor {
    worker(&format!("s-{role}"), role)
}

fn reviewed() -> ReviewRule {
    staged(&[("check", "lead")])
}

/// A report with a concern, whose second criterion failed: `note` on it.
fn answered(note: &str) -> TaskReport {
    let answer = |item, status, note: &str| AcceptanceResult {
        item,
        status,
        note: note.into(),
        ..Default::default()
    };
    TaskReport {
        acceptance: vec![
            answer(1, AcceptanceStatus::Passed, ""),
            answer(2, AcceptanceStatus::Failed, note),
        ],
        ..report(&["It is slow."])
    }
}

/// Task 1, changed by its holder or the lead.
fn change(b: &mut Board, patch: TaskPatch, who: &Actor) -> Result<Task, BoardError> {
    b.update(1, patch, who, &crew(), 5).map(|c| c.task)
}

/// Task 1, finished with concerns.
fn finish(b: &mut Board, report: TaskReport) -> Result<TaskReport, BoardError> {
    let outcome = Outcome::DoneWithConcerns;
    b.finish_with(1, report, outcome, &reviewed(), &by("impl-a"), 5)
        .map(|c| c.task.result.unwrap())
}

/// Task 2, sent back.
fn judge(b: &mut Board, draft: VerdictDraft) -> Result<Verdict, BoardError> {
    b.review(2, draft, &lead(), &reviewed(), 5)
        .map(|c| c.last().unwrap().task.verdicts[0].clone())
}

fn goal(b: &mut Board, patch: GoalPatch) -> Result<Goal, BoardError> {
    b.update_goal(1, patch, &lead(), &GoalRule::default(), 5)
        .map(|c| c.goal)
}

fn ask(b: &mut Board, q: QuestionDraft) -> Result<Question, BoardError> {
    b.ask_questions(1, vec![q], vec![], &lead(), 5)
        .map(|c| c.goal.questions[0].clone())
}

fn rule(b: &mut Board, r: Ruling) -> Result<Decision, BoardError> {
    let ruling = TaskPatch {
        ruling: Some(r),
        ..Default::default()
    };
    change(b, ruling, &lead())?;
    Ok(b.decisions.last().cloned().unwrap())
}

/// Something a role or a person writes on the board, by its name in a refusal,
/// the most of it the board keeps, and how it is written: what is kept of it.
type Written = (
    &'static str,
    usize,
    fn(&mut Board, String) -> Result<String, BoardError>,
);

const WRITTEN: &[Written] = &[
    ("The title", TITLE_MAX, |b, s| {
        let d = draft(&s, "docs");
        b.create(d, &lead(), &crew(), 5).map(|c| c.task.title)
    }),
    ("The goal", GOAL_MAX, |b, s| {
        let d = TaskDraft {
            goal: s,
            ..draft("x", "docs")
        };
        b.create(d, &lead(), &crew(), 5).map(|c| c.task.goal)
    }),
    ("Acceptance criterion 2", ITEM_MAX, |b, s| {
        let d = TaskDraft {
            acceptance: vec!["It builds.".into(), s],
            ..draft("x", "docs")
        };
        let made = b.create(d, &lead(), &crew(), 5)?;
        Ok(made.task.acceptance[1].clone())
    }),
    ("Constraint 1", ITEM_MAX, |b, s| {
        let d = TaskDraft {
            constraints: vec![s],
            ..draft("x", "docs")
        };
        let made = b.create(d, &lead(), &crew(), 5)?;
        Ok(made.task.constraints[0].clone())
    }),
    ("The title", TITLE_MAX, |b, s| {
        let title = TaskPatch {
            title: Some(s),
            ..Default::default()
        };
        change(b, title, &lead()).map(|t| t.title)
    }),
    ("The goal", GOAL_MAX, |b, s| {
        let goal = TaskPatch {
            goal: Some(s),
            ..Default::default()
        };
        change(b, goal, &lead()).map(|t| t.goal)
    }),
    ("Acceptance criterion 1", ITEM_MAX, |b, s| {
        let list = TaskPatch {
            acceptance: Some(vec![s]),
            ..Default::default()
        };
        change(b, list, &lead()).map(|t| t.acceptance[0].clone())
    }),
    ("The note", NOTE_MAX, |b, s| {
        let note = TaskPatch {
            note: Some(s),
            ..Default::default()
        };
        change(b, note, &by("impl-a")).map(|t| t.progress[0].text.clone())
    }),
    ("What it is blocked on (blocked)", NOTE_MAX, |b, s| {
        let blocked = TaskPatch {
            blocked: Some(s),
            ..Default::default()
        };
        change(b, blocked, &by("impl-a")).map(|t| t.blocked.unwrap())
    }),
    ("The note", NOTE_MAX, |b, s| {
        let aside = TaskPatch {
            later: Some("1h".into()),
            note: Some(s),
            ..Default::default()
        };
        let t = change(b, aside, &by("impl-a"))?;
        Ok(t.wait.unwrap().note.unwrap())
    }),
    ("What your user does (forUser)", ITEM_MAX, |b, s| {
        let aside = TaskPatch {
            later: Some("1h".into()),
            note: Some("The sign-off.".into()),
            for_user: Some(s),
            ..Default::default()
        };
        change(b, aside, &by("impl-a")).map(|t| t.told_user.unwrap().line)
    }),
    ("The summary", SUMMARY_MAX, |b, s| {
        let r = TaskReport {
            summary: s,
            ..answered("")
        };
        finish(b, r).map(|r| r.summary)
    }),
    ("Concern 1", ITEM_MAX, |b, s| {
        let r = TaskReport {
            concerns: vec![s],
            ..answered("")
        };
        finish(b, r).map(|r| r.concerns[0].clone())
    }),
    ("The note on criterion 2", ITEM_MAX, |b, s| {
        finish(b, answered(&s)).map(|r| r.acceptance[1].note.clone())
    }),
    ("The summary", SUMMARY_MAX, |b, s| {
        let v = VerdictDraft {
            summary: s,
            ..changes("important", "It leaks.")
        };
        judge(b, v).map(|v| v.summary)
    }),
    ("Finding 1", ITEM_MAX, |b, s| {
        judge(b, changes("important", &s)).map(|v| v.findings[0].text.clone())
    }),
    ("What you could not check, item 1", ITEM_MAX, |b, s| {
        let v = VerdictDraft {
            cannot_verify: vec![s],
            ..changes("important", "It leaks.")
        };
        judge(b, v).map(|v| v.cannot_verify[0].clone())
    }),
    ("The title", TITLE_MAX, |b, s| {
        b.create_goal(set(&s), &user(), &GoalRule::default(), 5)
            .map(|c| c.goal.title)
    }),
    ("The brief", BRIEF_MAX, |b, s| {
        let g = GoalDraft {
            brief: s,
            ..set("Logout")
        };
        b.create_goal(g, &lead(), &GoalRule::default(), 5)
            .map(|c| c.goal.brief)
    }),
    ("The brief", BRIEF_MAX, |b, s| {
        let brief = GoalPatch {
            brief: Some(s),
            ..Default::default()
        };
        goal(b, brief).map(|g| g.brief)
    }),
    ("The report", REPORT_MAX, |b, s| {
        let report = GoalPatch {
            report: Some(s),
            ..Default::default()
        };
        goal(b, report).map(|g| g.report.unwrap())
    }),
    ("Question 1", QUESTION_MAX, |b, s| {
        let q = QuestionDraft {
            text: s,
            why: "It decides the schema.".into(),
            ..Default::default()
        };
        ask(b, q).map(|q| q.text)
    }),
    ("Question 1's why", WHY_MAX, |b, s| {
        let q = QuestionDraft {
            text: "Which database?".into(),
            why: s,
            ..Default::default()
        };
        ask(b, q).map(|q| q.why)
    }),
    ("Question 1's option 2", OPTION_MAX, |b, s| {
        let q = QuestionDraft {
            text: "Which database?".into(),
            options: vec!["SQLite".into(), s],
            why: "It decides the schema.".into(),
            ..Default::default()
        };
        ask(b, q).map(|q| q.options[1].clone())
    }),
    ("What was decided (decided)", ITEM_MAX, |b, s| {
        rule(b, ruling(&s)).map(|d| d.decided)
    }),
    ("The ruling's why", NOTE_MAX, |b, s| {
        let r = Ruling {
            why: s,
            ..ruling("SQLite")
        };
        rule(b, r).map(|d| d.why)
    }),
    (
        "What it costs if it is wrong (costIfWrong)",
        ITEM_MAX,
        |b, s| {
            let r = Ruling {
                cost_if_wrong: s,
                ..ruling("SQLite")
            };
            rule(b, r).map(|d| d.cost_if_wrong)
        },
    ),
];

/// What a role or a person writes is kept whole, or refused by its name, with
/// how long it is and the most it may be: whoever builds on half a finding
/// does not know that it is half.
#[test]
fn what_somebody_writes_is_kept_whole_or_refused() {
    for (name, max, write) in WRITTEN {
        // (Characters, not bytes.)
        let most = "é".repeat(*max);
        let mut b = at_work();
        let before = b.clone();
        let e = write(&mut b, format!("{most}é")).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments", "{name}");
        let (says, long) = (e.to_string(), max + 1);
        let want = format!("{name} is {long} characters: at most {max}. Nothing was saved.");
        assert!(says.starts_with(&want), "{says}");
        assert_eq!(b, before, "{name}: nothing is saved");
        assert_eq!(write(&mut b, most.clone()).unwrap(), most, "{name}");
    }
}

#[test]
fn a_list_too_long_is_refused_and_never_shortened() {
    let many = |n: usize| (1..=n).map(|i| format!("Item {i}")).collect::<Vec<_>>();
    let mut b = at_work();
    let d = |n: usize| TaskDraft {
        acceptance: many(n),
        ..draft("x", "docs")
    };
    let e = b.create(d(ITEMS_MAX + 1), &lead(), &crew(), 5).unwrap_err();
    let says = "Acceptance criterion: 51 are given, and the board keeps 50. Nothing was saved.";
    assert!(e.to_string().starts_with(says), "{e}");
    let c = b.create(d(ITEMS_MAX), &lead(), &crew(), 5).unwrap();
    assert_eq!(c.task.acceptance.len(), ITEMS_MAX);
    // An empty one is none.
    let r = |n: usize| TaskReport {
        concerns: std::iter::once(" ".to_string()).chain(many(n)).collect(),
        ..answered("")
    };
    let e = finish(&mut b, r(MAX_CONCERNS + 1)).unwrap_err();
    assert!(e.to_string().starts_with("Concern: 6 are given"), "{e}");
    let kept = finish(&mut b, r(MAX_CONCERNS)).unwrap();
    assert_eq!(kept.concerns, many(MAX_CONCERNS));
}

/// What Mother Claude puts together itself is never refused: where it is cut,
/// it says so.
#[test]
fn what_mother_claude_writes_itself_is_cut_with_a_mark() {
    assert_eq!(clean("abc", 3), "abc");
    assert_eq!(clean(" abcdef ", 3), "ab…");
    assert_eq!(clean("ab cdef", 4), "ab…");
    assert_eq!(clean("éééé", 4), "éééé");
    assert_eq!(one_line(" a\n b ", 3), ("a b".to_string(), false));
    assert_eq!(one_line("a b c", 3), ("a b…".to_string(), true));

    let mut b = at_work();
    let d = draft(&"x".repeat(TITLE_MAX + 1), "docs");
    let c = b.create(d, &Actor::System, &crew(), 5).unwrap();
    assert_eq!(c.task.title.chars().count(), TITLE_MAX);
    assert!(c.task.title.ends_with("x…"), "{}", c.task.title);
}
