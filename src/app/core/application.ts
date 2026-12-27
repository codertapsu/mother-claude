// One application of several teams, read at once (docs/TEAMS.md "One
// application in view", `orchestration::application`): every team with its
// goals and whose move each is, what the leading team has for it and what
// that waits for, who is at work, what it cost, and one list of what needs
// you. The server computes it at each read. Words are translated where they
// are made (`tr`).

import type { ReportRow } from './capacity';
import { normalizeReportRow } from './activity';
import { formatUsd } from '../shared/util';
import { tr } from './i18n/i18n';
import type { TeamLink, TeamName } from './team-links';
import type { GoalStatus, TaskStatus, TeamNeedOf, TeamPaused } from './teams';

export type MoveWho = 'lead' | 'role' | 'team' | 'user' | 'motherClaude';

/** What a move is (`moves::MoveKind`). */
export type MoveKind =
  | 'plan'
  | 'approve'
  | 'answer'
  | 'tasks'
  | 'fix'
  | 'work'
  | 'handOut'
  | 'checks'
  | 'review'
  | 'merge'
  | 'finish'
  | 'proposal'
  | 'unblock'
  | 'later';

/** Whose move a goal waits for. */
export interface NextMove {
  who: MoveWho;
  kind: MoveKind;
  /** The role's id and title (`who: 'role'`). */
  role?: string;
  roleTitle?: string;
  /** The other team's id (`who: 'team'`). */
  team?: string;
  task?: number;
  since: number;
}

/** A change to the files the teams share, as a goal's team was told of it
 * (`board::Shared`). */
export interface SharedChange {
  /** The commit that changed them, and the first of the files. */
  changed: string;
  files?: string[];
  count?: number;
  toldAt?: number;
}

/** A goal that has not ended, and where it stands. */
export interface AppGoal {
  id: number;
  title: string;
  status: GoalStatus;
  /** The leading team's task it is. */
  task?: number;
  /** Its tasks that are done, of how many. */
  done: number;
  tasks: number;
  /** The move that says most, and how many more there are. */
  next?: NextMove;
  more?: number;
  costUsd?: number;
  shared?: SharedChange;
}

/** A task or a goal another task waits for, and who does it. */
export interface AppAfter {
  task?: number;
  goal?: number;
  title: string;
  team?: TeamName;
  role?: string;
  roleTitle?: string;
  /** It ended without being done. */
  ended?: boolean;
}

/** A task of the leading team for one of the others. */
export interface AppTask {
  id: number;
  title: string;
  status: TaskStatus;
  goal?: number;
  /** The goal it is on that team's board, once it was given. */
  theirGoal?: number;
  /** What it waits for (`deps`, `merge`, `goal`, `after`, `team`, …). */
  wait?: string;
  after?: AppAfter[];
}

/** Who is at work in a team. */
export interface AppSessions {
  roles: number;
  running: number;
  idle: number;
  /** Not started yet: no place was free. */
  waiting: number;
}

/** One team of an application. */
export interface AppTeam {
  id: string;
  label: string;
  project: string;
  copyOf?: string;
  templateName: string;
  /** How it works for the leading team; absent: it is the one that leads. */
  ledBy?: TeamLink;
  stopped: boolean;
  paused?: TeamPaused;
  sessions: AppSessions;
  goals: AppGoal[];
  goalsDone: number;
  tasks: AppTask[];
  cost: ReportRow | null;
}

/** `GET /api/teams/{id}/application`. */
export interface TeamApplication {
  /** The leading team's id. */
  lead: string;
  /** That team first, then the ones that work for it. */
  teams: AppTeam[];
  needs: TeamNeedOf[];
  total: ReportRow | null;
  /** The ends of tasks whose usage is still being read. */
  pending: number;
  estimateNote: string;
}

const list = <T>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);

/** The server's answer, its lists there whatever is missing. */
export function normalizeApplication(v: unknown): TeamApplication {
  const o = (v && typeof v === 'object' ? v : {}) as Partial<TeamApplication>;
  const none: AppSessions = { roles: 0, running: 0, idle: 0, waiting: 0 };
  return {
    lead: typeof o.lead === 'string' ? o.lead : '',
    teams: list<AppTeam>(o.teams).map((t) => ({
      ...t,
      sessions: { ...none, ...t.sessions },
      goals: list<AppGoal>(t.goals),
      goalsDone: t.goalsDone ?? 0,
      tasks: list<AppTask>(t.tasks),
      cost: normalizeReportRow(t.cost),
    })),
    needs: list<TeamNeedOf>(o.needs),
    total: normalizeReportRow(o.total),
    pending: typeof o.pending === 'number' ? o.pending : 0,
    estimateNote: typeof o.estimateNote === 'string' ? o.estimateNote : '',
  };
}

// ──────────────────────────────────────────────────────── in words

/** The label of team `id` of `app`. */
function labelOf(app: TeamApplication, id: string | undefined): string {
  return app.teams.find((t) => t.id === id)?.label ?? tr('the leading team');
}

