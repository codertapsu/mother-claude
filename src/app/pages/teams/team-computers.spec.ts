import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { FileSaverService } from '../../core/file-saver.service';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import { GateRun, GoalPackage, RoleView, TeamGoal, TeamTask, TeamView } from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { TeamComponent } from './team.component';

const PC = 'f'.repeat(32);
const HEAD = 'a'.repeat(40);

const lead: RoleView = {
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
  autostart: false,
  classes: [],
  queuedTasks: 0,
  guardDenials: 0,
};

const view = (over: Partial<TeamView> = {}): TeamView => ({
  id: 'tm_0123456789ab',
  project: '/w/shop',
  label: 'shop',
  templateId: 'software',
  templateName: 'Software',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {
    gateRunner: 'auto',
    checks: [
      { id: 'mac', title: 'On macOS', cmd: 'npm test', whole: true },
      { id: 'win', title: 'On Windows', cmd: 'npm test', machine: 'os:windows', whole: true },
    ],
  },
  idleStopMinutes: 30,
  reviews: true,
  roles: [lead],
  counts: {},
  checkMachines: [{ check: 'win', machine: PC, name: 'DESKTOP-PC' }],
  ...over,
});

const waiting = (over: Partial<GateRun> = {}): GateRun => ({
  run: 1,
  state: 'queued',
  cmd: 'npm test',
  queuedAt: 5,
  startedAt: 6,
  commit: HEAD,
  steps: [
    { check: 'mac', cmd: 'npm test', state: 'passed', exit: 0 },
    {
      check: 'win',
      cmd: 'npm test',
      state: 'queued',
      machine: PC,
      machineName: 'DESKTOP-PC',
      waits: { why: 'DESKTOP-PC is offline.', since: Date.now() - 12 * 60_000 },
    },
  ],
  ...over,
});

const goal = (gate: GateRun, over: Partial<TeamGoal> = {}): TeamGoal => ({
  id: 1,
  title: 'Sign-in',
  status: 'active',
  createdBy: 'user (desktop)',
  createdAt: 1,
  updatedAt: 1,
  review: {
    at: { stage: 'user', reviewer: 'user', round: 1 },
    state: 'open',
    head: HEAD,
    openedAt: 5,
    gate,
  },
  ...over,
});

