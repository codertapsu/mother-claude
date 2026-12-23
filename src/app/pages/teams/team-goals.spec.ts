import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import {
  DeliverableView,
  GoalQuestion,
  RoleView,
  TeamGoal,
  TeamTask,
  TeamView,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { TeamComponent } from './team.component';

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'scout',
  title: 'Scout',
  lead: false,
  state: 'idle',
  sessionName: 'shop/scout',
  foreign: false,
  permissionMode: 'acceptEdits',
  worktree: false,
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
  templateId: 'research',
  templateName: 'Research',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: false,
  approvals: { plan: 'user' },
  roles: [role({ id: 'lead', title: 'Lead', lead: true }), role({})],
  counts: {},
};

const goal = (id: number, over: Partial<TeamGoal> = {}): TeamGoal => ({
  id,
  title: `Goal ${id}`,
  status: 'active',
  createdBy: 'user (desktop)',
  createdAt: id,
  updatedAt: id,
  ...over,
});

const task = (id: number, status: TeamTask['status'], over: Partial<TeamTask> = {}): TeamTask => ({
  id,
  title: `Task ${id}`,
  goal: 'Do it',
  role: 'scout',
  priority: 2,
  status,
  escalations: 0,
  createdAt: id,
  updatedAt: id,
  createdBy: 'lead',
  ...over,
});

const asked = (id: number, over: Partial<GoalQuestion> = {}): GoalQuestion => ({
  id,
  text: `Question ${id}?`,
  askedAt: 5,
  askedBy: 'lead (lead)',
  ...over,
});

/** Goal 2 comes after goal 1, and its lead asks four things: one to pick,
 * one to pick several of or say, one answered, one withdrawn. */
const questions = (): GoalQuestion[] => [
  asked(1, {
    text: 'Who must use the second step?',
    options: ['Every account', 'Only the accounts that turn it on', 'Only admins'],
    recommended: 2,
    why: 'Every account means a setup at the next sign-in.',
  }),
  asked(2, {
    text: 'Which kinds should it offer?',
    options: ['An app', 'Email', 'A passkey'],
    multi: true,
    freeText: true,
  }),
  asked(3, {
    text: 'Which service sends the email?',
    options: ['Postmark', 'SES'],
    answer: { at: 6, by: 'desktop', picked: [1] },
  }),
  asked(4, { text: 'Is SMS needed?', withdrawnAt: 7 }),
];

