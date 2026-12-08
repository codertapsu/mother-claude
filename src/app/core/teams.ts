// Teams of Claude Code sessions (docs/TEAMS.md): the wire types of
// `/api/team-templates*`, `/api/teams*` and the `teams` WebSocket frame, and
// the pure helpers the Teams pages share. The label tables stay English and
// are translated where they are read (docs/I18N.md).

import { tr } from './i18n/i18n';
import type { SessionSummary } from './models';
import { pathWithin, samePath } from './paths';

/** Where a task is on the board. */
export type TaskStatus =
  'todo' | 'claimed' | 'in_progress' | 'review' | 'done' | 'failed' | 'cancelled';

export const TASK_STATUSES: readonly TaskStatus[] = [
  'todo',
  'claimed',
  'in_progress',
  'review',
  'done',
  'failed',
  'cancelled',
];

export const STATUS_LABELS: Readonly<Record<TaskStatus, string>> = {
  todo: 'To do',
  claimed: 'Claimed',
  in_progress: 'In progress',
  review: 'Review',
  done: 'Done',
  failed: 'Failed',
  cancelled: 'Cancelled',
};

/** The task classes the model router knows. */
export const TASK_CLASSES = [
  'plan',
  'architecture',
  'review',
  'implement',
  'test',
  'fix',
  'search',
  'summarize',
  'classify',
  'ops',
  'other',
] as const;

export const PRIORITY_LABELS = ['P0 · urgent', 'P1 · high', 'P2 · normal', 'P3 · low'] as const;

/** A role's state on the Teams page. */
export type RoleState = 'notStarted' | 'waiting' | 'starting' | 'running' | 'idle' | 'stopped';

export const ROLE_STATE_LABELS: Readonly<Record<RoleState, string>> = {
  notStarted: 'Not started',
  waiting: 'Waiting',
  starting: 'Starting',
  running: 'Running',
  idle: 'Idle',
  stopped: 'Stopped',
};

/** The badge class of a role state. */
export const ROLE_STATE_TONE: Readonly<Record<RoleState, string>> = {
  notStarted: '',
  waiting: 'warn',
  starting: 'info',
  running: 'working',
  idle: 'ok',
  stopped: '',
};

export interface RoleDef {
  id: string;
  title: string;
  lead?: boolean;
  description?: string;
  charter?: string;
  model?: string;
  effort?: string;
  permissionMode?: string;
  worktree?: boolean;
  paths?: string[];
  readOnly?: boolean;
  budgetUsd?: number;
  autostart?: boolean;
  addDirs?: string[];
  tools?: string[];
  classes?: string[];
  /** The computer it runs on: a paired computer's name or id, or
   * `os:windows` / `os:macos` / `os:linux`. Absent: the team's computer. */
  machine?: string;
  /** The folder of the template it works in (a `FolderSlot` id); absent:
   * the team's home folder. */
  folder?: string;
  /** The template's other folders it may use as well (`home` among them). */
  addFolders?: string[];
  [extra: string]: unknown;
}

/** A folder a template names besides the home folder (the project a team
 * starts on); whoever starts the team says where it is. */
export interface FolderSlot {
  id: string;
  title: string;
  description?: string;
  /** May be left out: the roles that work in it never start. */
  optional?: boolean;
  [extra: string]: unknown;
}

export interface Integration {
  branch?: string;
  mergeBy?: string;
  gate?: string;
  review?: boolean;
  [extra: string]: unknown;
}

/** One step of a template's flow: when a task of role `from` is done, its
 * result usually goes on to role `to` next (the lead is told this flow and
 * writes the next role's task). Any two different roles, the lead included. */
export interface Handoff {
  from: string;
  to: string;
  /** What passes along ("the script"), at most `HANDOFF_NOTE_MAX`. */
  note?: string;
  [extra: string]: unknown;
}

/** Where the visual editor placed a node (purely visual: teams ignore it). */
export interface NodePosition {
  x: number;
  y: number;
}

