import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, ParamMap, convertToParamMap, provideRouter } from '@angular/router';
import { BehaviorSubject } from 'rxjs';

import { ApiError } from '../../core/api.service';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import {
  LinksAsk,
  Linked,
  TeamLink,
  TeamRequest,
  asksLeader,
  linkWords,
  linkedOutcome,
  linkedWords,
  linksToConfirm,
} from '../../core/team-links';
import {
  RoleView,
  TeamGoal,
  TeamTask,
  TeamView,
  finishWords,
  finishedWords,
  needLink,
  reviewerWords,
  roleStateWords,
  waitLine,
  waitsForBoard,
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
  permissionMode: 'acceptEdits',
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

const chat: TeamRequest = {
  id: 3,
  byRole: 'lead',
  slot: {
    id: 'chat',
    title: 'Chat',
    description: 'Messages.',
    template: 'module',
    owns: ['src/chat/**'],
  },
  why: 'It is large.',
  createdAt: 5,
};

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
  roles: [role({}), role({ id: 'dev', title: 'Developer', lead: false })],
  counts: {},
  leads: [
    { team: 'tm_pay', label: 'shop-pay' },
    { team: 'tm_art', label: 'shop-art' },
  ],
  teamSlots: [
    {
      id: 'pay',
      title: 'Payments',
      template: 'module',
      owns: ['src/pay/**'],
      templateName: 'Module',
      started: { team: 'tm_pay', label: 'shop-pay' },
    },
    { id: 'map', title: 'Map', template: 'module', mount: 'apps/map', templateName: 'Module' },
  ],
  teamRequests: [chat],
  needs: [
    { kind: 'teamRequest', since: 5, title: 'Chat', detail: 'The lead asks for it.', request: 3 },
    {
      kind: 'teamStopped',
      title: 'Pay',
      detail: 'Task 2 waits.',
      task: 2,
      waitsFor: { team: 'tm_pay', label: 'shop-pay' },
    },
  ],
};

const link: TeamLink = {
  team: shop.id,
  label: 'shop',
  copy: true,
  plans: 'lead',
  owns: ['src/pay/**'],
};
const pay: TeamView = {
  ...shop,
  id: 'tm_pay',
  project: '/Users/me/dev/shop-pay',
  copyOf: shop.project,
  label: 'shop-pay',
  leads: undefined,
  teamSlots: undefined,
  teamRequests: undefined,
  needs: undefined,
  ledBy: link,
};

const task: TeamTask = {
  id: 2,
  title: 'Pay by card',
  goal: 'Pay.',
  team: { id: 'tm_pay', label: 'shop-pay', goal: 1 },
  wait: { kind: 'team', team: 'shop-pay', on: [1] },
  blocked: 'With the shop-pay team: its goal 1.',
  priority: 2,
  status: 'todo',
  escalations: 0,
  createdAt: 2,
  updatedAt: 2,
  createdBy: 'lead',
};

const goal: TeamGoal = {
  id: 1,
  title: 'Pay by card',
  status: 'planning',
  askedAt: 5,
  from: { team: shop.id, label: 'shop', task: 2, code: 'a'.repeat(40) },
  createdBy: 'the shop team',
  createdAt: 1,
  updatedAt: 1,
};

const links: Linked[] = [
  {
    team: 'tm_pay',
    label: 'shop-pay',
    leads: false,
    task: 2,
    goal: 1,
    title: 'Pay by card',
    openTasks: 2,
  },
];
const refusal = { status: 409, body: { error: { code: 'confirm_links', message: 'x', links } } };

