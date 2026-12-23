import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { ApiError } from '../../core/api.service';
import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import { commandToConfirm } from '../../core/team-checks';
import { GateRun, RoleView, TeamGoal, TeamTask, TeamView } from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { GateConfirmComponent } from './gate-confirm.component';
import { TeamComponent } from './team.component';

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'dev',
  title: 'Developer',
  lead: false,
  state: 'idle',
  sessionName: 'shop/dev',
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
  templateId: 'software',
  templateName: 'Software',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {
    gateRunner: 'auto',
    checks: [
      { id: 'build', title: 'The build', cmd: 'npm run build', whole: true },
      { id: 'e2e', cmd: 'npm run e2e', whole: true },
    ],
  },
  idleStopMinutes: 30,
  reviews: true,
  approvals: { plan: 'user' },
  roles: [role({ id: 'lead', title: 'Lead', lead: true }), role({})],
  counts: {},
};

const HEAD = 'a'.repeat(40);

const run = (over: Partial<GateRun> = {}): GateRun => ({
  run: 1,
  state: 'running',
  cmd: 'npm run build',
  queuedAt: 5,
  startedAt: 6,
  commit: HEAD,
  steps: [
    { check: 'build', cmd: 'npm run build', state: 'running' },
    { check: 'e2e', cmd: 'npm run e2e', state: 'queued' },
  ],
  ...over,
});

const goal = (over: Partial<TeamGoal> = {}): TeamGoal => ({
  id: 1,
  title: 'Sign-in',
  status: 'active',
  createdBy: 'user (desktop)',
  createdAt: 1,
  updatedAt: 1,
  base: 'b'.repeat(40),
  review: {
    at: { stage: 'lead', reviewer: 'lead', round: 1 },
    state: 'open',
    base: 'b'.repeat(40),
    head: HEAD,
    openedAt: 5,
    gate: run(),
  },
  ...over,
});

const task = (id: number): TeamTask => ({
  id,
  title: `Task ${id}`,
  goal: 'Do it',
  role: 'dev',
  priority: 2,
  status: 'done',
  escalations: 0,
  createdAt: id,
  updatedAt: id,
  createdBy: 'lead',
  goalId: 1,
});

