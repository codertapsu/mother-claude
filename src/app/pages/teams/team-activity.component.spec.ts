import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { ActivityEvent } from '../../core/activity';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import { RoleView, TeamTask, TeamView } from '../../core/teams';
import { TeamActivityComponent } from './team-activity.component';

const M = 60_000;
const NOW = Date.now();

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'backend',
  title: 'Backend',
  lead: false,
  state: 'idle',
  sessionName: 'shop/backend',
  foreign: false,
  permissionMode: 'acceptEdits',
  worktree: true,
  paths: [],
  readOnly: false,
  budgetApplied: false,
  autostart: false,
  classes: [],
  queuedTasks: 0,
  guardDenials: 0,
  ...over,
});

const team: TeamView = {
  id: 'tm_0123456789ab',
  project: '/w/shop',
  label: 'shop',
  templateId: 'software-delivery',
  templateName: 'Software delivery',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: [role({ id: 'lead', title: 'Lead', lead: true }), role({})],
  counts: {},
};

const ev = (over: Partial<ActivityEvent>): ActivityEvent => ({
  at: NOW,
  kind: 'task',
  by: 'Mother Claude',
  action: 'created',
  facts: {},
  ...over,
});

/** The newest first, as the server sends them. */
const EVENTS: ActivityEvent[] = [
  ev({
    at: NOW - 1 * M,
    kind: 'team',
    by: 'backend',
    action: 'guard.deny',
    role: 'backend',
    facts: { tool: 'Edit', file: 'notes.md' },
  }),
  ev({ at: NOW - 2 * M, kind: 'team', by: 'user (Phone)', action: 'role.stop', role: 'backend' }),
  ev({
    at: NOW - 3 * M,
    kind: 'message',
    by: 'user (Phone)',
    action: 'message',
    to: 'lead',
    detail: 'Look at the checkout first.',
  }),
  ev({
    at: NOW - 4 * M,
    by: 'user (desktop)',
    action: 'created',
    task: 7,
    goal: 1,
    title: 'Measure the pages',
    detail: 'for backend',
  }),
  ev({
    at: NOW - 5 * M,
    kind: 'team',
    action: 'routine.run',
    task: 12,
    title: 'Update the dependencies',
    facts: { outcome: 'filed', routine: 'rt_0a1b2c3d4e5f' },
  }),
  ev({
    at: NOW - 6 * M,
    kind: 'team',
    action: 'gate',
    task: 5,
    facts: { state: 'failed', exit: 1 },
  }),
  ev({
    at: NOW - 7 * M,
    kind: 'goal',
    by: 'user (desktop)',
    action: 'created',
    goal: 1,
    title: 'Sign in',
  }),
];

const EARLIER: ActivityEvent[] = [
  ev({ at: NOW - 60 * M, kind: 'team', by: 'user (desktop)', action: 'start', goal: 1 }),
];

const row = (over: Record<string, unknown>) => ({
  class: 'all',
  model: 'all',
  effort: 'all',
  tasks: 0,
  completed: 0,
  failed: 0,
  escalated: 0,
  cancelled: 0,
  withUsage: 0,
  costUsd: 0,
  tokens: 0,
  input: 0,
  output: 0,
  cacheRead: 0,
  cacheWrite: 0,
  gates: 0,
  gatesPassed: 0,
  perToken: 0,
  ...over,
});

const COSTS = {
  goals: [
    row({
      goal: 1,
      title: 'Sign in',
      status: 'active',
      neededYou: 2,
      tasks: 3,
      completed: 2,
      failed: 1,
      costUsd: 3.5,
      costPerCompletedUsd: 1.75,
      tokens: 1_200_000,
    }),
    row({ tasks: 1, completed: 1, costUsd: 0.5, costPerCompletedUsd: 0.5, tokens: 90_000 }),
  ],
  total: row({ tasks: 4, completed: 3, failed: 1, costUsd: 4, tokens: 1_290_000 }),
  pending: 1,
  estimateNote:
    "Estimates: token usage from the sessions' transcripts priced at first-party API rates. On plan accounts (Pro, Max, Team) the work is paid in usage windows, so dollars are what it would have cost through the API.",
};

const task = (over: Partial<TeamTask>): TeamTask =>
  ({
    id: 7,
    title: 'Measure the pages',
    goal: '',
    priority: 2,
    status: 'todo',
    escalations: 0,
    createdAt: NOW - 4 * M,
    updatedAt: NOW - 4 * M,
    createdBy: 'user (desktop)',
    ...over,
  }) as TeamTask;

/** A team's activity and cost: closed until opened, what each goal cost,
 * what happened by kind, earlier pages, and a read again after a change. */