describe('teams that work for a team, in words', () => {
  it('says what a team waits for, who reviews and how its work ends', () => {
    expect(waitLine(task)).toBe('With the shop-pay team: its goal 1.');
    expect(waitLine({ ...task, team: { id: 'x', label: 'pay' }, wait: { kind: 'team' } })).toBe(
      'Goes to the pay team next.',
    );
    expect(waitsForBoard(task)).toBe(true);
    const at = { stage: 'leading team', reviewer: 'leading' as const, round: 1 };
    expect(reviewerWords(pay, at)).toBe('the lead of the shop team');
    expect(reviewerWords({ ...pay, ledBy: undefined }, at)).toBe('you');
    expect(finishWords({ finish: 'handOver' })).toContain('hands it to the team it is for');
    const over = { step: 'handOver' as const, commit: 'b'.repeat(40), at: 1, by: 'lead' };
    expect(finishedWords(over)).toBe(
      'Handed over at bbbbbbbbbbbb: the team it is for reviews and merges it.',
    );
    expect(linkWords(link)).toBe('Works for shop, in a copy of its project');
    expect(roleStateWords(role({ state: 'stopped', rests: true }))).toBe('Rests');
    expect(roleStateWords(role({ state: 'stopped' }))).toBe('Stopped');
  });

  it('knows whose answer a goal waits for', () => {
    expect(asksLeader(pay, goal)).toBe(true);
    expect(asksLeader(pay, { ...goal, forUser: true })).toBe(false);
    expect(asksLeader(pay, { ...goal, from: undefined })).toBe(false);
    expect(asksLeader({ ...pay, ledBy: { ...link, plans: 'user' } }, goal)).toBe(false);
    expect(asksLeader({ ...pay, ledBy: { ...link, gone: true } }, goal)).toBe(false);
  });

  it('says what of other teams ends with it', () => {
    const e = new ApiError('x', 409, 'http', 'confirm_links', undefined, undefined, { links });
    expect(linksToConfirm(e)).toEqual(links);
    expect(linksToConfirm(new ApiError('x', 409))).toBeNull();
    expect(linkedWords(links[0])).toBe(
      'The shop-pay team works on it: goal 1 “Pay by card”, with 2 open tasks.',
    );
    const waits = { ...links[0], leads: true, label: 'shop' };
    expect(linkedWords(waits)).toBe('Task 2 “Pay by card” of the shop team waits for it.');
    const idle = { ...links[0], goal: undefined, task: undefined, title: '' };
    expect(linkedWords(idle)).toBe('The shop-pay team works for it.');
    expect(linkedOutcome('remove', [waits])).toContain('they fail');
    expect(linkedOutcome('remove', links)).toContain('a team of its own');
    expect(linkedOutcome('goal', links)).toBe('Those goals are cancelled with it.');
    // Asked once, then done with the answer.
    const ask = new LinksAsk();
    let again = 0;
    expect(ask.asked(new Error('other'), 'stop', () => again++)).toBe(false);
    expect(ask.asked(e, 'stop', () => again++)).toBe(true);
    expect(ask.links()).toEqual(links);
    ask.confirm();
    expect(again).toBe(1);
    expect(ask.links()).toBeNull();
  });

  it('answers each need where it is answered', () => {
    const needs = (shop.needs ?? []).map((n) => needLink({ ...n, team: shop.id, label: 'shop' }));
    expect(needs).toEqual([
      { path: ['/teams', shop.id], query: { teamRequest: 3 } },
      { path: ['/teams', 'tm_pay'], query: {} },
    ]);
  });
});

