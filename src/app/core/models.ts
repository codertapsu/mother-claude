// TypeScript mirror of the server's API contract (design contract v1, §2.6,
// §2.8, §4, §6). The server emits camelCase JSON; Rust structs live in
// src-tauri/src/claude/model.rs (+ server/pairing.rs, remote.rs, push.rs).
//
// Every field the server may omit is optional here, and consumers must treat
// unknown enum values gracefully — the backend reads undocumented Claude Code
// internals, so values drift.

// ─────────────────────────────────────────────────────────── 4.1 Sessions

/** `background`: no turn runs, but the session resumes by itself — work it
 * started still runs (activity `background`), or a `/loop` wakeup or cron
 * job will wake it (activity `scheduled`). Not done; takes messages like
 * `idle`. */
export type SessionStatus =
  'working' | 'waiting' | 'background' | 'idle' | 'starting' | 'ended' | 'failed' | 'stopped';

export type Surface =
  | 'vscode'
  | 'terminal'
  | 'tmux'
  | 'desktop'
  | 'jetbrains'
  | 'background'
  | 'mother-claude'
  /** A ChatGPT conversation, which Mother Claude runs (docs/CHATGPT.md). */
  | 'chatgpt'
  | 'sdk'
  | 'unknown';

/** Whose session it is, when it is not Claude's (docs/CHATGPT.md). */
export type Assistant = 'chatgpt';

/** What a ChatGPT conversation may do on its computer: look at its folder,
 * work in it (it asks for more), or everything, asking nobody. */
export type ChatGptAccess = 'read' | 'folder' | 'full';

export type ActivityKind =
  | 'thinking'
  | 'tool'
  | 'waiting'
  | 'delegating'
  | 'background'
  | 'scheduled'
  | 'compacting'
  | 'retrying'
  | 'idle'
  | 'starting'
  | 'ended';

/** "What is it doing right now" (§3.5). `since` is epoch ms. */
export interface Activity {
  kind: ActivityKind;
  /** Server-built human label, e.g. "Running Bash". */
  label: string;
  tool?: string;
  /** Salient detail, e.g. the command or the file path (≤ 120 chars). */
  detail?: string;
  since?: number;
  /** `scheduled`: when the wakeup or job is due (epoch ms); absent for a
   * recurring job whose next run isn't known. */
  resumesAt?: number;
}

export interface Usage {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  thinking?: number;
}

export interface ContextFill {
  used: number;
  window: number;
  /** 0..100 */
  pct: number;
}

export interface TodoSummary {
  total: number;
  done: number;
  inProgress: number;
  activeForm?: string;
}

export interface AgentCounts {
  running: number;
  total: number;
  workflowsRunning: number;
  backgroundRunning: number;
}

export type ControlChannel = 'owned' | 'hooks' | 'tmux' | 'pty' | 'none';

/** A button the UI can offer next to a limitation (design §10 B2). */
export type LimitAction =
  | 'install-foreign-control'
  | 'reload-plugins'
  | 'continue-owned'
  | 'fork'
  | 'open-terminal'
  | 'open-on-desktop';

/** One thing a session can't do from here, why, and what would fix it. */
export interface CapLimit {
  /** Machine code, e.g. `no_hooks`, `foreign_model`. */
  code: string;
  /** One human sentence. */
  text: string;
  action?: LimitAction;
}

/** What this dashboard can do with a session (§4.1, computed by §5.5; shape
 * per the §10 amendments). New fields are read defensively: an older server
 * may omit them (see shared/caps.ts). */
export interface ControlCaps {
  channel: ControlChannel;
  /** relay = delivered through hooks or tmux, not straight into the CLI. */
  message: 'direct' | 'relay' | 'none';
  approve: boolean;
  answer: boolean;
  interrupt: 'immediate' | 'next-tool' | 'none';
  setModel: boolean;
  setMode: 'any' | 'on-prompt' | 'none';
  setEffort: boolean;
  slashCommands: boolean;
  attachImages: boolean;
  stopTask: boolean;
  fork: boolean;
  continueOwned: boolean;
  lifecycle: { stop: boolean; respawn: boolean; rm: boolean };
  /** Hook events arrived from this session's current process. */
  hooksActive: boolean;
  /** `sync` renames everywhere; `alias` only inside Mother Claude. */
  rename: 'sync' | 'alias' | 'none';
  /** A terminal view (tmux capture / background log) exists. */
  terminal: boolean;
  /** Raw keys can be sent (tmux only). */
  keys: boolean;
  /** `inline` = images as content blocks; `path` = files as @ paths. */
  attach: 'inline' | 'path' | 'none';
  /** How approvals reach the CLI. */
  approveVia: 'control' | 'hook' | 'keys' | 'none';
  /** An idle session can be woken to take a message now (else it waits
   * for its next stopping point). */
  wake: boolean;
  /** Ultracode can be switched on and off from here (live owned sessions
   * whose model and workspace can run it). Absent on older servers. */
  setUltracode?: boolean;
  /** Thinking can be switched on and off from here (live owned sessions).
   * Absent on older servers. */
  setThinking?: boolean;
  /** An earlier run of Mother Claude started this live session (before an
   * update or a restart): nothing reaches it now, but it can be taken over
   * here — its old process stops, the same session goes on
   * (`POST /sessions/{id}/take-over`). Absent from older servers. */
  takeOver?: boolean;
  /** What doesn't work, why, and the fix. */
  limits: CapLimit[];
  /** @deprecated pre-amendment free-text notes; read via capLimits(). */
  notes?: string[];
}

export interface ModelRef {
  id: string;
  label: string;
  contextWindow?: number;
}

export interface PrLink {
  number: number;
  url: string;
  repo?: string;
}

export interface SessionError {
  kind: string;
  text: string;
  at: number;
}

/** Where a session's `effort` came from:
 * - `applied`   what Claude Code resolved and sends (owned sessions);
 * - `observed`  the effort of the latest request (transcript or hooks);
 * - `requested` what Mother Claude asked for, not confirmed yet (owned);
 * - `launch`    the `--effort` flag the process was started with. */
export type EffortSource = 'applied' | 'observed' | 'requested' | 'launch';

/** `unavailable`: requested, but the model or workspace can't run it. */
export type UltracodeState = 'on' | 'off' | 'unavailable';

/** Where `ultracode` came from: Claude Code's resolved settings (owned),
 * the transcript as of the last message sent (Claude Code notes ultracode
 * only then), the launch flags, or what Mother Claude asked an owned session
 * for and Claude Code hasn't confirmed yet (after a switch, or a model change
 * it may not run with). */
export type UltracodeSource = 'applied' | 'transcript' | 'launch' | 'requested';

/** Why `ultracode` is not known:
 * - `no-prompt`   no message sent yet (Claude Code notes it only then);
 * - `restarted`   the session restarted since its last message: a restart
 *                 turns ultracode off (VS Code doesn't switch it back on), so
 *                 `ultracodeBefore` is only what it was before;
 * - `reading`     the session's history is still being read;
 * - `compacted`   a manual `/compact` hid what Claude Code noted;
 * - `unsupported` the session's Claude Code version doesn't note it. */
export type UltracodeUnknown = 'no-prompt' | 'restarted' | 'reading' | 'compacted' | 'unsupported';

/** A session's thinking setting. Nothing in Claude Code reports it back, so
 * `source` says how it is known:
 * - `control`  what Mother Claude set (owned sessions);
 * - `launch`   the process's launch flags (VS Code and the terminal can
 *              switch it later without anyone seeing);
 * - `default`  Claude Code's default for the model and the user's settings. */
export interface ThinkingState {
  mode: 'adaptive' | 'on' | 'off';
  source: 'control' | 'launch' | 'default';
  /** Token budget (`on`; adaptive models ignore it). */
  budget?: number;
}

/** The role a session plays in a team that runs on its computer. */
export interface SessionRole {
  /** The team's id and label. */
  team: string;
  label: string;
  /** The role's id and title. */
  role: string;
  title: string;
}

/** What `POST /sessions/{id}/mode` answers of the role the session plays:
 * whether it keeps the mode, and why not. */
export interface ModeResult {
  role?: { kept: boolean; code?: string; message?: string };
}

