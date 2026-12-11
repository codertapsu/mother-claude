//! The built-in templates (docs/TEAMS.md "Templates"): in code, never
//! changed by the user (a duplicate is theirs to edit).

use super::{
    handoff, Approvals, Approver, Example, FolderSlot, Integration, Review, RoleDef, Stage,
    Template, OTHER_CLASS,
};

/// What every coding worker's charter ends with.
const WORKER_HABITS: &str = "Work in small, reviewable steps. Run the tests that cover what you \
change before you report. When the packet is unclear or you need a file another role owns, \
ask the lead instead of guessing.";

/// An example of a built-in: its brief is one of the files in `briefs/`.
fn example(title: &str, setup: &str, brief: &str, outcome: &str) -> Example {
    Example {
        title: title.into(),
        setup: setup.into(),
        brief: brief.trim().into(),
        outcome: outcome.into(),
        ..Default::default()
    }
}

/// A built-in's category ([`super::CATEGORIES`]).
fn category(c: &str) -> Option<String> {
    Some(c.into())
}

#[allow(clippy::too_many_arguments)]
fn role(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    model: &str,
    effort: &str,
    mode: &str,
    paths: &[&str],
) -> RoleDef {
    RoleDef {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        charter: charter.into(),
        model: Some(model.into()),
        effort: Some(effort.into()),
        permission_mode: Some(mode.into()),
        paths: paths.iter().map(|p| p.to_string()).collect(),
        ..Default::default()
    }
}

fn classes(list: &[&str]) -> Vec<String> {
    list.iter().map(|c| c.to_string()).collect()
}

