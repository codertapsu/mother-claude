import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import {
  RoleView,
  TeamGoal,
  TeamTask,
  TeamView,
  mergeLine,
  startLine,
  unmerged,
  waitLine,
  waitsForBoard,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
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
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: [
    role({ id: 'lead', title: 'Lead', lead: true }),
    role({}),
    role({
      id: 'windows',
      title: 'Windows developer',
      machine: { spec: 'WIN-BOX', id: 'm1', name: 'WIN-BOX', unreachable: false },
      sessionId: 's-win',
      handing: 4,
    }),
  ],
  counts: {},
};

const BASE = 'b'.repeat(40);
const HEAD = 'a'.repeat(40);
const NEWEST = 'c'.repeat(40);

const task = (id: number, over: Partial<TeamTask> = {}): TeamTask => ({
  id,
  title: `Task ${id}`,
  goal: 'Do it',
  role: 'dev',
  priority: 2,
  status: 'todo',
  escalations: 0,
  createdAt: id,
  updatedAt: id,
  createdBy: 'lead',
  goalId: 1,
  ...over,
});

const finished = task(2, {
  status: 'done',
  work: { base: BASE, head: HEAD },
  start: { tip: BASE, from: BASE },
  merge: { state: 'waiting', commit: HEAD, at: 5 },
});
const next = task(3, {
  dependsOn: [2],
  wait: { kind: 'merge', on: [2] },
  blocked: 'Waits for the work of task 2 to be merged.',
});
const running = task(4, {
  status: 'in_progress',
  start: {
    tip: NEWEST,
    from: BASE,
    commands: [`git branch mother-claude/kept/dev-4`, `git reset --hard ${NEWEST}`],
  },
});

const goal: TeamGoal = {
  id: 1,
  title: 'Sign-in',
  status: 'active',
  createdBy: 'user (desktop)',
  createdAt: 1,
  updatedAt: 1,
};

describe('what a task starts from, and its merge, in words', () => {
  it('says what a finished task’s work waits for, and what waits with it', () => {
    expect(unmerged(finished)).toBe(true);
    expect(mergeLine(finished, [finished, next])).toBe(
      'Its work (aaaaaaaaaaaa) waits for the lead to merge it into the team’s code. Until then, task 3 cannot start.',
    );
    expect(mergeLine(finished)).toBe(
      'Its work (aaaaaaaaaaaa) waits for the lead to merge it into the team’s code.',
    );
    const at = (state: string, over: Partial<TeamTask> = {}) =>
      mergeLine({ ...finished, merge: { state, commit: HEAD, at: 6 }, ...over });
    expect(at('found')).toBe('Merged: the team’s code holds its work (aaaaaaaaaaaa).');
    expect(at('said')).toBe(
      'Merged as another commit, or not to be merged: the lead or you said so.',
    );
    // A newer version's state, a task open again, one with nothing to merge.
    expect(at('queued')).toBe('');
    expect(at('waiting', { status: 'todo' })).toBe('');
    expect(mergeLine({ ...finished, merge: undefined })).toBe('');
    expect(unmerged({ ...finished, merge: { state: 'queued', commit: HEAD, at: 6 } })).toBe(false);
  });

  it('says why what builds on it does not start, and that nobody unblocks it', () => {
    expect(waitLine(next)).toBe(
      'Waits for the lead to merge the work of task 2, which it builds on.',
    );
    expect(waitsForBoard(next)).toBe(true);
    expect(waitsForBoard({ ...next, wait: { kind: 'proposal' } })).toBe(false);
  });

  it('says which code a task starts from, and how its worktree gets there', () => {
    const code = 'The team’s newest code when it was handed out: cccccccccccc.';
    const from = (over: object, t: Partial<TeamTask> = {}) =>
      startLine({ ...running, start: { tip: NEWEST, from: BASE, ...over }, ...t });
    expect(startLine(running)).toBe(code);
    expect(from({})).toBe(`${code} Its role’s worktree held it already.`);
    expect(from({ set: true })).toBe(
      `${code} Mother Claude set its role’s copy on the other computer to it.`,
    );
    expect(from({ busy: true })).toBe(
      `${code} A merge was under way in its role’s worktree: the role ends that first.`,
    );
    expect(from({ commands: ['git reset --hard x'] }, { reviewOf: 2 })).toBe(
      'The commit it reviews: cccccccccccc.',
    );
    expect(startLine(next)).toBe('');
  });
});