export interface SessionSummary {
  id: string;
  name: string;
  /** Absent: Claude's. */
  assistant?: Assistant;
  /** A ChatGPT conversation's: what it may do. */
  access?: ChatGptAccess;
  /** It is a role of a team, whose guard answers what it asks to change:
   * its access is not anybody's to change. */
  accessFixed?: boolean;
  /** A ChatGPT conversation's: the Claude session it went on in when its plan
   * was used up, and when that opens again as it was known then. `now`: what is
   * said to it goes there. */
  wentOn?: { session: string; at: number; until?: number; over?: boolean; now?: boolean };
  /** The role it plays in a team that runs on its computer: stopped, it
   * goes on as that role. */
  role?: SessionRole;
  title?: string;
  projectName: string;
  cwd: string;
  surface: Surface;
  kind?: string;
  entrypoint?: string;
  owned: boolean;
  live: boolean;
  status: SessionStatus;
  waitingFor?: string;
  activity: Activity;
  model?: ModelRef;
  /** The best-known effort level (`low`…`max`; see `effortSource`). */
  effort?: string;
  effortSource?: EffortSource;
  /** Absent = unknown (see `ultracodeUnknown`). */
  ultracode?: UltracodeState;
  ultracodeSource?: UltracodeSource;
  /** `transcript`: when the last message was sent (ms); the value holds as
   * of then. */
  ultracodeAt?: number;
  /** Why `ultracode` is unknown (absent when it is known; older servers
   * never send it). */
  ultracodeUnknown?: UltracodeUnknown;
  /** `restarted`: the value as of the last message before the restart, and
   * when that was (ms). */
  ultracodeBefore?: 'on' | 'off';
  ultracodeBeforeAt?: number;
  thinking?: ThinkingState;
  /** The last thinking block in the main transcript (ms). */
  lastThinkingAt?: number;
  /** True only when fast mode was seen on the latest request, or applied. */
  fast?: boolean;
  permissionMode?: string;
  gitBranch?: string;
  prLink?: PrLink;
  startedAt?: number;
  lastActivityAt?: number;
  pid?: number;
  jobId?: string;
  version?: string;
  tmuxPane?: string;
  usage: Usage;
  costUsd?: number;
  /** The cost came from Claude's own final `cost-state` record. */
  costFinal?: boolean;
  /** Priced cost written since local midnight (absent when none). */
  costToday?: number;
  context?: ContextFill;
  messageCount: number;
  /** ≤ 240 chars */
  lastPrompt?: string;
  /** ≤ 240 chars */
  lastMessage?: string;
  todos?: TodoSummary;
  agents: AgentCounts;
  queued: number;
  /** Just enough to render list rows and quick actions; the full items come
   * from `GET /inbox`, `GET /sessions/{id}` (`pendingDetail`) and `pending`
   * frames (see PendingService). */
  pending: PendingPreview[];
  lastError?: SessionError;
  remoteControl?: boolean;
  control: ControlCaps;
  /** `costUsd` is an estimate: some usage ran in another speed tier or had
   * no known price. */
  costEstimated?: boolean;
  /** Lifetime usage and cost are still being counted (a live transcript was
   * read from its tail first; the full pass runs in the background). */
  usagePartial?: boolean;
  /** The CLI's own session name (pidfile `name`). */
  cliName?: string;
  /** The Claude account it runs (or ran) under. Absent while only the
   * Default account exists (docs/ACCOUNTS.md §4.4). */
  account?: AccountRef;
  /** The account it switches to once its turn ends (docs/ACCOUNTS.md
   * §15.1; read with `switchingToOf`, switch-account.ts). */
  switchingTo?: unknown;
  /** Another computer's session: the id of the computer it runs on, which
   * this app stamps on what that computer's frames carry; absent for this
   * computer's own (docs/PLAN-MACHINES.md §6.1). */
  machine?: string;
  /** The other computer it lives on now, when its lease names one
   * (docs/PLAN-MACHINES.md §5.7): this copy is read only and it runs there.
   * Absent while it lives where this summary comes from. */
  livesOn?: LivesOn;
  /** Its browser tabs (docs/BROWSER.md): absent when it never used the
   * browser where it runs. The tabs themselves: `GET
   * /api/sessions/{id}/browser`. */
  browser?: SessionBrowser;
  /** Its scheduled prompts (`claude::schedule`): how many will send, the
   * soonest, whether one waits, how many are paused. Absent when none keeps
   * a time. */
  scheduled?: { count: number; nextAt?: number; waiting?: boolean; paused?: number };
  /** How a pause holds it (`claude::usage_guard`): near a plan limit, or
   * paused by hand. Absent while nothing holds it. Read with
   * `sessionPaused` (usage-guard.ts). */
  paused?: SessionPaused;
  /** It was running when the computer or Mother Claude restarted, and
   * nobody has continued or dismissed it since (`claude::restarts`): it
   * stays in the list until then (or for the days chosen in Settings ›
   * Session list). Absent otherwise, and always while it runs. */
  restart?: RestartStop;
}

/** What stopped a session a restart stopped (`claude/model.rs`
 * `RestartStop`), and the settings it ran with, for a *Continue* as it ran. */
export interface RestartStop {
  /** When Mother Claude found it stopped (ms). */
  at: number;
  /** `computer`: the computer restarted; `app`: Mother Claude did (quit,
   * updated, crashed). */
  cause: 'computer' | 'app';
  model?: string;
  effort?: string;
  permissionMode?: string;
}

/** How a pause holds a session (`claude/model.rs` `PausedSummary`). */
export interface SessionPaused {
  /** The pause (`up_…`). */
  pause: string;
  /** `limit`: near a plan limit; `manual`: someone paused it. */
  kind: 'limit' | 'manual';
  /** `pausing`: it waits for a safe moment; `stopped`: its work was
   * stopped; `held`: its scheduled run waits; `paused`: between turns,
   * nothing stopped. */
  state: 'pausing' | 'stopped' | 'held' | 'paused';
  /** When it paused, or was asked to (ms). */
  since: number;
  /** When it resumes by itself (a limit's reset plus the buffer); absent:
   * it waits for someone. */
  resumeAt?: number;
  /** A limit's: the window's use then, its key and label. */
  pct?: number;
  window?: string;
  label?: string;
  /** Paused by hand: by whom. */
  by?: string;
  /** Pausing: the step it waits for ("Bash: Run the tests"), since when. */
  step?: string;
  stepSince?: number;
  /** Pausing through the plugin's hooks: it stops at its next tool call. */
  nextTool?: boolean;
  /** What stopped (the turn, agents, workflows), in Mother Claude's words
   * (English: `doingText` says it in the page's language). */
  doing?: string[];
  /** Held: its scheduled run, and when it is due. */
  run?: string;
  runAt?: number;
  /** Messages queued behind its turn when it paused: held, handed over
   * when it goes on (absent: none). */
  messages?: number;
  /** Paused by hand: its background agents and workflows finish their
   * work (`wait`) or stopped with it (`stop`). */
  background?: 'wait' | 'stop';
  /** Mother Claude keeps it paused: a resume reached nothing, so what it
   * was to carry waits for *Resume* or a message. */
  kept?: boolean;
  /** Why its last resume reached nothing, if one did not. */
  error?: string;
}

/** A session's browser use (`claude/model.rs` `SessionBrowser`). */
export interface SessionBrowser {
  /** The tabs of its groups the desktop knows a page of, in every browser. */
  tabs: number;
  /** The name of the browser it works in now. */
  browser: string;
  /** Its tab group's colour (Chrome's names); absent while stopped. */
  color?: string;
  connected: boolean;
  /** Stopped by the user: its browser actions are refused until then (ms). */
  stoppedUntil?: number;
  /** The other browsers it has tabs in, by name (`browser` is the one its
   * commands without a tab go to). */
  others?: string[];
  /** How many of its tabs are in private (incognito, InPrivate) windows. */
  privateTabs?: number;
}

/** The computer a session lives on, as the computer that sent the summary
 * names it (`claude/model.rs` `LivesOn`). */
export interface LivesOn {
  /** Its machine id. */
  machine: string;
  /** Its name as that computer shows it. */
  name: string;
  /** Since when (ms). */
  since: number;
  /** The lease's epoch. */
  epoch: number;
}

// ─────────────────────────────────────────── 4.2 Pending items & responding

export interface QuestionOption {
  label: string;
  description?: string;
}

export interface Question {
  question: string;
  header?: string;
  options: QuestionOption[];
  multiSelect: boolean;
}

export interface PermissionSuggestion {
  index: number;
  label: string;
  kind: string;
  destination?: string;
  /** Persists beyond this session (settings file) — dangerous. */
  standing: boolean;
  raw: unknown;
}

/** What a remembered answer allows: a session's tool call, a command a
 * session runs on another computer, a task it hands to one, or talking to
 * other sessions (reading, messaging, asking, starting them). */
export type GrantKind = 'tool' | 'run' | 'task' | 'sessions' | 'unasked';

/** Where a remembered answer applies: this session only, every session of
 * its project, or every project on the computer (a run's or a task's: every
 * project here, on that computer). */
export type GrantScope = 'session' | 'project' | 'computer';

/** What a pattern means: the first words of a command, files relative to
 * the project (a glob), a site, or — talking to other sessions — the other
 * session of a permission between two sessions (its id). */
export type PatternKind = 'command' | 'path' | 'domain' | 'session';

/**
 * A permission card's offer to remember the answer (`PendingItem.grant`):
 * present when Mother Claude can. `blocked` says why nothing can be
 * remembered (a dangerous action): then only *Allow once*.
 */
export interface GrantOffer {
  kind: GrantKind;
  /** A tool's: `Bash`, `PowerShell`, `Edit` (also Write, MultiEdit,
   * NotebookEdit), `Read` (also Glob, Grep, LS), `WebFetch`, `WebSearch`, or
   * any other exact tool name. */
  tool?: string;
  /** What its patterns mean; absent: it takes none. */
  patterns?: PatternKind;
  /** Patterns to start from (`cargo test`, `src/**`, `docs.rs`). */
  suggested?: string[];
  session: string;
  sessionName?: string;
  /** Absent: the session has no project folder. */
  project?: string;
  projectName?: string;
  /** A run's or a task's: the computer it runs on. */
  machine?: string;
  /** A run's or a task's: that computer's name; a tool's: the name of the
   * computer the session runs on (its `machine` absent) — "Everywhere on
   * MacBook" when that is another computer's session. */
  machineName?: string;
  blocked?: string;
  /** Talking to other sessions, on a card that is dangerous because the
   * session it talks to runs without permission prompts: what it remembers
   * covers those too, so every choice needs the dangerous right. */
  ungated?: boolean;
  /** Talking to other sessions, on a card between Claude and ChatGPT: what
   * it remembers covers words that go from one to the other too. */
  crossing?: boolean;
  /** Talking to other sessions: the session on this computer it talks to,
   * offered as *with this session only* (both ways). */
  with?: TalkWith;
  /** Claude Code itself asks a session in Bypass permissions: its session,
   * or its project's, need not be asked at all (`RememberChoice.never`), also
   * where `blocked` says that nothing else can be remembered. */
  unasked?: boolean;
  /** … nor the team on this computer its session plays a role in
   * (`PUT /api/teams/{id}/unasked`). */
  team?: { id: string; label: string };
}

