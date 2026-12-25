import { tr } from '../core/i18n/i18n';
import { AgentInfo, BackgroundTask } from '../core/models';
import { IconName } from './icon.component';

const KIND_ICONS: Record<string, IconName> = {
  subagent: 'agents',
  'workflow-agent': 'workflow',
  bash: 'terminal',
  monitor: 'activity',
  teammate: 'user',
};

/** English: translated where they are read (`agentKindLabel`). */
const KIND_LABELS: Record<string, string> = {
  subagent: 'Subagent',
  'workflow-agent': 'Workflow agent',
  bash: 'Background shell',
  monitor: 'Monitor',
  teammate: 'Teammate',
};

export function agentKindIcon(a: Pick<AgentInfo, 'kind'>): IconName {
  return KIND_ICONS[a.kind] ?? 'agents';
}

export function agentKindLabel(a: Pick<AgentInfo, 'kind'>): string {
  const label = KIND_LABELS[a.kind];
  return label ? tr(label) : a.kind;
}

/** A background shell or monitor. The server lists these among a session's
 * agents (they count as background work), but they have no transcript of
 * their own: their output comes from `GET /sessions/{id}/tasks/{taskId}/output`,
 * so they must never link to the agent (transcript) view. */
export function isTaskAgent(a: Pick<AgentInfo, 'kind'>): boolean {
  return a.kind === 'bash' || a.kind === 'monitor';
}

/** The background-task row for a shell/monitor agent. */
export function taskFromAgent(a: AgentInfo, outputAvailable = true): BackgroundTask {
  return {
    id: a.taskId ?? a.id,
    kind: a.kind === 'monitor' ? 'monitor' : 'bash',
    label: a.label,
    status: a.status,
    startedAt: a.startedAt,
    endedAt: a.endedAt,
    outputAvailable,
  };
}

/**
 * One list of background tasks without duplicates:
 * - shells/monitors the server only reported as agents are added (by task id);
 * - an async subagent's task is dropped: it has its own agent row (with Stop),
 *   whose `taskId` is that task.
 */
export function mergeBackgroundTasks(
  tasks: readonly BackgroundTask[],
  agents: readonly AgentInfo[],
): BackgroundTask[] {
  const shownElsewhere = new Set<string>();
  for (const a of agents) if (!isTaskAgent(a) && a.taskId) shownElsewhere.add(a.taskId);
  const out: BackgroundTask[] = [];
  const seen = new Set<string>();
  for (const t of tasks) {
    if (shownElsewhere.has(t.id) || seen.has(t.id)) continue;
    seen.add(t.id);
    out.push(t);
  }
  for (const a of agents) {
    if (!isTaskAgent(a)) continue;
    const t = taskFromAgent(a);
    if (seen.has(t.id)) continue;
    seen.add(t.id);
    out.push(t);
  }
  return out;
}

/** An agent in a tree: `level` is how deep it is nested in it. */
export type LevelledAgent = AgentInfo & { level: number };

/** When something was last at work: its end, or its start while it runs (what
 * an agent did last changes too often to order a list by). */
export function lastAt(x: {
  status: string;
  startedAt?: number;
  endedAt?: number;
  lastActivityAt?: number;
}): number {
  const last = x.status === 'running' ? undefined : x.lastActivityAt;
  return x.endedAt ?? last ?? x.startedAt ?? 0;
}

/** The words for something that is over. */
const OVER = new Set(['done', 'completed', 'failed', 'stopped', 'killed', 'cancelled']);

/** An agent nobody said is over (`unknown`: quiet for ten minutes) is taken
 * for one that waits this long; then its end was never recorded. */
const QUIET_MS = 60 * 60_000;

/** Whether something may still work: it runs, or its session does (`live`)
 * and nobody said that it is over. An agent that was quiet for long (it waits
 * for its own, say) is `unknown`, and a task may wait or be paused. */
export function mayWork(
  x: { status: string; startedAt?: number; endedAt?: number; lastActivityAt?: number },
  live: boolean,
  now: number,
): boolean {
  if (x.status === 'running') return true;
  if (!live || x.endedAt || OVER.has(x.status)) return false;
  return x.status !== 'unknown' || now - lastAt(x) < QUIET_MS;
}

/** What surely runs first, then the newest. */
export function newestFirst(
  x: Parameters<typeof lastAt>[0],
  y: Parameters<typeof lastAt>[0],
): number {
  return +(y.status === 'running') - +(x.status === 'running') || lastAt(y) - lastAt(x);
}

/** Parents before their children (depth-first), roots by start time, or by
 * `order`. The returned `level` is the nesting depth within this list. */
export function orderAgentTree(
  agents: readonly AgentInfo[],
  order?: (x: AgentInfo, y: AgentInfo) => number,
): LevelledAgent[] {
  const ids = new Set(agents.map((a) => a.id));
  const children = new Map<string, AgentInfo[]>();
  const roots: AgentInfo[] = [];
  for (const a of agents) {
    if (a.parentId && ids.has(a.parentId) && a.parentId !== a.id) {
      const list = children.get(a.parentId) ?? [];
      list.push(a);
      children.set(a.parentId, list);
    } else {
      roots.push(a);
    }
  }
  const byStart = (x: AgentInfo, y: AgentInfo) => (x.startedAt ?? 0) - (y.startedAt ?? 0);
  const out: LevelledAgent[] = [];
  const seen = new Set<string>();
  const visit = (a: AgentInfo, level: number) => {
    if (seen.has(a.id)) return;
    seen.add(a.id);
    out.push({ ...a, level });
    for (const c of (children.get(a.id) ?? []).sort(byStart)) visit(c, level + 1);
  };
  [...roots].sort(order ?? byStart).forEach((a) => visit(a, 0));
  return out;
}

/** What runs, and what is over: each in the order it had. */
export function split<T>(
  list: readonly T[],
  runs: (x: T) => boolean,
): { running: T[]; finished: T[] } {
  return { running: list.filter(runs), finished: list.filter((x) => !runs(x)) };
}

/** The agents that may still work ({@link mayWork}), and the ones that are
 * over, each a tree with the newest first: one whose parent is in the other
 * part stands by itself. */
export function splitAgents(
  agents: readonly AgentInfo[],
  live: boolean,
  now: number,
): { running: LevelledAgent[]; finished: LevelledAgent[] } {
  const { running, finished } = split(agents, (a) => mayWork(a, live, now));
  return {
    running: orderAgentTree(running, newestFirst),
    finished: orderAgentTree(finished, newestFirst),
  };
}

/** Tone for an agent/task status chip. */
export function agentStatusTone(status: string): 'green' | 'red' | 'muted' | 'amber' {
  if (status === 'running') return 'green';
  if (status === 'failed' || status === 'killed') return 'red';
  if (status === 'stopped') return 'amber';
  return 'muted';
}
