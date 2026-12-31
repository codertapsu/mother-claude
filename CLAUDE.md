# Mother Claude — AI coding guidance

> This file is auto-loaded by Claude Code. Read it before making changes.

## What this is

**Mother Claude** is a Tauri v2 (Rust) + Angular desktop app that monitors and
controls every local Claude Code session/agent/service from one dashboard, and
serves that *same* dashboard over the LAN (default `0.0.0.0:6725`, TLS on
private addresses) and, when the user turns it on, to a tunnel through a
loopback-only port (default `6726`), so it can be driven from a phone. Four
layers:

1. **Rust core** (`src-tauri/src/claude/`) — an adapter over `~/.claude` plus
   session control.
2. **Embedded axum server** (`src-tauri/src/server/`) — REST + WebSocket on the
   Tokio runtime. **All** dashboard data flows through here.
3. **Angular SPA** (`src/`) — desktop webview *and* phone browser, one code path.
4. **Claude HTTP bridge** (`src-tauri/src/bridge/` + `sidecar/src/bridge-host.ts`)
   — a programmatic HTTP API over Claude on this machine (conversations, turns,
   SSE, tool approvals, images) plus a direct Messages API path. Mounted at `/v1`
   on the main server and on its own loopback port (default `5612`).
   **It does not listen until started** from the HTTP API page
   (`bridge::control`, `/api/bridge/*`) — or at launch, for a server the user
   chose to *Start when Mother Claude opens* (desktop only, its last start's
   defaults, closed to tunnels; `autostart` in `api-servers.json`); until then
   the routes that drive Claude answer `503 bridge_not_started` while
   discovery stays open. Every API server also speaks **the Claude API** —
   `/v1/messages`, `count_tokens`, `models` — answered by Claude Code, so a
   client of `api.anthropic.com` changes only its base URL
   (`bridge::claude_api`, [docs/CLAUDE-API.md](docs/CLAUDE-API.md)). Start-time
   choices are *defaults* — every request may override them — and one of them is
   which conversation an unaddressed `/chat` message joins.
   That is the **main** API server; the HTTP API page adds more
   (`bridge::servers`, saved in `<app data dir>/api-servers.json`, 0600), each
   with its own loopback port, defaults, active conversation, token policy and
   started gate, and reachable through the main ones at `/servers/<id>/` on the
   main API port and `/servers/<id>/v1` on the main app port with the target's
   rules. One with `accountOnly` runs **only** as its account
   (docs/ACCOUNTS.md §13.5). See [docs/BRIDGE.md](docs/BRIDGE.md).

**On a Linux server without a desktop** ([docs/SERVER.md](docs/SERVER.md))
the same server runs as `mother-claude-server` (`src-tauri/src/bin/`, only
with `--features server`, never in the app; it refuses to run off Linux,
where it would share the desktop's data folder): in a container
`scripts/server/` builds from a commit and deploys (the volume keeps its
data, the settings are `~/<name>/server.env` there, the one before kept for
`--rollback`), loopback only. Its operator signs Claude in over SSH
(`mother-claude-server login`) for a time they choose, 10 minutes to 365
days (`claude/accounts/headless.rs`, `server-sign-in.json`): a browser
sign-in, which Claude Code keeps, or a `claude setup-token` token, kept as
`SecretName::HeadlessToken` and given to the Default's children only while
its time lasts (`AccountRegistry::env`). At that time the server signs out
on its own — the token deleted, Claude Code's sign-in signed out — and lets
go of the processes that hold it (ready ones at once, each open conversation
once it is idle). The token stays valid at Anthropic for its year: the time
only bounds this server's use of it. Only that binary calls
`headless::enable`; the desktop never reads the record. Claude
Code's temporary files are in the volume with its data there
(`CLAUDE_CODE_TMPDIR`), and only that binary clears those of conversations
that are gone, once a day (`claude::temp::clear_orphans`).

## The one hard invariant: owned vs foreign sessions

Full two-way control (inject answers / approve permission prompts live) is only
reliable for sessions **Mother Claude launched itself** ("owned"). There is no
supported way to inject input into a *foreign* live session (started in another
terminal/editor and held by the Claude Code supervisor — its control socket uses
a rotating key and an undocumented protocol).

- **Owned sessions** → full control via the installed `claude -p` speaking the
  stream-json control protocol (Path B, the default; `claude/control.rs`):
  launched like VS Code does (`--permission-prompt-tool stdio`, always an
  explicit `--permission-mode`), `initialize` first, every CLI → host control
  request answered (`can_use_tool` becomes a pending item; unknown subtypes get
  `error: unsupported`), and interrupt / model / mode / effort / rename /
  stop-task / cancel-queued-message / send-now (`interrupt` with `send_now`)
  sent as control requests (CLI errors are a 422). A message sent while a
  turn runs is written at once; the CLI takes it into that turn at its next
  step (`command_lifecycle` "started" ends its wait, verified on CLI
  2.1.319), and Send now makes the turn take it immediately. Children get a scrubbed environment (`control::SCRUBBED_ENV`: the
  parent session's `CLAUDECODE`/`CLAUDE_CODE_*` identity and our token — not
  provider or auth variables), their account's part (`accounts::AccountEnv`,
  below) and `MOTHER_CLAUDE_OWNED=1`. Continuing a
  session another process holds **forks** it (`--resume --fork-session
  --session-id <new>`); never two writers on one transcript. An owned
  session **changes account in place**, never by a fork: closed to new
  messages, its process stopped and reaped first, its conversation moved
  into the other account's directory when that keeps its own (a move job,
  the pair's copy consent), then `--resume <id>` under the other account's
  environment with the settings it ran with and what its launch gave it for
  good, a team role's charter, tools and guard above all (`claude/switch.rs`,
  `SpawnOptions::lasting`: add there what a launch learns to give;
  docs/ACCOUNTS.md §15.1); a foreign session's process cannot change
  accounts (`409 session_not_owned`: *Continue on* forks it). Bypass
  permissions for one launched without `--allow-dangerously-skip-permissions`
  (the CLI refuses that live) restarts it the same way under its own
  account, with the flag (`switch::restart_for_bypass`: between turns, never
  while its background work runs, back as it was if the launch fails). A
  process an *earlier run* of Mother Claude started (an update or a crash
  left it running mid-turn or with background work; its pipes went with
  that run) is known by `MOTHER_CLAUDE_OWNED=1` or our plugin folder in its
  argv (`LaunchFlags::mother_claude`; on Windows the argv and that one
  variable are read through `sysinfo`), and offered as
  `ControlCaps::take_over`: *Continue here* stops its process tree and
  resumes the same session in place with its argv's model, effort and mode
  (`claude::takeover`, `POST /sessions/{id}/take-over`), the next message
  told what stopped. The Agent SDK
  sidecar (Path A) stays behind `MOTHER_CLAUDE_SIDECAR=1`. Background jobs are
  addressed by their SHORT job id only.
- **Foreign sessions** → monitoring (transcripts, pidfiles, hook events),
  lifecycle (`stop`/`respawn`/`rm`, short job id) and, through documented
  channels only:
  - the **Mother Claude plugin** (user scope, installed from the desktop via
    `claude plugin marketplace add` + `claude plugin install`; never by
    editing `~/.claude/settings.json` hooks). Its `mc-hook`/`mc-wake` scripts
    (`src-tauri/assets/claude-plugin/`, exec-form hooks, always exit 0; on
    Windows their `.ps1` twins, started by Windows PowerShell by full path,
    as Windows cannot start an sh script) feed
    `server/hooks.rs`: a held `PermissionRequest` races the session's own
    dialog (first answer wins), relays go out as PostToolUse/Stop
    `additionalContext` or wake an idle session (`asyncRewake`), interrupts
    land at the next tool boundary. Owned ids are ignored there;
  - **tmux** (`claude/tmux.rs`) for sessions running in a pane: argv-only
    `send-keys`, never while a dialog is open.
  What each session supports is `SessionSummary.control` (`claude/caps.rs`);
  the UI must stay honest about it. PTY-driving `claude attach` remains an
  experimental extra for **background (`--bg`) jobs only**, addressed by their
  short job id and gated as dangerous (`experimental` feature, default on;
  runtime opt-out `MOTHER_CLAUDE_FOREIGN_INJECTION=0`). It cannot reach VS
  Code, JetBrains, Desktop or terminal sessions: they are not supervisor-hosted
  and have no short id. The "CCR v1" transport is a status probe only. Never
  speak the cc-daemon control socket or `/tmp/cc-socks/*.sock` directly.
  Owned sessions remain the path to *reliable* control (model, effort, slash
  commands, images).
- **Limits of the hooks channel** (verified on CLI 2.1.282): no model, effort or
  slash-command changes (tmux or an owned fork only); the permission mode
  changes only together with an approval (`updatedPermissions` `setMode`);
  interrupts land at the next tool boundary (`continue:false`), never
  mid-generation; relayed messages reach the model as `additionalContext` or
  the `mc-wake` stderr and never show in the session's own UI; headless
  `claude -p`/SDK runs are never woken, and their `PermissionRequest` is held
  only briefly (`MOTHER_CLAUDE_HEADLESS_HOLD_SECS`, default 120) and only while
  a dashboard is connected; a `bypassPermissions` session raises almost no
  `PermissionRequest`s; sessions started before the install need
  `/reload-plugins`.

**Design the product around owning sessions.** Do not block on foreign injection.

## Teams of sessions

