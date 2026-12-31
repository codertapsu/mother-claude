# Teams of sessions

A **team** is a group of Claude Code sessions working on one project: a
**lead** plans the work and writes **task packets** on Mother Claude's task
**board**, and **role sessions** (frontend, backend, scout, writer, …) do
them, each in its own files. Mother Claude starts, wakes and stops the
sessions it runs as capacity allows, tells the lead what changed on the
board, and holds every role to the files it owns.

This is Phase 2 of [PLAN-BROWSER-AND-TEAMS.md](PLAN-BROWSER-AND-TEAMS.md)
(§6, §8). The model router, admission control and the outcome records are
the scheduler's (`orchestration/{router,capacity,metrics}.rs`); the teams
side calls `router::choose`, `capacity::admit` and `metrics::record_outcome`
and nothing else of it.

How teams came to work across folders and computers, manage their work,
review it and be managed is [PLAN-TEAMS.md](PLAN-TEAMS.md): its progress,
what changed on the way, and what it leaves for later (*Not in this
plan*). What came next — work that never stalls unseen, questions on a
goal, goals in order, deliverables, checks that fit the change and a team
that learns — is [PLAN-TEAMS-3.md](PLAN-TEAMS-3.md), and after that — the
same code everywhere, checks on every system and several teams on one
application — [PLAN-TEAMS-4.md](PLAN-TEAMS-4.md).

Everything marked **verified** was checked against Claude Code 2.1.319 on
2026-11-06 (the spike, at the end of this document).

## Concepts

| | What it is | Where it lives |
|---|---|---|
| Template | Roles and how their work comes together; data, not code | `<app data dir>/workflows/<id>.json` (0600), plus thirty-one built-ins |
| Team | A template applied to a project folder (its **home folder**), the other folders the template names (*Several folders*), an account (a role may have its own: *An account per role*) and per-role overrides; a folder is in one team at a time | `<app data dir>/teams.json` (0600) |
| Role | A template's role: charter, model, effort, permission mode, worktree, path globs, read-only, budget, autostart | inside the team (a snapshot of the template as started) |
| Role session | The role's Claude Code session: an **owned** one Mother Claude launched, or a **foreign** live session that took the role | the usual session store; named `<project>/<role>` |
| Board | The project's tasks (packets, claims, progress, results, history) and the goals they are for | `<app data dir>/boards/<hash of the folder>.json` (0600) |
| Goal | What the board's work is for: your brief for the team is the first; its tasks wait until its plan is approved, by the lead or by you (*Goals*), and until the goals it comes after are done (*Goals in order*); the lead asks you about it there (*Questions on a goal*) | on the board |
| Link | Which team a team works for, what it owns there and who answers its plans (*Teams that work for a team*) | on the team that works for another (`Team.led_by`) |
| Thread | What the team's roles and you wrote to each other (*Team messages*) | `<app data dir>/threads/<team id>.json` (0600); it goes away with the team |

Nothing is ever written in the project or in an account's config directory
by Mother Claude's own code: the files above are all in the app data dir.
The two exceptions are folders the desktop asks for: a new project's (*A
team on a new project*), and a copy of a project for a team of its own (*A
copy of a project*).
The worktrees under `<project>/.claude/worktrees/` are made by Claude Code
itself (`-w`).

**Only owned sessions are started, stopped or resumed** (the hard invariant,
CLAUDE.md). A foreign session that takes a role from the dashboard is guarded
and told about its tasks through the hooks plugin, but Mother Claude never
starts or stops it; an owned one that takes a role is restarted as the
role's session (*A session takes a role*).

## Templates

```json
{
  "id": "software-delivery",
  "name": "Software delivery",
  "roles": [
    {"id": "lead", "title": "Lead", "lead": true, "charter": "…",
     "model": "opus", "effort": "high", "permissionMode": "default",
     "paths": ["docs/**", "*.md"], "autostart": true},
    {"id": "frontend", "title": "Frontend", "charter": "…",
     "model": "sonnet", "effort": "medium", "permissionMode": "acceptEdits",
     "worktree": true, "paths": ["src/app/**"], "budgetUsd": 5},
    {"id": "scout", "title": "Scout", "model": "haiku", "effort": "low",
     "permissionMode": "plan", "readOnly": true}
  ],
  "integration": {"branch": "main", "mergeBy": "lead", "gate": "npm test", "review": true},
  "flow": [
    {"from": "scout", "to": "frontend", "note": "what the code already does"}
  ],
  "approvals": {"plan": "user", "finish": "user"},
  "idleStopMinutes": 30
}
```

Role fields: `id` (lower case, digits, `-`; it names the worktree and is
part of the session name), `title`, `lead` (exactly one), `description`,
`charter` (the role's standing instructions), `model`, `effort`,
`permissionMode` (always passed explicitly; `bypassPermissions` and
`dontAsk` need the dangerous right to start), `worktree`, `paths`,
`readOnly`, `budgetUsd`, `autostart`, `addDirs` (folders relative to the
project, `--add-dir`), `tools` (the role's agent definition's tools when
another session runs it as a subagent), `classes` (task classes it usually
takes), `kind` (the roles of one kind share the tasks written for the kind;
see *Several roles of one kind*; never on the lead), `machine` (the computer
it runs on: a paired computer's name or id,
or `os:windows` / `os:macos` / `os:linux`; see *A role on another computer*;
never the lead's), `folder` and `addFolders` (the folder of the team it
works in, and the others its session may use; see *Several folders*; never
`folder` on the lead). `folders`: the folders the team works in besides the
one it is started on. `integration`: `branch`, `mergeBy` (a role), `gate` (the
command a task's work must pass: the lead runs it before merging, or
Mother Claude on every task a worker finishes with `gateRunner: "auto"`;
`gateMinutes`, 1 to 240 and 30 by default, is how long that run may take:
*The gate*), `review` (a worker's finished task
waits for the lead; default on), `finish` (what the lead does with a
goal's work once its final review approved it: `keep`, the default,
`merge` or `pr`) and `target` (the branch it is merged into or its pull
request is opened against; *Finishing a goal*). `approvals`: who approves
a goal's plan before its tasks start (`plan`: `lead`, the default, or
`user`; *Goals*), who gives a goal's final review its last verdict
(`finish`: `lead`, the default, or `user`; *Finishing a goal*), and who
grants a role the lead asks for (`roles`: `user`, the default, or `lead`,
whose role then joins at once; *A role the lead asks for*).
`outsideTools`: the tools of other apps its roles use, of which whoever
starts the team says which run without asking (*Tools of other apps*).
`idleStopMinutes`: 0 never stops an idle role, unless another team waits
for its place. `review`: the stages a
worker's finished task goes through before it is accepted (`stages`: `id`,
`by` — a role, a kind, `lead` or `user` —, `focus`, `classes`) and the
rounds its role's conversation gets before a new session takes the task
(`maxRounds`, 3 by default; *Review stages*; without stages, how often in
a row the gate Mother Claude runs may fail before the task stays for the
lead).

`flow` says how work usually moves on between the roles: each step names
two different roles (`from`, `to`; the lead too) and, at most 200
characters, what passes along (`note`). Nothing moves by itself — the
lead's charter lists the steps by role id ("How work usually moves on:
scout → frontend (what the code already does)"), and the lead writes a
goal's tasks at once, each with the tasks it builds on in `dependsOn`; a
worker's charter says where its finished work usually goes and what its
work builds on. Every built-in has one but those whose workers do the same
kind of work side by side, such as Bug fixing (Content production:
planner → scriptwriter → designer → producer → QA → publisher). `layout` is where the visual editor placed each node
(role ids, `@merge` for the merge node, `@review` for the review node):
kept as written, never read by a team.

