// Routines (docs/TEAMS.md "Routines"): a task a team's board gets on a
// schedule — once, every day, every week, or by a cron expression — filed
// by Mother Claude's own timer: no model, no tokens. The types, reading the
// server's answers tolerantly, and their words.

import type { ReportRow } from './capacity';
import { tr } from './i18n/i18n';
import { Repeat, ScheduleZone, momentText, normalizeRepeat, untilText } from './schedules';

/** The task a routine files: a task the user adds, without a goal, what it
 * depends on or where it comes from (`RoutineTask` in `routines.rs`). */
export interface RoutineTask {
  title: string;
  /** What to do: the task's packet. */
  goal?: string;
  acceptance?: string[];
  role?: string;
  kind?: string;
  class?: string;
  priority?: number;
  files?: string[];
  constraints?: string[];
  /** A model chosen for it (kept as the server wrote it). */
  model?: unknown;
}

export type RoutineOutcome = 'filed' | 'skipped' | 'missed' | 'failed';

/** A routine's last run. */
export interface RoutineRun {
  at: number;
  /** When it was due. */
  due: number;
  outcome: RoutineOutcome;
  /** The task it filed (`filed`), or the open one it left (`skipped`). */
  task?: number;
  detail?: string;
}

/** A routine as `GET /api/teams/{id}/routines` has it. */
export interface Routine {
  id: string;
  repeat: Repeat;
  task: RoutineTask;
  /** Nothing is filed while the last task it filed is open. */
  skipIfOpen: boolean;
  /** Off (`false`): it keeps its place but files nothing. */
  enabled: boolean;
  /** When it files next (absent: a one-time routine that ran). */
  nextAt?: number;
  last?: RoutineRun;
  /** The last task it filed. */
  lastTask?: number;
  runs: number;
  createdAt: number;
  createdBy: string;
}

/** A routine as the team's view carries it (`TeamView.routines`). */
export interface RoutineView {
  id: string;
  title: string;
  role?: string;
  kind?: string;
  repeat: Repeat;
  skipIfOpen?: boolean;
  enabled: boolean;
  nextAt?: number;
  last?: RoutineRun;
  runs: number;
}

export interface RoutinesList {
  routines: Routine[];
  /** The team's computer: its offset from UTC. */
  zone: ScheduleZone | null;
}

/** One of a routine's runs as its history shows it: a filed one with its
 * task as the board has it now and what it cost (estimates). */
export interface RoutineHistoryRun extends RoutineRun {
  title?: string;
  status?: string;
  cost?: ReportRow;
}

/** `GET /api/teams/{id}/routines/{rid}/history`: its last runs, newest
 * first, what they cost in all, and how many of their ends are still being
 * read. Computed at each read. */
export interface RoutineHistory {
  runs: RoutineHistoryRun[];
  total: ReportRow | null;
  pending: number;
}

/** A routine a template comes with (`routines::RoutineDef`): offered when a
 * team starts from it, kept only when its starter picks it. */
export interface TemplateRoutine {
  repeat: Repeat;
  task: RoutineTask;
  skipIfOpen?: boolean;
  [extra: string]: unknown;
}

/** `POST /api/teams/{id}/routines`. */
export interface RoutineBody {
  repeat: Repeat;
  task: RoutineTask;
  skipIfOpen?: boolean;
  enabled?: boolean;
}

/** `PATCH /api/teams/{id}/routines/{rid}`. */
export type RoutinePatch = Partial<RoutineBody>;

/** `POST …/routines/{rid}/run`: the routine after it, and the task filed. */
export interface RoutineFiled {
  routine: Routine | null;
  task: number;
}

/** Routines a team keeps at most (`ROUTINES_MAX`). */
export const ROUTINES_MAX = 20;

const OUTCOMES: readonly RoutineOutcome[] = ['filed', 'skipped', 'missed', 'failed'];

const rec = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
const str = (v: unknown) => (typeof v === 'string' ? v : '');
const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);
const strs = (v: unknown) =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];

function runOf(v: unknown): RoutineRun | undefined {
  const l = rec(v);
  const outcome = OUTCOMES.find((x) => x === l?.['outcome']);
  if (!l || !outcome) return undefined;
  const run: RoutineRun = { at: num(l['at']) ?? 0, due: num(l['due']) ?? 0, outcome };
  const task = num(l['task']);
  if (task !== undefined) run.task = task;
  if (str(l['detail'])) run.detail = str(l['detail']);
  return run;
}

/** A routine's task, read field by field (its model as it came). */
export function normalizeRoutineTask(v: unknown): RoutineTask {
  const o = rec(v) ?? {};
  const t: RoutineTask = { title: str(o['title']) };
  if (str(o['goal'])) t.goal = str(o['goal']);
  for (const k of ['acceptance', 'files', 'constraints'] as const) {
    const list = strs(o[k]);
    if (list.length) t[k] = list;
  }
  for (const k of ['role', 'kind', 'class'] as const) {
    if (str(o[k])) t[k] = str(o[k]);
  }
  const p = num(o['priority']);
  if (p !== undefined) t.priority = p;
  if (o['model'] !== undefined && o['model'] !== null) t.model = o['model'];
  return t;
}