/** The other session of a permission between two sessions. */
export interface TalkWith {
  id: string;
  name: string;
  /** One of the two runs without permission prompts: remembering it covers
   * that, and needs the dangerous right. */
  ungated?: boolean;
}

/** `remember` on an allow: keep the answer as a permission (1–20 patterns,
 * only when the offer takes them; talking to other sessions: the offer's
 * `with.id`, for *with this session only*). A project or the whole
 * computer — or anything `ungated` — needs the dangerous right; this
 * session is open to anyone who may answer. */
export interface RememberChoice {
  scope: GrantScope;
  patterns?: string[];
  /** *Never ask*: nothing Claude Code still asks in Bypass permissions, for
   * this session or its project (only where the offer says `unasked`; always
   * the dangerous right). */
  never?: boolean;
}

export type PendingKind = 'permission' | 'question' | 'plan' | 'elicitation';

/** observed = seen on disk, not answerable from here; browser = a browser
 * action waiting for approval (docs/BROWSER.md). */
export type PendingSource =
  | 'owned'
  | 'hook'
  | 'bridge'
  | 'sidecar'
  | 'observed'
  | 'browser'
  /** A command a session asks to run on another computer (Machines). */
  | 'machine'
  /** A session asks to read, message, ask or start another session
   * (docs/MCP.md "Sessions working together"). */
  | 'session'
  /** What a ChatGPT conversation asks before it goes beyond what it may
   * do (docs/CHATGPT.md). */
  | 'chatgpt';

export interface PendingItem {
  id: string;
  sessionId: string;
  kind: PendingKind;
  source: PendingSource;
  toolName?: string;
  toolUseId?: string;
  agentId?: string;
  agentType?: string;
  title: string;
  detail?: string;
  input?: unknown;
  questions?: Question[];
  /** Markdown (ExitPlanMode). */
  plan?: string;
  suggestions: PermissionSuggestion[];
  dangerous: boolean;
  /** Why the server marked it dangerous (a sentence, for the card). */
  dangerousReason?: string;
  answerable: boolean;
  createdAt: number;
  /** When it is told no unless somebody answers before (epoch ms): a team's
   * role that runs without permission prompts, asked all the same. */
  declinesAt?: number;
  /** `input` was capped (4 KB) in this copy; `GET /sessions/{id}` has it all. */
  inputTruncated?: boolean;
  /** A permission Mother Claude can remember the answer to (*Allow for…*). */
  grant?: GrantOffer;
  /** Why it asks although its user never wants to be asked here: `own-data`,
   * `rule`, `hook`, `folders`, `tool`, `large`, `other` or `paused`
   * (`stillAsksText`). */
  stillAsks?: string;
}

/** The light copy of a PendingItem carried by every `sessions` frame. */
export interface PendingPreview {
  id: string;
  kind: PendingKind;
  title: string;
  /** ≤ 240 chars: the command, path, question or plan summary. */
  detail?: string;
  toolName?: string;
  agentId?: string;
  dangerous: boolean;
  answerable: boolean;
  createdAt: number;
  questionCount?: number;
  /** Options of a single single-select question (list quick actions). */
  quick?: { options: string[] };
  /** Tolerated: older servers embed full items (these then carry it). */
  sessionId?: string;
  source?: PendingSource;
}

/** A preview with its session filled in (the realtime store adds it). */
export type PendingRef = PendingPreview & { sessionId: string };

/** Why a pending item went away (`pendingResolved` frame). */
export type PendingOutcome =
  'allowed' | 'denied' | 'answered' | 'withdrawn' | 'expired' | 'cancelled';

export interface PendingResolvedBy {
  /** `permission`: one of your permissions allowed it, and nobody was asked. */
  kind: 'device' | 'desktop' | 'host' | 'timeout' | 'permission';
  /** Device name, or e.g. "Mac"; a permission's: the rule in a few words
   * ("commands like cargo test in shop"). */
  name?: string;
}

export type PermissionMode =
  'default' | 'acceptEdits' | 'plan' | 'auto' | 'bypassPermissions' | 'dontAsk';

/** `POST /api/sessions/{id}/respond` */
export interface RespondBody {
  requestId: string;
  decision: 'allow' | 'deny';
  /** Index into `suggestions` ("always allow"). */
  suggestion?: number;
  /** Deny feedback / plan feedback. */
  message?: string;
  /** AskUserQuestion: question → label (multi: comma-joined) or free text. */
  answers?: Record<string, string>;
  /** Plan approval → switch to this mode. */
  mode?: 'default' | 'acceptEdits' | 'plan' | 'auto' | 'bypassPermissions';
  /** Deny + stop the turn. */
  interrupt?: boolean;
  /** Elicitation: the form content (allow = accept, deny = decline). */
  content?: Record<string, unknown>;
  /** Allow, and keep the answer as a permission (`PendingItem.grant`). */
  remember?: RememberChoice;
}

// ──────────────────────────────────────────────────────────────── 4.3 Agents

export type AgentKind = 'subagent' | 'workflow-agent' | 'bash' | 'monitor' | 'teammate';
export type AgentStatus = 'running' | 'done' | 'failed' | 'stopped' | 'unknown';

export interface AgentInfo {
  id: string;
  kind: AgentKind;
  sessionId: string;
  parentId?: string;
  depth: number;
  type?: string;
  label: string;
  phase?: string;
  workflowRunId?: string;
  status: AgentStatus;
  background: boolean;
  model?: string;
  startedAt?: number;
  endedAt?: number;
  lastActivityAt?: number;
  activity?: Activity;
  tokens?: number;
  toolUses?: number;
  worktree?: string;
  toolUseId?: string;
  taskId?: string;
  canStop: boolean;
}

export interface WorkflowRun {
  runId: string;
  name: string;
  status: 'running' | 'completed' | 'failed' | 'killed';
  phases: { title: string; detail?: string }[];
  agents: { total: number; running: number; done: number; failed: number };
  startedAt?: number;
  durationMs?: number;
  taskId?: string;
  totalTokens?: number;
}

export interface Todo {
  content: string;
  status: 'pending' | 'in_progress' | 'completed';
  activeForm?: string;
}

export interface BackgroundTask {
  id: string;
  /** `machine`: a command it runs on another computer (Machines). */
  kind: 'bash' | 'agent' | 'workflow' | 'monitor' | 'machine';
  label: string;
  status: string;
  startedAt?: number;
  endedAt?: number;
  outputAvailable: boolean;
}

export interface QueuedMessage {
  id: string;
  text: string;
  createdAt: number;
  via: 'owned' | 'hook-busy' | 'hook-idle' | 'tmux';
  status: 'queued' | 'delivered' | 'cancelled' | 'failed';
  /** Can still be taken back (✕). */
  cancellable?: boolean;
}

export interface ChangedFile {
  path: string;
  added?: number;
  removed?: number;
}

/** `GET /api/sessions/{id}` (Rust `agents_detail`/`todos_detail` → camelCase). */
export interface SessionDetail extends SessionSummary {
  agentsDetail: AgentInfo[];
  workflows: WorkflowRun[];
  tasks: BackgroundTask[];
  todosDetail: Todo[];
  queuedMessages: QueuedMessage[];
  filesChanged: ChangedFile[];
  /** Full pending items (with complete `input`). */
  pendingDetail?: PendingItem[];
  /** Where its files are on the Mac (docs/ACCOUNTS.md §14.1), read with
   * `normalizeSessionFiles` (delete-data.ts). */
  files?: unknown;
}

// ─────────────────────────────────────────────────────────────── 4.4 UiEvent

export type UiEventKind =
  | 'prompt'
  | 'text'
  | 'thinking'
  | 'tool'
  | 'result'
  | 'image'
  | 'notice'
  | 'compact'
  | 'error'
  | 'task'
  | 'relayed'
  | 'todos'
  | 'question'
  | 'plan'
  | 'decision';

export interface UiEvent {
  /** `<record uuid>:<blockIndex>`: stable across REST pages, WS appends and
   * replays, so the client dedupes on it. */
  id: string;
  /** The assistant `message.id` (matches `stream` frames). */
  messageId?: string;
  ts?: number;
  role: 'user' | 'assistant' | 'system';
  kind: UiEventKind;
  text?: string;
  /** Whether the assistant ended its turn with this text, or went on after it;
   * absent when nothing says so. */
  endsTurn?: boolean;
  /** Set on events that belong to a subagent's own transcript. */
  agentId?: string;
  tool?: { id: string; name: string; summary: string; input?: unknown };
  result?: {
    toolUseId: string;
    isError: boolean;
    text?: string;
    patch?: { path: string; hunks: unknown[] };
    truncated?: boolean;
  };
  /** `ref` is an /api path; fetch it with ApiService.fetchMedia (needs auth). */
  image?: { mediaType: string; ref: string };
  todos?: Todo[];
  question?: { questions: Question[]; answers?: Record<string, string> };
  plan?: { text: string };
  task?: { taskId: string; status: string; summary?: string };
}

// ─────────────────────────────────────────────── 4.5 Requests and responses

export type SessionScope = 'active' | 'all';

export interface SessionsQuery {
  scope?: SessionScope;
  limit?: number;
  /** Opaque cursor from a previous page's `nextBefore`. */
  before?: string;
  /** The list's search: title, name, project, folder, branch, last prompt,
   * model, effort or id contains it, in any case. */
  q?: string;
  surface?: string;
  /** A project's name, as the list shows it. */
  project?: string;
  /** An account id. */
  account?: string;
  /** Only running sessions, or only those waiting on someone. */
  only?: 'live' | 'needs';
}

