import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, ParamMap, convertToParamMap, provideRouter } from '@angular/router';
import { BehaviorSubject, of } from 'rxjs';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { goLive, remoteSession } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import {
  Decision,
  RoleRequest,
  RoleView,
  Ruling,
  TeamGoal,
  TeamMessage,
  TeamTask,
  TeamTemplate,
  TeamView,
  VerdictDraft,
  WorkDiff,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { TeamComponent } from './team.component';

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'frontend',
  title: 'Frontend',
  lead: false,
  state: 'idle',
  sessionName: 'shop/frontend',
  foreign: false,
  permissionMode: 'acceptEdits',
  worktree: true,
  worktreePath: '/w/shop/.claude/worktrees/frontend',
  paths: ['src/app/**'],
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
  roles: [
    role({
      id: 'lead',
      title: 'Lead',
      lead: true,
      sessionId: 'b2c3d4e5-0000-4000-8000-00000000a001',
      sessionName: 'shop/lead',
      worktree: false,
      model: 'opus',
      effort: 'high',
    }),
    role({
      id: 'frontend',
      state: 'running',
      sessionId: 'b2c3d4e5-0000-4000-8000-00000000a002',
      currentTask: 3,
      guardDenials: 2,
      budgetUsd: 5,
    }),
    role({
      id: 'backend',
      title: 'Backend',
      state: 'waiting',
      sessionName: 'shop/backend',
      waitReasons: ['3 role sessions run already (the limit is 3)'],
      waitingSince: Date.now() - 60_000,
    }),
  ],
  counts: { todo: 1, in_progress: 1, review: 1 },
};

const task = (id: number, status: TeamTask['status'], over: Partial<TeamTask> = {}): TeamTask => ({
  id,
  title: `Task ${id}`,
  goal: 'Do it',
  role: 'frontend',
  priority: 2,
  status,
  escalations: 0,
  createdAt: id,
  updatedAt: id,
  createdBy: 'lead',
  ...over,
});

const goal = (id: number, over: Partial<TeamGoal> = {}): TeamGoal => ({
  id,
  title: `Goal ${id}`,
  status: 'active',
  createdBy: 'lead',
  createdAt: id,
  updatedAt: id,
  ...over,
});

const said = (
  id: number,
  from: string,
  to: string,
  text: string,
  over: Partial<TeamMessage> = {},
): TeamMessage => ({ id, at: Date.now() - (10 - id) * 60_000, from, to, text, ...over });

