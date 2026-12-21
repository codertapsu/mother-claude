//! A task's deliverables: the files its packet names, checked by Mother
//! Claude at its `task_done` — `done` refused while one is missing, empty,
//! unchanged or no file; a check that could not run never refuses.

use super::*;

fn delivered(path: &str, state: DeliveredState) -> Delivered {
    Delivered {
        path: path.into(),
        state,
        bytes: 12,
        ..Default::default()
    }
}

fn with_files(found: Vec<Delivered>) -> TaskReport {
    TaskReport {
        delivered: found,
        ..report(&[])
    }
}

#[test]
fn a_task_names_the_files_it_must_deliver() {
    let ok =
        |given: &[&str]| deliverables_of(&given.iter().map(|g| g.to_string()).collect::<Vec<_>>());
    assert_eq!(
        ok(&[" reports/final.md ", "./notes.md", "", "reports/final.md"]).unwrap(),
        vec!["reports/final.md".to_string(), "notes.md".to_string()]
    );
    for bad in [
        "../outside.md",
        "/etc/passwd",
        ".git/config",
        "a/../../b.md",
        "a//b.md",
        "tab\there.md",
    ] {
        let e = ok(&[bad]).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments", "{bad}");
        assert!(
            e.to_string().contains("is no path in its role's folder"),
            "{bad}: {e}"
        );
    }
    assert_eq!(
        ok(&["docs\\report.md"]).unwrap_err().to_string(),
        "Deliverable \"docs\\\\report.md\": write it with / between folders."
    );
    let eleven: Vec<String> = (0..11).map(|i| format!("f{i}.md")).collect();
    assert!(deliverables_of(&eleven)
        .unwrap_err()
        .to_string()
        .starts_with("A task names at most 10 files to deliver"));
    let long = format!("{}.md", "a".repeat(300));
    assert!(ok(&[&long]).is_err());

    // Written with the task, changed only by the lead or the user, and
    // refused before anything changes.
    let mut b = Board::new("/p");
    let mut d = draft("Report", "frontend");
    d.deliverables = vec!["report.md".into()];
    let t = b.create(d, &lead(), &roles(), 1).unwrap().task;
    assert_eq!(t.deliverables, vec!["report.md".to_string()]);
    let mut bad = draft("Bad", "frontend");
    bad.deliverables = vec!["../x.md".into()];
    assert!(b.create(bad, &lead(), &roles(), 1).is_err());
    assert_eq!(b.tasks.len(), 1, "nothing was written");
    let set_to = |d: &[&str]| TaskPatch {
        deliverables: Some(d.iter().map(|d| d.to_string()).collect()),
        ..Default::default()
    };
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();
    let e = b
        .update(1, set_to(&["other.md"]), &w1, &roles(), 3)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    let e = b
        .update(
            1,
            TaskPatch {
                note: Some("half way".into()),
                ..set_to(&["/abs.md"])
            },
            &lead(),
            &roles(),
            3,
        )
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert!(b.get(1).unwrap().progress.is_empty(), "nothing changed");
    let c = b
        .update(
            1,
            set_to(&["report.md", "summary.md"]),
            &lead(),
            &roles(),
            4,
        )
        .unwrap();
    assert_eq!(c.task.deliverables, vec!["report.md", "summary.md"]);
    assert!(c.is(ChangeKind::Edited));
    let c = b.update(1, set_to(&[]), &user(), &roles(), 5).unwrap();
    assert!(c.task.deliverables.is_empty());
}

#[test]
fn done_needs_each_file_it_delivers_there() {
    let mut b = Board::new("/p");
    let mut d = draft("Report", "frontend");
    d.deliverables = vec!["report.md".into(), "notes.md".into(), "chart.png".into()];
    b.create(d, &lead(), &roles(), 1).unwrap();
    let rule = ReviewRule::plain(true);
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();
    let e = b
        .finish_as(
            1,
            with_files(vec![
                delivered("chart.png", DeliveredState::Unchanged),
                delivered("report.md", DeliveredState::Ok),
                delivered("notes.md", DeliveredState::Missing),
            ]),
            Outcome::Done,
            false,
            &rule,
            &w1,
            3,
        )
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert_eq!(
        e.to_string(),
        "Not every file task 1 names to deliver is there in its work: notes.md is missing; \
         chart.png is unchanged since the task started. Outcome \"done\" needs each one there, \
         not empty and changed by this task (in its role's folder; in a worktree of its own, \
         committed). When one cannot be, the honest outcome is \"doneWithConcerns\", with your \
         concerns, or \"failed\"."
    );
    for (state, said) in [
        (DeliveredState::Empty, "report.md is empty"),
        (
            DeliveredState::NotAFile,
            "report.md is a link or a folder, not a file",
        ),
    ] {
        let e = b
            .finish_as(
                1,
                with_files(vec![delivered("report.md", state)]),
                Outcome::Done,
                false,
                &rule,
                &w1,
                3,
            )
            .unwrap_err();
        assert!(e.to_string().contains(said), "{e}");
    }
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Claimed);
    assert!(b.get(1).unwrap().result.is_none());

    // What could not be checked never refuses: kept in the task's order,
    // one for each file, nothing else a caller sent.
    let mut extra = delivered("report.md", DeliveredState::Ok);
    extra.extra = [("by".to_string(), serde_json::json!("w1"))].into();
    let c = b
        .finish_as(
            1,
            with_files(vec![
                delivered("elsewhere.md", DeliveredState::Missing),
                extra,
                delivered("chart.png", DeliveredState::NotChecked),
            ]),
            Outcome::Done,
            false,
            &rule,
            &w1,
            4,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    let kept = &c.task.result.as_ref().unwrap().delivered;
    let states: Vec<(&str, DeliveredState)> =
        kept.iter().map(|d| (d.path.as_str(), d.state)).collect();
    assert_eq!(
        states,
        vec![
            ("report.md", DeliveredState::Ok),
            ("notes.md", DeliveredState::NotChecked),
            ("chart.png", DeliveredState::NotChecked),
        ]
    );
    assert!(kept[0].extra.is_empty());
    assert_eq!(
        delivered_line(kept).unwrap(),
        "Files it delivers, as Mother Claude found them: report.md (12 bytes); notes.md was not \
         checked; chart.png was not checked."
    );
}