export interface SessionsPage {
  sessions: SessionSummary[];
  nextBefore?: string;
}

export interface TranscriptQuery {
  /** Opaque cursor (a byte offset) from a previous page's `before`. */
  before?: string;
  /** Only events after this `tail` cursor (the polling fallback). */
  after?: string;
  /** ≤ 300 */
  limit?: number;
  agent?: string;
}

/** Newest-last. `before` pages further back; `tail` is the live cursor for `sub{since}`. */
export interface TranscriptPage {
  events: UiEvent[];
  before?: string;
  tail: string;
  /** `after=` was too far behind for a bounded read: refetch the last page. */
  reset?: boolean;
}

export interface SessionAgents {
  agents: AgentInfo[];
  workflows: WorkflowRun[];
}

export interface FleetSession {
  sessionId: string;
  name: string;
  /** Running agents only, background shells and monitors included (kind
   * `bash`/`monitor`: they have output, not a transcript). */
  agents: AgentInfo[];
  workflows?: WorkflowRun[];
  /** The session's Claude account (absent while only the Default exists). */
  account?: AccountRef;
}

/** One account's part of the fleet summary. */
export interface AccountFleet {
  /** Its live sessions currently working. */
  working: number;
  /** Its live sessions that resume by themselves (older servers: absent). */
  background?: number;
  /** Its sessions with a request answerable from here. */
  needYou: number;
  /** Its live sessions. */
  live: number;
  /** Priced cost written since local midnight. */
  costToday: number;
}

/** "3 working · 7 agents running · 2 need you · $4.12 today". */
export interface FleetSummary {
  /** Live sessions currently working. */
  working: number;
  /** Live sessions between turns that resume by themselves (status
   * `background`; older servers: absent). */
  background?: number;
  /** Running subagents and workflow agents. */
  agentsRunning: number;
  workflowsRunning?: number;
  /** Running background shells and monitors. */
  backgroundRunning?: number;
  /** Sessions with a request answerable from here. */
  needYou: number;
  /** Priced cost written since local midnight, across sessions (the sum of
   * their `costToday`, not of their lifetime `costUsd`). */
  costToday?: number;
  /** The same per account id (absent while only the Default exists). */
  accounts?: Record<string, AccountFleet>;
}

export interface Fleet {
  sessions: FleetSession[];
  summary?: FleetSummary;
}

// ───────────────────── Plan usage (`GET /usage`, the `planUsage` frame)

export type PlanSeverity = 'normal' | 'warning' | 'critical';

/** One usage window of the Claude plan ("Current session", "Weekly · all
 * models", …), in display order. */
export interface PlanWindow {
  key: string;
  label: string;
  /** Percent used, 0–100 (can pass 100 over the limit). */
  pct: number;
  /** When the window starts over (ms). Past ⇒ it has reset: 0 %. */
  resetsAt?: number;
  severity?: PlanSeverity;
}

/** Pay-as-you-go usage beyond the plan. Amounts are in minor units. */
export interface PlanExtraUsage {
  enabled: boolean;
  usedMinor: number;
  limitMinor?: number;
  /** ISO 4217 code; absent when Claude Code sent none (or something else):
   * the amounts then have no known currency. */
  currency?: string;
  /** Decimal places of the minor unit (2 for USD). */
  decimals: number;
  /** 0–100. */
  utilization?: number;
}

/** The signed-in Claude account's plan usage (account-wide: every session
 * shares it). `available: false` ⇒ there is none to show (an API key, a
 * cloud provider, or a sign-in without the profile scope): hide the UI. */
export interface PlanUsage {
  available: boolean;
  windows: PlanWindow[];
  extraUsage?: PlanExtraUsage;
  /** When the shown numbers were produced (ms). */
  fetchedAt?: number;
  /** `live` a read of the account, `stream` a running session's report,
   * `cache` Claude Code's own last reading. */
  source?: 'live' | 'stream' | 'cache';
  /** A running session updated the 5-hour and weekly windows since (ms);
   * the other windows and extra usage are as of `fetchedAt`. */
  streamAt?: number;
  refreshing: boolean;
  /** The next scheduled read, the 30-minute one while nothing is active
   * included (absent: manual only, no dashboard connected live, or no plan
   * usage; older servers also leave it out while nothing is active). */
  nextRefreshAt?: number;
  /** Seconds between reads while a session is active: 0 (manual only),
   * 180, 300 (default) or 600. */
  intervalSecs: number;
  /** The last failure, one short sentence. */
  error?: string;
}

/** `GET /usage`: the Default account's usage as always, plus every other
 * account's under `accounts` (absent while only the Default exists). */
export type PlanUsageReply = PlanUsage & { accounts?: Record<string, PlanUsage> };

// ─────────────────────── Accounts (`GET /accounts`, the `accounts` frame)

/** `directory`: its own config directory and its own sign-in; `token`: a
 * long-lived token used with the Default account's directory
 * (docs/ACCOUNTS.md D1). The Default is a directory account. */
export type AccountKind = 'directory' | 'token';

/** What needs the user's attention on an account. */
export type AccountAttention = 'tokenMissing' | 'authFailed' | 'signedOut' | 'checkFailed';

/** Where a token account's `claude setup-token` run is. */
export type CaptureState = 'running' | 'captured' | 'failed' | 'timedOut' | 'cancelled';

/** A `setup-token` run as clients see it (never the token). */
export interface CaptureView {
  state: CaptureState;
  /** The sign-in page the CLI showed (only in the desktop's own reads). */
  url?: string;
  /** The terminal asks for the code the browser shows. */
  asksForCode: boolean;
  error?: string;
  startedAt: number;
  finishedAt?: number;
}

/** Where an account's sign-in is (docs/ACCOUNTS.md §15.2): `open` once its
 * link is known, `code` while the CLI asks for the code the browser shows
 * (back to `open` while a code typed is checked, or a new link is shown). */
export type SignInState = 'starting' | 'open' | 'code' | 'done' | 'failed' | 'cancelled';

/** `login`: `claude auth login` (the Default, a directory account);
 * `token`: `claude setup-token` (a token account). */
export type SignInKind = 'login' | 'token';

/** A sign-in as clients see it (never a token): its link only in the
 * desktop's own reads. The last run stays on the account after it ended. */
export interface SignInView {
  kind: SignInKind;
  state: SignInState;
  url?: string;
  /** The browser its link was last opened in (a login: the default one,
   * by the Mac itself). */
  opened?: SignInBrowser;
  startedAt: number;
  finishedAt?: number;
  error?: string;
  /** A code was typed in and Claude Code has not answered yet. */
  codeSent?: boolean;
  /** Why Claude Code turned the last code typed down, in its words. */
  codeError?: string;
  /** Counts the run's changes: of two reads of one run, the higher is the
   * later. */
  rev?: number;
}

/** Who signed in is not who signed in before, or is who another account
 * signed in as (docs/ACCOUNTS.md §15.3). */
export interface IdentityWarning {
  kind: 'changed' | 'same-as';
  /** `same-as`: that other account. */
  account?: string;
}

/** Where `POST /accounts/{id}/sign-in/open` opens the sign-in link. */
export type SignInBrowser = 'default' | 'chrome' | 'chrome-private' | 'edge-private';

export interface AccountView {
  /** `default` or `acc_` + 12 hex. */
  id: string;
  name: string;
  kind: AccountKind;
  isDefault: boolean;
  /** Its config directory (the Default's as resolved; none for a token
   * account, which uses the Default's). */
  dir?: string;
  /** `#rrggbb`. */
  color: string;
  createdAt: number;
  signedIn: boolean;
  email?: string;
  subscription?: string;
  authMethod?: string;
  authError?: string;
  attention?: AccountAttention;
  /** Claude refused its last turn for the account itself, until a turn of
   * it works. */
  refused?: AccountRefusal;
  /** When its sign-in ends. */
  expires?: AccountExpiry;
  checking: boolean;
  /** A browser sign-in (`claude auth login`) is being watched. */
  signingIn: boolean;
  /** A token account's token is in this Mac's secret store. */
  tokenStored: boolean;
  /** The hooks plugin in this account's directory, as last seen (the
   * Default's is Sessions started elsewhere's; a token account shares it). */
  hooksPlugin?: HooksPluginState | string;
  /** Live sessions (only in `GET /accounts` answers). */
  live?: number;
  capture?: CaptureView;
  /** A sign-in that runs, or the last one (docs/ACCOUNTS.md §15.2). */
  signIn?: SignInView;
  identityWarning?: IdentityWarning;
}

/** Claude refusing an account's turns for the account itself — its
 * subscription (a payment past due), a hold, a verification — until a turn
 * of it works: Claude Code's kind and words, and when (ms). */
export interface AccountRefusal {
  kind: string;
  message: string;
  at: number;
}

/** What an account's end is known from: `claudeCode` Claude Code's own end
 * of a browser sign-in; `tokenMade` a year after Mother Claude's own
 * `claude setup-token` made the token; `tokenSaved` a year after the token
 * was saved here, so at the latest (it may have been made before). */
export type ExpiryFrom = 'claudeCode' | 'tokenMade' | 'tokenSaved';

/** When an account's sign-in ends (ms), when that is known. */
export interface AccountExpiry {
  at: number;
  from: ExpiryFrom;
}

/** Which account new work runs under when nobody says. */
export interface AccountDefaults {
  newSession: string;
  bridge: string;
  /** Absolute project directory → account id; the longest match wins. */
  byProject: Record<string, string>;
}

