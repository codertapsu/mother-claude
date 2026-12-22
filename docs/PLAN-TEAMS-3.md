# Teams 3: what LoopForge teaches our teams

**Status: approved on 2026-12-21, grounded in v0.20.1 (main at `b19f914`). Work in progress:
the [Progress](#progress) section says where it stands.** This is the plan the work follows.
When the implementation has to depart from it, the departure and its reason are written
under [Changes to this plan](#changes-to-this-plan) in the same commit; nothing departs from
it silently. What ships is described in [TEAMS.md](TEAMS.md), which each milestone updates.
The plan before it, Teams 2, is [PLAN-TEAMS.md](PLAN-TEAMS.md).

## Context

**The request.** Study LoopForge, an open-source platform for teams of coding agents; review
its source for malicious code before anything of it is taken; then enhance and refactor our
Teams with what it does better.

**What LoopForge is.** `github.com/Tencent/LoopForge`, MIT, reviewed at v0.4.6 (commit
`86bcbcd`, 2026-12-20): a self-hosted platform in Go with MySQL and Docker (about 225,000
lines of Go). Reusable delivery workflows called LOOPs (a graph of agent, script, approval and
sub-LOOP steps), roles, requirements, a chat assistant that dispatches LOOPs, an inbox of
steps that wait for a person, scheduled AI jobs, cost insights, run evaluation, an "evolution"
workbench, execution machines ("Runners"), chat-app bots, and ten coding CLIs it drives.

**Outcome.** Our Teams already cover most of what LoopForge's engine does, in a different
shape (a lead plans on a board, where LoopForge runs a fixed graph). What it has and we lack
are checks and controls around the work; those are what this plan adds, after a refactor
that makes room for them.

## Where the ideas come from

Before anything was taken, LoopForge's source was reviewed for malware, spyware, Trojans and
other malicious code: installers, build and CI files and the Runner's install script read in
full, every network address and download traced to a feature, hidden text and binaries
swept, the vendored editors compared with their npm releases, and the Go and npm dependency
hashes compared with the public checksum database and registry. **Nothing malicious was
found.** Running it is another matter: by design a bound Runner runs whatever its server
sends, and it reuses and refreshes this computer's Claude Code sign-in.

So this plan takes **ideas, not code**:

1. Nothing of LoopForge is run, installed, vendored or linked, and no skill or prompt of it is
   copied. The plan needs none of it.
2. Ideas are rebuilt in our own Rust and Angular, prompts in our own words.

## What LoopForge has, and where our Teams stand

| Area | LoopForge | Ours today | In this plan |
|---|---|---|---|
| The model | A fixed graph per LOOP: agent, script, approval, sub-LOOP steps; route labels; joins | A lead plans tasks on a board; dependencies, review stages, a gate, a final review, a finish step | Ours stays: it bends to the work where a graph cannot. No graph engine |
| A step's result | One result call with a reason; a missing result is asked for once, then goes to a person | `task_done`, `task_review`. A role that ends its turn without one waits forever (`launcher::tick_team` does nothing for an idle holder) | **M1** |
| Acceptance | Completion conditions per step; `local/`: a result per item | `Task.acceptance` is shown to the worker and never answered | **M1** |
| Scope | `local/`: a file list per task, checked against the worker's own report | `Task.files` is shown only; `changedFiles` is the role's claim | **M1**, from the diff Mother Claude reads |
| Decisions by a person | Each carries what the person saw (stale buttons fail); a reminder after an hour | Board states, no guard: a goal's verdict is recorded for the branch as it is when it arrives (`routes::goal_verdict`); one push when a need begins | **M1** |
| Requirements | Clarification rounds (questions with options); requirements that wait for others | Goals with plan approval; questions only on tasks; every goal starts at once | **M2** |
| Deliverables | Named files a step must produce, kept per attempt, previewed | A plan's path; diffs | **M2** |
| Verification | Several gates per role, after the work and before publishing | One command per team, on each worker's task; the whole change is the lead's to check | **M3** |
| Routing | Conditions choose the branch | Review stages by task class | **M3**: stages and checks by the files changed |
| Versions | 20 revisions of each LOOP and role, restore | A template save overwrites; a running team's edits cannot be undone | **M4** |
| Learning | Run evaluation with one-click patches; evolution workbench (replay, canary, auto mode) | The router learns a model per class; reports | **M4**: how a goal went, and suggestions you apply. No auto mode |
| Schedules | Job history with cost; shared, parameterised jobs | Routines keep their last run only | **M4** |
| Design by AI | An assistant edits a LOOP through typed operations | A canvas editor; import from a file | **M4**: a session proposes a template |

**Not taken**, and why: the Runner, sandboxes, other CLIs and managed sign-in refresh (we
have Machines, owned sessions and accounts, and never write a config directory); chat-app
bots; knowledge connectors and skill markets (Claude Code's own plugins and MCP servers do
this); an AI that answers permission prompts; script steps that run unasked beyond a
confirmed gate; HTML previews of what a role wrote (a page a role wrote would run in our
origin).

## The plan at a glance

| Step | You get | Commits |
|---|---|---|
| **M0** Refactor (no release of its own) | The 11,052-line board and four more large files split by area. Nothing behaves differently | 9 |
| **M1 · v0.21.0** Nothing stalls, nothing is approved blind | A role that stops without a result is asked once, then its task goes to the lead; a stalled team shows under *Needs you*; acceptance items answered one by one; the files a task really changed; a verdict names the commit it read; one reminder for what still waits for you | 9 |
| **M2 · v0.22.0** Questions, goals in order, deliverables | The lead asks you questions with options, on the goal; goals that wait for other goals; files a task must deliver, checked and readable from the phone | 8 |
| **M3 · v0.23.0** Checks that fit the change | Several checks instead of one gate, per folder, class or changed files; review stages only when certain files change; the checks run on a goal's whole change before its final review | 8 |
| **M4 · v0.24.0** A team that learns | Earlier versions of templates and of a running team's settings; how each goal went; the lead's suggestions, applied by you; routine history; a session proposes a template | 9 |

Each release is useful alone. This file is the plan; its [Progress](#progress) section is ticked as the work lands.

## Decisions

| # | Decision | Why | The alternative |
|---|---|---|---|
| 1 | Ideas, not code or prompts | The review found nothing malicious, but its code is built for a server that trusts itself with everything | Adapt its prompts under MIT |
| 2 | No LOOP graph engine | A lead that plans handles work a fixed graph cannot; ours already has stages, a gate and a finish | Fixed pipelines per template: a rewrite |
| 3 | Refactor first, as moves only | Every step adds to `board.rs`; reviews of real changes are readable only once it is split | Split as we go |
| 4 | A role that stops is asked once, then its task goes to the lead as blocked | The lead can answer most of them; you hear only when the lead is idle too | Straight to you |
| 5 | Files outside a task's `files` are a fact for the reviewer, never a refusal | Lock files and tests are honest extras | Send the task back automatically |
| 6 | Acceptance results are required for `done` only once a role's conversation has been told | A running team is never refused for a rule it has not heard | Required at once |
| 7 | The lead's questions are states on the goal, not Claude Code's own question cards | They survive a restart, are answered on any device, and stay with the goal | `AskUserQuestion` as today |
| 8 | Deliverables are read from the commit Mother Claude recorded; previews are text and images, never HTML | What you approve cannot change under you; no page written by a role runs in our origin | Read the working file; render HTML |
| 9 | The whole-change check runs in a work folder of Mother Claude's own, and is off until you turn it on | The lead's checkout is in use; a fresh folder needs its dependencies installed once | Run it in the lead's folder |
| 10 | Suggestions change a team only when you apply them | They are a model's words going into a charter | An automatic mode |
| 11 | Four releases; cut any after M1 | M1 fixes real gaps; the rest are additions | One large release |

---

## M0 — Refactor: split the large files (moves only)

`board.rs` is 6,112 lines of code and 4,940 of tests in one file; `delegation.rs` 3,885,
`launcher.rs` 3,730, `templates.rs` 2,867, `mcp.rs` 2,282. Each step below adds to them.

- `orchestration/board.rs` keeps the limits, `Board`, `Actor`, `BoardError` and re-exports
  everything (`pub use`), so **no caller changes a path**. Beside it, as `templates/builtins.rs`
  sits beside `templates.rs`: `board/task.rs` (the task, its drafts, create, claim, assign,
  update, finish, release), `wait.rs` (`Wait`, `settle`), `review.rs` (stages, verdicts,
  `open_review`, `review`, `may_take`), `gate.rs` (`GateRun`, the `gate_*` calls), `goal.rs`
  (goals, the final review, `review_goal`), `decision.rs`, `change.rs`, `store.rs`, `text.rs`,
  and `tests/` by the same areas.
- `launcher/packet.rs` (the packets), `launcher/tick.rs` (`tick`, `tick_team`);
  `delegation/notices.rs`, `goals.rs`, `messages.rs`; `templates/validate.rs`, `store.rs`;
  `mcp/schema.rs` (the tools' definitions apart from their handlers).

| # | Commit | Proof (each: fmt, clippy, tests, `check-windows.sh`) |
|---|---|---|
| 1 | `refactor(teams): move the board's store, text and changes into board/` | Moves only: `git diff --color-moved` shows no changed line but `use` and visibility; the charter golden files and the "written as before" tests of the board and of `teams.json` pass untouched |
| 2 | `refactor(teams): move the task and its waits into board/` | As 1 |
| 3 | `refactor(teams): move reviews and the gate into board/` | As 1 |
| 4 | `refactor(teams): move goals and rulings into board/` | As 1 |
| 5 | `refactor(teams): move the board's tests beside what they test` | `cargo test -- --list` names the same tests, by module |
| 6 | `refactor(teams): split the launcher` | As 1 |
| 7 | `refactor(teams): split delegation` | As 1 |
| 8 | `refactor(teams): split the templates` | As 1 |
| 9 | `refactor(mcp): move the team tools' definitions out of their handlers` | As 1 |

---

## M1 — Nothing stalls, nothing is approved blind (v0.21.0)

### What you can do after it

1. A role that ends its turn holding a task **without a result** is asked for it once. If it
   stops again, the task goes to the lead as blocked. Today it waits forever, unseen.
2. *Needs you* shows a **stalled** team: the next step is a role's or the lead's, and that
   session has sat idle, or silent in a turn, for too long.
3. A worker answers **each acceptance item** (passed, failed, blocked, not run). You and the
   reviewer see the list, not a paragraph.
4. Mother Claude says **what a task really changed** (files, lines), and which files its
   packet did not name.
5. **A verdict names the commit it read** and an approval the plan it saw. If the work moved
   on while you were looking, the answer is "look again", not a verdict on something unseen.
6. **One reminder** for what still waits for you after an hour (your choice, or never).

### Data (additive, `#[serde(default)]`, skipped when empty)

```rust
// orchestration/board/task.rs
Task.result_asked_at: Option<i64>          // asked for its result this round; cleared at each assignment
pub struct AcceptanceResult { item: u8, status /* passed | failed | blocked | notRun */, note }
pub struct Changed { files, added, removed, names /* ≤ 50 */, outside /* ≤ 20 */, outside_total }
TaskReport.acceptance: Vec<AcceptanceResult>   // the role's answers, one per Task.acceptance item
TaskReport.changed: Option<Changed>            // Mother Claude's own read of base..head
// orchestration/board/review.rs
VerdictDraft.head: Option<String>          // the commit the reviewer read (task_diff gives it)
// orchestration/board/goal.rs
GoalRow.plan_rev: String                   // a hash of the brief, the plan's path and its tasks' packets
// orchestration/moves.rs (new): computed, never stored
pub struct Move { who /* lead | a role | user | Mother Claude */, what, goal, task, since }
// orchestration/needs.rs
NeedKind::Stalled
```

### Behaviour

**Whose move it is.** `moves::of(team, board)` is one pure function over the board: for every
open goal and task, who acts next and since when. The lead's moves: a goal still planning and
not asked, a final review that asked for changes, an approved goal not yet finished, a ruling
due, a question or a proposal that waits for it. A role's: a task or a review it holds without
a result. `team_status` answers the caller's own (`yourMove`), so a lead back from a restart
or a compaction reads one line instead of the whole board.

**A role that stops without a result** (`launcher::tick_team`, the branch that today only
clears `idle_since`). The session is between turns as the session list means it
(`activity::between_turns` says idle: no background agents, shells or wakeups), is not paused,
has no approval or question open, and its task does not wait. After two minutes:

1. First time in this round: Mother Claude writes to it (`delegation::deliver`): finish the
   task with `task_done`, or say what you need with `task_update`; do not start the work again.
   The board keeps `result_asked_at`.
2. Idle again, still no result: the task is blocked as Mother Claude ("its role stopped twice
   without a result", `need: decision`) and takes the path every blocked task takes to the lead
   (`delegation::notices`), who answers, hands it on, or passes it to you.

A role on another computer is asked only when that computer reports nothing running for it
(`RemoteStatus` gains `background`; an older computer does not say, and its roles are left
alone). The lead is reminded once of a move of its own after five idle minutes.

**Stalled.** A move whose owner has been idle for 20 minutes after its reminder, or an owned
role session in a turn with no sign of life for 30 (the session's `last_activity_at`), is a
`Stalled` need with its push. It is computed from the same states as every other need.

**Acceptance results.** `task_done { acceptance: [{item, status, note?}] }`. With `outcome:
done` on a task that has acceptance items, every item is answered and passed; otherwise the
tool says which are not and that `doneWithConcerns` or `failed` is the honest outcome
(`Board::finish_with`). Required once the role's conversation was told (`RoleSlot.charter_rev`
at the new `CHARTER_REV`). The review packet and the task sheet list them as the role's claim;
only Mother Claude's own gate run stays "verified".

**What a task changed.** At `task_done`, after `work::end_of` recorded the head, Mother Claude
reads `base..head` (`machines::code::review::range_diff`, as `task_diff` does; a role in place
elsewhere through `host::diff`) and keeps the totals and names in `TaskReport.changed`.
`outside` is what matches none of the task's `files` (paths, folders or globs, the guard's
matcher). The reviewer's packet says so in a line; nothing is refused. An empty change on a
finished task is said too.

**Named commits and plans.** `task_review` and the two review routes take `head`; the board
compares it with the work's head (a goal: the team branch's tip, read at that moment) and
answers `409 work_moved` with what changed since. `PATCH …/goals/{goal}` to approve a plan
takes `planRev`; a plan whose tasks changed since answers `409 plan_changed`. Our screens
always send both; a caller that sends neither behaves as today. The review playbook tells
reviewers to pass the head `task_diff` gave them.

**The reminder.** The launcher's loop looks at each running team's needs once a minute; one
older than the time you set (`scheduler.json` `needsReminderMinutes`, 60 by default, 0 for
never; `ManageData`) gets one more push, once per need.

### Screens

`task-sheet` (the acceptance list, the real change, "outside its packet"), `verdict-form` and
`goal-sheet` (send `head` and `planRev`; "this changed while you were looking" with the sheet
reloaded), `team-needs` and `core/team-needs.service.ts` (Stalled), `team-roster` (asked for
its result), the reminder under Teams › Capacity.

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): whose move it is` | Units over board states; `team_status` answers `yourMove` |
| 2 | `feat(teams): ask a role that stopped without a result, once` | `tests/teams.rs`, fake CLI: asked once; blocked for the lead the second time; not asked while paused, with background work, or with a card open |
| 3 | `feat(teams): a stalled team needs you` | Needs units for each kind of move; the push |
| 4 | `feat(teams): acceptance results in task_done` | Board units for every refusal; golden charters; `CHARTER_REV` |
| 5 | `feat(teams): what a task changed, read by Mother Claude` | Real-git units; `teams_remote`: a role in place |
| 6 | `feat(teams): a verdict names the commit it read, an approval the plan it saw` | Units and route tests for both `409`s; a caller without them is unchanged |
| 7 | `feat(teams): remind once about what still needs you` | A fake clock: once, never when 0 |
| 8 | `feat(ui): acceptance, real changes, stalled, "this changed while you were looking"` | Component specs against the mock |
| 9 | `docs(teams): results, stalls and named verdicts` | TEAMS.md, MCP.md, help (en + vi) |

---

## M2 — Questions, goals in order, deliverables (v0.22.0)

### What you can do after it

1. While it plans, the lead **asks you questions on the goal**: a few options, its
   recommendation, what the answer changes. You answer on the goal's sheet, on the phone too;
   the answers stay with the goal as "what was agreed".
2. **Goals in order**: a goal can come after others. Its plan can be written and approved at
   once; its work starts when the goals before it are done. File tonight's three goals, approve
   their plans, and they run one after the other.
3. A task names the **files it must deliver**. Mother Claude checks them when the task is
   finished, and you read them from the task's sheet. This is for the content, research and
   business templates, whose work is a document, not a diff.

### Data

```rust
// orchestration/board/goal.rs
pub struct Question { id, text, options /* ≤ 6 */, multi, free_text, why, recommended, asked_at, answer }
pub struct Answer { at, by, picked: Vec<u8>, text }
Goal.questions: Vec<Question>        // 12 open at most
Goal.after: Vec<u64>                 // the goals it comes after (≤ 8, no cycle)
// orchestration/board/task.rs
Task.deliverables: Vec<String>       // ≤ 10 paths in its role's folder; on TaskDraft and TaskPatch too
pub struct Delivered { path, state /* ok | missing | empty | unchanged | notChecked */, bytes }
TaskReport.delivered: Vec<Delivered> // Mother Claude's check
```

### Behaviour

**Questions.** `team_goal { id, ask: [{text, options?, multi?, freeText?, why, recommended?}] }`
(the lead, three at a time). Each is a `Question` need (the kind exists for tasks) that opens
the goal's sheet; `POST /api/teams/{id}/goals/{goal}/questions/{q}` answers one (`Authed`, as
approving a plan is). The lead hears each answer as a board notice, and a plan cannot be asked
for approval while one of its questions is open. The planning playbook changes with it: read
first; never ask what the folders answer; for each thing only your user can decide, say the
choice, what you found, what is missing and what you recommend; before you ask for approval,
write *in scope*, *out of scope*, *done means* and *assumptions* into the goal's brief.

**Goals in order.** A goal whose `after` goals are open keeps its tasks waiting through the
board's one gate (`Board::settle`: a `goal` wait, written as `blocked` text too, as every
wait is, so an older build honours it). `Goal.base`, where its final review's diff starts, is
read when its work may start, not when its plan was approved, or the change of the goals
before it would count as its own. An earlier goal that is cancelled is told to the lead once.

**Deliverables.** At `task_done` each path passes `machines::code::safe_rel_path` and is
looked up **in the commit the board recorded** (`Work.head`): a regular file (never a link),
not empty, and among the files the task changed. A folder that is no repository: the file
itself, inside the role's folder after links are resolved. `outcome: done` with one missing,
empty or unchanged is refused with which and why. A role in place on another computer is
checked there (capability `teamDeliverables`; without it: `notChecked`, shown as such).

**Reading one.** `GET /api/teams/{id}/tasks/{task}/deliverables/{n}` (`Authed`; a peer with
`view`): the file as that commit holds it, by the path the board kept, never one a request
names. Text up to 256 KiB (the screen renders Markdown with `shared/markdown.ts`, as session
pages do) or an image up to 5 MiB told by its first bytes. Never HTML or anything run; never
a file whose name usually holds secrets (the list in `extension/upload.rs`) or one inside a
config directory or our data folder.

### Screens

`goal-sheet` (questions with option chips; "comes after"), `new-goal-sheet` (after),
`new-task-sheet` and `task-sheet` (deliverables, a new `deliverable-view`), `team-board` (a
goal that waits for another), `team-needs` (a question opens its goal).

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): the lead asks questions on a goal` | Board units; the route; the need and its push; no approval while one is open |
| 2 | `feat(teams): the planning playbook asks before it plans` | Golden charters and playbooks; `PLUGIN_VERSION`, `CHARTER_REV` |
| 3 | `feat(teams): goals in order` | Settle and cycle units; the base is read at the start; an older build's view (`blocked` text) |
| 4 | `feat(teams): a task's deliverables, checked at task_done` | Real-git units: a link, an empty file, an unchanged one; a folder that is no repository |
| 5 | `feat(teams): read a deliverable from its task` | Route tests: only the recorded path; a secret-looking name, HTML and an oversized file refused |
| 6 | `feat(teams): the content, research and business templates name deliverables` | `UPDATE_CHARTERS=1`, `UPDATE_BUILTINS=1`; journeys unchanged |
| 7 | `feat(ui): questions, goals in order, deliverables` | Specs against the mock, phone-sized too |
| 8 | `docs(teams): questions, goals in order, deliverables` | TEAMS.md, MCP.md, help (en + vi) |

---

## M3 — Checks that fit the change (v0.23.0)

### What you can do after it

1. **Several checks** instead of one gate: lint, tests, build, each with its own result. A
   check can be for one folder of the team (today one command runs in every worker's worktree,
   whatever repository that is), for some task classes, or only **when certain files changed**
   (`cargo test` when `src-tauri/**` changed, `npm test` when `src/**` did).
2. **A review stage only when certain files change**: a security reviewer for `server/auth/**`,
   nobody extra for a typo.
3. **The checks on the whole change**: before a goal's final review opens, Mother Claude runs
   them on the team's branch. Each task passed alone; this proves they pass together.
4. With a pull request as the finish step, the goal's sheet says whether the branch was
   **pushed at the commit the review approved**.

### Data

```rust
// orchestration/templates.rs
pub struct Check { id, title, cmd, folder: Option<String> /* a slot; none: every folder, as the gate today */,
                   classes, paths /* globs on the changed files */, minutes, whole: bool }
Integration.checks: Vec<Check>       // ≤ 6, beside `gate`, which reads as the first of them
Stage.paths: Vec<String>             // the stage takes a task only when one of these changed
// orchestration/board/gate.rs
pub struct GateStep { check, cmd, state, exit, tail }
GateRun.steps: Vec<GateStep>         // the run's own state stays what an older build reads
GoalReview.gate: Option<GateRun>     // the run on the whole change
// orchestration/board/goal.rs
Finished.pushed: Option<bool>
```

### Behaviour

**Checks.** `Template::checks()` is `integration.gate` (as it is written today) followed by
`integration.checks`. A task's run (`gate::job`) takes the checks for its role's folder and
its class whose `paths` match the names M1 reads, in order, in the same worktree, into one log
with a part per check, and stops at the first failure, which goes back to the role with that
check's output (`Board::gate_ended`, unchanged). No check applies: no run, as for a role the
gate skips today.

**One confirmation.** `Team::gate_sha256` covers every command (the hash of the list; with
only the old `gate` it is the value it has now, so no running team is asked again). Starting,
resuming or editing such a team answers `409 confirm_command` with all of them; each passes
`pending::sensitive_command`.

**Stages by files.** `ReviewRule::stages_for` also asks `Stage.paths` against the task's
changed names. Where Mother Claude could not read them (no repository), the stage takes the
task: the safe side.

**The whole change.** With a check marked `whole`, a goal whose work has ended gets a run
before `Board::open_final_review`: in `<app data>/gates/<team>/whole`, a detached worktree of
the home repository set to the team branch's tip by `machines::code::work::reset_work_tree`
(what a run on another computer uses: the files git ignores stay between runs, so
dependencies install once). A pass is verified evidence on the goal and opens the review. A
failure is told to the lead with the output and counts as the review asking for changes: the
lead writes fix tasks. Home folder and this computer only; elsewhere the lead checks, as
today. It shares the one lane task gates run in.

**Pushed.** When a goal closes with a pull request, Mother Claude compares the team branch's
remote-tracking ref (local, no network) with the commit the review approved
(`machines::code::tip_of`, as `merge_check` does) and keeps `pushed`.

### Screens

`template-panel` (checks), `template-review-panel` (a stage's files), `gate-confirm` (every
command), `task-gate` (a part per check), `goal-sheet` (the whole-change run, "pushed at the
approved commit"), the team's settings sheet.

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `refactor(teams): a gate run is a list of steps` | One step behaves and serialises as today |
| 2 | `feat(teams): several checks, per folder and class` | Validation; two repositories, two commands, each in its own; one hash for all; a running team is not asked again |
| 3 | `feat(teams): checks only when certain files changed` | Real-git units with M1's names |
| 4 | `feat(teams): a review stage only when certain files changed` | Board units; no repository takes the stage |
| 5 | `feat(teams): run the checks on a goal's whole change` | Pass, fail, timeout, cancel, restart; the user's checkout untouched; ignored files kept between runs |
| 6 | `feat(teams): say whether a goal's branch was pushed at the approved commit` | Real-git unit with a local remote |
| 7 | `feat(ui): checks, stages by files, the whole-change run` | Specs against the mock |
| 8 | `docs(teams): checks` | TEAMS.md, PERMISSIONS.md, help (en + vi) |

---

## M4 — A team that learns (v0.24.0)

### What you can do after it

1. **Earlier versions**: a template keeps its last 20 saves, a running team its last 10
   settings; each can be brought back.
2. **How a goal went**: tasks accepted at the first review, send-backs by stage, failed
   checks, new sessions, rulings, how often it needed you, its time and cost; and a role that
   is sent back more than the team's others.
3. **Suggestions**: closing a goal, the lead may say what it would change in the team (a line
   for a role's charter, the review rounds, a stage, a check). You read each beside the
   numbers and apply it with one tap, or dismiss it.
4. **Routines** keep their last 20 runs with each task's cost, and a template can come with
   routines the start sheet offers.
5. **A session proposes a template**: describe the team you need to any session; what it
   drafts appears under Templates, shown whole before you save it.

### Data

```rust
// <app data>/workflows/.history/<id>/<n>.json, team-revisions/<team>/<n>.json (0600, atomic)
// orchestration/board/goal.rs
pub struct Suggestion { id, kind /* charterAppend | reviewRounds | stage | check */, role, text, value, why,
                        state /* open | applied | dismissed */, decided }
Goal.suggestions: Vec<Suggestion>          // ≤ 5
// orchestration/reports.rs
Row.first_pass, Row.sent_back; GoalCost.interventions
// orchestration/routines.rs, templates.rs
Routine.history: Vec<RoutineRun>           // 20 kept; `last` stays
Template.routines: Vec<RoutineDef>         // ≤ 5, offered at the start, never started by themselves
// <app data>/workflows/.proposed/<id>.json: 10 kept, 7 days
```

### Behaviour

**Versions.** `TemplateStore::save` writes the version it replaces into the history;
`GET /api/team-templates/{id}/revisions` and `POST …/{n}/restore` (`ManageData`, as saving a
template is; a restore saves that version as the newest: history is only added to). A running
team's edits (`roster::apply`) keep the template they replace; bringing one back **is** a
roster edit, with its checks (`409 role_busy`, the dangerous right where an edit needs it,
`409 confirm_command`).

**How a goal went.** `GET /api/teams/{id}/goals/{goal}/retrospective`, computed at each read
from the board's histories and the outcomes (`reports::goals`), never stored. A role is
flagged only with five tasks or more and a send-back rate clearly above the rest of the team
(a confidence bound, not two raw percentages). The reports gain the first-pass rate and
send-backs per class and model.

**Suggestions.** `team_goal { id, status: "done", report, suggestions: [...] }`: at most five,
each typed and with its reason. Never a permission mode, a computer, an account, a budget,
paths or tools, as a role request never asks those. On the goal's sheet each shows its whole
text; *Apply* is a roster edit by you (`ManageData`, and what that edit needs); a check's
command is confirmed as any is; "also in the template" saves a new version of your template.
A `[Mother Claude` inside a suggestion is opened up, as in a thread message; the audit keeps
the text's SHA-256.

**A proposed template.** New tool `team_template_propose { template, why }`, for any session.
`templates::validate` answers every problem so the session can fix them; a valid one is kept
as proposed and shown on the desktop. Opening it is the import sheet that exists
(`template-import-sheet`): every charter and command shown, computers and accounts left out,
nothing started. Three an hour per session. No approval card: until you save it, it is a file
of ours that nothing reads.

### Screens

`templates-page` and `template-sheet` (history; proposed), `goal-sheet` (how it went;
suggestions), `team-routines` (history), `start-team-sheet` (a template's routines), the
team's settings sheet (earlier settings).

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): keep a template's earlier versions` | Store units; restore adds a version |
| 2 | `feat(teams): keep a running team's earlier settings, and go back` | `tests/teams.rs`: back through the roster, with its refusals |
| 3 | `feat(teams): how a goal went` | Units over a recorded board; the flag's bound; report fields |
| 4 | `feat(teams): the lead's suggestions at a goal's close` | Board and tool units; what is never suggested is refused |
| 5 | `feat(teams): apply a suggestion as a roster edit` | Route tests: rights, `confirm_command`, the audit holds a hash |
| 6 | `feat(teams): a routine's history; routines in a template` | A fake clock; validation; the file round-trips |
| 7 | `feat(mcp): team_template_propose` | Tool tests: problems answered; nothing starts; the limit |
| 8 | `feat(ui): versions, how a goal went, suggestions, proposed templates` | Specs against the mock |
| 9 | `docs(teams): a team that learns` | TEAMS.md, MCP.md, ROUTING.md, help (en + vi) |

---

## Rules that stay, and the lines of CLAUDE.md that change

**Stay**: only owned sessions are scheduled; the scheduler contract (`router::choose`,
`capacity::admit`, `metrics::record_outcome`: serde-default fields only); role sessions get
no `--agent`, no settings but `crossSessionInbound`, and exactly the team tools; nothing of
ours under a config directory; approvals inside a team are board states, never cards; needs
are computed, never stored; the lead merges and pushes, never Mother Claude; no new task
status (every wait is also `blocked` text).

**Change, each in the commit that changes the behaviour:**

| Today | Becomes |
|---|---|
| (new) | A role that ends its turn holding a task without a result is asked once, then its task is blocked for the lead; whose move it is (`orchestration::moves`) is computed, and a move whose owner sits idle is a need (`Stalled`) |
| (new) | A verdict names the commit it read and an approval the plan it saw (`409 work_moved`, `409 plan_changed`) |
| "A gate Mother Claude runs…" (one command) | Checks: several commands, one confirmation over all of them; on a goal's whole change in a work folder of ours (`<app data>/gates/<team>/whole`), a detached worktree as a run's is |
| (new) | A deliverable is read from the commit the board recorded, by the path the board kept; text and images only, never HTML |
| (new) | A goal's suggestions change a team only as a person's roster edit; never a mode, a computer, an account, a budget, paths or tools |
| The team tools | One more, `team_template_propose` (it starts nothing); new arguments on `task_done`, `task_review`, `task_create`, `team_goal`, `team_status` |

**Older computers and downgrades.** New capabilities `teamBoard3` (M1) and `teamDeliverables`
(M2): a role on a computer without them keeps its charter and is held to today's rules.
Every field is additive and kept by an older build (`extra`); a wait is `blocked` text there;
an older build runs only the first check, and asks for its confirmation again.

## Critical files

| Area | Files |
|---|---|
| Teams core | `src-tauri/src/orchestration/`: `board.rs` → `board/*`, `launcher.rs` → `launcher/*`, `delegation.rs`, `templates.rs`, `charter.rs`, `playbook.rs`, `gate.rs`, `needs.rs`, `work.rs`, `roster.rs`, `routines.rs`, `reports.rs`, `mcp.rs`, `routes.rs`, `teams.rs`; new `moves.rs` |
| Other computers | `machines/work/roles/` (`host.rs`, `lead.rs`), `machines/versions.rs`, `machines/code/` (`review.rs`, `work.rs`) |
| Sessions and pushes | `claude/activity.rs`, `claude/control.rs` (read only), `server/push.rs`, `mcp/plugin.rs` |
| Screens | `src/app/pages/teams/` (sheets named per step), `src/app/core/teams.ts`, `core/team-needs.service.ts`, `core/template-file.ts`, `core/mock/mock-teams.ts`, `i18n/vi/`, `pages/help/` |
| Tests | `src-tauri/tests/teams.rs`, `teams_remote.rs`, `mcp.rs`, `push.rs`; `tests/fixtures/` (fake CLI, charters) |
| Docs | `CLAUDE.md`, `docs/TEAMS.md`, `MCP.md`, `ROUTING.md`, `PERMISSIONS.md`; new `docs/PLAN-TEAMS-3.md` |

## Existing code this reuses

| Need | Already there |
|---|---|
| Text to a role wherever it runs | `delegation::deliver`, `tell_live`, `keep_notice` |
| Is a session really idle | `claude::activity::between_turns`, `ActivityTracker::between`, `teams::liveness`, `ControlRegistry::is_idle` |
| A blocked task reaches the lead, then you | `Board::update_with`, `delegation::notices`, `needs::of` |
| What a task changed | `work::end_of`, `work::task_diff`, `machines::code::review::range_diff`, `roles::host::diff` |
| Path rules | `guard::glob_matches`, `machines::code::safe_rel_path`, `is_oid` |
| Telling a running role what changed | `charter::CHARTER_REV`, `RoleSlot.charter_rev`; `mcp::plugin::write_skills` and `mcp::api::PLUGIN_VERSION` for playbooks |
| Running a command safely | `gate::pump` and `gate::job` on `machines::work::shell::execute`; `routes::confirm_gate`; `pending::sensitive_command` |
| A work folder at a commit | `machines::code::work::reset_work_tree` |
| The approved commit | `delegation::branch_tip`, `delegation::merge_check`, `machines::code::contains` |
| Changing a running team | `roster::apply`, `roster::team_changed`, `templates::validate` |
| Reviewing a template whole | `core/template-file.ts`, `template-import-sheet` |
| Numbers | `reports::build`, `reports::goals`, `outcomes::OutcomeRecord` |
| Files that hold secrets | the names in `extension/upload.rs`, `pending::danger::sensitive_path` |

## Risks

1. **Asking a role that is still working.** Claude Code writes "idle" while background work
   runs. The check uses what the session list uses, waits two minutes, and never asks twice in
   a round.
2. **Strict acceptance with a weak model.** Each refusal says exactly what to send, and
   `doneWithConcerns` is always accepted.
3. **The whole-change check in a new folder.** Its first run installs dependencies, and a
   command that assumes a prepared checkout fails. It is off by default, and its failure says
   where it ran.
4. **Suggestions are a model's words in a charter.** A hostile file a worker read could
   travel that far. You read every word before it applies; it can never grant a right.
5. **Reading deliverables over the network.** Only recorded paths, from a recorded commit,
   as text or an image: a narrower door than `task_diff`, which already shows file contents.
6. **Cost.** A reminder is one short message; suggestions ride on the turn that closes the
   goal; the whole-change check is one more run per goal.

## Verification

Every commit:

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test  --manifest-path src-tauri/Cargo.toml          # teams, teams_remote, mcp, push among them
bash scripts/release/check-windows.sh
npm run lint && npm test && npm run i18n:check && npm run build   # UI commits
```

- **M0**: the list of tests before and after (`cargo test -- --list`), and moves shown as
  moves (`git diff --color-moved`).
- **Fake CLI, on the Mac**: `tests/teams.rs` and `tests/teams_remote.rs` carry the behaviour;
  `claude` is never started. Charters are pinned again with `UPDATE_CHARTERS=1`, the mock with
  `UPDATE_BUILTINS=1`.
- **Windows**: path rules get unit tests with Windows paths; the suite runs on the Windows
  desktop before each release.
- **Screens**: each in the dev mock (`npm start`, `?mock=1`), phone-sized too.
- **End to end**, in a test build with the installed app quit, or in the installed release, on a
  throwaway repository:
  1. M1: a worker told to stop without `task_done` is asked once, then its task reaches the
     lead; a verdict on a goal whose branch moved answers "look again".
  2. M2: three questions answered from the phone; two goals in order; a document delivered,
     read from the phone, a missing one refused.
  3. M3: two checks by changed files; a goal whose tasks pass alone and fail together goes
     back to the lead.
  4. M4: a suggestion applied and then undone from the earlier settings; a proposed template
     saved.

Every commit is green on its own (Conventional Commits). Each release ends ready for the
runbook on both computers ([RELEASING.md](RELEASING.md)).

## Not in this plan

- A LOOP graph engine, route labels, sub-LOOPs, script steps beyond checks.
- LoopForge's Runner, sandboxes, other coding CLIs, managed sign-in refresh.
- Chat-app bots, e-mail or webhook notices; knowledge connectors; skill and MCP markets.
- An AI that answers permission prompts; suggestions applied by themselves; replaying or
  canary-testing a charter.
- A session proposing to **start** a team (it would need a standing permission of its own).
- HTML or interactive previews of deliverables; importing issues from a tracker as goals.
- The whole-change check for a team's other folders or on another computer; saved roles
  shared between templates; hard budget stops per goal.

## Progress

One line per commit of the tables above, ticked in the commit that finishes it. A line
that turned into several commits, or was done differently, says so here and under
*Changes to this plan*.

### M0 — Refactor: split the large files

- [x] 1. `refactor(teams): move the board's store, text and changes into board/`
- [x] 2. `refactor(teams): move the task and its waits into board/`
- [x] 3. `refactor(teams): move reviews and the gate into board/`
- [x] 4. `refactor(teams): move goals and rulings into board/`
- [x] 5. `refactor(teams): move the board's tests beside what they test`
- [x] 6. `refactor(teams): split the launcher`
- [x] 7. `refactor(teams): split delegation`
- [x] 8. `refactor(teams): split the templates`
- [x] 9. `refactor(mcp): move the team tools' definitions out of their handlers`

### M1 — Nothing stalls, nothing is approved blind (v0.21.0)

- [x] 1. `feat(teams): whose move it is`
- [x] 2. `feat(teams): ask a role that stopped without a result, once`
- [x] 3. `feat(teams): a stalled team needs you`
- [x] 4. `feat(teams): acceptance results in task_done`
- [x] 5. `feat(teams): what a task changed, read by Mother Claude`
- [x] 6. `feat(teams): a verdict names the commit it read, an approval the plan it saw`
- [x] 7. `feat(teams): remind once about what still needs you`
- [x] 8. `feat(ui): acceptance, real changes, stalled, "this changed while you were looking"`, as three:
  - [x] 8a. `feat(ui): acceptance answers and what a task changed`
  - [x] 8b. `feat(ui): a stalled team, a role asked for its result, and the reminder's setting`
  - [x] 8c. `feat(ui): this changed while you were looking`
- [x] 9. `docs(teams): results, stalls and named verdicts`, after `fix(teams): reminders count from the start, on or off`

### M2 — Questions, goals in order, deliverables (v0.22.0)

- [x] 1. `feat(teams): the lead asks questions on a goal`
- [x] 2. `feat(teams): the planning playbook asks before it plans`
- [x] 3. `feat(teams): goals in order`
- [x] 4. `feat(teams): a task's deliverables, checked at task_done`
- [x] 5. `feat(teams): read a deliverable from its task`
- [x] 6. `feat(teams): the content, research and business templates name deliverables`
- [x] 7. `feat(ui): questions, goals in order, deliverables`
- [x] 8. `docs(teams): questions, goals in order, deliverables`

### M3 — Checks that fit the change (v0.23.0)

- [x] 1. `refactor(teams): a gate run is a list of steps`
- [x] 2. `feat(teams): several checks, per folder and class`
- [x] 3. `feat(teams): checks only when certain files changed`
- [x] 4. `feat(teams): a review stage only when certain files changed`
- [x] 5. `feat(teams): run the checks on a goal's whole change`
- [x] 6. `feat(teams): say whether a goal's branch was pushed at the approved commit`
- [x] 7. `feat(ui): checks, stages by files, the whole-change run`
- [x] 8. `docs(teams): checks`

### M4 — A team that learns (v0.24.0)

- [x] 1. `feat(teams): keep a template's earlier versions`
- [x] 2. `feat(teams): keep a running team's earlier settings, and go back`
- [x] 3. `feat(teams): how a goal went`
- [x] 4. `feat(teams): the lead's suggestions at a goal's close`
- [x] 5. `feat(teams): apply a suggestion as a roster edit`
- [x] 6. `feat(teams): a routine's history; routines in a template`
- [x] 7. `feat(mcp): team_template_propose`
- [x] 8. `feat(ui): versions, how a goal went, suggestions, proposed templates`, as four and a fix:
  - [x] 8a. `feat(ui): earlier versions of a template and of a running team`
  - [x] 8b. `feat(ui): how a goal went, and the lead's suggestions`
  - [x] `fix(teams): never save the template list's own fields with a template`
  - [x] 8c. `feat(ui): a routine's history; the routines a template offers`
  - [x] 8d. `feat(ui): templates sessions propose`
- [x] 9. `docs(teams): a team that learns`

### The release (M1–M4 together)

- [x] The Windows suite on the Windows desktop (all but the five suites that start the Unix fake CLI, which fail there by design)
- [ ] End to end, M1 to M4
- [x] Released on both computers: v0.21.0, 2026-12-22

## Changes to this plan

| Date | What changed | Why |
|---|---|---|
| 2026-12-21 | Approved as written. | |
| 2026-12-21 | M0's first four commits are grouped as store, text and changes / the task and its waits / reviews and the gate / goals and rulings, and commits 6–9 are one file each. | Each commit moves one area whole, so its moves read as moves. |
| 2026-12-21 | `team_status` answers `yourMoves`, a list, where M1 says `yourMove`. | A lead often has more than one move; the list is oldest first, and empty when nothing is its. |
| 2026-12-21 | `RemoteStatus` gains `quiet`, where M1 says `background`: the role's computer says whether its session sits quiet (no turn, nothing in the background, no pause, no card open). | Only that computer knows the cards open in its session; one bit says all the lead needs. |
| 2026-12-21 | A foreign session that took a role is never asked for its result, nor its lead reminded. | It is a person's own session: Mother Claude never starts or stops it either. |
| 2026-12-21 | Which of its moves the lead was reminded of is kept while Mother Claude runs, not on the board. | A reminder is a nudge, not a state of the work: after a restart a move may be reminded of once more. |
| 2026-12-21 | A session's sign of life in its turn is its own stream's last work (a message, an event, a request from the CLI), where M1 says `last_activity_at`. | The stream carries everything the transcript would, a subagent's work too, and nothing that is no work; the session list's time also moves with files that are not the turn's. |
| 2026-12-21 | A role on another computer stalls its team too: that computer says how long its session has been silent in its turn (`silentMs`, a span, not a time), and the lead's computer keeps when that began on its own clock (`RemoteStatus::silent_since`). | It is an owned session there; a span reads the same on two clocks. |
| 2026-12-21 | The lead's stall is 20 minutes of quiet with a move of its own still waiting, the quiet counted afresh after each reminder; Mother Claude keeps watching a lead whose moves were all reminded. | A reminder goes once a move after five quiet minutes and starts the quiet again, so 20 quiet minutes with a move waiting is 20 minutes after its reminder. |
| 2026-12-21 | Acceptance answers bind whoever finishes a task once told (`charter::ACCEPTANCE_REV`, revision 7), the lead too; the strict check is `Board::finish_as`, which `finish_with` calls without it. An answer's number must be one the task has, each once; a request's unknown status is refused, a stored one reads as `notRun`. A task's packet numbers its criteria. | The lead may finish a task itself and then vouches for it; a check on the request keeps a typo from reading as "not run". |
| 2026-12-21 | The lead's whole charter says only that criteria are checked one by one; the rule reaches a new lead through `task_done`'s own description, and a resumed one through revision 7's note. | The largest team's lead was 27 characters under the 6,000 Mother Claude may write in a charter. |
| 2026-12-21 | What a task changed is read before the board takes its `task_done`, between the commits the board will keep: the same calls on a copy of the task (`Task::end_work_here`, `end_work_from`, which `Board::end_work` and `set_remote` now use). A role in place on another computer gets 15 seconds for it, inside its own `task_done`. | The launcher hands a review out within its three-second tick: read after the board took the finish, the reviewer's packet could miss it, often so for a read on another computer. |
| 2026-12-21 | A task's files match a changed path from the repository's top or from its role's folder below it; an absolute one counts below its role's checkout or folder, and one elsewhere names nothing. Names compare without case on Windows only, as the guard's do. The lead's notice gives Mother Claude's count in place of the role's list when there is one. | A packet's files are written from where its role works; the lead hears one count, the one Mother Claude read. |
| 2026-12-21 | A goal's plan revision (`planRev`) is a field of the goal the routes and the board's frames give, computed at each read while the goal plans (`Board::shown_goal`), where M1 puts it on `GoalRow`. | `GoalRow` is what the team tools give a session; the screens read goals whole. Nothing keeps it, so nothing can go stale. |
| 2026-12-21 | `head` is named in `task_review`'s description and the review playbook, never in a review packet. A verdict that names no commit, or one whose work has no recorded head, is taken as before; seven characters or more of the head match by their start. The lead's own `team_goal` names no plan revision. | A reviewer on a computer that has not updated reads its own playbook and schema, which know no `head`; a packet from a newer lead would tell it of an argument its tool refuses. The lead writes the plan it approves. |
| 2026-12-21 | A verdict on work that moved on is refused before its findings are checked, in words for the user ("look at it again") or for a session (the `task_diff` call to make). The review playbook also asks the reviewer why files outside a task's packet changed. | Reading again comes first: what else was wrong with the verdict may not matter for the work as it is now. |
| 2026-12-21 | A reminder is the need's own push again, worded "Still waiting · …" (`PushEvent.reminder`), so it follows the setting its first push follows. A spent budget, which has alerts of its own, and a need whose start is not known (a role that could not start, a gate command not confirmed) get none. The time is at most a day (1,440 minutes). | One switch per kind of news, as before; a reminder needs a start to count from. |
| 2026-12-21 | A need is reminded of once by what it is about (its kind, goal, task, role, request), kept while Mother Claude runs, not on the board. One that had waited that long before the loop's first look with reminders on gets none, so a restart (or turning reminders on) sends no burst; one that ends and comes back is news again; a paused team's needs wait until it goes on. | A role on another computer moves its start a little at each look; a reminder is a nudge, not a state of the work. |
| 2026-12-21 | M1's screens are three commits: acceptance answers and what a task changed; a stalled team, a role asked for its result and the reminder's setting; "this changed while you were looking". The task sheet shows Mother Claude's read of what a task changed in place of the list its role gave, and an answer to a criterion no longer in the task's list as just that. | Each screen reviewed on its own; a list the lead changed after the answers must not pin an answer on the wrong criterion. |
| 2026-12-21 | A stalled need opens its role's card on the team page, focused (`?role=` from the Teams page): its session, its state and Stop are there. The roster says when a role was asked for the result of the task it is on, and how long it has sat quiet with work of its own (from two minutes) or silent in its turn (from five). The reminder's time is chosen under Teams › Capacity › Settings and saved at once. | What to do about a stall is the role's: look at its session, write to it, stop it. A role quiet for seconds is no news. |
| 2026-12-21 | A task's verdict names the commit its work was at when its sheet showed it, kept for that task until you say you read it again ("I read it again"), never moved by a diff that reloads by itself; a frame that moves the work, or the board's `409 work_moved` (the sheet then reads the task again), says "this changed while you were looking" and holds the verdict as typed. An approval names the plan's revision the same way. A goal's final verdict names where the change you read ends (its diff once read, else where its round opened); a move of the team's branch is learned from the refusal, which reads the diff's tip. A refusal the page sees no move for is shown in the board's words. | What you approve is what you saw, and a verdict you typed is not lost to a move you could not see. A task's edit does not publish its goal again and nothing publishes the branch's tip, so the refusal is often the first word of either. |
| 2026-12-21 | Reminders count from Mother Claude's first look after a start, whether they are on or not: turning them on, the first time or again, sends what came due since, once each. The row for item 7 said turning them on sends no burst, which held only the first time in a run. | A restart is what could repeat a reminder; turning them on is the user asking for them. One rule, whatever the order. |
| 2026-12-21 | M1's docs also give ROUTING.md the reminder's setting, TEAMS.md a section on whose move it is and one on a role that stops without a result, and the help the stalled team and the reminder. | The setting is the scheduler's file; a stall is what the user sees first. |
| 2026-12-21 | M1 to M4 ship as one release once M4 is done, not four: no release between the milestones. | Your call: building and releasing on both computers takes too long to repeat four times. |
| 2026-12-21 | The lead may ask on any goal that is open, not only one that plans, and may withdraw a question it no longer needs answered (`team_goal` `withdraw`). Asking takes back the approval a plan waited for; the lead's own approval (where the lead approves plans) waits for the answers too, the user's never does. A goal keeps 40 questions at most. A question also keeps who asked it (`askedBy`) and when it was withdrawn (`withdrawnAt`); `freeText` is kept only beside options. | A question can come up mid-work; a question asked by mistake must not hold a plan for ever; the user may approve what they see. |
| 2026-12-21 | A goal's open questions are one need, with how many more wait, and one push of a new kind (*The lead has a question*, under the Questions setting). They are the user's move, and a goal that plans waits for them instead of for the lead. `team_status` counts them on each goal (`questions`). | One line per goal on the screens; the lead is not nudged while it waits for answers. |
| 2026-12-21 | Charter revision 8 is the lead's alone, and its whole charter does not change: a new lead learns of questions from `team_goal`'s description and the planning playbook, a resumed one from the revision's note. `PLUGIN_VERSION` stays: the plugin's version follows the app's, which the release raises. | The largest team's lead charter is within 27 characters of the 6,000 Mother Claude may write. |
| 2026-12-21 | A task of a goal that comes after others waits with a kind of its own, `after`, not `goal`: an older build keeps a kind it does not know as it came, and its `blocked` text holds the task there, where it would clear a `goal` wait it can explain and leave the task blocked by hand. | Nothing an older build does lets such a task start early. |
| 2026-12-21 | A goal never comes after a cancelled one (`409`), and one whose earlier goal is cancelled later waits: its tasks say so, the lead hears it once from the goal's change (never once per task), and it is the lead's move until it opens that goal again or changes the order. Opened again, the goals after it wait for it again. | A task whose dependency fails waits the same way; one notice per goal is enough. |
| 2026-12-21 | A goal's base is read when the goal before it closes as done, or when its order changes so it waits for nothing: `goal_rule` reads the team's branch for those changes too. The goals after it are on the dashboard at once, with a history line (*may start*). | The board stays free of git: the base is read before the change, as an approval's is. |
| 2026-12-21 | A deliverable is read in the commit the board recorded only where its role commits its work: its own worktree here (its `task_done` waits for its commits) and work brought back from another computer. A role in a folder it shares, a folder that is no repository and a role in place are checked as the file is in the folder, inside it once links are resolved, its SHA-256 kept so a later read says whether it changed. Paths are relative to the role's checkout (its worktree, else its folder), as its guard's are. | The workers of the content, research and business templates work in the folder they share and never commit: no commit would ever hold their files. |
| 2026-12-21 | A sixth state, `notAFile` (a link, a folder, a submodule), and *unchanged* in a folder only when the file was last written two minutes or more before the task was first handed out. A role in place is checked by its computer (`teamDeliverables`); without it, or when the check cannot run, each file reads as not checked, which never refuses. | A refusal says why; a clock on another computer may be a little off. |
| 2026-12-21 | No charter revision for deliverables: the packet lists them and says how they are checked, the tools' descriptions and the task and planning playbooks too, and the reviewer's packet and the lead's notice say what was delivered. | The lead's charter is at its limit; a running role reads the packet it is handed. |
| 2026-12-21 | Reading a deliverable is `Authed`, as `task_diff` is, where M2 says "a peer with `view`": no team route reaches a paired computer (`peer_route_grant` names none). A paired phone is `Authed`. | A team's board is read on its lead's computer, by its own devices. |
| 2026-12-21 | Where its role does not commit, a deliverable is read as the file is in its folder now (for a role in place, by its computer: `POST /peer/teams/roles/{binding}/deliverable`, under `teamDeliverables`), and said changed when its SHA-256 differs from the one its check kept. In a commit, it is the object the check recorded. Nothing is shown before the task is finished, of a file its check did not find there, or of one gone since. | The board keeps a hash, not a copy: what a role that does not commit leaves may change, and saying so is honest. |
| 2026-12-21 | Each refusal has its status: a secret's name or a place of Claude Code's or ours `403`; a web page, by its name or its first bytes, and anything that is not UTF-8 text or a PNG, JPEG, GIF or WebP image `415`; text over 256 KB or an image over 5 MB `413`. A computer with a role in place refuses a secret's name and its own config and data folders itself. | The screen says why in words; each computer guards its own files. |
| 2026-12-21 | The lead of every built-in outside the software category (14: content, research and business, documentation and browser operations among them) is told, after its own charter, to name the files each task must leave in its deliverables. No charter revision: a running team keeps the template it started with. | The planning playbook says when to name them; the lead's charter says that this team's work is files. A built-in's text reaches new teams only. |
| 2026-12-21 | M2's screens: a goal's questions are answered on its sheet, with their options (the lead's recommendation marked) or in words, then kept under *What was agreed*, a withdrawn one said as such; a lane says how many wait for you. The order is chosen when a goal is added (open goals only) and changed on its sheet while it is open, saved whole. A task's deliverables are named when it is added and read in its sheet, inline: Markdown as session pages render it, plain text, or an image. The sheet does not change them later, as it changes no task's files or acceptance: the lead's `task_update` does. | What is about a goal is on its sheet, what a task delivers on the task's. |
| 2026-12-21 | M2's docs also give the playbooks' table the planning playbook as it now reads, the role-in-place section where its deliverables are checked and read, and TEAMS.md's opening a pointer to this plan. | The playbook is how the lead learns to ask before it plans; the rest is where a reader looks first. |
| 2026-12-21 | A gate run keeps its steps (`GateStep`: its check, command, state, exit, tail and a note) only when it runs more than the template's gate: a run of that one command is written as before, byte for byte, and its hash is the command's own. A run of several takes the first step's command as its own, and its hash is the list's, so an older build that reads it asks for the commands to be confirmed again. A step the run never came to reads *not run*. Each step that passed is verified evidence: a task keeps the last five, or all of one run's when it had more. | A team that keeps its one gate sees no change, on disk, in an audit or on a screen. |
| 2026-12-21 | A check's `folder` is one of the template's folder slots or `home`, its classes those of a review stage; its minutes default to the gate's. Checks run with `gateRunner: auto`; where Mother Claude does not run them, the lead's charter tells it to, as it tells it of the gate, each command cut at 200 characters, with the folder and classes it is for. The gate alone reads as before in the charter, so no charter revision. A run keeps its steps unless it is the template's gate alone: one check besides the gate keeps its step, so the run knows which check it is. `409 confirm_command` gives every command in `command`, one a line, and with checks besides the gate `commands` (each one's id, title and command); the gate's need names them all. | An older screen shows every command before anyone confirms; a lead that runs the checks itself must know them. |
| 2026-12-21 | A check's `paths` (20 at most) are globs from its role's folder, matched as a packet's files are: from that folder or the repository's top, the guard's matcher, a renamed file by either of its paths. With what a task changed, the board now keeps the renamed files' old paths and where the role's folder is below the repository's top (`Changed.from`, `prefix`). A check runs when Mother Claude has no read of what changed, kept fewer names than the files changed (50) or cut one, as M3 says, and the lead's charter says when it runs. | The safe side is the check that runs; a move out of a folder can break its build. |
| 2026-12-21 | A stage's `paths` take the same globs as a check's and match the same way; a stage that does not take a task is skipped as a class it does not take is, so a send-back resumes at the first stage when the one that sent it no longer applies. Each finish reads its stages afresh from what it changed. A goal's final review is in every stage, whatever files or classes it takes. The lead's charter says when such a stage takes a task. | What a task changed can change between two of its finishes; the whole change of a goal is reviewed whole. |
| 2026-12-21 | A check marked `whole` runs on a goal's whole change *instead of* on each task: a command wanted in both places is two checks. It is for the home folder (or every folder); its classes are ignored there and its `paths` match what the whole goal changed. A round of the final review queues the run and its review task waits for it; no verdict is taken meanwhile. A failure (or a run out of time) asks for changes at the round's stage, and the lead cannot rule them away: only the user accepts a change its checks fail. A cancel, or a run that could not start, lets the round go on without it. The runs share the one lane with the tasks' gates, the one that waited longest first. `GET` and `DELETE /api/teams/{id}/goals/{goal}/gate` read its log and cancel it. | Choosing where each check runs keeps a slow check off every task; a failing check the lead could overrule would not be a check. |
| 2026-12-21 | Where a goal's branch was pushed is read when the lead closes it with a pull request: its upstream's remote-tracking branch, else `origin`'s of the same name (`code::pushed_tip`), against the commit its final review approved, else the branch's tip. `pushed` stays unknown when that repository knows of no push; the goal's history says which, and the lead's finish words name the approved commit. Nothing refuses the close. | A push updates the remote-tracking branch, so this computer knows where its own push left the branch without asking the network; a pull request opened elsewhere stays the lead's word, as before. |
| 2026-12-21 | The team's settings sheet is the template sheet a running team opens: its checks are edited there with its gate, the import sheet and the canvas's Merge node list them too, and the task's gate view shows a goal's whole-change run as well. | One editor for a template and a running team; whatever runs unasked is shown wherever a template is read whole. |
| 2026-12-21 | A template's versions are read as templates are (`Authed`: `GET …/revisions`, and `GET …/revisions/{n}` for one whole with what validation says of it now, so it is shown before it comes back); bringing one back is a save (`ManageData`, validated, audited as `team.template.restore`). A save that changes nothing keeps no version; a version keeps when it was saved (its file's time) and replaced. The list of templates says how many each keeps (`revisions`). A removed template's versions go with it, and a template renamed because a built-in took its id keeps them. Without a data dir none are kept. | Reading an earlier version shows nothing the template list does not; a restore that skipped validation could save what a save would refuse. |
| 2026-12-21 | Fixed after M3: a running team's checks change with its settings (`integration.checks` in `PATCH …/settings`, replaced whole, its commands confirmed as the gate's), as the editor M3.7 gave a running team already lets one change them. | The settings route and the editor's list of what a running team changes both left the checks out, so a change to them was dropped without a word. |
| 2026-12-21 | A running team's versions are kept in `teams/<team>/revisions/` (gone with the team, as its role definitions are), one an edit and the last 20 rather than 10, since going back can take a few edits; each says the edit that replaced it, its role, the fields in words and who made it, and the roles' own accounts then. Going back has no route of its own: the team's editor opens on a version (`GET /api/teams/{id}/revisions/{n}`) and makes the edits that bring the team there, each refused, confirmed and audited as any edit, and kept in its turn. | One door for every change of a running team keeps every check it has. |
| 2026-12-21 | How a goal went counts from its worker tasks' verdicts (a send-back is a verdict asking for changes, by its stage), histories (new sessions, rulings, questions to the user) and gate runs (each run's failures before it), and its final review's; what it needed of the user is its plan's asks, its questions, the user's verdicts and rulings. A role's flag is read on the team's whole board, since one goal rarely gives a role five reviewed tasks: Wilson bounds at one-sided 95 %, the role's lower above the rest's upper. The reports' first passes and send-backs come from the outcomes' `review_round` (no new contract field), in JSON and as four columns at the end of the CSV; the costs view says how often each goal needed the user (`neededYou`), as a field of the view rather than of `GoalCost`, a scheduler row. | The scheduler side reads no board, and a flag on a short record would blame a role for chance. |
| 2026-12-21 | The lead's suggestions are given with a goal's close (`team_goal` `status: done`), five at most waiting on a goal and twenty kept, each refused at once when the team would not take it: a role it does not have, a charter that says it already, the rounds it has (or rounds that change nothing without stages or a gate Mother Claude runs), a stage or a check the template's own validation refuses, a check command Mother Claude would never run, or a field a stage or a check does not take. The close and its suggestions are one change: refused together. `[Mother Claude` in a suggestion is opened up by the board itself (`board::unmarked`, moved from the thread's messages). No charter revision: the lead's charter has it read the finish playbook before each close, and the tool's description says it; the desktop hears of them as a notice, with no push of its own. | A suggestion the team cannot take would only waste the user's look, and a lead told at once can say it better. |
| 2026-12-22 | A suggestion is applied by `POST …/goals/{goal}/suggestions/{s}/apply {acceptCommand?, alsoTemplate?}` and dismissed by `…/dismiss`, both `ManageData`. Applying is the roster's own edit of a role (`charterAppend`) or of the settings, on the team's template as it is then: a suggestion the team no longer takes is `422 suggestion_not_applicable`, one decided already `409 suggestion_decided`, and the edit's own checks hold (`409 confirm_command` for a check Mother Claude runs, the dangerous right where the edit needs it, `409 role_busy`). `alsoTemplate` changes the user's template the team was made from, checked before the team changes (`409 builtin_template` for a built-in, which never changes) and saved as its newest version. The audit's `team.suggestion.apply` keeps the kind, the role and the text's SHA-256. | One door for every change of a running team, so a suggestion can never do what the user's own edit could not. |
| 2026-12-22 | A routine keeps its last 20 runs (`Routine.history`, `last` kept as it was for an older build), and `GET …/routines/{r}/history` reads them newest first, each filed one with its task as the board has it now and its cost joined from the outcomes at that read (`reports::tasks`), never stored. A routine's task may name deliverables, as a task does. A template's routines (`Template.routines`, five at most) repeat (a one-time one is a team's own), are checked on save for the template's roles and read one by one, so one this build cannot read is left out rather than the template; `POST /api/teams` keeps the ones `routines` names by their places in the template, checked for the roles the team will have before anything is made (`422 invalid_routine`), and the team's start audit says how many. | A template opened by a newer build must stay readable, and a routine its starter never chose must never file a task. |
| 2026-12-22 | A session's proposals are read at `GET /api/team-template-proposals` (`Authed`, each with what validation says of it now) and dismissed at `DELETE /api/team-template-proposals/{id}` (`ManageData`): a path of their own, so a template whose id is `proposed` keeps its routes. Saving one is the import sheet's own save, `POST /api/team-templates` naming the proposal, which takes it off the list. A proposal is also refused for fields a template or a role does not have (a model's mistakes, which a save would keep unread); it opens up `[Mother Claude` in its charters and descriptions, and counts toward the hour's three only once kept. A caller Mother Claude cannot tell is refused, since proposals are counted by session. `team_template_propose` is not a team tool: a role session's `--allowedTools` does not name it, so a role that calls it is asked as for any other tool. | One save for a template however it arrives, and a proposal says everything it got wrong at once. |
| 2026-12-22 | M4.8 is four commits and a fix: versions; how a goal went with the lead's suggestions; routines; proposed templates. The fix: the list of templates says how many versions each keeps (`revisions`), and the editor sent that count back with a save, which the server kept with the template, so a save that changed nothing still kept a version; a saved template now keeps none of the list's own fields (`builtin`, `report`, `revisions`), on either side. A routine a template offers is unticked at the start until its starter ticks it, and the import sheet shows each one's task whole, as a role reads it. A proposal opens in the import sheet, saved with *Save* rather than *Import*, and is dismissed from the list only, after a confirmation. | Each part is a screen of its own and reads best alone; a routine files tasks unasked, so it is the starter's choice, made on what it says. |
| 2026-12-22 | M1 to M4 ship as v0.21.0, together with the dependency updates and the prices of the newest models. The end-to-end run waits until the release is installed. | It runs real sessions, which spend tokens: you choose when. |