describe('TeamActivityComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamActivityComponent>;

  const BASE = '/teams/tm_0123456789ab';

  beforeEach(() => {
    localStorage.removeItem('mc_team_activity');
    backend = new FakeBackend();
    backend.routes.set(`${BASE}/activity`, (_method, _body, url) => {
      const before = url?.searchParams.get('before');
      const kind = url?.searchParams.get('kind');
      if (before) return { status: 200, body: { events: EARLIER, more: false } };
      const events = kind ? EVENTS.filter((e) => e.kind === kind) : EVENTS;
      return { status: 200, body: { events, more: !kind } };
    });
    backend.routes.set(`${BASE}/costs`, () => ({ status: 200, body: COSTS }));
    useFakeServer(backend, [provideRouter([])]);
    asDesktop();
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
    localStorage.removeItem('mc_team_activity');
    vi.restoreAllMocks();
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async (tasks: TeamTask[] = []) => {
    fixture = TestBed.createComponent(TeamActivityComponent);
    fixture.componentRef.setInput('team', team);
    fixture.componentRef.setInput('tasks', tasks);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const settle = async (ms = 0) => {
      if (ms) await new Promise((r) => setTimeout(r, ms));
      await flush();
      fixture.detectChanges();
    };
    const events = () => [...el.querySelectorAll<HTMLElement>('li.event')];
    const reads = () => backend.urls.filter((u) => u.startsWith(`${BASE}/activity`));
    return { el, settle, events, reads };
  };

  it('reads nothing until opened, then shows what each goal cost and what happened', async () => {
    const { el, settle, events, reads } = await render();
    expect(reads()).toEqual([]);
    expect(text(el)).toContain('What happened on the board, in the thread and to the team');
    const toggle = el.querySelector<HTMLButtonElement>('button[name=toggle-activity]')!;
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    toggle.click();
    await settle();
    expect(reads()).toEqual([`${BASE}/activity?limit=30`]);
    expect(backend.calls).toContain(`GET ${BASE}/costs`);
    expect(localStorage.getItem('mc_team_activity')).toBe('1');

    // What each goal cost, the work of no goal last, and all of it.
    const rows = [...el.querySelectorAll<HTMLElement>('table.costs tbody tr')];
    const cells = (r: Element | null) => [...(r?.querySelectorAll('th, td') ?? [])].map(text);
    expect(rows.map((r) => r.dataset['goal'])).toEqual(['1', 'none']);
    expect(cells(rows[0])).toEqual(['1. Sign in', '2 / 3', '2', '$3.50', '1.20M', '$1.75']);
    expect(cells(rows[1])).toEqual(['No goal', '1 / 1', '', '$0.50', '90k', '$0.50']);
    expect(cells(el.querySelector('table.costs tfoot tr'))).toEqual([
      'All',
      '3 / 4',
      '2',
      '$4.00',
      '1.29M',
      '—',
    ]);
    expect(text(el.querySelector('.note'))).toContain('Estimates: token usage');
    expect(text(el.querySelector('.note'))).toContain('1 task end is still being read.');

    // What happened, newest first, in words.
    const lines = events().map((e) => text(e.querySelector('.line')));
    expect(lines).toEqual([
      'backend was refused a write to notes.md',
      'user (Phone) stopped Backend',
      'user (Phone) wrote to Lead',
      'user (desktop) created a task #7 Measure the pages',
      "Mother Claude filed a routine's task #12 “Update the dependencies”",
      'Mother Claude ran the gate of a task: it failed #5',
      'user (desktop) created a goal Sign in',
    ]);
    const details = events().map((e) => text(e.querySelector('.detail')));
    expect(details).toEqual([
      'Edit',
      '',
      'Look at the checkout first.',
      'for backend',
      '',
      'exit code 1',
      '',
    ]);
    expect(events().map((e) => e.dataset['kind'])).toEqual([
      'team',
      'team',
      'message',
      'task',
      'team',
      'team',
      'goal',
    ]);

    // A task and a goal a tap away.
    const tasks: number[] = [];
    const goals: number[] = [];
    fixture.componentInstance.openTask.subscribe((n) => tasks.push(n));
    fixture.componentInstance.openGoal.subscribe((n) => goals.push(n));
    events()[3].querySelector<HTMLButtonElement>('.link')!.click();
    events()[6].querySelector<HTMLButtonElement>('.link')!.click();
    rows[0].querySelector<HTMLButtonElement>('.link')!.click();
    expect(tasks).toEqual([7]);
    expect(goals).toEqual([1, 1]);

    // Closed again: kept closed.
    toggle.click();
    await settle();
    expect(el.querySelector('table.costs')).toBeNull();
    expect(localStorage.getItem('mc_team_activity')).toBe('0');
  });

  it('shows earlier events, and one kind at a time', async () => {
    localStorage.setItem('mc_team_activity', '1');
    const { el, settle, events, reads } = await render();
    expect(reads()).toEqual([`${BASE}/activity?limit=30`]);
    expect(events().length).toBe(EVENTS.length);
    const earlier = el.querySelector<HTMLButtonElement>('button[name=earlier]')!;
    earlier.click();
    await settle();
    expect(reads().at(-1)).toBe(`${BASE}/activity?before=${NOW - 7 * M}&limit=30`);
    expect(events().length).toBe(EVENTS.length + 1);
    expect(text(events().at(-1)!.querySelector('.line'))).toBe('user (desktop) started the team');
    expect(el.querySelector('button[name=earlier]')).toBeNull();

    el.querySelector<HTMLButtonElement>('[data-filter=message]')!.click();
    await settle();
    expect(reads().at(-1)).toBe(`${BASE}/activity?limit=30&kind=message`);
    expect(el.querySelector('[data-filter=message]')!.getAttribute('aria-pressed')).toBe('true');
    expect(events().map((e) => e.dataset['kind'])).toEqual(['message']);
  });

  it('reads again a moment after the board changes while open', async () => {
    localStorage.setItem('mc_team_activity', '1');
    const { settle, reads } = await render([task({})]);
    expect(reads().length).toBe(1);
    fixture.componentRef.setInput('tasks', [task({ status: 'claimed', updatedAt: NOW })]);
    fixture.detectChanges();
    await settle();
    expect(reads().length).toBe(1);
    await settle(900);
    expect(reads().length).toBe(2);
    // The read keeps as many as are shown.
    expect(reads()[1]).toBe(`${BASE}/activity?limit=30`);
  });

  it('says why it could not read', async () => {
    backend.routes.set(`${BASE}/activity`, () => ({
      status: 500,
      body: { error: { code: 'internal', message: 'The audit could not be read.' } },
    }));
    localStorage.setItem('mc_team_activity', '1');
    const { el } = await render();
    expect(text(el.querySelector('[role=alert]'))).toContain('The audit could not be read.');
  });
});
