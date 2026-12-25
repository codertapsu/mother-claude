import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, useFakeServer } from '../../core/mock/fake-server.testing';
import { ownedCaps } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { AgentInfo, BackgroundTask, SessionDetail, WorkflowRun } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { AgentsPanelComponent } from './agents-panel.component';
import { SessionContext } from './session-context';

const agent = (id: string, over: Partial<AgentInfo> = {}): AgentInfo => ({
  id,
  kind: 'subagent',
  sessionId: 's1',
  depth: 0,
  label: `agent ${id}`,
  status: 'done',
  background: false,
  canStop: false,
  ...over,
});

const task = (id: string, over: Partial<BackgroundTask> = {}): BackgroundTask => ({
  id,
  kind: 'bash',
  label: `task ${id}`,
  status: 'done',
  outputAvailable: true,
  ...over,
});

const workflow = (id: string, over: Partial<WorkflowRun> = {}): WorkflowRun => ({
  runId: id,
  name: `run ${id}`,
  status: 'completed',
  phases: [{ title: 'Scan' }, { title: 'Fix' }],
  agents: { total: 1, running: 0, done: 1, failed: 0 },
  ...over,
});

describe('AgentsPanelComponent', () => {
  let ctx: SessionContext;
  let fixture: ComponentFixture<AgentsPanelComponent>;

  beforeEach(() => {
    const backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([]), SessionContext]);
    (
      TestBed.inject(RealtimeService) as unknown as { connectionS: { set(v: string): void } }
    ).connectionS.set('limited');
    ctx = TestBed.inject(SessionContext);
    ctx.id.set('s1');
  });
  afterEach(() => setActiveMock(null));

  const render = (over: {
    agents?: AgentInfo[];
    tasks?: BackgroundTask[];
    workflows?: WorkflowRun[];
  }) => {
    ctx.detail.set({
      id: 's1',
      live: true,
      owned: true,
      control: ownedCaps(),
      pending: [],
      tasks: over.tasks ?? [],
    } as unknown as SessionDetail);
    ctx.agents.set(over.agents ?? []);
    ctx.workflows.set(over.workflows ?? []);
    fixture = TestBed.createComponent(AgentsPanelComponent);
    fixture.detectChanges();
  };
  const el = () => fixture.nativeElement as HTMLElement;
  const words = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const part = (name: string) => el().querySelector(`[data-part="${name}"]`) as HTMLElement | null;
  /** What a part lists, from the top. */
  const listed = (name: string) =>
    [...(part(name)?.querySelectorAll('[data-task], [data-agent], .rname') ?? [])].map(
      (e) => e.getAttribute('data-task') ?? e.getAttribute('data-agent') ?? `workflow: ${words(e)}`,
    );
  const button = (label: string) =>
    [...el().querySelectorAll('button')].find((b) => words(b) === label) as HTMLButtonElement;

  it('shows what runs first, whatever finished before or after it', () => {
    const over = Array.from({ length: 30 }, (_, i) =>
      agent(`done-${i}`, { startedAt: 100 + i, endedAt: 200 + i }),
    );
    render({
      agents: [
        ...over,
        agent('busy', { status: 'running', startedAt: 5 }),
        agent('shell', { kind: 'bash', taskId: 'shell', status: 'running', startedAt: 2 }),
        agent('scan', { status: 'running', workflowRunId: 'w1', phase: 'Scan', startedAt: 9 }),
        agent('found', { workflowRunId: 'w1', phase: 'Scan', startedAt: 8, endedAt: 9 }),
      ],
      tasks: [
        task('tests', { startedAt: 300, endedAt: 301 }),
        task('server', { status: 'running', startedAt: 1 }),
        task('watch', { status: 'running', startedAt: 3, kind: 'monitor' }),
      ],
      workflows: [
        workflow('w0', { startedAt: 400 }),
        workflow('w1', {
          status: 'running',
          startedAt: 7,
          agents: { total: 2, running: 1, done: 1, failed: 0 },
        }),
      ],
    });
    // Background tasks, then agents, then workflows with their own.
    expect(listed('running')).toEqual([
      'watch',
      'shell',
      'server',
      'busy',
      'workflow: run w1',
      'scan',
      'found',
    ]);
    expect(words(part('running')?.querySelector('h2'))).toBe('Running now 5');
    // It comes before everything that is over.
    const [first, second] = [...el().querySelectorAll('[data-part]')];
    expect(first).toBe(part('running'));
    expect(second).toBe(part('finished'));
    expect(listed('finished').slice(0, 3)).toEqual(['done-29', 'done-28', 'done-27']);
  });

  it('shows the last few that are over, and all of them when asked', () => {
    render({
      agents: Array.from({ length: 12 }, (_, i) => agent(`a${i}`, { startedAt: i, endedAt: i })),
      tasks: [task('t1')],
    });
    expect(words(part('running'))).toBe('Running now Nothing is running right now.');
    expect(listed('finished').length).toBe(8 + 1);
    button('Show all 12').click();
    fixture.detectChanges();
    expect(listed('finished').length).toBe(12 + 1);
    expect(listed('finished').slice(-2)).toEqual(['a0', 't1']);
    expect(button('Show all 12')).toBeUndefined();
  });

  it('opens a finished workflow on request, and stops a running one from its card', () => {
    const stop = vi.spyOn(ctx, 'stopTask').mockResolvedValue(true);
    render({
      agents: [
        agent('old', { workflowRunId: 'w0', phase: 'Scan', startedAt: 1, endedAt: 2 }),
        agent('now', { status: 'running', workflowRunId: 'w1', startedAt: 3 }),
      ],
      tasks: [
        task('wt1', { kind: 'workflow', status: 'running', label: 'run w1' }),
        task('wt0', { kind: 'workflow', label: 'run w0' }),
      ],
      workflows: [
        workflow('w0', { taskId: 'wt0' }),
        workflow('w1', { taskId: 'wt1', status: 'running' }),
      ],
    });
    // Its background task is on its card, not a row of its own.
    expect(listed('running')).toEqual(['workflow: run w1', 'now']);
    button('Stop').click();
    expect(stop).toHaveBeenCalledWith('wt1', 'run w1');
    expect(listed('finished')).toEqual(['workflow: run w0']);
    const closed = part('finished')?.querySelector('details') as HTMLDetailsElement;
    expect(closed.open).toBe(false);
    closed.open = true;
    closed.dispatchEvent(new Event('toggle'));
    fixture.detectChanges();
    expect(listed('finished')).toEqual(['workflow: run w0', 'old']);
  });

  it('says so while there is nothing at all', () => {
    render({});
    expect(part('running')).toBeNull();
    expect(words(el())).toContain('No agents');
  });
});
