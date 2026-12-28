# Routing, admission control and budgets

The scheduler side of teams of sessions (docs/PLAN-BROWSER-AND-TEAMS.md §7,
§9): which model and effort a task runs on, whether a role session may start
now and why it waits, what tasks cost and how they ended, and budgets. Code:
`src-tauri/src/orchestration/` (`router.rs`, `capacity.rs`, `metrics.rs` are
the contract; `host.rs`, `limits.rs`, `policy.rs`, `classify.rs`,
`outcomes.rs`, `budget.rs`, `reports.rs`, `scheduler.rs`, `capacity_api.rs`
behind them), `src-tauri/src/claude/index/window.rs` (a session's usage
between two times). UI: **Teams › Capacity** (`#/teams/capacity`).

The teams side calls three functions and nothing else of this side; this side
never launches, stops or messages a session.

| Entry point | Called | Answers |
|---|---|---|
| `router::choose(state, &TaskFacts)` | when a role session starts or gets a task | `Decision { choice: {model, effort}, reason }` |
| `capacity::admit(state, &StartRequest, &[RunningWorker])` | before a role session is launched, with every role session running (the lead too) | `Admit`, or `Wait { reasons }` in the user's words |
| `metrics::record_outcome(state, &TaskOutcome)` | whenever a task ends, in any way (a failed gate is `Failed` with `gatePassed: false`) | nothing; the end is stored and learned from |

Optional helpers for the launcher: `budget::session_cap_usd(state, project,
role)` (the `--max-budget-usd` to pass, default **$5**, `None` when you turned
it off), `budget::pays_per_token(state, account, project)` (whether to pass
it), `router::escalation_for(state, task_id)` (steps a task earned from its
failed gates), `router::fallback_for(state, &choice)` (`--fallback-model`),
`classify::classify(title, goal)` / `classify::classify_task(state, title,
goal)` (a class for a task that has none), `metrics::task_started(state,
task_id, project, role, session_id)` (a running task's budget then alerts
live).

## Admission: may a role session start now?

`admit = min(hardware cap, plan-window cap, repository cap, user cap)`. Every
rule that holds adds its reason, so the page shows all of them at once.

| Rule | Who it holds | Where the number comes from | Default |
|---|---|---|---|
| The account is **paused near a plan limit** | everyone, the lead too | the usage guard (Settings › Usage limits, below) paused its whole account, or the weekly window of the model the role would run on | until it resumes |
| A rate-limit **rejection** that has not reset | everyone, the lead too | the newest `rate_limit_event` of the account's owned sessions (`status: rejected`, `resetsAt`), or a hooked session's `StopFailure` on a rate limit | until `resetsAt`, else 5 min |
| A **warning** about the 5-hour limit | workers | `rate_limit_event` `status: allowed_warning` with `rateLimitType: five_hour` (or none) | 5 min |
| The **5-hour window** | workers at `leadOnlyPct`, everyone at `stopPct` | `claude::usage` for the account the session runs under (the request's, else the project's default account) | 85 %, 95 % |
| **Your cap** | workers (the lead is not counted) | `userCap` | 3 |
| **The project's cap** | workers in the same project folder | `projectCaps[project]`, else `projectCap` | 4 |
| **Memory** | everyone (a lone session always starts) | `floor((free − reserve) / estimate)` more fit; the cap is running + that, between 1 and 16 | reserve 2 GB, estimate measured |
| A **spent daily budget** | workers in that project | what every session in the project's folder spent today ≥ its budget | no budget |
| **Who goes first** | a worker | a waiting lead, then the next worker in the order below, that waits only for a free slot and asked in the last 90 s, takes the slot first | — |

