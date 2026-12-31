# Claude, ChatGPT and your computers, working as one

**Status: approved on 2026-12-24, grounded in v0.23.0 (main at `9aa8549f`). The
[Progress](#progress) section says what came out of each step.** This is the plan the work
follows. Where the implementation has to depart from it, the departure and its reason are
written under [Changes to this plan](#changes-to-this-plan) in the same commit. What ships is
described in [CHATGPT.md](CHATGPT.md), [MACHINES.md](MACHINES.md) and [TEAMS.md](TEAMS.md),
which each step updates.

## Context

**The request.** Claude and ChatGPT should work together in new sessions, existing sessions and
teams, and across paired computers. A computer without ChatGPT should use the ChatGPT of one
that has it. The same should hold for everything a computer has: one computer uses another's
programs and power, and work is spread so that no single computer carries it all. The example:
a session that knows the product gives the facts, Claude and ChatGPT make a campaign, ChatGPT
writes and draws, and the person copies the results and publishes them.

**What was there** (v0.23.0):

| Question | Answer |
|---|---|
| A computer without ChatGPT talks to another one's | Works, but hidden: *New session*, choose the other computer under *Where*, then *ChatGPT* appears |
| A Claude session asks ChatGPT on another computer (`session_start`, `session_ask`) | Works. A picture made there stays there: only a note comes back |
| A picture for a Claude session (`image_create`) | Only where ChatGPT is installed |
| ChatGPT in a team | Not possible. Every place that starts, stops, messages or watches a role assumes Claude Code, and ChatGPT conversations are refused the team tools |
| What a computer knows about another | Name, system, versions, permissions. Nothing about memory, load, installed programs or ChatGPT |
| Choosing a computer | By name or by system (`os:windows`), the first one online. Never by how busy it is |
| A role or a run on another computer | Works, but the project must already be cloned there |

## What you will be able to do

1. **Use ChatGPT from any of your computers.** Where it is not installed, Mother Claude uses the
   computer that has it. A Claude session there says "have ChatGPT make a banner" and the picture
   is saved into its own project.
2. **Put ChatGPT into a team.** A role can be ChatGPT's. In *Marketing campaign*, Claude leads and
   checks, ChatGPT writes and draws. Every piece arrives as a result you can read, copy and save.
   Nothing is posted.
3. **Let a team ask sessions you already have.** At the start you name them. They stay as they are
   and answer the team's questions.
4. **See what each computer has**: memory, how busy it is, programs, ChatGPT, and how full each
   Claude plan is.
5. **Let work go where there is room.** A team's workers spread over your computers. A run or a
   task goes to "any computer that has Docker". A project that is not on the other computer
   travels with the work.
6. **Start faster**: ChatGPT in the menu, and *Work with ChatGPT on this* on any session's page.

## Decisions

| # | Decision | Why | The alternative |
|---|---|---|---|
| 1 | Another computer uses a ChatGPT under the permission it already needs to start conversations there (*control*) | It can do that today | A separate switch per computer |
| 2 | ChatGPT roles are workers. The lead stays Claude | Leading relies on Claude Code features | A ChatGPT lead, later |
| 3 | A ChatGPT role cannot write files by itself: each change passes Mother Claude's guard, which allows only the role's own paths | The same rule as for Claude roles | Let it write freely in its folder |
| 4 | A session you already have is asked, not made a team member | It keeps working undisturbed | It joins as a role (it would be restarted) |
| 5 | Spreading work is your choice: a switch at a team's start (remembered), and *any computer* where a session or a template says so | No surprises: work never moves by itself | Spread by default |
| 6 | The browser stays on its own computer | Acting in your name across computers needs its own careful design | Include it (one more step) |
| 7 | A project brought to another computer lives in Mother Claude's own data folder there | It never touches your folders, and goes when the work is done | Require a clone, as before |
| 8 | One release at the end, v0.24.0 | One build and one update instead of one per step | A release per step |

## The plan at a glance

| Step | You get | Commits |
|---|---|---|
| **M0** Facts first | Five things proved with the real ChatGPT before anything is built on them | 0 |
| **M1** What each computer has | The inventory, on the Computers page and for sessions | 5 |
| **M2** ChatGPT from every computer | Pictures and conversations through the computer that has it; ChatGPT in the menu | 7 |
| **M3** ChatGPT in teams | A role can be ChatGPT's, here or on the computer that has it | 10 |
| **M4** A team and what you already have | Sessions a team may ask; results in one place; the campaign team with a designer | 5 |
| **M5** Work goes where there is room | *Any computer*, by what it has and how busy it is; projects travel | 7 |
| **M6** Finish | Independent review, a real trial, v0.24.0 | 3+ |

**You can stop after any step** and have something whole.

---

## M0 — Facts first

1. In ChatGPT's read-only mode, every file change asks first, and a refusal lets the turn go on
   (decision 3 rests on this; else: its own folder, checked when a task ends).
2. A text as long as a role's charter is taken as instructions, and a changed one at a resume.
3. A conversation can be opened first and get its first message after (a team needs its id before
   the task is handed over).
4. The file of a picture it made can be read by Mother Claude when the turn ends.
5. A project's code lands in a repository of Mother Claude's own, and a work folder can be made
   from it.

## M1 — What each computer has

New `src-tauri/src/machines/resources.rs`. Nothing leaves a computer but to its paired ones.

- **Hardware and load**: processors, memory, what is free now, free disk, how many sessions run and
  how many more fit. It reuses the sampling the scheduler does every 5 s
  (`orchestration/host.rs`, `HostSample`).
- **Programs**: a fixed list looked for on the `PATH` with their versions, read once an hour,
  started through `crate::proc`. Names and versions only: never paths, files or the environment.
- **ChatGPT**: there or not, ready or not, how full its plan is. **Claude**: each sign-in and how
  full its plan is.
- A paired computer reads it with `GET /peer/resources` (*view*), listed as the capability
  `resources`. Kept in memory, never in `machines.json`; asked again every 20 s while something
  needs it. This computer's own: `GET /api/host/resources`; all of them: `GET
  /api/machines/resources`.
- `machine_list` gives it for every computer, this one included. The Computers page shows it.

## M2 — ChatGPT from every computer

- **A picture through another computer.** `image_create` is listed when ChatGPT is on here *or* on
  a paired computer that lets this one start conversations. The other computer draws
  (`chatgpt::draw::draw`: a conversation kept nowhere, read only) and the bytes come back; the
  picture is saved into the calling session's folder here (`images::write_into`). New peer route
  `POST /peer/chatgpt/picture` (*control*), capability `chatgptPictures`. Reference pictures travel
  with the request (4 at most, 5 MB each).
- **Conversations find ChatGPT by themselves.** `session_start {assistant: "chatgpt"}` without a
  computer goes to the one that has it; a signed-out ChatGPT is said before, not after.
- **Pictures of an answer come home.** `session_ask` to a ChatGPT conversation elsewhere fetches the
  pictures it made and saves them here, as it does for a local one.
- **A place for conversations without a project**: a folder on the computer that has ChatGPT
  (changeable in Settings), so "ask ChatGPT" works from a project that is not there.
- **On the screens**: where no ChatGPT is installed, *Accounts* says which computer's is used and
  whose plan; *New session* offers ChatGPT whenever any computer has it and picks that computer;
  **ChatGPT** in the menu starts a conversation at once; **Work with ChatGPT on this** on a
  session's page starts one that knows which session to ask.
- Each use is audited on the computer whose ChatGPT it is, with the asking computer's name.

## M3 — ChatGPT in teams

- **A role says who runs it**: `RoleDef.assistant` (`claude` when absent, so every template of
  before stays as it is), changeable per role at the start. Never the lead. Its model is one of
  ChatGPT's or the plan's own; it has no dollar budget and no permission mode.
- **One seam instead of many special cases**: `orchestration/runner.rs` answers for a role's session
  whatever runs it: start or resume, hand over a message, stop, alive, busy, quiet, silent since.
- **What it is told**: its charter as the conversation's instructions, after the person's own
  ChatGPT instructions, with the tools named as ChatGPT sees them. Changed charters at the next
  start.
- **Its tools**: the worker's team tools and the session tools; never the lead's, never
  `machine_*`. `chatgpt::tools::offers` learns who is calling.
- **The guard**: it runs in ChatGPT's read-only mode. `chatgpt/approvals.rs` asks the team's guard
  for each file change: inside the role's paths it goes through without a card, outside it is
  refused with the reason, audited. A command that needs more is a card. A picture is saved into
  its folder by a new tool, `image_save`, which the guard checks too (also for ChatGPT
  conversations outside teams).
- **Room and limits**: it takes a place like any role and waits while ChatGPT's 5 hours or week are
  used up. Its tasks show "on the ChatGPT plan" instead of dollars.
- **Pause and stop**: a paused team hands it nothing and lets its turn end; *now* interrupts it.
- **On the computer that has ChatGPT**: a ChatGPT role started from a computer without it runs there
  through the existing link for roles elsewhere (`machines/work/roles`), with the same guard.
  Capability `teamChatGpt`, listed and never assumed, so an older version never runs such a role as
  Claude.
- **Consent**: a team's start says when it has ChatGPT roles: what they read, from Claude roles and
  from files, goes to OpenAI. Starting it is the consent, as for a team's messages.

## M4 — A team and what you already have

- **Sessions a team may ask** (`Team.sources`): named at the start, here or on a paired computer.
  The roles' charters name them, and a role may ask them without a card: naming them is the
  consent, with the starter's rights. The start sheet says when a session's answers will reach
  ChatGPT. The session is never restarted or stopped by the team.
- **Results in one place**: a goal's page lists every deliverable of its tasks, each with **Copy**,
  **Save as…** and **Show in Finder**.
- ***Marketing campaign* with a designer**: a new role *designer* makes the picture each post needs;
  *copywriter*, *social writer* and *designer* are ChatGPT's where a computer has it and Claude's
  otherwise (the designer then waits and says why). Lead, researcher and brand reviewer stay
  Claude. Still nothing is posted.

## M5 — Work goes where there is room

- **New ways to name a computer**, wherever one can be named (a role, a check, `machine_run`,
  `machine_task`): `any`, and `has:docker` / `has:chatgpt`, also together with a system
  (`os:windows has:docker`).
- **The choice** (`machines/work/roles/mod.rs`, `pick`): among the computers that are on, allow it
  and have what is needed, the one with the most room now (free memory and idle processors), this
  computer first when equal. It says why it chose. A role stays where its conversation is; a check
  is confirmed with its computer as before.
- **Spread a team**: a switch at the start, *Spread its workers over my computers*. Each worker
  without a computer of its own is then placed at its start. The lead never moves.
- **A project travels with the work**: where the project is not on the chosen computer, that
  computer keeps a repository of Mother Claude's own for it, filled from what is sent, and makes the
  work folder from it (capability `workRepo`). Removed with the work, counted against a size limit.
- **Capacity across computers**: Teams › Capacity shows each computer's room and what runs where.

## M6 — Finish

An independent review by readers who did not write it, its fixes each with a test, a real trial and
the release, both on the person's word.

## Rules that become part of CLAUDE.md

- ChatGPT stays out of every API server and `mother-claude-server`. A paired computer uses it only
  with *control* there; each use is audited there and shows whose plan it is.
- A ChatGPT role is a worker, never a lead, runs read-only, and writes only what the guard lets
  through. It gets the worker's tools and nothing else.
- The inventory holds names, versions and numbers. It goes to paired computers with *view* only, and
  is never written to disk.
- Choosing a computer never picks one that is off or does not allow it, never moves a lead, and
  never falls back to another assistant: a role waits and says why. (Since 2026-12-31 Claude has a
  ChatGPT role while ChatGPT's plan is used up, unless the desktop turns that off:
  [TEAMS.md](TEAMS.md#when-chatgpts-plan-is-used-up).)
- A project brought to another computer lives in Mother Claude's data folder there, never in a
  folder of the person's.

## Risks

1. **OpenAI's terms.** They allow this sign-in for a local application, not for a service. The
   person's own paired computers are read here as their own local use, as their phone already is.
   Should OpenAI see it otherwise, ChatGPT works only on the computer it is installed on.
2. **One plan for everything.** Team roles and pictures use it faster. Roles wait when it is used
   up, and the limits show on every computer.
3. **Both computers must be on** for what crosses. A role waits and says so; nothing fails silently.
4. **Both need the new version.** Each new ability is listed by a computer before it is used.
5. **Words reach OpenAI** from Claude roles and from the sessions a team asks. The start says so.

## Not in this plan

The browser of one computer used from another; a ChatGPT lead, and a running ChatGPT conversation
taking over a role; holding back a session's own heavy commands until the computer is calm; moving
ChatGPT conversations between computers or backing them up (Codex keeps them); video, and posting
anywhere.

## Progress

**M0** (2026-12-24, Codex 0.180.0-alpha.5). Four of the five hold as written, one in part:

1. Holds. Adding, changing, deleting and several at once each ask, with full paths. A refusal goes
   on with the turn. The answer to Codex has no room for a reason, but a message sent into the
   turn just before it (`turn/steer`) is read and understood. A shell command that writes fails by
   itself and asks nobody.
2. In part. A charter's length is followed to its last line. Instructions changed at a resume are
   **not** taken: Codex keeps those the conversation began with. A message with the new charter is
   taken, which is how Claude roles learn of a change too, so nothing in the design moves.
3. Holds. The conversation, opened and named, waited without a message and then took one.
4. Holds, and sooner: the file is there as soon as the picture is made, so a tool can save it
   within the same turn.
5. Holds, with an ordinary repository that has nothing checked out: no special kind is needed.

**M1** (2026-12-24). As written. What a paired computer said it has is forgotten with its
permission or its pairing.

**M2** (2026-12-24). As written, with one capability for all of it (change 1).

**M3** (2026-12-24). As written, but for how a role hears of a changed charter (change 2). Tests
drive a fake Codex through a whole team here and between two computers; the real one is for M6.

**M4** (2026-12-24). As written. Who runs a role that may be either's is settled when its team
starts, and the start shows it first (change 3).

**M5** (2026-12-24). As written. A role is placed once, as it first starts, and stays where its
conversation is (change 4).

**M6** (2026-12-24). The review: four readers, none of whom had written it, read everything since
v0.23.0, one step each, and found 57 faults; the steps' own tests found two more. Many show only
when something else happens at the same moment: a plan that runs out in a task, a computer that turns
a role down, a session paused while a team asks it. All are fixed but one: a session on a paired
computer that is a role of a team *there* can be named among the ones a team may ask, since that
computer's list does not say it is one. It then answers as any session does. The fixes were as large as
a step, so a fifth reader read them, and found twelve more, two of them serious: a role that waited on
another computer kept the team's loop running without a break, and a task could stay with a session
that was gone. Those are fixed too. What changed for whoever uses it is changes 5 to 10.

Released as v0.24.0 on 2026-12-25, and then **tried with the real ones**, on a Mac that has ChatGPT and
a Windows PC that has none:

- A session on the PC had a picture made and held a short conversation, both through the Mac's ChatGPT,
  at the first try and without a card (a saved permission covered them). The picture was drawn with the
  tools of change 5 switched off, and the Mac's audit log names the PC.
- A command for `has:dotnet` went to the PC, *the only one that can take it now*.
- *Marketing campaign* made one post and one picture in a quarter of an hour: Claude led and reviewed,
  ChatGPT wrote and drew, and a session of another project gave the facts. Three tasks, none sent back,
  nobody asked, about 5 % of a ChatGPT Plus plan's five hours. The guard refused one thing: a copy the
  read-only reviewer wanted to save.
- It found one fault, older than this plan: Claude Code gives a tool call up that got no answer at all
  within 60 s, so the lead's question to the other session came back as an error, though it was answered
  a little later. A call that takes long is answered in time now ([MCP.md](MCP.md)).

Tests cover, and nobody tried yet: a role of ChatGPT's on another computer, a team that spreads, and a
project that travels.

## Changes to this plan

1. **One capability, `chatgptShared`**, instead of `chatgptPictures` (M2). It says that a computer
   draws for the others and has a folder for conversations about no project: both come with the same
   version, and nothing needs one without the other.
2. **A changed charter goes to a ChatGPT role as a message** (M3), since Codex keeps the
   instructions a conversation began with (M0, 2). Claude's roles learn of a change that way too.
3. **"ChatGPT's where a computer has it, Claude's otherwise" is a setting of any role**
   (`RoleDef.prefers`, M4), not something only the built-in campaign team knows. The writers of
   *Marketing campaign* use it. Its designer is ChatGPT's: where no computer has one it waits and
   says why, and the start offers to give it to Claude, which then describes each picture instead.
4. **"Room" counts the limit on role sessions a computer's user set** (M5), besides memory and idle
   processors: that limit is what holds a team back first, so a computer that is at it has no room
   for a role, however idle it is.
5. **A picture is drawn with no tool that runs a command or looks at a file** (M2, after the review).
   Codex's read-only sandbox still lets a conversation read the whole disk, and a description can
   come from another computer or from a page a session read. The two features that would are switched
   off for that conversation (tried with the real Codex).
6. **A ChatGPT role whose plan runs out gives its place back** (M3, after the review) instead of
   holding it until there is room: others can work meanwhile. It keeps its task, unless the lead
   gives that away, and goes on in the same conversation. When one has waited ten minutes the lead is
   told too, so that a goal does not hang on one picture.
7. **What a ChatGPT role changed is kept by Mother Claude** (M3, after the review), as a commit on no
   branch, since such a role commits nothing: the lead and a reviewer read what the task did, apart
   from everything else in the folder.
8. **A start never gives a role to ChatGPT without having said so** (M4, after the review): one that
   says nobody for such a role is answered `409 confirm_assistants`.
9. **Sessions a team may ask are read and asked, not looked into** (M4, after the review): what their
   tools did is a card, and one a plan limit has paused is not woken by a question.
10. **A computer that turns a role down leaves it to the next one** (M5, after the review), at once and
   without a trace; a role can be kept on the team's computer though the team spreads; and work goes
   to another computer beside the loop, which a large project's first transfer had held up.
