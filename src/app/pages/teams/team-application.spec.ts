import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { BehaviorSubject } from 'rxjs';

import {
  AppTask,
  NextMove,
  TeamApplication,
  costWords,
  givenWords,
  moveWords,
  normalizeApplication,
  sessionsWords,
  sharedWords,
} from '../../core/application';
import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { goLive } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import {
  RoleView,
  TeamMessage,
  TeamView,
  messageAuthor,
  messageRecipient,
  partWords,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { machinesView } from '../machines/machines.testing';
import { TeamComponent } from './team.component';

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'lead',
  title: 'Lead',
  lead: true,
  state: 'idle',
  sessionName: 'shop/lead',
  foreign: false,
  permissionMode: 'default',
  worktree: false,
  paths: [],
  readOnly: false,
  budgetApplied: false,
  autostart: true,
  classes: [],
  queuedTasks: 0,
  guardDenials: 0,
  ...over,
});

const shop: TeamView = {
  id: 'tm_0123456789ab',
  project: '/Users/me/dev/shop',
  label: 'shop',
  templateId: 'app',
  templateName: 'App',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: [role({})],
  counts: {},
  leads: [
    { team: 'tm_pay', label: 'shop-pay' },
    { team: 'tm_map', label: 'map' },
  ],
  teamSlots: [
    {
      id: 'pay',
      title: 'Payments',
      template: 'module',
      owns: ['src/pay/**'],
      started: { team: 'tm_pay', label: 'shop-pay' },
    },
    { id: 'chat', title: 'Chat', template: 'module', description: 'Messages.' },
  ],
  needs: [{ kind: 'finalReview', since: 9, title: 'Checkout', detail: 'Read it.', goal: 1 }],
};

const cost = (usd: number) => ({ withUsage: usd ? 2 : 0, costUsd: usd });
const raw = {
  lead: shop.id,
  teams: [
    {
      id: shop.id,
      label: 'shop',
      project: shop.project,
      templateName: 'App',
      stopped: false,
      sessions: { roles: 2, running: 0, idle: 1, waiting: 0 },
      goals: [
        {
          id: 1,
          title: 'Checkout',
          status: 'active',
          done: 1,
          tasks: 4,
          next: { who: 'user', kind: 'review', since: 9 },
          more: 2,
        },
      ],
      goalsDone: 0,
      cost: cost(1),
    },
    {
      id: 'tm_pay',
      label: 'shop-pay',
      project: '/Users/me/dev/shop-pay',
      templateName: 'Module',
      ledBy: { team: shop.id, label: 'shop', copy: true, plans: 'lead', owns: ['src/pay/**'] },
      stopped: false,
      sessions: { roles: 3, running: 2, idle: 1, waiting: 1 },
      goals: [
        {
          id: 3,
          title: 'Refunds',
          status: 'planning',
          task: 7,
          done: 0,
          tasks: 0,
          next: { who: 'team', kind: 'approve', team: shop.id, since: 5 },
          shared: { changed: 'a'.repeat(40), files: ['contracts/pay.md'], count: 1, toldAt: 5 },
        },
      ],
      goalsDone: 2,
      tasks: [
        { id: 7, title: 'Refunds', status: 'todo', theirGoal: 3, wait: 'team' },
        {
          id: 9,
          title: 'Invoices',
          status: 'todo',
          wait: 'merge',
          after: [{ task: 8, title: 'The basket', role: 'dev', roleTitle: 'Developer' }],
        },
      ],
      cost: cost(4),
    },
    {
      id: 'tm_map',
      label: 'map',
      project: '/Users/me/dev/map',
      templateName: 'Module',
      ledBy: { team: shop.id, label: 'shop', copy: false, plans: 'lead', mount: 'apps/map' },
      stopped: true,
      sessions: { roles: 1, running: 0, idle: 0, waiting: 0 },
      cost: cost(0),
    },
  ],
  needs: [
    {
      kind: 'plan',
      since: 3,
      title: 'Tiles',
      detail: 'Approve it.',
      goal: 4,
      team: 'tm_map',
      label: 'map',
    },
    { ...shop.needs?.[0], team: shop.id, label: 'shop' },
  ],
  total: cost(5),
  pending: 0,
  estimateNote: 'Estimates.',
};
const app = normalizeApplication(raw);

