# Mother Claude's MCP server

Every Claude Code session on this computer can call Mother Claude's own tools
(the browser, the task board, teams, your other computers, and Mother Claude
itself) through one MCP server inside the desktop app. This document is the
reference for that server: how sessions reach it, how it knows who is
calling, what it refuses, and what was verified on the real CLI (Spike B,
plan §14 Phase 0).

Code: `src-tauri/src/mcp/` — `mod.rs` (the tool contract, `mc_ping`),
`server.rs` (`/mcp`, `state.mcp`), `jsonrpc.rs` (framing, versions),
`identity.rs` (the calling session), `plugin.rs` (the plugin entry, the
helper, the token file), `api.rs` (the dashboard's panel), `session_tool.rs`
(`mc_session`). Tests: `src-tauri/tests/mcp.rs`.

## What it is

* **MCP Streamable HTTP** at `POST http://127.0.0.1:<port>/mcp` (the dashboard
  port, 6725 by default), on the **loopback listener only**: the LAN and
  tunnel listeners answer `404`, the bridge ports do not have the route.
* **JSON-RPC 2.0**, one message or a batch per POST, answered as
  `application/json`. Notifications and client responses get `202` with an empty
  body. `DELETE /mcp` ends an MCP session (`204`); `GET /mcp` is `405`: the
  server opens no stream of its own.
* **A call that takes longer than 20 s** is answered as an event stream
  (`text/event-stream`), for a client whose `Accept` takes one: open at once, a
  comment every 15 s, for a call that named a progress token
  (`_meta.progressToken`, as Claude Code's do) a `notifications/progress` every
  20 s, and the answer as its last `message` event (`mcp::server::streamed`).
  Claude Code gives a request up that got no answer at all within 60 s ("The
  operation timed out."), whatever its tool may take, and one it hears neither an
  answer nor progress of for 5 minutes ("sent no response or progress for 300s"),
  a comment not counting; what the tool was doing for it ends with it (both
  verified on CLI 2.1.358). A picture, a question to another session and a run on
  another computer often take longer.
* Methods: `initialize`, `ping`, `tools/list` (one page; any cursor is
  -32602), `tools/call`; `notifications/cancelled` stops an in-flight call of
  the same client. Anything else is -32601 (Claude Code's `server/discover`
  probe among them, which is how it falls back to `initialize`). An unknown
  tool or malformed params is -32602, a malformed message -32600, unreadable
  JSON -32700 (HTTP 400), a body over 16 MiB HTTP 413.
* **Protocol versions** `2025-11-25` (what Claude Code 2.1.319 asks for),
  `2025-06-18`, `2025-03-26`, `2024-11-05`: the client's when supported, else
  the newest. `initialize` returns `capabilities: {tools: {listChanged:
  false}}` and `serverInfo` `mother-claude`. Answers are shaped for the
  version in `MCP-Protocol-Version` (else the MCP session's, else
  `2025-03-26` as the transport says): no `title` or `structuredContent`
  before 2025-06-18, no `annotations` before 2025-03-26. An unknown version
  in the header is never refused (the CLI's discovery probe sends a 2026 one).
* `initialize` issues an `Mcp-Session-Id`; later requests may send it or not,
  and an unknown one is accepted (an app restart forgets them all, and
  sessions keep working).
* **A tool's failure is a result** (`isError: true`, text `"<message>
  (<code>)"`), never a protocol error. Each call runs under a 120 s ceiling
  (`timeout`) unless its tool names a longer one (`Tool::limit`:
  `machine_run` and `machine_task` 60 minutes, `machine_wait` 11,
  `machine_output` 20), a
  cancellation (`cancelled`) and a panic guard (`internal`, debug builds;
  release builds abort on a panic, so a tool must never panic).
* **Off switch**: Settings › Claude Code tools (desktop only, persisted in
  `<app data>/mcp-settings.json`). Off: every `/mcp` request gets `503
  mcp_disabled`, the plugin entries and the token file are removed, owned
  sessions get no plugin. On by default.

## How each kind of session reaches it

The tools appear to the model as **`mcp__plugin_mother-claude_mc__<tool>`**
in every session (plugin `mother-claude`, server `mc`). MCP tools are
deferred: the model loads one with ToolSearch first, and in the `default`
permission mode Claude Code asks before calling it (an owned session's ask is
a dashboard card; a foreign session's is its own dialog).

| Session | Path |
|---|---|
| Terminal, VS Code, JetBrains, Desktop (foreign) | The installed Mother Claude plugin (Sessions started elsewhere). The CLI reads the plugin from our data dir in place, so the `.mcp.json` written there reaches every session started afterwards; running sessions need `/reload-plugins` or a restart. |
| Sessions Mother Claude launches (owned, Path B) | Their own copy of the plugin, loaded inline: `claude -p … --plugin-dir <app data>/mcp-plugin/mother-claude` (`claude::control::headless_command`). Works for every account kind, installed plugin or not. |
| Path A sidecar sessions, HTTP bridge conversations | Not yet (the Agent SDK takes `plugins: [{type: "local", path}]`; to do). |

**Why owned sessions use the plugin and not `--mcp-config`**: one name
everywhere. `--mcp-config` would name the tools `mcp__mc__<tool>` there, and
wherever the plugin is installed too the session would get both servers.
Verified on 2.1.319: an inline plugin (`--plugin-dir`) **shadows** an
installed plugin of the same name — the session's `system/init` lists one
`mother-claude`, `source: mother-claude@inline` — so there is exactly one `mc`
server and one copy of the hooks (whose scripts exit at once in owned
sessions, `MOTHER_CLAUDE_OWNED=1`). The owned copy has its own folder because
a folder at `<app data>/claude-plugin/` is foreign control's sign that the
plugin was installed (`claude::hooks::on_start` then asks the CLI about it,
and `claude plugin list` writes the CLI's own `.claude.json`); it is created
only by installing foreign control.

**A role session without the plugin is stopped.** A team's role session
reaches its board only through these tools, so one whose `system/init`
lists no plugin named `mother-claude` — Claude Code did not load it: bare
mode, a policy, a broken copy — is stopped as it starts, with the reason
(`claude::control::StoppedAtStart`; docs/TEAMS.md "Tools"). Other owned
sessions are left as they are. While the server is off, no role starts on
this computer.

### Files

```text
<app data>/claude-plugin/mother-claude/.mcp.json          the installed plugin's entry
<app data>/claude-plugin/mother-claude/scripts/mc-mcp-headers   (Windows: mc-mcp-headers.ps1)
<app data>/mcp-plugin/mother-claude/…                     owned sessions' copy (whole plugin; no hooks on Windows)
<app data>/mcp-plugin/mother-claude/skills/team-*/SKILL.md   the team playbooks as skills (that copy only, docs/TEAMS.md "Playbooks")
<app data>/mcp.token                                      0600, `mcm_…`, new every launch
<app data>/mcp-settings.json                              0600, {"enabled": bool}
```

Written at every start and when the setting changes (`mcp::plugin::apply`),
and right after foreign control installs the plugin; the installed plugin's
entry only in a folder foreign control created. Never with `claude plugin
configure`, never under `~/.claude` or any account's config directory. The
plugin's version is the app's plus `+mcp.1` (`claude::hooks::PLUGIN_VERSION`),
so the desktop can tell when sessions load an older layout.

The entry:

```json
{ "mcpServers": { "mc": {
    "type": "http",
    "url": "http://127.0.0.1:6725/mcp",
    "headersHelper": "\"${CLAUDE_PLUGIN_ROOT}/scripts/mc-mcp-headers\""
} } }
```

The quotes matter: Claude Code runs `headersHelper` through a shell after
substituting the plugin root, and the data dir has a space in it on macOS
(`Application Support`). The port is the one of this start; a session keeps
the URL it started with.

`mc-mcp-headers` (POSIX `sh`, like `mc-hook`, the data dir baked in) prints
one JSON object and always exits 0:

* `Authorization: Bearer mcm_…` from `mcp.token` (validated: `mcm_` +
  base64url; nothing else is ever sent);
* `X-MC-Pid: $PPID` — the CLI itself (it starts the helper directly);
* `X-MC-Session: $MOTHER_CLAUDE_SESSION` only when `MOTHER_CLAUDE_OWNED=1`
  and the value is a canonical session id. Mother Claude sets both on the
  Path B children it launches. Unlike the hook scripts, the helper does not
  exit early for owned sessions.

### On Windows

Claude Code runs `headersHelper` through `cmd.exe` there (verified on
2.1.317), which cannot run an sh script: the CLI then connected with no
token, got a 401, fell back to OAuth discovery and reported "HTTP 503 trying
to load OAuth metadata from …/.well-known/oauth-authorization-server". So on
Windows the helper is its PowerShell twin, `scripts\mc-mcp-headers.ps1`
(UTF-8 with a BOM, which Windows PowerShell 5.1 needs to read a data dir
with a non-ASCII letter), and the entry starts Windows PowerShell on it, both
by full paths:

```json
"headersHelper": "\"C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"C:\\…\\scripts\\mc-mcp-headers.ps1\""
```

It prints the same headers. As `cmd.exe` stays between the CLI and the
helper, `X-MC-Pid` is the first ancestor that is not a shell (`cmd.exe`,
`powershell.exe`, `pwsh.exe`), looked up through WMI; a Git Bash `$PPID`
would be 1 there. The hooks get PowerShell twins too
(`mc-hook.ps1`, `mc-wake.ps1`, docs in `claude::hooks`), and owned sessions'
copy carries no hooks on Windows: each would cost a PowerShell start (about
0.15 s) only to exit at once.

## Identity

`identity::resolve` fills the `Caller` every tool gets (`ToolCtx.caller`):

1. `X-MC-Pid` must name a running process (`kill(pid, 0)`) **that holds the
   connection** the request came on: the process or one of its descendants
   owns the socket whose local port is the request's peer port (`ps` +
   `lsof`, the hooks' binding check, `verify_process`; cached per
   connection for a minute, about 30 ms when it runs). The token file is
   readable by any process of the user — a session's own Bash included — so
   without this a `curl` in one session could name another session's pid;
   with it, it can only be itself. A mismatch makes the caller nobody (no
   pid, no session); a check that cannot run (no `lsof`, Windows) changes
   nothing. Verified on the real CLI: its MCP client holds the connection
   itself.
2. The pid's session and cwd come from the live roster's record for that
   pid, else `sessions/<pid>.json` read right then from each account's
   config directory (`claude::live::read_pidfile_of`; only `.json`, never a
   key file).
3. `X-MC-Session` counts only for a session Mother Claude owns
   (`claude::owned::is_owned`), and only when nothing contradicts it: the
   pid's own pidfile wins (a `claude` started inside an owned session
   inherits its variables), and an owned session whose process the roster
   knows must be that pid. (Before the roster has seen an owned session's
   pidfile — its first seconds — the claim rests on the pid's binding
   alone.)
4. Otherwise the caller has no session (`session_id: None`); tools that need
   one say so (`mc_session` answers `unknown_session`).

**A ChatGPT conversation** comes with a credential of its own instead
(`mcg_…`, `chatgpt::tools`, [CHATGPT.md](CHATGPT.md) "Claude and ChatGPT
together"), told apart before any of this: it names the conversation, counts
only on a connection our Codex or its descendants hold, and makes the caller
`assistant: chatgpt`. Such a caller is listed and may call only the tools meant
for it (`Caller::may_use`); another tool is unknown to it.

`session_id` is always a canonical session id (`claude::ids::is_session_id`)
or `None`, and `cwd` the session's working directory. `Caller.owned` is
whether the session is Mother Claude's. A tool may key per-session state on
the caller (a browser lease, the session an approval is raised for), but the
decision on anything dangerous stays an approval through `crate::pending`,
which the `Mcp` principal can never answer.

## Security

* **Principal `Mcp`**: the `mcm_…` token, a fresh random value every launch,
  written only to `mcp.token` (0600) and never to a log, a frame, an error,
  an audit line or an API answer. Accepted only on the loopback listener from
  a machine-local client (`ctx.local`), and only `/mcp` admits it: every
  dashboard guard (`Authed`, `DesktopOnly`, `ManageData`, `HookOnly`,
  `SidecarOnly`, the `/api` principal layer), the WebSocket first frame and
  the bridge mounts refuse it. `may_dangerous()` is false for it.
* **Order of refusals** on `/mcp`: not the loopback listener, or a tunnelled
  or proxied request, or a non-loopback `Host` → 404; an `Origin` other than
  `http(s)://localhost|127.x|[::1]` (Tauri's and extensions' included) → 403
  `forbidden_origin`; the setting off → 503; no or a wrong credential → 401
  (no `WWW-Authenticate`), another principal's → 403 `wrong_credential`.
* **No dangerous rights of its own**: a tool's dangerous effect is an
  approval through `crate::pending` (desktop, or a device with the grant),
  never this principal's right; the principal reaches no `/api` route, so it
  can never answer a pending item either.
* **Identity is bound to the connection** (see Identity): a session cannot
  pass itself off as another by naming its pid.
* **Audit**: a call to a tool not annotated `readOnlyHint: true` is an audit
  line (`mcp.call`: tool, session, owned, ok, duration — never arguments).
  The last 50 calls of every kind are kept in memory for the panel.
* **Token rotation**: a new token every launch. Claude Code caches the
  helper's headers per connection; after an app restart its first call gets
  401, it re-runs the helper (reading the new token), reconnects and retries
  once — the model never sees it (verified).

## The tools

Each area registers its own tools and documents them:

| Tools | Area | Reference |
|---|---|---|
| `mc_ping`, `mc_session` | Mother Claude itself | `mcp/mod.rs`, `mcp/session_tool.rs` |
| `browser_*` | the user's browser, through the extension | [BROWSER.md](BROWSER.md), [BROWSER-PROTOCOL.md](BROWSER-PROTOCOL.md) |
| `page_read` | a public web page as a browser shows it, without the user's browser: `{url, selector?, picture?, from?, maxChars?}` answers its main content as Markdown, and a picture, or the address of another site it leads to; only where this computer has Chrome, Edge, Brave or Chromium | [BROWSER.md](BROWSER.md#13-public-pages-without-your-browser) |
| `task_*`, `team_*`, `session_summary` | a team's board and its goals (`team_goal`: the lead's questions to the user on a goal, `ask` and `withdraw`, and the goals it comes after, `after`; at its close, the lead's suggestions for the team, `suggestions`), the files a task must deliver (`deliverables` on `task_create` and `task_update`, checked at `task_done`), a finished task's answers to its acceptance criteria (`task_done`), what a task's work changed (`task_diff`), a verdict at a review stage on the commit it read (`task_review`), the code a task starts from (the git commands a packet opens with, `first` in `task_claim`'s answer; `task_done` without that code is refused, `behind`), a done task's work the lead merged as another commit (`task_update` `merged`), what waits for the caller (`team_status` `yourMoves`), its thread (`team_send`, which also reaches the lead of another team of the same application, `"<team>/lead"`), the checklist of a step of its work (`team_playbook`), a role the lead asks for (`team_propose_role`), and the teams that work for the lead's own: a task for one (`task_create` `team`), its goals, plans and questions (`team_goal` and `team_status` with `team`), its work in a repository of its own (`task_diff` and `task_review` with `team` and `goal`), and a team the lead asks for (`team_propose_team`, which starts nothing) | [TEAMS.md](TEAMS.md) "Tools", "Teams that work for a team", "The leads of an application", "A team the lead asks for", "Questions on a goal", "Goals in order", "Whose move it is", "Results and what a task needs", "A task's diff", "What a task changed", "Where a task's code comes from", "Merged", "Deliverables", "Review stages", "Team messages", "Playbooks", "A role the lead asks for", "Suggestions" |
| `team_template_propose` | any session's, never a team tool: a team template drafted for the user, checked as a save would check it (every problem answered at once), that waits under Teams › Templates until the user saves or dismisses it; it starts nothing | [TEAMS.md](TEAMS.md) "A session proposes a template" |
| `machine_*` | the user's other computers | below |
| `session_*` | the user's other sessions, here and on paired computers | below, "Sessions working together" |

### Machines

`src-tauri/src/machines/work/mcp.rs` (docs/PLAN-MACHINES.md Phase 4; tests
in `tests/work.rs` and `tests/tasks.rs`; the user guide is
[MACHINES.md](MACHINES.md) "Running commands on another computer" and
"Handing a task to another computer"). A session runs a command on another
of the user's paired computers at its own code: Mother Claude snapshots the
session's project, sends what the other computer lacks, and that computer
runs the command in a kept work folder of its own (a worktree of its
checkout; its checkout is never touched). Or it hands that computer a task:
an owned Claude Code session there, in its own worktree at the session's
code, whose work comes back as a branch here.

| Tool | Input | Answer |
|---|---|---|
| `machine_list` | `{}` | JSON, also as `structuredContent`: `{machinesOn, thisComputer: {name, os, shell, has}, machines: [{id, name, os, osVersion, shell, shellLabel, online, path, theirGrants: {run: {lan, internet}} \| null, mayRun, why, mayTask, whyNotTask, versions, has}]}`; `has` is what the computer has ([MACHINES.md](MACHINES.md#what-each-computer-has)): `{processors, processorsBusyPercent, memoryGb, freeMemoryGb, freeDiskGb, sessionsOpen, sessionsWorking, moreSessionsThatFit, programs: {docker: "29.10.2", …}, chatgpt: {state, plan, makesPictures, usedPercent, usedUp, usedUpUntil}, claude: [{account, usedPercent}]}`, null when it never said; `path` is `lan`, `internet`, `relay` or null, `why` says why `mayRun` is false, `whyNotTask` why `mayTask` is false when runs are allowed (an older build) |
| `machine_run` | `{machine, command, cwd?, timeout?, artifacts?, hold?}` | text: where it ran (computer, shell, work folder), how it ended (exit code and duration; cancelled; out of time; could not run, and why), the output's last 64 KiB, the files `artifacts` matched with their sizes — or, after 10 minutes, *still running* with the run's id and its latest output |
| `machine_task` | `{machine, task, permissionMode?, model?, effort?}` | text: the task's id, the computer and the folder; once its session's turn ended (with no approval waiting and nothing queued): how it ended (done; its session stopped; cancelled; could not start, and why), the branch `mother-claude/<computer>/<task>` its work became here with its commits, files changed and whether some of it is uncommitted, the `git log`/`git diff` to look with, or *It changed nothing, so no branch was made*, then its session's last message (the summary) and its session's id there — or, after 10 minutes, *still running* (or *waits for an answer* there) with the task's id |
| `machine_hold` | `{name, machine?, for?, note?, wait?, release?}` | JSON, also as `structuredContent`: `{held: true, name, computer, until, next}` once it is the session's own; `{held: false, name, computer, by, on?, since, until, note?, next}` while somebody else has it (`on`: that session's computer, when it is another; of a third computer's session `by` says no more than that); `{held: false, released}` for `release`. What only one session may use at a time on a computer ([MACHINES.md](MACHINES.md#taking-turns)); `machine_run`'s `hold` takes it for one command. No approval of its own |
| `machine_wait` | `{id, timeout?}` | the same as `machine_run` or `machine_task` (by the id: `run_…` or `task_…`), after waiting up to `timeout` seconds (600 by default and at most). A task that ended answers at once; one that runs again answers its next end |
| `machine_output` | `{id, from?, max?}` | a page of the whole output, kept a day on the computer that ran it: bytes `from`–`to` of `size`, and the call for the next page while there is more |
| `machine_output` | `{id, artifact, into?, replace?}` | files the run listed (64 MiB each at most) brought into the project: the one of that path or, with a glob, all that match (1 GiB in one call), at `.mother-claude/artifacts/<run>/<path>`, or in the folder `into` names; and where they are |
| `machine_cancel` | `{id}` | a run: stops it there with its whole process tree; a task: stops its session there (what it did so far still comes back as its branch). Answers how it stands |

The arguments:

* `machine` — a paired computer's name (any case) or id, or what it must have:
  `any`, `has:docker`, `os:windows has:docker` ([Where there is
  room](MACHINES.md#where-there-is-room)).
* `command` — one command line, at most 8000 bytes, for that computer's
  shell (`machine_list`'s `shell`: `zsh`, `pwsh`, `powershell`, `bash`,
  `sh`).
* `cwd` — a folder inside the project, relative to its top (`/` or `\`;
  never absolute, `..` or `.git`); by default the folder the session works
  in.
* `timeout` — seconds, 1–7200; 1800 by default. It counts from when the run
  reaches that computer, a wait for its work folder included.
* `artifacts` — a glob relative to the project's top (`target/release/*.exe`;
  one without a `/` matches at any depth, `**` any number of folders); up to
  500 files are kept to be fetched, once the command ended by itself, and the
  answer names the first 20.
* `artifact` — a path as the run listed it, or a glob over those
  (`renders/**`). `into` — a folder inside the session's own folder for them:
  they keep their folders below the part of the glob without a wildcard, and a
  file that is there stays unless `replace` is true. It changes the project, so
  it goes through the rules of any file a session writes
  ([MACHINES.md](MACHINES.md#what-comes-back)).
* `from` — a byte offset, negative from the end; `max` — 1024–262144 bytes,
  65536 by default.
* `task` — the task session's whole prompt, at most 64 KiB (it knows
  nothing of the asking conversation); its first line names the task in
  approvals, lists and records.
* `permissionMode` — the task session's mode there: `default` (the
  default), `acceptEdits`, `plan`, `auto`, `bypassPermissions`, `dontAsk`;
  `model` — a model name; `effort` — `low`, `medium`, `high`, `xhigh`,
  `max`.

How a call goes:

* **The caller** must be a session the server can name (see Identity),
  working in a git repository: that repository's top is the project (its
  main checkout, for a session in a linked worktree of it, whose own code
  is what runs), the session's folder in it the default `cwd` (otherwise
  `unknown_session`, `not_a_repository`). A run belongs to the session that asked; another
  session reaches it only from the same project (`denied`).
* **Before anything is asked**: Machines on here (`machines_off`), the
  computer paired (`unknown_machine`), and — else `not_allowed`, saying
  why — online, on a build that runs commands ("Update Mother Claude on …")
  and holding this one's `run` grant on the path in use (saying where to
  turn it on). `machine` may also say what the computer must have (`any`,
  `has:docker`, `os:windows has:docker`): the one with the most room is
  chosen ([MACHINES.md](MACHINES.md#where-there-is-room)), the card and the
  answer say why, and it is `do_it_here` when that is this computer,
  `no_computer` when none can take it, with what each lacks. That computer
  then says where the project is there, or that its code comes with the work
  (`travels`); an older build refuses without a checkout
  (`work_no_checkout`), and one that does not know the route gives
  `update_needed`.
* **The approval**: a `crate::pending` item (`source: "machine"`,
  `toolName: "machine_run"`, its `input` the computer, checkout, folder,
  command, shell, time limit and glob, `chosen` — why, when nobody named the
  computer — and `travels`), dangerous when
  `pending::sensitive_command` flags the command, with the offer to
  remember the answer (`grant`: `{kind: "run", patterns: "command",
  suggested: [<prefix>], project, machine, blocked?}`,
  docs/PERMISSIONS.md) — unless a permission covers it already (then no
  card, and the run records which). Claude Code's own prompt to use these
  tools, in a mode that asks, is answered by the same permissions
  (`pending::rules::machine_tool_asks`; never for a dangerous command, an
  unprompted task or a computer that is not paired). Denied: `denied`
  (the model is told not to retry, with the user's note); unanswered for
  10 minutes: `approval_timeout`. A dangerous command also needs the other
  computer's `dangerous` grant (`dangerous_needed`). That computer
  classifies the command itself too, before the approval (its verdict comes
  back with *where it would run*): a flag on either side makes the approval
  dangerous, and that computer checks again when the run starts.
* **A task** needs the same `run` grant (and a build that takes tasks, else
  "Update Mother Claude on … it does not take tasks"), and an approval
  unless a permission covers it: a `crate::pending` item (`source:
  "machine"`, `toolName: "machine_task"`, its `input` `{kind: "task",
  machine, machineName, os, checkout, cwd, task, firstLine, permissionMode,
  model, effort, account, project, projectName}`, `grant: {kind: "task"}`
  without patterns). `bypassPermissions` or `dontAsk` makes it dangerous —
  never covered, never remembered — and is
  refused before anyone is asked when the other computer has not given this
  one its `dangerous` grant (`not_allowed`); it checks again itself
  (`dangerous_needed`). That computer answers where the project is and which
  account its session would run as (`account_missing`,
  `account_signed_out`, `account_token_missing` otherwise). The task
  belongs to the session that handed it over, or to its project, as a run
  does.
* **Long calls.** A `machine_run` or `machine_task` call may take an
  approval (up to 10 minutes), the code's transfer and the run or the
  task's turn (waited for up to 10 minutes), so the server lets it run up to
  60 minutes; `machine_wait` up to 11 and `machine_output` up to 20 (a large
  file). `machine_list` and `machine_cancel` keep the 120 s ceiling.
* **Answers are plain text**, but for `machine_list`: the model reads a
  run's result as it would a terminal's. A failure is an `isError` result
  with its code (above, or the other computer's own: `grant_missing`,
  `machines_off`, `run_failed`, …).
* `machine_list` and `machine_wait` are read-only, so they write no
  `mcp.call` line; every run and task is audited by Machines on both
  computers (MACHINES.md, SECURITY.md "Running commands", "Handing a task
  over").

### Sessions working together

`src-tauri/src/mcp/sessions/` (tests: `mcp/sessions/tests.rs`,
`tests/sessions.rs` with the fake CLI and two paired app states,
`tests/chatgpt/together.rs` with the fake Codex too; the user guide is Help ›
*Sessions working together*). A session finds the user's other sessions — on
this computer and on the paired computers that show theirs here; Claude Code's
and ChatGPT's — reads one, messages it, asks it something and waits for the
answer, or starts a new one in a project. Beside Claude Code's own
`SendMessage` (sessions that run now), these reach ended ones (continued
as owned sessions), HTTP API conversations, sessions in other apps through
the hooks plugin or tmux, and the paired computers — each with an
approval and an audit line.

Inside a team, roles write to each other with `team_send` instead
([TEAMS.md](TEAMS.md) "Team messages"): no card, since being in the team is
the consent; the team's thread keeps what they wrote, the user reads and
writes in it on the team page, and a role on another computer reaches it
through the lead's computer. `session_*` stays the way to a session outside
the team, with its cards and permissions.

| Tool | Input | Answer |
|---|---|---|
| `session_list` | `{computer?, query?, live_only?, limit?, projects?}` | JSON, also as `structuredContent`: `{you: {id, name, computer}, sessions: [{id, name, assistant?, project, folder, computer, here, live, status, waitingFor, lastActive, reach, permissionMode, surface}], computers: [{name, here, online}], reach, projects?: [{name, folder, computer, here, lastActive}], notes?}`. Without `query`: running, waiting or active in the last 24 hours; with it: every session whose name, project, folder, branch, last prompt or id holds it. The caller is never listed. `assistant: chatgpt` is a ChatGPT conversation. No approval for a Claude session; a ChatGPT conversation asks, and gets no folders |
| `session_read` | `{session, computer?, last?, include_tools?}` | text: who it is (name, project, computer, running or not, last active, folder, id), then its last `last` messages (10 by default, at most 50), oldest first, each `[user · <time>]`/`[assistant · <time>]` and its text (4000 characters at most, 60 000 all told); `include_tools` adds `[tool <name>] <summary>` and `[result] …` lines between them |
| `session_send` | `{session, computer?, message, start_if_ended?}` | JSON: `{delivered: sent\|queued\|relayed\|started, session, name, computer, forked?, approvedBy?, note}`; `started`: it had ended and was continued with the message (`session` is a fork's new id when another process held it) |
| `session_ask` | `{session, computer?, question, wait?, timeout_s?, start_if_ended?}` | `session_send`'s answer plus `{finished, answer?, status?, waitingFor?, waitedSeconds, note?}`: its reply once its turn ended, or what is known at `timeout_s` (300 by default, at most 1800). `pictures`: the files of the pictures a ChatGPT conversation made for it, brought here from another computer. With `wait: false`, `session_send`'s answer at once, and the reply comes to the calling session as a message ("In the background" below) |
| `session_start` | `{folder? \| project?, computer?, assistant?, prompt, model?, wait?, timeout_s?}` | JSON: `{started, session, assistant?, computer, project, folder?, approvedBy?}` (`folder` not to ChatGPT, unless it named it); with `wait`, `session_ask`'s answer fields too. `assistant: "chatgpt"` starts a ChatGPT conversation (`chatgpt_off` when it is not turned on there, `update_needed` when that computer's Mother Claude has none). A `folder` without a `computer` is one of this computer's: elsewhere it is the same project's there, else `folder_not_there` |
| `image_create` | `{prompt, references?, folder?, name?, size?, computer?}` | JSON: `{file, path, madeFrom?, madeOn?, size?, approvedBy?, note}`: a picture ChatGPT made, saved into the calling session's folder, at exactly `size` (`1200x630`) when that is given: the answer's `size` says what was done for it ([CHATGPT.md](CHATGPT.md) "At an exact size"). Claude's sessions only, and only while ChatGPT is turned on here or on a paired computer that lets this one use it ([CHATGPT.md](CHATGPT.md) "Claude and ChatGPT together"); `madeOn` names that computer. `computer` says whose ChatGPT makes it. Refused with `chatgpt_off`, `chatgpt_signed_out`, `chatgpt_limit`, `chatgpt_unavailable`, `no_pictures` (its plan makes none), `not_allowed` or `unreachable` |
| `image_save` | `{name?, folder?, which?, replace?, size?}` | JSON: `{file, path, size?}`: a picture the calling ChatGPT conversation made, saved into its folder (`which`: 1 is the newest; `replace`: over the file of that name; `size` as `image_create`'s, else `no_size` when it is no PNG). ChatGPT conversations only. Asked on a card where the conversation may only read; a team's guard answers for a role. Refused with `no_picture`, `not_yours` or `invalid_folder` |
| `image_show` | `{file, part?: {x, y, width, height}}` | a text with the picture's size, then a JPEG of it, 1280 pixels on its longer side and 220 KB at most: a picture file of the calling ChatGPT conversation's folder, or a part of it in its own pixels ([CHATGPT.md](CHATGPT.md) "Claude and ChatGPT together"). ChatGPT conversations only (Claude Code reads pictures itself), no approval. Refused with `no_picture` or `not_found` |

The arguments:

* `session` — an id, its first characters (6 or more), or a session's
  exact title or name (any case). Here and on every paired computer that
  shows its sessions here, unless `computer` says where: `here` (or this
  computer's name or id) or a paired computer's name or id — then that
  computer is asked itself, so a session it does not show here is found by
  its id. One conversation on two computers (a copy, a moved session) is
  the one its lease names, else the one running; `session_read` otherwise
  takes the most recent, a write answers `ambiguous` (say `computer`).
  Several sessions with one name: `ambiguous`, with their ids.
* `message`, `question`, `prompt` — text, at most 100 000 bytes (a session
  reached through the hooks takes 8000).
* `folder` — an absolute path on that computer; `project` — a project's
  name from that computer's list (`GET /api/projects`). Neither, here: the
  calling session's project. The folder must be one Claude Code trusts or
  ran in there (`untrusted_cwd`).

How a call goes:

* **The caller** must be a session the server can name (see Identity),
  else `unknown_session` (`session_list` works without one). A session
  never reads, messages or asks itself, nor a copy of its own conversation
  on another computer (`self`).
* **Another computer**: Machines on here, the computer paired and online,
  and its `view` grant for this one (reading, finding) or `control`
  (messaging, asking, starting) on the path in use — else `not_allowed`,
  saying which permission to tick there. Requests go to its own
  `/api/sessions/*` routes over the Machines link (`machines::moves::call`)
  with `X-MC-Acting: machine`: `dangerous=1` only after a dangerous
  approval here, intersected there with its own `dangerous` grant. Its
  refusals come back in its words (`grant_missing`, `machines_off`,
  `untrusted_cwd`, …).
* **The approval**: a `crate::pending` item on the *calling* session
  (`source: "session"`, `toolName: "session_read|send|ask|start"`, for a
  ChatGPT conversation `session_list` too, or `image_create`; its `input`
  `{action, assistant?, fromAssistant?, session, sessionName, sessionProject, folder, computer,
  machine?, here, live, status, permissionMode, message, last, from,
  fromSession, project, projectName}` — `project` is the caller's, what a
  permission compares), with the offer `grant: {kind: "sessions",
  ungated?, with?: {id, name, ungated?}}` (no computer; `with`: the target
  on this computer, for *with this session only*; docs/PERMISSIONS.md
  "Sessions working together") — unless a permission covers it already
  (`RuleKind::Sessions`, "talking to other sessions": from this session,
  its project, or any session on this computer, or between this session
  and the target, both ways; the answer then names it in `approvedBy`), or
  the caller is a role of a team started with that session among the ones it
  may ask (asking it and reading what it said, never `include_tools`; one that a
  pause near a plan limit holds answers `session_paused`, as nobody is asked
  whether the question may end it: [Sessions a team may
  ask](TEAMS.md#sessions-a-team-may-ask)). A
  target in `bypassPermissions` or `dontAsk` makes the card dangerous:
  allowed only by someone with the dangerous right, and covered only by a
  permission that says it covers such sessions (`ungated`, saved with that
  right — on such a card, its offer is `ungated`); the delivery then
  carries the right, as a dangerous `machine_run` does. **Between Claude and
  ChatGPT** the card says whose words go to which company, and only a
  permission that says so covers it (`crossing`, on the offer of such a card). Claude Code's own
  prompt to use these tools, in a mode that asks, is answered by the same
  permissions (`pending::rules::session_tool_ask`). Denied: `denied`, with
  the user's note; unanswered for 10 minutes: `approval_timeout`.
* **Delivery here** is the dashboard composer's
  (`routes::control::deliver_message`): an owned session (queued behind a
  running turn and taken at its next step), an HTTP API conversation, tmux
  (argv only, never while a dialog is open), the hooks relay (at the next
  tool call, or at once through a wake listener). A session nothing reaches
  answers `unreachable`; one that ended is continued with the message
  (`owned::continue_as`, a fork when another process holds it) unless
  `start_if_ended: false` (`ended`). The stopped session of a team's role goes
  on as that role ([TEAMS.md](TEAMS.md) "Writing to a role outside of its team").
* **Every message is attributed**: its first line is `[Message from the
  session “<name>” (<project>, on <computer>) through Mother Claude — reply
  with session_send to <id> on <computer>]` (`[Question from …]` for an ask,
  `[Started by …]` for a start), then a blank line and the text. That line of a
  question, and of a start whose answer is waited for, ends with an id of its
  own (`… · ask_1f2e3d4c5b6a]`), by which Mother Claude finds it again. Names lose
  control characters; the line never starts with `!` or `/`.
* **A ChatGPT conversation Claude has** while ChatGPT's plan is used up
  ([CHATGPT.md](CHATGPT.md#when-its-plan-is-used-up)): a message or a question to it
  is one to the Claude session that has it, by that one's name, mode and pauses, and
  the answer names that session; what a team may ask by name it may ask then, too. When
  OpenAI refuses the turn that a question or a start began, here or on another computer,
  Claude goes on with it: the answer is Claude's, and `note` says so.
* **Waiting** (`session_ask`, `session_start {wait}`): a session Mother
  Claude runs here, or a ChatGPT conversation, is done when the turn that
  took the message is over (`mcp::sessions::Turns`, counted by
  `claude::control` and `chatgpt::threads`); that turn's last message is the
  answer. When the question came into a turn that was at work on something else,
  or other messages came after it, the answer is all that was said since the
  question, as the last words may be about those, and `note` says so. (More than
  30,000 characters lose their middle.) A message that is taken back before it
  was read, or that a pause holds, ends the wait at once, and `note` says that. Any other session is
  watched — its status
  (busy, then not, `waiting` not counted as done) and its transcript from
  where it ended before the message (after its last prompt for a
  conversation that starts with the message) — every second here, every
  3 seconds on another computer. The question is looked for there by its id
  (below), and what follows it, to the end of that turn, is the answer: Claude
  Code and Codex mark a turn's last words (`endsTurn` of a transcript's text);
  where nothing does, the turn is over once the session rests or another message
  begins one. A pause in between is waited out: what the session goes on with
  after it belongs to the same answer. What it said before it was interrupted, or
  before it ended in the middle of its work, is told as unfinished. Nothing is
  concluded while the computer cannot be reached. (On a computer with
  a Mother Claude from before v0.31.0 a question that was taken in the middle of
  a turn does not show: that turn's words answer it.) A hooks relay queued for a session that
  runs nothing returns at once (it is taken at its next tool call).
* **In the background** (`session_ask {wait: false}`, `mcp::sessions::later`):
  the call is over once the other session has the question (`ask`: its id), so the
  calling one goes on working or ends its turn. Mother Claude waits for the answer as above,
  for a day at most, also when it is restarted meanwhile
  (`<app data>/session-asks.json`, 0600), and gives it to the calling session as
  a message whose first line is `[Answer from the session “<name>” (on
  <computer>) through Mother Claude — to what you asked it <time> ago:
  «<the question's beginning>» · <its id>]`; what Mother Claude adds to it stands in
  brackets (*It stopped before it finished its answer.*). What allowed the
  question allows its answer: no second card, also for a session without
  permission prompts. It is handed over once the calling session can take it: a
  turn that runs takes it at its next step, a role of a team that had stopped
  goes on with it as that role, a ChatGPT conversation as it is, and one that a
  pause holds gets it when the pause ends. One reached through the hooks gets a
  long answer's end (8000 bytes), told where all of it is. Any other session
  that has ended is not started for it: it gets the answer when it goes on, for
  another day, then a notice says where to look. An answer that only waits
  behind a turn is not handed over yet: should that turn's process end first, it
  is given again, unless the session was told it already. A role that changed hands between Claude and ChatGPT meanwhile
  is told nothing: the answer was for the other one — but where Claude goes on for a
  ChatGPT whose plan is used up, it gets what that one asked. Eight questions of one
  session may be open at a time (`too_many`); a session that takes no message by
  itself is refused before the question goes out (`not_supported`: a client's of
  the HTTP API, a headless run, a task from another computer, one in another app
  without the plugin).
* **Long calls**: `session_list`, `session_read` and `session_send` may wait
  12 minutes (an approval), `session_ask` and `session_start` 42 (an approval
  and the wait), `image_create` 16.
* **Records**: each read, send, ask and start is an audit line
  (`session.read`, `session.send`, `session.ask`, `session.start`,
  `image.create`; `session.answer` for one that came by itself: the two sessions,
  the paired computer, the delivery, the rule that allowed it,
  and the text's SHA-256 and length — never the text). The other computer
  audits its side as any request from a paired computer.

## The panel (Settings › Claude Code tools)

`GET /api/mcp` (desktop, paired devices, local scripts): on/off, the tool
count and names, sessions heard from in the last 15 minutes, whether owned
sessions get the tools, the last calls (time, session, tool, ok/error — no
arguments); for the desktop also the installed plugin (installed, the
version sessions load, the version this app writes, `outdated`), unless the
request says `?plugin=false`. The panel polls every 5 s with it: the plugin's
state may run `claude plugin list` (cached 30 s), which writes the CLI's own
`.claude.json`, so only a page load, the toggle and the Sessions started
elsewhere page read it. `PUT /api/mcp/settings {"enabled": bool}` — the
desktop only.

The hint "Update the plugin to give sessions Mother Claude's tools" shows
when the plugin is installed but sessions load another version than this app
writes (`folderVersion` of `claude plugin list --json`, else its `version`).

## For tool authors

Register in `mcp::registry()` (one line per area: core, browser, teams,
machines); see the contract in `mcp/mod.rs`. A tool:

* gets `ToolCtx { state, caller }` — check `caller.session_id` / `owned`
  when it matters, and say so with a `ToolError` when it cannot tell;
* returns `ToolOutput` (`text`, `json`, images) or a `ToolError` with a code
  (`invalid_arguments`, `not_found`, `denied`, `timeout`, `unavailable`, …);
* sets `annotations.read_only_hint: Some(true)` when it changes nothing (it
  then skips the audit line);
* is added with `Registry::add_with_limit(def, Some(limit), handler)` when
  one call may outlast the server's 120 s ceiling — it waits for a person or
  a build, as `machine_run` does — which sets `Tool::limit`; `Registry::add`
  keeps the ceiling, and inside it a tool still keeps its own, shorter
  limits;
* raises approvals through `crate::pending` for anything dangerous, and
  never panics.

## Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `/mcp` in a session shows `plugin:mother-claude:mc` failed, `ECONNREFUSED` | Mother Claude was not running when the session started (the CLI tries three times, then gives up). Start the app, then reconnect in `/mcp` or restart the session. |
| Failed with `Dynamic Client Registration rejected` or an OAuth error | The helper sent no valid token, so Claude Code tried OAuth against the server (`/.well-known/oauth-*`, `POST /register`). Check that `<app data>/mcp.token` exists (the setting is on) and that the entry quotes the helper. |
| No `mcp__plugin_mother-claude_mc__…` tools in a foreign session | The Mother Claude plugin is not installed for that account (Sessions started elsewhere), or the session started before the entry existed: `/reload-plugins`. |
| Calls fail with `mcp_disabled` | Settings › Claude Code tools is off. |
| A `machine_*` tool says Computers is off, *Update Mother Claude on …*, or that a computer has not given this one the Run permission | See [MACHINES.md](MACHINES.md) "Troubleshooting". |
| A tool says it cannot tell which session is calling | The CLI's pidfile was not readable yet, or the session runs under a config directory Mother Claude does not know. |
| Sessions break after changing `MOTHER_CLAUDE_PORT` | The URL is fixed when a session starts: restart the session. |

## Spike B: verified on the real CLI (2026-11-06)

Claude Code 2.1.319 (terminal) and 2.1.318 (the binary the VS Code
extension bundles), macOS, `claude -p`, haiku, about $0.003 a run. The
`#[ignore]`d tests in `tests/mcp.rs` repeat it:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --test mcp -- --ignored --nocapture
MOTHER_CLAUDE_CLI=/path/to/claude cargo test … --test mcp -- --ignored   # another build
```

* **End to end**: a throwaway server on an ephemeral port, the plugin written
  into a temp data dir with a space in its path and loaded with
  `--plugin-dir`: `plugin:mother-claude:mc` connected, the model was offered
  `mcp__plugin_mother-claude_mc__mc_ping` and `…__mc_session`, loaded
  `mc_ping` through ToolSearch and called it, and the server named the
  session from `X-MC-Pid`. An owned session launched by `ControlRegistry::
  spawn` loaded its copy inline and was named by `X-MC-Session`
  (`owned: true`).
* **`headersHelper` runs once per connection**, not per request: every
  request of a connection (`server/discover`, `initialize`,
  `notifications/initialized`, the SSE `GET`, `tools/list`, `tools/call`)
  carried the same headers. It runs again on each reconnection: after a 401
  (token rotated) the CLI re-ran it, reconnected and retried the call once,
  transparently. With the server down at start it tried three times, then
  reported `failed: ECONNREFUSED` without holding the session up.
* **The CLI holds its MCP connection itself**: the binding check of the
  request's peer port against the CLI's pid answered `Verified`.
* **`$PPID` is the CLI** (the helper's parent process is `claude`). The
  helper's environment has `CLAUDE_CODE_MCP_SERVER_NAME`
  (`plugin:<plugin>:<server>`), `CLAUDE_CODE_MCP_SERVER_URL`,
  `CLAUDE_PLUGIN_ROOT` and the CLI's own variables — **no session id**, so the
  plan's "`X-MC-Session` from `CLAUDE_SESSION_ID`" is not possible; owned
  sessions get `MOTHER_CLAUDE_SESSION` from us, and foreign ones are known by
  their pid.
* **It runs through a shell**: an unquoted helper path with a space never ran;
  quoted (`"\"${CLAUDE_PLUGIN_ROOT}/…\""`) it did, `$PPID` unchanged.
* **No headers → OAuth**: on 401 the CLI fetched
  `/.well-known/oauth-protected-resource/mcp`, `…/oauth-protected-resource`,
  `…/oauth-authorization-server`, `…/openid-configuration` and posted
  `/register`, then failed with "Dynamic Client Registration rejected".
* **Handshake**: first `POST server/discover` (id
  `server-discover-probe-1`, `MCP-Protocol-Version: 2026-07-28`); after
  -32601, `initialize` with `protocolVersion: "2025-11-25"` and no version
  header; then `MCP-Protocol-Version` and `Mcp-Session-Id` on every request.
  `User-Agent: claude-code/2.1.319 (sdk-cli)`.
* **Workspace trust** does not gate a plugin's helper: it ran in an untrusted
  temp cwd (the CLI's trust gate for `headersHelper` is for repository
  `.mcp.json` files).
* **Inline shadows installed**: `--plugin-dir` with a plugin named
  `mother-claude` replaced the installed `mother-claude@mother-claude-local`
  for that session (one plugin in `system/init`, `source: …@inline`).
* **In place**: the installed plugin loads from the app's folder
  (`system/init` path = the folder, version = its manifest's). `claude plugin
  list --json` reports the stale install record as `version` (0.3.0 here)
  plus `readFromFolder` and `folderVersion` (what sessions load).
* `claude plugin list` is **not read-only**: in an empty config directory it
  created `.claude.json` and a backup.
* A plugin version with build metadata (`0.7.0+mcp.1`) passes `claude plugin
  validate`.

**Not verified**: the VS Code extension's own UI, JetBrains and the Desktop
app's Code tab (they run the same CLI and load user-scope plugins, but were
not driven); Windows (the helper is a `sh` script run by the shell Claude Code
uses there, Git Bash; quoting a Windows path is untested); directory
accounts' installs (they read the same folder in place by design); a session
that started while the app was closed reconnecting by itself (it does not, in
`-p`; interactive `/mcp` reconnect was not tried).

**Decided in Phase 0**: a hand-rolled handler over axum rather than the
`rmcp` crate — a few hundred lines, no new dependency, and it reuses the
`ClientContext`, the guards and the error envelope; tools-only, JSON
answers (and, since v0.25.0, a stream for a call that takes long, above).
