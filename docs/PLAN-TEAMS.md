# Teams 2: agents that work together across folders and computers

**Status: approved on 2026-12-08, grounded in v0.17.8. Work in progress: the
[Progress](#progress) section says where it stands.** This is the plan the work follows.
When the implementation has to depart from it, the departure and its reason are written
under [Changes to this plan](#changes-to-this-plan) in the same commit; nothing departs from
it silently. What ships is described in [TEAMS.md](TEAMS.md), which each milestone updates.

## Context

**The request.** Enhance Teams so Mother Claude can manage AI agents for work: for a new or an
existing project, sessions collaborate on one computer or across paired computers, on one
project folder or on several folders and projects.

**Where Teams stands (v0.17.8).** A team is one workflow template applied to **one** project
folder (one team per folder). A lead writes task packets on the board; one session per role
does them, in the project or in its own worktree; a role may run on another computer at the
lead's code. The scheduler side (model routing, admission, budgets, outcomes) is solid. The
limits that matter for this request:

| Limit today | Where |
|---|---|
| One folder per team; a role cannot work in another project | `Team.project`, `mcp::member` cwd check, `add_dirs` inside the project |
| A role on another computer cannot talk to the lead (board notes only), and only works on a copy of the lead's project | `machines/work/roles`, `launcher::charter_for` |
| One session per role; no two roles share a queue | `Team.roles`, `tick_team` |
| Only the lead writes tasks; tasks have no dependencies, parents or goals | `board.rs` |
| "Reviewed" means the lead said so; the gate is a sentence in the lead's charter | `Integration.review`, `Integration.gate` |
| Charters are two sentences; nothing tells a role how to plan, verify or review | `templates.rs` built-ins, `charter_for` |
| A running team's roles cannot be changed; no approvals for team-level steps; no recurring work | `orchestration/routes.rs` |
| A team starts only on a known project | start sheet |

**What was studied, and what this plan takes from each.**

| Source | Ideas taken | Lands in |
|---|---|---|
| **Paperclip** (`~/development/projects/paperclip`) | Work is the unit, not the agent: every task traces to a goal. Blockers are first-class and their resolution *wakes* the assignee (no polling). Review stages are enforced by the runtime: the executor's "done" goes to a reviewer who is never the executor. Follow-up work is filed, not silently done. Approvals for hiring and strategy; a "what needs me" inbox; routines that file tasks on a schedule; budgets that stop work. Their warning: most of their code is recovery around a small core — keep the core small. | M2, M3, M4 |
| **Superpowers** (`~/development/projects/superpowers`, v7.0.2) | A plan is small tasks with exact files, interfaces, a verify command and its expected output. Four result statuses (done / done with concerns / needs context / blocked), each with a fixed response. A reviewer that does not trust the report and reads a diff from a base recorded at dispatch; spec verdict, then quality; a bounded fix loop that ends in a stronger model, then a ruling. "Rulings, not stalls": decide, record *what — why — cost if wrong*, list them at the end. Evidence before completion claims. Prompts as recipes and checklists, never a cheap reviewer, model stated per role. | M2, M3 |
| Claude Code docs: agent teams, cross-session messaging (fetched 2026-12-07) | Agent teams still do not run in `-p`/SDK sessions, so Mother Claude's own launcher stays the orchestrator. `SendMessage` across computers needs Remote Control and a claude.ai sign-in and goes through Anthropic's servers — Mother Claude's own link reaches every account and stays on your computers. Guidance: 3–5 teammates, 5–6 tasks each, one owner per file. | M1 |
| Anthropic: multi-agent research system; long-running agent harnesses | A delegation needs objective, output format, tool guidance and boundaries. Results go to artifacts, not through a chain of messages. Durable progress notes survive context resets. Multi-agent costs about 15× a chat: use it where work is parallel and valuable. | M2, M3 |
| OpenAI Symphony | "Manage work, not agents": the board is the control plane; blocked tasks are not dispatched; a run often ends at *human review*, not *done*; agents file follow-up tasks; approval or input requests must never hang a run. | M2, M3, M4 |

**Outcome.** A team becomes a workspace: several folders, on this computer and on paired
ones, with roles that can talk to each other wherever they run; a board with goals,
dependencies and review stages the team cannot skip; prompts that make roles plan, verify and
review; and the controls to manage it (change the roster, approve the steps that matter, see
what needs you, recurring work).

The design below was checked against the code by three independent passes (folders and
computers; the board and reviews; prompts, management and screens). Where a first idea did not
survive, the plan says what replaced it.

## The plan at a glance

Four releases. Each is useful alone; nothing later is needed for an earlier one to work.

| Release | You get | Commits |
|---|---|---|
| **M1 · v0.18.0** Teams across folders and computers | several folders per team, here or on a paired computer; a role working in place on another computer; roles that talk through Mother Claude, in a thread you can read and write in; a session you run takes a role; an account per role; a team on any folder or a new project | 15 |
| **M2 · v0.19.0** A board that manages the work | goals, whose plan you or the lead approve before work starts; tasks that wait for the tasks they depend on; workers that propose follow-up tasks; several roles of one kind; results with concerns and evidence; recorded rulings; charters written as recipes | 13 |
| **M3 · v0.20.0** Review and evidence | review stages the team cannot skip, on the real diff; the gate run by Mother Claude; a final review and a finish step per goal; playbooks (a tool, and skills); new built-in templates | 14 |
| **M4 · v0.21.0** Managing the team | change a running team's roles and settings; the lead asks for a role; one list of what needs you; pause; routines; activity and cost per goal; templates to and from a file | 10 |

The work spans many sessions and both computers; they all read this document, and tick its
[Progress](#progress) checklist in the commit that finishes an item.

**How a goal runs once M3 is in:**

1. You start a team: a template, its folders, a brief. The brief becomes goal 1, *planning*.
2. The lead reads the folders, agrees the design with you, writes the plan into the repository
   and as tasks on the board (a role or a kind, what each depends on, checks it must pass),
   then asks for the plan's approval. Nothing is dispatched yet.
3. You approve, or the team is set to go ahead. Mother Claude starts roles as capacity allows,
   each task once what it depends on is accepted. The lead can sit idle meanwhile.
4. A worker finishes with evidence. Mother Claude runs the gate: a failure goes straight back
   with the output. A pass opens the review: a role that did not do the work reads the diff and
   approves, or sends findings back. After three rounds a fresh session on a stronger model
   takes it; after that the lead rules, and the ruling is recorded.
5. Follow-up work is proposed on the board, never done silently. A blocked worker says what it
   needs; what only you can answer shows under *Needs you*.
6. When the goal's tasks are accepted, the whole change gets a final review. You approve; the
   lead merges or opens the pull request; the goal closes with a report that lists the rulings.

## Decisions

Agreed with the plan. The last column records the alternative each one was chosen over.

| # | Decision | Why | The alternative |
|---|---|---|---|
| 1 | Four releases, folders and computers first | it is what you asked for most directly, and the rest builds on it | start with M2 if the board matters more to you; cut M4 |
| 2 | One team with several folders, not teams linked to each other; a folder is in one team at a time | one board, one lead, one thread; the capacity queue and worktree branches are per folder | linked teams, later |
| 3 | Roles in a team talk with **no cards**; being in the team is the consent | your sessions run without prompts and you asked for unprompted session-to-session work; board notices already work this way | a card per message, covered by a permission |
| 4 | A role in place on another computer needs that computer's `run` **and** `control` | `run` meant an isolated copy until now; in place edits the real folder, as a session started there does | a new grant of its own |
| 5 | Approvals are **states on the board** (a goal's plan; the final review), given by the lead or by you per team; the built-in templates ask you | they survive restarts, show on the phone, and need no new permission kind; `crate::pending` is in memory and withdraws a stopped role's cards | approval cards with a `team` permission kind |
| 6 | The **lead** merges, pushes and opens pull requests, as ordinary Bash calls under its own permission mode; Mother Claude orders the steps and verifies a merge | our git runner uses an empty hooks folder, so its merge would skip your hooks; conflicts need a session | Mother Claude runs git itself |
| 7 | The gate run by Mother Claude is authorised **once, when the team starts** (the dangerous right, the command shown and confirmed) | a card per run would defeat it; it runs code a role just wrote | lead-run gate only (today) |
| 8 | Plans and specs are files the **lead writes in the repository**; Mother Claude keeps only a path | they are reviewed, versioned and read by workers like any file | plans stored by Mother Claude |
| 9 | The playbooks ship inside Mother Claude and work beside a Superpowers install; nothing depends on it | role sessions must behave the same on every computer and account | require the plugin |
| 10 | A role whose task is in review gets no new task until the verdict | its next commits would land in the same worktree branch and blur the diff | faster, with overlapping diffs |
| 11 | A newer board stays safe on an older build: no new task status, every wait is also written as `blocked` | an unknown status reads as `todo` and would be dispatched again | new statuses, no downgrade |
| 12 | Team, lead, role stay the words; no roles managing roles | at most 12 roles; the lead is enough | an org chart |

---

## Milestone 1 — Teams across folders and computers (v0.18.0)

### What you can do after it

1. Start a team on **any folder** (type or pick it), or on a **new project**: Mother Claude
   creates the folder with an empty git repository.
2. Give a team **several folders**. A template names the folders it needs ("app", "api",
   "docs"); when you start the team you say where each one is, on this computer or on a paired
   one. Each role works in its folder and can be given others to read.
3. A role whose folder is **on another computer works there, in the real folder** (in its own
   worktree when the role uses one). Nothing is copied. Today's way stays for a role that only
   *runs* elsewhere on this project: it works on the lead's code there and its work comes back
   as a branch.
4. Roles **talk through Mother Claude** (`team_send`) wherever they run. You see the team's
   thread on the team page and can write in it; a message from the lead starts a stopped role.
5. A session you already run can **take a role**.
6. A role can run under **another account**.

### Data (all additive: `#[serde(default)]`, skipped when empty, so today's files are written byte for byte)

```rust
// orchestration/templates.rs
pub struct FolderSlot { id, title, description, optional: bool, extra }
Template.folders: Vec<FolderSlot>     // at most 8; ids unique, never "home"
RoleDef.folder: Option<String>        // a slot id; None = the home folder
RoleDef.add_folders: Vec<String>      // "addFolders": slots it also gets (--add-dir, local slots)

// orchestration/teams.rs
pub struct TeamFolder { path: String, machine: Option<String>, extra }
Team.folders: BTreeMap<String, TeamFolder>       // slot id → where it is
RoleOverride.account: Option<String>;  RoleSlot.account: Option<String>
impl Team { fn folder_of(&self, role) -> RoleFolder { path, machine }   // home when no slot
            fn account_of(&self, role) -> &str }

RoleSlot.charter_rev: Option<u32>     // which charter text its conversation started with

// orchestration/thread.rs (new): <app data>/threads/<team id>.json, 0600, atomic
pub struct Message { id, at, from, to, task: Option<u64>, text, delivered_at: Option<i64> }
pub struct Thread { messages: Vec<Message> }     // 200 kept, 4,000 characters each
```

The thread is its own file, not part of the board: the launcher copies the board's tasks every
3 seconds (`tick_team`), and a team's thread goes away with the team while the board stays
with the project.

`Team.project` stays the **home folder**: the lead works there, the board file, the team's
label and outcome ids keep their keys, and nothing is migrated.

### Behaviour

**Folders.** `Team::folder_of` becomes the one answer to "where does this role work", read by
the launch (`launcher::launch` cwd and `-w`, `role_options` `--add-dir`), the guard's base
(`Team::base_of`, `Teams::guard_rule`), the member check (`mcp::member`), `take_role`, and
the scheduler's `project` (`StartRequest`, `RunningWorker`, `TaskOutcome`, budgets: values
change, no type does). Checks when a team starts (`routes::start_team`):

| Refusal | When |
|---|---|
| `422 folder_unknown` / `folder_missing` | a binding names no slot / a required slot is unbound |
| `422 invalid_cwd`, `403 untrusted_cwd` | as today, per local folder (`owned::launch_cwd`) |
| `422 folder_overlap` | a slot equals, contains or sits inside home or another slot |
| `409 folder_in_team` | another team uses that folder (the capacity queue and `worktree-<role>` branches are per folder) |
| `422 not_a_git_repository` | a worktree role's folder is no repository (today's check, per folder) |

**A role on another computer has two modes**, decided by where its folder is:

| The role's folder | Runs | How |
|---|---|---|
| home or a local slot, no `machine` | here | as today |
| home or a local slot, `machine: X` | on X, **on the lead's code** | as today: a snapshot in X's data folder, its work back as `mother-claude/<computer>/<team>/<role>` |
| a slot bound to a folder on X | on X, **in place** | new: an owned session of X in that folder (`-w <role>` when the role uses a worktree); no code travels; its work stays there |

In place is a new path beside the snapshot one, because the existing one cannot be bent to it
(checked in `machines/work/roles/host.rs`: `start` needs the snapshot, launches as the
desktop because the folder is in the data dir, and `remove_here` force-removes the worktree):

- capability `teamRolesInPlace`; the lead requires the peer to list it (`409 update_needed`,
  never `versions::may_have`, which is true for an empty list);
- `PrepareBody`/`BeginBody` gain optional `inPlace { folder, worktree }`; begin carries the
  binding's secret and no files; prepare echoes `inPlace: true` and the lead stops without it
  (an older host would silently run the snapshot mode);
- the host checks the folder as a session start there would: `owned::launch_cwd` with
  `desktop: false` (the folder must be trusted on that computer), a repository when the role
  uses a worktree, `409 folder_in_team` against its own teams and hosted roles, its own
  `capacity::admit` with that folder as the project;
- grants: `run` **and** `control` from that computer (today `run` means work in an isolated
  copy; in place edits the real folder, which is what `control` already allows);
- stop and remove only stop the session and delete the binding's own data: the folder and the
  worktree are never touched; `task_done` reports the branch and head as text;
- a warning at start when the folder is one that code sync keeps the same on the lead's
  computer (`machines::sync` pairs, `sync::inside`): edits there travel back like anyone's.
  For the same project on two computers the lead's-code mode is the right one; in place is
  for a folder that lives on the other computer.

**Team messages.** New tool `team_send { to: role | "lead" | "all", message, task? }`
(`all` is the lead's). `delegation::message` resolves the target, appends to the thread, then
delivers through the three paths `delegation::deliver` already has (owned: `owned::send`;
foreign: hooks relay; another computer: `roles::lead::message`), the first line naming the
sender. A role on another computer reaches the lead through the relay it already uses for the
board (`POST /peer/teams/board`, binding and secret checked); capability `teamMessages`
decides whether a role's charter names the tool.

- With `task`, the message belongs to that task and shows on its sheet.
- Undelivered thread entries replace `pending_notices` (memory only, lead only today): a role
  that has some is wanted by `tick_team`, and its opening message carries them.
- A resumed conversation may keep the charter it started with (the code's comment says so; the
  live test will tell), so a role resumed after an update gets a short
  `[Mother Claude · team update]` block once (`RoleSlot.charter_rev` against a `CHARTER_REV`
  constant). Either way running teams learn `team_send`.
- Who wakes whom: the lead's message starts a stopped worker and a worker's starts the lead;
  worker to stopped worker waits (the tool says so). Every start still asks `capacity::admit`.
- Limits: 4,000 characters, 30 messages per sender per 10 minutes.
- No card inside a team (membership is the consent, as board notices already work). Sending
  to a role without permission prompts needs `team.starter.may_dangerous`, and a host checks
  again (`check_dangerous`). `session_send` keeps its cards. The audit line
  (`team.message`) keeps the text's SHA-256 only.
- You write in the thread too: `POST /api/teams/{id}/messages { to, text }` (`Authed`; the
  dangerous right for a role without prompts), `GET …/messages`.

**An owned session takes a role** (`routes::take_role`, replacing `409 session_owned`):
between turns, in the role's folder, under the role's account, the role has no worktree, and
the dangerous right when the role runs without permission prompts (a *prompt-less* role
below). It is bound, stopped, and resumed by
`launcher::launch` with the role's options (name, charter, tools, settings, guard). Hooking
it live would not work: everything a role needs is fixed at spawn.

**Account per role.** `RoleOverride.account` (`422 account_unknown`), read through
`Team::account_of` by the launch's environment, admission and budget; `TaskFacts.account`
(additive) for the router; a role whose account changed starts a new conversation.

**New or any folder.** `start_team` already takes any existing folder from the desktop; only
the start sheet limits it. Add a typed path with a folder picker (`pick_folder` invoke, an
OS concern), and `POST /api/teams/projects { parent, name }` (`DesktopOnly`): one path
component, `409 folder_exists`, never inside a config directory or the data folder, then
`git init` and an empty first commit through the argv-only git runner.

### Screens

- **Start sheet** (`pages/teams/start-team-sheet`): folder field + picker + *New project…*;
  one row per folder slot (*on this computer* / a paired computer, then the path, offered
  from that computer's roots and projects); account per role under *Advanced*.
- **Team page**: each role shows its folder and computer; a **Thread** panel with a composer.
- Template editor: a *Folders* section, and a folder choice per role.

### Commits (each green: fmt, clippy, tests, `check-windows.sh`; UI ones lint, tests, `i18n:check`)

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): declare folder slots in templates and teams` | validation errors; a slot-less `teams.json` round-trips byte for byte |
| 2 | `refactor(teams): resolve each role's folder through one helper` | `folder_of` unit tests; suites unchanged |
| 3 | `feat(teams): start a team across several local folders` | `tests/teams.rs`: two repositories; the fake CLI's cwd, `-w`, `--add-dir`; the refusals above; Windows-style paths in unit tests |
| 4 | `refactor(teams): build a role's charter from parts` | golden files pin today's text (`tests/fixtures/charters/`) |
| 5 | `feat(teams): tell a resumed role what changed in its charter` | fake CLI: a resumed role's first message carries the block, once |
| 6 | `feat(teams): team_send between roles on one computer` | eleven tools; worker → lead; lead → stopped worker starts it; queued worker → worker; dangerous gate; audit holds a hash; the thread survives a restart |
| 7 | `feat(machines): team_send across computers` | `tests/teams_remote.rs`: both ways; wrong secret refused; no `teamMessages`, no tool in the charter |
| 8 | `feat(machines): run a team role in place on another computer` | recorded spawn has the folder as cwd and `-w`; untrusted folder; missing grant; `update_needed`; removal leaves folder and worktree |
| 9 | `feat(teams): an owned session takes a role` | `tests/teams.rs` |
| 10 | `feat(teams): choose an account per role` | the fake CLI's config directory per role |
| 11 | `feat(teams): create a new project folder for a team` | route test in a temp folder |
| 12 | `feat(ui): folders, computers and a new project when starting a team` | component specs against the mock |
| 13 | `refactor(ui): split the team page into roster and board` | `team.component.ts` is 574 lines and every milestone adds to it; specs unchanged |
| 14 | `feat(ui): the team's thread` | component spec |
| 15 | `docs(teams): several folders, in place on another computer, team messages` | TEAMS.md, MACHINES.md, MCP.md, help topics (en + vi) |

---

## Milestone 2 — A board that manages the work (v0.19.0)

### What you can do after it

1. **Goals.** Every task can belong to a goal; the board groups and counts by goal; the brief
   you give a team becomes its first goal. A goal starts as a plan: its tasks wait until the
   plan is approved, by the lead or by you (the team's choice).
2. **Dependencies.** A task names the tasks it waits for. Mother Claude starts it when they are
   accepted and tells the lead when it can never start. The lead writes a whole plan at once
   and no longer has to stay awake to hand tasks out.
3. **Proposals.** A worker that finds more work files it as a proposal; the lead or you accept
   or decline it.
4. **Roles of one kind.** Two implementers share one queue; a task names the kind and stays
   with the role that took it.
5. **Results you can act on.** *Done*, *done with concerns* or *failed*; the commands run and
   what they printed; a blocked task says what it needs (context, a decision, access).
6. **Rulings.** The lead decides instead of stalling and records what, why and the cost if
   wrong; you see the list.
7. **Charters as recipes** for the lead and the workers, and packets that carry the goal and
   the results a task builds on.

### Data

```rust
// orchestration/board.rs — on Task and Board, whose `extra` an older build writes back
pub struct Goal { id, title, brief, status: GoalStatus, created_by, asked_at: Option<i64>,
                  base: Option<String>, plan_ref: Option<String>, report: Option<String>, extra }
pub enum GoalStatus { Active, Done, Cancelled, #[serde(other)] Planning }
pub struct Wait { kind /* goal | deps | proposal | need */, on: Vec<u64>, need: Option<String>,
                  ask_user: bool }
pub struct Decision { at, by, task: Option<u64>, goal: Option<u64>, decided, why, cost_if_wrong }
pub struct Evidence { cmd, exit: Option<i32>, tail }            // 5 kept, tail ≤ 2,000
Task  += goal_id, depends_on /* ≤ 16 */, wait, parent, proposed_by, kind,
         concerns /* ≤ 5 */, evidence, round_started_at
Board += goals, next_goal_id, decisions /* 200 kept */

// orchestration/templates.rs
RoleDef.kind: Option<String>
Template.approvals: Approvals { plan, finish, roles }   // each: lead (today's behaviour, the default) | user
```

`Task.goal` is already the packet's goal text, so the link is `goal_id` (`goalId`).

### Behaviour

**One dispatch gate.** There is no new task status. Every reason a task must not start is a
`Wait`, and Mother Claude also writes it as the task's `blocked` text ("waits for task 3, 4"),
which the launcher (`Board::next_for`, `tick_team`), the notices, the push and an older build
already honour. `Board::settle(now) -> Vec<Change>` recomputes the waits after every change
(`BoardStore::mutate_settled`); each change goes through `delegation::on_change`, which
already wakes the launcher. The tick runs it once more for a board that has waits.

| Wait | Set when | Cleared when |
|---|---|---|
| `goal` | the task's goal is still *planning* | the plan is approved |
| `deps` | something it depends on is not done | all are done. One failed or cancelled: "waits on failed task 3", told to the lead once |
| `proposal` | a worker created the task | the lead or you accept it (`task_update { blocked: "" }`), or cancel it |
| `need` | its holder is blocked and says what it needs | the answer, as today |

**Goals.** Tool `team_goal { id?, title?, brief?, status?, planRef?, report?, ruling? }` (the
lead); `GET/POST /api/teams/{id}/goals`, `PATCH …/goals/{goal}` (`Authed`, as the task
routes); frame `goal` on `{t:"teams"}`. With `approvals.plan = user` the lead's
`status: active` is recorded as a request (`asked_at`) and you approve it, or send it back
with a note, from the team page or the phone (a push); with `lead` it takes effect at once.
Approval records `Goal.base` (the tip of the team's branch) for the final review. `done` is
refused while a task of the goal is open or its report is empty. `plan_ref` is a path in the
repository that Mother Claude shows and never reads.

When you approve plans, the lead's `task_create` must name a goal (a task outside every goal
would skip the approval); tasks you add yourself need none. The built-in templates ask you; a
team started before this release has no `approvals` and keeps today's behaviour.

**Dependencies.** Checked in `create` and `update`: not itself, a known id, no cycle. `prune`
keeps a task an open one depends on. Nobody clears a `deps` wait by hand: a manager edits
`dependsOn`.

**Proposals.** A worker's `task_create` (denied today) makes a proposal: `proposed_by`, its
parent the task the worker holds, a priority not above it, no model, five open per role.

**Kinds.** `RoleDef.kind`; a task may name a kind instead of a role, and the first role of
that kind to take it is pinned on the task, so later rounds return to the same worktree. Two
races this needs fixed, both real today: `launcher::claim_for` overwrites `claimed_by` from
a stale copy of the task (→ `Board::rehold(id, from, to)`, compare and swap), and
`launcher::launch` writes the opening message from that copy even when the claim failed (→
from the task the session really holds).

**Results.** `task_done { outcome: done | doneWithConcerns | failed, concerns, evidence }`;
*with concerns* needs one and always goes to review. `task_update { need: context | decision |
access }` goes to the lead as today; the lead passes what only you can answer on to you
(`askUser: true`), and `access` goes to you at once. A role's evidence is shown as its claim;
only the gate's own run (M3) is shown as verified.

**Rulings.** `ruling { decided, why, costIfWrong }` on `task_update` and `team_goal`, for the
lead and for you; `GET …/decisions`; a goal's report lists them.

**Two scheduler faults found while checking, fixed here.** A task's `started_at` is set at
its first claim only, so each later round counts the earlier rounds' tokens again (→
`Task.round_started_at`, set at every assignment). `router::escalation_for` has no caller, so
repeated failures never reach the model choice (→ `TaskFacts.escalation = max(task.escalations,
escalation_for(..))`).

**Prompts.**

- The lead's recipe: goal → design agreed with you → the plan committed in the repository,
  at the place its paths allow → tasks with a role or kind, what they depend on and checks a
  worker can run → ask for approval → rule instead of stalling. The worker's: the packet is
  the approved plan → do it → run what covers the change → report with evidence → propose
  follow-ups → when blocked, say what you need.
- The generated part stays under 6,000 characters (a host rejects a charter over
  `CHARTER_MAX + 10,000`), tested for every built-in × role and a 12-role template.
- `launcher::packet` gains the goal, each dependency's result summary, and the line "This
  packet is the approved plan for this task", which also keeps a user-installed Superpowers
  from sending a worker back to brainstorming (its own rule: a dispatched task skips it).
- A session that takes a role gets its charter through the 7,600-byte relay, cut today with
  a misleading note (→ `charter_for_relay`).

### Screens

- **Board** grouped by goal, with progress. **Goal sheet**: brief, plan file, *Approve* /
  *Send back*, report, rulings. **Task sheet**: depends on and waits for, a proposal's
  *Accept* / *Decline*, concerns, evidence, what it needs.
- Template editor: a kind per role; who approves. Start sheet: *Ask me* / *Go ahead*.

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): goals on the board` | board units; frame test; `tests/teams.rs`: the brief becomes goal 1 |
| 2 | `feat(teams): a goal's plan waits for approval` | a planning goal's tasks are not dispatched; the lead's and your approval; send back |
| 3 | `feat(teams): task dependencies with automatic wake` | settle, cycle and prune units; a dependent is dispatched only after acceptance; a board without waits is repaired |
| 4 | `feat(teams): workers propose tasks, the lead accepts` | the three assertions that a worker's create is denied change |
| 5 | `fix(teams): a restarted role takes over only its own task` | `rehold` unit; opening unit |
| 6 | `feat(teams): several roles of one kind` | validation; two roles, two tasks, never the same one |
| 7 | `feat(teams): concerns, evidence and needs in results` | board and schema units |
| 8 | `feat(teams): recorded rulings` | units; route |
| 9 | `fix(scheduler): count each round once and climb the ladder` | delegation unit; launcher unit through `escalation_for` |
| 10 | `fix(teams): a session taking a role gets a charter that fits the relay` | ≤ 7,600 bytes with a 20,000-character charter |
| 11 | `feat(teams): charters as recipes, packets with the goal and what a task builds on` | size budget; golden files; every tool a charter names is one that role has; `CHARTER_REV` |
| 12 | `feat(ui): goals, dependencies, proposals and results on the board` | specs against the mock |
| 13 | `docs(teams): goals, dependencies, proposals, results` | TEAMS.md, MCP.md, ROUTING.md (the two faults), help (en + vi) |

---

## Milestone 3 — Review and evidence (v0.20.0)

### What you can do after it

1. **Review stages the team cannot skip.** A finished task goes through the stages its
   template names: a reviewer role or kind, the lead, or you. The reviewer is never the role
   that did the work.
2. **The real diff.** Mother Claude records where each task's work starts and ends, and gives
   that diff to the reviewer, the lead and you (`task_diff`, and on the task sheet).
3. **A bounded fix loop.** Findings go back to the same role; after the template's rounds
   (three) a fresh session on a stronger model takes over; after two more the lead rules.
4. **The gate, run by Mother Claude.** After `task_done` the template's gate runs in the role's
   worktree. A failure goes back with the output; a pass is attached as verified evidence and
   opens the review.
5. **Finishing a goal.** A final review of the whole change on the strongest model, your
   approval when the team asks for it, then the finish step: keep the branch, merge it, or
   push and open a pull request.
6. **Playbooks.** Four checklists (planning, doing a task, reviewing, finishing), served by a
   tool and as skills.
7. **Templates.** Software delivery gets a reviewer; two new ones: *Spec-driven delivery* and
   *Several projects*.

### Data

```rust
// orchestration/templates.rs
Template.review: Option<Review { stages: Vec<Stage { id, by, focus, classes }>, max_rounds /* 3 */ }>
                                             // by: a role, a kind, "lead" or "user"
Integration.gate_runner /* lead (today) | auto */, .finish /* keep | merge | pr */, .target

// orchestration/board.rs
pub struct Work { base: Option<String>, head: Option<String>, dirty: bool, shared: bool }
pub struct ReviewState { stage, by, round, child: Option<u64>, fresh, needs_ruling, gate: Option<GateRun> }
pub struct Verdict { at, by, stage, verdict, spec, findings, cannot_verify }
Task += work, review, review_of, verdicts /* last 8 */;   Goal += review

// orchestration/teams.rs
RoleRuntime.gating: bool
// the scheduler contract, additive
TaskOutcome.review_round: Option<u8>
```

### Behaviour

**A review is a task.** For a stage a role or kind reviews, `Board::open_review` (as `System`)
creates a child task: class `review`, `review_of`, the stage's role or kind. The review then
gets everything the launcher does for tasks (start, resume, keep alive, idle stop, release
after a crash, the router's choice — the default policy sends class `review` to Opus at high
effort — admission, an outcome of its own). A field on the work task would be invisible to the idle
stop: the reviewer would be stopped mid-review and never restarted. The child is created by
`tick_team` whenever a task in review has a role stage, no open child, no gate running and,
for a role elsewhere, a landed tip, so it survives restarts and late landings.

The rules live in `board.rs`:

- `assign` and `claim` refuse a review to the role that did the work.
- `Board::review` is for the holder of the open child; for the lead on a `lead` stage or when
  a ruling is due (the ruling is then required); for you on a `user` stage
  (`POST /api/teams/{id}/tasks/{task}/review`, `Authed`).
- *Approve*: the next stage, or the work task is done. *Changes*: the verdict is kept and the
  work task returns to `todo` with its role (today's transition, recorded as today: failed,
  gate not passed).
- Past `max_rounds`: `escalations += 1` and `fresh`, so the next start has no `--resume` (a
  new session in the same worktree, on the router's stronger choice; `launch` already has
  that branch). After two such rounds: `needs_ruling`, and the task waits for the lead.
- With stages, the lead's own `review → done` is refused unless the stage is the lead's or a
  ruling is due. A template without stages (`integration.review: true`) behaves as today.
- A role whose task is in review gets no new task.

`task_review { id | goal, verdict: approve | changes, spec: ok | missing | extra,
findings[≤ 30] { severity: critical | important | minor, file?, line?, text }, cannotVerify?,
ruling? }`. *Changes* needs a critical or important finding, or a spec that is not `ok`;
*approve* with a critical finding is refused.

**The diff.** New `machines/code/review.rs` (`head_state`, `range_diff`): git plumbing only
(`rev-list`, `diff-tree --numstat -z`, `diff-tree -p -U10 --no-ext-diff --no-textconv
--no-color`) through the runner the moves use (`state.machines.moves.git()`).

- Base: recorded at the task's first assignment (HEAD of the role's worktree, else of its
  folder) and kept across rounds. Head: at `task_done`.
- A worktree role with uncommitted tracked changes is refused at `task_done` (commit first).
  A role in a shared checkout is marked `shared`: its range may hold other roles' commits,
  and the template editor warns when a staged template has such roles.
- A role on the lead's code elsewhere: its landed branch. A role in place elsewhere: its
  host records base and head and answers the diff
  (`POST /peer/teams/roles/{binding}/diff`, the `run` grant).
- Not a repository: `{ git: false, changedFiles }`.
- `task_diff { id | goal, from?: base | lastReview, files[≤ 20], max? }` (read-only, any
  member) and `GET …/tasks/{task}/diff`: a byte budget (60,000, at most 200,000), the rest
  named in `omitted`.
- No ref, object id or option ever comes from a model: ids are the ones we recorded
  (`is_oid`), `files` pass `safe_rel_path` and follow `--`. `--no-ext-diff --no-textconv`
  matter: a role could otherwise set `diff.external` and have Mother Claude run a program.

**The gate.** New `orchestration/gate.rs`, on what `machines::work` already has
(`shell::execute`, `Shell::here()`, `output::Output`: a scrubbed environment, the whole
process tree ended on a cancel or timeout). `task_done` answers at once with the gate queued
(a tool call ends at 120 seconds); a job runs it in the role's worktree, one at a time per
computer, 30 minutes by default, the full log in `<app data>/gates/` (0600).
`RoleRuntime.gating` keeps the role busy so its worktree does not move; a gate a restart cut
is queued again. In this version: worktree roles on this computer; elsewhere the lead runs
the gate as today, and the template editor says so. The built-in templates keep the gate with
the lead: you turn *Mother Claude runs it* on for a team.

Rights: `Template::runs_unasked()` beside `needs_dangerous()`. Starting or resuming such a
team needs the dangerous right, and answers `409 confirm_command` with the command and its
SHA-256 until confirmed. A gate text `pending::classify_dangerous` flags is refused.
`POST …/tasks/{task}/gate` (run again) needs the dangerous right; `DELETE` (cancel) is
`Authed`.

**Finishing a goal.** When a goal's tasks have ended, `System` opens its final review
(`work = { base: Goal.base, head: the tip of the team's branch }`). *Changes*: the lead
writes fix tasks; a second time, the lead rules. With `approvals.finish = user` the last
stage is you. Then the lead does what `integration.finish` says, as plain separate Bash calls
(`git merge`, `git push`, `gh pr create`). They go through the one door like any command: a
card in the gated modes, which *Allow for…* can remember for the lead's session (or for the
project, with the dangerous right). Mother Claude verifies a merge (`code::contains`),
records a pull request as claimed, and closes the goal on `team_goal { status: done, report }`
with the goal's rulings appended.

