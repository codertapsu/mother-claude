import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';
import { of } from 'rxjs';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import {
  GoalRetrospective,
  GoalSuggestion,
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
  templateId: 'shop-team',
  templateName: 'Shop team',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  approvals: { plan: 'user' },
  roles: [
    role({ id: 'lead', title: 'Lead', lead: true }),
    role({ id: 'frontend', title: 'Frontend' }),
    role({}),
  ],
  counts: {},
};

const suggestion = (id: number, over: Partial<GoalSuggestion>): GoalSuggestion => ({
  id,
  kind: 'charterAppend',
  why: `Why ${id}.`,
  state: 'open',
  suggestedAt: 10,
  suggestedBy: 'lead (lead)',
  ...over,
});

/** The lead's three suggestions on goal 4: a charter line, a check, and
 * review rounds you dismissed. */
const suggestions = (): GoalSuggestion[] => [
  suggestion(1, {
    role: 'frontend',
    text: 'Open each page you changed at a phone’s width.',
    why: 'A layout broke on a phone.',
  }),
  suggestion(2, {
    kind: 'check',
    value: { id: 'unit', title: 'The unit tests', cmd: 'npm test', paths: ['src/**'] },
    text: 'Run the unit tests on each task that changes the app.',
  }),
  suggestion(3, {
    kind: 'reviewRounds',
    value: 2,
    state: 'dismissed',
    decided: { at: 12, by: 'user (desktop)' },
  }),
];

const RETRO: GoalRetrospective = {
  goal: 4,
  title: 'Show the last sign-in',
  status: 'done',
  createdAt: 1,
  endedAt: 9,
  minutes: 135,
  tasks: { total: 3, done: 2, failed: 0, cancelled: 1, open: 0 },
  reviewed: 2,
  firstPass: 1,
  sentBack: [{ stage: 'reviewer', count: 2 }],
  checksFailed: 1,
  wholeFailed: 0,
  freshSessions: 1,
  rulings: 0,
  neededYou: { plans: 1, questions: 2, taskQuestions: 0, verdicts: 1, rulings: 0, total: 4 },
  cost: {
    class: 'all',
    model: 'all',
    effort: 'all',
    tasks: 3,
    completed: 2,
    failed: 0,
    escalated: 0,
    cancelled: 1,
    withUsage: 3,
    costUsd: 3.5,
    tokens: 1_000_000,
    input: 0,
    output: 0,
    cacheRead: 0,
    cacheWrite: 0,
    gates: 0,
    gatesPassed: 0,
    perToken: 0,
  },
  roles: [
    {
      role: 'frontend',
      title: 'Frontend',
      tasks: 2,
      sentBack: 1,
      reviewed: 6,
      reviewedSentBack: 4,
      workedMs: 3 * 3_600_000,
      waitedMs: 90 * 60_000,
      flag: 'Sent back on 4 of its 6 reviewed tasks; the rest of the team on 0 of 5.',
    },
    { role: 'scout', title: 'Scout', tasks: 1, sentBack: 0, reviewed: 5, reviewedSentBack: 0 },
  ],
  estimateNote: 'Estimates: token usage from the sessions’ transcripts.',
};