/** "Copy sessions from `from` to `to` for Continue on without asking." */
export interface CopyConsent {
  from: string;
  to: string;
}

export type SecretStoreKind = 'keychain' | 'credentialManager' | 'files' | 'memory';

/** `GET /accounts` and the `accounts` frame. */
export interface AccountsView {
  accounts: AccountView[];
  defaults: AccountDefaults;
  copyConsent: CopyConsent[];
  /** Where tokens are kept on the Mac (absent when the value is unknown). */
  secretStore?: SecretStoreKind;
  /** The Mac can run `claude setup-token` itself. */
  tokenCapture: boolean;
}

/** The account chip a session carries. */
export interface AccountRef {
  id: string;
  name: string;
  /** `#rrggbb`. */
  color: string;
  kind: AccountKind;
}

/** `POST /accounts` (desktop only). A token is sent once, here or through
 * `POST /accounts/{id}/token`, and never comes back. */
export type NewAccount =
  | { name: string; kind: 'directory'; dir: string; color?: string }
  | { name: string; kind: 'token'; token?: string; color?: string };

/** `PATCH /accounts/{id}` (desktop only). */
export interface AccountPatch {
  name?: string;
  color?: string;
}

/** `GET /accounts/{id}/token` (desktop only). */
export interface TokenStatus {
  /** This build can run `claude setup-token`. */
  available: boolean;
  capture?: CaptureView;
  tokenStored: boolean;
}

/** The hooks plugin in an account's directory, as last seen: `installed`
 * (and on), `off` (installed, switched off), `missing`, `unknown`. */
export type HooksPluginState = 'installed' | 'off' | 'missing' | 'unknown';

// ──────────────── Data jobs: moves, copies, backups (`/data/*`, `/backup*`)

export type DataJobKind = 'move' | 'copy' | 'backup' | 'restore' | 'pull' | 'delete';
export type DataJobState = 'running' | 'done' | 'failed' | 'undone';

/** `GET /data/jobs/{id}`: a move, copy, backup, restore or pull. */
export interface JobView {
  id: string;
  kind: DataJobKind;
  state: DataJobState;
  startedAt: number;
  finishedAt?: number;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  error?: string;
  errorCode?: string;
  /** Until when Undo works (ms). */
  undoUntil?: number;
  /** The sessions it moved, copied or restored. */
  sessions: string[];
  /** The account whose backup set it used (backup, restore, pull). */
  account?: string;
  /** The accounts it moved or copied from and to (a restore: `to` is the
   * account it restored into). */
  from?: string;
  to?: string;
  /** A move or copy out of a storage, or into one: the storage ids, and
   * the set (docs/ACCOUNTS.md §13.4); between two storages `set` is the
   * source's and `toSet` the target's. */
  fromStorage?: string;
  toStorage?: string;
  set?: string;
  toSet?: string;
  /** Per kind: what a backup archived, what a restore or pull did. */
  result?: unknown;
}

export type TransferMode = 'move' | 'copy';

/** What a transfer takes: one session, or every session of a project. */
export type TransferWhat = { what: 'session'; id: string } | { what: 'project'; cwd: string };

/** `POST /data/move` (desktop only). */
export type TransferBody = TransferWhat & {
  from: string;
  to: string;
  mode: TransferMode;
  /** Bring the folder's trust (its `.claude.json` entry) along. */
  trust?: boolean;
  /** Only say what it would do. */
  dryRun?: boolean;
};

export interface TransferFile {
  from: string;
  to: string;
  size: number;
}

export interface TransferSessionPlan {
  id: string;
  cwd?: string;
  files: TransferFile[];
}

/** A dry run: everything a transfer would write, nothing written yet. */
export interface TransferPlan {
  what: TransferWhat;
  mode: TransferMode;
  sessions: TransferSessionPlan[];
  files: number;
  bytes: number;
  /** The project entry added to the target's `.claude.json` (trust). */
  addsProjectEntry?: string | null;
  /** The project entry removed from the source's (a project move). */
  removesProjectEntry?: string | null;
  /** Prompt-history lines appended to the target (a project). */
  historyLines: number;
  /** The target's `.claude.json` or `history.jsonl` is written. */
  writesShared: boolean;
}

/** `PUT /backup/settings` (desktop only); `folder: null` turns backups off. */
export interface BackupSettings {
  folder?: string | null;
  /** 0 = by hand only, else every this many hours (≤ 168). */
  everyHours: number;
  pullOnLaunch: boolean;
}

/** A machine that pushed to a backup set. */
export interface BackupMachine {
  /** Its per-install id (machines are told apart by it, never by name;
   * absent in sets an older build wrote). */
  id?: string;
  /** Its host name: display only (two Macs may share one). */
  host: string;
  lastPush?: number;
}

/** One account's backup set (`GET /backup` `sets`). */
export interface BackupSet {
  account: string;
  name: string;
  dir: string;
  exists: boolean;
  /** A token account's sessions are in the Default's directory, so in the
   * Default's set: that account's id (the details are that set's). */
  sharedWith?: string;
  /** The set is in the folder but its key (`identity.age`) is not —
   * deleted, or still a cloud placeholder: nothing can be pushed or read
   * until it is back. */
  keyMissing: boolean;
  lastPush?: number;
  lastError?: string;
  sessions?: number;
  machines: BackupMachine[];
}

export interface BackupSuggestion {
  label: string;
  path: string;
}

/** `GET /backup`. */
export interface BackupView {
  settings: BackupSettings;
  passphraseSet: boolean;
  /** A passphrase change did not finish (some sets may have the new one):
   * setting the passphrase again finishes it. */
  passphraseChangeUnfinished: boolean;
  /** This Mac's name in the sets (display only). */
  host: string;
  /** This Mac's id in the sets' machine lists, once it has pushed or
   * pulled: another Mac with the same name is not this one. */
  machine?: string;
  sets: BackupSet[];
  suggestions: BackupSuggestion[];
  lastPull?: number;
  jobs: JobView[];
  /** Folder pairs, as the backups last said (once a folder is set). */
  folderPairs?: FolderPairsView;
}

/** Another machine of the backups, for a folder pair. */
export interface PairMachine {
  id: string;
  name: string;
  /** `macos`, `windows`, `linux`… once it said (how its folders look). */
  os?: string;
}

/** One machine's folder of a pair. */
export interface PairSide {
  machine: string;
  name: string;
  os?: string;
  folder: string;
  /** This machine's side. */
  here: boolean;
}

export interface FolderPair {
  id: string;
  /** This machine's folder first. */
  folders: PairSide[];
  createdAt: number;
}

/** `GET /backup/pairs` (and `folderPairs` of `GET /backup`). */
export interface FolderPairsView {
  /** This machine's id, once it has backed up or pulled. */
  machine?: string;
  host: string;
  os: string;
  /** The other machines the backups know. */
  machines: PairMachine[];
  pairs: FolderPair[];
  /** When the backups were last read for them. */
  readAt?: number;
}

/** A project that came under another machine's path (no folder pair). */
export interface ForeignProject {
  folder: string;
  machine: string;
  host: string;
  sessions: number;
}

/** What a pull (or restore) does with one session of a set. */
export type BackupAction = 'new' | 'update' | 'conflict' | 'same' | 'localNewer' | 'live';

export interface BackupIndexSession {
  id: string;
  action: BackupAction;
  cwd?: string;
  /** What the session list called it when it was pushed. */
  title?: string;
  remoteBytes: number;
  localBytes?: number;
  host: string;
  pushedAt: number;
  newestMtime: number;
  /** "Claude Code will delete this again at its next cleanup…". */
  pruneWarning?: string;
  /** Moved into the storage and out of every account: in the storage only. */
  archived?: boolean;
  /** The account has it, and not as the backup has it (by size and time),
   * whatever `action` says: what a force pull or restore replaces. */
  differs?: boolean;
  /** The folder it lived in on the machine that backed it up. */
  folder?: string;
  /** The folder here a folder pair maps that to (where it goes). */
  mapped?: string;
}

export interface BackupConfigEntry {
  name: string;
  createdAt: number;
  host: string;
  /** The machine (its id) whose configuration it is. */
  machine: string;
  /** The bundle file's SHA-256 and size (checked before it is opened). */
  archiveSha256: string;
  archiveBytes: number;
}

/** `GET /backup/index?account=&into=`. */
export interface BackupIndex {
  account: string;
  name: string;
  set: string;
  machines: BackupMachine[];
  sessions: BackupIndexSession[];
  config: BackupConfigEntry[];
}

export interface BackupSkip {
  id: string;
  code: string;
  reason: string;
}

export interface BackupWarning {
  /** Empty for a warning about the whole run. */
  id: string;
  text: string;
}

/** A restore's `result`. */
export interface RestoreResult {
  restored: string[];
  skipped: BackupSkip[];
  warnings: BackupWarning[];
  /** A force restore or pull: the backup's copy replaced the one here
   * (that one kept for undo). Not in `restored` nor `updated`. */
  replaced: string[];
  /** It was a force restore or pull. */
  force: boolean;
  /** `[session, folder here]`: placed by a folder pair. */
  mapped: [string, string][];
  /** Projects that kept another machine's path (no pair maps them). */
  foreign: ForeignProject[];
  /** A pull: sessions moved into the folder a pair added since maps them to. */
  relocated: string[];
}

/** A pull's `result`. */
export interface PullResult extends RestoreResult {
  updated: string[];
  /** The session, and the file written beside its own transcript. */
  conflicts: [string, string][];
  historyLines: number;
}