describe('TeamComponent: the checks on a goal’s whole change', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let goals: TeamGoal[];

  beforeEach(() => {
    backend = new FakeBackend();
    goals = [goal()];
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
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: team }));
    backend.routes.set(`/teams/${team.id}/tasks`, () => ({
      status: 200,
      body: { tasks: [task(1)] },
    }));
    backend.routes.set(`/teams/${team.id}/messages`, () => ({
      status: 200,
      body: { messages: [] },
    }));
    backend.routes.set(`/teams/${team.id}/goals`, () => ({ status: 200, body: { goals } }));
    backend.routes.set(`/teams/${team.id}/decisions`, () => ({
      status: 200,
      body: { decisions: [] },
    }));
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
    [...root.querySelectorAll('button')].find((b) => text(b) === label) as
      HTMLButtonElement | undefined;
  /** Each check of a run: its state, its name and its command. */
  const steps = (root: Element) =>
    [...root.querySelectorAll('li[data-step]')].map((li) => [
      text(li.querySelector('.badge')),
      text(li.querySelector('.step-name')),
      text(li.querySelector('.mono')),
    ]);
  const openGoal = async (el: HTMLElement) => {
    (el.querySelector('section.lane[data-goal="1"] .goal-title') as HTMLButtonElement).click();
    await settle();
    return el.querySelector('mc-goal-sheet') as HTMLElement;
  };

  it('shows the run part by part, reads its log and stops it', async () => {
    backend.routes.set(`/teams/${team.id}/goals/1/gate`, (method) => {
      if (method === 'DELETE') {
        goals = [
          goal({
            updatedAt: 9,
            review: {
              ...goal().review!,
              gate: run({
                state: 'cancelled',
                endedAt: 9,
                note: 'cancelled by desktop',
                steps: [
                  { check: 'build', cmd: 'npm run build', state: 'cancelled' },
                  { check: 'e2e', cmd: 'npm run e2e', state: 'queued' },
                ],
              }),
            },
          }),
        ];
        return { status: 200, body: goals[0] };
      }
      return {
        status: 200,
        body: {
          gate: goals[0].review?.gate,
          log: { from: 0, to: 30, size: 30, text: '── whole: npm run build ──', more: false },
        },
      };
    });
    const el = await render();
    const s = await openGoal(el);
    const final = s.querySelector('.final') as HTMLElement;
    expect(text(final)).toContain(
      'Mother Claude runs the checks on its whole change first: its review opens once they pass.',
    );
    expect(text(final)).not.toContain('Mother Claude opens its review task.');
    const gate = final.querySelector('mc-task-gate') as HTMLElement;
    expect(text(gate.querySelector('.field-label'))).toBe(
      'The checks on its whole change, run by Mother Claude',
    );
    expect(steps(gate)).toEqual([
      ['Running', 'The build', 'npm run build'],
      ['Waits to run', 'e2e', 'npm run e2e'],
    ]);
    // Nobody gives a verdict while they run.
    expect(s.querySelector('mc-verdict-form')).toBeNull();

    vi.spyOn(window, 'confirm').mockReturnValue(true);
    button(gate, 'Stop the checks')!.click();
    await settle();
    expect(window.confirm).toHaveBeenCalledWith(
      'Stop the checks? Its final review goes on without them.',
    );
    expect(backend.calls).toContain(`DELETE /teams/${team.id}/goals/1/gate`);
    const after = s.querySelector('mc-task-gate') as HTMLElement;
    expect(text(after.querySelector('.head .badge'))).toBe('Stopped');
    // The check it never reached was not run.
    expect(steps(after)).toEqual([
      ['Stopped', 'The build', 'npm run build'],
      ['Not run', 'e2e', 'npm run e2e'],
    ]);
    expect(text(after)).toContain('cancelled by desktop');
    button(after, 'Show the whole log')!.click();
    await settle();
    expect(text(after.querySelector('pre.tail'))).toBe('── whole: npm run build ──');
    // Its review goes on: the verdict may be given now.
    expect(s.querySelector('mc-verdict-form')).not.toBeNull();
  });

  it('says a failure on the whole change is the lead’s to fix', async () => {
    goals = [
      goal({
        review: {
          ...goal().review!,
          state: 'changes',
          gate: run({
            state: 'failed',
            endedAt: 8,
            exit: 1,
            steps: [
              { check: 'build', cmd: 'npm run build', state: 'passed', exit: 0 },
              { check: 'e2e', cmd: 'npm run e2e', state: 'failed', exit: 1, tail: '1 failed' },
            ],
            commit: 'c'.repeat(40),
            together: [
              { team: 'shop', commit: 'a'.repeat(40), accepted: true },
              { mount: 'apps/pay', team: 'pay', commit: 'b'.repeat(40), accepted: true },
              { mount: 'apps/map', team: 'Map' },
            ],
          }),
        },
      }),
    ];
    const el = await render();
    const s = await openGoal(el);
    // It ran on several repositories put together: which version of each,
    // never the commit of Mother Claude's own.
    expect([...s.querySelectorAll('.together li')].map((l) => text(l))).toEqual([
      'shop: its own code (aaaaaaaaaaaa)',
      'apps/pay: pay, the version accepted (bbbbbbbbbbbb)',
      'apps/map: not in it, as nobody started Map',
    ]);
    expect(text(s.querySelector('mc-task-gate'))).not.toContain('cccccccccccc');
    expect(text(s.querySelector('.final .warn-line'))).toBe(
      'The checks failed on its whole change: the lead writes the fix tasks, and the checks run again once they have ended, then stage lead.',
    );
    const gate = s.querySelector('mc-task-gate') as HTMLElement;
    expect(steps(gate)).toEqual([
      ['Passed', 'The build', 'npm run build'],
      ['Failed', 'e2e', 'npm run e2e'],
    ]);
    const failed = gate.querySelector('li[data-step="failed"]') as HTMLElement;
    expect([...failed.querySelectorAll('.badge')].map((b) => text(b))).toEqual([
      'Failed',
      'exit 1',
    ]);
  });
});

describe('GateConfirmComponent', () => {
  it('lists every check with its command, the gate alone as before', () => {
    const asked = new ApiError('confirm', 409, 'http', 'confirm_command', undefined, undefined, {
      command: 'npm test\nnpm run lint',
      sha256: 'f'.repeat(64),
      commands: [
        { id: 'gate', title: '', cmd: 'npm test' },
        { id: 'lint', title: 'Lint', cmd: 'npm run lint' },
      ],
    });
    const c = commandToConfirm(asked)!;
    expect(c.commands).toEqual([
      { id: 'gate', cmd: 'npm test' },
      { id: 'lint', title: 'Lint', cmd: 'npm run lint' },
    ]);
    TestBed.configureTestingModule({});
    const f = TestBed.createComponent(GateConfirmComponent);
    f.componentRef.setInput('command', c);
    f.componentRef.setInput('label', 'Run them and start the team');
    f.detectChanges();
    const el = f.nativeElement as HTMLElement;
    const items = [...el.querySelectorAll('.checks li')].map((li) => [
      li.querySelector('.name')?.textContent?.trim(),
      li.querySelector('pre.cmd')?.textContent,
    ]);
    expect(items).toEqual([
      ['The gate', 'npm test'],
      ['Lint', 'npm run lint'],
    ]);
    // The gate alone: its command, as before.
    f.componentRef.setInput('command', { command: 'npm test', sha256: 'f'.repeat(64) });
    f.detectChanges();
    expect(el.querySelector('.checks')).toBeNull();
    expect(el.querySelector('pre.cmd')?.textContent).toBe('npm test');
  });
});
