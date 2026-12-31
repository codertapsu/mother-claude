import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { goLive } from '../../core/mock/remote.testing';
import { RealtimeService } from '../../core/realtime.service';
import { DiffFile, RoleView, TeamTask, TeamView, VerdictDraft, WorkDiff } from '../../core/teams';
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
  integration: { gate: 'npm test', gateRunner: 'auto' },
  idleStopMinutes: 30,
  reviews: true,
  roles: [
    role({ id: 'lead', title: 'Lead', lead: true, worktree: false }),
    role({ id: 'frontend' }),
    role({
      id: 'reviewer',
      title: 'Reviewer',
      state: 'running',
      sessionId: 'b2c3d4e5-0000-4000-8000-00000000a005',
      permissionMode: 'default',
      worktree: false,
      readOnly: true,
    }),
  ],
  counts: { review: 1 },
};

const BASE = '9fceb02d0ae598e95dc970b74767f19372d61af8';
const ROUND_1 = '5d41402abc4b2a76b9719d911017c592ae7d1f3a';
const HEAD = 'c3a1e5f04b2d6e8f9a0b1c2d3e4f5a6b7c8d9e0f';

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

/** Task 2, finished by the frontend: its gate passed, the reviewer sent it
 * back once and reads it again (review task 8). */
const atReviewer = (): TeamTask[] => [
  task(2, 'review', {
    class: 'implement',
    result: { summary: 'Form done' },
    work: { base: BASE, head: HEAD },
    gate: {
      run: 2,
      state: 'passed',
      cmd: 'npm test',
      queuedAt: 10,
      startedAt: 10,
      endedAt: 75_010,
      commit: HEAD,
      exit: 0,
      tail: 'Tests  13 passed (13)',
      failedBefore: 1,
    },
    review: { stage: 'reviewer', reviewer: 'role', by: 'reviewer', round: 2, child: 8 },
    verdicts: [
      {
        at: 5,
        by: 'reviewer (reviewer)',
        stage: 'reviewer',
        round: 1,
        verdict: 'changes',
        spec: 'missing',
        summary: 'A locked account is not handled.',
        findings: [
          {
            severity: 'important',
            file: 'src/login.ts',
            line: 42,
            text: 'A locked account gets the cookie.',
          },
          { severity: 'minor', text: 'Test names say "should".' },
        ],
        cannotVerify: ['The cookie behind the proxy.'],
        head: ROUND_1,
      },
    ],
  }),
  task(8, 'in_progress', {
    title: 'Review task 2: Task 2',
    role: 'reviewer',
    class: 'review',
    reviewOf: 2,
    claimedBy: 'b2c3d4e5-0000-4000-8000-00000000a005',
  }),
];