**Playbooks.** `orchestration/playbook.rs` holds four texts, behind two doors:

- `team_playbook { step: planning | task | review | finish }` (read-only, any member). It
  also reaches a session that took a role and a role on another computer.
- Skills in Mother Claude's own copy of its plugin
  (`assets/claude-plugin/mother-claude/skills/<name>/SKILL.md`, written by `mcp/plugin.rs`
  for the owned copy only, never the installed one; `PLUGIN_VERSION` bumped). The Claude Code
  docs say plugin skills load in `-p` sessions as in interactive ones, and that a plain skill
  needs no permission; the live test confirms both for ours.

Charters say: load the skill; if it is not listed, call the tool. The reviewer's recipe: do
not trust the report; read the diff; the spec verdict first, then quality; findings with file
and line; say what you could not verify.

A role session whose `system/init` does not list our plugin is stopped, with the reason. The
docs say `--bare` will become the default for `-p`, and bare mode runs neither plugin hooks
nor the SDK hook callbacks our guard uses.

**Templates.** Software delivery gains a reviewer (`default` mode, read-only, the strongest
model: Superpowers measured cheap reviewers missing every planted defect) and the stages
`[reviewer, lead]`. New: *Spec-driven delivery* (a lead, two implementers of one kind, a
reviewer, plan approval by you) and *Several projects* (folder slots). A user's template
whose id a new built-in takes is loaded as `<id>-2`, not dropped as today.

### Screens

- **Task sheet**: stage and round, verdicts with findings, the diff (the summary first,
  patches on demand), the gate's result and log tail, *Run the gate again*, your verdict on a
  `user` stage. Reviews nest under their task and stay out of the board's counts.
