//! Questions on a goal: the lead asks, the user answers, the lead
//! withdraws; a plan's approval waits for the answers.

use super::*;

fn q(text: &str, options: &[&str]) -> QuestionDraft {
    QuestionDraft {
        text: text.into(),
        options: options.iter().map(|o| o.to_string()).collect(),
        why: "It decides the schema.".into(),
        ..Default::default()
    }
}

fn picked(n: &[u8]) -> AnswerDraft {
    AnswerDraft {
        picked: n.to_vec(),
        ..Default::default()
    }
}

fn words(text: &str) -> AnswerDraft {
    AnswerDraft {
        text: text.into(),
        ..Default::default()
    }
}

/// A board with goal 1, planning, set by the user.
fn planning() -> Board {
    let mut b = Board::new("/p");
    b.create_goal(set("Login"), &user(), &GoalRule::default(), 1)
        .unwrap();
    b
}

#[test]
fn the_lead_asks_the_user_questions_on_a_goal() {
    let mut b = planning();
    let db = q("Which database?", &["Postgres", "SQLite"]);
    // Only the lead asks.
    for who in [user(), worker("w1", "frontend"), Actor::System] {
        let e = b
            .ask_questions(1, vec![db.clone()], vec![], &who, 2)
            .unwrap_err();
        assert_eq!(e.code(), "denied", "{who:?}");
    }
    // What a question needs: its text, its why, two options or none, each
    // once; what it recommends is one of them; multi needs options.
    let bad = |d: QuestionDraft| {
        b.clone()
            .ask_questions(1, vec![d], vec![], &lead(), 2)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(bad(q(" ", &[])), "Question 1 needs its text.");
    let no_why = QuestionDraft {
        why: "".into(),
        ..db.clone()
    };
    assert_eq!(
        bad(no_why),
        "Question 1 needs its why: what its answer changes."
    );
    assert!(bad(q("x", &["Only"])).starts_with("Question 1 offers one option"));
    assert_eq!(bad(q("x", &["A", " a "])), "Question 1 offers «a» twice.");
    assert_eq!(bad(q("x", &["A", ""])), "Question 1's option 2 is empty.");
    assert!(bad(q("x", &["1", "2", "3", "4", "5", "6", "7"])).contains("at most 6"));
    let far = QuestionDraft {
        recommended: Some(3),
        ..db.clone()
    };
    assert_eq!(
        bad(far),
        "Question 1 recommends option 3: its options are 1 to 2."
    );
    let open = QuestionDraft {
        recommended: Some(1),
        ..q("Anything else?", &[])
    };
    assert!(bad(open).contains("offers none"));
    let multi = QuestionDraft {
        multi: true,
        ..q("Anything else?", &[])
    };
    assert!(bad(multi).contains("(multi) but offers none"));
    // At most three at a time; nothing at all is no call.
    let four = vec![db.clone(), db.clone(), db.clone(), db.clone()];
    let e = b.ask_questions(1, four, vec![], &lead(), 2).unwrap_err();
    assert!(e.to_string().starts_with("Ask at most 3 questions"));
    let e = b.ask_questions(1, vec![], vec![], &lead(), 2).unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert_eq!(
        b.ask_questions(9, vec![db.clone()], vec![], &lead(), 2)
            .unwrap_err()
            .code(),
        "not_found"
    );

    // Asked: numbered from 1, kept with the goal, open.
    let rec = QuestionDraft {
        recommended: Some(1),
        free_text: true,
        ..db.clone()
    };
    let c = b
        .ask_questions(1, vec![rec, q("Who signs in?", &[])], vec![], &lead(), 3)
        .unwrap();
    assert!(c.is(GoalChangeKind::Questions) && !c.is(GoalChangeKind::Unasked));
    assert_eq!(c.questions, [1, 2]);
    let g = b.goal(1).unwrap();
    assert_eq!(g.open_questions().count(), 2);
    assert_eq!(g.asking_since(), Some(3));
    let first = &g.questions[0];
    assert_eq!(
        (
            first.id,
            first.recommended,
            first.free_text,
            first.asked_by.as_str()
        ),
        (1, Some(1), true, "lead (lead)")
    );
    // An answer in words only: no free text flag kept for it.
    assert!(!g.questions[1].free_text && g.questions[1].options.is_empty());
    assert_eq!(b.goal_rows()[0].questions, 2);
    assert!(logged_goal(g, "asked", "questions 1, 2"));
    // The next ones go on from there.
    let c = b
        .ask_questions(1, vec![q("Dark mode?", &["Yes", "No"])], vec![], &lead(), 4)
        .unwrap();
    assert_eq!(c.questions, [3]);
}

fn logged_goal(g: &Goal, action: &str, detail: &str) -> bool {
    g.history
        .iter()
        .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
}

#[test]
fn the_user_answers_and_the_lead_withdraws() {
    let mut b = planning();
    let db = QuestionDraft {
        multi: false,
        ..q("Which database?", &["Postgres", "SQLite"])
    };
    let langs = QuestionDraft {
        multi: true,
        ..q("Which languages?", &["English", "Vietnamese", "French"])
    };
    b.ask_questions(
        1,
        vec![db, langs, q("Who signs in?", &[])],
        vec![],
        &lead(),
        2,
    )
    .unwrap();
    // Only the user answers.
    let e = b
        .answer_question(1, 1, picked(&[1]), &lead(), 3)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    // An answer it takes: an option it offers, one unless multi; words
    // where it offers none; something at all.
    let bad = |q: u64, a: AnswerDraft| {
        b.clone()
            .answer_question(1, q, a, &user(), 3)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        bad(1, picked(&[3])),
        "Question 1's options are 1 to 2: there is no option 3."
    );
    assert_eq!(bad(1, picked(&[1, 2])), "Question 1 takes one option.");
    assert_eq!(
        bad(3, picked(&[1])),
        "Question 3 offers no options: answer it in words (text)."
    );
    assert_eq!(bad(3, words(" ")), "Answer it in words (text).");
    assert!(bad(1, AnswerDraft::default()).starts_with("Pick an option"));
    assert_eq!(
        b.clone()
            .answer_question(1, 9, picked(&[1]), &user(), 3)
            .unwrap_err()
            .to_string(),
        "Goal 1 has no question 9."
    );

    // Answered: kept, closed, said back in words.
    let c = b
        .answer_question(1, 2, picked(&[2, 1, 2]), &user(), 4)
        .unwrap();
    assert!(c.is(GoalChangeKind::Answered));
    assert_eq!(c.questions, [2]);
    let q2 = &c.goal.questions[1];
    let a = q2.answer.as_ref().unwrap();
    assert_eq!(
        (a.picked.as_slice(), a.by.as_str()),
        (&[2, 1][..], "user (desktop)")
    );
    assert!(!q2.is_open());
    assert_eq!(
        q2.answer_words().as_deref(),
        Some("«Vietnamese» and «English»")
    );
    let with_note = AnswerDraft {
        picked: vec![1],
        text: "Hosted, please.".into(),
    };
    b.answer_question(1, 1, with_note, &user(), 5).unwrap();
    assert_eq!(
        b.goal(1).unwrap().questions[0].answer_words().as_deref(),
        Some("«Postgres», and wrote «Hosted, please.»")
    );
    // Once.
    assert_eq!(
        b.clone()
            .answer_question(1, 1, picked(&[2]), &user(), 6)
            .unwrap_err()
            .code(),
        "conflict"
    );

    // The lead takes back what needs no answer now: an open one only.
    let e = b
        .clone()
        .ask_questions(1, vec![], vec![1], &lead(), 6)
        .unwrap_err();
    assert!(e.to_string().contains("answered already"));
    let e = b
        .clone()
        .ask_questions(1, vec![], vec![7], &lead(), 6)
        .unwrap_err();
    assert_eq!(e.to_string(), "Goal 1 has no question 7.");
    let c = b.ask_questions(1, vec![], vec![3, 3], &lead(), 6).unwrap();
    assert!(c.is(GoalChangeKind::Withdrawn) && !c.is(GoalChangeKind::Questions));
    assert_eq!(c.questions, [3]);
    assert_eq!(b.goal(1).unwrap().open_questions().count(), 0);
    let e = b
        .clone()
        .answer_question(1, 3, words("Anyone"), &user(), 7)
        .unwrap_err();
    assert!(e.to_string().starts_with("The lead withdrew question 3"));
    let e = b
        .clone()
        .ask_questions(1, vec![], vec![3], &lead(), 7)
        .unwrap_err();
    assert!(e.to_string().contains("withdrawn already"));

    // An ended goal takes neither.
    b.ask_questions(1, vec![q("Last one?", &["Yes", "No"])], vec![], &lead(), 8)
        .unwrap();
    b.update_goal(
        1,
        to(GoalStatus::Cancelled),
        &user(),
        &GoalRule::default(),
        9,
    )
    .unwrap();
    assert_eq!(
        b.clone()
            .answer_question(1, 4, picked(&[1]), &user(), 10)
            .unwrap_err()
            .code(),
        "conflict"
    );
    assert_eq!(
        b.ask_questions(1, vec![q("More?", &["Yes", "No"])], vec![], &lead(), 10)
            .unwrap_err()
            .code(),
        "conflict"
    );
}

#[test]
fn what_was_passed_on_is_the_users_until_nothing_of_it_waits() {
    let shop = Actor::Leading("shop".into());
    let ask = |b: &mut Board, now: i64| {
        let one = vec![q("Which database?", &["Postgres", "SQLite"])];
        b.ask_questions(1, one, vec![], &lead(), now).unwrap();
        b.pass_on(1, &shop, now).unwrap();
        assert!(b.goal(1).unwrap().for_user);
    };
    // Answered, or withdrawn: what comes next is not theirs by that.
    let mut b = planning();
    ask(&mut b, 2);
    b.answer_question(1, 1, picked(&[1]), &user(), 3).unwrap();
    assert!(!b.goal(1).unwrap().for_user);
    ask(&mut b, 4);
    let more = vec![q("And the cache?", &["None", "Redis"])];
    b.ask_questions(1, more, vec![2], &lead(), 5).unwrap();
    assert!(b.goal(1).unwrap().for_user, "one more waits with it");
    b.ask_questions(1, vec![], vec![3], &lead(), 6).unwrap();
    assert!(!b.goal(1).unwrap().for_user);
}

#[test]
fn a_plan_waits_for_the_answers_to_its_questions() {
    let rule = GoalRule {
        by_user: true,
        ..Default::default()
    };
    let mut b = planning();
    let db = q("Which database?", &["Postgres", "SQLite"]);
    // The lead asked for the plan's approval; a question takes it back.
    b.update_goal(1, to(GoalStatus::Active), &lead(), &rule, 2)
        .unwrap();
    assert_eq!(b.goal(1).unwrap().asked_at, Some(2));
    let c = b
        .ask_questions(1, vec![db.clone()], vec![], &lead(), 3)
        .unwrap();
    assert!(c.is(GoalChangeKind::Unasked));
    assert_eq!(c.goal.asked_at, None);
    assert!(logged_goal(&c.goal, "ask taken back", "questions first"));
    // While it waits for an answer, the lead does not ask again — nor, in a
    // team whose lead approves plans, approve it.
    for r in [rule.clone(), GoalRule::default()] {
        let e = b
            .clone()
            .update_goal(1, to(GoalStatus::Active), &lead(), &r, 4)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains("\"withdraw\": [1]"), "{e}");
    }
    // The user may approve it as it is.
    let mut mine = b.clone();
    let c = mine
        .update_goal(1, to(GoalStatus::Active), &user(), &rule, 4)
        .unwrap();
    assert_eq!(c.goal.status, GoalStatus::Active);
    // Answered, the lead asks again.
    b.answer_question(1, 1, picked(&[2]), &user(), 5).unwrap();
    let c = b
        .update_goal(1, to(GoalStatus::Active), &lead(), &rule, 6)
        .unwrap();
    assert!(c.is(GoalChangeKind::Asked));
}