describe('TeamComponent: reviews, the gate and what a task changed', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let tasks: TeamTask[];
  let view: TeamView;

  beforeEach(() => {
    backend = new FakeBackend();
    tasks = atReviewer();
    view = team;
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
    backend.routes.set(`/teams/${team.id}`, () => ({ status: 200, body: view }));
    backend.routes.set(`/teams/${team.id}/tasks`, () => ({ status: 200, body: { tasks } }));
    backend.routes.set(`/teams/${team.id}/messages`, () => ({
      status: 200,
      body: { messages: [] },
    }));
    backend.routes.set(`/teams/${team.id}/goals`, () => ({ status: 200, body: { goals: [] } }));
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
  const card = (el: HTMLElement, id: number) =>
    [...el.querySelectorAll('button.task')].find((c) => text(c).startsWith(`#${id} `)) as
      HTMLButtonElement | undefined;
  const sheet = (el: HTMLElement) => el.querySelector('mc-task-sheet') as HTMLElement;
  const type = (field: HTMLInputElement | HTMLTextAreaElement, value: string) => {
    field.value = value;
    field.dispatchEvent(new Event('input'));
    fixture.detectChanges();
  };

  it('nests a review under its task, out of the columns, with its stage', async () => {
    const el = await render();
    const columns = [...el.querySelectorAll('.column')];
    // In progress holds no card: the review task is under task 2, in review.
    expect(columns[2].querySelectorAll('button.task').length).toBe(0);
    expect(text(columns[2].querySelector('h3'))).toBe('In progress 0');
    expect(text(columns[3].querySelector('h3'))).toBe('Review 1');
    const nested = columns[3].querySelector('button.review-task') as HTMLButtonElement;
    expect(text(nested)).toBe('#8 its review · Reviewer In progress');
    const stage = [...(card(el, 2)?.querySelectorAll('.badge') ?? [])].find(
      (b) => text(b) === 'stage reviewer',
    ) as HTMLElement;
    expect(stage.title).toBe('Reviewer');

    // The review task's sheet names what it reviews.
    nested.click();
    await settle();
    expect(text(sheet(el).querySelector('.reviews'))).toBe('Reviews #2 Task 2');
    expect(sheet(el).querySelector('mc-work-diff')).toBeNull();
    const roleSelect = sheet(el).querySelectorAll('.grid select')[1] as HTMLSelectElement;
    expect(roleSelect.disabled).toBe(true);
    (sheet(el).querySelector('.reviews button') as HTMLButtonElement).click();
    await settle();
    expect(text(sheet(el).querySelector('.title'))).toBe('#2 Task 2');
  });

  it("shows a task's stage, its gate and the verdicts on its work", async () => {
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    const review = s.querySelector('mc-task-review') as HTMLElement;
    expect(text(review.querySelector('.stage'))).toContain(
      'At review stage reviewer, with Reviewer · round 2',
    );
    expect(text(review.querySelector('.stage'))).toContain('#8 its review task · In progress');

    const gate = s.querySelector('mc-task-gate') as HTMLElement;
    expect(text(gate.querySelector('.head'))).toBe(
      'The gate, run by Mother Claude Passed exit 0 run 2',
    );
    expect(text(gate.querySelector('.mono'))).toBe('npm test');
    expect(text(gate)).toContain('1m 15s');
    expect(text(gate.querySelector('pre.tail'))).toBe('Tests 13 passed (13)');
    expect(gate.querySelector('.badge.ok')).not.toBeNull();

    const verdict = review.querySelector('.verdict') as HTMLElement;
    expect(text(verdict.querySelector('.vhead'))).toContain(
      'Changes asked stage reviewer, round 1',
    );
    expect(text(verdict)).toContain('Misses something its task asks');
    expect(text(verdict)).toContain('A locked account is not handled.');
    expect([...verdict.querySelectorAll('.findings li')].map(text)).toEqual([
      'Important src/login.ts:42 A locked account gets the cookie.',
      'Minor Test names say "should".',
    ]);
    expect(text(verdict)).toContain('Could not check: The cookie behind the proxy.');

    // The reviewer gives its verdict here: you may only send it back or
    // accept it outright.
    expect(review.querySelector('.yours')).toBeNull();
    expect(button(s, 'Send back')).toBeDefined();
    expect(button(s, 'Accept outright')?.title).toBe('It ends its review at every stage.');
  });

  it("gives your verdict at the lead's stage", async () => {
    tasks = [
      task(2, 'review', {
        class: 'implement',
        work: { base: BASE, head: HEAD },
        review: { stage: 'lead', reviewer: 'lead', round: 1 },
      }),
    ];
    let sent: VerdictDraft | undefined;
    backend.routes.set(`/teams/${team.id}/tasks/2/review`, (_m, body) => {
      sent = body as VerdictDraft;
      tasks[0] = { ...tasks[0], status: 'todo', updatedAt: 9 };
      return { status: 200, body: tasks[0] };
    });
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    const form = s.querySelector('.yours') as HTMLElement;
    expect(text(form)).toContain(
      'It waits for the lead’s review here; your verdict counts as the lead’s.',
    );
    // The form takes the verdict: not Send back and Accept.
    expect(button(s, 'Send back')).toBeUndefined();
    expect(button(s, 'Accept')).toBeUndefined();

    const approve = button(form, 'Approve') as HTMLButtonElement;
    const changes = button(form, 'Ask for changes') as HTMLButtonElement;
    expect(approve.disabled).toBe(false);
    expect(changes.disabled).toBe(true);
    expect(text(form.querySelector('[role="status"]'))).toBe(
      'To ask for changes, add a critical or important finding, or say the work misses or exceeds its task.',
    );

    (button(form, 'Add a finding') as HTMLButtonElement).click();
    fixture.detectChanges();
    // A finding says what is wrong.
    expect(approve.disabled).toBe(true);
    expect(text(form.querySelector('[role="status"]'))).toBe('Say what is wrong in each finding.');
    type(form.querySelector('input[name="text-0"]') as HTMLInputElement, 'It logs the password.');
    await settle();
    expect(changes.disabled).toBe(false);
    expect(approve.disabled).toBe(false);
    const severity = form.querySelector('select[name="severity-0"]') as HTMLSelectElement;
    severity.value = 'critical';
    severity.dispatchEvent(new Event('change'));
    await settle();
    expect(approve.disabled).toBe(true);
    expect(text(form.querySelector('[role="status"]'))).toBe(
      'A critical finding must be fixed: ask for changes.',
    );
    type(form.querySelector('input[name="file-0"]') as HTMLInputElement, 'src/login.ts');
    type(form.querySelector('input[name="line-0"]') as HTMLInputElement, '7');
    type(form.querySelector('textarea[name="summary"]') as HTMLTextAreaElement, 'Not yet.');
    type(
      form.querySelector('textarea[name="cannot-verify"]') as HTMLTextAreaElement,
      'The proxy\n\n',
    );
    await settle();
    changes.click();
    await settle();
    // It names the commit its work was at when it was shown.
    expect(sent).toEqual({
      verdict: 'changes',
      spec: 'ok',
      summary: 'Not yet.',
      findings: [
        { severity: 'critical', text: 'It logs the password.', file: 'src/login.ts', line: 7 },
      ],
      cannotVerify: ['The proxy'],
      head: HEAD,
    });
    // Sent back: no verdict is asked any more.
    expect(s.querySelector('.yours')).toBeNull();
  });

  it('says when its work moved on while you were looking, and keeps your verdict', async () => {
    const SECOND = 'e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2e3f4';
    const THIRD = '0a1b2c3d4e5f60718293a4b5c6d7e8f901234567';
    tasks = [
      task(2, 'review', {
        class: 'implement',
        work: { base: BASE, head: HEAD },
        review: { stage: 'lead', reviewer: 'lead', round: 1 },
      }),
    ];
    const named: (string | undefined)[] = [];
    backend.routes.set(`/teams/${team.id}/tasks/2/review`, (_m, body) => {
      const d = body as VerdictDraft;
      named.push(d.head);
      if (d.head !== tasks[0].work?.head) {
        return {
          status: 409,
          body: {
            error: { code: 'work_moved', message: "Task 2's work moved on since it was read." },
          },
        };
      }
      tasks[0] = { ...tasks[0], status: 'done', updatedAt: 9 };
      return { status: 200, body: tasks[0] };
    });
    backend.routes.set(`/teams/${team.id}/tasks/2`, () => ({ status: 200, body: tasks[0] }));
    const socket = await goLive(backend);
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    const form = s.querySelector('.yours') as HTMLElement;
    const approve = () => button(form, 'Approve') as HTMLButtonElement;
    expect(s.querySelector('.moved')).toBeNull();

    // Its role finished it again while you looked: the sheet says so, and
    // the verdict waits until you read it again.
    tasks[0] = { ...tasks[0], work: { base: BASE, head: SECOND }, updatedAt: 5 };
    socket.frame({ t: 'teams', teamId: team.id, task: tasks[0] });
    await settle();
    expect(text(s.querySelector('.moved p'))).toBe(
      'This changed while you were looking: its work moved on from c3a1e5f04b2d to e5f6a7b8c9d0. Read what it changed again, then give your verdict on it as it is now.',
    );
    expect(approve().disabled).toBe(true);
    expect(text(form.querySelector('[role="status"]'))).toBe(
      'Read it again first: its work moved on while you were looking.',
    );
    (
      button(s.querySelector('.moved') as HTMLElement, 'I read it again') as HTMLButtonElement
    ).click();
    await settle();
    expect(s.querySelector('.moved')).toBeNull();
    expect(approve().disabled).toBe(false);

    // It moved again with no word to this page: the board refuses the
    // verdict, the sheet reads the task again, and what you typed stays.
    tasks[0] = { ...tasks[0], work: { base: BASE, head: THIRD }, updatedAt: 6 };
    type(form.querySelector('textarea[name="summary"]') as HTMLTextAreaElement, 'Looks right.');
    await settle();
    approve().click();
    await settle();
    expect(named).toEqual([SECOND]);
    expect(text(s.querySelector('.moved p'))).toContain(
      'moved on from e5f6a7b8c9d0 to 0a1b2c3d4e5f.',
    );
    expect(form.querySelector('[role="alert"]')).toBeNull();
    expect((form.querySelector('textarea[name="summary"]') as HTMLTextAreaElement).value).toBe(
      'Looks right.',
    );
    expect(approve().disabled).toBe(true);
    (
      button(s.querySelector('.moved') as HTMLElement, 'I read it again') as HTMLButtonElement
    ).click();
    await settle();
    approve().click();
    await settle();
    expect(named).toEqual([SECOND, THIRD]);
    expect((backend.bodyOf(`POST /teams/${team.id}/tasks/2/review`) as VerdictDraft).summary).toBe(
      'Looks right.',
    );
    expect(s.querySelector('.yours')).toBeNull();
  });

  it('says what the board said when it refuses a verdict for a move this page cannot see', async () => {
    tasks = [
      task(2, 'review', {
        class: 'implement',
        work: { base: BASE, head: HEAD },
        review: { stage: 'lead', reviewer: 'lead', round: 1 },
      }),
    ];
    backend.routes.set(`/teams/${team.id}/tasks/2/review`, () => ({
      status: 409,
      body: { error: { code: 'work_moved', message: "Task 2's work moved on since it was read." } },
    }));
    backend.routes.set(`/teams/${team.id}/tasks/2`, () => ({ status: 200, body: tasks[0] }));
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    const form = s.querySelector('.yours') as HTMLElement;
    (button(form, 'Approve') as HTMLButtonElement).click();
    await settle();
    expect(s.querySelector('.moved')).toBeNull();
    expect(text(form.querySelector('[role="alert"]'))).toBe(
      "Task 2's work moved on since it was read.",
    );
  });

  it('reads what a task changed: the summary first, a patch when a file opens', async () => {
    const asked: string[] = [];
    const files: DiffFile[] = [
      { path: 'src/login.ts', change: 'modified', added: 2, removed: 1 },
      { path: 'src/old.ts', from: 'src/older.ts', change: 'renamed', added: 0, removed: 0 },
    ];
    backend.routes.set(`/teams/${team.id}/tasks/2/diff`, (_m, _b, url) => {
      asked.push(url?.search ?? '');
      const file = url?.searchParams.get('file');
      const since = url?.searchParams.get('from') === 'lastReview';
      const body: WorkDiff = {
        task: 2,
        git: true,
        base: since ? ROUND_1 : BASE,
        head: HEAD,
        commits: since ? 1 : 3,
        files: (since ? files.slice(0, 1) : files).map((f) =>
          file === f.path ? { ...f, patch: '@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n' } : f,
        ),
        filesTotal: since ? 1 : 2,
        added: 2,
        removed: 1,
        ...(since ? { from: 'lastReview', notes: ['What changed since its last verdict.'] } : {}),
      };
      return { status: 200, body };
    });
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const diff = sheet(el).querySelector('mc-work-diff') as HTMLElement;
    // Nothing is read until it is asked for.
    expect(asked).toEqual([]);
    (button(diff, 'Show what it changed') as HTMLButtonElement).click();
    await settle();
    expect(asked).toEqual(['?max=0']);
    expect(text(diff.querySelector('.summary'))).toBe(
      `2 files +2 −1 3 commits ${BASE.slice(0, 12)}..${HEAD.slice(0, 12)}`,
    );
    const rows = [...diff.querySelectorAll('button.file')];
    expect(rows.map(text)).toEqual([
      'changed src/login.ts +2 −1',
      'renamed src/older.ts → src/old.ts +0 −0',
    ]);
    (rows[0] as HTMLButtonElement).click();
    await settle();
    expect(asked[1]).toBe('?file=src%2Flogin.ts');
    expect(rows[0].getAttribute('aria-expanded')).toBe('true');
    const patch = diff.querySelector('mc-diff-view') as HTMLElement;
    expect([...patch.querySelectorAll('.pline.add .ptext')].map(text)).toEqual(['c', 'd']);
    // Closed and opened again: read once.
    (rows[0] as HTMLButtonElement).click();
    await settle();
    (rows[0] as HTMLButtonElement).click();
    await settle();
    expect(asked.length).toBe(2);

    // With a verdict on it: what changed since.
    (button(diff, 'Since the last verdict') as HTMLButtonElement).click();
    await settle();
    expect(asked[2]).toBe('?from=lastReview&max=0');
    expect(text(diff)).toContain('What changed since its last verdict.');
    expect([...diff.querySelectorAll('button.file')].length).toBe(1);
  });

  it('lists each acceptance answer, and what Mother Claude read the work to change', async () => {
    tasks = [
      task(2, 'review', {
        acceptance: [
          'Wrong password answers 401',
          'Tests cover both cases',
          'A locked account answers 423',
        ],
        files: ['src/login.ts'],
        work: { base: BASE, head: HEAD },
        result: {
          summary: 'Form done',
          changedFiles: ['src/claimed.ts'],
          acceptance: [
            { item: 1, status: 'passed', note: 'login.test.ts: 2 passed' },
            { item: 2, status: 'failed' },
            { item: 3, status: 'blocked', note: 'No locked account in the test data.' },
            // The list changed since: its fourth is gone.
            { item: 4, status: 'notRun' },
          ],
          changed: {
            files: 3,
            added: 20,
            removed: 2,
            names: ['package.json', 'src/login.ts'],
            outside: ['package.json'],
            outsideTotal: 2,
            beside: true,
            meanwhile: [1],
          },
        },
      }),
    ];
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    const items = [...s.querySelectorAll('.acceptance li')];
    // Each criterion, its role's answer and what showed it.
    expect(
      items.map((li) => [
        text(li)
          .replace(text(li.querySelector('.badge')) + text(li.querySelector('.muted')), '')
          .trim(),
        li.querySelector('.badge')?.className,
        text(li.querySelector('.badge')),
        text(li.querySelector('.muted')),
      ]),
    ).toEqual([
      ['Wrong password answers 401', 'badge ok', 'Passed', 'login.test.ts: 2 passed'],
      ['Tests cover both cases', 'badge danger', 'Failed', ''],
      [
        'A locked account answers 423',
        'badge warn',
        'Blocked',
        'No locked account in the test data.',
      ],
      ['Criterion 4, no longer in its list', 'badge', 'Not run', ''],
    ]);
    expect(text(s.querySelector('.acceptance .faint'))).toBe(
      'The answers are its role’s, given when it finished.',
    );
    expect(text(s.querySelector('.beside'))).toBe(
      'Another role works in this folder too, so some of it may be its.',
    );
    expect(text(s.querySelector('.meanwhile'))).toBe(
      'Its role did task 1 meanwhile, so some of it may belong there.',
    );

    const changed = s.querySelector('.result .changed') as HTMLElement;
    expect(text(changed.querySelector('.field-label'))).toBe(
      'What it changed, read by Mother Claude',
    );
    expect(text(changed.querySelector('.small'))).toBe('3 files +20 −2');
    expect(text(changed.querySelector('.names'))).toBe('package.json, src/login.ts and 1 more');
    expect(text(changed.querySelector('.outside'))).toBe(
      'Not among the files its task names: package.json and 1 more',
    );
    // Mother Claude's read stands for the list its role gave.
    expect(text(s.querySelector('.result'))).not.toContain('src/claimed.ts');
  });

  it('says when a role gets its packet alone', async () => {
    tasks = [task(2, 'todo', { packetOnly: true }), task(3, 'todo')];
    const el = await render();
    card(el, 2)?.click();
    await settle();
    expect(text(sheet(el).querySelector('[data-packet-only]'))).toBe(
      'Its role gets this packet alone: not the goal, nor what the tasks before it found.',
    );
    card(el, 3)?.click();
    await settle();
    expect(sheet(el).querySelector('[data-packet-only]')).toBeNull();
  });

  it('says a finished task changed nothing, and lists criteria nobody answered', async () => {
    tasks = [
      task(2, 'review', {
        acceptance: ['It answers 401'],
        work: { base: BASE, head: BASE },
        result: { summary: 'Nothing to do', changed: { files: 0, added: 0, removed: 0 } },
      }),
    ];
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const s = sheet(el);
    expect([...s.querySelectorAll('.acceptance li')].map(text)).toEqual(['It answers 401']);
    expect(s.querySelector('.acceptance .badge')).toBeNull();
    expect(s.querySelector('.acceptance .faint')).toBeNull();
    expect(text(s.querySelector('.result .changed .muted'))).toBe(
      'No change: its work ends where it started.',
    );
  });

  it('runs the gate again, and stops a gate that runs', async () => {
    tasks = [task(2, 'review', { gate: { ...atReviewer()[0].gate!, state: 'failed', exit: 1 } })];
    backend.routes.set(`/teams/${team.id}/tasks/2/gate`, (method) => {
      if (method === 'POST') {
        tasks[0] = {
          ...tasks[0],
          gate: { run: 3, state: 'running', cmd: 'npm test', queuedAt: 20, startedAt: 20 },
          updatedAt: 20,
        };
        return { status: 202, body: tasks[0] };
      }
      if (method === 'DELETE') {
        tasks[0] = {
          ...tasks[0],
          gate: { ...tasks[0].gate!, state: 'cancelled', endedAt: 30, note: 'cancelled by you' },
          updatedAt: 30,
        };
        return { status: 200, body: tasks[0] };
      }
      return {
        status: 200,
        body: {
          gate: tasks[0].gate,
          log: { from: 2048, to: 4096, size: 4096, text: 'FAIL login.test.ts', more: false },
        },
      };
    });
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const gate = sheet(el).querySelector('mc-task-gate') as HTMLElement;
    expect(text(gate.querySelector('.head'))).toContain('Failed exit 1');

    (button(gate, 'Show the whole log') as HTMLButtonElement).click();
    await settle();
    expect(text(gate)).toContain('The log is 4 KB: its end is shown.');
    expect(text(gate.querySelector('pre.tail'))).toBe('FAIL login.test.ts');

    (button(gate, 'Run the gate again') as HTMLButtonElement).click();
    await settle();
    expect(backend.calls).toContain(`POST /teams/${team.id}/tasks/2/gate`);
    expect(text(gate.querySelector('.head'))).toContain('Running');
    // A new run: the log read was the last one's.
    expect(text(gate)).not.toContain('FAIL login.test.ts');
    expect(button(gate, 'Run the gate again')).toBeUndefined();

    (button(gate, 'Stop the gate') as HTMLButtonElement).click();
    await settle();
    expect(backend.calls).toContain(`DELETE /teams/${team.id}/tasks/2/gate`);
    expect(text(gate.querySelector('.head'))).toContain('Stopped');
    expect(text(gate)).toContain('cancelled by you');
  });

  it('offers a stronger model only where you did not choose the role’s yourself', async () => {
    const offered = async (chosen: RoleView['chosen']) => {
      view = {
        ...team,
        roles: team.roles.map((r) => (r.id === 'frontend' ? { ...r, chosen } : r)),
      };
      tasks = [task(2, 'review', { result: { summary: 'Form done' } })];
      const el = await render();
      card(el, 2)?.click();
      await settle();
      const said = sheet(el).querySelector('[data-role="set-by-you"]');
      const asks = text(sheet(el)).includes('give it a stronger model or more effort');
      fixture.destroy();
      return [asks, !!said];
    };
    expect(await offered(undefined)).toEqual([true, false]);
    // What you left open may still get stronger.
    expect(await offered({ model: 'claude-opus-5-6' })).toEqual([true, false]);
    expect(await offered({ model: 'claude-opus-5-6', effort: 'max' })).toEqual([false, true]);
  });

  it('runs no gate again where the lead runs it', async () => {
    view = { ...team, integration: { gate: 'npm test' } };
    tasks = [task(2, 'review', { gate: { ...atReviewer()[0].gate!, state: 'failed', exit: 1 } })];
    const el = await render();
    card(el, 2)?.click();
    await settle();
    const gate = sheet(el).querySelector('mc-task-gate') as HTMLElement;
    expect(button(gate, 'Run the gate again')).toBeUndefined();
    expect(button(gate, 'Show the whole log')).toBeDefined();
  });
});