describe('TeamComponent: the code a task starts from, and what waits for a merge', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let tasks: TeamTask[];

  beforeEach(() => {
    backend = new FakeBackend();
    tasks = [finished, next, running];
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
    const at = `/teams/${team.id}`;
    backend.routes.set(at, () => ({ status: 200, body: team }));
    backend.routes.set(`${at}/tasks`, () => ({ status: 200, body: { tasks } }));
    backend.routes.set(`${at}/messages`, () => ({ status: 200, body: { messages: [] } }));
    backend.routes.set(`${at}/goals`, () => ({ status: 200, body: { goals: [goal] } }));
    backend.routes.set(`${at}/decisions`, () => ({ status: 200, body: { decisions: [] } }));
    backend.routes.set(`${at}/tasks/2`, (_method, body) => {
      const merge = { state: 'said', commit: HEAD, at: 9 };
      tasks = [{ ...finished, updatedAt: 9, merge }, next, running];
      return (body as { merged?: boolean }).merged === true
        ? { status: 200, body: tasks[0] }
        : { status: 422, body: {} };
    });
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
  const render = async (phone = false) => {
    TestBed.inject(ViewportService).phone.set(phone);
    fixture = TestBed.createComponent(TeamComponent);
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const card = (el: HTMLElement, id: number) =>
    [...el.querySelectorAll('button.task')].find((b) =>
      text(b).startsWith(`#${id} `),
    ) as HTMLButtonElement;
  const chips = (el: HTMLElement, id: number) =>
    [...card(el, id).querySelectorAll('.badge')].map((b) => text(b));
  const openTask = async (el: HTMLElement, id: number) => {
    card(el, id).click();
    await settle();
    return el.querySelector('mc-task-sheet') as HTMLElement;
  };

  it('marks the finished work to be merged and what waits for it on the board', async () => {
    const el = await render();
    expect(chips(el, 2)).toContain('to be merged');
    expect(chips(el, 3)).toContain('waits for the merge of #2');
    expect(chips(el, 4)).not.toContain('to be merged');
    // The goal says that the lead has it to merge.
    (el.querySelector('section.lane[data-goal="1"] .goal-title') as HTMLButtonElement).click();
    await settle();
    const sheet = el.querySelector('mc-goal-sheet') as HTMLElement;
    expect(text(sheet.querySelector('.merges'))).toBe(
      'The lead merges the work of task 2: what builds on it waits for that, and so do the checks, the final review and the close of this goal.',
    );
    expect(text(sheet.querySelector('ul.tasks li'))).toBe('#2 Task 2 · Done · to be merged');
  });

  it('says it is merged once the person is sure, on a phone too', async () => {
    const el = await render(true);
    (el.querySelector('.status-pick select') as HTMLSelectElement).value = 'done';
    el.querySelector('.status-pick select')!.dispatchEvent(new Event('change'));
    await settle();
    const s = await openTask(el, 2);
    const merge = s.querySelector('.merge') as HTMLElement;
    expect(merge.dataset['merge']).toBe('waiting');
    expect(text(merge)).toContain('Until then, task 3 cannot start.');
    const said = merge.querySelector('button[name="merged"]') as HTMLButtonElement;

    const sure = vi.spyOn(window, 'confirm').mockReturnValue(false);
    said.click();
    await settle();
    expect(backend.calls).not.toContain(`PATCH /teams/${team.id}/tasks/2`);
    sure.mockReturnValue(true);
    said.click();
    await settle();
    const i = backend.calls.indexOf(`PATCH /teams/${team.id}/tasks/2`);
    expect(backend.bodies[i]).toEqual({ merged: true });
    const now = s.querySelector('.merge') as HTMLElement;
    expect(now.dataset['merge']).toBe('said');
    expect(now.querySelector('button')).toBeNull();
  });

  it('shows the code a task starts from, with what its role runs first', async () => {
    const el = await render();
    const s = await openTask(el, 4);
    const start = s.querySelector('.start-code') as HTMLElement;
    expect(text(start)).toContain('The team’s newest code when it was handed out: cccccccccccc.');
    expect([...start.querySelectorAll('.commands li')].map((li) => text(li))).toEqual([
      'git branch mother-claude/kept/dev-4',
      `git reset --hard ${NEWEST}`,
    ]);
    expect(s.querySelector('.merge')).toBeNull();
  });

  it('says what a task that waits builds on, with no way to unblock it by hand', async () => {
    const el = await render();
    const s = await openTask(el, 3);
    expect(text(s.querySelector('.notice'))).toBe(
      'Waits for the lead to merge the work of task 2, which it builds on.',
    );
    expect(text(s.querySelector('.deps li'))).toBe('#2 Task 2 · Done, to be merged');
    expect(s.querySelector('.deps .warn-line')).not.toBeNull();
    expect(text(s)).not.toContain('Unblock');
  });

  it('says that the next task’s code is on its way to a role elsewhere', async () => {
    const el = await render();
    const at = el.querySelector('mc-team-roster [data-role="windows"] .handing');
    expect(text(at)).toBe('The code of task #4 is on its way to WIN-BOX');
    expect(el.querySelectorAll('mc-team-roster .handing').length).toBe(1);
  });
});