#[test]
fn a_goal_keeps_a_bounded_number_of_questions() {
    let mut b = planning();
    let three = || {
        vec![
            q("One?", &["Yes", "No"]),
            q("Two?", &["Yes", "No"]),
            q("Three?", &["Yes", "No"]),
        ]
    };
    for at in 0..4 {
        b.ask_questions(1, three(), vec![], &lead(), 2 + at)
            .unwrap();
    }
    assert_eq!(b.goal(1).unwrap().open_questions().count(), 12);
    let e = b
        .clone()
        .ask_questions(1, vec![q("More?", &["Yes", "No"])], vec![], &lead(), 9)
        .unwrap_err();
    assert!(e.to_string().contains("at most 12 wait at once"), "{e}");
    // Withdrawing one in the same call makes room for it.
    b.ask_questions(1, vec![q("More?", &["Yes", "No"])], vec![1], &lead(), 9)
        .unwrap();
    // At most 40 kept, answered or not.
    let mut n = 13;
    while b.goal(1).unwrap().questions.len() < MAX_QUESTIONS {
        let open: Vec<u64> = b.goal(1).unwrap().open_questions().map(|q| q.id).collect();
        b.answer_question(1, open[0], picked(&[1]), &user(), n)
            .unwrap();
        b.ask_questions(1, vec![q("Again?", &["Yes", "No"])], vec![], &lead(), n)
            .unwrap();
        n += 1;
    }
    let open: Vec<u64> = b.goal(1).unwrap().open_questions().map(|q| q.id).collect();
    b.answer_question(1, open[0], picked(&[1]), &user(), n)
        .unwrap();
    let e = b
        .ask_questions(1, vec![q("Again?", &["Yes", "No"])], vec![], &lead(), n)
        .unwrap_err();
    assert!(e.to_string().contains("at most 40 are kept"), "{e}");
}

#[test]
fn a_goal_without_questions_is_written_as_before() {
    let mut b = planning();
    let before = serde_json::to_value(b.goal(1).unwrap()).unwrap();
    assert!(before.get("questions").is_none());
    let row = serde_json::to_value(&b.goal_rows()[0]).unwrap();
    assert!(row.get("questions").is_none());
    b.ask_questions(
        1,
        vec![q("Which database?", &["Postgres", "SQLite"])],
        vec![],
        &lead(),
        2,
    )
    .unwrap();
    let v = serde_json::to_value(b.goal(1).unwrap()).unwrap();
    assert_eq!(
        v["questions"][0],
        serde_json::json!({
            "id": 1,
            "text": "Which database?",
            "options": ["Postgres", "SQLite"],
            "why": "It decides the schema.",
            "askedAt": 2,
            "askedBy": "lead (lead)",
        })
    );
    // A field a newer version writes is kept.
    let mut newer = v.clone();
    newer["questions"][0]["urgent"] = serde_json::json!(true);
    let g: Goal = serde_json::from_value(newer).unwrap();
    assert_eq!(
        serde_json::to_value(&g).unwrap()["questions"][0]["urgent"],
        true
    );
}
