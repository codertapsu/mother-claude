//! The built-in templates (docs/TEAMS.md "Templates"): in code, never
//! changed by the user (a duplicate is theirs to edit).

use super::{
    handoff, Approvals, Approver, Check, Example, FinishStep, FolderSlot, GateRunner, Integration,
    Review, RoleDef, Stage, Template, OTHER_CLASS,
};
use crate::claude::model::Assistant;
use crate::claude::schedule::Repeat;
use crate::orchestration::routines::{RoutineDef, RoutineTask};

mod campaign;
mod product;
mod upkeep;

/// What every coding worker's charter ends with.
const WORKER_HABITS: &str = "Work in small, reviewable steps. Run the tests that cover what you \
change before you report. When the packet is unclear or you need a file another role owns, \
ask the lead instead of guessing.";

/// What every writing worker's charter ends with: work that is not code.
const WRITER_HABITS: &str = "Work in small, reviewable steps and keep to the files your task \
names. Check your work against the brief and the task before you report. When the packet is \
unclear or you need a file another role owns, ask the lead instead of guessing.";

/// What the lead of a built-in whose work is files, not code, is told:
/// name them, so Mother Claude checks them (docs/TEAMS.md "Deliverables").
const NAMES_FILES: &str = "Name the files each task must leave in its deliverables: Mother \
Claude checks each one when the task is finished, and your user reads them from the task.";

/// What a lead that writes something from its workers' findings is told: a goal
/// whose tasks have ended goes to its final review, without what the lead was
/// still about to write.
const OWN_WORK_IS_A_TASK: &str = "What you write yourself from the others' work is a task too, of \
your own role and dependsOn theirs: a goal's final review opens as soon as its tasks have ended.";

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

/// A built-in's lead: plans, writes the packets and accepts the work, on
/// the strongest model, started with the team.
fn lead(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    paths: &[&str],
    list: &[&str],
) -> RoleDef {
    let mut r = role(
        id,
        title,
        description,
        charter,
        "opus",
        "high",
        "default",
        paths,
    );
    r.lead = true;
    r.autostart = true;
    r.classes = classes(list);
    r
}

/// A built-in's lead whose team's work is files, not code: [`lead`], told
/// to name them in each task ([`NAMES_FILES`]).
fn files_lead(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    paths: &[&str],
    list: &[&str],
) -> RoleDef {
    lead(
        id,
        title,
        description,
        &format!("{charter} {NAMES_FILES}"),
        paths,
        list,
    )
}

/// A built-in's worker whose work is not code: it writes the files its
/// paths name, in the folder the team shares.
#[allow(clippy::too_many_arguments)]
fn writer(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    model: &str,
    effort: &str,
    paths: &[&str],
    list: &[&str],
) -> RoleDef {
    let mut r = role(
        id,
        title,
        description,
        &format!("{charter} {WRITER_HABITS}"),
        model,
        effort,
        "acceptEdits",
        paths,
    );
    r.classes = classes(list);
    r
}

/// A built-in's checker: it reads, reports pass or fail with reasons and
/// changes nothing, on a model no weaker than the work it checks.
fn checker(id: &str, title: &str, description: &str, charter: &str) -> RoleDef {
    let mut r = role(
        id,
        title,
        description,
        charter,
        "opus",
        "medium",
        "plan",
        &[],
    );
    r.read_only = true;
    r.classes = classes(&["review"]);
    r
}

/// A routine a built-in comes with, offered as its team starts: `task` each
/// week on `day` (0 is Sunday), left out while its last one is still open.
fn weekly(day: u8, time: &str, task: RoutineTask) -> RoutineDef {
    RoutineDef {
        repeat: Repeat::Weekly {
            days: vec![day],
            time: time.into(),
        },
        task,
        skip_if_open: true,
        extra: Default::default(),
    }
}

