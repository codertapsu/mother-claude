//! Rulings of the lead and the user.

use super::*;

fn rules(decided: &str) -> TaskPatch {
    TaskPatch {
        ruling: Some(ruling(decided)),
        ..Default::default()
    }
}

#[test]
fn the_lead_and_the_user_record_rulings() {
    let mut b = Board::new("/p");
    let active = GoalDraft {
        status: Some(GoalStatus::Active),
        ..set("Login")
    };
    let g = b
        .create_goal(active, &user(), &GoalRule::default(), 1)
        .unwrap()
        .goal
        .id;
    let t = b
        .create(
            TaskDraft {
                goal_id: Some(g),
                ..draft("A", "frontend")
            },
            &lead(),
            &roles(),
            2,
        )
        .unwrap()
        .task
        .id;
    let w = worker("w1", "frontend");
    b.claim(t, &w, &roles(), 3).unwrap();
    // A worker never rules: it says what it needs.
    let refused = b.update(t, rules("REST"), &w, &roles(), 4).unwrap_err();
    assert_eq!(refused.code(), "denied");
    assert!(refused.to_string().contains("(blocked, need)"), "{refused}");
    // Each part of a ruling is needed.
    for r in [
        Ruling {
            decided: " ".into(),
            ..ruling("x")
        },
        Ruling {
            why: String::new(),
            ..ruling("x")
        },
        Ruling {
            cost_if_wrong: String::new(),
            ..ruling("x")
        },
    ] {
        let patch = TaskPatch {
            ruling: Some(r),
            ..Default::default()
        };
        assert_eq!(
            b.update(t, patch, &lead(), &roles(), 4).unwrap_err().code(),
            "invalid_arguments"
        );
    }
    // Refused with the rest of its change: nothing is recorded.
    let bad = TaskPatch {
        priority: Some(9),
        ..rules("REST")
    };
    assert!(b.update(t, bad, &lead(), &roles(), 4).is_err());
    assert!(b.decisions.is_empty());
    // The lead rules on a task: kept with the task's goal, and in its
    // history.
    let c = b.update(t, rules("REST"), &lead(), &roles(), 5).unwrap();
    assert_eq!(c.kinds, [ChangeKind::Ruled]);
    assert!(logged(
        &c.task,
        "ruling",
        "REST (why: The API has it already; if it is wrong: A day to switch)"
    ));
    assert_eq!(c.task.status, TaskStatus::Claimed, "nothing else changes");
    assert_eq!(
        serde_json::to_value(&b.decisions).unwrap(),
        serde_json::json!([{
            "at": 5, "by": "lead (lead)", "task": t, "goal": g, "decided": "REST",
            "why": "The API has it already", "costIfWrong": "A day to switch"
        }])
    );
    // The user rules on the goal; a worker cannot.
    let on_goal = |decided: &str| GoalPatch {
        ruling: Some(ruling(decided)),
        ..Default::default()
    };
    assert_eq!(
        b.update_goal(g, on_goal("x"), &w, &GoalRule::default(), 6)
            .unwrap_err()
            .code(),
        "denied"
    );
    let c = b
        .update_goal(
            g,
            on_goal("No social login"),
            &user(),
            &GoalRule::default(),
            6,
        )
        .unwrap();
    assert_eq!(c.kinds, [GoalChangeKind::Ruled]);
    assert_eq!(
        c.goal.history.last().unwrap().detail.as_deref(),
        Some("No social login (why: The API has it already; if it is wrong: A day to switch)")
    );
    let d = &b.decisions[1];
    assert_eq!(
        (d.by.as_str(), d.task, d.goal),
        ("user (desktop)", None, Some(g))
    );
    // Read by goal (its tasks' rulings with it) and by task.
    assert_eq!(b.decisions_for(Some(g), None).len(), 2);
    assert_eq!(b.decisions_for(None, Some(t)).len(), 1);
    assert_eq!(b.decisions_for(Some(g), Some(t)).len(), 1);
    assert!(b.decisions_for(Some(g + 1), None).is_empty());
    // The last ones kept.
    for i in 0..MAX_DECISIONS {
        b.update(t, rules(&format!("r{i}")), &lead(), &roles(), 10 + i as i64)
            .unwrap();
    }
    assert_eq!(b.decisions.len(), MAX_DECISIONS);
    assert_eq!(b.decisions[0].decided, "r0");
    // A board without rulings is written as before.
    let plain = serde_json::to_value(Board::new("/q")).unwrap();
    assert!(plain.get("decisions").is_none(), "{plain}");
}