#[test]
fn an_honest_outcome_is_never_refused_for_its_files() {
    let mut b = Board::new("/p");
    for t in ["A", "B"] {
        let mut d = draft(t, "frontend");
        d.deliverables = vec!["report.md".into()];
        b.create(d, &lead(), &roles(), 1).unwrap();
    }
    let rule = ReviewRule::plain(true);
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();
    let missing = || with_files(vec![delivered("report.md", DeliveredState::Missing)]);
    let c = b
        .finish_as(
            1,
            TaskReport {
                concerns: vec!["The data source was down".into()],
                ..missing()
            },
            Outcome::DoneWithConcerns,
            true,
            &rule,
            &w1,
            3,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    assert_eq!(
        c.task.result.unwrap().delivered[0].state,
        DeliveredState::Missing
    );
    let w2 = worker("w2", "frontend");
    b.claim(2, &w2, &roles(), 2).unwrap();
    let c = b
        .finish_as(2, missing(), Outcome::Failed, true, &rule, &w2, 3)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Failed);
    // A task that names none takes no check.
    let mut b = Board::new("/p");
    b.create(draft("C", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.claim(1, &w1, &roles(), 2).unwrap();
    let c = b
        .finish_as(1, missing(), Outcome::Done, true, &rule, &w1, 3)
        .unwrap();
    assert!(c.task.result.unwrap().delivered.is_empty());
}

#[test]
fn a_plan_without_deliverables_keeps_its_revision() {
    let mut b = Board::new("/p");
    b.create_goal(set("Report"), &user(), &GoalRule::default(), 1)
        .unwrap();
    let mut d = draft("Write it", "frontend");
    d.goal_id = Some(1);
    b.create(d, &lead(), &roles(), 2).unwrap();
    let t = b.get(1).unwrap().clone();
    // The revision as it was before tasks named deliverables.
    let before = {
        let tasks = vec![serde_json::json!({
            "id": t.id,
            "title": t.title,
            "goal": t.goal,
            "role": t.role,
            "kind": t.kind,
            "class": t.class,
            "priority": t.priority,
            "acceptance": t.acceptance,
            "files": t.files,
            "constraints": t.constraints,
            "dependsOn": t.depends_on,
        })];
        let g = b.goal(1).unwrap();
        let plan = serde_json::json!({ "brief": g.brief, "planRef": g.plan_ref, "tasks": tasks });
        crate::claude::secrets::sha256_hex(plan.to_string().as_bytes())[..16].to_string()
    };
    assert_eq!(b.plan_rev(1).unwrap(), before);
    b.update(
        1,
        TaskPatch {
            deliverables: Some(vec!["report.md".into()]),
            ..Default::default()
        },
        &lead(),
        &roles(),
        3,
    )
    .unwrap();
    assert_ne!(
        b.plan_rev(1).unwrap(),
        before,
        "a file to deliver is part of the plan"
    );
}

#[test]
fn an_older_build_keeps_a_task_and_its_files_as_they_were() {
    let mut b = Board::new("/p");
    let mut d = draft("Report", "frontend");
    d.deliverables = vec!["report.md".into()];
    b.create(d, &lead(), &roles(), 1).unwrap();
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();
    let mut found = delivered("report.md", DeliveredState::Ok);
    found.blob = Some("a".repeat(40));
    b.finish_as(
        1,
        with_files(vec![found]),
        Outcome::Done,
        false,
        &ReviewRule::plain(true),
        &w1,
        3,
    )
    .unwrap();
    let v = serde_json::to_value(b.get(1).unwrap()).unwrap();
    assert_eq!(v["deliverables"], serde_json::json!(["report.md"]));
    assert_eq!(
        v["result"]["delivered"],
        serde_json::json!([{"path": "report.md", "state": "ok", "bytes": 12, "blob": "a".repeat(40)}])
    );
    // A state a newer build writes reads as not checked: never as there.
    let mut newer = v.clone();
    newer["result"]["delivered"][0]["state"] = serde_json::json!("signed");
    let t: Task = serde_json::from_value(newer).unwrap();
    assert_eq!(
        t.result.unwrap().delivered[0].state,
        DeliveredState::NotChecked
    );
    // A task without files keeps its shape.
    let plain = serde_json::to_value(Task::default()).unwrap();
    assert!(plain.get("deliverables").is_none());
}