Memory, from `sysinfo` every 5 s: *free* is the memory a new process can get
without swapping (`available_memory`: free plus reclaimable caches); the
*estimate* is the 75th percentile of the resident memory of the live Claude
Code processes the roster knows (their pidfiles' pids), clamped to
100 MB – 8 GB, 600 MB until one was measured, or `sessionMb` when set.
Until the first sample the memory rule holds nothing up. The load average is
shown but not used: the work runs remotely, builds and tests are what load
the machine.

The weekly windows do not hold anything up; they feed the router.

### Between teams

Several teams share one computer's places. The loop gathers what every
team's roles are to start for, then starts them in one order
(`capacity::asks_first`; admission holds each to it, `capacity::before`):

1. the leads,
2. a worker of the team that runs the fewest workers here,
3. of teams that run as many, the one that has waited longest — since its
   number of workers here last changed, so they take turns,
4. inside a team, the most urgent task (P0 first).

One team alone goes by priority, as before. A place is not kept for nothing
while another team waits for it (`capacity::gives_back`):

* **A worker with nothing to do** is stopped after 15 seconds, also with
  *Stop idle roles* off (`idleStopMinutes: 0`); without another team
  waiting, the template's minutes count as before. Its conversation goes on
  at its next task. A worker whose finished work has yet to be checked has
  nothing to do either: it keeps its place only while a check runs in its
  worktree here, never for one that waits for a computer that is off.
* **Between two tasks** a worker is stopped once another team has waited
  10 minutes and runs at least two fewer here, or none: its next task stays
  on the board and takes its turn. A task that runs is never cut off.
* **A lead with nothing to do** counts for no place of your cap, only for
  the memory it takes: it is stopped after 15 seconds when a role waits for
  memory and nothing else, its own team's too, and starts again at its next
  move ([TEAMS.md](TEAMS.md) "How a team runs"). A lead that waits for
  memory gets a worker's room the same way, whichever team's.
* One place at a time: the next only once the one that waits has asked
  again. A session with something still running in it (a background shell, a
  card open, a pause) keeps its place.

So with three places and two busy teams, one runs two workers and the other
one; with one place they take turns. The page and the role say who goes
first and why (*writer in blog waits for the same slot and goes first: its
team runs fewer role sessions*). A role that asks no more — its team paused
or stopped, its task taken by another — leaves the queue at the next pass.

Roles this computer runs for teams led elsewhere count as teams of their own
here (`StartRequest.team`: the lead's computer and its team). This computer
says in such a role's status that another team waits for its place
(`placeWanted`; `placeDue`: between two tasks too), and the lead's computer
stops it. The teams side names the team in `StartRequest.team` and
`RunningWorker.team`; without one, the project stands for it.

### Pausing near a plan limit (the usage guard)

Settings › Usage limits (`claude::usage_guard`, on by default) pauses an
account's work before a plan window cuts it off mid-step:

- **When.** A window reaches the threshold (90 %, 50–99): `five_hour` and
  `seven_day` pause the whole account, `seven_day_<model>` only the sessions
  on that model; extra usage and unscoped windows never pause. Once per
  reset: a window that was paused (and resumed) pauses again only in its next
  period, and *Resume now* or *Dismiss pause* holds it off until it resets.
- **What stops.** Every working session of the account, through the
  Interrupt button's own paths: an owned session at once (its background
  agents and workflows are stopped with `stop_task`; background shells keep
  running, they spend no usage), a session started elsewhere at its next
  tool call (the plugin's hooks) or through its tmux pane — unless *Also
  sessions started elsewhere* is off. The HTTP API's conversations
  (`crate::bridge`) are left alone: their client sends each turn and gets
  the limit's own error. What stopped (the turn, agents,
  workflows, the todos) is saved with the pause in
  `<app data>/usage-guard.json` (0600, atomic).
- **Meanwhile.** Teams start nothing on the account (the rule above). Every
  change to the session list is looked at within a second
  (`usage_guard::watch_one`):
  - a session *Scheduled to resume* (a `/loop` wakeup or a cron job, its
    `activity.resumesAt` before the resume, or any while the pause waits for
    someone) is **held**: its entry keeps the run's time and what runs;
  - when a held session starts working from three minutes before its run on,
    the turn is taken for that run and stopped at once — a session started
    elsewhere too, through its hooks or tmux — and it resumes with the
    others (the resume message names the run). A turn typed there before
    that is someone's: it goes on and the session is left alone;
  - an owned session that starts a turn by itself (also a finished
    background task) is stopped again, any turn nobody sent it;
  - a session someone sends a message, or starts or continues from Mother
    Claude (`usage_guard::note_started`), is left alone from then on.
  A session is asked to stop at most once a minute (an interrupt through the
  hooks lands at its next tool call).
- **Seeing it.** A banner above every page names the account, the limit,
  when work resumes and the sessions held (⏸ stopped, 🕑 a scheduled run
  waiting; five at most, the rest in Settings); each held session's card
  shows *Paused until …* with an amber edge, and its page a line saying why,
  with *Resume this session*: that session alone (`POST
  /api/sessions/{id}/resume`), while the banner's *Resume now* (*Resume
  all* when it holds several) resumes every session of the pause.
