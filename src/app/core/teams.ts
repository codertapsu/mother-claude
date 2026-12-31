// Teams of Claude Code sessions (docs/TEAMS.md): the wire types of
// `/api/team-templates*`, `/api/teams*` and the `teams` WebSocket frame, and
// the pure helpers the Teams pages share. The label tables stay English and
// are translated where they are read (docs/I18N.md).

import { isChatGpt } from './chatgpt';
import { needsOf, needsWords, osWords } from './computers';
import { tr } from './i18n/i18n';
import type { ReportRow } from './capacity';
import type { SessionSummary } from './models';
import { ChosenMarks, RoleChosen, marksOf } from './role-models';
import type { RoutineView, TemplateRoutine } from './routines';
import type {
  ForTeam,
  GoalFrom,
  StartLink,
  TeamLink,
  TeamName,
  TeamRequest,
  TeamSlot,
  TeamSlotView,
} from './team-links';
import { pathWithin, samePath } from './paths';
import type { OutsideTool, ToolCount } from './team-tools';
import { resetClock } from '../shared/util';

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

/** Where a goal of the board is (docs/TEAMS.md "Goals"). */
export type GoalStatus = 'planning' | 'active' | 'done' | 'cancelled';

export const GOAL_STATUS_LABELS: Readonly<Record<GoalStatus, string>> = {
  planning: 'Planning',
  active: 'Active',
  done: 'Done',
  cancelled: 'Cancelled',
};

/** Who approves a goal's plan, or gives its final verdict: the lead (the
 * team) by itself, or the user. */
export type Approver = 'lead' | 'user';

/** What in a team's work waits for an approval, and whose
 * (`Template.approvals`): a goal's plan and the last verdict of its final
 * review (the lead's when absent), and a role the lead asks for (the
 * user's when absent). */
export interface Approvals {
  plan?: Approver;
  finish?: Approver;
  roles?: Approver;
}

/** Who approves each step when a template does not say (the server's
 * `Approvals::default`). */
export const DEFAULT_APPROVERS: Readonly<Record<keyof Approvals, Approver>> = {
  plan: 'lead',
  finish: 'lead',
  roles: 'user',
};

/** What a holder needs to go on (`board::NEEDS`). */
export const TASK_NEEDS = ['context', 'decision', 'access'] as const;

/** Tasks a task may build on (`board::MAX_DEPENDS`). */
export const MAX_DEPENDS = 16;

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

/** A role's state on its badge: a lead that stopped as it had nothing to do
 * rests, and comes back by itself. */
export function roleStateWords(r: Pick<RoleView, 'state' | 'rests'>): string {
  if (r.rests && r.state === 'stopped') return tr('Rests');
  return tr(ROLE_STATE_LABELS[r.state] ?? r.state);
}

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
  /** Its kind: the roles of one kind share the tasks written for the kind,
   * each task staying with the role that took it. */
  kind?: string;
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
  /** Who runs it, when that is not Claude: `chatgpt`. */
  assistant?: string;
  /** Who should run it where that is possible, when `assistant` names
   * nobody: `chatgpt` where a computer has it, else Claude. Settled as a
   * team starts. */
  prefers?: string;
  /** One of ChatGPT's that waits while ChatGPT's plan is used up; else Claude
   * has it until then. */
  awaitsChatgpt?: boolean;
  /** The computer it runs on: a paired computer's name or id, or
   * `os:windows` / `os:macos` / `os:linux`. Absent: the team's computer. */
  machine?: string;
  /** It runs on the team's computer, also in a team that spreads. */
  stays?: boolean;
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
  /** Who runs the gate on a worker's finished task: the lead (absent), or
   * Mother Claude (`auto`). */
  gateRunner?: GateRunner;
  /** How long Mother Claude gives the gate, in minutes (30 when absent). */
  gateMinutes?: number;
  /** Commands besides the gate, each with its own result, in order
   * (`MAX_CHECKS` at most). */
  checks?: Check[];
  /** What the lead does with a goal's work once its final review approved
   * it: leave it on the team's branch (absent), merge it into `target`, or
   * push it and open a pull request against `target`. */
  finish?: FinishStep;
  target?: string;
  [extra: string]: unknown;
}

/** Who runs a team's gate on a worker's finished task. */
export type GateRunner = 'lead' | 'auto';

/** A check of a template (`templates::Check`, docs/TEAMS.md "Checks"): a
 * command besides the gate, with its own result — for the tasks of one
 * folder or of some classes, or only when certain files changed; `whole`:
 * on a goal's whole change instead, before its final review. */
export interface Check {
  id: string;
  /** What it checks, in a few words. */
  title?: string;
  cmd: string;
  /** A folder slot's id, or `home`; absent: every folder, as the gate. */
  folder?: string;
  /** The task classes it checks; empty: every class. */
  classes?: string[];
  /** Globs on the files a task changed, from its role's folder; empty:
   * whatever it changed. */
  paths?: string[];
  /** How long it may run, in minutes (absent: the gate's). */
  minutes?: number;
  /** It runs on a goal's whole change, in the home folder, instead of on
   * each task. */
  whole?: boolean;
  /** The computer it runs on: a paired one's name or id, or `os:windows`,
   * `os:macos`, `os:linux`. Absent: this computer, as the gate. */
  machine?: string;
  /** The files it brings back once its command passed, such as an
   * installer: globs below the folder it runs in. Only for a `whole`
   * one. */
  artifacts?: string[];
  [extra: string]: unknown;
}

/** Checks a template may have besides its gate. */
export const MAX_CHECKS = 6;
/** Globs of files a check may bring back, and files it brings at most. */
export const MAX_PACKAGE_FILES = 10;
/** The most minutes a check that names a computer may take. */
export const MACHINE_CHECK_MINUTES_MAX = 120;
/** The systems a role or a check may name in place of a computer. */
export const OSES: readonly string[] = ['os:windows', 'os:macos', 'os:linux'];
export const CHECK_ID_MAX = 32;
export const CHECK_TITLE_MAX = 80;
/** Globs a check or a review stage may name. */
export const MAX_FILE_GLOBS = 20;
/** The id the template's gate has among a run's checks. */
export const GATE_CHECK = 'gate';

/** A goal's finish step (`templates::FinishStep`). */
export type FinishStep = 'keep' | 'merge' | 'pr' | 'handOver';

/** One stage of a template's review: who reviews a worker's finished task
 * there, and what they look at. Never the role that did the work. */
export interface ReviewStage {
  id: string;
  /** A role's id, a kind (any role of it but the one that did the work),
   * `lead` or `user`. */
  by: string;
  /** What the reviewer looks at there. */
  focus?: string;
  /** The task classes it reviews; empty: every class (`other` takes a task
   * without a class too). With `finalOnly`: the work a goal has to have for
   * it, or work without a class; empty: every goal. */
  classes?: string[];
  /** It takes a task only when the task changed a file one of these globs
   * matches (or Mother Claude could not read what it changed); empty:
   * whatever it changed. A goal's final review is in every stage. */
  paths?: string[];
  /** For a goal's final review alone: no task goes through it. */
  finalOnly?: boolean;
  [extra: string]: unknown;
}

/** The review stages a template's teams cannot skip. */
export interface TemplateReview {
  stages: ReviewStage[];
  /** Rounds with its role's conversation before a new session takes a
   * task sent back (3 when absent). */
  maxRounds?: number;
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

/** What to ask a team made from a template: a brief to start it with,
 * what to have ready first, and what comes out. A team never reads it. */
export interface TemplateExample {
  title: string;
  /** What to have ready before starting the team. */
  setup?: string;
  /** The brief: the lead's first message, the team's first goal. */
  brief: string;
  /** What the team delivers. */
  outcome?: string;
  [extra: string]: unknown;
}

/** What a template's team is for: the Templates page groups by it. */
export type TemplateCategory =
  'software' | 'product' | 'marketing' | 'content' | 'research' | 'business';

/** The categories in the order the Templates page lists them. */
export const TEMPLATE_CATEGORIES: readonly TemplateCategory[] = [
  'software',
  'product',
  'marketing',
  'content',
  'research',
  'business',
];

/** A category in the user's words; another word is "Other". */
export function categoryWords(c: string | undefined): string {
  switch (c) {
    case 'software':
      return tr('Software');
    case 'product':
      return tr('Products, apps & games');
    case 'marketing':
      return tr('Marketing & media');
    case 'content':
      return tr('Writing & content');
    case 'research':
      return tr('Research & data');
    case 'business':
      return tr('Business & operations');
    default:
      return tr('Other');
  }
}

/** A template's category, as the Templates page groups it: one of
 * `TEMPLATE_CATEGORIES`, else `other`. */
export function categoryOf(t: Pick<TeamTemplate, 'category'>): TemplateCategory | 'other' {
  const c = t.category as TemplateCategory | undefined;
  return c && TEMPLATE_CATEGORIES.includes(c) ? c : 'other';
}

/** Templates under one heading: the built-ins of a category, or yours. */
export interface TemplateGroup<T> {
  key: TemplateCategory | 'other' | 'yours';
  label: string;
  templates: T[];
}

/** The templates as the Templates page and *Start a team* list them: the
 * built-ins by what they are for, in `TEMPLATE_CATEGORIES` order (Other
 * last), then yours, each in the order given. Empty headings are left
 * out. */
export function templateGroups<T extends { builtin: boolean; category?: string }>(
  list: readonly T[],
): TemplateGroup<T>[] {
  const groups: TemplateGroup<T>[] = [];
  for (const key of [...TEMPLATE_CATEGORIES, 'other'] as const) {
    const templates = list.filter((t) => t.builtin && categoryOf(t) === key);
    if (templates.length) groups.push({ key, label: categoryWords(key), templates });
  }
  const yours = list.filter((t) => !t.builtin);
  if (yours.length) groups.push({ key: 'yours', label: tr('Your templates'), templates: yours });
  return groups;
}

export interface TeamTemplate {
  id: string;
  name: string;
  description?: string;
  /** What its team is for (`TEMPLATE_CATEGORIES`; another word is listed
   * under Other). */
  category?: string;
  /** Briefs to start its team with (at most 4). */
  examples?: TemplateExample[];
  roles: RoleDef[];
  integration?: Integration;
  idleStopMinutes?: number;
  /** The teams that work for its team, each started by you (at most 8). */
  teams?: TeamSlot[];
  /** The globs of the files those teams share (at most 20): each hears when
   * one changes. */
  shared?: string[];
  /** The tools of other apps its roles use: whoever starts its team says
   * which run without a card. */
  outsideTools?: OutsideTool[];
  /** The folders it needs besides the home folder (at most 8). */
  folders?: FolderSlot[];
  flow?: Handoff[];
  /** What waits for whose approval (the lead's when absent). */
  approvals?: Approvals;
  /** The review stages its teams cannot skip. */
  review?: TemplateReview;
  /** The editor's node positions: by role id, `MERGE_NODE` for the merge
   * node and `REVIEW_NODE` for the review node (role ids never contain
   * `@`). */
  layout?: Record<string, NodePosition>;
  /** Routines it comes with: offered when a team starts from it, each kept
   * only when its starter picks it (five at most). */
  routines?: TemplateRoutine[];
  [extra: string]: unknown;
}

/** The merge node's key in a template's `layout`. */
export const MERGE_NODE = '@merge';
/** The review node's key in a template's `layout`: drawn while the template
 * has review stages. */
export const REVIEW_NODE = '@review';
/** The longest note on a handoff. */
export const HANDOFF_NOTE_MAX = 200;
/** The longest role id (it names the role's worktree). */
export const ROLE_ID_MAX = 32;
/** The most roles a template may have. */
export const MAX_ROLES = 16;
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

/** The most review stages a template may name (`templates::MAX_STAGES`). */
export const MAX_STAGES = 4;
/** The longest stage id, and the longest focus a stage gives its reviewer. */
export const STAGE_ID_MAX = 32;
export const STAGE_FOCUS_MAX = 500;
/** Who reviews a stage besides a role or a kind: the lead, or the user. */
export const BY_LEAD = 'lead';
export const BY_USER = 'user';
/** The rounds of review a task gets from its role's conversation when the
 * template does not say, and the most it may give (`review.maxRounds`). */
export const DEFAULT_MAX_ROUNDS = 3;
export const ROUNDS_MAX = 9;
/** How long Mother Claude gives the gate when the template does not say,
 * and the longest it may give (`integration.gateMinutes`). */
export const DEFAULT_GATE_MINUTES = 30;
export const GATE_MINUTES_MAX = 240;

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
  /** How many earlier versions it keeps (absent: none). */
  revisions?: number;
}