/// How the work comes together in a built-in whose work is not code: the
/// lead reviews and accepts each finished task.
fn lead_reviews(lead: &str) -> Integration {
    Integration {
        merge_by: Some(lead.into()),
        review: Some(true),
        ..Default::default()
    }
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
                      lead does. Adjust the paths to your project's layout as you start a team \
                      (Change more for this team)."
            .into(),
        category: category("software"),
        examples: vec![example(
            "Saved filters, from the API to the page",
            "A web project with a frontend and an API whose tests run with npm test. The \
             frontend and backend roles change only the folders their paths name: adjust them \
             to your project's layout under Change more for this team.",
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
        &format!(
            "You plan a piece of content from the brief: its outline, the parts each role makes \
             and the order. Review every part against the brief before you accept it. \
             {NAMES_FILES}"
        ),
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
        category: category("marketing"),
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
        &format!(
            "You frame the research questions, split them into tasks for the researcher, and \
             decide what is established. Every claim in the report needs a source. \
             {NAMES_FILES}"
        ),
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
        &format!(
            "You carry out web tasks in the user's browser on the sites the task names, one step \
             at a time, and stop before anything irreversible (payment, sending, deleting) for the \
             user's approval. Record what you did in runs/. \
             {NAMES_FILES}"
        ),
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
        &format!(
            "You plan the documentation: what is missing, what is wrong, who writes what. Edit \
             for accuracy and plain language before you accept a page. \
             {NAMES_FILES}"
        ),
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

/// From a brief to a merged change: a spec and a plan the user approves,
/// implementers working test first in worktrees of their own, the gate
/// Mother Claude runs on every finished task, a reviewer on each diff, the
/// final review of the whole change, then the lead's merge into main.
fn end_to_end_delivery() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Writes the spec and the plan, accepts the work and merges it.",
        "You write a spec before any code: agree the design with the user, commit it under \
         specs/, then split it into small tasks, each with the files it touches and the check \
         that proves it. Accept work only against the spec, and once a goal's final review \
         approved it, merge the team's branch as the finish step says.",
        &["specs/**", "docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let reviewer = reviewer(
        "Reads each finished task's diff against the spec, once the gate passed; changes \
         nothing.",
        "You review each implementer's change against the spec and its task, once the gate \
         passed and before the work is accepted. You change nothing.",
    );
    Template {
        id: "end-to-end-delivery".into(),
        name: "End-to-end delivery".into(),
        description: "From a brief to a merged change: a spec and a plan you approve, two \
                      implementers who work test first in their own worktrees, the gate Mother \
                      Claude runs on every finished task, a reviewer on each diff, a final \
                      review of the whole change, then a merge into main. The gate is npm test: \
                      change it as you start a team (Change more for this team)."
            .into(),
        category: category("software"),
        examples: vec![example(
            "Three functions, from the spec to a merge",
            "Start it on a new project: New project… on the start sheet makes an empty git \
             repository. Node.js 20 or later on this computer. You confirm the gate's command \
             (npm test) before the team starts.",
            include_str!("briefs/end-to-end-delivery.md"),
            "specs/calc.md, then src/calc.js and its tests on main: every task passed the gate \
             and the reviewer, the whole change passed the final review, and the lead merged it.",
        )],
        roles: vec![lead, implementer(1), implementer(2), reviewer],
        integration: Integration {
            branch: Some("team".into()),
            merge_by: Some("lead".into()),
            gate: Some("npm test".into()),
            review: Some(true),
            gate_runner: Some(GateRunner::Auto),
            finish: Some(FinishStep::Merge),
            target: Some("main".into()),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: Some(Review {
            stages: vec![Stage {
                id: "reviewer".into(),
                by: "reviewer".into(),
                focus: "Does the change do what the spec and its task ask, and nothing more? \
                        Then: is it well made?"
                    .into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Reported bugs fixed one at a time: a lead who reproduces and ranks them,
/// two fixers of one kind who write a failing test first, each in a
/// worktree of its own, and a reviewer who checks each fix.
fn bug_fixing() -> Template {
    let lead = lead(
        "lead",
        "Triage lead",
        "Reproduces and ranks the bugs, writes a task per bug and accepts the fixes.",
        "You triage the bugs you are given: reproduce each one (or say why you could not), find \
         its cause, rank them by harm, and write one task per bug with the steps to reproduce \
         it, what should happen, and the test that must pass. Accept a fix only with a test \
         that failed before it.",
        &["docs/**", "*.md"],
        &["plan", "review"],
    );
    let fixer = |n: u8| {
        let mut r = role(
            &format!("fixer-{n}"),
            &format!("Fixer {n}"),
            "Fixes one bug at a time, a failing test first.",
            &format!(
                "You fix one bug at a time: first a test that fails the way the bug report \
                 says, then the smallest change to its cause that makes it pass, then the \
                 project's tests. Never change a test just to make it pass. {WORKER_HABITS}"
            ),
            "sonnet",
            "medium",
            "acceptEdits",
            &[],
        );
        r.kind = Some("fixer".into());
        r.worktree = true;
        r.budget_usd = Some(5.0);
        r.classes = classes(&["fix", "test"]);
        r
    };
    let reviewer = reviewer(
        "Checks each fix and its test before the lead does; changes nothing.",
        "You check each fix before the lead accepts it: its new test fails without the fix, the \
         fix changes the cause rather than hiding the symptom, and nothing else changed. You \
         change nothing.",
    );
    Template {
        id: "bug-fixing".into(),
        name: "Bug fixing".into(),
        description: "A triage lead who reproduces and ranks the reported bugs, two fixers who \
                      each write a failing test first and fix the cause in their own worktrees, \
                      and a reviewer who checks every fix before the lead accepts it."
            .into(),
        category: category("software"),
        examples: vec![example(
            "Fix the bugs listed in BUGS.md",
            "Start it on the project with the bugs; its tests run with npm test (Change more for \
             this team changes the gate). List the bugs in BUGS.md at its root: for each, what \
             happens, what should happen, and how to see it.",
            include_str!("briefs/bug-fixing.md"),
            "A ranked list of the bugs, each fixed in a worktree with a test that failed before \
             the fix and reviewed; a report with each bug's cause, and the bugs that could not be \
             reproduced.",
        )],
        roles: vec![lead, fixer(1), fixer(2), reviewer],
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

/// One team on several computers: a builder here, a role that builds and
/// tests the same code on another computer, and a worker in a project that
/// lives on another computer, in place.
fn across_computers() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Plans the work across your computers and accepts it.",
        "You plan work that runs on more than one computer: what is built here, what must also \
         pass on another computer, and what changes in the project there. Give each task to the \
         role on the computer it concerns, and accept work only once it passed where it runs.",
        &["docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let mut builder = role(
        "builder",
        "Builder",
        "Builds the change in this project, in its own worktree.",
        &format!("You build the change in this project. {WORKER_HABITS}"),
        "sonnet",
        "medium",
        "acceptEdits",
        &[],
    );
    builder.worktree = true;
    builder.budget_usd = Some(5.0);
    builder.classes = classes(&["implement", "test", "fix"]);
    let mut check = role(
        "cross-check",
        "Check on another computer",
        "Builds and tests this project's code on another computer, and fixes what fails only \
         there.",
        &format!(
            "You work on another computer, on a copy of this project at the lead's latest \
             commit: build it, run its tests there, and fix what fails only on that computer \
             (paths, line endings, the shell, the system's own interfaces) without breaking it \
             elsewhere. {WORKER_HABITS}"
        ),
        "sonnet",
        "medium",
        "acceptEdits",
        &[],
    );
    check.machine = Some("os:windows".into());
    check.budget_usd = Some(5.0);
    check.classes = classes(&["test", "fix"]);
    let mut there = role(
        "remote",
        "Worker there",
        "Works in the project that lives on another computer, in its own worktree there.",
        &format!(
            "You work in the team's other project, the folder \"On another computer\", in a \
             worktree of your own there. Commit your work there and give its branch and commit \
             in task_done: it stays in that project. {WORKER_HABITS}"
        ),
        "sonnet",
        "medium",
        "acceptEdits",
        &[],
    );
    there.folder = Some("there".into());
    there.worktree = true;
    there.budget_usd = Some(5.0);
    there.classes = classes(&["implement", "test", "fix"]);
    Template {
        id: "across-computers".into(),
        name: "Across your computers".into(),
        description: "A lead and a builder here, a role that builds and tests the same code on \
                      another computer and fixes what fails only there, and a worker in a \
                      project that lives on another computer. Choose the computers when you \
                      start the team: each must have given this one its Run permission."
            .into(),
        category: category("software"),
        examples: vec![
            example(
                "A command-line tool that works on Windows too",
                "A Windows computer paired on the Computers page, which gave this one its Run \
                 permission. Start the team on the tool's project, and leave the folder On \
                 another computer empty.",
                include_str!("briefs/across-computers.md"),
                "The platform code built here, tested and fixed on the Windows computer at the \
                 same commit, its fixes back here as a branch the lead merges, and the test \
                 summary from both computers.",
            ),
            example(
                "A service on the other computer, and the app here",
                "The other computer paired on the Computers page, its Run and Control permissions \
                 given to this one, and the service's folder trusted by Claude Code there. Start \
                 the team on the app's project, then choose that computer and the service's \
                 folder for On another computer.",
                include_str!("briefs/across-computers-2.md"),
                "The /health route committed in the service's folder on the other computer, the \
                 status dot in the app here, the app's tests run on both computers, and a report \
                 per computer.",
            ),
        ],
        folders: vec![FolderSlot {
            id: "there".into(),
            title: "On another computer".into(),
            description: "A project that lives on another computer, if the work needs one: \
                          choose that computer, then the folder there."
                .into(),
            optional: true,
            ..Default::default()
        }],
        roles: vec![lead, builder, check, there],
        flow: vec![
            handoff("remote", "builder", "what changed in the project there"),
            handoff(
                "builder",
                "cross-check",
                "the change, to build and test there",
            ),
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
        ..Default::default()
    }
}

/// What the testers of a built-in are told, after what they try and where:
/// they give a verdict at a goal's final review.
const TESTER_HABITS: &str = "You fix nothing and change no file of the project. Build it the way \
it ships, run its automated tests, then start it and go through what the goal's brief promises, \
one by one: say what you did and what you saw. Try what people get wrong too: an empty field, a \
file that is not there, closing it halfway. Pass only what you saw work. What needs a person (a \
password, a system permission, something only eyes can judge) goes in cannotVerify, with what to \
check by hand. A failure is a finding: the steps, what should happen, what happened, the exact \
message. Stop everything you started before you finish.";

/// A role of a built-in that writes code anywhere in the project.
fn coder(id: &str, title: &str, description: &str, charter: &str) -> RoleDef {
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
    r.budget_usd = Some(5.0);
    r.classes = classes(&["implement", "test", "fix", "ops"]);
    r
}

/// A [`coder`] that is one of a kind: they share a queue, each in a worktree
/// of its own.
fn developer(n: u8, description: &str, charter: &str) -> RoleDef {
    RoleDef {
        kind: Some("developer".into()),
        worktree: true,
        ..coder(
            &format!("developer-{n}"),
            &format!("Developer {n}"),
            description,
            charter,
        )
    }
}

/// A built-in's tester: it tries a goal's whole change at its final review,
/// on its system, and changes nothing.
fn tester(id: &str, title: &str, description: &str, tries: &str, effort: &str) -> RoleDef {
    let mut r = role(
        id,
        title,
        description,
        &format!("{tries} {TESTER_HABITS}"),
        "sonnet",
        effort,
        "default",
        &[],
    );
    r.read_only = true;
    r.worktree = true;
    r.budget_usd = Some(5.0);
    r.classes = classes(&["review", "test"]);
    r
}

/// A stage of a goal's final review alone.
fn final_stage(id: &str, by: &str, focus: &str) -> Stage {
    Stage {
        id: id.into(),
        by: by.into(),
        focus: focus.into(),
        final_only: true,
        ..Default::default()
    }
}

/// [`reviewer_then_lead`] with `more` between the two, for a goal's final
/// review alone.
fn reviewed_and_tried(more: Vec<Stage>) -> Option<Review> {
    let mut review = reviewer_then_lead()?;
    let last = review.stages.len() - 1;
    review.stages.splice(last..last, more);
    Some(review)
}

/// The tests of a project that uses npm, with what they need installed
/// first: work that comes from another computer or another team is checked
/// in a folder that starts without it. One command, as Windows PowerShell
/// has no `&&`.
const INSTALL_AND_TEST: &str = "npm install-test";

/// A check that runs them, on a computer of `os` when it names one (this one
/// when it is of that system).
fn npm_check(id: &str, title: &str, os: Option<&str>) -> Check {
    Check {
        id: id.into(),
        title: title.into(),
        cmd: INSTALL_AND_TEST.into(),
        machine: os.map(|o| format!("os:{o}")),
        ..Default::default()
    }
}

/// The same on a goal's whole change.
fn whole_check(id: &str, title: &str, os: Option<&str>) -> Check {
    Check {
        whole: true,
        ..npm_check(id, title, os)
    }
}

/// One application for macOS and Windows: built on both, every finished
/// task checked on both, and a goal's whole change checked and tried on
/// each before it is merged.
fn mac_windows_delivery() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Writes the spec and the plan, and merges what passed on both systems.",
        "You deliver one application that has to work on macOS and on Windows. The developers \
         and the Mac tester work on this computer, the Windows developer and the Windows tester \
         on your user's Windows computer, each on the team's newest merged code.\n\n\
         - Write a spec before any code: agree the design with your user, then commit it under \
         specs/. For each feature it says what both systems share, what differs on each, and how \
         each system shows that it works.\n\
         - Put what differs behind one interface and decide that interface in the spec, so that \
         both sides are built at the same time. Shared code and the macOS side are the \
         developers' (kind \"developer\"); what only Windows can build, run or show is the \
         Windows developer's.\n\
         - Every finished task is checked on both systems, and at a goal's final review a tester \
         on each tries the whole as a user would. They go through the goal's brief: list there \
         what a user sees working on each system, one by one. Write no tasks for the testers.\n\
         - What works on one system and fails on the other comes back with that system's output. \
         The fix is a task for whoever owns the code that is wrong; one in shared code is a \
         developer's.\n\
         - Installers: your user names the files in the two checks on the whole (Change the \
         team), and Mother Claude brings them back from each computer. Sign, publish or upload \
         only what the brief asks for, and only once your user said yes.\n\
         - Your report says for each system what was checked and tried, at which commit, and \
         what nobody could check.",
        &["specs/**", "docs/**", "*.md", ".gitignore"],
        &["plan", "architecture", "review"],
    );
    let build = "Builds the shared code and the macOS side, test first, in its own worktree.";
    let built = "You build the application's shared code and its macOS side, one task at a time: \
                 first a test that fails, then the code that makes it pass. Keep to the \
                 interfaces the spec sets: the Windows side is built against them at the same \
                 time. Shared code runs on Windows too: build paths with the language's own \
                 functions, accept either line ending, and keep shell commands, file locations \
                 and whatever only macOS has behind the interface the spec names.";
    let mut windows = coder(
        "windows-developer",
        "Windows developer",
        "Builds the Windows side on a Windows computer, and fixes what fails only there.",
        "You build the application's Windows side and fix what fails only there, on a Windows \
         computer: first a test that fails there, then the code that makes it pass. Mind what is \
         different: drive letters, backslashes and long paths, line endings, PowerShell and cmd, \
         %APPDATA% and the registry, files that stay locked while a program has them open, \
         windows, notifications and the installer. Keep to the interfaces the spec sets. Change \
         shared code only when the fix belongs there, keep it working on macOS, and say so in \
         your summary. Stop everything you started before you finish: Windows keeps its files \
         locked.",
    );
    windows.machine = Some("os:windows".into());
    let mac_tester = tester(
        "mac-tester",
        "Mac tester",
        "Builds a goal's whole change on this Mac and tries it as a user would.",
        "You try the application on a Mac the way its users will, at a goal's final review.",
        "medium",
    );
    let mut windows_tester = tester(
        "windows-tester",
        "Windows tester",
        "Builds a goal's whole change on a Windows computer and tries it as a user would.",
        "You try the application on a Windows computer the way its users will, at a goal's final \
         review.",
        "medium",
    );
    windows_tester.worktree = false;
    windows_tester.machine = Some("os:windows".into());
    let reviewer = reviewer(
        "Reads each change before it is merged, for both systems; changes nothing.",
        "You review each developer's change against the spec and its task before it is merged. \
         You change nothing. The application runs on macOS and on Windows: look for what works on \
         one and breaks on the other, such as a path built by hand, a line ending, a shell \
         command, two file names that differ only in case, or a system call without its \
         counterpart. What only a run can show goes in cannotVerify.",
    );
    let tries = "Build it the way it ships, start it, and go through what the brief promises on \
                 this system, one by one.";
    Template {
        id: "mac-windows-delivery".into(),
        name: "Mac and Windows delivery".into(),
        description: "One application for macOS and Windows, started on the Mac. Two developers \
                      build the shared code and the macOS side, another the Windows side on your \
                      paired Windows computer. Every finished task is checked on both systems \
                      (npm), and at the end a tester on each tries the whole."
            .into(),
        category: category("software"),
        examples: vec![
            example(
                "A small app that works on both systems",
                "A Windows computer paired on the Computers page, which gave this Mac its Run \
                 permission. The project is a git repository, cloned on that computer too. \
                 Node.js 20 or later on both. Before the team starts you confirm the npm command \
                 for each computer.",
                include_str!("briefs/mac-windows-delivery.md"),
                "The spec and the app with its tests on main, checked and tried on the Mac and on \
                 Windows at the same commit, and a report that says what passed on each. The \
                 clipboard and the accented letters are where the two usually differ.",
            ),
            example(
                "Your own application: a brief to fill in",
                "The project on both computers, with what it needs to build installed on each. \
                 Replace everything between < and >. The checks run npm install-test, so commit \
                 the package-lock.json; if your project does not use npm, change their command \
                 under Change more for this team. Name the installers in the two checks on the whole if \
                 you want them back.",
                include_str!("briefs/mac-windows-delivery-2.md"),
                "The goal's work on main, checked and tried on both systems, with a report for \
                 each and the installers its checks made.",
            ),
        ],
        roles: vec![
            lead,
            developer(1, build, built),
            developer(2, build, built),
            windows,
            reviewer,
            mac_tester,
            windows_tester,
        ],
        integration: Integration {
            branch: Some("team".into()),
            merge_by: Some("lead".into()),
            gate: Some(INSTALL_AND_TEST.into()),
            gate_runner: Some(GateRunner::Auto),
            checks: vec![
                npm_check("windows", "On Windows", Some("windows")),
                whole_check(
                    "whole-mac",
                    "Everything together, on the Mac",
                    Some("macos"),
                ),
                whole_check(
                    "whole-windows",
                    "Everything together, on Windows",
                    Some("windows"),
                ),
            ],
            review: Some(true),
            finish: Some(FinishStep::Merge),
            target: Some("main".into()),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewed_and_tried(vec![
            final_stage("mac", "mac-tester", tries),
            final_stage("windows", "windows-tester", tries),
        ]),
        ..Default::default()
    }
}

/// The team that leads an application several teams build: it settles what
/// the parts share, gives each team its part, and puts the whole together.
fn several_teams() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Cuts the application into parts, gives each team its own, and merges the whole.",
        "You lead an application that several teams build. Each has a part of it — a module of \
         this repository, or a mini-app with a repository of its own — and a lead and a board. \
         You decide the parts, what they share, their order and what is merged; the teams build \
         their parts as they see fit. How to lead them, step by step, is a checklist to read \
         before you plan: the skill mother-claude:team-leading, else team_playbook \
         {\"step\": \"leading\"}.\n\n\
         - Read the brief and the code, then cut the application where the least crosses the \
         lines: every file has one owner. A part with several features of its own to plan, build \
         and test is a team; what one or two roles can do stays with yours. Tell your user which \
         teams you want and why, then ask for each with team_propose_team (template \
         \"module-team\", the files it owns): every team costs a lead and a final review.\n\
         - What the parts agree on comes first: the interfaces, types and data between them, \
         under contracts/, by your contracts role, reviewed and merged before a team builds on \
         it. Only this team changes those files.\n\
         - Give each team one result at a time, in order, with what you will check yourself. \
         Answer its plans and questions soon: it waits for you.\n\
         - Judge what a team hands over by its fit with the rest, merge one at a time, and never \
         repair another team's code: what is wrong there goes back to it.\n\
         - Your report is about the application, not team by team.",
        &["specs/**", "docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let contracts = RoleDef {
        effort: Some("high".into()),
        worktree: true,
        classes: classes(&["architecture", "implement", "test", "fix"]),
        ..coder(
            "contracts",
            "Contracts and shell",
            "Writes what the parts agree on, and the shell that holds them together.",
            "You write what the application's parts agree on, and the code that belongs to none \
             of them. The contracts are files under contracts/: for each interface what goes in, \
             what comes out, what happens on an error, with an example and, where the language \
             has them, the types. The shell is the frame the parts plug into: how it starts, how \
             a person moves between the parts, the code they share. Several teams build on what \
             you write at the same time: keep it small, and change it only when your task says \
             so.",
        )
    };
    let reviewer = reviewer(
        "Reads this team's changes and what the teams hand over; changes nothing.",
        "You review what comes into the application: this team's own changes, and what the other \
         teams hand over. You change nothing. Their own reviewers judged the code; you look at \
         the fit: the contracts kept, nothing outside a team's part changed, nothing broken that \
         another part relies on.",
    );
    let tester = tester(
        "tester",
        "Tester",
        "Tries the whole application as a user would, once every part is in.",
        "You try the whole application the way its users will, at a goal's final review. Go from \
         one part to the next: where two parts meet is where it breaks.",
        "high",
    );
    Template {
        id: "several-teams".into(),
        name: "Several teams, one application".into(),
        description: "The team that leads an application too large for one: a super app, or a \
                      repository with several large modules. It writes what the parts agree on, \
                      asks you for a team for each, merges their work, and has the whole checked \
                      and tried. Up to about three modules, one team is cheaper and quicker."
            .into(),
        category: category("software"),
        examples: vec![
            example(
                "One repository, a team for each module",
                "Start it on a new project: New project… on the start sheet makes an empty git \
                 repository. Node.js 20 or later on this computer. The lead asks you for two \
                 teams: start each from its line under Needs you, in a copy of the project.",
                include_str!("briefs/several-teams.md"),
                "The contracts and the shell first, then the two modules built at the same time \
                 in copies of the repository, handed over, reviewed and merged here. The whole \
                 is checked and tried before you give the last verdict.",
            ),
            example(
                "A super app of mini-apps, a repository each",
                "Three git repositories on this computer: the shell, and one for each mini-app \
                 (New project… makes an empty one). Start this team on the shell. When the lead \
                 asks for the Pay and the Ride team, start each in its own folder, and say where \
                 it belongs: apps/pay and apps/ride.",
                include_str!("briefs/several-teams-2.md"),
                "The contract and the page here, a mini-app in each of the other repositories, \
                 and the checks run on the three put together, with the version of each mini-app \
                 the lead accepted.",
            ),
        ],
        roles: vec![lead, contracts, reviewer, tester],
        shared: vec!["contracts/**".into()],
        integration: Integration {
            branch: Some("team".into()),
            merge_by: Some("lead".into()),
            gate: Some(INSTALL_AND_TEST.into()),
            gate_runner: Some(GateRunner::Auto),
            checks: vec![whole_check("whole", "The whole application", None)],
            review: Some(true),
            finish: Some(FinishStep::Merge),
            target: Some("main".into()),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewed_and_tried(vec![final_stage(
            "together",
            "tester",
            "Do the parts work together? Start the whole application and go through what the \
             brief promises, one by one, from one part to the next.",
        )]),
        ..Default::default()
    }
}

/// A team with one part of an application: a module, or a mini-app. Started
/// for the team that leads it, it takes its goals from there.
fn module_team() -> Template {
    let lead = lead(
        "lead",
        "Lead",
        "Plans its part of the application, accepts the work and hands it over.",
        "You lead one part of an application: a module, or a mini-app. Your team knows it best \
         and decides how it is built. Split each goal into small tasks for the developers (kind \
         \"developer\"), each with the files it touches and the check that proves it. Keep to \
         what the application's parts agreed on (contracts/), and read it again whenever it \
         changed: your part is judged by how it fits. Report what your part offers now, and what \
         another part must know to use it.",
        &["docs/**", "*.md"],
        &["plan", "architecture", "review"],
    );
    let builds = "Builds the team's part, test first, in its own worktree.";
    let built = "You build one part of a larger application, one task at a time: first a test \
                 that fails, then the code that makes it pass, then the checks the task names. \
                 Other parts use yours through what the contracts say: keep to them to the \
                 letter.";
    let reviewer = reviewer(
        "Reads the developers' changes against the task and the contracts; changes nothing.",
        "You review the developers' changes against their tasks and against what the \
         application's parts agreed on (contracts/), before the lead accepts them. You change \
         nothing.",
    );
    Template {
        id: "module-team".into(),
        name: "Module team".into(),
        description: "A team for one part of an application: a module, or a mini-app with a \
                      repository of its own. Two developers share one queue, each in its own \
                      worktree, and a reviewer reads their changes. Started for the team that \
                      leads the application, it gets its goals from there."
            .into(),
        category: category("software"),
        examples: vec![example(
            "One module, on its own",
            "Started for another team, leave the brief empty: the lead of that team gives it its \
             goals. This one tries it alone, on a project whose tests run with npm test, or on a \
             new one. Node.js 20 or later on this computer.",
            include_str!("briefs/module-team.md"),
            "src/tags with its tests and a page that says how to use it: each piece built test \
             first by one of the two developers, read by the reviewer, accepted by the lead.",
        )],
        roles: vec![
            lead,
            developer(1, builds, built),
            developer(2, builds, built),
            reviewer,
        ],
        // No branch: a copy has the one its application's team works on.
        integration: Integration {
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

/// Given to ChatGPT where a computer of the user's has it, else Claude's
/// with the settings it has here (docs/TEAMS.md "Who runs a role").
fn chatgpts_if_there(mut r: RoleDef) -> RoleDef {
    r.prefers = Some(Assistant::ChatGpt);
    r
}

/// A campaign from one brief: research, copy, posts and their pictures,
/// each checked against the brief and the brand before the lead accepts it.
/// ChatGPT writes and draws, Claude leads and checks.
fn marketing_campaign() -> Template {
    let lead = files_lead(
        "lead",
        "Campaign lead",
        "Sets the message and the plan, and accepts every piece.",
        "You run a campaign from the brief: the audience, one message, the channels and the \
         calendar. Write a task for each piece, a picture's after the words it goes with, and \
         accept a piece only when it carries the message in the brand's voice, with facts the \
         brief or the research gives. Words never wait for a picture: when one cannot be made, \
         finish without it and tell your user.",
        &["campaign/**"],
        &["plan", "review"],
    );
    let researcher = writer(
        "researcher",
        "Market researcher",
        "Finds what the audience cares about and what competitors say.",
        "You research the audience and the market: what the audience needs, the words it uses, \
         and what competitors claim. Write notes with a source for every claim.",
        "sonnet",
        "medium",
        &["research/**"],
        &["search", "summarize"],
    );
    let copywriter = chatgpts_if_there(writer(
        "copywriter",
        "Copywriter",
        "Writes the campaign's copy: pages, emails, ads.",
        "You write the campaign's copy (pages, emails, ads) from the message and the research, \
         in the brand's voice and at the lengths the task names. Offer two versions of every \
         headline.",
        "sonnet",
        "high",
        &["copy/**"],
        &["implement"],
    ));
    let social = chatgpts_if_there(writer(
        "social",
        "Social media writer",
        "Writes the posts, ready to paste, and their calendar.",
        "You write the campaign's posts for each channel the plan names, within each channel's \
         limits. Each post is a text file of its own that holds the post and nothing else, ready \
         to paste (social/01-linkedin.txt). Describe the picture each needs in \
         social/pictures.md (what it shows, the words on it, its shape), and keep the calendar \
         of when each goes out. You never post anything.",
        "sonnet",
        "medium",
        &["social/**"],
        &["implement"],
    ));
    let mut designer = writer(
        "designer",
        "Designer",
        "Makes the picture each piece needs.",
        "You make the campaign's pictures: one for each piece your task names, from the words it \
         goes with and the brand's look, in the shape its channel uses, saved under that piece's \
         name (art/01-linkedin.png). Put few words on a picture, spelled exactly as they were \
         written, and no logo, person or product the brief does not give. Look at each one \
         before you report it. When you cannot make a picture, say so and leave its description \
         in art/, ready for somebody who can.",
        "sonnet",
        "medium",
        &["art/**"],
        &["implement"],
    );
    designer.give_to(Some(Assistant::ChatGpt));
    let reviewer = checker(
        "brand-reviewer",
        "Brand reviewer",
        "Checks every piece against the brief and the brand; changes nothing.",
        "You check each piece against the brief and the brand's voice: the message, every fact \
         and number, the lengths, and any claim that needs proof or could mislead. On a picture, \
         read every word letter by letter, and look for what the brief does not give. Report \
         pass or fail with the line and the reason. You change nothing.",
    );
    Template {
        id: "marketing-campaign".into(),
        name: "Marketing campaign".into(),
        description: "A campaign lead, a market researcher, a copywriter, a social media writer \
                      and a designer, with a brand reviewer who checks every piece before the \
                      lead accepts it. Where one of your computers has ChatGPT, it writes and \
                      draws while Claude leads and checks. Nothing is sent or posted."
            .into(),
        category: category("marketing"),
        examples: vec![
            example(
                "A launch campaign for a new feature",
                "A folder for the campaign (New project… makes one). Put your brand guide in \
                 brand/voice.md if you have one.",
                include_str!("briefs/marketing-campaign.md"),
                "Research with sources, a plan with one message and a calendar, the landing \
                 page, two emails, three ads, and twelve posts ready to paste with six pictures \
                 and their calendar; the brand reviewer checked every piece. Nothing is sent or \
                 posted.",
            ),
            example(
                "Posts about a product one of your sessions knows",
                "A folder for the campaign (New project… makes one). Under Sessions it may ask, \
                 add the session that works on the product: it stays as it is. ChatGPT, on this \
                 computer or a paired one, makes the pictures.",
                include_str!("briefs/marketing-campaign-2.md"),
                "What the session answered, a plan you approved, and six posts ready to paste, \
                 each with its picture, in the goal's Results: copy or save them, and publish \
                 them yourself.",
            ),
        ],
        roles: vec![lead, researcher, copywriter, social, designer, reviewer],
        flow: vec![
            handoff("researcher", "copywriter", "what the audience cares about"),
            handoff("researcher", "social", "what the audience cares about"),
            handoff("social", "designer", "the picture each post needs"),
            handoff("copywriter", "brand-reviewer", "the copy"),
            handoff("social", "brand-reviewer", "the posts"),
            handoff("designer", "brand-reviewer", "the pictures"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// A book, a guide or a long report, chapter by chapter: research, writing
/// and a copy edit of each.
fn long_form_writing() -> Template {
    let editor = files_lead(
        "editor",
        "Editor",
        "Shapes the outline and the style, and accepts every chapter.",
        "You own the piece from the brief: the outline, what each chapter argues, and the style \
         sheet. Write a research task and a writing task per chapter, accept a chapter only \
         when it fits the outline, reads well aloud and every fact has its source, and assemble \
         the manuscript at the end.",
        &["outline/**", "style/**", "manuscript/**"],
        &["plan", "review"],
    );
    let researcher = writer(
        "researcher",
        "Researcher",
        "Finds the sources and facts each chapter needs.",
        "You find the facts, figures and examples each chapter needs, from sources you can link, \
         and write notes with the source and the exact passage for each.",
        "sonnet",
        "medium",
        &["research/**"],
        &["search", "summarize"],
    );
    let author = writer(
        "writer",
        "Writer",
        "Writes the chapters from the outline and the notes.",
        "You write one chapter at a time from the outline and the research notes, in the style \
         sheet's voice and at the length the task names. Cite the notes for every fact, and \
         leave a marked gap rather than invent one.",
        "sonnet",
        "high",
        &["chapters/**"],
        &["implement"],
    );
    let copy_editor = checker(
        "copy-editor",
        "Copy editor",
        "Checks grammar, consistency and facts; changes nothing.",
        "You copy-edit each chapter: grammar and spelling, consistency with the style sheet and \
         the other chapters, every fact against the notes, and sentences that are hard to read. \
         List each problem with its line and a suggested fix. You change nothing.",
    );
    Template {
        id: "long-form-writing".into(),
        name: "Long-form writing".into(),
        description: "A book, a guide or a long report: an editor who owns the outline and the \
                      style, a researcher, a writer, and a copy editor who checks every chapter \
                      before the editor accepts it."
            .into(),
        category: category("content"),
        examples: vec![example(
            "A six-chapter practical guide",
            "A folder for the manuscript (New project… makes one).",
            include_str!("briefs/long-form-writing.md"),
            "An outline and a style sheet you approved, six researched chapters with \
             checklists, each copy-edited, and the assembled guide with its contents and \
             sources.",
        )],
        roles: vec![editor, researcher, author, copy_editor],
        flow: vec![
            handoff("researcher", "writer", "the notes"),
            handoff("writer", "copy-editor", "the chapter"),
        ],
        integration: lead_reviews("editor"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// An interface, documents or a website in other languages: a glossary
/// first, then a translation per file and language, each reviewed.
fn localization() -> Template {
    let lead = files_lead(
        "lead",
        "Localization lead",
        "Keeps the glossary and the plan, and accepts every translation.",
        "You plan the translation of the files the brief names: a glossary of the product's \
         terms in each language, the style of each language (formality, punctuation, units), \
         and a task per file and language. Accept a translation only when it is complete, keeps \
         every placeholder and tag, and follows the glossary.",
        &["glossary/**"],
        &["plan", "review"],
    );
    let translator = writer(
        "translator",
        "Translator",
        "Translates one file into one language at a time.",
        "You translate one file into one language at a time, following the glossary and the \
         language's style. Keep every key, placeholder ({name}, %s), tag and line break, keep \
         the length close to the source where space is tight, and list in your report every \
         text you are unsure of.",
        "sonnet",
        "high",
        &["locales/**", "translations/**"],
        &["implement"],
    );
    let reviewer = checker(
        "language-reviewer",
        "Language reviewer",
        "Checks each translation's meaning, terms and fluency; changes nothing.",
        "You review each translation against its source: the meaning, the glossary's terms, \
         every placeholder and tag kept, the right formality, and text that reads as if it was \
         written in that language. List each problem with its key and a better version. You \
         change nothing.",
    );
    Template {
        id: "localization".into(),
        name: "Translation & localization".into(),
        description: "A localization lead who keeps the glossary, a translator, and a language \
                      reviewer who checks every file before the lead accepts it: an app's \
                      interface, documents or a website, into any language."
            .into(),
        category: category("content"),
        examples: vec![example(
            "An app's interface in Vietnamese and Japanese",
            "Start it on the folder that holds locales/en.json: your app's project, or a new \
             project with a copy of the file.",
            include_str!("briefs/localization.md"),
            "A glossary you approved, then locales/vi.json and locales/ja.json with every key, \
             placeholder and tag of the English, each checked by the language reviewer, and the \
             list of what stayed in English.",
        )],
        roles: vec![lead, translator, reviewer],
        flow: vec![handoff(
            "translator",
            "language-reviewer",
            "the translation",
        )],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// A course, a workshop or staff training: learning goals first, then
/// lessons and practice, each checked by a subject reviewer.
fn course_design() -> Template {
    let lead = files_lead(
        "lead",
        "Instructional designer",
        "Sets the learning goals and the outline, and accepts every lesson.",
        "You design the course from the brief: who the learners are, what they must be able to \
         do at the end, and the modules and lessons that get them there. Write a task per \
         lesson and per exercise set, and accept each only when it serves its learning goal at \
         the learners' level.",
        &["course/*.md"],
        &["plan", "review"],
    );
    let lessons = writer(
        "lesson-writer",
        "Lesson writer",
        "Writes the lessons.",
        "You write one lesson at a time from the outline: its learning goal first, then the \
         explanation in short steps with an example for each, then a summary, for the learners \
         the brief describes and at the length the task names.",
        "sonnet",
        "high",
        &["course/lessons/**"],
        &["implement"],
    );
    let exercises = writer(
        "exercise-author",
        "Exercise author",
        "Writes the exercises, quizzes and answer keys.",
        "You write the practice for each lesson or module: exercises that test its learning \
         goal, a short quiz, and an answer key that says why each answer is right and why the \
         likely wrong ones are wrong.",
        "sonnet",
        "medium",
        &["course/exercises/**", "course/answers/**"],
        &["implement"],
    );
    let reviewer = checker(
        "subject-reviewer",
        "Subject reviewer",
        "Checks accuracy, level and clarity; changes nothing.",
        "You review each lesson and exercise set: is it accurate, does it serve its learning \
         goal at the learners' level, and does every exercise have one right answer the lessons \
         taught. List each problem with its place and a fix. You change nothing.",
    );
    Template {
        id: "course-design".into(),
        name: "Course & training material".into(),
        description: "An instructional designer who sets the learning goals, a lesson writer, an \
                      exercise author, and a subject reviewer who checks every lesson and \
                      exercise set: a course, a workshop or staff training."
            .into(),
        category: category("content"),
        examples: vec![example(
            "A four-module self-study course",
            "A folder for the course (New project… makes one).",
            include_str!("briefs/course-design.md"),
            "An outline you approved, ten or so lessons with worked examples, and an exercise \
             set and a quiz with answer keys per module, each checked by the subject reviewer.",
        )],
        roles: vec![lead, lessons, exercises, reviewer],
        flow: vec![
            handoff("lesson-writer", "exercise-author", "the lesson"),
            handoff("lesson-writer", "subject-reviewer", "the lesson"),
            handoff("exercise-author", "subject-reviewer", "the exercises"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// Data to a report: cleaning and analysis as scripts that run again, a
/// report, and a checker who recomputes its numbers.
fn data_analysis() -> Template {
    let lead = files_lead(
        "lead",
        "Analysis lead",
        "Frames the questions, plans the analysis and accepts the findings.",
        "You turn the brief into questions the data can answer, plan the cleaning and the \
         analysis, and decide what the report may claim. Accept a finding only when its number \
         can be traced from the raw data through the scripts.",
        &["plans/**", "*.md"],
        &["plan", "review"],
    );
    let engineer = writer(
        "data-engineer",
        "Data engineer",
        "Cleans the data with scripts; never changes the raw files.",
        "You prepare the data with scripts in analysis/clean/: read data/raw/ and never change \
         it, write clean tables to data/clean/, and note every row you dropped or changed, and \
         why. Every step runs again from the raw files with one command.",
        "sonnet",
        "medium",
        &["analysis/clean/**", "data/clean/**"],
        &["implement"],
    );
    let analyst = writer(
        "analyst",
        "Analyst",
        "Answers the questions with scripts, tables and charts.",
        "You answer one question at a time with a script in analysis/questions/ that reads \
         data/clean/ and writes its tables and charts to outputs/: say what you found, how sure \
         you are, and what the data cannot tell.",
        "sonnet",
        "high",
        &["analysis/questions/**", "outputs/**"],
        &["implement"],
    );
    let author = writer(
        "report-writer",
        "Report writer",
        "Writes the report from the findings.",
        "You write the report from the analyst's findings for the readers the brief names: the \
         answers first, each with its number, chart and caveat, then the method. Every number \
         must be one an output file shows.",
        "sonnet",
        "medium",
        &["reports/**"],
        &["implement", "summarize"],
    );
    // Not read-only: it recomputes with scripts of its own, in checks/.
    let mut recompute = role(
        "checker",
        "Checker",
        "Recomputes the report's numbers with scripts of its own; writes only in checks/.",
        "You check the report's numbers: find each one in the outputs, recompute it from \
         data/clean/ with a script of your own in checks/, and list every number that does not \
         match, with both values. You change nothing outside checks/.",
        "sonnet",
        "high",
        "default",
        &["checks/**"],
    );
    recompute.classes = classes(&["review"]);
    Template {
        id: "data-analysis".into(),
        name: "Data analysis & report".into(),
        description: "An analysis lead, a data engineer who cleans the data with scripts, an \
                      analyst, a report writer, and a checker who recomputes every number in the \
                      report. The raw data is never changed."
            .into(),
        category: category("research"),
        examples: vec![example(
            "A year's sales, analysed and reported",
            "A folder with data/raw/sales_2026.csv (a new project with your file copied in). \
             Python 3 with pandas and matplotlib on this computer.",
            include_str!("briefs/data-analysis.md"),
            "A cleaning script that runs again from the raw file, a script and a chart per \
             question, and a four-page report whose every number the checker recomputed. \
             data/raw/ is untouched.",
        )],
        roles: vec![lead, engineer, analyst, author, recompute],
        flow: vec![
            handoff("data-engineer", "analyst", "the clean data"),
            handoff("analyst", "report-writer", "the findings"),
            handoff("report-writer", "checker", "the report"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// Support tickets to help that answers them: the topics behind them,
/// articles and saved replies, each checked for accuracy and privacy.
fn support_kb() -> Template {
    let lead = files_lead(
        "lead",
        "Support lead",
        "Finds what customers ask most and plans the articles.",
        "You turn support tickets into help that answers them: rank the problems customers have \
         most, decide the articles and the saved replies, and accept each only when a customer \
         could solve the problem with it alone.",
        &["plans/**"],
        &["plan", "review"],
    );
    let analyst = writer(
        "ticket-analyst",
        "Ticket analyst",
        "Groups the tickets by problem and counts them; keeps no personal data.",
        "You read the tickets and group them by the problem behind them: a count per topic, the \
         words customers use, and two or three typical questions for each, with every name, \
         email address, phone number and order number removed.",
        "sonnet",
        "medium",
        &["analysis/**"],
        &["classify", "summarize"],
    );
    let author = writer(
        "help-writer",
        "Help writer",
        "Writes the help articles and saved replies.",
        "You write help articles and saved replies from the analysis and what the product really \
         does: the answer first, then numbered steps, then what to do if it did not work. Use \
         the customers' words in titles, and never promise what the product does not do.",
        "sonnet",
        "medium",
        &["kb/**", "macros/**"],
        &["implement"],
    );
    let reviewer = checker(
        "support-reviewer",
        "Support reviewer",
        "Checks every article for accuracy, tone and privacy; changes nothing.",
        "You check each article and reply: every step right for the product today, the question \
         the analysis found answered, a kind and plain tone, and no personal data or \
         internal-only information. Report pass or fail with the line and the reason. You \
         change nothing.",
    );
    Template {
        id: "support-kb".into(),
        name: "Support knowledge base".into(),
        description: "A support lead, a ticket analyst who finds what customers ask most, a help \
                      writer, and a reviewer who checks every article and saved reply for \
                      accuracy, tone and privacy."
            .into(),
        category: category("business"),
        examples: vec![example(
            "Help articles from last month's tickets",
            "Start it on a folder with your help desk's export in tickets/ (a new project with \
             the file copied in).",
            include_str!("briefs/support-kb.md"),
            "The topics behind the tickets with their counts, five help articles and five saved \
             replies with no personal data, each checked by the support reviewer, and a list of \
             bugs for the product team.",
        )],
        roles: vec![lead, analyst, author, reviewer],
        flow: vec![
            handoff(
                "ticket-analyst",
                "help-writer",
                "the topics and the customers' words",
            ),
            handoff(
                "help-writer",
                "support-reviewer",
                "the articles and replies",
            ),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// A response to a request for proposal: every requirement found, answered
/// within the rules and priced, then checked.
fn proposal_response() -> Template {
    let lead = files_lead(
        "lead",
        "Bid lead",
        "Decides the response's strategy and keeps its compliance matrix.",
        "You lead the response to a request for proposal: read it whole, list every requirement \
         and how it is scored, decide the win themes, and plan each section with its page \
         limit. Accept a section only when it answers its requirements in the buyer's words, \
         within its limit.",
        &["response/*.md"],
        &["plan", "review"],
    );
    let analyst = writer(
        "requirements-analyst",
        "Requirements analyst",
        "Extracts every requirement, deadline and scoring rule.",
        "You extract every requirement of the request: each must and should, the format and page \
         limits, the deadlines and the scoring rules, each with the section and page it comes \
         from. Flag what is unclear as a question for the buyer.",
        "sonnet",
        "medium",
        &["analysis/**"],
        &["search", "summarize"],
    );
    let author = writer(
        "proposal-writer",
        "Proposal writer",
        "Writes the response's sections.",
        "You write one section of the response at a time: answer each requirement it covers in \
         the order the request asks, in the buyer's words, with evidence from the company's \
         material, within the page limit. Never claim a capability, certificate or reference \
         the material does not show.",
        "sonnet",
        "high",
        &["response/sections/**"],
        &["implement"],
    );
    let pricing = writer(
        "pricing",
        "Pricing analyst",
        "Builds the price and its assumptions.",
        "You build the price from the scope and the company's rates: a breakdown by phase and \
         role, the assumptions and exclusions, and the totals in the form the request asks for. \
         Show every calculation, and never guess a rate.",
        "sonnet",
        "high",
        &["pricing/**"],
        &["implement"],
    );
    let reviewer = checker(
        "compliance-reviewer",
        "Compliance reviewer",
        "Checks that every requirement is answered within the rules; changes nothing.",
        "You check the response against the request: every requirement answered where the \
         compliance matrix says, the page limits and the format kept, no claim without \
         evidence, and the same prices everywhere. Report each gap with its requirement and \
         place. You change nothing.",
    );
    Template {
        id: "proposal-response".into(),
        name: "Proposal & RFP response".into(),
        description: "A bid lead, a requirements analyst, a proposal writer, a pricing analyst, \
                      and a compliance reviewer who checks that every requirement is answered \
                      within the request's rules. Nothing is sent."
            .into(),
        category: category("business"),
        examples: vec![example(
            "A response to a city's request for proposal",
            "A folder with the request in rfp/ and your company's material in company/ (a new \
             project with the files copied in).",
            include_str!("briefs/proposal-response.md"),
            "The requirements and the questions for the buyer, a compliance matrix, every \
             section within its page limit, and a price with its assumptions, all checked by the \
             compliance reviewer. Nothing is sent.",
        )],
        roles: vec![lead, analyst, author, pricing, reviewer],
        flow: vec![
            handoff(
                "requirements-analyst",
                "proposal-writer",
                "the requirements",
            ),
            handoff(
                "requirements-analyst",
                "pricing",
                "the scope and the pricing rules",
            ),
            handoff("proposal-writer", "compliance-reviewer", "the sections"),
            handoff("pricing", "compliance-reviewer", "the price"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// A contract or a policy read against a playbook: every clause compared,
/// the differences weighed, changes proposed, every quote checked.
fn contract_review() -> Template {
    let lead = files_lead(
        "lead",
        "Lead reviewer",
        "Plans the review, weighs the risks and writes the summary.",
        "You lead the review of a contract or a policy against the playbook the brief names: \
         plan which clauses each role reads, weigh what they find, and write the summary, the \
         decisions first, each with its risk and the change you propose. This is not legal \
         advice: say where a qualified person must decide.",
        &["review/*.md"],
        &["plan", "review"],
    );
    let clauses = writer(
        "clause-analyst",
        "Clause analyst",
        "Maps every clause and compares it with the playbook.",
        "You read the document clause by clause and compare each with the playbook: what it \
         says in plain words, the playbook's position, and whether it matches, differs or is \
         missing. Quote each clause's number and text exactly.",
        "sonnet",
        "high",
        &["review/clauses/**"],
        &["search", "summarize"],
    );
    let risks = writer(
        "risk-analyst",
        "Risk analyst",
        "Rates each difference by likelihood and impact.",
        "You rate each difference the clause analysis found: what could go wrong, how likely it \
         is, what it would cost or block, and what would lower the risk. Rank them, and say \
         which need a lawyer's view.",
        "opus",
        "medium",
        &["review/risks/**"],
        &["summarize"],
    );
    let drafter = writer(
        "drafter",
        "Drafter",
        "Proposes changes, never touching the original.",
        "You draft the changes to propose: for each clause to change, the original text, the \
         text you propose and a one-line reason the other side can accept. Never change the \
         original document.",
        "sonnet",
        "high",
        &["review/redlines/**"],
        &["implement"],
    );
    let verifier = checker(
        "checker",
        "Checker",
        "Checks every quote, reference and change against the original; changes nothing.",
        "You check the review against the original document: every quote exact, every clause \
         number right, every proposed change made to the text it names, and nothing in the \
         playbook missed. List each problem with its place. You change nothing.",
    );
    Template {
        id: "contract-review".into(),
        name: "Policy & contract review".into(),
        description: "A lead reviewer, a clause analyst, a risk analyst, a drafter who proposes \
                      changes without touching the original, and a checker who verifies every \
                      quote. It prepares a decision; it is not legal advice."
            .into(),
        category: category("business"),
        examples: vec![example(
            "A SaaS agreement against your playbook",
            "A folder with the agreement in contract/ and your positions in playbook.md (a new \
             project with the files copied in).",
            include_str!("briefs/contract-review.md"),
            "Every clause compared with the playbook, the differences ranked by risk, proposed \
             changes for the ones that matter, and a one-page summary; the checker verified \
             every quote. Not legal advice.",
        )],
        roles: vec![lead, clauses, risks, drafter, verifier],
        flow: vec![
            handoff(
                "clause-analyst",
                "risk-analyst",
                "the differences from the playbook",
            ),
            handoff("risk-analyst", "drafter", "the risks to address"),
            handoff("drafter", "checker", "the proposed changes"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// Everything to hire for one role, without a candidate in it: the role,
/// the job description, the interviews and the first 90 days.
fn hiring_kit() -> Template {
    let lead = files_lead(
        "lead",
        "Hiring lead",
        "Defines the role and the process, and accepts every part of the kit.",
        "You define the role from the brief (what the person will do, what they must bring, what \
         can be learned) and plan the kit: the job description, the interviews and their \
         scorecards, and the onboarding plan. Accept each part only when it is fair, specific \
         and consistent with the others.",
        &["kit/*.md"],
        &["plan", "review"],
    );
    let job = writer(
        "job-writer",
        "Job description writer",
        "Writes the job description and the posting.",
        "You write the job description and its posting from the role: what the person will do \
         in their first year, the must-haves (few, and each one testable), the nice-to-haves, \
         the pay and the benefits as given, and how to apply, in inclusive, plain language with \
         no requirement the work does not need.",
        "sonnet",
        "medium",
        &["kit/job/**"],
        &["implement"],
    );
    let interviews = writer(
        "interview-designer",
        "Interview designer",
        "Designs the interview stages, questions and scorecards.",
        "You design the interviews from the role: the stages and what each assesses, structured \
         questions with what a strong, an adequate and a weak answer shows, a practical \
         exercise of at most two hours, and a scorecard per stage. Every question tests a \
         must-have, and none asks about age, family, health, origin or anything else the law \
         protects.",
        "sonnet",
        "high",
        &["kit/interviews/**"],
        &["implement"],
    );
    let onboarding = writer(
        "onboarding-planner",
        "Onboarding planner",
        "Plans the first 90 days.",
        "You plan the new hire's first 90 days: what is ready before day one, the first week day \
         by day, the goals for 30, 60 and 90 days, who helps with what, and how progress is \
         checked.",
        "sonnet",
        "medium",
        &["kit/onboarding/**"],
        &["implement"],
    );
    let reviewer = checker(
        "fairness-reviewer",
        "Fairness reviewer",
        "Checks the kit for bias, lawfulness and consistency; changes nothing.",
        "You check every part of the kit: words that would put off qualified people, \
         requirements the work does not need, questions that are unlawful or unfair to ask, \
         scorecards that match their questions, and parts that agree with each other. Report \
         each problem with its place and a fix. You change nothing.",
    );
    Template {
        id: "hiring-kit".into(),
        name: "Hiring kit".into(),
        description: "A hiring lead, a job description writer, an interview designer, an \
                      onboarding planner, and a fairness reviewer who checks every part for bias \
                      and consistency. No candidate's data is part of it."
            .into(),
        category: category("business"),
        examples: vec![example(
            "A hiring kit for a senior backend engineer",
            "A folder for the kit (New project… makes one).",
            include_str!("briefs/hiring-kit.md"),
            "The role you approved, a job description and a posting, four interview stages with \
             questions and scorecards, and a 90-day onboarding plan; the fairness reviewer \
             checked every part.",
        )],
        roles: vec![lead, job, interviews, onboarding, reviewer],
        flow: vec![
            handoff("job-writer", "interview-designer", "the must-haves"),
            handoff("job-writer", "fairness-reviewer", "the job description"),
            handoff(
                "interview-designer",
                "fairness-reviewer",
                "the interviews and scorecards",
            ),
            handoff(
                "onboarding-planner",
                "fairness-reviewer",
                "the onboarding plan",
            ),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// An event planned down to the minute, within its budget: logistics, what
/// attendees read, and a check of every fact and sum. Nothing is booked.
fn event_planning() -> Template {
    let lead = files_lead(
        "lead",
        "Event lead",
        "Owns the event's goal, budget and timeline, and accepts every part.",
        "You plan the event from the brief: its goal and audience, the budget, the timeline back \
         from the day, and a task for each part. Keep one list of the decisions that are the \
         user's (venue, dates, spending), and accept a part only when it fits the budget and \
         the timeline.",
        &["event/*.md"],
        &["plan", "review"],
    );
    let logistics = writer(
        "logistics",
        "Logistics planner",
        "Plans the venue, food, equipment and the run of the day.",
        "You plan the logistics: venues compared on the brief's needs, food for the diets it \
         names, equipment, access for everyone, and the run of the day minute by minute, with \
         every cost in event/budget.csv. Contact nobody and book nothing: list what needs \
         booking, and by when.",
        "sonnet",
        "medium",
        &["event/logistics/**", "event/budget.csv"],
        &["implement", "ops"],
    );
    let comms = writer(
        "communications",
        "Communications writer",
        "Writes the invitation, the reminders and the event page.",
        "You write what the attendees read: the event page, the invitation, the reminders, the \
         instructions for the day and the thank-you, each with the date, the time and the place \
         exactly as the plan has them. You send nothing.",
        "sonnet",
        "medium",
        &["event/comms/**"],
        &["implement"],
    );
    let reviewer = checker(
        "event-reviewer",
        "Event reviewer",
        "Checks every part against the brief, the budget and the timeline; changes nothing.",
        "You check every part of the plan: the facts the same everywhere (dates, times, places, \
         prices), the budget's arithmetic and its total within the limit, deadlines that can be \
         met, and access and diets covered. Report each problem with its place. You change \
         nothing.",
    );
    Template {
        id: "event-planning".into(),
        name: "Event planning".into(),
        description: "An event lead, a logistics planner who keeps the budget, a communications \
                      writer, and a reviewer who checks every part against the brief, the budget \
                      and the timeline. Nothing is booked or sent."
            .into(),
        category: category("business"),
        examples: vec![example(
            "A one-day hackathon for 60 people",
            "A folder for the plan (New project… makes one).",
            include_str!("briefs/event-planning.md"),
            "Three venues compared for you to choose from, food for every diet, the run of the \
             day, a budget within the limit, the attendees' messages, and a timeline of what to \
             book by when. Nothing is booked.",
        )],
        roles: vec![lead, logistics, comms, reviewer],
        flow: vec![
            handoff("logistics", "communications", "the facts of the day"),
            handoff("logistics", "event-reviewer", "the plan and the budget"),
            handoff("communications", "event-reviewer", "the messages"),
        ],
        integration: lead_reviews("lead"),
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// An implementer of a built-in: one of a kind that shares its queue, test
/// first, in a worktree of its own.
fn implementer(n: u8) -> RoleDef {
    let mut r = role(
        &format!("implementer-{n}"),
        &format!("Implementer {n}"),
        "Implements tasks of the approved plan, test first.",
        &format!(
            "You implement one task of the approved spec at a time: first a test that fails, \
             then the code that makes it pass, then the checks the task names. {WORKER_HABITS}"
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
        // Software
        software_delivery(),
        spec_driven_delivery(),
        end_to_end_delivery(),
        bug_fixing(),
        several_projects(),
        across_computers(),
        mac_windows_delivery(),
        several_teams(),
        module_team(),
        upkeep::maintenance_crew(),
        upkeep::migration(),
        upkeep::security_review(),
        // Products, apps and games
        product::product_discovery(),
        product::game_studio(),
        product::mobile_app(),
        product::website(),
        // Marketing and media
        campaign::campaign_studio(),
        marketing_campaign(),
        content_production(),
        // Writing and content
        documentation(),
        long_form_writing(),
        localization(),
        course_design(),
        // Research and data
        research(),
        data_analysis(),
        // Business and operations
        browser_operations(),
        support_kb(),
        proposal_response(),
        contract_review(),
        hiring_kit(),
        event_planning(),
    ]
}
