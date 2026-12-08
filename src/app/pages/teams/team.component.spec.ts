import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { goLive, remoteSession } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { RoleView, TeamMessage, TeamTask, TeamView } from '../../core/teams';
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

  beforeEach(() => {
    backend = new FakeBackend();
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
        useValue: { snapshot: { paramMap: convertToParamMap({ id: team.id }) } },
      },
    ]);
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: team }));
    backend.routes.set(`/teams/${team.id}/tasks`, () => ({ status: 200, body: { tasks } }));
    backend.routes.set(`/teams/${team.id}/messages`, () => ({
      status: 200,
      body: { messages: [] },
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
});