([docs/TEAMS.md](docs/TEAMS.md); `src-tauri/src/orchestration/`; how each
part was planned, what changed on the way and what was left for later:
[docs/PLAN-TEAMS.md](docs/PLAN-TEAMS.md), then
[-3](docs/PLAN-TEAMS-3.md) and [-4](docs/PLAN-TEAMS-4.md).)
A team is a workflow template applied to a project (its **home folder**: the
lead works there, and the board, the label and the outcome ids are keyed by
it), the other folders the template names (`Template.folders`, bound in
`Team.folders` to folders of this computer or — `TeamFolder::machine` — of a
paired one), an account (a role may run
under its own, `Team::account_of`: its environment, admission, model and
budget; a role resumes a conversation only under the account that ran it,
`RoleSlot.account`) and per-role overrides: a lead writes task packets on the home project's board, role
sessions do them, each in its role's folder (`Team::folder_of`; the
scheduler counts it there, `Team::project_of`). A folder is in one team at a
time and a team's folders on one computer never overlap (`409
folder_in_team`, `422 folder_overlap`); a role whose optional folder was
left out never starts and gets no task. **What you choose for a role in a team holds** (its
model, its effort: `overrides` as it starts, or an edit since;
`Team::chosen_for`, `TaskFacts::role_choice`; its permission mode, also one
switched on its session's own page, whose list says so first: `forRole`,
`roster::keep_mode`, never *Plan*): only what you choose for one
task ranks above it, and the routing policy chooses what you left open — a
template's own model and effort are defaults, asked only where the policy
says nothing. Never let a rule replace such a choice, or a page show one
that would not hold: the start sheet says what each role would really run
with (`POST /api/teams/models`, `router::would_choose`). **A start may bring
the template changed for that team alone** (`adapted`,
`routes::template_of`: `ManageData`, checked as a save; the saved one is
never written; *Change more for this team…*). **A running team changes** through
`orchestration::roster` (roles added, changed, removed; its settings —
`ManageData`, the dangerous right where a start would need it, the editor
then its starter): a role takes another model or effort at once
(`launcher::tune_role`; one that is starting as soon as it runs,
`catch_up`), any other change at its next start, told its whole
charter (`RoleSlot.charter_changed`), and moves or goes only while nothing
of it runs or waits (`409 role_busy`); an edit and a start share one lock
(`Teams::edit`, `Teams::claim_start`); each edit keeps the settings it
replaced (`roster::history`, `<app data dir>/teams/<team>/revisions/`, the
last 20), and going back is the same edits, refused as any are. A role the lead asks for
(`team_propose_role`, `orchestration::requests`) joins through that same
edit only once the user grants it — at once where the team lets its lead
add one (`approvals.roles`) — a state on the team (`Team.role_requests`,
three open at most), never a card, and never asked with a mode without
permission prompts, another computer, an account or a budget. **What
needs you** (`orchestration::needs`: `TeamView.needs`, `GET
/api/teams/needs`) is computed from the board's and the team's own states
at each read, never stored; a stopped team needs nothing. A need still
waiting after the time the user chose (`scheduler.json`
`needsReminderMinutes`: 60, 0 never, `ManageData`) gets one more push,
to its first push's setting (`launcher::remind_needs`,
`needs::Reminders`: once a need, kept while Mother Claude runs; none
that had waited that long before its first look). **Whose move
it is** (`orchestration::moves`) is computed the same way: for each open
goal and task, who acts next (the lead, a role, the user, Mother Claude)
and since when; `team_status` gives the caller its own (`yourMoves`).
**A role that stops without a result** (`launcher::nudge_quiet`): a
worker that sits quiet (`teams::quiet`: between turns, nothing in the
background, no pause, no card open — never a foreign session, and a role
elsewhere only when its computer says so, `RemoteStatus::quiet`; nor one
that waits for an answer it asked for in the background, up to an hour,
`sessions::later::Asks::waits`) holding
a task that waits for nothing is asked for its result once a round
(`Task.result_asked_at`); quiet as long again, the task waits for the
lead's decision (`Board::no_result`, `need: decision`). A quiet lead is
reminded of each of its own moves once; one that has none is stopped as an
idle role is, whoever still works, and its next move starts it again
(`RoleSlot.rests`; so does one whose session ended by itself, never one a
person stopped until its stopped team is resumed). The lead is handed the tasks
of its own role as any role is (`tick`), and does them with what it plans with.
Whose answer a role waits for (`session_ask`, in a call too) shows on its card
(`RoleView::awaits`, `Asks::awaited`; a role elsewhere says it with its status).
**A task its role sets aside**
(`board::aside`, `task_update` `later`, `WaitKind::Later`: 5 minutes to 7
days, with a note) waits for something outside of the team: the role keeps it
and takes no other — unless it says that it can (`takeNext`, `Wait::take_next`:
five at most, never a role in a checkout of its own, where the next task would
land on top of this one; its word stays with the task, `Task::takes_next`; what
its session uses counts for one of them at a time, `board::at_others`) —, nobody is asked or reminded, its session may stop as
idle, and at its time (`tick::look_again_due`) or at `now` (the holder's, the
lead's, the user's) it goes back to the role with the note, in the same
conversation (`Task.look`). `forUser` says what the user does elsewhere
meanwhile: a need (`NeedKind::Outside`) in the role's words, told once, with
nothing to answer, whose *Done* is that `now`; it stands (`Task.told_user`)
until they or the role say it is done, never lost because a role left it out.
**A stalled team**
(`needs::stall`, `NeedKind::Stalled`): a role quiet 20 minutes with
moves of its own still waiting after their reminder, or silent 30 in a
turn (`teams::silent_since`: its stream's last work, never while a card
or a pause holds it; elsewhere as long as its computer says, `silentMs`,
a span), told to the phone once (`launcher::note_stall`,
`PushKind::RoleStalled`). **A question nobody answers**
(`orchestration::unanswered`): what Claude Code asks a role that runs
without permission prompts all the same (its safety check: an `rm` such as
`rm -rf "$DIR"/*`) waits `scheduler.json` `unansweredMinutes` (10, 0 as
long as it takes, `ManageData`; `PendingItem.declinesAt`), then the role
hears no with Claude Code's reason and goes on — never a question, a plan,
what Mother Claude asks itself, or a card of a role with prompts; it hears yes
at once where its user never wants to be asked (`Team.unasked`, *Never ask* in
"Permissions"). **What somebody writes on a board is kept whole or refused**
(`board::fits`: by its name, its length and the most it may be, which the
tools' schemas name as `maxLength`), a list with too many items too: never
cut one without a word. What Mother Claude files itself (`Actor::System`,
`Actor::Led`) is never refused; only its own quotes, in a packet or a notice,
are shortened, with a "…" and what reads the whole, and what a role acts on is
quoted whole. A board on an older computer still cuts: `host::cut_there`
refuses it here. **An answer of a tool that
changes a task or a goal is short** (`Task::row`, `mcp::goal_in`, and what
comes next): never the whole again, which only `task_get` and a goal read by
its id give. **A task's acceptance criteria are answered
one by one** (`task_done` `acceptance`: passed, failed, blocked, notRun,
the finisher's claim): `done` needs each passed, but only from a finisher
whose conversation was told (`charter::knows_acceptance`, its slot's
revision; elsewhere only once its computer lists `teamBoard3`) — never a
rule a running role has not heard.
**A first version soon** (`Team::quick`, `quick` at the start or `PUT
/api/teams/{id}/quick`, `ManageData`): no task goes through a review stage
(`ReviewRule::quick`), the goal's final review through all of them, nobody
works above `QUICK_EFFORT` (`TaskFacts::effort_cap`; an effort you chose for a
task or a role wins), and each role is told what to leave for later (`Charter::pace`; a
change is told at once, `charter::pace_told`). **A role's running session
takes the model and effort chosen for its next task** (`launcher::tune`,
before the packet; elsewhere through its message route), never over what a
person set in it (`OwnedLive::by_hand`; a model they chose for one task wins
for that task), and the board keeps what it runs with. **Where a goal's time went** (`orchestration::timing`, in the
retrospective) is computed at each read from its tasks' histories, with the
longest row of tasks that build on one another; the lead hears of a row of
five as it writes it (`timing::row_note`).
**A paused team** (`orchestration::pause`, `Team.paused`) starts, hands out, idles
out and writes to nothing (thread messages and notices wait, `409
team_paused`); its owned sessions here are paused by hand at their safe
moments (`usage_guard::pause_session`, `409 confirm_pause` with each
role's preview), the others told to stop between steps; going on resumes
only the pauses it made, and stopping the team ends it. A whole application
pauses, goes on and stops at once (`pause::pause_all`, `TeamPause::whole`:
a team paused by itself stays so). **Routines**
(`orchestration::routines`, `Team.routines`) file a task on a team's board
on the scheduled prompts' times (`schedule::Repeat`), as Mother Claude
(`Actor::System`), the next time kept before the task is filed; a stopped
or paused team files nothing, and a missed time is filed within the
scheduled prompts' grace or recorded as missed. Each keeps its last 20
runs (`Routine.history`), read with what their tasks cost at each request
(`GET …/routines/{r}/history`, `reports::tasks`); a template may come with
routines (`Template.routines`: five at most, each repeating, each read
alone), and a start keeps only the ones its starter chose (`routines`,
their places in the template) as the team's own — its copy of the
template keeps none. **A team's activity**
(`orchestration::activity`) is read at each request, never stored: its
board's histories and progress notes, its thread and the audit's `team.*`
lines that name it (a guard's refusal by file name, never its path);
**cost per goal** (`reports::goals`) joins the scheduler's outcomes with
the board's goals at that read, never a field of the scheduler contract;
**how a goal went** (`orchestration::retro`, `GET
…/goals/{goal}/retrospective`) is computed the same way, from its tasks'
verdicts, histories and gate runs: a role is flagged only on a record
clearly worse than the rest of its team's (five reviewed tasks or more,
its lowest likely send-back rate above their highest).
**The lead's suggestions** at a goal's close (`team_goal` `suggestions`,
`Goal.suggestions`: a line for a role's charter, the review rounds, a
stage, a check; five at most) are checked against the team's template as
given (`orchestration::suggestions`, a check's command as the gate's) and
wait on the goal: they change the team only once the user applies one
(`POST …/suggestions/{s}/apply`, `ManageData`: their own roster edit on
the team as it is then, with its checks — `409 confirm_command` for a
check — and with `alsoTemplate` a new version of their template; the
audit keeps the text's SHA-256), and their kinds cannot name a permission
mode, a computer, an account, a budget, or a role's paths or tools.
**A template has sixteen roles at most** (`templates::MAX_ROLES`; the agent
definitions a role elsewhere is sent are the first twelve's, 256 KiB,
`launcher::agents_elsewhere`), and roles of one are **added to another** in the
editor (*Add from a template…*, `pages/teams/template-combine.ts`): the page's
alone, saved as any change. **The built-ins** (`templates/builtins.rs`, the
larger ones in `builtins/`) have no warning, a worked example each and pinned
charters (`tests/fixtures/charters/`, `UPDATE_CHARTERS=1`); they post, send and
publish nothing, and name no product of anybody's.
**A template from a file** (`core/template-file.ts`) is shown whole before
it is saved, the computers and accounts it names left out; it starts
nothing. **A template a session proposes** (`team_template_propose`, any
session's and never a team tool; `orchestration::proposals`) is checked
as a save would check it, every problem answered; one that passes waits
in `<app data dir>/workflows/.proposed/` (ten at most, seven days, three
an hour per session, its computers and accounts left out) until the user
saves it through that same import sheet (`POST /api/team-templates
{template, proposal}`) or dismisses it (`ManageData`): no card, nothing
started, and nothing else reads it.
**A team may work for one other team** (`orchestration::links`,
`Team.led_by {team, plans, owns}`, kept by the team that works and nowhere
else; one level only, `409 team_is_led`): in a copy of its project or a
repository of its own. The guard holds every role of it, the lead too, to
the globs it `owns` in its home folder besides the role's own paths — on a
paired computer that computer does (the capability `teamOwns`). A task of
the leading team may be for a team (`Task.team`, held as `WaitKind::Team`
all the time: no role of the leading team takes it): it becomes one goal on
that team's board (`Goal.from`), the application's newest code put into its
copy first (`code::share_commit`, `refs/mother-claude/app`). `links::tick`
moves them, one board at a time and by what both say now, never by what
happened: every step may be taken again. That goal's plan and questions are
the leading lead's to answer (`links::answer`, `Actor::Leading`, `team_goal
{team, id}`), or the user's once that lead passes them on (`Goal.for_user`)
or the link says so (`plans: user`); never its own lead's. Nor does it wait
for the user's last verdict there (`ReviewRule.leading`): theirs is the one
on the whole application. **Its work is
handed over** once that goal is done there, once for each time it ends
(`ForTeam.taken_at`): from a copy the approved commit comes here as a branch
(`mother-claude/<team>-<task>`, `links::land`; never one somebody has
checked out or committed on) and goes through the leading team's own checks, stages and
merge as a worker's finished task (`Board::handed_over`); from a repository
of its own nothing comes: the leading lead's verdict is the last stage of
that goal's final review there (`Reviewer::Leading`, `task_review {team,
goal}`). What is asked for opens the goal again (`Board::handed_back`),
nothing on that team's own board does (`Goal::with_leader`), and
its lead closes it again only after new work or with a ruling. Mother Claude
only moves refs of its own between the two repositories: the leading lead
merges. A template may name the teams an application needs (`Template.teams`),
and a lead may ask for one (`team_propose_team`, `links::requests`): a state
on the team (`Team.team_requests`), never asked with a folder, a computer, an
account, a budget or a mode without permission prompts, and granted only by
the user starting it (`ledBy.request`). **What another team waits for ends
only once the person confirmed it** (`links::ends`, `409 confirm_links` with `links`): a stop, a removal, a
cancelled task or goal. While the leading team is stopped, what waits for its
lead is the user's (`links::led_now`); once a team is gone, the tasks that
wait for it fail, the goals it was given are cancelled (`links::leave`) and
the teams it led are teams of their own (`links::settle_gone`, at each
pass). **A whole application is read at once**
(`orchestration::application`, `GET /api/teams/{id}/application`): computed
from its boards, one at a time, at each read, never stored. **A change to
the files its teams share** (`Template.shared`, globs) on the leading team's
branch is told to each team with an open goal once (`links::shared`, read
with git, `Goal.from.shared`), and a hand-over made without it comes with a
concern that says so: a fact, never a refusal.
**Only owned sessions are scheduled** — started, woken, idle-stopped and
resumed (`--resume`, a fork when another process holds the transcript) by
`orchestration::launcher`, which asks `router::choose` for the model and
`capacity::admit` (with every running role session) whether it may start; a
foreign session that takes a role is guarded and told about its tasks
through the hooks relay, never started or stopped. Never a second process for
one: a role waits while its session still works in a process an earlier run of
Mother Claude left (`runner::left_over`), and while a switch or a restart holds
it. **An owned session that
takes a role is restarted as the role's session, never hooked up live**
(`orchestration::take`: a role session's name, charter, tools, settings and
guard are fixed at spawn): refused before anything stops (the role's
`capacity::admit` too, `409 role_waits`; a role with a worktree, another
folder or account, a turn or background work running), then closed, stopped
and resumed by `launcher::launch` (`--resume <id>`, the charter in its first
message, `charter::taken`); it counts only once Claude Code took that
message (`owned::took_first_message`), else the session runs again as it
ran (`switch::resume_as_it_ran`), the role's slot is as it was and what the
message carried of the thread waits again. From its close to its resume it
is held as a switch holds a session (`switch::Restarting`, `409
session_restarting`: no message, continue, switch or pause; the bypass
restart too). Either kind of session claims the role as a start does
(`RoleRuntime::starting`: never two sessions for one role; meanwhile the
thread holds what is written to the role, a stop waits for it and the team
cannot be removed, `409 role_starting`), and the tasks the role's earlier
session held go back to the board (`take::release_earlier`). Templates, teams and
boards live in the app data dir (`workflows/`, `teams.json`, `boards/`, 0600,
atomic), never in a project or a config directory; a template keeps the
versions its saves replaced (`workflows/.history/<id>/`, the last 20,
`orchestration::revisions`), and bringing one back saves it as the newest; worktrees are Claude
Code's own (`-w <role>`, `<project>/.claude/worktrees/<role>`). The only
folders our code makes for a team are a **new project's** and a **copy of
a project** (a team that shares an application works in its own), on the
desktop's request only and never inside a config directory or the data
folder: `POST /api/teams/projects` (`orchestration::projects`), an empty
git repository with one empty commit (`machines::code::init_repository`);
`POST /api/teams/copies` (`orchestration::copies`), a local clone of one
branch without a remote (`machines::code::make_copy`), refused rather than
made in part (submodules, missing Git LFS files) and remembered in `<app
data dir>/copies.json`, which nothing else writes: a copy counts as its
project (`copies::counts_as`: permissions, the daily budget, the default
account, trust, its checkout on another computer). The
**ownership guard** denies a role session's write outside its path globs
(Mac and Windows paths alike) with the reason, and audits it: for owned
sessions through the `PreToolUse` callback registered in `initialize`
(asked in every permission mode) and `can_use_tool`, for foreign ones in the
plugin's `PreToolUse` decide path. In a copy of its own (`Rule.own_copy`) a
role may also change and delete what git ignores there (`guard::but_leftovers`,
its own runs' output; never what `sensitive_path` or `secret_file` names, nor
through a link, nor a read-only role); every role what a run brought to its
project (`guard::brought`). Never register a `WorktreeCreate` or
`WorktreeRemove` hook in the plugin: it would replace Claude Code's worktrees
for every session. Role sessions never get `--agent` (it replaces the system
prompt); their `--settings` carry `crossSessionInbound: accept` and
`worktree.baseRef: head` (Claude Code's own default starts a new worktree at
the remote's default branch, without the team's work) and nothing
else, and their `--allowedTools` names the team tools exactly
(`mcp__plugin_mother-claude_mc__task_create,…`), never the server (that
would allow the browser tools too). Every end of a task goes to
`metrics::record_outcome`. **A task starts from the team's newest code**:
for a role in a worktree of its own here its packet opens with the git
commands that bring the worktree there (`work::begin_of`,
`code::bring_up`, `Task.start`: a fast-forward, a merge under its own
unmerged work, or a reset with what was not taken kept on
`mother-claude/kept/<role>-<task>`; a review at the commit it is of) — run
by the role, never by us, and its `task_done` is refused without that code
(`behind`). **Exactly those commands need no card**
(`guard::owned_start_command`, in the guard's `PreToolUse` callback,
`code::may_run`): to the letter, in the foreground, in the role's own
worktree, each in its turn and only while it drops nothing — never a
changed, chained or later one — and with the repository's hooks off, since
a worker may change what they run. **A role's stopped session goes on as that role** whoever goes on with it
(`launcher::wake`: its page, `session_send`, a scheduled prompt, a pause that
ends, *Continue here*): never `owned::continue_as`, which knows no team and
gives it neither its mode nor the team's tools, charter or guard. **A task's diff** (`task_diff`,
`orchestration::work`) runs between commits Mother Claude read itself —
the code the task starts from and its role's checkout at its
`task_done` (a worker commits its own worktree first), or what a role
elsewhere brought back (`Task.work`); a role in place on a paired
computer is read there and its diff too (`host::diff`, `POST
/peer/teams/roles/{binding}/diff`, `run` and `control`) — through
`machines::code::range_diff`: `--no-ext-diff --no-textconv`, the
repository's filters off for a status, and a path a session asks for
matched literally after `--`; never a ref, an id or an option a session
wrote. What a role leaves uncommitted in a folder it shares here is kept as a
commit of ours at each task's start and end (`machines::code::keep`, its own
files alone: `work::Its`), and its diff shows those files, whatever others
commit there meanwhile; the lead commits what it accepts (`charter::beside`).
At each `task_done` Mother Claude reads that range's summary itself, before
the board takes the finish (`work::changed_of`, `TaskReport.changed`: files,
lines, names, and the ones the packet's `files` do not match by the guard's
matcher) — for the lead and the
reviewer, never a refusal. **A task handed out alone** (`Task.packet_only`,
the lead's or the user's to say) is for a role that is to come to it cold: its
packet and its `task_get` leave out the goal and what it builds on. **A task's
deliverables** (`Task.deliverables`,
at most 10 paths in its role's checkout) are checked then too
(`work::delivered_of`, `TaskReport.delivered`): in the commit the board
records where the role commits its work (its own worktree here, work
brought back from elsewhere), else each file as it is in its folder,
links resolved inside it and its SHA-256 kept — on the role's computer
for one in place (`POST /peer/teams/roles/{binding}/deliverables`, `run`
and `control`, listed `teamDeliverables`); `done` is refused while one is
missing, empty, unchanged or no file, and one not checked never refuses.
One is read from its task (`orchestration::deliverables`, `GET
/api/teams/{id}/tasks/{task}/deliverables/{n}`) by the path the board kept,
only once that check found it: the object it recorded, else the file as it
is now (`changedSince` by its SHA-256; read on its computer for a role in
place, `…/deliverable`) — UTF-8 text or a PNG, JPEG, GIF or WebP told by
its first bytes; a film or a recording (`media::plays`) is played, and any
other file, a web page too, only saved; one Git LFS keeps is read where LFS has
it. Never a secret's name (`upload::secret_file`), also behind a link, or a file
in a config directory or our data folder.
The desktop alone has one shown in the file manager, whatever it is
(`deliverables::place_of`, `…/deliverables/{n}/reveal`), and nothing opens it.
**What a page plays or saves goes by a ticket** (`server::media`, `mct_…`,
`GET /api/media`): a player sends no token, so `…/deliverables/{n}/open` gives
an address for that one file, bound to the device, the way it asked and the
file as it was, for an hour after its last use and twelve at most, in memory
and in the query only (never logged). A commit's file is taken out of the
repository for it, one on another computer brought here in parts once somebody
asks (`teamDeliverableBytes`), both on the shelf (`<app data>/shown/`, a day;
4 GB each). A large file is hashed beside whoever asks (`code::hash_within`). The
desktop's *Save as…* of one is the `save_media` invoke, which takes that
address, never a path.
**Review stages** (`Template.review`) are the
board's, never a prompt's (one with `paths` takes only a task whose change
touches them, or one Mother Claude could not read: `ReviewRule::stages_with`;
one with `finalOnly` takes none; a goal's final review is in every stage, but a
`finalOnly` one that names task classes only where the goal has finished work
of those: `Stage::takes_goal`, `Board::final_stages`): at a role's or a kind's
stage Mother Claude opens a review task (class `review`, `Task.review_of`) that is never
handed to or claimed by the role that did the work (`board::may_take`; a
stage that would be is the lead's); the verdict is `task_review` (the user's `POST
/api/teams/{id}/tasks/{task}/review`), a send-back returns the task to its
role with the findings and resumes it at that stage — after the template's
rounds (`Review.max_rounds`) in a new session of the role, never its
conversation resumed (`ReviewState::fresh`), then only on the lead's ruling
(`needs_ruling`) — a role whose task is in review takes only reviews, or,
in a worktree of its own here (`work::goes_on`), a task that builds on none
of its work in review and was written since its lead heard that a task names
all it builds on (`RoleSlot.ahead_since`), two in review at most
(`board::REVIEWS_AHEAD`), one sent back after the task at hand —, and
with stages the lead accepts only at its own last stage. **Each task is a
line of its own** (`orchestration::lines`, pure: a board and git, with a
test that plays random sequences on real repositories: run its
`many_sequences` after a change there): who merges a task by its commit gets
that task and what was accepted before it, or hears what else comes along
(`Work.along`); one whose work holds what nobody accepted (`Start.apart`) is
refused at its `task_done` with the commands that take that out. **A gate Mother
Claude runs** (`integration.gateRunner: auto`, `orchestration::gate`) —
the template's gate and its checks (`integration.checks`,
`Template::checks`: each for a folder, some task classes and, with
`paths`, the files a task changed — run when Mother Claude cannot tell
from its read, `Changed::touches`) — is code
nobody approves at each run: starting or resuming such a team needs the
dangerous right and those very commands confirmed (`409 confirm_command`
until `acceptCommand` is the SHA-256 of their list, of the gate's command
alone when it is the only one, kept as `Team::gate_sha256`; nothing else
runs), and a command `pending::sensitive_command` flags never runs. A run
takes the checks for its task's folder and class, in turn, only in a
worker's own worktree on this computer (else the lead runs them), one run
at a time, between its `task_done` and the review, and stops at the first
that does not pass (`Board::gate_ended`: a pass
is the only verified evidence; a failure sends the task back with the
output, a round of its review). **A check may name a paired computer**
(`Check.machine`: a name, an id, `os:windows`; which one is settled at the
start, `orchestration::computers`, `Team::check_machines`): it is confirmed
*with* that computer (`Team::commands_sha256`: an older build then reads
commands nobody confirmed) and runs there under its `run` grant for this
one, never a command either side flags, without a card
(`orchestration::gate::there`, over `machines::work`'s routes, in a work
folder of the team's own there at the commit under test). A run then has a
lane for each computer (`GateRun::split`, `Board::step_ended`), one command
at a time on each. Only the command passes or fails: a computer that is off
or refuses is a step that waits (`GateStep.waits`), never a failure and
never a pass; only the user may go on without it (`gate::go_on_without`),
which is no pass either, and stays on the goal. Such a team has the work its roles on other computers brought
back checked too, here in `<app data>/gates/<team>/tasks`. A session never
names the computer of a check (a suggestion's is refused, a proposal's left
out), and never reaches such a run (`RunRecord.check`). A check marked `whole` runs on a goal's
whole change instead, in the same lane, once its work has ended and
before its final review's task opens (`GoalReview.gate`,
`Board::whole_ended`): in `<app data>/gates/<team>/whole`, a detached
worktree of the home repository at the team's branch
(`code::reset_work_tree`: the user's checkout never touched, the files
git ignores kept, unregistered when the team goes); a pass opens the
review, a failure asks the lead for fix tasks (the user's alone to
overrule), a
cancel lets the review go on without it. It may bring back files its
command made, such as an installer (`Check.artifacts`, confirmed with the
command; `gate::packages`, `Goal.packages`): only what that run made, never
through a link or one whose name usually holds a secret, 10 files and 1 GiB
at most, copied and hashed into `<app data>/gates/<team>/files` and handed
out as a download or shown in the file manager — never opened or run.
**An application of several repositories is put together first**
(`LedBy.mount`, `links::whole`, `code::compose`): the version of each mini-app
the leading lead accepted at its folder, as one commit in a bare repository of
Mother Claude's own (`<app data>/gates/<team>/app.git`) that borrows the
others' objects and writes nothing to them; the run keeps what it was made of
(`GateRun.together`).
**Who approves
a goal's plan** (`Template.approvals`: the lead, or the user) is the
team's own setting and a state on the board (`Goal.asked_at`), never an
approval card — and so are **the lead's questions on a goal**
(`Goal.questions`, `team_goal` `ask`; answered by `POST
…/goals/{goal}/questions/{q}`, the lead's ask of a plan waiting for
them) and **a goal's final review** (`Goal.review`,
`Board::open_final_review`, `review_goal`): once its work has ended
Mother Claude opens it on the whole change (the goal's base to the
team's branch) in the template's stages, the user's last with
`approvals.finish`, a role that did the goal's work never reviewing it
(`board::may_take`; one that is read-only made none of it); its changes are
fix tasks the lead writes, asked again a ruling. **A verdict names the commit
it read and an approval the plan it saw** (`VerdictDraft.head`, the `head`
`task_diff` gives; `planRev`, computed at each read while a goal plans,
`Board::shown_goal`): once the work or the team's branch moved on, or the plan
changed, it is refused (`409 work_moved`, `409 plan_changed`); one that names
neither is taken as before. Then the **finish step** (`integration.finish`) is the
lead's own Bash calls, never ours: a merge Mother Claude checks with
`code::contains` against the commit the review approved
(`delegation::goal_rule`, `GoalRule::merged`) before the lead's done is
accepted, a pull request kept as named (`Goal.finish`) with where the
lead's push left the team's branch, read here only
(`code::pushed_tip`: its remote-tracking branch, never the network;
`GoalRule::pushed`, `Finished::pushed`). A task waits for
its goal's plan, for the goals its goal comes after (`Goal.after`, the
goal's base read once they are done, never at its approval) and for the
tasks it depends on — done, and their work in the team's code
(`Task.wait`, `dependsOn`; `Board::settle` keeps it in line and
nobody clears it by hand). **A finished task's work is followed into the
team's code** (`Task.merge`, `orchestration::merged`): work on a branch of
its own (a worktree here, what a role elsewhere brought back) waits for
the lead's merge, found by its commit in the team's branch
(`code::held_by`, never from what a session says) or said by the lead or
the user (`task_update merged`: a squash, which git cannot tell); until
then what depends on it, the checks on the whole change, the final review
and the goal's close wait — and only for what ended since the board
follows merges (`Board::merges_since`), in a team whose lead merges
(`Team::merges`). A worker's `task_create` is a proposal that
waits until the lead or the user accepts it (unblocks it); each wait is
written as `blocked` too, which an older build honours: never a new task
status. **Roles write to each other through Mother Claude**
(`team_send`, `delegation::message`; the user through `POST
/api/teams/{id}/messages`): a message goes into the team's thread
(`orchestration::thread`: `<app data dir>/threads/<team id>.json`, 0600,
atomic, gone with the team) and to each role's session by the paths the
board's notices take, its first line `[Mother Claude · message]` saying who
wrote it (a `[Mother Claude` inside a message is opened up, so a role's
text never passes for Mother Claude's or the user's). No card inside a
team: being in it is the consent. The lead's and the user's messages start
a stopped role and anybody's start the lead; a paused session's wait with
it and never end the pause. A role that runs without permission prompts
takes a message only from a sender with the dangerous right — a role's is
its team's starter's (`Team::starter`) — when it is sent **and at every
later delivery** (the thread keeps `Message::restricted`; deliveries carry
the right as the composer's do, `owned::send_as`,
`hooks::enqueue_relay_for`). The audit keeps the text's SHA-256, never the
text. **The leads of one application write to each other the same way**
(`delegation::between`, `to: "<team>/lead"`), and nobody else across teams:
the message waits in the thread of the team it is for, under that team's
rules with the right of the writer's team's starter, and stays in the
writer's thread too. **A team may ask sessions the user already has**
(`orchestration::sources`, `Team.sources`, eight at most; named at the start
or with `PUT /api/teams/{id}/sources`, `ManageData`): naming one is the
consent for its roles to read it and ask it (`approve::team_may_ask`:
`session_read` and `session_ask` alone, no card, also between Claude and
ChatGPT, which the start says) — not while permissions are paused, never
what its tools did (`include_tools`), not one a limit's pause holds
(`session_paused`: a question would end it), and one
without permission prompts only when whoever named it has the dangerous
right (`Source.ungated`). It is never started, stopped, paused or given a
task by the team, and is never a member. A change keeps the ones that stay
as they were named. A role on another computer hears
of those on its lead's computer and on its own, never a third's
(`sources::for_computer`), and of a change at once (`lead::tell_sources`).
**Tools of other apps** (`orchestration::outside`; the user's MCP servers):
the template names the ones its roles use (`Template.outsideTools`, exact
`mcp__<server>__<tool>` names, never ours, 40 at most), which allows none;
whoever starts the team says which run without a card
(`Team.allowed_tools`, `allowTools`, later `PUT /api/teams/{id}/tools`: the
dangerous right to let one more, or to name more roles for one that does).
Each call is decided as it is made (`outside::verdict`), never handed over at a
launch: at the one door (`pending::team_tools`), and where the mode asks nobody
(`dontAsk`, `auto`) in the guard's `PreToolUse` callback, whose *ask* has a
person asked in any mode (`outside::says`; verified on CLI 2.1.358) — never
while permissions are paused, nor for a call that names a place Mother Claude
guards (`danger::names_guarded`: nobody knows what another app's tool does with
it). On another computer only with its `dangerous` grant, as it is at that call;
ChatGPT's roles never. Whether the account
has the server is read from Claude Code's settings and said before the start. **Where a role runs** when nobody named its
computer (`Team::open_to`: it says what one must have, or its team spreads,
`Team.spread`, at the start or `PUT /api/teams/{id}/spread`; new teams as
`scheduler.json` `spreadTeams` says, off by default; turning it on for a
running team needs the dangerous right) is chosen once, as it
first starts (`launcher::place`, `RoleSlot.placed`: why), and it stays there:
never the lead, never a role whose folder is on a computer or that was kept
here (`RoleDef.stays`), and ChatGPT's go where ChatGPT is. One the chosen
computer turns down goes to the next in the same start
(`place::turned_down`, not asked again for a minute); it is tied to none it
never worked on. Only room is looked for elsewhere: a budget, a plan's or a
project's limit makes it wait here (`capacity::consider`, `slot_bound`). The
loop starts roles elsewhere beside its pass (`tick::tick_beside`: a start that
only waits never wakes it), and a task held by a session that is no role's any
more goes back to the board (`tick::release_orphans`). `Team::runs_elsewhere` is true of one only once it was
given a computer, so ask `open_to` for what may be. A role may name another
computer (`machine`: a
paired computer's name or id, `os:windows|macos|linux`; never the lead):
the launcher starts it there through the peer link
(`machines::work::roles::lead`), that computer admits it with its own
`capacity::admit` and runs it as an owned session with a local role's
options in a worktree of its own at the team's newest commit, set there
before every task, also while its session runs (never `-w`;
`lead::renew`, `host::code`, the capability `teamFreshCode`: between turns
only, the session closed to messages meanwhile, work of a task it lost
given back first); its
team tools reach the lead's board only through the binding the lead minted
(`check_binding`: id, computer, team, role, secret, current session); it
counts where it runs (`RunningWorker::for_machine`), never twice; its
`task_done` brings its work back as `mother-claude/<computer>/<team>/
<role>-<task>`, forward only, which the task records (`Task::remote`): a
branch for each task, so its worktree there moves on once the lead has the
last result, merged or not (`host::transfer::may_move`; a lead from before
v0.22.0 kept one branch for the role, which must hold it first). **A role
whose folder is on a paired computer works there in place**
(`roles::InPlace`; the capability `teamRolesInPlace`, listed — never
`versions::may_have` — when the team starts and at each start, else `409
update_needed`): an owned session of that computer in the folder itself,
`-w <role>` when the role uses a worktree (Claude Code's own) and the
team's other folders there as `--add-dir`; no code travels either way, and
its `task_done` only tells the board where its work stands there
(`RemoteWork::in_place`: folder, branch, commit, uncommitted — never
`result.branch`, never a ref here). That computer decides at prepare, begin
and start (`host::check_place`): its `run` **and** `control` grants for the
lead's computer (saved grants are normalized — running needs driving — and
it checks both all the same), the folder as a session start by somebody not
at its desktop finds it (`owned::launch_cwd`: there, and trusted there), a
repository's top for a worktree role, in no team of its own and no other
team's role (`409 folder_in_team`, both ways: `host::in_place_in`).
Stopping and removing such a role never touch the folder or the worktree,
and no git of ours runs in it but reads: where a task's work starts and
ends, and its diff (`host::diff`). Its record there
is `role-in-place.json` (`RECORD_IN_PLACE`), never `role.json`, the only one
a Mother Claude from before this mode reads: that one would take the folder
such a record names for a worktree of its own, to reset and to delete. **Team
messages cross on the same link** (the capability `teamMessages`,
`roles::MESSAGES`), the thread staying on the lead's computer: that role's
`team_send` is one of its board calls (the binding), its right the team's
starter's **and** the lead's computer's `dangerous` grant for the computer
it runs on (`RemoteCall::may_dangerous`); what is written to it goes to its
session there with the sender's right (`lead::team_message`, `X-MC-Acting`),
and that computer weighs it against what the session runs in *now* (`403
dangerous_blocked`) and holds it while a pause does (`409 role_paused`) —
each hop its grant, so nobody writes into a session without permission
prompts on a computer that has not given the lead's its `dangerous` grant.
Its status tells the lead's computer both (`RemoteStatus::unprompted`,
`paused`), so what waits for it is not sent in vain. A role on a computer
that does not list the capability keeps the board-only charter
(`FIRST_CHARTER_REV`: it hears of `team_send` at its first resume after
that computer's update) and is not written to.

## Data sources (adapter contains all version drift)

Everything lives under `CLAUDE_CONFIG_DIR` or `~/.claude`. Keep all reads in
`src-tauri/src/claude/` so schema churn is contained to one place. Make every
deserialized field tolerant (`#[serde(default)]`, capture unknowns) — these are
undocumented research-preview internals.

| Source | Path / command | Gives |
|---|---|---|
| **Live roster** | `~/.claude/sessions/<pid>.json` (**never** the `*.key` files beside them), in every account's directory | `pid, sessionId, cwd, kind, entrypoint, status (busy/idle/waiting), waitingFor, tmux, jobId, procStart, …` — `claude/live.rs` |
| Background jobs | `~/.claude/jobs/<short>/state.json` (keyed by the **short** job id, not the session uuid), in every account's directory | short id (`daemonShort`), `sessionId`, state (`working/blocked/done/failed/stopped`), detail — also for stopped jobs with no process |
| Background lifecycle | `claude stop\|respawn\|rm <short>`, `claude logs <short>` | lifecycle; the terminal view (rendered with `vt100`) |
| Daemon health | `claude daemon status` | pid, version, uptime (`/api/daemon`, `/api/services`) |
| **Transcripts (all surfaces)** | `~/.claude/projects/<encoded-cwd>/<id>.jsonl`, in every account's directory | append-only NDJSON, tailable — indexed incrementally by `claude/index.rs` (checkpoints `index-cache.json` and `index-cache-<acc_…>.json` in the app data dir); found by session id, since the cwd can drift; an id in two directories is the most recently written copy |
| Subagents | `projects/<enc>/<id>/subagents/agent-<aid>.{jsonl,meta.json}` | per-agent transcripts (written per block, so live), type, parent tool use |
| Workflows | `projects/<enc>/<id>/subagents/workflows/<run>/journal.jsonl`, `workflows/<run>.json` | running (`started` − `result`) / finished workflow agents |
| Background task output | owned sessions: `get_task_output` (the CLI's own 8 KiB tail, Monitor tasks too); else `<tmp>/claude-<uid>/<enc>/<id>/tasks/<task>.output` | shell output tail (read on demand, 16 KB) |
| A conversation's temporary files | `<tmp>/claude-<uid>/<project>/<id>/`, on Windows `%TEMP%\claude\<hash of the project>\<id>\`; elsewhere with `CLAUDE_CODE_TMPDIR` | a copy of every picture it was sent (`images/`), its tasks' output, its scratchpad; loose files named after it beside the projects (`cache-break-state-<id>.json`: hashes). Claude Code cleans up only files there that are a week old, never with the transcript, and nothing at all from processes without user settings (an API server's, `--setting-sources` empty; so its 30-day transcript clean-up): a delete takes them along (`claude/temp.rs`, found by the id; nowhere in tests unless they name a folder) |
| MCP inventory | `~/.claude.json` `mcpServers` | configured MCP servers (`env`/`headers` values redacted before serving) |
| Trusted folders | `~/.claude.json` `projects[<dir>].hasTrustDialogAccepted` | where non-desktop callers may spawn/continue |
| Claude sign-in | `claude auth status --json` | account, checked at startup (`claude/auth.rs`) |
| Worktrees | `<project>/.claude/worktrees/<name>` | per-session isolated edits |
| tmux panes | pidfile `tmux` (`session:@win.%pane`) + `tmux list-panes -a` on the default socket, then `${TMUX_TMPDIR:-/tmp}/tmux-<uid>/*` | the pane to type into / capture (`claude/tmux.rs`) |
| Live events | **Hooks plugin** (`mc-hook` → `POST /hooks/event`, `mc-wake` → `POST /hooks/wait?pid=`), installed via `claude plugin …` (per directory account: run with its `CLAUDE_CONFIG_DIR`), status from `claude plugin list --json`; `mc-hook` sends the SHA-256 of a session's `CLAUDE_CODE_OAUTH_TOKEN` (`X-MC-Token-Sha256`) so a token account's session is recognised | tool, prompt, permission, subagent, compaction, notification, stop and session events; held approvals; relays and wake-ups (`server/hooks.rs`, `claude/hooks.rs`) |
| Session settings | transcript `perTurnEffort ?? effort` and `message.usage.speed`; `ultra_effort_enter`/`ultra_effort_exit` attachments; hook `effort.level`; launch argv (`--effort`, `--max-thinking-tokens`, `--thinking`, inline `--settings`); settings `alwaysThinkingEnabled`; owned sessions: `get_settings.applied` | effort, ultracode, thinking and fast mode, each with its source (`claude/summaries.rs` `derive_settings`, `claude/live.rs` `LaunchFlags`) |
| Wakeups and cron jobs | main-chain `ScheduleWakeup` results (`scheduledFor`, `stopped`), `CronCreate`/`CronDelete`/`CronList` results (`id`, `humanSchedule`, `recurring`, `nextFireAt`, `jobs`), `system`/`scheduled_task_fire` records and a fire prompt's `wakeupSource` | what will wake a session between turns (`claude/index/agg.rs` scheduler notes, `Aggregates::schedule`) |
| Accounts | `<app data dir>/accounts.json` (ours, 0600), secrets in the Keychain (`dev.motherclaude.desktop`), `<app data dir>/account-sessions.json` (0600, token accounts' sessions only) | the Default, directory and token accounts, defaults per project, copy consent, backup settings and the storages besides the backup folder, which token account a session ran under (`claude/accounts.rs`, `claude/secrets.rs`, `claude/backup/storage.rs`) |
| Plan usage | owned streams' `rate_limit_event` (`unifiedWindows`: 0–1 fraction, epoch seconds); `get_usage {skip_behaviors:true}` through an owned session or a short-lived helper `claude -p` in `<app data dir>/usage-helper`; fallback `~/.claude.json` `cachedUsageUtilization` (≤ 1 h, same account, the account id compared in-process only) | 5-hour and weekly windows, reset times, extra usage (`claude/usage.rs`, `/api/usage*`, `planUsage` frame) |
| Models an account can choose | `initialize`'s `models` (`value`, `resolvedModel`, `displayName`, `supportedEffortLevels`, `overflow` for older ones; verified on CLI 2.1.358): the plan-usage helper is asked (`initialize` only, outside of any project) when a form needs them and the last list is over 6 h old or somebody else's; an owned session's start names them too, shortened by its folder's `availableModels`, so it serves only until the helper answered, and for an account on another provider or an API key, whose settings the helper does not load | the model dropdowns, `/v1/models` (`claude/model_list.rs`, `GET /api/defaults?account=`, `mc-model-select`): never a list of ours, never a text field. ChatGPT's are Codex's `model/list` (`chatgpt/models.rs`) |
| Folder pairs | a backup set's encrypted index (`folderPairs`, `machines`), cached in `<app data dir>/backup-pairs.json` (0600) | the folder a session another machine started maps to here: where pull and restore place it, and the cwd the session list shows and continues it in (`claude/backup/pairs.rs`, `claude/paths.rs` `view_cwd`, docs/BACKUP.md "Folder pairs") |

Key facts: `<encoded-cwd>` = absolute path with every non-alphanumeric char → `-`
(per UTF-16 unit; past 200 characters cut and given a hash, as the CLI does:
`paths::project_dir_name`).
The *same* `projects` store is written by CLI, VS Code/JetBrains, and Claude
Desktop — reading it captures all surfaces for free. Transcript `tool_use`/
`tool_result` are content blocks inside `message.content`, **not** top-level event
types. Token usage is in `message.usage` (de-duplicate by `message.id`, keep the
last record). Tail with a byte offset, split on `\n`, buffer the trailing partial
line; lines can be tens of MB, so never read a whole file. A main transcript
flushes each API message only when it completes (no live token stream for
foreign sessions); subagent files are written per block. A message Claude took in
the middle of a turn has no `user` record: an `attachment` `queued_command`
(`commandMode: prompt`) is all there is of it. Each assistant record carries its
message's `stop_reason`: `end_turn` marks a turn's last words
(`UiEvent::ends_turn`; Codex says `phase: final_answer`). The next turn may begin
without a record that shows (a wakeup, another session's note, the notice of a
task that ended before: 5 % of them here). When Claude Code goes on with a
conversation that was cut off in the middle of a turn, it writes `No response
requested.` first, as Claude's (`<synthetic>`): never an answer. Transcripts are pruned
after 30 days. Our code deletes one only when the user deletes it
(docs/ACCOUNTS.md §14.3), into an undo copy unless they chose otherwise, and
shows one in Finder or File Explorer only for the desktop, by the index's path.
`~/.claude/daemon/roster.json` and `daemon.log` exist but nothing reads
them; `history.jsonl` (prompt history, by project) is read only by a move or
copy between accounts and by backups.

The roster no longer spawns `claude agents --json` (its shape drifts and it is
slow): pidfiles give status and liveness is `kill(pid, 0)` (on Windows an
`OpenProcess` handle not yet signalled) plus the process start time (`ps -o
lstart=`, darwin). Status and activity are derived by
`claude/activity.rs` from the pidfile, the owned control stream, hook events
and the transcript tail; summaries are built by `claude/summaries.rs` and
published as WebSocket diffs by `server/monitor.rs`. Every id from a request is
validated with `claude::ids` and files are found through the index, never built
from request input.

**Sessions a restart stopped** (`claude::restarts`, `<app data
dir>/restarts.json`, 0600, atomic, read entry by entry, written only on a
change): the monitor remembers what runs (`restarts::note_cycle`, each
cycle); its first look after a start marks what the previous run left —
when the boot time moved, every session that ran then (or stopped in the
two minutes before it last wrote: a shutdown ends terminals first), when
only Mother Claude restarted, only its own (owned, or left over by an
earlier run) — and a left-over process that ends while it runs is marked
at once. Never the HTTP API's conversations, a running team's role
sessions, sessions in our data folder or living on another computer.
`SessionSummary::restart` keeps one in the active list (*Stopped by a
restart*) until it runs again or is dismissed (`DELETE
/api/sessions/{id}/restart`, a peer's `control`; `DELETE /api/restarts`) —
or, only when the person chose days (`PUT /api/restarts {keepDays}`,
`ManageData`, 1–365; none by default), until they are up. Its *Continue*
is the session's own continue with the model, effort and mode it ran with
(a mode without prompts only where the device may).

Claude Code writes `idle` the moment a turn ends, whatever still runs, so
"idle" alone does not mean done. Between turns a live session is
`background` while background work it started runs (background agents,
workflow runs, shells, monitors — `agents.rs`; activity `background`) or a
`/loop` wakeup or session cron job will wake it (activity `scheduled`, with
`resumesAt`), and only then `idle` (`activity::between_turns`). As verified
on CLI 2.1.314: one wakeup is pending at a time (a newer `ScheduleWakeup`
supersedes it, `stop: true` cancels it) and its fire can come early or late,
so it counts until five minutes past `scheduledFor`; cron jobs live in the
process (one-shots delete themselves after their run, recurring ones expire
after 7 days); a new process resuming the session revives its `CronCreate`
jobs and a wakeup still ahead, never one that fell due while nothing ran.
`background` is not done (the push "finished" waits for idle; fleet, usage
and backup count it as active) and takes input like an idle session; a turn's
end knows it at once from the last refresh (`ActivityTracker::between`) and,
for owned sessions, the stream's own `task_*` reports.

Ultracode of a session we don't own is in its transcript and, at most, its
launch argv (`--effort ultracode`, an inline `--settings '{"ultracode":…}'`);
hooks and pidfiles never carry it. On each regular human prompt Claude Code
writes `ultra_effort_enter` (`full` when it turned on or the last marker is
gone, e.g. after an auto-compaction; `sparse` about every 10 messages while it
stays on) or `ultra_effort_exit` when it turned off, and nothing otherwise. So a
regular prompt *without* a marker confirms the last state, and the value is as
of the last message (`claude/index/agg.rs` `UltraReplay`; don't reduce it to
"last marker wins" or "no marker means unknown"). Task notifications, relays,
`/loop` and cron fires never get a marker, so they confirm nothing. A restart
turns ultracode off (VS Code doesn't switch it back on), so for a live process
started after the last message it is unknown (`restarted`, the earlier value
only a hint) unless its argv says. Thinking is never reported back either:
owned sessions show what we set, others their launch flags or
`alwaysThinkingEnabled`.

Claude's own Anthropic sign-in is read via `claude auth status --json` in
`claude/auth.rs` and checked once at startup (`state.refresh_claude_auth`), so a
signed-out account is one line in the banner rather than every turn returning the
string "Not logged in · Please run /login".

**Signing in** (`claude/accounts/signin.rs`, docs/ACCOUNTS.md §15.2–15.3)
runs `claude auth login` (the Default, a directory account) or `claude
setup-token` (a token account) in a **pseudo-terminal** — without one the CLI
decides it is headless, opens no browser and prints its link to nobody — with
`BROWSER=true`, so the CLI's own opener runs the `true` no-op. The link is read
from the screen (`accounts/capture.rs`) and **Mother Claude opens it**
(`claude/browser.rs`): only an `https` link to `claude.ai`, `claude.com` or
`anthropic.com` (or a subdomain) is ever taken, shown or opened, in the default
browser, Chrome or a private Chrome window (the one other link that module
opens is a web page's the person pressed in the window, `Link::pressed`). A
login opens the default browser on its own; a token sign-in never does (the
desktop asks first). The opener only records until `lib.rs` turns it on, so no
test ever opens a browser. One
sign-in runs at a time across all accounts, bound to its account from the start:
a token goes into that account's secret only. **Who signed in** is checked with
`claude auth status` (after a login and at every check): the registry keeps the
email's SHA-256 (`identitySha256`, never the email), and a sign-in as someone
else, or as another account's Claude account, is an `identityWarning` until the
user keeps it (`accounts/identity.rs`; nothing while only the Default exists).

**Set `CLAUDE_CONFIG_DIR` on a child only to a directory account's own
directory, never for the Default account.** Setting it breaks the CLI's
credential resolution *even when it points at the default `~/.claude`*: every
turn then answers "Not logged in · Please run /login". Default-account children
inherit it when the user set one themselves, which is the only case where an
override of the Default is wanted. The cause (verified on CLI 2.1.304): the CLI keeps
its sign-in in a macOS Keychain item named per config directory —
`Claude Code-credentials` when the variable is unset,
`Claude Code-credentials-<hash of the directory>` when it is set, the default
directory's own path included — so an explicit directory looks up an item that
only a sign-in made under that same variable would have created. The same
mechanism is what makes a second directory a second account (its own sign-in,
`.claude.json`, settings, projects and sessions); `CLAUDE_CODE_OAUTH_TOKEN` in
a child's environment selects an account without changing the directory.

**Accounts** ([docs/ACCOUNTS.md](docs/ACCOUNTS.md)) build on exactly that. The
registry is `<app data dir>/accounts.json` (`claude/accounts.rs`, written only
when the user changes it): the **Default** account (the directory resolved at
startup, never removable), **directory** accounts (their own config directory
and sign-in) and **token** accounts (a `claude setup-token` token used with the
Default's directory). Tokens and the backup passphrase live in the Keychain
(service `dev.motherclaude.desktop`; Windows Credential Manager on Windows,
taking over the `0600` files older builds kept; `0600` files under `<app
data dir>/secrets/` elsewhere, `claude/secrets.rs`) and never in the registry, a
log, a frame, an error, an audit line or a backup; the registry keeps a token's
SHA-256 only. Every child's environment is composed from its account
(`accounts::AccountEnv`, D5): the Default inherits ours unchanged; a directory
account gets `CLAUDE_CONFIG_DIR=<its dir>`, a token account
`CLAUDE_CODE_OAUTH_TOKEN`, and both lose `accounts::ACCOUNT_OVERRIDE_ENV` (the
inherited token, API key and provider switches). A token account whose token is
not on this machine fails with `account_token_missing`; it never falls back to
the Default sign-in.

## Scheduler: routing, admission control, budgets

[docs/ROUTING.md](docs/ROUTING.md). The teams side calls three functions —
`router::choose`, `capacity::admit`, `metrics::record_outcome` (their types
are a contract: never rename or remove; add only fields with serde defaults)
— and the scheduler side never launches, stops or messages a session.
Admission reads the account's 5-hour window (`claude::usage`), owned
sessions' `rate_limit_event`s and hooked `StopFailure`s on a rate limit,
memory from `sysinfo` (every 5 s, only the roster's pids), your cap (the
lead not counted), project caps and budgets, and says every reason in the
user's words; the last decision per (project, role) is kept for Teams ›
Capacity (`#/teams/capacity`). Teams share a computer's places: the leads
first, then the team that runs the fewest workers there, then the one that
has waited longest, a task's priority only inside its team; the loop asks
for every team's starts in that order (`capacity::asks_first`), and a
worker gives its place back to a team that waits for it
(`capacity::gives_back`: with nothing to do — which it has while its
finished work waits for a check, unless one runs in its worktree here —, or
between two tasks after 10 minutes; on another computer that computer says
so, `placeWanted`). Outcomes go to `outcomes.jsonl` and are
joined with the session's usage from its transcripts through the index
(`claude/index/window.rs`, a line at a time); every dollar is an estimate.
`scheduler.json` and `routing-policy.json` are ours (0600, read field by
field). Settings: the desktop or a paired device (`ManageData`; the Haiku
classifier and billing overrides desktop only); the policy: desktop only.
The optional Haiku classifier is off by default and goes through the
bridge's Messages API client (an API key).

**Pausing near a plan limit** (`claude::usage_guard`, Settings › Usage
limits, `/api/usage-guard*`, `{t:"usageGuard"}`): when an account's
`five_hour` or `seven_day` window (or a `seven_day_<model>` one, for the
sessions on that model) reaches the threshold (90 % by default, 50–99,
`ManageData`), its working sessions are interrupted through the same paths
as the Interrupt button (`routes::control::interrupt_session`; an owned
session's background agents and workflows get `stop_task`), what each was
doing is saved in `<app data>/usage-guard.json` (0600, atomic), and a timer
in Mother Claude fires the buffer (60 s) after the reset and sends each one a
resume message through `deliver_message` as the desktop (an owned session
that ended meanwhile is continued with it). Once per reset; *Resume now*
holds that window off until it resets; a message someone sends a paused
session (or a start or continue from Mother Claude) releases it; a session
*Scheduled to resume* is held and the turn its run starts is stopped at once
(also elsewhere: `watch_one`, woken by every session diff); an owned session
that starts a turn by itself while paused is stopped again; one two pauses
hold resumes with the last of them; held sessions show as *Paused until …*
(banner, card, session page);
the HTTP API's conversations are left alone (their client sends each turn);
`capacity::admit` waits while its account (or the model it would run on) is
paused. With the guard on, `claude::usage` reads while sessions work with no
dashboard open, and every minute near the threshold (never the helper while
reads are manual only).

**Pausing one session by hand** (`usage_guard::manual`, `routes::pause`:
`GET|POST /api/sessions/{id}/pause`, `POST /api/sessions/{id}/resume`,
`Authed` as the Interrupt button, a peer's `view`/`control`): a
`PauseKind::Manual` pause of one session, kept with the others in
`usage-guard.json` and taken at a **safe moment** (`manual::moment`): an
owned session between two steps (never while `running_tools` run; a tool
result pokes the guard), a foreign one through its hooks at its next tool
call, or between two steps through its tmux pane; *now* cuts the step off
and the resume says so. While a step, an answer it waits for or background
agents, workflows or shells run, the pause answers `409 confirm_pause` with
the preview until the person confirms; an owned session's background agents
and workflows finish or stop with it (`Background`). While it holds, every
turn that starts by itself is stopped and noted (elsewhere: one its hooks
saw nobody type, `hooks::typed_at`; a prompt typed there ends the pause),
its scheduled prompts wait (`WaitReason::Held`) and other sessions'
`session_send`/`session_ask` are refused; its *Resume*, or the first
message someone sends it
(`note_message` puts the note before the text; a *Continue* of the ended
session with a message is one, `continue_as` prefixing it, while one
without leaves the pause holding it: `note_started`'s `message`), tells
Claude what stopped.
**Messages queued behind an owned session's turn** (a pause by hand when
it is asked, a limit's before its interrupt) are taken back
(`take_back_queued`: `cancel_async_message`) so the CLI starts no turn on
them — all or none, so their order holds (`may_hold`: one with images, a
restricted caller's, or past `HELD_BUDGET` with what is held already
leaves the queue as it is; the sheet's count agrees, `would_hold`) —
kept on the pause's entry (`PausedSession::messages`, saved; the view and
the summary carry only how many) and handed over after what stopped — by
the resume, ahead of the message that ends it (the pauses let go only
once it is in, `deliver_owned` with `mark_message` meanwhile, so one
refused — too long to carry them, `message_too_long`, a bad image, its
process gone — leaves them holding everything), as they were on *Don't
pause*, and on *Dismiss pause* (to a pause that still holds it, else at
once); put back when the interrupt fails.
`SessionSummary::paused` (`PausedSummary`: pausing, stopped, held, paused)
carries every pause that holds a session to its card and page, here and on
paired computers. A session's *Resume* takes it out of every pause that
holds it and leaves the account's other sessions paused (one that reaches
nothing puts it back as it was, with what is still to go and why:
`hold_again`, `Resumed::kept`); the banner's *Resume now* is the limit's
(`POST /api/usage-guard/resume {pause}`). **Nothing a resume cannot hand
over is dropped**: what the limit's resume, or the held messages of a
*Dismiss pause*, could not deliver stays with the session in a pause of
its own (`keep_unreached`: a `PauseKind::Manual` with `kept`, made by
Mother Claude, never blocking `capacity::admit`; a pause that holds the
session already takes it instead), with why (`PausedSummary::kept`,
`error`), until its *Resume* or a message; that pause's own *Dismiss*
drops its messages only when asked (`409 confirm_drop`, `?drop=true`).
Delivered means Claude Code took it: `ControlRegistry::spawn` fails (the
process stopped, its stderr in the error) when the first message cannot
be written, and a continue that carries what a pause held — and the
guard's own continue — counts only once the CLI starts on it
(`owned::took_first_message`: `system/init` comes only once a message
starts a turn, never on `initialize` alone, verified on CLI 2.1.336;
still starting after 8 s counts as taken).

## Scheduled prompts

`claude::schedule` (`schedule/cron.rs`, `server/routes/schedules.rs`, Help ›
Messages and control › Schedule a prompt): a prompt Mother Claude sends a
session at a time — once, every day, on chosen days of the week, or by a
five-field cron expression (our own parser, the computer's local time) —
with its own timer: no model, no tokens. The computer the session runs on
keeps it in `<app data>/schedules.json` (0600, atomic, read entry by entry;
another computer's session is scheduled there through its proxy, `view` to
read, `control` to change). Each one goes out through
`routes::control::deliver_message` with the right of whoever last changed it
(`dangerous`), an ended session is continued with it (`owned::continue_as`; a
team role's as that role), and its next time is kept *before* it is sent, so a
crash never sends it twice. Nothing goes on with a session by itself (this
timer, the usage guard, the teams' loop) before the monitor has read the
sessions once since the start (`Inner::sessions_read`): until then it knows
none and would take each for gone. A busy turn gets up to an hour; a pause
holds it until the session is resumed (`WaitReason::Paused` near a limit,
`Held` by hand), and a role that cannot start now until it can (`Team`); a time
missed while nothing ran still goes within a day (once) or 15 minutes
(repeating), else it is recorded as missed. A miss or a failure the timer
meets is a notice on its session. Audits keep the prompt's SHA-256, never
its text; `{t:"schedules", session}` and `SessionSummary::scheduled` (the
chip on its card and page) tell the clients. **Sessions › Scheduled**
(`#/scheduled`) lists every one, here (`GET /api/schedules`, each with its
session's `sessionName` and `projectName`) and on paired computers (through
their proxy, `view`), each changed on the computer that keeps it.

## Architecture rules (enforced)

- **All data for both desktop and mobile flows through the axum server, never
  Tauri `invoke`.** Tauri `invoke` is allowed only for desktop-only OS concerns
  (e.g. opening System Settings for Full Disk Access, the folder picker, the
  Save dialog: `save_file`, or `save_media` for a file of any size by its
  ticket, writes only where the person
  chose, never into a config directory or our data folder, `user_file`; the
  web page of a link the person pressed: `open_link`, since the window opens no
  second one and drops every `target="_blank"` silently —
  `core/external-links.service.ts` hands them over, so write outside links
  that way). Dashboard data: HTTP/WS.
- **Who is asking is decided once per request.** Every listener's router is
  built with its `Ingress` (`server::context`); a middleware builds a
  `ClientContext {ingress, effective_ingress, peer, client_ip, local,
  on_machine, principal}`. `on_machine` (machine-local) = loopback listener +
  loopback peer + exactly one loopback `Host` + no proxy/tunnel header; `local`
  adds a local-or-absent `Origin`. Tunnels connect from 127.0.0.1, so never use
  the raw TCP peer. **Authorize by principal, not by location**: `local` only
  decides whether the desktop / local-script tokens and `?token=` are accepted;
  `ctx.may_dangerous()` is true for `Principal::Desktop`, a device holding the
  grant for its effective ingress (`allowDangerous` on the LAN,
  `allowDangerousInternet` elsewhere), or an anonymous *local* caller on the
  bridge port. Use the guard extractors in `server::auth` (`Authed`,
  `DesktopOnly` for admin routes, `ManageData` for the data, backup and
  account-default routes a paired phone may use — never the local-script token
  — `DangerousOk`, `HookOnly`, `SidecarOnly`), and call `ctx.note_dangerous(..)`
  when a device passes a dangerous check you made by hand (audit + desktop
  notice); a `ManageData` handler names what a device did with
  `auth::note_device_action`.
- **The desktop token is per launch and in memory** (`server_info` invoke only).
  The on-disk `script-token` file is `Principal::LocalScript`: local only,
  data and control routes, never admin routes; dangerous actions only on the
  bridge's loopback port, like a tokenless local caller there. The legacy
  `token` file is deleted at startup and its value never accepted. Phones pair for
  `mcd_` device tokens (`server::pairing`, `server::devices`); internet
  pairings need the desktop to type the phone's 4 digits. Internet access is a
  separate loopback listener (`server::remote`, default 6726) behind a tunnel;
  LAN TLS binds private addresses only, with a name-constrained local CA
  (`server::tls`, `server::listeners`).
- **The bridge is a second consumer of the same server, not a second server.**
  `bridge::router` nests into the same axum app and reuses the same
  `ClientContext`, the dangerous-action policy and the pending store
  (`crate::pending`) — a bridge tool approval shows up as a dashboard card and
  either surface may answer it. Its extra listener binds **loopback only** and
  is **tokenless and origin-open by default** for machine-local requests
  (`ctx.on_machine`), so local tools and other websites on this machine can call
  it without setup; a tunnelled request needs a token, the tokenless mode turns
  off while a detected tunnel points at the port, and the LAN-reachable `/v1`
  mount always needs a token. The one exception is the operator's explicit
  opt-in, the *Open to tunnels* switch on the HTTP API page
  (`openToTunnels` on `POST /api/bridge/start`, desktop principal only to
  turn on; `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN=never` is its starting position;
  `bridge::TokenPolicy::Never`, the running run's policy in
  `BridgeState::token_policy`): no token on the loopback port from anywhere,
  tunnels included, while a tunnel pointing at the port makes every tokenless
  request non-`local` (a raw TCP tunnel looks like this machine) — so the
  dangerous right stays with token holders, and `/v1` is untouched. Dangerous actions (`bypassPermissions`, transcript
  deletion, starting a sign-in flow, approving a dangerous tool call or attaching
  a standing permission grant to an approval, thread options that run code
  nobody approves, turns into a conversation whose approvals are off) need the
  dangerous right — for an anonymous bridge caller that means `local` (no
  foreign `Origin`).
  **Several API servers hold all of this port by port.** Every bridge route
  serves the server its `Mount` names (`bridge::servers`): its own port, or a
  `/servers/<id>` prefix on the main API port (its token policy) or on the main
  app port (a token always). The request's `MountPolicy` carries that server's
  token policy, defaults and started gate, and whether a detected tunnel points
  at the port the request *arrived on* (`RemoteState::port_exposed`) — a tunnel
  to one server's port never turns another port's tokenless mode off. *Open to
  tunnels* is chosen at each start and never saved. An `accountOnly` server
  must never show another account's conversation, operation, event or runtime
  request (`404`, as if it did not exist) nor run as another account (`403
  account_not_served`): a route that names one goes through
  `MountPolicy::require_thread` / `check_asked` / `serves`. With only the main
  server (and only the Default account) every answer stays byte-for-byte what
  it was: `servers`, a thread's `server` and the bridge's `server` object are
  left out.
  **The Claude API** (`bridge::claude_api`, docs/CLAUDE-API.md) is a third
  consumer of the same routes and rules. Its conversations are **bare**
  bridge sessions (the client's system prompt, `tools: []`, no settings,
  hooks, plugins or MCP servers but the client's own tools, which never
  raise a card) and belong to their HTTP client: nothing else adds a turn
  to one (`bridge::send_message` refuses, caps `claude_api`). A request
  finds its conversation by the fingerprints of the history it sends, or
  names it (`x-conversation-id`; `latest`: its folder's last one with the
  same settings); other settings fork it. What it claims and opens is
  finished in a task of its own (`routes::take`): a handler is dropped with
  its connection, and a conversation claimed then stayed so, its process
  open, until a restart. A new one may start in a Claude
  Code process kept ready for its settings (`claude_api::spares`, the SDK's
  `prewarm()`: waiting in `<app data>/api-spares`, at most
  `MOTHER_CLAUDE_API_SPARES`, 2; a client folder named in
  `MOTHER_CLAUDE_API_KEEP_READY` keeps one of its own, outside that limit
  and never idle-closed, its settings in `api-keep-ready.json`, 0600).
  **Each API server has a room of its
  own**: its ready processes and its 8 open conversations
  (`routes::MAX_OPEN`; `MOTHER_CLAUDE_API_MAX_OPEN` lowers it), so one
  server's clients never take or close
  another's. Grouped by `X-Client-Id`, the
  header is the application's own folder path inside the Clients' folder
  (`app/device/day`, `store::client_path`: safe parts, six deep, never
  outside it). An `x-api-key`
  or bearer a client sends is never used, logged, stored or forwarded (a
  hash prefix may tell clients apart). **Access** (`bridge::claude_api::
  access`, docs/CLAUDE-API.md "Access"): each server's reach (`access`:
  this computer, `lan`, `all` — every address, public ones, and tunnels;
  opened from the desktop only) and an optional **key** given at its start
  (blank: no authentication; set: every request carries it, `x-api-key` or
  a bearer, from this computer too). The key lives in the secret store
  (`SecretName::ApiServerKey`), never in a file of ours (`keyHint` only); a
  start that cannot read it back fails rather than start open; it is a
  credential for that server alone — `server::auth` leaves it to the API
  servers, never a principal, never the dangerous right. Without a key,
  beyond this computer only the tool-less Claude API answers; the rest needs
  the key or *Open to tunnels*. Clients'
  folders (`apiDataDir`, else `<app data>/claude-api`; a new one is the
  desktop's or the dangerous right's) are never inside a config directory;
  deleting a client's transcripts goes through the data delete (dangerous,
  undo). A client's own `DELETE /v1/conversations/{id}` only forgets one —
  unless the server was started with `deleteFiles` (off by default, turned on
  with the dangerous right; `MOTHER_CLAUDE_API_DELETE_FILES=1` for one its
  environment starts): then its files go for good, no undo
  (`claude_api::purge` → `transfer::erase`, in place), and so do those of one
  that never answered, also when Mother Claude stopped before it. That takes
  the server's key itself (never just "it has one") or `may_dangerous()`,
  else `403`; a conversation goes by the server it was held on. The ids still
  to go are kept in `api-deletions.json` from before the client hears of it.
  **A look that finds nothing is no proof**: a process that ends writes the
  whole transcript again (verified on CLI 2.1.354), one closed within its
  first second has no pidfile yet, and a directory that cannot be read is not
  one without it (`transfer::find_transcripts`, never `transcripts_of`): an id
  leaves the list only after a minute of finding nothing. One somebody went on
  with (its lines' `entrypoint`) stays, and *Continue* on a client's
  conversation is always a fork. With only the main server, `GET /api/bridge`
  stays as it was:
  `autostart` and `savedDefaults` appear only while it is on.
  Whether a tool call is dangerous is decided server-side for every channel
  (`pending::classify_dangerous`: writes to `.claude/`, any account's config
  directory (the app's registry publishes them, `accounts::
  publish_config_dirs`), Codex's settings (`.codex/`), `.mcp.json`, shell
  startup files, git hooks, launch agents, our data dir but the folder the
  session itself works in there, …; a path is what the disk makes of it,
  `danger::as_read`, a link where it leads, `paths::leads_to`; a worktree's
  folder, `.claude/worktrees/<name>`, is a project's, for a file and in a
  command alike, but its own `.claude/`, `.mcp.json` and `.git` link; a
  command may name one, or a long output Claude Code saved for its session
  (`tool-results/`, never the conversation itself: it says in which mode the
  session goes on), only when that is all it says of those folders and no
  path of it may lead out again, `danger::without_own_files`, `leads_out`:
  after a change there, compare it with real shells); a channel's own flag can
  only raise it.
- Single broadcast bus (`tokio::sync::broadcast`) fans events to webview + all
  WS clients. Backpressure-aware.
- TLS + token auth are **mandatory** whenever the bind address is non-loopback
  — with one exception the desktop opts into per API server: **an API server
  reachable beyond this computer** (`access: lan|all`, docs/CLAUDE-API.md
  "Access"): its port on the private addresses or on every address, plain
  HTTP, ingress `ApiNetwork` (never local, no Mother Claude token read, never
  another server's `/servers/<id>/`). Without the server's key only the
  Claude API's routes answer there (tool-less conversations), and a client's
  conversations need the key; with it, the server's routes. Keep it that
  narrow.
  Dangerous actions are desktop-only by default; a device gets them only through
  a per-device grant set from the desktop (LAN and internet separately).
- **Never write under `~/.claude` (or any account's config directory) from our
  code.** Changes there happen only through Claude Code itself on an explicit
  user action: `claude plugin install/uninstall` from the desktop, a standing
  grant the user chose, a transcript purge through the SDK. Tests and scripts
  must never run the plugin installer against the real config. Our own code
  writes into a config directory in exactly seven explicit user actions
  (docs/ACCOUNTS.md D4, docs/PLAN-MACHINES.md §5.8): creating a new
  directory account's empty directory (mode 0700, `DesktopOnly`),
  **move/copy** of sessions or projects between directory accounts and
  **copying customizations** (`CLAUDE.md`, settings, skills, agents,
  commands, output styles, keybindings, the user-scope MCP servers, prompt
  history; `claude/transfer.rs`, `claude/transfer/custom.rs`), **restore**
  from a backup, **pull** from a backup set
  (`claude/backup.rs`; with a folder pair, into the project folder it maps
  a session to, moving one an earlier pull placed under the other machine's
  path — kept for undo; a force pull or restore replaces the copy here,
  also kept for undo), **deleting** conversations and projects
  (`claude/transfer/delete.rs`, docs/ACCOUNTS.md §14.3), **landing a
  session moved from another computer** (below) and **changing a skill for
  every session** (`claude/skills.rs`, docs/SKILLS.md: added, edited, moved
  or removed under `skills/<name>/` alone, the dangerous right, its own undo
  copy; never a shared file, so beside live sessions). Move/copy, restore, pull
  and deleting are the desktop's or a paired device's (`ManageData`,
  docs/ACCOUNTS.md §13.9):
  carrying a folder's trust and copying the settings or MCP servers need the
  dangerous right, deleting always does (a dry run too), and the desktop is
  told what a device did. *Continue on* (a copy) and switching a session's
  account (a move) also move or copy one conversation, for any
  authenticated caller, but only between two accounts the desktop gave copy
  consent (docs/ACCOUNTS.md §11.2, §15.1). **Landing a session moved from
  another computer** (`machines::moves`, docs/PLAN-MACHINES.md §5.8) writes
  as a pull does, through the same code (`claude/backup/session_pack.rs`),
  when the person moving it asked for it and this computer gave the source
  its `move` grant; carrying the folder's trust needs the dangerous right,
  as the pull's does. A move from a copy and *Continue here from the copy*
  land the copy this computer keeps in its data dir (`machines::copies`)
  the same way; keeping that copy current never writes a config
  directory. Each of them refuses to write a shared
  file (`.claude.json`, `history.jsonl`, a file it replaces) while a live
  process uses that directory (a pidfile with a living pid in its `sessions/`,
  or a `.claude.json.lock` younger than 10 s) — only adding new files runs
  alongside; first copies what it will change to
  `<app data dir>/undo/<timestamp>/`; writes atomically (temp + rename, a new
  file never over another); and writes an audit line. A delete writes no
  shared file at all (never `history.jsonl` or `.claude.json`), so it runs
  alongside too; it skips a conversation that runs, checked right before and
  after its files move, renames what it takes into the undo directory, and
  keeps that copy unless the user chose `undo: false`; with the last copy of a
  conversation go its temporary files. Nothing writes to a config directory in the
  background, ever — but what the clients of an API server with `deleteFiles`
  delete (the desktop's standing choice, above). One exception runs without a user action:
  the plan-usage helper (`claude/usage.rs`), a short-lived `claude -p` that gets
  `initialize` and `get_usage` and never a message. It runs while a dashboard is
  connected (or for a Refresh) when no owned session can answer, and, asked
  `initialize` alone, when a form or an API server's `/v1/models` needs an
  account's models that nobody named lately (`claude::model_list`); while it
  runs Claude Code writes its pidfile under `~/.claude/sessions` (removed on
  exit) and refreshes its own caches in `~/.claude.json`. Our code still writes
  nothing there. On a headless server one more: at the time its operator
  chose when signing it in, `claude auth logout` (Claude Code signing itself
  out, `accounts::headless`) — their choice, made at the sign-in.

## Permissions (docs/PERMISSIONS.md)

What Claude may do without asking: rules the user saves by answering a card
with *Allow for…* (`remember` on respond), each a kind (a tool family, a
run on another computer, a task there, talking to other sessions), a place (one session, one
project folder, the whole computer) and optional patterns (command
prefixes at a word boundary, file globs relative to the session's folder,
sites) — `src-tauri/src/pending/rules.rs`. Invariants:

- **One door.** `pending::raise` asks `Rules::covering` before it shows a
  card, for every channel (owned, hooks, bridge, sidecar); runs and tasks
  ask before they raise theirs. A covered request is an *allow* whose
  resolution names the rule (`ResolverKind::Permission`) — no card, no
  push. A channel that would not hold a request nobody sees asks
  `pending::would_be_allowed` first.
- **Never a dangerous item** — but talking to a session that runs without
  permission prompts, which only a permission for talking to sessions that
  says so covers (`Rule::ungated`, saved with the dangerous right, in any
  place; what goes between Claude and ChatGPT needs `Rule::crossing` the same
  way), and *Never ask* (next) — never a question, plan or elicitation, never
  while paused; the browser keeps its own standing grants. A command
  pattern never covers a command with a shell metacharacter, and may not
  start with a shell (`bash`, `env`, `sudo`, …) or name an interpreter
  alone.
- **Never ask** (`pending/unasked.rs`): what Claude Code itself still asks a
  session in `bypassPermissions` is answered yes at once where its user said so,
  always with the dangerous right: a team (`Team.unasked`, at the start or `PUT
  /api/teams/{id}/unasked`; a role elsewhere only while its computer gives this
  one its `dangerous` grant, `roles::unasked_now`), a session or a project from
  such a card (`remember.never`), or the computer (Settings › Bypass
  permissions; the last three are rules, `RuleKind::Unasked`). All its
  conditions stand in that file, and this is the only yes a dangerous request
  gets without a person: keep it that narrow. Only Claude Code's own safety check
  goes (`AskedBy::Check`; on CLI 2.1.358 an `rm` of the home or working folder, of
  one above, of what stands right behind `"$VAR"/`, of a command's output — nothing
  else, not a change of its settings), never what else asks (an *ask* rule, a hook, a
  tool that needs a person: its SDK asks hosts to respect a rule), nor a call whose
  words name Mother Claude's own data or a folder that holds it
  (`pending/own_data.rs`); the card then says why (`PendingItem::still_asks`).
  Audited as `permission.unasked`.
- **A project or the computer is a standing grant**: saving one, widening
  one and turning them back on need the dangerous right (`is_dangerous`
  on the answer; the routes check it); one for a session does not.
  Pausing and removing are `ManageData`, never the local-script token.
- **Mother Claude's own**: `<app data dir>/permissions.json` (0600,
  atomic, read entry by entry), never Claude Code's settings or anything
  under a config directory. Audits keep each pattern's SHA-256, never its
  text. Changes go out as `{t:"permissions"}`.

## Skills (docs/SKILLS.md)

`src-tauri/src/claude/skills.rs` and `skills/`. Invariants:

- **Three levels, one door.** A skill is one session's, a project's
  (`<project>/.claude/skills/<name>/`, at the repository's top as Claude Code
  reads it) or everywhere (`<config dir>/skills/<name>/`, per directory
  account). Every change goes through `skills::change`, one at a time, needs
  the **dangerous right** (never the local-script token; a paired computer
  with `control` and `dangerous`), is audited without a path or text, and can
  be undone for seven days (`skills::changes`: the steps written before they
  are taken; an undo never writes over or deletes anything).
- **Shown before it is added.** A source (files from the person's device, a
  zip, GitHub's archive of a public repository, a text written here) is read
  and held in memory (`skills::source::Shelf`); `POST /api/skills` writes
  exactly that. Nothing is unpacked to disk, no link followed, no git run, no
  other host asked. A plugin in a skill's place is refused.
- **One session's own skills are Mother Claude's**: a plugin folder named
  `session` in the data folder (`skills/sessions/<id>/`), given to every
  process of that session as a second `--plugin-dir`
  (`skills::live::starts` in `ControlRegistry::spawn`) and called
  `/session:<name>`. A fork gets a copy, a deleted conversation takes them
  along, a move takes them to a computer that gave its `dangerous` grant
  (`machines::moves::skills`, `own-skills.json` in its package) and puts them
  beside what is there. Never for a session that runs elsewhere, a client's of
  the HTTP API or ChatGPT's.
- **Loading** (verified on CLI 2.1.358): a running session gets its first one
  with `reload_plugins {add_plugins}`, only while nothing of it works, an
  agent behind the turn included (`keep_trying`: asked again after each turn
  until it has it), then `reload_skills` at any time; that request also makes
  the sessions Mother Claude runs read a project's or an account's changed
  skills (`reload_where`), as they do not watch those folders.
- **What a skill could do is read as Claude Code reads it** (`skills::text`:
  its own patterns for the front matter, `` !`…` `` and ` ```! `, its YAML
  reader's ways); a setting that cannot be read for sure is named (`unread`),
  never passed over. After a change there, compare the two:
  `scripts/skill-fronts.mjs`.
- Never touched: `skills/synced/` (claude.ai's), what a linked skill points
  to, a plugin's. Tests never use a real `~/.claude/skills`.

## Claude Code's plugins (docs/PLUGINS.md)

- **Three kinds, one search** (`plugins::search`): the marketplaces' plugins,
  and from Anthropic's public directory (`plugins::directory`: no account,
  held in memory, searched here; asked only once `lib.rs` called
  `enable_for_real()`) the connectors (remote MCP servers) and the desktop
  extensions (`.mcpb` programs made for the Claude app), which no marketplace
  lists.
- **A connector** (`plugins::connectors`) is added, removed and checked with
  `claude mcp add|remove|get`. Its address is the directory's, or fits the
  pattern the directory gives; an OAuth client's secret goes in the
  environment, never as an argument. What is configured is served as name and
  host only; a project's own is filed under its repository's top
  (`filed_under`). Its sign-in is `claude mcp login` in a terminal nobody sees
  (`plugins::signin`): Claude Code opens the page and keeps the sign-in.
- **A desktop extension** (`plugins::extensions`) becomes a plugin of our own
  marketplace, `<app data>/extensions` (`mother-claude-extensions`), which
  Claude Code runs in place. Its files come from the Claude app here, a GitHub
  release of the repository the directory names (held to GitHub's SHA-256) or
  a chosen file, are unpacked into a folder of their own and shown first, and
  start nothing before the person adds it. Secrets go to `claude plugin
  configure --values-stdin`, run where the plugin is on (a project's folder),
  and are kept by Claude Code alone, for each account (it cannot delete one
  alone, only with the plugin: never offer that); the other settings are
  one set for all. A change Claude Code refuses is undone whole
  (`extensions::undo`); its files go with the last account that has it, and
  while an account cannot be asked, nothing goes. After a change to how a
  manifest is read: `real_bundles_are_understood`.
- **What takes its time answers meanwhile** (`server::late`): WebKit gives up a
  request it hears nothing of for a minute, so from 15 s on such a route
  answers `200` with spaces, then the JSON or `{"lateError"}`, which
  `ApiService` turns back into the error. A change goes on unheard, a download
  ends.
- **Claude Code changes its own settings.** The Plugins page (`claude/
  plugins.rs`, `/api/plugins*`) reads with `claude plugin list --json`
  (`--available` for the catalog) and changes only by running `claude plugin
  install|uninstall|enable|disable|update` or `marketplace add|remove` on an
  explicit action from the desktop (`DesktopOnly` + `ctx.local`), with the
  account's environment and, for the `project`/`local` scopes, in the
  project's folder. Never a settings file of ours, and `claude plugin
  configure` only for an extension's secrets, as the person gave them. Every id
  and source is checked first (nothing that reads as an option); a
  marketplace's command runs only with the `--accept-command` SHA-256 of the
  command the person was shown (`409 confirm_command`).
  Mother Claude's own plugin is `409 plugin_is_ours` there. A plugin's MCP
  servers are shown as name, kind, host or program only.
- **A session reloads through its own channel.** Owned sessions:
  `mcp_status`, `mcp_reconnect`, `mcp_toggle`, `reload_plugins`
  (`refuse_if_busy`, `hold_on_cache_impact` unless the person forces it;
  `add_plugins` for one folder, the dangerous right; two seconds after the last
  change, since sooner it reads the old settings, `Catalogs::settled`) — their
  plugins come from `system/init`. A tmux session gets `/reload-plugins` typed;
  any other is told to type it. Tests use the fake CLI only
  (`FAKE_PLUGINS_STATE`).

## Mother Claude's MCP server (docs/MCP.md)

- **`POST /mcp` on the loopback listener only**: `404` on the LAN and tunnel
  listeners and through a tunnel or proxy, `403` for an `Origin` that is not
  this machine's, `503` while Settings › Claude Code tools is off. JSON-RPC,
  JSON answers, but an event stream for a call that takes longer than 20 s
  (`server::streamed`: Claude Code gives up what got no answer at all within
  60 s, and what it hears no progress of for 5 minutes). Tools register in `mcp::registry()` (`mcp/mod.rs`
  is the contract); a tool's failure is an `isError` result, never a
  protocol error, and a tool never panics (release builds abort).
- **Principal `Mcp`**: the per-launch `mcm_…` token in `<app data>/mcp.token`
  (0600), never in a log, frame, error, answer or audit line. It reaches
  `/mcp` only — never a data, control or admin route — and is never
  dangerous: a tool's dangerous effect is an approval through
  `crate::pending`.
- **Every session sees `mcp__plugin_mother-claude_mc__<tool>`**: foreign
  sessions through the installed plugin's `.mcp.json` (written in our data
  dir, and only into a plugin folder foreign control created); owned Path B
  sessions through their own copy loaded inline (`--plugin-dir <app
  data>/mcp-plugin/mother-claude`, which shadows an installed copy). Never
  `--mcp-config` for them (other names, a duplicate server), never `claude
  plugin configure`, never a file under a config directory. The team
  playbooks are skills of that copy only (`mcp::plugin::write_skills`,
  `skills/team-*`), never of the installed plugin. A role session whose
  `system/init` lists no `mother-claude` plugin is stopped as it starts
  (`control::StoppedAtStart`), its role started again by Mother Claude
  only half an hour later (`launcher::PLUGIN_RETRY_MS`, on another
  computer too); while the tools are off no role starts here.
- **A ChatGPT conversation is a caller too** (`chatgpt::tools`): Codex gets
  the server in that conversation's own settings with a secret of its own
  (`mcg_…`, memory only, never in a log, frame, error, answer, audit line or
  file), which opens `/mcp` alone, as that conversation, and only on a
  connection our Codex holds. Codex asks for the tools once, as the
  conversation opens: one opened for a role gets a role's list from then on
  (`tools::secret_for`), and each call is judged by what it is now. It is offered the tools meant for it
  (`tools::offers`: `session_*`, `browser_*`, `mc_*`, `image_save`, `image_show`), never
  `machine_*` or `image_create`, and `team_*`/`task_*` only while it is a role
  of a team, a worker's (`tools::offers_role`).
- **The caller** is `X-MC-Pid` (the headers helper's `$PPID`, the CLI) mapped
  through the pidfiles, and only when that process holds the connection
  (the hooks' binding check, `verify_process`: a session's own Bash can
  read the token, so a pid alone proves nothing); `X-MC-Session` (from
  `MOTHER_CLAUDE_SESSION`, set on owned children) counts only for an owned
  session the pid does not contradict. The helper's path in `.mcp.json`
  stays quoted: Claude Code runs it through a shell, and the data dir has a
  space. On Windows that shell is `cmd.exe`: the helper is
  `mc-mcp-headers.ps1`, started by Windows PowerShell by full path, and it
  names the first ancestor that is not a shell (docs/MCP.md "On Windows").
  Owned sessions' copy carries no hooks on Windows.
- **Sessions working together** (`mcp::sessions`, docs/MCP.md): the
  `session_*` tools read, message, ask and start the user's other sessions
  here and on paired computers (their `view`/`control` grant, `X-MC-Acting:
  machine`). Each read, send, ask and start is a `crate::pending` card on
  the *calling* session (`source: session`) unless a `RuleKind::Sessions`
  permission covers it (a session, a project, every session — Settings ›
  Sessions working together, `POST /api/permissions`, made without a
  card — or two sessions both ways, `PatternKind::Session`); a target
  without permission prompts makes it dangerous, covered only by an
  `ungated` permission (the delivery then carries the dangerous right).
  **Between Claude and ChatGPT** the card says whose words go to which
  company, and only a permission that says so (`crossing`) covers it — two
  that say `ungated` and `crossing` apart are never made into one; a
  ChatGPT conversation asks before `session_list` too, and gets no folders.
  The same permissions answer Claude Code's own prompt for the
  `session_*` tools (`rules::session_tool_ask`). Delivery is the composer's
  (`routes::control::deliver_message`; an ended session is continued as
  owned, a team role's as that role), every message's first line names its sender, a session never
  talks to itself, and the audit keeps the text's SHA-256, never the text.
  **`session_ask {wait: false}`** (`sessions::later`) returns once the question
  is delivered; the answer goes to whoever asked as a message (`[Answer from
  …]`), kept in `<app data>/session-asks.json` (0600) until it was *taken* (one
  that only waits behind a turn is lost with that process, so it is given
  again), also over a restart. What allowed the question allows its
  answer, for the assistant that asked. It never ends a pause and never starts an
  ordinary session that has ended (a role goes on as that role, a ChatGPT
  conversation as it is); refused for whoever takes no message by itself (an API
  server's client, a headless run, a `machine_task`). **What answers a question
  is found by the question** (its id in its first line, `format::marked`), in a
  session we do not run or whose turn a pause cut off: `format::reply_to` reads
  what follows it as turns, up to the next message that began one — never whatever
  was said since; a pause's resume goes on with the same answer
  (`usage_guard::goes_on` knows its words: change them together). When it is over
  is decided in one place, with the time handed in (`wait::Watch`): a sequence it
  gets wrong is a new story in its tests.

## ChatGPT beside Claude (docs/CHATGPT.md)

`src-tauri/src/chatgpt/`; how it was planned, what changed on the way and
what was left out: [docs/PLAN-CHATGPT.md](docs/PLAN-CHATGPT.md). It speaks to
Codex, the program the ChatGPT app brings (`codex app-server`, JSON lines).
Invariants:

- **All of Codex's protocol lives in that module**, as Claude Code's files
  live in `claude/`; what a newer Codex adds is passed over, a question it
  does not know is refused, and nothing it says is logged.
- **The person's own ChatGPT, never an API key**: `--forced-login-method
  chatgpt`, and children without `OPENAI_API_KEY`/`CODEX_API_KEY`/
  `CODEX_ACCESS_TOKEN`, the Anthropic tokens and ours (`chatgpt::scrub`).
  Nothing reads Codex's sign-in file or writes into its folder; there is no
  *Sign out* (it would sign the ChatGPT app out).
- **On the person's own computers only**: never through an API server, the
  Claude API or `mother-claude-server`, nor for an API server's conversation
  through our tools (`Me::may_use_chatgpt`) — OpenAI permits this sign-in
  for a local application, not for a service. **A paired computer uses it
  with this one's `control` grant** (`chatgpt::elsewhere`, the capability
  `chatgptShared`): conversations as ever, and pictures (`POST
  /peer/chatgpt/picture`, drawn here, the bytes saved there, an audit line
  here with that computer's name). `elsewhere::find` says where ChatGPT is
  used from a computer: the one named, else its own when it is ready, else the
  paired one that is ready with the most of its plan left — never one that is
  off, signed out, used up or not allowed, and the card names it. Pictures an
  answer there made come here for a week (`elsewhere::bring`, `<app
  data>/pictures/`).
- **A conversation about no project** works in one folder (`chatgpt::home`:
  `~/Mother Claude`, or the desktop's choice in `chatgpt.json`), made for the
  first one, never inside a config directory or our data folder; `POST
  /api/sessions {assistant: chatgpt}` without a `cwd` starts there without
  Claude Code's trust, since the folder is the desktop's choice. Tests have
  none until they name one.
- **Off until the desktop turns it on** (`PUT /api/chatgpt`,
  `chatgpt.json`), and then one Codex runs only while something needs it
  (`rpc::IDLE`): one process writes a conversation, so ending ours gives it
  back to the ChatGPT app.
- **The reader never waits for a call** (`rpc.rs`): what `told` and `asked`
  have to ask Codex, they ask in a task of their own. What a caller began is
  finished when it goes away (a request is dropped with its connection): a
  start, a line written, a history or the account being read are tasks too.
  Everything Codex tells and asks carries its process: an old one's end
  touches nothing of the next.
- **Its conversations are sessions** (`threads.rs`; `SessionSummary.assistant:
  chatgpt`, absent for Claude's, whose answers stay as they were): in the
  same snapshot, sent to, interrupted, stopped and continued through the same
  routes (`Route::ChatGpt`). What reads Claude Code's files, accounts, plan
  or processes asks `SessionSummary::is_claude` first, and an action only
  Claude's sessions have answers `chatgpt::claude_only` (`409`).
- **The conversation is Codex's**: `chatgpt.json` keeps which ones are ours,
  how they are set, and for the list the beginning of the first and last
  message and the last answer (240 characters); the rest is asked of Codex
  (`transcript.rs`), never read from its files. One process writes one: ours
  is let go 10 minutes after its last turn (`RELEASE_AFTER`), and `409
  chatgpt_open_elsewhere` offers a copy.
- **With Claude** (docs/CHATGPT.md "Claude and ChatGPT together"): the two
  find, ask and start each other through the `session_*` tools, and a Claude
  session has ChatGPT make a picture with `image_create` (`draw.rs`: a
  conversation kept nowhere, read-only, without the person's servers, plugins
  and apps and without a tool that runs a command or looks at a file; saved into
  the session's own folder, never over a file, and only
  where a team's role may write). Both only while ChatGPT is on.
- **It runs roles of a team** (`RoleDef.assistant`, docs/TEAMS.md "Who runs a
  role"; `launcher/chatgpt.rs`), never the lead: a conversation in the role's
  folder, `Access::Read` for as long as it is one (`409 role_session`), so that
  each change it makes is asked and `guard::chatgpt_asks` answers before anybody
  is — its own files without a card, others refused with the reason (told before
  the refusal: Codex's no has no room for one), what is dangerous or outside its
  folder, every command, and everything while permissions are paused, a card.
  Never a place to write in for a role with paths. It has a worker's team tools
  (`mcp::WORKER_TOOLS`) and never `machine_*` or a lead's. Its conversation is
  opened first, the task claimed for it, then its first message goes in; a
  changed charter is a message (Codex keeps the instructions a conversation
  began with). `orchestration::runner` is the seam: the rest of the teams never
  asks what runs a role. Nobody named a computer: this one's ChatGPT, else a
  paired computer's (`run` and `control`, the capability `teamChatGpt`, listed
  and never assumed: an older one would start Claude Code), where the role then
  stays (`RoleSlot.remote`). Claude's plan, memory and dollar budgets say
  nothing about it, and its work has no price (`TaskOutcome.assistant`). Once
  its plan is used up **Claude has the role until there is room again**
  (`orchestration::stand_in`: the team changed as by an edit; **its place stays** —
  the computer, the folder or copy, the binding, the task in hand — and only who
  runs it changes, by the launcher's own way of replacing a role's session; what
  ChatGPT never answered goes along, `StandIn.told`, but never a restricted
  sender's into a mode that asks nobody, `StandIn.held`: that is ChatGPT's again,
  `RoleSlot.owed`, which starts for it; and a role whose last change came from
  somebody restricted has a Claude that asks, `RoleSlot.asks`; `RoleSlot.stand_in` what it
  goes back to between two tasks, by that ChatGPT's own word alone,
  `elsewhere::Room`; `Team::as_set_up` is the team without that, which every edit
  changes, `keep_stand_ins`, and its revisions keep; an edit takes the right that
  Claude's session takes), but for a role that says it waits (`awaitsChatgpt`) or while
  the desktop turned that off: it then gives its place back between turns, keeps
  its task (the lead, told at once and until when, may give that away) and goes
  on in the same conversation later
  (`tick::gives_up_place`, `launcher::held_back`). It commits nothing: what its
  task changed is read from what stands in its folder at the task's start and end
  (`machines::code::keep`, `refs/mother-claude/work/<team>/<role>`, gone with the
  team), and the lead commits it. A template may leave a role to
  ChatGPT where a computer has it, else Claude (`RoleDef.prefers`): settled once,
  as its team starts or it joins one (`RoleDef::settle`, by what its start would
  ask: `place::chatgpt_can`), after the start sheet showed whom it goes to — a
  start that says nobody for a role ChatGPT would run is `409
  confirm_assistants`; a running team's role never has it.
- **Claude goes on where its plan is used up** (`fallback.rs`, `chatgpt.json`
  `fallback`: on, the newest Opus at `max`, `bypassPermissions`, as it comes; the
  desktop's to change): a conversation goes on in a Claude session of its own —
  one, until ChatGPT said or did something in it again (`WentOn::over`) —, told what
  was said and, whole, what OpenAI refused (`Conversation.asked`), and says where;
  what is said to it meanwhile goes there (`fallback::instead`, at the one door every
  message goes through), by that session's rules: whoever judges a message by the
  conversation it is for asks `fallback::claudes` first (a schedule, a pause, an
  answer that comes late), and what was agreed about the conversation holds for that
  session (`Target.named`). When the plan is used up
  is `account::Limits`' alone to say: a turn OpenAI refused counts, whatever its
  windows say. A mode without prompts only where everybody whose messages go
  along has the dangerous right (`Said::restricted`, `Fallback::mode_for`), and
  never in a folder Claude Code does not trust: it would run that folder's
  settings, which Codex did not. Nothing makes up for a picture.
- **`image_save`** puts a picture its conversation made into its folder, a change
  of a file as any other; Claude's sessions are not offered it. Its `size`, and
  `image_create`'s (`fit.rs`), makes the file exactly that large; as ChatGPT's own
  mark in it (C2PA) is lost then, the new file says itself that AI made it: never
  write one without that.
- **`image_show`** shows it a picture file of its own folder in a size it can take
  (`show.rs`), or a part of it: Codex drops what its own viewer hands on of a large
  one. Nobody is asked, as it could open the file itself.
- **What it may do** (`Access`: read, its folder, full) is Codex's sandbox;
  `full` needs the dangerous right and shows as `bypassPermissions`, so every
  gate for a session without prompts holds. A turn keeps the access it began
  with (`Turn::access`, still `bypassPermissions` while it was full), and a
  sender's right is checked as the message goes in (`Waiting::restricted`),
  not only when it is sent. Each conversation is told: the
  person reviews (`approvalsReviewer: user`), the ChatGPT app's own browser
  and computer control stay off, its folder is not trusted (Codex would trust
  it for good by itself).
- **Its questions are cards** (`approvals.rs`, `PendingSource::ChatGpt`),
  through the one door: the card names the command, where it runs and what
  comes with it, or every file (a moved one at both ends), never only
  ChatGPT's reason; a yes gives only what the card has words for. It is
  judged in the folder the command runs in (`pending::place_of`). A saved
  permission for files covers a change of several only when it covers each
  (`rules::others_of`); an ask for more access (`approvals::ACCESS`) is never
  remembered. An agent's question is its conversation's (`agent_id`) and
  outlives its turn. A question it does not know, or nobody answers, is
  refused.
- Its sign-in link opens through `claude/browser.rs` too
  (`Link::parse_openai`: `openai.com`, `chatgpt.com`).
- **Tests never start the real one**: Codex is looked for only once `lib.rs`
  called `chatgpt.enable_for_real()`; they name `fake-codex.py`
  (`chatgpt.use_program`), whose messages follow the schema `codex app-server
  generate-json-schema --experimental` writes. `tests/chatgpt/live.rs` is the
  one that does, `#[ignore]`d: it uses a little of the person's plan.

## The browser extension (docs/BROWSER.md)

Sessions (Claude Code's, and ChatGPT conversations by the same rules) act in
the user's real browser through the Mother Claude extension
(`src-tauri/src/extension/`; the wire contract is docs/BROWSER-PROTOCOL.md,
the `browser_*` tools are `extension::mcp`). Invariants:

- **The channel is this machine only.** `/ws/browser` is mounted on the
  loopback listener alone and refuses anything not `ctx.on_machine`, any
  `Origin` but `chrome-extension://<id>`, and every connection while a raw
  TCP tunnel points at the port. A paired browser's `mcx_` token is kept as
  its SHA-256, pinned to the extension id that paired, and never accepted by
  the HTTP auth: `Principal::Extension` exists on that channel only, where
  its side panel answers its own leases' approvals (each allow is also a
  desktop notice).
- **The desktop decides what is dangerous.** Site modes (`off` by default,
  `read`, `act`; a sensitive site opens only by its own entry; `act` on a
  sensitive site, `*` or a wildcard needs the dangerous right) are checked
  before a command is sent and again on the URL a result reports.
  `extension::danger` classifies every action (sensitive sites, forms with
  secret fields, `eval`, `upload`, reading cookie or storage values and
  changing either, on a social site whatever publishes or sends in the
  user's name, the per-minute limit, a recent Stop) and
  raises a `crate::pending` item (`source: browser`, always dangerous); the
  extension's own checks are only defence in depth. A standing grant is a
  dangerous setting (audited, revocable); the Stop rule has none.
- **Speaking in the user's name** (`extension::speaks`) is judged before the
  action is sent from what the page is then (the command `inspect`: what a
  press lands on, what has the focus, what the editors hold), never from what
  a session says; the card carries what is written there, whole or with how
  much is missing, and a page whose text changed while the user decided is
  refused (`page_changed`). An extension before 0.1.7 is judged by the last
  snapshot. What nobody can tell asks while a text is written, or a file
  handed over.
- **Typing goes where it was meant** (extension 0.1.7): it reads, clears and
  writes only the part of an editor that was named (a page may keep a whole
  document in one), real keys go only to the element named, and it stops,
  unsent, as soon as the focus is elsewhere or the user pressed Stop. A line
  break is never the *Enter* that sends.
- **Secrets never come from a model.** Typing into a password, card,
  one-time-code or other secret field is refused outright (by the desktop
  from the last snapshot, by the extension through `refuseSecret`), and
  everything the extension returns is redacted again (`extension::redact`)
  before a model sees it — a network request's credential headers whole
  (`redact::header`), cookie and storage values only when the call asked
  for them and the user approved. `browser_cookies` `export` (the same
  approval) gives a program on this machine a site's cookies without a
  model: the desktop writes them to `<app data>/exports/cookies-*` (0600,
  never uploaded; deleted after 10 minutes and at startup) and the model
  gets the path, names and expiry only (`extension::export`).
- **Records hold no values.** The activity log and the audit lines name the
  session, tool, action, origin and path (never a query string) and the
  outcome — never typed text, page content or tokens. Uploads read only the
  calling session's project or a folder the user approved, never a config
  directory or a file that usually holds secrets. Up to 5 MiB in all the
  desktop sends the bytes; a larger upload sends only checked paths and
  the extension (0.1.5+) sets them with `DOM.setFileInputFiles`, so Chrome
  reads the files itself — refused before any approval unless the hello
  said `uploadPaths` and `fileAccess` (Chrome's "Allow access to file
  URLs").
- **A lease per session and browser** (`extension::leases`): a session may
  work in several paired browsers at once, a tab group in each window
  (extension 0.1.6+), private ones only where the hello said
  `privateWindows` (the user's *Allow in Incognito/InPrivate*; else
  `private_not_allowed` before anything is sent). Its current lease takes
  the commands that name no tab; `tabId`s are the session's own handles,
  kept apart across browsers and translated back to the browser's own id on
  every frame (`Leases::handle`/`resolve`). A browser that restarts
  (`freshBrowser`) ends only its own leases; Stop ends them all.
- **Connecting from the side panel reuses a session, never starts one.**
  `extension::connect`: the live sessions, a lease opened in the asking
  browser (its leases elsewhere stay), the user's tab adopted into it, then the user's words through
  `routes::control::deliver_message` with the tab's origin only (never the
  page's title or path). `bypassPermissions` sessions are told what to do
  from the desktop only; every connect and message is audited (no text)
  and noticed on the desktop. Which sessions have the tools:
  `McpState::session_seen` (`mcp-sessions.json`).
- **A session's page shows its tabs** (`extension::session_view`:
  `SessionSummary.browser` — the current lease's browser, colour, tab count
  in all, the other browsers, private tabs, connected, a Stop — and `GET
  /api/sessions/{id}/browser`, a peer with `view`): each tab's browser,
  title and origin + path, never a query string or a fragment.
- **Stop holds for a minute.** `lease.revoked` (the user removing a lease's
  last group; a closed window is none) fails the session's in-flight
  commands `stopped`, closes its leases in its other browsers, withdraws
  its approvals and refuses the session for 60 s unless it is resumed from
  the desktop, a device or that browser's side panel (`lease.resumed`, its
  own Stops only, a desktop notice); other sessions acting in those
  browsers need approval meanwhile.

## Public pages without the browser (docs/BROWSER.md §13)

`page_read` (`src-tauri/src/pages/`), for Claude's sessions and ChatGPT's
conversations. Invariants:

- **Nothing of the person's**: Chrome, Edge, Brave or Chromium of this computer
  starts for one call (`pages::chrome`), without a window, in a new, empty profile
  that goes with it (`folder`: `<app data>/pages/<id>`, on a Mac among the
  temporary files, since a profile in Application Support leaves a folder in
  Caches), with an environment of the names in `KEPT_ENV` alone. It is told what
  to do over two pipes (`--remote-debugging-pipe`; handles it inherits on
  Windows), never over a port. It asks Google nothing of its own (`BEGINS`,
  `WITHOUT`): look with `--log-net-log` when a new Chrome may.
  Nothing of the system's opens for a page: the profile begins (`BEGINS`) with a
  handler for `mailto:` that leads nowhere (Chrome would start the mail program
  without a word), a key or a fingerprint is asked of nobody (`WebAuthn.enable`),
  `print()` does nothing. It says what it is: never change its user agent to pass
  for a person.
- **Public addresses only** (`pages::gate`): its one way out
  (`--proxy-server`, also for loopback) is a proxy of ours for that call, which
  looks names up itself, connects to the address it judged
  (`push::endpoint::is_public_ip`, and none of this computer's own network, where
  with IPv6 everything has a public address: `elsewhere`), and says which hosts it
  kept shut. The browser is sent nowhere before the gate has seen it come through
  (`through`: an administrator's proxy goes before ours). A page without
  encryption gets one request for each connection, and nothing a server says to a
  proxy is passed on (`once`: Windows would answer it with who is signed in).
  Never give that browser another way out, nor this tool a list of exceptions.
- **One site for each call** (`cdp::Stay`): the page's own frame stays on the site
  it was asked for (`www.` or not), stopped before the next one hears of it, and
  nothing is loaded ahead of time (`BEGINS`); the session is told where it leads.
  Hosts of the same owner's domain may send it back at once (`Way::Around`:
  `idp.nature.com`; their answer is looked at before it is let through, and one
  that the address itself names, as `google.com/url?q=` does, is another site).
  Whose a domain is the browser says (`read::owner_of`): never a list of ours.
  What is read is of that site or not handed over. The permissions for web pages
  are for one site each.
- **When a page is there** (`read::settled`): nothing more on its way
  (`networkIdle`); the last one or two things are waited for `patience`, and the
  answer says that something may be missing. A picture has a time of its own: a
  page that was stopped before it showed anything is never drawn, and its text is
  not lost for that. After a change there: the by-hand site has pages whose
  content comes late, never, or by way of another address.
- **A page decides how much it says**: a message has a size (`MESSAGE_MAX`), and of
  what happens in the browser only what `settled` waits for is kept (`EVENTS`), up
  to a size. Never `Network.enable`: it tells every address a page asks for.
- **It reads** (`pages::read`): the extension's own reader, bundled by
  `npm run page-reader:build` into `assets/page-reader.js` (checked in;
  `test:release` says when it is out of date), runs in a world of its own that
  the page's scripts do not reach. Its source is in `scripts/page-reader`, never
  under `extension/src`: every file there changes the released extension's zip.
  No click, no typing, no download, every dialog hears no.
- **Asked as a web page is**: Claude Code asks for its sessions, and
  `rules::family_of` makes it one of `WebFetch`, so a permission for web pages
  covers both; a ChatGPT conversation raises that card itself unless it has
  `Access::Full`. (What its commands reach is another permission, `Network`.) The
  activity holds the address without its query, the audit only its site.
- **Tests never start a browser**: one is looked for only once `lib.rs` called
  `pages.enable_for_real()`; they name a stand-in that speaks the protocol
  (`read::tests::browser`). After a change to how it is started or read, by hand
  on both systems, for each browser they have: `cargo test --lib -- --ignored
  the_browser_here`.

## Your other computers: Machines (docs/PLAN-MACHINES.md)

`src-tauri/src/machines/`. Shipped in v0.11.0 (pairing and setup, seeing and
driving another computer, moving a session with its code, code sync);
developed on `main`, as the rest of the app is. Invariants:

- **A peer is a principal, from a key, on its own router.** `Ingress::Peer`
  and `Principal::Peer { machine, lan }` come only from the Machines
  transport (`machines::transport`: iroh QUIC between machine keys). It puts
  the QUIC-authenticated key on each request (`context::PeerCaller`); the
  context middleware makes a *paired* key the principal and never reads a
  token on that ingress. Peers reach `machines::routes::peer_app` only —
  `/peer/*`, the session stream `/ws` and the allow-listed `/api` session
  routes (`routes::peer_route_grant`), never another `/api` route, `/hooks`,
  `/mcp` or `/ws/browser` — and each peer route checks the peer's grant for
  the request's path (`lan`: a direct path to a private or loopback address;
  otherwise its internet column). Unknown keys are refused when the
  connection is accepted, except the one key pairing with this machine
  right now (`/peer/pair/*` only).
- **Who acts** (`machines::acting`, `X-MC-Acting`): a proxied request says
  who acts on the sending machine and whether they hold the dangerous right
  there; the receiver's `Principal::Peer { dangerous }` is that right ∧ its
  own `dangerous` grant for the sender. A peer acting for another machine
  (the second hop of a move that machine started through the proxy) sends
  `machine` with the right it judged, and the receiver intersects it with
  its own grant again: each hop needs its grant. The local-script token
  never starts, cancels, undoes or retries a move, here or through the
  proxy.
- **The machine key** is `SecretName::MachineKey` in the secret store
  (Keychain, Credential Manager, a 0600 file elsewhere), never in a file of
  ours, a log, a frame or a backup; its public half is the endpoint id peers
  pin in `machines.json` (0600, read field by field).
- **Pairing** (`machines::pairing`): an 8-character code (one use, five
  minutes) derives a rendezvous key, so the joiner finds the host from the
  code alone (mDNS on the local network — the *Nearby* list — or n0's DNS
  with the public relays); the rendezvous only gives a code holder the
  host's address. The six digits come from a commit-then-reveal exchange
  over both machine keys; across the internet the host types them. Nothing
  is stored until both desktops confirm, each choosing what the other may do
  on it (`machines::grants`: view, control, move, run, dangerous; LAN and
  internet columns).
- **The transport runs only while Machines is in use** (a pairing, a paired
  machine, the setup): a user who never pairs makes no new network traffic.
  Relays (`machines.json` settings): public (n0's, the default), custom (an
  `iroh-relay`; a peer is then dialled as key + that relay and no n0 service
  is asked), none (the local network only). Tests' computers meet on the
  loopback alone (`transport::in_process`); a Wi-Fi that drops meanwhile can
  still hold one up, so run it again before looking for a fault.
- **Which of a paired computer's sessions show here is this computer's
  choice** (`PeerRecord::sessions` in `machines.json`: `all` but the ones
  `stopped`, or only the ones `chosen`; read field by field). The
  federation keeps every session it hears and passes on only the shown
  ones — full lists, diffs, pending items and resolutions, the polling
  snapshot, the view's counts — and a changed choice republishes the list
  (`federation::republish`). The other computer is never told and nothing
  changes there; a hidden session's page and its subscriptions stay
  reachable. Read the choice before the federation's lock, never under it.
  Changing it is `ManageData` (`/api/machines/{id}/sessions/sync`).
- **The setup's fixes** run only from the desktop of the machine they change
  (`POST /api/machines/setup/fix`, `DesktopOnly`); another machine can only
  ask (a desktop notice there). A fix that opens System Settings or the UAC
  prompt runs only after `lib.rs` called `machines.enable_fixes()` — tests
  only record it — and the keep-awake assertion is held only then too. The
  network checks are *required* only with the *No relay* setting; with a
  relay they are *recommended*.
- **macOS**: `src-tauri/Info.plist` (merged by Tauri) declares
  `NSLocalNetworkUsageDescription`; without it macOS silently denies the app
  the local network. The Local Network check runs inside the app's process,
  which macOS holds responsible.
- Machines is *on* (`enabled`) only once the setup has no blocker left; it
  is off by default. **Off blocks use, not pairing or the setup**: the peer
  router then serves only hello, pairing, the setup's routes, settings,
  bulk, roots and leases (`/ws`, `/api/*` and `/peer/moves/*` answer `403
  machines_off`, `machines::serving`; a move's `DELETE` drop stays open),
  this machine's proxy and moves answer `409 machines_off`
  (`machines::using`), and the federation dials no link
  (`machines::set_enabled` starts the links, or closes them both ways).
- **Roots** (`machines::roots`, `roots` in `machines.json`): a named folder
  with one path per machine id, replicated to the paired machines (per root
  the last writer wins; a removal is a tombstone that sticks). A peer
  changes this machine's roots only with the `move` grant this machine gave
  it (`POST /peer/roots`; reading is `view`); `GET`/`PUT /api/roots` are
  `ManageData`. Folder pairs are imported as two-entry roots, each once,
  and roots are not written back into backup sets; mapping a path between
  machines tries the roots, then the folder pairs.
- **One writer per session across computers** (`machines::lease`,
  `leases.json`): `ControlRegistry::spawn` refuses a session that lives on
  another machine or is moving (`409 session_lives_elsewhere` /
  `session_moving`), so every owned launch path does; leases travel on
  every hello and `/peer/leases` (higher epoch wins, a tie goes to the
  higher machine id). A move (`machines::moves`, decisions in
  docs/PLAN-MACHINES.md Phase 3a) freezes the session as an account switch
  does, carries its files and code (`machines::code`: git runs with argv
  only and a private empty hooks folder per operation, and every id, ref
  and path in the record the other machine sent is checked before use) and
  the files git ignores that the project lists (`moves::ignored`: plain
  files only, never through a link, the dangerous right on both machines,
  what they replace kept for undo), lands them as a pull does and resumes
  there; the first message after it carries the move note (`write_user`).
  A foreign live session moves only as a copy. Tests record the target's
  resume, never start `claude`.
- **Copies kept current** (`machines::copies`, plan §5.9, Phase 3b): a
  session marked *Keep a copy on …* (its own choice, else its project's
  options) is copied after each turn — never mid-turn (the backup's
  `transfer::ops::is_busy`, its files read twice around a round), five
  quiet seconds after — into the other computer's data dir
  (`machines/copies/<source>/<account>/<session>/`, a config-dir layout,
  0700/0600, `copies/index.json`), never a config directory. Append-only
  files travel as appended bytes once the prefix check agrees (size +
  SHA-256 of the first and last 64 KiB, `copies::check`), else whole. It
  needs the target's `move` grant for the source and Machines on both
  (`/peer/copies/*`); otherwise it pauses, nothing queued. A cap per source
  computer (`copiesCapBytes`, 2 GiB): the copy refreshed longest ago goes
  first, never one of a session leased there. A move to a computer holding
  a copy brings it current and lands from it (only the file list with
  SHA-256s travels, `wire::FromCopy`); *Continue here from the copy* (a
  take over, `fromCopy`) lands it as a pull does and resumes it. Rounds run
  only once `lib.rs` called `enable_copies()`: tests drive
  `copies::source::tick`.
- **Work on another computer** (`machines::work`, Phase 4): runs, tasks
  and **team roles** (`work::roles`, decision 9) all need the target's
  `run` grant for the asking computer (`work::target::running_peer`, the
  request's path) and Machines on there. A role there is an owned session
  in `machines/work/roles/<binding>/<project>` — or, in place, in a folder
  of that computer its team names (`control` too; the folder, its worktree
  and its git are never ours to reset or remove: "Teams of sessions") —
  started, stopped and resumed
  only by its lead's launcher (or stopped there by hand, by Machines off,
  revocation, taking back `run`, or its lead not heard from for 30 min
  while idle); its board calls (`POST /peer/teams/board`) are accepted only
  with the binding; the lead keeps the secret's hash, never the secret. The
  lead keeps a new binding *before* that computer hears of it (a start
  that fails there goes on with the same one), and a removal that could
  not reach that computer is kept and asked again (`roles/removals.json`,
  `lead::retry_removals`): never a role left there that nobody remembers.
  Task sessions and these sessions are only recorded until `lib.rs` calls
  `enable_task_sessions()`: tests never start `claude`.
- **Code sync** (`machines::sync`, plan §5.15): a project's code is kept
  the same on two computers only once both desktops turned it on (an
  asked action) and each gave the other `move`; a step lands only into a
  checkout holding its last synced state (`ApplyRequest::parked`), else it
  is a conflict that pauses both — never a merge or an overwrite — and the
  side not kept is saved whole under `refs/mother-claude/sync/<id>/kept-
  <time>` before it is put back (`code::keep_and_put_back`, refused when
  anything could be lost). Machines off, offline, no grant or a move in the
  project pause it; nothing is queued. Its watchers and minute's check run
  only once `lib.rs` called `enable_sync_watch()`: tests step through
  *Sync now*.
- **Introductions are never transitive** (`machines::intro`, plan §5.12):
  a paired computer (its `view` grant) only tells two others who each is —
  name, id, public key, last addresses, never a secret or a grant
  (`/peer/intro`); each introduced desktop accepts (`POST
  /api/machines/introductions/{id}`), then the two run the normal exchange
  directly (`pairing`: the joiner dials the key named, the
  commit-then-reveal digits seeded by the introducer and the introduction
  instead of a code, typed across the internet) and each confirms with its
  grants. While one is open, the key it names reaches `/peer/pair/*` only
  (`MachinesState::pairing_admits`). A hello carries the ids (never keys)
  of the sender's paired computers to one it lets see its sessions
  (`paired_with`), for *Also pair C with B?*.
- **What a computer has** (`machines::resources`, docs/MACHINES.md "What
  each computer has"): its memory, processors and disk and how much is free
  now (the scheduler's own sample, `HostSample`), the programs of a fixed
  list on the `PATH` a run has (`resources::programs`, asked their version
  once an hour, only while paired or looked at), ChatGPT's standing and how
  full each Claude plan is, as known already. **Names, versions and numbers
  only** (and, in their words, what this computer's and the asking one's
  sessions use alone here: `holds`) — never a path, a file, the environment, an
  email or an account's id. `GET /peer/resources` answers a paired computer with
  `view` while Machines is on (the capability `resources`); what others said is kept in
  memory only (`resources::peers`), never in `machines.json`, and forgotten
  with the grant or the pairing. `machine_list` gives it to sessions
  (`has`). Programs are looked for only once `lib.rs` called
  `resources.enable_for_real()`: tests name them (`use_programs`).
- **Where there is room** (`machines::choice`, docs/MACHINES.md): a
  `machine` may say what a computer must be and have (`any`, `has:docker`,
  `os:windows has:docker`: `Needs`) instead of naming one, for a role, a
  check, `machine_run` and `machine_task`. `choose` takes this computer or a
  paired one that is on, gave its `run` grant and lists `workRepo`: the one
  with the most room now (memory, idle processors, for a role its user's
  limit too), this one when it has as much, with a sentence that says why —
  shown on the card, the answer and the role. Never one that is off or does
  not allow it, never moving what runs, never another assistant: what
  nothing can take waits and says what each computer lacks. A check's is
  settled and confirmed as its team starts, and kept.
- **A project that travels** (`machines::work::repos`, the capability
  `workRepo`): of a project this computer does not have, `target::locate`
  gives a repository of ours (`<app data>/machines/work/repos/<wr_…>/
  <name>`, nothing checked out), filled by what the work brings — never a
  folder of the user's. `repos::sweep` removes one nobody used for 30 days,
  and the oldest over 10 GiB, with the runs' folders made of it, never one a
  run, task or role still uses. A shallow clone does not travel
  (`CodeError::Shallow`), all of a project's Git LFS files do, and a role keeps
  the repository it began on (`host::checkout_for`).
- **Revoke everywhere only removes trust** (`machines::revocation`):
  revoked here, then every paired computer is asked (`/peer/revoke`, any
  paired computer); kept in `machines.json` (`revocations`) until each took
  it, delivered on its next hello. The receiver applies it at once, audits
  it and shows a desktop notice; it names a third computer only (`422` for
  the asked or the asking one) and adds nothing.
- **Versions** (`machines::versions`): each peer's `skew` (Mother Claude,
  Claude Code) and the capabilities it lacks; an older Mother Claude is the
  setup's `app` warning, whose fix — here, or asked there (`next:
  /settings#updates`) — only opens *Software updates*.
- **Start at sign-in, in the tray** (`autostart.rs`, `tray.rs`, plan
  §5.13): the system's own login item is the setting (Windows: the HKCU
  `Run` value, quoted, `--tray`; macOS: a LaunchAgent), written only by
  `PUT /api/app/autostart` (DesktopOnly, audited) or the setup's
  `autostart` fix, and only after `lib.rs` called
  `autostart.enable_for_real()` — tests record. Started with `--tray`, the
  window stays hidden (`tauri.conf.json` makes it hidden; `lib.rs` shows it
  otherwise) and closing it hides it again. Its menu speaks the window's
  language: the window tells it through the `tray_language` invoke (an OS
  concern; the choice lives in the webview's storage, so Rust can't read
  it), English until then.
- **Ask before quitting** (`quit.rs`, on by default): ⌘Q (the app menu's
  *Quit* is ours: tao answers no `applicationShouldTerminate`, so the
  system's own quits without asking), ⌘W, the close button and Alt+F4 ask
  in a native dialog (`tauri-plugin-dialog`, pinned to the release that
  takes this Tauri), one at a time, in the window's language
  (`tray_language`). The setting is `<app data>/quit.json` (`PUT
  /api/app/quit`, DesktopOnly, audited). A tray start's close still only
  hides the window; the tray's *Quit*, an update's restart, signing out
  and shutting down never ask.
- **One Mother Claude at a time** (`tauri-plugin-single-instance`,
  registered first in `lib.rs`): a second launch exits before its server,
  endpoint or window start, and the running one shows its window
  (`second_launch`) — unless that launch has `--tray`, which stays quiet.
  Never run a second copy of the app beside one in use (it shares the data
  dir: `mcp.token`, `machines.json`, the index checkpoints).
- **Runs on another computer** (`machines::work`, docs/PLAN-MACHINES.md
  Phase 4): a session's `machine_run` needs the target's `run` grant and an
  approval on the source per run (`crate::pending`, source `machine`)
  unless a permission covers it (`pending::rules`, below: commands like
  these, from the session, the project or any, on that computer — a
  prefix at a word boundary, no shell metacharacter, never a dangerous
  command). The same permissions, and those for tasks, answer Claude Code's
  own prompt for the `machine_*` tools (`rules::machine_tool_asks`: never a
  dangerous command's, an unprompted task's or an unpaired computer's). A
  session in a linked worktree (a role's) runs at its own code, in its
  repository's main checkout's project (`Asker::project`). A command
  `pending::sensitive_command` flags also needs the target's `dangerous`
  grant (`X-MC-Acting: machine; dangerous=1`, intersected there; the target
  classifies it again). It runs in a kept work folder, `<app
  data>/machines/work/<wk_…>`: a detached worktree of the target's checkout
  reset to each snapshot, ignored files kept, the checkout never touched;
  scrubbed environment plus `MOTHER_CLAUDE_RUN=1`; a cancel or timeout ends
  the whole tree (process group / job object; what a Windows shell started
  outside of its job by its parent's number, and never one older than that
  parent: Windows gives a number away again, `takeover::started_in`). Audits
  keep the program's name and the command's SHA-256, never the line. **Files a
  run made** (`work::fetch`, `machine_output {artifact, into?}`) come to
  `.mother-claude/artifacts/<run>/`; `into` a folder of the session's own is a
  write of that session: `sensitive_path` and the guard judge each file before
  one comes, never through a link or over a file unless it said `replace`, and
  only a saved permission for changing any file covers it. **On Windows** the
  wrapper sets the output to UTF-8 before PowerShell reads the command
  (`Invoke-Expression`: its parser's errors, too) and runs get `PYTHONUTF8=1`;
  after a change there run `shell.rs`'s Windows tests on the PC. Tests run
  real `echo`/`exit`/`sleep` in zsh or PowerShell, never `claude`.
- **Taking turns** (`machines::holds`, `machine_hold`, docs/MACHINES.md): what only
  one session may use at a time on a computer, by a name. The computer it is on
  keeps it (`machines/holds.json`), for its own sessions and for those of a
  computer that has its `run` grant (the capability `holds`); it ends at its time,
  with the run it was taken for (`machine_run` `hold`, `holds::Turn`: never before
  that run has ended, whatever becomes of the session's own turn), and a minute
  after its session has ended (`holds::sweep`, on other computers too, told again
  until they heard it). What is free goes to who has waited longest, at once; a
  third computer never hears whose it is. An agreement among sessions that ask:
  nothing is locked, no card.
- **Tasks on another computer** (`machines::work::tasks`, plan Phase 4
  decision 6): `machine_task` needs the target's `run` grant and an
  approval on the source unless a permission covers it (tasks from the
  session, the project or any, on that computer — never a
  `bypassPermissions`/`dontAsk` one: that is a dangerous approval and
  needs the target's `dangerous` grant, the hop rule). The target starts an **owned**
  session through `ControlRegistry::spawn` in the task's own worktree,
  `<app data>/machines/work/tasks/<task>/<project>` (detached at the
  snapshot; the checkout never touched), under the account of the asking
  session's account's name, else the Default. The task is done when its
  turn ends with no approval waiting and nothing queued (`tasks::turn_ended`
  from the stream's `result`; `turn_started` from `owned::send`;
  `session_exited` from the reaper); its result is a snapshot chained on the
  last one (`code::task_result`) and becomes `refs/heads/mother-claude/
  <machine>/<task>` on the source (`code::land_task_branch`): never checked
  out or merged, moved only forward, never under a worktree that has it;
  no change, no branch. Audits keep the first line's SHA-256, never the
  task. Task sessions start for real only once `lib.rs` called
  `enable_task_sessions()`: tests record the spawn and end the turn through
  `tasks::turn_ended`, never start `claude`.

## Build / lint / test commands

```bash
npm install                 # Angular deps (root)
npm run lint                # Angular ESLint
npm run build               # Angular production build -> dist/
npm test                    # Angular unit tests: Vitest in headless Chrome (scripts/test.mjs)
npm run tauri:dev           # run desktop app (dev)
npm run tauri:build         # package the app

cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test  --manifest-path src-tauri/Cargo.toml

npm run sidecar:build      # builds BOTH agent-bridge.js and bridge-host.js
npm run test:release       # release tooling: signatures, manifest merge, versions
bash scripts/release/check-windows.sh   # clippy for the Windows target, from the Mac

# Releases are built locally on the Mac and the Windows desktop, never in CI:
# docs/RELEASING.md (scripts/release/release-{macos.sh,windows.ps1}).

# The bridge's live tests spend tokens and need `claude` signed in; they are
# #[ignore]d so `cargo test` never touches the network or starts the Node host.
cargo test --manifest-path src-tauri/Cargo.toml --test bridge -- --ignored

# Two whole teams with the real `claude`, answered by a pretend model on this
# computer: free, no sign-in, some seconds. After a change to how teams run,
# and with a new Claude Code.
cargo test --manifest-path src-tauri/Cargo.toml --test teams_offline -- --ignored
```

`just` targets mirror these (`just lint`, `just test`, `just build`, `just dev`).

### Two machines, each its own OS's work

Mother Claude is developed on a MacBook and a Windows desktop at once.
**Platform-specific work runs on its own OS**: macOS builds, signing and
macOS-only code and tests on the Mac; Windows builds, `tauri:dev`, PowerShell
scripts, Windows-only code (Credential Manager, firewall/UAC, `.ps1` twins)
and tests on the Windows desktop. `check-windows.sh` from the Mac and a
`--target aarch64-apple-darwin` check from Windows are quick gates, not the
other OS's result. The integration suites that start the Unix fake CLI
(`accounts`, `foreign`, `owned`, `switch_account`, `teams`) only run on the
Mac, and so does the fake Codex's (`chatgpt`). The checkout is kept the same on both by Machines' code sync; either
machine commits and pushes, while sync shows *In sync* and after `git pull
--ff-only`. Work for the other OS is started there as a Claude Code session
through Machines (its folder must be trusted by Claude Code on that machine).

## Coding conventions

- **Rust**: edition 2021, `rustfmt` clean, `clippy -D warnings` clean. `anyhow` at
  boundaries, `thiserror` for typed errors. Never `unwrap()` on I/O. Tolerant
  parsing for every `~/.claude` read — log and skip, never crash. `tracing` for
  logs (never write logs into `~/.claude`). Every program the app starts is
  made by `crate::proc` (`command`, `std_command`; its `PATH` is
  `proc::path()`, longer than this process's once new folders were looked
  for): on Windows it carries `CREATE_NO_WINDOW`, so no console window flashes
  up from the GUI app; `clippy.toml` forbids `Command::new` elsewhere (tests
  may allow it).
- **Angular**: latest, standalone components, signals for state, strict
  TypeScript, ESLint + Prettier clean. One API client used by desktop and mobile.
- **Commits**: Conventional Commits, small and well-scoped. Keep every commit
  green. Do not squash.
- **Secrets**: never commit tokens, passwords, or generated TLS certs. They are
  generated at runtime into the app config dir and `.gitignore`d.