/** Whose move a goal waits for, and what it is: "Backend works on #4". */
export function moveWords(m: NextMove, app: TeamApplication): string {
  const task = m.task === undefined ? '' : `#${m.task}`;
  const role = m.roleTitle ?? m.role ?? '';
  const team = m.who === 'team' ? labelOf(app, m.team) : '';
  switch (m.kind) {
    case 'plan':
      return tr('Its lead writes the plan.');
    case 'approve':
      if (m.who === 'user') return tr('Its plan waits for your approval.');
      return m.who === 'team'
        ? tr('Its plan waits for the lead of {team}.', { team })
        : tr('Its lead reads the plan of the team that does {task}.', { task });
    case 'answer':
      if (m.who === 'user') return tr('A question waits for your answer.');
      if (m.who === 'team') return tr('A question waits for the lead of {team}.', { team });
      return task
        ? tr('Its lead answers a question on {task}.', { task })
        : tr('Its lead answers a question.');
    case 'tasks':
      return tr('Its lead writes the tasks it needs.');
    case 'fix':
      return tr('Its lead writes the fixes that were asked for.');
    case 'work':
      if (m.who === 'team') return tr('{team} works on {task}.', { team, task });
      return m.who === 'role'
        ? tr('{role} works on {task}.', { role, task })
        : tr('Its lead works on {task}.', { task });
    case 'handOut':
      return tr('{task} is handed out next.', { task });
    case 'checks':
      return tr('Mother Claude runs its checks.');
    case 'review':
      if (m.who === 'user') return tr('It waits for your verdict.');
      if (m.who === 'team') return tr('The last verdict is up to the lead of {team}.', { team });
      if (m.who === 'role') return tr('{role} reviews its work.', { role });
      if (m.who === 'motherClaude') return tr('Its review opens next.');
      return task ? tr('Its lead reviews {task}.', { task }) : tr('Its lead reviews it.');
    case 'merge':
      return tr('Its lead merges {task}.', { task });
    case 'finish':
      return tr('Its lead finishes it.');
    case 'proposal':
      return tr('Its lead decides on a proposed task, {task}.', { task });
    case 'unblock':
      return tr('Its lead clears what holds it up.');
    case 'later':
      return m.who === 'user'
        ? tr('{task} waits for something you do elsewhere.', { task })
        : tr('{task} is set aside until a time.', { task });
    default:
      return '';
  }
}

/** One thing a task waits for: "#8 Contracts (Backend)". */
function afterWords(a: AppAfter): string {
  const what =
    a.goal === undefined
      ? `#${a.task} ${a.title}`
      : tr('goal {n} “{title}”', { n: a.goal, title: a.title });
  const who = a.team?.label ?? a.roleTitle ?? a.role;
  return who ? `${what} (${who})` : what;
}

/** What the leading team's task `t` waits for before its team has it, or
 * where it is after that; '' while that team works on it (its goal says
 * how that stands). */
export function givenWords(t: AppTask): string {
  const task = `#${t.id} ${t.title}`;
  if (t.status === 'review') {
    return tr('{task}: handed over, and reviewed by the leading team.', { task });
  }
  const what = (t.after ?? []).map(afterWords).join(', ');
  switch (t.wait) {
    case 'team':
      return t.theirGoal === undefined ? tr('{task}: goes to it next.', { task }) : '';
    case 'deps':
      return tr('{task}: once {what} is done.', { task, what });
    case 'merge':
      return tr('{task}: once {what} is merged.', { task, what });
    case 'goal':
      return tr('{task}: once the plan of {what} is approved.', { task, what });
    case 'after':
      return tr('{task}: after {what}.', { task, what });
    case 'later':
      return tr('{task}: set aside until a time.', { task });
    case undefined:
      return tr('{task}: goes to it next.', { task });
    default:
      return tr('{task}: waits.', { task });
  }
}

/** Who is at work: "2 of 3 at work", "nobody at work". */
export function sessionsWords(s: AppSessions): string {
  const at = s.running
    ? tr('{n} of {all} at work', { n: s.running, all: s.roles })
    : tr('nobody at work');
  return s.waiting ? `${at}, ${tr('{n} waiting for a place', { n: s.waiting })}` : at;
}

/** What the work cost, as an estimate ('' while nothing ended). */
export function costWords(row: ReportRow | null): string {
  return row && row.withUsage > 0 ? tr('about {amount}', { amount: formatUsd(row.costUsd) }) : '';
}

/** What a goal's team was told of the shared files. */
export function sharedWords(s: SharedChange): string {
  const files = s.files ?? [];
  const named = files.slice(0, 2).join(', ');
  const more = (s.count ?? files.length) - Math.min(files.length, 2);
  return more > 0
    ? tr('Told that shared files changed: {files} and {n} more', { files: named, n: more })
    : tr('Told that shared files changed: {files}', { files: named });
}