/** A backup's `result`. */
export interface PushResult {
  archived: string[];
  unchanged: number;
  skippedLive: string[];
  failed: [string, string][];
  /** Changed here and, since this Mac last had them, by another machine:
   * not pushed (a Pull brings the other copy beside this one). */
  conflicts: string[];
  /** Newer in the set (another machine pushed them): a Pull brings them.
   * Counted in `unchanged` too. */
  newerInSet: string[];
  config?: string | null;
  bytes: number;
  /** What was left out without failing the backup. */
  warnings: string[];
  /** Files no index names any more, removed. */
  removed: number;
  /** A force backup: this Mac's copy replaced the backup's wherever they
   * differ. */
  force: boolean;
  /** What a force backup replaced although another Mac had backed it up
   * since this Mac last had it (or the backup's copy was newer); in
   * `archived` too. The replaced copies stay in the folder seven days. */
  replaced: string[];
}

/** `POST /backup/passphrase`. */
export interface PassphraseChange {
  /** A generated passphrase, shown this once (null for the user's own). */
  passphrase: string | null;
  /** The sets now under the new passphrase. */
  rekeyed: string[];
  /** Sets of no account here that open with none of this Mac's
   * passphrases: left as they are. */
  left: string[];
}

/** A set a pull of every set could not start (`POST /backup/pull`
 * `skipped`). */
export interface PullSkip {
  account: string;
  code: string;
  message: string;
}

/** `GET /sessions/{id}/mcp` (owned sessions). */
export interface McpServerStatus {
  name: string;
  /** `connected`, `failed`, `pending`, `needs-auth`, `disabled`, … */
  status: string;
  scope?: string;
  /** Where it comes from (a plugin, a settings file). */
  source?: string;
  /** Why it failed, in Claude Code's words. */
  error?: string;
  /** How many tools it brings. */
  tools?: number;
}

/** `POST /sessions/{id}/uploads` answer: where the file was stored. */
export interface UploadResult {
  /** Absolute path on the Mac, referenced as `@<path>` in the message. */
  path: string;
  name?: string;
  size?: number;
}

export type DiffBase = 'working' | 'branch';

export interface CommandInfo {
  name: string;
  description: string;
  argumentHint?: string;
}

export interface ProjectInfo {
  path: string;
  name: string;
  lastActivityAt?: number;
}

export interface Inbox {
  items: PendingItem[];
}

/** Base64 (no data: prefix). png/jpeg/gif/webp, ≤ 5 MB each, ≤ 10 per message. */
export interface ImageAttachment {
  mediaType: string;
  data: string;
}

export interface SpawnBody {
  /** The project folder; '' only for a ChatGPT conversation about none. */
  cwd: string;
  prompt?: string;
  model?: string;
  effort?: string;
  permissionMode?: PermissionMode;
  images?: ImageAttachment[];
  /** The account to run under (default: the project's, else the default for
   * new sessions). Sent only while more than the Default exists. */
  account?: string;
  /** `chatgpt`: a ChatGPT conversation instead (docs/CHATGPT.md), with
   * `access` for what it may do; `permissionMode` and `account` are
   * Claude's. */
  assistant?: Assistant;
  access?: ChatGptAccess;
}

export interface MessageBody {
  text: string;
  images?: ImageAttachment[];
}

export interface MessageResult {
  /** `queued`: it waits for Claude to take it in, at its next step (into
   * the running turn) or when the turn ends. */
  delivery: 'sent' | 'queued' | 'relayed';
  messageId: string;
  /** The session that has it, when that is another one than it was sent to: a
   * ChatGPT conversation whose plan is used up goes on in Claude's. */
  session?: string;
}

/** `POST /sessions/{id}/queue/{messageId}/send-now`: what Claude Code did —
 * stopped the running turn for it, is taking it in without a stop, or
 * already had it. */
export interface SendNowResult {
  ok: boolean;
  sendNow?: 'stopped' | 'delivering' | 'nothing_waiting';
}

export interface ContinueBody {
  fork?: boolean;
  prompt?: string;
  images?: ImageAttachment[];
  model?: string;
  effort?: string;
  permissionMode?: PermissionMode;
  /** "Continue on another account": always a fork under that account. */
  account?: string;
  /** The folder on this machine it continues in: the answer to a `409
   * folder_elsewhere` (a conversation another computer started, or one
   * whose folder is gone). */
  folder?: string;
}

export type KeyName =
  'Escape' | 'Enter' | 'Up' | 'Down' | 'Tab' | '1' | '2' | '3' | '4' | '5' | '6' | '7' | '8' | '9';

export type LifecycleAction = 'stop' | 'respawn' | 'rm';

/** `GET /sessions/{id}/terminal`: the screen as plain text (and its lines). */
export interface TerminalText {
  text: string;
  rows?: string[];
}

/** `GET /api/control/foreign` (desktop only). */
export interface ForeignControlStatus {
  installed: boolean;
  pluginVersion?: string;
  cliAvailable: boolean;
  lastEventAt?: number;
  sessionsWithHooks: number;
  notes: string[];
  /** Installed but switched off (the plugin's scripts exit at once). */
  enabled?: boolean;
  /** Live sessions started before the install (need /reload-plugins). */
  sessionsNeedingReload?: number;
  pluginDir?: string;
  lastError?: string;
}

// ───────────────────────────────────────── Claude Code tools (MCP, docs/MCP.md)

/** One call to Mother Claude's MCP server: never its arguments. */
export interface McpCall {
  at: number;
  /** The calling session, when the server could tell. */
  session?: string;
  /** A session Mother Claude launched. */
  owned: boolean;
  tool: string;
  /** `false`: the tool refused, failed or timed out. */
  ok: boolean;
  durationMs: number;
}

export interface McpTool {
  name: string;
  title?: string;
}

/** The installed plugin as the desktop sees it (`GET /api/mcp`, desktop only). */
export interface McpPluginInfo {
  installed: boolean;
  enabled: boolean;
  /** The version sessions load. */
  version?: string;
  /** The version this app writes. */
  expectedVersion: string;
  /** Sessions load an older plugin: they get no tools until it is updated. */
  outdated: boolean;
  cliAvailable: boolean;
}

/** `GET /api/mcp`: the MCP server every Claude Code session on this computer calls. */
export interface McpToolsStatus {
  enabled: boolean;
  /** `http://127.0.0.1:<port>/mcp` (this computer only). */
  url: string;
  /** What the model sees before a tool's name. */
  toolPrefix: string;
  tools: McpTool[];
  toolCount: number;
  /** The plugin folder carries the server entry. */
  entryWritten: boolean;
  /** Sessions Mother Claude launches get the tools. */
  ownedSessions: boolean;
  /** MCP sessions heard from in the last 15 minutes. */
  clients: number;
  callsTotal: number;
  /** Newest first. */
  recentCalls: McpCall[];
  plugin?: McpPluginInfo;
}

// ─────────────────────────────────────────────────── 2.6 Pairing & devices

export type Ingress = 'loopback' | 'lan' | 'tunnel' | 'bridge-loopback';

/** `self` = a paired device's code for its own second app (the iOS Home
 * Screen app keeps storage separate from Safari). */
export type PairTarget = 'lan' | 'internet' | 'self';

export interface PairCodeRequest {
  target: PairTarget;
  baseUrl?: string;
}

/** `POST /api/pair/codes`: a single-use, 5-minute pairing code + its QR. */
export interface PairCode {
  code: string;
  /** The code grouped for reading aloud, e.g. `ABCD-EFGH-JKMN`. */
  display?: string;
  /** `{baseUrl}/#/pair?c={code}` (relative for `self` codes). */
  url: string;
  /** Server-rendered QR code (SVG markup). */
  svg: string;
  expiresAt: number;
  ttlSec?: number;
  target: PairTarget;
  baseUrl?: string;
}

export interface PairExchangeBody {
  code: string;
  deviceName: string;
  platform: string;
}

/** `201` — paired straight away. */
export interface PairExchangePaired {
  status: 'paired';
  deviceId: string;
  token: string;
  name: string;
}

/** `202` — an internet pairing waiting for approval on the desktop. */
export interface PairExchangePending {
  status: 'pending';
  pendingId: string;
  pollSecret: string;
  /** 4 digits shown on the phone; the user types them on the desktop. */
  fingerprint: string;
  expiresAt?: number;
}

export type PairExchangeResult = PairExchangePaired | PairExchangePending;

/** `GET /api/pair/pending/{id}` (header `X-Pair-Secret`). The token is returned once. */
/** `contested`: the code was presented twice, so this request can never be
 * approved (`message` says what to do). */
export interface PairPendingStatus {
  status: 'pending' | 'approved' | 'denied' | 'expired' | 'contested';
  token?: string;
  deviceId?: string;
  name?: string;
  message?: string;
}

/** One recent action of a device (Phone & devices). */
export interface DeviceAction {
  at: number;
  /** e.g. `POST /api/sessions/{id}/respond`. */
  action: string;
  status?: number;
  ip?: string;
  ingress?: string;
  /** Passed a dangerous-action gate. */
  dangerous?: boolean;
}

export interface DeviceInfo {
  id: string;
  name: string;
  platform?: string;
  createdAt?: number;
  lastSeenAt?: number;
  lastIp?: string;
  ingress?: Ingress;
  /** How it paired: `lan` | `internet` | `self`. */
  pairedVia?: string;
  userAgent?: string;
  /** Dangerous actions while on the LAN. */
  allowDangerous: boolean;
  /** Dangerous actions through a tunnel. */
  allowDangerousInternet?: boolean;
  revoked?: boolean;
  revokedAt?: number;
  revokeReason?: string;
  /** Unpaired automatically after this (idle expiry). */
  expiresAt?: number;
  /** Tokens it holds (the Home Screen app adds one). */
  tokenCount?: number;
  /** Open live connections. */
  sockets?: number;
  recent?: DeviceAction[];
}

