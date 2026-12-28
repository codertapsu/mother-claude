// A team's activity and what its goals cost (docs/TEAMS.md "Activity and
// cost"): what happened on its board, in its thread and to the team itself,
// newest first and a page at a time; and the estimated cost of the work of
// each goal on its board. The types, reading the server's answers
// tolerantly, and their words.

import type { IconName } from '../shared/icon.component';
import { ReportRow } from './capacity';
import { tr } from './i18n/i18n';
import { GoalStatus } from './teams';

/** What an event is about (`activity::EventKind`). */
export type ActivityKind = 'task' | 'goal' | 'message' | 'team';

export const ACTIVITY_KINDS: readonly ActivityKind[] = ['task', 'goal', 'message', 'team'];

/** One thing that happened (`activity::Event`). */
export interface ActivityEvent {
  at: number;
  kind: ActivityKind;
  /** Who did it, as the board's history names them: `user (desktop)`, a
   * role (`dev`, `dev (lead)`), `Mother Claude`. */
  by: string;
  /** A history's action (`created`, `status`, …), `note`, `message`, or the
   * team's (`start`, `role.add`, `routine.run`, `guard.deny`, …). */
  action: string;
  /** The history's detail, or a note's or a message's first characters. */
  detail?: string;
  task?: number;
  goal?: number;
  /** The task's, the goal's or the routine's title. */
  title?: string;
  /** The role a team event is about. */
  role?: string;
  /** Whom a message is for: a role, or `all`. */
  to?: string;
  /** A team event's facts: words, numbers, yes or no, lists of words. */
  facts: Record<string, unknown>;
}

/** `GET /api/teams/{id}/activity`. */
export interface ActivityPage {
  events: ActivityEvent[];
  /** Older events are left: ask again before the last one's time. */
  more: boolean;
}

/** What a page asks for. */
export interface ActivityQuery {
  /** Events before this time (epoch ms). */
  before?: number;
  limit?: number;
  /** Only these kinds (none: every kind). */
  kinds?: ActivityKind[];
}

/** What the work of one goal cost: a report row of every end of its tasks
 * (its reviews and final review too), estimated. */
export interface GoalCost extends ReportRow {
  /** Absent: the work no goal names. */
  goal?: number;
  /** While the board has the goal. */
  title?: string;
  status?: GoalStatus;
  /** How often it needed you, while the board has it. */
  neededYou?: number;
}

/** `GET /api/teams/{id}/costs`. */
export interface TeamCosts {
  /** The goals in their order, the work of no goal last. */
  goals: GoalCost[];
  total: ReportRow | null;
  /** Ends whose usage is still being read. */
  pending: number;
  estimateNote: string;
}

/** The events a page shows at first, and the most a refresh keeps
 * (`activity::PAGE_MAX`). */
export const ACTIVITY_PAGE = 30;
export const ACTIVITY_PAGE_MAX = 200;

const rec = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
const str = (v: unknown) => (typeof v === 'string' ? v : '');
const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);

/** One event (null: not one this build reads). */
export function normalizeActivityEvent(v: unknown): ActivityEvent | null {
  const o = rec(v);
  const kind = ACTIVITY_KINDS.find((k) => k === o?.['kind']);
  const at = num(o?.['at']);
  if (!o || !kind || at === undefined || !str(o['action'])) return null;
  const e: ActivityEvent = {
    at,
    kind,
    by: str(o['by']),
    action: str(o['action']),
    facts: rec(o['facts']) ?? {},
  };
  for (const k of ['detail', 'title', 'role', 'to'] as const) {
    if (str(o[k])) e[k] = str(o[k]);
  }
  for (const k of ['task', 'goal'] as const) {
    const n = num(o[k]);
    if (n !== undefined) e[k] = n;
  }
  return e;
}

export function normalizeActivityPage(v: unknown): ActivityPage {
  const o = rec(v) ?? {};
  return {
    events: Array.isArray(o['events'])
      ? o['events'].map(normalizeActivityEvent).filter((e): e is ActivityEvent => !!e)
      : [],
    more: o['more'] === true,
  };
}

