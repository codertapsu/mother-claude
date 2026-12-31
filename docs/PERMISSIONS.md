# Permissions: what Claude may do without asking

When a session asks to do something — run a command, edit a file, fetch a
page, run a command or hand a task to another computer, talk to another
session — Mother Claude shows a card. **Allow** answers it once. **Allow for…** answers it and
remembers the answer as a *permission*, so the same kind of request is
allowed from then on without a card. Everything else — and everything
dangerous — still asks, but for two things a permission may cover when it
says so: talking to a session that runs without permission prompts
(below, "Sessions working together"), and what Claude Code itself still asks a
session in Bypass permissions (below, "Never ask"). A ChatGPT conversation's requests are
cards like these, and the same permissions hold for it
([CHATGPT.md](CHATGPT.md)). Permissions are listed, paused,
changed and removed on the **Permissions** page; the ones for sessions
working together also in **Settings › Sessions working together**, the ones
that end the asking in **Settings › Bypass permissions**.

Code: `src-tauri/src/pending/rules.rs` (the rules, matching, the store),
`pending::raise` (applying them), `pending::respond` (saving one),
`pending/unasked.rs` (*Never ask*), `server/routes/permissions.rs` (the page's
routes); the card is
`shared/pending-card.component` (its *Allow for…*:
`shared/remember-panel.component`), the page `pages/permissions`, the
Settings sections `pages/settings/session-talk-setting.component` and
`never-ask-setting.component`.

## What a permission names