- **Resuming.** A timer in Mother Claude — not in Claude — fires the buffer
  (60 s) after the reset, checks the window again (still full: it waits for
  the next reset), and sends each stopped session a message that names what
  stopped and asks it to go on exactly where it left off. An owned session
  whose process ended meanwhile (Mother Claude restarted) is continued with
  that message, in its mode, model and effort. A session another pause still
  holds (the weekly limit, its model's) is handed over to that pause and
  resumes with it. *Resume by itself* off: the pause waits for *Resume now*.
- **Usage reads.** With the guard on, `claude::usage` reads while sessions
  work even with no dashboard open, and every minute once a window is within
  10 points of the threshold; with reads set to manual only it never starts
  the helper for it (owned sessions' stream and the CLI's own snapshot).
- **By hand.** A session's *Pause* (`usage_guard::manual`) is a pause of
  that one session, kept with the others and seen the same way (Settings
  lists it), that waits for someone's *Resume* or message (a *Resume* that
  reaches nothing leaves it paused as it was, saying why). It stops at a
  safe moment: an owned session once the step it runs is done, one started
  elsewhere at its next tool call (its hooks) or between two steps (its tmux
  pane); *Pause now* cuts the step off, and the resume tells Claude to check
  it. When a step, an answer it waits for or background work runs, the
  person sees it first (`GET /api/sessions/{id}/pause`; the pause answers
  `409 confirm_pause` until confirmed) and chooses whether an owned
  session's background agents and workflows finish or stop with it.
  Meanwhile a turn that starts by itself is stopped (in a session started
  elsewhere, one its hooks saw nobody type; a prompt typed there ends the
  pause), its scheduled prompts wait, and other sessions cannot message it.
  It holds nothing else: `capacity::admit` does not count it, and a task a
  team gives a paused role session waits in its conversation for the
  resume.
- **Messages waiting behind a turn.** A message queued behind an owned
  session's turn would start its next turn the moment the turn stops, so
  a pause takes it back from the CLI (`cancel_async_message`; a pause by
  hand as soon as it is asked, a limit's just before its interrupt) and
  keeps its text with the pause (`usage-guard.json`; clients only see how
  many). It goes to the session after what stopped: with the resume,
  ahead of the message someone sends instead, as it was on *Don't pause*,
  and on *Dismiss pause* (to a pause that still holds the session, else at
  once). It takes all of them or none, so their order holds: when one is
  a restricted caller's (the resume goes as the desktop, which would lend
  it the dangerous right) or has images, or together they pass
  `HELD_BUDGET` (a quarter of a message, with what is held already), they
  all stay queued — the turn they start is stopped as one that started by
  itself, their text in the conversation — and so does everything when
  the interrupt fails. The pauses let go of a session only once the
  message that goes on with it is in, so a refused one (too long to go
  with what is held, `message_too_long`; a bad image; its process gone)
  leaves them holding everything. *Continue here* of
  an ended session paused by hand brings it back still paused; with a
  message, its prompt carries the note and what was held, and the pause
  is over — once Claude Code took that message (`owned::
  took_first_message`; a launch whose first message cannot be written
  fails, `ControlRegistry::spawn`).