describe('TeamComponent: how a goal went, the lead’s suggestions', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamComponent>;
  let goals: TeamGoal[];
  const tasks: TeamTask[] = [];
  const base = `/teams/${team.id}/goals/4`;

  beforeEach(() => {
    backend = new FakeBackend();
    goals = [
      {
        id: 4,
        title: 'Show the last sign-in',
        status: 'done',
        report: 'It shows the last sign-in.',
        suggestions: suggestions(),
        createdBy: 'user (desktop)',
        createdAt: 1,
        updatedAt: 9,
        endedAt: 9,
      },
    ];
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
    backend.routes.set(`${base}/retrospective`, () => ({ status: 200, body: RETRO }));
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
  const openGoal = async (el: HTMLElement) => {
    (el.querySelector('section.lane[data-goal="4"] .goal-title') as HTMLButtonElement).click();
    await settle();
    return el.querySelector('mc-goal-sheet') as HTMLElement;
  };
  const card = (sheet: Element, id: number) =>
    sheet.querySelector(`.suggestion[data-suggestion="${id}"]`) as HTMLElement;
  /** The goal as the server has it once suggestion `id` is decided. */
  const decided = (id: number, state: 'applied' | 'dismissed'): TeamGoal => {
    goals[0] = {
      ...goals[0],
      updatedAt: 20 + id,
      suggestions: goals[0].suggestions?.map((s) =>
        s.id === id ? { ...s, state, decided: { at: 20, by: 'user (desktop)' } } : s,
      ),
    };
    return goals[0];
  };

  for (const phone of [false, true]) {
    it(`shows how a goal went${phone ? ', on a phone' : ''}`, async () => {
      const sheet = await openGoal(await render(phone));
      expect(backend.calls).toContain(`GET ${base}/retrospective`);
      const retro = sheet.querySelector('mc-goal-retro') as HTMLElement;
      expect(text(retro.querySelector('.field-label'))).toBe('How it went');
      const facts = [...retro.querySelectorAll('.facts dt')].map(
        (dt) => `${text(dt)}: ${text(dt.nextElementSibling)}`,
      );
      expect(facts).toEqual([
        'Tasks: 2 of 3 done, cancelled: 1',
        'First review: 1 of 2 accepted at their first review',
        'Sent back: at reviewer: 2',
        'Failed checks: on its tasks: 1',
        'New sessions: 1',
        'Needed you: 4 (plan approvals: 1, questions: 2, verdicts: 1)',
        'Time: 2h 15m',
        'Est. cost: $3.50',
      ]);
      // A role whose record is clearly worse than the rest of the team's.
      expect(retro.querySelector('tr[data-role="frontend"]')?.classList).toContain('flagged');
      expect(text(retro.querySelector('tr[data-flag="frontend"]'))).toBe(
        'Sent back on 4 of its 6 reviewed tasks; the rest of the team on 0 of 5.',
      );
      expect(retro.querySelector('tr[data-flag="scout"]')).toBeNull();
      expect(text(retro)).toContain('Estimates: token usage');
      // An older server says nothing of where its time went.
      expect(retro.querySelector('mc-goal-time')).toBeNull();
    });
  }

  it('shows where its time went, and the row of tasks that decides how soon it is done', async () => {
    const h = 3_600_000;
    const none = { workMs: 0, fixesMs: 0, checksMs: 0, leadMs: 0, youMs: 0, queueMs: 0 };
    const parts = { ...none, reviewWaitMs: h, reviewMs: 2.5 * h, workMs: 5 * h, leadMs: 20_000 };
    const row = { tasks: [1, 3, 6, 9], left: 2, role: 'frontend', leftMs: 4.5 * h };
    backend.routes.set(`${base}/retrospective`, () => ({
      status: 200,
      body: { ...RETRO, time: { parts, row } },
    }));
    const sheet = await openGoal(await render());
    const time = sheet.querySelector('mc-goal-time') as HTMLElement;
    // The longest first; what took less than a minute is left out.
    const part = (l: Element) =>
      `${text(l.querySelector('.name'))}: ${text(l.querySelector('.ms'))}`;
    expect([...time.querySelectorAll('li')].map(part)).toEqual([
      'Doing the work: 5h',
      'Being reviewed: 2h 30m',
      'Waiting for a reviewer: 1h',
    ]);
    const bars = [...time.querySelectorAll<HTMLElement>('.fill')].map((b) => b.style.width);
    expect(bars).toEqual(['100%', '50%', '20%']);
    const says = text(time.querySelector('.row'));
    expect(says).toContain(
      '4 of its tasks run one after the other, all for Frontend: #1 → #3 → #6 → #9.',
    );
    expect(says).toContain('2 of them are left: about 4h 30m at the pace so far.');
    // Each role's part, beside its tasks.
    const cells = [...sheet.querySelectorAll('tr[data-role="frontend"] td')].map((c) => text(c));
    expect(cells).toEqual(['2', '1', '3h', '1h 30m']);
  });

  it('says when how a goal went could not be read', async () => {
    backend.routes.set(`${base}/retrospective`, () => ({
      status: 404,
      body: { error: { code: 'goal_not_found', message: 'No goal 4 on this board.' } },
    }));
    const sheet = await openGoal(await render());
    expect(text(sheet.querySelector('mc-goal-retro .retro-error'))).toBe(
      'How it went could not be read: No goal 4 on this board.',
    );
  });

  it("shows each of the lead's suggestions whole, and what you decided", async () => {
    const sheet = await openGoal(await render());
    const [one, two, three] = [1, 2, 3].map((id) => card(sheet, id));
    expect(text(one.querySelector('.what'))).toBe('A line for the charter of Frontend');
    expect(text(one.querySelector('blockquote'))).toBe(
      'Open each page you changed at a phone’s width.',
    );
    expect(text(one)).toContain('Why: A layout broke on a phone.');
    expect(text(two.querySelector('.what'))).toBe('A check: The unit tests');
    expect(text(two.querySelector('.cmd'))).toBe('npm test');
    expect(text(two)).toContain('When a task changes: src/**');
    expect(text(two)).toContain('Run the unit tests on each task that changes the app.');
    expect(text(three.querySelector('.what'))).toBe('Review rounds: 2');
    expect(text(three.querySelector('.decided-by'))).toContain('Dismissed by user (desktop)');
    expect(button(three, 'Apply')).toBeUndefined();
    expect(button(three, 'Dismiss')).toBeUndefined();
  });

  it("applies a check after its command is confirmed, and a charter's line to the template too", async () => {
    const sent: unknown[] = [];
    backend.routes.set(`${base}/suggestions/2/apply`, (_m, body) => {
      sent.push(body);
      if (!(body as Record<string, unknown>)['acceptCommand']) {
        return {
          status: 409,
          body: {
            error: {
              code: 'confirm_command',
              message: 'Read the command, and confirm it only if you trust it.',
              command: 'npm test',
              sha256: 'ab'.repeat(32),
            },
          },
        };
      }
      return { status: 200, body: { team, goal: decided(2, 'applied') } };
    });
    backend.routes.set(`${base}/suggestions/1/apply`, (_m, body) => {
      sent.push(body);
      return {
        status: 200,
        body: {
          team,
          goal: decided(1, 'applied'),
          template: { id: 'shop-team', name: 'Shop team', roles: [] },
        },
      };
    });
    const sheet = await openGoal(await render());

    button(card(sheet, 2), 'Apply')!.click();
    await settle();
    const confirm = card(sheet, 2).querySelector('mc-gate-confirm') as HTMLElement;
    expect(text(confirm.querySelector('.cmd'))).toBe('npm test');
    expect(button(card(sheet, 2), 'Apply')!.disabled).toBe(true);
    button(confirm, 'Apply and let it run')!.click();
    await settle();
    expect(sent).toEqual([{}, { acceptCommand: 'ab'.repeat(32) }]);
    expect(card(sheet, 2).querySelector('mc-gate-confirm')).toBeNull();
    expect(text(card(sheet, 2).querySelector('.decided-by'))).toContain(
      'Applied by user (desktop)',
    );
    expect(text(card(sheet, 2).querySelector('[role=status]'))).toBe('Applied to the team.');

    const also = card(sheet, 1).querySelector<HTMLInputElement>('input[name=also-template]')!;
    expect(text(also.closest('label'))).toBe('Also in the template “Shop team”');
    also.click();
    fixture.detectChanges();
    button(card(sheet, 1), 'Apply')!.click();
    await settle();
    expect(sent[2]).toEqual({ alsoTemplate: true });
    expect(text(card(sheet, 1).querySelector('[role=status]'))).toBe(
      'Applied: Frontend takes it at its next start. Its template has it too, as a new version.',
    );
  });

  it('dismisses a suggestion, and says why one cannot be applied', async () => {
    backend.routes.set(`${base}/suggestions/1/apply`, () => ({
      status: 422,
      body: {
        error: {
          code: 'suggestion_not_applicable',
          message: "frontend's charter says this already.",
        },
      },
    }));
    backend.routes.set(`${base}/suggestions/1/dismiss`, () => ({
      status: 200,
      body: decided(1, 'dismissed'),
    }));
    const sheet = await openGoal(await render());
    button(card(sheet, 1), 'Apply')!.click();
    await settle();
    expect(text(card(sheet, 1).querySelector('[role=alert]'))).toBe(
      "frontend's charter says this already.",
    );
    button(card(sheet, 1), 'Dismiss')!.click();
    await settle();
    expect(backend.calls).toContain(`POST ${base}/suggestions/1/dismiss`);
    expect(text(card(sheet, 1).querySelector('.decided-by'))).toContain(
      'Dismissed by user (desktop)',
    );
    expect(button(card(sheet, 1), 'Apply')).toBeUndefined();
  });
});