/** A report row read field by field: every count a number. */
export function normalizeReportRow(v: unknown): ReportRow | null {
  const o = rec(v);
  if (!o) return null;
  const n = (k: string) => num(o[k]) ?? 0;
  const opt = (k: string) => num(o[k]);
  return {
    class: str(o['class']),
    model: str(o['model']),
    effort: str(o['effort']),
    tasks: n('tasks'),
    completed: n('completed'),
    failed: n('failed'),
    escalated: n('escalated'),
    cancelled: n('cancelled'),
    withUsage: n('withUsage'),
    costUsd: n('costUsd'),
    costPerCompletedUsd: opt('costPerCompletedUsd'),
    tokens: n('tokens'),
    tokensPerCompleted: opt('tokensPerCompleted'),
    input: n('input'),
    output: n('output'),
    cacheRead: n('cacheRead'),
    cacheWrite: n('cacheWrite'),
    cacheHitRatio: opt('cacheHitRatio'),
    gates: n('gates'),
    gatesPassed: n('gatesPassed'),
    gatePassRate: opt('gatePassRate'),
    reviewed: opt('reviewed'),
    firstPass: opt('firstPass'),
    sentBack: opt('sentBack'),
    firstPassRate: opt('firstPassRate'),
    escalationRate: opt('escalationRate'),
    windowPct: opt('windowPct'),
    windowPctPerCompleted: opt('windowPctPerCompleted'),
    minutesPerCompleted: opt('minutesPerCompleted'),
    perToken: n('perToken'),
  };
}

const GOAL_STATUSES: readonly GoalStatus[] = ['planning', 'active', 'done', 'cancelled'];

export function normalizeTeamCosts(v: unknown): TeamCosts {
  const o = rec(v) ?? {};
  const goals: GoalCost[] = [];
  for (const g of Array.isArray(o['goals']) ? o['goals'] : []) {
    const row = normalizeReportRow(g);
    const r = rec(g);
    if (!row || !r) continue;
    const cost: GoalCost = { ...row };
    const id = num(r['goal']);
    if (id !== undefined) cost.goal = id;
    if (str(r['title'])) cost.title = str(r['title']);
    const status = GOAL_STATUSES.find((s) => s === r['status']);
    if (status) cost.status = status;
    const asked = num(r['neededYou']);
    if (asked !== undefined) cost.neededYou = asked;
    goals.push(cost);
  }
  return {
    goals,
    total: normalizeReportRow(o['total']),
    pending: num(o['pending']) ?? 0,
    estimateNote: str(o['estimateNote']),
  };
}

/** What a task's history action says happened. */
const TASK_ACTIONS: Readonly<Record<string, () => string>> = {
  created: () => tr('created a task'),
  proposed: () => tr('proposed a task'),
  accepted: () => tr('accepted a proposed task'),
  claimed: () => tr('took a task'),
  assigned: () => tr('handed out a task'),
  'taken over': () => tr('took a task over'),
  released: () => tr('gave a task back'),
  status: () => tr('moved a task'),
  priority: () => tr('changed the priority of a task'),
  role: () => tr('changed whom a task is for'),
  kind: () => tr('changed the kind of role a task is for'),
  edited: () => tr('changed a task'),
  goal: () => tr('moved a task to a goal'),
  depends: () => tr('changed what a task waits for'),
  blocked: () => tr('marked a task blocked'),
  unblocked: () => tr('unblocked a task'),
  waits: () => tr('held a task back'),
  ready: () => tr('let a task start'),
  escalated: () => tr('escalated a task'),
  model: () => tr('changed the model of a task'),
  branch: () => tr('brought the work of a task back'),
  start: () => tr('gave a task the code it starts from'),
  merged: () => tr('noted that the work of a task is merged'),
  needs: () => tr('said what a task needs'),
  asked: () => tr('asked you about a task'),
  ruling: () => tr('ruled on a task'),
  stage: () => tr('moved a task to a review stage'),
  verdict: () => tr('gave a verdict on a task'),
  fresh: () => tr('gave a task to a fresh session'),
  gate: () => tr('ran the gate of a task'),
  note: () => tr('wrote a note on a task'),
  'result asked': () => tr('asked a role for the result of a task'),
  'set aside': () => tr('set a task aside until a time'),
  'looks again': () => tr('had a task looked at again'),
};