describe('TeamComponent: checks on other computers', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let team: TeamView;
  let goals: TeamGoal[];
  let tasks: TeamTask[];
  const at = '/teams/tm_0123456789ab';

  beforeEach(() => {
    backend = new FakeBackend();
    team = view();
    goals = [goal(waiting())];
    tasks = [];
    useFakeServer(backend, [
      provideRouter([]),
      {
        provide: ActivatedRoute,
        useValue: {
          snapshot: { paramMap: convertToParamMap({ id: team.id }) },
          paramMap: of(convertToParamMap({ id: team.id })),
          queryParamMap: of(convertToParamMap({})),
        },
      },
    ]);
    const ok = (body: unknown) => ({ status: 200, body });
    backend.routes.set(at, () => ok(team));
    backend.routes.set(`${at}/tasks`, () => ok({ tasks }));
    backend.routes.set(`${at}/messages`, () => ok({ messages: [] }));
    backend.routes.set(`${at}/goals`, () => ok({ goals }));
    backend.routes.set(`${at}/decisions`, () => ok({ decisions: [] }));
  });

  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const settle = async () => {
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };
  const render = async () => {
    TestBed.inject(ViewportService).phone.set(false);
    fixture = TestBed.createComponent(TeamComponent);
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const button = (root: Element, label: string) =>
    [...root.querySelectorAll('button')].find((b) => text(b) === label) as HTMLButtonElement;
  const openGoal = async (el: HTMLElement) => {
    (el.querySelector('section.lane[data-goal="1"] .goal-title') as HTMLButtonElement).click();
    await settle();
    return el.querySelector('mc-goal-sheet') as HTMLElement;
  };

  it('says where its checks run, and why nothing can there now', async () => {
    let el = await render();
    const places = () => el.querySelector('.places') as HTMLDetailsElement;
    expect(text(places().querySelector('li'))).toBe('On Windows · DESKTOP-PC');
    expect(places().open).toBe(false);
    fixture.destroy();
    team = view({
      checkMachines: [{ check: 'win', machine: PC, name: 'DESKTOP-PC', whyNot: 'It is offline.' }],
    });
    el = await render();
    expect(places().open).toBe(true);
    expect(text(places().querySelector('.why'))).toBe('It is offline.');
  });

  it('shows a run by computer, and goes on without one that is off', async () => {
    const without = waiting({
      state: 'cancelled',
      endedAt: 9,
      steps: [
        waiting().steps![0],
        {
          check: 'win',
          cmd: 'npm test',
          state: 'cancelled',
          machine: PC,
          machineName: 'DESKTOP-PC',
          skippedBy: 'user (desktop)',
          note: 'DESKTOP-PC is offline.',
        },
      ],
    });
    backend.routes.set(`${at}/goals/1/gate/skip`, () => {
      goals = [goal(without, { updatedAt: 9 })];
      return { status: 200, body: goals[0] };
    });
    const el = await render();
    const s = await openGoal(el);
    const gate = () => s.querySelector('mc-task-gate') as HTMLElement;
    expect(text(gate().querySelector('.head .badge'))).toBe('Waits for DESKTOP-PC');
    const lanes = () =>
      [...gate().querySelectorAll('[data-lane]')].map((l) => text(l.querySelector('.lane-head')));
    expect(lanes()[1]).toBe('DESKTOP-PC');
    expect(text(gate().querySelector('.waits'))).toMatch(/^DESKTOP-PC is offline\. First tried/);
    // One gate at a time here has nothing to do with it.
    expect(text(gate())).not.toContain('Waits for its turn');
    // Nobody gives a verdict while it waits.
    expect(s.querySelector('mc-verdict-form')).toBeNull();

    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    button(gate(), 'Go on without DESKTOP-PC').click();
    await settle();
    expect(backend.calls).not.toContain(`POST ${at}/goals/1/gate/skip`);
    confirm.mockReturnValue(true);
    button(gate(), 'Go on without DESKTOP-PC').click();
    await settle();
    expect(confirm.mock.calls[1][0]).toContain('that is no pass, and the goal says for good');
    expect(backend.bodyOf(`POST ${at}/goals/1/gate/skip`)).toEqual({ machine: PC });
    const skipped = gate().querySelector('li[data-check="win"]') as HTMLElement;
    expect(text(skipped)).toContain(
      'Never ran: user (desktop) went on without DESKTOP-PC. DESKTOP-PC is offline.',
    );
    expect(skipped.querySelector('button')).toBeNull();
    expect(gate().querySelector('.waits')).toBeNull();
    expect(s.querySelector('mc-verdict-form')).not.toBeNull();
  });

  it('reads the log of a check there, and tells files on their way from a wait', async () => {
    const machine = { machine: PC, machineName: 'DESKTOP-PC' };
    goals = [
      goal(
        waiting({
          state: 'running',
          steps: [
            { check: 'mac', cmd: 'npm test', state: 'passed', exit: 0 },
            { check: 'win', cmd: 'npm test', state: 'running', there: 'run_1', ...machine },
          ],
        }),
      ),
    ];
    backend.routes.set(`${at}/goals/1/gate`, (_m, _b, url) => ({
      status: 200,
      body: {
        gate: goals[0].review?.gate,
        log: {
          from: 0,
          to: 3,
          size: 3,
          text: `log of ${url?.searchParams.get('check')}`,
          more: false,
        },
      },
    }));
    const el = await render();
    let s = await openGoal(el);
    // It still runs: what it printed so far is read there.
    const win = () => s.querySelector('li[data-check="win"]') as HTMLElement;
    button(win(), 'Its log').click();
    await settle();
    expect(backend.urls).toContain(`${at}/goals/1/gate?check=win`);
    expect(text(win().querySelector('pre.tail'))).toBe('log of win');
    fixture.destroy();

    // Its command passed; only what it made waits there.
    goals = [
      goal(
        waiting({
          steps: [
            {
              check: 'win',
              cmd: 'npm test',
              state: 'queued',
              exit: 0,
              coming: { files: 2, bytes: 3 << 20 },
              waits: { why: 'It passed, and its files are still there.', since: Date.now() },
              ...machine,
            },
          ],
        }),
      ),
    ];
    s = await openGoal(await render());
    expect(text(win())).toContain('the files it made are on their way here: 2 files, 3.0 MB.');
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    button(s, 'Go on without DESKTOP-PC').click();
    expect(confirm.mock.calls[0][0]).toContain('The check passed on DESKTOP-PC');
  });

  it('keeps the packages before your verdict: shown on the desktop, saved elsewhere', async () => {
    const pkg: GoalPackage = {
      check: 'win',
      title: 'The installer',
      machine: PC,
      machineName: 'DESKTOP-PC',
      run: 1,
      commit: HEAD,
      at: Date.now(),
      files: [{ path: 'out/app.msi', size: 2048, sha256: 'c'.repeat(64) }],
      note: 'Nothing is called out/*.exe.',
    };
    const passed = waiting({ state: 'passed', endedAt: 9 });
    goals = [goal(passed, { packages: [pkg] })];
    backend.routes.set(`${at}/goals/1/packages/win/1`, () => ({ status: 200, body: 'bytes' }));
    backend.routes.set(`${at}/goals/1/packages/win/1/reveal`, () => ({ status: 200, body: {} }));
    const saved: string[] = [];
    vi.spyOn(TestBed.inject(FileSaverService), 'download').mockImplementation((name) => {
      saved.push(name);
    });
    let s = await openGoal(await render());
    let card = s.querySelector('mc-goal-packages') as HTMLElement;
    const form = s.querySelector('mc-verdict-form') as HTMLElement;
    expect(card.compareDocumentPosition(form) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(text(card)).toContain('The installer');
    expect(text(card)).toContain('Made on DESKTOP-PC');
    expect(text(card.querySelector('.fname'))).toBe('app.msi');
    expect(text(card.querySelector('.file .muted'))).toBe('2.0 KB');
    expect(text(card)).toContain('Nothing is called out/*.exe.');
    expect(text(card)).not.toContain('Made of an earlier version');
    // A paired device saves it; only the desktop shows it in its folder.
    expect([...card.querySelectorAll('button')].map((b) => text(b))).toEqual(['Save', 'Copy']);
    button(card, 'Save').click();
    await settle();
    expect(saved).toEqual(['app.msi']);
    fixture.destroy();

    asDesktop({ hostOs: 'macos' });
    goals = [goal(passed, { packages: [{ ...pkg, commit: 'b'.repeat(40) }] })];
    s = await openGoal(await render());
    card = s.querySelector('mc-goal-packages') as HTMLElement;
    expect(text(card)).toContain('Made of an earlier version');
    const show = [...card.querySelectorAll('button')].find((b) => text(b).startsWith('Show in'));
    show!.click();
    await settle();
    expect(backend.calls).toContain(`POST ${at}/goals/1/packages/win/1/reveal`);
  });

  it('asks which computer runs a check, then for the commands, as the team resumes', async () => {
    team = view({ stopped: true });
    const asks: unknown[] = [];
    backend.routes.set(`${at}/resume`, (_m, body) => {
      asks.push(body);
      const b = body as { acceptCommand?: string; checkMachines?: Record<string, string> };
      const refuse = (code: string, message: string, extra: object) => ({
        status: 409,
        body: { error: { code, message, ...extra } },
      });
      if (!b.checkMachines) {
        return refuse('choose_computer', 'The check On Windows runs on any of two. Say which.', {
          check: 'win',
          computers: [
            { id: PC, name: 'DESKTOP-PC', online: true },
            { id: 'e'.repeat(32), name: 'Laptop', online: false },
          ],
        });
      }
      if (!b.acceptCommand) {
        return refuse('confirm_command', 'Confirm them.', {
          command: 'npm test\nnpm test',
          sha256: 'f'.repeat(64),
          commands: [
            { id: 'mac', title: 'On macOS', cmd: 'npm test' },
            {
              id: 'win',
              title: 'On Windows',
              cmd: 'npm test',
              computer: 'Laptop',
              machine: 'e'.repeat(32),
              files: ['out/*.msi'],
            },
          ],
        });
      }
      team = view({ checkMachines: [{ check: 'win', machine: 'e'.repeat(32), name: 'Laptop' }] });
      return { status: 200, body: team };
    });
    const el = await render();
    button(el, 'Resume').click();
    await settle();
    const choose = el.querySelector('mc-checks-ask .choose') as HTMLElement;
    expect(text(choose)).toContain('Say which.');
    const offered = [...choose.querySelectorAll('.pick')];
    expect(text(offered[0])).toBe('DESKTOP-PC');
    expect(text(offered[1])).toMatch(/^Laptop ?off now: its checks wait for it$/);
    expect(button(el, 'Use this computer').disabled).toBe(true);
    (choose.querySelectorAll('input[type="radio"]')[1] as HTMLInputElement).click();
    await settle();
    button(el, 'Use this computer').click();
    await settle();

    const items = [...el.querySelectorAll('mc-gate-confirm .checks li')].map((li) => [
      text(li.querySelector('.name')),
      text(li.querySelector('.where')),
      text(li.querySelector('pre.cmd')),
      text(li.querySelector('.files')),
    ]);
    expect(items[0][1]).toMatch(/^This \w+$/);
    expect(items[1]).toEqual(['On Windows', 'Laptop', 'npm test', 'Brings back: out/*.msi']);
    button(el, 'Run it and resume the team').click();
    await settle();
    expect(asks).toEqual([
      {},
      { checkMachines: { win: 'e'.repeat(32) } },
      { acceptCommand: 'f'.repeat(64), checkMachines: { win: 'e'.repeat(32) } },
    ]);
    expect(el.querySelector('mc-gate-confirm')).toBeNull();
    expect(text(el.querySelector('.places li'))).toBe('On Windows · Laptop');
  });

  it('names the computer a check that passed on a task ran on', async () => {
    tasks = [
      {
        id: 4,
        title: 'Login',
        goal: '',
        role: 'dev',
        priority: 2,
        status: 'done',
        escalations: 0,
        createdAt: 1,
        updatedAt: 1,
        createdBy: 'lead',
        goalId: 1,
        result: {
          summary: 'Done.',
          evidence: [
            { cmd: 'npm test', exit: 0, verified: true },
            { cmd: 'npm test', on: 'DESKTOP-PC', exit: 0, verified: true },
          ],
        },
      },
    ];
    const el = await render();
    [...el.querySelectorAll('button')].find((b) => text(b).includes('Login'))!.click();
    await settle();
    const runs = [...el.querySelectorAll('mc-task-sheet .evidence summary')].map((x) => text(x));
    expect(runs[0]).toMatch(/^npm test ?exit 0$/);
    expect(runs[1]).toMatch(/^npm test on DESKTOP-PC ?exit 0$/);
  });
});