export interface TeamTemplate {
  id: string;
  name: string;
  description?: string;
  roles: RoleDef[];
  integration?: Integration;
  idleStopMinutes?: number;
  /** The folders it needs besides the home folder (at most 8). */
  folders?: FolderSlot[];
  flow?: Handoff[];
  /** The editor's node positions: by role id, and `MERGE_NODE` for the
   * merge node (role ids never contain `@`). */
  layout?: Record<string, NodePosition>;
  [extra: string]: unknown;
}

/** The merge node's key in a template's `layout`. */
export const MERGE_NODE = '@merge';
/** The longest note on a handoff. */
export const HANDOFF_NOTE_MAX = 200;
/** The longest role id (it names the role's worktree). */
export const ROLE_ID_MAX = 32;
/** The most roles a template may have. */
export const MAX_ROLES = 12;
/** The most folders a template may name besides the home folder. */
export const MAX_FOLDERS = 8;
/** The longest folder id. */
export const FOLDER_ID_MAX = 32;
/** The longest folder title, and description. */
export const FOLDER_TITLE_MAX = 60;
export const FOLDER_DESCRIPTION_MAX = 300;
/** The home folder's name where a role names folders (`addFolders`): the
 * project the team is started on. Never a folder's id. */
export const HOME_FOLDER = 'home';

/** The effort levels a role may name (the server's `EFFORT_LEVELS`). */
export const ROLE_EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max'] as const;
/** The permission modes a role may name (the server's `PERMISSION_MODES`). */
export const ROLE_MODES = [
  'default',
  'acceptEdits',
  'plan',
  'auto',
  'bypassPermissions',
  'dontAsk',
] as const;

export interface TemplateIssue {
  path: string;
  message: string;
}

export interface TemplateReport {
  errors: TemplateIssue[];
  warnings: TemplateIssue[];
}

/** `GET /api/team-templates` rows. */
export interface TemplateEntry extends TeamTemplate {
  builtin: boolean;
  report: TemplateReport;
}

export interface ModelChoice {
  model: string;
  effort?: string;
}

export interface TaskNote {
  at: number;
  by: string;
  text: string;
}

export interface TaskHistoryEntry {
  at: number;
  by: string;
  action: string;
  detail?: string;
}

export interface TaskResult {
  summary: string;
  branch?: string;
  changedFiles?: string[];
  gatePassed?: boolean;
}

/** What a role on another computer brought back for a task: the branch its
 * work became in the project here. A role that works in a folder of that
 * computer (`inPlace`) brings nothing back: `folder`, `branch` and `tip` say
 * where its work is there, as that computer read them. */
export interface RemoteWork {
  machine: string;
  machineName: string;
  branch?: string;
  tip?: string;
  commits: number;
  files: number;
  uncommitted: boolean;
  /** Why the branch was not made or moved; in place, what to know of the
   * folder there (nothing committed yet, no branch checked out, …). */
  note?: string;
  at: number;
  /** Its work stays on that computer, in `folder`. */
  inPlace?: boolean;
  folder?: string;
}

export interface TeamTask {
  id: number;
  title: string;
  goal: string;
  acceptance?: string[];
  role?: string;
  class?: string;
  priority: number;
  status: TaskStatus;
  files?: string[];
  constraints?: string[];
  claimedBy?: string;
  progress?: TaskNote[];
  blocked?: string;
  result?: TaskResult;
  history?: TaskHistoryEntry[];
  model?: ModelChoice;
  modelReason?: string;
  modelOverride?: ModelChoice;
  escalations: number;
  createdAt: number;
  updatedAt: number;
  createdBy: string;
  startedAt?: number;
  endedAt?: number;
  /** A role on another computer finished it: its work as a branch here. */
  remote?: RemoteWork;
}

/** Where a role on another computer runs. */
export interface RoleMachine {
  /** What the role names (`DESKTOP-PC`, `os:windows`); empty for a role
   * whose folder is on that computer. */
  spec: string;
  /** The computer it runs on, once it started there (a role in place: the
   * computer its folder is on, from the start). */
  id?: string;
  name?: string;
  os?: string;
  /** Its worktree there; in place, the folder of that computer it works in
   * (its own worktree in it once it started). */
  folder?: string;
  /** It works in a folder of that computer itself, where its work stays:
   * no copy of this computer's code, and no branch comes back. */
  inPlace?: boolean;
  /** The branch its work became here, and why it did not move. */
  branch?: string;
  branchNote?: string;
  /** Why its worktree kept its own work at its last start. */
  keptNote?: string;
  unreachable: boolean;
}

