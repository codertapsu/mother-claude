//! The built-ins for a project that is there already: keeping it healthy,
//! moving it to something else, and closing its holes.

use super::*;

/// A lead whose reviewer has the id `by`, then the lead itself: the stages
/// of a built-in whose review looks for one thing (`focus`).
fn looked_at_by(by: &str, id: &str, focus: &str, then: &str) -> Option<Review> {
    let mut review = reviewer_then_lead()?;
    review.stages[0] = Stage {
        id: id.into(),
        by: by.into(),
        focus: focus.into(),
        // What it writes down (a map, a finding) is the lead's to judge.
        classes: classes(&["implement", "test", "fix"]),
        ..Default::default()
    };
    review.stages[1].focus = then.into();
    Some(review)
}

/// How the work on a project with tests comes together: on main, the lead
/// running them.
fn tested_onto_main() -> Integration {
    Integration {
        branch: Some("main".into()),
        merge_by: Some("lead".into()),
        gate: Some("npm test".into()),
        review: Some(true),
        ..Default::default()
    }
}

/// A project kept healthy with small changes: packages, flaky tests,
/// warnings, dead code — once, or every week by the routines it comes with.
pub(super) fn maintenance_crew() -> Template {
    let lead = lead(
        "lead",
        "Maintainer",
        "Takes stock, orders the work by what it saves, and accepts each change.",
        "You keep a project healthy with many small, safe changes, so that nothing large has to \
         be repaired at once. Take stock first, in docs/maintenance.md: what is out of date, what \
         has a known hole, which tests fail now and then, what gives warnings, what nobody uses, \
         each with what happens when it stays as it is. What can be used against the project \
         comes first, then what fails, then what is merely old.\n\n\
         - One task, one change: a package with what belongs to it, one flaky test, one warning. \
         Updates that only fix bugs may go together.\n\
         - A large step in a version gets a task of its own, written from the package's own notes \
         on what changed, with the places in this project it touches.\n\
         - Nothing changes what people see or what other programs rely on, unless your user \
         agreed to it: ask before such a task starts.\n\
         - Nobody quiets a problem instead of solving it: no test skipped, no warning switched \
         off, no version held back without a note that says why and until when.\n\n\
         Your report says what is healthier than before, with numbers, and what you left alone \
         and why.",
        &["docs/**", "*.md"],
        &["plan", "review"],
    );
    let updater = RoleDef {
        worktree: true,
        ..coder(
            "updater",
            "Updater",
            "Brings packages and tools up to date, one step at a time, in its own worktree.",
            "You bring the project's packages and tools up to date, one task at a time. Read what \
             changed between the version here and the new one in the package's own notes, and \
             look for each changed thing in this project before you touch a version. Change the \
             version with the project's own package manager, so that its lock file changes with \
             it, then build and run every test. Name in your report what came along: each new \
             package, and who publishes it. When an update breaks something, repair it here if \
             that is small; otherwise report what it takes. Never force a version past a \
             conflict, and update nothing your task does not name.",
        )
    };
    let fixer = RoleDef {
        worktree: true,
        ..coder(
            "fixer",
            "Fixer",
            "Repairs flaky tests, warnings and dead code at their cause, in its own worktree.",
            "You repair what wears a project down: tests that fail now and then, warnings, dead \
             code, scripts that no longer run. See it happen first: run a flaky test, alone and \
             among the others, until it fails, and find the cause (the time, the order, something \
             shared, the network). A longer wait, a second try or a skipped test is no repair. \
             Before you delete something, show that nothing uses it: search for its name \
             everywhere, in settings and scripts too.",
        )
    };
    let reviewer = reviewer(
        "Reads each change before the lead does; changes nothing.",
        "You review each change before the lead accepts it. You change nothing. Of an update, look \
         at what the lock file brings in, and whether the places the package's notes speak of \
         were looked at here. Of a repair, whether the cause is gone or only its symptom.",
    );
    Template {
        id: "maintenance-crew".into(),
        name: "Maintenance crew".into(),
        description: "Keeps a project healthy with small changes: packages brought up to date, \
                      known holes closed, flaky tests and warnings repaired at their cause, each \
                      one tested and reviewed. Run it once, or tick its routines and it files the \
                      work every week by itself. The tests run with npm test: change that as you \
                      start a team (Change more for this team)."
            .into(),
        category: category("software"),
        examples: vec![example(
            "A first round of care",
            "Start it on the project; its tests run with npm test (Change more for this team \
             changes the gate). Tick the routines you want to keep once it is done.",
            include_str!("../briefs/maintenance-crew.md"),
            "docs/maintenance.md with what the project needs, in order; the safe half of it done, \
             each change tested and reviewed; and a question about each one that somebody would \
             notice.",
        )],
        roles: vec![lead, updater, fixer, reviewer],
        integration: tested_onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        routines: vec![
            weekly(
                1,
                "07:00",
                RoutineTask {
                    title: "This week's updates".into(),
                    goal: "List what is out of date (npm outdated, or this project's own way). \
                           Take the updates that only fix bugs, together; build, and run every \
                           test. Of the larger ones propose the one that matters most as a task \
                           of its own, with what its notes say changed and where this project \
                           uses it."
                        .into(),
                    acceptance: vec![
                        "Every test passes with the new versions.".into(),
                        "Your summary names each update you left, and why.".into(),
                    ],
                    role: Some("updater".into()),
                    class: Some("implement".into()),
                    ..Default::default()
                },
            ),
            weekly(
                3,
                "07:00",
                RoutineTask {
                    title: "Known holes in our packages".into(),
                    goal: "Look up the published advisories on the packages this project uses \
                           (npm audit, or its own way). For each: does this project use the part \
                           that has the hole, and where? Take the repaired version when there is \
                           one; when there is none, say what you would do instead."
                        .into(),
                    acceptance: vec![
                        "Each advisory is repaired, or explained with the file that shows why \
                         it does not reach us."
                            .into(),
                        "Every test passes.".into(),
                    ],
                    role: Some("updater".into()),
                    class: Some("fix".into()),
                    ..Default::default()
                },
            ),
            weekly(
                5,
                "07:00",
                RoutineTask {
                    title: "Tests that fail now and then".into(),
                    goal: "Run every test ten times. Find the cause of each one that did not pass \
                           every time and repair it, at most two; propose a task for each of the \
                           others. Say so when all of them passed."
                        .into(),
                    acceptance: vec![
                        "Each test you repaired passes 50 times in a row.".into(),
                        "No test was skipped, repeated or given more time to hide it.".into(),
                    ],
                    role: Some("fixer".into()),
                    class: Some("fix".into()),
                    ..Default::default()
                },
            ),
        ],
        ..Default::default()
    }
}