/** One routine (null: not one this build reads). */
export function normalizeRoutine(v: unknown): Routine | null {
  const o = rec(v);
  const repeat = normalizeRepeat(o?.['repeat']);
  if (!o || !str(o['id']) || !repeat) return null;
  const r: Routine = {
    id: str(o['id']),
    repeat,
    task: normalizeRoutineTask(o['task']),
    skipIfOpen: o['skipIfOpen'] === true,
    enabled: o['enabled'] !== false,
    runs: num(o['runs']) ?? 0,
    createdAt: num(o['createdAt']) ?? 0,
    createdBy: str(o['createdBy']),
  };
  const next = num(o['nextAt']);
  if (next !== undefined) r.nextAt = next;
  const last = runOf(o['last']);
  if (last) r.last = last;
  const lastTask = num(o['lastTask']);
  if (lastTask !== undefined) r.lastTask = lastTask;
  return r;
}

export function normalizeRoutines(v: unknown): RoutinesList {
  const o = rec(v) ?? {};
  const zone = num(rec(o['zone'])?.['offsetMinutes']);
  return {
    routines: Array.isArray(o['routines'])
      ? o['routines'].map(normalizeRoutine).filter((r): r is Routine => !!r)
      : [],
    zone: zone === undefined ? null : { offsetMinutes: zone },
  };
}

/** What the server's report row says, when it reads as one. */
function costOf(v: unknown): ReportRow | undefined {
  const c = rec(v);
  return c && num(c['costUsd']) !== undefined ? (c as unknown as ReportRow) : undefined;
}

export function normalizeRoutineHistory(v: unknown): RoutineHistory {
  const o = rec(v) ?? {};
  const runs: RoutineHistoryRun[] = [];
  for (const x of Array.isArray(o['runs']) ? o['runs'] : []) {
    const run: RoutineHistoryRun | undefined = runOf(x);
    if (!run) continue;
    const r = rec(x) ?? {};
    if (str(r['title'])) run.title = str(r['title']);
    if (str(r['status'])) run.status = str(r['status']);
    const cost = costOf(r['cost']);
    if (cost) run.cost = cost;
    runs.push(run);
  }
  return { runs, total: costOf(o['total']) ?? null, pending: num(o['pending']) ?? 0 };
}

export function normalizeRoutineFiled(v: unknown): RoutineFiled {
  const o = rec(v) ?? {};
  return { routine: normalizeRoutine(o['routine']), task: num(o['task']) ?? 0 };
}

/** The routines of a team's view, read field by field. */
export function routineViews(v: unknown): RoutineView[] {
  if (!Array.isArray(v)) return [];
  return v.flatMap((x: unknown) => {
    const o = rec(x);
    const repeat = normalizeRepeat(o?.['repeat']);
    if (!o || !str(o['id']) || !repeat) return [];
    const r: RoutineView = {
      id: str(o['id']),
      title: str(o['title']),
      repeat,
      enabled: o['enabled'] !== false,
      runs: num(o['runs']) ?? 0,
    };
    if (str(o['role'])) r.role = str(o['role']);
    if (str(o['kind'])) r.kind = str(o['kind']);
    if (o['skipIfOpen'] === true) r.skipIfOpen = true;
    const next = num(o['nextAt']);
    if (next !== undefined) r.nextAt = next;
    const last = runOf(o['last']);
    if (last) r.last = last;
    return [r];
  });
}

// ──────────────────────────────────────────────────────────── Words

/** How its last run went, in a few words. */
export function routineLastText(r: { last?: RoutineRun }): string {
  const l = r.last;
  if (!l) return '';
  switch (l.outcome) {
    case 'filed':
      return l.task !== undefined ? tr('Filed task {id}', { id: l.task }) : tr('Filed');
    case 'skipped':
      return l.task !== undefined
        ? tr('Skipped: task {id} it filed last is still open', { id: l.task })
        : tr('Skipped: the task it filed last is still open');
    case 'missed':
      return tr('Missed: the team or Mother Claude wasn’t running then');
    case 'failed':
      return l.detail ? tr('Not filed: {why}', { why: l.detail }) : tr('Not filed');
  }
}

/** Its state now: when next, off, done. */
export function routineStateText(r: RoutineView | Routine, now: number): string {
  if (!r.enabled) return tr('Off');
  if (r.nextAt === undefined) return r.runs ? tr('Done') : tr('Nothing more to file');
  return tr('Next {when} ({until})', {
    when: momentText(r.nextAt, now),
    until: untilText(r.nextAt, now),
  });
}