describe('an application, in words', () => {
  const next = (m: Partial<NextMove>): string =>
    moveWords({ who: 'lead', kind: 'plan', since: 1, ...m }, app);

  it('says whose move a goal waits for, whatever it is', () => {
    expect(next({})).toBe('Its lead writes the plan.');
    expect(next({ who: 'user', kind: 'approve' })).toBe('Its plan waits for your approval.');
    expect(next({ who: 'team', kind: 'approve', team: shop.id })).toBe(
      'Its plan waits for the lead of shop.',
    );
    expect(next({ kind: 'approve', task: 7 })).toBe(
      'Its lead reads the plan of the team that does #7.',
    );
    expect(next({ who: 'user', kind: 'answer' })).toBe('A question waits for your answer.');
    expect(next({ kind: 'answer', task: 4 })).toBe('Its lead answers a question on #4.');
    expect(next({ kind: 'tasks' })).toBe('Its lead writes the tasks it needs.');
    expect(next({ kind: 'fix' })).toBe('Its lead writes the fixes that were asked for.');
    expect(next({ who: 'role', kind: 'work', role: 'dev', roleTitle: 'Developer', task: 4 })).toBe(
      'Developer works on #4.',
    );
    expect(next({ who: 'team', kind: 'work', team: 'tm_pay', task: 7 })).toBe(
      'shop-pay works on #7.',
    );
    expect(next({ who: 'motherClaude', kind: 'handOut', task: 5 })).toBe('#5 is handed out next.');
    expect(next({ who: 'motherClaude', kind: 'checks' })).toBe('Mother Claude runs its checks.');
    expect(next({ who: 'user', kind: 'review' })).toBe('It waits for your verdict.');
    expect(next({ who: 'team', kind: 'review', team: shop.id })).toBe(
      'The last verdict is up to the lead of shop.',
    );
    expect(next({ kind: 'merge', task: 8 })).toBe('Its lead merges #8.');
    expect(next({ kind: 'finish' })).toBe('Its lead finishes it.');
    expect(next({ kind: 'proposal', task: 6 })).toBe('Its lead decides on a proposed task, #6.');
    expect(next({ kind: 'unblock' })).toBe('Its lead clears what holds it up.');
    // A kind this build does not know says nothing rather than something wrong.
    expect(next({ kind: 'other' as NextMove['kind'] })).toBe('');
  });

  it('says what a task for a team waits for, and who does that', () => {
    const task = (over: Partial<AppTask>): string =>
      givenWords({ id: 9, title: 'Invoices', status: 'todo', ...over });
    const after = [
      { task: 8, title: 'The basket', role: 'dev', roleTitle: 'Developer' },
      { task: 7, title: 'Refunds', team: { team: 'tm_pay', label: 'shop-pay' } },
    ];
    expect(task({ wait: 'deps', after })).toBe(
      '#9 Invoices: once #8 The basket (Developer), #7 Refunds (shop-pay) is done.',
    );
    expect(task({ wait: 'merge', after: [after[0]] })).toBe(
      '#9 Invoices: once #8 The basket (Developer) is merged.',
    );
    const plan = [{ goal: 2, title: 'Checkout' }];
    expect(task({ wait: 'goal', after: plan })).toBe(
      '#9 Invoices: once the plan of goal 2 “Checkout” is approved.',
    );
    expect(task({ wait: 'team', theirGoal: 3 })).toBe('');
    expect(task({ wait: 'team' })).toBe('#9 Invoices: goes to it next.');
    expect(task({ status: 'review' })).toContain('handed over');
    expect(task({ wait: 'newer' })).toBe('#9 Invoices: waits.');
  });

  it('counts who is at work and what it cost', () => {
    expect(sessionsWords(app.teams[1].sessions)).toBe('2 of 3 at work, 1 waiting for a place');
    expect(sessionsWords(app.teams[0].sessions)).toBe('nobody at work');
    expect(costWords(app.total)).toBe('about $5.00');
    expect(costWords(app.teams[2].cost)).toBe('');
    const files = ['a.md', 'b.md', 'c.md'];
    expect(sharedWords({ changed: 'x', files, count: 5 })).toBe(
      'Told that shared files changed: a.md, b.md and 3 more',
    );
    // Whatever an answer lacks, its lists are there.
    const empty: TeamApplication = normalizeApplication({ teams: [{ id: 'x' }] });
    expect(empty.teams[0].goals).toEqual([]);
    expect(empty.needs).toEqual([]);
    expect(normalizeApplication(null).teams).toEqual([]);
  });

  it('names another team’s lead in a thread, and the parts a run was made of', () => {
    const m: TeamMessage = {
      id: 1,
      at: 1,
      from: 'shop-pay/lead',
      fromTeam: { team: 'tm_pay', label: 'shop-pay' },
      to: 'lead',
      text: 'Hi.',
    };
    expect([messageAuthor(shop, m), messageRecipient(shop, m)]).toEqual([
      'The lead of shop-pay',
      'Lead',
    ]);
    const back = { ...m, from: 'lead', fromTeam: undefined, to: 'map/lead' };
    expect(messageRecipient(shop, { ...back, toTeam: { team: 'tm_map', label: 'map' } })).toBe(
      'the lead of map',
    );
    const commit = 'a1b2c3d4e5f6'.padEnd(40, '0');
    expect(partWords({ team: 'shop', commit, accepted: true })).toBe(
      'shop: its own code (a1b2c3d4e5f6)',
    );
    expect(partWords({ mount: 'apps/map', team: 'map', commit, accepted: true })).toBe(
      'apps/map: map, the version accepted (a1b2c3d4e5f6)',
    );
    expect(partWords({ mount: 'apps/map', team: 'map', commit })).toContain('before its work');
    expect(partWords({ mount: 'apps/chat', team: 'Chat' })).toBe(
      'apps/chat: not in it, as nobody started Chat',
    );
  });
});

