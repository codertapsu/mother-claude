//! The team tools' definitions: their names, what each is for, and the
//! arguments each takes.

use super::*;
use crate::orchestration::board::ASIDE_MAX;
use crate::orchestration::teams::ROLE_REQUESTS_OPEN_MAX;
use crate::orchestration::templates::MAX_ROLES;

pub(super) fn read_only() -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(true),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
        ..Default::default()
    })
}

pub(super) fn writes() -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        open_world_hint: Some(false),
        ..Default::default()
    })
}

pub(super) fn id_property() -> Value {
    json!({ "type": ["integer", "string"], "description": "The task's number (task_list shows it)." })
}

/// A ruling, as `task_update` and `team_goal` take it.
pub(super) fn ruling_property() -> Value {
    json!({
        "type": "object",
        "description": "Lead: what you decided rather than let the work stall, recorded on the board for your user (a goal's rulings are listed with its report).",
        "properties": {
            "decided": { "type": "string", "maxLength": ITEM_MAX, "description": "What you decided." },
            "why": { "type": "string", "maxLength": NOTE_MAX, "description": "Why: what you weighed." },
            "costIfWrong": { "type": "string", "maxLength": ITEM_MAX, "description": "What it costs if it is wrong, and how it would be undone." }
        },
        "required": ["decided", "why", "costIfWrong"],
        "additionalProperties": false
    })
}