export interface RoleView {
  id: string;
  title: string;
  lead: boolean;
  description?: string;
  state: RoleState;
  sessionId?: string;
  sessionName: string;
  foreign: boolean;
  model?: string;
  effort?: string;
  modelReason?: string;
  permissionMode: string;
  worktree: boolean;
  worktreePath?: string;
  paths: string[];
  readOnly: boolean;
  budgetUsd?: number;
  budgetApplied: boolean;
  autostart: boolean;
  classes: string[];
  waitReasons?: string[];
  waitingSince?: number;
  currentTask?: number;
  queuedTasks: number;
  lastError?: string;
  guardDenials: number;
  startedAt?: number;
  stoppedAt?: number;
  /** It runs on another computer. */
  machine?: RoleMachine;
  /** The folder of the team it works in (one of `TeamView.folders`, by its
   * id); absent: the home folder. */
  folder?: string;
  /** Why it never starts: its folder was left out when the team started. */
  noFolder?: string;
  /** The account it runs under, when that is not the team's (an id). */
  account?: string;
}

/** One of a team's folders besides its home folder (`TeamView.project`). */
export interface TeamFolder {
  id: string;
  title: string;
  description?: string;
  optional: boolean;
  /** Where it is; absent: left out when the team was started. */
  path?: string;
  /** The paired computer it is on (its id and name); absent: this one. */
  machine?: string;
  machineName?: string;
}

export interface TeamView {
  id: string;
  project: string;
  label: string;
  templateId: string;
  templateName: string;
  account: string;
  stopped: boolean;
  createdAt: number;
  integration: Integration;
  idleStopMinutes: number;
  reviews: boolean;
  roles: RoleView[];
  /** The folders its template names besides the home folder (`project`). */
  folders?: TeamFolder[];
  counts: Partial<Record<TaskStatus, number>>;
  brief?: string;
}

/** Per-role changes a team starts with. */
export interface RoleOverride {
  model?: string;
  effort?: string;
  permissionMode?: string;
  budgetUsd?: number;
  autostart?: boolean;
  /** The computer it runs on; empty: this computer. */
  machine?: string;
  /** The account it runs under (an id); absent: the team's. */
  account?: string;
}

/** Where one of a template's folders is, when a team starts. */
export interface FolderBinding {
  path: string;
  /** A paired computer's id or name; absent: this computer. */
  machine?: string;
}

export interface StartTeamBody {
  project: string;
  template: string;
  account?: string;
  overrides?: Record<string, RoleOverride>;
  /** By the template's folder ids; an optional one may be left out. */
  folders?: Record<string, FolderBinding>;
  brief?: string;
}

/** `POST /api/teams/projects`: a new project folder (the desktop only). */
export interface NewProjectBody {
  /** The folder it goes in: a full path of this computer. */
  parent: string;
  /** The new folder's name: one name, not a path. */
  name: string;
}

/** The new project folder: a git repository with one empty commit. */
export interface NewProject {
  path: string;
  name: string;
  commit: string;
}

/** The longest name of a new project folder (the server's `NAME_MAX`). */
export const PROJECT_NAME_MAX = 100;

/** Why `name` cannot name a new project folder, or '' when it can: one
 * name every system keeps as it is (the server's `check_name`). */