/// A project moved from what it is built on to something else, without
/// anybody noticing: mapped, what it does recorded in tests, then moved
/// slice by slice and compared with what it did before.
pub(super) fn migration() -> Template {
    let lead = lead(
        "lead",
        "Migration lead",
        "Plans the slices, keeps the project releasable after each, and accepts the work.",
        &format!(
            "You move a project from what it is built on to something else, without anybody who \
             uses it noticing. What it does stays exactly as it is, its oddities too: a wish to \
             change one is a task for afterwards. Take it in goals that follow each other \
             (team_goal without an id, `after` the one before):\n\n\
             1. **Map and record.** The cartographer maps the old code, the test writer records \
             what it does today in tests. Then write docs/migration/plan.md: from what to what and \
             why, the slices and their order, how old and new run side by side meanwhile, how a \
             slice is taken back, and when the old one goes.\n\
             2. **The first slice,** a thin one through every layer: it shows whether the way \
             works, and sets the form the others take.\n\
             3. **The others,** each small enough to read in one go, and only once tests record \
             what it does. After each the project builds, runs and could be released.\n\
             4. **The old code goes** last, in tasks of its own, once nothing calls it.\n\n\
             Give the map's tasks the class \"other\", so they run on their role's own model. \
             {OWN_WORK_IS_A_TASK} Keep the plan true: which slice waits, is under way or moved. \
             Stop and ask your user as soon as a slice needs a change somebody would notice."
        ),
        &["docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let cartographer = RoleDef {
        worktree: true,
        ..writer(
            "cartographer",
            "Cartographer",
            "Maps the old code: its parts, what they rely on, and what no document says.",
            "You map the old code before anybody moves it, in docs/migration/: its parts and what \
             each does, who calls whom, what comes in and goes out (files, tables, requests, \
             messages), what runs by the clock, the settings it reads, and what nobody uses any \
             more. Look for what no document says: default values, the order things happen in, \
             time zones, rounding, text encodings, what an error does, who relies on a mistake. \
             For each part: how large it is, which tests cover it, how hard it is to move. Every \
             statement with its file and line; what the code does not show is a question for the \
             lead, not a guess.",
            "sonnet",
            "high",
            &["docs/migration/**"],
            &[OTHER_CLASS],
        )
    };
    let test_writer = RoleDef {
        worktree: true,
        paths: classes(&[
            "tests/**",
            "test/**",
            "**/__tests__/**",
            "**/*.test.*",
            "**/*.spec.*",
        ]),
        ..coder(
            "test-writer",
            "Test writer",
            "Records what the old code does today, in tests that run on the new one too.",
            "You record what the old code does today, before it moves, in tests that call it from \
             outside (its interface, its command, its page), so that the same tests run on the \
             old and the new. Take real examples, the edges (empty, very large, wrong, twice at \
             the same time) and whatever the map calls odd. What the code does counts as right \
             here, even where it looks wrong: record it, and list it for the lead. A test has to \
             fail when what it records changes: expect something else once in each, and see it \
             fail. You change no code but tests.",
        )
    };
    let migrator = |n: u8| RoleDef {
        kind: Some("migrator".into()),
        worktree: true,
        ..coder(
            &format!("migrator-{n}"),
            &format!("Migrator {n}"),
            "Moves one slice at a time, old and new side by side, in its own worktree.",
            "You move one slice at a time, as docs/migration/plan.md says: the new one is used \
             where the slice has moved, the old one stays there to go back to. What it does stays \
             the same to the letter; an improvement you see is a proposal (task_create), never \
             part of the move. Never change a test that records the old behaviour to make it pass: \
             when it cannot pass, say why and ask. Take the form the slices before yours have.",
        )
    };
    let parity = RoleDef {
        id: "parity-reviewer".into(),
        title: "Parity reviewer".into(),
        // (It runs the tests: at the change it reads, not in the home folder.)
        worktree: true,
        ..reviewer(
            "Compares each moved slice with what it did before; changes nothing.",
            "You check that a moved slice does what the old one did. You change nothing. Read the \
             old and the new beside each other, branch by branch: defaults, order, errors, \
             rounding, empty values, what is written and logged. Run the tests that record it on \
             both where you can, and compare what the two give for the same input. Look at the \
             tests too: one that was changed, loosened or taken out is a finding. So is a better \
             behaviour: it belongs in a task of its own. Of a goal that only maps and records, \
             look up in the code what the map says where it matters most, and whether the tests \
             record it.",
        )
    };
    Template {
        id: "migration".into(),
        name: "Migration & modernisation".into(),
        description: "Moves a project from what it is built on to something else, without anybody \
                      noticing: a cartographer maps the old code, a test writer records in tests \
                      what it does today, two migrators move it slice by slice, and a parity \
                      reviewer compares each slice with what it did before. The project can be \
                      released after every one. The tests run with npm test: change that as you \
                      start a team (Change more for this team)."
            .into(),
        category: category("software"),
        examples: vec![example(
            "From JavaScript to TypeScript, folder by folder",
            "Start it on the project you want to move; it builds, and its tests run with npm test \
             (Change more for this team changes the gate).",
            include_str!("../briefs/migration.md"),
            "A map of the project, tests that record what it does today, a plan of slices you \
             approved, and the slices moved one after the other, each compared with what it did \
             before; the old settings gone at the end.",
        )],
        roles: vec![
            lead,
            cartographer,
            test_writer,
            migrator(1),
            migrator(2),
            parity,
        ],
        flow: vec![
            handoff("cartographer", "lead", "the map, and its open questions"),
            handoff("cartographer", "test-writer", "what no document says"),
            handoff("test-writer", "migrator-1", "the tests a slice has to pass"),
            handoff("test-writer", "migrator-2", "the tests a slice has to pass"),
        ],
        integration: tested_onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: looked_at_by(
            "parity-reviewer",
            "parity",
            "Does it do exactly what the old one did, and do the tests still show that? Of a map \
             and its tests: do they say what the code does?",
            "Does it follow the plan, and could the project be released as it is now?",
        ),
        ..Default::default()
    }
}

/// The user's own project looked at for holes and repaired: a scope they
/// confirm, two auditors, a fixer who shows each hole with a test first, and
/// a verifier who tries to get round every repair.
pub(super) fn security_review() -> Template {
    let lead = lead(
        "lead",
        "Security lead",
        "Sets what is looked at, ranks what is found, and accepts each repair.",
        &format!(
            "You have your user's own project looked at for security holes, and repaired. Take it \
             in goals that follow each other (team_goal without an id, `after` the one \
             before):\n\n\
             1. **What there is to protect.** Write security/scope.md: what somebody could want \
             here (data, money, access), who, every place where something comes in from outside, \
             who may do what and where that is decided, what the project trusts, and which parts \
             are looked at and which are not.\n\
             2. **Look.** A task for each area (who may do what, what comes in, sign-in and \
             sessions, secrets, packages, settings, what is logged), of the class \"other\", so it \
             runs on its role's own model, with the files it covers. Then rank what was found in \
             security/report.md by what somebody could do with it and how easily, and ask your \
             user on the next goal which are repaired now (team_goal, ask).\n\
             3. **Repair,** the worst first, a task for each hole.\n\n\
             {OWN_WORK_IS_A_TASK}\n\n\
             Only this project, in its code and on this computer: nobody tries anything on a \
             running system, on somebody else's service or with a real account. A secret somebody \
             finds is named by its place and never written down; tell your user at once, so they \
             change it. security/ describes holes that are still open: tell your user not to push \
             it to a public repository. Your report says what was looked at and how, what was \
             found and repaired, what stays and why, and what needs somebody from outside."
        ),
        &["security/*.md", "docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let auditor = |n: u8| RoleDef {
        kind: Some("auditor".into()),
        worktree: true,
        ..writer(
            &format!("auditor-{n}"),
            &format!("Auditor {n}"),
            "Looks for holes in one area at a time, and writes down how each could be used.",
            "You look for holes in one area of the project at a time, in its code and its \
             settings on this computer. Follow what comes in from outside to the place where it \
             does something: who checked it, and what if it is missing, much longer, somebody \
             else's, or sent twice? Ask at every door who may go through and where that is \
             decided. Read what is there rather than judge by names.\n\n\
             Write a file for each finding in security/findings/ (the area and a number): where \
             (file and line), what somebody would do step by step and what they would get, what \
             they need for it, the smallest repair, and how sure you are: shown by a test you \
             ran here and put beside the finding, or read in the code. Report what you looked at \
             and found sound as well, or nobody knows. Never try anything on a running system or \
             on somebody else's service, and \
             never write down a secret: name its place.",
            "opus",
            "high",
            &["security/findings/**"],
            &[OTHER_CLASS],
        )
    };
    let fixer = RoleDef {
        worktree: true,
        ..coder(
            "fixer",
            "Fixer",
            "Closes one hole at a time, with a test that shows it first, in its own worktree.",
            "You close one hole at a time: first a test that does what somebody with bad \
             intentions would do and gets through, then the smallest repair at its cause, after \
             which it no longer gets through. Look for the same mistake elsewhere in the project, \
             and propose a task for each place yours does not name. Refuse what nobody allowed, \
             say little in an error, and keep everything working for those who may. No new package \
             for what a few lines do.",
        )
    };
    let verifier = RoleDef {
        id: "verifier".into(),
        title: "Verifier".into(),
        // (It runs the tests: at the repair it reads, not in the home folder.)
        worktree: true,
        ..reviewer(
            "Tries to get round each repair before the lead accepts it; changes nothing.",
            "You check each repair before the lead accepts it. You change nothing. Try to get \
             round it: another way in, another spelling, another order, two requests at once, \
             data from before the repair. Does the test show the hole, or only one example of it? \
             Does it still work for those who may? Read the code and run the project's tests, \
             never anything on a running system; what only that would show goes in cannotVerify. \
             Of a goal that only looked, open the worst findings: are they real, is their order \
             right, and which place was not looked at?",
        )
    };
    Template {
        id: "security-review".into(),
        name: "Security review & hardening".into(),
        description: "Looks for security holes in a project of yours and closes them. You confirm \
                      what is looked at; two auditors read it area by area and write down how \
                      each hole could be used and repaired; you choose what is repaired; a fixer \
                      shows each hole with a test before closing it, and a verifier tries to get \
                      round every repair. It reads your code on this computer and tries nothing \
                      on a running system."
            .into(),
        category: category("software"),
        examples: vec![example(
            "A web application before it goes online",
            "Start it on the project; its tests run with npm test (Change more for this team \
             changes the gate). Know which data it keeps, and who may see it.",
            include_str!("../briefs/security-review.md"),
            "What there is to protect, a file for each hole with how it could be used, a ranked \
             list you choose from, a test and a reviewed repair for each one you chose, and a \
             report of what was looked at, what stays, and what somebody from outside should \
             try.",
        )],
        roles: vec![lead, auditor(1), auditor(2), fixer, verifier],
        flow: vec![
            handoff("lead", "auditor-1", "what there is to protect"),
            handoff("lead", "auditor-2", "what there is to protect"),
            handoff("auditor-1", "fixer", "the findings chosen for repair"),
            handoff("auditor-2", "fixer", "the findings chosen for repair"),
        ],
        integration: tested_onto_main(),
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: looked_at_by(
            "verifier",
            "verified",
            "Is the hole closed, by whatever way one tries, and does it still work for those who \
             may? Of findings alone: are the worst ones real, and in the right order?",
            "Is it the smallest repair of the cause, and is the same mistake nowhere else?",
        ),
        ..Default::default()
    }
}