describe('TeamComponent: the teams beside it', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let at: BehaviorSubject<ParamMap>;
  let teams: Record<string, TeamView>;

  beforeEach(() => {
    backend = new FakeBackend();
    teams = { [shop.id]: shop, [pay.id]: pay };
    at = new BehaviorSubject(convertToParamMap({ id: shop.id }));
    useFakeServer(backend, [
      provideRouter([]),
      {
        provide: ActivatedRoute,
        useValue: {
          snapshot: { paramMap: convertToParamMap({ id: shop.id }) },
          paramMap: at,
          queryParamMap: new BehaviorSubject(convertToParamMap({})),
        },
      },
    ]);
    const module = { id: 'module', name: 'Module', builtin: false, roles: shop.roles };
    const report = { errors: [], warnings: [] };
    backend.routes.set('/team-templates', () => ({
      status: 200,
      body: { templates: [{ ...module, report }] },
    }));
    backend.routes.set('/projects', () => ({ status: 200, body: { projects: [] } }));
    backend.routes.set('/machines', () => ({ status: 200, body: machinesView({}) }));
    backend.routes.set('/teams', () => ({
      status: 200,
      body: { teams: [shop, pay] },
    }));
    for (const id of [shop.id, pay.id]) {
      const of = (what: string, body: () => object) =>
        backend.routes.set(`/teams/${id}${what}`, () => ({ status: 200, body: body() }));
      of('', () => teams[id]);
      of('/tasks', () => ({ tasks: id === shop.id ? [task] : [] }));
      of('/goals', () => ({ goals: id === pay.id ? [goal] : [] }));
      of('/messages', () => ({ messages: [] }));
      of('/decisions', () => ({ decisions: [] }));
    }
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

  it('lists the parts of a leading team, and starts one nobody works on', async () => {
    asDesktop();
    await render();
    // (Its application could not be read: what its own view says.)
    const rows = [...el().querySelectorAll('mc-team-application li')].map((r) => text(r));
    expect(rows[0]).toContain('shop leads');
    expect(rows[1]).toContain('Payments shop-pay');
    expect(rows[1]).toContain('src/pay/**');
    expect(rows[2]).toContain('Another part shop-art');
    expect(rows[3]).toContain('Map not started');
    expect(rows[3]).toContain('apps/map, a repository of its own');
    await click('mc-team-application [name="start-slot"]');
    const sheet = el().querySelector('mc-start-team-sheet') as HTMLElement;
    const led = sheet.querySelector('select[name="led-by"]') as HTMLSelectElement;
    expect(text(led.selectedOptions[0])).toBe('shop — /Users/me/dev/shop');
    // It has a repository of its own: no copy is offered for it.
    expect((sheet.querySelector('input[value="folder"]') as HTMLInputElement).checked).toBe(true);
    expect((sheet.querySelector('input[name="mount"]') as HTMLInputElement).value).toBe('apps/map');
    const template = sheet.querySelector('select[name="template"]') as HTMLSelectElement;
    expect(text(template.selectedOptions[0])).toBe('Module');
  });

  it('shows the team the lead asks for: started from its sheet, or declined', async () => {
    asDesktop();
    await render();
    const need = [...el().querySelectorAll('.need')].map((n) => text(n));
    expect(need[0]).toContain('Team asked for');
    expect(need[1]).toContain('Open that team');
    await click('.need[data-kind="teamRequest"] [name="answer"]');
    const sheet = () => el().querySelector('mc-team-request-sheet') as HTMLElement;
    expect(text(sheet())).toContain('It is large.');
    expect(text(sheet())).toContain('It starts from the template Module.');
    expect(text(sheet())).toContain('It would own src/chat/**.');
    await click('mc-team-request-sheet [name="start"]');
    const start = el().querySelector('mc-start-link') as HTMLElement;
    expect(text(start)).toContain('Chat — It is large.');
    expect((start.querySelector('[name="owns"]') as HTMLTextAreaElement).value).toBe('src/chat/**');
    await click('mc-start-team-sheet button[type="button"].btn:not(.primary):last-of-type');

    backend.routes.set(`/teams/${shop.id}/team-requests/3`, () => ({
      status: 200,
      body: { ...shop, teamRequests: undefined, needs: undefined },
    }));
    await click('.need[data-kind="teamRequest"] [name="answer"]');
    const why = sheet().querySelector('textarea') as HTMLTextAreaElement;
    why.value = 'Not now.';
    why.dispatchEvent(new Event('input'));
    await settle();
    await click('mc-team-request-sheet [name="decline"]');
    expect(backend.bodyOf(`POST /teams/${shop.id}/team-requests/3`)).toEqual({
      allow: false,
      reason: 'Not now.',
    });
    expect(el().querySelectorAll('.need').length).toBe(0);
  });

  it('shows a task another team does, and asks before it is taken back', async () => {
    await render(true);
    const card = el().querySelector('.task') as HTMLElement;
    expect(text(card)).toContain('team shop-pay');
    expect(text(card)).toContain('their goal #1');
    card.click();
    await settle();
    const sheet = el().querySelector('mc-task-sheet') as HTMLElement;
    const there = sheet.querySelector('.for-team a') as HTMLAnchorElement;
    expect(text(there)).toBe('its goal #1 there');
    expect(there.getAttribute('href')).toBe('/teams/tm_pay?goal=1');
    expect(text(sheet)).toContain('With the shop-pay team: its goal 1.');
    // No role to give it to, and no "Unblock".
    expect(sheet.querySelector('.grid select + select')).toBeNull();
    expect(text(sheet)).not.toContain('Unblock');
    // A note would reach no session of this team's.
    expect(sheet.querySelector('[name="note"]')).toBeNull();
    const bodies: unknown[] = [];
    backend.routes.set(`/teams/${shop.id}/tasks/2`, (_m, body) => {
      bodies.push(body);
      const sure = (body as { confirmLinks?: boolean }).confirmLinks;
      return sure ? { status: 200, body: { ...task, status: 'cancelled' } } : refusal;
    });
    await click('mc-task-sheet .btn.danger');
    const ask = () => sheet.querySelector('mc-links-ask') as HTMLElement;
    expect(text(ask())).toContain('Another team works on this task');
    expect(text(ask())).toContain('That goal is cancelled with the task.');
    await click('mc-task-sheet [name="confirm-links"]');
    expect(bodies).toEqual([{ status: 'cancelled' }, { status: 'cancelled', confirmLinks: true }]);
    expect(text(ask())).toBe('');
  });

  it('asks before it stops a team another one is linked to', async () => {
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    const bodies: unknown[] = [];
    backend.routes.set(`/teams/${shop.id}/stop`, (_m, body) => {
      bodies.push(body);
      const sure = (body as { confirmLinks?: boolean }).confirmLinks;
      return sure ? { status: 200, body: { ...shop, stopped: true, needs: undefined } } : refusal;
    });
    await render();
    const stop = [...el().querySelectorAll('button')].find((b) => text(b) === 'Stop the team');
    stop?.click();
    await settle();
    expect(text(el().querySelector('mc-links-ask'))).toContain(
      'They go on with what they have. Until this team runs again',
    );
    await click('mc-links-ask [name="confirm-links"]');
    expect(bodies).toEqual([{}, { confirmLinks: true }]);
    expect(text(el())).toContain('stopped');
  });

  it('goes on to the team it works for, and changes what it owns', async () => {
    await render();
    expect(text(el().querySelector('h1'))).toContain('shop');
    // A link to another team: the same page, another team.
    at.next(convertToParamMap({ id: pay.id }));
    await settle();
    expect(text(el().querySelector('h1'))).toContain('shop-pay');
    expect(text(el())).toContain('a copy of /Users/me/dev/shop');
    const card = el().querySelector('mc-team-links') as HTMLElement;
    expect(text(card)).toContain('Works for shop, in a copy of its project · Open shop');
    expect(text(card)).toContain('Its roles may change only src/pay/**.');

    // Its goal is the shop team's task; its plan is that lead's to approve.
    const lane = el().querySelector('.lane-head') as HTMLElement;
    expect(text(lane)).toContain('Waits for the approval of shop');
    expect(text(lane)).toContain('shop #2');
    (lane.querySelector('.goal-title') as HTMLElement).click();
    await settle();
    const sheet = el().querySelector('mc-goal-sheet') as HTMLElement;
    expect(text(sheet)).toContain('Its plan waits for the lead of shop. You may answer');
    expect(text(sheet)).not.toContain('The lead asks you to approve this plan');
    expect(sheet.querySelector('.from a')?.getAttribute('href')).toBe(`/teams/${shop.id}?task=2`);

    const bodies: unknown[] = [];
    backend.routes.set(`/teams/${pay.id}/link`, (_m, body) => {
      bodies.push(body);
      teams[pay.id] = { ...pay, ledBy: { ...link, plans: 'user', owns: ['src/pay/**', 'docs/'] } };
      return { status: 200, body: teams[pay.id] };
    });
    await click('mc-team-links [name="change-link"]');
    const owns = card.querySelector('textarea') as HTMLTextAreaElement;
    owns.value = 'src/pay/**\n docs/ \n';
    owns.dispatchEvent(new Event('input'));
    (card.querySelector('input[value="user"]') as HTMLInputElement).click();
    await settle();
    await click('mc-team-links [name="save-link"]');
    expect(bodies).toEqual([{ owns: ['src/pay/**', 'docs/'], plans: 'user' }]);
    expect(text(card)).toContain('You approve the plans of its goals');
    expect(card.querySelector('form')).toBeNull();
  });

  it('says where a repository of its own belongs in the whole, and changes it', async () => {
    const own = { ...link, copy: false, owns: undefined };
    teams[pay.id] = { ...pay, copyOf: undefined, ledBy: own };
    await render();
    at.next(convertToParamMap({ id: pay.id }));
    await settle();
    const card = el().querySelector('mc-team-links') as HTMLElement;
    expect(text(card)).toContain('It is not in the checks on the whole application');
    const bodies: unknown[] = [];
    backend.routes.set(`/teams/${pay.id}/link`, (_m, body) => {
      bodies.push(body);
      teams[pay.id] = { ...teams[pay.id], ledBy: { ...own, mount: 'apps/pay' } };
      return { status: 200, body: teams[pay.id] };
    });
    await click('mc-team-links [name="change-link"]');
    const mount = card.querySelector('[name="mount"]') as HTMLInputElement;
    mount.value = ' apps/pay ';
    mount.dispatchEvent(new Event('input'));
    await settle();
    await click('mc-team-links [name="save-link"]');
    expect(bodies).toEqual([{ owns: [], plans: 'lead', mount: 'apps/pay' }]);
    expect(text(card)).toContain('In the whole application it belongs at apps/pay');
  });

  it('says which change to the shared files its team was told of', async () => {
    const shared = { changed: 'd'.repeat(40), files: ['contracts/pay.md'], count: 1, toldAt: 7 };
    backend.routes.set(`/teams/${pay.id}/goals`, () => ({
      status: 200,
      body: { goals: [{ ...goal, from: { ...goal.from, shared } }] },
    }));
    await render();
    at.next(convertToParamMap({ id: pay.id }));
    await settle();
    (el().querySelector('.goal-title') as HTMLElement).click();
    await settle();
    expect(text(el().querySelector('mc-goal-sheet .shared'))).toContain(
      'Told that shared files changed: contracts/pay.md',
    );
  });

  it('says that its work came back, and what for', async () => {
    const asked = { at: 9, text: 'The shop team reviewed it: no refund.' };
    backend.routes.set(`/teams/${pay.id}/goals`, () => ({
      status: 200,
      body: {
        goals: [{ ...goal, status: 'active', askedAt: undefined, from: { ...goal.from, asked } }],
      },
    }));
    await render();
    at.next(convertToParamMap({ id: pay.id }));
    await settle();
    (el().querySelector('.goal-title') as HTMLElement).click();
    await settle();
    const back = [...(el().querySelector('.came-back')?.children ?? [])].map((c) => text(c));
    expect(back).toEqual([
      'It came back: shop asks for changes',
      'The shop team reviewed it: no refund.',
    ]);
  });
});