- **Goal sheet**: final review, finish step, report.
- Template editor: review stages (an edge on the canvas, a panel), who runs the gate, the
  finish step.

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(code): a range diff from recorded commits` | real-git units: a configured external diff is not run; literal paths; the budget |
| 2 | `feat(teams): record where a task's work starts and ends; task_diff` | the non-git answer; refusal on uncommitted work; `teams_remote`: a landed branch |
| 3 | `feat(machines): the diff of a role that works in place on another computer` | `teams_remote` |
| 4 | `feat(teams): review stages enforced by Mother Claude` | board units for every verdict path; a fake-CLI review loop; outcome assertions; the reviewer is never the executor |
| 5 | `feat(teams): a fresh session on a stronger model after repeated send-backs` | the argv has no `--resume`; a ruling is due after two |
| 6 | `feat(teams): Mother Claude runs the gate` | pass, fail, timeout, cancel, restart; `403` and `409 confirm_command` |
| 7 | `feat(teams): final review and finishing a goal` | real-git merge detection; the `user` stage |
| 8 | `feat(mcp): team_playbook returns a step's checklist` | tool tests |
| 9 | `feat(teams): the reviewer's recipe; playbooks named in every charter` | golden files; the tool-name drift test; `CHARTER_REV` |
| 10 | `feat(plugin): the playbooks as skills in Mother Claude's own copy` | both plugin tests (the installed folder gets no `skills/`); descriptions say when, never how |
| 11 | `feat(teams): stop a role session whose team tools did not load` | the fake CLI without our plugin in `system/init` |
| 12 | `feat(teams): a reviewer in Software delivery, and two new built-in templates` | the count assertions; every built-in role names a model; no reviewer below the roles it reviews |
| 13 | `feat(ui): reviews, diffs, the gate and finishing` | specs against the mock |
| 14 | `docs(teams): reviews, the gate, finishing, playbooks` | TEAMS.md, MCP.md, PERMISSIONS.md, help (en + vi) |

---

## Milestone 4 — Managing the team (v0.21.0)

### What you can do after it

1. **Change a running team**: add a role, change one (model, effort, mode, paths, charter,
   budget, computer, account), remove one; change who approves, the review stages, the gate
   and the finish step.
2. **The lead asks for a role** it is missing; you approve it, or the team is set to go ahead.
3. **One list of what needs you**, across teams: plans and final reviews that wait for you,
   role requests, questions only you can answer, roles that cannot start, a gate to confirm,
   budgets reached. On the menu and on the phone.
4. **Pause a team** and resume it.
5. **Routines**: a task filed on a schedule ("every Monday 09:00: update the dependencies").
6. **See what happened**: a team's activity, and cost per goal.
7. **Export a template** to a file and import one.

### Data

```rust
// orchestration/teams.rs
pub struct RoleRequest { id, by_role, role: RoleDef, why, created_at,
                         decided: Option<Decided { allow, by, at, reason }> }
pub struct Routine { id, title, repeat: schedule::Repeat, draft: TaskDraft, skip_if_open: bool,
                     enabled: bool, next_at: Option<i64>, last: Option<RoutineRun>, created_by }
Team.role_requests: Vec<RoleRequest>;  Team.routines: Vec<Routine>;  Team.paused: Option<Paused>
```

### Behaviour

**Roster and settings.** `POST /api/teams/{id}/roles`, `PATCH` and `DELETE …/roles/{role}`,
`PATCH /api/teams/{id}/settings` (approvals, review stages, gate, finish). All `ManageData`:
they rewrite what sessions are told and may touch, so never the local-script token. The
dangerous right when the result has a prompt-less mode, moves a role to another computer, or
turns on a gate Mother Claude runs; `team.starter` then becomes the editor. They edit
`Team.template`, validate it again and publish. A running role changes at its next start;
`409 role_busy` for the lead, a live session, open tasks, or a role that review stages or the
flow still name.

**Role requests.** `team_propose_role { id, title, kind?, description, charter, paths, why }`
(the lead): never a prompt-less mode, another computer or an account, which stay yours to set;
three open requests at most, twelve roles as today. With `approvals.roles = user` it is a
request you answer (`POST /api/teams/{id}/role-requests/{rid} { allow, reason? }`,
`ManageData`); with `lead` the role is added at once. Both end in the roster route's function,
and the lead is told the outcome on the board.

**What needs you.** `GET /api/teams/needs` (`Authed`), computed and never stored: plans and
`user` review stages that wait, role requests, tasks whose holder needs a decision or access
the lead passed to you, roles that wait or failed to start, a gate command to confirm, budget
stops. Nothing new is kept for it: these are the board's and the team's own states, which is
why they survive a restart and need no approval cards. `TeamView.needs` rides the existing
`{t:"teams"}` frame; the menu's Teams item gets a badge; each kind has its push.

**Pause.** `Team.paused`: `tick_team` skips dispatch, autostart and the idle stop; every live
owned role is paused through `usage_guard::manual::pause_session` (its safe moment, its
confirmation when work would be cut) and resumed with `resume_session`; foreign roles and roles
on other computers get a notice in this version. `POST …/pause { now?, confirmed? }`,
`POST …/unpause` (`/resume` exists and restarts a stopped team).

**Routines.** In `launcher::tick`: the next time is kept before the task is filed (a crash
never files it twice), then `Board::create(draft, &Actor::System, …)` tagged `extra.routine`;
`skip_if_open` leaves it out while the last one is open; a time missed while nothing ran is
filed within 15 minutes or recorded as missed; a stopped or paused team files nothing. Times
use `claude::schedule::Repeat` and its cron parser. `GET/POST …/routines`,
`PATCH/DELETE …/{rid}`, `POST …/{rid}/run`, `POST …/routines/preview` (`Authed`; the dangerous
right when the team has prompt-less roles).

**Activity, cost, templates.** `GET /api/teams/{id}/activity` merges task history, the thread,
goal and review decisions and the `team.*` audit lines (`GET /api/teams/events` is something
else: agent teams seen through hooks). Cost per goal is a column in `reports::build` (shown,
no hard stop). Export and import are done in the browser (the JSON already round-trips); an
import shows every charter and the gate command for review, drops computers and accounts, and
never autostarts.

### Screens

- New on the team page: `team-needs`, `team-routines`, `team-activity`, `role-edit-sheet` (a
  `role-form` shared with the template editor's `role-panel`), a settings sheet,
  `routine-sheet` (the repeat part of `session-detail/schedule-form`).
- Teams page and menu: *Needs you* with a count; on the phone it comes first and the roster
  is an indented list.
- Templates page: *Export* and *Import*.

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): edit a running team's roles and settings` | `tests/teams.rs`: add, change, remove; `role_busy`; the dangerous cases |
| 2 | `feat(ui): add, change and remove a role; the team's settings` | component specs |
| 3 | `feat(mcp): team_propose_role asks before a role is added` | tool tests; three open at most; refused modes |
| 4 | `feat(teams): what needs you` | route test over every kind; pushes |
| 5 | `feat(ui): what needs you, on the Teams page, the menu and the phone` | specs; the mock seeds a plan that waits |
| 6 | `feat(teams): pause a team at a safe moment` + its screen | `tests/teams.rs` with `usage_guard` |
| 7 | `feat(teams): routines file tasks on a schedule` + its screen | a fake clock: once, missed, skip-if-open |
| 8 | `feat(teams): a team's activity, and cost per goal` + its screen | route test; report unit |
| 9 | `feat(ui): export a template to a file and import one` | spec: an import drops computers and accounts |
| 10 | `docs(teams): managing a team` | TEAMS.md, help topics (en + vi) |

---

## Rules that stay, and the lines of CLAUDE.md that change

**Stay as they are**: only owned sessions are scheduled; the scheduler contract
(`router::choose`, `capacity::admit`, `metrics::record_outcome`: only serde-default fields are
added); role sessions never get `--agent`; their `--settings` carry `crossSessionInbound` and
nothing else; `--allowedTools` names the team tools exactly; no `WorktreeCreate` or
`WorktreeRemove` hook; nothing of ours is written under a config directory; "one door" for
approvals (`pending::raise`, `Rules::covering`); the lead is never on another computer; a
team's data lives in the app data dir.

**Change, each in the commit that changes the behaviour:**

| Line today | Becomes |
|---|---|
| "A team is a workflow template applied to a project…" | "…applied to a home project and the folders its template names, on this computer or a paired one" |
| a role elsewhere runs "in a worktree of its own at the lead's snapshot (never `-w`)" | adds the in-place mode: a folder of that computer the team names, `-w <role>` when the role uses a worktree, `run` and `control`, never removed by us |
| the team tools are ten | the list as it grows (the unit test in `orchestration/mcp.rs` pins it) |
| the plugin's assets | skills, in Mother Claude's own copy only (never the installed one) |
| (new) | who approves a goal's plan, a role request and the final review is the team's own setting and a state on the board, never an approval card |
| (new) | a gate Mother Claude runs is code nobody approves per run: the dangerous right and the confirmed command when the team starts or resumes |
| (new) | a project folder is created by our code only on the desktop's explicit action (`POST /api/teams/projects`), never inside a config directory or the data folder |

## A paired computer on an older Mother Claude, and downgrades