export function projectNameProblem(name: string): string {
  const n = name.trim();
  if (!n) return tr('Give the new folder a name.');
  if ([...n].length > PROJECT_NAME_MAX) {
    return tr("A folder's name has at most {max} characters.", { max: PROJECT_NAME_MAX });
  }
  // eslint-disable-next-line no-control-regex
  if (n === '.' || n === '..' || /[/\\<>:"|?*\u0000-\u001f\u007f]/.test(n)) {
    return tr('A folder\'s name is one name, without / \\ < > : " | ? * (it is not a path).');
  }
  const base = n.split('.')[0].replace(/ +$/, '').toUpperCase();
  const device = ['CON', 'PRN', 'AUX', 'NUL'].includes(base) || /^(COM|LPT)[0-9¹²³]$/.test(base);
  if (device || /[. ]$/.test(n)) {
    return tr(
      'Windows cannot keep the name {name}: it ends in a dot or a space, or is a device’s name (CON, PRN, AUX, NUL, COM1, LPT1, …).',
      { name: n },
    );
  }
  return '';
}

export interface TaskDraft {
  title: string;
  goal: string;
  acceptance?: string[];
  role?: string;
  class?: string;
  priority?: number;
  files?: string[];
  constraints?: string[];
}

export interface TaskPatch {
  status?: TaskStatus;
  note?: string;
  blocked?: string;
  priority?: number;
  role?: string;
  title?: string;
  goal?: string;
  escalate?: boolean;
}

/** `POST /api/teams/{id}/roles/{role}/start`. */
export interface RoleStartResult {
  state: 'started' | 'waiting';
  sessionId?: string;
  reasons?: string[];
}

/** An agent-team event an interactive session's hooks reported. */
export interface ObservedEvent {
  at: number;
  sessionId: string;
  event: string;
  teammate?: string;
  team?: string;
  taskId?: string;
  subject?: string;
  fromModel?: string;
  toModel?: string;
  source?: string;
}

/** `from` of a message the user wrote (the server's `thread::USER`). */
export const THREAD_USER = 'user';
/** `to` of a message for every other role (`thread::ALL`). */
export const THREAD_ALL = 'all';
/** The longest team message, in characters (`thread::TEXT_MAX`). */
export const TEAM_MESSAGE_MAX = 4000;
/** Messages a team's thread keeps (`thread::KEPT`). */
export const THREAD_KEPT = 200;

/** One message of a team's thread (docs/TEAMS.md "Team messages"): what a
 * role wrote with `team_send`, or the user on the team page. */
export interface TeamMessage {
  /** Its number in the thread, from 1. */
  id: number;
  at: number;
  /** The role that wrote it, or `THREAD_USER`. */
  from: string;
  /** The role it is for, or `THREAD_ALL`. */
  to: string;
  /** The task it is about. */
  task?: number;
  text: string;
  /** The roles it has not reached yet. */
  waiting?: string[];
  /** Who wrote it for the user ("desktop", a device's name). */
  by?: string;
  /** Its sender may not write to a session without permission prompts. */
  restricted?: boolean;
}

/** `POST /api/teams/{id}/messages`. */
export interface TeamMessageBody {
  /** A role's id, `lead`, or `THREAD_ALL`. */
  to: string;
  text: string;
  task?: number;
}

/** A role a message has not reached, and why (in the server's words). */
export interface MessageLater {
  role: string;
  why: string;
}

/** What became of a message the user wrote. */
export interface MessageSent {
  message: TeamMessage;
  /** The roles whose sessions took it. */
  delivered: string[];
  /** The roles that get it later. */
  waiting?: MessageLater[];
  /** To every role: the ones it was not sent to. */
  skipped?: MessageLater[];
}

/** `{t:"teams"}`: a team's view, a task of a board, a message of a team's
 * thread (new, or it reached another role), a removed team, or "the
 * templates changed". */
export interface TeamsFrame {
  t: 'teams';
  team?: TeamView;
  /** The team whose board `task` is on, or whose thread `message` is in. */
  teamId?: string;
  task?: TeamTask;
  message?: TeamMessage;
  removed?: string;
  templates?: boolean;
}

/** Permission modes that run tools without asking: starting a role in one
 * needs the dangerous right. */
export const DANGEROUS_MODES = ['bypassPermissions', 'dontAsk'];

// ───────────────────────────────────────────────────────────── helpers

/** Tasks by status, each column by priority, then oldest first. */
export function columns(tasks: readonly TeamTask[]): Record<TaskStatus, TeamTask[]> {
  const out = Object.fromEntries(TASK_STATUSES.map((s) => [s, [] as TeamTask[]])) as Record<
    TaskStatus,
    TeamTask[]
  >;
  for (const t of tasks) {
    (out[t.status] ?? out.todo).push(t);
  }
  for (const s of TASK_STATUSES) {
    out[s].sort((a, b) => a.priority - b.priority || a.id - b.id);
  }
  return out;
}

/** A task list with `task` added or replaced. */
export function upsertTask(tasks: readonly TeamTask[], task: TeamTask): TeamTask[] {
  const i = tasks.findIndex((t) => t.id === task.id);
  if (i < 0) return [task, ...tasks];
  const next = tasks.slice();
  next[i] = task;
  return next;
}

/** A thread with `message` added or replaced, oldest first, the last
 * `THREAD_KEPT` kept (as the server keeps them). */
export function upsertMessage(
  messages: readonly TeamMessage[],
  message: TeamMessage,
): TeamMessage[] {
  const next = messages.filter((m) => m.id !== message.id);
  next.push(message);
  next.sort((a, b) => a.id - b.id);
  return next.slice(-THREAD_KEPT);
}

/** Who wrote a message of a team's thread: a role's title, or "You". */
export function messageAuthor(team: TeamView, m: TeamMessage): string {
  if (m.from === THREAD_USER) return tr('You');
  return roleTitles(team, [m.from]);
}

/** Who a message is for: a role's title, or "every role". */
export function messageRecipient(team: TeamView, m: TeamMessage): string {
  if (m.to === THREAD_ALL) return tr('every role');
  return roleTitles(team, [m.to]);
}

/** The titles of a team's roles, by id (an id it does not know as it is). */
export function roleTitles(team: TeamView, ids: readonly string[]): string {
  return ids.map((id) => team.roles.find((r) => r.id === id)?.title ?? id).join(', ');
}

/** A team list with `team` added or replaced, newest first. */
export function upsertTeam(teams: readonly TeamView[], team: TeamView): TeamView[] {
  const next = teams.filter((t) => t.id !== team.id);
  next.push(team);
  return next.sort((a, b) => b.createdAt - a.createdAt);
}

/** The roles of a template after a start's overrides. */
export function applyOverrides(
  roles: readonly RoleDef[],
  overrides: Readonly<Record<string, RoleOverride>>,
): RoleDef[] {
  return roles.map((r) => {
    const o = overrides[r.id];
    if (!o) return r;
    return {
      ...r,
      ...(o.model ? { model: o.model } : {}),
      ...(o.effort ? { effort: o.effort } : {}),
      ...(o.permissionMode ? { permissionMode: o.permissionMode } : {}),
      ...(o.budgetUsd !== undefined ? { budgetUsd: o.budgetUsd } : {}),
      ...(o.autostart !== undefined ? { autostart: o.autostart } : {}),
      ...(o.machine !== undefined ? { machine: o.machine.trim() || undefined } : {}),
    };
  });
}

/** Where a role's `machine` runs it, in words: the computer's name, or "a
 * Windows computer" for `os:windows`. Empty for this computer. */
export function machineWords(spec: string | undefined): string {
  const s = (spec ?? '').trim();
  if (!s) return '';
  if (!s.startsWith('os:')) return s;
  const os = s.slice(3).trim();
  const label =
    os === 'windows' ? 'Windows' : os === 'macos' ? 'Mac' : os === 'linux' ? 'Linux' : os;
  return tr('any {os} computer', { os: label });
}

/** Where a role runs, for its card: the computer it runs on now, else what
 * its template names. */
export function roleComputer(r: RoleView): string {
  if (!r.machine) return '';
  return r.machine.name || machineWords(r.machine.spec);
}

/** The folder of this computer a role works in: the team's home folder
 * unless the role names another of the team's. Undefined when no session of
 * this computer works there: the folder was left out, or it is on a paired
 * computer. */
export function roleFolderHere(team: TeamView, role: RoleView): string | undefined {
  if (role.noFolder || role.machine?.inPlace) return undefined;
  if (!role.folder) return team.project;
  const f = team.folders?.find((x) => x.id === role.folder);
  return f && !f.machine ? f.path : undefined;
}

/** The running sessions of this computer that can take a role. */
export interface TakeCandidates {
  /** Started elsewhere (a terminal, an editor): one goes on as it runs, told
   * its tasks and held to the role's paths through the plugin. */
  elsewhere: SessionSummary[];
  /** Run by Mother Claude: one is restarted between turns as the role's
   * session, and is the team's to start and stop from then on. */
  ours: SessionSummary[];
}

/** A conversation of the HTTP API (its summary's limit `bridge_thread`): it
 * belongs to its client. */
function apiConversation(s: SessionSummary): boolean {
  return !!s.control?.limits?.some((l) => l?.code === 'bridge_thread');
}

/**
 * Which running sessions can take `role`, by what can never change about a
 * session or the role. A session started elsewhere works in the role's
 * folder or inside it. One Mother Claude runs is restarted as the role's
 * session, so it runs in that folder itself (Claude Code finds a
 * conversation by its folder), and the role runs on this computer without a
 * worktree of its own (Claude Code makes one only for a session that starts
 * in it). What may change — a turn that runs, a pause, the account — the
 * desktop refuses with the reason when it is asked.
 */
export function takeCandidates(
  team: TeamView,
  role: RoleView,
  sessions: readonly SessionSummary[],
): TakeCandidates {
  const out: TakeCandidates = { elsewhere: [], ours: [] };
  const folder = roleFolderHere(team, role);
  if (!folder) return out;
  const holds = new Set(team.roles.map((r) => r.sessionId).filter(Boolean));
  const restartable = !role.worktree && !role.machine;
  for (const s of sessions) {
    if (!s.live || s.machine || holds.has(s.id)) continue;
    if (!s.owned) {
      if (pathWithin(s.cwd, folder)) out.elsewhere.push(s);
    } else if (restartable && samePath(s.cwd, folder) && !apiConversation(s)) {
      out.ours.push(s);
    }
  }
  return out;
}

/** Whether starting these roles needs the dangerous right. */
export function needsDangerous(roles: readonly RoleDef[]): boolean {
  return roles.some((r) => DANGEROUS_MODES.includes(r.permissionMode ?? 'default'));
}

/** Parse a template typed as JSON: the template, or why it is not one. */
export function parseTemplate(text: string): { template?: TeamTemplate; error?: string } {
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch (e) {
    return {
      error: tr('Not JSON: {error}', { error: e instanceof Error ? e.message : String(e) }),
    };
  }
  if (!v || typeof v !== 'object' || Array.isArray(v)) {
    return { error: tr('A template is a JSON object.') };
  }
  const t = v as Partial<TeamTemplate>;
  if (typeof t.id !== 'string' || !Array.isArray(t.roles)) {
    return { error: tr('A template has an "id" and a list of "roles".') };
  }
  return { template: v as TeamTemplate };
}

/** A template as the editor shows it (the list's extra fields left out). */
export function templateJson(t: TeamTemplate | TemplateEntry): string {
  const copy: Record<string, unknown> = { ...t };
  delete copy['builtin'];
  delete copy['report'];
  return JSON.stringify(copy, null, 2);
}

/** One line about a role: its state and, while it waits, why. */
export function roleStatusLine(r: RoleView): string {
  const known = ROLE_STATE_LABELS[r.state];
  const label = known ? tr(known) : r.state;
  if (r.state === 'waiting' && r.waitReasons?.length) {
    return `${label}: ${r.waitReasons.join('; ')}`;
  }
  if (r.lastError && (r.state === 'stopped' || r.state === 'notStarted')) {
    return `${label} · ${r.lastError}`;
  }
  return label;
}

/** Lines of a textarea as a list (empty lines dropped). */
export function lines(text: string): string[] {
  return text
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
}

/** Open tasks (not done, failed or cancelled). */
export function openCount(team: TeamView): number {
  const c = team.counts;
  return (c.todo ?? 0) + (c.claimed ?? 0) + (c.in_progress ?? 0) + (c.review ?? 0);
}