/** What a goal's history action says happened. */
const GOAL_ACTIONS: Readonly<Record<string, () => string>> = {
  created: () => tr('created a goal'),
  status: () => tr('moved a goal'),
  edited: () => tr('changed a goal'),
  asked: () => tr('asked you to approve the plan of a goal'),
  'sent back': () => tr('sent the plan of a goal back'),
  report: () => tr('wrote the report of a goal'),
  ruling: () => tr('ruled on a goal'),
  verdict: () => tr('gave a verdict on a goal'),
  'final review': () => tr('opened the final review of a goal'),
  finish: () => tr('finished a goal'),
};

/** What happened to the team, a role being `{role}`. */
const TEAM_ACTIONS: Readonly<Record<string, (p: { role: string; computer: string }) => string>> = {
  start: (p) => tr('started the team', p),
  stop: (p) => tr('stopped the team', p),
  resume: (p) => tr('resumed the team', p),
  remove: (p) => tr('removed the team', p),
  pause: (p) => tr('paused the team', p),
  unpause: (p) => tr('let the team go on', p),
  settings: (p) => tr("changed the team's settings", p),
  sources: (p) => tr('changed which sessions the team may ask', p),
  tools: (p) => tr('changed which tools of other apps run without asking', p),
  'link.change': (p) => tr('changed what the team owns for the team it works for', p),
  'team.request': (p) => tr('asked for another team', p),
  'team.decline': (p) => tr('declined a team it asked for', p),
  'suggestion.apply': (p) => tr("applied a suggestion of the lead's", p),
  'suggestion.dismiss': (p) => tr("dismissed a suggestion of the lead's", p),
  'role.add': (p) => tr('added the role {role}', p),
  'role.change': (p) => tr('changed the role {role}', p),
  'role.remove': (p) => tr('removed the role {role}', p),
  'role.start': (p) => tr('started {role}', p),
  'role.stop': (p) => tr('stopped {role}', p),
  'role.take': (p) => tr('gave {role} to a session', p),
  'role.release': (p) => tr('took {role} back from its session', p),
  'role.request': (p) => tr('asked for the role {role}', p),
  'role.decline': (p) => tr('declined the role {role}', p),
  'routine.create': (p) => tr('added a routine', p),
  'routine.update': (p) => tr('changed a routine', p),
  'routine.remove': (p) => tr('removed a routine', p),
  'routine.file': (p) => tr("filed a routine's task now", p),
  'gate.again': (p) => tr('ran the gate of a task again', p),
  'gate.cancel': (p) => tr('cancelled the gate of a task', p),
  'gate.skip': (p) => tr('went on without the checks on {computer}', p),
  'gate.files': (p) => tr('kept the files a check made', p),
  config_change: (p) => tr('changed its settings in its session', p),
  'remote.start': (p) => tr('started {role} on {computer}', p),
  'remote.stop': (p) => tr('stopped {role} on {computer}', p),
  'remote.resume': (p) => tr('woke {role} on {computer} with a message', p),
  'remote.remove': (p) => tr('removed {role} from {computer}', p),
  'remote.result': (p) => tr('brought the work of {role} back from {computer}', p),
  'remote.refused': (p) => tr('refused a call for {role} from {computer}', p),
};

/** How a routine's run went. */
const ROUTINE_RUNS: Readonly<Record<string, () => string>> = {
  filed: () => tr("filed a routine's task"),
  skipped: () => tr('skipped a routine: its last task is open'),
  missed: () => tr("missed a routine's time"),
  failed: () => tr("could not file a routine's task"),
};

/** How a gate's run went. */
const GATE_RUNS: Readonly<Record<string, () => string>> = {
  passed: () => tr('ran the gate of a task: it passed'),
  failed: () => tr('ran the gate of a task: it failed'),
  timedOut: () => tr('ran the gate of a task: it ran out of time'),
  cancelled: () => tr('ran the gate of a task: it was cancelled'),
  cut: () => tr('ran the gate of a task: a restart cut it'),
};

const word = (v: unknown) => (typeof v === 'string' ? v : '');