/** An earlier version of a template, as listed (`GET
 * /api/team-templates/{id}/revisions`, the newest first). */
export interface TemplateRevisionRow {
  n: number;
  /** When it was saved (0: nobody knows). */
  savedAt: number;
  /** When a later save replaced it. */
  replacedAt: number;
  name: string;
  /** How many roles it had. */
  roles: number;
}

/** An earlier version of a template whole, and what validation says of it
 * now (`GET …/revisions/{n}`). */
export interface TemplateRevision {
  n: number;
  savedAt: number;
  replacedAt: number;
  template: TeamTemplate;
  report: TemplateReport;
}

/** A running team's settings an edit replaced, as listed (`GET
 * /api/teams/{id}/revisions`, the newest first), with that edit. */
export interface TeamRevisionRow {
  n: number;
  savedAt: number;
  replacedAt: number;
  /** `add`, `change`, `remove` or `settings` (another: a newer build's). */
  edit: string;
  role?: string | null;
  roleTitle?: string | null;
  /** What it changed, in words. */
  words?: string;
  /** Who made it: `desktop`, a device's name, `lead`. */
  by: string;
  roles: number;
}

/** A team's earlier settings whole (`GET …/revisions/{n}`): its template
 * then, and each role's own account then. */
export interface TeamRevision extends TeamRevisionRow {
  template: TeamTemplate;
  accounts?: Record<string, string>;
  /** What the person had chosen for its roles then; absent: from before that
   * was kept. */
  chosen?: Record<string, RoleChosen>;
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

/** A command run to check a task's work: as its role reported it (its
 * claim), or Mother Claude's own run of the team's gate (`verified`). */
export interface Evidence {
  cmd: string;
  /** The computer Mother Claude ran it on, when that was another one. */
  on?: string;
  exit?: number;
  /** The end of what it printed. */
  tail?: string;
  /** Mother Claude ran it (the gate), not the role. */
  verified?: boolean;
}

/** How a finisher found one of its task's acceptance criteria. (A status a
 * newer version writes reads as `notRun`: never as passed.) */
export type AcceptanceStatus = 'passed' | 'failed' | 'blocked' | 'notRun';

/** A finisher's answer to one of its task's acceptance criteria, at its
 * `task_done`: its claim, not a check of Mother Claude's. */
export interface AcceptanceResult {
  /** The criterion, by its number in the task's list (1 first). */
  item: number;
  status: AcceptanceStatus;
  /** What showed it. */
  note?: string;
}

/** What a task's work changed, as Mother Claude read it between the commits
 * it recorded at the task's `task_done` (`board::Changed`) — never a list
 * its role gave. */
export interface WorkChanged {
  files: number;
  added: number;
  removed: number;
  /** The first 50 of those files. */
  names?: string[];
  /** Of them, the ones the files its task names do not match: the first 20,
   * and how many in all. None when its task names no file. */
  outside?: string[];
  outsideTotal?: number;
  /** Another role may change some of these files too, in the folder both work
   * in: they may be its. */
  beside?: boolean;
  /** The tasks its role did meanwhile in the same folder that some of these
   * files may be of. */
  meanwhile?: number[];
}

/** What Mother Claude found of a file a task names to deliver
 * (`board::DeliveredState`). (A state a newer version writes reads as
 * `notChecked`: never as there.) */
export type DeliveredState = 'ok' | 'missing' | 'empty' | 'unchanged' | 'notAFile' | 'notChecked';

/** One file a task names to deliver, as Mother Claude found it at the
 * task's `task_done` (`board::Delivered`): never its finisher's claim. */
export interface Delivered {
  /** As the task names it. */
  path: string;
  state: DeliveredState;
  /** Its size. */
  bytes?: number;
  /** Read in the commit the board recorded: its object there. */
  blob?: string;
  /** Read in its folder: its content's SHA-256. */
  sha256?: string;
}

/** How many files a task names to deliver, at most (`MAX_DELIVERABLES`). */
export const MAX_DELIVERABLES = 10;

/** How each state of a deliverable reads. */
export const DELIVERED_LABELS: Readonly<Record<DeliveredState, string>> = {
  ok: 'Delivered',
  missing: 'Missing',
  empty: 'Empty',
  unchanged: 'Unchanged',
  notAFile: 'Not a file',
  notChecked: 'Not checked',
};

/** A file a task names to deliver, with what Mother Claude found of it. */
export interface DeliverableItem {
  /** Its number in the task's list (1 first): what reading it names. */
  n: number;
  path: string;
  /** What the check at its `task_done` found; none before it finished. */
  found?: Delivered;
}

/** The files a task names to deliver, in its order, each with what the
 * check at its `task_done` found of it. */
export function deliverablesOf(t: TeamTask): DeliverableItem[] {
  const found = t.result?.delivered ?? [];
  return (t.deliverables ?? []).map((path, i) => ({
    n: i + 1,
    path,
    found: found.find((d) => d.path === path),
  }));
}

/** The deliverable may be read from its task: the task finished and the
 * check found the file there (the server reads only that). */
export function mayReadDeliverable(t: TeamTask, d: DeliverableItem): boolean {
  return !!t.result && d.found?.state === 'ok';
}

/** A file one of a goal's tasks delivered. */
export interface GoalResult {
  task: TeamTask;
  item: DeliverableItem;
}

/** What goal `goal`'s tasks delivered and Mother Claude's check found, by
 * the task that delivered it (the first first): of a file delivered again,
 * the newest. */
export function resultsOf(goal: number, tasks: readonly TeamTask[]): GoalResult[] {
  const when = (t: TeamTask) => t.endedAt ?? t.updatedAt;
  const newest = new Map<string, GoalResult>();
  // (A rewrite that was given up leaves the one before it standing.)
  const over = (t: TeamTask) => t.status === 'cancelled' || t.status === 'failed';
  const done = tasks.filter((t) => t.goalId === goal && !!t.result && !over(t));
  for (const task of [...done].sort((a, b) => when(a) - when(b) || a.id - b.id)) {
    for (const item of deliverablesOf(task)) {
      // (Two roles may work in two folders.)
      const key = `${task.role ?? ''}|${item.path}`;
      if (mayReadDeliverable(task, item)) newest.set(key, { task, item });
    }
  }
  return [...newest.values()].sort((a, b) => a.task.id - b.task.id || a.item.n - b.item.n);
}

/** Where a deliverable is played or saved from (`GET …/deliverables/{n}/open`):
 * an address for this page alone, for a while — or how much of it has come
 * from another computer yet. */
export interface OpenedDeliverable {
  url?: string;
  mime?: string;
  size?: number;
  coming?: { have: number; size: number };
}

/** Such an address: as the server gave it (`url`), and as a player or a
 * download reads it (`src`). */
export interface MediaAddress {
  url: string;
  src: string;
  size: number;
}

/** A deliverable as Mother Claude shows it (`GET …/deliverables/{n}`):
 * UTF-8 text, or an image, a film or a recording told by its first bytes. */
export interface DeliverableView {
  task: number;
  n: number;
  path: string;
  size: number;
  /** `commit`: the object the board recorded; `folder`: the file as it is
   * now in its folder. */
  from: 'commit' | 'folder';
  /** A film (`video`), a recording (`audio`) and any other `file` come from
   * an address of their own (`openTaskDeliverable`). */
  kind: 'text' | 'image' | 'video' | 'audio' | 'file';
  /** Why a `file` is not shown. */
  why?: string;
  /** The computer that alone has it: it comes here once it is played or
   * saved. */
  elsewhere?: string;
  /** Text: Markdown (by its name) or as it is. */
  format?: 'markdown' | 'plain';
  mime: string;
  text?: string;
  /** An image's bytes, in base64. */
  data?: string;
  blob?: string;
  sha256?: string;
  /** Read from its folder: it differs from what the check found. */
  changedSince?: boolean;
}

export interface TaskResult {
  summary: string;
  branch?: string;
  /** The files its role said it changed: its claim. */
  changedFiles?: string[];
  gatePassed?: boolean;
  /** What its holder is not sure of, or found wrong: done with concerns. */
  concerns?: string[];
  evidence?: Evidence[];
  /** Its role's answers to the task's acceptance criteria. */
  acceptance?: AcceptanceResult[];
  /** What its work changed, read by Mother Claude. */
  changed?: WorkChanged;
  /** The files its task names to deliver, as Mother Claude found them. */
  delivered?: Delivered[];
}

/** How each answer to an acceptance criterion reads. */
export const ACCEPTANCE_LABELS: Readonly<Record<AcceptanceStatus, string>> = {
  passed: 'Passed',
  failed: 'Failed',
  blocked: 'Blocked',
  notRun: 'Not run',
};

/** A criterion of a task's acceptance, with its role's answer to it. */
export interface AcceptanceItem {
  /** Its number in the task's list (1 first). */
  item: number;
  /** The criterion; none for an answer to one no longer in the list. */
  text?: string;
  answer?: AcceptanceResult;
}

/** A task's acceptance criteria, each with its role's answer, then any
 * answer to a criterion no longer in its list (the list changed since). */
export function acceptanceOf(t: TeamTask): AcceptanceItem[] {
  const answers = t.result?.acceptance ?? [];
  const items: AcceptanceItem[] = (t.acceptance ?? []).map((text, i) => ({
    item: i + 1,
    text,
    answer: answers.find((a) => a.item === i + 1),
  }));
  const stale = answers
    .filter((a) => a.item < 1 || a.item > items.length)
    .map((a) => ({ item: a.item, answer: a }));
  return [...items, ...stale];
}

/** Why a task nobody holds must not start yet, or what its holder needs to
 * go on (`board::Wait`): Mother Claude's own, also written as the task's
 * `blocked` text — but for a need, whose text is the holder's question. */
export interface TaskWait {
  /** `goal` (its goal's plan is not approved yet), `after` (its goal comes
   * after goals that are not done), `deps` (tasks it builds on are not
   * done), `merge` (their work is not merged yet), `team` (another team
   * does it), `proposal` (a worker proposed it), `need`, `later` (its role
   * set it aside until a time); another kind a newer version wrote. */
  kind: string;
  /** The goal, the goals or the tasks it waits for; for a team, its goal
   * there. */
  on?: number[];
  /** That team's label. */
  team?: string;
  /** Of those goals or tasks, the ones that ended without being done. */
  ended?: number[];
  /** What the holder needs (`TASK_NEEDS`). */
  need?: string;
  /** The user is to answer it. */
  askUser?: boolean;
  /** `later`: its role set it aside until then (epoch ms), for this. */
  until?: number;
  note?: string;
  /** What you do elsewhere for it meanwhile, in a line. */
  forUser?: string;
  /** Its role takes other tasks meanwhile. */
  takeNext?: boolean;
}

/** What the lead or the user decided, rather than let the work stall. */
export interface Ruling {
  decided: string;
  why: string;
  costIfWrong: string;
}

/** A ruling as the board keeps it: who gave it, when, on what. */
export interface Decision extends Ruling {
  at: number;
  by: string;
  task?: number;
  goal?: number;
}

/** Your answer to a question the lead asked on a goal. */
export interface QuestionAnswer {
  at: number;
  by: string;
  /** The options picked, by their numbers (1 first). */
  picked?: number[];
  /** What you wrote. */
  text?: string;
}

/** A question the lead asks you about a goal (`board::Question`): a state
 * on the goal, answered on its sheet from any device, and kept with it as
 * what was agreed. */
export interface GoalQuestion {
  /** Its number on its goal, from 1. */
  id: number;
  text: string;
  /** The answers it offers; none: an answer in words. */
  options?: string[];
  /** More than one option may be picked. */
  multi?: boolean;
  /** An answer in words is welcome beside the options. */
  freeText?: boolean;
  /** What its answer changes: why the lead asks. */
  why?: string;
  /** The option the lead recommends, by its number (1 first). */
  recommended?: number;
  askedAt: number;
  askedBy: string;
  answer?: QuestionAnswer;
  /** When the lead took it back unanswered. */
  withdrawnAt?: number;
}

/** `POST /api/teams/{id}/goals/{goal}/questions/{q}`: the options picked,
 * by their numbers, and what you wrote; one of them at least. */
export interface AnswerBody {
  picked?: number[];
  text?: string;
}

/** The longest answer in words (`board::ANSWER_MAX`). */
export const ANSWER_MAX = 4000;

/** How many goals a goal comes after, at most (`board::MAX_AFTER`). */
export const MAX_AFTER = 8;

/** It waits for your answer: neither answered nor withdrawn. */
export function questionOpen(q: GoalQuestion): boolean {
  return !q.answer && q.withdrawnAt === undefined;
}

/** A goal's questions that wait for your answer, oldest first. */
export function openQuestions(g: TeamGoal): GoalQuestion[] {
  return (g.questions ?? []).filter(questionOpen);
}

/** What a suggestion of the lead's would change (`board::SuggestionKind`);
 * `other`: a kind a newer version wrote, shown and never applied. */
export type SuggestionKind = 'charterAppend' | 'reviewRounds' | 'stage' | 'check' | 'other';

/** A change the lead suggests to its team as it closes a goal
 * (`board::Suggestion`): it changes the team only once you apply it, as an
 * edit of yours. */
export interface GoalSuggestion {
  /** Its number on its goal, from 1. */
  id: number;
  kind: SuggestionKind;
  /** The role whose charter it adds to (`charterAppend`). */
  role?: string;
  /** The line it adds to a charter, or the change in a line. */
  text?: string;
  /** The rounds (`reviewRounds`), the stage or the check it adds. */
  value?: unknown;
  /** What the goal showed. */
  why: string;
  state: 'open' | 'applied' | 'dismissed';
  suggestedAt: number;
  suggestedBy: string;
  decided?: { at: number; by: string };
}

/** `POST …/goals/{goal}/suggestions/{s}/apply`. */
export interface ApplySuggestionBody {
  /** The SHA-256 of the commands a check would have Mother Claude run. */
  acceptCommand?: string;
  /** Change the template the team was made from too, as a new version. */
  alsoTemplate?: boolean;
}

export interface AppliedSuggestion {
  team: TeamView;
  goal?: TeamGoal;
  /** With `alsoTemplate`: the template as saved (`null`: it could not be). */
  template?: TeamTemplate | null;
}

/** The send-backs of a goal's tasks at one review stage (`retro::StageCount`;
 * `stage` empty: a review without stages). */
export interface StageCount {
  stage: string;
  count: number;
}

/** One role's part in a goal (`retro::RoleRetro`). */
export interface RoleRetro {
  role: string;
  title: string;
  /** Its tasks in this goal, and how many were sent back. */
  tasks: number;
  sentBack: number;
  /** On the team's whole board: its tasks a review read, and how many of
   * them were sent back at least once. */
  reviewed: number;
  reviewedSentBack: number;
  /** How long it worked on its tasks here, and how long they waited: for a
   * check, a review, an answer or the role itself. An older server says
   * neither. */
  workedMs?: number;
  waitedMs?: number;
  /** Why it is flagged: a record clearly worse than the rest of the team's. */
  flag?: string;
}

/** What a goal's tasks were in, in milliseconds (`timing::Parts`). */
export interface TimeParts {
  workMs: number;
  fixesMs: number;
  checksMs: number;
  reviewWaitMs: number;
  reviewMs: number;
  leadMs: number;
  youMs: number;
  queueMs: number;
  /** Set aside by their roles: they waited for something outside. An older
   * server says none. */
  asideMs?: number;
}

/** Where a goal's time went (`timing::GoalTime`). */
export interface GoalTime {
  parts: TimeParts;
  /** The longest row of its tasks that build on one another. */
  row?: {
    /** Their numbers, in the order they run. */
    tasks: number[];
    /** How many have not ended. */
    left: number;
    /** The role they are all for, when they are for one. */
    role?: string;
    /** How long what is left takes at the pace so far (an estimate). */
    leftMs?: number;
  };
}

/** `GET /api/teams/{id}/goals/{goal}/retrospective`: how a goal went,
 * computed at each read (`orchestration::retro`). */
export interface GoalRetrospective {
  goal: number;
  title: string;
  status: GoalStatus;
  createdAt: number;
  endedAt?: number;
  /** From its creation to its end, or to now while it is open. */
  minutes: number;
  tasks: { total: number; done: number; failed: number; cancelled: number; open: number };
  /** Its tasks a review read, and those accepted at their first review. */
  reviewed: number;
  firstPass: number;
  sentBack: StageCount[];
  /** Failed runs of Mother Claude's checks: on its tasks, on its whole change. */
  checksFailed: number;
  wholeFailed: number;
  /** Times a new session of a role took one of its tasks over. */
  freshSessions: number;
  rulings: number;
  neededYou: {
    plans: number;
    questions: number;
    taskQuestions: number;
    verdicts: number;
    rulings: number;
    total: number;
  };
  cost?: ReportRow;
  roles: RoleRetro[];
  /** Where its time went; an older server does not say. */
  time?: GoalTime;
  estimateNote: string;
}

/** A goal of a team's board: what its tasks are for. */
export interface TeamGoal {
  id: number;
  title: string;
  /** What it is for, and what done looks like. */
  brief?: string;
  status: GoalStatus;
  /** The goals it comes after: its tasks start once each of them is done,
   * from where their work left the team's branch. */
  after?: number[];
  /** Where its plan is written: a path in the repository. */
  planRef?: string;
  /** What came of it. */
  report?: string;
  /** Its plan waits for an approval since then: yours, or the leading
   * lead's (`asksLeader`). */
  askedAt?: number;
  /** The task of the team this one works for that it is. */
  from?: GoalFrom;
  /** That team's lead left what it waits for to you. */
  forUser?: boolean;
  /** The commit its work started from. */
  base?: string;
  /** While it plans: its plan's revision as it is now (its brief, its plan
   * file, its tasks), which an approval names. */
  planRev?: string;
  /** Its final review, once Mother Claude opened it. */
  review?: GoalReview;
  /** How it was closed as done. */
  finish?: GoalFinished;
  /** What the lead asked you about it, and your answers: what was agreed. */
  questions?: GoalQuestion[];
  /** What the lead suggests changing in the team, from its close. */
  suggestions?: GoalSuggestion[];
  /** What the checks on its whole change made and Mother Claude keeps. */
  packages?: GoalPackage[];
  createdBy: string;
  createdAt: number;
  updatedAt: number;
  endedAt?: number;
  history?: TaskHistoryEntry[];
}

/** `POST /api/teams/{id}/goals`. */
export interface GoalDraft {
  title: string;
  brief?: string;
  planRef?: string;
  status?: GoalStatus;
  /** The goals it comes after. */
  after?: number[];
}

/** `PATCH /api/teams/{id}/goals/{goal}`: what changes. */
export interface GoalPatch {
  title?: string;
  brief?: string;
  status?: GoalStatus;
  planRef?: string;
  report?: string;
  ruling?: Ruling;
  /** With `status: 'active'` on a planning goal: the plan revision the
   * approval is for (`409 plan_changed` once it changed). */
  planRev?: string;
  /** The goals it comes after: the whole list (`[]` for none). */
  after?: number[];
  /** With `cancelled`: you saw what of other teams goes with it (`409
   * confirm_links`). */
  confirmLinks?: true;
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

/** Who gives a task's verdict at its review stage (`board::Reviewer`): a
 * role, any role of a kind but the one that did the work, the lead, you. */
export type Reviewer = 'role' | 'kind' | 'lead' | 'user' | 'leading';

/** Where a finished task's review is (`board::ReviewState`). */
export interface ReviewState {
  /** The stage (its id in the template's review). */
  stage: string;
  reviewer: Reviewer;
  /** The role or the kind that reviews there. */
  by?: string;
  /** 1 for its first review, one more each time it came back to review. */
  round: number;
  /** The review task open at this stage. */
  child?: number;
  /** Sent back past its role's rounds: a new session of the role takes it,
   * on a stronger model unless the person chose the role's. */
  fresh?: boolean;
  /** Sent back past those rounds too: it waits for a ruling. */
  needsRuling?: boolean;
}

/** How much a review finding matters. */
export type Severity = 'critical' | 'important' | 'minor';
export const SEVERITIES: readonly Severity[] = ['critical', 'important', 'minor'];
/** Whether a task's work does what its packet asks. */
export type SpecVerdict = 'ok' | 'missing' | 'extra';
export const SPEC_VERDICTS: readonly SpecVerdict[] = ['ok', 'missing', 'extra'];
/** The most findings a verdict carries, and things it could not check. */
export const MAX_FINDINGS = 30;
export const MAX_CANNOT_VERIFY = 10;

/** One problem a reviewer found. */
export interface Finding {
  severity: Severity;
  /** The file, as the reviewer named it. */
  file?: string;
  line?: number;
  text: string;
}

/** A verdict on a task's work at one stage of its review. */
export interface Verdict {
  at: number;
  /** Who gave it, as the history names them. */
  by: string;
  /** Its stage; absent: the lead's review on a team without stages. */
  stage?: string;
  round?: number;
  verdict: 'approve' | 'changes';
  spec: SpecVerdict;
  summary?: string;
  findings?: Finding[];
  /** What the reviewer could not check. */
  cannotVerify?: string[];
  /** Where its work ended when the verdict was given. */
  head?: string;
}

/** Where a goal's final review stands (`board::FinalState`): it waits at its
 * stage, a verdict asked for changes (the lead writes the fixes), or every
 * stage approved it (the finish step is the lead's). */
export type FinalState = 'open' | 'changes' | 'approved';

/** A goal's final review on its whole change (`board::GoalReview`). */
export interface GoalReview {
  /** The stage it is at, as a task's review keeps one. */
  at: ReviewState;
  state: FinalState;
  /** The change it reviews: where the goal's work started, and the tip of
   * the team's branch when this round opened. */
  base?: string;
  head?: string;
  openedAt: number;
  approvedAt?: number;
  verdicts?: Verdict[];
  /** Mother Claude's run of the checks on its whole change: this round's
   * review task opens once it has ended (a failure asks for changes). */
  gate?: GateRun;
}

/** How a goal was closed as done: its finish step, as Mother Claude found
 * it (`board::Finished`). */
export interface GoalFinished {
  step: FinishStep;
  /** The commit its final review approved, else the team's branch tip. */
  commit?: string;
  /** The branch it was merged into, or its pull request is against. */
  target?: string;
  /** That branch's tip, when Mother Claude found the merge. */
  targetTip?: string;
  merged?: boolean;
  /** Its pull request, as the lead gave it (not checked). */
  pullRequest?: string;
  /** With a pull request: the team's branch was pushed at `commit`, as
   * the home repository knows it (absent: no push known there). */
  pushed?: boolean;
  /** The remote-tracking branch read (`origin/team/login`), and its tip
   * then. */
  pushedRef?: string;
  pushedTip?: string;
  at: number;
  by: string;
}

/** A verdict as you give it (`POST …/tasks/{task}/review`, and a goal's). */
export interface VerdictDraft {
  verdict: 'approve' | 'changes';
  spec?: SpecVerdict;
  summary?: string;
  findings?: Finding[];
  cannotVerify?: string[];
  ruling?: Ruling;
  /** The commit it was given on: the work's head as it was read (`409
   * work_moved` once the work moved on). */
  head?: string;
}

/** Where a task's work starts and ends, as Mother Claude read them
 * (`board::Work`). */
export interface TaskWork {
  base?: string;
  head?: string;
  /** Tracked files were changed and not committed at its last task_done. */
  dirty?: boolean;
  /** Its role shares a checkout: the range may hold other roles' commits. */
  shared?: boolean;
}

/** The code a task starts from (`board::Start`): the team's newest, or the
 * commit under review for a review task. */
export interface TaskStart {
  /** The commit its role's worktree is to hold before the work begins. */
  tip: string;
  /** Where that worktree was when the task was handed out. */
  from: string;
  /** What its role runs first to bring it there, one git command at a
   * time; none: it was there already. */
  commands?: string[];
  /** A merge or the like was under way in the worktree: its role ends that
   * first. */
  busy?: boolean;
  /** Mother Claude set it itself: its own copy, on another computer. */
  set?: boolean;
}

/** Whether a finished task's work is in the team's code (`board::Merge`);
 * a done task without one has nothing that waits. */
export interface TaskMerge {
  /** `waiting`: the lead has not merged it yet; `found`: Mother Claude found
   * its commit in the team's code; `said`: the lead or you said so. (Another
   * state is a newer version's: nothing waits for it here.) */
  state: string;
  /** The commit its work ended at. */
  commit: string;
  /** Since when it waits, or when it was found or said to be merged. */
  at: number;
}

/** Where Mother Claude's run of a team's gate is. */
export type GateState =
  'queued' | 'running' | 'passed' | 'failed' | 'timedOut' | 'cancelled' | 'error';

/** Mother Claude's run of the team's gate on a worker's finished task. */
export interface GateRun {
  /** 1 for the task's first run, one more for each after it. */
  run: number;
  state: GateState;
  /** The command, as the team was started with it. */
  cmd: string;
  queuedAt: number;
  startedAt?: number;
  endedAt?: number;
  /** The commit the worktree was at when it started. */
  commit?: string;
  exit?: number;
  /** The end of what it printed. */
  tail?: string;
  /** Why it did not run or finish. */
  note?: string;
  /** A pass ends the task: nothing reviews it. */
  thenDone?: boolean;
  failedBefore?: number;
  /** Its checks in turn, when it runs more than the gate (absent: the
   * gate alone, `cmd`). It stops at the first that does not pass. */
  steps?: GateStep[];
  /** What the application it ran on was put together from, when its parts
   * have repositories of their own: the team's own code first. */
  together?: PartVersion[];
}

/** One part of an application as a run had it (`board::Version`). */
export interface PartVersion {
  /** The folder of the whole; absent: the leading team's own code. */
  mount?: string;
  /** Its team's label, or the title of one nobody started. */
  team: string;
  /** Absent: it was not in it. */
  commit?: string;
  /** The leading lead accepted that version. */
  accepted?: boolean;
}

/** One check of a run (`board::GateStep`): its id (`gate` for the
 * template's gate), its command and how it ended. */
export interface GateStep {
  check: string;
  cmd: string;
  state: GateState;
  exit?: number;
  /** The end of what it printed. */
  tail?: string;
  /** Why it did not run or finish. */
  note?: string;
  /** The paired computer it runs on (its id), and its name; absent: this
   * one. */
  machine?: string;
  machineName?: string;
  /** Its run there (`run_…`). */
  there?: string;
  /** Why it waits for that computer, and since when. */
  waits?: GateWait;
  /** Who decided to go on without it: it never ran. */
  skippedBy?: string;
  /** Its command passed there; the files it brings back are on their way. */
  coming?: { files: number; bytes: number };
  startedAt?: number;
  endedAt?: number;
}

/** A step that waits for the computer it runs on (`board::GateWait`). */
export interface GateWait {
  why: string;
  since: number;
}

/** What a check made of a goal's whole change and Mother Claude keeps: the
 * newest of each check (`board::Package`). */
export interface GoalPackage {
  /** The check's id, and its title. */
  check: string;
  title?: string;
  /** The paired computer it was made on; absent: this one. */
  machine?: string;
  machineName?: string;
  /** The run that made it, and the commit it was made of. */
  run: number;
  commit?: string;
  at: number;
  files: PackageFile[];
  /** What of the files its check names did not come, and why. */
  note?: string;
}

/** One file of a package: never opened or run by Mother Claude. */
export interface PackageFile {
  /** Below the folder its check ran in, with `/`. */
  path: string;
  size: number;
  sha256: string;
}

/** Where a check that names a computer runs (`computers::CheckPlace`). */
export interface CheckPlace {
  check: string;
  /** The paired computer's id; absent: this computer. */
  machine?: string;
  name: string;
  /** Why nothing can run there now. */
  whyNot?: string;
}

/** A page of a gate run's log. */
export interface LogPage {
  from: number;
  to: number;
  size: number;
  text: string;
  more: boolean;
}

/** `GET …/tasks/{task}/gate`: its last run and the end of its log. */
export interface GateView {
  gate: GateRun;
  log?: LogPage | null;
}

/** How a file changed between where a task's work started and ended. */
export type FileChange = 'added' | 'modified' | 'deleted' | 'renamed' | 'typeChanged' | 'other';

/** One file a task's (or a goal's) work changed. */
export interface DiffFile {
  path: string;
  /** Its path before, when it was renamed. */
  from?: string;
  change: FileChange;
  /** Lines added and removed; none for a binary file. */
  added?: number;
  removed?: number;
  /** Its patch, when it was asked for and fit. */
  patch?: string;
  /** The patch was cut at the budget. */
  cut?: boolean;
}

/** `GET …/tasks/{task}/diff` (and a goal's): what its work changed. Without
 * git, only the files its roles said they changed. */
export interface WorkDiff {
  task?: number;
  goal?: number;
  title?: string;
  status?: string;
  git: boolean;
  changedFiles?: string[];
  base?: string;
  head?: string;
  /** The commits from where it started to where it ended. */
  commits?: number;
  linear?: boolean;
  files?: DiffFile[];
  filesTotal?: number;
  added?: number;
  removed?: number;
  /** Files whose patch did not fit. */
  omitted?: string[];
  /** Files asked for that it did not change. */
  notChanged?: string[];
  /** The byte budget the patches were held to. */
  budget?: number;
  /** It runs from where the work was at its last verdict. */
  from?: 'lastReview';
  /** Its work's end was not recorded: up to where its checkout is now. */
  now?: boolean;
  /** Its role shares a checkout: the range may hold other roles' commits. */
  shared?: boolean;
  /** Its role left tracked files uncommitted: they are not in it. */
  uncommitted?: boolean;
  /** What to know about it (a shared checkout, uncommitted work, …). */
  notes?: string[];
  /** The computer it was read on, and its branch there. */
  computer?: string;
  branch?: string;
  folder?: string;
}

/** What a diff is asked for: one file's patch (`file`), since its last
 * verdict (`from: lastReview`), a larger budget (`max`). */
export interface DiffQuery {
  file?: string;
  from?: 'base' | 'lastReview';
  max?: number;
}

export interface TeamTask {
  id: number;
  title: string;
  /** Its packet's own text: what and why. */
  goal: string;
  acceptance?: string[];
  role?: string;
  /** The kind of role it is for while it names no role. */
  kind?: string;
  /** The team that works for this one it is for, and its goal there. */
  team?: ForTeam;
  class?: string;
  /** The goal of the board it is for. */
  goalId?: number;
  /** The tasks it builds on: it starts once each is done. */
  dependsOn?: number[];
  /** The task a worker proposed it from. */
  parent?: number;
  /** The role that proposed it. */
  proposedBy?: string;
  /** What it waits for. */
  wait?: TaskWait;
  /** It was set aside and is looked at again: until when, for what, who asked
   * for it sooner, and what its user said is done meanwhile. */
  look?: { until: number; note: string; by?: string; userDid?: string };
  /** What its role asked its user to do elsewhere, and when. */
  toldUser?: { line: string; at: number };
  priority: number;
  status: TaskStatus;
  files?: string[];
  /** The files it must deliver, relative to its role's folder: Mother
   * Claude checks them when it is finished. */
  deliverables?: string[];
  constraints?: string[];
  /** Its role gets this packet alone: neither its goal's brief nor what the
   * tasks it builds on found. */
  packetOnly?: boolean;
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
  roundStartedAt?: number;
  endedAt?: number;
  /** When Mother Claude asked its role for its result, its session having
   * stopped without one, in this round. */
  resultAskedAt?: number;
  /** A role on another computer finished it: its work as a branch here. */
  remote?: RemoteWork;
  /** Where its work started and ended. */
  work?: TaskWork;
  /** The code its role started it from. */
  start?: TaskStart;
  /** Done: whether its work is in the team's code. */
  merge?: TaskMerge;
  /** Where its review is, while it is in review. */
  review?: ReviewState;
  /** It is the review of that task (a review task). */
  reviewOf?: number;
  /** It is the final review of that goal. */
  reviewOfGoal?: number;
  /** The verdicts on its work, the last eight. */
  verdicts?: Verdict[];
  /** Mother Claude's last run of the team's gate on it. */
  gate?: GateRun;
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
  kind?: string;
  description?: string;
  /** Who runs it, when that is not Claude. */
  assistant?: 'chatgpt';
  /** Claude has it for now, as ChatGPT's plan is used up: until when, as far
   * as that is known. */
  standIn?: { since: number; until?: number };
  state: RoleState;
  sessionId?: string;
  sessionName: string;
  foreign: boolean;
  model?: string;
  effort?: string;
  modelReason?: string;
  /** What the person chose for it in this team. */
  chosen?: RoleChosen;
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
  /** The task its running session is about to be handed, while that task's
   * code is on its way to the computer it runs on. */
  handing?: number;
  queuedTasks: number;
  lastError?: string;
  guardDenials: number;
  startedAt?: number;
  stoppedAt?: number;
  /** The lead stopped as it had nothing to do: its next move starts it. */
  rests?: boolean;
  /** It runs on another computer. */
  machine?: RoleMachine;
  /** What its computer must be and have (`any`, `has:docker`), when Mother
   * Claude chooses it as the role first starts. */
  wants?: string;
  /** Why it runs on the computer that was chosen, in the server's words. */
  placed?: string;
  /** The folder of the team it works in (one of `TeamView.folders`, by its
   * id); absent: the home folder. */
  folder?: string;
  /** Why it never starts: its folder was left out when the team started. */
  noFolder?: string;
  /** The account it runs under, when that is not the team's (an id). */
  account?: string;
  /** How a pause holds its session: until its safe moment (`pausing`),
   * held (`paused`), or — one Mother Claude can't pause, its team paused —
   * told to stop between steps (`told`). */
  paused?: RolePaused;
  /** Since when its session has sat quiet with something of its own to do:
   * a task it holds, the lead's own moves. */
  quietSince?: number;
  /** Since when its session, in a turn, has given no sign of life. */
  silentSince?: number;
  /** The other sessions it asked something and waits for. */
  awaits?: AwaitedAnswer[];
}

/** The answer of another session that a role waits for (`session_ask`). */
export interface AwaitedAnswer {
  session: string;
  name: string;
  assistant?: 'chatgpt';
  /** The paired computer it is on, and that one's name; absent: this one. */
  machine?: string;
  computer?: string;
  /** The question's beginning. */
  question: string;
  since: number;
}

/** A role's quiet shows once Mother Claude would ask it for its result
 * (`launcher::RESULT_ASK_AFTER_MS`). */
export const QUIET_SHOWN_AFTER_MS = 2 * 60_000;
/** A role's silence in its turn shows after five minutes; at thirty it
 * stalls its team (`needs::STALL_SILENT_MS`). */
export const SILENT_SHOWN_AFTER_MS = 5 * 60_000;

/** How a pause holds a role's session (`RoleView.paused`). */
export type RolePaused = 'pausing' | 'paused' | 'told';

/** The badge of a role a pause holds. */
export const ROLE_PAUSED_LABELS: Readonly<Record<RolePaused, string>> = {
  pausing: 'pausing…',
  paused: 'paused',
  told: 'told to stop',
};

/** A paused team (docs/TEAMS.md "Pausing a team"). */
export interface TeamPaused {
  since: number;
  /** Who paused it, by name. */
  by: string;
  /** It was asked to stop at once, steps cut off. */
  now?: boolean;
  /** Paused with its whole application: they go on together. */
  whole?: boolean;
  /** The roles whose session still works until its safe moment. */
  pausing?: string[];
}

/** `POST /api/teams/{id}/pause`. */
export interface TeamPauseBody {
  /** Stop at once: the steps that run are cut off. */
  now?: boolean;
  /** The person saw what runs (`409 confirm_pause`) and pauses it. */
  confirmed?: boolean;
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
  /** Its project is a copy of this one, made for a team. */
  copyOf?: string;
  /** The team it works for. */
  ledBy?: TeamLink;
  /** The teams that work for it. */
  leads?: TeamName[];
  /** The teams its template names, each with the one that fills it. */
  teamSlots?: TeamSlotView[];
  /** The teams its lead asked for that wait for you, oldest first. */
  teamRequests?: TeamRequest[];
  /** The sessions its roles may ask without a card. */
  sources?: TeamSource[];
  /** How many tools of other apps its template names, and how many of them
   * run without a card; absent: it names none. */
  outsideTools?: ToolCount;
  /** Its workers run where there is room, each chosen as it first starts. */
  spread?: boolean;
  /** You want a first version soon: no task is reviewed by itself, the whole
   * once at the end, and nobody works at more than high effort. */
  quick?: boolean;
  /** Its roles in Bypass permissions are never asked, not even about dangerous
   * actions (docs/PERMISSIONS.md "Never ask"). */
  unasked?: boolean;
  label: string;
  templateId: string;
  templateName: string;
  account: string;
  stopped: boolean;
  createdAt: number;
  integration: Integration;
  idleStopMinutes: number;
  reviews: boolean;
  /** What waits for whose approval: a goal's plan, the lead's or the
   * user's. */
  approvals?: Approvals;
  roles: RoleView[];
  /** The folders its template names besides the home folder (`project`). */
  folders?: TeamFolder[];
  counts: Partial<Record<TaskStatus, number>>;
  brief?: string;
  /** The goal the brief became. */
  briefGoal?: number;
  /** The roles its lead asked for that wait for the user, oldest first. */
  roleRequests?: RoleRequest[];
  /** What it waits for from the user, oldest first (docs/TEAMS.md "What
   * needs you"); nothing while it is stopped. */
  needs?: TeamNeed[];
  /** It is paused: nothing of it starts, is handed out or is written to
   * until it goes on. */
  paused?: TeamPaused;
  /** The tasks it files on a schedule (docs/TEAMS.md "Routines"). */
  routines?: RoutineView[];
  /** Where each check that names a computer runs. */
  checkMachines?: CheckPlace[];
}

/** A role the lead asked for (`team_propose_role`, docs/TEAMS.md "A role
 * the lead asks for"): open until the user grants or declines it. */
export interface RoleRequest {
  id: number;
  /** The role that asked: the lead's id. */
  byRole: string;
  /** The role as it would join the team. */
  role: RoleDef;
  /** Why the team needs it, in the lead's words. */
  why: string;
  createdAt: number;
  decided?: RoleRequestDecided;
}

export interface RoleRequestDecided {
  /** The role was added. */
  allow: boolean;
  /** `lead` (its team lets it), or who answered (`desktop`, a device). */
  by: string;
  at: number;
  reason?: string;
}

/** `POST /api/teams/{id}/role-requests/{request}`. */
export interface RoleRequestAnswer {
  allow: boolean;
  reason?: string;
}

/** The longest reason given with an answer (`requests::WHY_MAX`). */
export const REQUEST_REASON_MAX = 2000;

/** What a team waits for from the user (`needs::NeedKind`). */
export type NeedKind =
  | 'plan'
  | 'review'
  | 'finalReview'
  | 'roleRequest'
  | 'teamRequest'
  | 'teamStopped'
  | 'question'
  | 'roleWaits'
  | 'roleFailed'
  | 'gate'
  | 'checkWaits'
  | 'budget'
  | 'stalled'
  | 'outside';

/** What each kind is called on the Teams pages and in the menu. */
export const NEED_LABELS: Readonly<Record<NeedKind, string>> = {
  plan: 'Plan to approve',
  review: 'Review',
  finalReview: 'Final review',
  roleRequest: 'Role asked for',
  teamRequest: 'Team asked for',
  teamStopped: 'Waits for a team',
  question: 'Question',
  roleWaits: 'Role waits',
  roleFailed: 'Role could not start',
  gate: 'Gate',
  checkWaits: 'Waits for a computer',
  budget: 'Budget',
  stalled: 'Stalled',
  outside: 'To do elsewhere',
};

/** One thing a team waits for from the user (`needs::Need`). */
export interface TeamNeed {
  kind: NeedKind;
  /** Since when, when that is known. */
  since?: number;
  /** The goal, task or role it is about, the gate's command, the budget. */
  title: string;
  /** What it is, in a sentence. */
  detail: string;
  goal?: number;
  task?: number;
  role?: string;
  request?: number;
  /** The paired computer it is about (its id), and its name. */
  machine?: string;
  machineName?: string;
  /** The other team it is about. */
  waitsFor?: TeamName;
}

/** One of `GET /api/teams/needs`: a need and its team. */
export interface TeamNeedOf extends TeamNeed {
  team: string;
  /** The team's label. */
  label: string;
}

/** Per-role changes a team starts with. */
export interface RoleOverride {
  /** Who runs it, instead of who the template names. */
  assistant?: RoleRunner;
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

/** The most sessions a team may ask. */
export const SOURCES_MAX = 8;

/** A session a team may ask (docs/TEAMS.md "Sessions a team may ask"), as
 * it was when it was named. */
export interface TeamSource {
  session: string;
  /** The paired computer it is on (its id); absent: this one. */
  machine?: string;
  machineName?: string;
  name: string;
  projectName?: string;
  assistant?: 'chatgpt';
}

/** A question of one of these roles, or what comes back, goes from Claude to
 * OpenAI: one of them is ChatGPT's (`chatgpt`: a role is), and not all. */
export function sourcesCross(
  sources: readonly TeamSource[],
  chatgpt: boolean,
): 'answers' | 'questions' | null {
  if (!sources.length) return null;
  if (chatgpt) return 'answers';
  return sources.some((s) => s.assistant === 'chatgpt') ? 'questions' : null;
}

/** One as a person names it. */
export interface SourceAsk {
  session: string;
  machine?: string;
}

/** What is said of one besides its name: "shop · ChatGPT · on MacBook". */
export function sourceWords(s: TeamSource): string {
  return [
    s.projectName,
    s.assistant === 'chatgpt' ? 'ChatGPT' : '',
    s.machineName ? tr('on {computer}', { computer: s.machineName }) : '',
  ]
    .filter(Boolean)
    .join(' · ');
}

/** The sessions as a request names them. */
export function asSources(list: readonly TeamSource[]): SourceAsk[] {
  return list.map(({ session, machine }) => (machine ? { session, machine } : { session }));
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
  /** The template as it is changed for this team alone, in place of the saved
   * one. What is chosen for a role goes in `overrides`. */
  adapted?: TeamTemplate;
  account?: string;
  overrides?: Record<string, RoleOverride>;
  /** By the template's folder ids; an optional one may be left out. */
  folders?: Record<string, FolderBinding>;
  brief?: string;
  /** What waits for whose approval in this team, in place of what the
   * template says. */
  approvals?: Approvals;
  /** The SHA-256 of the gate command the person confirmed: a team whose
   * gate Mother Claude runs starts only with it (`409 confirm_command`). */
  acceptCommand?: string;
  /** The team it works for, and what it owns there. */
  ledBy?: StartLink;
  /** The template's routines the team keeps, by their places in it (from
   * 0); none when absent. */
  routines?: number[];
  /** The computer each check that names one runs on, where several are what
   * it names: a computer's id or name, by the check's id. */
  checkMachines?: Record<string, string>;
  /** The sessions its roles may ask without a card. */
  sources?: SourceAsk[];
  /** The tools of other apps its template names that run without a card, by
   * name: none when absent. */
  allowTools?: string[];
  /** Its workers run where there is room; absent: as set for new teams. */
  spread?: boolean;
  /** A first version soon; absent: the usual care. */
  quick?: boolean;
  /** Its roles in Bypass permissions are never asked (the dangerous right). */
  unasked?: boolean;
}

/** `409 confirm_command`'s details: the command Mother Claude would run
 * unasked, and its SHA-256 to send back once the person confirmed it. */
export interface CommandToConfirm {
  /** Every command, each on a line of its own. */
  command: string;
  sha256: string;
  /** With checks besides the gate: each command with its check, the
   * computer it runs on when it names one (`machine`: a paired one's id)
   * and the files it brings back. */
  commands?: {
    id: string;
    title?: string;
    cmd: string;
    computer?: string;
    machine?: string;
    files?: string[];
  }[];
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
  /** For any role of this kind instead of one role. */
  kind?: string;
  /** For a team that works for this one, by its label. */
  team?: string;
  class?: string;
  priority?: number;
  files?: string[];
  /** The files it must deliver. */
  deliverables?: string[];
  constraints?: string[];
  goalId?: number;
  dependsOn?: number[];
}

export interface TaskPatch {
  status?: TaskStatus;
  note?: string;
  /** Non-empty: blocked, with the reason; empty: no longer blocked (a
   * proposal accepted, a need answered). */
  blocked?: string;
  /** Set aside for so long (`30m`, `2h`, `1d`), or `now`: no longer. */
  later?: string;
  /** With `now`, where it waited for you: when that was asked of you, as this
   * screen shows it. Refused once its role asks something else of you. */
  toldAt?: number;
  priority?: number;
  role?: string;
  kind?: string;
  title?: string;
  goal?: string;
  escalate?: boolean;
  /** Another goal (0: none). */
  goalId?: number;
  /** What it builds on: the whole list. */
  dependsOn?: number[];
  /** The files it must deliver: the whole list (`[]` for none). */
  deliverables?: string[];
  ruling?: Ruling;
  /** Its work is merged, or is not to be: said where git cannot tell. */
  merged?: true;
  /** With `cancelled`: you saw which team works on it (`409
   * confirm_links`). */
  confirmLinks?: true;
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
  /** The other team whose lead wrote it (`from` is that session's name). */
  fromTeam?: TeamName;
  /** The role it is for, or `THREAD_ALL`. */
  to: string;
  /** The other team whose lead it is for (`to` is that session's name). */
  toTeam?: TeamName;
  /** The task it is about; the goal, when another team's lead wrote it. */
  task?: number;
  goal?: number;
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

/** `{t:"teams"}`: a team's view, a task or a goal of a board, a message of
 * a team's thread (new, or it reached another role), a removed team, or
 * "the templates changed". */
export interface TeamsFrame {
  t: 'teams';
  team?: TeamView;
  /** The team whose board `task` is on, or whose thread `message` is in. */
  teamId?: string;
  task?: TeamTask;
  /** A goal of the board of `teamId`. */
  goal?: TeamGoal;
  message?: TeamMessage;
  removed?: string;
  templates?: boolean;
  /** The templates sessions proposed changed. */
  proposals?: boolean;
}

/** A template a session proposed (`team_template_propose`,
 * `orchestration::proposals`): kept as it was checked, its computers and
 * accounts left out, until you save it through the import sheet or dismiss
 * it. Nothing reads it before then. */
export interface TemplateProposal {
  /** `tp_` and 12 hex characters. */
  id: string;
  template: TeamTemplate;
  /** What the session says the team is for. */
  why: string;
  at: number;
  /** The session that proposed it, and its folder then. */
  session?: string;
  cwd?: string;
  /** What it named of computers and accounts, left out. */
  leftOut?: { role?: string; check?: string; what: string; value: string }[];
  /** What a save would say of it now. */
  report?: TemplateReport;
  sessionName?: string;
  projectName?: string;
}

/** Permission modes that run tools without asking: starting a role in one
 * needs the dangerous right. */
export const DANGEROUS_MODES = ['bypassPermissions', 'dontAsk'];

// ───────────────────────────────────────────────────────────── helpers

/** Tasks by status, each column by priority, then oldest first. A review
 * task is in none: the board shows it under the task it reviews. */
export function columns(tasks: readonly TeamTask[]): Record<TaskStatus, TeamTask[]> {
  const out = Object.fromEntries(TASK_STATUSES.map((s) => [s, [] as TeamTask[]])) as Record<
    TaskStatus,
    TeamTask[]
  >;
  for (const t of tasks) {
    if (isReview(t)) continue;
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

/** Whether a goal has ended (done or cancelled). */
export function goalEnded(g: TeamGoal): boolean {
  return g.status === 'done' || g.status === 'cancelled';
}

/** The board's goals as the server lists them: the open ones oldest first,
 * then the ended ones newest first. */
export function goalsInOrder(goals: readonly TeamGoal[]): TeamGoal[] {
  return [...goals].sort((a, b) => {
    const ea = goalEnded(a);
    if (ea !== goalEnded(b)) return ea ? 1 : -1;
    return ea ? b.id - a.id : a.id - b.id;
  });
}

/** A goal list with `goal` added or replaced, in the board's order. */
export function upsertGoal(goals: readonly TeamGoal[], goal: TeamGoal): TeamGoal[] {
  return goalsInOrder([...goals.filter((g) => g.id !== goal.id), goal]);
}

/** How far a goal's tasks are: the ones that count (every one but the
 * cancelled ones and the reviews), the done ones and the ones that have
 * not ended. */
export interface GoalProgress {
  total: number;
  done: number;
  open: number;
}

export function goalProgress(goal: number, tasks: readonly TeamTask[]): GoalProgress {
  const of = tasks.filter((t) => t.goalId === goal && !isReview(t));
  return {
    total: of.filter((t) => t.status !== 'cancelled').length,
    done: of.filter((t) => t.status === 'done').length,
    open: of.filter((t) => !['done', 'failed', 'cancelled'].includes(t.status)).length,
  };
}

/** One lane of the board: a goal and its tasks, or (`goal` null) the tasks
 * of no goal the page knows. */
export interface GoalLane {
  goal: TeamGoal | null;
  tasks: TeamTask[];
}

/** The board by goal: a lane per goal in the board's order, one without
 * tasks too, then the tasks of no goal when there are some. Reviews are in
 * none (the board shows each under what it reviews). */
export function goalLanes(goals: readonly TeamGoal[], all: readonly TeamTask[]): GoalLane[] {
  const tasks = all.filter((t) => !isReview(t));
  const known = new Set(goals.map((g) => g.id));
  const lanes: GoalLane[] = goalsInOrder(goals).map((goal) => ({
    goal,
    tasks: tasks.filter((t) => t.goalId === goal.id),
  }));
  const rest = tasks.filter((t) => t.goalId === undefined || !known.has(t.goalId));
  if (rest.length) lanes.push({ goal: null, tasks: rest });
  return lanes;
}

/** The kinds of a team's roles, in the roster's order. */
export function teamKinds(team: TeamView): string[] {
  return [...new Set(team.roles.map((r) => r.kind).filter((k): k is string => !!k))];
}

/** "task 3", "tasks 3 and 4", "tasks 3, 4 and 5". */
export function tasksNamed(ids: readonly number[]): string {
  if (ids.length === 1) return tr('task {id}', { id: ids[0] });
  const list = ids.slice(0, -1).join(', ');
  return tr('tasks {list} and {last}', { list, last: ids[ids.length - 1] });
}

/** "goal 3", "goals 3 and 4", "goals 3, 4 and 5". */
export function goalsNamed(ids: readonly number[]): string {
  if (ids.length === 1) return tr('goal {id}', { id: ids[0] });
  const list = ids.slice(0, -1).join(', ');
  return tr('goals {list} and {last}', { list, last: ids[ids.length - 1] });
}

/** What goal `g` waits for in the order (`Board::waits_for`,
 * `cancelled_after`): the goals it comes after that are not done, and of
 * them the cancelled ones. A goal no longer on the board is not waited
 * for. */
export function goalWaits(
  g: TeamGoal,
  goals: readonly TeamGoal[],
): { on: number[]; cancelled: number[] } {
  const on: number[] = [];
  const cancelled: number[] = [];
  for (const a of g.after ?? []) {
    const x = goals.find((y) => y.id === a);
    if (!x || x.status === 'done') continue;
    on.push(a);
    if (x.status === 'cancelled') cancelled.push(a);
  }
  return { on, cancelled };
}

/** Where an open goal stands in the order, in your words; empty when it
 * waits for no other goal. */
export function orderLine(g: TeamGoal, goals: readonly TeamGoal[]): string {
  if (goalEnded(g)) return '';
  const { on, cancelled } = goalWaits(g, goals);
  if (cancelled.length === 1) {
    return tr(
      'It comes after {goals}, which was cancelled: its tasks cannot start until that goal is open again and done, or until this one no longer comes after it.',
      { goals: goalsNamed(cancelled) },
    );
  }
  if (cancelled.length) {
    return tr(
      'It comes after {goals}, which were cancelled: its tasks cannot start until they are open again and done, or until this one no longer comes after them.',
      { goals: goalsNamed(cancelled) },
    );
  }
  if (on.length === 1) {
    return tr('It comes after {goals}: its tasks start once that goal is done.', {
      goals: goalsNamed(on),
    });
  }
  if (on.length) {
    return tr('It comes after {goals}: its tasks start once they are done.', {
      goals: goalsNamed(on),
    });
  }
  return '';
}

/** The paths typed, one per line: the paths, or why not
 * (`board::deliverables_of`). */
export function parseDeliverables(text: string): { paths: string[]; problem: string } {
  const paths: string[] = [];
  for (const raw of lines(text)) {
    const p = raw.startsWith('./') ? raw.slice(2) : raw;
    if (p.includes('\\')) {
      return { paths: [], problem: tr('Write {path} with / between folders.', { path: p }) };
    }
    const parts = p.split('/');
    if (
      p.startsWith('/') ||
      /^[A-Za-z]:/.test(p) ||
      parts.some((x) => x === '' || x === '.' || x === '..' || x.toLowerCase() === '.git') ||
      p.length > 300
    ) {
      return {
        paths: [],
        problem: tr(
          '{path} is no path in its role’s folder: name a file relative to that folder, with / between folders.',
          { path: p },
        ),
      };
    }
    if (!paths.includes(p)) paths.push(p);
  }
  if (paths.length > MAX_DELIVERABLES) {
    return {
      paths: [],
      problem: tr('A task names at most {n} files to deliver.', { n: MAX_DELIVERABLES }),
    };
  }
  return { paths, problem: '' };
}

/** The task numbers typed ("3, 4" or "#3 #4"): the numbers, or why not. */
export function parseDepends(text: string): { ids: number[]; problem: string } {
  const parts = text
    .split(/[\s,]+/)
    .map((p) => p.replace(/^#/, ''))
    .filter(Boolean);
  const ids: number[] = [];
  for (const p of parts) {
    const n = Number(p);
    if (!/^\d+$/.test(p) || n < 1) {
      return { ids: [], problem: tr('"{text}" is not a task number.', { text: p }) };
    }
    if (!ids.includes(n)) ids.push(n);
  }
  if (ids.length > MAX_DEPENDS) {
    return { ids: [], problem: tr('A task builds on at most {n} others.', { n: MAX_DEPENDS }) };
  }
  return { ids, problem: '' };
}

/** What a holder needs, as a phrase ("a decision"). */
export function needWords(need: string | undefined): string {
  switch (need) {
    case 'context':
      return tr('more context');
    case 'decision':
      return tr('a decision');
    case 'access':
      return tr('access');
    default:
      return tr('an answer');
  }
}

/** A worker proposed the task, and nobody accepted or declined it yet. */
export function isProposal(t: TeamTask): boolean {
  return t.wait?.kind === 'proposal';
}

/** Its role set the task aside until a time (docs/TEAMS.md "A task that looks
 * again later"). */
export function setAside(t: TeamTask): boolean {
  return t.wait?.kind === 'later';
}

/** The task waits for Mother Claude (its goal's plan, the goals its goal
 * comes after, the tasks it builds on and the merge of their work): nobody
 * unblocks it by hand. */
export function waitsForBoard(t: TeamTask): boolean {
  return ['goal', 'after', 'deps', 'merge', 'team'].includes(t.wait?.kind ?? '');
}

/** Done, and its work waits for the lead to merge it into the team's code
 * (`Task::unmerged`): what builds on it waits for that. */
export function unmerged(t: TeamTask): boolean {
  return t.status === 'done' && t.merge?.state === 'waiting';
}

/** Where a finished task's work is on its way into the team's code, in
 * your words, with what waits for it among `tasks`; empty when it had
 * nothing to merge. */
export function mergeLine(t: TeamTask, tasks: readonly TeamTask[] = []): string {
  if (t.status !== 'done' || !t.merge) return '';
  const commit = shortCommit(t.merge.commit);
  switch (t.merge.state) {
    case 'waiting': {
      const waiting = tasks
        .filter((x) => x.wait?.kind === 'merge' && x.wait.on?.includes(t.id))
        .map((x) => x.id)
        .sort((a, b) => a - b);
      return waiting.length
        ? tr(
            'Its work ({commit}) waits for the lead to merge it into the team’s code. Until then, {tasks} cannot start.',
            { commit, tasks: tasksNamed(waiting) },
          )
        : tr('Its work ({commit}) waits for the lead to merge it into the team’s code.', {
            commit,
          });
    }
    case 'found':
      return tr('Merged: the team’s code holds its work ({commit}).', { commit });
    case 'said':
      return tr('Merged as another commit, or not to be merged: the lead or you said so.');
    default:
      return '';
  }
}

/** The code a task starts from, in your words: which commit, and how its
 * role's worktree gets there; empty when Mother Claude read none. */
export function startLine(t: TeamTask): string {
  const s = t.start;
  if (!s?.tip) return '';
  const commit = shortCommit(s.tip);
  const which = isReview(t)
    ? tr('The commit it reviews: {commit}.', { commit })
    : tr('The team’s newest code when it was handed out: {commit}.', { commit });
  let how = '';
  if (s.busy) {
    how = tr('A merge was under way in its role’s worktree: the role ends that first.');
  } else if (s.set) {
    how = tr('Mother Claude set its role’s copy on the other computer to it.');
  } else if (!s.commands?.length) {
    how = tr('Its role’s worktree held it already.');
  }
  return how ? `${which} ${how}` : which;
}

/** Why a task does not start or go on, in the user's words: its wait, else
 * its blocked text. Empty when nothing holds it. */
export function waitLine(t: TeamTask, team?: TeamView): string {
  const w = t.wait;
  switch (w?.kind) {
    case 'goal':
      return w.on?.length
        ? tr('Waits for the plan of goal {goal} to be approved.', { goal: w.on[0] })
        : tr("Waits for its goal's plan to be approved.");
    case 'after': {
      const ended = w.ended ?? [];
      if (ended.length === 1) {
        return tr(
          'Cannot start: its goal comes after {goals}, which was cancelled. Open it again, or change what its goal comes after.',
          { goals: goalsNamed(ended) },
        );
      }
      if (ended.length) {
        return tr(
          'Cannot start: its goal comes after {goals}, which were cancelled. Open them again, or change what its goal comes after.',
          { goals: goalsNamed(ended) },
        );
      }
      const on = w.on ?? [];
      return on.length === 1
        ? tr('Waits for {goals} to be done: its goal comes after it.', { goals: goalsNamed(on) })
        : tr('Waits for {goals} to be done: its goal comes after them.', {
            goals: goalsNamed(on),
          });
    }
    case 'deps': {
      const ended = w.ended ?? [];
      if (ended.length) {
        return tr(
          'Cannot start: {tasks} ended without being done. Reopen it, or change what it builds on.',
          { tasks: tasksNamed(ended) },
        );
      }
      return tr('Waits for {tasks} to be done.', { tasks: tasksNamed(w.on ?? []) });
    }
    case 'merge':
      return tr('Waits for the lead to merge the work of {tasks}, which it builds on.', {
        tasks: tasksNamed(w.on ?? []),
      });
    case 'team': {
      const of = t.team?.label ?? w.team ?? '';
      const goal = t.team?.goal ?? w.on?.[0];
      return goal === undefined
        ? tr('Goes to the {team} team next.', { team: of })
        : tr('With the {team} team: its goal {goal}.', { team: of, goal });
    }
    case 'proposal':
      return t.proposedBy
        ? tr('Proposed by {role}: it starts once you or the lead accept it.', {
            role: team ? roleTitles(team, [t.proposedBy]) : t.proposedBy,
          })
        : tr('Proposed: it starts once you or the lead accept it.');
    case 'need': {
      const question = t.blocked ?? '';
      return w.askUser
        ? tr('Needs {need} from you: {question}', { need: needWords(w.need), question })
        : tr('Needs {need}: {question}', { need: needWords(w.need), question });
    }
    case 'later': {
      const time = resetClock(w.until);
      const { note = '' } = w;
      if (w.takeNext) {
        return note
          ? tr('Looks again at {time}; its role does other tasks meanwhile: {note}', { time, note })
          : tr('Looks again at {time}; its role does other tasks meanwhile.', { time });
      }
      return note
        ? tr('Looks again at {time}: {note}', { time, note })
        : tr('Looks again at {time}.', { time });
    }
    default:
      return t.blocked ? tr('Blocked: {reason}', { reason: t.blocked }) : '';
  }
}

/** A review task: part of the review of the task (or the goal's final
 * review) it reads, never work of its own, and out of the board's counts. */
export function isReview(t: TeamTask): boolean {
  return t.reviewOf !== undefined || t.reviewOfGoal !== undefined;
}

/** Who reviews a task at its stage, in the user's words. */
export function reviewerWords(team: TeamView, s: ReviewState): string {
  switch (s.reviewer) {
    case 'role':
      return roleTitles(team, [s.by ?? '']);
    case 'kind':
      return tr('any {kind}', { kind: s.by ?? '' });
    case 'lead':
      return tr('the lead');
    case 'leading':
      // (Yours, once nobody leads this team any more.)
      return team.ledBy && !team.ledBy.gone
        ? tr('the lead of the {team} team', { team: team.ledBy.label })
        : tr('you');
    default:
      return tr('you');
  }
}

/** Where a gate's run is, in the user's words. */
export const GATE_STATE_LABELS: Readonly<Record<GateState, string>> = {
  queued: 'Waits to run',
  running: 'Running',
  passed: 'Passed',
  failed: 'Failed',
  timedOut: 'Ran out of time',
  cancelled: 'Stopped',
  error: 'Could not run',
};

/** The badge class of a gate's state. */
export const GATE_STATE_TONE: Readonly<Record<GateState, string>> = {
  queued: '',
  running: 'working',
  passed: 'ok',
  failed: 'danger',
  timedOut: 'danger',
  cancelled: '',
  error: 'warn',
};

/** The gate has yet to run, or runs. */
export function gatePending(g: GateRun | undefined): boolean {
  return g?.state === 'queued' || g?.state === 'running';
}

export const SEVERITY_LABELS: Readonly<Record<Severity, string>> = {
  critical: 'Critical',
  important: 'Important',
  minor: 'Minor',
};

/** Whether the work does what its task asks, as a verdict says it. */
export const SPEC_LABELS: Readonly<Record<SpecVerdict, string>> = {
  ok: 'Does what its task asks',
  missing: 'Misses something its task asks',
  extra: 'Does more than its task asks',
};

/** Whether a goal's whole change does what the goal asks, as a verdict in
 * its final review says it. */
export const GOAL_SPEC_LABELS: Readonly<Record<SpecVerdict, string>> = {
  ok: 'Does what its goal asks',
  missing: 'Misses something its goal asks',
  extra: 'Does more than its goal asks',
};

/** What a verdict is on: a task's work, or a goal's whole change. */
export type VerdictSubject = 'task' | 'goal';

/** How a verdict on `subject` says whether it does what it was asked. */
export function specLabel(s: SpecVerdict, subject: VerdictSubject = 'task'): string {
  const labels = subject === 'goal' ? GOAL_SPEC_LABELS : SPEC_LABELS;
  return tr(labels[s] ?? s);
}

export const FILE_CHANGE_LABELS: Readonly<Record<FileChange, string>> = {
  added: 'added',
  modified: 'changed',
  deleted: 'deleted',
  renamed: 'renamed',
  typeChanged: 'type changed',
  other: 'changed',
};

/** Why a verdict would be refused (the server's checks), else ''. */
export function verdictProblem(d: VerdictDraft, subject: VerdictSubject = 'task'): string {
  const findings = d.findings ?? [];
  if (findings.length > MAX_FINDINGS) {
    return tr('At most {n} findings: give the ones that matter most.', { n: MAX_FINDINGS });
  }
  if (findings.some((f) => !f.text.trim())) return tr('Say what is wrong in each finding.');
  if (findings.some((f) => f.line !== undefined && (!Number.isInteger(f.line) || f.line < 1))) {
    return tr("A finding's line counts from 1.");
  }
  if ((d.cannotVerify ?? []).length > MAX_CANNOT_VERIFY) {
    return tr('Say what you could not check in at most {n} lines.', { n: MAX_CANNOT_VERIFY });
  }
  const spec = d.spec ?? 'ok';
  const critical = findings.some((f) => f.severity === 'critical');
  const important = findings.some((f) => f.severity === 'important');
  if (d.verdict === 'changes' && !critical && !important && spec === 'ok') {
    return subject === 'goal'
      ? tr(
          'To ask for changes, add a critical or important finding, or say the change misses or exceeds its goal.',
        )
      : tr(
          'To ask for changes, add a critical or important finding, or say the work misses or exceeds its task.',
        );
  }
  if (d.verdict === 'approve' && critical) {
    return tr('A critical finding must be fixed: ask for changes.');
  }
  if (d.verdict === 'approve' && spec !== 'ok') {
    return subject === 'goal'
      ? tr('A change that misses or exceeds its goal goes back: ask for changes.')
      : tr('Work that misses or exceeds its task goes back: ask for changes.');
  }
  return '';
}

/** A commit's id as the page shows it. */
export function shortCommit(id: string | undefined): string {
  return (id ?? '').slice(0, 12);
}

/** Whether Mother Claude runs a template's gate itself, on every worker's
 * finished task with nobody's approval: starting or resuming its team needs
 * the dangerous right and the command confirmed (`runs_unasked`). */
export function runsGateUnasked(t: Pick<TeamTemplate, 'integration'>): boolean {
  return t.integration?.gateRunner === 'auto' && checkCommands(t.integration).length > 0;
}

/** A template's checks as written (`integration.checks`), each an object. */
export function checksOf(i: Integration | undefined): Check[] {
  const c = i?.checks;
  return Array.isArray(c)
    ? c.filter((x): x is Check => !!x && typeof x === 'object' && !Array.isArray(x))
    : [];
}

/** What must pass, in order (`Template::checks`): the gate (`gate`), then
 * the checks, each command trimmed and one without a command left out. */
export function checkCommands(
  i: Integration | undefined,
): { id: string; title?: string; cmd: string }[] {
  const out: { id: string; title?: string; cmd: string }[] = [];
  const gate = typeof i?.gate === 'string' ? i.gate.trim() : '';
  if (gate) out.push({ id: GATE_CHECK, cmd: gate });
  for (const c of checksOf(i)) {
    const cmd = typeof c.cmd === 'string' ? c.cmd.trim() : '';
    if (!cmd) continue;
    const title = typeof c.title === 'string' && c.title.trim() ? c.title.trim() : undefined;
    out.push({ id: typeof c.id === 'string' ? c.id : '', ...(title ? { title } : {}), cmd });
  }
  return out;
}

/** What a check of a run is called: the template's gate, a check's title,
 * else its id. */
export function checkName(i: Integration | undefined, id: string): string {
  if (id === GATE_CHECK) return tr('The gate');
  const c = checksOf(i).find((x) => x.id === id);
  return (typeof c?.title === 'string' && c.title.trim()) || id;
}

/** Globs typed one per line: each trimmed, empty lines and repeats left
 * out (the server checks the rest). */
export function parseGlobs(text: string): string[] {
  const out: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    const g = line.trim();
    if (g && !out.includes(g)) out.push(g);
  }
  return out;
}

/** Whether a task has ended: done, failed or cancelled. */
export function taskEnded(t: TeamTask): boolean {
  return t.status === 'done' || t.status === 'failed' || t.status === 'cancelled';
}

/** A goal's work under way: its tasks (reviews aside) that have not ended.
 * Its final review goes on once they have. */
export function goalWorkUnderWay(goal: number, tasks: readonly TeamTask[]): TeamTask[] {
  return tasks.filter((t) => t.goalId === goal && !isReview(t) && !taskEnded(t));
}

/** Whether your verdict on a goal's whole change may be given now: its final
 * review waits at a stage (yours counts at any of them) or asked for
 * changes (yours may approve the change as it is), and none of its work is
 * under way (`board::review_goal`). */
export function finalVerdictIsYours(g: TeamGoal, tasks: readonly TeamTask[]): boolean {
  const r = g.review;
  return (
    g.status === 'active' &&
    !!r &&
    r.state !== 'approved' &&
    !gatePending(r.gate) &&
    !goalWorkUnderWay(g.id, tasks).length
  );
}

/** What happens once a goal's tasks are done, with `finisher` giving its
 * final verdict: the team's review (its stages, or the lead's) and yours. */
export function finalReviewWords(
  t: Pick<TeamTemplate, 'review' | 'integration'> | null | undefined,
  finisher: Approver,
): string {
  const reviews = !!t?.review?.stages?.length || t?.integration?.review !== false;
  if (finisher === 'user') {
    return reviews
      ? tr(
          'Once a goal’s tasks are done, the team reviews its whole change, then you do, here or on your phone, before the lead finishes it.',
        )
      : tr(
          'Once a goal’s tasks are done, you review its whole change, here or on your phone, before the lead finishes it.',
        );
  }
  return reviews
    ? tr(
        'Once a goal’s tasks are done, the team reviews its whole change and the lead finishes it.',
      )
    : tr('Once a goal’s tasks are done, the lead finishes it.');
}

/** What the lead does with a goal's work once its final review approved it
 * (`integration.finish`), in the user's words. */
export function finishWords(i: Integration | undefined): string {
  const target = i?.target?.trim() || tr('its target branch');
  switch (i?.finish) {
    case 'merge':
      return tr('The lead merges it into {target}.', { target });
    case 'pr':
      return tr('The lead pushes it and opens a pull request against {target}.', { target });
    case 'handOver':
      return tr('Mother Claude hands it to the team it is for, which reviews and merges it.');
    default: {
      const branch = i?.branch?.trim();
      return branch
        ? tr('It stays on {branch}.', { branch })
        : tr('It stays on the team’s branch.');
    }
  }
}

/** How a goal was finished, as Mother Claude found it (`board::finish_line`);
 * a pull request's address is shown beside it. */
export function finishedWords(f: GoalFinished): string {
  const target = f.target || tr('its target branch');
  const commit = shortCommit(f.commit);
  if (f.merged) {
    return commit
      ? tr('Merged into {target} at {commit}: Mother Claude found it there.', { target, commit })
      : tr('Merged into {target}: Mother Claude found it there.', { target });
  }
  if (f.pullRequest) {
    return tr('A pull request against {target}, as the lead named it:', { target });
  }
  switch (f.step) {
    case 'merge':
      return tr('Closed without a merge into {target} that Mother Claude found.', { target });
    case 'pr':
      return tr('Closed without a pull request named.');
    case 'handOver':
      return commit
        ? tr('Handed over at {commit}: the team it is for reviews and merges it.', { commit })
        : tr('Handed over: the team it is for reviews and merges it.');
    default:
      return commit
        ? tr('Its work stays on the team’s branch at {commit}.', { commit })
        : tr('Its work stays on the team’s branch.');
  }
}

/** One part of the application a run was put together from: "apps/pay:
 * shop-pay, the version accepted (1a2b3c4d5e6f)". */
export function partWords(p: PartVersion): string {
  if (!p.mount) return tr('{team}: its own code ({commit})', facts(p));
  if (!p.commit) return tr('{folder}: not in it, as nobody started {team}', facts(p));
  return p.accepted
    ? tr('{folder}: {team}, the version accepted ({commit})', facts(p))
    : tr('{folder}: {team}, as it was before its work ({commit})', facts(p));
}

function facts(p: PartVersion): Record<string, string> {
  return { folder: p.mount ?? '', team: p.team, commit: p.commit ? shortCommit(p.commit) : '' };
}

/** Where a pull request's branch was found on this computer when its goal
 * closed (`Finished::pushed`), else '' (not read). */
export function pushedWords(f: GoalFinished): string {
  const ref = f.pushedRef;
  if (!ref) return '';
  const commit = shortCommit(f.commit);
  if (f.pushed === true) {
    return tr('{ref} is at {commit} on this computer: the commit it closed at was pushed.', {
      ref,
      commit,
    });
  }
  if (f.pushed === false && f.pushedTip) {
    return tr('{ref} is at {tip} on this computer, not at {commit}, the commit it closed at.', {
      ref,
      tip: shortCommit(f.pushedTip),
      commit,
    });
  }
  return tr(
    'There is no {ref} on this computer: Mother Claude cannot tell whether {commit} was pushed.',
    {
      ref,
      commit,
    },
  );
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
  if (m.fromTeam) return tr('The lead of {team}', { team: m.fromTeam.label });
  return roleTitles(team, [m.from]);
}

/** Who a message is for: a role's title, or "every role". */
export function messageRecipient(team: TeamView, m: TeamMessage): string {
  if (m.to === THREAD_ALL) return tr('every role');
  if (m.toTeam) return tr('the lead of {team}', { team: m.toTeam.label });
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

/** Needs oldest first, the ones whose start is not known after them (the
 * server's order). */
export function needsInOrder<T extends TeamNeed>(needs: readonly T[]): T[] {
  return [...needs].sort(
    (a, b) => (a.since ?? Number.MAX_SAFE_INTEGER) - (b.since ?? Number.MAX_SAFE_INTEGER),
  );
}

/** What a team's view says it needs, each with its team (a stopped team
 * needs nothing). */
export function needsOfTeam(team: TeamView): TeamNeedOf[] {
  if (team.stopped) return [];
  return needsInOrder((team.needs ?? []).map((n) => ({ ...n, team: team.id, label: team.label })));
}

/** Every team's needs with `team`'s replaced by what its view says now. */
export function withTeamNeeds(all: readonly TeamNeedOf[], team: TeamView): TeamNeedOf[] {
  return needsInOrder([...all.filter((n) => n.team !== team.id), ...needsOfTeam(team)]);
}

/** A need's identity in a list: what it is about. */
export function needKey(n: TeamNeed & { team?: string }): string {
  const about = [n.goal, n.task, n.role, n.request, n.machine, n.waitsFor?.team]
    .map((x) => x ?? '')
    .join(':');
  return `${n.team ?? ''}:${n.kind}:${about}:${n.title}`;
}

/** A need is answered on Capacity (a budget, a role that waits for room)
 * rather than on its team's page. */
export function needOnCapacity(n: TeamNeed): boolean {
  return n.kind === 'budget' || n.kind === 'roleWaits';
}

/** Where a need is answered: Capacity, or its team's page opened on what it
 * is about (`?goal=` for a plan, a final review or the lead's questions on
 * a goal; `?task=`, `?request=`, a stalled one's `?role=`; the page lists
 * the rest first). */
export function needLink(n: TeamNeedOf): {
  path: string[];
  query: Record<string, number | string>;
} {
  if (needOnCapacity(n)) return { path: ['/teams', 'capacity'], query: {} };
  // A team that is stopped is resumed on its own page.
  if (n.kind === 'teamStopped' && n.waitsFor) {
    return { path: ['/teams', n.waitsFor.team], query: {} };
  }
  const query: Record<string, number | string> = {};
  if (n.kind === 'plan' || n.kind === 'finalReview') {
    if (n.goal !== undefined) query['goal'] = n.goal;
  } else if ((n.kind === 'question' || n.kind === 'checkWaits') && n.task === undefined) {
    // The lead's questions on a goal, its checks: on the goal's sheet.
    if (n.goal !== undefined) query['goal'] = n.goal;
  } else if (n.kind === 'roleRequest') {
    if (n.request !== undefined) query['request'] = n.request;
  } else if (n.kind === 'teamRequest') {
    if (n.request !== undefined) query['teamRequest'] = n.request;
  } else if (n.kind === 'stalled' && n.role !== undefined) {
    query['role'] = n.role;
  } else if (n.task !== undefined) {
    query['task'] = n.task;
  }
  return { path: ['/teams', n.team], query };
}

/** Who can run a role. */
export type RoleRunner = 'claude' | 'chatgpt';

/** Whether ChatGPT runs a role. */
export function byChatGpt(r: { assistant?: unknown } | null | undefined): boolean {
  return r?.assistant === 'chatgpt';
}

/** Whether a role is ChatGPT's where a computer has it, and Claude's
 * otherwise. */
export function prefersChatGpt(r: { assistant?: unknown; prefers?: unknown }): boolean {
  return !r.assistant && r.prefers === 'chatgpt';
}

/** A template's role as its team starts with it: one that prefers ChatGPT is
 * ChatGPT's when `there` is one, else Claude's as the template sets it (the
 * server's `RoleDef::settle`). */
export function settleRole(r: RoleDef, there: boolean): RoleDef {
  return prefersChatGpt(r) ? giveTo(r, there ? 'chatgpt' : 'claude') : r;
}

/** A role given to Claude or to ChatGPT, whoever it prefers: what only the
 * one before has goes with it — its model and effort, and for ChatGPT the
 * worktree, the permission mode, the budget and Claude Code's tools (the
 * server's `RoleDef::give_to`). */
export function giveTo(r: RoleDef, to: RoleRunner): RoleDef {
  const stays = byChatGpt(r) === (to === 'chatgpt');
  if (stays && r.prefers === undefined) return r;
  const next: RoleDef = { ...r };
  delete next.prefers;
  if (stays) return next;
  for (const k of ['assistant', 'model', 'effort']) delete next[k];
  if (to === 'chatgpt') {
    next.assistant = to;
    for (const k of ['permissionMode', 'worktree', 'budgetUsd', 'tools']) delete next[k];
  } else if (!next.readOnly && !next.permissionMode) {
    // Its own files change without a card, as when ChatGPT ran it.
    next.permissionMode = 'acceptEdits';
  }
  return next;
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
      ...(o.assistant ? giveTo(r, o.assistant) : r),
      ...(o.model ? { model: o.model } : {}),
      ...(o.effort ? { effort: o.effort } : {}),
      ...(o.permissionMode ? { permissionMode: o.permissionMode } : {}),
      ...(o.budgetUsd !== undefined ? { budgetUsd: o.budgetUsd } : {}),
      ...(o.autostart !== undefined ? { autostart: o.autostart } : {}),
      ...(o.machine !== undefined
        ? { machine: o.machine.trim() || undefined, stays: !o.machine.trim() || undefined }
        : {}),
    };
  });
}

/** A team's template as its pages walk a task through it: a role of Claude's
 * with what is chosen for it, and nothing where the person's model rules
 * choose (what it names itself is a default). */
export function asChosen(
  t: TeamTemplate,
  chosen: Readonly<Record<string, RoleOverride>>,
): TeamTemplate {
  const bare = (r: RoleDef) => (byChatGpt(r) ? r : { ...r, model: undefined, effort: undefined });
  return { ...t, roles: applyOverrides(t.roles.map(bare), chosen) };
}

/** Where a role's `machine` runs it, in words: the computer's name, "any
 * Windows computer" for `os:windows`, "any computer with Docker" for
 * `has:docker`. Empty for this computer. */
export function machineWords(spec: string | undefined): string {
  const s = (spec ?? '').trim();
  if (!s) return '';
  const needs = needsOf(s);
  if (needs) return needsWords(needs);
  if (!s.startsWith('os:')) return s;
  return tr('any {os} computer', { os: osWords(s.slice(3).trim()) });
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
    if (!s.live || s.machine || holds.has(s.id) || isChatGpt(s)) continue;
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
  delete copy['revisions'];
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
  if (r.rests && r.state === 'stopped') {
    return tr('It had nothing to do: its next move starts it again.');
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

// ─────────── Changing a running team (docs/TEAMS.md "Changing a running team")

/** What `PATCH /api/teams/{id}/settings` changes at the top of a team's
 * template (`roster::SETTINGS`). */
export const TEAM_SETTINGS = [
  'approvals',
  'review',
  'flow',
  'idleStopMinutes',
  'shared',
  'outsideTools',
] as const;

/** What it changes of `integration` (`roster::INTEGRATION`): everything but
 * the team's branch. */
export const TEAM_INTEGRATION = [
  'review',
  'gate',
  'gateRunner',
  'gateMinutes',
  'checks',
  'finish',
  'target',
  'mergeBy',
] as const;

type Fields = Record<string, unknown>;

const isFields = (v: unknown): v is Fields => !!v && typeof v === 'object' && !Array.isArray(v);

/** A value as JSON with its objects' keys in order: two values that say the
 * same are the same text. */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(',')}]`;
  if (isFields(v)) {
    const keys = Object.keys(v)
      .filter((k) => v[k] !== undefined)
      .sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(',')}}`;
  }
  return JSON.stringify(v ?? null);
}

/**
 * The JSON merge patch (RFC 7386) that makes `after` of `before`: only what
 * differs, a field that is gone as `null`, a list whole. Undefined when the
 * two say the same.
 */
export function mergePatchOf(before: unknown, after: unknown): unknown {
  if (isFields(before) && isFields(after)) {
    const out: Fields = {};
    for (const k of new Set([...Object.keys(before), ...Object.keys(after)])) {
      if (after[k] === undefined) {
        if (before[k] !== undefined) out[k] = null;
        continue;
      }
      const p = mergePatchOf(before[k], after[k]);
      if (p !== undefined) out[k] = p;
    }
    return Object.keys(out).length ? out : undefined;
  }
  return canonical(before) === canonical(after) ? undefined : after;
}

/** A role added to a running team (`POST /api/teams/{id}/roles`). */
export interface RoleAdded {
  role: RoleDef;
  /** Its own account; absent: the team's. */
  account?: string;
  /** Which of its model and effort the person chose for it. */
  chosen: ChosenMarks;
}

/** A role of a running team changed (`PATCH …/roles/{role}`): a merge patch
 * on the role, and its own account (`null`: the team's). */
export interface RoleChanged {
  id: string;
  role?: Fields;
  account?: string | null;
  /** What the person chose for it now (`true`), or gave back to their model
   * rules (`false`). */
  chosen?: ChosenMarks;
}

/** The body of `PATCH /api/teams/{id}/roles/{role}`. */
export type RoleChangeBody = Omit<RoleChanged, 'id'>;

/** What makes a running team's template `before` into `after`, in the order
 * the server takes it: roles added (a stage or a handoff may name them
 * next), roles changed, the settings (they may stop naming a role), roles
 * removed. */
export interface TeamEdits {
  add: RoleAdded[];
  change: RoleChanged[];
  /** The settings' merge patch (`PATCH …/settings`), or null. */
  settings: Fields | null;
  remove: string[];
}

/** A team's settings, as its settings route changes them. */
function settingsOf(t: TeamTemplate): Fields {
  const out: Fields = {};
  for (const k of TEAM_SETTINGS) if (t[k] !== undefined) out[k] = t[k];
  const i: Fields = isFields(t.integration) ? t.integration : {};
  const integration: Fields = {};
  for (const k of TEAM_INTEGRATION) if (i[k] !== undefined) integration[k] = i[k];
  // Always there, so a setting taken back is `integration.<key>: null`,
  // never the whole of `integration`.
  out['integration'] = integration;
  return out;
}

/**
 * The changes from a running team's template as it runs (`before`) to the
 * one edited (`after`); `accounts`: each role's own account before and
 * after ('' or absent: the team's); `chosen`: what the person chose for each
 * role, before and after: it goes in place of its model and effort. The
 * template's name, folders, branch and layout are not a running team's to
 * change, and are left out.
 */
export function teamEdits(
  before: TeamTemplate,
  after: TeamTemplate,
  accounts: { before: Readonly<Record<string, string>>; after: Readonly<Record<string, string>> },
  chosen: {
    before: Readonly<Record<string, RoleChosen>>;
    after: Readonly<Record<string, RoleChosen>>;
  } = { before: {}, after: {} },
): TeamEdits {
  const was = new Map(before.roles.map((r) => [r.id, r]));
  const now = new Map(after.roles.map((r) => [r.id, r]));
  const own = (m: Readonly<Record<string, string>>, id: string) => (m[id] ?? '').trim();
  const add: RoleAdded[] = [];
  const change: RoleChanged[] = [];
  for (const r of applyOverrides(after.roles, chosen.after)) {
    const old = was.get(r.id);
    const account = own(accounts.after, r.id);
    const theirs = marksOf(chosen.after[r.id]);
    if (!old) {
      add.push({ role: r, ...(account ? { account } : {}), chosen: theirs });
      continue;
    }
    const role = mergePatchOf(old, r) as Fields | undefined;
    const moved = account !== own(accounts.before, r.id);
    // (Said with a new value too: one that is no choice of the person's is a
    // default.)
    const theirsBefore = marksOf(chosen.before[r.id]);
    const says: ChosenMarks = {};
    for (const key of ['model', 'effort'] as const) {
      if (theirs[key] !== theirsBefore[key] || (role && key in role)) says[key] = theirs[key];
    }
    if (!role && !moved && !Object.keys(says).length) continue;
    change.push({
      id: r.id,
      ...(role ? { role } : {}),
      ...(moved ? { account: account || null } : {}),
      ...(Object.keys(says).length ? { chosen: says } : {}),
    });
  }
  const remove = before.roles.filter((r) => !now.has(r.id)).map((r) => r.id);
  const settings = (mergePatchOf(settingsOf(before), settingsOf(after)) as Fields) ?? null;
  return { add, change, settings, remove };
}

/** How many calls `teamEdits` makes. */
export function teamEditCount(e: TeamEdits): number {
  return e.add.length + e.change.length + (e.settings ? 1 : 0) + e.remove.length;
}