describe('TeamComponent: the application it leads', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let answer: object;

  beforeEach(() => {
    backend = new FakeBackend();
    answer = raw;
    useFakeServer(backend, [
      provideRouter([]),
      {
        provide: ActivatedRoute,
        useValue: {
          snapshot: { paramMap: convertToParamMap({ id: shop.id }) },
          paramMap: new BehaviorSubject(convertToParamMap({ id: shop.id })),
          queryParamMap: new BehaviorSubject(convertToParamMap({})),
        },
      },
    ]);
    const of = (what: string, body: () => object) =>
      backend.routes.set(`/teams/${shop.id}${what}`, () => ({ status: 200, body: body() }));
    of('', () => shop);
    of('/tasks', () => ({ tasks: [] }));
    of('/goals', () => ({ goals: [] }));
    of('/messages', () => ({ messages: [] }));
    of('/decisions', () => ({ decisions: [] }));
    of('/application', () => answer);
    backend.routes.set('/machines', () => ({ status: 200, body: machinesView({}) }));
  });

  afterEach(() => {
    fixture?.destroy();
    vi.restoreAllMocks();
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const el = () => fixture.nativeElement as HTMLElement;
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async (phone = false) => {
    TestBed.inject(ViewportService).phone.set(phone);
    fixture = TestBed.createComponent(TeamComponent);
    await settle();
  };
  const click = async (selector: string) => {
    const b = el().querySelector(selector) as HTMLElement;
    expect(b, selector).not.toBeNull();
    b.click();
    await settle();
  };
  const card = (id: string) => el().querySelector(`mc-team-application [data-team="${id}"]`);

  it('shows every team, whose move its goals wait for, and what comes next', async () => {
    await render(true);
    const section = el().querySelector('mc-team-application') as HTMLElement;
    expect(text(section)).toContain(
      '3 teams · 2 of 6 at work, 1 waiting for a place · about $5.00',
    );
    const mine = card(shop.id);
    expect(text(mine)).toContain('Checkout 1 of 4 tasks done It waits for your verdict.');
    expect(mine?.querySelector('.move.you')).not.toBeNull();
    expect(text(mine)).toContain('(and 2 more)');
    const pay = card('tm_pay');
    expect(text(pay)).toContain('Payments shop-pay');
    expect(text(pay)).toContain('Its plan waits for the lead of shop.');
    expect(text(pay)).toContain('Told that shared files changed: contracts/pay.md');
    expect(text(pay)).toContain('#9 Invoices: once #8 The basket (Developer) is merged.');
    expect(text(pay?.querySelector('[data-next]'))).not.toContain('#7');
    expect(pay?.querySelector('.goal a')?.getAttribute('href')).toBe('/teams/tm_pay?goal=3');
    const map = card('tm_map');
    expect(text(map)).toContain('stopped');
    expect(text(map)).toContain('apps/map, a repository of its own');
    expect(text(map)).toContain('It has nothing to do now.');
    expect(text(el().querySelector('[data-slot="chat"]'))).toContain('Chat not started');
    // Nothing of it is wider than a phone.
    section.style.width = '360px';
    expect(section.scrollWidth).toBeLessThanOrEqual(361);
  });

  it('lists what any of its teams needs from you, each answered where it is', async () => {
    await render();
    const needs = [...el().querySelectorAll('.need')];
    expect(needs.map((n) => n.getAttribute('data-kind'))).toEqual(['plan', 'finalReview']);
    expect(text(needs[0])).toContain('map');
    const there = needs[0].querySelector('[name="answer"]') as HTMLAnchorElement;
    expect(there.getAttribute('href')).toBe('/teams/tm_map?goal=4');
    // Its own is answered here, and names no team.
    expect(needs[1].querySelector('.team')).toBeNull();
    expect(needs[1].querySelector('button[name="answer"]')).not.toBeNull();
  });

  it('pauses them all once you saw what runs, and lets them go on', async () => {
    const bodies: unknown[] = [];
    const preview = { session: 's', name: 'x', can: true, confirm: true, moment: 'afterStep' };
    const roles = [{ role: 'lead', title: 'Lead', team: 'tm_pay', label: 'shop-pay', preview }];
    const held = {
      ...raw,
      teams: raw.teams.map((t) => (t.stopped ? t : { ...t, paused: { since: 1, whole: true } })),
    };
    backend.routes.set(`/teams/${shop.id}/application/pause`, (_m, body) => {
      bodies.push(body);
      const sure = (body as { confirmed?: boolean }).confirmed;
      return sure
        ? { status: 200, body: held }
        : { status: 409, body: { error: { code: 'confirm_pause', message: 'x', roles } } };
    });
    backend.routes.set(`/teams/${shop.id}/application/unpause`, () => ({ status: 200, body: raw }));
    await render();
    await click('[name="pause-all"]');
    const sheet = el().querySelector('mc-team-application mc-team-pause-sheet') as HTMLElement;
    expect(text(sheet)).toContain('Pause the whole application?');
    expect(text(sheet.querySelector('.ask'))).toContain('shop-pay · Lead');
    (sheet.querySelector('[data-act="after-step"]') as HTMLElement).click();
    await settle();
    expect(bodies).toEqual([{}, { now: false, confirmed: true }]);
    expect(text(card('tm_pay'))).toContain('paused');
    expect(el().querySelector('[name="pause-all"]')).toBeNull();
    await click('[name="go-on-all"]');
    expect(text(card('tm_pay'))).not.toContain('paused');
  });

  it('stops them all only when you are sure', async () => {
    const sure = vi.spyOn(window, 'confirm').mockReturnValue(false);
    const stopped = { ...raw, teams: raw.teams.map((t) => ({ ...t, stopped: true })) };
    backend.routes.set(`/teams/${shop.id}/application/stop`, () => ({
      status: 200,
      body: stopped,
    }));
    await render();
    await click('[name="stop-all"]');
    expect(backend.calls).not.toContain(`POST /teams/${shop.id}/application/stop`);
    sure.mockReturnValue(true);
    await click('[name="stop-all"]');
    expect(text(card('tm_pay'))).toContain('stopped');
    expect(el().querySelector('[name="stop-all"]')).toBeNull();
  });

  it('is read again when one of its teams changes, and not for another', async () => {
    const socket = await goLive(backend);
    await render();
    const reads = () =>
      backend.calls.filter((c) => c === `GET /teams/${shop.id}/application`).length;
    const before = reads();
    socket.frame({ t: 'teams', team: { ...shop, id: 'tm_blog' } });
    await new Promise((r) => setTimeout(r, 400));
    expect(reads()).toBe(before);
    socket.frame({ t: 'teams', team: { ...shop, id: 'tm_pay' } });
    socket.frame({ t: 'teams', teamId: 'tm_map' });
    answer = { ...raw, teams: raw.teams.map((t) => ({ ...t, stopped: true })) };
    await new Promise((r) => setTimeout(r, 400));
    await settle();
    expect(reads()).toBe(before + 1);
    expect(text(card('tm_pay'))).toContain('stopped');
  });
});