- Boards, teams and threads live on the lead's computer only: no file crosses versions.
- New hello capabilities: `teamMessages`, `teamRolesInPlace` (M1), `teamBoard2` (M2),
  `teamReview` (M3). What a computer merely lacks (`team_send`, the new arguments) is left out
  of the charter of a role it runs, which then reports on the board as today. What a role
  cannot do without (in place; a reviewer's tools) makes it wait, with "Update Mother Claude
  on <computer>" as the reason (the *skew* line on Computers already names what is missing).
- Downgrading this computer: waits stay as `blocked` text (the safe direction), reviews become
  plain tasks the lead accepts, a thread is ignored. One thing is not safe and the docs will
  say it: a team with folder slots must be stopped first, because an older build would run
  every role in the home folder.

## Critical files

| Area | Files |
|---|---|
| Teams core | `src-tauri/src/orchestration/`: `teams.rs`, `templates.rs`, `board.rs`, `launcher.rs`, `delegation.rs`, `mcp.rs`, `routes.rs`, `guard.rs`, `events.rs`; new `thread.rs`, `gate.rs`, `playbook.rs` |
| Other computers | `src-tauri/src/machines/work/roles/`: `mod.rs`, `host.rs`, `lead.rs`, `routes.rs`; `machines/protocol.rs`, `versions.rs`; new `machines/code/review.rs` |
| Sessions and plugin | `claude/control.rs` (`SpawnOptions`, `system/init`), `mcp/plugin.rs`, `claude/hooks.rs` (`PLUGIN_VERSION`), `assets/claude-plugin/mother-claude/skills/` (new), `lib.rs` (`pick_folder`) |
| Scheduler (additive only) | `orchestration/router.rs`, `capacity.rs`, `outcomes.rs`, `metrics.rs`, `reports.rs` |
| Screens | `src/app/pages/teams/` (start sheet, team page, task sheets, template editor), `src/app/core/teams.ts`, `core/api.service.ts`, `core/mock/mock-teams.ts`, `i18n/vi/platform.json`, `pages/help/help-topics.ts` and `pages/help/vi/` |
| Tests | `src-tauri/tests/teams.rs`, `teams_remote.rs`, `teams_live.rs`, `capacity.rs`, `mcp.rs`; `tests/fixtures/fake-claude.py`; new `tests/fixtures/charters/` |
| Docs | `CLAUDE.md`, `docs/TEAMS.md`, `MCP.md`, `ROUTING.md`, `MACHINES.md`, `PERMISSIONS.md`; new `docs/PLAN-TEAMS.md`; `PLAN-BROWSER-AND-TEAMS.md` §16 (the "later" items this takes up) |

## Existing code this reuses

| Need | Already there |
|---|---|
| Text to a role wherever it runs | `delegation::deliver` (owned: `owned::send`; started elsewhere: `hooks::enqueue_relay`; another computer: `roles::lead::message`) |
| A role elsewhere calling the lead's board | `roles::host::relay` → `POST /peer/teams/board` → `roles::lead::board_call` → `mcp::run_remote`, the binding checked by `roles::check_binding` |
| Where a folder is on another computer | `machines::roots::map_here`, `work::target::locate`, `moves::folder::folder_there` |
| May this folder be used | `owned::launch_cwd` (exists, trusted), `paths::is_within_recorded`, `paths::path_key` |
| Starting and admitting a role | `launcher::start_role`, `launcher::launch`, `capacity::admit`, `router::choose` |
| Git by argv, without hooks | `machines::code` (`top_of`, `tip_of`, `contains`, `safe_rel_path`, `is_oid`; the diff in `task.rs`), the runner `state.machines.moves.git()` |
| Running a command safely | `machines::work::shell::execute`, `Shell::here()`, `output::Output` |
| Pausing at a safe moment | `usage_guard::manual::pause_session`, `resume_session` |
| Times and cron | `claude::schedule::Repeat`, `schedule/cron.rs` |
| The owned sessions' plugin copy | `mcp::plugin` (`owned_plugin_dir`, `owned_paths`, `write_all`) |
| What is dangerous | `Template::needs_dangerous`, `server::auth::require_dangerous`, `pending::classify_dangerous` |
| Outcomes and reports | `delegation::record`, `metrics::record_outcome`, `reports::build` |
| Screens | the new-session page's folder field, `session-detail/schedule-form`, `role-panel`, the template canvas |

## Risks

1. **`--bare` becoming the default for `-p`** (Claude Code's docs say it will): bare mode runs
   no plugin hooks and no SDK hook callbacks, which would silence the team guard for every
   role session, with or without this plan. M3 adds the check that stops such a session; the
   real answer is the opt-out flag when the CLI ships the change.
2. **Cost.** A reviewer per task and a final review per goal add sessions on the strongest
   model (Anthropic measured multi-agent work at about 15× a chat). Stages take `classes`, so
   a template reviews only the work that deserves it; admission and budgets are unchanged.
3. **Strict review teaches the router to choose stronger models** for a class in a project
   (two send-backs raise it). `review_round` is recorded so that can be told apart later.
4. **What only a prompt enforces.** A lead that runs without permission prompts is held from
   merging or pushing before approval by its charter alone; in the gated modes its own Bash
   card is the stop.
5. **`SendMessage` between sessions in different folders or accounts is unverified**, so the
   charters name `team_send` as the way to talk, and the live test checks the rest.
6. **Windows command line.** A full charter approaches the 32,767-character limit; the CLI has
   `--append-system-prompt-file`. Switch to it only after a check on the Windows desktop.
7. **Shared checkouts** give overlapping diffs; the template editor warns, and the built-in
   templates use worktrees for every role that writes.
8. **In place meets code sync.** A role editing, in place, a folder that code sync keeps the
   same on both computers changes it like any session there, and sync carries it over. The
   start warns; the two modes exist so the same project uses the lead's code instead.

## Verification

**Every commit** (the table rows above name the tests each adds):

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test  --manifest-path src-tauri/Cargo.toml          # teams, teams_remote, capacity, mcp, permissions among them
bash scripts/release/check-windows.sh
npm run lint && npm test && npm run i18n:check && npm run build   # UI commits
```

- **Fake CLI, Mac only**: `tests/teams.rs` and `tests/teams_remote.rs` carry the behaviour
  (two repositories, two "computers" in one process, recorded spawns; `claude` is never
  started).
- **Windows**: path handling gets unit tests with Windows paths, and the suite runs on the
  Windows desktop in its checkout through Machines before each release;
  `check-windows.sh` is only the quick gate.
- **Live, ignored, a few cents each, asked before it runs**: `tests/teams_live.rs` gains:
  the inline plugin is loaded (`system/init` lists it), a playbook skill loads without a
  card, `team_send` between two real sessions, and which charter a resumed session keeps.
- **Screens**: each new one is built and checked in the dev mock (`npm start`,
  `core/mock/mock-teams.ts`), on a phone-sized window too.
- **End to end, on your two computers**, in a test build you start with the installed app
  quit, or after you install the release (a session never restarts or updates the running
  app):
  1. M1: a team whose home is a throwaway repository on the Mac, one role in place in a
     folder on the Windows desktop, one on a snapshot there; a message each way; stop and
     remove, the Windows folder untouched.
  2. M2: one goal, its plan approved from the phone, three tasks in a chain and one proposal;
     the lead idle while they run.
  3. M3: a task with a planted defect goes back from the reviewer; a clean one passes with
     the gate's output attached; the goal's final review, then a merge Mother Claude verifies.
  4. M4: a role the lead asks for; the needs list; pause and resume; a routine.

**The working agreement.** The commits this plan lists are made one at a time and each green
(Conventional Commits, no attribution lines). Nothing is pushed and nothing is released until
it is asked for; each milestone ends ready for the usual runbook on both computers
(docs/RELEASING.md).

## Not in this plan

- **Ask and wait between roles** (`team_ask`): later, for roles on one computer; a blocked
  task with a question already does this without holding a turn.
- **A session started elsewhere on another computer taking a role**, and **creating a new
  project on another computer**.
- **The gate and the pause on another computer**: there the lead runs the gate as today, and a
  paused team's roles elsewhere get a notice.
- **Roles that manage roles.** With at most 12 roles the lead is enough.
- **A folder in two teams**, or teams linked to each other: one team with several folders
  covers it.
- **Mother Claude merging or pushing for the lead**, and hard budget stops per goal.
- **Claude Code's own agent teams** (experimental, not available in the `-p` sessions we
  run), Managed Agents cloud workers, boards shared between users.

## Progress

One line per commit of the tables above, ticked in the commit that finishes it. A line
that turned into several commits, or was done differently, says so here and under
*Changes to this plan*.

### Milestone 1 — Teams across folders and computers (v0.18.0)

- [x] 1. `feat(teams): declare folder slots in templates and teams`
- [x] 2. `refactor(teams): resolve each role's folder through one helper`
- [x] 3. `feat(teams): start a team across several local folders`
- [x] 4. `refactor(teams): build a role's charter from parts`
- [x] 5. `feat(teams): tell a resumed role what changed in its charter` (the block itself is shown with the fake CLI in commit 6, which makes the first change)
- [x] 6. `feat(teams): team_send between roles on one computer`
- [x] 7. `feat(machines): team_send across computers`
- [x] 8. `feat(machines): run a team role in place on another computer`
- [x] 9. `feat(teams): an owned session takes a role`
- [x] 10. `feat(teams): choose an account per role`
- [x] 11. `feat(teams): create a new project folder for a team`
- [x] 12. `feat(ui): folders, computers and a new project when starting a team`
- [x] 12a. `feat(ui): a template's folders in the editor` (an extra commit for the plan's M1 screens: *Changes to this plan*)
- [x] 13. `refactor(ui): split the team page into roster and board`
- [x] 14. `feat(ui): the team's thread`
- [x] 15. `docs(teams): several folders, in place on another computer, team messages` (TEAMS.md and MACHINES.md grew with commits 3, 6–8 and 14: *Changes to this plan*)
- [x] 15a. `test(teams): an older computer in the remote tests stays older` (an extra commit, from the Windows suite; it fixes tests of M2 and M3 too: *Changes to this plan*)
- [x] 15b. `test(teams): read a role's folder from the answer, not its JSON text` (an extra commit, from the Windows suite: *Changes to this plan*)
- [x] End to end on both computers; released

### Milestone 2 — A board that manages the work (v0.19.0)

- [x] 1. `feat(teams): goals on the board`
- [x] 2. `feat(teams): a goal's plan waits for approval`
- [x] 3. `feat(teams): task dependencies with automatic wake`
- [x] 3a. `fix(teams): a refused task change changes nothing` (an extra commit: *Changes to this plan*)
- [x] 4. `feat(teams): workers propose tasks, the lead accepts`
- [x] 5. `fix(teams): a restarted role takes over only its own task`
- [x] 5a. `test(owned): wait for the earlier run's process before taking it over` (an extra commit: *Changes to this plan*)
- [x] 6. `feat(teams): several roles of one kind`
- [x] 7. `feat(teams): concerns, evidence and needs in results`
- [x] 8. `feat(teams): recorded rulings`
- [x] 9. `fix(scheduler): count each round once and climb the ladder`
- [x] 10. `fix(teams): a session taking a role gets a charter that fits the relay`
- [x] 11. `feat(teams): charters as recipes, packets with the goal and what a task builds on`
- [x] 12. `feat(ui): goals, dependencies, proposals and results on the board`
- [x] 12a. `feat(teams): the built-in templates ask you to approve a goal's plan` (an extra commit: *Changes to this plan*)
- [x] 13. `docs(teams): goals, dependencies, proposals, results` (TEAMS.md grew with commits 1–12a; MCP.md and ROUTING.md needed nothing more: *Changes to this plan*)
- [x] End to end on both computers; released

### Milestone 3 — Review and evidence (v0.20.0)

- [x] 1. `feat(code): a range diff from recorded commits`
- [x] 2. `feat(teams): record where a task's work starts and ends; task_diff`
- [x] 3. `feat(machines): the diff of a role that works in place on another computer`
- [x] 4. `feat(teams): review stages enforced by Mother Claude`
- [x] 5. `feat(teams): a fresh session on a stronger model after repeated send-backs`
- [x] 6. `feat(teams): Mother Claude runs the gate`
- [x] 7. `feat(teams): final review and finishing a goal`
- [x] 8. `feat(mcp): team_playbook returns a step's checklist`
- [x] 9. `feat(teams): the reviewer's recipe; playbooks named in every charter`
- [x] 9a. `feat(machines): a reviewer on a computer without the review tools waits for its update` (an extra commit: *Changes to this plan*)
- [x] 10. `feat(plugin): the playbooks as skills in Mother Claude's own copy`
- [x] 11. `feat(teams): stop a role session whose team tools did not load`
- [x] 12. `feat(teams): a reviewer in Software delivery, and two new built-in templates`
- [x] 13. `feat(ui): reviews, diffs, the gate and finishing`, made as four commits (*Changes to this plan*):
  - [x] 13a. `feat(teams): leave review tasks out of the board's counts`
  - [x] 13b. `feat(ui): a task's review, its diff and the gate on the task sheet`
  - [x] 13c. `feat(ui): a goal's final review and finish step; confirm the gate's command`
  - [x] 13c′. `fix(teams): a goal that is done shows the change it closed with` (an extra commit: *Changes to this plan*)
  - [x] 13d. `feat(ui): review stages, the gate and the finish step in the template editor`
  - [x] 13e. `fix(ui): the gate's own runs apart from the evidence a role reported` (an extra commit: *Changes to this plan*)
- [x] 14. `docs(teams): reviews, the gate, finishing, playbooks` (TEAMS.md and MCP.md grew with commits 1–13e: *Changes to this plan*)
- [x] 14a. `fix(teams): a final verdict keeps the commit its stage read` (an extra commit, from the end-to-end test: *Changes to this plan*)
- [x] End to end on both computers; released

### Milestone 4 — Managing the team (v0.21.0)

- [x] 1. `feat(teams): edit a running team's roles and settings`
- [x] 2. `feat(ui): add, change and remove a role; the team's settings` (the template editor changes a running team: *Changes to this plan*)
- [x] 3. `feat(mcp): team_propose_role asks before a role is added` (the user grants a role unless the team says otherwise: *Changes to this plan*)
- [x] 4. `feat(teams): what needs you` (what the gate and a waiting role count as: *Changes to this plan*)
- [x] 4a. `fix(teams): a team's view goes out again after its board changes` (an extra commit: *Changes to this plan*)
- [x] 4b. `fix(teams): settings that change nothing else confirm the gate's command` (an extra commit: *Changes to this plan*)
- [x] 5. `feat(ui): what needs you, on the Teams page, the menu and the phone` (first on every screen, answered where each lives: *Changes to this plan*)
- [x] 6. `feat(teams): pause a team at a safe moment` + its screen (what waits and what it leaves alone: *Changes to this plan*)
- [x] 7. `feat(teams): routines file tasks on a schedule` + its screen (what a routine files, the missed rule and *File now*: *Changes to this plan*)
- [x] 8. `feat(teams): a team's activity, and cost per goal` + its screen (cost per goal read from the board; what the activity leaves out: *Changes to this plan*)
- [x] 9. `feat(ui): export a template to a file and import one` (the desktop saves through the system's Save dialog; what an import shows and leaves out: *Changes to this plan*)
- [x] 9a. `fix(ui): save the routing report's CSV on the desktop too` (an extra commit: *Changes to this plan*)
- [x] 10. `docs(teams): managing a team`
- [x] End to end on both computers; released

## Changes to this plan

| Date | What changed | Why |
|---|---|---|
| 2026-12-08 | Approved as written. | |
| 2026-12-08 | M1 commit 5 lands the revisions, the block and where the revision is kept, proved on a table of its own; the fake-CLI proof that a resumed role's first message carries the block, once, moves to commit 6. | Nothing in a charter has changed yet, so there is nothing true to tell a resumed role until `team_send` arrives. |
| 2026-12-08 | M1 commit 6: a thread message keeps the roles it has not reached yet (`waiting`) instead of one `delivered_at`. | A message to every role reaches each of them at its own time, and what still waits has to survive a restart role by role. |
| 2026-12-08 | M1 commit 6: the lead's `pending_notices` stay; undelivered thread entries do not replace them. | A board notice is Mother Claude's own line about the board, not something somebody wrote: it does not belong in the thread you read. A role that has messages waiting is wanted by the loop all the same. |
| 2026-12-08 | M1 commit 6: the limit of 30 messages in ten minutes counts roles, not you; a message over 4,000 characters is refused, never cut. | The limit is there to stop two sessions answering each other in a loop. A sender has to know that what it wrote arrived whole. |
| 2026-12-08 | M1 commit 6: a message for a paused session waits with it, and never ends the pause. | A role's message is not someone going on with the session (the rule `session_send` follows). |
| 2026-12-08 | M1 commit 6: the dangerous rule for a role without permission prompts holds at every later delivery too. The thread remembers that a message's sender had no such right (`restricted`), a delivery checks the session again, and what goes into a session carries the right as the composer's messages do (`owned::send_as`, the new `hooks::enqueue_relay_for`). | Checked only when it is sent, a message that waited for a role, or sat queued behind its turn, would run in a session whose mode was switched meanwhile. |
| 2026-12-08 | M1 commit 6: `team_send` to or from a role on another computer is refused, and that role's charter is unchanged, until commit 7. | One computer first, as the commit list has it. |
| 2026-12-08 | M1 commit 6: the guard's denial says "ask the lead (team_send, to: "lead")". | It named `SendMessage`; the charters now name `team_send`. |
| 2026-12-08 | Found while testing, to fix in M2 commit 1 (goals): the brief is sent again with every start of the lead, a resume after an idle stop included (so in v0.17.8 too). | Goal 1 takes the brief's place, which is where it is sent once. |
| 2026-12-08 | M1 commit 7: across computers the dangerous rule needs a grant at each hop besides the sender's right. What a role on another computer writes into a session here that runs without permission prompts needs this computer's *Dangerous* permission for that one; what anybody writes into such a session there needs that computer's for this one. | The plan had only the starter's right and the host's `check_dangerous`. A computer that was not given *Dangerous* must not get text into a session nobody approves for, whoever started the team (the rule every proxied request follows). |
| 2026-12-08 | M1 commit 7: the computer a role runs on checks a message against what its session runs in *now*, takes none while a pause holds the session, and its status tells the lead's computer both (`unprompted`, `paused`). What waits for the role is held here until it can go: a pause, a session that stopped asking, a missing permission, a computer that does not answer. | The rules of commit 6 for a role here, kept across the link; and a message that will be refused should not be sent every few seconds. |
| 2026-12-08 | M1 commit 7: a role on a computer that does not list `teamMessages` is not written to with `team_send` (to one role an error, to every role left out), besides having no tool in its charter. Its conversation is recorded at the first charter revision, so it hears of `team_send` at its first resume after that computer is updated. | An older Mother Claude there does not check a message's sender against a session that stopped asking for approvals since it started. |
| 2026-12-08 | M1 commit 7: `teamMessages` is named on Computers when another computer lacks it ("carry a team's messages", English and Vietnamese) in this commit, not with the screens. | Computers lists what an older computer lacks as soon as the capability exists; without its words the page would show the raw id. |
| 2026-12-08 | M1 commit 7: the guard of a role on another computer points to the lead (`team_send`, to: "lead") when the lead's computer carries team messages; a lead's computer that is older answers the tool there with "update Mother Claude on …". | `team_send` reaches the lead from there now. |
| 2026-12-08 | An extra commit before M1 commit 8, `fix(owned): a path through ".." borrows no folder's trust`: a folder counts as trusted by its path as written only when that path has no `.` or `..` part (the folder it resolves to is still asked), and a session moved from another computer is never placed in a folder named so. | Found by the review of commit 8, and older than it. Trust is inherited from a parent folder by walking the path as it is written, so `<trusted folder>/../other` passed for a folder inside the trusted one: for a session a phone or another computer starts, as for a role in place. |
| 2026-12-08 | M1 commit 8: decision 4 (*Run* and *Drive*) holds by itself for every grant a screen or a route saves: grants are normalized (`Grants::normalized`: running needs driving), so a computer that gave *Run* gave *Drive*. The computer that runs the role still checks `control` at each step, and the docs say *Run* comes with *Drive* rather than ask for two ticks. | Found while testing: `run` without `control` cannot be saved. The check stays for a `machines.json` that says otherwise, which is the only way the tests can reach it. |
| 2026-12-08 | M1 commit 8: the computer that runs a role in place keeps its record in a file of its own (`role-in-place.json`), never in `role.json`. | A Mother Claude from before this mode reads `role.json` and takes the `folder` it names for a worktree it made: reset when the lead's code comes, deleted with the role (`remove_task_tree` deletes the folder whatever it is). After going back to an older version there, removing the role would have deleted a real folder. It now never learns of one. |
| 2026-12-08 | M1 commit 8: `inPlace` also carries the team's other folders on that computer the role may use (`addFolders`), and rides on prepare, begin **and** start. The place is fixed in the role's record at begin; a start that names another one is refused (`409 binding_mismatch`). Begin carries the account, so the folder's trust is checked then too. What that computer refuses names the folder and the computer. | The plan had it on prepare and begin. That computer starts the session from its own record, never from one request, and each folder its session may use is checked as its own is. |
| 2026-12-08 | M1 commit 8: a folder is in one team at a time on the computer it is on, both ways: a team there is not started on a folder another computer's team works in, and a second team here cannot bind it. A role whose folder is on a computer may name only that computer (`422 machine_mismatch`); a session of this computer cannot take it (`409 role_elsewhere`). `422 folder_elsewhere` is gone: `machine_unknown`, `invalid_cwd` (not a path of that computer) and `409 update_needed` take its place, the capability checked when the team starts as well as at each start. | The plan listed that computer's check against its own teams and the roles it runs; the other direction and the cases on the lead's computer follow from the same rule. |
| 2026-12-08 | M1 commit 8: at `task_done` the computer that runs the role reads its folder (`WorkThere`: the folder, the branch, the commit, how many paths are not committed), and the task keeps it as `remote` with `inPlace` — never as the result's branch, and nothing of it from what a model said. The lead's charter gains a line on work that stays on another computer. | The plan said "reports the branch and head as text". A branch of that computer is none here, and the result's branch is what the lead merges. |
| 2026-12-08 | M1 commit 8: the code sync warning is a notice at the role's first start there (prepare answers which folder here is kept the same), not one at every start. | Said once, it is read. |
| 2026-12-08 | M1 commit 8: `teamRolesInPlace` is named on Computers ("run a team's role in a folder of its own", English and Vietnamese); the team page says where such a role works and that a finished task's work stays there; the other computer's Team roles list says that removing such a role leaves its folder. TEAMS.md gains *Several folders* (commit 3's behaviour) and the in-place mode, MACHINES.md the user's view of it, now rather than in commit 15. | As for `teamMessages` in commit 7. A task whose work is elsewhere must not read "0 commits, 0 files", and the sections the code's comments point to should exist. Commit 15 keeps the help topics and MCP.md. |
| 2026-12-08 | Found while testing, left as it is: when a computer takes *Run* back, its roles stop there, and the team page here shows them *can't be reached*, still running, until the permission returns (v0.17.8 too). | A refused request cannot say "stopped": on another path's column the session may still run. A missing permission belongs in M4's *what needs you*. |
| 2026-12-08 | M1 commit 8, after an independent review of it: a folder another computer names for a role in place (its own, and the team's others there) is refused when it has a `.` or `..` part (`422 role_bad_request`; a start that names such a one is `409 binding_mismatch`). | Whether Claude Code was trusted in a folder and which team it is in are asked about the path as it is written. |
| 2026-12-08 | M1 commit 8, after the review: the lead's computer keeps a role's new binding *before* the other computer hears of it, in both modes. A start that fails or waits there after that, or whose answer never arrives, goes on with the same binding: that computer knows one role however often it is tried, the team's removal takes it away whether it ever started, and a session that did start there is found again rather than started a second time. | A binding was kept only once its session had started. A start refused after the binding was made known minted a new one at the next try, and nothing ever removed the earlier ones there. In place each of them kept that computer's folder "in a team" for good; on the lead's code each left a worktree in that computer's data folder (in v0.17.8 too). |
| 2026-12-08 | M1 commit 8, after the review, left as it is: a worktree role resumed after somebody deleted its worktree starts in the folder itself, without `-w` (a role here does the same). | Claude Code keeps a `-p` session's worktree when it exits and resumes into it from the main checkout (*Worktrees* in TEAMS.md), so the worktree is gone only when somebody removed it; a role with path globs is still held to its worktree's paths by the guard. One for the live test. |
| 2026-12-08 | An extra commit after M1 commit 8, `fix(machines): take a removed role away once its computer is back`: a team's removal that cannot reach the computer that runs one of its roles is kept on the team's computer (`machines/work/roles/removals.json`) and asked again, a try a minute for 30 days; the refusals for a folder another computer's team works in say where to remove that role by hand. | Found by the review of commit 8. A removal was one request: a computer that was asleep or off kept the role, and nobody was left to ask again, the team being gone. In place that kept its folder "in a team" for good (on the lead's code, a worktree in its data folder: v0.17.8 too). |
| 2026-12-08 | For M4 commit 1 (edit a running team's roles): moving a role to another computer, or to another folder there, removes its role on the computer it leaves, through the same kept removals. | Today a role's computer and folder cannot change while its team exists, so a replaced binding is always one that computer no longer knows; the edit makes the other case possible. |
| 2026-12-08 | An extra commit before M1 commit 9, `test(teams): wait for the packet in the several-folders test`. | Commit 3's test read the fake CLI's log for a role's packet as soon as its launch line was there. Claude Code takes its first message after it started, so on a busy machine the log did not have it yet (found by a full run with other work going on). |
| 2026-12-08 | M1 commit 9: everything that can refuse is asked before the session is touched, the role's admission included (`409 role_waits`, with the reasons). Beyond the plan's list: the team runs; the session is no conversation of the HTTP API and no sidecar session, holds no role and no work another computer handed over, is not paused, has a conversation, lives on this computer, and runs in the role's folder *itself*, not inside it; no account switch or background work of its own is under way. The dangerous right is also needed when the *session* runs without permission prompts. | The plan had: between turns, the role's folder, the role's account, no worktree, the dangerous right for a prompt-less role. A restart that then cannot start would leave the session stopped, so what the launch would refuse is asked first. Claude Code finds a conversation by the folder it was recorded in, so a session from a subfolder would not be found again. A session put back runs as it ran, which for one without prompts only the dangerous right may launch. |
| 2026-12-08 | M1 commit 9: a take counts only once Claude Code took the role's first message (`owned::took_first_message`, asked by the launch itself for a session that takes a role). When the launch fails, or Claude Code ends before that, the role's slot is put back as it was, the thread's messages that first message carried wait for the role again, and the session is started again as it ran (`switch::resume_as_it_ran`); the answer says how the session stands now. | Found while testing: a first message of ordinary size is written before a Claude Code that ends at startup is gone, so the launch had "started" and the role was bound to a session with no process. A role it could not take must never leave a session stopped, and nothing counts as read by a process that never read it. (An ordinary start of a role still counts its first message as delivered once it is written, as before.) |
| 2026-12-08 | M1 commit 9: the session that takes a role is always resumed (`launcher::launch(…, taken)`), never asked for through the index first; one with no conversation is refused before anything stops (`409 session_empty`). | Found while testing: once its process is stopped the roster no longer lists it, and the index may not know a young conversation yet, so the launcher's usual question — is there a conversation to resume? — answered no, and the role would have started a new conversation beside the session's own. |
| 2026-12-08 | M1 commit 9: the role is claimed first (`starting`), the session stopped, then bound by the launch itself; the launcher's loop leaves a role alone while it is `starting`, running or not. A session started elsewhere claims the role the same way before it is bound (`409 role_taken` while the role starts or is being given to another session). | The plan had "bound, stopped, and resumed". For a moment the session is alive and bound before it is known to run as the role: a task handed to it then would be lost with a take that is put back, and a *Start* at the same moment would start a second session for the role. Giving a role to a session now takes seconds, not an instant: a session started elsewhere bound meanwhile would be written over by the launch, or wiped by its undoing (a *Start* could race it the same way in v0.17.8). |
| 2026-12-08 | M1 commit 9: whoever takes a role — a session Mother Claude runs or one started elsewhere — the tasks the role's earlier session still held go back to the board (`released`, "another session took the role"). | The launcher looks only at what the role's current session holds, so those tasks stayed claimed with nobody to finish them (for a session started elsewhere in v0.17.8 too). |
| 2026-12-08 | M1 commit 9: the role's first message in a session that took it is the whole charter under `[Mother Claude · role]` (`charter::taken`; the slot records `NO_CHARTER_REV` until then), for a session started elsewhere too, which got the bare charter. | A resumed conversation may keep the system prompt it began with (the live test will tell), so the role has to be in the conversation as well; and the session should read that it took a role, not instructions out of nowhere. |
| 2026-12-08 | M1 commit 9: `switch::restart_for_bypass` is rebuilt on the three steps the take uses (`close_for_restart`, `stop_closed`, `resume_as_it_ran`), its refusals word for word as before. | One way to restart a session Mother Claude runs with other settings, and to put it back when that fails. |
| 2026-12-08 | M1 commit 9, after its review: from its close to its resume the session is held as one that switches accounts is (`switch::Restarting`, an entry of the switches' registry that names no account): a message, a continue, an account switch or a pause is refused with `409 session_restarting`, even once its new process runs and has not begun its first turn. The restart for Bypass permissions is held the same way. | Between the stop and the resume nobody held the session: a continue, or a message to a session that ended, would have started a second process on its conversation (the bypass restart had the same gap), and a message written to the new process before it took its first message would be lost with a take that is put back. |
| 2026-12-08 | M1 commit 9, after its review: a role's stop waits for its start or take under way (at most 90 s), then stops the session it brought up; a team with a role still starting cannot be removed (`409 role_starting`); the team's thread holds what is written to a role while its session starts (*its session is starting: it reads this as soon as it runs*). | A *Stop* during a take stopped the role's old session, and the take then left the new one running in a stopped team; a removed team would leave it running as a role nobody manages. A message written to a session that ends before its first turn is never read. A plain start could race a stop the same way before. |
| 2026-12-08 | M1 commit 9, after its review: a take never forks — the session is resumed in place under its own id, the take having stopped its process itself; the role's folder is checked for the team's starter before the stop (`untrusted_cwd`); a take's audit line, device notice and nudge are written where it runs to its end, for a session started elsewhere too, and a take put back after the stop is audited with its error. | A fork would have given the role another session and left the one the user chose stopped. A folder the launch then refused would have meant a needless restart. A caller that went away left a take without its audit line. |
| 2026-12-08 | M1 commit 9, after its review, left as it is: a board notice to a role whose session is starting goes to the new process at once, as for any start, and is lost if that Claude Code ends before its first turn. | Notices only point at the board, which keeps the task; the role's next session reads it with `task_get`. |
| 2026-12-08 | M1 commit 9: the team page lists, per role, the sessions that can take it — by that role's folder, in two groups (*Started elsewhere*, *Run by Mother Claude*) — and asks before one Mother Claude runs is restarted. TEAMS.md (*A session takes a role*), the help topic (English and Vietnamese) and CLAUDE.md change with it. | The list was one for the whole team, by the home folder: wrong since commit 3 for a role in another of the team's folders, and it offered sessions to a role whose folder is on another computer. A restart should not follow from a slip in a list. Commits 12–14 keep the screens they name. |
| 2026-12-08 | M1 commit 10: an account a role names that this computer does not have is `422 unknown_account`, the code every other route answers for it (with `role`), not `account_unknown`; a token account whose token is not here is `409 account_token_missing`, as for the team's. | One name for one refusal across the API. |
| 2026-12-08 | M1 commit 10: the team keeps the account each role's last session ran under (`RoleSlot.account`, written at every launch and take; absent: the team's). A role resumes only under that account; under another it starts a new conversation and goes on from its task or what waits for it in the thread. | The plan said a role whose account changed starts a new conversation; this is how the launcher knows. A conversation lives in its account's config directory, so another account's `--resume` would not find it. |
| 2026-12-08 | M1 commit 10: `router::choose` reads the account the role runs under (`TaskFacts.account`), where it read the project folder's default account. | Found while doing it, in v0.17.8 too: a team started under another account than its folder's default had its model chosen against the wrong account's Opus window, while its admission (`StartRequest.account`) already used the team's. |
| 2026-12-08 | M1 commit 10: for a caller other than the desktop, a role under an account of its own needs its folder trusted by that account as well as by the team's. | A directory account has its own `.claude.json`, so trust is per account; the folder check for the team's account stays as it was. |
| 2026-12-08 | M1 commit 11: a name Windows would change (a trailing dot or space, a device's name) is refused on every system, the answer carries the first commit's id, the branch is the one the user's `init.defaultBranch` names (else `main`), a folder git failed in is taken away again (`422 git_failed`), and a folder inside a config directory or the data folder is `422 folder_not_allowed`. | A project may be kept the same on a Mac and a Windows computer. The plan left the branch, the failure and the refusal's name open; a half-made folder would make the next try `409 folder_exists`. |
| 2026-12-08 | M1 commit 12: a folder of another computer is offered from that computer's known projects (its `/api/projects` through the proxy), not from its roots. | A root is the folder projects live in (`~/dev`), not one a role should work in whole. |
| 2026-12-08 | M1 commit 12: a typed folder, the folder picker and *New project…* are the desktop's; elsewhere the start sheet offers the known projects only. | `POST /api/teams/projects` is `DesktopOnly`, and a start by anybody else needs a folder Claude Code trusts, which the known projects are. |
| 2026-12-08 | M1 commit 12: the team page shows the team's folders, the folder each role works in, the account a role runs under when it is not the team's, and why a role whose folder was left out never starts (with no *Start* or *Take role…* for it). | The plan's team page named a role's folder and computer only; the rest is what the start sheet sets, read back. |
| 2026-12-08 | An extra commit after M1 commit 12, `feat(ui): a template's folders in the editor`. | The plan's M1 screens name the template editor's *Folders* section and a folder per role, which no row of the commit table carried. |
| 2026-12-08 | M1 commit 14: the *Thread* sits between the roles and the board, newest first, five messages and then *Show earlier*; a message's `#task` opens that task's sheet, which lists the thread's messages about it. Without the dangerous right the composer says before sending which roles without permission prompts a message would not reach, and does not send to one such role alone. The answer shows what became of the message in the server's words (delivered, later and why, left out and why). A thread that cannot be read says so in its place, and the team and its board show all the same. | The plan named a panel with a composer. A message's task is where its context is; a refusal known in advance should not cost a request; the server is the one that knows why a role gets a message later. |
| 2026-12-08 | M2 commit 1: the lead hears of each goal once per conversation — the brief (goal 1) in its first message at the team's start, a goal added later from the loop while it runs (queued behind a turn; never while it starts or a pause holds it) or in its first message when it is stopped, which such a goal starts. The team keeps which goals the lead's conversation heard of (`RoleSlot.goalsTold`) and which goal the brief became (`Team.briefGoal`); a new conversation, or a session that takes the lead role, hears of every open goal. A team started before goals gets its brief as a goal, *active*, the first time this version runs it, and the lead hears of it once. A goal the lead set itself is not told back; what you change on a goal it heard of is a board notice. | The fault found in M1: the brief was sent with every start of the lead. A goal is what the lead must not miss, and a text that comes again and again is one it learns to skip. |
| 2026-12-08 | M2 commit 1: cancelling a goal cancels its tasks that had not ended (their holders are told); *done* needs a report and none of its tasks open; a task of a goal that ended opens again only with its goal, or for another; at most 50 goals are open at once and 200 are kept. | Work for a dropped goal would still be handed out. A goal closes with what came of it (M3 adds its rulings). A lead that sets goals in a loop stops at a limit, as for tasks. |
| 2026-12-08 | M2 commit 1: `team_goal` with only an id reads the goal and its tasks; `team_status` lists the goals (the open ones, then the last five that ended) with their tasks counted; `task_list` filters by goal; `task_update` moves a task to another goal (`goalId`, 0 for none: the lead's or yours). The charter's revision 3 tells the lead of `team_goal`; a worker's charter is unchanged. | The plan named the tool's fields. Finding the goals again is what a lead does after a context reset. |
| 2026-12-08 | M2 commit 1: the goal fields that belong to later commits (`asked_at` and `base` with the plan's approval, rulings) come with them: until commit 2 a goal's status is set as the lead or you say. The goal routes are `Authed`, as the task routes, with `GET …/goals/{n}` besides the plan's; a status no goal has is `422 invalid_goal`, never read as planning. | One change per commit. A stored board reads an unknown status as *planning* (an older build's safe side); a request must not. |
| 2026-12-08 | M2 commit 2: `Approvals` has `plan` only; `finish` and `roles` come with the commits that use them (M3 commit 7, M4 commit 3). An approver this version does not know reads as `user`, and fields it does not know are kept. `Wait` has `kind` and `on`; `need` and `askUser` come with commit 7, and a kind a newer version writes is kept as written, its wait with it (that version clears it). | One change per commit. An unknown approver must not let the lead skip an approval meant for you; an unknown wait must not be dropped, or an older build would hand the task out. |
| 2026-12-08 | M2 commit 2: the built-in templates keep the lead's approval until the board's screens can approve (commit 12), when they switch to asking you; until then a team asks you when its start says so (`approvals` on `POST /api/teams`). | Before commit 12 a plan that waits for you could be approved through the API only: a built-in team's work would stand still with nothing on its page to say why. |
| 2026-12-08 | M2 commit 2: when you approve the plans, the lead's *active* asks you on a goal it sets (the goal starts *planning*) or opens again (*planning*) as well as on a planning one; its `task_update` cannot take a task out of every goal (`goalId` 0); a task waits only while nobody holds it, and nobody clears a wait by hand (`409 task_conflict`). Your send-back is `POST …/goals/{n}/send-back {note}` (a note is required; `409 goal_conflict` when no plan waits) and reaches the lead as a board notice with the note. | Each of these would let work start before you saw its plan. The plan named the send-back but not its route; a send-back without a note tells the lead nothing to change. |
| 2026-12-08 | M2 commit 2: the base is kept from a plan's first approval, by the lead or by you (also for a goal you add *active*): the tip of `integration.branch` in the home folder, else the commit that folder has checked out; none outside a git repository. | The final review (M3) needs the commit the work began from even when the lead approves; a plan approved again after it went back to planning must not move it past work already done. |
| 2026-12-08 | M2 commit 2: Mother Claude settles the waits after every change (the task a call changes at once, the rest in the same write) and every team's board once on each pass of the loop, which writes only a board that changed; its own wait changes are never a push. An ask is a push (*Plans*, `GoalPlan`) and a desktop notice. | A board an older version edited (its *blocked* text cleared, a task handed out) is repaired on the next pass. A wait is Mother Claude's own bookkeeping, not something blocked that you must look at. |
| 2026-12-08 | M2 commit 2: charter revision 3 (not released yet) grows rather than a revision 4: the lead's duties say who approves a goal's plan, and how to ask. | No conversation has heard of revision 3 yet; a second block for one unreleased change would only repeat it. |
| 2026-12-08 | M2 commit 3: a `deps` wait also keeps which of the tasks it waits for ended without being done (`Wait.ended`, not in the plan's struct): its text names them, and the lead hears of it once each time one ends (`ChangeKind::Stuck`, from `Board::settle`), not at every pass. | "Told to the lead once" needs the board to remember what it said; a failed task opened again and failed again is news again. |
| 2026-12-08 | M2 commit 3: a dependency counts as done only once accepted (`done`, never `review`); one no longer on the board counts as done; a task has one wait at a time, its goal's plan before its dependencies. | Work built on a task the lead has not accepted may have to be redone. Pruning keeps every task an open one depends on, so a missing one was ended by an older version's pruning, most likely done long ago. |
| 2026-12-08 | M2 commit 3: `task_update`, `task_done` and `PATCH …/tasks/{n}` settle the board in the same write (`mutate_settled`), so a dependent starts at once; the loop still settles every board on each pass. | The plan relied on the change waking the launcher, but the wake comes from the dependent's own change, which only a settle makes. |
| 2026-12-08 | M2 commit 3: the lead's charter names `dependsOn` now (revision 3, still unreleased, grows again), not with commit 11's recipes; `task_list` rows carry `dependsOn`. | A field the lead is not told of is one it does not use; commit 11 writes the recipe around it. |
| 2026-12-08 | An extra commit after M2 commit 3, `fix(teams): a refused task change changes nothing`: a task's update asks everything that may refuse it (the move, the priority, the role, the class, the title, *escalate*) before it changes anything. | Found while writing commit 3, and older than it (v0.17.8 too). A change refused part way kept its first parts on the board: at once in memory, which the tools, the team page and the loop read, and on disk with the next change written. A holder's note sent with a move only the lead makes was kept although the call failed (and kept twice when tried again); a lead's new role sent with *escalate* alone took the task from its holder, the call answering an error. |
| 2026-12-08 | M2 commit 4: a proposal's wait is kept as written until the lead or the user decides: their unblock accepts it (then it waits for its goal's plan or what it depends on, if anything), its end (cancelled, failed) declines it. `task_create` takes `parent` (a worker that holds several tasks names one; the lead's and yours may name any task); a worker that holds none is refused and pointed to the lead; a higher priority asked for becomes the parent's, while a model is refused. | The plan named the wait, its fields and limits, not how a worker that holds several tasks, or none, proposes. A priority cut to the parent's is still the proposal the worker meant; a model it may not choose is not. |
| 2026-12-08 | M2 commit 4: the role that proposed a task hears the answer while it runs (`ChangeKind::Accepted`, `Declined`; a stopped role is not started for it), and the lead hears what you decided. When you approve the plans, the lead accepts a proposal outside every goal only by naming one (`goalId`). | A worker that never hears no proposes the same thing again. A proposal accepted outside every goal would start without your approval of a plan, which the lead's own tasks may not. |
| 2026-12-08 | M2 commit 4: a worker's charter names `task_create` and when to propose (revision 3, still unreleased, grows again: a worker hears of it at its first resume), also a role on another computer whatever its version: a proposal is a board call, done on the lead's computer. | Proposing needs no new argument there, so no capability decides it. |
| 2026-12-08 | M2 commit 5: a resumed conversation handed a task it never held is told its packet, no longer *You were working on this*. | Found while doing it, in v0.17.8 too: the first message read the task after the claim had made it held, so a role resumed for new work read that it had been working on it. |
| 2026-12-08 | Found while doing M2 commit 5, left to commit 6: a task to do that the lead gives to another role between the loop's read and its hand-over (a start, or a session that runs) still goes to the role it was read for (`Board::assign` does not know the role). | Commit 6 makes `assign` take the role, to pin a kind's role on the task; the check comes with it (*two roles, two tasks, never the same one*). |
| 2026-12-08 | An extra commit after M2 commit 5, `test(owned): wait for the earlier run's process before taking it over`. | Not a team's test, but the full suite failed on it about one run in three, which would hide a real failure in any commit's gate. The fake CLI's interpreter execs again after the spawn returns, and the take-over's second read of the process fell in that exec; a process an earlier run left running is long past it, so only the test changes. |
| 2026-12-08 | M2 commit 6: `Board::assign` takes the role it hands the task to and refuses a task for another role or kind; a role that claims a kind's task is pinned on it as an assignment pins it. | It closes the race commit 5 left: a task the lead gave another role between the loop's read and its hand-over is no longer handed out. |
| 2026-12-08 | M2 commit 6: the loop prefers a role of the kind that runs with nothing to do over starting a stopped one, and one pass never hands a task to two roles (nor wants it for two starts). | Two roles reading one board in one pass would both want its first task for the kind; the second would then start for a task it cannot have. |
| 2026-12-08 | M2 commit 6: `task_create` needs a role or a kind, never both (the tool required a role until now); a manager's `kind` gives a task back to the kind, whoever held it letting go; a role of another kind (or of none) that is given a kind's task takes it for itself alone. A kind's task counts in the queue of each of its roles. | The plan said a task may name a kind *instead of* a role. A task for nobody is never handed out, and the lead needs a way to undo a pin as well as to make one. |
| 2026-12-08 | M2 commit 6: the template's checks for a kind: written as an id, no role's id, never on the lead, one folder for every role of the kind, and a warning when two of them would change one checkout at once. The lead's charter lists the kinds (only in a team that has one, so the built-ins' texts are unchanged); a worker's names the others of its kind. | A kind's task is done in the folder of whichever role takes it, and a kind that reads as a role's id would make `task_create`'s answer ambiguous. |
| 2026-12-09 | M2 commit 7: a task's concerns and evidence are kept on its result (`TaskReport.concerns`, `.evidence`), not on the task. | They belong to one report, as the summary and the branch do: a task sent back and finished again replaces them. |
| 2026-12-09 | M2 commit 7: a need is the one wait a task that somebody holds may have (`WaitKind::Need`). It lasts while its question stands (the `blocked` text, which stays the worker's own words) and the task is open; the answer (an unblock) ends it, and so does an older build clearing the text. A task given back keeps it and is handed to nobody until the answer. | The plan's waits were for tasks nobody holds. A need that went with a release would hand a new session a question nobody has answered yet. |
| 2026-12-09 | M2 commit 7: `need` is said by the holder or the lead, with its question in the same change; `askUser` is the lead's alone and needs a question that stands (the holder's, or the lead's own, never a wait of Mother Claude's); access is the user's at once; the user answers by unblocking with a note. | Each refusal says who may and what is missing, as the board's other rules do. |
| 2026-12-09 | M2 commit 7: a task that needs the user's answer is a push of its own, *A task needs your answer* (`PushKind::TaskQuestion`, on the *Questions* setting), and a notice on the dashboard. | A question for the user is not a failure: the *failed* setting already carries a blocked task. |
| 2026-12-09 | M2 commit 7: the capability `teamBoard2` and charter revision 4 come with this commit. A role on a computer that does not list it gets the charter without a need, concerns and evidence, and is recorded at revision 3, so it hears of them at its first resume after that computer's update. Revision 4 rather than growing revision 3 (still unreleased), so such a role is told once. | The model sees that computer's own tool schemas: a charter naming arguments its tools lack would have it call them in vain. |
| 2026-12-09 | M2 commit 7: `teamBoard2` is named on Computers when another computer lacks it ("report what a team's task needs, with concerns and evidence", English and Vietnamese) in this commit, not with the screens. | As for `teamMessages` in M1 commit 7: without its words the page would show the raw id. |
| 2026-12-09 | M2 commit 7: concerns given with `done` make it `doneWithConcerns`, `doneWithConcerns` without concerns is refused, and the lead's own `task_done` with concerns is done. | The lead is the reviewer: its concerns going to review would be a review of itself. |
| 2026-12-09 | An extra commit after M2 commit 7, `test(teams): wait for a role to sit idle before it takes its task back`. | Commit 6's kinds test ticked once after a send-back and asserted the hand-back at once; the loop hands a task only to a session that sits idle, and under the full suite's load the role's turn still ran (once, in commit 8's checks). |
| 2026-12-09 | M2 commit 8: a goal's rulings are listed with its report (`team_goal {id}` gives the lead its goal's; `GET …/decisions?goal=` the goal sheet), never written into the report the lead wrote. | A goal closed again would list them twice in its report, and what the lead wrote stays its own. |
| 2026-12-09 | M2 commit 8: a ruling needs all three parts, is the lead's or the user's (a worker is pointed to what it needs instead), is refused on a goal being set, and the task's or the goal's history keeps it whole (`ruling`) besides the board's list. | A ruling without its why or its cost does not do what it is for; the notices quote the history, which a build from before keeps too. |
| 2026-12-09 | M2 commit 8: the session that holds a task hears a ruling on it, the lead the user's; no push. `GET …/decisions` takes `goal` and `task`; a goal's rulings include those given on its tasks then. | A ruling is a record, not a question for anybody. |
| 2026-12-09 | M2 commit 8: the lead's charter names `ruling` now (revision 4, still unreleased, grows: the lead is never on another computer), not with commit 11's recipes. | An argument no charter names goes unused; commit 11's recipe builds on it. |
| 2026-12-09 | M2 commit 9: a round begins at every assignment and claim, after a release too (a session that ended mid-round), so what that session spent before the release is in no outcome; a task claimed before rounds were kept counts from its first claim. ROUTING.md and TEAMS.md say it with the fix, not in commit 13. | Counting from an earlier start would count twice, in a session that took another task in between, that task's work; a release records no outcome of its own. Docs say what the code does in the commit that changes it. |
| 2026-12-09 | M2 commit 10: a charter too long for one relay goes whole in several (`charter_for_relay` gives the relays): the first carries all that Mother Claude writes — who the role is, how the team works, its duties — and says the role's own instructions follow; those come next, in order, each saying which part it is. Only if Mother Claude's own text outgrew a relay would the whole charter go in parts. | Cutting the charter to one relay would leave the session without instructions its user wrote (a template's may be 20,000 characters, three relays); with the duties first, the first relay alone is enough to work by, and the rest arrives before any task (the relay keeps its order). |
| 2026-12-09 | M2 commit 11: the recipes are revision 4 (still unreleased), which grows again: a resumed lead hears that a goal's plan is written down before its tasks and that acceptance criteria are checks a worker can run; a worker, that its packet is the approved plan and brings what it builds on. `CHARTER_REV` stays 4. A worker on a computer without `teamBoard2` gets the recipe with the reports it had. | One unreleased revision for all of M2's charter changes: a role resumed from v0.18.0 hears them once, in one block. |
| 2026-12-09 | M2 commit 11: `charter::GENERATED_MAX` (6,000 characters) is tested for every built-in role here and in each of the three places on another computer, and for a team of twelve roles with long titles, a note on every step of its flow, kinds and a second folder. To fit it, the lead's flow line and the folders line name roles by id (the roles line pairs each title with its id), and the lead's roles line leaves kinds to its kinds line. The lead's files line says to ask its user (it said "ask the lead"). A lead that changes no files writes its plan in the goal's brief. | The twelve-role lead came to 6,306 with titles repeated in three lines; by id it is 5,700 or so. |
| 2026-12-09 | M2 commit 11: a packet quotes the goal's brief (600 characters) and each result it builds on (400, with its branch) on one line each, as the board has them when it is handed out; task_get has the rest. Every packet says it is the approved plan for the task, whoever wrote it. | A packet also goes through the relay (7,600 bytes) and into a session's first message; what it quotes in full is one call away. |
| 2026-12-09 | The built-in templates switch to asking you in an extra commit right after M2 commit 12, `feat(teams): the built-in templates ask you to approve a goal's plan` (12a). | It changes the server's built-ins, their golden charters and every integration test whose lead approves its own plan: a commit of its own, after the screens that let you approve. |
| 2026-12-09 | M2 commit 12: the task sheet also changes what a task builds on (a field beside its priority and role, sent when it is left), and never offers *Unblock* for a wait only Mother Claude ends (a goal's plan, the tasks it builds on, one of them ended without being done). | The words for a task that cannot start tell you to change what it builds on; without the field only the lead could, and *Unblock* answers `409` for those waits. |
| 2026-12-09 | M2 commit 12: the goal sheet also records your ruling and cancels a goal (its open tasks with it); a goal is not set done from the dashboard. | A ruling is the lead's or yours (commit 8), and cancelling is how you stop work nobody wants any more; done needs the report of what came of it, which is the lead's to write. |
| 2026-12-09 | M2 commit 12: the new task sheet's packet field is *What to do* (it was *Goal*), and the goal a task is for is chosen among the open goals. | A goal is now a thing of the board: two fields called goal on one sheet would read as one. |
| 2026-12-09 | M2 commit 13: TEAMS.md grew with commits 1–12a, each saying what it changed; this commit adds the board's screens, the start sheet's *Each goal's plan* and the editor's *Kind* and approver to it, and the help (en + vi). MCP.md and ROUTING.md are unchanged here: MCP.md sends the team tools to TEAMS.md "Tools", which each commit kept current, and ROUTING.md got the two faults in commit 9. | Docs say what the code does in the commit that changes it, as in M1. |
| 2026-12-09 | M3 commit 1: `head_state` reads a checkout's uncommitted tracked files with `git status` and every clean, smudge and process filter the configuration defines turned off (`-c filter.<name>.clean=` and the rest; a driver's name `-c` cannot carry fails the read). | `git status` runs a file's clean filter once its stat information changed (tested), and the repository's configuration is the role's to change, as for `diff.external`. A file a real filter keeps (Git LFS) may read as changed until git refreshes the index, which the worker's own `git status` does. |
| 2026-12-09 | M3 commit 1: `range_diff` lists at most 1,000 changed files (`filesTotal` counts all) and reads at most 16 MiB of git's patches (`Git::raw_capped` stops git there). Patches that fit are given whole in git's order and the rest are named in `omitted`; only when none fits is the first one cut at a line's end. Asked files must be files the range changed, by either name of a rename, which then shows as the rename. | A generated file can make a patch hundreds of megabytes; a reviewer who asks for one large file gets its start rather than nothing. |
| 2026-12-09 | M3 commit 2: a task's base is kept only in its first round, by the session that holds it (a task first handed out before this build has none and its diff says so); a role elsewhere at the lead's code gets its base at its first result for the task — the role's branch as it was when the role went on from it, else the code it got (`RemoteWork.base`) — and a `task_done` that brought nothing back records nothing. | A base taken in a later round would leave the earlier rounds' commits out of the review, and a role's branch elsewhere carries its tasks one after another. |
| 2026-12-09 | M3 commit 2: only the holder of a task in its own worktree is refused for uncommitted tracked files (`uncommitted`, naming up to 20). A shared checkout, or the lead finishing a worker's task, records them (`dirty`) and the diff says it does not hold them. | Only that session can commit them; in a shared checkout they may be another role's work. |
| 2026-12-09 | M3 commit 2: `task_diff`'s `from: lastReview` comes with commit 4. | Until a verdict records the commit it read, there is no last review to start from. |
| 2026-12-09 | M3 commit 2: while a task is open its diff runs to where its role's checkout is now (`now`); `GET …/goals/{goal}/diff` stands beside the task's; the answer names asked files the range did not change (`notChanged`) and says in `notes` what to keep in mind. | The lead and the task sheet look at work in progress too; the goal's route is the tool's `goal` for the phone; a model reads a sentence better than a flag. |
| 2026-12-09 | M3 commit 2: every role has `task_diff` (thirteen team tools in `--allowedTools`), and the charters name it with commit 9's recipes: the charter drift test leaves it out until then. | Naming it now would change every charter, and its revision, twice in one milestone; the reviewer's recipe is what uses it. |
| 2026-12-09 | M3 commit 2: CLAUDE.md's Teams paragraph says how a task's diff is read. | Not in the plan's list of CLAUDE.md lines, but a rule every later change must keep: nothing a session wrote reaches git as a ref, an id or an option. |
| 2026-12-09 | M3 commit 3: the lead's board keeps a role in place's two commits (`Task.work`), as for every role; its computer reads them — its checkout's HEAD as the task is handed out (its start's answer, `?head=true` on the status a dispatch asks, a claim it relays) and at `task_done` — and answers the diff between two commits it checks itself in that folder (`POST …/{binding}/diff`, with `run` **and** `control`). | One set of rules for when a base is kept (the first round, the session that holds it), the same `work` on every task for the screens, and nothing new kept on that computer. A diff reads the real folder, which is what `control` allows there; the role's other in-place routes check both. |
| 2026-12-09 | M3 commit 3: a worker in place in a worktree of its own is refused uncommitted tracked files at `task_done` by the computer it runs on; that computer now reads the folder with `head_state` (the repository's filters off, tracked files only), so the task's note counts tracked files ("1 tracked file there is not committed"; it counted untracked paths too), and says when the folder is no repository (`RemoteWork.noGit`). | The same rule as a role here, and the same read: a filter the repository names never runs as Mother Claude, and a file git does not track is in no diff. |
| 2026-12-09 | M3 commit 3: no new capability: an older computer answers without a head and without the diff route, and the diff then says what to update (`409 diff_elsewhere`), as does one that can't be reached. | Nothing breaks on either side meanwhile; capabilities stay for what changes a charter (`teamReview`, commit 9). |
| 2026-12-09 | M3 commit 3: a diff read up to the role's checkout as it is now says so in words that fit a finished task too (its end was not recorded). | A done task without a recorded end would otherwise read as "not done". |
| 2026-12-09 | M3 commit 4: the review's `maxRounds`, the review state's `fresh` and `needsRuling`, and the lead's verdict when a ruling is due come with commit 5; "no gate running" before a review task opens comes with commit 6; `task_review`'s `goal` comes with commit 7. | One commit, one behaviour: each lands with the code that reads it. |
| 2026-12-09 | M3 commit 4: you give a verdict at the lead's stage as well as at yours; at a role's or a kind's stage you accept the task outright (`done`, which ends its open review task) or send it back (`todo`), never a verdict for the reviewer. `task_review` (and the route) also takes the lead's or your verdict on a team without stages, kept with no stage and round 0; that path's notices are as they were. | The lead's stage stands for you too, as accepting a task always has; a verdict on a team without stages costs nothing and keeps the findings on the board. |
| 2026-12-09 | M3 commit 4: an approval is refused with a spec that is `missing` or `extra`, besides a critical finding; findings and `cannotVerify` items are bounded (30, 10) and a finding's line is kept only with its file. | An approval says the work does what its packet asks. |
| 2026-12-09 | M3 commit 4: a task sent back resumes, done again, at the stage that sent it back, a round on; one reopened after it was done goes through every stage again. A round counts reviews (1 for the first, one more each time the task comes back to review), so a send-back's outcome and the verdict carry the round it happened in. | Superpowers' loop: what an earlier stage approved stands. A round that counts reviews reads the same in a verdict, a notice and an outcome. |
| 2026-12-09 | M3 commit 4: a task no stage takes (its class) is reviewed as `integration.review` says, and the lead's own tasks go through no stage. The lead reviews wherever a stage would land on the role that did the work, on a kind with no other role that can run, or on a role that cannot run (its folder left out). | Every task still has a reviewer who did not do it, and none waits for a reviewer that cannot start. |
| 2026-12-09 | M3 commit 4: with stages the lead's `done` is its approval at its own last stage (kept as a verdict) and refused elsewhere, also on a task a worker still holds. | A worker's task reaches done only through its stages, or through you. |
| 2026-12-09 | M3 commit 4: a review task is Mother Claude's: `task_done` is refused on it, its role, kind, class, goal and what it depends on can't be changed, nobody sets it done or failed by hand; cancelled, the loop opens a new one, and `Board::settle` cancels one whose task no longer waits for it. | Its verdict is the only way it ends as done, and the stage it stands for never loses its reviewer. |
| 2026-12-09 | M3 commit 4: for a role on another computer at the lead's code, a review task waits up to ten minutes for work still on its way (`RemoteWork.pending`, set when the landing outlasts `task_done`), then opens on what is here. | The plan's "a landed tip" would wait forever for a landing that failed. |
| 2026-12-09 | M3 commit 4: "a role whose task is in review gets no new task" holds only with stages and never for a review task, which it may still take; the role's own `task_claim` of another task is refused too. | Without stages the lead reviews as before and its roles go on; a reviewer that waits for its own verdict is the loop's other reviewer. |
| 2026-12-09 | M3 commit 4: `task_review` takes a `summary`; a verdict keeps its round and the commit its task's work was at, and `task_diff`'s `from: lastReview` lands here. `TaskRow` gains `reviewOf` and `stage`. | A notice and the board need the verdict in a sentence; a later round's reviewer reads only what changed since; the board's list shows the stage. |
| 2026-12-09 | M3 commit 4: the lead hears of a review step only where it acts (its own stage, a task approved and done, what you rule): a task at a role's, a kind's or your stage, and a send-back, reach it only while it runs, never starting it. The phone's *ready for review* is for the lead's stage and yours, and a review task's own start and end are no notice and no push. | A stopped lead would otherwise be started for every step the loop takes by itself. |
| 2026-12-09 | M3 commit 4: the charters do not name `task_review` yet (fourteen team tools in `--allowedTools`): a review task's packet and the lead's notice say how to give a verdict, and commit 9's recipes name it with `task_diff`. CLAUDE.md's Teams paragraph says how review stages hold. | As for `task_diff`: one charter revision for the milestone. The rule that the reviewer is never the executor must outlive every later change. |
| 2026-12-09 | M3 commit 5: rounds count reviews (commit 4), so a send-back in round `maxRounds` or the one after goes to a new session, and one after those waits for the ruling: by default the role's conversation answers two send-backs, new sessions the next two. `maxRounds` is 1 to 9, a warning without stages. | "After three rounds a fresh session takes it" read with the round commit 4 defined. Superpowers resumes three times before its fresh dispatches, one round more; a template that wants that writes `maxRounds: 4`. |
| 2026-12-09 | M3 commit 5: the new session's step is not `escalations += 1` at the send-back: when it starts, the task's escalations become one step above what the router would give it then (its own, or the steps its failed gates earned). | Since M2 commit 9 every two send-backs climb the ladder by themselves, so one more on the task's own count would often be the step the role's conversation already ran at — not a stronger model. |
| 2026-12-09 | M3 commit 5: that send-back is recorded as a failed gate, as every send-back, never as an `escalated` outcome, and the new session's start records nothing. | An escalated outcome counts no failed gate, so the ladder would lose one; a start ends no round. |
| 2026-12-09 | M3 commit 5: a ruling due keeps the task in review at the stage that sent it back, the lead its reviewer (`needsRuling`), with no review task; the reviewer's changes stay as its verdict. The lead's verdict then carries a ruling: approve goes on to the next stage (or done), changes back to the session the role has — no new one; so does the lead's own changes past those rounds, and its `done` at the last stage. Your verdict may carry one, never must. | One state the board already has (a stage the lead gives) and nothing new to hand out. A ruling is the lead's record of a decision it took instead of the loop; you decide outright, as accepting a task always could. |
| 2026-12-09 | M3 commit 5: the loop stops the role's session only between turns with nothing held, then starts the new one in the same folder or worktree; a role on another computer the same way through its link (`resume: null`). Its own `task_claim` of the task is refused meanwhile; given to another role, the task goes to that role as any task does; a foreign session in the role goes on with it. | Never a turn cut off for it, and nothing for the old conversation to take back. Another role's conversation never held the task, and Mother Claude cannot start a session for a foreign one. |
| 2026-12-09 | M3 commit 6: a gate's run is the task's (`Task.gate`, a `GateRun`), not the review state's, and a role is held by the board (`Board::gating`: a task of its role whose gate waits or runs), not by `RoleRuntime.gating`. | A team without stages has no review state and runs the gate too; the board outlives a restart, so the run a restart cut and the role it holds read one state. |
| 2026-12-09 | M3 commit 6: without stages, the `maxRounds`th failure in a row (3 by default) stays in review for the lead (`GateRun.failedBefore`), who sends the task back, accepts it or cancels it; a run cancelled or one that could not run neither ends a row nor adds to it. `maxRounds` without stages is a warning only when no gate of Mother Claude's counts it. | The plan bounded the review's rounds only: without stages a gate the role cannot make pass would send the task back for ever, each time a turn of its session. |
| 2026-12-09 | M3 commit 6: on a team that does not review, the gate stands between `task_done` and done: a pass ends the task (`then_done`). | The plan's "a pass opens the review" would leave such a team's gate unrun. |
| 2026-12-09 | M3 commit 6: Mother Claude runs a team's gate when its template says so (`integration.gateRunner: auto`, a duplicate of a built-in); `integration.gateMinutes` (1 to 240, 30 by default) is the template's too. A switch for one team without changing its template is for the screens (commit 13) or M4's settings. | The start confirms the template's command either way. A suite may need more than 30 minutes, and a stuck one should end sooner. |
| 2026-12-09 | M3 commit 6: the gate's command is judged by `pending::sensitive_command` (as a command run on another computer is), not `classify_dangerous` (which judges a tool call): refused at start and resume (`422 gate_dangerous`), and never run. | A gate is a command line: the same words get the same verdict wherever Mother Claude runs one. |
| 2026-12-09 | M3 commit 6: `GET …/tasks/{task}/gate` (the last run and a page of its log) is added to the plan's `POST` and `DELETE`; the log keeps a task's last three runs. | The board keeps only the end of what a run printed; the task sheet (commit 13) shows the rest. |
| 2026-12-09 | M3 commit 6: stopping a team cuts the run of its gate (it waits for its turn) and starts none of its gates until the team is resumed, with its command confirmed again. | A stopped team's sessions are stopped: a run would report to nobody, and the resume is where the command is confirmed. |
| 2026-12-09 | M3 commit 7: a goal gets a final review in a team that reviews: its stages, `integration.review` (the default, so a team started before this one gets the lead's stage) or `approvals.finish: user`. It opens once the goal's tasks have ended, one of them done, and the lead's `done` waits for it (you may close a goal whatever it says). A goal none of whose tasks is done closes with its report alone: no final review, no finish step, no `finish`. A team that reviews nothing closes its goals as before. | The plan named no rule for a team without stages, and `integration.review` already means the lead reviews. A goal with nothing done changed nothing: there is nothing to review or finish, and "nothing was needed" is a way to be done. |
| 2026-12-09 | M3 commit 7: the final review's stages are the template's review stages, each on the whole change whatever classes it takes for a task, else the lead's; then yours last with `approvals.finish: user`. A stage of yours among the template's gives way to that last one (`ReviewRule::final_stages`). | A goal's change holds every class, and two verdicts from you on one change would only repeat each other. |
| 2026-12-09 | M3 commit 7: rounds count as for a task (commit 4). The stage that asked for changes reads the fixes a round on; the next stage keeps the round; work that ends after the approval sends the change through every stage again. Work that starts in the goal during its final review holds it, and its open review task is cancelled. A role's or kind's second request for changes waits for the lead's ruling (`FINAL_FIX_ROUNDS`), and the lead's own second request carries one. | "A second time, the lead rules" read with commit 4's rounds. A verdict is on a change; one that moved under it says nothing. |
| 2026-12-09 | M3 commit 7: you give a verdict at any stage of a goal's final review, including approving a change a stage asked changes for, as it is. Once changes were asked for, the lead may rule that no fix is needed (its approval, with a ruling), except for changes you asked for. | The goal is yours, as a task is (commit 4); what you asked for is not the lead's to overrule. A reviewer that asks for something the lead knows is out of scope should not stall the goal. |
| 2026-12-09 | M3 commit 7: a final review's review task names its goal (`Task.reviewOfGoal`), not a task (`reviewOf`). `Task::is_review` covers both, so either kind is out of its goal's counts, never taken by a role that did the work, and ended only by its verdict. Its packet gives the goal, its plan, its tasks with their reports (30 at most) and the verdicts so far. | The review is the goal's; every rule a review task follows holds for it. |
| 2026-12-09 | M3 commit 7: "the strongest model" is one step up the policy's ladder from a task's review (`FINAL_REVIEW_STEP`: Opus at `xhigh` by default), chosen through `router::choose` as every start. | The router stays the one place a model is chosen, and your policy's ladder decides what stronger means. |
| 2026-12-09 | M3 commit 7: `task_review` takes `goal` or the review task's `id`. Your verdict is `POST /api/teams/{id}/goals/{goal}/review`, and the task route takes a final review task's id too. | The goal's sheet gives the verdict; the task route stays true to every review task. |
| 2026-12-09 | M3 commit 7: a goal keeps how it closed (`Goal.finish`): the step, the approved commit, the target and its tip, whether Mother Claude found it merged, the pull request and who closed it. It is kept when you close it too, and dropped when the goal is opened again. A merge is checked in the home folder against the commit the final review approved, else the team branch's tip; when git cannot answer, the lead's `done` is refused and you close the goal. | The plan's data had `Goal += review` only. The sheet and the report need what was checked, not only what was said, and a merge Mother Claude could not check is not one it found. |
| 2026-12-09 | M3 commit 7: the report stays as the lead wrote it. The goal's rulings (on it and on its tasks) stay on the board, listed in `team_goal`'s answer when it closes, instead of being appended to the report. | The board already keeps them by goal (M2 commit 8), and two copies of a ruling would drift. |
| 2026-12-09 | M3 commit 7: your stage is a desktop notice and a push (*A goal waits for your final review*) under the push settings' *Plans* switch. | It is the plan approval's twin: one switch for what a goal waits for from you. |
| 2026-12-09 | M3 commit 7: the built-in templates keep the lead's final verdict and the `keep` step until commit 12, which changes them. There, the ones that ask you to approve a plan ask you for the final review too (decision 5). | One commit, one behaviour: commit 12 is where the built-ins change. |
| 2026-12-09 | M3 commit 7: the charters do not change. The lead hears of a final review, its fixes, a ruling and the finish step in notices and in the goals its opening message lists, each with the call to make. `delegation::plan_rule` and `board::PlanRule` become `goal_rule` and `GoalRule`, which carry the final review and the finish step too. | One charter revision for the milestone, as for `task_diff` and `task_review`; commit 9's recipes name the final review. |
| 2026-12-09 | M3 commit 8: the four texts live in `src-tauri/assets/playbooks/` and `orchestration/playbook.rs` embeds them (`include_str!`). | Markdown files are read and reviewed as what they are, and commit 10's skills are written from the same texts. |
| 2026-12-09 | M3 commit 8: `team_playbook` answers in text alone, and a role on another computer reads its own computer's playbook without a call to the lead's board. A text answer that reaches the lead's board anyway travels as a string. | A client may give the model only a structured answer, and a checklist read as escaped JSON reads worse. A playbook needs no board, and it works while the lead's computer is out of reach. |
| 2026-12-09 | M3 commit 8: the charters do not name `team_playbook` yet (fifteen team tools in `--allowedTools`); commit 9's recipes name it with the skills. | One charter revision for the milestone, as for `task_diff` and `task_review`. |
| 2026-12-09 | M3 commit 9: a computer lists `teamReview` when the team tools it serves review (`task_diff`, `task_review`, `team_playbook`). A role there without it gets a charter that names none of them (revision 4) and hears of them once it does. `teamBoard2` joins `versions::NAMED` too, so the *skew* line names both. That a reviewer on such a computer waits for its update is commit 9a, a commit of its own. | The plan names `teamReview` among the capabilities but in no commit. `teamBoard2` was left out of the names in M2 commit 7. |
| 2026-12-09 | M3 commit 9: the lead's recipe is five steps, each naming the checklist to read first; how a step is done well is in the playbook, no longer in the charter, and the flow line no longer repeats `dependsOn` (step 2 says it). The worst case of the budget is a team of twelve with four review stages, a gate Mother Claude runs and a pull request: 5,832 characters of 6,000. | The review and finish steps take the room, and the playbooks are where the how goes. |
| 2026-12-09 | M3 commit 9: the lead gives every verdict with `task_review`, also in a team without stages. Its charter names a merge of a task's work only when work comes to it as a branch (a worker in a worktree of its own here, or on the lead's code elsewhere). | Without stages the lead's `review → done` is still accepted (M3 commit 4), but one tool for every verdict is less to learn, and it records the verdict. A team whose roles all work in the home folder has nothing to merge. |
| 2026-12-09 | M3 commit 9: the reviewer's recipe goes to the roles a review stage names, by id or kind; the others hear nothing of reviews but a send-back. | A role that never gets a review task needs no recipe for one, and the budget is tight. |
| 2026-12-09 | M3 commit 9: the charters name the playbooks through `team_playbook` alone; commit 10 adds the skills to the same revision (5), as no release comes between them. | One charter revision for the milestone. |
| 2026-12-09 | M3 commit 9: a worker in a worktree of its own is told to commit before `task_done` (which refuses uncommitted tracked files, M3 commit 2), then to read its change as its reviewer will (`task_diff`); a task sent back, to check each finding against the code. The task playbook's order changes to match (run, commit, read the diff). | `task_diff` reads commits, so the order matters, and the send-back is the worker's half of the review loop. |
| 2026-12-09 | M3 commit 9a (added): a review is never handed to a role on a computer that does not list `teamReview`. Another role of its kind takes it (the loop puts such a role after the others, and gives it a review only after every other task); else the role waits, stopped, with *Update Mother Claude on <computer>: it does not review a team's work yet* as the reason, and starts with the review once that computer lists it. The push a waiting role sends says *A role waits to start*, no longer *for capacity*. | The plan's rule for older computers ("what a role cannot do without makes it wait") needed a place in the dispatch; its review tools are what the role cannot do without. A wait for an update is not one for capacity. |
| 2026-12-09 | M3 commit 10: the skills are written from the playbook texts whenever owned sessions' copy is written (`Step::skill_file`: a frontmatter with the name and when it is for, then the checklist), not kept as files under `assets/claude-plugin/mother-claude/skills/`. A skill an earlier version wrote that is gone now is taken away, and the skills go when the MCP setting is turned off. | One text for the tool and the skill; `assets/claude-plugin/` is the installed plugin's, which gets no skills. |
| 2026-12-09 | M3 commit 10: `PLUGIN_VERSION` stays `+mcp.1`. | The installed plugin's layout does not change, and owned sessions' copy is read in place at each start: a bump would call every install outdated with nothing new in it. The app's version in it changes with the release anyway. |
| 2026-12-09 | M3 commit 10: the charters name the skill first and the tool after it ("the skill mother-claude:team-task, else team_playbook {"step": "task"}"), still revision 5. The largest generated charter is 5,905 characters (the twelve-role lead). | A session started elsewhere that took a role has the installed plugin, which has no skills. |
| 2026-12-09 | M3 commit 10: the live check that a skill loads without a card is in `tests/mcp.rs`, beside the plugin's own live test, whose server and plugin folder it shares. It is ignored and has not run: it is asked before it runs. | The plan put it in `tests/teams_live.rs`; it needs the plugin, not a team. |
| 2026-12-10 | M3 commit 11: the check is made where `system/init` is read (`claude::control`), for a role session given the plugin inline; the stop is kept by session (`StoppedAtStart`), and the role waits 30 minutes before Mother Claude starts it again (`launcher::PLUGIN_RETRY_MS`; a start by hand tries at once), what it held back on the board. A role on another computer waits there the same 30 minutes (its start refused with the reason). | Each try is a Claude Code start and the first turn's first call; what stopped it (bare mode, a policy) most likely still holds. The bind comes after the spawn, so the launcher's pass reads the note once the session is gone, never racing the start's own bookkeeping. |
| 2026-12-10 | M3 commit 11 also: a role on this computer waits while Mother Claude's tools are off (its reason on the team page) and a session cannot take a role then (`409 tools_off`), as a computer whose tools are off already refused a role there (`tools_off`). | Without the tools a role's session could not reach its board at all; before, it started anyway. |
| 2026-12-10 | M3 commit 12: the built-ins' reviewer stage takes the classes `implement`, `test`, `fix` and `other`, and a stage that names `other` now also takes a task without a class (`Stage::covers`). The scout's search, summary and classification tasks go to the lead's stage alone. | The keyword classifier leaves many titles without a class ("Login form"): a stage for code work alone would let them past the reviewer, and the router already treats them as `other`. The plan's cost note wants a reviewer only where work deserves it. |
| 2026-12-10 | M3 commit 12: the reviewer runs on Opus at high effort, the strongest model the built-ins use (the lead's, and the default policy's for review tasks), not Fable; a unit test checks that no stage's reviewer is a weaker model or less effort than the roles whose work it takes. | Opus at high effort is what the default routing policy gives every review task, and above every worker of the built-ins; a template of yours may name Fable for its reviewer. |
| 2026-12-10 | M3 commit 12: the built-ins keep the lead's final review (`approvals.finish`); they ask you for it from commit 13, whose goal sheet can take your verdict. | As with plans in M2 commit 2: until then a goal waiting for your verdict would stand still with nothing on its page to say why. |
| 2026-12-10 | M3 commit 12: Spec-driven delivery has no flow (its implementers share one queue; its stages say how work moves on), and Several projects names a required `api` folder and an optional `library` one, a worker in a worktree in each and no gate. A template of yours whose id a built-in took goes on under the first free `<id>-2`, `<id>-3`…, written to its new file and the old one removed. | The projects' commands differ, so the lead runs each project's checks. Renaming the file once keeps its name and its id the same at the next start. |
| 2026-12-10 | M3 commit 13 is made as four: review tasks leave the board's counts on the server (13a), so the Teams list and `team_status` agree with the board, which shows a review under its task; the task sheet's review, diff and gate (13b); the goal sheet's final review, diff and finish step, the start sheet's choice of who gives the final verdict and the gate's confirmation, the built-ins then asking you for a goal's final review (13c); review stages, the gate and the finish step in the template editor (13d). | One commit would change three screens, the mock and the server's counts at once; each part is reviewed and tested on its own, and the built-ins ask you for the final review only once the goal sheet can take your verdict. |
| 2026-12-10 | M3 commit 13c′ (added): a done goal's diff (`task_diff {"goal": N}`, `GET …/goals/{n}/diff`) ends where its work ended when it closed (`Finished::commit`: the commit its final review approved, else the branch's tip then), with a note saying so, instead of the tip of the team's branch now. | The goal sheet shows a finished goal's change from 13c on, and the team's branch goes on with its later goals: their work would read as this goal's. |
| 2026-12-10 | M3 commit 13d: the warning about a worker in a shared checkout is the server's (`validate_stages`: with stages, each worker that writes with no worktree of its own and not on another computer), so the editor shows it through *Check* on the role it names; the gate runner's warning (commit 6) now leaves read-only roles out. Review stages are a **Review** node of their own between the roles and Merge, drawn only while a template has some. | A warning the server gives reaches the editor, the start sheet and a template saved as a file alike; a role that changes nothing has no diff to blur and no work a gate could fail on. A node of its own keeps the stages' order readable, which edges into Merge would not, and a template without stages looks as it did. |
| 2026-12-10 | M3 commit 13e (added): a task's sheet lists the gate runs Mother Claude made itself (`Evidence.verified`) under *Evidence, run by Mother Claude*, apart from *Evidence, as the role reported it*; the dev mock adds a pass to the evidence as the server does. | Found while writing commit 14's help: since commit 6 a pass is verified evidence on the task, and the sheet showed it as the role's claim — the plan has a role's evidence shown as its claim and only the gate's own run as verified. |
| 2026-12-10 | M3 commit 14: TEAMS.md and MCP.md grew with the commits that changed the behaviour (the diff, review stages, the gate, finishing a goal, the playbooks, the tools); this one adds Help's reviews, your verdict, the gate and a goal's final review and finish (English and Vietnamese), PERMISSIONS.md's *Teams* (what a team does without a permission, and the finish step through the one door), and in TEAMS.md's limits what an older build does with the board: it keeps goals and verdicts but drops a result's concerns and evidence. | Each behaviour was documented in the commit that made it; what was left is what a person reads (Help), what the permissions do not cover, and going back to 0.17, checked against its board types (a catch-all on the board and on a task, none on a result). |
| 2026-12-10 | M4 commit 1: `409 role_busy` for a live session or work under way holds for removing a role and for changing where it works (its folder, worktree, computer or account), not for every change. A role whose session runs takes the rest at its next start, its paths at once (the guard reads them at each call); one whose place changes starts a new conversation, as an account change did in M1. Removing the last role of a kind waits while tasks or stages name the kind, and the merge (`integration.mergeBy`) names a role as review stages and the flow do. | A model, a charter or a budget is fixed when a session starts, so changing them under a running session harms nothing and blocks nobody; a session's place is what it works in, so it moves only once nothing runs or waits there. |
| 2026-12-10 | M4 commit 1: the settings a running team changes are `approvals`, `review`, `flow`, `idleStopMinutes` and, of `integration`, everything but the team's branch (`422 invalid_settings`). The dangerous right is also needed for a gate Mother Claude runs whose command changed, confirmed again (`409 confirm_command`, `acceptCommand`), and an editor who becomes the starter from a device must be able to start the team's roles on this computer itself (a trusted folder). | A goal's base and its final review are read on the team's branch. Another command is code nobody approved; a starter's rights are what the later launches run with, so a device must not hand the team a right to start where it could not. |
| 2026-12-10 | M4 commit 1: a conversation whose charter changed is told the whole of it at its next resume (`RoleSlot.charter_changed`, a `[Mother Claude · role changed]` block in place of the update block), and a lead that runs hears of an edit that changes its charter at once. An edit and a start are made under one lock (`Teams::edit`, `Teams::claim_start`): a start that read the team before an edit is refused once and starts as the team is now (`409 team_changed` for a session taking a role). | The update block says what changed in how teams work, not in this team; a resumed conversation keeps the charter it began with. Without one lock, a role could start with the charter before an edit and never hear of it. |
| 2026-12-10 | M4 commit 1 adds `GET /api/teams/{id}/template`, the template as the team runs it. | The team's view carries no charters, paths or stages, and an edit is a merge patch on them: the screens (commit 2) need to read what they change. |
| 2026-12-10 | M4 commit 2: a running team is changed in the template editor, not in a role sheet and a settings sheet: its sheet opens in a `team` mode (*Change the team* on the team page, or a role card's edit button, that role shown first) on `GET …/template`, and *Save changes* sends what differs as the server's calls, in the order it takes them — roles added, roles changed, the settings, roles removed — each change a merge patch. A running team's name, description, folders, branch and role ids stay as they are (shown read-only, with why), the lead stays the lead, the JSON tab only shows the template, and where the roles sit on the canvas is not kept. A role's account is chosen in its panel while a team runs, on a computer with more than one account. A refusal stops the save where it is; what was made is read back first, so the next save sends only what is left. | One editor shows the roles, their handoffs, the review stages and the merge together, as the team was started from them, so a change that touches several (a role and the stage that names it) is made and checked at once, and the order lets a stage or handoff go before the role it names. The settings a running team changes are the server's (commit 1): a layout is none of them. |
| 2026-12-10 | M4 commit 3: a role the lead asks for is yours to grant unless the team says otherwise (`approvals.roles`: `user` when absent, `lead` adds it at once), and the built-ins need not say it. | The plan had the lead's choice as the default, as for plans and final reviews; a role is a new session with its own charter and files it may change, which a team started before this release never agreed to. Absent is the safe direction for a team that knows nothing of it. |
| 2026-12-10 | M4 commit 3: `team_propose_role` takes the role as a template names one, beyond the plan's `{id, title, kind?, description, charter, paths, why}`: also `readOnly`, `worktree`, `folder` and `addFolders` (the team's folders), `model`, `effort`, `permissionMode` (`default`, `acceptEdits`, `plan`) and `classes`. It refuses `machine`, `account`, `addDirs` and `budgetUsd` by name, with what to do instead; `paths` is required unless the role is read-only. | A role that may not choose where it works or how much it may change would be granted, then changed by hand at once; what stays the user's (where it runs, the account, folders beyond the team's, money, no prompts) is refused with a reason a model can act on rather than dropped. A writer with no paths could change anything. |
| 2026-12-10 | M4 commit 3: the requests a lead keeps waiting count with the roles toward a team's twelve (`409 roles_full`), each role id is asked once at a time (`409 request_open`), and a team keeps its open requests and the 20 newest answers (`Team.role_requests`). `GET /api/teams/{id}/role-requests` lists them; the team's view carries the open ones (`roleRequests`), and `team_status` shows them to the lead. | Three granted requests must not take a team past twelve; asking twice for one role would only add a card to answer. The answers stay readable for a while, and the lead needs to see what still waits before it asks again. |
| 2026-12-10 | M4 commit 3: the lead hears the answer as a `[Mother Claude · team]` message, with the reason you gave, at once or at its next start, not as a note on the board; a role added at once is a desktop notice. The push for a request that waits (`PushKind::RoleRequest`, *The lead asks for a role*, under the *Plans* notifications) comes with this commit rather than commit 4, and so does the audit (`team.role.request`, `team.role.add` with the `request`, `team.role.decline`). | A request is no task, so the board has no place for its answer; the lead's thread of notices does. The push is the one way a waiting request reaches a phone before commit 5's screens. |
| 2026-12-10 | M4 commit 3: the lead's charter names `team_propose_role` in its roster line, with who decides (revision 6: the lead of a running team hears of the tool once). The largest generated charter is 5,974 characters (the twelve-role lead). | A bullet of its own took the twelve-role lead past the 6,000-character budget. |
| 2026-12-10 | M4 commit 3: a request is answered through the route until commit 5 puts it on the team's page (*Needs you*); the notice already says where it will be answered. | Commit 5 is the commit for these screens, and nothing is released between them. |
| 2026-12-10 | M4 commit 4: what needs you is computed for a running team only (a stopped one needs nothing), from: a plan the lead asked you to approve, a task at a review stage of yours past its gate, a goal's final review at your stage, an open role request, a question passed on to you or for access, a role that has waited 10 minutes or more to start (as its push), a role that could not start and does not run, the gate (a command that is not the one confirmed, or the last run on an open task that could not start), and a project's or a role session's budget spent (`budget::states` at `over`, where it applies). Each need names its goal, task, role or request; `since` is left out where nothing records it (a failure, the gate's command, a budget), and those sort last. | The plan's "a gate command to confirm" is not a state a running team reaches by itself (a start, a resume and every change confirm it): kept as a check, it has a reachable twin in a run that could not start, which goes on to review unverified and is worth your eyes. A role's wait is often a minute's: the push's 10 minutes keep the list for what lasts. |
| 2026-12-10 | M4 commit 4: two new pushes, *A role could not start* (`PushKind::RoleFailed`, once for each new error: a start here or on another computer, or a session stopped because its tools did not load) and *The gate could not run* (`PushKind::GateError`, a cancel being somebody's doing); the other kinds already had theirs (and the budget its alerts). | The plan has a push for each kind; a role failing every minute would otherwise push every minute. |
| 2026-12-10 | M4 commit 4: the route test sets the rarer states directly (a goal's final review opened, a role's wait and error, a gate whose confirmation is gone, a day's spend) and makes the others through the tools and routes; each kind's rules have their unit tests in `orchestration::needs`. The menu's badge is commit 5's. | A final review needs a goal's work done and reviewed first, and a budget a day of spend: the route and the frame are what this commit adds, and what makes each state is tested where it is made. |
| 2026-12-10 | M4 commit 4a (added): a change to a team's board (a task's or a goal's) marks the team, and the launcher's next pass sends its view again (`Teams::view_changed`, `views_to_send`), once for all the changes since its last pass. | The view's counts and what needs you are computed from the board, while a task or goal change sent only its own frame: a list on the team page or in the menu would have kept a question already answered, or missed a new one, until something else sent the team again. |
| 2026-12-10 | M4 commit 4b (added): a settings change that changes nothing else (`PATCH …/settings {}`) confirms the gate's command as it is when the gate Mother Claude runs is not the one confirmed for the team (`409 confirm_command`, then `acceptCommand`), with the dangerous right as any confirmation. | What needs you says to confirm the command, and the settings route returned the team unchanged when nothing changed: the only way left was to stop the team and resume it. |
| 2026-12-10 | M4 commit 5: *Needs you* comes first on the Teams page and on a team's page on every screen, not only on the phone; the phone's Teams tab carries the count as the menu's Teams item does, and each team's card on the Teams page counts its own (*2 need you*). | It is what waits for you, on a wide screen as on a phone, and on the phone the tab bar is the menu. |
| 2026-12-10 | M4 commit 5: each line is answered where its state lives: on the team page in place (the goal's sheet for a plan or a final review, the task's for a review or a question, a role request's own sheet, *Start it again* for a role that could not start, the gate's command confirmed through commit 4b's settings or the gate given back to the lead); on the Teams page through links that open the same sheets (a team's address takes `?goal=`, `?task=`, `?request=`); a role that waits and a budget go to *Capacity*. | A list across teams helps only when each line takes you to its answer: the sheets already answer each kind, and links let another page open them. |
| 2026-12-10 | M4 commit 5: the template editor sets who grants a role the lead asks for (`approvals.roles`), beside who approves a plan and a goal's finish. | Commit 3 made it the team's own setting; without it in the editor only the template's JSON changed it. |
| 2026-12-10 | M4 commit 5: the dev mock computes what needs you by the server's rules (no budgets: the mock keeps no spend), sends a team's view again after its board changes (as 4a), answers role requests and confirms the gate's command; it seeds a role request, a question, a final review and a role that waits beside the plan that waits. | The screens are checked against the mock, and a list that did not follow the board there would hide what 4a fixed. |
| 2026-12-10 | M4 commit 6: while a team is paused, what is written to its roles waits too — a thread message is kept with the reason *the team is paused*, a board notice with the role (`delegation::keep_notice`, a worker's opening carrying them as the lead's did) — and is handed over when it goes on; a role's `task_claim` takes only a task it holds already, starting or giving a role is `409 team_paused`, and a gate of the team that has not started waits (one that runs finishes). | "Skips dispatch" alone would let a message or a notice start a turn in a paused session (each ends a pause by hand), a role claim the next task itself, and a gate move a worktree under a paused team. |
| 2026-12-10 | M4 commit 6: only a session started elsewhere or on another computer that is in a turn is told to stop (and told again when the team goes on); one between turns is told nothing. A session another pause holds already (by hand, a plan limit's) is left to that one and never resumed by the team's *Continue*; once that pause has ended, the team's holds the session. A session that comes up while the team is paused is held too. | An idle session has nothing to stop, and nothing new reaches it while the team is paused. Resuming a session the user paused by hand, or one a limit holds, would undo a pause the team did not make. |
| 2026-12-10 | M4 commit 6: a session that ended while its team was paused is not continued by *Continue*: its team's pause ends quietly (`usage_guard::end_quietly`), the messages it held kept as the role's notices, and the launcher starts the role as any start; stopping the team ends its pause. | A pause's own resume would continue the session outside the launcher, without its role's options and admission; a stopped team holds nothing. |
| 2026-12-10 | M4 commit 6: the screens call `…/unpause` *Continue* (*Resume* is a stopped team's); *Pause the team?* lists each role that works with its step, the answer it waits for, its background work and its held messages, then *Pause after each step* or *Pause now*; a banner says who paused it, which roles still finish their step and *Pause them now*; each role's card says *pausing…*, *paused* or *told to stop*. The dev mock pauses and continues a team. | Two words for two different actions on one page; the confirmation shows per role what a session's *Pause* shows for one. |
| 2026-12-10 | M4 commit 7: a routine has no title of its own (its task's title names it), and its task takes no goal, what it depends on or a parent (`422 invalid_routine`); the board checks the rest as it checks yours, on a scratch board when the routine is made or changed. A task names its routine (`routine`) and is Mother Claude's (`createdBy` *Mother Claude*); the lead hears of each, and is started only for one that names no role or kind. | A goal or a task to wait for ends long before a weekly routine stops; the next run would fail on it. The plan's `TaskDraft` would have taken them. A task for a role goes to that role without the lead, so waking the lead for each one would spend a session on nothing. |
| 2026-12-10 | M4 commit 7: a missed time is filed within 15 minutes for a repeating routine and within a day for a one-time one (the scheduled prompts' grace, `LATE_REPEAT_MS`, `LATE_ONCE_MS`), not 15 minutes for all; a run is claimed by keeping its next time first only while the routine is as it was read (a change made meanwhile keeps its new times). | A one-time routine is the one you most want to happen even late, and the scheduled prompts already taught the rule; the claim also keeps an edit made during a pass from being overwritten. |
| 2026-12-10 | M4 commit 7: *File now* files whatever the time and whatever is open (skip-if-open is the timer's rule); a one-time routine that ran stays a week, then goes; a routine that could not file is recorded with why and raises a desktop notice, a missed one is only recorded. `GET …/routines` answers the routines whole with the team's computer's zone; the team's view carries them short (`RoutineView`), and `POST …/routines/preview` answers the next three times. | A person who asks for it now means it. A done routine shows how it ended for a while, then the list stays short. A miss is the computer's sleep, not a fault; a failure is (a role it names was removed). The view goes out on every board change, the tasks' texts are read once a sheet opens. |
| 2026-12-10 | M4 commit 7: the form's *When* is the scheduled prompts' own, made a shared component (`shared/repeat-picker`) both forms use; the routines live in a section of the team page under the board rather than a page of their own, and keep to the dangerous right when a role runs without permission prompts as the server does (removing one asks for no right). | One picker keeps the two schedules the same to read and to fix; the team page is where its board and its people are. |
| 2026-12-10 | M4 commit 8: cost per goal is a grouping of its own (`reports::goals`, `GET /api/teams/{id}/costs`), not a column of `reports::build`, and which goal a task is for is read from the board at each read, not a new `TaskOutcome` field; a task's reviews and a goal's final review count to the goal. | A goal column would split every row of Teams › Capacity into one per goal; the board already knows each task's goal (reviews carry their work's), so the scheduler contract stays as it is and older records count too. |
| 2026-12-10 | M4 commit 8: the activity also shows the progress notes of the roles holding tasks, leaves out the audit's lines that repeat the board or the thread (`team.task.*`, `team.goal.*`, `team.message`) and a role elsewhere's every board call (`team.remote.board`), names a guard's refusal by its file only, and pages by `before` keeping a page's last millisecond whole. The team page's section is closed until opened (kept per device) and reads again when the board, the thread or the team change. | Notes are what workers say they did; the repeats would show each change twice and the board calls drown the rest; a full path says more than anyone reading needs. A phone that never opens the section reads nothing for it. |
| 2026-12-10 | M4 commit 9: the desktop saves an exported template through the system's Save dialog (`save_file`, an invoke beside `pick_folder`; `user_file`: never into a config directory or the data folder, 0600, through a temporary file), a browser downloads it; the file is the template in a small envelope (`format`, `version`, `exportedAt`). | "Done in the browser" alone fails on the Mac's desktop: the webview cancels every download it has no handler for (wry), so Export would do nothing there. A Save dialog is an OS concern as the folder picker is; the envelope lets a later version tell its files apart. |
| 2026-12-10 | M4 commit 9: an import also takes a template's JSON alone, shows each role's charter whole with where it works, what it may change, its model and permissions, which roles start with the team, the gate and who runs it and the finish step, with the server's check (errors keep it out); a taken id or name comes in as the next free one (`<id>-2`, `Name (2)`) and the editor opens on it. "Never autostarts" is read as: importing starts nothing — the roles' own *starts with the team* is kept and shown. | A template copied from the JSON tab is a file too. Clearing `autostart` would change how the template runs (its lead starts with the team), where showing it lets the person decide in the editor. |
| 2026-12-10 | M4 commit 9a (an extra commit): Teams › Capacity's *CSV* and *Every task* go through the same saver as a template's export — the desktop's Save dialog, a browser's download — and keep the copy button. | The report's export was a download, which the Mac's desktop window cancels without a word; only *Copy CSV* worked there. |
| 2026-12-10 | One release, v0.18.0, carries all four milestones; the milestones' headings keep the versions they were planned for. Each milestone's last line ("End to end on both computers; released") is ticked once its scenarios under *Verification* have run on both computers with that release installed. | The four milestones were done before any of them was released, and you asked for one release rather than four: each would have meant building, signing and installing on both computers again. |
| 2026-12-11 | M3, from the end-to-end test (an extra commit): each verdict of a goal's final review keeps the commit its stage read — the team's branch as it is when the verdict is given — and so does the review, so the commit the review approved is the one its last stage read; the round's opening tip stays only when the branch cannot be read. | The goal's diff reads the branch as it is, while the review kept the tip from when its round opened. In the test, the lead committed the docs role's accepted README after the round opened: the reviewer and the user read and approved it, but the finish message named the older commit, and the merge check verified that one. |
| 2026-12-11 | The scenarios under *Verification* ran on both computers with v0.18.0 installed, and each milestone's last line is ticked. M1 used a team whose home was a repository on the Mac, with one role in place in a folder on the Windows desktop and one on a snapshot there: a message went each way, and the team was stopped and removed, leaving the Windows folder and its worktree as they were. M2–M4 used one team on the Mac, whose plan was approved from a paired browser rather than a phone. Besides the final review's fix (above), the Windows suite led to two more extra commits, M1's 15a and 15b: an older computer's capabilities came back with the presence loop's next hello, and a Windows path was matched in escaped JSON. They are on `main` for the next release. | The phone could not be used that day; a paired browser is a device as a phone is (`Principal::Device`). The tests fixed were test faults that only show on a slower or Windows run; the code they test was right. |
| 2026-12-11 | After the release (extra commits for the next one): thirteen more built-in templates, twenty in all, each with a category (`software`, `content`, `research`, `business`) and at least one worked example (`examples`: a title, what to have ready, the brief, what comes out), which a team's copy of its template drops. Two of them depart from what M3 said of the built-ins: **End-to-end delivery** has Mother Claude run its gate (`gateRunner: "auto"`, so its start needs the dangerous right and the command confirmed) and merges into `main` (`finish: "merge"`), and **Across your computers** names a role on a Windows computer (`machine: "os:windows"`, the start sheet chooses another) and an optional folder on another computer. The ten for work beyond software use no worktrees, stages or gate: the lead reviews, and the role that checks the work is in the flow. | You asked for end-to-end templates, on one computer and across them, and for templates other trades can use: an end-to-end team that stops before its gate and its merge would not be one, and a template across computers has to name one. Work that is not code has no diff to stage reviews on, and a folder that is not a repository has no worktrees. |
| 2026-12-11 | *How it works* (not in the plan): every template shows how its team works, step by step and animated — the stations a goal's work passes, who acts at each, what sends it back — on its own tab and under *Start a team*, with its examples (*Start a team with it*, *Start from an example*); Teams › Templates groups the templates by category and starts a team from one. The dev mock's built-ins are the server's own, written by a test (`UPDATE_BUILTINS=1`). | You asked for a visual of how a team works for each template and for worked examples; it is read from the template as the charters are, so it stays true for your own templates too. A hand-copied mock would have drifted from twenty real templates. |