describe('TeamComponent: questions, goals in order, deliverables', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let tasks: TeamTask[];
  let goals: TeamGoal[];
  let view: TeamView;

  beforeEach(() => {
    backend = new FakeBackend();
    tasks = [];
    goals = [
      goal(1, { title: 'Sign-in' }),
      goal(2, {
        title: 'Two-step sign-in',
        status: 'planning',
        after: [1],
        questions: questions(),
      }),
      goal(3, { title: 'Sign-in history', status: 'planning' }),
      goal(4, { title: 'SMS codes', status: 'cancelled', endedAt: 9 }),
    ];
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
  const render = async (phone = false) => {
    TestBed.inject(ViewportService).phone.set(phone);
    fixture = TestBed.createComponent(TeamComponent);
    await settle();
    return fixture.nativeElement as HTMLElement;
  };
  const button = (root: Element, label: string) =>
    [...root.querySelectorAll('button')].find((b) => text(b) === label) as
      HTMLButtonElement | undefined;
  const lane = (el: HTMLElement, id: number) =>
    el.querySelector(`section.lane[data-goal="${id}"]`) as HTMLElement;
  const card = (el: HTMLElement, id: number) =>
    [...el.querySelectorAll('button.task')].find((c) => text(c).startsWith(`#${id} `)) as
      HTMLButtonElement | undefined;
  const goalSheet = (el: HTMLElement) => el.querySelector('mc-goal-sheet') as HTMLElement;
  const taskSheet = (el: HTMLElement) => el.querySelector('mc-task-sheet') as HTMLElement;
  const question = (root: Element, id: number) =>
    root.querySelector(`.question[data-question="${id}"]`) as HTMLElement;
  const type = (field: HTMLInputElement | HTMLTextAreaElement, value: string) => {
    field.value = value;
    field.dispatchEvent(new Event('input'));
    fixture.detectChanges();
  };
  const openGoal = async (el: HTMLElement, id: number) => {
    (lane(el, id).querySelector('.goal-title') as HTMLButtonElement).click();
    await settle();
    return goalSheet(el);
  };

  for (const phone of [false, true]) {
    it(`answers the lead's questions on a goal${phone ? ', on a phone' : ''}`, async () => {
      const sent: unknown[] = [];
      backend.routes.set(`/teams/${team.id}/goals/2/questions/1`, (_m, body) => {
        sent.push(body);
        goals[1] = {
          ...goals[1],
          updatedAt: 20,
          questions: goals[1].questions?.map((q) =>
            q.id === 1 ? { ...q, answer: { at: 20, by: 'desktop', picked: [1] } } : q,
          ),
        };
        return { status: 200, body: goals[1] };
      });
      backend.routes.set(`/teams/${team.id}/goals/2/questions/2`, () => ({
        status: 409,
        body: {
          error: {
            code: 'goal_conflict',
            message: 'The lead withdrew question 2 on goal 2: it needs no answer now.',
          },
        },
      }));
      const el = await render(phone);
      // Its lane says what waits for you, and opens the goal.
      const chip = lane(el, 2).querySelector('.questions-chip') as HTMLButtonElement;
      expect(text(chip)).toBe('2 questions for you');
      chip.click();
      await settle();
      const s = goalSheet(el);
      expect(text(s.querySelector('.notice.ask'))).toBe(
        'The lead asks you 2 questions about this goal: answer them below.',
      );

      // One option: the one the lead recommends is marked; a second pick
      // takes the first's place.
      const one = question(s, 1);
      expect(text(one.querySelector('.why'))).toBe(
        'What it changes: Every account means a setup at the next sign-in.',
      );
      const options = [...one.querySelectorAll('button.option')] as HTMLButtonElement[];
      expect(options.map(text)).toEqual([
        'Every account',
        'Only the accounts that turn it on recommended',
        'Only admins',
      ]);
      expect(one.querySelector('textarea')).toBeNull();
      const answer = button(one, 'Answer') as HTMLButtonElement;
      expect(answer.disabled).toBe(true);
      options[1].click();
      fixture.detectChanges();
      options[0].click();
      fixture.detectChanges();
      expect(options.map((o) => o.getAttribute('aria-pressed'))).toEqual([
        'true',
        'false',
        'false',
      ]);
      expect(answer.disabled).toBe(false);
      answer.click();
      await settle();
      expect(sent).toEqual([{ picked: [1] }]);
      // Answered: it is what was agreed.
      expect(question(s, 1)).toBeNull();
      const agreed = s.querySelector('.agreed') as HTMLElement;
      expect(text(agreed.querySelector('[data-question="1"] .answer'))).toBe('Every account');
      expect(text(agreed.querySelector('[data-question="3"] .answer'))).toBe('Postmark');
      const withdrawn = agreed.querySelector('[data-question="4"]') as HTMLElement;
      expect(text(withdrawn.querySelector('.text'))).toBe('Is SMS needed?');
      expect(text(withdrawn.querySelector('.muted'))).toBe('The lead withdrew it.');
      expect(text(s.querySelector('.notice.ask'))).toBe(
        'The lead asks you a question about this goal: answer it below.',
      );

      // Several options and words; the board's refusal is said on it.
      const two = question(s, 2);
      expect(text(two)).toContain('Pick one or more.');
      const picks = [...two.querySelectorAll('button.option')] as HTMLButtonElement[];
      picks[0].click();
      picks[2].click();
      fixture.detectChanges();
      expect(picks.map((o) => o.getAttribute('aria-pressed'))).toEqual(['true', 'false', 'true']);
      const words = two.querySelector('textarea[name="answer-2"]') as HTMLTextAreaElement;
      expect(text(two.querySelector('.field-label'))).toBe('Or in your words');
      type(words, ' Passkeys later. ');
      (button(two, 'Answer') as HTMLButtonElement).click();
      await settle();
      expect(backend.bodyOf(`POST /teams/${team.id}/goals/2/questions/2`)).toEqual({
        picked: [1, 3],
        text: 'Passkeys later.',
      });
      expect(text(question(s, 2).querySelector('[role="alert"]'))).toBe(
        'The lead withdrew question 2 on goal 2: it needs no answer now.',
      );
    });
  }

  it('answers in words a question that offers no options', async () => {
    goals[1] = { ...goals[1], questions: [asked(5, { text: 'What must it never do?' })] };
    backend.routes.set(`/teams/${team.id}/goals/2/questions/5`, () => ({
      status: 200,
      body: goals[1],
    }));
    const el = await render();
    const s = await openGoal(el, 2);
    const q = question(s, 5);
    expect(q.querySelector('button.option')).toBeNull();
    expect(text(q.querySelector('.field-label'))).toBe('Your answer');
    const answer = button(q, 'Answer') as HTMLButtonElement;
    type(q.querySelector('textarea') as HTMLTextAreaElement, '   ');
    expect(answer.disabled).toBe(true);
    type(q.querySelector('textarea') as HTMLTextAreaElement, 'Lock anyone out.');
    answer.click();
    await settle();
    expect(backend.bodyOf(`POST /teams/${team.id}/goals/2/questions/5`)).toEqual({
      text: 'Lock anyone out.',
    });
  });

  it('shows the goals a goal comes after, and changes them', async () => {
    backend.routes.set(`/teams/${team.id}/goals/2`, (method, body) => {
      if (method !== 'PATCH') return { status: 200, body: goals[1] };
      const after = (body as { after: number[] }).after;
      if (after.includes(3)) {
        return {
          status: 422,
          body: {
            error: {
              code: 'invalid_goal',
              message: 'That would be a cycle, which never starts: goal 2 → goal 3 → goal 2.',
            },
          },
        };
      }
      goals[1] = { ...goals[1], after: after.length ? after : undefined, updatedAt: 30 };
      return { status: 200, body: goals[1] };
    });
    const el = await render();
    // Its lane says what it waits for.
    const after = lane(el, 2).querySelector('.badge.after') as HTMLElement;
    expect(text(after)).toBe('after goal #1');
    expect(after.title).toBe('It comes after goal 1: its tasks start once that goal is done.');
    expect(lane(el, 1).querySelector('.badge.after')).toBeNull();

    const s = await openGoal(el, 2);
    const order = s.querySelector('.order') as HTMLElement;
    expect(text(order.querySelector('[data-after="1"]'))).toBe('#1 Sign-in · Active');
    expect(text(order.querySelector('.order-line'))).toBe(
      'It comes after goal 1: its tasks start once that goal is done.',
    );
    // What it may come after: the others, a cancelled one left out.
    const edit = s.querySelector('details.order-edit') as HTMLDetailsElement;
    const boxes = [...edit.querySelectorAll('input[type="checkbox"]')] as HTMLInputElement[];
    expect(boxes.map((b) => [b.name, b.checked])).toEqual([
      ['after-1', true],
      ['after-3', false],
    ]);
    const save = button(edit, 'Save the order') as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    boxes[1].click();
    fixture.detectChanges();
    save.click();
    await settle();
    expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/2`)).toEqual({ after: [1, 3] });
    expect(text(s.querySelector('[role="alert"]'))).toBe(
      'That would be a cycle, which never starts: goal 2 → goal 3 → goal 2.',
    );
    boxes[1].click();
    boxes[0].click();
    fixture.detectChanges();
    save.click();
    await settle();
    expect(backend.bodyOf(`PATCH /teams/${team.id}/goals/2`)).toEqual({ after: [] });
    // It waits for nothing now.
    expect(goalSheet(el).querySelector('.order')).toBeNull();
    expect(lane(el, 2).querySelector('.badge.after')).toBeNull();
  });

  it('says when a goal it comes after was cancelled, and opens one it comes after', async () => {
    goals[1] = { ...goals[1], after: [1, 4] };
    const el = await render();
    const after = lane(el, 2).querySelector('.badge.after') as HTMLElement;
    expect(text(after)).toBe('cannot start');
    expect(after.classList).toContain('danger');
    const s = await openGoal(el, 2);
    expect(text(s.querySelector('.order-line'))).toBe(
      'It comes after goal 4, which was cancelled: its tasks cannot start until that goal is open again and done, or until this one no longer comes after it.',
    );
    // The cancelled goal stays a choice, to be left out.
    const boxes = [...s.querySelectorAll('details.order-edit input')] as HTMLInputElement[];
    expect(boxes.map((b) => [b.name, b.checked])).toEqual([
      ['after-1', true],
      ['after-3', false],
      ['after-4', true],
    ]);
    (s.querySelector('[data-after="1"] button') as HTMLButtonElement).click();
    await settle();
    expect(text(goalSheet(el).querySelector('h2, .title'))).toContain('#1 Sign-in');
  });

  it('adds a goal that comes after open goals', async () => {
    let made: TeamGoal | undefined;
    backend.routes.set(`/teams/${team.id}/goals`, (method, body) => {
      if (method === 'POST') {
        made = goal(5, { ...(body as Partial<TeamGoal>), status: 'planning' });
        goals = [...goals, made];
        return { status: 201, body: made };
      }
      return { status: 200, body: { goals } };
    });
    const el = await render();
    (button(el, 'New goal') as HTMLButtonElement).click();
    await settle();
    const sheet = el.querySelector('mc-new-goal-sheet') as HTMLElement;
    const boxes = [...sheet.querySelectorAll('.after input')] as HTMLInputElement[];
    // Open goals only.
    expect(boxes.map((b) => b.name)).toEqual(['after-1', 'after-2', 'after-3']);
    type(sheet.querySelector('input[name="goal-title"]') as HTMLInputElement, 'Recovery codes');
    boxes[1].click();
    boxes[0].click();
    fixture.detectChanges();
    (button(sheet, 'Add the goal') as HTMLButtonElement).click();
    await settle();
    expect(backend.bodyOf(`POST /teams/${team.id}/goals`)).toEqual({
      title: 'Recovery codes',
      after: [1, 2],
    });
    expect(made?.after).toEqual([1, 2]);
  });

  it('says what a task waits for when its goal comes after others', async () => {
    goals[1] = { ...goals[1], status: 'active', questions: undefined, after: [1, 4] };
    tasks = [
      task(6, 'todo', {
        goalId: 2,
        wait: { kind: 'after', on: [1] },
        blocked: 'Waits for goal 1 to be done: its goal comes after it.',
      }),
      task(7, 'todo', {
        goalId: 2,
        wait: { kind: 'after', on: [1, 4], ended: [4] },
        blocked: 'Cannot start: its goal comes after goal 4, which was cancelled.',
      }),
    ];
    const el = await render();
    const six = card(el, 6) as HTMLButtonElement;
    const waits = [...six.querySelectorAll('.badge')].find(
      (b) => text(b) === 'waits for goal #1',
    ) as HTMLElement;
    expect(waits.title).toBe('Waits for goal 1 to be done: its goal comes after it.');
    expect([...(card(el, 7) as HTMLElement).querySelectorAll('.badge.danger')].map(text)).toEqual([
      'cannot start',
    ]);
    six.click();
    await settle();
    expect(text(taskSheet(el).querySelector('.notice'))).toBe(
      'Waits for goal 1 to be done: its goal comes after it.',
    );
    // Mother Claude's wait: nobody unblocks it by hand.
    expect(button(taskSheet(el), 'Unblock')).toBeUndefined();
    (card(el, 7) as HTMLButtonElement).click();
    await settle();
    expect(text(taskSheet(el).querySelector('.notice'))).toBe(
      'Cannot start: its goal comes after goal 4, which was cancelled. Open it again, or change what its goal comes after.',
    );
  });

  it("lists a task's deliverables with what Mother Claude found, and reads them", async () => {
    tasks = [
      task(6, 'done', {
        goalId: 1,
        deliverables: ['docs/notes.md', 'docs/flow.png', 'data/out.csv', 'docs/extra.md'],
        result: {
          summary: 'Mapped it.',
          delivered: [
            { path: 'docs/notes.md', state: 'ok', bytes: 468, blob: 'a'.repeat(40) },
            { path: 'docs/flow.png', state: 'ok', bytes: 99, sha256: 'b'.repeat(64) },
            { path: 'data/out.csv', state: 'notChecked' },
            { path: 'docs/extra.md', state: 'missing' },
          ],
        },
      }),
      task(8, 'in_progress', { goalId: 1, deliverables: ['docs/later.md'] }),
    ];
    const files: Record<number, DeliverableView> = {
      1: {
        task: 6,
        n: 1,
        path: 'docs/notes.md',
        size: 468,
        from: 'commit',
        kind: 'text',
        format: 'markdown',
        mime: 'text/markdown',
        text: '# Where auth lives\n\nSessions in `session.ts`.\n\n<script>alert(1)</script>',
        blob: 'a'.repeat(40),
      },
      2: {
        task: 6,
        n: 2,
        path: 'docs/flow.png',
        size: 99,
        from: 'folder',
        kind: 'image',
        mime: 'image/png',
        data: 'iVBORw0KGgo=',
        sha256: 'c'.repeat(64),
        changedSince: true,
      },
    };
    backend.routes.set(`/teams/${team.id}/tasks/6/deliverables/1`, () => ({
      status: 200,
      body: files[1],
    }));
    backend.routes.set(`/teams/${team.id}/tasks/6/deliverables/2`, () => ({
      status: 200,
      body: files[2],
    }));
    const el = await render();
    (card(el, 6) as HTMLButtonElement).click();
    await settle();
    const s = taskSheet(el);
    const items = [...s.querySelectorAll('.deliverables li')] as HTMLElement[];
    expect(items.map((li) => text(li))).toEqual([
      'docs/notes.md Delivered 468 B Read',
      'docs/flow.png Delivered 99 B Read',
      'data/out.csv Not checked',
      'docs/extra.md Missing',
    ]);
    expect((items[3].querySelector('.badge') as HTMLElement).title).toBe(
      'Not there when its task finished.',
    );
    expect(items[2].querySelector('.badge.danger')).toBeNull();

    // Markdown, rendered escaped: nothing in it runs.
    (button(items[0], 'Read') as HTMLButtonElement).click();
    await settle();
    const view = items[0].querySelector('mc-deliverable-view') as HTMLElement;
    expect(text(view.querySelector('.src'))).toBe(
      'As its task’s work left it, in the commit Mother Claude recorded · 468 B',
    );
    expect(text(view.querySelector('.md h3'))).toBe('Where auth lives');
    expect(view.querySelector('.md script')).toBeNull();
    expect(text(view.querySelector('.md'))).toContain('<script>alert(1)</script>');
    expect(button(items[0], 'Hide')).toBeDefined();

    // An image, from its folder, changed since it was checked.
    (button(items[1], 'Read') as HTMLButtonElement).click();
    await settle();
    expect(items[0].querySelector('mc-deliverable-view')).toBeNull();
    const image = items[1].querySelector('mc-deliverable-view') as HTMLElement;
    expect((image.querySelector('img') as HTMLImageElement).getAttribute('src')).toBe(
      'data:image/png;base64,iVBORw0KGgo=',
    );
    expect(text(image.querySelector('.notice.warn'))).toBe(
      'It changed since Mother Claude checked it when the task finished.',
    );

    // A task not finished yet: nothing found, nothing to read.
    (card(el, 8) as HTMLButtonElement).click();
    await settle();
    const later = taskSheet(el).querySelector('.deliverables') as HTMLElement;
    expect([...later.querySelectorAll('li[data-deliverable]')].map((li) => text(li))).toEqual([
      'docs/later.md',
    ]);
    expect(button(later, 'Read')).toBeUndefined();
    expect(text(later.querySelector(':scope > .small.faint'))).toBe(
      'Mother Claude checks each one when the task is finished.',
    );
  });

  it('says what the server refuses to show of a deliverable', async () => {
    tasks = [
      task(6, 'done', {
        deliverables: ['site/index.html'],
        result: {
          summary: 'Built it.',
          delivered: [{ path: 'site/index.html', state: 'ok', bytes: 10, blob: 'a'.repeat(40) }],
        },
      }),
    ];
    backend.routes.set(`/teams/${team.id}/tasks/6/deliverables/1`, () => ({
      status: 415,
      body: {
        error: {
          code: 'deliverable_not_shown',
          message:
            'site/index.html is a web page: Mother Claude never shows a page a role wrote, so nothing in it runs here. Open it from its folder, in your browser.',
        },
      },
    }));
    const el = await render();
    (card(el, 6) as HTMLButtonElement).click();
    await settle();
    const s = taskSheet(el);
    (button(s, 'Read') as HTMLButtonElement).click();
    await settle();
    expect(text(s.querySelector('mc-deliverable-view [role="alert"]'))).toBe(
      'site/index.html is a web page: Mother Claude never shows a page a role wrote, so nothing in it runs here. Open it from its folder, in your browser.',
    );
  });

  it('names the files a new task must deliver', async () => {
    let made: TeamTask | undefined;
    backend.routes.set(`/teams/${team.id}/tasks`, (method, body) => {
      if (method === 'POST') {
        made = task(9, 'todo', body as Partial<TeamTask>);
        tasks = [...tasks, made];
        return { status: 201, body: made };
      }
      return { status: 200, body: { tasks } };
    });
    const el = await render();
    (button(el, 'New task') as HTMLButtonElement).click();
    await settle();
    const sheet = el.querySelector('mc-new-task-sheet') as HTMLElement;
    type(sheet.querySelector('input[name="title"]') as HTMLInputElement, 'Write the notes');
    const field = sheet.querySelector('textarea[name="deliverables"]') as HTMLTextAreaElement;
    type(field, 'docs/notes.md\n../secret.md');
    const add = button(sheet, 'Add the task') as HTMLButtonElement;
    expect(text(sheet.querySelector('.problem'))).toBe(
      '../secret.md is no path in its role’s folder: name a file relative to that folder, with / between folders.',
    );
    expect(add.disabled).toBe(true);
    type(field, 'docs/notes.md\n./docs/notes.md\n\ndocs/map.png');
    expect(sheet.querySelector('.problem')).toBeNull();
    add.click();
    await settle();
    const sent = backend.bodyOf(`POST /teams/${team.id}/tasks`) as { deliverables: string[] };
    expect(sent.deliverables).toEqual(['docs/notes.md', 'docs/map.png']);
    expect(made?.deliverables).toEqual(['docs/notes.md', 'docs/map.png']);
  });
});