/** A pairing request waiting for desktop approval. The desktop never sees
 * the 4 digits: the user reads them on the device and types them. */
export interface PendingPair {
  id: string;
  deviceName?: string;
  /** Tolerated alias of `deviceName`. */
  name?: string;
  platform?: string;
  userAgent?: string;
  /** Client IP (tunnel-aware). */
  clientIp?: string;
  /** Tolerated alias of `clientIp`. */
  ip?: string;
  ingress?: Ingress;
  /** The tunnel it came through (`ngrok`, `cloudflared`, `tailscale`, …). */
  provider?: string;
  codeTarget?: PairTarget;
  /** `pending` | `approved` | `denied` | `expired`. */
  status?: string;
  /** The code was presented twice: this request cannot be approved. */
  contested?: boolean;
  fingerprintAttemptsLeft?: number;
  createdAt?: number;
  expiresAt?: number;
}

/** A paired device as another paired device reads the list (`GET
 * /api/devices` from a phone): who, since when, online or when last seen,
 * what it may do — never its address, user agent or actions, and no
 * pairing waiting (the desktop's). */
export interface PairedDeviceView {
  id: string;
  name: string;
  platform: string;
  createdAt: number;
  lastSeenAt?: number;
  allowDangerous: boolean;
  allowDangerousInternet: boolean;
  online: boolean;
  /** The device asking. */
  current: boolean;
}

/** `GET /api/devices`: the desktop's whole list. A paired device gets
 * {@link PairedDeviceView}s instead, and no `pending`. */
export interface DevicesList {
  devices: DeviceInfo[];
  pending: PendingPair[];
  /** Devices unused this many days are unpaired automatically. */
  idleDays?: number;
}

export interface DeviceUpdate {
  name?: string;
  allowDangerous?: boolean;
  allowDangerousInternet?: boolean;
}

/** `local-script` = the on-disk token of scripts on the Mac. */
export type PrincipalKind = 'desktop' | 'device' | 'local-script';

/** `GET /api/me` (also delivered in the WS `hello` frame). */
export interface MeInfo {
  principal: PrincipalKind;
  deviceId?: string;
  name?: string;
  ingress: Ingress;
  /** The network the request really came from (a proxied request is `tunnel`). */
  effectiveIngress?: Ingress;
  local: boolean;
  /** May take dangerous actions right now (from where it connects). */
  allowDangerous: boolean;
  allowDangerousLan?: boolean;
  allowDangerousInternet?: boolean;
  platform?: string;
  pairedAt?: number;
  clientIp?: string;
  /** The desktop's system (`macos`, `windows`, `linux`): the paths typed
   * for it follow its rules, and its hints show its form. */
  hostOs?: string;
}

// ───────────────────────────────────────────────── 2.8 Remote access/tunnels

export type TunnelProvider = 'ngrok' | 'cloudflared' | 'tailscale';

export interface DetectedTunnel {
  provider: TunnelProvider | string;
  url: string;
  upstream?: string;
  upstreamPort?: number;
  /** ngrok's traffic inspector is on (it records request bodies). */
  inspect?: boolean;
  /** `http` | `tcp`. */
  kind?: string;
  /** Which of our ports it reaches: `tunnel` | `main` | `bridge` | … */
  target?: string;
}

/** `GET /api/remote` (desktop only). */
export interface RemoteInfo {
  lan: {
    enabled?: boolean;
    addresses: { ip: string; interface?: string; url: string }[];
    /** Addresses deliberately not bound (public IPs, …) and why. */
    skipped?: { ip: string; interface?: string; reason: string }[];
    port: number;
    /** Leaf TLS certificate fingerprint. */
    fingerprint: string;
    /** The local CA the phone can trust. */
    caFingerprint?: string;
    caUrl?: string;
    mobileconfigUrl?: string;
    bindTailscale?: boolean;
    error?: string;
    note?: string;
  };
  internet: {
    enabled: boolean;
    /** The tunnel listener is bound right now. */
    listening?: boolean;
    port: number;
    publicUrl?: string;
    manualUrl?: string;
    /** Always true: internet pairings wait for approval on the Mac. */
    requireApproval: boolean;
    detected: DetectedTunnel[];
    checkedAt?: number;
    installed?: { ngrok?: boolean; cloudflared?: boolean; tailscale?: boolean };
    commands: { ngrok: string; cloudflared: string; tailscale: string; tailscaleServe?: string };
    recommended?: string;
    warnings: string[];
  };
  bridge: { port: number; running: boolean; exposed?: boolean };
  devices?: { idleDays?: number; active?: number; pending?: number };
}

/** `PUT /api/remote` (unknown fields are refused). */
export interface RemoteUpdate {
  internetEnabled?: boolean;
  /** `null` or `''` clears it. */
  manualUrl?: string | null;
  bindTailscale?: boolean;
  deviceIdleDays?: number;
}

// ──────────────────────────────────────────────────────────────── 6 Push

export type SessionPushPref = 'follow' | 'mute';

/** `GET /api/push/prefs` (per device). */
export interface PushPrefs {
  permission: boolean;
  question: boolean;
  plan: boolean;
  finished: boolean;
  failed: boolean;
  /** Claude asked to notify you (PushNotification tool, Notification hooks). */
  claude?: boolean;
  /** A session has been waiting idle for your next prompt. */
  idle?: boolean;
  /** Include the command / question text in notifications (off: only the
   * session name and the kind of event). */
  showDetails?: boolean;
  /** Per-session follow/mute; absent = the event prefs above. */
  sessions?: Record<string, SessionPushPref>;
  /** Sessions with a one-shot "notify me when this turn finishes". */
  turnFinished?: string[];
  /** Subscriptions this device has stored. */
  subscriptions?: number;
  /** This caller can subscribe at all (paired devices only). */
  available?: boolean;
}

/** `PUT /api/push/prefs`: any subset; maps are merged (`null` / `false`
 * removes an entry). */
export interface PushPrefsUpdate {
  permission?: boolean;
  question?: boolean;
  plan?: boolean;
  finished?: boolean;
  failed?: boolean;
  claude?: boolean;
  idle?: boolean;
  showDetails?: boolean;
  sessions?: Record<string, SessionPushPref | 'default' | null>;
  turnFinished?: Record<string, boolean>;
}

/** `GET /api/push/vapid`. */
export interface VapidInfo {
  /** base64url, uncompressed P-256. */
  publicKey: string;
  available?: boolean;
  secureContextHint?: {
    /** `desktop` | `lan_certificate` | `ok`. */
    code: string;
    text?: string;
    publicUrl?: string;
    /** Guidance text: on iPhone/iPad push works only in the Home Screen app. */
    iosHomeScreen?: string;
    requiresUserGesture?: boolean;
  };
}

export interface PushSubscriptionBody {
  endpoint: string;
  keys: { p256dh: string; auth: string };
  /** The key this subscription was made with (base64url); lets the server
   * spot a subscription made with an older key. */
  applicationServerKey?: string;
}

// ─────────────────────────────────────────────────────── 4.6 WebSocket v2

export type StreamKind = 'text' | 'thinking' | 'tool' | 'status';

export interface HelloFrame {
  t: 'hello';
  v: number;
  me: MeInfo;
  serverTime: number;
}

export interface SessionsFullFrame {
  t: 'sessions';
  full: true;
  sessions: SessionSummary[];
  seq: number;
}

export interface SessionsDiffFrame {
  t: 'sessions';
  full: false;
  upsert?: SessionSummary[];
  remove?: string[];
  seq: number;
}

export type SessionsFrame = SessionsFullFrame | SessionsDiffFrame;

/** Appends for a subscribed session (or one of its agents). Clients dedupe
 * by event id. */
export interface TranscriptFrame {
  t: 'transcript';
  session: string;
  agent?: string;
  events: UiEvent[];
  tail: string;
}

/** The replay from `since` was too big: refetch the transcript over REST. */
export interface TranscriptResetFrame {
  t: 'transcriptReset';
  session: string;
  agent?: string;
}

/** Owned sessions' live token-by-token deltas, keyed by the assistant
 * message id and content-block index. A UiEvent with the same `messageId`
 * replaces the bubble. */
export interface StreamFrame {
  t: 'stream';
  session: string;
  messageId?: string;
  index?: number;
  kind: StreamKind;
  delta?: string;
  tool?: { id?: string; name?: string; summary?: string; input?: unknown; phase?: string };
  status?: string;
}

/** A full pending item (for session and inbox subscribers). */
export interface PendingFrame {
  t: 'pending';
  item: PendingItem;
}

/** A pending item went away, and who or what settled it. */
export interface PendingResolvedFrame {
  t: 'pendingResolved';
  id: string;
  session: string;
  outcome: PendingOutcome;
  by?: PendingResolvedBy;
  at: number;
  /** One human line, e.g. "Allowed by Mac · Always allow Bash(npm test:*) in this session". */
  text?: string;
}

export interface AgentsFrame {
  t: 'agents';
  session: string;
  agents: AgentInfo[];
  workflows: WorkflowRun[];
}

export interface FleetFrame {
  t: 'fleet';
  sessions: FleetSession[];
  summary?: FleetSummary;
}

/** The plan usage changed (also sent right after the full `sessions` frame
 * on connect). Always the Default account's. */
export interface PlanUsageFrame {
  t: 'planUsage';
  usage: PlanUsage;
}

/** The accounts changed (also sent on connect once more than the Default
 * exists). Carries no live counts and no sign-in URL. */
export interface AccountsFrame {
  t: 'accounts';
  accounts: AccountsView;
}