Parsing is tolerant — unknown fields are kept, missing ones default — and
validation reports every problem at once (errors block saving and starting,
warnings do not): ids, at most sixteen roles, one lead, model names,
effort and mode values,
relative path globs, budgets, `mergeBy` naming a role, a flow's steps
(two different roles, each step once), `machine` (a name or
id of at most 64 characters, or one of the three `os:`; an error on the
lead), `kind` (written as an id, no role's id, never on the lead, and one
folder for every role of a kind; a warning when two of them would change
one checkout at once, neither with a worktree of its own), review stages
(at most four; ids, each once; `by` naming a role, a kind, `lead` or
`user`, and an error when a role or a kind is called `lead` or `user`;
`focus` at most 500 characters; a warning for the class `review`, which is
never reviewed itself, and for a class that is none; `maxRounds` from 1 to
9, a warning when there is nothing to count: no stage, and no gate Mother
Claude runs; with stages that take tasks, a warning on each worker that
writes in a
checkout it shares — no worktree of its own, not on another computer —
whose task's diff may hold other roles' commits: *A task's diff*), the
gate (`gateRunner: "auto"` needs a `gate`; `gateMinutes` from 1 to 240; a
warning for each worker that writes without a worktree of its own, whose
tasks the lead's gate stays with), the finish step (`branch` and
`target` written as branch names; `merge` and `pr` need the team's
`branch` and a `target` that is another branch; a `target` with `keep` is
a warning). A `machine` no
paired computer matches is a warning on the template and a refusal when a
team starts with it (`422 machine_unknown`).

Built-ins (fixed; duplicate one to change it), thirty-one, under the
six headings Teams › Templates and *Start a team* list them by
(`category`, below):

* **Software**: **Software delivery** (lead, frontend and backend in
  worktrees, read-only scout, reviewer), **Spec-driven delivery** (a lead
  who writes the spec under `specs/` and the plan, two implementers of the
  kind `implementer` in worktrees of their own, test first, and a
  reviewer), **End-to-end delivery** (the same team taken all the way:
  Mother Claude runs the gate, `npm test`, on each finished task, the
  reviewer reviews it, the lead merges it into the team's branch `team`
  and, once a goal's final review approved it, `team` into `main` — one of
  the three built-ins whose checks run unasked, so starting it needs the
  dangerous right and the command confirmed: *The gate*), **Bug fixing**
  (a triage lead who reproduces and ranks the bugs, two fixers of the kind
  `fixer` in worktrees of their own, a failing test first, and a
  reviewer), **Several projects** (the folders `api` and, if there is
  one, `library` beside the home folder, the app: a worker in each, in a
  worktree there, and a lead and a reviewer who see all three; the flow is
  library → API → app), **Across your computers** (a builder in a
  worktree here, a role that builds and tests the change on a Windows
  computer, `machine: "os:windows"`, and, if you name it, a worker in a
  folder of another computer, the optional folder `there`, working in
  place: *A role on another computer*), **Mac and Windows delivery**, and
  the two for an application of several teams (*Teams that work for a
  team*), **Several teams, one application** and **Module team**; and
  three for a project that is there already, **Maintenance crew**,
  **Migration & modernisation** and **Security review & hardening**.
  * **Mac and Windows delivery** is started on the Mac, with a paired
    Windows computer that has the project and gave its *Run*: two
    developers of the kind `developer` here in worktrees of their own, a
    Windows developer there (`os:windows`), a read-only reviewer, and a
    read-only tester on each system. Mother Claude checks every finished
    task on both (*Checks on other computers*) and a goal's whole change on
    both; at its final review each tester then builds it and tries it as a
    user would (stages with `finalOnly`), and `team` is merged into `main`.
  * **Several teams, one application** leads the others: a lead, a role
    that writes what the parts agree on (`contracts/**`, the template's
    `shared` files) and the shell that holds them, a reviewer, and a tester
    of the whole at a goal's final review. It names no teams: its lead cuts
    the application into parts and asks you for each team
    (`team_propose_team`).
  * **Module team** is what such a team is started from: a lead, two
    developers in worktrees and a reviewer. It names no branch: its work
    comes together on the one that is checked out, which a copy has from
    its project.
  * **Maintenance crew**: a maintainer who takes stock, an updater and a
    fixer in worktrees, a reviewer. It comes with three weekly routines
    (updates, published advisories, flaky tests), offered as a team starts.
  * **Migration & modernisation**: a cartographer maps the old code, a test
    writer records what it does today in tests, two roles of the kind
    `migrator` move it slice by slice, and at the stage `parity` a reviewer
    compares each slice with what it did before.
  * **Security review & hardening**: two roles of the kind `auditor` read the
    user's own project area by area and write a file for each finding
    (`security/findings/**`), the user chooses what is repaired, a fixer
    shows each hole with a test first, and at the stage `verified` a
    reviewer tries to get round the repair. Its charters hold it to the code
    on this computer: nothing is tried on a running system, and a secret is
    named by its place only.
* **Products, apps & games**, which find out before they build: their leads
  take the work in goals that follow each other (*Goals in order*), so each
  step has a plan the user approves, and ask for a go or no-go once the
  research is there (*Questions on a goal*). What researches, designs or
  writes has a worktree of its own too, so that what builds on it waits for
  its merge; its tasks are of the class `other` (the lead's to judge, on its
  role's own model), the reviewer reads code, and who tries the whole is
  asked only about a goal with code in it (*Review stages*).
  * **Product discovery & delivery**: market and user researcher, product
    designer, architect (spikes for what nobody is sure of), two developers,
    reviewer, tester.
  * **Game studio**: market and player researcher, game designer, artist, two
    developers, playtester, a checker who holds the game against
    `research/players/rules.md` (the players' age, the law, the stores), and
    a reviewer. Its first example is a game for children of 3 to 5.
  * **Mobile app**: designer, two developers, a tester who uses the
    simulators its computer has, a release manager who prepares the store
    pages and what only the user can do there (`store/**`), reviewer.
  * **Website**: content writer, designer, two developers, a quality checker
    (accessibility, speed, links, search basics), reviewer.
* **Marketing & media**: **Campaign studio**, one team for a whole campaign —
  a director, a market and an audience researcher, copywriter, social media
  writer, designer, film researcher, producer, reader, filmmaker and brand
  reviewer: a strategy with the proof of every claim and a sheet for each
  page (`campaign/channels.md`: whom it speaks to, its voice, its look, who
  runs it), then its pieces, which the brand reviewer reads one by one and,
  at the goal's final review, together; two weekly routines —, **Marketing
  campaign** (campaign lead, researcher, copywriter, social media writer,
  designer, read-only brand reviewer) and **Content production** (planner,
  scriptwriter, designer, producer, QA, publisher). The writers of the first
  two, the designers of Campaign studio, Mobile app and Website, and Game
  studio's artist are ChatGPT's where a computer has it; Marketing campaign's
  designer is ChatGPT's (*Who runs a role*).
* **Writing & content**: **Documentation** (editor,
  read-only librarian, writer in a worktree), **Long-form
  writing** (editor, researcher, writer, read-only copy editor),
  **Translation & localization** (lead who keeps the glossary, translator,
  read-only language reviewer) and **Course & training material**
  (instructional designer, lesson writer, exercise author, read-only
  subject reviewer).
* **Research & data**: **Research & analysis** (lead, researcher,
  synthesiser, fact-checker) and **Data analysis & report** (lead, data
  engineer, analyst, report writer, and a checker that reruns the
  analysis: not read-only — a read-only role's shell writes are denied —
  but asking first, `default`, and writing only `checks/**`).
* **Business & operations**: **Browser operations** (operator, read-only
  verifier), **Support knowledge base** (lead, ticket analyst, help
  writer, read-only support reviewer), **Proposal & RFP response** (bid
  lead, requirements analyst, proposal writer, pricing, read-only
  compliance reviewer), **Policy & contract review** (lead reviewer,
  clause analyst, risk analyst, drafter, read-only checker), **Hiring
  kit** (lead, job writer, interview designer, onboarding planner,
  read-only fairness reviewer) and **Event planning** (lead, logistics,
  communications, read-only event reviewer).

Campaign studio, Marketing campaign, Long-form writing, Translation &
localization, Course & training material, Data analysis & report, Support
knowledge base, Proposal & RFP response, Policy & contract review, Hiring
kit and Event planning work in any folder, a git repository or not (*New
project…* makes one, which the lead's plan is committed in): every role
in the home folder, none in a worktree, each to its own paths; no
review stages for a task and no gate — the lead reviews each finished task
(`integration.review`), and the role that checks the work is in the flow.
Their path globs are guesses at a common layout: set your project's as you
start a team (*Changing more for one team*), or in a copy of the template.
Each built-in asks you to approve a goal's plan
and to give the last verdict in its final review (`"approvals": {"plan":
"user", "finish": "user"}`, *Goals*, *Finishing a goal*); a team's start
may leave either to the team instead. Software delivery, Spec-driven
delivery, Bug fixing, Several projects, Mac and Windows delivery, Several
teams, Module team and Maintenance crew review in two stages (*Review
stages*): first their
reviewer — read-only, asking first (`default`), on Opus at high effort,
never a weaker model or less effort than the roles it reviews — for the
tasks of class `implement`, `test`, `fix` and `other` (a task the
classifier could not tell), then the lead for every task; End-to-end
delivery in one, its reviewer's, for every task; Migration, Security review
and the four under *Products, apps & games* in two, the first for
`implement`, `test` and `fix` alone. A goal's final review
goes through the same stages, with the testers' between the two in Mac and
Windows delivery, Several teams and the four. A template of yours whose id a
built-in has taken since you saved it goes on under the first free
`<id>-2`, `<id>-3`…, its file renamed with it.

**What a template is for, and examples.** `category` names one of
`software`, `product`, `marketing`, `content`, `research`, `business`
(another id is listed under *Other*, with a warning; at most 32
characters), and `examples` gives up
to four briefs to start its team with, each `{"title", "setup", "brief",
"outcome"}`: a title (up to 80 characters), what to have ready first and
what comes out (up to 1,000 each, optional), and the brief itself (up to
the 20,000 characters of a team's brief). Every built-in has a category
and at least one worked example. They are for whoever starts a team: a
team's copy of its template keeps no examples (`start_team` drops them)
and no charter or prompt reads them. The dev mock lists the built-ins as
the server does, from `src/app/core/mock/builtin-templates.json`, which a
test keeps the same (`UPDATE_BUILTINS=1 cargo test --lib
orchestration::templates` writes it again).

**How a team works.** A template opens on *How it works* when you only
read it (a built-in, or *View*), and has the tab beside *Visual* and
*JSON* when you change it: the stations a goal's work passes, top to
bottom — the brief, the plan and its approval, the work (a lane per role,
the roles of a kind in one, each with its model — in one team only what is
chosen for it —, its worktree, its computer, its folder, or *changes
nothing*; the flow's steps under them),
Mother Claude's gate, the review stages or the lead's review, the lead's
gate and merge of each task, the final review and the finish — each with
who acts and what sends the work back (`pages/teams/team-journey.ts`,
read from the template as the charters say it, never from a team). A
template that leads other teams — it names some, or the files they share —
has a lane for their work too: first what they share, then each its part,
handed over to the same gate and review. An
animation walks a task through them: where the work is, which lanes have
it, a gate that fails and a review that sends it back, then the approval
and the finish, a caption saying each step (`aria-live`). It plays once in
view, never under reduced motion; *Pause*, the arrows and a station's dot
take it over. Under it are the template's examples, each with *Copy* and
*Start a team with it*, which opens *Start a team* on the template with
that brief. *Start a team* shows the same walk under *How this team
works*, following who you chose to approve the plan and the final review,
and offers the examples above the brief (*Start from an example*: a brief
of your own is replaced only once you say so); an example's brief shows
what to have ready and what comes out. For a team that is to work for
another (*Teams that work for a team*) the sheet asks neither question:
the walk begins with the part that team's lead gives it, whose plan that
lead approves (you, if you chose so), and ends with the hand-over.
*Start…* on Teams › Templates opens *Start a team* on that template.

**Teams › Templates** edits a template in a visual editor
(`pages/teams/template-*`), with its JSON on a second tab kept in step:
each role is a node on a canvas, beside one **Merge** node for
`integration`. Faint dashed lines from the lead to every role show who
assigns the tasks; dragging from a role's dot to another role adds a step
to the flow, and to Merge makes that role `mergeBy`. Selecting a node
opens its fields in a panel, which also offers every drag as a choice
(*Its finished work goes next to*), for touch and keyboard. With nothing
selected the panel shows the template's own fields and its **Folders**
(*Several folders*): add one, give it a title, an id (renaming it renames
it in every role that names it), a line on what belongs there and whether
it is optional, or remove it (its roles then work in the home folder). A
role's panel says where it works (*Works in*: the home folder or one of
them; the lead always works in the home folder) and which others it also
uses (`addFolders`), and its node names the folder. A worker's panel gives
it a *Kind* (*Several roles of one kind*), and the template's own fields
say *Who approves a goal’s plan* (`approvals.plan`: *The lead*, or *You
(the team asks you)*) and *Who gives a goal’s final verdict*
(`approvals.finish`: *The team*, or *You*; *Finishing a goal*).

Merge's panel holds the rest of `integration`: who merges, the team's
branch, the gate and *Who runs the gate* (*The lead, before it merges*,
or *Mother Claude, after each finished task*: `gateRunner: "auto"`, with
its *Time limit* and a warning that the command then runs unasked and
that starting or resuming the team confirms it; *The gate*), and *Once a
goal is approved* (`finish`: its work stays on the team's branch, the
lead merges it into another branch, or opens a pull request, with the
*Target branch*; *Finishing a goal*). Its node shows the gate Mother
Claude runs with a mark, and where a goal's work goes after the branch.
**Review stages** (*Review stages*) are a **Review** node between the
roles and Merge, drawn only while the template has some: *Review in
stages* on Merge adds the first (by a worker that changes nothing, else
the lead), and dragging from a role's dot to Review adds a stage that
role reviews (the lead's as `lead`; one stage per role from there). A
blue edge runs from each role a stage names — the role, every role of a
kind, the lead — into Review, labelled with its stage. Review's panel
lists the stages in order: who reviews (a worker, *Any* role of a kind,
the lead, *You*), *What it looks at* (`focus`), *Tasks it reviews*
(`classes`; none ticked: every task) and its id, moved up or down or
removed (the last one asks: Review goes with it, and tasks are reviewed
as Merge says again); with a stage that takes some classes only, whether
the lead reviews the tasks no stage takes (`integration.review`); and
*Rounds before a new session* (`maxRounds`). Renaming a role renames it
in the stages too (a stage by `lead` stays the lead's), and deleting one
deletes the stages it gave. The editor checks as you type (one lead,
ids, the flow's ends, the folders and the roles that name them, the
stages' ids and who reviews them) and shows the server's **Check** on
the node or step it concerns. Positions are saved in `layout` once
something moves; a template without one (every built-in) is arranged by
the flow, lead first, then Review, and Merge last. A built-in opens
read-only, with *Duplicate to edit*.

### Adding roles from another template

*Add from a template…*, beside *Add role* in that editor, takes roles of any
template of yours or built in into the one being changed — a template, one
team before it starts (*Changing more for one team*) or a running one
(*Changing a running team*) — so that a job two teams did together can be one
team's. It ticks every role but the other lead when they fit, and says what
comes along before anything is added. It is an edit like any other on the
page (`pages/teams/template-combine.ts`): nothing is saved until the editor
is, and the server checks the result as it always does.

* **What comes along**: each role whole (its charter, paths, model, effort,
  permission mode, who runs it, and fields this version does not know); the
  handoffs between them; the tools of other apps they use, named for them
  alone (*Tools of other apps*: whoever starts the team still says which run
  unasked); the folders they work in or read; the routines that file their
  tasks.
* **What stays**: this template's lead, review stages, gate, checks, finish
  and approvals. The other lead's handoffs go to and from this lead. Ticked
  itself, the other lead joins as a worker, and the sheet says that its
  instructions may still speak of leading. A role that reviewed at a stage there
  and at none here is named too: no finished work goes to it until a stage does.
* **Ids**: a role's id that is taken, that a kind goes by, or that a review stage
  means the lead or you by (`lead`, `user`), becomes the next
  number (`developer-1` → `developer-3`), else `<id>-2`, and its title says
  the number or the template it comes from. Roles of a kind that is here
  already share its queue, which the sheet says. A folder of the same id and
  title is the same folder.
* **The limits** are a template's: sixteen roles (more cannot be added),
  forty tools, eight folders and five routines; what has no room is named and
  left out, and a role whose folder has none works in the home folder. A
  running team keeps its folders and its routines, so roles added there work
  in the home folder; its routines are added on its page.

**A template to and from a file.** *Export* on Teams › Templates saves
any template, a built-in too, as `<id>.team-template.json`: its JSON as
the editor shows it, in a small envelope that says what it is
(`"format": "mother-claude/team-template"`, `"version": 1`,
`exportedAt`). The desktop asks where in the system's Save dialog (the
`save_file` invoke, an OS concern as the folder picker is — the window's
own downloads go nowhere on macOS; never into an account's config
directory or Mother Claude's data folder, 0600, through a temporary file
beside it); a browser downloads it. *Import…* reads such a file, or a
template's JSON alone (up to 1 MB), and shows it whole before anything is
saved: each role's charter, every word, where it works and what it may
change, its model and permissions (one without permission prompts
marked), which roles start with the team, the gate and who runs it (one
Mother Claude runs is confirmed when a team starts, as any: *The gate*),
what the lead does with a goal's work (*Finishing a goal*) and the teams
it names (*Teams that work for a team*), none of which starts with it;
with the server's **Check**, whose errors keep it out. **The computer each role
runs on and any account are left out**, and listed: they name the pairings
and sign-ins of whoever made the file (choose a role's computer in the
editor, its account when starting a team). An id or a name taken here
comes in as the next free one (`<id>-2`, `Name (2)`). *Import* saves it
as one of your templates (`POST /api/team-templates`, `ManageData`) and
opens it in the editor: **nothing starts** until you start a team from
it.

**Earlier versions.** Each save of a template of yours keeps the version
it replaced (`orchestration::revisions`: `<app data
dir>/workflows/.history/<id>/<n>.json`, 0600, the last 20); a save that
changes nothing keeps none, and the list of templates says how many each
keeps (`revisions`). The template sheet's **Earlier versions** tab lists
them, newest first, each with when it was saved and replaced; one opens
whole — its roles, and what a save would refuse in it now (`GET
/api/team-templates/{id}/revisions/{n}`) — and *Bring back* saves it as
the newest (`POST …/revisions/{n}/restore`, `ManageData`, checked as any
save and audited as `team.template.restore`): history is only added to.
A removed template's versions go with it; a built-in keeps none. A
running team keeps its own (*Changing a running team*).

### A session proposes a template

Describe the team you need to any session: it can draft the template
with `team_template_propose {template, why}` (`orchestration::proposals`;
any session's tool, never a team tool). The template is checked as a
save would check it, every problem answered at once so that the session
fixes them in one go — a field no template, role or team it names has
among them, which a save would keep unread. One that passes waits under Teams › Templates,
**Proposed by your sessions**: its name, why, which session proposed it
in which project and when, and a line when a save would refuse it now (a
name taken since, say); the desktop hears of it as a notice. **The
computers and accounts it names are left out**, as an import leaves them
out, and said; a `[Mother Claude` in its charters, its descriptions and
the titles of the teams it names is opened up, as in a team message.

*Read it whole* opens it in the import sheet (*A template to and from a
file*): every charter, command and routine, every word. *Save* makes it
one of your templates (`POST /api/team-templates {template, proposal}`,
`ManageData`), which takes it off the list and opens it in the editor:
**nothing starts**. *Dismiss* asks first and keeps nothing of it
(`DELETE /api/team-template-proposals/{id}`, `ManageData`). Until then
a proposal is a file of ours that nothing reads (`<app data
dir>/workflows/.proposed/<id>.json`, 0600): no card, no push, no team.
Ten wait at most (one more makes the oldest go), none longer than seven
days, and a session proposes three an hour at most, counted once kept; a
caller Mother Claude cannot tell is refused, since they are counted by
session. `GET /api/team-template-proposals` lists them, newest first,
each with what a save would say of it now.

## Starting a team

From the Teams page: a project, a template, where each of the template's
other folders is (*Several folders*), an account (the project's by
default), an optional **brief** (the board's first goal, which the lead's
first message carries: *Goals*; without one it starts quietly), the
sessions of yours it may ask (*Sessions a team may ask*) and per-role
overrides (who runs it: *Who runs a role*; model, effort, permission mode,
autostart, with a computer paired the **computer** a role runs on — the
template's, this one, a paired computer, or any of an OS — and, under
*Advanced*, the **account** it runs under: *An account per role*). A model is
picked, never typed: from what Claude Code lists for the role's account, or
ChatGPT on the computer it would run on
([ROUTING.md](ROUTING.md)). What you choose for a role holds in the team, and
the sheet says what each one would really run with (*What a role runs with*).
*All roles*, above them, sets the model, the effort and the permission mode of
every role Claude runs at once, each of which can still be changed: a help of
the page, as the start sends what each role has.
Everything else of the template can be changed for that one team too
(*Changing more for one team*).

* **The project** is one of the known projects (a folder with sessions or
  one an account trusts), on every device. On the desktop it may be any
  folder of this computer as well, typed or chosen with the system's
  folder picker (*Choose…*: the `pick_folder` invoke, an OS concern of the
  desktop window), or a new one (*New project…*: *A team on a new
  project*).
* **The server checks** the folder as for any owned launch (absolute,
  existing; trusted for a caller other than the desktop) and keeps it as
  Claude Code will report it once it works there — on a Mac and Linux with
  every link resolved (`paths::as_reported`) —, that it is a git
  repository when a role uses a worktree, that the account's environment
  is available (a token account's token on this machine), and the
  dangerous right when a role would run without permission prompts. One
  team per project; a stopped team is resumed, not started again.
* **Who approves a goal's plan, and who gives its final review the last
  verdict,** are the template's (`approvals`; the built-ins ask you both)
  unless the start says otherwise (`"approvals": {"plan": "lead",
  "finish": "user"}` on `POST /api/teams`; *Goals*, *Finishing a goal*).
  The start's `approvals` takes the place of the template's as a whole: a
  start that names `plan` alone leaves the final verdict to the team. The
  team keeps them with its copy of the template, so a team started before
  the built-ins asked goes on as it was. The start sheet asks them as
  *Each goal's plan* and *Each goal's final review* — *Ask me* or *Go
  ahead*, the template's choice first — and sends `approvals` (the
  template's, with both choices) only when a choice differs from the
  template's.
* **A gate Mother Claude runs** (*The gate*) is said on the start sheet
  before the team starts, and only the desktop or a device with the
  dangerous right may start it. Starting asks for the command first: the
  sheet shows it in place of its buttons, and *Run it and start the team*
  sends its SHA-256 back; *Resume* on the team's page does the same (*Run
  it and resume the team*).
* **A role that runs without permission prompts** is said there too, and with
  one in Bypass permissions the start asks whether you want to be asked about
  what Claude Code still asks such a role (*Never asked*). Unticked, and never
  remembered for the next start.
* **The routines a template offers** (*Routines*) are listed with what
  each files and when, **none ticked**: the ones you tick become the
  team's own (`routines`: their places in the template).

### What a role runs with

A template's `model` and `effort` are a role's **default**: your routing
policy chooses by the class of each task, and the default is used only for a
class the policy says nothing about ([ROUTING.md](ROUTING.md)). What **you**
choose for a role in a team — as it starts (`overrides.<role>.model`,
`.effort`) or while it runs (*Changing a running team*) — is no default: it
**holds** for every task of that role, the lead's too (`Team::chosen_for`,
`router::RoleChoice`). Only what you choose for one task ranks above it.
Choose a model alone and the policy goes on choosing the effort, and the other
way round. (Until v0.30.0 such a choice was no more than a default, so the
policy usually replaced it; a team that runs since then takes what was chosen
at its start from its next task on.)

The start sheet says it before anything starts, under each role's name: *Runs
with claude-opus-5-6 · max, as you chose*, or what the policy says for the
kinds of tasks the role takes. A field nobody chose in says *By your rules*, or
the template's own where the rules say nothing. That is `POST /api/teams/models
{template, adapted?, project, account?, folders?, overrides?, quick?}` →
`{roles: {<role>: {runs: [{classes, model, effort?, reason, ruled?,
adjusted?}], chosen?}}}`: what `router::choose` would say now for each class
the role names (planning, for the lead), noted nowhere. Where something else
than those rules decides now (`adjusted`: an escalation, the budget gate, the
pace of a first version), the sheet says that reason instead. A task that
failed its gates may take a better model later, but never against your choice.

A team's view has what was chosen for each role (`RoleView.chosen`), and names
no model for a role that never ran and has none chosen. A session started
elsewhere that took a role keeps what it runs with, and the board says so.

### Changing more for one team

A template holds your usual settings; one team may have others. *Change more
for this team…* on the start sheet opens the whole template in its editor, as
this team would have it: roles added, changed and removed, their charters,
paths, budgets and classes, the review stages, the gate and its checks, the
folders. (A routine on offer goes by its role: renamed with it, gone with it.)
*Use for this team* checks it as a save would and takes it back to the sheet,
where *Undo the changes* returns to the template. The template itself is never
written.

The start sends it whole: `"adapted": {…template}` beside `"template": "<id>"`
on `POST /api/teams` (and on the requests the sheet asks first: `…/models`,
`…/tools`, `…/assistants`). It takes the place of the saved one for this start
and keeps its id (`routes::template_of`): `ManageData`, as saving a template
is, `422 invalid_template` with what a save would say; the start's own checks
— the dangerous right, the commands to confirm, the computers — are asked of
it as of any template. What it says of a role's model and effort is a default,
as in any template: what is chosen for a role goes in `overrides`. So is the
model a template names for a routine's task (the sheet shows it): it is left
out for a role you chose for. The audit line says that the template was changed
(`adapted`), never how.

## A first version soon

*How careful* on the start sheet (`"quick": true` on `POST /api/teams`), and
a line on the running team's page (`PUT /api/teams/{id}/quick {quick}`,
`ManageData`): the team aims for something you can try, before something
finished (`Team::quick`). It is never remembered for the next start, as it
leaves reviews out. What it changes:

* **No task is reviewed by itself.** A finished task is done at once — one
  finished with concerns waits for the lead's look — and the lead merges it.
  The goal's **final review** reads the whole change once, in every stage of
  the template, and yours last when you gave yourself the last verdict.
  Checks Mother Claude runs go on as ever.
* **High effort at most** (`QUICK_EFFORT`), the lead too, whatever the
  routing policy and its escalations say; a hard task still gets a better
  model. An effort you chose for a role or a task wins.
* **Each role hears what to leave for later** (its charter's first line on
  how the team works): the lead plans the smallest version that works from
  end to end, a worker takes the simplest way and checks it once, a reviewer
  asks for changes only where it does not work or lacks what was asked. Small
  flaws are named, not fixed.

Changed while the team runs, the roles that run hear so and take the other
effort at once (`launcher::tune_running`), the others with their next start;
what is in review goes on there, and its reviewer's yes ends it. Turned off
again, every task finished from then on goes through its reviews.

## Several folders

A team works in its **home folder** — the project it is started on: the
lead works there, and the board, the team's label and the outcome records
are keyed by it — and in the other folders its template names:

```json
"folders": [
  {"id": "api", "title": "The API", "description": "The service the app talks to"},
  {"id": "docs", "title": "Documentation", "optional": true}
],
"roles": [
  {"id": "lead", "title": "Lead", "lead": true, "addFolders": ["api", "docs"]},
  {"id": "backend", "title": "Backend", "folder": "api", "worktree": true,
   "paths": ["src/**"], "addFolders": ["home"]}
]
```

* **A template names at most 8 folders**: `id` (lower case, digits, `-`;
  never `home`, which is the home folder), `title`, `description` (one
  line: what belongs there) and `optional`. A role works in the folder its
  `folder` names — in the home folder without one, as the lead always does
  — and may be given others to use (`addFolders`, `home` among them: each
  becomes an `--add-dir`). Its path globs, its worktree
  (`<folder>/.claude/worktrees/<role>`) and its session's place are that
  folder's (`Team::folder_of`), and the scheduler counts it there: caps and
  budgets per project are per folder.
* **Whoever starts the team says where each folder is**: `folders` on
  `POST /api/teams`, `{"api": {"path": "/Users/me/api"}}` — on this
  computer, or with `"machine"` (a paired computer's name or id) on that
  one: *A role in a folder of another computer*. An optional folder may be
  left out: the roles that work in it never start and get no task, and the
  other roles' `addFolders` simply lack it.
* **Checked when the team starts**: each binding names a folder of the
  template (`422 folder_unknown`) and every folder that is not optional has
  one (`422 folder_missing`); a folder on this computer is one a session
  may start in (`422 invalid_cwd`; trusted for a caller other than the
  desktop, `403 untrusted_cwd`) and a git repository when a role with a
  worktree works in it (`422 not_a_git_repository`); no folder equals,
  holds or sits inside the home folder or another one on its computer
  (`422 folder_overlap`); and none is another team's (`409
  folder_in_team`). **A folder is in one team at a time**: the capacity
  queue and the `worktree-<role>` branches are per folder.
* **The charters say it**: each role is told the folder it works in and
  the ones it may use, the lead the whole list with who works where and on
  which computer.

**On the start sheet** each folder the template names has a row: what it
is for, which roles work in it or use it, and where it is — on this
computer or, with a computer paired, on that one — with that computer's
known projects offered (another computer's through its proxy, its `view`
grant) and, for a folder here on the desktop, the folder picker. The team
starts once every folder that is not optional has a place. **The team
page** lists the team's folders, the one each role works in, and why a
role whose folder was left out never starts (it offers no *Start* or
*Take role…* then: either would be `409 role_no_folder`).

## An account per role

A team runs under one account — the one chosen when it starts, else its
home folder's — and **a role may run under another**:
`"overrides": {"researcher": {"account": "<account id>"}}` on `POST
/api/teams` (blank: the team's). `Team::account_of` is the one answer, read
by everything that starts or counts the role's sessions:

* **its environment** (`accounts::AccountEnv`: a directory account's
  `CLAUDE_CONFIG_DIR`, a token account's token), so its conversations are
  that account's and its usage is that account's plan;
* **its admission and model** (`StartRequest.account`, and
  `TaskFacts.account` for `router::choose`: the 5-hour window, the Opus
  window and a pause near a limit are that account's), and **its budget**
  (`--max-budget-usd` only when *that* account pays per token);
* **a role on another computer** asks for its account there by name, as the
  team's did.

Checked when the team starts: each one is an account of this computer
whose sign-in is here (`422 unknown_account`, `409 account_token_missing`,
each with `role`), and for a caller other than the desktop the role's
folder must be trusted by that account too (`403 untrusted_cwd`). The team
page shows a role's account when it is not the team's (`RoleView.account`).

**A conversation stays with its account.** The team keeps the account each
role's last session ran under (`RoleSlot.account`): a role resumes its
conversation only under the same one. One whose account is another now
starts a new conversation — the old one is the other account's, in its
config directory — and what it held goes on as for any new session: its
task packet, or what waits for it in the thread. A session that takes a
role must run under the role's account (`409 other_account`).

## Who runs a role

Claude runs a role unless its template, or whoever starts the team, says
ChatGPT does (`RoleDef.assistant: "chatgpt"`; a start's `overrides.<role>.
assistant`: `chatgpt` or `claude`). It suits a role that writes, draws or gives
a second look. How ChatGPT runs beside Claude: [CHATGPT.md](CHATGPT.md).

**ChatGPT where there is one.** A template may leave it open
(`RoleDef.prefers: "chatgpt"`, with no `assistant`; in the editor *ChatGPT where
a computer has it, else Claude*): the role is ChatGPT's when a ChatGPT that is
ready as the team starts could run *this* role (also when its plan is used up
for now: the role then waits for it), else Claude's with the model, effort and
permission mode the template gives it (`RoleDef::settle`,
`launcher::place::chatgpt_can`: by what the role's start asks, so by its
computer, its folder and what that computer lets this one do). It is settled
once: the team's own copy says who runs each role, and it changes only as any
role does (*Changing a running team*, where a role that joins is settled the same
way). The start sheet asks the server whom each role goes to (`POST
/api/teams/assistants`), shows it and sends it. A start that says nobody for a
role ChatGPT would run — an older page's, a script's — is `409
confirm_assistants` with those `roles`: what they read would go to OpenAI, and
nobody was shown that. Never the lead, and never in a role its lead asks for.

**Given to Claude instead**, such a role edits its own files without a card
(`acceptEdits`) unless its template says otherwise, as it did when ChatGPT ran
it: the guard holds it to its paths either way.

**What it is.** A conversation of the user's own ChatGPT in the role's folder,
named like the role's session. Everything a role does is the same: tasks from the
board, results, reviews, the thread, a stop and a start in the same
conversation. What it is not:

| | Claude's role | ChatGPT's role |
|---|---|---|
| Lead | yes | never |
| Commands | all, by its permission mode | they read; one that needs more is a card |
| Files | by its permission mode, inside its paths | its own without a card, the rest refused |
| Commits, builds | yes | no: the lead commits what it left |
| Worktree of its own | yes | no (on another computer it has one there) |
| Model | the router's or its own | ChatGPT's or its own |
| Limits | its account's plan, memory, budgets | the ChatGPT plan |

**Its files.** It runs in Codex's read-only sandbox (`Access::Read`), so every
change it wants to make is asked for, and Mother Claude's guard answers before
anybody is (`guard::chatgpt_asks`, [The guard](#the-guard)): files of its own
paths inside its folder are changed without a card; one outside them refuses the
whole change, and it reads why together with the refusal; a file outside its
folder, one that is dangerous to change, and every command are a card of the
user's. An ask for a whole folder to write in is refused to a role that has
paths, since nobody would see what it changes there. `image_save` puts a picture
it made into its folder by the same rule. While the user pauses what is allowed
without asking, all of it is a card. A conversation you gave more access while
its team was stopped is back to reading as the team goes on, and one you opened
again meanwhile is closed: it was offered none of a role's tools. It starts as the
role when there is work for it, in the same conversation (`runner::held_again`).

**What it changed** is read though it commits nothing, as for any role that
shares its folder (*A task's diff*, "Work in a shared folder"): the lead, a
reviewer and *What a task changed* see what this task did, apart from what the
role did before and from what others wrote in the same folder outside its paths.
The lead commits those files before it accepts the task; its charter says so.

**What it is told.** Its charter, as the instructions its conversation begins
with, after the user's own instructions for ChatGPT. Codex takes no other
instructions for a conversation later, so a changed charter goes in as a message.
Its tools are the worker's (`mcp::WORKER_TOOLS`): `task_*`, `team_send`,
`team_status`, `team_roles`, `team_playbook`; besides them `session_*`,
`browser_*`, `image_save` and `image_show`. Codex asks for the list once, as a conversation
opens (verified on 0.180.0-alpha.5), so one that is opened for a role is offered
the role's from its first moment.

**Where it runs.** On the computer that has ChatGPT: this one when its own is
ready, else the paired computer whose ChatGPT is ready with the most of its plan
left, which takes that computer's **Run** and **Drive** permissions
(`launcher/place.rs`, [Where a role runs](#where-a-role-runs)).
There it works on a copy of the project at the team's code, and what it changed
comes back as its task's branch. A role stays on the computer its conversation is
on; a template or a start may name one. A computer whose Mother Claude does not
list `teamChatGpt` is never asked: it would start Claude Code instead.

**What it waits for.** A place, as any worker. Not Claude's 5-hour window, the
memory left or a budget in dollars, which say nothing about it. While ChatGPT is
off or signed out it waits with that reason, which names each computer that was
looked at and what it lacks. Once its plan is used up Claude has the role
([When ChatGPT's plan is used up](#when-chatgpts-plan-is-used-up)) — or, where you
turned that off or the role is to wait, it waits too: one whose plan runs out in the
middle of a task gives its place back at the end of
its turn: its conversation is closed, and once there is room it goes on with its
task in the same one, unless the lead gave that to another role meanwhile. The
lead hears of it at once, with the tasks that wait and the hour the plan opens
again (OpenAI usually says it): it plans otherwise for twenty minutes than for
three hours. Whoever writes to such a role, and the lead as it gives one a task,
reads the same in the answer (`waiting` of `team_send`, `roleWaits` of
`task_create` and `task_update`). When one has waited ten minutes, your phone
hears it once, and the lead if it has not yet: a goal is not left hanging on one
picture.

<a id="when-chatgpts-plan-is-used-up"></a>
**When ChatGPT's plan is used up**, Claude has its roles until there is room again
(`orchestration/stand_in.rs`), with the model, effort and permission mode set under
*Accounts* › *ChatGPT* ([CHATGPT.md](CHATGPT.md#when-its-plan-is-used-up)):

* **When** the role has something to do — a task, or something it was told that ChatGPT
  never answered — and the plan of the ChatGPT it runs on is used up: this computer's, that
  of the computer it names or works on or, when nobody named one, of every computer it
  could go to. A turn OpenAI refuses counts at once: nobody is asked for a result that
  cannot come. A ChatGPT that is off or signed out is yours to settle: the role waits.
* **How.** The team is changed as an edit would change it: the role is Claude's, in a
  session of its own, with the same instructions, files, reviews and guard. Its place
  stays: the computer it ran on, or would have run on, and the folder or the copy it works
  in, with what ChatGPT had begun there. The task it had in hand goes on with that session,
  which hears what ChatGPT said of it last and what somebody wrote to the role that it
  never answered — but for what was written by somebody who may not write to a session
  without permission prompts, when Claude runs without them: that is kept for ChatGPT,
  which starts for it once it has room (*Keep Claude* says how much of it stays
  unanswered). A mode without permission prompts holds only in a team whose starter may
  choose one, for a role that nobody without that right changed last, and on another
  computer only with its **Dangerous** permission, else *Accept edits*. A role that never
  began goes where its ChatGPT is; while that computer takes nobody it waits, and says why.
* **The lead is told**, once, and until when: Claude makes no pictures as ChatGPT does,
  so what needs one waits. The session hears the same, and sets such a task aside.
* **Back.** Once that ChatGPT says that it has room, between two tasks, the role is
  ChatGPT's as you set it up, in the conversation it had and in the same place. In the
  middle of a task, too, when a limit of Claude's own plan holds its session. It is told
  which tasks Claude did; what is set aside or waits for an answer goes on with it, and so
  does what was scheduled for the role's session, or held for it by a pause. What nobody
  knows yet — after a restart, of a computer that has not answered — is no room, so a role
  does not go to and fro.
* **Its conversation.** What you write to ChatGPT's conversation of the role goes to
  Claude's session, which goes on as the role when it has stopped; also on the computer it
  runs on, when that is another one. In a stopped team it is a conversation of yours like
  any other.
* **Your say.** Its card says *Claude has it until 15:48*, with *Keep Claude* (`POST
  /api/teams/{id}/roles/{role}/keep`): then it stays Claude's. *It waits for ChatGPT* in
  the role's settings (`awaitsChatgpt`) keeps a role from Claude, for one whose voice
  must be ChatGPT's. That, and turning Claude's going on off, holds for a role Claude has
  already: it finishes its task and gives the role back. A session you give the role
  keeps it.
* **Your settings stay yours.** What you change of the team meanwhile is the team as you
  set it up, with ChatGPT's role in it: its instructions and files hold for Claude too, its
  model and effort once ChatGPT is back. So are the team's earlier settings. While Claude
  runs the role without permission prompts, a change of the role takes the right to that.

It is audited (`team.role.stand_in`, `team.role.stand_in.end`).

**Pausing.** A paused team tells it to stop between two steps, as it tells a
session started elsewhere; *now* interrupts its turn, and what that turn had not
read yet is kept and handed over as the team goes on.

**What it costs.** Its tasks are recorded as *on the ChatGPT plan* and have no
price: neither the reports' dollars nor what the router learns count them. One that
Claude did in its place is Claude's, whoever has the role as it is accepted.

**What leaves for OpenAI.** Everything it reads: its tasks, what other roles
write to it, the project's files. The start sheet says so and names whose plan it
uses; starting the team is the consent, so nothing inside the team asks again.
A team of Claude's alone says so too when one of the sessions it may ask is
ChatGPT's.
Its conversation's access is the team's while it is a role: `POST
/api/sessions/{id}/access` answers `409 role_session`.

## Sessions a team may ask

A session you already have often knows what a team needs: the product, the
project, a customer. Name it when you start the team (*Sessions it may ask* on
the start sheet, `sources: [{session, machine?}]` on `POST /api/teams`; at most
8, here or on a paired computer), and its roles ask it by themselves
(`orchestration::sources`).

* **Asked, never a member.** A role reads what it said (`session_read`) and asks
  it (`session_ask`). The team never starts, stops, pauses or gives it a task,
  and it goes on working for you as before. A question to one that ended
  continues it, as your own message does. One that is paused is not asked, so
  that no question ends its pause: near a limit of your plan the role reads that
  it waits (`session_paused`), and one you paused by hand takes nothing at all.
* **Naming it is the consent.** No card for each question or reading, also where
  the words go between Claude and ChatGPT: the start sheet says so when one side
  is ChatGPT's. Everything else stays a card — what its tools did and returned
  (`include_tools`), a message to it, any other session, a start — and so do its
  questions while you pause what is allowed without asking. One that runs without
  permission prompts is marked where you choose it, and asked without a card only
  when whoever named it has the dangerous right (`Source.ungated`); on another
  computer that computer's permissions hold as ever. Claude Code's own prompt for
  the two tools is answered the same way (`pending::raise`).
* **What a role is told.** Its charter names each: its name, project and
  computer, and that it works for you, not for the team: ask it for facts, give
  it no task.
* **A role on another computer** hears of the sessions on its lead's computer and
  on its own; a third computer's it asks for with a card.
* **Changing them** (*May ask* on the team's page,
  `PUT /api/teams/{id}/sources`) holds at once, also for a role on another
  computer (one that is off hears of it as soon as it is back), and the roles
  that run are told. Taking one out turns its questions into cards again. The
  ones that stay are as they were named: another device's change takes no right
  from them, and one whose computer is off neither blocks the change nor is lost
  by it.

**A campaign from a session you already have.** Say one of your sessions works on
a product, and you want posts about it with pictures, to publish yourself:

1. *Teams* › *Start a team* › *Marketing campaign*. The project is a folder for
   the campaign (*New project…* makes one).
2. *Sessions it may ask*: add the product's session. It stays as it is.
3. *Roles* shows who runs each: Claude leads, researches and checks; ChatGPT
   writes and draws, on the computer of yours that has it.
4. The brief: *Start from an example* › *Posts about a product one of your
   sessions knows*, then say which product and which channels.
5. The researcher asks the session what the product does today and what must not
   be promised, and keeps the answer in `research/`. The lead writes the plan,
   and you approve it.
6. The posts and pictures come in under the goal's *Results*, checked by the
   brand reviewer: *Copy text*, *Copy picture* or *Save as…*, and publish them
   where you like. The team posts nothing.

## Tools of other apps

A role often works with an app of yours that Claude Code reaches as an MCP
server: a film studio, an issue tracker, a shop's back office. Claude Code asks
about each call of such a tool, and a piece of work may take dozens. A template
names the ones its roles use, and you say when you start the team which of them
run without asking (`orchestration::outside`).

```json
"outsideTools": [
  { "tool": "mcp__studio__film_status", "description": "Asks how far a film is", "roles": ["producer"] },
  { "tool": "mcp__studio__film_create", "description": "Orders a film from its script", "roles": ["producer"] }
]
```

* **By their exact names**, as Claude Code has them (`mcp__<server>__<tool>`; at
  most 40), each with a line on what for, and the roles that use it — every role
  when none is named. No pattern and no whole server, and none of Mother Claude's
  own tools (`422 invalid_template`).
* **Naming one allows nothing.** A template may come from a file or a session. The
  start sheet lists its tools under *Tools of other apps*, and you tick the ones
  that run without a card in this team (`allowTools: [name]` on `POST
  /api/teams`; `422 tool_not_named` for one the template does not name). That is a
  standing permission, so it takes the dangerous right: the desktop's, or a
  device's you gave it. A tool you leave out asks at each call.
* **Each call is decided as it is made** (`outside::verdict`), at the one door
  (`pending::raise`), as a permission of yours is
  ([PERMISSIONS.md](PERMISSIONS.md)): no card, and the call's record says who
  agreed. Never while you pause what is allowed without asking, nor for a call that
  names a place Mother Claude guards (Claude Code's settings, its own data, a
  startup file; `danger::names_guarded`), however it is written: nobody but the app
  knows whether its tool reads such a file or writes it.
* **In every permission mode.** In *Don't ask* and *Auto* Claude Code itself asks
  nobody, so there the team guard's callback answers for these tools
  (`outside::says`): one you ticked runs, one you did not asks you all the same. A
  role with *Bypass permissions* asks about nothing: it uses every tool, ticked or
  not, and the list says so.
* **Whether the server is there** is said before the start (`POST
  /api/teams/tools`, for each role by the account it runs under): *The account Work
  has no MCP server called studio.* It is read from Claude Code's settings — your
  user's servers, the project's and the ones you keep for the project alone. Of a
  plugin's or claude.ai's own, and for a role that runs or may start on another
  computer, nobody here can say. Whether a server answers shows only once a session
  runs.
* **What a role is told.** Its charter names its tools with what they are for, and
  that one missing among its own means the app is not connected: it says so
  (*blocked*, need *access*) rather than work around it.
* **Changing them** (*Tools of other apps* › *Change…* on the team's page, `PUT
  /api/teams/{id}/tools {allow: [name]}`) holds from the next call on, without a
  restart. Letting one more run without asking needs the dangerous right, taking
  one back does not. The list itself is a setting of the team (*Changing a running
  team*); naming more roles for a tool that runs without asking needs that right
  too. A tool taken out of the list is no longer allowed: named again, it asks. One
  named for every role is also for a role added later.
* **A role on another computer** has them there while that computer gives this one
  its *Dangerous* permission, looked at for each call; without it each call is a card
  there. A change reaches it at once, or as soon as it can be reached. An older
  Mother Claude there knows nothing of it: each call is a card, and in the two modes
  above Claude Code refuses it or has a model decide.
* **A session started elsewhere that took a role** has them where Claude Code asks,
  as its hooks answer then; in those two modes it is as with an older Mother Claude.
  **ChatGPT's roles** do not get them: Codex has servers of its own.

## A team on a new project

`POST /api/teams/projects {parent, name}` — the desktop only — makes a
new project folder for a team: `name` inside `parent`, which is a folder
of this computer. On the start sheet it is *New project…*: the folder it
goes in (the one the latest known project is in, offered; the picker
chooses another) and its name, checked there as the server checks it,
then *Make the folder*; the team is then started on it.

* **Checked first, and nothing is made when it is refused**: the name is
  one name every system keeps as it is — no `/ \ < > : " | ? *`, not `.`
  or `..`, nothing Windows would change (a trailing dot or space, a
  device's name such as `CON`), at most 100 characters (`422
  invalid_name`); the parent is a full path with no `.` or `..` part that
  exists (`422 invalid_cwd`); the new folder is never inside an account's
  config directory or Mother Claude's data folder (`422
  folder_not_allowed`) and does not exist yet (`409 folder_exists`).
* **Made**: the folder, then `git init` in it — the branch your
  `init.defaultBranch` names, else `main` — and one empty commit
  (`Initial commit`, under your git identity, else *Mother Claude*'s), so
  a role's worktree has a commit to start from
  (`machines::code::init_repository`). Git runs as it does for a move:
  argv only, the repository's hooks never run. When git fails, the folder
  it just made is taken away again (`422 git_failed`).
* **The answer** is `201 {path, name, commit}` (the folder's real path),
  and the request is audited (`team.project.create`). The team is then
  started on `path` as on any folder. Claude Code has not been trusted in
  a new folder yet, which only matters to a team started from somewhere
  else than the desktop (`403 untrusted_cwd`).

## A copy of a project

Several teams can share an application, each in a copy of its repository:
two teams in one checkout would share a branch and mix up their roles'
worktrees. `POST /api/teams/copies {project, parent?, name?, branch?,
dryRun?}` — the desktop only — makes one: next to the project unless
`parent` names another folder, called `<project>-copy` unless `name` says
otherwise, from the branch checked out there unless `branch` names one.

* **Asked twice.** With `dryRun` nothing is made, and the answer says what
  the copy would hold and take: its `branch` and `commit`, how many `files`,
  `needsBytes` on that disk and what is free there, whether git's history is
  shared with the project's (`historyShared`: hard links, on the same disk),
  the files changed there and not committed (`uncommitted`: not part of a
  copy), and about how much the files git ignores take there
  (`ignoredBytes`: dependencies and build output, which a copy makes anew).
  A copy that would leave less than 2 GiB free is refused (`422 no_room`).
* **What it holds**: a clone of that one branch, its history and the tags.
  No remote, so nothing is pushed from it by mistake; no other branch, no
  role's worktree, no hook. It commits as the project does (its own
  `user.name`, signing and line endings), and it has the files git ignores
  that the project wants in every checkout: the ones its `.worktreeinclude`
  names, read as Claude Code reads it for a worktree, and
  `.claude/settings.local.json`, what you allowed there.
* **Whole, or not at all**: a repository with submodules (`422
  has_submodules`), one cloned without all its files (`422 partial_clone`),
  one whose Git LFS files are not all on this computer (`422
  large_files_missing`) is refused, and so are a folder inside a repository
  (`422 not_the_top_folder`), a worktree (`422 is_a_worktree`), a detached
  HEAD (`422 no_branch`) and a copy (`409 is_a_copy`: the copy of that
  project is made instead). Where it goes is checked as a new project's
  folder is; it is never inside the project itself.
* **Made beside its name** (`.<name>.mc-copy-…`) and put in place once it is
  whole; what a Mother Claude that closed in the middle left is taken away
  at the next start.
* **Remembered** in `<app data dir>/copies.json` (0600): which folder is a
  copy of which project, by the folder itself, so another one made at the
  same path later is none. Only this request writes it. The team's view says
  what its folder is a copy of (`copyOf`). Removing a team leaves its copy
  where it is.
* **It counts as its project** (`copies::counts_as`): the permissions you
  saved for the project hold in its copies, and one saved from a copy is the
  project's ([PERMISSIONS.md](PERMISSIONS.md)); the project and its copies
  spend one daily budget; a session there runs under the project's default
  account; a folder you trusted Claude Code in is trusted in its copy too,
  which matters to a team started from a phone; and a role, a check or a run
  on another computer uses the project's checkout there, at the copy's code,
  what it makes coming back to the copy. A folder is still in one team at a
  time, and the project's cap of role sessions counts each folder alone.

## Teams that work for a team

An application too large for one team is shared by several: one team leads
it, and others each do a part — a module of its repository, or a mini-app
with a repository of its own (`orchestration::links`).

**Started for another team**: `ledBy {team, plans?, owns?, mount?}` in the
body of `POST /api/teams`.

* `team`: the one that leads. **One level only**: a team that works for
  another leads none (`409 team_is_led`), so there is no loop; a team leads
  at most 8 (`409 too_many_teams`).
* **Where it works**: a copy of the leading team's project (*A copy of a
  project*), or a repository of its own. A copy of any other project is
  refused (`422 invalid_link`): its work would have nowhere to go.
* `owns`: what of its home folder its roles may change, by globs relative to
  it (50 at most; none: all of it, as for a repository of its own). **The
  guard holds every role to it, the lead too**, besides the role's own
  paths: a file must be one of both. A role in another of the team's folders
  is held to its own paths alone. On a paired computer that computer holds
  the role to it (the capability `teamOwns`; a role with paths of its own
  waits there until that computer is updated).
* `plans`: who answers its plans and questions, the lead of the team it
  works for (`lead`, the default) or you (`user`).
* `mount`: for a repository of its own, the folder of the whole application
  it belongs at, such as `apps/pay` (*Separate repositories, checked
  together*). No two teams' folders overlap (`422 invalid_link`).
* `slot`: the team of the leading team's template it is, below; `request`:
  the lead's own ask it is started from (*A team the lead asks for*).
  Either gives `owns` and `mount` unless you say otherwise.

**A template may name the teams an application needs** (`Template.teams`, 8
at most): `id`, `title`, one line of `description`, the `template` each is
started from, the globs it `owns`, and for one with a repository of its own
its `mount`, the folder it belongs at in the whole application (`apps/pay`).
The files they share are named beside them (*Shared files*).
A team started from such a template shows them (`teamSlots`: each with the
team that fills it) and its lead sees which are missing (`team_roles`,
`teamsNotStarted`). Naming them starts nothing: each is yours to start.

**A task for a team.** The leading lead (or you) writes it as any task,
naming the team instead of a role (`task_create {team: "shop-pay"}`,
`team_roles` lists them): its goal, acceptance criteria, files, what it
depends on. It waits as any task does — for its goal's plan, the goals and
tasks before it, their merges — and then for the team (`Task.team`,
`WaitKind::Team`): *With the shop-pay team: its goal 3.* No role of the
leading team takes it, nobody claims it, and it is done only once that team
hands its work over; cancelling it takes it back.

When its turn comes, Mother Claude

1. puts **the application's newest code** — the leading team's branch as it
   is — into the copy, as `refs/mother-claude/app` (not into a repository of
   the team's own), and
2. files **a goal** on that team's board, in planning, with the task's text
   as its brief (`Goal.from`: the team, the task). The team's lead hears of
   it as of any goal, brings that commit into its branch first, and plans,
   gives out, checks and reviews the work on its own board.

A change of the task's packet reaches the goal; cancelling the task cancels
it. The two boards are moved by the launcher's loop (`links::tick`), one at
a time and by what each says now: a restart in the middle only takes a step
again, and there is one goal for a task however often it is tried. Nothing
moves while one of the two teams is stopped or paused, and nothing is given
to a copy whose folder is not there (its disk is away). What went wrong is in
the task's history (*not handed over*), and is tried again.

**Its plan and its questions.** A goal the leading team gave is never its
own lead's to approve: *active* asks, and the lead of the leading team
answers (`links::asks_leader`) — it hears of the ask, it is one of its moves
(*Whose move it is*), and `team_goal {team, id}` reads the goal with its
plan and tasks. It approves it (`status: active`, with the `planRev` it
read, refused once the plan has changed), sends it back (`note`), answers
the questions its lead asked (`answers`), or **passes what the goal waits
for on to you** (`askUser`, `Goal.for_user`): then it is yours, on *What
needs you* and on the phone, until nothing of it waits. You may answer any
of it yourself at any time. With `plans: user` the link leaves all of it to
you. The history names the leading team (*the shop team*). Nothing else of
that team is the leading lead's to change: what the work is to do, it
changes on its own task. `team_status {team}` shows it how the team stands.

**Handing over.** That team does the goal as any of its own: its work, its
checks, its final review. Yours is not asked for there, whatever its template
says (`approvals.finish`): you give the last verdict on the whole
application, in the leading team — unless the link leaves its plans to you
(`plans: user`). What comes of it depends on where it works:

* **In a copy** the finish step is always the hand-over (`handOver`),
  whatever its template says. Its lead closes the goal with a report, and
  Mother Claude brings the approved commit into the application's
  repository as a branch, `mother-claude/<team>-<task>` (`…-2` and so on
  when somebody has that one checked out or put commits of their own on it;
  no checkout and no other branch there changes). From there it is a worker's finished task
  (`Board::handed_over`): the leading team's checks run on that commit, in
  a folder of Mother Claude's own; its review stages read it (`task_diff
  {id}`: what it brings since the two histories parted); and once it is
  accepted the leading lead **merges** it, which what builds on it waits
  for (*Merged*).
* **In a repository of its own** nothing comes. The goal's final review
  ends with one stage more, *leading team*: the leading lead reads the whole
  change there (`task_diff {team, goal}`) and gives the last verdict
  (`task_review {team, goal, verdict}`), or you do. The team then finishes
  the goal its template's way (a merge, a pull request), and closing it
  ends the task, with nothing to merge. A goal you close there without that
  verdict leaves the task to the leading lead to accept.

What a stage, a check or the lead's own send-back asks for **opens the goal
again** (`Board::handed_back`, `Goal.from.asked`): its lead reads the
findings or the check's output, and the note that came with them, writes the
fix tasks, and closes the goal
again once their work has ended and its own final review has read it — or,
when none is needed, with a ruling that says why. The task's review goes on
at the stage that asked, a round later. The rounds count as a role's do
(*Review stages*), but no new session of a role is started for them: past
them the leading lead rules.

A goal that team **gives up** (cancels) fails the task; the task opened
again opens the goal again, where it stood. What a goal ended with is taken
once for each time it ends (`Task.team.takenAt`), whatever step a restart
fell into.

**From then on the goal is the leading team's** (`Goal.from.handed`): it is
opened again by its task there, and by nothing here (`409 conflict`, to its
own lead and to you) — what it would then end with, nobody would take. A
lead that has more to do on it writes to the leading one (*The leads of an
application*).

**Stopping, removing, cancelling.** What another team waits for, or works
on, ends only once you have said so (`links::ends`): `409 confirm_links`,
with `links` (each team, with its task or its goal), until the request says
`confirmLinks`. A stop asks only while the other team runs; what ends for
good, a removal or a cancelled goal, asks always.

| You | What it does to the other side |
|---|---|
| stop a team that works for another | the leading team's tasks for it stay open and wait; its lead is told, and *What needs you* names the stopped team |
| stop the leading team | its teams go on with what they have; nothing moves between them, and what waits for its lead is yours to answer until it runs again |
| remove a team that works for another | the tasks that wait for it fail, and the leading lead decides what becomes of them; what it had handed over stays, and still takes its merge. Its open goals for them are cancelled on its board, which stays with the folder |
| remove the leading team | each team it led is one of its own: the link goes, and what it owned with it. The goals it gave stay, yours to answer, and a copy's work stays on its branch |
| cancel a task for a team, or a goal with such tasks | that team's goal is cancelled, its open tasks with it |
| cancel a goal the leading team gave | the task it is fails. That team's own lead cancels one only with a report that says why |

A team that is gone leaves nothing half linked: the loop looks for it at
each pass (`links::settle_gone`).

**What the leads know.** A lead whose template names teams reads in its
charter which they are, what each owns, and the checklist for leading them
(`team_playbook {"step": "leading"}`, *Playbooks*); any other, that a part too
large for a role can be a team of its own. The lead of a team that works for
another reads whose tasks its goals may be, who approves their plans, that
the application's newest code comes into its branch before it plans, and how
it hands over.

The link is kept by the team that works for another (`Team.led_by`), and
nowhere else; both teams' views name it (`ledBy`, `leads`). `PATCH
/api/teams/{id}/link {plans?, owns?, mount?}` (`ManageData`) changes it: the guard
holds the sessions here to it at once, the lead is told, and each role's
charter says so from its next start.

## One application in view

The teams of an application — the one that leads it and those that work for
it — are read at once with `GET /api/teams/{id}/application`
(`orchestration::application`), the same whichever of them `id` is. A team
without a link is an application of one. It is computed at each read, from
the boards (one at a time), each team's own view and the scheduler's
records, and never stored.

* `lead`: the team that leads; `teams`: that one first, then the others by
  when they were started. Each has its `ledBy` (what it owns, who answers
  its plans), whether it is `stopped` or `paused`, its `sessions` (how many
  of its roles run, sit idle or wait for a place), and what its work `cost`.
* **Its goals** (`goals`, the ones that have not ended; `goalsDone` counts
  the rest that are done): each with its tasks done of how many, what it
  cost so far, the leading team's `task` it is, and **whose move it is**
  (`next {who, kind, role?, team?, task?, since}`; `more`: how many moves
  besides). Of several moves the one that says most: yours, else one
  somebody has to decide (a plan, a verdict, a merge), else the work under
  way; the oldest of them. `kind` is the move in a word (*Whose move it
  is*), which a page says in its own language.
* **What the leading team has for it** (`tasks`, those that have not ended):
  the goal each is there (`theirGoal`), or what it waits for (`wait`) and
  who does that — `after`: the tasks before it, each with its role or its
  team, or the goals.
* `needs`: what any of them waits for from you, in one list (*What needs
  you*), each with its team; `total` and `pending`: what all of it cost, and
  how many ends' usage is still being read. Every dollar is an estimate.

**On the leading team's page** *The application* shows it
(`team-application.component.ts`): a card for every team, the leading one
first, with its goals, whose move each is, what comes next for it and what
that waits for, then the parts its template names that nobody has started
(*Start it*); and *Pause all*, *Continue all* and *Stop all*. *Needs you* on
that page is the application's: what another of its teams waits for is a
link to that team's page. It is read again shortly after one of its teams
changed. A phone shows and does all of it.

### Pausing and stopping an application

Every team of an application pauses, goes on or stops at once, asked for by
any of them (`…/application/pause`, `unpause`, `stop`):

* **Pause** does what pausing each team does (*Pausing a team*): each
  session at its safe moment, or `now`. What runs in any of them is shown
  first, each row with its team (`409 confirm_pause`), until you confirm.
* **Going on** ends the pauses that were made together
  (`TeamPause::whole`), and only those: a team you had paused by itself
  stays paused, and one of the others may go on earlier from its own page.
* **Stop** stops every team that runs. Nobody is left to wait for another,
  so nothing has to be confirmed (*Stopping, removing, cancelling*). Each
  team is resumed by itself, as its commands may have to be confirmed again.

### The leads of an application

The leads of one application write to each other with `team_send {"to":
"<team>/lead", "message": …}` (`delegation::between`): the leading team's
to any of the others, theirs back to it, and theirs to each other. Nobody
else writes across teams: a worker writes to its own lead, a role of another
team is reached through its lead, and a team that is not of the application
is not there (`team_roles` names the ones that are: `teams`, or `worksFor`
and `beside`).

* A message waits in the thread of the team it is **for**, as any for its
  lead does, and so reaches that lead as any does (*Team messages*): at once
  in a session that runs, else with its next start, which it brings about; a
  pause of that session or of its team holds it. It reads `[Mother Claude ·
  message] From the lead of the shop team ("shop/lead"), which leads this
  one:`. The **writer's own thread** keeps it too, with where it went
  (`toTeam`), so that both pages show it.
* The two boards share no numbers. The leading lead may name the `task` it
  is about — one it gave that team — and the other reads which of **its
  goals** that is (`goal`). The other way round `task` is refused: the
  message says it.
* The rules of a team's own messages hold: a lead that runs without
  permission prompts takes one only from a team whose starter may write to
  such a session, when it is sent and at every later delivery; it counts
  among the 30 in ten minutes its writer may send in its own team; the
  audit keeps the text's SHA-256. A stopped team is not written to.
* The guard says it where it matters: a lead stopped on a file that is not
  its team's is told to ask the leading lead for the change.

### Shared files

What the parts of an application agree on — interfaces, types, a schema —
is the leading team's to write and to change. Its template names those files
by globs relative to the home folder (`Template.shared`, such as
`contracts/**`; 20 at most; a team that owns one of them is a warning), and
a running team changes them with its settings. `team_roles` shows its lead
them (`shared`), and its charter names them.

Once a commit on the leading team's branch changes one, **each team with an
open goal of it hears of it, once for each change** (`links::shared`): which
files, at which commit — for a merge, the merge. Into a team's copy the
application's newest code comes first (`refs/mother-claude/app`), and its
lead gets the one command that takes it in; a team in a repository of its
own is told where the files are. A lead that is not running reads it at its
next start. The goal keeps what it was told last (`Goal.from.shared`), so a
restart says nothing twice, and a team whose code has the change already
hears nothing. The branch is looked at when it moved, and every 30 seconds
besides.

**A hand-over made without the last change says so**: the leading team's task
comes back *with concerns* that name the files and the commit, which its
reviewers read. It is a fact, never a refusal.

### Separate repositories, checked together

A super app whose mini-apps each have a repository of their own is no one
folder anywhere, so its parts can each pass and still not fit. The checks on
a goal's whole change of the leading team (`whole: true`, *Checks*) therefore
run on **the application put together** once a team that works for it has a
`mount` (`links::whole`, `machines::code::compose`):

* **Its files**: the leading team's own code at the commit its final review
  reads, and at each team's folder the files of that team's repository. What
  the leading repository has at such a folder gives way: older files, or a
  submodule it pins there.
* **Which version of each**: the last one the leading lead accepted — where
  that team closed the goal whose task it accepted, however far that team
  went on since. One nothing was accepted of yet goes in as it was before its
  first goal of the application. A team the template names that nobody
  started is not in it, and the run says so.
* **Where**: a bare repository of Mother Claude's own,
  `<app data>/gates/<team>/app.git`, which borrows the other repositories'
  objects where they are and holds only the new folders and commits, with
  its work folder `<app data>/gates/<team>/app` beside it. Nothing changes in
  the repositories it is made from: no file, index, branch or worktree. The
  same versions make the same commit.
* **On another computer** it runs in a work folder of that computer's
  checkout of the leading repository, as any whole change does; the
  mini-apps' files go there with it, so their repositories need not be there.
* **All the whole checks run**, whatever files they name: nobody reads what
  changed in the other repositories.

The run keeps what it was put together from (`together`: each folder, its
team, the commit, whether that version was `accepted`), and the goal's
history, its review's task and a failure's notice name it. Submodules inside
a mini-app are not followed, as in any run.

## How a team runs

The launcher's loop (`orchestration::launcher::tick`, every 3 s and on every
board change) goes over every running team:

1. **Reconcile**: a role session whose process ended is marked stopped. The
   first pass waits until Mother Claude has read the sessions once since it
   started (`Inner::sessions_read`).
2. **The lead** starts when it never ran and autostarts, when a board notice
   or a goal it has not heard of waits for it, or when someone asked for it.
   One that rests (5 below) starts again at its next move (*Whose move it
   is*), told what waits for it, or for a task of its own role (4). A running
   lead is told of a goal it has not heard of (*Goals*).
3. **A role with work and no live session** starts for its highest-priority
   todo task (or resumes for the task its stopped session held). Its model
   and effort come from `router::choose` (what you chose for the task, else
   for the role: *What a role runs with*; the task's class, the role's
   default, the escalation count: the task's own or the steps its failed
   gates earned, whichever is higher) — and a session that
   runs takes them for its next task too, before it hears of it
   (`launcher::tune`; on another computer through its message route). What you
   set in a role's session yourself stays until that session ends — but for a
   task you chose a model for —, and the board says whose choice it runs with;
   whether it may start now
   from `capacity::admit`, given every running role session of every team,
   the lead's included (`lead: true`). The starts of all teams are asked
   for in one order, so that they share this computer's places
   ([ROUTING.md](ROUTING.md) "Between teams"). When the answer is *wait*,
   the role shows **waiting** with the reasons, and a push goes out after
   10 minutes. A role waits, too, while its session still works in a process
   from before Mother Claude restarted (an update, a crash:
   `runner::left_over`): a second one would do the same work in the same files.
   It goes on once that process ends, or with *Continue here* on its page. A
   start that ends before Claude Code took its first message is tried again a
   minute later, not at the next pass.
4. **An idle role session with nothing held** is handed the next task: the
   task is claimed for it and its packet sent as a message — on another
   computer once that task's code is there (*Where a task's code comes
   from*). The lead too: what it writes itself is a task of its own role,
   handed to it once what it builds on is done. It does it with the model and
   effort it plans and reviews with; one you chose for that task holds until the
   task ends.
5. **Idle stop**: a role session that sat idle with nothing to do for the
   template's minutes is stopped, never mid-turn. Its conversation stays.
   A worker is kept while Mother Claude checks its finished work in its
   worktree here, as a failure comes back to it; not while a check waits
   its turn or for another computer: no check needs the session, and a
   failure starts it again.
   The lead has nothing to do while no move is its own, whoever still
   works: it then rests (`RoleSlot.rests`), and its next move starts it
   again. So does a lead whose session ended by itself — Mother Claude was
   closed or updated, a crash —, unless it ended within two minutes of its
   start; one a person stopped starts only at what reaches it next, or once
   its team, stopped as a whole, is resumed.
   A worker whose place another team waits for is stopped sooner: after 15
   seconds with nothing to do, also when the template never stops idle
   roles, or between two tasks once the other team has waited 10 minutes and
   runs fewer. A lead with nothing to do makes room as soon when a role
   waits for memory alone.
6. **A role that sits quiet with something of its own to do** — a worker
   holding a task without its result, a lead with moves of its own — is
   asked for it, and one quiet or silent for too long stalls its team
   (*Whose move it is*, *A role that stops without a result*).

A role session is a Path B owned session (`claude/control.rs`), launched with
the team's block of `SpawnOptions` and argv:

| Argument | Why |
|---|---|
| `-n <project>/<role>` | its name: `team_send` takes it as well as the role's id, and Claude Code's own `SendMessage` and `ListAgents` use it (a `/` in a name works, verified) |
| `--agents <app data dir>/teams/<team>/agents.json` | the team's roles as agent definitions (0600), usable as subagents (a role on another computer gets the first twelve, in 256 KiB at most: what every version there takes) |
| `--append-system-prompt <charter>` | the role's charter and how the team works. Not `--agent`: it **replaces** Claude Code's whole system prompt (verified) |
| `--settings {"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}` | and nothing else: the session takes other sessions' messages unattended, and a worktree made for it starts at the commit its folder is at (*Worktrees*) |
| `--add-dir <folder>/<dir>`, `--add-dir <another folder>` | the role's `addDirs` (in its own folder), and the team's other folders it may use (`addFolders`, *Several folders*) |
| `-w <role>` | a worktree role, when its worktree does not exist yet (then it runs in it) |
| `--max-budget-usd <n>` | only when the account pays per token (the scheduler decides, with your billing setting on Teams › Capacity): the role's `budgetUsd`, else the cap for role sessions on Teams › Capacity ($5 unless you changed or switched it off) |
| `--fallback-model <a,b>` | the routing policy's fallbacks for the chosen model's family (by default Opus → Sonnet, Fable → Opus), tried when the model is overloaded or unavailable; never the model it runs on (Claude Code refuses that) |
| `--disallowed-tools Edit,Write,MultiEdit,NotebookEdit` | a read-only role |
| `--allowedTools mcp__plugin_mother-claude_mc__task_create,…` | the seventeen team tools by exact name, one comma-joined value (as the Agent SDK passes it): Mother Claude decides each call itself, so none raises a permission card. Never the server's name, which would allow its other tools too (the browser's) |
| `--model`, `--effort`, `--permission-mode` | from the router and the role, as for every owned session |
| `initialize.hooks` | the guard's `PreToolUse` callback (below) |

**The charter** is the role's own instructions from its template, then how
the team works, which Mother Claude writes as steps, each with the
checklist the role reads before it (a skill, else `team_playbook`:
*Playbooks*). The lead takes each goal through five: plan it — settle the
design and write the plan down, a file in the repository where its files
allow, committed and named on the goal (`planRef`), or the goal's brief for
a lead that changes no files; write all its tasks at once, each for one
role or kind, with acceptance criteria a worker can check by running
something and the tasks it builds on; have the plan approved, by you or by
itself (the team's `approvals.plan`); review each finished task, or see it
reviewed in the team's stages; finish the goal and close it with a report —
and rules rather than stalls. Its review and finish steps are written from
the team's own settings: who reviews at which stage (the lead gives its
verdict with `task_review` at its own), the gate and who runs it, where a
task's work is merged, whose final review comes last and what the finish
step is (*Review stages*, *The gate*, *Finishing a goal*). A worker, for
each task: read the packet and the results it builds on (asking the lead
when something is unclear), do it within its files and propose what it
finds beyond it, run what covers the change — then, in a worktree of its
own, commit and read its change as its reviewer will (`task_diff`) —
report, and finish with evidence; a task sent back comes with the findings,
each checked against the code. A role that a review stage names (by its id
or its kind) also gets the reviewer's recipe: the report is a claim, so
read what was asked, the diff and the code; the spec first (missing,
extra), then findings with file, line and severity, and what could not be
checked; the verdict with `task_review`, never `task_done`. What Mother
Claude writes stays under 7,400 characters (`charter::GENERATED_MAX`,
tested for every built-in role and a team of sixteen, the most a template
may have, with four review
stages, a gate and a finish step), so a role's own instructions of up to
20,000 still fit a Windows command line and a computer that runs the role.

The account environment is the role's account's (its own, else the
team's: *An account per role*), exactly as for any owned launch
(`accounts::AccountEnv`). The first message is the role's
**assignment**: its task packet (claimed for it before the process starts:
the git commands that bring its worktree to the code it starts from, when
it is not there; what to do; the goal on the board it is for, with its
plan's file and the start of its brief; the result of each task it builds
on, in short — where one is cut it says which `task_get` has the whole; what
sent it back from its review, whole; and that the packet is the approved
plan for the task, which also keeps a planning skill from sending the
worker back to plan it again),
or, the lead's, the goals its conversation has not heard of and its pending
notices; then the team messages that waited for it. A stopped role resumes with `--resume <id>` in its worktree — a fork
(`--fork-session --session-id <new>`) when another process holds the
transcript, the existing rule — and a task its old session still holds moves
to the new one (`taken over` in its history). One that went to another role
or session, back on the board or to its end while the role started stays
where it is, and the session starts without it. The first message says *you
were working on this* only for the task its conversation held; a task handed
to it at a resume is a new packet. A resumed conversation keeps the charter it started with, so when
how the team works changed since (the team kept which revision each role's
conversation began with), its first message starts with a `[Mother Claude ·
team update]` block that says what changed — once. When the team itself was
changed since (*Changing a running team*), that block is its whole charter
as it is now (`[Mother Claude · role changed]`).

### Whose move it is

For every open goal and task, who acts next — the lead, a role, you or
Mother Claude — what that is and since when (`orchestration::moves`):
worked out from the board's and the team's own states each time it is
read and never stored, as what needs you is (*What needs you*). A stopped
team has none.

| What waits | Whose move it is |
|---|---|
| a goal the team it is for sent back, and nothing done since (*Teams that work for a team*) | the lead's: the fix tasks, or close it again with a ruling |
| a goal in planning that nobody asked you about | the lead's: write its tasks, then set it active (or ask you to approve its plan) |
| a goal whose plan the lead asked you to approve | yours: approve it or send it back |
| an active goal with no task, or whose tasks all ended with none done | the lead's: write the tasks it needs, or close it with its report |
| a goal whose work ended, its final review not open yet | Mother Claude's: open it |
| its final review at your stage; at the lead's | yours; the lead's (with a ruling when one is due) |
| its final review at the leading team's stage | that team's: its lead's verdict (yours once nobody leads this one) |
| its final review asked for changes | the lead's: the fix tasks, or a ruling that none is needed |
| a goal its final review approved, or whose work ended in a team that gives none | the lead's: the finish step, then close it |
| a task for another team | that team's; what its goal waits for (its plan, questions, last verdict) is a move of the lead's of its own |
| a task a worker proposed | the lead's: accept or decline it |
| a task whose holder needs something | the lead's, or yours once it was passed on to you |
| a task its role set aside until later | Mother Claude's: hand it back at its time; yours while it waits for something you do elsewhere |
| a task blocked by hand (by an older build) | the lead's |
| a task held (claimed, in progress) | its holder's: its result with `task_done`, or say what it needs; a review task's, its verdict |
| a task in review | Mother Claude's while its gate runs or its stage's review task is not open yet; yours at your stage; the lead's at its own, or in a team that reviews without stages |
| a task to do | Mother Claude's: hand it to its role |
| a task that is done and not merged yet, while its goal is open or another task builds on it | the lead's: merge it, by the commit named (*Merged*) |

While a task of a goal is open or waits to be merged, the goal's moves are
its tasks'; a task that waits for its goal's plan or for other tasks moves
when they do.
Each has a kind besides its sentence (`MoveKind`: `plan`, `approve`,
`answer`, `tasks`, `fix`, `work`, `handOut`, `checks`, `review`, `merge`,
`finish`, `proposal`, `unblock`, `later`), for the page of an application
(*One application in view*).
`team_status` gives the caller its own, oldest first (`yourMoves`: `what`,
a sentence to it naming the tool to use, `since`, and the `goal` or
`task`): a lead back from a restart or a compaction reads them instead of
the whole board.

### A role that stops without a result

A role session that ends its turn with something of its own still to do
— a worker holding a task without its result, a lead with moves of its own
— would otherwise wait for nobody. The launcher's loop watches each one
(`launcher::nudge_quiet`) while it sits **quiet**: between turns as the
session list means it (idle, never *background*: no background agent,
workflow or shell runs, no wakeup or cron job will resume it), no pause
holds it and nothing in it waits for an answer (`teams::quiet`). A foreign
session is a person's own and is never asked anything; a role on another
computer only when that computer says its session sits quiet
(`RemoteStatus::quiet`; one that does not say is left alone). A worker that
waits for the answer to a question it asked another session in the background
(`session_ask` with `wait: false`, [MCP.md](MCP.md)) has not stopped either: it
goes on with the answer, and is left alone for up to an hour.

* **A worker is asked once a round.** Quiet for two minutes holding a task
  that waits for nothing, it is written to: *[Mother Claude · board] You
  hold task 3 «Login form», and your session stopped without a result.
  Finish it with task_done …, or, when you cannot go on, say what you need
  with task_update … Go on from where its work stands: do not start it
  again.* A review task's holder is asked for its verdict. The task keeps
  when (`resultAskedAt`, history *result asked*) until it is handed out
  again.
* **Quiet as long again, still without one, its task waits for the lead's
  decision**: `need: decision`, its *blocked* text *Its role's session
  stopped twice without a result, or saying what it needs: Mother Claude
  asked for it once in between.* The lead hears it as a board notice and
  decides: it answers it (`task_update` with `blocked: ""` and a note,
  which reaches the session), gives it to another role, cancels it, or
  passes it on to you (*Results and what a task needs*).
* **The lead is reminded of its own moves** once it sat quiet five
  minutes, each move once: *[Mother Claude · board] These wait for you,
  oldest first:* and the first eight of them. Which moves it heard of is
  kept while Mother Claude runs, not on the board: after a restart a move
  may be reminded of once more, and one that stopped waiting is forgotten
  (should it come back, it is news again).
* What Mother Claude writes starts the quiet again; a message that did not
  reach the session is tried again after as long.

**A role that waits for another session's answer** (`session_ask`, in a call or
in the background: `mcp::sessions::later::Awaited`) says so on its card: whose
answer, on which computer, since when, and what it asked, with a link to that
session. A role on another computer says it with its status (`awaits`). The lead
sees it in `team_status`, too, and for an hour such a role is not asked why it
is quiet.

**A stalled team** (`needs::stall`): a role that sits quiet 20 minutes
with moves of its own still waiting — the quiet counted afresh after each
reminder — or a role session silent 30 minutes in a turn (its stream's
last work: a message, an event, a request from Claude Code; never while a
card or a pause holds it) stalls its team. That is a need (`stalled`,
*What needs you*) and a push once, when it begins (*A team is stalled*,
under the *Failures* notification setting). A role on another computer
stalls its team too: that computer says how long its session has been
silent (`silentMs`, a span), and this one keeps when that began on its own
clock.

On the team page a role's card says when it was asked for the result of
the task it is on (*Asked for its result*), how long it has sat quiet with
work of its own (from two minutes) and how long it has given no sign of
life in its turn (from five).

### A question nobody answers

Claude Code asks its user about some calls whatever the permission mode:
its own safety checks. `rm -rf "$S"/*` is one, since an empty `S` could make
it delete far more ([PERMISSIONS.md](PERMISSIONS.md) "Never ask" has them all).
For a role in `bypassPermissions` or `dontAsk` that card is one
its user chose not to be asked, and may not see for hours: at night it
would hold the role, and everybody who waits for its work.

So the card of a role that **runs without permission prompts** waits
`unansweredMinutes` (`scheduler.json`: 10 by default, 0 as long as it
takes, at most 1,440; Teams › Capacity › Settings › *A question nobody
answers*; `ManageData`), and then the role hears *no*: that nobody
answered, that nothing ran, Claude Code's own reason (`decision_reason`,
which often names a way that asks nobody, such as a path written out),
and to go on that way or to leave it and say so in its report — never
around the check (`orchestration::unanswered`). The card says when
(`declinesAt`); you may answer it until then. The desktop is told, the
team's activity shows it, and the audit keeps the role and the tool, never
the command (`team.unanswered`).

Only a tool's permission of such a role: a question, a plan, and what
Mother Claude itself asks about wait as they always did, and so does every
card of a role with permission prompts, whose user chose to be asked. A
role on another computer follows that computer's setting. The checklists
tell every role how to delete without being asked.

### Never asked

A user who gave a role Bypass permissions may not want to be asked about these
either. *Never ask me, not even about dangerous actions* on the start sheet
(`unasked` on `POST /api/teams`), *Never ask me…* on the team's page (`PUT
/api/teams/{id}/unasked`) and *Never ask this team* on such a card
(`Team::unasked`, `orchestration::unasked`): from then on Mother Claude answers
what Claude Code still asks a role in Bypass permissions with a yes at once
([PERMISSIONS.md](PERMISSIONS.md) "Never ask", which says what is asked about all
the same). It needs the dangerous right, answers what waits, and says its risk
where it is turned on: this is Claude Code's last safety check. *Ask me
again* is any paired device's that may manage data, and holds from the next call
on. A template cannot say it, nor a role or its lead ask for it.

The roles that run with permission prompts ask as ever, and the guard still
denies a write it sees outside a role's files — but not a removal of a folder a
variable names, which is just what Claude Code asks about: until then your answer
was what stood between a role and such a folder. A role on another computer is spared only
while that computer gives this one its *Dangerous* permission, looked up at each
call (`roles::unasked_now`), and only while its session runs for the team; that
computer hears of a change at once, or as soon as it can be reached. Older
versions of Mother Claude there pass it over: their roles are asked as before.

## The board

| Status | Means | Who moves it there |
|---|---|---|
| `todo` | written, nobody holds it | the lead or the user (also: sending back, reopening, giving back) |
| `claimed` | a session holds it | Mother Claude when it hands it over; `task_claim` |
| `in_progress` | the holder works on it | the holder |
| `review` | finished by a worker, waits for its review: the lead's, or the stages its template names (*Review stages*) | the holder, through `task_done` (when the team reviews, or it finished with concerns) |
| `done` | finished | the lead or the user accepting it; the verdict at its last review stage; the holder when the team does not review and it has no concerns |
| `failed` | could not be done | the holder (`task_done` outcome `failed`), the lead or the user |
| `cancelled` | dropped | the lead or the user |

A task carries its packet (title, goal, acceptance criteria, files,
constraints, priority 0–3, class, its role or kind), progress notes, a blocked question
and what it needs (*Results and what a task needs*),
its result (summary, branch, changed files, whether the gate passed, the
holder's concerns and the evidence it gave), Mother Claude's last run of
its gate (`gate`: *The gate*), its
history, the model and effort it ran with and why, and how often it was sent
back for a stronger model, the goal it is for (`goalId`), the tasks it
builds on (`dependsOn`) and what it waits for before it may start (`wait`:
*Goals*, *Dependencies*, *Proposals*) — and, proposed by a worker, the task
it came from (`parent`) and the role that proposed it (`proposedBy`). A
worker's task is a proposal (*Proposals*); only the lead and the user
change a packet, a priority, a role or kind, a goal, what a task depends on
or a model. Every change goes to the dashboard as
a `teams` WebSocket frame (`{t:"teams", teamId, task}`, `{t:"teams", teamId,
goal}`; a team's whole view as `{t:"teams", team}`).

**On the team page** (`pages/teams/team-board`) the board is a column per
status — one status at a time on a phone, chosen under *Status* — and, once
the board has goals, in a lane per goal: its title, which opens the goal;
its status, *Waits for your approval* when the lead asked you; how many of
its tasks are done (a cancelled one does not count); then its tasks. A goal
that ended starts folded, and the tasks of no goal come last. A card says
what holds its task: *waits for the plan*, *waits for #3, #4*, *cannot
start* (one of those ended without being done), *proposed*, *needs a
decision* (*needs more context*, *needs access*; *needs you* once the
question is yours), *blocked* for anything else, and *concerns* when it
finished with some. A phone does all of it.

* **A goal's sheet** shows its brief, its plan file, its tasks with how
  many are done, its report, the rulings given on it and its tasks (`GET
  …/decisions?goal=`) and its history. While the goal is planning you
  approve its plan (*Approve the plan*, before the lead asks too) or, once
  the lead asked, send it back with *What to change (to send it back)*.
  *Record a ruling* takes what was decided, why, and what it costs if it
  is wrong; *Cancel the goal* asks first, since its open tasks end with it.
  Once its plan was approved it shows its whole change (the files first, a
  patch when one opens), and once its work ended its **final review**: the
  stage it is at and who gives the verdict there, the stage's review task,
  the verdicts so far, and your verdict while it may be given (*Finishing
  a goal*), then its **finish step**: what the lead does next, and how the
  goal was closed. Its lane on the board says *Waits for your final
  verdict* at your stage, *In its final review* at another, and *Approved:
  the lead finishes it*. The lead closes a goal, with its report; one that
  ended is only read.
* **A task's sheet** shows the goal it is for, who proposed it and from
  which task, what it builds on and where each of those stands, and why it
  waits; then its packet — each acceptance criterion with its finisher's
  answer, a badge and its note — its result with the holder's *Concerns*
  and *Evidence, as the role reported it* (each command with its exit
  code, what it printed folded) and *What it changed, read by Mother
  Claude* (*What a task changed*), the thread's messages about it and its
  history.
  Until it ends you change its *Priority*, its *Role* (a role, or *Any
  implementer* for a kind) and what it *Builds on (task numbers)* (the
  whole `dependsOn`, saved when you leave the field). A proposal has
  *Accept the proposal* and *Decline* (the note, if any, says why); a task
  whose holder needs something has *Your answer* and *Answer* (the unblock
  with the answer as its note). *Unblock* is left for a task blocked
  otherwise: a wait for the plan or for other tasks ends by itself, so the
  sheet never offers it there.
* **New goal** takes a title and a brief, and the goal starts *planning*
  for the lead to plan. **New task** takes a title, what to do, the goal
  (an open one, or none), the tasks it builds on, acceptance criteria, a
  role or a kind, a priority, a class, files and constraints.

### Goals

What the board's work is for. A goal has a title, a brief (what it is for
and what done looks like), a status, where its plan is written in the
repository (`planRef`: a path Mother Claude shows and never reads), a report
and a history. The lead sets and changes goals with `team_goal`; you do from
the team page or a phone (`/api/teams/{id}/goals`).

| Status | Means | Who moves it there |
|---|---|---|
| `planning` | set; its plan is being written (the default), and its tasks wait | the lead or the user; back to it to rework the plan |
| `active` | its plan is approved: its tasks start as capacity allows | the lead (unless you approve the team's plans) or the user |
| `done` | finished, with a report of what came of it; only once none of its tasks is open — and the lead's, in a team that reviews, once its final review approved it and its finish step is done (*Finishing a goal*) | the lead or the user |
| `cancelled` | dropped; its tasks that had not ended are cancelled with it (their holders are told) | the lead or the user |

* **Your brief is a goal.** A team started with a brief puts it on the
  board, its first line the title, and keeps which goal it became
  (`briefGoal`). A team started before goals gets its brief as a goal,
  *active*, the first time this version runs it.
* **The lead hears of each goal once per conversation**: the brief in its
  first message (*[Mother Claude · team started] The user's brief for this
  team, goal 1 on the board:*), a goal you add while it runs from the loop
  (*[Mother Claude · goal] The user added goal 2 to the board: …*, queued
  behind a turn that runs, held while it starts or a pause holds it), and a
  goal you add while it is stopped starts it. The team keeps which goals
  the lead's conversation heard of (`goalsTold` on its slot); a new
  conversation, or a session that takes the role, hears of every open goal
  (*[Mother Claude · goals] This conversation is new to the team: …*). Each
  goal goes with its whole brief, up to 40,000 bytes in one message (past
  that, by title: `team_goal {"id": n}` reads one), then what to do with it.
  A goal the lead set itself is never told back; what you change on a goal
  it heard of comes as a board notice.
* **A task is for an open goal** of its board (`goalId`); one whose goal
  ended opens again only with its goal, or for another. `task_list {goal}`
  lists a goal's tasks, `team_status` the goals (the open ones, then the
  last five that ended) with their tasks counted.
* **A goal's tasks wait for its plan.** While a goal is *planning*, a task
  of it that nobody holds is not handed out, claimed or assigned: it waits
  (`"wait": {"kind": "goal", "on": [2]}`), and Mother Claude writes that as
  its *blocked* text too (*Waits for the plan of goal 2 to be approved.*),
  which a Mother Claude from before this honours as well. Nobody clears it
  by hand (`409 task_conflict`; the tool says so): the plan is approved, or
  the task gets another goal. The waits are settled after every change to
  the board and once more on each pass of the loop, which also repairs a
  board an older version edited. A task without a goal never waits.
* **Who approves a plan** is the team's choice (`approvals.plan`, *Starting
  a team*):
  * `lead` (the default for a template that does not say, and a team
    started before this): the lead sets the goal *active* once its task
    packets are written (`team_goal {"id": 2, "status": "active"}`), and
    its tasks start.
  * `user` (every built-in template): the lead's *active* asks you
    instead. The goal stays
    *planning* and keeps when it asked (`askedAt`; the history says
    *asked*), and you get a notice on the desktop and a push (*A plan waits
    for your approval*, under the *Plans* notifications). You approve it
    (`PATCH …/goals/{n} {"status": "active"}`) or send it back with what
    to change (`POST …/goals/{n}/send-back {"note": "…"}`: `422
    invalid_goal` without a note, `409 goal_conflict` when no plan waits);
    either way the lead hears of it as a board notice, and asks again once
    it has changed the plan. Meanwhile the lead's `task_create` names a
    goal (a task outside every goal would skip your approval), its
    `task_update` keeps a task in one, and a goal it sets, or opens again,
    starts *planning* even when it says *active*. What you do needs no
    approval: a goal you add or set *active* is approved by you, and a
    task you add may have no goal.
* **An approval names the plan it saw.** While a goal plans, it carries
  its plan's revision (`planRev`: a hash of its brief, its plan file and
  its tasks' packets, worked out at each read and never kept). An approval
  that names it (`PATCH …/goals/{n} {"status": "active", "planRev": "…"}`)
  is refused once the plan changed since (`409 plan_changed`); one that
  names none approves the plan as it is, as before. The goal's sheet names
  it, and when the plan changed while you were looking it says so (*This
  plan changed while you were looking*) and waits for *I read it again*. A
  change to one of its tasks does not publish the goal again, so the
  refusal is often the first word of it; the sheet then reads the goal
  again.
* **Approval keeps the base** (`base`): the commit the team's branch
  (`integration.branch` in the home folder, else what that folder has
  checked out) was at when the plan was first approved — for a goal that
  comes after others, when the last of them is done (*Goals in order*) —
  for the goal's final review. None outside a git repository.
* **The lead may ask you about a goal** (*Questions on a goal*), and **a
  goal may come after others** (*Goals in order*).
* At most 50 goals are open at once and 200 are kept: beyond, the oldest
  ended ones that no task names go first.

### Questions on a goal

What only you can decide about a goal — what the product should do, a
trade-off that costs you something — the lead asks on the goal itself
(`team_goal {"id": 2, "ask": [...]}`, `board::question`), never in a card
or a message: a question is a state of the goal, so it survives a
restart, is answered from a phone as from the desktop, and stays with the
goal as what was agreed.

* **A question** has its text, up to six options (none: an answer in
  your words), whether several may be picked (`multi`), whether your own
  words are welcome beside the options (`freeText`), what its answer
  changes (`why`, required) and the option the lead recommends
  (`recommended`, by its number from 1). The lead asks at most three in a
  call, twelve may wait on a goal at once, and a goal keeps 40, answered
  or not. Each is numbered on its goal and keeps who asked it and when
  (`askedBy`, `askedAt`).
* **The lead asks on any open goal**, mostly while it plans: the planning
  playbook has it read first and ask only what the folders cannot answer
  (*Playbooks*). It withdraws one it no longer needs answered
  (`"withdraw": [3]`, which keeps `withdrawnAt`), never one you answered.
  Only the lead asks; a worker is told to write to the lead instead.
* **You answer** on the goal's sheet (`POST …/goals/{n}/questions/{q}`
  `{"picked": [1], "text": "…"}`): the options by their numbers (one
  unless the question takes several) and what you wrote, one of them at
  least; words alone when it offers no option. A question answered or
  withdrawn already, or on a goal that ended, is `409 goal_conflict`; an
  option it does not offer, two where it takes one, or nothing at all
  `422 invalid_goal`. The answer keeps who gave it (`user (desktop)`, or
  the paired device's name) and when.
* **The lead hears each answer** as a board notice (*[Mother Claude ·
  board] Goal 2 (Password reset): user (desktop) answered question 1
  («Which mail provider?»): «Postmark». No question of yours waits on it
  now.*), with how many of its questions still wait. `team_goal {"id":
  2}` reads every question and answer, and `team_status` counts each
  goal's open ones (`questions`).
* **A plan waits for its answers.** Asking takes back the approval a plan
  waited for (its history says *ask taken back*). The lead asks for the
  approval again — or gives it, where the lead approves plans — only once
  its questions are answered or withdrawn (`409 goal_conflict` meanwhile,
  naming them and how to withdraw them). Yours never waits: you may
  approve what you see.
* **It needs you.** A goal's open questions are one need (`question`,
  with the goal: *The lead asks you about goal 2: «Which mail provider?»
  (and 1 more).*), since its oldest open question, and the lead's asking
  is one push (*The lead has a question*, under the *Questions* setting).
  While a goal that plans waits for your answers, the move is yours, not
  the lead's (*Whose move it is*).
* **On the screens** the goal's sheet says that the lead asks and lists
  each open question under *The lead asks you*: its text, what it
  changes, its options as buttons (the recommended one marked), a field
  for your words where it takes them, and *Answer*. What was answered
  stays under *What was agreed*, a withdrawn one said as such. A goal's
  lane says how many wait for you (*a question for you*), and the need's
  *Answer it* opens the goal's sheet.

### Goals in order

A goal may come after others (`after`, at most 8 of the board's goals):
the lead names them when a goal builds on another's work (`team_goal
{"id": 3, "after": [2]}`), and you do when you add a goal or on its
sheet (`POST …/goals`, `PATCH …/goals/{n}` with `{"after": [2]}`). Add
tonight's three goals, approve their plans, and they run one after the
other.

* **Its plan is not held**: it is written, asked for and approved at
  once. Its **tasks** wait until each goal it comes after is done
  (`"wait": {"kind": "after", "on": [2]}`, its *blocked* text *Waits for
  goal 2 to be done: its goal comes after it.*), after the wait for its
  plan and before the tasks they depend on, and start by themselves once
  the last of them closes as done. A goal no longer on the board is not
  waited for.
* **Its base is where its own work starts**: for a goal that comes after
  others, the team's branch as it is when the last of them closes as done
  (or when its order changes so it waits for nothing), never when its
  plan was approved — else the change of the goals before it would count
  as its own in its final review. The goals that may start then are on
  the dashboard at once, with a history line (*may start*).
* **What it comes after is checked whole** (`422 invalid_goal`): each
  goal once, on this board, not itself, and none that already comes after
  it, through others or not (the cycle is named: *goal 2 → goal 3 → goal
  2*). A cancelled goal is refused (`409 goal_conflict`): open it again
  first, or leave it out. `[]` takes the order away. Only the lead and you
  change it; the goal's history says *comes after*.
* **An earlier goal cancelled later** leaves the goals after it waiting:
  their tasks say *Cannot start: its goal comes after goal 2, which was
  cancelled. Open it again, or change what its goal comes after.* The
  lead hears it once, from that goal's change (*The work of goal 3, which
  comes after it, cannot start now: open goal 2 again, or change what goal
  3 comes after …*), and it is the lead's move until it does one or the
  other. Opened again, the goals after it wait for it again.
* **What the lead hears**: a goal's change says where it stands in the
  order (*It comes after goal 2: its tasks start once that goal is
  done.*), and a goal's close what it lets start (*The work of goal 3,
  which comes after it, may start now.*). `team_status` lists each goal's
  `after`.
* **An older build** keeps a kind of wait it does not know as it came,
  and the task's *blocked* text holds it there: nothing it does lets such
  a task start early, and there only somebody's *Unblock* ends the wait.
* **On the screens** *New goal* offers the open goals under *Comes
  after*; a goal's sheet lists what it comes after (each a link, with
  where it stands) and, while the goal is open, changes it (*Change what
  it comes after*, *Save the order*). A goal's lane says *after goal #2*,
  or *cannot start*, and a task's card *waits for goal #2*.

### Dependencies

A task may name the tasks it builds on (`dependsOn`, at most 16 of the
board's tasks): Mother Claude hands it out only once each of them is
**done** — accepted, not merely finished and in review — and its work is
**in the team's code** (*Merged*, below), so the lead writes a goal's whole
plan at once and each task starts on what it builds on.

* Until then it waits (`"wait": {"kind": "deps", "on": [3, 4]}`, its
  *blocked* text *Waits for tasks 3, 4 to be done.*), and starts by itself
  once the last of them is accepted and merged. A task waits for its
  goal's plan first, then for what it depends on, then for its merges.
* One of them that fails or is cancelled leaves it waiting (`ended`:
  *Cannot start: task 3 ended without being done (reopen it, or change
  dependsOn).*), and the lead is told, once each time that happens: it
  reopens that task, or changes what the waiting one depends on.
* Only the lead and you change `dependsOn` (`task_update`, `PATCH
  …/tasks/{n}`: the whole list, `[]` for none), and nobody clears the wait
  by hand (`409 task_conflict`). A task depends neither on itself nor on
  one the board does not have, nor on one that already depends on it,
  through others or not: that cycle would never start (`422 invalid_task`,
  the cycle named).
* A task an open one depends on stays on the board however many end; one
  no longer on the board (pruned by an older version) counts as done.

### Merged

Done is not enough to build on: a worker's commits sit on a branch of its
own until the lead merges them. So Mother Claude follows a finished task's
work into the team's code (`Task.merge`, `orchestration::merged`), and
until it is there

* the tasks that depend on it wait (`"wait": {"kind": "merge", "on":
  [3]}`, *Waits for the work of task 3 to be merged.*), and nobody clears
  that by hand;
* its goal's final review does not open, so neither do the checks on the
  whole change: they read the team's branch;
* the lead cannot close its goal.

**The lead merges**, by commit: *Merge its work into main: git merge
1a2b3c4d5e6f, as its own Bash call. What builds on it waits for that: task
8.* It hears that with the news that the task is done (or in the answer to
its own approval), reads it among its moves (`team_status`, *Whose move it
is*), is reminded of it once when it sits quiet, and a team whose lead
forgets it stalls visibly (*A role that stops without a result*).

| `merge.state` | |
|---|---|
| `waiting` | its commit (`merge.commit`, where its `task_done` left it) is not in the team's code yet |
| `found` | Mother Claude found it there: the history of the team's branch (`integration.branch`) in the home folder holds it — of the folder's HEAD when the team names no branch; for a role whose folder is another repository, either of the two there |
| `said` | the lead or you said so (`task_update {"id": 3, "merged": true}`, `PATCH …/tasks/3 {"merged": true}`): merged as another commit, which git cannot tell (a squash, a rebase), or not to be merged at all |
| none | nothing to merge: the task changed nothing, worked in a folder its team shares, outside git or in place on another computer; its team merges nothing (its lead changes no files, no role works on a branch of its own); or it ended before Mother Claude followed merges |

The team's code is looked at as a task is done (the lead may have merged it
before it accepted it), whenever the repository's refs change while
something waits, and every 30 seconds besides; the look only reads. A task
opened again has nothing merged until it is done again, at its new commit.
Mother Claude never merges anything itself.

On the board such a task says *to be merged*, and what builds on it *waits
for the merge of #3*; the task's sheet says where its work is (*In the
team's code*) and has *It is merged* for you to say so, and the goal's
sheet names the tasks the lead has to merge.

### Proposals

A worker that finds work beyond its task — a bug elsewhere, a missing
piece, a follow-up — proposes it with `task_create` rather than doing it on
the side. A proposal is a task like the lead's, with these differences:

* **It comes from the task the worker holds** (`parent`; a worker that holds
  several names one, and one that holds none is refused and pointed to the
  lead). It is for that task's goal unless it names another, never more
  urgent than that task (a higher priority becomes that task's), and names
  no model. A role has at most 5 proposals waiting at once.
* **It waits until the lead or you accept it** (`"wait": {"kind":
  "proposal"}`, its *blocked* text *Proposed: waits for the lead or the user
  to accept it.*): nobody is handed it. The lead hears of it (*[Mother
  Claude · board] frontend proposes task 7 for backend: …*), which starts a
  lead that is not running.
* **Accepting it is unblocking it** (`task_update {"id": 7, "blocked": ""}`,
  or `PATCH …/tasks/7 {"blocked": ""}`), after changing what it needs; it
  then waits for its goal's plan or the tasks it depends on, if anything,
  and starts. Declining it is cancelling it (`status: cancelled`, with a
  note saying why). When you approve the team's plans, the lead accepts one
  only for a goal (`goalId`), as it writes its own tasks; what you accept
  needs none.
* The role that proposed it hears the answer while it runs (*[Mother Claude
  · board] Task 7 that you proposed (…) was accepted by lead (lead).*), and
  the lead hears what you decided. The task keeps who proposed it, and its
  history *proposed*, then *accepted*.

A role on another computer proposes the same way: its board calls are done
on the lead's computer, whichever version its own runs.

### Several roles of one kind

Two implementers can share one queue. The roles that name one `kind` in the
template (`"kind": "implementer"`) take the tasks written for the kind:

* **A task names a role or a kind**: `role`, or `kind` instead, never both
  (`422 invalid_task`, which names the team's kinds when the kind is not
  one of them). `task_create` needs one of the two; `task_list {kind}` lists
  a kind's tasks, and `team_roles` and the team's view give each role's
  kind (`kind`). A kind's task counts in the queue of each of its roles.
* **The first of them that is free takes it, and keeps it.** Mother Claude
  hands it to a role of the kind that runs with nothing to do first, else
  starts one that is stopped, as capacity allows; one pass of the loop
  never hands a task to two roles. The role that took it is written on the
  task (`role`, its history *role*), so a task sent back returns to that
  role and its worktree, even while another of the kind is free. A role of
  the kind may claim it too (`task_claim`), a role of another kind may not,
  and a task the lead gave another role meanwhile is not handed out.
* **The lead or you give it back to the kind** (`task_update {"id": 4,
  "kind": "implementer"}`; whoever held it lets go), or to one role
  (`role`): to another of the kind, it stays a kind's task; to a role of
  another kind, or of none, it is that role's alone.
* **One folder for all of them**: a kind's task is done in the folder of
  whichever role takes it, so the template gives them one folder, and each
  a worktree of its own (*Templates*).
* The lead's charter lists the kinds and their roles; a worker's names the
  others of its kind.

A Mother Claude from before this hands a kind's task to nobody (it knows
roles only): give the task a role there.

### Results and what a task needs

A worker reports on the board as before, with four more things to say:

* **Concerns.** `task_done` takes `outcome: "doneWithConcerns"` with its
  `concerns` (at most 5, a sentence each): what is not right, or what it is
  not sure of. Such a task goes to the lead's review with them, whether or
  not the team reviews, and its history says *(with concerns)*. Concerns
  given with `done` make it done with concerns; `doneWithConcerns` without
  any is refused. The lead's own `task_done` with concerns is done.
* **Evidence.** `task_done` takes `evidence`: the commands it ran to check
  the work, each with its exit code and the end of what it printed (the
  last 5 commands, each output's last 2,000 characters; nothing else a
  caller sends is kept). It is the worker's claim, shown as such: Mother
  Claude ran none of it. The lead hears how many commands came with the
  task and reads them with `task_get`. The one evidence Mother Claude
  verified is its own run of the gate (`verified: true`, *The gate*); a
  `verified` a caller sends is dropped.
* **Acceptance answers.** A task's packet numbers its acceptance
  criteria, and `task_done` answers each by its number: `"acceptance":
  [{"item": 1, "status": "passed", "note": "npm test: 13 passed"}]`, the
  status `passed`, `failed`, `blocked` or `notRun`, the note what showed it
  (at most 2,000 characters). Each criterion is answered once; a number the
  task does not have, or answers on a task without criteria, are refused.
  `outcome: "done"` on a task with criteria needs every one answered as
  passed, or the refusal says which did not and that the honest outcome is
  `doneWithConcerns`, with its concerns, or `failed` — but only from a
  finisher whose conversation was told so (the charter's revision 7,
  `charter::knows_acceptance`; the lead too, when it finishes a task
  itself): a role that started before hears of it in its next start's
  *team update* block, and finishes as before until then. Like the
  evidence, the answers are the finisher's claim: the task's sheet lists
  them by criterion (*The answers are its role's, given when it
  finished.*), the lead hears how many passed, and the reviewer's packet
  says which did not.
* **What it needs.** A worker that cannot go on says what it needs with its
  question: `task_update {"id": 4, "blocked": "Email or username?", "need":
  "decision"}` — `context` (something it does not know), `decision` (a
  choice that is not its own) or `access` (to a system, an account or a
  secret). The task keeps the need while its question stands (`"wait":
  {"kind": "need", "need": "decision"}`, its *blocked* text the question;
  given back, it is handed to nobody meanwhile). The holder or the lead
  says what a task needs.
* **The lead answers it** (`task_update` with `blocked: ""` and a note, or
  `team_send`) — **or passes it on to you** when only you can answer it
  (`task_update {"id": 4, "askUser": true}`, the lead's alone, refused when
  no question stands). A need for **access** comes to you at once. Either
  way the task says so (`"askUser": true`, history *asked*), the dashboard
  shows a notice, a paired phone gets *A task needs your answer* (the
  *Questions* notification setting), and the worker is told to wait.
* **You answer on the board**: unblock the task with a note (`PATCH
  …/tasks/4 {"blocked": "", "note": "Email."}`). The worker hears the
  answer, and the lead that you gave it (*[Mother Claude · board] Task 4
  (frontend): user (desktop) answered what it needed: «Email.».*). The
  answer ends the need, and so does the task's end.

### A task that looks again later

Some work waits for something outside of the team that nobody on the board can
answer for: a render, a deployment, a sign-off in another app. The role that holds
the task sets it aside until a time (`board::aside`):

```
task_update {"id": 5, "later": "30m", "note": "waits for the second sign-off"}
```

* **How long**: from `5m` to `7d` (`2h`, `1h30m`, `1d`), said again each time it
  wants to wait longer. The note says what it waits for, and is required: the role
  reads it again when the time comes.
* **Meanwhile nothing runs for it.** The role keeps the task and takes no other
  one, whoever starts it or hands it one (`Board::aside_of`), unless it says that
  it can (next point). Nobody is asked or reminded, the team is not
  stalled, and the role's session may be stopped as an idle one is. The board says
  *looks again at 14:30*, and why (`wait: {kind: "later", until, note}`).
* **`"takeNext": true`** with `later`: it can do another of its tasks meanwhile
  (`Wait::take_next`). It is handed its next one at once, and this one comes back at
  its time beside that, with a word that both are its own. Whenever one of them
  ends, waits or is taken away, it is told which it goes on with, and once one is left
  alone its session takes that one's model and effort
  (`delegation::follow_session`). What the session uses counts for one of them at a
  time, the one it was handed or that came back last (`board::at_others`, an outcome's
  `without`). Its word
  stands until it says otherwise (`false`) or the task is another role's, however often
  it sets the task aside (`Task::takes_next`). A role keeps five so at most
  (`board::ASIDE_MAX`), and one with a checkout
  of its own none: a worktree, or a copy of the project on another computer, holds
  what it has of the first task, and the next would land on top of it. Two such
  pieces of work there are two roles of one kind (*Several roles of one kind*).
  In the folder it shares, what both changed is in the range of each: none of the
  other's files counts as outside a task's packet, and which task some of it may be
  of is said (`changed.meanwhile`).
* **At its time** the task goes back to the role with the note, in the same
  conversation: said into its session, or in the packet its session starts with
  again. Until it says something of the task, a session that starts anew hears of
  it too (`Task.look`); one that stops with nothing said is asked once whether it
  still waits, or for its result. A team that is paused or stopped then does it when
  it goes on. However often it is set aside, its history has one line for as long as
  nothing was worked on in between.
* **Sooner** when somebody says so: `"later": "now"`, the holder's, the lead's, or
  yours (*Look now* on the task, with a note if you like).
* **When it waits for you**: `"forUser": "Sign off the script:
  https://studio.example/films/a"` with `later` says in a line what you do elsewhere
  for it. It stands under *What needs you* in the role's words, with its address as
  a link, and you are told once. There is nothing to answer: *Done* there is
  `"now"`, so that the work goes on at once, and the role reads that you say it is
  done, with the line it asked it in; pressed on a screen that still shows what it
  asked before, it is refused with what it asks now (`toldAt`). It stays on your list however often the
  role sets the task aside meanwhile, also when it leaves the line out, until you
  press *Done*, or the role says it is done (`"forUser": ""`) or asks for something
  else — a question in between, or its session starting again, does not lose it. A
  role that goes on working for more than ten minutes after its time waits for you no
  more, until it says so again. Not done after all, the same line is news again.
* A question (`blocked`) takes the place of the time, and a task that waits for an
  answer is not set aside from it. Given to another role, or back to the board, it
  goes on at once; so does one an older Mother Claude unblocks. A role whose lead's
  computer has an older Mother Claude is told that its board sets nothing aside.
* The time it was set aside is counted by itself (*Where the time goes*).

A role on another computer says these only once that computer's Mother
Claude takes them (*A role on another computer*; acceptance answers once
it lists `teamBoard3`, setting a task aside once it lists `teamLater`). A Mother Claude from
before this keeps a task's need as its *blocked* question, and a task
finished with concerns in review.

### Rulings

The lead decides rather than let the work stall, and says so: a **ruling**
records what was decided, why, and what it costs if it is wrong.

* **On a task or a goal**: `task_update {"id": 4, "ruling": {"decided":
  "Email sign-in only", "why": "No OAuth app yet", "costIfWrong": "A day to
  add one"}}`, or `team_goal {"id": 1, "ruling": {…}}` (on a goal that is
  set, never one being set). You rule the same way (`PATCH …/tasks/4` or
  `…/goals/1` with `ruling`). Each part is needed; a worker never rules (it
  says what it needs instead).
* **Who hears it**: the session that holds the task, whoever ruled; the
  lead, your rulings. No phone notification: a ruling is a record, not a
  question.
* **The board keeps them** (the last 200, oldest first), each with when,
  who, the task and its goal then, or the goal. The task's or the goal's
  history says it whole (*ruling*). `GET …/decisions` lists them (`?goal=1`:
  given on the goal or on a task of it; `?task=4`), and a goal's are listed
  with its report: `team_goal {"id": 1}` gives the lead its goal's with
  it. What the lead wrote in the report stays as it wrote it.

### Where a task's code comes from

A role in a worktree of its own starts every task from **the team's newest
code**: the tip of `integration.branch` in the home folder, else the commit
the folder is at (a role whose folder is another repository: the commit
that one is at). Mother Claude reads where its worktree is as it hands the
task out (`code::bring_up`), and the packet opens with the git commands
that bring it there, which the role runs itself, each by itself:

| Its worktree holds | It runs |
|---|---|
| that code | nothing |
| nothing of its own besides | `git merge --ff-only <commit>` |
| finished work of its own that is not merged yet (done, or waiting for the lead's look without a review stage) | `git merge --no-edit <commit>`: that work stays under it |
| work that was not taken (a cancelled or failed task, commits outside any), or that nobody accepted yet (another task of its at a review stage, or sent back: *Review stages*) | `git branch mother-claude/kept/<role>-<task>`, unless another branch holds it, then `git reset --hard` to the code, or to its finished work and the merge above |
| for a task that **goes on** (sent back): anything but that task's own work so far | the same, to that work: what its role did for others since is kept on the branch |
| files changed and not committed, or ones git does not know that the code has too | `git add` and `git commit` first, then as above: that commit is on the kept branch as well |
| for a **review** or a test of somebody's task: anything but the commit under review | `git reset --hard` to that commit (its own commits kept as above); a goal's final review: where that round's change ends |

So nothing of the role's is lost, and nothing that was turned down slips
into its next change. (A branch of a worktree counts for nothing here: its
role moves that on too.) Nothing goes on git's stash, which every worktree of
the repository shares: yours would be next to it. The task keeps the commit,
where the worktree was and the commands (`start`: `tip`, `from`, `commands`;
on its sheet, *The code it starts from*), and its history says what was kept
apart and where. A worktree in the middle of a merge or a rebase gets no
command (`busy`): its role ends that first.

**Exactly these commands need no permission card**: Mother Claude wrote
them, and the guard's callback (*The guard*) lets them run — to the letter,
in that worktree, by the session that holds the task, each in its turn and
only while it drops nothing (a reset waits until what it leaves is on its
branch, and never runs over changes nobody committed or files git does not
know); another commit, a
chained command, another folder or a later try is asked about like any
command ([PERMISSIONS.md](PERMISSIONS.md), *Teams*). In a repository with
hooks each turns them off (`git -c core.hooksPath=/dev/null …`), and where
its configuration names a merge driver, a filter other than Git LFS's or a
file monitor they are asked about too: what runs unasked is git alone,
never a script a worker may have changed.

* **A finish without that code is refused** (`behind`): *Your work does not
  hold the code this task starts from … Bring it in: git merge --no-edit
  …*, never the command that would drop what it did. `failed` is never
  refused.
* **Each task is a line of its own** (`orchestration::lines`): who merges a
  task by its commit gets that task and what was accepted before it, or
  hears what else comes along.
  * Work that nobody accepted and that the task was not to hold (`start`:
    `apart`: its role's own at a review stage or sent back, or another
    role's that its worktree had reviewed) refuses its finish (`carries`),
    with the commands that move its own commits off it: a branch that keeps
    all of it, a reset to the code it may stand on, and `git cherry-pick` of
    the commits this task made — never a merge, and none that the team or
    another task made. What the team's code holds by then is no other work.
  * Whatever else its work holds that the team's code does not is kept with
    it (`work`: `along`, also from one round to the next): the lead, told to
    merge it, hears first which of that is not accepted — *task 1 (…), which
    was sent back*, or commits its role's worktree held before and no task
    has. That is how work without review stages, where each task stands on
    the last one, stays the lead's to judge.
  * A finish in the middle of a merge, a rebase or a cherry-pick is refused
    too (`under_way`): the commit there may be only a part of the work.
* **A task that goes on** — sent back from its review, or given back and
  taken again before its role did anything else — goes on from its own work
  so far, whatever the team merged since: a command only when its worktree
  left that work, or did other work on it since.
* A session that starts again while its role holds a task is told what it has
  not run yet, wherever it stopped among the commands.
* A role without a worktree works in its folder as it is; so does, as
  before, a worktree in a team that merges nothing (its lead changes no
  files) and one of a session started elsewhere, whose folder may be
  anything.

**On another computer** a role's worktree is Mother Claude's own copy, so
Mother Claude sets it itself, at every hand-out (`roles::lead::renew`,
`POST /peer/teams/roles/{binding}/code`; the capability `teamFreshCode`):

* The commit is sent — the team's newest, the task's own work when it was
  sent back, or the commit under review — as a small bundle of what that
  computer lacks, and the worktree is set to it, the files git ignores kept.
  Its packet says so: *Your worktree is at the team's newest code
  (1a2b3c4d5e6f): Mother Claude set it there for this task, so a file you
  read before may have changed since.*
* While its session runs, that happens between two turns only: never while
  it works, asks something or runs something in the background (`409
  role_busy`, tried again a few seconds later), and it takes no message
  meanwhile (`409 session_restarting`). Until its code is there the role
  counts as *starting* for the launcher, and the task stays on the board;
  its card on the team page says which task's code is on its way (`handing`).
  A transfer that fails is the role's last error, tried again a minute
  later.
* **What it did for a task it lost** — cancelled, or given to another role
  half way — comes back first, as that task's own branch (the commits and
  what was not committed), and only then does the worktree leave it. A
  rebase it left half done goes back to the commits it began with first, and
  of a merge the files come as they are, conflicts and all. What a review
  leaves there (a test's output) is nobody's work, and goes; what a role
  that may change files did after one, for a message of yours, comes back on
  the role's own branch (`mother-claude/<computer>/<team>/<role>`).
* A computer that does not list `teamFreshCode` (before v0.22.0) gets the
  commit as its session starts, and hands a running one its next task on
  the code it has: its page in **Computers** asks for the update.
* A role that works **in place** in a folder of another computer is left
  alone: that folder is not the team's to move.

### A task's diff

What a task's work changed is read by Mother Claude with git, between
two commits it read itself (`orchestration::work`, `machines::code`
`head_state` and `range_diff`) — never a branch, a commit or an option
anybody names. The task keeps them as `work`:

* **Where its work starts** (`base`), kept as the task is **first** handed
  out (assigned when its session starts or wakes, or claimed): the code it
  starts from (above), so the diff holds this task's work alone. Under a
  merge into its role's finished work, that is the merge, which its
  `task_done` finds (`code::came_in`); a role that changed something before
  it ran the merge has its diff start before that, so it shows more, never
  less. A role without a worktree of its own here: what stands in its folder,
  which other roles share (`shared`, *Work in a shared folder* below).
  A later round, after a send-back or a release, goes on from the same
  base; one never finished that begins anew elsewhere starts there. A task
  first handed out before Mother Claude kept this has none, rather than one
  that would leave its first rounds out.
* **Where it ends** (`head`): the commit the checkout is at when the task
  is finished (`task_done`). A worker that leaves tracked files changed
  and not committed **in its own worktree** is refused (`uncommitted`:
  *Commit your work first …*, naming up to 20 of them), since its review
  reads commits; `failed` is never refused. When the lead finishes such a
  worker's task they are recorded (`dirty`) and the diff says it does not hold
  them. What a role leaves in a folder it shares is in the diff.
* **Work in a shared folder**: a role beside others commits nothing by itself,
  so at each task's start and end Mother Claude keeps what it left there, new,
  changed and removed, as a commit of its own (`machines::code::keep`,
  `refs/mother-claude/work/<team>/<role>` in the project's repository: on no
  branch, gone with the team; the checkout and its index stay as they are).
  Only the role's own files go in, by its paths and what its team owns. Of a
  file that usually holds a secret, of one over 10 MB (or past 50 MB in all)
  and of one a filter of the repository's keeps (Git LFS, git-crypt), only that
  it changed: the diff shows it as a changed binary file. When nobody can say
  what a role left (more than 2,000 files, git failed or took too long), no end
  is recorded, and the diff says so rather than show nothing. The diff between
  the two shows the role's files alone, whatever the others leave or commit
  beside it meanwhile; a role that may change everything there has the others'
  in it too, and the diff says so. The lead commits a task's files as it accepts
  it (its charter says so), and a goal's diff, which holds commits alone, names
  what its tasks changed and nobody committed. (In a folder of another computer
  nothing is kept: there the range runs between commits, and says what it does
  not hold.)
* **A role on another computer, in a worktree of Mother Claude's**: its
  range starts at the commit that worktree was set to for the task, and
  ends at the commit its `task_done` brought back (*A role on another
  computer*), which holds what it left uncommitted, so nothing is refused
  or left out. A `task_done` that brought nothing back records nothing.
* **A role in a folder of another computer** keeps its work there, and is
  read there, by that computer, as a role here is read here: where its
  checkout is when the task is first handed out (at its session's start,
  as the launcher hands it its next task, or a claim it makes) and at its
  `task_done`, where a worker in a worktree of its own commits first, as
  here. This computer's board keeps both commits; the diff between them
  is read in that folder, on that computer, when you or a member ask
  (`POST /peer/teams/roles/{binding}/diff`, with its *Run* and *Drive*
  permissions for this one), and comes back as a diff read here does
  (`computer`, the `folder` there). While that computer can't be reached,
  or runs a Mother Claude that does not read it yet, there is no diff
  (`409 diff_elsewhere`, saying which).
* **A folder that is not a git repository** has no diff: the answer is
  `{"git": false, "changedFiles": [...]}`, the files its role said it
  changed.

`task_diff {"id": 4}` (any member; read-only) and `GET …/tasks/4/diff`
answer with the task, the two commits, how many commits are between them
(`commits`) and whether the base is in the head's history (`linear`; not
after a rebase), then every changed file (`path`, a rename's `from`,
`change`, lines `added` and `removed`; at most 1,000 listed, `filesTotal`
counts all) and each file's patch, ten lines of context, as far as a byte
budget allows: `max`, 60,000 by default, at most 200,000, 0 for the list
alone. Patches that fit are given whole in git's order and the rest are
named in `omitted`; only when none fits is the first cut at a line's end.
`files` (at most 20; `?file=` once per file over HTTP) asks for those
files' patches, by either name of a rename; one the range did not change
comes back in `notChanged`. While the task is open the head is where its
role's checkout is now (`now`). `notes` says in words what to keep in mind.
`task_diff {"goal": 1}` and `GET …/goals/1/diff` give a goal's whole change:
from where the team's branch was when its plan was approved (`Goal.base`)
to where it is now — once the goal is done, to where its work ended when it
closed (`finish.commit`: the commit its final review approved), since the
branch goes on with the team's later goals. While it is open, a note names the
files its tasks changed in the home folder their roles share that nobody
committed yet, as Mother Claude read them: never the user's own.

Git runs as for a move (argv only, an empty hooks folder, no optional
locks), with `--no-ext-diff --no-textconv` and, for the status of a
checkout, every clean, smudge and process filter its configuration names
turned off: the repository's configuration is the role's to change, and a
`diff.external`, a diff driver's command, a `textconv` or a filter there
would have Mother Claude run a program of its choosing. A path asked for
is a relative path with no `..`, follows `--` and is matched literally. At
most 16 MiB of patches is read; git is stopped there.

### What a task changed

At each `task_done`, before the board takes the finish, Mother Claude
reads that range itself — between the commits the board is about to keep,
never a list the finisher gave (`work::changed_of`) — and keeps its
summary with the result (`changed`): how many files changed and the lines
added and removed in them, the first 50 files by name, and the ones that
match none of the files the task's packet names (`outside`: the first 20,
`outsideTotal` all of them; none when the packet names no file). One the
packet has delivered (*Deliverables*) is named by that. A
packet's files match as the guard's paths do (*The guard*): from the
repository's top or from the role's folder below it, a renamed file by
either of its names, without case on Windows only. In a folder it shares, a file
another role may change is never counted as outside, and none is where another
may change everything; when one of its files may be another's, that is said
(`beside`).

It is a fact for the lead and the reviewer, never a refusal: a lock file
or a test beside the change is an honest extra. The lead's notice counts
what Mother Claude read (*3 files changed by Mother Claude's read, 1 of
them outside the files its packet names*) in place of the role's list; the
reviewer's packet says it in a line (*Mother Claude read its change: 1
file, +2 −0. 1 of them is outside the files its packet names: package.json
— check why it changed.*), and that nothing changed when nothing did. A
role in a folder of another computer is read there, inside its
`task_done`, which waits up to 15 seconds for it. When nothing can be read
(no repository, a commit not recorded, git failing) nothing is kept, and
the role's own list stands. The task's sheet shows it under *What it
changed, read by Mother Claude*: the files and lines, their names, and
those not among the files its task names.

### Deliverables

Where a task's work is a document, a report or an asset rather than a
change to code, its packet names the files it must leave
(`deliverables`: at most 10, relative to its role's checkout — its
worktree, else its folder — with `/` between folders; never absolute,
with `..` or in `.git`). The lead names them in `task_create` and changes
them with `task_update` (the whole list, `[]` for none), you when you add
a task (`POST …/tasks`, `PATCH …/tasks/{n}`). The lead of every built-in
outside the software category is told to name them, and the planning
playbook says when. The packet lists them and says how they are checked.

* **Mother Claude checks them at `task_done`**, before the board takes
  the finish (`work::delivered_of`). Where the role commits its work (a
  worktree of its own here, work brought back from another computer), in
  the commit the board records: there, a file (not a link or a
  submodule), not empty, and not as it was where the task's work started.
  Elsewhere (a folder the role shares, one that is no repository, a role
  in place) each file as it is in the folder, inside it once its links
  are resolved, not empty, and *unchanged* only when last written two
  minutes or more before the task was first handed out (a clock elsewhere
  may be a little off). Where nobody else writes — among the role's own files,
  or a paper of the lead's — a file written ahead counts from when the task was
  planned: a role does what it can of its next piece of work while it waits for
  this one. So does what a task delivers that its lead finishes without handing it
  out. What another task that names the file by its path left there stays that one's:
  it counts only once written since that one was done with it (`work::ahead_since`),
  and not as that one delivered it. The file's SHA-256 is kept when it is known in time (all of
  them together get 8 seconds: a large film takes longer, and is found there all
  the same; `code::hash_within`). A role in place
  on another computer is checked by that computer (`teamDeliverables`;
  *A role in a folder of another computer*); without it, or when the
  check cannot run, a file reads as *not checked*.
* **`done` needs each one there.** With one missing, empty, unchanged or
  no file, outcome `done` is refused with which and why: `doneWithConcerns`
  or `failed` is then the honest outcome. A file not checked never
  refuses.
* **What was found stays with the result** (`delivered`: each path, its
  state — `ok`, `missing`, `empty`, `unchanged`, `notAFile`,
  `notChecked` — its size, and the object or the SHA-256 it was read
  from). The reviewer's packet and the lead's notice say it in a line
  (*Files it delivers, as Mother Claude found them: docs/report.md (12
  KB); docs/notes.md is missing.*).
* **Reading one** (`GET …/tasks/{n}/deliverables/{k}`, `k` from 1 in the
  task's order; `orchestration::deliverables`) goes by the path the board
  kept, never one a request names, and only once the task is finished and
  its check found the file there. From a commit it is the object the
  check recorded, whatever the folder holds now — of a file kept with Git
  LFS, the file as LFS has it here, never the text that points at it nor another
  in its place (`409 not_delivered` for one it has not fetched); from a folder it
  is the
  file as it is now (on its computer for a role in place, `POST
  /peer/teams/roles/{binding}/deliverable`), said changed when its SHA-256
  or its size differs from what the check kept (`changedSince`). The answer is
  `{task, n, path, size, from: commit|folder, kind, mime, …}`: UTF-8
  `text` up to 256 KB (`format`: `markdown` for a `.md`, else `plain`),
  or a PNG, JPEG, GIF or WebP `image` up to 5 MB, told by its first bytes
  (`data`, base64). A film (`video`: MP4, WebM) or a recording (`audio`:
  M4A, MP3, WAV) is played, and any other `file` only named, with `why` it
  is not shown: a web page (by its name or its first bytes) never is.
  Never either: a file whose name usually holds secrets, also where a link by
  another name leads to it, or one in a
  config directory or Mother Claude's data folder. The refusals: `404
  deliverable_not_found`, `409 not_delivered` (not finished, not found
  there, or gone since), `409 deliverable_elsewhere` (its computer cannot
  be reached, or cannot read it yet), `403 deliverable_refused`, `422
  read_failed`; and `413 deliverable_too_large`, `415
  deliverable_not_shown` for a file on a computer that hands over no
  larger one yet.
* **Playing one, and saving any** (`GET …/deliverables/{k}/open`,
  `server::media`). A player asks for a file in parts, so that one can
  jump in it, and sends no sign-in. So the page asks for an address first:
  `{url, mime, size}`, one that stands for this file alone, for whoever
  asked and the way they came (the LAN, a tunnel, this computer). It ends
  an hour after its last use, after twelve in any case, with the device's
  pairing (also in the middle of an answer), and as soon as the file is
  another one (`409 media_changed`); opened again, a file goes on playing
  where it was opened before. The file is served from where it is, whatever
  its size; one of a commit
  is taken out of the repository first, and one on another computer brought
  here in parts (`{coming: {have, size}}` meanwhile; the capability
  `teamDeliverableBytes`) — of either kind, up to 4 GB —, both kept in `<app data
  dir>/shown/` for a day after their last use, 8 GB of them at most. A transfer
  that stops goes on from there when it is asked for again, which the page does by
  itself, a few times without getting further. While that computer cannot be
  reached, the file its check found is played from here, once it came. It comes
  only once somebody asks for it (*Bring it
  here*, *Save as…*): until then the answer names the computer that has it
  (`elsewhere`). What no player plays is only ever sent to be saved.
* **On the screens** *New task* takes *Deliverables (one per line)*. A
  task's sheet lists them under *Deliverables* with what Mother Claude
  found (*Delivered*, *Missing*, *Empty*, *Unchanged*, *Not a file*, *Not
  checked*, each saying why) and, for one delivered, *Read*: Markdown
  rendered as on a session's page, plain text, the image, or a player for
  a film or a recording, with where it was read from and whether it
  changed since. A film goes on while its task changes, unless the file
  did, and where it was when its address ended meanwhile. Where a player
  cannot read it in parts (a tunnel's own page in between, a certificate it
  does not take), the page gets a film of up to 200 MB whole and plays that.
* **Taking one with you.** A text is copied as it was written (*Copy
  text*), a picture as a picture (*Copy picture*, always PNG, to paste into
  another app or a page), and any file saved, whatever its size (*Save as…*:
  the system's dialog on the desktop, a download elsewhere). The desktop
  also shows it in Finder or
  File Explorer, a file Mother Claude does not show too (`POST
  …/deliverables/{k}/reveal`): where its role's folder has it now, in the
  role's worktree while that work waits to be merged. Work no folder here has
  yet, as a role's on another computer before the lead merges it, is saved
  instead: never the file as it was before. Mother Claude opens none.

### A goal's results

A goal's sheet lists every file its tasks delivered in one place
(*Results*), each with its role and task, read and taken as above: a
campaign's posts and pictures, a report's chapters. Only what Mother
Claude's check found is there, of a file delivered again the newest (one of
a task that failed or was cancelled takes no other's place), and one whose
task is not done yet says *not accepted yet*. The first six are open. It is
read from the board at each look and kept nowhere.

### Review stages

A template may name the stages a worker's finished task goes through
before it is accepted (`review.stages`, at most four, in order):

```json
"review": {"stages": [
  {"id": "peer", "by": "implementer", "focus": "error handling"},
  {"id": "final", "by": "lead"}
]}
```

`by` is who reviews there: a role, a kind (any role of it), `lead` or
`user`; `focus` (at most 500 characters) is what the reviewer looks at;
`classes` the task classes the stage reviews (none: every class; `other`
takes a task without a class too, as the router has it; of a stage with
`finalOnly`, the work a goal must have for it); `paths` (at most
20 globs, from the role's folder, matched as a packet's `files` are) the
files it is for: the stage takes a task only when the task changed one of
them — or when Mother Claude could not read what it changed, the safe side
(`ReviewRule::stages_with`). A security reviewer for `server/auth/**`,
nobody extra for a typo. A stage that does not take a task is skipped as a
class it does not take is; a goal's final review goes through every stage, but
for one that is its alone and for other work (next).
**`finalOnly: true`** makes a stage the final review's alone: a tester that
tries the whole change on its system once, instead of every task. No task
goes through it, and its `paths` are ignored. Its `classes` say which goals
it is for: one of whose done tasks one was of such a class, or of none that
anybody named (it may be such work) — a tester has nothing to try in a goal
that only found something out (`Stage::takes_goal`, `Board::final_stages`).
The stage a review stands at stays its stage, whatever its tasks are called
since. Without classes it is for every goal. A Mother Claude
from before v0.22.0 has it take the tasks as well, and one from before
v0.30.0 has it read every goal: more is reviewed there, never less.
A task no stage takes is reviewed as on a team without stages
(`integration.review`), and the lead's own tasks go through none. The
board enforces them (`orchestration::board`), never a prompt:

* **A review is a task.** At a stage a role or a kind gives, Mother Claude
  opens a review task (class `review`, `reviewOf` the task, the stage's
  role or kind, the task's goal and priority), which the launcher starts,
  wakes, resumes and idle-stops like any other, and which the router gives
  its model for reviews. The loop checks every pass, so one cancelled or
  lost to a restart is opened again; for a role on another computer whose
  work is still on its way here, it waits up to ten minutes for it.
* **Never the role that did the work.** A review task is never handed to,
  nor claimed by, the role whose work it reviews (`denied`). A stage that
  would be that role, a kind with no other role that can run, or a role
  that cannot run (its folder left out) is the lead's.
* **A role goes on while its work is in review** when that is safe
  (`work::goes_on`): a worker in a worktree of its own on this computer, in a
  team whose lead merges. It is handed a task that builds on none of its work
  in review (whatever builds on one of them waits for its merge anyway),
  whose first commands set the worktree to the team's newest code *without*
  that work, which stays on a branch (`mother-claude/kept/<role>-<task>`):
  each task is a line of its own, so its diff and its merge bring nothing of
  another (the lead merges by the commit it is told, never by a role's
  branch). What comes back from its review waits for the task at hand, is
  taken before anything new, and its commands then bring its own work back; a
  review of a colleague's work comes next, as others wait for it. **Two in
  review are enough** (`board::REVIEWS_AHEAD`): then it takes nothing new, as
  what a review finds may hold for the next task too.

  A task's lead has to know that it names all it builds on, the role's own
  earlier ones too: before, their order was enough. So only a task written or
  changed since the lead's conversation heard so goes ahead
  (`RoleSlot::ahead_since`: a lead under way hears it at its next start), and
  one the role proposed itself on the way never does while the task it came
  from is open. **Nothing comes along by mistake**: a finish that holds work
  nobody accepted is refused, with the commands that take it out (*Where a
  task's code comes from*). What git cannot tell is not handed out yet.

  The reviewer, and the lead at its stage, are told the commit to read, as the
  worktree may hold other work by then. Every other role **takes only reviews
  until the verdict**, as its next commits would land in that task's diff.
  Without stages it goes on, its next work on top of the last — and the lead
  hears which earlier one, not accepted, comes along with a merge.
* **The verdict**: `task_review` for the review task's holder; for the
  lead at the lead's stage, and on a team without stages; for you at the
  user's stage and at the lead's (`POST /api/teams/{id}/tasks/{task}/review`,
  the task's sheet). It is `approve` or `changes`, with `spec` (`ok`,
  `missing` or `extra`: does the work do what its packet asks), a summary,
  up to 30 findings (`severity` `critical`, `important` or `minor`, `file`,
  `line`, `text`) and up to 10 things it could not check (`cannotVerify`).
  Changes needs a critical or important finding, or a spec that is not
  met; an approval never comes with a critical finding or an unmet spec. A
  ruling may go with the lead's or your verdict (*Rulings*). The verdict
  ends the review task (its result says it) and stays on the task
  (`verdicts`, the last eight), with the commit its work was at:
  `task_diff {"id": …, "from": "lastReview"}` reads what changed since.
* **A verdict names the commit it read** (`head`, as `task_diff` gave it:
  whole, or its first seven characters at least). Once the task's work
  moved on from it — its role finished it again meanwhile — the verdict is
  refused before anything else in it is checked (`409 work_moved` on the
  route; the tool says to read it again with `task_diff`). A verdict that
  names none is taken on the work as it is, as before; the review playbook
  tells reviewers to name it. The task's sheet always does: the commit its
  work was at when the sheet showed it, kept until you say you read it
  again. When the work moves on while you look (a frame tells it, or the
  refusal), the sheet says *This changed while you were looking*, keeps
  your verdict as you typed it, and takes it once you press *I read it
  again*.
* **Approved**, the task goes on to the next stage, or is done after the
  last. **Changes** sends it back to its role (`todo`, nobody holding it;
  recorded as a failed gate), and its next packet carries the findings;
  done again, it resumes at the stage that sent it back, its `round` one
  higher. Reopened once it was done, it goes through every stage again.
* **A bounded loop.** The work gets `maxRounds` rounds (three when the
  template does not say) from its role's conversation. Sent back in the
  last of them, or in the round after, it goes to **a new session of its
  role** (`fresh`): the role's session stops once it is between turns, and
  the next one starts without `--resume`, in the same folder or worktree —
  it finds the work as it was left — one step higher on the router's
  ladder than the role's conversation would run (the task keeps that step
  as its own escalations), its packet saying that it takes the task over.
  Nobody claims such a task back by hand meanwhile; given to another role,
  it goes to that role as any task does, and a role whose session Mother
  Claude does not start goes on with it. Sent back after those two rounds,
  it stays at its stage for **the lead's ruling** (`needsRuling`: the
  reviewer's changes are kept as its verdict): the lead gives its verdict
  with a ruling (*Rulings*) — accept the work as it is, or send it back
  with what to do, to the session it has — or cancels it, splits it or
  gives it to another role. A verdict of changes from the lead past those
  rounds carries a ruling too; yours may.
* **With stages the lead accepts only at its own last stage**: its `done`
  is its approval there (recorded as a verdict) and refused elsewhere, as
  is its `done` on a task a worker still holds. You may accept a task at
  any stage (`done`), which ends its open review task, or send it back
  (`todo`).
* **A review task is Mother Claude's**: its role, kind, class, goal and
  what it depends on can't be changed; only its verdict ends it as done
  (`task_done` is refused on it, and so are `done` and `failed` by hand).
  Cancelled, its stage gets a new one; one whose task no longer waits for
  it (sent back, accepted, cancelled) is cancelled, and its holder told.
  It is part of its task's review, never work of its own: the board's
  counts leave it out (the team page and the Teams list, `team_status`),
  and the board shows it under its task.

The lead hears of a review where it acts: a task at its own stage (with
what to read and how to answer), a ruling due, a task approved and done,
what you rule. A task at a role's, a kind's or your stage, and a
send-back — one to a new session too — reach it only while it runs: they
never start it. A review task's own start and end are
no news. The phone hears of a task waiting at your stage or the lead's,
and of every task done. Each round's end goes to the scheduler with its
`reviewRound` (*How delegation works*).

### The gate

`integration.gate` is the command a task's work must pass (`npm test &&
cargo test`). The lead runs it before a merge, as its charter says
(`gateRunner: "lead"`, the default, and every built-in's but End-to-end
delivery's) — or, with
`gateRunner: "auto"`, **Mother Claude runs it** on every task a worker
finishes (`orchestration::gate`), between its `task_done` and where the
task goes next:

* **Where and when.** In the role's own worktree on this computer
  (`<folder>/.claude/worktrees/<role>`), at the commit it is at (the run
  records it), through what runs another computer's commands
  (`machines::work::shell`): this computer's shell (zsh on a Mac,
  PowerShell on Windows: the command is written for it), a scrubbed
  environment, the whole process tree ended on a cancel or a timeout. One
  gate at a time on a computer, the one that waited longest first, for at
  most `gateMinutes`. A worker without a worktree of its own keeps the
  lead's gate (the template's validation says so), and so does one on
  another computer, unless a check names a computer (*Checks on other
  computers*); a review task and the lead's own tasks have none.
* **The task waits for it.** `task_done` answers at once: the task is in
  review with its gate queued (`gate`: its `run`, `state`, the command,
  when it was queued, started and ended, the commit, the exit code, the end
  of its output, a note). Meanwhile its review does not open, nobody gives
  a verdict, the lead does not accept it (you may, or cancel the gate), and
  its role takes no other task: its worktree stays as the gate reads it.
  What a role says of the gate (`gatePassed`) is not kept: the run decides.
* **It passes**: the run is added to the task's evidence as verified, its
  `gatePassed` is true, and the task goes where it was going — to its
  review, whose task says the gate passed, or done when the team does not
  review it.
* **It fails, or runs out of time**: the task goes back to its role
  (`todo`), its next packet carrying the command, the commit, how it ended
  and the end of what it printed; the whole output is in `<app
  data>/gates/<team>/<task>-<run>.log` (0600; a task's last three runs,
  gone with the team). With review stages it is a round of the review (*A
  bounded loop*: a new session of the role after its rounds, then the
  lead's ruling); without them, the `maxRounds`th failure in a row (3 by
  default) stays in review for the lead, who sends it back (`escalate` for
  a stronger model), accepts it or cancels it. Each is a failed gate for
  the scheduler.
* **It could not run, or was cancelled** (its worktree is gone, its
  command is not the one confirmed, the shell would not start; you
  cancelled it): the task's review goes on without it, and says so. Such a
  run neither ends a row of failures nor adds to one.
* **A restart, or the team stopped, cuts a run**: it waits for its turn
  again (*run 2 was cut (Mother Claude stopped): it runs again*) and runs
  once the team runs. A task that left review meanwhile (sent back,
  accepted, cancelled) has its gate cancelled.

It is code a role just wrote, run with nobody's approval at each run. So
**starting or resuming such a team** needs the dangerous right and answers
`409 confirm_command` (with `command` and `sha256`) until the person
starting it confirms that very command (`acceptCommand`: its SHA-256). The
team keeps the hash (`gateSha256`), and a run whose command is not the one
confirmed does not run: resuming the team confirms the template's again. A
command the approval classifier flags (`pending::sensitive_command`, as
for a command run on another computer) is refused (`422 gate_dangerous`)
and never runs. The audit keeps the command's SHA-256 (`team.start`,
`team.resume`, `team.gate`), never the command.

A task's sheet shows its gate (`GET …/tasks/{n}/gate`: the last run and a
page of its log), runs it again (`POST`, the dangerous right; a pass leads
where the last run's would have) or cancels it (`DELETE`). A run is of the
commit the task ended at: once its role's worktree holds other work — a
review, its next task — there is none, and the run says so. The lead hears
of a gate once it ended: a pass that ends the task, a failure that goes
back (only while it runs), one that stays for it or for its ruling, and a
review it gives after a run that did not finish.

### Checks

Besides its gate a template may name **checks** (`integration.checks`, at
most six, in order): lint, tests, a build, each with its own result.

```json
"integration": {"gate": "npm test", "gateRunner": "auto", "checks": [
  {"id": "api-tests", "title": "The API's tests", "cmd": "cargo test",
   "folder": "api", "paths": ["src/**"]},
  {"id": "lint", "cmd": "npm run lint", "classes": ["implement", "fix"]},
  {"id": "build", "title": "The build", "cmd": "npm run build", "whole": true}
]}
```

* **What one is for.** `id` (lower case letters, digits and `-`, at most
  32, never `gate`), `title` (a few words), `cmd`, and what it applies to:
  `folder` — a folder slot of the template, or `home` (absent: every
  folder, as the gate) — so a check runs only in the repository it is
  written for; `classes`, the task classes it checks (none: every class);
  `paths`, at most 20 globs on the files a task changed (from its role's
  folder, as a packet's `files`; a renamed file by either of its paths),
  so `cargo test` runs when `src-tauri/**` changed and `npm test` when
  `src/**` did — and when Mother Claude could not read what it changed;
  `minutes`, its own time limit (absent: `gateMinutes`); `machine`, the
  computer it runs on (*Checks on other computers*); and for one on a goal's
  whole change `artifacts`, the files it brings back (*Packages*).
* **Run as the gate is, in turn.** A task's run (*The gate*) takes the
  template's gate (the check `gate`) and then each check for its role's
  folder and class whose `paths` match, in the same worktree, into one log
  with a part per check (`── lint: npm run lint ──`), and stops at the
  first that does not pass: its output goes back to the role, and the
  rest are *not run*. The run keeps each part (`gate.steps`: the check,
  its command, its state, exit code, the end of its output and a note); a
  run of the gate alone is written as before. No check applies: no run,
  as for a role the gate skips. With the lead running the gate
  (`gateRunner: "lead"`), the lead's charter lists the checks with what
  each is for, and the lead runs them.
* **One confirmation over all of them.** Starting, resuming or changing
  such a team asks for every command at once (`409 confirm_command` with
  `command`, every command a line, and `commands`, each with its check's
  id and title); `acceptCommand` is the SHA-256 of the list — of the
  gate's command alone when it is the only one, so a team started before
  checks is not asked again (`Team::gate_sha256`). Each command passes
  `pending::sensitive_command` first (`422 gate_dangerous`, which names the
  check). An older Mother Claude runs only the gate, and asks for its
  confirmation again.
* **On a goal's whole change** (`whole: true`; an application of several
  repositories is put together first, *Separate repositories, checked
  together*): instead of on each task, a
  check runs once a goal's work has ended, before its final review —
  each task passed alone; this proves they pass together. It runs in the
  home folder (its `folder` is `home` or absent; its `classes` do not
  apply), its `paths` matching what the whole goal changed, with
  `gateRunner: "auto"` and a final review (the template's validation says
  so), in the same one lane as the tasks' runs, the one that waited
  longest first. It runs in **a work folder of Mother Claude's own**,
  `<app data>/gates/<team>/whole`: a detached worktree of the home
  repository set at each run to the team's branch as the review reads it
  (`machines::code::reset_work_tree`) — the user's checkout is never
  touched, and the files git ignores stay between runs, so dependencies
  install once — the commands at the home folder's place in it; removing
  the team takes it out of the repository. Its log is
  `<app data>/gates/<team>/goal-<n>-<run>.log`.
  * **A pass** is verified evidence on the goal (`review.gate`) and opens
    the round's review task, which says so.
  * **A failure**, or a run out of time, asks for changes at the round's
    stage: the lead hears the command, the commit and the end of the
    output, and writes the fix tasks (`task_create` with the goal); once
    they have ended the checks run again, then the review. Neither the
    lead nor, at its own stage, the lead of the team the goal is for can
    rule the failure away; only you may approve the change as it is.
  * **Cancelled** (`DELETE /api/teams/{id}/goals/{n}/gate`, the goal's
    sheet), or a run that could not start: the review goes on without it,
    and says so.
  * **A restart cuts a run**, which runs again; a goal closed or its work
    under way again meanwhile ends its run.
  * Meanwhile nobody gives the round's verdict (`409 conflict`), and the
    goal's sheet shows the run part by part, with its log (`GET
    …/goals/{n}/gate`).

### Checks on other computers

A check may name **the computer it runs on** (`machine`): a paired
computer's name or id, or a system — `os:windows`, `os:macos`, `os:linux`.
None: this computer, as the gate.

```json
{"id": "windows", "title": "The tests on Windows", "cmd": "npm install-test",
 "machine": "os:windows"}
```

* **Which computer that is, is settled as the team starts**
  (`orchestration::computers`): this one when it is what the check names
  (`os:macos` on a Mac), else the paired one that is. When several are, you
  say which (`checkMachines: {"windows": "DESKTOP-PC"}`, else `409
  choose_computer` with the list); when none is, `422 machine_unknown`. It
  need not be on. It is settled again when the team is resumed and when its
  checks change (`checkMachines` there too); the computer a check had stays
  while it is still what the check names, and one chosen for what it has
  (`has:docker`) while the check asks for just that. The team shows where
  each runs and why nothing can run there now (`checkMachines`).
* **Confirmed with its computer.** As soon as one check names a computer,
  what you confirm is every command *with the computer it runs on*:
  `acceptCommand` is the SHA-256 of that list, and `409 confirm_command`
  shows each beside its computer (`computer`, `machine`). Another computer
  is another confirmation. A Mother Claude from before this reads commands
  nobody confirmed, and asks rather than run a Windows command here.
* **It runs there as a run of this computer's does** (docs/MACHINES.md
  "Running commands on another computer"; `orchestration::gate::there`),
  without a card: you confirmed it. The commit under test is sent — what the
  worker committed, what a role on another computer brought back, or for a
  `whole` check the team's branch, never the files somebody is writing — into
  a **work folder of the team's own** there, set to it; the project's
  checkout there is untouched, and the files git ignores stay between runs.
  The command is in that computer's shell (PowerShell on Windows). That
  computer needs a copy of the project, and must have given this one *Run*.
  It takes at most 120 minutes: what a computer gives a run of another one.
  The folder starts without what git ignores, so **the command installs what
  it needs** (`npm install-test`, not `npm test`); so does the gate of a team
  whose work comes from other computers or other teams, which is checked in a
  folder of Mother Claude's own as well. Several commands in one line are
  written for that computer's shell: Windows PowerShell has no `&&`.
* **A run has a lane for each computer.** What runs here runs in turn, as
  ever; what runs on DESKTOP-PC runs in turn there, meanwhile: one at a time
  on each computer, all on the run's one commit. The first step that does
  not pass ends the run and stops the others, and its output goes back to
  the role, naming the computer. When every step passed, each is evidence on
  the task with the computer it ran on (`evidence[].on`). The log of a check
  there is its own (`GET …/gate?check=windows`; while it runs, the end of
  what it printed).
* **A goal's whole change** is checked the same way by the `whole` checks,
  each on its computer: on the commit the goal's final review reads, however
  long a computer kept the run waiting and whatever was merged since. The
  review opens once every one of them passed.
* **Only the command passes or fails.** That computer off, its *Run*
  permission missing, no copy of the project there, a file in use, a lost
  connection: the step **waits**, says why and since when
  (`steps[].waits`), and is tried again by itself, a minute later at the
  latest once that computer can. No verdict is given meanwhile. A run there
  goes on while Mother Claude starts again here, and its result is picked
  up; stopping the team ends it there, and it runs again later.
* **A computer that stays off is yours to decide about.** After ten minutes
  the wait is one of what needs you (`checkWaits`), with a push. You have it
  run them, or **go on without it** (`POST …/tasks/{n}/gate/skip` or
  `…/goals/{n}/gate/skip` with `{"machine": …}`): the steps that wait for it
  never run, and the run is no pass, whatever the others say. It ends as
  `cancelled` with who decided and why it waited (`steps[].skippedBy`,
  `note`); the review opens and reads *`npm test` passed; `npm test` on
  DESKTOP-PC never ran: it went on without DESKTOP-PC, as user (desktop)
  decided (DESKTOP-PC is offline)*, the lead is asked to say it in the goal's
  report, and the goal keeps it for good. No session can decide it.
* **Once a check names a computer, the work of roles on other computers is
  checked too**, by every check for their tasks, here and there: here in
  `<app data>/gates/<team>/tasks`, a work folder of Mother Claude's own set
  to the commit the role brought back (never for a role in place in another
  computer's folder: its work stays there, and the lead checks it). They
  wait up to ten minutes for work that is still on its way, and never run on
  an earlier round's instead; what did not come is said on the run. A role
  that changed nothing says so, and is checked where its work stood.
* It is the team's, not a session's: `machine_wait` and the like do not
  reach it. That computer lists it under **Computers › Activity › Runs**,
  where its user can cancel it: the task's review then goes on without it.
  Removing the team removes its work folders on both computers; one on a
  computer that cannot be told goes there once nobody used it for 30 days.
* **Which computer is yours to say, never a session's**: a check the lead
  suggests may name none, and one that a session's proposal or an imported
  file names is left out and listed, as a role's is.
* **A disk that is nearly full** (under 2 GB free) stops a check before it
  starts, with what is free: there it waits, as for a computer that is off;
  here the run could not run.

### Packages

A check on a goal's whole change may name **files to bring back** once its
command passed, such as an installer (`artifacts`: up to 10 globs, below the
folder it runs in):

```json
{"id": "windows-installer", "title": "The Windows installer",
 "cmd": "npm run tauri build", "machine": "os:windows", "minutes": 90,
 "whole": true, "artifacts": ["src-tauri/target/release/bundle/msi/*.msi"]}
```

* **Only for a `whole` check**: what is made of one task's branch lacks the
  others' work, and would take the place of the goal's.
* **What comes is what this run made**: the work folder keeps what git
  ignores, so the installer of the version before lies beside the new one,
  and stays. When the run made none of the files (a build with nothing to
  do), the ones there come. At most 10 files, 1 GB together; never a link
  or through one, never git's own files, never one whose name usually holds
  a secret (`.env`, a key). What is left, and why, is said on the package
  (`note`); it never fails the check.
* **They come before the check ends** on another computer, so the review
  opens with them here: its command passed (`steps[].coming`: how many
  files, how large). A lost connection, or too little room on this
  computer's disk, makes them wait there, as a check does (`waits`); they
  are asked for again by themselves, going on where they stopped, and the
  command does not run again. Going on without that computer then leaves
  them there: the check passed all the same, and its `note` says so.
* **The goal keeps each check's newest** (`goal.packages`: the check, the
  computer, the commit it was made of, when, and each file's path, size and
  SHA-256), in `<app data>/gates/<team>/files/`, until 30 days after the
  goal has ended or its team is removed. The lead and the review's task are
  told what was made.
* **Mother Claude never opens or runs one.** On the desktop the goal's sheet
  shows it in Finder or File Explorer (`POST
  …/goals/{n}/packages/{check}/{k}/reveal`); any device saves it (`GET
  …/goals/{n}/packages/{check}/{k}`, always as a download).
* The files are confirmed with the command and its computer (`409
  confirm_command`, `commands[].files`): naming others is another
  confirmation. A computer with a Mother Claude from before v0.22.0 (without
  the capability `runFiles`) has such a check wait for its update.

### Finishing a goal

A goal is done when its whole change is right, not only each of its
tasks. A team that reviews — its review stages, `integration.review`
(the default), or you giving the last verdict (`approvals.finish:
"user"`) — gives every goal a **final review** before the lead closes it,
then the **finish step** its template names (`integration.finish`). The
board keeps both on the goal (`review`, `finish`), never a prompt.

* **When it opens.** Once every task of an active goal has ended, one of
  them done (reviews aside), and the work of those is merged (*Merged*),
  Mother Claude opens its final review on the
  whole change: from the goal's `base` (where the team's branch was when
  its plan was approved) to the tip of the team's branch —
  `task_diff {"goal": 1}` and `GET …/goals/1/diff` read it as it is. Each
  verdict keeps the commit it read (`head`: where the branch was as it was
  given), so a commit that lands while the review is open — the lead
  committing a role's accepted work from a shared checkout — is what the
  next stage reads and what the review approves. Work that
  starts in the goal meanwhile (a fix, a task the lead adds) holds it: an
  open review task is cancelled, and once that work has ended the stage
  reads the change again. The loop checks every pass, so a review lost to
  a restart or a cancel comes back.
* **Its stages** are the template's review stages, each on the whole
  change whatever classes it takes for a task (one with `finalOnly` that names
  classes: only where the goal has finished work of them) — the lead's when the team
  reviews without stages — then yours last when the team asks you
  (`approvals.finish: "user"`, as every built-in does; a stage of yours
  among the template's gives way to it). At a stage a role or a kind reviews, Mother Claude opens a
  **review task** (class `review`, `reviewOfGoal`, the priority of the
  goal's most urgent task) that no role which did the goal's work takes (a
  stage that would be one of them is the lead's; a role that is read-only made
  none of it, whatever it was given to read, and a check the lead had written, a
  task of class `review`, is no such work), started like any task —
  one step up the policy's ladder from a task's review (Opus at `xhigh` by
  default): it reads more. Its packet gives the goal, its plan, its tasks
  with their reports, and the verdicts so far.
* **The verdict** is `task_review {"goal": 1, …}` (the review task's id
  works too), as on a task (*Review stages*): from the holder of the
  stage's review task, from the lead at its own stage or when a ruling is
  due; yours at any stage, on the goal's sheet (`POST
  /api/teams/{id}/goals/{n}/review`: at another's stage it counts in their
  place, and none is taken while the goal's work is under way again).
  *Approve* moves it to the next stage,
  or approves the goal. *Changes* goes to the lead with the findings: it
  writes the fix tasks (`task_create` with the goal), and once they have
  ended the stage that asked reads the change again, a round on. A role
  asking again waits for the lead's ruling (*Rulings*): the lead approves
  with one, or asks for changes with one and writes the fixes. Once
  changes were asked for, the lead may also rule that none is needed — its
  approval, with a ruling — except where you asked for them: those are
  yours to take back (*Approve it as it is*, the one verdict the goal's
  sheet offers you once changes were asked for).
* **A verdict names the change it read**: `head`, where the team's branch
  was in the diff it read (`task_diff {"goal": 1}`). Once the branch moved
  on from it, it is refused (`409 work_moved`), as a task's is. The goal's
  sheet names where the change you read ends (its diff once you read it,
  else where its round opened); nothing tells the page that the branch
  moved, so the refusal does, and the sheet then says where it is now
  until you press *I read it again*.
* **Who hears what.** The lead is started for what asks something of it:
  its stage, the fixes, a ruling, the finish step. A round that opens at a
  role's stage or yours, and a stage passed on to either, reach it only
  while it runs. Your stage is a notice on the desktop and a push (*A goal
  waits for your final review*, under *Plans*).
* **The finish step** is the lead's, once the final review approved the
  goal, each git or gh command its own Bash call under its own permission
  mode (in the gated modes, a card *Allow for…* can remember): Mother
  Claude orders the steps and checks the result, and never merges or
  pushes itself (its own git runs without your hooks).

  | `integration.finish` | The lead | When the lead closes the goal |
  |---|---|---|
  | `keep` (the default) | closes the goal with its report | its work stays where it is |
  | `merge` | merges `integration.branch` into `integration.target` in the home folder (`git merge`), then closes the goal | Mother Claude checks with git that the target holds the commit the review approved; until it does, `team_goal` says what is missing |
  | `handOver` | closes the goal with its report | Mother Claude hands the approved commit to the team this one works for (*Teams that work for a team*): every goal that team gave to one in a copy, whatever the template says; for a goal of the team's own, as `keep` |
  | `pr` | pushes the branch and opens a pull request against the target (`git push`, `gh pr create`), then closes the goal with its address (`pullRequest`, `https://…`) | the address is kept as named: Mother Claude does not check it, and reads where the push left the branch (below) |

* **Pushed at the approved commit?** When the lead closes a goal with a
  pull request, Mother Claude reads where the team's branch was last
  pushed, as the home repository knows it — the remote-tracking branch of
  its upstream, else `origin`'s of the same name; a push updates it, and
  nothing is asked over the network (`code::pushed_tip`) — and compares it
  with the commit the final review approved (else the branch's tip). The
  goal keeps it (`finish.pushed`, `pushedRef`, `pushedTip`) and its
  history and sheet say it: *origin/team/login is at 3f2a9c1d0b4e here,
  the commit it closed at*, at another commit, or no such branch here
  (Mother Claude cannot tell). Nothing refuses the close.

* **Closing.** The lead's `team_goal {"id": 1, "status": "done",
  "report": …}` is refused until the goal's work is merged (*Merged*), the
  final review approved the goal — work
  that ended after that is reviewed first — and the finish step is done;
  its answer lists the goal's rulings. A goal none of whose tasks is done
  changed nothing: the lead closes it with its report alone (why nothing
  was needed), with no final review, no finish step and no `finish`. You
  may close a goal whatever its final review and finish step say. Either way the goal keeps how it
  closed (`finish`: the step, the approved commit, the target and its tip,
  whether Mother Claude found it merged, the pull request, who closed it),
  and its history says it (*merged into main at 3f2a9c1d0b4e, which Mother
  Claude checked*). Opened again, a goal has not ended: its `finish` goes,
  and its review reads any new work.
* A team that reviews nothing (`integration.review: false`, no stages,
  `approvals.finish` the lead's) closes its goals as before. A review task
  of a goal is out of the goal's counts (`team_status`, the board).

### Where the time goes

A goal's sheet says what its hours went into, while it runs and after
(`orchestration::timing`, in *How a goal went*'s answer as `time`, worked out
from its tasks' histories at each read, never stored):

* **What its tasks were in** (`parts`), the longest first: doing the work;
  doing it again after a review or a check; being reviewed; waiting for a
  reviewer who reads something else; being checked; waiting for the lead, for
  you, or for their role to be free; set aside for something outside. Tasks run
  side by side, so it adds up to
  more than the time that passed. Each role's row says how long it worked and
  how long its tasks waited.
* **The longest row of tasks that build on one another** (`row`): none of
  them starts before the one before it is reviewed and merged, so that row —
  not the number of tasks or of roles — decides how soon the goal can be
  done. With how many are left, and once two of them are done how long that
  takes at the pace so far (from a task's first hand-out to its end): an
  estimate.

The lead hears of a long row while it can still cut it: the answer to a
`task_create` that makes five or more in a row says so (`row`), with what
would shorten it.

### How a goal went

A goal's sheet says how it went — or goes so far — below its report
(`orchestration::retro`, `GET /api/teams/{id}/goals/{n}/retrospective`):
its tasks and how they ended; how many of those reviewed were accepted at
their first review; the send-backs, by stage; the checks that failed, on
its tasks and on its whole change; the new sessions its send-backs
started; its rulings; how often it needed you (its plan's asks, its
questions and its tasks', your verdicts and rulings); its time and its
estimated cost (*Activity and cost*). Its worker tasks count, and its
final review's rounds. Each role's part follows — its tasks, how many
were sent back — and **a role is flagged** only on a record clearly
worse than the rest of its team's: five reviewed tasks or more on the
team's whole board (one goal rarely gives a role five), and its lowest
likely send-back rate above the highest likely rate of the others
(Wilson bounds, one-sided 95 %), never two raw percentages. It is
computed at each read from the board's verdicts, histories and gate runs
and the scheduler's outcomes, never stored, and read again whenever the
goal changes.

### Suggestions

Closing a goal, the lead may say what it would change in its team for
the next one (`team_goal {"id": 1, "status": "done", "report": …,
"suggestions": […]}`, five at most; the finish playbook says when), each
with why — what the goal showed:

| `kind` | What it adds |
|---|---|
| `charterAppend` | a line at the end of a role's charter (`role`, `text`: 600 characters at most) |
| `reviewRounds` | the rounds of review a task gets in its role's conversation before a new session (`value`: 1 to 9) |
| `stage` | a review stage after the team's (`value`: `{id, by, focus, classes, paths}`, as a template writes it) |
| `check` | a check after the team's (`value`: `{id, title, cmd, folder, classes, paths, minutes, whole}`) |

**A suggestion never names** a permission mode, a computer, an account,
a budget, or a role's paths or tools: its kinds cannot say them. Each is
checked against the team's template as the lead gives it, and refused at
once, with the close, when the team would not take it: a role it does
not have, a charter that says it already, the rounds it has (or rounds
that change nothing without stages or a gate Mother Claude runs), a
stage or a check the template's own checks refuse, a command Mother
Claude would never run. Five wait on a goal at once at most, and a goal
keeps twenty. A `[Mother Claude` in one is opened up, as in a team
message; the desktop hears of them as a notice.

They wait on the goal's sheet, below how it went, each whole with its
reason. **Apply** is your own edit of the team (`POST
…/goals/{n}/suggestions/{s}/apply {acceptCommand?, alsoTemplate?}`,
`ManageData`) on its template as it is then, with every check such an
edit has (*Changing a running team*): a check's command shown and
confirmed first (`409 confirm_command`), the dangerous right where the
edit needs it, `409 role_busy`; one the team no longer takes is `422
suggestion_not_applicable`, one decided already `409
suggestion_decided`. A role takes a line for its charter at its next
start. With *Also in the template* (`alsoTemplate`) the template of
yours the team was made from takes it too, checked before the team
changes and saved as its newest version; a built-in never changes (`409
builtin_template`). **Dismiss** (`POST …/dismiss`, `ManageData`) leaves
the team as it is. A decided one says who decided and when; the audit's
`team.suggestion.apply` keeps the kind, the role and the text's SHA-256,
never the text.

### Playbooks

How each step of a team's work is done well is written down once, in
Mother Claude, so every role reads the same on every computer and under
every account, whatever skills its user installed besides: five
checklists (`src-tauri/assets/playbooks/`), each read whole with
`team_playbook {"step": …}` as that step starts.

| Step | For | What it holds |
|---|---|---|
| `planning` | the lead, a goal in planning | understand the goal, reading the folders before asking; more than about ten tasks is several goals, the smallest version you can try first; settle the design (something that works from end to end first, never layer after layer; what several tasks share is decided here, what only you can decide is asked on the goal, with options and a recommendation); write the plan file; tasks of an hour or two with acceptance criteria a worker can run, the files a task delivers and only what they truly build on; check the plan and its longest row of tasks, the brief saying what is in and out of scope, what done means and what is assumed, and no question left waiting; ask for the approval, and order goals that build on each other |
| `task` | the role that holds a task | read the packet and ask before guessing; only what it asks (follow-ups are proposals); a test first; run what covers the change and read the role's own diff; as far as it is worth: planted mistakes and long series of runs only where the packet asks or money, data or security hang on it; commit; report with evidence and an outcome; what to do with a send-back |
| `review` | a review task's holder; the lead at its stage | the report is a claim; read the diff and stay read-only; a review reads, minutes and not hours, and builds no test bench; a later round makes no new demands; the spec verdict, then findings by severity with file and line, and what could not be checked; when to approve and when to ask for changes |
| `finish` | the lead, once a goal's work is approved | look before integrating; keep, merge (`--no-ff --no-commit`, the gate on the merged result before the commit) or a pull request, each command its own Bash call; never squash, rebase or force; handing a goal over to the team it is for; the report |
| `leading` | the lead of a team that others work for (*Teams that work for a team*) | cut the whole where the least crosses the lines, every file with one owner; what the parts share first, merged before a team builds on it; a team's part as one result, never how; approve its plans against the contracts; judge the fit of what it hands over, merge one at a time and run the checks after each; try the parts together |

Each is also a **skill** of Mother Claude's own copy of its plugin, which
every session Mother Claude starts loads (`mother-claude:team-planning`,
`team-task`, `team-review`, `team-finish`, `team-leading`;
`mcp::plugin::write_skills`):
the same text under a description that says when it is for, never how — a
model that reads a summary of the steps follows it instead of the
checklist. The installed plugin carries none (there they would be offered
to every session you start anywhere), so a session started elsewhere that
took a role reads the playbooks with the tool.

Every charter names the steps whose checklists its role reads — the skill
first, then `team_playbook` for a session without it: the lead's planning,
review and finish (and leading, where its template names teams that work
for its own); a worker's task; a role that a review stage names, review
too. A playbook is read on the computer the session runs on:
a role on another computer reads its own computer's, without a call to the
lead's board. A computer whose Mother Claude does not have the playbooks
and the review tools yet (it does not list `teamReview`) gets a charter
that names none of them (*A role on another computer*).

## Tools

The team's sessions reach the board through Mother Claude's MCP server
(`mcp::registry`, served at `/mcp`, docs/MCP.md). Every owned session,
role sessions included, gets it from the plugin loaded inline
(`--plugin-dir`, added to every Path B launch), so the model sees the tools
as `mcp__plugin_mother-claude_mc__<tool>`; a foreign session that takes a
role gets them from the installed plugin.

A role session has no other way to its board. One whose `system/init`
lists no plugin named `mother-claude` — Claude Code did not load it: bare
mode, a policy, a broken copy, what Claude Code said of it in the reason —
is stopped as it starts, with a notice; what it held goes back to the
board, its role shows why as its last error, and Mother Claude starts it
again only half an hour later (`launcher::PLUGIN_RETRY_MS`), or when you
start the role. A role on another computer waits there the same half hour
(`409 role_not_started`, that computer's name in the reason). While
Mother Claude's tools are off a role on this computer waits, saying so,
and starts once they are on; a session cannot take a role meanwhile (`409
tools_off`), and a computer whose tools are off refuses a role (`409
tools_off`).

A call is accepted only from the lead or a role session of a team (the
caller's session id, which the server takes from the calling process, and
its working folder inside its role's folder) — or, for a role on another
computer, from its session there, relayed with the role's binding (*A role
on another computer*); anything else gets a `denied` result that says why.
The read-only tools are marked so (`readOnlyHint`), which keeps their calls
out of the audit log.

| Tool | Who | What |
|---|---|---|
| `task_create` | lead; a worker proposes | write a packet for one role (`role`), for any role of a kind (`kind`), or for a team that works for this one (`team`, the lead's: *Teams that work for a team*), for a goal (`goalId`; required when you approve the plans), building on other tasks (`dependsOn`), with the files it must deliver (`deliverables`, *Deliverables*), handed out alone when its role is to come to it cold (`packetOnly`: neither the goal's brief nor what the tasks before it found is in what the role gets, and `task_get` leaves the goal out too); a worker's is a proposal from the task it holds (`parent`) that waits for the lead or you (*Proposals*); the answer says when a task waits, and for what |
| `task_list`, `task_get` | everyone | the board (by status, role, kind or goal); one task whole and, for a worker, the brief of its goal |
| `task_claim` | a worker, a task of its role or kind | rarely needed: handed tasks are claimed |
| `task_update` | the holder (notes, `in_progress`, blocked with what it needs, set aside until `later`, whether it takes its next task meanwhile (`takeNext`) and what you do elsewhere for it (`forUser`), give back); the lead (also priority, role or kind, packet and deliverables, goal, what it depends on, answer what a task needs or pass it on to you with `askUser`, have one that was set aside looked at `now`, record a ruling, accept or decline a proposal, accept, say that a done task's work is `merged`, send back with `escalate`, cancel) | |
| `task_done` | the holder (or the lead) | summary, branch, changed files, evidence, an answer to each acceptance criterion (`acceptance`: `done` needs every one passed, *Results and what a task needs*) and each file it delivers there (*Deliverables*); outcome `doneWithConcerns` with concerns, or `failed`; a worker commits what it changed in its own worktree first (*A task's diff*), Mother Claude reads what it changed (*What a task changed*), and the gate Mother Claude runs comes before anything else (*The gate*) |
| `task_diff` | everyone, read-only | what a task's work changed, or a goal's as a whole: every file, then patches within a byte budget (*A task's diff*); `from: "lastReview"`, what changed since its last verdict; with `team` and `goal`, the lead's: a goal of a team that works for this one |
| `task_review` | a review task's holder; the lead at its own stage, when a ruling is due, and without stages | a verdict on a task's work: approve or changes, spec, findings, what could not be checked, a ruling (the lead's; required when one is due), the commit it read (`head`: refused once the work moved on) (*Review stages*); with `goal`, a verdict in a goal's final review (*Finishing a goal*); with `team` too, the leading lead's, the last in a goal it gave to a team in a repository of its own |
| `team_roles`, `team_status` | everyone | who is on the team (session names, kinds), states, the queue, the goals (each with its open questions and what it comes after); `team_status` also what waits for the caller (`yourMoves`, *Whose move it is*). For a lead, `team_roles` names the teams that work for its own, those its template names that nobody has started and the files they share, and `team_status` what it asked you for (`teamRequests`) and, with `team`, how one of them stands |
| `team_playbook` | everyone, read-only | a step's checklist: `planning`, `task`, `review`, `finish` or `leading` (*Playbooks*) |
| `team_goal` | lead | set a goal, read one with its tasks, rulings, questions and answers, or change one: active (approving its plan, or asking you to), done with a report (after its final review and finish step; `pullRequest` for a pull request), cancelled, a ruling, what it comes after (`after`); ask you about it or withdraw a question (`ask`, `withdraw`); with its close, what it would change in the team (`suggestions`) (*Goals*, *Questions on a goal*, *Goals in order*, *Rulings*, *Finishing a goal*, *Suggestions*); with `team`, a goal of a team that works for this one: read it, approve its plan or send it back, answer its questions (`answers`), or pass it on to you (`askUser`) (*Teams that work for a team*) |
| `team_request_role` | lead | start a role's session now, capacity allowing; in a paused team, once it goes on |
| `team_propose_team` | lead | ask for a team that works for its own — one its template names, or a new one from a template of yours, what it would own, why — which you start or decline (*A team the lead asks for*) |
| `team_propose_role` | lead | ask for a role the team lacks — its charter, the files it may change, why — which you grant or decline, or which joins at once in a team that lets its lead add roles (*A role the lead asks for*) |
| `team_send` | everyone (`to: "all"`, `"<team>/lead"`: the lead) | write to another role, to the lead or to every role (*Team messages*); to the lead of another team of the application (*The leads of an application*) |
| `session_summary` | lead, read-only | what a role's session is doing: activity, task, last prompt and message, cost |

**An answer is short.** A tool that changes a task or a goal answers with it
in short — the row `task_list` and `team_status` show — and with what comes
next (`next`, `waits`, `note`), never with the whole again: whoever changed
it knows what it wrote, and an answer stays in its conversation.
`task_done` adds what Mother Claude read of the work (`changed`: how much,
and what of it is outside the files the packet names; `delivered`),
`task_review` the verdict in a line. `task_get` has a task whole, `team_goal`
with only its id a goal.

**What somebody writes is kept whole, or refused** (`board::fits`). Each text
on the board has a length it may have, which the tools name (`maxLength`): a
title 200 characters, a task's goal, a summary and a report 8,000, a goal's
brief 20,000, a note, what a task needs and an answer 4,000, and a criterion,
a constraint, a concern, a finding or a criterion's note 2,000. A longer one
is refused by its name, with how long it is and the most it may be, and
nothing is saved — for a role as for you: whoever builds on half a finding
does not know that it is half. The same goes for a list with too many items.
(Evidence is a record: of a command its first 2,000 characters are kept, of
its output the last; of the files a role says it changed the first 500, as
Mother Claude reads itself what changed.) Only what Mother Claude puts
together itself is ever shortened: it then ends in "…", and says what reads
the whole. A verdict that sends work back reaches its role whole (of its
findings the first 20,000 characters), a goal's final review quotes the brief
it is judged by (up to 8,000), and a notice to the lead quotes up to 2,000 of
each text; to a session started elsewhere a long one goes in parts. A board on
a computer whose Mother Claude is older (no `teamWholeTexts`) still cuts: a
role here is refused what it would cut there.

`team_template_propose` is any session's tool, not a team tool: a role
session's `--allowedTools` does not name it, so a role that calls it is
asked as for any other tool (*A session proposes a template*).

## How delegation works

* **Roles write to each other through Mother Claude** (`team_send`, *Team
  messages* below), and you write to them in the team's thread. Claude
  Code's own `SendMessage` and `ListAgents` stay available to them
  (cross-session messages are local, on by default, every provider; with
  `crossSessionInbound: accept` a `-p` role session takes one unattended and
  starts a turn — verified, ~40 ms from send to inbox), but the charters
  name `team_send`: it reaches a role that is not running, and you see it.
* **Workers report on the board** (`task_update`, `task_done`), propose the
  work they find beyond their task (*Proposals*), and write to the lead when
  they have a question.
* **Mother Claude tells the sessions what changed on the board**, in short
  messages that start with `[Mother Claude · board]`: the lead hears about a
  task ready for review (with its concerns), at its own review stage or
  waiting for its ruling (the other stages only while it runs: *Review
  stages*), done, failed,
  blocked or in need of something, a worker's proposal, and the user's own changes to
  tasks and goals, answers to what a task needs and rulings; a worker
  hears when its task is cancelled, given to another role, unblocked,
  annotated or ruled on, when what it needs went to the user, and what
  became of its proposals. To an owned session through the owned-session
  message path (queued behind a running turn); to a foreign one through the
  hooks relay (in parts, as one takes 8,000 bytes). A lead that is not running keeps its
  notices for its next start, which they bring about.
* **Every end of a task** — done, failed, cancelled, sent back from review or
  by the gate Mother Claude runs (a failed gate) or escalated — is recorded
  with `metrics::record_outcome`
  (task id `<board key>#<number>`), each round from the assignment that
  began it (`roundStartedAt`), so a task sent back and done again never
  counts the rounds before it twice. With review stages each carries the
  review round it ended in (`reviewRound`), and each review task is a task
  of its own (class `review`).
* **The phone** hears about tasks done, ready for review, failed or blocked,
  and about a role waiting long for capacity (on the *finished* and *failed*
  notification settings), and about a task that needs your answer (on
  *Questions*); details show the task's title only when turned on.
  The notification opens the team.

## A session takes a role

A running session can **take a role** that has no session running: *Take
role…* on the role's card, which lists the sessions that can (`POST
/api/teams/{id}/roles/{role}/take {sessionId}`). The session holds no other
role, and the role's folder is on this computer. What happens depends on who
runs the session.

**A session started elsewhere** (a terminal, an editor) goes on as it runs:
Mother Claude never starts or stops it. It must work in the role's folder or
inside it and have the Mother Claude plugin active (`409 hooks_inactive`
says how to turn it on); one that runs without permission prompts needs the
dangerous right. It gets the charter and its tasks through the relay (the
lead, every open goal too: its conversation heard of none), and the guard
applies to it. A charter too long for one relay comes in several, each
saying which part it is: all that Mother Claude writes first, then the
role's own instructions, in order and whole. *Release role* gives the role back (its tasks
return to the board).

Either kind claims the role as a *Start* does, so a role is never given to
two sessions, nor to one while its own session starts (`409 role_taken`).

**A session Mother Claude runs** is restarted as the role's session
(`orchestration::take`). Everything a role session has is fixed when its
process starts — its name, the charter in its system prompt, the team tools
it calls without a card, its settings, the guard's callback — so it is not
hooked up live. Between turns it is closed to new messages, its process is
stopped, and the launcher resumes the same conversation (`--resume <id>`)
with the role's options, exactly as it starts any role session: the role's
model and effort (the router's choice), its permission mode, its paths.
Its first message says that it holds the role now and carries the whole
charter (`[Mother Claude · role]`: a resumed conversation may keep the
system prompt it began with), then what any start of the role brings (the
lead, every open goal: its conversation heard of none; the messages that
waited for the role). From then on it is the
role's session: the team starts, stops and resumes it, and its card has
*Stop*, not *Release role*. The team page asks before it sends this.

Nothing is stopped before everything that can refuse was asked:

| Refusal | When |
|---|---|
| `409 team_stopped` | the team is stopped: resume it first |
| `409 role_no_folder`, `409 role_elsewhere` | the role's folder was left out, or the role runs on another computer |
| `409 session_owned` | a conversation of the HTTP API (it belongs to its client), a session the Agent SDK sidecar drives, or one Mother Claude holds no process for |
| `409 session_has_role` | the session holds a role already, or does work another computer handed to this one |
| `409 role_taken` | the role's session runs, or the role is starting |
| `409 role_has_worktree` | the role works in a worktree of its own: Claude Code makes it when the role's session starts in it (`-w`), which a conversation under way in the folder cannot do. Start the role instead |
| `409 other_project` (`folder`) | the session does not run in the role's folder itself: it is resumed there, and Claude Code finds a conversation by the folder it was recorded in |
| `409 other_account` (`account`) | the session runs under another account than the role's (its own, else the team's): switch its account first |
| `409 session_paused`, `409 session_empty` | it is paused; it has no conversation yet (start the role instead) |
| `409 session_lives_elsewhere`, `409 session_moving` | it lives on another computer, or is moving there |
| `409 role_waits` (`reasons`) | the role may not start now (`capacity::admit`, the same question a *Start* asks): the session is left as it is |
| `422 invalid_cwd`, `403 untrusted_cwd` | the role's folder, as the role's launch checks it for whoever started the team |
| `409 turn_running`, `409 background_running`, `409 switch_underway`, `409 session_restarting` | a turn runs or messages wait, its background work runs, an account switch waits or runs, or another restart does: the restart would end them |
| `403 dangerous_blocked` | the role runs without permission prompts, or the session does (put back, it runs as it ran), and the caller lacks the dangerous right |

From its close to its resume the session is held as one that switches
accounts is (`switch::Restarting`): a message, a continue, a stop, an
account switch or a pause is refused with `409 session_restarting`
(*Restarting with other settings — try again in a moment.*), even once its
new process runs and has not begun its first turn. It is resumed in place under its own id, never as
a fork: the take stopped its process itself. What the team's thread has for
the role waits meanwhile (*its session is starting: it reads this as soon as
it runs*), as it does while any start of a role is under way. *Stop* on the
role, or on the team, waits for the take (at most 90 s) and then stops the
session it brought up; a team with a role still starting cannot be removed
(`409 role_starting`).

A take counts only once Claude Code took the role's first message. When the
launch fails, or Claude Code ends before that (`role_not_started`: `409`
when the launch was refused, `422` otherwise), the role's slot is as it was,
what that message carried of the team's thread waits for the role again,
and the session is started again as it ran — its account and folder, model,
effort, thinking and permission mode — and the answer says so (*The session
runs again as before, without the role.*; if that start failed too: *The
session is stopped: continue it to start it again.*).

Whoever takes the role, the tasks its earlier session still held go back to
the board (history: *released*, "another session took the role"): nobody
would finish them, and the session that holds the role now gets each as a
task of its own, with the whole packet.

The audit line is `team.role.take` (`owned: true` for a session Mother
Claude runs; a take that stopped the session and then put it back is
audited too, with its `error`). It is written where the take runs to its
end, so a caller that goes away meanwhile does not leave a take unrecorded.

## Team messages

`team_send { to, message, task? }` writes to another role of the team: `to`
is a role's id (or its session's name), `"lead"`, or — the lead's — `"all"`
for every other role; `task` names the task it is about. You write the same
way from the team page (`POST /api/teams/{id}/messages {to, text, task?}`;
`GET …/messages` is the thread). `orchestration::delegation::message` does
both:

* **The thread.** Each message is kept in the team's thread
  (`orchestration::thread`): the last 200, at most 4,000 characters each (a
  longer one is refused, never cut), with who wrote it, to whom, about which
  task, and the roles it has not reached yet. Every client hears about it
  (`{t:"teams", teamId, message}`).
* **Delivery.** A role whose session runs gets it at once, by the paths the
  board's notices take: an owned session's message path (taken into its
  running turn at the next step), the hooks relay for a session that took
  the role (in parts when it does not fit one relay). It reads `[Mother
  Claude · message] From the Frontend role ("frontend"), about task 3:` and
  then the text; yours reads `From your user, in the team's thread`. A
  `[Mother Claude` inside a message is opened up (`[ Mother Claude`), so what
  a role writes never passes for a notice, an assignment or your word.
* **A role that is not running** gets what waited for it with its next
  start, after its packet (at most 20 messages or 60,000 bytes in that first
  message; the rest follow once it runs). **The lead's messages and yours
  start a stopped role, and anybody's start the lead**; a worker's message
  to a stopped worker waits for that role's next start, and the tool's
  answer says so. Every start asks `capacity::admit`, as always.
* **A paused session's messages wait with it** (a pause near a plan limit,
  or by hand): they never end a pause, and go in when it goes on.
* **Between teams** only the leads of one application write to each other
  (*The leads of an application*).
* **Nobody is asked.** No approval card inside a team: being in the team is
  the consent, as for the board's notices. `session_send` to a session
  outside the team keeps its cards and permissions (docs/MCP.md).
* **A role that runs without permission prompts** takes a message only from
  a sender with the dangerous right: you from the desktop or a device you
  granted dangerous actions; a role with the right of whoever started its
  team. To one role that is an error; to every role that role is left out
  and named (`skipped`, the tool's `notSent`). The thread remembers that a
  message's sender had no such right, so it holds later too: such a message
  waits while the role's session runs without prompts, and one already
  queued behind a turn is taken back when the session's mode is switched
  (as a phone's queued message is; the session's page says so).
* **Across computers.** The thread stays on the team's computer. What is
  for a role on another computer goes to its session there through the peer
  link, with its sender's right, and what that role writes with `team_send`
  comes back the way its board calls do, with the role's binding (*A role
  on another computer*, "Team messages"). It needs a Mother Claude that
  carries team messages on that computer (the `teamMessages` capability;
  Computers names a computer that lacks it): a role on one that does not is
  not written to — to one role that is an error that says so, to every role
  it is left out and named — and goes on reporting on the board, as its
  charter there tells it.
* **Limits.** A role sends at most 30 messages in ten minutes (the tool
  then says when the next may go); you are not counted.
* **The audit** line (`team.message`) keeps the team, who wrote to whom
  (and the computer a role wrote from, when it is another one), the task
  and the text's SHA-256, never the text.

**On the team page** the *Thread*, between the roles and the board, shows
the messages newest first (five, then *Show earlier*; a long one opens with
*Show all*): who wrote — a role, or *You* with the app or device you wrote
from — to whom, the task it is about (`#3`, which opens the task's sheet),
and the roles it still waits for. It stays current as messages come and
reach their roles. Above it you write: *To* the lead (the first choice), any
role the team runs or *Every role*, *About a task* that has not ended or
none; Enter sends with a keyboard (Shift+Enter starts a new line), the
button anywhere. The answer says what became of it: delivered to whom, who
gets it later and why, and — to every role — who was left out. Without the
dangerous right the composer says so before you send: to a role that runs
without permission prompts it does not send at all, to every role it names
the ones left out. A stopped team's composer is shut until you resume it. A
task's sheet lists the thread's messages about that task. A phone does all
of it.

### Writing to a role outside of its team

A role's session that has stopped goes on **as that role**, wherever somebody
goes on with it (`launcher::wake`): a message or *Continue* on its own page,
another session's `session_send` or `session_ask`, a scheduled prompt, a pause
that ends, *Continue here* after Mother Claude restarted. Its team's launcher
starts it, so it has the role's permission mode, model and effort, the team's
tools without a card, its charter and the guard, and what was written stands at
the end of its first message. Settings a *Continue* names are passed over: they
are the team's. It goes on with the task it holds; what is next for it the loop
hands out, by its own rules.

* **Not now** is said, and nothing was sent: `409 role_waits` (no room for one
  more session now; a message in the team's thread waits for the role), `409
  team_paused`, `409 role_starting`, `422 role_not_started`. A role that runs
  without permission prompts takes only what somebody with the dangerous right
  writes (`403 dangerous_blocked`), and a card for such a message says so before.
  *Continue here* asks all of it before it stops the old process
  (`wake::check`).
* **What Mother Claude sends by itself waits** instead: a scheduled prompt until
  the role can start (`WaitReason::Team`), and what a pause that ended could not
  hand its session goes in with the role's next start, whoever starts it
  (`usage_guard::kept_words`).
* **A session of its own** is what goes on as a copy (`fork`), under another
  account or in another folder, and any conversation of a stopped team.
* The session list says which role a session plays (`SessionSummary.role`), and
  shows a stopped one in the mode it starts in.
* A role that runs here for another computer's team is that computer's to
  resume, with the message (`/peer/teams/roles/wake`), whether it is sent or
  comes with *Continue*.
* **A new session of the role** — its account changed, a task went back to it
  past its rounds — gets what was scheduled for the one before it
  (`schedule::follow`), and the messages a pause still held.

## The guard

For a role session, an `Edit`, `Write`, `MultiEdit` or `NotebookEdit` whose
target is outside the role's path globs — or outside what its team owns,
when that works for another (*Teams that work for a team*) — is **denied**, and so is a `Bash` or
`PowerShell` command whose write targets are detectably outside — with the
reason told to the model ("Mother Claude's team guard stopped this Write: the
Frontend role may change only src/app/** (relative to …), and
src-tauri/main.rs is outside them. If the change is needed, ask the lead
(team_send, to: "lead") or say so with task_update."). A read-only role
writes nothing. Each denial is audited (`team.guard.deny`: session, team,
role, tool, target path — never the content or the command) and told to the
desktop; the team page counts them.

* **Globs** are relative to the role's base — its worktree for a worktree
  role, else the project root — and read like Claude Code's own path rules
  (gitignore style): `src/app/**`, `docs/` (the folder and everything in it),
  `*.md` (a pattern without a `/` matches a name at any depth), `?`, `[a-z]`.
  No globs: no limit.
* **Paths** are judged by their own form, on either machine: a Windows path
  (`C:\…`, `C:/…`, `\\server\share\…`, `\\?\…`) without regard to case or
  separator, a Mac's exactly. On Windows one that Git Bash writes
  (`/d/games/shop`, Claude Code's Bash tool there) is the file on that drive,
  but in a PowerShell command; on this machine's own paths the
  symlink-resolved form must pass too (a link to something not there yet
  counts as where it leads, up to 64 links).
* **As long as the role's session runs**: stopping a team ends its sessions
  first, and the guard lets go of them once they are closed.
* **Shell commands**: redirections (`>`, `>>`, `&>`, `2>`), `tee`, `cp`/
  `install`/`rsync` destinations, both ends of `mv` (what is moved is gone from
  where it was), `rm`, `rmdir`, `touch`, `mkdir`,
  `truncate`, `chmod`/`chown`, `ln`, `sed -i`, `perl -i`, `dd of=`,
  `curl -o`, `wget -O`, and PowerShell's `Set-Content`, `Add-Content`,
  `Out-File`, `New-Item`, `Remove-Item`, `Copy-Item`, `Move-Item`,
  `Rename-Item` and their aliases; `cd` moves the working directory (a
  subshell's stays inside). A target computed by a variable, a glob or a
  command substitution is not detectable and passes; `git` subcommands are
  not read.
* **Nobody's**: `/dev/*`, Windows' `NUL`, the files a run on another computer
  brought here (`<project>/.mother-claude/artifacts/<run>/`, `machine_output`:
  a role takes them from there and tidies up) and, outside the role's base, the
  OS temp folders.
* **Claude Code's own memory** (`<config dir>/projects/<folder>/memory/`), which
  Claude Code has every session keep notes in, is refused as any file elsewhere.
  The charter of a role with paths, or a read-only one, says so, and so does the
  refusal: what is worth keeping goes in its result, in a message or in the
  project's own files.
* **What its own runs left** (`guard::but_leftovers`): in a copy of its own — its
  worktree, or its copy on another computer — a role may also change and delete
  what git ignores there, such as `build/`, though none of its paths names it: it
  reaches no commit and no other role. A folder that holds a file the team tracks
  is not ignored. Never what sets up Claude Code, git or a shell (`.claude/`,
  `.mcp.json`, a git hook), a name that usually holds a secret (`.env`), or what
  a link leads out of that copy to; and never by a read-only role, nor in the
  project's own folder, which is everybody's. Git is asked only about a call that
  would be refused.

Where it runs: an **owned** role session registers a `PreToolUse` callback in
its `initialize` request (`hooks`, as the Agent SDK does), which the CLI asks
before every matching call **in every permission mode** — `can_use_tool`
alone is never asked for an edit in `acceptEdits` (verified) — and
`can_use_tool` checks again (a denial there raises no card). A **foreign**
role session goes through the plugin's `PreToolUse` decide hook, its working
folder taken from the live roster, never from the hook body. A role **ChatGPT
runs** asks for every change, and the guard answers first ([Who runs a
role](#who-runs-a-role)). An owned
session's callback also lets the git commands its task's packet opened with
run without a card (*Where a task's code comes from*).

## Worktrees

`claude -w <role>` (verified with `-p`): Claude Code creates
`<project>/.claude/worktrees/<role>` on a new branch `worktree-<role>`, runs
the session there (its transcript filed under the worktree's path), and
keeps the worktree when the process exits (git marks it `locked claude
session <role> (pid …)`). `--resume <id>` from the main checkout resumes in
the worktree, and `--resume <id> -w <role>` reuses it. So Mother Claude
launches a worktree role with `-w <role>` the first time and in the existing
worktree after that; it never creates, prunes or removes worktrees itself.
Notes:

* **A new worktree starts at the commit the role's folder is at**, as a role
  session's settings say (`worktree.baseRef: head`). In a repository with a
  remote, Claude Code's own default (`fresh`) starts it at the remote's
  default branch: without the plan the lead committed, or the work it merged
  since (verified on CLI 2.1.354). Your project's other `worktree` settings
  still count (linked folders, for one), and so does its `.worktreeinclude`.
* **A worktree somebody deleted** is made again by its name: the role's
  conversation goes on in it (`--resume <id> -w <role>`), as `--resume <id>`
  alone would go on in the main checkout, which is yours. Claude Code sets the
  branch `worktree-<role>` to the commit the folder is at then (verified on CLI
  2.1.358), so what the role had committed is on no branch any more: it is told
  where that ends, and how to bring it back (`work::left_behind`). What it had
  not committed is gone.
* The main checkout sees `.claude/` as untracked: add `.claude/worktrees/` to
  the project's `.gitignore`.
* An edit inside a worktree is a project file there: the approval
  classifier no longer calls it Claude Code configuration (only the
  worktree's own `.claude/`, its `.mcp.json` and its `.git` link are), so a
  worktree role in `default` mode can be approved from a phone. In
  `acceptEdits` its edits do not prompt at all (verified).
* Workers commit in their worktree and never merge into the team's branch;
  the lead integrates (`integration.mergeBy`) after the gate. What the team
  merged comes into a worktree with its next task (*Where a task's code
  comes from*). The gate Mother Claude runs runs in the worktree (*The
  gate*): a role with one keeps its own.

## Where a role runs

On the team's computer, unless its template, or whoever starts the team, says
otherwise (`RoleDef.machine`; a start's `overrides.<role>.machine`). The lead
always does.

| `machine` | Where |
|---|---|
| none | the team's computer |
| this computer (`""` at the start, `RoleDef.stays`) | the team's computer, also when the team spreads |
| `DESKTOP-PC`, `os:windows` | that paired computer, or a paired one of that system: *A role on another computer* |
| `any`, `has:docker`, `os:windows has:docker` | the one with the most room now that has it, the team's own too ([MACHINES.md](MACHINES.md#where-there-is-room)) |

**Spread a team.** *Spread its workers over your computers* on the start sheet
(`Team.spread`; `spread` on `POST /api/teams`) does the same for every worker
that names no computer. The sheet remembers it for each template. Teams › Capacity
› *Settings* sets what new teams do (`spreadTeams` in `scheduler.json`, off by
default: work never moves by itself). *Its workers run* on the team's page
changes it later (`PUT /api/teams/{id}/spread`; turning it on takes the dangerous
right, as giving one role another computer does), for the workers that have not
started yet.

**Chosen once** (`launcher/place.rs`), as the role first starts, and then it stays:
a role is where its conversation is. Its card says where and why. A role of
ChatGPT's goes where ChatGPT is instead (*Who runs a role*).

**Turned down** by the computer that was chosen — it says *not now*, its sign-in is
missing, the code could not get there — the role goes to the next one in the same
start, and that computer is not asked again for a minute. Only when none takes it
does it wait, with what each of them said, until the next pass. It is tied to no
computer it never worked on, and one whose computer is no longer paired, so that
its conversation is gone with it, is placed anew, what it held back on the board.
What is on its way to a computer already counts there, as does what got there or
began here in the last half minute, so that several starts at once do not all go to
the same one. A start on another computer runs beside the loop: a project's first
way there may take minutes, and no other team waits for it. A team that is stopped
meanwhile starts nothing there.

**Only room is found elsewhere.** The project's own limit on role sessions and its
daily budget (Teams › Capacity) hold a worker back wherever Mother Claude would
have it run, and a plan that is nearly used up on the computer that has the most
room holds it back there: it waits, and is not sent to one that knows nothing of
them.

**What the choice means for its work.** Here it runs as its template says, in the
folder or in its worktree. On another computer it works on a copy at the team's
code, and each finished task comes back as a branch the lead merges, so the lead
of such a team is told so from the start and the board follows those merges (and
Mother Claude's gate runs on what comes back, also once the team spreads no
more).

**What keeps a role here**, whatever room there is elsewhere: a folder that is in no
git repository, is a part of one (a role there would work at its top, and its paths
would mean other files) or is a shallow clone; other folders of its team it uses,
which are here; and an account of its own no other computer has by that name — it
never runs under another one unasked.

A check may ask the same way (`Check.machine: "has:docker"`): the computer is
settled and confirmed as the team starts, this one when it has it, and kept until
you change it (*Checks on other computers*).

## A role on another computer

A role may run on another of your computers ([MACHINES.md](MACHINES.md),
docs/PLAN-MACHINES.md Phase 4 decision 9): a multi-platform app gets its
lead and an `ios` role on the Mac and a `windows` role on the desktop PC.
The template names the computer on the role — `"machine": "DESKTOP-PC"` (a
paired computer's name or id), or `"os:windows"` / `"os:macos"` /
`"os:linux"` (the first online paired computer of that OS that gave this
one *Run*; once the role ran on one, it stays there while that computer is
paired). The lead never runs elsewhere: the team, its board and its
launcher stay on the computer that started it.

* **Starting it.** The launcher starts such a role *there*
  (`machines::work::roles::lead::start`): the computer resolved (Machines
  on here, that computer online, its **Run** permission for this one), a
  **binding** minted the first time — an id and a secret; that computer
  keeps the secret, this one its SHA-256, saved before that computer hears
  of it (a start that fails or waits there, or whose answer never arrives,
  goes on with the same binding: one role there however often it is tried)
  — the commit its task starts from sent there (*Where a task's code comes
  from*; part 2's transfer: never the files somebody is writing in the
  folder here), unless its worktree is at it already, then that computer
  **admits it with
  its own `capacity::admit`** (every role session it runs, its own memory,
  plan window and caps) and starts it as an owned session in a worktree of
  its own (`machines/work/roles/<binding>/<project>` in its data folder, a
  detached worktree of its checkout at that commit, or of Mother Claude's own
  repository where it has none — never `-w`).
  Its options are a local role's: its name, charter (saying where it runs,
  that the thread and the board are on the team's computer and that
  `SendMessage` does not reach the other roles from there), its settings,
  the team tools by exact name, the role
  definitions, the guard's callback with the role's globs (relative to the
  worktree there), the mode, model, effort, fallbacks and budget the router
  and the scheduler chose here. It runs under that computer's account of
  the same name as the team's, else its Default. The task is claimed for
  its session before it starts, as for a local role.
* **Waiting and refusals.** When that computer's admission says not now,
  the role waits here with its reasons (*on DESKTOP-PC: 3 role sessions run
  already…*). A refusal — Machines off on either computer, offline, no Run
  permission, *Claude Code tools* off there — is the
  role's last error on the team page, tried again a minute later. (A role
  Mother Claude chose the computer for goes to the next one instead: *Where
  a role runs*.)
* **Running it.** This computer looks at it every few seconds (what its
  session does feeds the team's view and the loop: hand it the next task,
  idle stop, give its place there to a team that waits for it), the board's
  notices and the next task's packet go to its
  session there through the peer link, and stop, idle stop and resume come
  from this launcher. A resume continues its conversation there (`--resume`,
  in its worktree) when that computer has it, on the repository it began on:
  a clone of the project that appears there later changes nothing for it. Its
  worktree is kept between starts, the files git ignores in it too, and set to
  **each task's code before the task is handed over — also while its session
  runs** (*Where a task's code comes from*). **A worktree that was only half set** — a file
  in use, a
  full disk, that computer going down in the middle — is never worked in:
  the next start gets the code again and sets it anew (`halfSet` in the
  role's record there, kept before the first file changes), and so does one
  that finds it gone. That computer stops the role by itself when the lead
  is not heard from for 30 minutes while it sits idle.
* **A message to it while it is stopped.** A message you send its stopped
  session — from this computer's page of it (through the proxy) or on that
  computer — resumes it through this launcher, with its role's options as
  at every start and that computer's admission, then reaches it
  (`lead::resume_with`; from that computer, `POST /peer/teams/roles/wake`
  with the binding, `host::wake_with`). While it waits there the message
  is refused with that computer's reasons (`409 role_waiting`); a
  message with images is sent as before (a stopped session there answers
  that it is not running). From the lead's computer it goes through the
  role's binding — that computer's *Run* permission for this one, as the
  board's notices do; from that computer, the call to the lead's computer
  is accepted only with the binding and its secret (refusals audited,
  `team.remote.refused`). A role without permission prompts needs the
  sender's dangerous right as well (on the lead's computer, a peer's right
  ∧ its *Dangerous* permission).
* **Its board.** The role session's `task_*` and `team_*` tools there act
  on this computer's board: that computer sends each call here with the
  binding (`POST /peer/teams/board`), and this computer answers only a call
  from the computer the binding was minted for, for that team and role,
  with the secret and the role's current session — then under the board's
  rules for a role session here (claims, updates, `task_done`, every end
  to `metrics::record_outcome`).
* **Team messages.** Its `team_send` is one of those calls: what it writes
  goes into the thread on this computer and on to the roles it is for,
  under the rules for a role here (whom it may write to, 30 in ten
  minutes, the audit). What is written to it — by a role, the lead or you
  — goes to its session there (`POST /peer/teams/roles/{binding}/message
  {text, from}`, that computer's *Run* permission, as the board's notices
  do), and that computer decides once more: its session takes it as an
  owned session takes the composer's (queued behind a running turn, taken
  back should the session stop asking for approvals before it is read),
  not while a pause holds it there (`409 role_paused`), and one that runs
  without permission prompts *now* only with the sender's dangerous right
  (`403 dangerous_blocked`).
  **Each hop needs its grant.** A message into a session there that runs
  without permission prompts needs that computer's *Dangerous* permission
  for this one besides its sender's own right — without it nobody writes
  to that session, you from the desktop included; and what a role there
  writes into such a session here needs this computer's *Dangerous*
  permission for that one besides the right of whoever started the team.
  The sender is told which permission is missing and where to give it
  (Computers, *Change* on the other computer's card).
  That computer's status says whether its session is paused or runs
  without prompts, so nothing is sent in vain: what waits for the role
  goes when the pause ends, when the session asks for approvals again,
  when the permission is given, or when that computer answers again.
  The guard there points its role to the lead (`team_send`, to: `"lead"`)
  as it does here.
* **An older Mother Claude there** (one that does not list `teamMessages`)
  gets the charter of before — the board only, no `team_send` — and nothing
  is written to its role (above). Once that computer is updated, the role's
  resumed conversation is told about the tool in its *team update* block,
  once. The other way — this computer older than the one the role runs on
  — the tool answers there that the board's computer does not know it yet.
  In the same way a computer that does not list `teamBoard2` gets the
  charter without what a task needs, concerns and evidence (its tools
  there do not take them), one that does not list `teamReview` the
  charter without `task_diff`, `task_review` and the playbooks, and one
  that does not list `teamBoard3` the charter without answers to a task's
  acceptance criteria (its `done` is not held to them); its role hears of
  them once it does. A review cannot be done there without them:
  another role of its kind takes it, else the role waits, with *Update
  Mother Claude on <computer>: it does not review a team's work yet* as
  the reason (on the team page, and a push after ten minutes), and its
  running session is never handed one.
* **Its work.** When it finishes a task (`task_done`), that computer
  snapshots its worktree — its commits and what it left uncommitted — and
  this computer fetches it into the project as the task's own branch
  **`mother-claude/<computer>/<team>/<role>-<task>`**: never checked out,
  never merged, moved only forward (part 2's branch rules) by each further
  round of that task, whatever branch the role named. The task's result
  names the branch, and the task records it with what it changed (`remote`:
  the computer, the branch, its commits and files); the lead reviews and
  merges it. One it turns down, squashes or leaves for later holds nothing
  up: the role's next task starts from the lead's code without it. (A
  computer from before v0.22.0 keeps the role's work in its worktree until
  the lead merged it, so there a task's branch may hold the work before it
  too.)
* **Where it counts.** Its session runs on that computer, so it counts in
  that computer's admission and on its Teams › Capacity (*for <the lead's
  computer>*), never here; the team page shows the role *on DESKTOP-PC*,
  its worktree there and its branch. This computer's Teams › Capacity lists
  it apart, under *On your other computers* (`remoteRoles`): where it
  runs, whether it runs, waits there (with that computer's reasons, *on
  DESKTOP-PC: …*) or is stopped, and when it was last heard — never in
  this computer's counts.
* **Only owned sessions** run a role elsewhere: a foreign session can take
  a role only on the team's own computer, and a session Mother Claude runs
  never takes a role that runs on another one (`409 role_elsewhere`).

That computer lists the roles it runs under **Computers › Activity › Team
roles**: *Stop* (its lead starts it again when it has work) and *Remove*
(its session, worktree and record; the lead's next start makes a new
binding). Removing the team removes them there too. A computer that cannot
be asked at that moment (asleep, off, Computers off there) is asked again
until it can be, a try a minute for 30 days
(`machines/work/roles/removals.json` on the team's computer, 0600;
`lead::retry_removals`): the team is gone, so nobody else would, and the
role that computer kept would hold its worktree — in place, its folder *in
a team* — for good. Until then, what that computer refuses for the folder
says where to remove the role by hand.

### A role in a folder of another computer

A team's folder may be **on a paired computer** (*Several folders*:
`"api": {"path": "D:\\dev\\api", "machine": "DESKTOP-PC"}`). A role
whose own folder is there works there **in place**: its session is an owned
session of that computer *in that folder*, as one you start there yourself,
instead of on a copy of this computer's code. It is for a folder that lives
on the other computer (the Windows service only the desktop PC has checked
out). For the same project on both computers, name the computer on the role
instead (above), and its work comes back as a branch.

| | On this computer's code (`machine` on the role) | In place (the role's folder is on that computer) |
|---|---|---|
| Where it works | a worktree in that computer's data folder, at the team's newest code for each task | the folder itself; with `worktree`, its own worktree in it (Claude Code's `-w <role>`: `<folder>/.claude/worktrees/<role>`) |
| What travels | this computer's code there, its work back | nothing |
| Its finished work | the branch `mother-claude/<computer>/<team>/<role>-<task>` here | stays there: the task records the folder, the branch and the commit |
| That computer's permissions for this one | *Run* | *Run* and *Drive* |
| Removing the role or the team | removes its worktree there | removes nothing there but what Mother Claude kept of it |

* **The folder** is written as that computer writes paths (a full path,
  no `.` or `..`: `422 invalid_cwd` otherwise) and is that computer's to
  judge — this one never looks at it. That computer checks it at every
  start of the role, as it checks a session somebody starts there from a
  phone: the folder exists and **Claude Code was trusted in it there**
  (open it once in Claude Code on that computer), it is a git repository —
  its top folder — when the role uses a worktree, and no team of that
  computer and no other team's role works in it (`409 folder_in_team`; the
  other way too: a team there is not started on a folder another
  computer's team works in). What it refuses is the role's last error on
  the team page, in words that name the folder and the computer, tried
  again a minute later.
* **Which computer** is the folder's. The role's own `machine` is left out
  or names that same computer (`422 machine_mismatch` otherwise). The lead
  never works in a folder of another computer, and a session of this
  computer cannot take such a role (`409 role_elsewhere`).
* **That computer must know the mode** (`teamRolesInPlace` among what it
  says it can do), and this is never assumed: an older Mother Claude there
  would run the role on a copy of this computer's code instead. So the
  team does not start (`409 update_needed`: *Update Mother Claude on
  DESKTOP-PC: it does not run a team's role in a folder of its own yet*),
  and a role does not start should that computer go back to an older one.
* **Permissions.** It needs that computer's *Run* permission for this one
  and its *Drive* permission: a session in a real folder of that computer
  is what *Drive* allows, where *Run* alone meant work in a copy. (Computers
  only ever gives *Run* together with *Drive*; that computer checks both
  all the same.) A role without permission prompts needs *Dangerous* too,
  as everywhere. Taking *Run* back there stops the role's session, as for
  every role that computer runs.
* **Its session** gets a local role's options: `-w <role>` the first time
  when the role uses a worktree (afterwards it runs in that worktree), the
  team's other folders *on that computer* it may use as `--add-dir` (its
  `addFolders`; never this computer's home folder), a charter that says
  where it runs and that nothing is copied between the computers, the
  guard with its globs relative to its worktree or folder there. That
  computer admits it with its own `capacity::admit`, the folder being the
  project.
* **Its work stays there.** No snapshot is taken and no branch comes here.
  At `task_done` that computer reads the folder — the branch checked out,
  its commit, how many tracked files are not committed, with the
  repository's filters off — and the task records it (`remote`: `inPlace`,
  the folder, the branch and the commit, with a note when nothing is
  committed yet, no branch is checked out or the folder is no git
  repository). A worker in a worktree of its own there commits first
  (*A task's diff*). The task's result names no branch: a branch of that
  computer is none here. The lead's charter says so, and that merging or
  pushing there is a task for that role, or yours. Its diff is read there
  (*A task's diff*), and the files its tasks deliver are checked and read
  there (*Deliverables*); no other git of Mother Claude's runs in the
  folder.
* **Nothing of the folder is ever reset or removed by Mother Claude.**
  Stopping the role, removing it there, removing the team, taking a
  permission back or unpairing only stop its session and, on a removal,
  forget what Mother Claude kept of it. The worktree Claude Code made and
  its branch (`worktree-<role>`) stay, as after any `claude -w`. That
  computer keeps the role's record apart (`role-in-place.json`), where a
  Mother Claude from before this mode never reads it: after going back to
  one there, the role is simply not known and its folder is left alone.
* **Code sync.** When the folder is one that code sync keeps the same as a
  folder of this computer, what the role changes there arrives here like
  any edit made there: you are told at the role's first start. For the
  same project on both computers the other mode is the right one.

## Managing a team

Once a team runs, you manage it from its page and the Teams page, on the
desktop or a phone, without stopping it:

| You want to | Where | Section |
|---|---|---|
| add, change or remove a role; change who approves, the review stages, the gate, the finish step | *Change the team* (the template's editor, on the team) | *Changing a running team* |
| answer a role the lead asks for | *Needs you* › *Grant or decline* | *A role the lead asks for* |
| start or decline a team the lead asks for | *Needs you* › *Start or decline* | *A team the lead asks for* |
| start a team that works for this one | *The application* › *Start it*, or *Start a team* › *Works for another team* | *Teams that work for a team* |
| change what a team owns, who answers its plans, and where its own repository belongs | *Works for …* › *Change*, on that team's page | *Teams that work for a team* |
| see every team of an application, and go between them | *The application*, on the leading team's page; the links on a task for a team and on a goal that is one | *One application in view* |
| pause, continue or stop all of them | *Pause all*, *Continue all*, *Stop all* | *Pausing and stopping an application* |
| name the files its teams share | *Change the team* › *Files they share* | *Shared files* |
| see everything the teams wait for from you | *Needs you*, first on the Teams page and the team's page; the menu's count | *What needs you* |
| stop the team's work for a while, at safe moments | *Pause the team*, then *Continue* | *Pausing a team* |
| have a task filed on a schedule | *Routines* › *New routine* | *Routines* |
| see what happened, and what each goal cost | *Activity and cost* | *Activity and cost* |
| take a template elsewhere, or bring one in | Templates › *Export*, *Import…* | *Templates* ("A template to and from a file") |

None of these is an approval card: what waits for you is a state of the
board or the team, read the same on every device and kept across a
restart. Changing the roster and the settings is `ManageData` (the
desktop or a paired device, never the local-script token); the rest is
any authenticated caller's, with the dangerous right wherever the team has
a role without permission prompts or a gate Mother Claude runs (*Who may
do what (HTTP)*).

## Changing a running team

A running team's roles and settings change without stopping it
(`orchestration::roster`):

| Route | What it changes |
|---|---|
| `GET /api/teams/{id}/template` | nothing: the template as the team runs it, what a change starts from (each role's own account is on the team's view) |
| `POST /api/teams/{id}/roles {role, account?, chosen?}` | adds a role (`201`, the team; `409 role_exists`); it starts when it has work, or with the team when it autostarts |
| `PATCH /api/teams/{id}/roles/{role} {role?, account?, chosen?}` | changes one: `role` is a JSON merge patch (RFC 7386) on the role as the template has it, `null` taking a field back; its id and whether it leads stay (`422 role_id_fixed`, `lead_fixed`); `account` is its own account (`null` or `""`: the team's). A model or effort changed here is **your choice** for the role (*What a role runs with*) unless `chosen` (`{model?, effort?}`, true or false) says otherwise: `false` gives it back to your routing policy, and what the role has stays as its default |
| `DELETE /api/teams/{id}/roles/{role}` | removes one |
| `PATCH /api/teams/{id}/settings {…, acceptCommand?}` | who approves (`approvals`), the review stages (`review`), the flow (`flow`), the idle stop (`idleStopMinutes`), the files its teams share (`shared`, a list, replaced whole), the tools of other apps its roles use (`outsideTools`, a list, replaced whole) and, of `integration`, `review`, `gate`, `gateRunner`, `gateMinutes`, `checks` (a list, replaced whole), `finish`, `target` and `mergeBy`, each merged in the same way. The team's branch stays (a goal's base and its final review are read on it); anything else is `422 invalid_settings` |

Each one is the team's template changed, checked as a new template is
(`422 invalid_template`, the template editor's messages) and as a start
checks a role (`422 folder_missing`, `account_unknown`,
`not_a_git_repository`, `machine_unknown`, `machine_mismatch`, `403
untrusted_cwd` for its own account's folder), then published.

On the team page, *Change the team* — or a role card's edit button, that
role shown first — opens the team's template in the template editor.
*Save changes* sends what differs through these routes in the order they
take it (roles added, roles changed, the settings, roles removed), so a
review stage or a handoff goes before the role it names. What a running
team keeps shows read-only there (its name, folders, branch and role ids;
the lead stays the lead), the JSON tab only shows the template, and where
the roles sit on the canvas is not kept. A role's own account is chosen in
its panel, and so are its model and effort: there *By your rules* is no choice.
A refusal stops the save, and what was made stays made: the
editor reads the team again, so the next save sends only what is left.

* **When a change takes effect.** Another **model or effort** is taken at
  once by a role whose session runs, for the work at hand too
  (`launcher::tune_role`; a conversation of ChatGPT's takes it with its next
  turn), and by one that is starting as soon as it runs
  (`launcher::catch_up`). Its task on the board says so. One you set in that
  session yourself stays. The rest waits for its next start: its
  mode, tools, charter and budget are fixed when a session starts. Its paths
  hold at once: the guard reads
  them at each tool call. A conversation whose charter changed — its own
  role, or how the team works: the other roles, the review stages, the
  gate, who approves — is told its whole charter at its next resume,
  once, in a `[Mother Claude · role changed]` block in place of the
  update block (`RoleSlot.charter_changed`). A lead that runs hears at
  once of an edit that changes its charter (`[Mother Claude · team]`: a
  role added, with what it is for, or removed; a role or a setting
  changed).
* **A permission mode you switch on a role's own page** is the role's from
  then on, also when it starts again: the list there says so before you pick.
  It is this same edit, with its history and the rights it takes
  (`POST /api/sessions/{id}/mode {mode, forRole: true}` → `role: {kept, code?,
  message?}`, `roster::keep_mode`), made from a paired computer too, as the
  switch itself is. *Plan* is for one piece of work and stays the session's. A
  request without `forRole`, as an older Mother Claude sends it, switches the
  session alone, and so does the page of a role that runs on another computer:
  *Change the team* sets the mode of that one.
* **A session Mother Claude restarts in place** — Bypass permissions for one
  that started without them, another account — stays the role's: what its launch
  gave it for good, its charter, the team's tools, its settings, its budget and
  the guard, comes along (`SpawnOptions::lasting`), and meanwhile the loop
  leaves it alone. One switched to another account runs there until it stops;
  its next start is under the account the team names, in a new conversation.
* **Where a role works** — its folder, its worktree, its computer, its
  account — changes only while nothing of it runs or waits there: its
  session stopped, its tasks done, cancelled or back on the board (`409
  role_busy` says which). It starts a new conversation at its next start
  (the earlier one is kept among its `previous` sessions), and a binding
  it had on another computer is taken away there, as a removed team's is
  (asked again while that computer is away).
* **Removing a role** waits for its session to stop and for nothing to
  name it: its open tasks, a review stage, the flow, the merge
  (`integration.mergeBy`) and — for the last role of a kind — tasks and
  stages that name the kind (`409 role_busy`). The lead stays. The board's
  history keeps the role's name.
* **Rights.** All of these but the read are the desktop's or a paired
  device's (`ManageData`, never the local-script token): they rewrite what
  sessions are told and may touch. The dangerous right is needed when the
  role an edit leaves runs without permission prompts, when an edit gives
  a role another computer (taking one back here needs none), and when
  Mother Claude is to run a gate it did not run — turned on, or another
  command — with that command confirmed (`409 confirm_command`, then
  `acceptCommand`: its SHA-256, as at a start). A team whose gate is not
  the command confirmed for it (*What needs you*) has it confirmed as it
  is by settings that change nothing else (`{}`, then with
  `acceptCommand`). Such an edit makes its
  editor the team's starter, whose rights the team's later launches run
  with; from a device only when it could start each of the team's roles on
  this computer itself (`403 untrusted_cwd` for a folder Claude Code was
  not trusted in). A role made to ask again, or a gate given back to the
  lead, needs no right.
* **One at a time.** An edit is made under the lock a start claims a role
  under: what a role that is starting is told, or where it works, is not
  changed under it (`409 role_busy`: try again in a moment), and a start that read the team before an edit
  is refused once and starts as the team is now at the next pass. An edit
  whose team changed meanwhile is `409 team_changed`.

Every edit is audited (`team.role.add`, `team.role.change`,
`team.role.remove`, `team.settings`: the team, the role, the fields it
changed — never their text —, whether it needed the dangerous right, and
the gate command's SHA-256) and a device's is told to the desktop.

**Earlier settings.** Each edit keeps the template it replaced, with the
roles' own accounts and what was chosen for them then (`roster::history`: `<app data
dir>/teams/<team>/revisions/<n>.json`, 0600, the last 20, gone with the
team), and says the edit that replaced it: its role, the fields it
changed in words, and who made it. `GET /api/teams/{id}/revisions` lists
them and `GET …/revisions/{n}` reads one whole. Going back has no route
of its own: in the team's editor (*Change the team*), the **Earlier
versions** tab lists them, *Go back to this* loads one, and *Save
changes* makes the edits that bring the team there, in the order above —
each refused, confirmed and audited as any edit is (`409 role_busy`, the
dangerous right, `409 confirm_command`) and kept in its turn.

### A role the lead asks for

A lead that finds the team short of a role asks for it with
`team_propose_role` (`orchestration::requests`): the role as a template
names one — `id`, `title`, `description`, `charter`, the files it may
change (`paths`, globs in its folder) or `readOnly: true`, and if it
likes `kind`, `worktree`, `folder` and `addFolders` (folders the team
has), `model`, `effort`, `permissionMode` (`default`, `acceptEdits` or
`plan`) and `classes` — and `why` the team needs it (2,000 characters at
most).

* **What stays yours to set.** A role without permission prompts (`403
  dangerous_blocked`), on another computer (`403 machine_blocked`), under
  another account, with folders beyond the team's (`addDirs`) or with a
  budget is never asked for: the tool refuses each by name and tells the
  lead to say in `why` what the role needs. You give them by changing the
  role once it is in the team (*Changing a running team*).
* **Who grants it** is the team's own setting, never an approval card:
  you (`approvals.roles: "user"`, the default, as in every built-in), or
  the lead itself (`"lead"`), whose role then joins at once (the template
  editor's *Who grants a role the lead asks for*). A request is
  a state on the team (`Team.role_requests`: the ones that wait, and the
  20 newest answers), so it survives a restart and waits on the phone as
  on the desktop.
* **Limits.** At most three wait at once (`409 requests_full`), one per
  role id (`409 request_open`), and the roles asked for count toward a
  team's sixteen (`409 roles_full`). A role the team has is `409
  role_exists`. It is checked as any role added to a running team — the
  template's rules (`422 invalid_role`), the folder it would work in
  (`422 folder_missing`, `not_a_git_repository` for a worktree role, `403
  untrusted_cwd`) — when it is asked for and again when it is granted.
* **You hear of it**: a notice on the desktop, a push (*The lead asks for
  a role*, under the *Plans* notifications) and the team's view
  (`roleRequests`: the ones that wait, with the role and why). You answer
  with `POST /api/teams/{id}/role-requests/{n} {allow, reason?}`
  (`ManageData`; `GET /api/teams/{id}/role-requests` lists them all,
  newest first), or from its sheet under *Needs you* (*What needs you*).
  Granting adds the role as `POST …/roles`
  does, with its checks; it never needs the dangerous right, as nothing
  the lead may ask for does. An answer is final (`409 request_decided`).
* **The lead hears your answer** at once, or at its next start, in a
  message that starts `[Mother Claude · team]`, with what you said
  (`reason`). A role you granted is in its charter from its next start
  (`RoleSlot.charter_changed`), and it hands that role tasks as any
  other's.

Each step is audited: `team.role.request` (the team, the request, the
role and its charter's SHA-256 — never the text), `team.role.add` with the
`request` it granted (`by: "lead"` where the lead added it) and
`team.role.decline`; a device's answer is told to the desktop.

### A team the lead asks for

A lead that finds a part of the work too large for a role — a module with
several features, a mini-app — asks for a team with `team_propose_team`
(`orchestration::links::requests`): one its template names by `id` alone, or
a new one with its `title`, `description`, the `template` of yours it starts
from, the files it `owns` (and `mount`), and `why`.

* **Only you start it**, whatever the team's settings say: a team costs money
  and takes places. The tool refuses a folder, a computer, an account, a
  budget and a permission mode by name, and a template with roles that run
  without permission prompts (`403 dangerous_blocked`): all of that you
  choose as you start it.
* **Limits.** At most three wait at once (`409 requests_full`), one for an
  id (`409 request_open`); a team leads eight, the ones asked for counted
  (`409 too_many_teams`); one that works for another leads none (`409
  team_is_led`). A template that is not there is refused with the list of
  yours.
* **You hear of it** as of a role the lead asks for: a notice, a push (*The
  lead asks for a team*, under *Plans*) and *Needs you*. **To grant it, start
  the team** (`POST /api/teams` with `ledBy {team, request}`); to decline it,
  `POST /api/teams/{id}/team-requests/{n} {allow: false, reason?}`
  (`ManageData`). `GET /api/teams/{id}/team-requests` lists them all; the
  last 20 answers are kept (`Team.team_requests`).
* **The lead hears** your answer either way — and of every team that starts
  to work for its own, asked for or not: its name, where it works, what it
  owns and who approves its plans.

Audited: `team.team.request` and `team.team.decline`, and the start, which
names the link.

## What needs you

What a running team waits for from you is one list
(`orchestration::needs`), computed from the board's and the team's own
states each time it is read and never stored: it survives a restart,
shows on a phone as on the desktop, and is no approval card.

| Kind | When | What you do |
|---|---|---|
| `plan` | the lead asks you to approve a goal's plan (`approvals.plan: "user"`; *Goals*) | approve it, or send it back |
| `review` | a task's work is at a review stage of yours (`"by": "user"`; *Review stages*), past its gate | your verdict |
| `finalReview` | a goal's final review is at your stage (*Finishing a goal*) | your verdict |
| `roleRequest` | the lead asks for a role (*A role the lead asks for*) | grant or decline it |
| `teamRequest` | the lead asks for a team to work for its own (*A team the lead asks for*) | start it, or decline it |
| `teamStopped` | tasks wait for a team that works for this one and is stopped (`waitsFor`); no push: you stopped it | resume that team, or cancel the task |
| `question` | a task's holder needs a decision or context the lead passed on to you, or access (*Results and what a task needs*); or the lead asks you about a goal (*Questions on a goal*: one for each goal, however many of its questions wait) | answer it on the task, or on the goal's sheet |
| `roleWaits` | a role has waited 10 minutes or more to start, with the reasons (your limits, a usage window, a budget, another computer to update, Mother Claude's tools off) | make room, or let it wait |
| `roleFailed` | a role could not start, and does not run (its last error) | what the error says, or start it again |
| `gate` | the gate Mother Claude runs is not the command confirmed for the team, or its last run on a task still open could not start (*The gate*) | confirm the command (`PATCH …/settings` with `acceptCommand`), run it again, or give the gate back to the lead |
| `checkWaits` | checks of a task or a goal have waited 10 minutes or more for a computer that is off, or that cannot run them now (*Checks on other computers*), one for each computer | have it run them (switch it on, give the permission it misses), or go on without it |
| `stalled` | a role has sat quiet 20 minutes with moves of its own after Mother Claude reminded it of them, or its session has given no sign of life in a turn for 30 (*A role that stops without a result*) | look at its session: write to it, interrupt or stop it |
| `outside` | a task is set aside until you have done something elsewhere, such as a sign-off in another app (*A task that looks again later*): the line its role wrote, its address a link | do it there, then *Done* here, which has the role go on at once; without it, it looks again at its time |
| `budget` | a project the team works in on this computer has spent its daily budget, or a role session its own (docs/ROUTING.md) | raise it, or wait for tomorrow |

Each one has its `kind`, `since` (when that is known), `title` (the goal,
task or role it is about, the gate's command, the budget), `detail` (a
sentence) and the `goal`, `task`, `role`, `request` or computer (`machine`,
`machineName`) it names. The
team's view carries its own (`needs`, on the `{t:"teams"}` frame), and
`GET /api/teams/needs` lists every running team's, each with its `team`
and `label`, oldest first (those whose start is not known after them).
After a change to its board the team's view goes out again at the
launcher's next pass (once for all the changes since), so what the frame
carries follows the board. A stopped team needs nothing: its work does not go on, and what waited is
back once it resumes.

Each kind reaches a phone as a push when it begins: *A plan waits for
your approval*, *Task ready for review*, *A goal waits for your final
review*, *The lead asks for a role*, *A task needs your answer*, *A task
waits for something you do elsewhere* (once for each line), *The
lead has a question*, *A role waits to start* (after the 10 minutes), *A role could not start* (once
for each new error, not at each try), *The gate could not run*, *A check
waits for a computer* (after the 10 minutes, once for each computer however
many checks it keeps waiting), *A team is stalled* (once, when it begins),
and the budget alerts.

**One reminder.** A need still waiting after the time you chose (Teams ›
Capacity › Settings › *What still needs you*: `scheduler.json`
`needsReminderMinutes`, 60 by default, 0 for never, at most 1,440;
`ManageData`) gets one more push, *Still waiting · …*, under the setting
its first push follows (`launcher::remind_needs`, once a minute). Each
need once, by what it is about, kept while Mother Claude runs; one that
had already waited that long when Mother Claude first looked after a
start (reminders on or not) gets none, so a restart sends nothing again,
and turning reminders on sends what came due since; a need that ends and
comes back is news again; a paused team's needs wait until it goes on.
A spent budget, which has alerts of its own, and a need whose start is
not known (a role that could not start, a gate command not confirmed)
get none.

**On the screens** (`pages/teams/team-needs`) *Needs you* comes first: on
the Teams page every running team's, each with its team, before the teams
themselves (each team's card counts its own: *2 need you*); on a team's
page its own, above the roles — and on the page of a team that leads
others, what any team of the application waits for (*One application in
view*). The menu's Teams item and the phone's Teams
tab carry the count of them all. Each line has its kind, how long it has
waited, what it is about, a sentence and one button. On the team page it
answers in place: *Read the plan* and *Review the change* open the goal's
sheet, *Review it* and *Answer it* the task's (a question on a goal, the
goal's), *Grant or decline* the role
request's sheet (below), *Start it again* starts a role that could not
start, and the gate's command is confirmed as at a start (*Confirm the
command*: the command shown, then confirmed with its SHA-256) or the gate
given back to the lead (*Give the gate to the lead*); a gate's run that
could not start opens its task, and *See the role* brings a stalled role's
card into view, focused. On the Teams page each line is a link to the
team's page at that sheet — a team's address takes `?goal=<n>`,
`?task=<n>`, `?request=<n>` and `?role=<id>` and opens it once the page
has loaded — or
to the team's page itself (*Open the team*: a role that could not start,
the gate's command). A role that waits and a budget go to *Capacity*
(`#/teams/capacity`) from both. On a phone the roles below are an
indented list.

**A role request's sheet** shows the role as the lead asked for it — its
title, id and kind, why the team needs it, what it is for, the folder it
works in and whether in a worktree of its own, what it may change (or that
it changes no file), the folders it also uses, the model and permission
mode it runs with, the classes of task it usually takes, and its
instructions, folded — then *What you tell the lead (optional)*, *Decline*
and *Add the role*. A request answered meanwhile says so.

## Pausing a team

*Pause the team* (`POST /api/teams/{id}/pause`, `orchestration::pause`)
holds a running team where it is, and *Continue* (`POST …/unpause`) lets
it go on. While it is paused (`Team.paused`):

* nothing of it starts, is handed out or stops as idle: the launcher's
  pass skips it (a role that waited for room waits no longer), a role's
  `task_claim` takes only a task it holds already (`team_paused`),
  starting a role or giving it to a session is `409 team_paused`, and no
  gate of its starts (one that runs finishes);
* what is written to its roles waits: a message in the thread is kept for
  each role with the reason *the team is paused*, and the board's notices
  (a task added or changed for it) wait with the role;
* the board goes on: you and a phone add, change and cancel tasks, approve
  plans and answer what needs you, and reviews open as the board says.

**Its sessions are paused as one session is paused by hand**
(`usage_guard::pause_session`; Help › Messages and control): each session
Mother Claude runs here at its safe moment — between two steps, never
inside one unless you choose *Pause now* — its background agents and
workflows finishing their work and the messages queued behind its turn
held. While a step, an answer it waits for or background work runs in any
of them, the pause answers `409 confirm_pause` with each such role's
`{role, title, preview}` until it is `confirmed`: *Pause the team?* lists
them (the step and how long it has run, the answer it waits for, its
background work, the messages held), then *Pause after each step* or
*Pause now*. A team paused already takes `now` for the sessions still
finishing their step (*Pause them now* on its banner). A session another
pause holds already (yours by hand, or a plan limit's) is left to that
one, and the team's going on never ends it; once that pause has ended,
the team's holds the session. A session that comes up while the team is
paused (a start under way when it paused) is held too. A role session
started elsewhere, or one on another computer, can't be paused from here:
one in a turn is told to finish its step and take nothing new
(`[Mother Claude · team]`), and told when the team goes on.

**Continue** resumes each session the team's pause still holds — each
told what stopped and handed what it held, as a session's *Resume* does —,
tells the sessions it told to stop that the team goes on, and hands each
role what waited for it, the notices first; the thread's messages follow
and the launcher starts what the board has for the roles, as it does
after any wait. A session that ended meanwhile is not continued by the
pause: its role starts again as any role does, with what waited for it. A
session you resumed or wrote to yourself meanwhile goes on as you let it.
**Stopping the team ends its pause**: its sessions stop, and what the
pause held of them goes as their queue does.

**On the screens**: the team page's head has *Pause the team* while it
runs and *Continue* while it is paused, beside *Stop the team*; a paused
team says *paused* beside its name and on its card on the Teams page; a
banner says who paused it and when, what holds while it is paused, which
roles still finish their step, and *Pause them now*. Each role's card
carries how a pause holds its session — *pausing…* (until its safe
moment), *paused*, or *told to stop* (one Mother Claude can't pause) — and
a paused team's roles offer no *Start* or *Take role…*. A phone pauses and
continues a team as the desktop does.

## Routines

A routine puts a task on the team's board on a schedule — "every Monday
at 09:00: update the dependencies" — with Mother Claude's own timer: no
model, no tokens until its task is handed out (`orchestration::routines`).
Its times are the scheduled prompts' (`claude::schedule::Repeat`: once,
every day, on chosen days of the week, or a five-field cron expression,
in the local time of the computer the team runs on); a team keeps 20 at
most (`Team.routines`, saved with the team).

**What it files** is a task as you add one on the board: a title, what to
do, for a role, any role of a kind, or nobody (the lead gives it), its
priority and class, acceptance, files and constraints. Never a goal, what
it depends on or where it comes from — the board changes them meanwhile
(`422 invalid_routine`) — and the board checks the rest as it checks your
tasks (`422 invalid_task`: a role or kind the team does not have). The
task is Mother Claude's (`createdBy` *Mother Claude*) and names its
routine (`routine`); it waits, is handed out and is reviewed as any task.
The lead hears of each one, and is started for one that names nobody: that
one is its to give.

**When it files** (`routines::tick`, at each pass of the launcher): its
next time is kept *before* its task is filed, so a crash never files it
twice. With *Skip it while the last task it filed is still open*
(`skipIfOpen`) nothing is filed while that task is open, and the run says
so. **A stopped or paused team files nothing**; a time missed while
nothing ran — Mother Claude not running, the team stopped or paused — is
still filed within 15 minutes for a repeating routine and within a day
for a one-time one (the scheduled prompts' rule), later it is recorded as
*missed* and a repeating one waits for its next time. A task that could
not be filed (the board refused it, a role it names was removed) is
recorded as *not filed* with why, and the desktop is told. A one-time
routine is done once it ran, and goes a week later.

**File now** (`POST …/routines/{id}/run`) files its task at once, whatever
its time and whatever is open (a one-time routine is then done). *Turn
off* keeps a routine and its place without filing; turning it back on, or
giving it new times, counts its next time from now.

**What it did**: a routine keeps its last 20 runs (`Routine.history`;
`last` stays as it was, for an older build), read newest first with when
and how each went and, for a filed one, its task as the board has it
now and what that task cost, joined from the scheduler's outcomes at
each read, never stored (`GET …/routines/{id}/history` → `{runs, total,
pending}`). A routine's task may name deliverables, as a task does.

**A template's routines.** A template may come with routines
(`Template.routines`, five at most, each repeating: a one-time one is a
team's own), checked on save for the template's roles and read one by
one, so one this build cannot read is left out rather than the
template. A start keeps only the ones its starter ticks (`routines`:
their places in the template; *Starting a team*), checked for the roles
the team will have before anything is made (`422 invalid_routine`), as
the team's own; the team's copy of its template keeps none, and the
start's audit says how many. The import sheet shows each one with the
task it would file, every word: a role follows it as it follows a task.

**On the screens**: the team page's **Routines** lists each one — what it
files and for whom, when it repeats, when next (or *Off*, *Done*), and how
its last run went (*Filed task 12*, *Skipped*, *Missed*, *Not filed*) with
the task a tap away — with *File now*, *Turn off*/*Turn on*, *Change* and
*Remove*, and *History* once it has run (its runs, the tasks they filed
and what they cost); *New routine* opens the form: the task, then
*When*, as the scheduled prompts' (the next three times as the team's
computer counts them, and its time zone when it differs from the
device's). A phone does
all of it as the desktop does. A team with a role that runs without
permission prompts keeps adding, changing and filing its routines to the
desktop and the devices with the dangerous right: their tasks run with
nobody asked.

## Activity and cost

**What happened** in a team, newest first (`orchestration::activity`,
`GET /api/teams/{id}/activity`): its board's history — each task's and
goal's, its rulings and review verdicts among them — and what the roles
holding its tasks noted of their progress; its thread; and the audit's
`team.*` lines that name it: the team started, stopped, paused, let go on
and its settings changed; a role started, stopped, given to a session or
taken back, added, changed or removed; a role the lead asked for and how it
was answered; the guard's refusals; the gate's runs; a routine's runs and
changes; a role on another computer started, stopped, woken and its work
brought back. Each event says who: you, from where (*desktop*, or the
device's name), a role (the lead marked *(lead)*) or Mother Claude. It is
read at each request, never kept, so nothing new is stored and what the
board, the thread and the audit no longer keep is gone from it too (a
task's or goal's last 100 history entries, the thread's last 200
messages, the audit's file and the one before it). Left out are the
audit's lines that say again what the board or the thread holds
(`team.task.*`, `team.goal.*`, `team.message`) and a role elsewhere's every
board call (`team.remote.board`); a guard's refusal names the file, never
its path, and a note or a message is quoted to 280 characters.

`?kind=` chooses what to read (`task`, `goal`, `message`, `team`,
comma-separated; every kind when none is named, `422 invalid_kind` for
another); `?limit=` (50, at most 200) and `?before=` (epoch ms: the last
event's `at`) read a page at a time, a page keeping its last millisecond
whole so that `before` skips nothing, and `more` says whether there is
more. (`GET /api/teams/events` is something else: Claude Code's own agent
teams, seen through hooks.)

**Cost by goal** (`GET /api/teams/{id}/costs` → `{goals, total, pending,
estimateNote}`, `reports::goals`): the ends of the board's tasks the
scheduler recorded (`outcomes.jsonl`, docs/ROUTING.md) by the goal
each task is for — a task's reviews count to its goal, and so does the
goal's final review — the goals in their order and the work of no goal
last, each with its title and where it stands, its tasks, how they ended,
tokens and estimated dollars, and how often it needed you (`neededYou`,
as *How a goal went* counts it); the board's total; and how many ends' usage
is still being read from their transcripts (`pending`). Which goal a task
is for is read from the board, so the scheduler's records stay as they
are. The dollars are estimates (`estimateNote`): shown, never a stop — no
goal has a budget of its own.

**On the screens**: the team page's **Activity and cost**, under
Routines, is closed until you open it (each device keeps whether it is
open). Open, it shows the cost by goal — a goal's name opens it; tokens
and the cost per completed task on a wide screen — then **What happened**,
filtered to *Everything*, *Tasks*, *Goals*, *Messages* or *The team*: each
event with who, what and when, the task or goal it concerns a tap away,
and *Show earlier* for the next page. It reads again when the board, the
thread or the team change. A phone shows the same.

## Hooks

The plugin's `hooks.json` adds six observe-only events: `TeammateIdle`,
`TaskCreated`, `TaskCompleted` (Claude Code's own agent teams in interactive
sessions — Sessions › Agents › Teammates lists them; Mother Claude does not
run them),
`PreModelSwitch` / `PostModelSwitch` (the model of a role a foreign session
holds, shown on the team page) and `ConfigChange` (a foreign role session
changing settings is audited, `team.config_change`). They come only from
sessions Mother Claude does not own: in an owned session the plugin's
scripts exit at once (`MOTHER_CLAUDE_OWNED=1`), and an owned role session
reports through its own stream (the guard through `initialize.hooks`). **`WorktreeCreate` and `WorktreeRemove` are
deliberately not registered**: a `WorktreeCreate` hook *replaces* Claude
Code's git worktree creation ("Hook failure or missing path fails creation",
hooks reference; confirmed in the CLI binary), so an observe-only one in the
user-scope plugin would break `-w`, `isolation: "worktree"` and background
sessions everywhere. Worktrees are read from the role sessions instead.

## Who may do what (HTTP)

| Route | Guard |
|---|---|
| `GET /api/team-templates`, `POST …/validate` | any authenticated caller |
| `POST/PUT/DELETE /api/team-templates…`, `…/{id}/duplicate` | `ManageData` (the desktop or a paired device; never the local-script token) |
| `GET /api/team-templates/{id}/revisions`, `…/revisions/{n}`; `POST …/revisions/{n}/restore` | any authenticated caller reads a template's earlier versions; bringing one back is `ManageData`, checked as a save (`422 invalid_template`, `409 builtin_template`, `404 template_not_found`/`revision_not_found`: *Templates*) |
| `GET /api/team-template-proposals`, `DELETE …/{id}` | any authenticated caller reads what sessions proposed; dismissing one is `ManageData` (`404 proposal_not_found`); saving one is `POST /api/team-templates {template, proposal}` (*A session proposes a template*) |
| `GET/POST /api/teams`, `…/{id}`, `/stop`, `/resume`, `DELETE` (stopped only) | any authenticated caller; a stop (`confirmLinks`) and a removal (`?confirmLinks=true`) that touch another team are `409 confirm_links` first (*Teams that work for a team*); starting or resuming a team with a role without permission prompts needs the dangerous right; a start that brings its own changes to the template (`adapted`) is `ManageData` (*Changing more for one team*); one that does not say who runs a role ChatGPT would run is `409 confirm_assistants` with its `roles` (*Who runs a role*). Where checks name a computer, `checkMachines` (start, resume, `…/settings`) says which where several fit (`409 choose_computer`, `422 machine_unknown`, `machine_mismatch`, `check_unknown`: *Checks on other computers*) |
| `…/roles/{role}/start`, `/stop`, `/take` (`POST`, `DELETE`) | any authenticated caller; giving a role to a session without permission prompts, or a role that runs without them to a session Mother Claude runs, needs the dangerous right; starting and taking are `409 team_paused` while the team is paused |
| `…/pause` (`POST {now?, confirmed?}`), `…/unpause` (`POST`) | any authenticated caller, as a session's *Pause* and *Resume*: `409 confirm_pause` (with `roles`) until `confirmed` while work runs in its sessions, `409 team_stopped`; `409 not_paused` (*Pausing a team*) |
| `…/template` (`GET`) | any authenticated caller: the template as the team runs it |
| `…/revisions` (`GET`), `…/revisions/{n}` (`GET`) | any authenticated caller: the settings each edit replaced (`404 revision_not_found`); going back is edits (*Changing a running team*) |
| `…/roles` (`POST`), `…/roles/{role}` (`PATCH`, `DELETE`), `…/settings` (`PATCH`) | `ManageData`; the dangerous right for a role without permission prompts, a role given another computer, or a gate or checks Mother Claude is to run anew (`409 confirm_command`); `409 role_busy`, `409 team_changed` (*Changing a running team*) |
| `…/team-requests` (`GET`), `…/team-requests/{n}` (`POST {allow: false, reason?}`) | any authenticated caller reads the teams the lead asked for; declining is `ManageData` (`404 request_not_found`, `409 request_decided`, `422 start_it`: starting the team is what grants it, *A team the lead asks for*) |
| `…/role-requests` (`GET`), `…/role-requests/{n}` (`POST {allow, reason?}`) | any authenticated caller reads the roles the lead asked for; answering is `ManageData` (`404 request_not_found`, `409 request_decided`, `422 invalid_decision`; a grant is checked as an added role: *A role the lead asks for*) |
| `…/tasks` (`GET`, `POST`), `…/tasks/{n}` (`GET`, `PATCH`), `…/tasks/{n}/review` (`POST`) | any authenticated caller: a phone follows, adds, reprioritises, reassigns, accepts, cancels and gives a verdict; what a task depends on is checked (`422 invalid_task`), a wait ends by what it waits for, never by hand (`409 task_conflict`), and a verdict naming a commit the work moved on from is `409 work_moved` |
| `…/goals` (`GET`, `POST`), `…/goals/{n}` (`GET`, `PATCH`), `…/goals/{n}/send-back` (`POST`), `…/goals/{n}/review` (`POST`) | any authenticated caller, as the tasks: a phone sets, edits, approves (`status: active`), sends back, gives a final review's verdict, closes and cancels goals; a status no goal has is `422 invalid_goal`, an unknown goal `404 goal_not_found`, a send-back with no plan waiting or a verdict with no final review waiting for it `409 goal_conflict`, an approval naming a plan that changed since `409 plan_changed`, a verdict naming a change the team's branch moved on from `409 work_moved`; what a goal comes after is checked (`422 invalid_goal`, a cancelled one `409 goal_conflict`: *Goals in order*) |
| `…/goals/{n}/questions/{q}` (`POST {picked?, text?}`) | any authenticated caller, as approving a plan: your answer to the lead's question (*Questions on a goal*); `404 question_not_found`, `409 goal_conflict` once it is answered or withdrawn or its goal ended, `422 invalid_goal` for an answer it does not take |
| `…/goals/{n}/retrospective` (`GET`) | any authenticated caller: how a goal went (*How a goal went*; `404 goal_not_found`) |
| `…/goals/{n}/suggestions/{s}/apply` (`POST {acceptCommand?, alsoTemplate?}`), `…/dismiss` (`POST`) | `ManageData`, and what the edit it makes needs (the dangerous right, `409 confirm_command`, `409 role_busy`); `404 suggestion_not_found`, `409 suggestion_decided`, `422 suggestion_not_applicable`, `409 builtin_template` (*Suggestions*) |
| `…/decisions` (`GET`, `?goal=`, `?task=`) | any authenticated caller: the rulings on the board; a ruling is given with `PATCH` on its task or goal (`422 invalid_task`, `invalid_goal` when a part is missing) |
| `…/tasks/{n}/diff`, `…/goals/{n}/diff` (`GET`, `?file=` repeated, `?max=`) | any authenticated caller: what the work changed (*A task's diff*); `404 task_not_found`/`goal_not_found`, `409 diff_not_recorded` when where it starts or ends was not recorded, `409 diff_elsewhere` for work in a folder of another computer that can't be reached or does not read it yet, `422 invalid_diff` for a path that is not a relative path in the project, `422 git_failed` |
| `…/tasks/{n}/deliverables/{k}` (`GET`) | any authenticated caller: a file the task delivered, by the path its board kept (*Deliverables*); `404 task_not_found`/`deliverable_not_found`, `409 not_delivered`, `409 deliverable_elsewhere`, `403 deliverable_refused`, `413 deliverable_too_large`, `415 deliverable_not_shown`, `422 read_failed` |
| `…/tasks/{n}/deliverables/{k}/open` (`GET`) | any authenticated caller: the address to play or save that file from, or how much of it has come from another computer (*Deliverables*); refused as reading it is |
| `GET /api/media?ticket=…` (`&save=1`) | whoever holds that address, while the one it was given to may use it: the file, whole or the part `Range` names (`404 media_gone`, `409 media_changed`) |
| `…/tasks/{n}/deliverables/{k}/reveal` (`POST`) | the desktop only: that file selected in the file manager (`409 not_delivered` when no folder here has it) |
| `…/sources` (`PUT {sources: [{session, machine?}]}`) | `ManageData`: the sessions the team may ask, all of them (*Sessions a team may ask*); `422 too_many_sessions`, `session_is_role`, `not_supported`, `unknown_session` |
| `POST /api/teams/models` (`{template, adapted?, project, account?, folders?, overrides?, quick?}`) | any authenticated caller: what each role of a team started so would run with, and who says so (*What a role runs with*); nothing starts and no decision is noted. With `adapted`: `ManageData`, as on the two like it below |
| `POST /api/teams/tools` (`{template, adapted?, project, account?, folders?, overrides?}`), `…/tools` (`GET`) | any authenticated caller: the tools of other apps a team would use, or uses, which run without a card, and whether the roles' accounts have their servers (*Tools of other apps*) |
| `…/tools` (`PUT {allow: [name]}`) | `ManageData`, and the dangerous right to let one more run without asking: all of those that do; `422 tool_not_named` |
| `…/quick` (`PUT {quick}`) | `ManageData`: a first version soon, or with every review again (*A first version soon*) |
| `…/spread` (`PUT {spread}`) | `ManageData`, and the dangerous right to turn it on: whether the workers that have not started yet go where there is room (*Where a role runs*) |
| `…/unasked` (`PUT {unasked}`) | `ManageData`, and the dangerous right to turn it on, as at a start (`unasked`): whether its roles in Bypass permissions are asked what Claude Code still asks there (*Never asked*) |
| `POST /api/teams/assistants` (`{template, adapted?, project, folders?, overrides?}`) | any authenticated caller: whom each role that is ChatGPT's where a computer has it would go to (*Who runs a role*); nothing starts |
| `…/tasks/{n}/gate` (`GET ?check=`, `POST`, `DELETE`) | any authenticated caller reads a task's gate and its log, or a check's on another computer (`404 gate_not_run`), and cancels it (`409 gate_not_running`); running it again needs the dangerous right (`409 gate_not_ours` when Mother Claude does not run that task's gate, `409 gate_not_now` while it runs or outside review). Starting or resuming a team whose gate Mother Claude runs needs the dangerous right and the command confirmed (`409 confirm_command`, `422 gate_dangerous`) |
| `…/goals/{n}/gate` (`GET ?check=`, `DELETE`) | any authenticated caller reads and cancels the checks on a goal's whole change, as a task's (`404 gate_not_run`, `409 gate_not_running`) |
| `…/tasks/{n}/gate/skip`, `…/goals/{n}/gate/skip` (`POST {machine}`) | any authenticated caller, as cancelling: the checks go on without a computer that keeps them waiting, no pass and said for good (`409 gate_not_waiting`); no session can |
| `…/goals/{n}/packages/{check}/{k}` (`GET`), `…/reveal` (`POST`) | any authenticated caller saves a file a check made, always as a download; the desktop alone has it shown in the file manager (`404 package_not_found`: *Packages*) |
| `…/routines` (`GET`, `POST`), `…/routines/preview` (`POST`), `…/routines/{id}` (`PATCH`, `DELETE`), `…/routines/{id}/run` (`POST`), `…/routines/{id}/history` (`GET`) | any authenticated caller, as the tasks; adding, changing and filing one need the dangerous right while the team has a role without permission prompts (`403 dangerous_blocked`); `422 invalid_routine` (times that never come, a task with a goal, twenty already), `422 invalid_task` (the board's own checks), `404 routine_not_found`, `409 routine_not_filed` with why (*Routines*) |
| `…/activity` (`GET`, `?before=`, `?limit=`, `?kind=`), `…/costs` (`GET`) | any authenticated caller: what happened in the team, and what its goals cost, estimated (*Activity and cost*; `422 invalid_kind`) |
| `…/messages` (`GET`, `POST`) | any authenticated caller reads the thread and writes in it; writing to a role without permission prompts needs the dangerous right — and, for a role on another computer, that computer's *Dangerous* permission for this one (`403 dangerous_blocked`; to every role it is left out); a role on a computer that carries no team messages is not written to (`422 invalid_message`; to every role it is left out) |
| `…/application` (`GET`) | any authenticated caller: every team of the application `{id}` is in, at once (*One application in view*) |
| `…/application/pause` (`{now?, confirmed?}`), `…/application/unpause`, `…/application/stop` (`POST`) | any authenticated caller, as for one team: `409 confirm_pause` (with `roles`, each with its `team` and `label`), `409 not_paused`, `409 team_stopped`; the application as it is then (*Pausing and stopping an application*) |
| `POST /api/teams/projects` | the desktop only (`DesktopOnly`): a new project folder |
| `POST /api/teams/copies` | the desktop only: what a copy of a project would hold (`dryRun`), or the copy (*A copy of a project*) |
| `…/link` (`PATCH {plans?, owns?, mount?}`) | `ManageData`: who answers a led team's plans, what it owns, and the folder of the whole its own repository belongs at (*Teams that work for a team*); `409 team_not_led`, `422 invalid_link` |
| `GET /api/teams/events` | any authenticated caller |
| `GET /api/teams/needs` | any authenticated caller: what every running team waits for from you (*What needs you*) |

Every change is audited (`team.*`) and a device's is told to the desktop.

## Limits

* The tools reach a session only while Mother Claude's tools are on (the
  inline plugin is added to owned launches then, and a role on this
  computer waits for them: *Tools*); a foreign session holding
  a role needs the plugin installed for its account (`/reload-plugins` when
  it started before).
* The guard reads what a command names; a write through a script, a build
  tool, `git`, or a computed path is not caught. It is an ownership fence for
  cooperating sessions, not a sandbox (the approval classifier and the
  permission modes remain the security boundary).
* `--max-budget-usd` is a client-side estimate and only applies to accounts
  that pay per token; on a plan the budget shows as *not applied*.
* Mother Claude runs a team's gate and checks on the work of a worker in a
  worktree of its own and, once a check names a computer, on what a role on
  another computer brings back. For a role in a shared checkout, or in place
  in another computer's folder, the lead runs them. What a paired computer
  answers of a check is that computer's word: Mother Claude cannot prove what
  ran there.
* Foreign sessions cannot be started, stopped or resumed by a team; a dead
  one's role is taken over by an owned session when work arrives. Nor can
  a team's pause hold one, or a role on another computer: they are told to
  stop between steps, and what they do meanwhile is theirs.
* A role on another computer is not reached by `SendMessage`
  (cross-session messages stay on one computer) and does not reach the
  others with it: `team_send` and the board are how they talk — the board
  alone (notes, *blocked*, the notices) while that computer's Mother Claude
  carries no team messages yet. What was written to such a role before its
  first start there still goes with that start. While the lead's computer
  cannot be reached, its tools answer so and its work stays in its
  worktree. A role started there under a new binding (removed there, or on
  another computer) brings its work back as new commits that cannot move
  the old branch forward: the task names the newer commit instead.
* A team with folders is stopped before this computer goes back to a
  Mother Claude from before them (0.17): that one runs every role in the
  home folder. The other computer of a role in place may go back safely
  (*A role in a folder of another computer*).
* Going back to a Mother Claude from before goals and reviews (0.17)
  leaves the board as one it can run: what a task waits for stays its
  *blocked* text (there, only somebody's *Unblock* ends it), a review task
  is a plain task of its role, a task in review is the lead's to accept as
  before, and a gate Mother Claude was to run does not run (the lead's
  charter there runs it before a merge). Goals, verdicts and how a goal
  closed stay on the board, unread, for when this one comes back; a
  result's concerns and evidence do not (that build writes a task's result
  without them).
* Going back to a Mother Claude from before managing a team (0.17) leaves
  the team as one it can run, and keeps what it does not know for when
  this one comes back: a paused team is not paused there (its launcher
  hands work out and starts roles as before, and a session the pause held
  goes on once it is resumed or sent a message, as a session paused by
  hand does), its routines file nothing (a time missed meanwhile is filed
  within its grace once this one runs again, or recorded as missed), the
  roles its lead asked for wait unanswered, and a task a routine filed is
  a plain task. A role added or changed while it runs stays as it was
  saved.
* A role is asked for its result, and a lead reminded of its moves, only
  while Mother Claude can tell its session sits quiet: never a foreign
  session, and a role on another computer only once that computer says so.
  What a lead was reminded of, and which needs had their reminder, are kept
  while Mother Claude runs, not on the board.
* Going back to a Mother Claude from before this (0.20) keeps when a task's
  result was asked for, a goal's questions and what it comes after, and a
  task's deliverables, for when this one comes back, but drops a result's
  acceptance answers, what Mother Claude read it changed and what it found
  of its deliverables once it writes the board (that build writes a task's
  result without them). There a role's `done` is held to no criterion and
  no file, a verdict or an approval names nothing, nobody is asked for a
  result or reminded, the lead's questions are neither shown nor answered,
  and a task that waits for an earlier goal stays blocked until somebody
  unblocks it.
* Going back to 0.20 keeps, for when this one comes back and unread
  there, a template's checks and the files its stages take, a goal's
  suggestions, a template's routines and a routine's runs: that build
  runs a team's gate alone and asks for it to be confirmed again where
  the team has checks too (their confirmation covers the list), a stage
  takes every task of its classes, a goal's whole change is not checked
  and its push not read, no version of a template or a team is kept or
  brought back, and a proposal waits unread.
* Going back to 0.21 keeps what a task's work waits for as its *blocked*
  text: a task that waits for a merge stays held there until somebody
  unblocks it. What is finished there meanwhile is followed once this one
  is back; what ended before a team first ran on this one counts as
  merged.
* The router and admission control are the scheduler's (docs/ROUTING.md):
  each task's model comes from its routing policy, and each start from its
  admission rules; a task handed to a session is reported to it
  (`metrics::task_started`), so its budget alerts while it runs.
* A task created without a class gets one from the scheduler's classifier
  (keyword rules, or Claude Haiku when you switch that on); when nothing
  matches, the role's default model applies.

## Whole teams with the real Claude Code, for free

`cargo test --test teams_offline -- --ignored` runs two teams at once from
their brief to done in Mother Claude's own server: one whose roles have
worktrees, whose lead merges their work, and *Campaign studio*, whose roles
share the folder. Their roles are real `claude` processes, and a pretend model
on the same computer answers them, playing each role from what the team's tools
and Mother Claude say. It needs Claude Code installed, no sign-in and no tokens,
touches nothing of the person's (a home and a config directory of its own), and
takes seconds. Run it after a change to how teams run, and with a new Claude
Code: `MC_OFFLINE_LOG=<file>` keeps what each role was told and did.

## Spike (Claude Code 2.1.319, 2026-11-06)

Every run: `--model haiku --max-budget-usd 0.25`, `MOTHER_CLAUDE_OWNED=1`,
a throwaway git repository as the working folder, no bypass. The same checks
run against the real CLI in `cargo test --test teams_live -- --ignored`.

**(a) Cross-session messages to a `-p` worker.** Worker: `claude -p
--input-format stream-json --output-format stream-json -n mc-spike-worker
--settings '{"crossSessionInbound":"accept"}'`, idle, no prompt. Its pidfile
carries `name`, `nameSource: user`, `messagingSocketPath:
/tmp/cc-socks/<pid>.sock`, `peerProtocol: 1`, `peerFeatures: [notify_idle,
reply_across_default_dirs, artifact_yield]`. Lead: `claude -p -n
mc-spike-lead "…"`. `ListAgents` lists the peers (`name [ref] · kind ·
busy|idle · started …`, never itself); `SendMessage {to: "mc-spike-worker",
message, notify_when_idle: true}` answers `success: true` ("in that session's
inbox, not yet read by its Claude"). Timing from the transcripts: the lead's
`SendMessage` at .282 s, the worker's inbox (`queue-operation enqueue`) at
.323 s, the worker's turn began at .336 s — about 40 ms. The worker's reply
reached the lead's inbox in 33 ms and waited for the lead's running turn to
end; the `notify_when_idle` notice came 0.8 s after the worker's turn ended.
A plain `claude -p "…"` lead stays alive while a reply or an idle notice is
due, and runs a turn for each. On the worker's stdout the turn opens with
`{"type":"command_lifecycle","state":"started"}`, then (with
`--replay-user-messages`) a replayed `user` frame with `origin: {kind:
"peer", from, verifiedPeerPid, msg_id, name, fromMode: "prompting", body}`
and the text "Another Claude session sent a message: <cross-session-message
from=… from-name=… from-mode=…>…</cross-session-message>", then the turn,
`result` and `command_lifecycle` "completed" — a turn the host did not
start, which `control.rs` now sees as one. The transcript records it as a
`queue-operation` and a `user` record with `isMeta: true` and the same
`origin`. A name with a `/` (`spikeproj/worker`) works as the address.

**(b) `--agent <name>` with `--agents <file>`** (a file with `-p`): the main
session runs with the definition's tools (`[Read, Glob]` in `system/init`)
and its prompt **replaces Claude Code's whole system prompt** — the recorded
`prompt_snapshot` is only the agent's prompt; the definition's
`permissionMode: plan` was not applied (the session came up in the user's
default mode). The definition's model could not be told apart (every run
passes `--model haiku`). With `--append-system-prompt` the default prompt
stays and the charter is appended. So role sessions get `--agents` and the
charter through `--append-system-prompt`, never `--agent`.

**(c) `-w <name>` with `-p`**: see *Worktrees* above (location, branch
`worktree-<name>`, kept after exit and locked with the dead pid, transcript
under the worktree's path, `--resume` from the main checkout resumes in the
worktree, `--resume … -w <name>` reuses it).

**(d) `initialize.hooks`**: `{"subtype":"initialize","hooks":{"PreToolUse":
[{"matcher":"Edit|Write|…|Bash","hookCallbackIds":["mc_guard"]}]}}` makes the
CLI send `{"subtype":"hook_callback","callback_id":"mc_guard","input":
{session_id, cwd, permission_mode, hook_event_name: "PreToolUse",
tool_name, tool_input, tool_use_id}, "tool_use_id"}` before every matching
call; answering `{"hookSpecificOutput":{"hookEventName":"PreToolUse",
"permissionDecision":"deny","permissionDecisionReason":"…"}}` blocks it and
the model reads the reason, `{}` lets it run. In `acceptEdits` neither Write
reached `can_use_tool`.

**(e)** An edit inside a worktree under `.claude/worktrees/` in
`acceptEdits` does not prompt.

**(f) `WorktreeCreate`**: the hooks reference and the CLI binary agree that
the hook replaces git worktree creation and that a hook printing no path
fails it — not registered (*Hooks* above).