/// The team tools, in the order `tools/list` shows them.
pub fn definitions() -> Vec<ToolDef> {
    let classes = json!(TASK_CLASSES);
    vec![
        ToolDef {
            name: "task_create".into(),
            title: Some("Write a task packet".into()),
            description: "Write a task packet on the team's board for ONE role, or for any \
                role of a kind (kind: the first of them that is free takes it, and keeps it). \
                Mother Claude starts (or wakes) that role's session as capacity allows and \
                hands it the packet, already claimed. The worker sees only the packet and the project, \
                so make it self-contained: a one-line title, the goal (what and why, and what \
                done looks like), acceptance criteria it can check, the files it should touch \
                (inside its role's paths, see team_roles), the files its work must leave when \
                its result is a document rather than a diff (deliverables: Mother Claude checks \
                each at its task_done), constraints, a priority (0 highest … \
                3, default 2), a class, the goal it is for (goalId: team_status lists the goals; \
                a goal still planning keeps its tasks waiting until its plan is approved) and \
                the tasks it builds on (dependsOn: Mother Claude hands it out once each of them \
                is done and its work merged, so a goal's whole plan can be written at once). One \
                task per role and \
                change; split work that spans roles. A worker's task is a proposal: work it \
                found beyond the task it holds (parent), which waits until the lead or the user \
                accepts it — propose such work rather than doing it on the side. A proposal is \
                for its task's goal unless it names another and never more urgent than that \
                task; a role has at most 5 waiting. The answer has its number and, when it waits, \
                for what."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "maxLength": TITLE_MAX, "description": "One line: what to do." },
                    "goal": { "type": "string", "maxLength": GOAL_MAX, "description": "What and why, and what done looks like." },
                    "acceptance": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CRITERIA, "description": "Checks the result must pass." },
                    "role": { "type": "string", "description": "The role that does it (a role id from team_roles)." },
                    "kind": { "type": "string", "description": "Instead of role: any role of this kind (team_roles lists each role's kind)." },
                    "team": { "type": "string", "description": "Instead of role, the lead's: a team that works for this one, by its label (team_roles lists them). The task becomes a goal on that team's board: it plans, does and reviews the work itself, then hands it over." },
                    "class": { "type": "string", "enum": classes, "description": "What kind of work it is (picks the model)." },
                    "priority": { "type": "integer", "minimum": 0, "maximum": 3 },
                    "files": { "type": "array", "items": { "type": "string" }, "maxItems": FILES_MAX, "description": "Files to read or change, relative to the project." },
                    "deliverables": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_DELIVERABLES, "description": "The files its work must leave, relative to its role's checkout (its worktree, else its folder), with / between folders: at its task_done Mother Claude checks that each is there, not empty and changed by the task, and outcome \"done\" is refused while one is not." },
                    "constraints": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CRITERIA },
                    "packetOnly": { "type": "boolean", "description": "true: hand out this packet and nothing else, neither the goal's brief nor what the tasks it builds on found. For a cold reading, whose reader must not know beforehand what the text is meant to say. (Not on a worker's proposal.)" },
                    "goalId": { "type": "integer", "minimum": 1, "description": "The goal it is for: an open goal's number (team_status lists them)." },
                    "dependsOn": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "maxItems": 16, "description": "The tasks it builds on (their numbers): it starts once each of them is done and its work merged." },
                    "parent": { "type": "integer", "minimum": 1, "description": "A worker's proposal: the task you hold that it comes from (by default the one you hold)." }
                },
                "required": ["title", "goal"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_list".into(),
            title: Some("List the board's tasks".into()),
            description: "The tasks on the team's board, open ones first (by priority), with \
                their status (todo, claimed, in_progress, review, done, failed, cancelled), \
                role (or kind), priority, goal, what they depend on, what holds them back \
                (blocked) and who holds them. Filter by status, role (its own tasks and those \
                for its kind that no role took), kind, goal, or mine: true for the tasks this \
                session holds. Use task_get for a task's whole \
                packet and history."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "status": { "type": "array", "items": { "type": "string", "enum": ["todo", "claimed", "in_progress", "review", "done", "failed", "cancelled"] } },
                    "role": { "type": "string" },
                    "kind": { "type": "string" },
                    "mine": { "type": "boolean" },
                    "goal": { "type": "integer", "minimum": 1, "description": "Only the tasks of this goal." }
                },
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_get".into(),
            title: Some("Read a task".into()),
            description: "One task whole, where the other tools answer with it in short: its \
                packet (goal, acceptance criteria, files, \
                constraints), its progress notes, result, verdicts and history, and the brief \
                of the goal it is for."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "id": id_property() },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_claim".into(),
            title: Some("Claim a task".into()),
            description: "Take a todo task of your own role, or of your kind that no role \
                took. Rarely needed: a task Mother Claude hands you is already claimed for you. Claiming the task you hold \
                changes nothing."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "id": id_property() },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_update".into(),
            title: Some("Update a task".into()),
            description: "Report on the task you hold: a progress note (note), status \
                in_progress, blocked when you cannot go on (blocked: what you need; need: \
                context, decision or access — Mother Claude tells the lead, and asks your user \
                at once for access; an empty blocked clears it), set it aside until later when it \
                waits for something outside that nobody here can answer for, such as a render, a \
                deployment or a sign-off in another app (later, with a note that says what: then \
                end your turn, and Mother Claude hands it back to you at that time; takeNext: \
                true when you can do your next task meanwhile), or give it \
                back (status todo). \
                The lead also answers what a task needs (blocked: \"\" with a note) or passes \
                the question on to your user when only they can answer it (askUser: true), \
                records what it decided rather than let the work stall (ruling: decided, why, \
                costIfWrong), reprioritises (priority), reassigns (role; or kind, for any role \
                of that kind), edits the packet (title, goal, acceptance, files, deliverables, \
                constraints, packetOnly, class), moves it to another goal (goalId; 0 for none), changes what it builds on (dependsOn: the whole list, [] for \
                nothing), accepts a worker's proposal (blocked: \"\", after changing what it \
                needs) or declines it (status cancelled, with a note saying why), accepts a task \
                in review (status done: the tasks that depend on it start once its work is \
                merged too), says that a done task's work went in as another commit or needs no \
                merge (merged: true), sends one \
                back (status todo with a note; escalate: true for a stronger \
                model or more effort) and cancels (status cancelled). Finish your own task \
                with task_done, not here."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "status": { "type": "string", "enum": ["todo", "in_progress", "done", "failed", "cancelled"] },
                    "note": { "type": "string", "maxLength": NOTE_MAX },
                    "blocked": { "type": "string", "maxLength": NOTE_MAX },
                    "later": { "type": "string", "description": "With note: how long until it is looked at again, \"5m\" to \"7d\" (\"30m\", \"2h\", \"1h30m\"). \"now\" ends it early: your own, or as the lead a worker's." },
                    "takeNext": { "type": "boolean", "description": format!("With later: true when you can do another of your tasks meanwhile. Mother Claude hands you your next one, and this one back at its time. A role keeps at most {ASIDE_MAX} set aside so, and one that works in a worktree of its own none. Left out: as you said the last time, at first false.") },
                    "forUser": { "type": "string", "maxLength": ITEM_MAX, "description": "With later, when it waits for your user to do something elsewhere: what, in one line, with the address when there is one. They read it under What needs you, are told once, and have nothing to answer. It stays there while you set the task aside again, until you send another, or \"\" once it is done." },
                    "priority": { "type": "integer", "minimum": 0, "maximum": 3 },
                    "role": { "type": "string" },
                    "kind": { "type": "string", "description": "For any role of this kind instead of one role (nobody holds it then)." },
                    "title": { "type": "string", "maxLength": TITLE_MAX },
                    "goal": { "type": "string", "maxLength": GOAL_MAX },
                    "acceptance": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CRITERIA },
                    "files": { "type": "array", "items": { "type": "string" }, "maxItems": FILES_MAX },
                    "deliverables": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_DELIVERABLES, "description": "The files its work must leave, the whole list ([] for none)." },
                    "constraints": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CRITERIA },
                    "packetOnly": { "type": "boolean", "description": "Whether its role gets this packet and nothing else (see task_create)." },
                    "class": { "type": "string", "enum": classes },
                    "escalate": { "type": "boolean" },
                    "goalId": { "type": "integer", "minimum": 0, "description": "The goal it is for (0: none)." },
                    "dependsOn": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "maxItems": 16, "description": "What it builds on, the whole list ([] for nothing): it starts once each is done and its work merged." },
                    "need": { "type": "string", "enum": NEEDS, "description": "With blocked: what you need to go on — context (something you do not know), a decision (a choice that is not yours to make) or access (to a system, an account or a secret, which only your user gives)." },
                    "askUser": { "type": "boolean", "description": "The lead: pass the task's question on to your user, who answers it on the board." },
                    "merged": { "type": "boolean", "enum": [true], "description": "The lead, on a done task: its work was merged as another commit (a squash, a rebase), or is not to be merged. Mother Claude finds every other merge by its commit." },
                    "ruling": ruling_property()
                },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_done".into(),
            title: Some("Finish a task".into()),
            description: "Finish the task you hold. Say what you did in summary (the lead \
                reads it before your diff), the branch it is on (a worktree role's \
                worktree-<role>) and the files you changed; acceptance: your answer to each of \
                the task's acceptance criteria, by its number; evidence: the commands you ran \
                to check it, each with its exit code and the end of its output; gatePassed when \
                you ran the integration gate. outcome \"done\" only when every criterion \
                passed; \"doneWithConcerns\" with your concerns when one did not, or something \
                is not right or you are not sure of it (the task then goes to review); \
                \"failed\" when you could not do it — say why. When the task names files to \
                deliver, Mother Claude checks each one first (there, not empty, changed by the \
                task; in your own worktree, committed): \"done\" is refused while one is not. \
                A worker's finished \
                task goes to the lead's review when the team reviews; when Mother Claude runs \
                the team's gate, it runs it in your worktree first, and a failure comes back \
                to you with its output. Then wait for Mother Claude's next message."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "summary": { "type": "string", "maxLength": SUMMARY_MAX },
                    "outcome": { "type": "string", "enum": ["done", "doneWithConcerns", "failed"] },
                    "concerns": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CONCERNS, "description": "What is not right, or what you are not sure of: a sentence each." },
                    "evidence": {
                        "type": "array",
                        "maxItems": MAX_EVIDENCE,
                        "items": {
                            "type": "object",
                            "properties": {
                                "cmd": { "type": "string" },
                                "exit": { "type": "integer" },
                                "tail": { "type": "string", "description": "The end of what it printed (at most 2,000 characters)." }
                            },
                            "required": ["cmd"],
                            "additionalProperties": false
                        },
                        "description": "The commands you ran to check the work."
                    },
                    "acceptance": {
                        "type": "array",
                        "maxItems": MAX_CRITERIA,
                        "items": {
                            "type": "object",
                            "properties": {
                                "item": { "type": "integer", "minimum": 1, "description": "The criterion's number in the task's list, 1 first." },
                                "status": { "type": "string", "enum": ["passed", "failed", "blocked", "notRun"] },
                                "note": { "type": "string", "maxLength": ITEM_MAX, "description": "What showed it: the command and what it printed, or where you looked." }
                            },
                            "required": ["item", "status"],
                            "additionalProperties": false
                        },
                        "description": "Your answer to each of the task's acceptance criteria. outcome \"done\" needs every one passed."
                    },
                    "branch": { "type": "string" },
                    "changedFiles": { "type": "array", "items": { "type": "string" } },
                    "gatePassed": { "type": "boolean" }
                },
                "required": ["id", "summary"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_diff".into(),
            title: Some("What a task's work changed".into()),
            description: "What a task's work changed, read from git by Mother Claude (never \
                from a branch or commit anybody names): from the commit its role's checkout was \
                at when the task was first handed out to the one it was at when the task was \
                done — while the task is open, where that checkout is now. Every changed file \
                with its lines added and removed, then each file's patch (ten lines of \
                context) as far as max bytes allow (60,000 by default, at most 200,000; 0 for \
                the list alone); patches that did not fit are named in omitted: ask for them \
                with files (paths as the list gives them, at most 20). goal instead of id: the \
                goal's whole change, from where the team's branch was when its plan was \
                approved to where it is now (once the goal is done, to where its work ended \
                when it closed). With team, the lead's: of a team that works for this one. A \
                folder that is not a git repository has no \
                diff: you get the files its role said it changed. Read-only."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "goal": { "type": ["integer", "string"], "description": "A goal's number instead of a task's (team_status lists them)." },
                    "team": { "type": "string", "description": "The task's or the goal's team, when it is one that works for yours (its label)." },
                    "files": { "type": "array", "items": { "type": "string" }, "maxItems": code::MAX_ASKED, "description": "Only these files' patches." },
                    "max": { "type": "integer", "minimum": 0, "maximum": code::MAX_BUDGET, "description": "The patches' byte budget." },
                    "from": { "type": "string", "enum": ["base", "lastReview"], "description": "Where a task's diff starts: base (where its work started, the default) or lastReview (where its work was at its last verdict: what changed since)." }
                },
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_review".into(),
            title: Some("Give a review's verdict".into()),
            description: "Give your verdict on a finished task's work at the review stage it \
                waits at: as the holder of its review task (Mother Claude hands you one: id is \
                the task under review, or your review task), as the lead at the lead's stage, \
                or as the lead of a team that reviews without stages. Read its packet \
                (task_get) and what its work changed (task_diff) first, and do not take its \
                report on trust. verdict approve: it does what its packet asks and is right — \
                it goes on to its next stage, or it is done. changes: it goes back to its role \
                with your findings, and its review resumes at this stage once it is done \
                again; changes needs a critical or important finding, or spec missing or \
                extra. Approve with a critical finding, or with spec missing or extra, is \
                refused. spec: does it do what its packet asks — ok, missing (something asked \
                is not done) or extra (it does more than asked). Each finding: severity \
                (critical: wrong or unsafe, must be fixed; important: to fix before it is \
                accepted; minor: worth knowing), the file and line when there is one, and what \
                is wrong. cannotVerify: what you could not check, and why. A role never reviews \
                its own work. A task sent back in its role's last round (the team's maxRounds, \
                three by default) goes to a new session of its role for two rounds more; sent back after those, it waits for the lead's ruling, and the \
                lead's verdict then carries one. goal instead of id: your verdict on a goal's \
                whole change (task_diff {goal}) in its final review, which Mother Claude opens \
                once the goal's tasks have ended — as the holder of its review task, as the lead \
                at the lead's stage or when a ruling is due. approve: its next stage, or the \
                goal is approved and the lead does its finish step; changes: the lead writes \
                the fix tasks and the review reads the change again once they have ended — \
                asked a second time, it waits for the lead's ruling. Once changes were asked \
                for, the lead may rule that none is needed: approve, with a ruling. head: the \
                commit you read, as task_diff gave it (its head); when the work moved on since, \
                your verdict is refused (work_moved): read it again. With team and goal, the \
                lead's: the last stage of the final review of a goal your team gave a team that \
                works in a repository of its own."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": ["integer", "string"], "description": "The task under review (or the review task you hold)." },
                    "goal": { "type": ["integer", "string"], "description": "A goal's number instead: your verdict in its final review." },
                    "team": { "type": "string", "description": "With goal: the team whose goal it is, one that works for yours (its label)." },
                    "verdict": { "type": "string", "enum": ["approve", "changes"] },
                    "spec": { "type": "string", "enum": ["ok", "missing", "extra"], "description": "Does it do what its packet asks (ok when left out)." },
                    "summary": { "type": "string", "maxLength": SUMMARY_MAX, "description": "Your verdict in a few sentences." },
                    "findings": {
                        "type": "array",
                        "maxItems": MAX_FINDINGS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "severity": { "type": "string", "enum": ["critical", "important", "minor"] },
                                "file": { "type": "string", "maxLength": FILE_REF_MAX, "description": "The file, relative to its role's folder." },
                                "line": { "type": "integer", "minimum": 1 },
                                "text": { "type": "string", "maxLength": ITEM_MAX, "description": "What is wrong, and what would fix it." }
                            },
                            "required": ["severity", "text"],
                            "additionalProperties": false
                        }
                    },
                    "cannotVerify": { "type": "array", "items": { "type": "string", "maxLength": ITEM_MAX }, "maxItems": MAX_CANNOT_VERIFY, "description": "What you could not check, and why." },
                    "ruling": ruling_property(),
                    "head": { "type": "string", "description": "The commit you read: the head task_diff gave you." }
                },
                "required": ["verdict"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_roles".into(),
            title: Some("Who is on the team".into()),
            description: "The team's roles: each one's id (the address for team_send), title, \
                session name, state (notStarted, waiting, starting, running, idle, stopped), \
                what it is for, the files it may change, whether it is read-only or works in \
                a worktree, its kind (the roles of one kind share the tasks written for the \
                kind), and which role you are. For a lead whose team other teams work for: \
                those teams (teams), each a name task_create takes as team."
                .into(),
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_status".into(),
            title: Some("The team now".into()),
            description: "What waits for you (yourMoves: each thing that is yours to do next \
                on the board, oldest first, with its goal or task; empty when nothing is) — \
                read it first when you come back to the team's work; the board's counts per \
                status; per role: its state, model, the task it holds, how many wait for it, \
                and why it waits when capacity holds it back; and the board's goals (the open \
                ones, then the last that ended), each with its status and how many of its \
                tasks are open and done. With team, a team that works for this one as it \
                stands: its goals, its roles, and whose move each thing is."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "team": { "type": "string", "description": "The lead's: a team that works for this one (its label, from team_roles)." }
                },
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_playbook".into(),
            title: Some("A step's checklist".into()),
            description: "The checklist for a step of a team's work, as Mother Claude's teams \
                do it: planning (the lead takes a goal from its brief to an approved plan), \
                task (doing a task you were handed, through to task_done), review (giving a \
                verdict on a task's work or a goal's whole change with task_review), finish \
                (the lead integrates a goal's approved work and closes it), leading (the lead of \
                a team that others work for: their parts, their plans, their work). Read it as \
                you start that step, and follow it."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "step": { "type": "string", "enum": super::super::playbook::Step::ALL.map(|s| s.as_str()), "description": "The step you are starting." }
                },
                "required": ["step"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_goal".into(),
            title: Some("Set or change a goal".into()),
            description: "Lead only. The goals the board's work is for (the user's brief for \
                the team is one). Without id, set a new goal: title, brief (what it is for and \
                what done looks like), planRef (where its plan is written in the repository). \
                With only id, read a goal whole, its tasks and its rulings (a change answers \
                with it in short). With id and what \
                changes, change it: status active once its task packets are written (each names it with goalId; \
                its tasks wait until then, and when your user approves the team's plans this \
                asks them: they approve it or send it back), done once its tasks have ended \
                (report: what came of it, required) — when some are done, in a team that \
                reviews goals once its final review approved it, and after its finish step: a \
                merge into the target, which Mother Claude checks, or a pull request you name \
                (pullRequest), and with suggestions, what you would change in the team after \
                it, which your user applies or not — cancelled when it is dropped (its open tasks are cancelled with it), planning \
                to rework its plan; ruling records what you decided about it (decided, why, \
                costIfWrong). after: the goals it comes after, when it builds on their work: its \
                plan may be approved meanwhile, and its tasks start once they are done. With id \
                and ask, ask your user what only they can decide about it (see ask): they answer \
                on their phone or desktop, you hear each answer, and the plan's approval waits \
                for their answers; withdraw takes yours back. team_status lists the goals. \
                With team, a team that works for this one: its goal {team, id} read with its \
                plan, and answered when that is yours — its plan approved (status active, \
                planRev as you read it) or sent back (note), its questions answered (answers), \
                or passed on to your user (askUser)."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": ["integer", "string"], "description": "The goal's number; leave it out to set a new goal." },
                    "team": { "type": "string", "description": "With id: a goal of this team, one that works for yours (its label). Only status active, planRev, note, answers and askUser go with it." },
                    "planRev": { "type": "string", "description": "With team and status active: the plan's revision as you read it (planRev): the approval is refused once the plan has changed since." },
                    "note": { "type": "string", "maxLength": NOTE_MAX, "description": "With team: its plan goes back with what to change." },
                    "answers": { "type": "array", "maxItems": 12, "description": "With team: your answers to its questions, each by its number: the options picked (from 1), and your words.", "items": { "type": "object", "properties": { "question": { "type": "integer", "minimum": 1 }, "picked": { "type": "array", "items": { "type": "integer", "minimum": 1 } }, "text": { "type": "string", "maxLength": ANSWER_MAX } }, "required": ["question"], "additionalProperties": false } },
                    "askUser": { "type": "boolean", "description": "With team: true passes what the goal waits for on to your user." },
                    "title": { "type": "string", "maxLength": TITLE_MAX, "description": "One line: what the goal is." },
                    "brief": { "type": "string", "maxLength": BRIEF_MAX, "description": "What it is for, and what done looks like." },
                    "status": { "type": "string", "enum": ["planning", "active", "done", "cancelled"] },
                    "planRef": { "type": "string", "maxLength": PLAN_REF_MAX, "description": "Where its plan is written: a path in the repository." },
                    "report": { "type": "string", "maxLength": REPORT_MAX, "description": "What came of it: a goal is closed as done with one." },
                    "pullRequest": { "type": "string", "description": "With status done, when the team's work goes to a pull request: its address (https://…)." },
                    "ruling": ruling_property(),
                    "ask": {
                        "type": "array",
                        "maxItems": 3,
                        "description": "With id, in a call of its own: questions for your user about the goal, only what they can decide (at most 3 at a time, 12 waiting at once). Each: text; options (2 to 6 answers, or none for an answer in their words); multi (several may be picked); freeText (their own words are welcome beside the options); why (what the answer changes: required); recommended (the number of the option you recommend, from 1).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string", "maxLength": QUESTION_MAX },
                                "options": { "type": "array", "items": { "type": "string", "maxLength": OPTION_MAX }, "maxItems": 6 },
                                "multi": { "type": "boolean" },
                                "freeText": { "type": "boolean" },
                                "why": { "type": "string", "maxLength": WHY_MAX },
                                "recommended": { "type": "integer", "minimum": 1 }
                            },
                            "required": ["text", "why"],
                            "additionalProperties": false
                        }
                    },
                    "withdraw": { "type": "array", "items": { "type": "integer" }, "description": "With id: the numbers of your questions on it that need no answer now." },
                    "after": { "type": "array", "items": { "type": "integer" }, "maxItems": 8, "description": "The goals it comes after, all of them (at most 8; [] takes the order away): its tasks start once each is done." },
                    "suggestions": {
                        "type": "array",
                        "maxItems": 5,
                        "description": "With status done: what this goal taught you the team should change, at most 5, each with why (what the goal showed). charterAppend: a line for a role's charter (role, text); reviewRounds: the rounds of review a task gets from its role's conversation (value, 1 to 9); stage: a review stage to add after the team's (value: {id, by, focus, classes, paths}); check: a check to add (value: {id, title, cmd, folder, classes, paths, minutes, whole}). Your user reads each on the goal and applies it or not: nothing changes until they do. A permission mode, a computer, an account, a budget, a role's paths or its tools are never suggested.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": { "type": "string", "enum": ["charterAppend", "reviewRounds", "stage", "check"] },
                                "role": { "type": "string", "description": "charterAppend: the role whose charter it adds to." },
                                "text": { "type": "string", "description": "charterAppend: the line it adds (at most 600 characters); else the change in a line." },
                                "value": { "type": ["integer", "object"], "description": "reviewRounds: the rounds; stage, check: the one it adds, as a template writes it." },
                                "why": { "type": "string", "description": "What the goal showed: your user reads it before deciding (at most 600 characters)." }
                            },
                            "required": ["kind", "why"],
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_request_role".into(),
            title: Some("Start a role's session".into()),
            description: "Lead only. Ask Mother Claude to start a role's session now, without \
                a task. It starts when capacity allows; the answer says whether it started or \
                waits, and why. Rarely needed: a role with a task on the board starts by \
                itself, and so does one you write to with team_send."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "role": { "type": "string" } },
                "required": ["role"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_propose_role".into(),
            title: Some("Ask for a role the team lacks".into()),
            description: format!(
                "Lead only. Ask for a role the team lacks — a skill none of its roles \
                has, or more hands of a kind: its id, title, what it is for (description), its \
                charter, the files it may change (paths; or readOnly) and why the team needs it \
                now. Your user grants or declines it, and you hear of their answer, unless your \
                team lets you add roles: then it joins at once. Where it runs, its account, \
                folders beyond the team's, a budget and running without permission prompts stay \
                your user's to set. At most {ROLE_REQUESTS_OPEN_MAX} of your requests wait at once, and a \
                team has at most {MAX_ROLES} roles. Once it joins, hand it tasks as any role's."
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Its id: lower-case letters, digits and -, as the team's roles' ids (team_roles lists them)." },
                    "title": { "type": "string", "description": "Its name, as people read it." },
                    "description": { "type": "string", "description": "One line: what it is for." },
                    "charter": { "type": "string", "description": "Its standing instructions: what it does and how, what it never does." },
                    "why": { "type": "string", "description": "Why the team needs it now: your user reads it before deciding." },
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "The files it may change: globs relative to its folder. Needed unless it is read-only." },
                    "readOnly": { "type": "boolean", "description": "It changes nothing (a reviewer, a researcher)." },
                    "worktree": { "type": "boolean", "description": "It works in a git worktree of its own: give one to each role that writes beside others." },
                    "kind": { "type": "string", "description": "A kind it shares tasks with (team_roles lists each role's kind)." },
                    "folder": { "type": "string", "description": "The team's folder it works in (a folder's id); absent: the home folder." },
                    "addFolders": { "type": "array", "items": { "type": "string" }, "description": "The team's other folders it may use as well." },
                    "model": { "type": "string", "description": "The model it usually runs on: opus, sonnet, haiku or fable." },
                    "effort": { "type": "string", "description": "Its usual effort: low, medium, high, xhigh or max." },
                    "permissionMode": { "type": "string", "enum": ["default", "acceptEdits", "plan"] },
                    "classes": { "type": "array", "items": { "type": "string", "enum": classes }, "description": "The kinds of task it usually takes." }
                },
                "required": ["id", "title", "description", "charter", "why"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_propose_team".into(),
            title: Some("Ask for a team that works for yours".into()),
            description: "Lead only, in a team that works for no other. Ask for a team of its \
                own to do a part of the application: a module with several features, or a \
                mini-app, too large for a role of yours. Name one of your user's templates, what \
                the team is for, the files it owns, and why the work needs it now. One your \
                team's template names already (team_roles, teamsNotStarted) takes only its id \
                and why. It starts nothing: your user starts it — its folder, its account, its \
                computers, a budget and running without permission prompts are theirs to choose — \
                or declines, and you hear which. Then you give it work with task_create (team). \
                At most 3 of your requests wait at once, and a team leads at most 8."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Its id: lower-case letters, digits and - (such as \"pay\")." },
                    "why": { "type": "string", "description": "Why the work needs a team of its own now: your user reads it before deciding." },
                    "title": { "type": "string", "description": "Its name, as people read it." },
                    "description": { "type": "string", "description": "One line: its part of the work." },
                    "template": { "type": "string", "description": "The id of the template it starts from; one that is not there is refused with the list." },
                    "owns": { "type": "array", "items": { "type": "string" }, "description": "The files it may change: globs relative to the project. Two teams never own the same." },
                    "mount": { "type": "string", "description": "Only for one with a repository of its own: the folder it belongs at in the whole application (such as apps/pay)." }
                },
                "required": ["id", "why"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_send".into(),
            title: Some("Write to another role".into()),
            description: "Write a message to another role of your team: a question, an \
                answer, a hand-over note. `to` is a role's id (team_roles lists them) or \
                \"lead\"; the lead may also write to \"all\", and to the lead of another team \
                of its application (\"<team>/lead\"). Mother Claude hands it to that \
                role's session at once when it runs (it reads it at its next step) and with \
                its next start when it does not: a message from the lead starts a stopped \
                role, anybody's starts the lead, and a worker's to a stopped worker waits \
                until that role next starts. Name the task it is about (task) when there is \
                one. At most 4,000 characters; point to a file or a task for more. Your user \
                reads the team's thread. The board stays the record of the work: progress and \
                results go there (task_update, task_done). The answer says who got it and who \
                gets it later, and why."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "to": { "type": "string", "description": "A role's id, \"lead\", or (the lead only) \"all\" or another team's lead, \"<team>/lead\"." },
                    "message": { "type": "string", "description": "What you have to say, at most 4,000 characters." },
                    "task": { "type": ["integer", "string"], "description": "The number of the task it is about, when there is one (to a team that works for yours: the task it does)." }
                },
                "required": ["to", "message"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "session_summary".into(),
            title: Some("What a role's session is doing".into()),
            description: "Lead only, read-only. What a role's session is doing now: running \
                or not, its activity, the task it holds, its last prompt and last message, \
                and its cost so far. It does not disturb the session; to write to it use \
                team_send."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "role": { "type": "string" } },
                "required": ["role"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
    ]
}
