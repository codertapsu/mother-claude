import { AgentInfo, BackgroundTask } from '../core/models';
import {
  isTaskAgent,
  mayWork,
  mergeBackgroundTasks,
  orderAgentTree,
  splitAgents,
  taskFromAgent,
} from './agents';

const agent = (id: string, over: Partial<AgentInfo> = {}): AgentInfo => ({
  id,
  kind: 'subagent',
  sessionId: 's1',
  depth: 1,
  label: id,
  status: 'running',
  background: false,
  canStop: false,
  ...over,
});

const task = (id: string, over: Partial<BackgroundTask> = {}): BackgroundTask => ({
  id,
  kind: 'bash',
  label: id,
  status: 'running',
  outputAvailable: true,
  ...over,
});

describe('shared/agents', () => {
  it('recognises shells and monitors as tasks, not transcript agents', () => {
    expect(isTaskAgent({ kind: 'bash' })).toBe(true);
    expect(isTaskAgent({ kind: 'monitor' })).toBe(true);
    expect(isTaskAgent({ kind: 'subagent' })).toBe(false);
    expect(isTaskAgent({ kind: 'workflow-agent' })).toBe(false);
    expect(isTaskAgent({ kind: 'teammate' })).toBe(false);
  });

  it('turns a shell agent into its task row, keyed by the task id', () => {
    const t = taskFromAgent(
      agent('b3x9', { kind: 'monitor', taskId: 'b3x9', label: 'tail -f log', startedAt: 5 }),
    );
    expect(t).toEqual({
      id: 'b3x9',
      kind: 'monitor',
      label: 'tail -f log',
      status: 'running',
      startedAt: 5,
      endedAt: undefined,
      outputAvailable: true,
    });
  });

  it('lists every shell once and drops async subagent tasks shown as agents', () => {
    const agents = [
      agent('b1', { kind: 'bash', taskId: 'b1' }),
      agent('b2', { kind: 'bash', taskId: 'b2', label: 'only as agent' }),
      agent('a1', { kind: 'subagent', background: true, taskId: 'a1' }),
    ];
    const tasks = [
      task('b1', { label: 'from detail' }),
      task('a1', { kind: 'agent' }),
      task('w1', { kind: 'workflow' }),
    ];
    const merged = mergeBackgroundTasks(tasks, agents);
    // The workflow task stays: it is the run's Stop/Output row.
    expect(merged.map((t) => t.id)).toEqual(['b1', 'w1', 'b2']);
    // The detail's own row wins over the agent-derived one.
    expect(merged[0].label).toBe('from detail');
    expect(merged[2].label).toBe('only as agent');
  });

  it('orders parents before children', () => {
    const list = orderAgentTree([
      agent('c', { parentId: 'p', startedAt: 2 }),
      agent('p', { startedAt: 1 }),
    ]);
    expect(list.map((a) => [a.id, a.level])).toEqual([
      ['p', 0],
      ['c', 1],
    ]);
  });

  it('keeps what runs apart from what is over, the newest first', () => {
    const all = [
      agent('old', { status: 'done', startedAt: 1, endedAt: 2 }),
      agent('long', { startedAt: 1 }),
      agent('boss', { status: 'done', startedAt: 3, endedAt: 9 }),
      agent('helper', { parentId: 'long', startedAt: 5 }),
      agent('late', { parentId: 'boss', startedAt: 6 }),
      agent('quick', { status: 'failed', parentId: 'boss', startedAt: 4, endedAt: 5 }),
    ];
    const { running, finished } = splitAgents(all, true, 10);
    const shown = (list: { id: string; level: number }[]) => list.map((a) => [a.id, a.level]);
    // `late` goes on although its parent is done: it stands by itself.
    expect(shown(running)).toEqual([
      ['late', 0],
      ['long', 0],
      ['helper', 1],
    ]);
    expect(shown(finished)).toEqual([
      ['boss', 0],
      ['quick', 1],
      ['old', 0],
    ]);
  });

  it('takes nothing for over that nobody said is over, while its session runs', () => {
    const quiet = agent('quiet', { status: 'unknown', startedAt: 1, lastActivityAt: 7 });
    const all = [
      quiet,
      agent('busy', { startedAt: 2 }),
      agent('old', { status: 'done', startedAt: 3, endedAt: 4 }),
    ];
    const ids = (list: { id: string }[]) => list.map((a) => a.id);
    // It may wait for agents of its own: after the ones that surely run.
    expect(ids(splitAgents(all, true, 10).running)).toEqual(['busy', 'quiet']);
    // The session ended: it did too, last heard of after the other's end.
    expect(ids(splitAgents(all, false, 10).finished)).toEqual(['quiet', 'old']);
    // Not heard of for an hour: its end was never recorded.
    const hour = 60 * 60_000;
    expect(ids(splitAgents(all, true, hour).running)).toEqual(['busy', 'quiet']);
    expect(ids(splitAgents(all, true, hour + 7).finished)).toEqual(['quiet', 'old']);
    for (const status of ['pending', 'paused']) {
      expect(mayWork(task('t', { status, startedAt: 1 }), true, 2 * hour)).toBe(true);
      expect(mayWork(task('t', { status }), false, 10)).toBe(false);
      expect(mayWork(task('t', { status, endedAt: 5 }), true, 10)).toBe(false);
    }
    expect(mayWork(task('t', { status: 'killed' }), true, 10)).toBe(false);
  });
});