fn software_delivery() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Plans the work, writes task packets, reviews and integrates.",
        "You run the delivery of features on this project. Break each request into tasks one \
         role can finish alone, write a packet for each, and merge the work its review passed.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    let mut frontend = role(
        "frontend",
        "Frontend",
        "Builds the user interface.",
        &format!("You build the user interface: components, pages, styles. {WORKER_HABITS}"),
        "sonnet",
        "medium",
        "acceptEdits",
        &[
            "src/app/**",
            "src/components/**",
            "src/pages/**",
            "src/styles/**",
            "frontend/**",
            "web/**",
            "public/**",
        ],
    );
    frontend.worktree = true;
    frontend.budget_usd = Some(5.0);
    frontend.classes = classes(&["implement", "test", "fix"]);
    let mut backend = role(
        "backend",
        "Backend & API",
        "Builds the server side and the API.",
        &format!("You build the server side: the API, data and services. {WORKER_HABITS}"),
        "sonnet",
        "medium",
        "acceptEdits",
        &[
            "src/server/**",
            "src/api/**",
            "server/**",
            "backend/**",
            "api/**",
            "src-tauri/**",
            "migrations/**",
        ],
    );
    backend.worktree = true;
    backend.budget_usd = Some(5.0);
    backend.classes = classes(&["implement", "test", "fix"]);
    let mut scout = role(
        "scout",
        "Scout",
        "Finds things in the code and reports; changes nothing.",
        "You answer questions about the code base: where things are, how they work, what a \
         change would touch. You change nothing; report findings in task_done.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    scout.read_only = true;
    scout.classes = classes(&["search", "summarize", "classify"]);
    let reviewer = reviewer(
        "Reads the workers' changes before the lead does; changes nothing.",
        "You review the changes the frontend and the backend make, before the lead accepts \
         them. You change nothing.",
    );
    Template {
        id: "software-delivery".into(),
        name: "Software delivery".into(),
        description: "A lead with frontend and backend workers in their own worktrees, a \
                      read-only scout, and a reviewer who reads the workers' changes before the \
                      lead does. Adjust the paths to your project's layout (duplicate it first)."
            .into(),
        category: category("software"),
        examples: vec![example(
            "Saved filters, from the API to the page",
            "A web project with a frontend and an API whose tests run with npm test. The \
             frontend and backend roles change only the folders their paths name: duplicate the \
             template and adjust them to your project's layout first.",
            include_str!("briefs/software-delivery.md"),
            "Three API routes with their migration, Save and Saved on the orders page, and tests \
             for both; each task reviewed on its diff by the reviewer, then by the lead; your \
             verdict on the whole change. The work stays on main.",
        )],
        roles: vec![lead, frontend, backend, scout, reviewer],
        flow: vec![
            handoff("scout", "frontend", "what the code already does"),
            handoff("scout", "backend", "what the code already does"),
        ],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            gate: Some("npm test".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

/// A lead who writes the spec and a plan the user approves, two
/// implementers of one kind who share its queue, each in a worktree of its
/// own, and a reviewer who checks their changes against the spec.
fn spec_driven_delivery() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Writes the spec and the plan, and accepts the work against them.",
        "You write a spec before any code: agree the design with the user, commit it under \
         specs/, then split it into small tasks, each with the files it touches and the check \
         that proves it. Accept work only against the spec.",
        "opus",
        "high",
        "default",
        &["specs/**", "docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    let implementer = |n: u8| {
        let mut r = role(
            &format!("implementer-{n}"),
            &format!("Implementer {n}"),
            "Implements tasks of the approved plan, test first.",
            &format!(
                "You implement one task of the approved spec at a time: first a test that \
                 fails, then the code that makes it pass, then the checks the task names. \
                 {WORKER_HABITS}"
            ),
            "sonnet",
            "medium",
            "acceptEdits",
            &[],
        );
        r.kind = Some("implementer".into());
        r.worktree = true;
        r.budget_usd = Some(5.0);
        r.classes = classes(&["implement", "test", "fix"]);
        r
    };
    let reviewer = reviewer(
        "Checks the implementers' changes against the spec, then their quality; changes \
         nothing.",
        "You check the implementers' changes against the spec and their tasks before the lead \
         accepts them. You change nothing.",
    );
    Template {
        id: "spec-driven-delivery".into(),
        name: "Spec-driven delivery".into(),
        description: "A lead who writes the spec and a plan you approve, two implementers who \
                      share one queue, each in its own worktree, and a reviewer who checks their \
                      changes against the spec."
            .into(),
        category: category("software"),
        examples: vec![example(
            "csv-summary, a command-line tool built to a spec",
            "Start it on a new project: New project… on the start sheet makes an empty git \
             repository. Node.js 20 or later on this computer.",
            include_str!("briefs/spec-driven-delivery.md"),
            "specs/csv-summary.md, and a csv-summary command with its node:test tests: each \
             module built test first by one of the two implementers, checked against the spec by \
             the reviewer, then accepted by the lead.",
        )],
        roles: vec![lead, implementer(1), implementer(2), reviewer],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            gate: Some("npm test".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

/// One team across projects: the app it is started on, the API the app
/// talks to and, when there is one, a library both use — a worker in each,
/// in its own worktree there — and a reviewer who reads their changes.
fn several_projects() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Plans work that spans the projects, and accepts it.",
        "You plan work that spans several projects: first the contract between them (what one \
         asks of the other, and what it answers), then a task for each project in the order \
         they must land. Accept each against the contract.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    lead.add_folders = vec!["api".into(), "library".into()];
    let worker = |id: &str, title: &str, description: &str, charter: &str, folder: Option<&str>| {
        let mut r = role(
            id,
            title,
            description,
            &format!("{charter} {WORKER_HABITS}"),
            "sonnet",
            "medium",
            "acceptEdits",
            &[],
        );
        r.folder = folder.map(str::to_string);
        r.worktree = true;
        r.budget_usd = Some(5.0);
        r.classes = classes(&["implement", "test", "fix"]);
        r
    };
    let mut app = worker(
        "app",
        "App",
        "Works on the app, the project the team is started on.",
        "You build the app, the project this team was started on.",
        None,
    );
    // What the app calls, and what it uses, to read.
    app.add_folders = vec!["api".into(), "library".into()];
    let mut api = worker(
        "api",
        "API",
        "Works on the API, in its own project.",
        "You build the API the app talks to, in its own project.",
        Some("api"),
    );
    api.add_folders = vec!["library".into()];
    let library = worker(
        "library",
        "Library",
        "Works on the library the app and the API share.",
        "You build the library the app and the API share, in its own project.",
        Some("library"),
    );
    let mut reviewer = reviewer(
        "Reads the workers' changes in each project before the lead does; changes nothing.",
        "You review the changes made in each of the projects before the lead accepts them. You \
         change nothing.",
    );
    reviewer.add_folders = vec!["api".into(), "library".into()];
    let slot = |id: &str, title: &str, description: &str, optional: bool| FolderSlot {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        optional,
        ..Default::default()
    };
    Template {
        id: "several-projects".into(),
        name: "Several projects".into(),
        description: "One team across projects: the app it is started on, the API the app talks \
                      to and, if there is one, a library both use, each with a worker of its \
                      own; a reviewer reads their changes."
            .into(),
        category: category("software"),
        examples: vec![example(
            "A delivery note across the app, the API and their library",
            "Start it on the app's project and say where the API is (and the shared library, if \
             you have one): on this computer or a paired one. Each folder must be a git \
             repository.",
            include_str!("briefs/several-projects.md"),
            "The contract in docs/contracts/, then the change in each project in the order it \
             must land (library, API, app), each one reviewed, and a report per project.",
        )],
        folders: vec![
            slot(
                "api",
                "API",
                "The project of the service the app talks to.",
                false,
            ),
            slot(
                "library",
                "Library",
                "A library the app and the API share, if there is one.",
                true,
            ),
        ],
        roles: vec![lead, app, api, library, reviewer],
        flow: vec![
            handoff("library", "api", "the library it changed"),
            handoff("library", "app", "the library it changed"),
            handoff("api", "app", "the API it changed"),
        ],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

fn content_production() -> Template {
    let mut planner = role(
        "planner",
        "Planner",
        "Plans the piece, assigns the parts and accepts the result.",
        "You plan a piece of content from the brief: its outline, the parts each role makes \
         and the order. Review every part against the brief before you accept it.",
        "opus",
        "high",
        "default",
        &["briefs/**", "*.md"],
    );
    planner.lead = true;
    planner.autostart = true;
    planner.classes = classes(&["plan", "review"]);
    let mut writer = role(
        "scriptwriter",
        "Scriptwriter",
        "Writes scripts and copy.",
        "You write scripts and copy that follow the brief's voice and length.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["scripts/**", "copy/**", "drafts/**"],
    );
    writer.classes = classes(&["implement"]);
    let mut designer = role(
        "designer",
        "Designer",
        "Makes the visual assets.",
        "You make the visual assets the plan asks for (images, layouts, thumbnails) with the \
         tools you have, and describe each one in task_done.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["assets/**", "design/**"],
    );
    designer.classes = classes(&["implement"]);
    let mut producer = role(
        "producer",
        "Producer",
        "Assembles and renders the final media.",
        "You assemble the parts into the final media (for example with ffmpeg or Remotion) \
         and check that it plays.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["build/**", "renders/**", "media/**"],
    );
    producer.classes = classes(&["implement", "ops"]);
    let mut qa = role(
        "qa",
        "QA",
        "Checks every part against a rubric; changes nothing.",
        "You check each part against the brief and a rubric (accuracy, tone, length, \
         technical quality) and report pass or fail with reasons. You change nothing.",
        "opus",
        "medium",
        "plan",
        &[],
    );
    qa.read_only = true;
    qa.classes = classes(&["review"]);
    let mut publisher = role(
        "publisher",
        "Publisher",
        "Prepares the release: titles, descriptions, upload drafts.",
        "You prepare the release: titles, descriptions, tags and upload drafts. Never publish \
         anything without the planner's go.",
        "sonnet",
        "medium",
        "default",
        &["publish/**"],
    );
    publisher.classes = classes(&["ops"]);
    Template {
        id: "content-production".into(),
        name: "Content production".into(),
        description: "From a brief to a finished piece: plan, script, design, produce, check, \
                      publish."
            .into(),
        category: category("content"),
        examples: vec![example(
            "A 60-second explainer video",
            "A folder for the piece (New project… makes one). The producer uses ffmpeg: brew \
             install ffmpeg on a Mac, winget install ffmpeg on Windows.",
            include_str!("briefs/content-production.md"),
            "A script you approved, frames in SVG and PNG, a captioned 1080p video of about a \
             minute and a release kit; QA checked each part against the brief. Nothing is \
             published.",
        )],
        roles: vec![planner, writer, designer, producer, qa, publisher],
        flow: vec![
            handoff("planner", "scriptwriter", "the outline"),
            handoff("scriptwriter", "designer", "the script"),
            handoff("designer", "producer", "the assets"),
            handoff("producer", "qa", "the cut"),
            handoff("qa", "publisher", "the approved piece"),
        ],
        integration: Integration {
            merge_by: Some("planner".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn research() -> Template {
    let mut lead = role(
        "lead",
        "Research lead",
        "Frames the questions and decides what is known.",
        "You frame the research questions, split them into tasks for the researcher, and \
         decide what is established. Every claim in the report needs a source.",
        "opus",
        "high",
        "default",
        &["reports/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "review"]);
    let mut researcher = role(
        "researcher",
        "Researcher",
        "Finds and reads sources, takes notes.",
        "You find and read sources for one question at a time and write notes with a link and \
         the exact passage for every claim.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["notes/**", "sources/**"],
    );
    researcher.classes = classes(&["search", "summarize"]);
    let mut synthesiser = role(
        "synthesiser",
        "Synthesiser",
        "Turns the notes into the report.",
        "You turn the notes into a clear report: findings first, then the evidence, then what \
         is still open.",
        "opus",
        "medium",
        "acceptEdits",
        &["reports/**"],
    );
    synthesiser.classes = classes(&["summarize", "implement"]);
    let mut checker = role(
        "fact-checker",
        "Fact-checker",
        "Checks every claim against its source; changes nothing.",
        "You check each claim of the report against its source and list what does not hold. \
         You change nothing.",
        "sonnet",
        "medium",
        "plan",
        &[],
    );
    checker.read_only = true;
    checker.classes = classes(&["review"]);
    Template {
        id: "research".into(),
        name: "Research & analysis".into(),
        description: "A lead, a researcher, a synthesiser and a fact-checker.".into(),
        category: category("research"),
        examples: vec![example(
            "Where to host a small web app",
            "Any folder for the notes and the report (New project… makes one). The researcher \
             reads the web with its session's own web tools.",
            include_str!("briefs/research.md"),
            "Notes with a source and a date for every claim, and a report of at most 2,500 words \
             that answers first and compares the options in a table; the fact-checker checked \
             every number.",
        )],
        roles: vec![lead, researcher, synthesiser, checker],
        flow: vec![
            handoff("researcher", "synthesiser", "the notes"),
            handoff("synthesiser", "fact-checker", "the draft report"),
        ],
        integration: Integration {
            merge_by: Some("lead".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn browser_operations() -> Template {
    let mut operator = role(
        "operator",
        "Operator",
        "Carries out web tasks in the browser on allow-listed sites.",
        "You carry out web tasks in the user's browser on the sites the task names, one step \
         at a time, and stop before anything irreversible (payment, sending, deleting) for the \
         user's approval. Record what you did in runs/.",
        "sonnet",
        "medium",
        "default",
        &["runs/**", "*.md"],
    );
    operator.lead = true;
    operator.autostart = true;
    operator.classes = classes(&["ops", "plan"]);
    let mut verifier = role(
        "verifier",
        "Verifier",
        "Reads the pages again and confirms the result; changes nothing.",
        "You confirm that each web task really happened by reading the pages again. You change \
         nothing and never act on a page.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    verifier.read_only = true;
    verifier.classes = classes(&["review"]);
    Template {
        id: "browser-operations".into(),
        name: "Browser operations".into(),
        description: "An operator that acts in the browser with approvals, and a read-only \
                      verifier."
            .into(),
        category: category("business"),
        examples: vec![example(
            "Holiday opening hours on three sites",
            "The Mother Claude extension in Chrome, paired with this computer, these sites set to \
             Act in Settings › Browser, and you signed in to each. Any folder for the record (New \
             project… makes one).",
            include_str!("briefs/browser-operations.md"),
            "The new hours on all three sites, each save approved by you, a record of every \
             change in runs/, and the verifier's confirmation from the public pages.",
        )],
        roles: vec![operator, verifier],
        flow: vec![handoff("operator", "verifier", "what was done")],
        integration: Integration {
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(15),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn documentation() -> Template {
    let mut editor = role(
        "editor",
        "Editor",
        "Plans the documentation and has the last word.",
        "You plan the documentation: what is missing, what is wrong, who writes what. Edit \
         for accuracy and plain language before you accept a page.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    editor.lead = true;
    editor.autostart = true;
    editor.classes = classes(&["plan", "review"]);
    let mut librarian = role(
        "librarian",
        "Librarian",
        "Indexes what exists and finds what is undocumented; changes nothing.",
        "You index what the code and the docs already say and list what is undocumented or \
         out of date, with file references. You change nothing.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    librarian.read_only = true;
    librarian.classes = classes(&["search", "summarize"]);
    let mut writer = role(
        "writer",
        "Writer",
        "Writes and updates pages.",
        "You write and update documentation pages from the packet and the code, with working \
         examples.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["docs/**", "*.md"],
    );
    writer.worktree = true;
    writer.classes = classes(&["implement"]);
    Template {
        id: "documentation".into(),
        name: "Documentation".into(),
        description: "An editor, a read-only librarian and a writer in its own worktree.".into(),
        category: category("content"),
        examples: vec![example(
            "Reference documentation of an HTTP API",
            "Start it on the project whose API you want documented. The writer works in a \
             worktree of its own; the editor accepts its pages into main.",
            include_str!("briefs/documentation.md"),
            "docs/api/ with an overview, a page per resource with working curl examples, and a \
             changelog; every route the librarian found is documented.",
        )],
        roles: vec![editor, librarian, writer],
        flow: vec![handoff("librarian", "writer", "what is missing")],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("editor".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// The built-in templates' approvals: each goal's plan waits for the user
/// (docs/TEAMS.md "Goals"), and its final review ends with theirs
/// ("Finishing a goal"); a team's start may leave either to the team
/// (`approvals` on `POST /api/teams`).
fn asks_user() -> Approvals {
    Approvals {
        plan: Approver::User,
        finish: Approver::User,
        ..Default::default()
    }
}

/// The built-ins' reviewer: read-only, on the strongest model the
/// built-ins use and never below the roles it reviews (a cheap reviewer
/// misses what it is there to catch), in the default mode, so what it runs
/// asks first.
fn reviewer(description: &str, charter: &str) -> RoleDef {
    let mut r = role(
        "reviewer",
        "Reviewer",
        description,
        charter,
        "opus",
        "high",
        "default",
        &[],
    );
    r.read_only = true;
    r.classes = classes(&["review"]);
    r
}

/// The built-ins' review stages: the reviewer's for the work that changes
/// code, then the lead's for everything.
fn reviewer_then_lead() -> Option<Review> {
    let stage = |id: &str, focus: &str, list: &[&str]| Stage {
        id: id.into(),
        by: id.into(),
        focus: focus.into(),
        classes: classes(list),
        ..Default::default()
    };
    Some(Review {
        stages: vec![
            // What changes code, and what the classifier could not tell.
            stage(
                "reviewer",
                "Does the change do what its task asks, and nothing more? Then: is it well \
                 made?",
                &["implement", "test", "fix", OTHER_CLASS],
            ),
            stage(
                "lead",
                "Does it fit the plan and the rest of the code?",
                &[],
            ),
        ],
        ..Default::default()
    })
}

/// The built-in templates, in the order the UI lists them.
pub fn builtins() -> Vec<Template> {
    vec![
        software_delivery(),
        spec_driven_delivery(),
        several_projects(),
        content_production(),
        research(),
        browser_operations(),
        documentation(),
    ]
}