/** A map's own entry for `key` (never one an object inherits). */
function own<T>(map: Readonly<Record<string, T>>, key: string): T | undefined {
  return Object.hasOwn(map, key) ? map[key] : undefined;
}

/** What `e` says happened, after who did it ("added the role QA"); a
 * role is named by `roleTitle`. An action this build does not know is
 * said as it came. */
export function activityText(e: ActivityEvent, roleTitle: (id: string) => string): string {
  const role = e.role ? roleTitle(e.role) : tr('a role');
  const computer = word(e.facts['computer']) || tr('another computer');
  switch (e.kind) {
    case 'task':
      return own(TASK_ACTIONS, e.action)?.() ?? e.action;
    case 'goal':
      return own(GOAL_ACTIONS, e.action)?.() ?? e.action;
    case 'message':
      if (e.to === 'all') return tr('wrote to every role');
      return tr('wrote to {role}', { role: e.to ? roleTitle(e.to) : tr('a role') });
    case 'team':
      break;
  }
  switch (e.action) {
    case 'pause':
      return e.facts['now'] === true ? tr('paused the team now') : tr('paused the team');
    case 'role.take':
      return e.facts['error']
        ? tr('could not give {role} to a session', { role })
        : tr('gave {role} to a session', { role });
    case 'remote.start':
      return e.facts['resumed'] === true
        ? tr('resumed {role} on {computer}', { role, computer })
        : tr('started {role} on {computer}', { role, computer });
    case 'routine.run':
      return own(ROUTINE_RUNS, word(e.facts['outcome']))?.() ?? tr('ran a routine');
    case 'gate':
      return own(GATE_RUNS, word(e.facts['state']))?.() ?? tr('ran the gate of a task');
    case 'guard.deny': {
      const file = word(e.facts['file']);
      return file
        ? tr('was refused a write to {file}', { file })
        : tr('was refused a write outside its paths');
    }
    case 'quick':
      return e.facts['quick'] === true
        ? tr('asked for a first version soon')
        : tr('asked for its usual care again');
    case 'spread':
      return e.facts['spread'] === true
        ? tr('spread its workers over the computers')
        : tr('kept its workers on this computer');
    case 'unasked':
      return e.facts['unasked'] === true
        ? tr('turned off every question in Bypass permissions')
        : tr('asked to be asked again in Bypass permissions');
    case 'unanswered':
      return tr('got no answer in {n} minutes and went on without it', {
        n: num(e.facts['minutes']) ?? '?',
      });
  }
  return own(TEAM_ACTIONS, e.action)?.({ role, computer }) ?? e.action;
}

/** What else `e` says, on a line of its own: a history's detail, a note's
 * or a message's text, the fields a change touched, a gate's exit code;
 * empty when nothing. */
export function activityDetail(e: ActivityEvent): string {
  if (e.detail) return e.detail;
  const fields = e.facts['fields'];
  if (Array.isArray(fields) && fields.length) {
    return fields.filter((f): f is string => typeof f === 'string').join(', ');
  }
  const exit = num(e.facts['exit']);
  if (e.action === 'gate' && exit !== undefined) return tr('exit code {n}', { n: exit });
  const tool = word(e.facts['tool']);
  if ((e.action === 'guard.deny' || e.action === 'unanswered') && tool) return tool;
  return '';
}

/** The icon an event shows. */
export function activityIcon(e: ActivityEvent): IconName {
  switch (e.kind) {
    case 'message':
      return 'send';
    case 'goal':
      return 'map';
    case 'task':
      if (e.action === 'note') return 'edit';
      if (e.action === 'verdict' || e.action === 'stage') return 'check';
      if (e.action === 'gate') return 'shield';
      return 'list';
  }
  if (e.action.startsWith('routine.')) return 'clock';
  if (e.action.startsWith('remote.')) return 'monitor';
  if (['guard.deny', 'unanswered', 'unasked'].includes(e.action)) return 'shield';
  if (e.action.startsWith('gate')) return 'shield';
  if (e.action === 'pause') return 'pause';
  if (e.action === 'stop' || e.action === 'role.stop') return 'stop';
  if (e.action === 'start' || e.action === 'resume' || e.action === 'role.start') return 'play';
  return 'agents';
}