/** Another account's plan usage changed (also sent on connect). */
export interface AccountUsageFrame {
  t: 'accountUsage';
  accountId: string;
  usage: PlanUsage;
}

export interface NoticeFrame {
  t: 'notice';
  level: 'info' | 'success' | 'warning' | 'error' | string;
  text: string;
  session?: string;
}

/** Desktop only: devices or pending pairings changed — refetch. */
export interface DevicesFrame {
  t: 'devices';
}

/** Desktop only: a new pairing request. */
export interface PairRequestFrame {
  t: 'pairRequest';
  pending: PendingPair;
}

/** The browser extension's state changed (everyone): refetch
 * `GET /api/browser` (docs/BROWSER.md). */
export interface BrowserFrame {
  t: 'browser';
  /** `browsers` | `sites` | `settings` | `grants` | `leases` | `approvals` |
   * `activity`. */
  what?: string;
}

/** A data job started or ended (everyone): refetch `GET /api/data/jobs`
 * (moves, copies, backups, restores, pulls, deletes). Its progress is not
 * told: whoever follows a running job polls it. */
export interface JobsFrame {
  t: 'jobs';
  id: string;
  kind: DataJobKind | string;
  state: DataJobState | string;
}

/** The client lagged and frames were dropped — refetch and resubscribe. */
export interface ResyncFrame {
  t: 'resync';
}

export interface PingFrame {
  t: 'ping';
}

export interface PongFrame {
  t: 'pong';
}

export type ServerFrame =
  | HelloFrame
  | SessionsFrame
  | TranscriptFrame
  | TranscriptResetFrame
  | StreamFrame
  | PendingFrame
  | PendingResolvedFrame
  | AgentsFrame
  | FleetFrame
  | PlanUsageFrame
  | AccountsFrame
  | AccountUsageFrame
  | NoticeFrame
  | DevicesFrame
  | PairRequestFrame
  | BrowserFrame
  | JobsFrame
  | ResyncFrame
  | PingFrame
  | PongFrame
  // Teams of sessions (`core/teams.ts`).
  | import('./teams').TeamsFrame
  // Machines: your other computers (`core/machines.ts`).
  | import('./machines').MachinesFrame
  // Another computer's frame, republished (`core/machines.ts`).
  | import('./machines').RemoteFrame
  // A move of a session to or from another computer (`core/moves.ts`).
  | import('./moves').MoveFrame
  // Permissions changed (`core/permission-rules.ts`).
  | import('./permission-rules').PermissionsFrame
  | import('./skills').SkillsFrame
  | import('./usage-guard').UsageGuardFrame
  // The pinned sessions changed (`core/pins.ts`).
  | import('./pins').PinsFrame
  // ChatGPT changed (`core/chatgpt.ts`).
  | import('./chatgpt').ChatGptFrame
  // How long sessions a restart stopped are kept, or all dismissed
  // (`core/restarts.ts`).
  | import('./restarts').RestartsFrame
  | import('./schedules').SchedulesFrame;

/** `machine` on `sub`/`unsub`: another computer's session (its id). */
export type ClientFrame =
  | { t: 'auth'; token: string }
  | { t: 'sub'; session: string; agent?: string; since?: string; machine?: string }
  | { t: 'unsub'; session: string; agent?: string; machine?: string }
  | { t: 'subFleet' }
  | { t: 'unsubFleet' }
  | { t: 'subInbox' }
  | { t: 'unsubInbox' }
  | { t: 'ping' }
  | { t: 'pong' }
  | { t: 'visible'; v: boolean };

// ─────────────────────────────────── Launch defaults (`GET /api/defaults`)

/** A model a session may run on, as Claude Code lists it for the account.
 * (An older server says less: the names it knows, and nothing of them.) */
export interface ModelOption {
  /** What is sent: a full id, or a name that always means the newest of its
   * kind (`opus`). */
  value: string;
  /** Its name ("Opus 5.6", "Opus"). */
  label: string;
  description?: string;
  /** Such a name: the model it means now. */
  newest?: string;
  /** The efforts it takes (empty: it has no levels). */
  efforts?: string[];
  /** An older generation. */
  older?: boolean;
}

/** What the spawn/continue forms offer and pre-select (read by the server
 * from the account's own Claude settings, and from Claude Code). */
export interface LaunchDefaults {
  /** Whose. */
  account?: string;
  /** The settings' own choices. */
  model?: string;
  effort?: string;
  models: ModelOption[];
  /** Claude Code named the models itself; `false`: it could not be asked. */
  modelsRead?: boolean;
  /** The model Claude Code runs when nobody names one. */
  usual?: string | null;
  efforts?: string[];
  /** The user's `alwaysThinkingEnabled` setting (`false` turns thinking off
   * by default); null or absent when it isn't set. */
  alwaysThinkingEnabled?: boolean | null;
}

/** Launch/continue overrides; unset = the user's own Claude settings. */
export interface LaunchOverrides {
  model?: string;
  effort?: string;
  permissionMode?: PermissionMode;
}

// ──────────────────────────────────────── The Claude HTTP bridge (/bridge/*)

/** Defaults every conversation the bridge creates inherits, chosen when the
 * API is started. Every one is overridable per request. */
export interface BridgeDefaults {
  cwd?: string;
  model?: string;
  effort?: string;
  thinking?: 'on' | 'off';
  permissionMode?: string;
  settingSources?: string[];
  systemPromptAppend?: string;
  /** The conversation unaddressed messages join. */
  defaultThread?: string;
  /** The Claude account conversations run under; unset: the project's,
   * else the accounts' API default. */
  account?: string;
  /** The Claude API's folder: a folder per client (docs/CLAUDE-API.md);
   * unset: `<app data>/claude-api`. */
  apiDataDir?: string;
  /** How the Claude API tells clients apart. */
  groupClientsBy?: 'none' | 'ip' | 'key' | 'user' | 'header';
  /** Who answers `/v1/messages`. */
  messagesBackend?: 'claude-code' | 'anthropic';
  /** Where the server can be reached from (unset: this computer); opened
   * beyond it from the desktop only. */
  access?: 'local' | 'lan' | 'all';
  /** What a client deletes goes for good, its transcript and pictures too;
   * turned on from the desktop only. */
  deleteFiles?: boolean;
}

/** A conversation the bridge is running. */
export interface BridgeThread {
  threadId: string;
  cwd: string;
  createdAt: number;
  model?: string;
  effort?: string;
  permissionMode: string;
  title?: string;
  persisted: boolean;
  activeTurn?: string;
  /** The Claude account it runs under, while there are several (absent:
   * the Default's). */
  account?: AccountRef;
}

/** Everything the API screen needs: `GET /api/bridge`. */
export interface BridgeStatus {
  enabled: boolean;
  running: boolean;
  port?: number;
  url?: string;
  startedAt?: number;
  requireToken: boolean;
  /**
   * `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN`: `required` (every call needs a token),
   * `local` (the default: no token from this machine) or `never` (no token from
   * anywhere the port is reachable, tunnels included).
   */
  tokenPolicy: 'required' | 'local' | 'never';
  /**
   * What `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN` says: the starting position of the
   * API screen's "Open to tunnels" switch, and what the switch means when off
   * (`never` then reads as `local`).
   */
  configuredTokenPolicy: 'required' | 'local' | 'never';
  /** A detected tunnel points at the API port. */
  exposedByTunnel: boolean;
  /** That tunnel's public URL. */
  tunnelUrl?: string;
  hostBuilt: boolean;
  hostRunning: boolean;
  /**
   * Why the runtime (the helper that runs Claude Code for the API) died the
   * last time it did, while none has started since: its last error line.
   */
  hostError?: string;
  messagesApi: boolean;
  claudeAuthenticated: boolean;
  claudeAccount: string;
  activeOperations: number;
  defaults: BridgeDefaults;
  activeThread?: string;
  threads: BridgeThread[];
  docsUrl?: string;
  consoleUrl?: string;
  /** Started whenever Mother Claude opens, with `savedDefaults` (left out
   * while it is not). */
  autostart?: boolean;
  savedDefaults?: BridgeDefaults;
  /** Where it answers beyond this computer (`access` lan or all). */
  networkUrls?: string[];
  /** The last characters of its key (`…abcd`), when it has one. */
  keyHint?: string;
  /** `MOTHER_CLAUDE_BRIDGE_PORT` sets the main server's port. */
  portFromEnv?: boolean;
}

// ──────────────────────────────────────────── Git (`/diff`, `/file-patch`)

export interface FileChange {
  path: string;
  status: string;
  additions: number;
  deletions: number;
}

export interface CommitInfo {
  id: string;
  summary: string;
  author: string;
  time: number;
}

export interface WorktreeInfo {
  name: string;
  path: string;
  locked: boolean;
}

export interface GitOverview {
  isRepo: boolean;
  repoRoot?: string;
  branch?: string;
  head?: string;
  files: FileChange[];
  additions: number;
  deletions: number;
  commits: CommitInfo[];
  worktrees: WorktreeInfo[];
}

// ─────────────────────────────────────────── Desktop OS permissions (invoke)

export interface PermissionInfo {
  id: string;
  label: string;
  description: string;
  /** true / false when detectable; null when it can't be checked. */
  granted: boolean | null;
  required: boolean;
  settingsUrl?: string;
  steps: string[];
}

// ───────────────────────────────────────────── Legacy (`GET /api/services`)

export interface ServicesInfo {
  mcpServers?: Record<string, unknown>;
  daemon?: { reachable?: boolean; raw?: string; error?: string };
  /** `id` is the session's; `jobId` the daemon's short id. */
  backgroundJobs?: { id: string; jobId?: string; cwd: string; state: string }[];
}