describe('TeamComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let tasks: TeamTask[];
  let goals: TeamGoal[];
  let decisions: Decision[];
  /** The page's address's query (`?goal=2`, …). */
  let query: BehaviorSubject<ParamMap>;

  beforeEach(() => {
    backend = new FakeBackend();
    goals = [];
    decisions = [];
    query = new BehaviorSubject(convertToParamMap({}));
    tasks = [
      task(1, 'todo', { role: 'backend', priority: 1 }),
      task(2, 'review', { result: { summary: 'Form done', branch: 'worktree-frontend' } }),
      task(3, 'in_progress', {
        claimedBy: 'b2c3d4e5-0000-4000-8000-00000000a002',
        blocked: 'Which API?',
      }),
    ];
    useFakeServer(backend, [
      provideRouter([]),
      {
        provide: ActivatedRoute,
        useValue: {
          snapshot: { paramMap: convertToParamMap({ id: team.id }) },
          paramMap: of(convertToParamMap({ id: team.id })),
          queryParamMap: query,
        },
      },
    ]);
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: team }));
    backend.routes.set(`/teams/${team.id}/tasks`, () => ({ status: 200, body: { tasks } }));
    backend.routes.set(`/teams/${team.id}/messages`, () => ({
      status: 200,
      body: { messages: [] },
    }));
    backend.routes.set(`/teams/${team.id}/goals`, () => ({ status: 200, body: { goals } }));
    backend.routes.set(`/teams/${team.id}/decisions`, () => ({
      status: 200,
      body: { decisions },
    }));
    backend.routes.set(`/teams/${team.id}/tasks/2`, (method, body) => ({
      status: 200,
      body: { ...tasks[1], ...(body as object), ...(method === 'PATCH' ? {} : {}) },
    }));
  });

  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const render = async (phone = false) => {
    TestBed.inject(ViewportService).phone.set(phone);
    fixture = TestBed.createComponent(TeamComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };

  it('shows each role with its state, session, model and why it waits', async () => {
    const el = await render();
    const roles = [...el.querySelectorAll('.role')].map((r) => r.textContent ?? '');
    expect(roles[0]).toContain('lead');
    expect(roles[0]).toContain('opus @ high');
    expect(roles[1]).toContain('Running');
    expect(roles[1]).toContain('On task #3');
    expect(roles[1]).toContain('2 guard denials');
    expect(roles[1]).toContain('$5 (plan)');
    expect(roles[2]).toContain('Waiting');
    const reasons = el.querySelectorAll('.role')[2].querySelector('.reasons');
    expect(reasons?.textContent).toContain('3 role sessions run already (the limit is 3)');
    const badge = el.querySelectorAll('.role')[2].querySelector('.badge.warn') as HTMLElement;
    expect(badge.title).toBe('Waiting: 3 role sessions run already (the limit is 3)');
    const link = el.querySelector('.role a.mono') as HTMLAnchorElement;
    expect(link.getAttribute('href')).toBe('/session/b2c3d4e5-0000-4000-8000-00000000a001');
    // A waiting role can be started by hand; a running one stopped.
    expect(roles[2]).toContain('Start');
    expect(roles[1]).toContain('Stop');
  });

  it('lists the sessions it may ask, and names others while it runs', async () => {
    const named = { ...team, sources: [{ session: 's-shop', name: 'Shop', projectName: 'shop' }] };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: named }));
    backend.routes.set(`/teams/${team.id}/sources`, () => ({
      status: 200,
      body: { ...team, sources: [] },
    }));
    const el = await render();
    const line = () => el.querySelector('mc-team-sources') as HTMLElement;
    const link = line().querySelector('a.src') as HTMLAnchorElement;
    expect(link.textContent).toContain('Shop');
    expect(link.getAttribute('href')).toBe('/session/s-shop');
    (line().querySelector('button[name="change-sources"]') as HTMLButtonElement).click();
    fixture.detectChanges();
    (line().querySelector('.one button') as HTMLButtonElement).click();
    fixture.detectChanges();
    (line().querySelector('button[name="save-sources"]') as HTMLButtonElement).click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf(`PUT /teams/${team.id}/sources`)).toEqual({ sources: [] });
    expect(line().querySelector('a.src')).toBeNull();
    expect(line().textContent).toContain('no session of yours without asking you');
  });

  it('says where each role runs and why, and spreads the ones that have not started', async () => {
    const why = 'DESKTOP-PC has the most room now (12 more fit there, 2 here)';
    const spread = {
      ...team,
      spread: true,
      roles: [
        team.roles[0],
        role({
          id: 'frontend',
          title: 'Frontend',
          machine: { spec: '', id: 'm-desktop', name: 'DESKTOP-PC', unreachable: false },
          wants: 'any',
          placed: why,
        }),
        role({ id: 'tester', title: 'Tester', sessionId: undefined, wants: 'has:docker' }),
      ],
    };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: spread }));
    backend.routes.set(`/teams/${team.id}/spread`, () => ({ status: 200, body: team }));
    const el = await render();
    const cards = () =>
      [...el.querySelectorAll('.role')].map((r) => (r.textContent ?? '').replace(/\s+/g, ' '));
    expect(cards()[1]).toContain('on DESKTOP-PC');
    expect(cards()[1]).toContain(why);
    expect(cards()[1]).not.toContain('chosen as it starts');
    expect(cards()[2]).toContain('Runs on any computer with Docker, chosen as it starts');
    const line = () => el.querySelector('mc-team-spread') as HTMLElement;
    expect(line().textContent).toContain('where there is room as each first starts');
    (line().querySelector('button[name="spread"]') as HTMLButtonElement).click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf(`PUT /teams/${team.id}/spread`)).toEqual({ spread: false });
    // No other computer is paired here: there is nothing to say any more.
    expect(line().querySelector('button')).toBeNull();
  });

  it('says how careful it is, and changes that while it runs', async () => {
    backend.routes.set(`/teams/${team.id}/quick`, () => ({
      status: 200,
      body: { ...team, quick: true },
    }));
    const el = await render();
    const line = () => el.querySelector('mc-team-quick') as HTMLElement;
    expect(line().textContent).toContain('with its usual care');
    (line().querySelector('button[name="quick"]') as HTMLButtonElement).click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf(`PUT /teams/${team.id}/quick`)).toEqual({ quick: true });
    expect(line().textContent).toContain('for a first version soon');
    expect(line().querySelector('button')?.textContent).toContain('Its usual care again');
  });

  it('says which roles ChatGPT runs, which have no permission mode', async () => {
    const both = {
      ...team,
      roles: [
        team.roles[0],
        role({
          id: 'writer',
          title: 'Writer',
          assistant: 'chatgpt',
          model: 'gpt-6.3-astra',
          permissionMode: 'default',
        }),
      ],
    };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: both }));
    const el = await render();
    const cards = [...el.querySelectorAll('.role')];
    expect(cards[0].querySelector('[data-role="chatgpt"]')).toBeNull();
    expect(cards[1].querySelector('[data-role="chatgpt"]')?.textContent).toBe('ChatGPT');
    const facts = cards[1].querySelector('.facts')?.textContent ?? '';
    expect(facts).toContain('gpt-6.3-astra');
    expect(facts).not.toContain('default');
  });

  it('lays the board out in columns on a wide screen, by status on a phone', async () => {
    let el = await render();
    const columns = [...el.querySelectorAll('.column')];
    expect(columns.length).toBe(7);
    expect(columns[0].textContent).toContain('Task 1');
    expect(columns[3].textContent).toContain('Task 2');
    expect(columns[2].textContent).toContain('blocked');
    fixture.destroy();
    el = await render(true);
    expect(el.querySelectorAll('.column').length).toBe(0);
    const pick = el.querySelector('.status-pick select') as HTMLSelectElement;
    expect(pick.options[0].textContent).toContain('To do (1)');
    pick.value = 'review';
    pick.dispatchEvent(new Event('change'));
    fixture.detectChanges();
    expect(el.querySelector('.task')?.textContent).toContain('Task 2');
  });

  it('shows a role that works in a folder of another computer, where its work stays', async () => {
    const folder = 'C:\\work\\api\\.claude\\worktrees\\backend';
    const there = {
      ...team,
      roles: [
        team.roles[0],
        role({
          id: 'backend',
          title: 'Backend',
          sessionName: 'shop/backend',
          worktreePath: folder,
          machine: {
            spec: '',
            id: 'm-desktop',
            name: 'DESKTOP-PC',
            folder,
            inPlace: true,
            unreachable: false,
          },
        }),
      ],
    };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: there }));
    tasks = [
      task(4, 'review', {
        role: 'backend',
        result: { summary: 'Endpoint added' },
        remote: {
          machine: 'm-desktop',
          machineName: 'DESKTOP-PC',
          inPlace: true,
          folder,
          branch: 'worktree-backend',
          tip: '0123456789abcdef0123456789abcdef01234567',
          commits: 0,
          files: 0,
          uncommitted: true,
          note: '1 path there is not committed.',
          at: 1,
        },
      }),
    ];
    const el = await render(true);
    const card = el.querySelectorAll('.role')[1].textContent ?? '';
    expect(card).toContain('on DESKTOP-PC');
    expect(card).toContain(`works in ${folder} there`);
    expect(card).not.toContain('its work:');
    const pick = el.querySelector('.status-pick select') as HTMLSelectElement;
    pick.value = 'review';
    pick.dispatchEvent(new Event('change'));
    fixture.detectChanges();
    (el.querySelector('.task') as HTMLButtonElement).click();
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const sheet = (el.querySelector('mc-task-sheet') as HTMLElement).textContent ?? '';
    expect(sheet).toContain('Done on DESKTOP-PC');
    expect(sheet).toContain('its work stays there');
    expect(sheet).toContain(folder);
    expect(sheet).toContain('branch worktree-backend at 0123456789ab');
    expect(sheet).toContain('1 path there is not committed.');
    // Nothing came here: no commits or files to count.
    expect(sheet).not.toContain('commits');
  });

  it("lists the team's folders, and where each role works", async () => {
    const across: TeamView = {
      ...team,
      folders: [
        { id: 'api', title: 'The API', optional: false, path: '/w/api' },
        {
          id: 'site',
          title: 'Website',
          optional: false,
          path: 'D:\\web\\site',
          machine: 'm-desktop',
          machineName: 'DESKTOP-PC',
        },
        { id: 'docs', title: 'Documentation', optional: true },
      ],
      roles: [
        team.roles[0],
        role({ id: 'backend', title: 'Backend', folder: 'api', state: 'notStarted' }),
        role({
          id: 'writer',
          title: 'Writer',
          folder: 'docs',
          state: 'notStarted',
          noFolder: 'The Writer role is not part of this team.',
        }),
      ],
    };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: across }));
    const el = await render();
    const folders = [...el.querySelectorAll('.folders li')].map((li) =>
      [...li.querySelectorAll('span')].map((span) => span.textContent?.trim()).join(' '),
    );
    expect(folders).toEqual([
      'Home folder /w/shop',
      'The API /w/api',
      'Website D:\\web\\site on DESKTOP-PC',
      'Documentation not set',
    ]);
    const cards = [...el.querySelectorAll('.role')];
    expect(cards[1].textContent).toContain('works in The API');
    expect(cards[1].textContent).toContain('/w/api');
    expect(cards[1].textContent).toContain('Start');
    // Its folder was left out: it says so, and can be neither started nor taken.
    expect(cards[2].textContent).toContain(
      'Not part of this team: Documentation was not set when it started.',
    );
    expect(cards[2].querySelector('.actions')).toBeNull();
  });

  it('gives a role to a running session, asking first about one Mother Claude runs', async () => {
    // QA works in the project folder itself; Backend in a worktree of its own.
    const qa = role({
      id: 'qa',
      title: 'QA',
      state: 'notStarted',
      sessionName: 'shop/qa',
      worktree: false,
      worktreePath: undefined,
    });
    let current: TeamView = { ...team, roles: [...team.roles, qa] };
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: current }));
    const taking = (id: string) => (_method: string, body?: unknown) => {
      const sessionId = (body as { sessionId: string }).sessionId;
      current = {
        ...current,
        roles: current.roles.map((r) =>
          r.id === id ? { ...r, state: 'idle', sessionId, waitReasons: undefined } : r,
        ),
      };
      return { status: 200, body: current };
    };
    backend.routes.set(`/teams/${team.id}/roles/qa/take`, taking('qa'));
    backend.routes.set(`/teams/${team.id}/roles/backend/take`, () => ({
      status: 409,
      body: {
        error: {
          code: 'hooks_inactive',
          message: 'Sessions started elsewhere is not on in that session.',
        },
      },
    }));
    const socket = await goLive(backend);
    socket.frame({
      t: 'sessions',
      full: true,
      seq: 1,
      sessions: [
        remoteSession('term-1', { name: 'terminal', owned: false, cwd: '/w/shop/web' }),
        remoteSession('ours-1', { name: 'spike', cwd: '/w/shop', status: 'idle' }),
        remoteSession('else-1', { name: 'elsewhere', cwd: '/w/other', status: 'idle' }),
      ],
    });
    const el = await render();
    const picker = (i: number) =>
      el.querySelectorAll('.role')[i].querySelector('select.take') as HTMLSelectElement | null;
    const groups = (p: HTMLSelectElement | null) =>
      [...(p?.querySelectorAll('optgroup') ?? [])].map((g) => g.label);
    const names = (p: HTMLSelectElement | null) =>
      [...(p?.querySelectorAll('option') ?? [])].map((o) => o.textContent?.trim());
    const choose = async (p: HTMLSelectElement, id: string) => {
      p.value = id;
      p.dispatchEvent(new Event('change'));
      await flush();
      fixture.detectChanges();
    };

    // A role that runs has nobody to take it; one with a worktree of its
    // own only a session started elsewhere; QA either kind.
    expect(picker(0)).toBeNull();
    expect(picker(1)).toBeNull();
    expect(groups(picker(2))).toEqual(['Started elsewhere']);
    expect(names(picker(2))).toEqual(['Take role…', 'terminal']);
    expect(groups(picker(3))).toEqual(['Started elsewhere', 'Run by Mother Claude']);
    expect(names(picker(3))).toEqual(['Take role…', 'terminal', 'spike']);
    expect(picker(3)?.getAttribute('aria-label')).toBe('Give the QA role to a running session');

    // One Mother Claude runs is restarted as the role's session: asked
    // first, and a "no" sends nothing.
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(false);
    await choose(picker(3) as HTMLSelectElement, 'ours-1');
    expect(ask).toHaveBeenCalledTimes(1);
    expect(String(ask.mock.calls[0][0])).toContain('Give the QA role to spike?');
    expect(String(ask.mock.calls[0][0])).toContain('restarts that session between turns');
    expect(backend.calls).not.toContain(`POST /teams/${team.id}/roles/qa/take`);
    expect(picker(3)?.value).toBe('');

    // One started elsewhere goes on as it runs: no question, and the
    // desktop's refusal is shown as it is.
    ask.mockClear();
    await choose(picker(2) as HTMLSelectElement, 'term-1');
    expect(ask).not.toHaveBeenCalled();
    expect(backend.bodyOf(`POST /teams/${team.id}/roles/backend/take`)).toEqual({
      sessionId: 'term-1',
    });
    expect(el.querySelector('.notice.error')?.textContent).toContain(
      'Sessions started elsewhere is not on in that session.',
    );
    expect(picker(2)?.value).toBe('');

    ask.mockReturnValue(true);
    await choose(picker(3) as HTMLSelectElement, 'ours-1');
    expect(backend.bodyOf(`POST /teams/${team.id}/roles/qa/take`)).toEqual({
      sessionId: 'ours-1',
    });
    // QA runs now, in that session; it can take no other role.
    expect(el.querySelector('.notice.error')).toBeNull();
    expect(picker(3)).toBeNull();
    expect(el.querySelectorAll('.role')[3].textContent).toContain('Idle');
    expect(names(picker(2))).toEqual(['Take role…', 'terminal']);
  });

  describe('the thread', () => {
    const threadOf = (el: HTMLElement) => el.querySelector('mc-team-thread') as HTMLElement;
    const shown = (el: HTMLElement) =>
      [...threadOf(el).querySelectorAll('.message')].map((m) => m.getAttribute('data-message'));
    /** A message's head as it reads: who, for whom, about which task. */
    const heads = (el: HTMLElement) =>
      [...threadOf(el).querySelectorAll('.message .head')].map((h) =>
        [...h.children]
          .filter((c) => c.tagName !== 'MC-TIME')
          .map((c) => c.textContent?.trim())
          .filter(Boolean)
          .join(' '),
      );
    const control = <T extends HTMLElement>(el: HTMLElement, sel: string) =>
      threadOf(el).querySelector(sel) as T;
    const sendButton = (el: HTMLElement) => control<HTMLButtonElement>(el, 'button[type="submit"]');
    const write = async (el: HTMLElement, to: string, text: string, task = '') => {
      const pick = (sel: string, value: string) => {
        const s = control<HTMLSelectElement>(el, sel);
        s.value = value;
        s.dispatchEvent(new Event('change'));
      };
      pick('select[name="to"]', to);
      pick('select[name="task"]', task);
      const box = control<HTMLTextAreaElement>(el, 'textarea');
      box.value = text;
      box.dispatchEvent(new Event('input'));
      fixture.detectChanges();
      await flush();
      fixture.detectChanges();
    };

    it('shows it newest first, and writes to a role about a task', async () => {
      let thread = [
        said(1, 'lead', 'all', 'Plan: the API first, then the form.'),
        said(2, 'frontend', 'backend', 'Which error body?', { task: 3, waiting: ['backend'] }),
        said(3, 'user', 'lead', 'Use Postmark for the emails.', { by: 'desktop' }),
      ];
      backend.routes.set(`/teams/${team.id}/messages`, (method, body) => {
        if (method === 'GET') return { status: 200, body: { messages: thread } };
        const b = body as { to: string; text: string; task?: number };
        const message = said(4, 'user', b.to, b.text, {
          task: b.task,
          by: 'Pixel',
          waiting: ['backend'],
          restricted: true,
        });
        thread = [...thread, message];
        return {
          status: 201,
          body: {
            message,
            delivered: [],
            waiting: [
              {
                role: 'backend',
                why: 'its session is not running: Mother Claude starts it as capacity allows, and it reads this first',
              },
            ],
          },
        };
      });
      const el = await render();
      expect(shown(el)).toEqual(['3', '2', '1']);
      expect(heads(el)).toEqual([
        'You on the desktop app → Lead',
        'Frontend → Backend #3',
        'Lead → every role',
      ]);
      const second = threadOf(el).querySelectorAll('.message')[1];
      expect(second.querySelector('.later')?.textContent?.trim()).toBe('Waits for Backend');
      expect((second.querySelector('.about-task') as HTMLElement).title).toBe('#3 Task 3');

      // To the lead at first; to any role the team runs, or to all of them.
      const to = control<HTMLSelectElement>(el, 'select[name="to"]');
      expect([...to.options].map((o) => o.textContent?.trim())).toEqual([
        'Lead (lead)',
        'Frontend',
        'Backend',
        'Every role',
      ]);
      expect(to.value).toBe('lead');
      // About a task that has not ended, or none.
      const about = control<HTMLSelectElement>(el, 'select[name="task"]');
      expect([...about.options].map((o) => o.textContent?.trim())).toEqual([
        'No task',
        '#1 Task 1',
        '#2 Task 2',
        '#3 Task 3',
      ]);
      expect(sendButton(el).disabled).toBe(true);

      await write(el, 'backend', '  The body is {"error":{"code":"bad_credentials"}}.  ', '3');
      expect(sendButton(el).disabled).toBe(false);
      sendButton(el).click();
      await flush();
      fixture.detectChanges();
      await flush();
      fixture.detectChanges();
      expect(backend.bodyOf(`POST /teams/${team.id}/messages`)).toEqual({
        to: 'backend',
        text: '  The body is {"error":{"code":"bad_credentials"}}.  ',
        task: 3,
      });
      // What became of it, in the server's words; the new message on top.
      const outcome = threadOf(el).querySelector('.outcome')?.textContent ?? '';
      expect(outcome).toContain('Backend gets it later: its session is not running');
      expect(outcome).not.toContain('Delivered');
      expect(shown(el)).toEqual(['4', '3', '2', '1']);
      expect(heads(el)[0]).toBe('You on Pixel → Backend #3');
      expect(control<HTMLTextAreaElement>(el, 'textarea').value).toBe('');
    });

    it('takes the live messages, and opens the task a message is about', async () => {
      const asked = said(2, 'frontend', 'backend', 'Which error body?', {
        task: 3,
        waiting: ['backend'],
      });
      backend.routes.set(`/teams/${team.id}/messages`, () => ({
        status: 200,
        body: { messages: [asked] },
      }));
      const socket = await goLive(backend);
      const el = await render();
      expect(threadOf(el).textContent).toContain('Waits for Backend');
      // It reached the backend, which answered; another team's is not here.
      socket.frame({ t: 'teams', teamId: team.id, message: { ...asked, waiting: undefined } });
      socket.frame({
        t: 'teams',
        teamId: team.id,
        message: said(3, 'backend', 'frontend', '401, with an error body.', { task: 3 }),
      });
      socket.frame({ t: 'teams', teamId: 'tm_other', message: said(9, 'lead', 'all', 'Hi') });
      await flush();
      fixture.detectChanges();
      expect(shown(el)).toEqual(['3', '2']);
      expect(threadOf(el).textContent).not.toContain('Waits for');

      (threadOf(el).querySelector('.about-task') as HTMLButtonElement).click();
      fixture.detectChanges();
      await flush();
      fixture.detectChanges();
      const sheet = el.querySelector('mc-task-sheet') as HTMLElement;
      expect(sheet.textContent).toContain('Task 3');
      const about = [...sheet.querySelectorAll('.message')].map((m) => [
        m.querySelector('strong')?.textContent,
        m.querySelector('.text')?.textContent,
      ]);
      expect(about).toEqual([
        ['Frontend', 'Which error body?'],
        ['Backend', '401, with an error body.'],
      ]);
    });

    it('writes to a role without permission prompts only with the dangerous right', async () => {
      const unprompted: TeamView = {
        ...team,
        roles: team.roles.map((r) =>
          r.id === 'frontend' ? { ...r, permissionMode: 'bypassPermissions' } : r,
        ),
      };
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: unprompted }));
      backend.routes.set(`/teams/${team.id}/messages`, (method) =>
        method === 'GET'
          ? { status: 200, body: { messages: [] } }
          : {
              status: 422,
              body: {
                error: {
                  code: 'invalid_message',
                  message: 'The Frontend role runs on an older Mother Claude.',
                },
              },
            },
      );
      const el = await render();
      expect(threadOf(el).querySelector('.empty')?.textContent).toContain('Nothing yet.');
      const note = () => threadOf(el).querySelector('.warn-line')?.textContent?.trim() ?? '';

      // A phone without the right: not to that role…
      await write(el, 'frontend', 'Hello');
      expect(note()).toContain('The Frontend role runs without permission prompts');
      expect(sendButton(el).disabled).toBe(true);
      // …and to every role, the others only.
      await write(el, 'all', 'Hello');
      expect(note()).toContain('Not sent to Frontend:');
      expect(sendButton(el).disabled).toBe(false);

      // The desktop may; Enter sends (Shift+Enter is a new line), and a
      // refusal is shown, the text kept.
      asDesktop();
      await write(el, 'frontend', 'Hello');
      expect(note()).toBe('');
      const box = control<HTMLTextAreaElement>(el, 'textarea');
      box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', shiftKey: true }));
      await flush();
      expect(backend.calls).not.toContain(`POST /teams/${team.id}/messages`);
      box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
      await flush();
      fixture.detectChanges();
      expect(backend.bodyOf(`POST /teams/${team.id}/messages`)).toEqual({
        to: 'frontend',
        text: 'Hello',
      });
      expect(threadOf(el).querySelector('.notice.error')?.textContent).toContain(
        'The Frontend role runs on an older Mother Claude.',
      );
      expect(box.value).toBe('Hello');
    });

    it('says so when it cannot be read, and shows the team all the same', async () => {
      backend.routes.set(`/teams/${team.id}/messages`, () => ({
        status: 500,
        body: { error: { code: 'internal', message: 'The thread file is unreadable.' } },
      }));
      const el = await render();
      const alert = threadOf(el).querySelector('.notice.error')?.textContent ?? '';
      expect(alert).toContain('The thread could not be read:');
      expect(alert).toContain('The thread file is unreadable.');
      expect(threadOf(el).querySelector('.empty')).toBeNull();
      expect(el.querySelectorAll('.role').length).toBe(3);
      expect(el.querySelectorAll('.column').length).toBe(7);
    });

    it("keeps a stopped team's composer shut", async () => {
      backend.routes.set(`/teams/${team.id}`, () => ({
        status: 200,
        body: { ...team, stopped: true },
      }));
      const el = await render();
      const box = control<HTMLTextAreaElement>(el, 'textarea');
      expect(box.disabled).toBe(true);
      expect(box.placeholder).toBe('The team is stopped: resume it to write to its roles.');
      expect(sendButton(el).disabled).toBe(true);
    });
  });

  it('reprioritises and accepts a task from its sheet', async () => {
    const el = await render(true);
    const pick = el.querySelector('.status-pick select') as HTMLSelectElement;
    pick.value = 'review';
    pick.dispatchEvent(new Event('change'));
    fixture.detectChanges();
    (el.querySelector('.task') as HTMLButtonElement).click();
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const sheet = el.querySelector('mc-task-sheet') as HTMLElement;
    expect(sheet.textContent).toContain('Form done');
    const priority = sheet.querySelector('select') as HTMLSelectElement;
    priority.value = '0';
    priority.dispatchEvent(new Event('change'));
    await flush();
    expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/2`)).toEqual({ priority: 0 });
    fixture.detectChanges();
    const accept = [...sheet.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === 'Accept',
    );
    accept?.click();
    await flush();
    expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/2`)).toEqual({ status: 'done' });
  });

  it('opens the team to change from its head, and a role from its card', async () => {
    const running: TeamTemplate = {
      id: 'software-delivery',
      name: 'Software delivery',
      roles: [
        { id: 'lead', title: 'Lead', lead: true, charter: 'Lead the team.' },
        { id: 'frontend', title: 'Frontend', charter: 'Build the screens.', worktree: true },
        { id: 'backend', title: 'Backend', charter: 'Build the API.', worktree: true },
      ],
      integration: { branch: 'main', review: true },
    };
    backend.routes.set(`/teams/${team.id}/template`, () => ({ status: 200, body: running }));
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    const el = await render();
    const sheet = () => el.querySelector('mc-template-sheet') as HTMLElement;
    const shown = () => (sheet().querySelector('dialog') as HTMLDialogElement).open;
    const roleId = () => sheet().querySelector('input[name="role-id"]') as HTMLInputElement | null;
    const read = () => backend.calls.filter((c) => c === `GET /teams/${team.id}/template`).length;
    // Closed, and nothing read, until asked.
    expect(shown()).toBe(false);
    expect(read()).toBe(0);
    (el.querySelector('button[name="change-team"]') as HTMLButtonElement).click();
    await settle();
    expect(shown()).toBe(true);
    expect(sheet().querySelector('.title')?.textContent).toContain('Change the team on shop');
    expect(read()).toBe(1);
    expect(roleId()).toBeNull();
    (sheet().querySelector('.head button[aria-label="Close"]') as HTMLButtonElement).click();
    await settle();
    expect(shown()).toBe(false);
    // A role's own button opens it on that role, whose id stays.
    const cards = [...el.querySelectorAll('.role')];
    const change = cards[2].querySelector('button[name="change-role"]') as HTMLButtonElement;
    expect(change.title).toBe('Change the Backend role');
    change.click();
    await settle();
    expect(shown()).toBe(true);
    expect(read()).toBe(2);
    expect(roleId()?.value).toBe('backend');
    expect(roleId()?.readOnly).toBe(true);
  });

  describe('goals, and what holds a task', () => {
    const text = (e: Element | null | undefined) =>
      (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    const button = (root: Element, label: string) =>
      [...root.querySelectorAll('button')].find((b) => text(b) === label) as
        HTMLButtonElement | undefined;
    const card = (el: HTMLElement, id: number) =>
      [...el.querySelectorAll('button.task')].find((c) =>
        text(c).startsWith(`#${id} `),
      ) as HTMLButtonElement;
    const badge = (root: Element, label: string) =>
      [...root.querySelectorAll('.badge')].find((b) => text(b) === label) as
        HTMLElement | undefined;
    const lanes = (el: HTMLElement) => [...el.querySelectorAll('section.lane')];
    const laneHead = (lane: Element) => text(lane.querySelector('.lane-head'));
    const goalSheet = (el: HTMLElement) => el.querySelector('mc-goal-sheet') as HTMLElement;
    const taskSheet = (el: HTMLElement) => el.querySelector('mc-task-sheet') as HTMLElement;
    const type = (field: HTMLInputElement | HTMLTextAreaElement, value: string) => {
      field.value = value;
      field.dispatchEvent(new Event('input'));
      fixture.detectChanges();
    };
    /** The route of one task: what a PATCH sends is applied, its wait gone. */
    const patching = (id: number, over: Partial<TeamTask> = {}) =>
      backend.routes.set(`/teams/${team.id}/tasks/${id}`, (_method, body) => {
        const i = tasks.findIndex((t) => t.id === id);
        // A note goes into its progress, which these specs do not read.
        const sent = { ...(body as Partial<TeamTask> & { note?: string }) };
        delete sent.note;
        tasks[i] = {
          ...tasks[i],
          ...sent,
          wait: undefined,
          blocked: undefined,
          updatedAt: 99,
          ...over,
        };
        return { status: 200, body: tasks[i] };
      });

    it('lays the board out in a lane per goal, with how far each one is', async () => {
      goals = [
        goal(1, { title: 'Sign-in' }),
        goal(2, { title: 'Password reset', status: 'planning', askedAt: 5 }),
        goal(3, { title: 'Onboarding', status: 'done', endedAt: 6 }),
      ];
      tasks = [
        task(1, 'done', { goalId: 1 }),
        task(2, 'review', { goalId: 1 }),
        task(3, 'cancelled', { goalId: 1 }),
        task(4, 'todo', {
          goalId: 2,
          wait: { kind: 'goal', on: [2] },
          blocked: 'Waits for the plan of goal 2 to be approved.',
        }),
        task(5, 'done', { goalId: 3 }),
        task(6, 'todo', { role: 'backend' }),
      ];
      const socket = await goLive(backend);
      const el = await render();
      expect(lanes(el).map((l) => l.getAttribute('data-goal'))).toEqual(['1', '2', '3', 'none']);
      const [signIn, reset, onboarding, rest] = lanes(el);
      expect(laneHead(signIn)).toContain('#1 Sign-in');
      expect(laneHead(signIn)).toContain('Active');
      // The cancelled task does not count.
      expect(laneHead(signIn)).toContain('1 of 2 done');
      const bar = signIn.querySelector('[role="progressbar"]') as HTMLElement;
      expect(bar.getAttribute('aria-valuenow')).toBe('1');
      expect(bar.getAttribute('aria-valuemax')).toBe('2');
      expect(bar.getAttribute('aria-label')).toBe('Sign-in: progress');
      expect(signIn.querySelectorAll('.column').length).toBe(7);
      // A plan the lead asked about; its task waits for it, quietly.
      expect(laneHead(reset)).toContain('Waits for your approval');
      expect(laneHead(reset)).toContain('0 of 1 done');
      const waits = badge(card(el, 4), 'waits for the plan') as HTMLElement;
      expect([...waits.classList]).toEqual(['badge']);
      expect(waits.title).toBe('Waits for the plan of goal 2 to be approved.');
      // An ended goal's lane starts folded, and opens on a click.
      expect(laneHead(onboarding)).toContain('Done');
      expect(onboarding.querySelector('.task')).toBeNull();
      const fold = onboarding.querySelector('button.fold') as HTMLButtonElement;
      expect(fold.getAttribute('aria-expanded')).toBe('false');
      expect(fold.getAttribute('aria-label')).toBe('Show its tasks');
      fold.click();
      fixture.detectChanges();
      expect(text(onboarding.querySelector('.task'))).toContain('Task 5');
      expect(fold.getAttribute('aria-label')).toBe('Hide its tasks');
      // The tasks of no goal come last.
      expect(text(rest.querySelector('h3'))).toBe('Tasks of no goal');
      expect(text(rest.querySelector('.lane-head .faint'))).toBe('1');
      expect(text(rest.querySelector('.task'))).toContain('Task 6');

      // The plan approved elsewhere: the frame moves the lane on; another
      // team's goal is not this board's.
      socket.frame({
        t: 'teams',
        teamId: team.id,
        goal: { ...goals[1], status: 'active', askedAt: undefined, updatedAt: 7 },
      });
      socket.frame({ t: 'teams', teamId: 'tm_other', goal: goal(9, { title: 'Elsewhere' }) });
      await settle();
      expect(lanes(el).map((l) => l.getAttribute('data-goal'))).toEqual(['1', '2', '3', 'none']);
      expect(laneHead(lanes(el)[1])).toContain('Active');
      expect(el.textContent).not.toContain('Elsewhere');
    });

    it('approves a plan the lead asked about, or sends it back with what to change', async () => {
      backend.routes.set(`/teams/${team.id}`, () => ({
        status: 200,
        body: { ...team, approvals: { plan: 'user' } },
      }));
      goals = [
        goal(2, {
          title: 'Password reset',
          status: 'planning',
          askedAt: 5,
          brief: 'Reset a forgotten password by email.',
          planRef: 'docs/plans/password-reset.md',
        }),
      ];
      tasks = [
        task(4, 'todo', { goalId: 2, wait: { kind: 'goal', on: [2] } }),
        task(5, 'todo', { goalId: 2, wait: { kind: 'goal', on: [2] } }),
      ];
      backend.routes.set(`/teams/${team.id}/goals/2/send-back`, () => {
        goals[0] = { ...goals[0], askedAt: undefined, updatedAt: 7 };
        return { status: 200, body: goals[0] };
      });
      backend.routes.set(`/teams/${team.id}/goals/2`, (_method, body) => {
        goals[0] = { ...goals[0], ...(body as object), askedAt: undefined, updatedAt: 8 };
        return { status: 200, body: goals[0] };
      });
      // On a phone, as on the desktop.
      const el = await render(true);
      (el.querySelector('section.lane .goal-title') as HTMLButtonElement).click();
      await settle();
      const sheet = goalSheet(el);
      expect(text(sheet.querySelector('.title'))).toBe('#2 Password reset');
      expect(text(sheet)).toContain('Waits for your approval');
      expect(text(sheet)).toContain('The lead asks you to approve this plan');
      expect(text(sheet)).toContain('Reset a forgotten password by email.');
      expect(text(sheet.querySelector('.plan'))).toBe('docs/plans/password-reset.md');
      expect(text(sheet)).toContain('Done: 0 of 2');
      expect([...sheet.querySelectorAll('.tasks li')].map(text)).toEqual([
        '#4 Task 4 · To do',
        '#5 Task 5 · To do',
      ]);

      // Sending it back says what to change.
      const sendBack = button(sheet, 'Send back') as HTMLButtonElement;
      expect(sendBack.disabled).toBe(true);
      type(
        sheet.querySelector('textarea[name="send-back-note"]') as HTMLTextAreaElement,
        '  Split the email part into its own task. ',
      );
      expect(sendBack.disabled).toBe(false);
      sendBack.click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/goals/2/send-back`)).toEqual({
        note: 'Split the email part into its own task.',
      });
      // The lead plans again: nothing to send back until it asks again.
      expect(text(sheet)).toContain(
        'The lead plans it: once its tasks are written, it asks you to approve the plan.',
      );
      expect(button(sheet, 'Send back')).toBeUndefined();
      expect(
        (sheet.querySelector('textarea[name="send-back-note"]') as HTMLTextAreaElement).disabled,
      ).toBe(true);
      expect(laneHead(lanes(el)[0])).toContain('Planning');

      // Approved all the same: its tasks may start.
      (button(sheet, 'Approve the plan') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/2`)).toEqual({ status: 'active' });
      expect(laneHead(lanes(el)[0])).toContain('Active');
      expect(button(sheet, 'Approve the plan')).toBeUndefined();
      expect(sheet.querySelector('textarea[name="send-back-note"]')).toBeNull();
    });

    it('approves the plan as it was shown, and says when it changed while you looked', async () => {
      backend.routes.set(`/teams/${team.id}`, () => ({
        status: 200,
        body: { ...team, approvals: { plan: 'user' } },
      }));
      goals = [
        goal(2, { title: 'Password reset', status: 'planning', askedAt: 5, planRev: 'rev-a' }),
      ];
      tasks = [task(4, 'todo', { goalId: 2, wait: { kind: 'goal', on: [2] } })];
      backend.routes.set(`/teams/${team.id}/goals/2`, (method, body) => {
        if (method === 'GET') return { status: 200, body: goals[0] };
        if ((body as { planRev?: string }).planRev !== goals[0].planRev) {
          return {
            status: 409,
            body: {
              error: { code: 'plan_changed', message: "Goal 2's plan changed since it was read." },
            },
          };
        }
        goals[0] = { ...goals[0], status: 'active', planRev: undefined, askedAt: undefined };
        return { status: 200, body: goals[0] };
      });
      const socket = await goLive(backend);
      const el = await render();
      (el.querySelector('section.lane .goal-title') as HTMLButtonElement).click();
      await settle();
      const sheet = goalSheet(el);
      const approve = () => button(sheet, 'Approve the plan') as HTMLButtonElement;
      expect(sheet.querySelector('.plan-moved')).toBeNull();

      // The lead adds a task while you read: the sheet says so at once.
      goals[0] = { ...goals[0], planRev: 'rev-b', updatedAt: 6 };
      socket.frame({ t: 'teams', teamId: team.id, goal: goals[0] });
      await settle();
      expect(text(sheet.querySelector('.plan-moved p'))).toBe(
        'This plan changed while you were looking: its brief, its plan file or its tasks are not what they were. Read it again, then approve it as it is.',
      );
      expect(approve().disabled).toBe(true);
      (
        button(
          sheet.querySelector('.plan-moved') as HTMLElement,
          'I read it again',
        ) as HTMLButtonElement
      ).click();
      await settle();
      expect(sheet.querySelector('.plan-moved')).toBeNull();

      // It changes again with no word to this page: the board refuses the
      // approval and the sheet reads the goal again.
      goals[0] = { ...goals[0], planRev: 'rev-c', updatedAt: 7 };
      approve().click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/2`)).toEqual({
        status: 'active',
        planRev: 'rev-b',
      });
      expect(sheet.querySelector('.plan-moved')).not.toBeNull();
      expect(sheet.querySelector('[role="alert"]')).toBeNull();
      expect(laneHead(lanes(el)[0])).toContain('Waits for your approval');
      (
        button(
          sheet.querySelector('.plan-moved') as HTMLElement,
          'I read it again',
        ) as HTMLButtonElement
      ).click();
      await settle();
      approve().click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/2`)).toEqual({
        status: 'active',
        planRev: 'rev-c',
      });
      expect(laneHead(lanes(el)[0])).toContain('Active');
    });

    it("says who approves a planning goal's plan", async () => {
      goals = [goal(1, { title: 'Sign-in', status: 'planning' })];
      const el = await render();
      (el.querySelector('section.lane .goal-title') as HTMLButtonElement).click();
      await settle();
      expect(text(goalSheet(el))).toContain(
        'The lead plans it, and sets it going once its tasks are written.',
      );
      expect(text(goalSheet(el))).toContain('No tasks yet: the lead writes them.');
      expect(laneHead(lanes(el)[0])).toContain('No tasks yet');
    });

    it('shows the rulings given on a goal, and records one', async () => {
      goals = [goal(1, { title: 'Sign-in', report: 'Sign-in works with a password.' })];
      tasks = [
        task(1, 'done', { goalId: 1 }),
        task(2, 'review', { goalId: 1, result: { summary: 'Form done' } }),
      ];
      decisions = [
        {
          at: 3,
          by: 'lead',
          goal: 1,
          task: 2,
          decided: 'Keep the session cookie',
          why: 'The API reads it',
          costIfWrong: 'A day to move to tokens',
        },
      ];
      backend.routes.set(`/teams/${team.id}/goals/1`, (_method, body) => {
        const ruling = (body as { ruling: Ruling }).ruling;
        decisions = [...decisions, { at: 9, by: 'desktop', goal: 1, ...ruling }];
        goals[0] = { ...goals[0], updatedAt: 9 };
        return { status: 200, body: goals[0] };
      });
      const el = await render();
      (el.querySelector('section.lane .goal-title') as HTMLButtonElement).click();
      await settle();
      expect(backend.urls).toContain(`/teams/${team.id}/decisions?goal=1`);
      const sheet = goalSheet(el);
      expect(text(sheet.querySelector('.report'))).toContain('Sign-in works with a password.');
      const rulings = () => [...sheet.querySelectorAll('.ruling')].map(text);
      expect(rulings().length).toBe(1);
      expect(rulings()[0]).toContain('Keep the session cookie #2');
      expect(rulings()[0]).toContain('Why: The API reads it');
      expect(rulings()[0]).toContain('If it is wrong: A day to move to tokens');

      // A ruling says all three.
      const record = button(sheet, 'Record the ruling') as HTMLButtonElement;
      expect(record.disabled).toBe(true);
      const field = (name: string) =>
        sheet.querySelector(`input[name="${name}"]`) as HTMLInputElement;
      type(field('decided'), 'Ship without SMS');
      type(field('why'), 'Nobody asked for it');
      expect(record.disabled).toBe(true);
      type(field('cost'), 'A day to add it later');
      expect(record.disabled).toBe(false);
      record.click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/1`)).toEqual({
        ruling: {
          decided: 'Ship without SMS',
          why: 'Nobody asked for it',
          costIfWrong: 'A day to add it later',
        },
      });
      // Read again: both, and the form is empty.
      expect(rulings().length).toBe(2);
      expect(rulings()[1]).toContain('Ship without SMS');
      expect(field('decided').value).toBe('');

      // A ruling's task opens in its sheet.
      (sheet.querySelector('.ruling button.link') as HTMLButtonElement).click();
      await settle();
      expect(text(taskSheet(el).querySelector('.title'))).toBe('#2 Task 2');
      expect(text(taskSheet(el))).toContain('Form done');
    });

    it('shows what a task builds on, and changes it for one that cannot start', async () => {
      tasks = [
        task(1, 'done'),
        task(2, 'in_progress'),
        task(3, 'failed'),
        task(4, 'todo', {
          dependsOn: [1, 2],
          wait: { kind: 'deps', on: [2] },
          blocked: 'waits for task 2',
        }),
        task(5, 'todo', {
          dependsOn: [3],
          wait: { kind: 'deps', on: [3], ended: [3] },
          blocked: 'waits on failed task 3',
        }),
      ];
      patching(5);
      const el = await render();
      expect(badge(card(el, 4), 'waits for #2')).toBeDefined();
      const stuck = badge(card(el, 5), 'cannot start') as HTMLElement;
      expect(stuck.classList).toContain('danger');
      expect(stuck.title).toBe('waits on failed task 3');

      card(el, 4).click();
      await settle();
      const sheet = taskSheet(el);
      expect([...sheet.querySelectorAll('.deps li')].map(text)).toEqual([
        '#1 Task 1 · Done',
        '#2 Task 2 · In progress',
      ]);
      const notice = sheet.querySelector('p.notice') as HTMLElement;
      expect(text(notice)).toBe('Waits for task 2 to be done.');
      expect(notice.classList).not.toContain('warn');
      // Mother Claude starts it: nobody unblocks it by hand.
      expect(button(sheet, 'Unblock')).toBeUndefined();
      // What it builds on opens in its sheet.
      (sheet.querySelector('.deps button') as HTMLButtonElement).click();
      await settle();
      expect(text(sheet.querySelector('.title'))).toBe('#1 Task 1');
      expect(sheet.querySelector('.deps')).toBeNull();

      card(el, 5).click();
      await settle();
      const stuckLine = sheet.querySelector('p.notice') as HTMLElement;
      expect(text(stuckLine)).toBe(
        'Cannot start: task 3 ended without being done. Reopen it, or change what it builds on.',
      );
      expect(stuckLine.classList).toContain('warn');
      expect(button(sheet, 'Unblock')).toBeUndefined();
      // So it builds on something else: a number, or nothing is sent.
      const deps = sheet.querySelector('input[name="depends-on"]') as HTMLInputElement;
      expect(deps.value).toBe('3');
      type(deps, '1, x');
      deps.dispatchEvent(new Event('change'));
      await settle();
      expect(text(sheet.querySelector('.problem'))).toBe('"x" is not a task number.');
      expect(backend.calls).not.toContain(`PATCH /teams/${team.id}/tasks/5`);
      type(deps, '#1');
      deps.dispatchEvent(new Event('change'));
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/5`)).toEqual({ dependsOn: [1] });
      expect(sheet.querySelector('p.notice')).toBeNull();
      expect(badge(card(el, 5), 'cannot start')).toBeUndefined();
      // Left as it is: nothing is sent again.
      deps.dispatchEvent(new Event('change'));
      await settle();
      expect(backend.calls.filter((c) => c === `PATCH /teams/${team.id}/tasks/5`).length).toBe(1);
    });

    it("accepts a worker's proposal, or declines one with why", async () => {
      tasks = [
        task(3, 'in_progress', { claimedBy: 'b2c3d4e5-0000-4000-8000-00000000a002' }),
        task(7, 'todo', {
          proposedBy: 'frontend',
          createdBy: 'frontend',
          parent: 3,
          wait: { kind: 'proposal' },
          blocked: 'Proposed: waits to be accepted.',
        }),
        task(8, 'todo', {
          role: 'backend',
          proposedBy: 'backend',
          createdBy: 'backend',
          parent: 3,
          wait: { kind: 'proposal' },
          blocked: 'Proposed: waits to be accepted.',
        }),
      ];
      patching(7);
      patching(8);
      const el = await render();
      expect(badge(card(el, 7), 'proposed')?.classList).toContain('warn');
      card(el, 7).click();
      await settle();
      const sheet = taskSheet(el);
      expect(text(sheet)).toContain('Proposed by Frontend · from #3');
      expect(text(sheet.querySelector('p.notice'))).toBe(
        'Proposed by Frontend: it starts once you or the lead accept it.',
      );
      // A proposal is accepted or declined: not unblocked, not cancelled.
      expect(button(sheet, 'Unblock')).toBeUndefined();
      expect(button(sheet, 'Cancel task')).toBeUndefined();
      (button(sheet, 'Accept the proposal') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/7`)).toEqual({ blocked: '' });
      expect(button(sheet, 'Accept the proposal')).toBeUndefined();
      expect(button(sheet, 'Cancel task')).toBeDefined();
      expect(badge(card(el, 7), 'proposed')).toBeUndefined();

      card(el, 8).click();
      await settle();
      type(sheet.querySelector('textarea') as HTMLTextAreaElement, 'Not part of this goal.');
      (button(sheet, 'Decline') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/8`)).toEqual({
        status: 'cancelled',
        note: 'Not part of this goal.',
      });
      expect((sheet.querySelector('textarea') as HTMLTextAreaElement).value).toBe('');

      // The task it came from opens in its sheet.
      (button(sheet, 'from #3') as HTMLButtonElement).click();
      await settle();
      expect(text(sheet.querySelector('.title'))).toBe('#3 Task 3');
    });

    it('answers what the holder of a task needs from you', async () => {
      tasks = [
        task(3, 'in_progress', {
          claimedBy: 'b2c3d4e5-0000-4000-8000-00000000a002',
          blocked: 'Which email provider?',
          wait: { kind: 'need', need: 'decision', askUser: true },
        }),
        task(4, 'in_progress', {
          role: 'backend',
          blocked: 'Where is the schema?',
          wait: { kind: 'need', need: 'context' },
        }),
      ];
      patching(3);
      const el = await render();
      const needsYou = badge(card(el, 3), 'needs you') as HTMLElement;
      expect(needsYou.classList).toContain('warn');
      expect(needsYou.title).toBe('Which email provider?');
      expect(badge(card(el, 4), 'needs more context')).toBeDefined();

      card(el, 3).click();
      await settle();
      const sheet = taskSheet(el);
      expect(text(sheet.querySelector('p.notice'))).toBe(
        'Needs a decision from you: Which email provider?',
      );
      expect(text(sheet)).toContain('Your answer');
      expect(button(sheet, 'Unblock')).toBeUndefined();
      const answer = button(sheet, 'Answer') as HTMLButtonElement;
      expect(answer.disabled).toBe(true);
      type(sheet.querySelector('textarea') as HTMLTextAreaElement, ' Postmark. ');
      expect(answer.disabled).toBe(false);
      answer.click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/3`)).toEqual({
        blocked: '',
        note: 'Postmark.',
      });
      expect(button(sheet, 'Answer')).toBeUndefined();
      expect(text(sheet)).toContain('Note to the session');
      expect(badge(card(el, 3), 'needs you')).toBeUndefined();
    });

    it('shows the concerns and the evidence a result reported, apart from the gate runs', async () => {
      tasks = [
        task(2, 'review', {
          result: {
            summary: 'Form done',
            concerns: ['The error text is not translated.'],
            evidence: [
              { cmd: 'npm test -- login', exit: 0, tail: '42 passed' },
              { cmd: 'npm test', exit: 0, tail: '57 passed', verified: true },
              { cmd: 'npm run lint', exit: 1 },
            ],
          },
        }),
      ];
      const el = await render();
      expect(badge(card(el, 2), 'concerns')?.classList).toContain('warn');
      card(el, 2).click();
      await settle();
      const sheet = taskSheet(el);
      expect([...sheet.querySelectorAll('.concerns li')].map(text)).toEqual([
        'The error text is not translated.',
      ]);
      // What the role says it ran is its claim; the gate's run, Mother
      // Claude's own, is apart.
      const groups = [...sheet.querySelectorAll('.evidence')];
      expect(groups.map((g) => text(g.querySelector('.field-label')))).toEqual([
        'Evidence, as the role reported it',
        'Evidence, run by Mother Claude',
      ]);
      const line = (r: Element) => [...r.querySelectorAll('summary > span')].map(text).join(' ');
      const runs = [...groups[0].querySelectorAll('details.run')];
      expect(runs.map(line)).toEqual(['npm test -- login exit 0', 'npm run lint exit 1']);
      expect(runs[0].querySelector('.badge')?.classList).toContain('ok');
      expect(runs[1].querySelector('.badge')?.classList).toContain('danger');
      expect(text(runs[0].querySelector('pre.tail'))).toBe('42 passed');
      expect(text(runs[1])).toContain('It reported no output.');
      expect(groups[0].classList).not.toContain('verified');
      expect(groups[1].classList).toContain('verified');
      const checked = [...groups[1].querySelectorAll('details.run')];
      expect(checked.map(line)).toEqual(['npm test exit 0']);
      expect(text(checked[0].querySelector('pre.tail'))).toBe('57 passed');
    });

    it('gives a task to any role of a kind', async () => {
      const kinds: TeamView = {
        ...team,
        roles: team.roles.map((r) => (r.lead ? r : { ...r, kind: 'implementer' })),
      };
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: kinds }));
      tasks = [task(1, 'todo', { role: 'backend' })];
      patching(1, { role: undefined });
      const el = await render();
      card(el, 1).click();
      await settle();
      const sheet = taskSheet(el);
      const role = sheet.querySelectorAll('.grid select')[1] as HTMLSelectElement;
      expect([...role.options].map((o) => text(o))).toEqual([
        'Lead',
        'Frontend',
        'Backend',
        'Any implementer',
      ]);
      expect(role.value).toBe('backend');
      role.value = 'kind:implementer';
      role.dispatchEvent(new Event('change'));
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/tasks/1`)).toEqual({ kind: 'implementer' });
      expect(badge(card(el, 1), 'any implementer')).toBeDefined();
      expect(role.value).toBe('kind:implementer');
    });

    it('writes a task for a goal, for any role of a kind, building on others', async () => {
      const kinds: TeamView = {
        ...team,
        roles: team.roles.map((r) => (r.lead ? r : { ...r, kind: 'implementer' })),
      };
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: kinds }));
      goals = [goal(1, { title: 'Sign-in' }), goal(2, { title: 'Onboarding', status: 'done' })];
      backend.routes.set(`/teams/${team.id}/tasks`, (method, body) =>
        method === 'GET'
          ? { status: 200, body: { tasks } }
          : { status: 201, body: { ...task(9, 'todo'), ...(body as object), role: undefined } },
      );
      const el = await render();
      (button(el, 'New task') as HTMLButtonElement).click();
      await settle();
      const sheet = el.querySelector('mc-new-task-sheet') as HTMLElement;
      const pick = (name: string, value: string) => {
        const s = sheet.querySelector(`select[name="${name}"]`) as HTMLSelectElement;
        s.value = value;
        s.dispatchEvent(new Event('change'));
        fixture.detectChanges();
      };
      // Only an open goal takes new tasks.
      const goalPick = sheet.querySelector('select[name="goal-id"]') as HTMLSelectElement;
      expect([...goalPick.options].map((o) => text(o))).toEqual(['No goal', '#1 Sign-in']);
      expect(
        [...(sheet.querySelector('select[name="role"]') as HTMLSelectElement).options].map((o) =>
          text(o),
        ),
      ).toContain('Any implementer');
      type(sheet.querySelector('input[name="title"]') as HTMLInputElement, 'Error page');
      pick('goal-id', '1');
      pick('role', 'kind:implementer');
      const deps = sheet.querySelector('input[name="depends-on"]') as HTMLInputElement;
      const submit = sheet.querySelector('button[type="submit"]') as HTMLButtonElement;
      type(deps, '2, three');
      await settle();
      expect(text(sheet.querySelector('.problem'))).toBe('"three" is not a task number.');
      expect(submit.disabled).toBe(true);
      type(deps, '2, #3, 3');
      await settle();
      expect(sheet.querySelector('.problem')).toBeNull();
      expect(submit.disabled).toBe(false);
      submit.click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/tasks`)).toEqual({
        title: 'Error page',
        goal: '',
        acceptance: [],
        kind: 'implementer',
        priority: 2,
        files: [],
        constraints: [],
        goalId: 1,
        dependsOn: [2, 3],
      });
      expect(badge(card(el, 9), 'any implementer')).toBeDefined();
    });

    describe("a goal's final review, its finish, and the gate's command", () => {
      const BASE3 = '2c26b46b68ffc68ff99b453c1d30413413422d70';
      const HEAD3 = 'e7f6c011776e8db7cd330b54174fd76f7d0216b6';
      const atStage = (over: Partial<NonNullable<TeamGoal['review']>> = {}): TeamGoal =>
        goal(3, {
          title: 'Sign out everywhere',
          base: BASE3,
          review: {
            at: { stage: 'user', reviewer: 'user', round: 1 },
            state: 'open',
            base: BASE3,
            head: HEAD3,
            openedAt: 5,
            verdicts: [
              {
                at: 3,
                by: 'reviewer',
                stage: 'reviewer',
                round: 1,
                verdict: 'approve',
                spec: 'ok',
                summary: 'Every session ends.',
              },
              { at: 4, by: 'lead', stage: 'lead', round: 1, verdict: 'approve', spec: 'ok' },
            ],
            ...over,
          },
        });
      const asking: TeamView = {
        ...team,
        approvals: { plan: 'user', finish: 'user' },
        integration: { branch: 'main' },
      };
      const openGoal = async (el: HTMLElement) => {
        (el.querySelector('section.lane .goal-title') as HTMLButtonElement).click();
        await settle();
        return goalSheet(el);
      };

      beforeEach(() => {
        backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: asking }));
      });

      it('takes your verdict on its whole change, then an approval of it as it is', async () => {
        goals = [atStage()];
        tasks = [task(10, 'done', { goalId: 3 })];
        const asked: string[] = [];
        backend.routes.set(`/teams/${team.id}/goals/3/diff`, (_m, _b, url) => {
          asked.push(url?.search ?? '');
          const body: WorkDiff = {
            goal: 3,
            git: true,
            base: BASE3,
            head: HEAD3,
            commits: 2,
            files: [{ path: 'src/logout.ts', change: 'modified', added: 7, removed: 1 }],
            filesTotal: 1,
            added: 7,
            removed: 1,
          };
          return { status: 200, body };
        });
        backend.routes.set(`/teams/${team.id}/goals/3/review`, (_m, body) => {
          const d = body as VerdictDraft;
          const r = goals[0].review!;
          goals[0] = {
            ...goals[0],
            review: {
              ...r,
              state: d.verdict === 'approve' ? 'approved' : 'changes',
              ...(d.verdict === 'approve' ? { approvedAt: Date.now() } : {}),
              verdicts: [
                ...(r.verdicts ?? []),
                {
                  at: 8 + (r.verdicts?.length ?? 0),
                  by: 'user (desktop)',
                  stage: 'user',
                  round: 1,
                  verdict: d.verdict,
                  spec: d.spec ?? 'ok',
                  findings: d.findings,
                },
              ],
            },
            updatedAt: goals[0].updatedAt + 1,
          };
          return { status: 200, body: goals[0] };
        });
        const el = await render();
        expect(laneHead(lanes(el)[0])).toContain('Waits for your final verdict');
        const sheet = await openGoal(el);
        const final = sheet.querySelector('.final') as HTMLElement;
        expect(final.getAttribute('data-final')).toBe('open');
        expect(text(final)).toContain('At review stage user, with you · round 1');
        // The verdicts the earlier stages gave, newest first.
        expect([...final.querySelectorAll('.verdict .vhead .muted')].map(text)).toEqual([
          'lead',
          'reviewer',
        ]);
        expect(text(final)).toContain('Every session ends.');

        // Its whole change, read when asked for.
        const diff = sheet.querySelector('mc-work-diff') as HTMLElement;
        expect(asked).toEqual([]);
        (button(diff, 'Show what it changed') as HTMLButtonElement).click();
        await settle();
        expect(asked).toEqual(['?max=0']);
        expect(text(diff.querySelector('.summary'))).toContain('1 file +7 −1 2 commits');
        // A goal's change has no "since the last verdict".
        expect(button(diff, 'Since the last verdict')).toBeUndefined();

        // Changes say what to change.
        const form = sheet.querySelector('mc-verdict-form') as HTMLElement;
        expect(form.querySelector('.note')).toBeNull();
        // In the words of a goal, not a task.
        const spec = form.querySelector('select[name="spec"]') as HTMLSelectElement;
        expect(text(spec.closest('label')?.querySelector('.field-label'))).toBe(
          'Does it do what its goal asks?',
        );
        expect([...spec.options].map(text)).toEqual([
          'Does what its goal asks',
          'Misses something its goal asks',
          'Does more than its goal asks',
        ]);
        const changes = button(form, 'Ask for changes') as HTMLButtonElement;
        expect(changes.disabled).toBe(true);
        expect(text(form.querySelector('[role="status"]'))).toBe(
          'To ask for changes, add a critical or important finding, or say the change misses or exceeds its goal.',
        );
        (button(form, 'Add a finding') as HTMLButtonElement).click();
        fixture.detectChanges();
        type(form.querySelector('input[name="text-0"]') as HTMLInputElement, 'Ask first.');
        await settle();
        changes.click();
        await settle();
        // It names the commit the change it read ends at.
        expect(backend.bodyOf(`POST /teams/${team.id}/goals/3/review`)).toEqual({
          verdict: 'changes',
          spec: 'ok',
          findings: [{ severity: 'important', text: 'Ask first.' }],
          head: HEAD3,
        });
        expect(final.getAttribute('data-final')).toBe('changes');
        expect(text(final)).toContain(
          'Changes asked at stage user: the lead writes the fix tasks, and that stage reads the change again once they have ended.',
        );

        // Then only an approval of the change as it is.
        const again = sheet.querySelector('mc-verdict-form') as HTMLElement;
        expect(text(again.querySelector('.note'))).toBe(
          'Changes were asked for: the lead writes the fixes. Or approve the change as it is.',
        );
        expect(button(again, 'Ask for changes')).toBeUndefined();
        expect(again.querySelector('select[name="spec"]')).toBeNull();
        type(again.querySelector('textarea[name="summary"]') as HTMLTextAreaElement, ' Fine. ');
        (button(again, 'Approve it as it is') as HTMLButtonElement).click();
        await settle();
        expect(backend.bodyOf(`POST /teams/${team.id}/goals/3/review`)).toEqual({
          verdict: 'approve',
          summary: 'Fine.',
          head: HEAD3,
        });
        expect(final.getAttribute('data-final')).toBe('approved');
        expect(text(final)).toContain('Every stage approved its whole change.');
        expect(sheet.querySelector('mc-verdict-form')).toBeNull();
        expect(text(sheet.querySelector('.finish p'))).toBe(
          'It stays on main. Then the lead closes the goal with its report.',
        );
        expect(laneHead(lanes(el)[0])).toContain('Approved: the lead finishes it');
      });

      it("says when the team's branch moved on from the change you read", async () => {
        const MOVED3 = '4f3e2d1c0b0a99887766554433221100ffeeddcc';
        goals = [atStage()];
        tasks = [task(10, 'done', { goalId: 3 })];
        let tip = HEAD3;
        backend.routes.set(`/teams/${team.id}/goals/3/diff`, () => {
          const body: WorkDiff = {
            goal: 3,
            git: true,
            base: BASE3,
            head: tip,
            commits: 2,
            files: [{ path: 'src/logout.ts', change: 'modified', added: 7, removed: 1 }],
            filesTotal: 1,
            added: 7,
            removed: 1,
          };
          return { status: 200, body };
        });
        const named: (string | undefined)[] = [];
        backend.routes.set(`/teams/${team.id}/goals/3/review`, (_m, body) => {
          const d = body as VerdictDraft;
          named.push(d.head);
          if (d.head !== tip) {
            return {
              status: 409,
              body: {
                error: {
                  code: 'work_moved',
                  message: "Goal 3's change moved on since it was read.",
                },
              },
            };
          }
          const r = goals[0].review!;
          goals[0] = { ...goals[0], review: { ...r, state: 'approved', approvedAt: 9 } };
          return { status: 200, body: goals[0] };
        });
        const el = await render();
        const sheet = await openGoal(el);
        const form = sheet.querySelector('mc-verdict-form') as HTMLElement;
        const approve = () => button(form, 'Approve') as HTMLButtonElement;

        // The lead merges a fix while you read: only the board knows.
        tip = MOVED3;
        type(form.querySelector('textarea[name="summary"]') as HTMLTextAreaElement, 'Good.');
        await settle();
        approve().click();
        await settle();
        expect(named).toEqual([HEAD3]);
        const notice = sheet.querySelector('.final-moved') as HTMLElement;
        expect(text(notice.querySelector('p'))).toBe(
          'This changed while you were looking: the team’s branch moved on from e7f6c011776e to 4f3e2d1c0b0a. Read the change again, then give your verdict on it as it is now.',
        );
        expect(approve().disabled).toBe(true);
        expect(text(form.querySelector('[role="status"]'))).toBe(
          'Read it again first: the team’s branch moved on while you were looking.',
        );
        expect(form.querySelector('[role="alert"]')).toBeNull();
        expect((form.querySelector('textarea[name="summary"]') as HTMLTextAreaElement).value).toBe(
          'Good.',
        );

        // Read again: the verdict is on the change as it is now.
        (button(notice, 'I read it again') as HTMLButtonElement).click();
        await settle();
        expect(sheet.querySelector('.final-moved')).toBeNull();
        approve().click();
        await settle();
        expect(named).toEqual([HEAD3, MOVED3]);
        expect(sheet.querySelector('mc-verdict-form')).toBeNull();
      });

      it('names where the change you read ends', async () => {
        const MOVED3 = '4f3e2d1c0b0a99887766554433221100ffeeddcc';
        goals = [atStage()];
        tasks = [task(10, 'done', { goalId: 3 })];
        // The branch moved on before you read the change: you read it as it is.
        backend.routes.set(`/teams/${team.id}/goals/3/diff`, () => {
          const body: WorkDiff = {
            goal: 3,
            git: true,
            base: BASE3,
            head: MOVED3,
            commits: 3,
            files: [],
            filesTotal: 0,
            added: 0,
            removed: 0,
          };
          return { status: 200, body };
        });
        backend.routes.set(`/teams/${team.id}/goals/3/review`, () => {
          const r = goals[0].review!;
          goals[0] = { ...goals[0], review: { ...r, state: 'approved', approvedAt: 9 } };
          return { status: 200, body: goals[0] };
        });
        const el = await render();
        const sheet = await openGoal(el);
        const diff = sheet.querySelector('mc-work-diff') as HTMLElement;
        (button(diff, 'Show what it changed') as HTMLButtonElement).click();
        await settle();
        const form = sheet.querySelector('mc-verdict-form') as HTMLElement;
        (button(form, 'Approve') as HTMLButtonElement).click();
        await settle();
        expect(backend.bodyOf(`POST /teams/${team.id}/goals/3/review`)).toEqual({
          verdict: 'approve',
          spec: 'ok',
          head: MOVED3,
        });
        expect(sheet.querySelector('.final-moved')).toBeNull();
      });

      it("stands in at another stage's place, never while its work goes on", async () => {
        goals = [
          atStage({
            at: { stage: 'reviewer', reviewer: 'role', by: 'frontend', round: 2, child: 11 },
            verdicts: [],
          }),
        ];
        tasks = [
          task(10, 'done', { goalId: 3 }),
          task(11, 'in_progress', { goalId: 3, class: 'review', reviewOfGoal: 3 }),
        ];
        const el = await render();
        expect(laneHead(lanes(el)[0])).toContain('In its final review');
        const sheet = await openGoal(el);
        const final = sheet.querySelector('.final') as HTMLElement;
        expect(text(final)).toContain('At review stage reviewer, with Frontend · round 2');
        expect(text(final)).toContain('#11 its review task · In progress');
        expect(text(sheet.querySelector('mc-verdict-form .note'))).toBe(
          'It waits for Frontend at this stage; your verdict counts in their place.',
        );
        (final.querySelector('button.link') as HTMLButtonElement).click();
        await settle();
        expect(text(taskSheet(el).querySelector('.title'))).toBe('#11 Task 11');
      });

      it('holds your verdict while its work is under way again', async () => {
        goals = [atStage()];
        tasks = [task(10, 'done', { goalId: 3 }), task(12, 'in_progress', { goalId: 3 })];
        const el = await render();
        const sheet = await openGoal(el);
        expect(text(sheet.querySelector('.final'))).toContain(
          'Its work is under way again: its review goes on once that has ended.',
        );
        expect(sheet.querySelector('mc-verdict-form')).toBeNull();
      });

      it('says how a goal was finished', async () => {
        goals = [
          goal(4, {
            title: 'Last sign-in',
            status: 'done',
            endedAt: 9,
            base: BASE3,
            report: 'It shows the last sign-in.',
            review: { ...atStage().review!, state: 'approved', approvedAt: 7 },
            finish: {
              step: 'merge',
              merged: true,
              target: 'main',
              commit: HEAD3,
              at: 8,
              by: 'lead',
            },
          }),
          goal(5, {
            title: 'Onboarding',
            status: 'done',
            endedAt: 10,
            finish: {
              step: 'pr',
              target: 'main',
              pullRequest: 'https://github.com/o/r/pull/7',
              at: 9,
              by: 'lead',
            },
          }),
        ];
        const el = await render();
        const titles = [...el.querySelectorAll('section.lane .goal-title')] as HTMLButtonElement[];
        // Ended goals come newest first.
        expect(titles.map(text)).toEqual(['#5 Onboarding', '#4 Last sign-in']);
        titles[1].click();
        await settle();
        expect(text(goalSheet(el).querySelector('.finish p'))).toBe(
          `Merged into main at ${HEAD3.slice(0, 12)}: Mother Claude found it there.`,
        );
        expect(text(goalSheet(el).querySelector('.report'))).toContain(
          'It shows the last sign-in.',
        );
        titles[0].click();
        await settle();
        expect(text(goalSheet(el).querySelector('.finish p'))).toBe(
          'A pull request against main, as the lead named it:',
        );
        expect(text(goalSheet(el).querySelector('.finish .mono'))).toBe(
          'https://github.com/o/r/pull/7',
        );
        // Its plan was approved before Mother Claude kept the commit: no change to read.
        expect(goalSheet(el).querySelector('mc-work-diff')).toBeNull();
      });

      it('resumes a team whose gate Mother Claude runs once you confirm its command', async () => {
        const SHA = 'a'.repeat(64);
        let view: TeamView = {
          ...team,
          stopped: true,
          integration: { gate: 'npm test', gateRunner: 'auto' },
        };
        backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: view }));
        backend.routes.set(`/teams/${team.id}/resume`, (_m, body) => {
          if ((body as { acceptCommand?: string }).acceptCommand !== SHA) {
            return {
              status: 409,
              body: {
                error: {
                  code: 'confirm_command',
                  message: 'Read the command, and confirm it only if you trust it.',
                  command: 'npm test',
                  sha256: SHA,
                },
              },
            };
          }
          view = { ...view, stopped: false };
          return { status: 200, body: view };
        });
        asDesktop();
        const el = await render();
        await settle();
        (button(el, 'Resume') as HTMLButtonElement).click();
        await settle();
        expect(backend.bodyOf(`POST /teams/${team.id}/resume`)).toEqual({});
        const confirmBox = el.querySelector('mc-gate-confirm') as HTMLElement;
        expect(text(confirmBox.querySelector('pre.cmd'))).toBe('npm test');
        expect(el.querySelector('.notice.error')).toBeNull();
        // Cancelled: nothing is sent; confirmed: its SHA-256 goes back.
        (button(confirmBox, 'Cancel') as HTMLButtonElement).click();
        await settle();
        expect(el.querySelector('mc-gate-confirm')).toBeNull();
        (button(el, 'Resume') as HTMLButtonElement).click();
        await settle();
        const box = el.querySelector('mc-gate-confirm') as HTMLElement;
        (button(box, 'Run it and resume the team') as HTMLButtonElement).click();
        await settle();
        expect(backend.bodyOf(`POST /teams/${team.id}/resume`)).toEqual({ acceptCommand: SHA });
        expect(el.querySelector('mc-gate-confirm')).toBeNull();
        expect(button(el, 'Stop the team')).toBeDefined();
      });
    });
  });

  describe('what needs you', () => {
    const text = (e: Element | null | undefined) =>
      (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    const button = (root: Element, label: string) =>
      [...root.querySelectorAll('button, a')].find((b) => text(b) === label) as
        HTMLButtonElement | undefined;
    const needs = (el: HTMLElement) => [...el.querySelectorAll('mc-team-needs li.need')];
    const need = (el: HTMLElement, kind: string) =>
      el.querySelector(`mc-team-needs li.need[data-kind="${kind}"]`) as HTMLElement;
    const answer = (el: HTMLElement, kind: string) =>
      need(el, kind).querySelector('[name="answer"]') as HTMLButtonElement;
    const request: RoleRequest = {
      id: 1,
      byRole: 'lead',
      role: {
        id: 'docs',
        title: 'Docs writer',
        description: 'Keeps the user guide current.',
        charter: 'Update docs/guide for each finished feature.',
        paths: ['docs/guide/**'],
        permissionMode: 'acceptEdits',
        model: 'sonnet',
        effort: 'medium',
        worktree: true,
      },
      why: 'Nobody keeps the guide current.',
      createdAt: Date.now() - 3 * 60_000,
    };
    const waiting: TeamView = {
      ...team,
      roles: [
        ...team.roles,
        role({ id: 'scout', title: 'Scout', state: 'stopped', lastError: 'claude exited (1)' }),
      ],
      roleRequests: [request],
      needs: [
        {
          kind: 'plan',
          since: Date.now() - 9 * 60_000,
          title: 'Password reset',
          detail: 'The lead asks you to approve the plan of goal 2.',
          goal: 2,
        },
        {
          kind: 'question',
          since: Date.now() - 5 * 60_000,
          title: 'Task 3',
          detail: 'Task 3 needs a decision from you: «Which API?».',
          task: 3,
          role: 'frontend',
        },
        {
          kind: 'roleRequest',
          since: request.createdAt,
          title: 'Docs writer',
          detail: 'The lead asks for a Docs writer role (docs): grant or decline it.',
          role: 'docs',
          request: 1,
        },
        {
          kind: 'roleWaits',
          since: Date.now() - 12 * 60_000,
          title: 'Backend',
          detail: 'The Backend role has waited to start for 12 min: your limit.',
          role: 'backend',
        },
        {
          kind: 'roleFailed',
          title: 'Scout',
          detail: 'The Scout role could not start: claude exited (1)',
          role: 'scout',
        },
      ],
    };

    beforeEach(() => {
      goals = [goal(2, { title: 'Password reset', status: 'planning', askedAt: 5 })];
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: waiting }));
    });

    it('comes first, oldest first, each with the way to answer it', async () => {
      const el = await render(true);
      const first = el.querySelector('mc-team-needs, mc-team-roster');
      expect(first?.tagName.toLowerCase()).toBe('mc-team-needs');
      expect(text(el.querySelector('mc-team-needs h2'))).toBe('Needs you 5');
      const plan = text(need(el, 'plan'));
      expect(plan).toContain('Password reset');
      expect(plan).toContain('The lead asks you to approve the plan of goal 2.');
      // Oldest first; what has no start (a failure) last.
      expect(needs(el).map((n) => text(n.querySelector('.badge')))).toEqual([
        'Role waits',
        'Plan to approve',
        'Question',
        'Role asked for',
        'Role could not start',
      ]);
      expect(needs(el).map((n) => text(n.querySelector('[name="answer"]')))).toEqual([
        'Capacity',
        'Read the plan',
        'Answer it',
        'Grant or decline',
        'Start it again',
      ]);
      // A role that waits for room is answered on Capacity.
      const capacity = need(el, 'roleWaits').querySelector('a[name="answer"]') as HTMLAnchorElement;
      expect(capacity.getAttribute('href')).toBe('/teams/capacity');
    });

    it('opens the plan, the question and starts a role that could not start', async () => {
      backend.routes.set(`/teams/${team.id}/roles/scout/start`, () => ({
        status: 200,
        body: { state: 'started', sessionId: 'b2c3d4e5-0000-4000-8000-00000000a009' },
      }));
      const el = await render();
      answer(el, 'plan').click();
      await settle();
      const goalSheet = el.querySelector('mc-goal-sheet') as HTMLElement;
      expect(text(goalSheet)).toContain('Approve the plan');
      answer(el, 'question').click();
      await settle();
      expect(text(el.querySelector('mc-task-sheet'))).toContain('Which API?');
      answer(el, 'roleFailed').click();
      await settle();
      expect(backend.calls).toContain(`POST /teams/${team.id}/roles/scout/start`);
    });

    it("opens a goal's sheet at its questions when the lead asks about the goal", async () => {
      goals = [
        goal(2, {
          title: 'Password reset',
          status: 'planning',
          questions: [
            {
              id: 1,
              text: 'Which mail provider?',
              options: ['Postmark', 'SES'],
              why: 'It decides the templates.',
              recommended: 1,
              askedAt: Date.now() - 4 * 60_000,
              askedBy: 'lead',
            },
          ],
        }),
      ];
      backend.routes.set(`/teams/${team.id}`, () => ({
        status: 200,
        body: {
          ...team,
          needs: [
            {
              kind: 'question',
              since: Date.now() - 4 * 60_000,
              title: 'Password reset',
              detail: 'The lead asks you about goal 2: «Which mail provider?».',
              goal: 2,
            },
          ],
        } satisfies TeamView,
      }));
      const el = await render(true);
      expect(text(answer(el, 'question'))).toBe('Answer it');
      answer(el, 'question').click();
      await settle();
      const sheet = el.querySelector('mc-goal-sheet') as HTMLElement;
      expect(
        text(sheet.querySelector('mc-goal-questions .question[data-question="1"] .text')),
      ).toBe('Which mail provider?');
      expect((sheet.querySelector('dialog') as HTMLDialogElement).open).toBe(true);
      expect(el.querySelector<HTMLDialogElement>('mc-task-sheet dialog')?.open ?? false).toBe(
        false,
      );
    });

    it('grants a role the lead asks for, or declines it, with what you tell the lead', async () => {
      const granted: TeamView = {
        ...team,
        roles: [...team.roles, role({ id: 'docs', title: 'Docs writer', state: 'notStarted' })],
      };
      backend.routes.set(`/teams/${team.id}/role-requests/1`, (_m, body) => {
        const allow = (body as { allow: boolean }).allow;
        return { status: 200, body: allow ? granted : team };
      });
      const el = await render();
      answer(el, 'roleRequest').click();
      await settle();
      const sheet = el.querySelector('mc-role-request-sheet') as HTMLElement;
      const said = text(sheet);
      expect(said).toContain('The lead asks for a role');
      expect(said).toContain('Docs writer');
      expect(said).toContain('Nobody keeps the guide current.');
      expect(said).toContain('It works in the home folder, in a worktree of its own.');
      expect(said).toContain('It may change docs/guide/**.');
      // (What the lead names is a default, and is said to be one.)
      expect(said).toContain(
        'where they say nothing, Sonnet · medium. It works in the acceptEdits',
      );
      const reason = sheet.querySelector('textarea[name="request-reason"]') as HTMLTextAreaElement;
      reason.value = '  Keep it short. ';
      reason.dispatchEvent(new Event('input'));
      fixture.detectChanges();
      (button(sheet, 'Add the role') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/role-requests/1`)).toEqual({
        allow: true,
        reason: 'Keep it short.',
      });
      // The team as it is now: the role joined, nothing waits.
      expect(el.querySelector('mc-team-needs li')).toBeNull();
      expect(text(el.querySelector('mc-role-request-sheet'))).not.toContain('Add the role');
      expect([...el.querySelectorAll('.role')].map((r) => text(r))).toContainEqual(
        expect.stringContaining('Docs writer'),
      );
    });

    it('says a request answered elsewhere is no longer open', async () => {
      const el = await render();
      answer(el, 'roleRequest').click();
      await settle();
      const socket = await goLive(backend);
      socket.frame({ t: 'teams', team: { ...waiting, roleRequests: undefined, needs: [] } });
      await settle();
      const sheet = el.querySelector('mc-role-request-sheet') as HTMLElement;
      expect(text(sheet)).toContain('This request is no longer open: it was answered.');
      expect(el.querySelector('mc-team-needs li')).toBeNull();
    });

    it('says which request of a role is done, as this screen shows it', async () => {
      const since = Date.now() - 60_000;
      const outside: TeamView = {
        ...team,
        needs: [
          {
            kind: 'outside',
            since,
            title: 'The film',
            detail: 'The Frontend role asks you: «Sign off the script: http://pc.local/films/a»',
            task: 3,
            role: 'frontend',
          },
        ],
      };
      const film = `/teams/${team.id}/tasks/3`;
      const message =
        'Task 3 asks something else of you by now: «Sign off the film.». Say so once that is done.';
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: outside }));
      backend.routes.set(film, () => ({
        status: 409,
        body: { error: { code: 'task_conflict', message } },
      }));
      const el = await render();
      button(need(el, 'outside'), 'Done')?.click();
      await settle();
      expect(backend.bodyOf(`PATCH ${film}`)).toEqual({ later: 'now', toldAt: since });
      expect(text(need(el, 'outside').querySelector('[role="alert"]'))).toContain(
        'Sign off the film.',
      );
    });

    it('shows the role a stalled need is about: quiet, silent, asked for its result', async () => {
      const now = Date.now();
      const stalled: TeamView = {
        ...team,
        roles: team.roles.map((r) =>
          r.id === 'lead'
            ? { ...r, quietSince: now - 24 * 60_000 }
            : r.id === 'frontend'
              ? { ...r, silentSince: now - 7 * 60_000 }
              : r,
        ),
        needs: [
          {
            kind: 'stalled',
            since: now - 24 * 60_000,
            title: 'Lead',
            detail:
              'The Lead role has sat idle for 24 min, though Mother Claude reminded it of what waits for it: Plan goal 2 «Password reset».',
            role: 'lead',
            goal: 2,
          },
        ],
      };
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: stalled }));
      tasks = [
        task(3, 'in_progress', {
          claimedBy: 'b2c3d4e5-0000-4000-8000-00000000a002',
          resultAskedAt: now - 3 * 60_000,
        }),
      ];
      const el = await render();
      await settle();
      expect(text(need(el, 'stalled').querySelector('.badge'))).toBe('Stalled');
      expect(text(answer(el, 'stalled'))).toBe('See the role');

      const card = (id: string) => el.querySelector(`[data-role="${id}"]`) as HTMLElement;
      // The lead sits quiet with work of its own; the frontend, asked for
      // the result of the task it is on, is silent in its turn.
      expect(text(card('lead').querySelector('.quiet'))).toMatch(
        /^Quiet with work of its own for 24m \d\ds$/,
      );
      expect(card('lead').querySelector('.asked')).toBeNull();
      expect(text(card('frontend').querySelector('.asked'))).toBe('Asked for its result 3m ago');
      expect(text(card('frontend').querySelector('.quiet'))).toMatch(
        /^No sign of life in its turn for 7m \d\ds$/,
      );
      // A role quiet a moment only says nothing.
      expect(card('backend').querySelector('.quiet')).toBeNull();

      answer(el, 'stalled').click();
      await settle();
      expect(document.activeElement).toBe(card('lead'));

      // From the Teams page's link: the same card.
      (document.activeElement as HTMLElement).blur();
      query.next(convertToParamMap({ role: 'lead' }));
      await settle();
      expect(document.activeElement).toBe(card('lead'));
    });

    it('opens what the address asks for: a goal, a task, a role request', async () => {
      query.next(convertToParamMap({ request: '1' }));
      const el = await render();
      await settle();
      expect(text(el.querySelector('mc-role-request-sheet'))).toContain('Docs writer');
      query.next(convertToParamMap({ goal: '2' }));
      await settle();
      expect(text(el.querySelector('mc-goal-sheet'))).toContain('Approve the plan');
      query.next(convertToParamMap({ task: '3' }));
      await settle();
      expect(text(el.querySelector('mc-task-sheet'))).toContain('Which API?');
    });

    it("confirms the gate's command as it is, or gives the gate to the lead", async () => {
      const SHA = 'b'.repeat(64);
      const gate: TeamView = {
        ...team,
        integration: { gate: 'npm test', gateRunner: 'auto' },
        needs: [
          {
            kind: 'gate',
            title: 'npm test',
            detail:
              'Mother Claude runs this command on each finished task, and it is not the one confirmed for the team: confirm it, or give the gate back to the lead.',
          },
        ],
      };
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: gate }));
      backend.routes.set(`/teams/${team.id}/settings`, (_m, body) => {
        const b = body as Record<string, unknown>;
        if (Object.keys(b).length === 0) {
          return {
            status: 409,
            body: {
              error: {
                code: 'confirm_command',
                message: 'Read the command, and confirm it only if you trust it.',
                command: 'npm test',
                sha256: SHA,
              },
            },
          };
        }
        return { status: 200, body: { ...gate, needs: undefined } };
      });
      asDesktop();
      const el = await render();
      expect(text(need(el, 'gate'))).toContain('npm test');
      answer(el, 'gate').click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/settings`)).toEqual({});
      const box = el.querySelector('mc-gate-confirm') as HTMLElement;
      expect(text(box.querySelector('pre.cmd'))).toBe('npm test');
      (button(box, 'Confirm the command') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/settings`)).toEqual({ acceptCommand: SHA });
      expect(el.querySelector('mc-gate-confirm')).toBeNull();
      expect(el.querySelector('mc-team-needs li')).toBeNull();

      // Given back to the lead instead.
      fixture.destroy();
      const again = await render();
      (button(need(again, 'gate'), 'Give the gate to the lead') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`PATCH /teams/${team.id}/settings`)).toEqual({
        integration: { gateRunner: null, gateMinutes: null },
      });
    });
  });

  describe('pausing the team', () => {
    const text = (e: Element | null | undefined) =>
      (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    const button = (root: Element, label: string) =>
      [...root.querySelectorAll('button')].find((b) => text(b) === label) as
        HTMLButtonElement | undefined;
    const named = (el: HTMLElement, name: string) =>
      el.querySelector(`button[name="${name}"]`) as HTMLButtonElement | null;
    /** The frontend runs a step, with a background agent and two messages
     * queued behind its turn; the backend waits for an answer. */
    const working = [
      {
        role: 'frontend',
        title: 'Frontend',
        preview: {
          session: 'b2c3d4e5-0000-4000-8000-00000000a002',
          name: 'shop/frontend',
          can: true,
          channel: 'owned',
          working: true,
          waiting: false,
          step: { tool: 'Bash', detail: 'npm test', since: Date.now() - 65_000, more: 0 },
          moment: 'afterStep',
          agents: [{ label: 'Check the forms', since: Date.now() - 120_000 }],
          workflows: [],
          shells: [],
          canStopBackground: true,
          scheduled: 0,
          queued: 2,
          confirm: true,
        },
      },
      {
        role: 'backend',
        title: 'Backend',
        preview: {
          session: 'b2c3d4e5-0000-4000-8000-00000000a003',
          name: 'shop/backend',
          can: true,
          channel: 'owned',
          working: true,
          waiting: true,
          moment: 'now',
          agents: [],
          workflows: [],
          shells: [],
          canStopBackground: true,
          scheduled: 0,
          queued: 0,
          confirm: true,
        },
      },
    ];

    it('shows what works first, pauses after each step, and goes on', async () => {
      let view: TeamView = team;
      backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: view }));
      backend.routes.set(`/teams/${team.id}/pause`, (_m, body) => {
        const b = body as { now?: boolean; confirmed?: boolean };
        if (!b.confirmed) {
          return {
            status: 409,
            body: {
              error: {
                code: 'confirm_pause',
                message: "Work runs in the team's sessions: confirm to pause it.",
                roles: working,
              },
            },
          };
        }
        view = {
          ...team,
          paused: {
            since: Date.now() - 5_000,
            by: 'Desktop',
            ...(b.now ? { now: true } : { pausing: ['frontend'] }),
          },
          roles: team.roles.map((r) =>
            r.id === 'frontend'
              ? { ...r, paused: b.now ? 'paused' : 'pausing' }
              : r.id === 'lead'
                ? { ...r, paused: 'paused' }
                : r,
          ),
        };
        return { status: 200, body: view };
      });
      backend.routes.set(`/teams/${team.id}/unpause`, () => {
        view = team;
        return { status: 200, body: view };
      });
      const el = await render();
      expect(named(el, 'go-on')).toBeNull();
      named(el, 'pause')?.click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/pause`)).toEqual({});
      expect(el.querySelector('.notice.error')).toBeNull();
      const sheet = el.querySelector('mc-team-pause-sheet') as HTMLElement;
      const front = sheet.querySelector('li.ask[data-role="frontend"]') as HTMLElement;
      expect(text(front)).toContain('Frontend');
      expect(text(front)).toContain('Bash npm test');
      expect(text(front)).toContain('running for');
      expect(text(front)).toContain('Check the forms');
      expect(text(front.querySelector('[data-test="queued"]'))).toContain(
        'The 2 messages waiting behind its turn are held',
      );
      const back = sheet.querySelector('li.ask[data-role="backend"]') as HTMLElement;
      expect(text(back)).toContain('It waits for an answer');
      expect(text(sheet)).toContain('Background agents and workflows finish their work');

      // Cancelled: nothing more is sent.
      button(sheet, 'Cancel')?.click();
      await settle();
      expect(sheet.querySelector('li.ask')).toBeNull();
      expect(backend.calls.filter((c) => c === `POST /teams/${team.id}/pause`).length).toBe(1);

      // Paused once each step is done.
      named(el, 'pause')?.click();
      await settle();
      (sheet.querySelector('[data-act="after-step"]') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/pause`)).toEqual({
        now: false,
        confirmed: true,
      });
      expect(sheet.querySelector('li.ask')).toBeNull();
      const banner = el.querySelector('.notice.paused') as HTMLElement;
      expect(text(banner)).toContain('Paused by Desktop');
      expect(text(banner)).toContain('Still finishing their step: Frontend.');
      expect(text(el.querySelector('mc-page-head'))).toContain('paused');
      const badges = [...el.querySelectorAll('.role .badge[data-paused]')].map((b) =>
        b.getAttribute('data-paused'),
      );
      expect(badges).toEqual(['paused', 'pausing']);
      // A paused team starts nothing by hand: the waiting role offers no Start.
      const roles = [...el.querySelectorAll('.role')];
      expect(button(roles[2], 'Start')).toBeUndefined();
      expect(named(el, 'pause')).toBeNull();

      // Its steps cut off now.
      named(el, 'pause-now')?.click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/pause`)).toEqual({
        now: true,
        confirmed: true,
      });
      expect(text(el.querySelector('.notice.paused'))).not.toContain('Still finishing');
      expect(named(el, 'pause-now')).toBeNull();

      // It goes on.
      named(el, 'go-on')?.click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/unpause`)).toEqual({});
      expect(el.querySelector('.notice.paused')).toBeNull();
      expect(named(el, 'pause')).not.toBeNull();
      expect(el.querySelector('.role .badge[data-paused]')).toBeNull();
    });

    it('pauses at once when nothing works, and says why it cannot', async () => {
      let calls = 0;
      backend.routes.set(`/teams/${team.id}/pause`, () => {
        calls += 1;
        return calls === 1
          ? {
              status: 200,
              body: { ...team, paused: { since: Date.now(), by: 'Phone' } },
            }
          : {
              status: 409,
              body: {
                error: {
                  code: 'team_stopped',
                  message: 'The team is stopped: nothing of it runs to pause.',
                },
              },
            };
      });
      const el = await render(true);
      named(el, 'pause')?.click();
      await settle();
      expect(el.querySelector('mc-team-pause-sheet li.ask')).toBeNull();
      expect(text(el.querySelector('.notice.paused'))).toContain('Paused by Phone');
      expect(named(el, 'pause-now')).toBeNull();

      fixture.destroy();
      const again = await render();
      named(again, 'pause')?.click();
      await settle();
      expect(text(again.querySelector('.notice.error'))).toContain('The team is stopped');
    });
  });
});