- **What a resume cannot reach stays paused.** When the limit's resume
  (or the hand-over of a dismissed pause's held messages) reaches nothing
  — its folder gone, its process ending first — the session stays paused
  in a pause of its own that Mother Claude makes (`keep_unreached`:
  `PauseKind::Manual`, `kept`; a pause that holds the session already
  takes it instead), with what stopped, the messages held and why, until
  its *Resume* or a message. Like a pause by hand it holds nothing else:
  `capacity::admit` does not count it. Its own *Dismiss pause* hands the
  messages over first and, while nothing reaches the session, answers
  `409 confirm_drop` until the person chooses to drop them
  (`DELETE /api/usage-guard/pauses/{id}?drop=true`).

The last decision per (project, role) is kept with its reasons (a waiting one
for 10 minutes after its last ask, a started one for 2 minutes), and the role
sessions teams reports running are kept while they live. That is how
Teams › Capacity shows who waits and why without knowing the teams code.

A team role that runs on another computer (docs/TEAMS.md "A role on another
computer") is admitted by **that** computer, with its own settings and every
role session it runs — its own teams' and the ones it runs for others
(`RunningWorker::for_machine`, the lead's computer's name) — and counts only
there: its Teams › Capacity lists it *for <the lead's computer>*. The lead's
computer never counts it, and lists it apart on its own Teams › Capacity,
under *On your other computers* (`remoteRoles`: where it runs, whether it
runs or waits there, with that computer's last reasons) — as its team page
does. The router still chooses its model and effort on the lead's computer.

## Routing: which model and effort

In order of precedence:

1. **What you chose for the task** (`TaskFacts.userOverride`: `model` on
   `POST` or `PATCH /api/teams/{id}/tasks…`; no page asks for it): always
   wins, Fable included. Reason: "set by you".
2. **What you chose for its role in that team** (`TaskFacts.roleChoice`: a
   model, an effort or both, as the team started or since;
   [TEAMS.md](TEAMS.md#what-a-role-runs-with)), the lead's too. It holds for
   every task of the role, whatever its class, its failed gates or a budget
   say. What you left open is chosen by the rest: beside a model of yours only
   the effort (the nearest that model takes), beside an effort of yours only
   the model. Reasons: "chosen by you for this role", "the model chosen by you
   for this role; the effort: …".
3. **Escalation**: the task's own steps (`TaskFacts.escalation`) or its class's
   steps in this project, whichever is higher, climb the ladder from the base
   choice (the highest rung at or below it). The ladder climbs effort before
   model. Fable rungs are skipped unless `fableOnEscalation`.
4. **The budget gate**, for Opus-tier work (Opus and Fable): while the account's
   Opus weekly window (`seven_day_opus`; the weekly window when the plan has no
   Opus one) is at `opusGatePct` or more, or the project's daily budget is
   `budgets.nearPct` spent, the task runs on `gateChoice` (Sonnet at high
   effort). Fable from anything but a choice of yours (1, 2) runs as Opus at
   the same effort. Escalation (3) comes before the gate: a task that failed
   its gates keeps the stronger model.
5. **The task class** → the policy's model and effort.
6. **The role's default** — what its template names —, else Sonnet at medium.

A team that wants a first version soon (docs/TEAMS.md) works at high effort at
most: `TaskFacts.effortCap` lowers what 3 to 6 chose, never an effort you
chose.

`router::would_choose` says the same of a team nobody started yet, and notes
no decision: the start sheet shows it for each role (`POST /api/teams/models`,
docs/TEAMS.md).

Default policy (`routing-policy.json`, the plan's first template):

| Classes | Model · effort |
|---|---|
| plan, architecture, review | Opus · high |
| implement, test, fix, ops | Sonnet · medium |
| search, summarize, classify | Haiku · low |
| other | the role's default |

Ladder: Haiku·low → Haiku·high → Sonnet·medium → Sonnet·high → Opus·high →
Opus·xhigh → (Fable·high, only with `fableOnEscalation`). Fallbacks
(`--fallback-model`): opus → sonnet, fable → opus. A family never falls back
to itself, and a role session's fallbacks leave out the model it runs on:
Claude Code refuses to start when a fallback is its main model.

**The models are Claude Code's own list** (`claude/model_list.rs`), never one
of ours: it names the ones the account can choose in its answer to
`initialize`, before any message, so asking costs no tokens. The plan-usage
helper asks, outside of any project, when a form needs the list and the last
one is over 6 hours old. A session names one too as it starts, which its
folder's settings may shorten (`availableModels`): it serves until the helper
answered, and for an account whose own settings name another provider or an
API key, which the helper does not load. `GET
/api/defaults?account=<id>` serves it (`models`, each with its `efforts` and
whether it is `older`; `modelsRead: false` when Claude Code could not say:
then only the names every version takes). Wherever a model is chosen the
page offers a dropdown (`mc-model-select`): each model by its id
(`claude-opus-5-6`), then the names that always mean the newest of their kind
(`opus`, with the id each means now), then the older ones. One a policy or a
template names that is not listed stays, marked *(not offered)*: Claude Code
takes some it does not list, so nothing is refused for that.

**Escalation state** is learned from recorded outcomes (rebuilt from the log
at startup):

* every `gatesPerStep` (2) failed gates of a task (`gatePassed: false`) earn it
  one step, and the reason is recorded ("2 failed gates: escalated to 1 step");
  `router::escalation_for` returns them, and a team's launcher gives the
  higher of these and the task's own escalations as `TaskFacts.escalation`
  (a task sent back from review is such a failed gate);
* a task's escalation (from its gates, or an `Escalated` end) is that task's:
  its class in that project goes up one step only once **two** tasks of it
  escalated, with no `cleanToStepDown` clean completions between them (one hard
  task used to take every task of its kind with it, up to the top of the
  ladder: until v0.25.0);
* `cleanToStepDown` (2) clean completions of the class (done, gate not failed,
  never escalated) take the class one step back down.

Every decision carries its reason; the last 50 are on Teams › Capacity. The
policy is edited on the desktop (validated: known models and efforts, each
rung above the one before, the gate cheaper than Opus) and reset by removing
the file.

## Task classes for tasks without one

`classify::classify` (the default): whole-word keywords in the title (counted
twice) and the goal; the most hits win, ties to the more specific class (fix
before implement). No keyword: `other`, which runs on the role's default.

The optional **Haiku classifier** (`haikuClassifier`, off by default, desktop
only): `classify::classify_task` asks `claude-haiku-5-5` (thinking off, effort
low, 16 tokens, one class name) through the bridge's direct Messages API client
— the existing path that already calls Claude — so it needs an Anthropic API
key (`ANTHROPIC_API_KEY` when Mother Claude starts). Its calls, tokens and
estimated cost are counted and shown. Any failure falls back to the keywords,
saying why.

## Outcomes, costs and reports

`record_outcome` stores each end in `<app data dir>/outcomes.jsonl` (0600, one
record per line; at 4 MB it becomes `outcomes.1.jsonl`, the one before is
dropped; 20,000 kept in memory). Three seconds later, off the runtime, it
joins the end with the session's token usage: the main and subagent
transcripts the index found, read a line at a time, every API message counted
once (the last record's usage, the first record's time) when it started
between `startedAt` and `endedAt` + 5 s. A team's task is recorded round by
round: `startedAt` is the assignment that began the round (the board's
`roundStartedAt`), so a task sent back and done again never counts the rounds
before it twice. The record is stored again with the
usage, the estimated cost, the window share and a note when something is
missing ("no transcript found", "part of the transcript could not be read",
messages on a model without a price).

**Prices** (`claude/pricing.rs`, first-party per MTok, input / output, cache
read; cache writes 1.25× input for 5 minutes, 2× for 1 hour): Fable 5.2
$8 / $40 / $0.20, Opus 5.6 and 5.5 $4 / $20 / $0.20, Sonnet 5.6 and 5.5
$2 / $10 / $0.10, Haiku 5.5 $0.10 / $0.50 / $0.01 for prompts up to 100K
tokens and $0.50 / $2.50 / $0.05 beyond; fast mode twice its model's card
(Fable 5.2, Opus 5.6, 5.5 and 5; another speed is priced on the standard
card and counted as an estimate); ×1.1 for US-only inference, $0.01 per web
search.
**Every dollar figure is an estimate.** On plan accounts (Pro, Max, Team) the
work is paid in usage windows; their dollars are what it would have cost
through the API.

**Window share** (plan accounts): how far the account's 5-hour window moved
while the task ran, times the task's part of what the account spent then —
`(pct_end − pct_start) × min(1, task_cost / account_spend_in_between)`, from a
per-account series taken once a minute. Unknown when the window started over,
did not move, or the app was not running when the task began.

**Report** (`GET /api/routing/report?days=`, and CSV): every task end is an
attempt in the group of the model and effort it ran on; the per-class rows add
every attempt of the class up (what a completed task cost all told, cascades
included). Its *CSV* (the groups) and *Every task* (each end) are saved where
the desktop's system Save dialog says (`save_file`, as a template's export:
docs/TEAMS.md "A template to and from a file"), downloaded in a browser, and
stay ready to copy.

| Figure | Meaning |
|---|---|
| tasks / completed / failed / escalated / cancelled | task ends by result |
| est. cost, per completed | estimated USD of the ends with usage; ÷ completed |
| tokens each | all tokens (input, output, cache reads and writes) ÷ completed |
| cache hits | cache reads ÷ all input tokens (input + cache reads + cache writes) |
| escalation rate | escalated ends ÷ all ends |
| gate pass rate | passed ÷ gates run |
| first review | of the completed tasks a review accepted (`reviewed`), the ones accepted at their first round (`firstPass`, and `firstPassRate`), and the rounds the rest were sent back (`sentBack`): read from each end's `review_round`, so no field of the contract was added; the CSV's last four columns |
| window share per completed | estimated 5-hour window points ÷ completed |

A team's cost by goal and how one of its goals went join these ends with
its board at each read — which goal a task was for, its verdicts, how
often it needed the user (`neededYou`) — and keep nothing of their own
(docs/TEAMS.md "Activity and cost", "How a goal went"): the scheduler's
records stay as they are.

## Budgets

Estimated dollars; alerts at `budgets.nearPct` (80 %) and 100 %, as a desktop
notice and a push notification (`alerts.desktop`, `alerts.push`); each budget
alerts once per threshold (a project's once per threshold per day).

* **A project per day** (`budgets.projects[folder]`, else
  `budgets.projectDailyUsd`; none by default): what every session in the
  project's folder (worktrees under it included, and the project's copies)
  spent since local midnight — the sessions' `costToday`. At 100 % no more workers start there (the lead
  still does); from the near threshold Opus work there runs on Sonnet.
* **A role session** (`budgets.roles[role]`, else `budgets.sessionUsd`, $5):
  `session_cap_usd` is the `--max-budget-usd` the launcher passes on accounts
  that pay per token; Claude Code enforces it with its own client-side
  estimate. Watched here from the session's cost since teams first reported
  it; on plan accounts it is shown, not enforced.
* **A task** (`budgets.taskUsd`, none by default): live when the task was
  reported with `task_started`, else checked when it ends.

**Who pays per token**: your setting (`billing[account]`), else the account's
sign-in (`claude auth status`): a cloud provider, an API key or a Console
sign-in pay per token; a claude.ai plan and a `setup-token` account pay
through the plan's windows; anything else is not known (no cap passed).

## Settings (`<app data dir>/scheduler.json`, 0600)

| Key | Default | |
|---|---|---|
| `userCap` | 3 | role sessions at once, the lead not counted (1–16) |
| `projectCap`, `projectCaps` | 4, {} | per repository (1–16) |
| `reserveMb` | 2048 | memory always free |
| `sessionMb` | null | per role session; null: measured |
| `leadOnlyPct`, `stopPct` | 85, 95 | the 5-hour thresholds |
| `opusGatePct` | 85 | the Opus weekly gate |
| `budgets` | see above | `projectDailyUsd`, `projects`, `taskUsd`, `sessionUsd` (5), `roles`, `nearPct` (80) |
| `alerts` | desktop and push | |
| `needsReminderMinutes` | 60 | how long a team's need waits before its one reminder push (0 never, at most 1,440; docs/TEAMS.md "What needs you") |
| `unansweredMinutes` | 10 | how long what Claude Code asks a role that runs without permission prompts all the same waits for you, before the role is told no (0: as long as it takes, at most 1,440; docs/TEAMS.md "A question nobody answers") |
| `spreadTeams` | false | new teams spread their workers over the user's computers unless their start says otherwise (docs/TEAMS.md "Where a role runs") |
| `haikuClassifier` | false | desktop only |
| `billing` | {} | account → `perToken` / `plan`; desktop only |

Read field by field (a bad value keeps its default; unknown keys are kept); an
update names only what changes (`null` turns an optional cap off, maps are
replaced whole) and is refused with the field that is wrong.

## HTTP

| Route | Who |
|---|---|
| `GET /api/host`, `GET /api/capacity` | any signed-in caller |
| `PUT /api/capacity/settings` | the desktop or a paired device (never the local-script token); `haikuClassifier` and `billing` desktop only; a device's change is named on the desktop |
| `GET /api/routing/policy` | any signed-in caller |
| `PUT`, `DELETE /api/routing/policy` | the desktop |
| `GET /api/routing/report`, `/api/routing/report.csv?rows=groups\|outcomes` | any signed-in caller |
| `POST /api/routing/classify {title, goal, haiku?}` | any signed-in caller; `haiku: true` the desktop or a paired device, and only when it is on |
| `GET /api/usage-guard` (the settings and the pauses, now and the last ten) | any signed-in caller |
| `PUT /api/usage-guard/settings {enabled?, thresholdPct?, autoResume?, bufferSecs?, includeElsewhere?}`, `POST /api/usage-guard/resume {pause?}`, `POST /api/usage-guard/pauses/{id}/hold {hold}`, `DELETE /api/usage-guard/pauses/{id}` | the desktop or a paired device (never the local-script token); a device's change is named on the desktop |
| `GET /api/sessions/{id}/pause` (what runs in it), `POST /api/sessions/{id}/pause {now?, background?, confirmed?}`, `POST /api/sessions/{id}/resume` | any signed-in caller, as the Interrupt button; a peer with `view` to read, `control` to pause or resume; a device's pause or resume is named on the desktop |

## Tuning

1. Run on the defaults for a while; thresholds change on data, not hunches.
2. Read the **per-class** rows first: what a completed task costs all told,
   escalations included. A cheaper model that escalates often is not cheaper.
3. Try **effort before model** (Anthropic's guidance): the top model at a lower
   effort often beats a cascade, and one model keeps one prompt cache (caches
   are model-scoped; the cache-hit column shows what a cascade loses).
4. A class that escalates a lot: give it the rung it ends up on. One that never
   fails its gate: try a rung lower and watch the gate pass rate.
5. On plan accounts watch the window share per completed task; on
   pay-per-token accounts the dollars and the session cap.
6. Turn the Haiku classifier on only when tasks often arrive without a class
   and the keywords misjudge them; its cost is shown.