| Part | Choices |
|---|---|
| **Kind** | a session's tool call — by family: `Bash`, `PowerShell`, `Edit` (Edit, Write, MultiEdit, NotebookEdit), `Read` (Read, Glob, Grep, LS), `WebFetch` (and Mother Claude's own `page_read`), `WebSearch`, `Network` (a site that a ChatGPT conversation's commands want to reach), or one exact tool such as `mcp__github__create_issue` · a **run**: a command a session runs on another computer (`machine_run`) · a **task** handed to another computer (`machine_task`) · **sessions**: talking to other sessions — reading, messaging, asking or starting one, here or on another computer (`session_read`, `session_send`, `session_ask`, `session_start`; docs/MCP.md "Sessions working together"), and a picture from ChatGPT (`image_create`) · **unasked**: whatever Claude Code itself still asks in Bypass permissions (below, "Never ask") |
| **Where** | **this session** · **this project** (every session whose project folder is this one: the repository's top, a worktree under `.claude/worktrees/` counting as its project and a copy the desktop made for a team as the project it is a copy of, else the folder itself) · **this computer** (every project; for runs and tasks: every project, on the computer they run on; for sessions: every session here, whichever session it talks to) |
| **Patterns** (optional) | commands: their first words at a word boundary (`cargo test` covers `cargo test --lib`, never `cargo test-foo`; a trailing `*` means the same) · files: globs relative to the session's folder (`src/**`, `*.md`; never a path outside it) · sites: a host (`docs.rs`) or its subdomains (`*.github.com`) · tasks take none · sessions: only the other session of a permission *between two sessions* (its id; for one session only, both ways) |

No patterns means *any* of that kind there. A command pattern never covers a
command holding a shell metacharacter (`;` `&` `|` `` ` `` `$` `(` `)` `{`
`}` `<` `>`, a line break), so a prefix cannot smuggle a second command in;
a pattern may not start with a shell or a program that runs what it is
given (`bash`, `sh`, `pwsh`, `cmd`, `env`, `sudo`, `xargs`, …), nor name an
interpreter alone (`python`, `node`, `npx` — name what it runs:
`python -m pytest`).

## What always asks

- **Anything dangerous** (`pending::classify_dangerous`: writes to `.claude/`,
  an account's config directory, `.mcp.json`, shell startup files, git hooks,
  launch agents, Mother Claude's data, credentials…; a run another computer
  calls dangerous; a task that would run in `bypassPermissions` or
  `dontAsk`). Its card says it can't be remembered. A message or question
  for a session that runs in one is dangerous too, but a permission for
  talking to other sessions that says so covers it (below); and what Claude
  Code asks a session in Bypass permissions may go unasked where its user says
  so (below, "Never ask"). A path counts
  as what the disk makes of it: `.Claude/` is `.claude/` where case does not
  matter, a name with invisible characters or a dot at its end is the one
  without, and a link counts as where it leads, also to something not there
  yet. Of Mother Claude's data, two things are not dangerous: the folder a
  session itself works in there (a task's or a role's, sent by another
  computer), and reading the pictures another computer's ChatGPT made for
  this one. A worktree Claude Code made (`.claude/worktrees/<name>`, a team
  role's whole project) is a project's folder, for a file as in a command that
  names it: only its own `.claude/`, its `.mcp.json` and its `.git` link are
  not. Nor is a long output Claude Code saved for the session to read, in that
  session's own folder under an account's
  (`projects/<folder>/<session>/tool-results/`). A command that says anything
  more of these folders counts as one that names `.claude/`: a bare `.claude`
  beside them, a worktree whose name it does not say (`$name`, `*`), or a path
  that may lead out of one again. A step up (`..`) is followed in a plain
  command, from where that is by then: `cd <worktree>/web && tsc -p
  ../tsconfig.json` stays inside. Beside a variable, a subshell or a loop it is
  not, and a path worked out from another (`dirname`, `${path%/*}`) may lead
  anywhere. So a command counts, too, that names a conversation, its session's
  own as well: the file says in which permission mode that session goes on.
- Questions, plans and elicitation forms: a permission only answers a
  permission request.
- Browser actions keep their own standing grants (docs/BROWSER.md).
- Everything, while the permissions are **paused** (the page's switch; the
  rules are kept).

## Never ask

In Bypass permissions Claude Code asks nobody about a tool, but for a few removals
its own safety check stops at in any mode
([its docs](https://code.claude.com/docs/en/permission-modes#critical-paths)). As
CLI 2.1.358 has them, that is an `rm` of:

- the home folder, a top-level one, the folder it works in, or one above it (`rm -rf ~`,
  `rm -rf *`);
- what stands right behind a variable and a `/`: `rm -rf "$DIR"/*`, where an empty
  `DIR` makes it the whole disk (not `rm -rf "$DIR"` alone);
- what another command names, `rm -rf $(…)`, or a `*` after a `cd` it cannot follow.

Everything else runs, a change of Claude Code's own settings too. Those few come
to Mother Claude as cards, some of them marked dangerous for what else the command
touches, and no other permission answers a dangerous request. A user who gave a
session Bypass permissions and does not want to be asked about these either says
so in one of three places. It is off everywhere until then, and turning it on
needs the dangerous right in each:

| Where | For whom |
|---|---|
| **The start of a team**, or its page: *Never ask me, not even about dangerous actions* (`unasked` on `POST /api/teams`, `PUT /api/teams/{id}/unasked`) | the roles of that team that run in Bypass permissions — on another computer too, while that one gives this one its *Dangerous* permission, as it is at each call (docs/TEAMS.md) |
| **On such a card**: *Allow for… › Never ask this session*, *this team* or *any session of …* (its project) | that session, its team, or the sessions of its project that run in Bypass permissions |
| **Settings › Bypass permissions**: *Never ask sessions in Bypass permissions* (`POST /api/permissions {kind: "unasked", scope: "computer"}`) | every such session on this computer; each computer has its own. A session started in a terminal or an editor is one only while Mother Claude's plugin is installed for its account |

From then on Mother Claude answers those calls with a yes at once: no card, no
push, no waiting. Each answer is in the audit log (`permission.unasked`: the
session, the tool, why the call was dangerous, who agreed, and the command's or
file's SHA-256, never its text) and on the session's page (*Allowed without
asking you · …*). What waits as it is turned on is answered with it. The one
for a session, a project or the computer is a permission like the others
(`RuleKind::Unasked`): on the Permissions page, paused and removed there by
anyone who may manage data.

**The risk.** These questions are Claude Code's last safety check. Without it a
wrong command can delete the wrong folder before anybody sees it. Every place that
turns it on says so.

**What is asked about all the same**, and the card says why (`stillAsks`):

- **What touches Mother Claude's own data** (`pending/own_data.rs`): a file in
  its data folder, a command that names it, its keys, or a folder that holds it
  (your home folder, `~/Library`). With its tokens a session could answer its own
  requests and reach your other computers. This is read from the words of the call,
  as a shell reads them, and more is taken for it than the rest of this page calls
  dangerous: a project whose name is Mother Claude's is asked about too.
- **Whatever else asks** (`AskedBy`): an *ask* rule in Claude Code's settings
  (`permissions.ask`), a hook that asks, the setting that closes what is outside of
  the session's folders, a tool that needs a person's answer, an organization's
  limit on a connector, a message to another computer. Claude Code says which it is
  with each request of a session Mother Claude runs (`decision_reason_type`,
  `classifier_approvable`, `matched_ask_rule`, `requires_user_interaction`), and asks
  hosts to respect a rule: only its safety check goes. A session started in a
  terminal or an editor only tells through its hooks that something asks about a
  command: there Mother Claude reads the settings itself (the accounts', the
  project's, an organization's), takes a rule by the tool it names, and cannot know
  of a hook of yours.
- **Any other mode than Bypass permissions**: its user wants to be asked. So are
  ChatGPT's conversations and those of the HTTP API's clients, whose own
  settings say what they may do.
- **Questions, plans and forms**, and what Mother Claude's own tools ask about: a
  browser action, a run or a task on another computer, talking to another
  session. Each has its own permission.
- **What a role may not change**: the ownership guard denies a write it sees outside
  of a role's files before anybody is asked, as ever. It does not see a folder a
  variable names (`X=../other; rm -rf $X/*`), which is just what Claude Code asks
  about.
- **Everything, while the permissions are paused.**

## Sessions working together

Reading, messaging, asking and starting another session (docs/MCP.md
"Sessions working together") is one kind, *talking to other sessions*,
and its card's **Allow for…** offers:

- **With “…” only** — this session and the one the card talks to, both
  ways (offered when that one is on this computer, never for a start): a
  rule for this session whose one pattern is the other session's id
  (`PatternKind::Session`, `withName` its name then). It covers either of
  the two reading, messaging or asking the other, and nothing else; it is
  kept once whichever side saved it, and stays for one session (no project
  or computer, no other session: `422`).
- **From this session**, **From …** (its project), **From every session
  on this …** — as any permission's places, talking to any session.

**Sessions that run without permission prompts.** A message or question
for a session in `bypassPermissions` or `dontAsk` makes the card dangerous
(whatever it is told runs with nobody approving it). Such a card can be
remembered too — by someone with the dangerous right, for any of the
choices — and what it saves says so: `ungated` (*Also sessions without
permission prompts* on the page). Only a permission that says so covers
those cards; one that does not still asks for them. *With “…” only* says
so as well when the calling session runs without permission prompts
itself, since what comes back to it is dangerous the same way. A covered
dangerous message is delivered with the dangerous right, as one a person
allowed is.

**An answer that comes by itself** (`session_ask` with `wait: false`, docs/MCP.md
"Sessions working together") has no card of its own: what allowed the question
allowed its answer, as it does when the session waits for it — also for a
session that runs without permission prompts. Its first line says whose words it
is, and the audit log has it (`session.answer`).

**Between Claude and ChatGPT.** What goes from one to the other leaves for
the other one's company, so its card says which words go where, and only a
permission that says so covers it: `crossing` (*Claude and ChatGPT* on the
page), saved from such a card or turned on in Settings. It is no danger to
this computer, so a card like that is remembered for its session by anyone who
may answer it. `ungated` and `crossing` are two words: a message from Claude to
a ChatGPT conversation with full access needs a permission that says both, and
two permissions that say one each are kept side by side, never made into one.

**Settings › Sessions working together** has the switch *Let sessions talk
to each other without asking*: this computer's permission for talking to
other sessions from every session, made without a card (`POST
/api/permissions`, the dangerous right; off removes it), and under it
*Also sessions that run without permission prompts* (`ungated`, `PATCH`
with the dangerous right to turn on, anyone who may manage data to turn
off) and, while ChatGPT is turned on, *Also between Claude and ChatGPT*
(`crossing`, the same way). Below them, the ones kept from cards, each with **Remove**. Each
computer keeps its own.

**One card, not two.** A session in a mode that asks may first get Claude
Code's own prompt to use Mother Claude's session tools
(`mcp__plugin_mother-claude_mc__session_*`). A permission for talking to
other sessions from that session (any of its places, or one between it
and another) answers that prompt too (`rules::session_tool_ask`; the one for
`image_create` only when it says `crossing`), and its
card's **Allow for…** saves this kind; Mother Claude's own card for the
call then decides the rest. In a role whose team may ask some of your
sessions, that prompt is answered for `session_ask` and `session_read`: which
ones they are, the call itself is checked for.

## Commands and tasks on another computer

A command a session runs on another computer (`machine_run`,
docs/MACHINES.md "Who agrees") and a task it hands to one
(`machine_task`) are each a card of Mother Claude's own, unless a
permission covers them.

**Which project.** A session in a linked worktree (a team's role, `claude
-w`) runs its commands at the worktree's own code, and its project is the
repository's main checkout: what you allowed for the project holds there
too, and a run's card names that project. A copy of a project
([TEAMS.md](TEAMS.md) "A copy of a project") counts as that project the
same way. A command of ChatGPT's that runs in another folder than its
conversation is for that folder's project.

**One card, not two.** A session in a mode that asks first gets Claude
Code's own prompt to use the tool. The same permissions answer it
(`rules::machine_tool_asks`): one for runs, for the commands it covers on
that computer; one for tasks, for a task there; and either, for the tools
that only look at one, stop it or take a turn on something there
(`machine_list`, `machine_wait`, `machine_output`, `machine_cancel`,
`machine_hold`). `machine_output` with a folder of the
project for the files (`into`) is a change of files instead: only a permission
for changing any file there covers it, and its card's **Allow for…** saves that.
It is never answered for a dangerous command, a task in `bypassPermissions` or
`dontAsk`, or a computer that is not paired. Mother Claude's own card for the run or the task is decided on
its own, as before.

## Teams

A team's own steps are not permissions (docs/TEAMS.md):

- **Roles write to each other** through Mother Claude (`team_send`)
  without a card: being in the team is the consent. A role that runs
  without permission prompts takes a message only from someone with the
  dangerous right.
- **Sessions the team may ask** (docs/TEAMS.md): naming one, at the start or
  later, is the consent for its roles to ask it and to read what it said. What
  its tools did and returned, a message to it and any other session are cards
  as ever, and so is everything while the permissions are paused.
- **Never asking a team's roles in Bypass permissions** (above, "Never ask") is
  the team's own choice, made as it starts or on its page: no permission on the
  Permissions page, and gone with the team.
- **Tools of other apps** (docs/TEAMS.md): of the ones a team's template names,
  whoever starts the team says which its roles use without a card, by their exact
  names and with the dangerous right. It holds for that team's roles alone, is
  changed on the team's page, and is answered where your permissions are, call by
  call: never for one that names a place Mother Claude guards, such as Claude Code's
  settings, nor while the permissions are paused.
- **A goal's plan, a review's verdict and a goal's final verdict** are the
  team's own: states on the board, given by the lead, a role that reviews
  or you (on the goal's or the task's sheet), never a card, and no
  permission covers them.
- **The git commands a task opens with** need no card (docs/TEAMS.md
  "Where a task's code comes from"): a role in a worktree of its own brings
  it to the team's newest code with a command or two Mother Claude wrote
  into the task's packet, and Mother Claude answers for exactly those
  (`guard::owned_start_command`, `code::may_run`) — to the letter, in the
  foreground, by the session that holds the task, in that worktree, each in
  its turn, and only while it drops nothing of the role's. A changed or
  chained one, one in another folder and one the worktree is past are asked
  about like any command. They run nothing but git: where the repository
  has hooks, which a worker may change, each command turns them off (`-c
  core.hooksPath=/dev/null`), and where its configuration names a merge
  driver or a filter other than Git LFS's they ask. Each is audited
  (`team.start.run`), and while
  the permissions are paused they ask too.
- **The gate and checks Mother Claude runs** (`gateRunner: "auto"`) are
  code nobody approves at each run — on each finished task, or on a
  goal's whole change in a work folder of Mother Claude's own: starting,
  resuming or changing such a team needs the dangerous right and those
  very commands confirmed, all of them at once (`409 confirm_command`,
  the SHA-256 of their list), and no permission covers them. A command
  the classifier flags never runs (`422 gate_dangerous`). One that names
  another computer is confirmed *with* that computer and the files it
  brings back: it then runs there without a card on either side, only
  under that computer's *Run* permission for this one, and never when that
  computer's own classifier flags it (docs/TEAMS.md "Checks on other
  computers"). The files are kept, never opened or run.
- **The finish step** is the lead's own Bash calls (`git merge`, `git
  push`, `gh pr create`), each through the one door like any command: in
  a mode that asks, a card, which **Allow for…** can remember — commands
  like `git merge` for the lead's session, or, with the dangerous right,
  for its project.
- **A team the lead asks for** (`team_propose_team`) is one too, and only
  starting that team grants it (docs/TEAMS.md).
- **A role the lead asks for** (`team_propose_role`) is a state on the
  team, answered by you (or added at once where the team lets its lead
  add one), never a card; the lead can never ask for one without
  permission prompts, on another computer, under another account or with
  a budget.
- **Changing a running team** is `ManageData`, never the local-script
  token; a role without permission prompts, a role moved to another
  computer or a gate Mother Claude is to run needs the dangerous right,
  as starting such a team does.
- **Routines** file their tasks as Mother Claude, with nobody asked; while
  a role of the team runs without permission prompts, adding, changing and
  filing one need the dangerous right. **Pausing a team** pauses its
  sessions as *Pause* does one (`409 confirm_pause` while work runs).

## Who may save one

The card's **Allow for…** offers what fits the request
(`PendingItem.grant`); answering with `remember: {scope, patterns}` saves it
(`POST /api/sessions/{id}/respond`). **This session** is open to anyone who
may answer the card. **This project** and **this computer** outlive the
session — a standing grant — so they need the dangerous right: this
computer, or a device allowed dangerous actions (`403 dangerous_blocked`
otherwise), as does anything `ungated` and *Never ask* (`remember: {scope,
never: true}`), in any place. What a card does not offer, and a pattern that
does not fit, is `422 invalid_pattern`.

On the page, pausing and removing only take away, so any paired device that
may manage data does them (never the local-script token); turning the
permissions back on, and a change that lets one allow more (a wider place,
patterns added or removed, `ungated` or `crossing` turned on), need the
dangerous right too.

## How it applies

`pending::raise` — the one door every channel's request comes through
(owned sessions' `can_use_tool`, the hooks plugin's held PermissionRequest,
the HTTP API's tool approvals, the sidecar) — asks the rules before it
shows a card. A covered request is allowed at once, as if the user had
answered: no card, no push, and its `pendingResolved` frame and timeline
row say *Allowed by your permission · commands like cargo test in shop*
(`ResolverKind::Permission`). The narrowest rule that covers it is credited
and counted (its last use and how often). A headless `claude -p` run's
request, which is not held when no dashboard is connected, is still
answered when a permission covers it. Runs and tasks ask the rules before
they raise their card, and a run records the permission it ran under.

## Where they live

`<app data dir>/permissions.json` (0600, written whole and atomically,
read entry by entry: one this build cannot read is skipped; a rule for one
session that nothing used for 30 days is dropped). **Never Claude Code's
settings**: a permission is Mother Claude's own and changes nothing under
`~/.claude` (Claude Code's own *always allow* suggestions, written to its
settings by Claude Code itself, remain on the card for owned and hooked
sessions). The standing grants for runs of v0.11–v0.13
(`machines/run-grants.json`) were taken over once, as permissions for their
project. Each change is audited (`permission.add`, `.update`, `.remove`,
`.pause`, `.resume`) with the rule's kind, scope and project, and the
SHA-256 of each pattern — never a pattern's text — and told to every client
as `{t:"permissions"}`.

## Routes

| Route | Who | Does |
|---|---|---|
| `GET /api/permissions` | Authed | `{rules: […], paused}` |
| `PATCH /api/permissions` `{paused}` | ManageData (resuming: the dangerous right) | pauses or resumes them |
| `POST /api/permissions` `{kind: "sessions", scope: "computer", ungated?, crossing?}` | ManageData and the dangerous right | every session here talks to the others without asking (made without a card; the one already there, made `ungated` when asked); `201` with the rule, and the cards it covers that wait are answered |
| … `{kind: "unasked", scope: "computer"}` | the same | no session here in Bypass permissions is asked what Claude Code still asks there (above, "Never ask") |
| `PATCH /api/permissions/{id}` `{patterns?, scope?, ungated?, crossing?}` | ManageData (allowing more: the dangerous right) | the rule as it is now (cards it covers now are answered) |
| `DELETE /api/permissions/{id}` | ManageData | removes one; answers the list |

A rule: `{id, kind, tool?, patterns, patternKind?, scope, session?,
sessionName?, project?, projectName?, machine?, machineName?, ungated?,
crossing?, withName?, createdAt, createdBy, usedAt?, uses}` (times in epoch
ms; `ungated` and `crossing` only on talking to sessions; an older build skips a rule between
two sessions rather than read it wider).

Each computer keeps its own: a session's requests are answered where the
session runs, so a card answered from another computer through Machines
saves the permission on the computer that runs the session, with the hop
rule's right (docs/PLAN-MACHINES.md, `X-MC-Acting`).
