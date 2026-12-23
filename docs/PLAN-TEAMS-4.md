# Teams 4: one application, several teams, every system

**Status: approved on 2026-12-23, grounded in v0.21.0 (main at `03e97797`), built, and released
as v0.22.0 on the same day. The end-to-end runs with real sessions are still to come: the
[Progress](#progress) section says where they stand.** This is the plan the work followed.
Where the implementation had to depart from it, the departure and its reason were written
under [Changes to this plan](#changes-to-this-plan) in the same commit. What ships is
described in [TEAMS.md](TEAMS.md), which each milestone updated.
The plan before it, Teams 3, is [PLAN-TEAMS-3.md](PLAN-TEAMS-3.md).

## Context

**The request.** Run the end-to-end development and delivery of one application on macOS and
Windows, tested on each. When it is too large for one team, let several teams share it: a team
per module, or a team per mini-app inside a super app.

**Where v0.21.0 stands.** One team can work on both systems, with the gaps below. Several
teams can run side by side, but nothing connects them: no shared plan, no order between them,
no check of the whole application, no common view.

**Faults found on the way.** A and C were proved in scratch repositories, the others read in
the code. M1 and M2 fix them before anything is added.

| | In v0.21.0 | What it does |
|---|---|---|
| A | In a project with a git remote, a role's new worktree starts from the remote's default branch, not from the team's code. It is Claude Code's default (`worktree.baseRef: fresh`), and we never set it | A worker can start without the plan and the work the lead just merged, and its first diff is wrong |
| B | Nothing waits for a merge. A task that builds on another one starts when that one is *finished*; so do the whole-change checks and the final review | They can run on code that lacks the very work they are about |
| C | A role on another computer gets new code only when its session starts, and only once its last result was merged. A rejected or squashed result blocks new code for good | The Windows side builds and tests old code |
| D | When setting up the code there fails, the next session starts in the half-set folder | Failures nobody can explain |
| E | Automatic checks run on this computer only | "Tested on Windows" is a role's word, not a result |

**The outcome.** One release, v0.22.0, that fixes these, runs your checks on every system, and
lets one team lead others.

## What you will be able to do

1. **One team, macOS and Windows.** Start *Mac and Windows delivery*, choose the Windows
   computer, confirm the commands each computer runs, write the goal, approve the plan. Every
   task then starts from the newest merged code on the computer it belongs to and is checked
   on both systems. The finished goal is checked as a whole on both, and you get the
   installers.
2. **A team per module, one repository.** Start a leading team on the repository, then a team
   per module: the folders it owns, the template it uses. Each works in its own copy, which
   Mother Claude makes. The leading team writes the shared contracts, gives each team its
   tasks in order, reviews and merges what they hand over, and has the whole checked.
3. **A super app of mini-apps, a repository each.** The same, but every mini-app keeps its
   repository and its releases. To check the whole, Mother Claude puts the accepted versions
   together in a folder of its own.

**What stays yours:** starting each team, the commands each computer may run, the
application's plan, and its final result.

**When one team is enough.** A team holds 12 roles in 8 folders, and a role can own a module.
A rule of thumb: up to about three modules, or when they share most of their code, one team
is cheaper and quicker, because every extra team adds a lead and a final review. Several teams
pay off when each module has features of its own to plan, build and test at the same time.

## Decisions

| # | Decision | Why | The alternative |
|---|---|---|---|
| 1 | One team leads and the others work for it, one level deep | Somebody has to own the plan, the merges and the check of the whole. It reuses goals, stages and boards as they are | Equal teams linked to each other: nobody decides when they disagree |
| 2 | Each module team works in its own copy of the repository | Two teams in one checkout would share a branch and mix up their roles' worktrees | Several teams in one folder: a rewrite of branches, boards and guards |
| 3 | The lead still merges. Mother Claude checks with git that it did, and what builds on it waits | Your branch is still written by the team only | Mother Claude merges by itself |
| 4 | A worker brings its own worktree up to date, with a git command Mother Claude wrote into its task. That exact command needs no permission card | We keep our hands off worktrees Claude Code made, and you are not asked once per task | A card for every task; or Mother Claude running git there |
| 5 | Commands on another computer are confirmed once, when the team starts, each with its computer | The rule today's checks follow | A card per run |
| 6 | A check for a computer that is off waits and tells you. You may skip it, and the goal says so | A skipped Windows test must never look like a pass | Fail the goal, or go on silently |
| 7 | The leading lead approves the other teams' plans; you approve the application's | You are not asked for every team. You can switch a team to "ask me" | You approve them all |
| 8 | Only you start a team. A lead may ask for one | A team costs money and takes places | Leads start teams themselves |
| 9 | Places on this computer are shared: the team with the fewest workers goes first | Today one team's queue can hold up another | A fixed number per team |
| 10 | One release at the end | Building and releasing takes long | One per milestone |

## The plan at a glance

| Step | You get | Commits |
|---|---|---|
| **M0** Make room | Three large files split; nothing behaves differently | 2 |
| **M1** The same code everywhere | Every task starts from the newest merged code, on every computer; what builds on a task waits for its merge | 11 |
| **M2** Checks on every system | Your commands run on the Mac and on Windows, per task and on the whole change; the installers come back | 10 |
| **M3** Teams that work for a team | A leading team gives tasks to other teams, answers their plans, reviews and merges their work | 13 |
| **M4** One application in view | One page and one list of what needs you; leads talk to each other; separate repositories checked together | 7 |
| **M5** Ready to use | Three templates, examples, help in English and Vietnamese, then v0.22.0 | 4 |

After M1, M2 or M3 the app is whole, so the release can also be cut there.

---

## M0 — Make room (moves only)

| # | Commit | Proof |
|---|---|---|
| 1 | `refactor(machines): move a role's code transport out of host.rs and lead.rs` | `git diff --color-moved` shows only `use` and visibility changing; `cargo test -- --list` names the same tests |
| 2 | `refactor(teams): split the team routes by area` | The same; `tests/teams.rs` untouched |

---

## M1 — The same code everywhere

### How it works

**The newest code** is the tip of the team's branch (`delegation::branch_tip`), else the
commit its folder is at. When a task is handed to a role with a worktree, its packet opens
with one or two plain git commands, each to be run alone:

| The role's worktree holds | It runs |
|---|---|
| Nothing of its own | `git merge --ff-only <commit>` |
| Finished work that is not merged yet | `git merge <commit>` |
| Work that was not taken | `git branch <kept name>`, then `git reset --hard <commit>` |
| A review or a test of somebody's task | `git reset --hard <the commit under review>` |

Mother Claude answers the permission prompt for exactly that command itself: to the letter, in
that role's own worktree, until the worktree holds the commit. A changed, chained or later one
asks as today. It then reads the result: `task_done` is refused, with the command, while the
work lacks the commit, and the task's diff starts where the new code came in, so it shows this
task only.

**On another computer** the same happens at every hand-out, also while the session keeps
running. The commit is sent (never the half-written files of the lead's folder), the copy there
is set to it, and the task gets a branch of its own, `mother-claude/<computer>/<team>/
<role>-<task>`. The role counts as *starting* until its code has arrived. A copy whose set-up
failed is set up again before anybody works in it.

**Merged.** A finished task is merged once the team's branch holds its commit
(`code::contains`), looked at whenever the branch moves. Git cannot see a squash, so the lead
says it (`task_update {id, merged: true}`). A task with nothing to merge counts as merged: no
change, a shared folder, no git, a role working in place on another computer, or finished
before this version. Until then the tasks that depend on it, the whole-change checks and the
final review wait. Merging is the lead's own move: named by commit, reminded once, and shown
as stalled if it is forgotten.

### Data (additive, serde defaults, as every addition below)

```rust
// orchestration/launcher.rs
ROLE_SETTINGS = {"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}
// machines/code/types.rs
SnapshotRequest.at: Option<String>    // this commit, not the folder's files
// orchestration/board/{task,wait}.rs
Task.start: Option<Start>             // { tip, commands }: what the role was given
Task.merged: Option<Merged>           // { at, commit, how: found | said | nothing }
WaitKind::Merge                       // also written as `blocked`, as every wait is
// machines/work/roles: capability `teamFreshCode`, always listed, never assumed
POST /peer/teams/roles/{binding}/code
```

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `fix(teams): a role's worktree starts from the team's code` | The launch arguments' test; the scratch check repeated (no message sent); `docs/TEAMS.md` corrected |
| 2 | `feat(machines): a snapshot of a commit` | Real git: the commit's files, whatever state the folder is in |
| 3 | `fix(teams): set up a role's copy again when that failed` | `teams_remote.rs`: a transfer cut half way, then a whole copy |
| 4 | `feat(teams): a branch per task for a role on another computer` | Real git: a rejected and a squashed result block nothing; two unmerged results both keep their files |
| 5 | `feat(teams): work that builds on a task waits for its merge` | Board units per kind of merged; the whole-change check and final review wait; a v0.21.0 board goes on as it was |
| 6 | `feat(teams): a task starts from the team's newest code` | Real git for the four cases; the diff holds this task only |
| 7 | `feat(teams): the git command a task gives needs no card` | Another commit, a chained command, another folder, a later try: each asks as today |
| 8 | `feat(teams): and on another computer, while its session runs` | `teams_remote.rs`: a second task has the first one's merged code; an older computer works as today |
| 9 | `fix(permissions): a Run permission answers Claude Code's own prompt, and runs start from a role's worktree` | `permissions.rs`, `work.rs`; a sensitive command is never covered |
| 10 | `feat(ui): the code a task started from, and what waits for a merge` | Specs on the mock |
| 11 | `docs(teams): where a task's code comes from` | TEAMS.md, MCP.md, PLAN-MACHINES.md, help (en + vi) |

---

## M2 — Checks on every system, and the packages they make

### How it works

**A check names its computer** (`os:windows`, `os:macos`, `os:linux` or a paired one; none:
this computer, as today). When the team starts you choose which computer that is, if there are
several, and confirm every command beside the computer it runs on. That computer must have
given this one its *Run* permission. A command either side counts as sensitive is refused.

**Where it runs.** On the routes `machine_run` already uses: a work folder kept there per team,
set to the commit under test, your checkout untouched. A finished task is checked at its
commit, the goal's whole change at the branch's tip. One check at a time per computer, and
different computers work at the same time.

**When the computer is off.** The check waits and says for whom. After ten minutes it is on
*Needs you*, with *Run without it*: the goal then says, for good, that Windows was not checked
and who decided so. A lost connection is never a failed test; the check runs again.

**Packages.** A check may name files to bring back, such as an installer: up to 10 files, 1 GiB
a run. The newest ones stay on the goal's sheet with their size, SHA-256 and commit. Mother
Claude never opens or runs them.

**Testers at the end only.** A review stage can be for the final review alone, so a tester on
each system does not repeat its work on every task.

### Data

```rust
// orchestration/templates.rs
Check.machine: Option<String>, Check.artifacts: Vec<String>, Stage.final_only: bool
// orchestration/teams.rs
Team.check_machines: BTreeMap<String, String>   // check → the computer chosen at the start
Team.gate_sha256                                // covers command, computer and files once a check names one
// orchestration/board/gate.rs
GateRun.waits: Option<GateWait>                 // { machine, name, why, since }; the state stays `queued`
GateStep.{machine, skipped_by, files}
```

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `refactor(machines): start a run without a session that asks` | `tests/work.rs` passes untouched |
| 2 | `fix(machines): a run cut while its code was sent ends, and says so` | A restart in the middle; today it stays "sending" for ever |
| 3 | `feat(teams): a check names its computer` | Validation; one confirmation over all; a running team without such a check is not asked again |
| 4 | `feat(teams): run a task's check on another computer` | Two computers in one test: pass, fail, timeout, cancel, a cut link; one at a time per computer |
| 5 | `feat(teams): run the whole-change check on every computer it names` | The final review opens only once all have passed or were skipped by you |
| 6 | `feat(teams): a check waits for a computer that is off` | The need and its push; the skip stays on the goal |
| 7 | `feat(teams): bring back the packages a check makes` | Hashes; an unsafe path, a link and too large a file refused |
| 8 | `feat(teams): a review stage for the final review only` | Board units; an older version reviews more, never less |
| 9 | `feat(ui): checks per computer, waiting checks, packages` | Specs on the mock, phone-sized too |
| 10 | `docs(teams): checks on every system` | TEAMS.md, PERMISSIONS.md, help (en + vi) |

---

## M3 — Teams that work for a team

### How it works

**Leading and working for.** When you start a team you may say which team it works for, and
which folders it owns there; the guard holds all its roles to them. One level only: a team that
leads works for nobody.

**A copy of the repository** (`git clone` on this computer, from the desktop only, next to the
project or where you choose). Git's history is shared on disk; the files and their dependencies
are not, so the sheet shows the size and the free space first. The copy has no remote, so
nothing can be pushed from it by mistake. The permissions and the daily budget you gave the
project hold in its copies, and a Windows role of such a team uses the project's checkout
there. Removing a team leaves its copy where it is.

**A task for a team.** The leading lead writes a task for a team instead of a role, with the
same dependencies as any task. When its turn comes, Mother Claude puts the application's newest
code into the copy (as a ref; the team's lead merges it) and files a goal on that team's board.
The team plans, works, checks and reviews on its own board, as today.

**Plans and questions** of that goal go to the leading lead, who answers them or passes them to
you.

**Handing over.** Once the goal has passed its own review, the approved commit arrives in the
application's repository as the branch `mother-claude/<team>` and goes through the leading
team's review stages. What they ask for comes back as fix tasks. When the leading lead has
merged it, both close. A mini-app with its own repository is reviewed there instead, and then
finishes its own way: a merge or a pull request.

**Links survive a restart.** One lock guards all boards, so each step reads one board, then
writes the other, and can safely be repeated. Stopping, removing or cancelling something
another team waits for says so first (`409 confirm_links`).

**Sharing the computer.** The team with the fewest workers starts next, then the one that has
waited longest; priorities count inside a team. An idle worker gives its place back at once
when another team waits, and a lead with nothing to do stops until its next move.

### Data

```rust
// orchestration/teams.rs — kept by the team that works for another, nowhere twice
Team.led_by: Option<LedBy>            // { team, plans: lead | user }
Team.owns: Vec<String>                // globs
Team.copy_of: Option<String>
// orchestration/templates.rs
Template.teams: Vec<TeamSlot>         // ≤ 8: { id, title, template, owns, mount }
FinishStep::HandOver                  // an older version reads it as "keep on the branch"
// orchestration/board
Task.team: Option<String>             // waits as WaitKind::Team while the team works on it
Goal.from: Option<GoalFrom>           // { team, task }: one goal per task, however often it is tried
// orchestration/capacity.rs (the contract: a serde-default field each)
StartRequest.team, RunningWorker.team, QueueEntry.team
// tools: new arguments, and one new tool that starts nothing
task_create {team}, team_status {team}, team_goal {team}, team_propose_team
```

### Commits

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): share this computer's places between teams` | A simulated queue: no team starves; one team alone behaves as today |
| 2 | `feat(teams): a lead with nothing to do gives its place back` | Fake CLI: it stops, and starts again on its next move |
| 3 | `feat(teams): a copy of a project for a team` | Real git; desktop only; refused in a config or data folder; no remote left; LFS files and submodules present, or refused |
| 4 | `feat(teams): a copy counts as its project` | Permissions, the daily budget, the checkout on another computer |
| 5 | `feat(teams): a team that works for another` | The guard holds every role to what the team owns; no second level, no loop |
| 6 | `feat(teams): a task for a team becomes its goal` | One goal, with a restart after each step |
| 7 | `feat(teams): the leading lead answers a team's plan and questions` | Who may; passed on to you |
| 8 | `feat(teams): hand over, review, merge` | Real git, for a copy and for an own repository; changes come back as fix tasks |
| 9 | `feat(teams): stop, remove or cancel across linked teams` | `409 confirm_links` from both sides |
| 10 | `feat(teams): a template names its teams, and a lead may ask for one` | Never a mode without prompts, a computer, an account or a budget |
| 11 | `feat(teams): charters and playbooks for leading and handing over` | Golden files; `CHARTER_REV`, `PLUGIN_VERSION` |
| 12 | `feat(ui): leading teams, copies and hand-overs` | Specs on the mock, phone-sized too |
| 13 | `docs(teams): teams that work for a team` | TEAMS.md, ROUTING.md, MCP.md, help (en + vi) |

---

## M4 — One application in view

- **The application's page**: on the leading team's page, every team with its goal, whose move
  it is, who waits for whom, its cost, and one list of what needs you. Computed at each read
  (`GET /api/teams/{id}/application`), never stored.
- **Leads write to each other** (`team_send`, to `checkout/lead`), inside one application only
  and by the rules messages in a team follow, the one for sessions without permission prompts
  included.
- **Shared files** (`Template.shared`, such as `contracts/**`): when a merge changes one, the
  teams with an open goal are told, with the commit. A hand-over that lacks the last change
  says so to its reviewer; it is a fact, not a refusal.
- **Pause, go on, stop** the whole application at once.
- **Separate repositories, checked together.** Mother Claude builds one commit from the
  accepted versions, each at its place (`apps/pay`), in a bare repository of its own that only
  borrows their objects, and runs the whole-change checks on it, here and on Windows. Tried
  with real git before the plan: the result held every mini-app at the right commit, and the
  repositories it was made from did not change.

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): read an application at once` | Units over several boards; nothing stored |
| 2 | `feat(teams): the leads of an application write to each other` | Nobody outside it; the restricted rule; the rate limit |
| 3 | `feat(teams): tell the teams when shared files change` | Real git; told once per change |
| 4 | `feat(teams): pause, go on and stop an application` | Only the pauses it made are ended |
| 5 | `feat(teams): check an application put together from its repositories` | Real git: the right commits, the members' repositories untouched, a pinned submodule replaced |
| 6 | `feat(ui): the application's page` | Specs on the mock, phone-sized too |
| 7 | `docs(teams): one application in view` | TEAMS.md, help (en + vi) |

---

## M5 — Ready to use, and the release

| # | Commit | Proof |
|---|---|---|
| 1 | `feat(teams): three templates for one application on every system` | *Mac and Windows delivery* (checks on both, testers at the end only), *Several teams, one application*, *Module team*; `UPDATE_BUILTINS=1`, `UPDATE_CHARTERS=1` |
| 2 | `feat(ui): examples and How it works for several teams` | Specs; each of the three set-ups above as a worked example |
| 3 | `docs(help): several teams, every system` | `npm run i18n:check` |
| 4 | `docs(teams): Teams 4 is done` | The plan's checklist; CLAUDE.md read against the code |

*Across your computers* stays, for work in a project that lives on another computer. The
release follows `docs/RELEASING.md`: v0.22.0, the Windows suite first, both computers.

---

## Rules that stay, and the lines of CLAUDE.md that change

**Stay:** only owned sessions are scheduled; the scheduler's three functions keep their
contract; nothing of ours is written under a config directory; approvals inside a team are
states, never cards; the lead merges and pushes, never Mother Claude; no new task status; a
folder is in one team at a time; tests never start `claude`.

**Change**, each in the commit that changes the behaviour:

| Today | Becomes | |
|---|---|---|
| Role sessions' `--settings` carry `crossSessionInbound: accept` and nothing else | …and `worktree.baseRef: head` | M1 |
| (new) | The git command a task gives its role is allowed without a card: to the letter, in the role's own worktree, until it holds the commit | M1 |
| A role elsewhere works at the lead's snapshot, and brings its work back on one branch | At the team's newest commit, at every task, on a branch per task | M1 |
| Mother Claude runs checks on this computer only | On a paired one too: its `run` grant, confirmed at the start with the computer named, never a sensitive command, no card per run | M2 |
| The one folder our code makes for a team is a new project's | …or a copy of a project, on the desktop's request | M3 |
| (new) | A team may work for one other team (`Team.led_by`); links are moved on one board at a time | M3 |
| Roles write to each other inside a team | …and the leads of one application | M4 |

**Older versions.** A paired computer still on v0.21.0 gets code as today, and its page asks for
the update; checks run there, since they use today's routes. If you go back to v0.21.0 here,
the new waits hold as blocked tasks, and a Windows check does not run on the Mac by mistake: the
confirmation covers the computer, so the older version sees an unconfirmed command and asks.

## Critical files

| Area | Files |
|---|---|
| Teams | `src-tauri/src/orchestration/`: `launcher.rs`, `launcher/{tick,packet,quiet}.rs`, `work.rs`, `gate.rs`, `teams.rs`, `templates.rs`, `capacity.rs`, `charter.rs`, `playbook.rs`, `projects.rs`, `requests.rs`, `needs.rs`, `moves.rs`, `guard.rs`, `mcp.rs`, `delegation/{goals,messages,notices}.rs`, `board/{task,wait,goal,review,gate,whole}.rs`, `routes.rs` → `routes/`; new `application.rs`, `links.rs`, `merged.rs` |
| Other computers | `src-tauri/src/machines/`: `work/roles/{host,lead}.rs`, `work/{source,target}.rs`, `code/{types,snapshot,apply,task,work}.rs`, `versions.rs`; new `code/compose.rs` |
| Approvals | `src-tauri/src/claude/control.rs` (beside the guard's check of `can_use_tool`), `pending.rs`, `pending/rules.rs` |
| Screens | `src/app/pages/teams/` (team page, start sheet, template panels, goal and task sheets, gate confirmation), `core/teams.ts`, `core/mock/mock-teams.ts`, `pages/help/`, `i18n/vi/` |
| Tests | `src-tauri/tests/{teams,teams_remote,work,permissions,capacity,mcp}.rs` |
| Docs | `CLAUDE.md`; `docs/{TEAMS,ROUTING,MCP,PERMISSIONS,PLAN-MACHINES}.md`; new `docs/PLAN-TEAMS-4.md` |

## Existing code this reuses

| Need | Already there |
|---|---|
| Is a commit in a branch; where the branch is | `code::contains`, `delegation::branch_tip`, `merge_check` |
| Setting a work folder to a commit, keeping ignored files | `code::reset_work_tree` |
| Running a command on a paired computer | `work::source::run` and `/peer/work/*`: approval, transfer, output, cancel, files |
| Confirming commands once | `routes::confirm_gate`, `Template::checks_sha256`, `pending::sensitive_command` |
| Holding work back | `Board::settle` and `WaitKind`, honoured by older versions as `blocked` |
| A goal with plan approval, questions, stages and a finish | `board/goal.rs`, `board/question.rs`, `board/review.rs`: a team's task becomes exactly such a goal |
| Asking for something only you may grant | `orchestration::requests` (roles): the pattern for `team_propose_team` |
| Making a folder safely | `projects::{create, check_name, check_parent, reserved}` |
| Bringing a branch in, forward only | `code::land_task_branch` |
| Permissions answering Claude Code's own prompt | `rules::session_tool_ask`: the pattern for runs and tasks |
| What needs you, whose move, a pause | `needs::of`, `moves::of`, `orchestration::pause` |

## Risks

1. **Disk space first.** Each copy and each worktree needs its own dependencies, and Windows keeps a work folder per team. Sizes are shown before a copy is
   made; a check stops with a clear reason when the disk is nearly full.
2. **Cost and plan limits.** Each team adds a lead and a final review. Teams share this
   computer's three worker places (Teams › Capacity, up to 16) and your plan's limits.
3. **Waiting for merges can slow a team** whose lead forgets. The reminder and the stall
   notice cover it, and tasks that do not build on each other never wait.
4. **A result from Windows is that computer's word.** It is your paired computer, but Mother
   Claude cannot prove it ran what it says.
5. **Files git ignores stay behind** (`.env`, local settings). `.worktreeinclude` covers
   worktrees and copies here; on Windows a check needs its own.
6. **Windows locks files in use**, so a folder may refuse to be set to a new commit. It is
   tried again, then reported; it is never half used.
7. **M3 is the hardest part**: two boards that must agree. Each step can be repeated, and the
   tests restart after every one of them.

## Verification

Every commit:

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test  --manifest-path src-tauri/Cargo.toml
bash scripts/release/check-windows.sh
npm run lint && npm test && npm run i18n:check && npm run build   # UI commits
```

- **Git behaviour** is tested with real git in temporary repositories, with a remote, since
  fault A only shows with one.
- **Two computers** are tested in one process, as `teams_remote.rs` does; the fake CLI stands in
  for Claude, on the Mac. The whole suite runs on the Windows desktop after M2 and before the
  release (it has to be on).
- **Screens** in the dev mock (`npm start`, `?mock=1`), phone-sized too.
- **End to end** costs money, so only when the user asks, with the release installed, on a
  throwaway project:
  1. M1: a project with a remote and an unpushed plan. The worker has the plan, and a second
     task on Windows has the first one's merged code.
  2. M2: a test that passes on the Mac and fails on Windows sends the task back with Windows'
     output. With Windows off, the check waits. An installer comes back.
  3. M3: two module teams, one waiting for the other; one hand-over sent back, then merged.
  4. M4: a shell and two mini-apps in three repositories, checked together on both systems.

## Not in this plan

- A team whose board lives on another computer; more than one level of teams.
- Teams started by a session; Mother Claude merging, publishing or signing.
- One budget for a whole application (each team and role keeps its own; the page adds them up).
- Automatic checks for roles that work in place in another computer's project: their lead runs
  them, as today.
- Uploading packages to a store or a release page: a role's task, with your approval.

## Progress

One line per commit of the tables above, ticked in the commit that finishes it. A line
that turned into several commits, or was done differently, says so here and under
*Changes to this plan*.

### M0 — Make room (moves only)

- [x] 1. `refactor(machines): move a role's code transport out of host.rs and lead.rs`
- [x] 2. `refactor(teams): split the team routes by area`

### M1 — The same code everywhere

- [x] 1. `fix(teams): a role's worktree starts from the team's code`
- [x] 2. `feat(machines): a snapshot of a commit`
- [x] 3. `fix(teams): set up a role's copy again when that failed`
- [x] 4. `feat(teams): a branch per task for a role on another computer`
- [x] 5. `feat(teams): work that builds on a task waits for its merge`
- [x] 6. `feat(teams): a task starts from the team's newest code`
- [x] 7. `feat(teams): the git command a task gives needs no card`
- [x] 8. `feat(teams): and on another computer, while its session runs`
- [x] 9. `fix(permissions): a Run permission answers Claude Code's own prompt, and runs start from a role's worktree`
- [x] 10. `feat(ui): the code a task started from, and what waits for a merge`
- [x] 11. `docs(teams): where a task's code comes from`

### M2 — Checks on every system, and the packages they make

- [x] 1. `refactor(machines): start a run without a session that asks`
- [x] 2. `fix(machines): a run cut while its code was sent ends, and says so`
- [x] 3. `feat(teams): a check names its computer`
- [x] 4. `feat(teams): run a task's check on another computer`
- [x] 5. `feat(teams): run the whole-change check on every computer it names`
- [x] 6. `feat(teams): a check waits for a computer that is off`
- [x] 7. `feat(teams): bring back the packages a check makes`
- [x] 8. `feat(teams): a review stage for the final review only`
- [x] 9. `feat(ui): checks per computer, waiting checks, packages`
- [x] 10. `docs(teams): checks on every system`

### M3 — Teams that work for a team

- [x] 1. `feat(teams): share this computer's places between teams`
- [x] 2. `feat(teams): a lead with nothing to do gives its place back`
- [x] 3. `feat(teams): a copy of a project for a team`
- [x] 4. `feat(teams): a copy counts as its project`
- [x] 5. `feat(teams): a team that works for another`
- [x] 6. `feat(teams): a task for a team becomes its goal`
- [x] 7. `feat(teams): the leading lead answers a team's plan and questions`
- [x] 8. `feat(teams): hand over, review, merge`
- [x] 9. `feat(teams): stop, remove or cancel across linked teams`
- [x] 10. `feat(teams): a template names its teams, and a lead may ask for one`
- [x] 11. `feat(teams): charters and playbooks for leading and handing over`
- [x] 12. `feat(ui): leading teams, copies and hand-overs`
- [x] 13. `docs(teams): teams that work for a team`

### M4 — One application in view

- [x] 1. `feat(teams): read an application at once`
- [x] 2. `feat(teams): the leads of an application write to each other`
- [x] 3. `feat(teams): tell the teams when shared files change`
- [x] 4. `feat(teams): pause, go on and stop an application`
- [x] 5. `feat(teams): check an application put together from its repositories`
- [x] 6. `feat(ui): the application's page`
- [x] 7. `docs(teams): one application in view`

### M5 — Ready to use, and the release

- [x] 1. `feat(teams): three templates for one application on every system`
- [x] 2. `feat(ui): examples and How it works for several teams`
- [x] 3. `docs(help): several teams, every system`
- [x] 4. `docs(teams): Teams 4 is done`

### The release

- [x] The Windows suite on the Windows desktop (2026-12-23; the five suites that start the Unix fake CLI run on the Mac only)
- [x] Released on both computers: v0.22.0 (2026-12-23)
- [ ] End to end, M1 to M4

## Changes to this plan

| Where | Planned | Done, and why |
|---|---|---|
| M1.5 | `Task.merged` keeps how a task's work was merged: found, said, nothing | `Task.merge` keeps its state (waiting, found, said), and `Board.merges_since` since when merges are followed: a done task without one has nothing to merge, which is also how a task from before this version reads. The lead's close of a goal waits for its merges too, else a team without a final review could close over work that is nowhere |
| M1.6 | A task's packet opens with one or two git commands | Up to four: `git stash push` comes first where the worktree holds changes nobody committed, else the reset would drop them. A task sent back goes on from its own work instead of the newest code, and a team whose lead merges nothing starts its tasks as before: there is no newer code to bring |
| M1.7 | Exactly the command the task gave needs no card | The commands also turn the repository's hooks off where it has any (`-c core.hooksPath=/dev/null`): a worker may change what they run, so an allowed merge could have run code nobody approved |
| M1.8 | `POST …/roles/{binding}/code` sets the copy at each hand-out | It is asked twice: first what that computer needs (it answers with the work of a task the role lost, which comes back as that task's branch before anything is set), then with the code. A role elsewhere gets the lead's committed code only, never the half-written files of its folder |
| M2.3 | `os:windows` names a paired computer | …or this one, when it is of that system: a template with a check for macOS and one for Windows then works whichever of the two leads. `Team.check_machines` also keeps the computer's name, so a check for one that is no longer paired still says which it was |
| M2.4 | `GateRun.waits`: the one computer a run waits for | `GateStep.waits`, on each step: a check on Windows and one on Linux may wait at the same time, each for its own reason. A paired computer that cannot run a check for whatever reason (not only one that is off) makes it wait, so nothing but the command itself ever counts as a pass or a failure |
| M2.4 | (new) | Once a check names a computer, the tasks of roles on other computers are checked too, here and there: they were left to the lead until now, and "tested on both systems" would have missed exactly the work done on Windows |
| M2.7 | A check may name files to bring back | Only a check on a goal's whole change may: what is made of one task's branch lacks the others' work, and as the newest it would take the place of the goal's own |
| M2.7 | `GateStep.files` | `Goal.packages` keeps each check's newest, so a run that is under way again does not hide the last one's; the step says only what is on its way (`GateStep.coming`). They are kept until 30 days after the goal has ended |
| M3.1 | An idle worker gives its place back at once when another team waits | After 15 seconds with nothing to do, since a role's next task often comes right after its last. A team that never runs out of work would still keep its places for good, so it also gives one up between two of its tasks, once another team has waited 10 minutes and runs fewer. On a paired computer that computer says another team waits, as its places are shared there |
| M3.2 | (new) | A lead whose session ended by itself starts again at its next move too: until now every update or restart of Mother Claude left a lead down that was planning or reviewing, and its team stood still until somebody started it |
| M3.3 | `Team.copy_of` | `<app data dir>/copies.json`, written by the route that makes a copy and by nothing else: a copy counts as its project, so whoever starts a team must not be able to say that a folder is one. The team's view reads it (`copyOf`) |
| M3.5 | `Team.owns` | `Team.led_by.owns`: what a team owns has a meaning only while it works for another. It is changed later with `PATCH …/link`, and a paired computer must know of it (`teamOwns`) before it runs a role that has paths of its own as well |
| M3.8 | One branch `mother-claude/<team>`; once the leading lead has merged it, both close | A branch for each task, `mother-claude/<team>-<task>`: a team may work on two at a time, and a branch somebody has checked out is left alone. The team's own goal closes when it is handed over and opens again when changes are asked for, so its lead always sees what is its move |
| M3.8 | A mini-app with its own repository is reviewed there | …by the leading lead, as the last stage of that goal's final review: nobody of the leading team works in that repository, and the stages of its template read tasks of its own |
| M3.10 | (new) | The leading lead hears of every team that starts to work for its own, asked for or not, with the name it gives work by: else it would learn of a team only by looking |
| M3.11 | `PLUGIN_VERSION` | Unchanged: it carries the app's version, and the skills are written into the app's own copy of the plugin at each start. Leading other teams has a checklist of its own (`leading`), as the planning one had no room left for it |
| M4.5 | One commit from the accepted versions, each at its place | The place is the team's own (`LedBy.mount`, from its template or its start), so a team no template names has one too. A mini-app nothing was accepted of yet goes in as it was before its first goal, and one nobody started is named as missing. All the checks on the whole run, whatever files they name, since nobody reads what changed in the other repositories |
| M5.1 | *Mac and Windows delivery*, *Several teams, one application*, *Module team* | The first two install before they test (`npm install-test`): work that comes from another computer or another team is checked in a folder that starts without dependencies. The leading template names no teams, so its lead cuts the application for the brief it gets and asks you for each. The module team names no branch: a copy has the one its application's team works on. A read-only role that a review stage names may have a worktree without a warning, as the testers build there, and the check of a template no longer says that the lead runs the gate for roles elsewhere once a check names a computer |
| M5.1 | (new) | A goal the leading team gave no longer waits for your last verdict in the team that does it, whatever that team's template says, unless the link asks you: you give the one on the whole application, as the plan has it, and every other built-in template can be a module's team too |
| M5.4 | (new) | `SECURITY.md` says what a team may run without asking, on this computer and on others, how copies and linked teams are held apart, and no longer speaks of the grants that permissions replaced in v0.14.0 |
| M5.4 | (new) | Two reviews of everything since v0.21.0, by readers who had not written it, found 24 faults: they are fixed in the commits after `docs(security)`, each with a test. One changes what M1.6 says: what nobody committed in a role's worktree is kept as a commit on the kept branch, and never goes on git's stash, which the user's own checkout shares |
