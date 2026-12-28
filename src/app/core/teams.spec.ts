import { SessionSummary } from './models';
import type { RoleChosen } from './role-models';
import {
  GoalFinished,
  RoleView,
  TakeCandidates,
  TeamGoal,
  TeamNeedOf,
  TeamTask,
  TeamView,
  applyOverrides,
  asChosen,
  checkCommands,
  checkName,
  columns,
  deliverablesOf,
  goalLanes,
  goalProgress,
  goalsInOrder,
  goalsNamed,
  goalWaits,
  isProposal,
  lines,
  machineWords,
  mayReadDeliverable,
  mergePatchOf,
  needKey,
  needLink,
  needsDangerous,
  needsInOrder,
  openCount,
  openQuestions,
  orderLine,
  parseDeliverables,
  parseGlobs,
  parseTemplate,
  pushedWords,
  runsGateUnasked,
  roleComputer,
  roleFolderHere,
  roleStatusLine,
  takeCandidates,
  TeamTemplate,
  tasksNamed,
  teamEditCount,
  teamEdits,
  teamKinds,
  templateJson,
  upsertGoal,
  upsertTask,
  upsertTeam,
  waitLine,
  waitsForBoard,
  withTeamNeeds,
} from './teams';

const task = (id: number, status: TeamTask['status'], priority = 2): TeamTask => ({
  id,
  title: `Task ${id}`,
  goal: '',
  priority,
  status,
  escalations: 0,
  createdAt: id,
  updatedAt: id,
  createdBy: 'lead',
});

const role = (over: Partial<RoleView> = {}): RoleView => ({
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

const team = (id: string, createdAt: number): TeamView => ({
  id,
  project: '/w/shop',
  label: 'shop',
  templateId: 'software-delivery',
  templateName: 'Software delivery',
  account: 'default',
  stopped: false,
  createdAt,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: [],
  counts: { todo: 2, claimed: 1, review: 1, done: 4, failed: 1 },
});

/** A running session, as far as the role picker reads one. */
const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary =>
  ({
    id,
    name: id,
    cwd: '/w/shop',
    owned: true,
    live: true,
    status: 'idle',
    control: { limits: [] },
    ...over,
  }) as SessionSummary;

const goal = (id: number, status: TeamGoal['status'] = 'active'): TeamGoal => ({
  id,
  title: `Goal ${id}`,
  status,
  createdBy: 'lead',
  createdAt: id,
  updatedAt: id,
});

const ids = (c: TakeCandidates) => ({
  elsewhere: c.elsewhere.map((s) => s.id),
  ours: c.ours.map((s) => s.id),
});

describe('teams helpers', () => {
  it('lists what must pass, the gate first, and knows when Mother Claude runs it unasked', () => {
    const integration = {
      gate: ' npm test ',
      checks: [
        { id: 'lint', title: 'Lint', cmd: ' npm run lint ' },
        { id: 'empty', cmd: '  ' },
        { id: 'build', cmd: 'npm run build', whole: true },
      ],
    };
    expect(checkCommands(integration)).toEqual([
      { id: 'gate', cmd: 'npm test' },
      { id: 'lint', title: 'Lint', cmd: 'npm run lint' },
      { id: 'build', cmd: 'npm run build' },
    ]);
    expect(checkName(integration, 'gate')).toBe('The gate');
    expect(checkName(integration, 'lint')).toBe('Lint');
    expect(checkName(integration, 'build')).toBe('build');
    // Checks alone run unasked too; the lead's run nothing of Mother Claude.
    expect(runsGateUnasked({ integration: { ...integration, gateRunner: 'auto' } })).toBe(true);
    expect(
      runsGateUnasked({
        integration: { gateRunner: 'auto', checks: [{ id: 'lint', cmd: 'npm run lint' }] },
      }),
    ).toBe(true);
    expect(
      runsGateUnasked({ integration: { gateRunner: 'auto', checks: [{ id: 'x', cmd: '' }] } }),
    ).toBe(false);
    expect(runsGateUnasked({ integration })).toBe(false);
    expect(parseGlobs('src/**\n\n  *.sql \r\nsrc/**')).toEqual(['src/**', '*.sql']);
  });

  it("says where a pull request's branch was found when its goal closed", () => {
    const f = (over: Partial<GoalFinished>): GoalFinished => ({
      step: 'pr',
      commit: 'a'.repeat(40),
      target: 'main',
      pullRequest: 'https://github.com/o/r/pull/7',
      at: 1,
      by: 'lead',
      ...over,
    });
    expect(pushedWords(f({}))).toBe('');
    expect(
      pushedWords(f({ pushed: true, pushedRef: 'origin/team/x', pushedTip: 'a'.repeat(40) })),
    ).toBe(
      'origin/team/x is at aaaaaaaaaaaa on this computer: the commit it closed at was pushed.',
    );
    expect(
      pushedWords(f({ pushed: false, pushedRef: 'origin/team/x', pushedTip: 'b'.repeat(40) })),
    ).toBe(
      'origin/team/x is at bbbbbbbbbbbb on this computer, not at aaaaaaaaaaaa, the commit it closed at.',
    );
    expect(pushedWords(f({ pushedRef: 'origin/team/x' }))).toBe(
      'There is no origin/team/x on this computer: Mother Claude cannot tell whether aaaaaaaaaaaa was pushed.',
    );
  });

  it("keeps every team's needs oldest first, and says where each is answered", () => {
    const of = (over: Partial<TeamNeedOf>): TeamNeedOf => ({
      team: 'tm_a',
      label: 'shop',
      kind: 'plan',
      title: 'x',
      detail: 'y',
      ...over,
    });
    const a = of({ kind: 'roleFailed', role: 'scout' });
    const b = of({ since: 5, goal: 1 });
    const c = of({ team: 'tm_b', label: 'blog', kind: 'question', since: 3, task: 4 });
    expect(needsInOrder([a, b, c])).toEqual([c, b, a]);
    // A team's view replaces its own needs; a stopped team has none.
    const view = (over: Partial<TeamView>): TeamView =>
      ({ id: 'tm_a', label: 'shop', stopped: false, ...over }) as TeamView;
    const fresh = { kind: 'review', since: 9, title: 'Login', detail: 'z', task: 7 } as const;
    expect(withTeamNeeds([a, b, c], view({ needs: [fresh] }))).toEqual([
      c,
      { ...fresh, team: 'tm_a', label: 'shop' },
    ]);
    expect(withTeamNeeds([a, b, c], view({ stopped: true, needs: [fresh] }))).toEqual([c]);
    expect(needKey(b)).not.toBe(needKey(of({ since: 5, goal: 2 })));
    // Where each is answered.
    expect(needLink(b)).toEqual({ path: ['/teams', 'tm_a'], query: { goal: 1 } });
    expect(needLink(c)).toEqual({ path: ['/teams', 'tm_b'], query: { task: 4 } });
    expect(needLink(of({ kind: 'roleRequest', request: 2 }))).toEqual({
      path: ['/teams', 'tm_a'],
      query: { request: 2 },
    });
    expect(needLink(a)).toEqual({ path: ['/teams', 'tm_a'], query: {} });
    // The lead's question about a goal: the goal, where it is answered.
    expect(needLink(of({ kind: 'question', goal: 3 }))).toEqual({
      path: ['/teams', 'tm_a'],
      query: { goal: 3 },
    });
    // Checks that wait for a computer: the task's sheet, or the goal's.
    const pc = { machine: 'm1', machineName: 'DESKTOP-PC' };
    expect(needLink(of({ kind: 'checkWaits', task: 4, ...pc })).query).toEqual({ task: 4 });
    expect(needLink(of({ kind: 'checkWaits', goal: 2, ...pc })).query).toEqual({ goal: 2 });
    // A stalled team: the role's card, whatever task or goal it names.
    expect(needLink(of({ kind: 'stalled', role: 'lead', goal: 2, task: 7 }))).toEqual({
      path: ['/teams', 'tm_a'],
      query: { role: 'lead' },
    });
    expect(needLink(of({ kind: 'roleWaits', role: 'qa' })).path).toEqual(['/teams', 'capacity']);
    expect(needLink(of({ kind: 'budget' })).path).toEqual(['/teams', 'capacity']);
  });

  it('sorts the board into columns by priority, then age', () => {
    const c = columns([
      task(3, 'todo', 2),
      task(1, 'todo', 2),
      task(2, 'todo', 0),
      task(4, 'done'),
    ]);
    expect(c.todo.map((t) => t.id)).toEqual([2, 1, 3]);
    expect(c.done.map((t) => t.id)).toEqual([4]);
    expect(c.review).toEqual([]);
  });

  it('adds and replaces tasks and teams', () => {
    let tasks = upsertTask([task(1, 'todo')], task(2, 'todo'));
    expect(tasks.map((t) => t.id)).toEqual([2, 1]);
    tasks = upsertTask(tasks, { ...task(1, 'done') });
    expect(tasks.find((t) => t.id === 1)?.status).toBe('done');
    const teams = upsertTeam([team('a', 1)], team('b', 2));
    expect(teams.map((t) => t.id)).toEqual(['b', 'a']);
    expect(
      upsertTeam(teams, { ...team('a', 1), stopped: true }).find((t) => t.id === 'a')?.stopped,
    ).toBe(true);
  });

  it('applies overrides and knows when a start needs the dangerous right', () => {
    const roles = [
      { id: 'lead', title: 'Lead', lead: true, model: 'opus' },
      { id: 'dev', title: 'Dev', permissionMode: 'acceptEdits' },
    ];
    const out = applyOverrides(roles, { dev: { model: 'haiku', autostart: true } });
    expect(out[1].model).toBe('haiku');
    expect(out[1].autostart).toBe(true);
    expect(out[1].permissionMode).toBe('acceptEdits');
    expect(out[0]).toBe(roles[0]);
    expect(needsDangerous(out)).toBe(false);
    expect(
      needsDangerous(applyOverrides(roles, { dev: { permissionMode: 'bypassPermissions' } })),
    ).toBe(true);
  });

  it('parses templates tolerantly and shows them without the list fields', () => {
    expect(parseTemplate('{nope').error).toContain('Not JSON');
    expect(parseTemplate('[]').error).toBe('A template is a JSON object.');
    expect(parseTemplate('{"id":"x"}').error).toContain('"roles"');
    const ok = parseTemplate('{"id":"x","name":"X","roles":[],"future":1}');
    expect(ok.template?.['future']).toBe(1);
    const shown = templateJson({
      id: 'x',
      name: 'X',
      roles: [],
      builtin: true,
      report: { errors: [], warnings: [] },
      revisions: 3,
    });
    expect(shown).not.toContain('builtin');
    expect(shown).not.toContain('report');
    // Nor the count of its earlier versions: saved back, it would change
    // a template nothing else changed.
    expect(shown).not.toContain('revisions');
  });

  it('says why a role waits', () => {
    expect(roleStatusLine(role())).toBe('Idle');
    expect(
      roleStatusLine(role({ state: 'waiting', waitReasons: ['3 role sessions run already'] })),
    ).toBe('Waiting: 3 role sessions run already');
    expect(roleStatusLine(role({ state: 'stopped', lastError: 'spawn failed' }))).toBe(
      'Stopped · spawn failed',
    );
  });

  it('counts open tasks and reads textarea lines', () => {
    expect(openCount(team('a', 1))).toBe(4);
    expect(lines(' a \n\n b\n')).toEqual(['a', 'b']);
  });

  it('says which computer a role runs on, and a start may change it', () => {
    expect(machineWords(undefined)).toBe('');
    expect(machineWords('  ')).toBe('');
    expect(machineWords('DESKTOP-PC')).toBe('DESKTOP-PC');
    expect(machineWords('os:windows')).toBe('any Windows computer');
    expect(machineWords('os:macos')).toBe('any Mac computer');
    expect(roleComputer(role())).toBe('');
    expect(roleComputer(role({ machine: { spec: 'os:windows', unreachable: false } }))).toBe(
      'any Windows computer',
    );
    expect(
      roleComputer(role({ machine: { spec: 'os:windows', name: 'WIN-BOX', unreachable: false } })),
    ).toBe('WIN-BOX');
    const roles = [
      { id: 'lead', title: 'Lead', lead: true },
      { id: 'win', title: 'Windows', machine: 'DESKTOP-PC' },
    ];
    // Another computer, or this one whatever the template says.
    expect(applyOverrides(roles, { win: { machine: 'os:windows' } })[1].machine).toBe('os:windows');
    expect(applyOverrides(roles, { win: { machine: '' } })[1].machine).toBeUndefined();
    expect(applyOverrides(roles, {})[1].machine).toBe('DESKTOP-PC');
  });

  it('knows the folder of this computer a role works in', () => {
    const t: TeamView = {
      ...team('tm_a', 1),
      folders: [
        { id: 'api', title: 'API', optional: false, path: '/w/api' },
        {
          id: 'win',
          title: 'Windows app',
          optional: false,
          path: 'D:\\dev\\app',
          machine: 'm-desktop',
          machineName: 'DESKTOP-PC',
        },
        { id: 'docs', title: 'Docs', optional: true },
      ],
    };
    expect(roleFolderHere(t, role())).toBe('/w/shop');
    expect(roleFolderHere(t, role({ folder: 'api' }))).toBe('/w/api');
    // On a paired computer, left out, or not one of the team's: no session
    // of this computer works there.
    const there = { spec: '', inPlace: true, unreachable: false };
    expect(roleFolderHere(t, role({ folder: 'win', machine: there }))).toBeUndefined();
    expect(roleFolderHere(t, role({ folder: 'win' }))).toBeUndefined();
    expect(roleFolderHere(t, role({ folder: 'docs' }))).toBeUndefined();
    expect(
      roleFolderHere(t, role({ folder: 'docs', noFolder: 'Its folder was left out.' })),
    ).toBeUndefined();
    expect(roleFolderHere(t, role({ folder: 'gone' }))).toBeUndefined();
  });

  it('lists the running sessions that can take a role, by who runs them', () => {
    const api = [{ code: 'bridge_thread', text: 'A conversation of the API.' }];
    const sessions = [
      session('term', { owned: false, cwd: '/w/shop/packages/web' }),
      session('term-other', { owned: false, cwd: '/w/shopping' }),
      session('ours', { cwd: '/w/shop/' }),
      // Inside the folder: resumed in the folder itself, Claude Code would
      // not find its conversation.
      session('ours-inside', { cwd: '/w/shop/packages' }),
      session('api-conversation', { control: { limits: api } } as Partial<SessionSummary>),
      // ChatGPT takes no role.
      session('chatgpt', { assistant: 'chatgpt' }),
      session('ended', { live: false }),
      session('on-the-pc', { machine: 'm-desktop' }),
      session('holds-the-lead'),
      session('in-api', { cwd: '/w/api' }),
      session('term-in-api', { owned: false, cwd: '/w/api/src' }),
    ];
    const t: TeamView = {
      ...team('tm_a', 1),
      roles: [role({ id: 'lead', lead: true, worktree: false, sessionId: 'holds-the-lead' })],
      folders: [{ id: 'api', title: 'API', optional: false, path: '/w/api' }],
    };
    // Either kind for a role that works in the folder itself.
    expect(ids(takeCandidates(t, role({ worktree: false }), sessions))).toEqual({
      elsewhere: ['term'],
      ours: ['ours'],
    });
    // Claude Code makes a role's worktree only for a session that starts in
    // it: none Mother Claude runs already.
    expect(ids(takeCandidates(t, role(), sessions))).toEqual({ elsewhere: ['term'], ours: [] });
    // A role that runs on another computer: nothing here is restarted as it.
    const elsewhere = { spec: 'DESKTOP-PC', unreachable: false };
    expect(ids(takeCandidates(t, role({ worktree: false, machine: elsewhere }), sessions))).toEqual(
      { elsewhere: ['term'], ours: [] },
    );
    // A role in another of the team's folders: the sessions there.
    expect(ids(takeCandidates(t, role({ worktree: false, folder: 'api' }), sessions))).toEqual({
      elsewhere: ['term-in-api'],
      ours: ['in-api'],
    });
    // Its folder on another computer, or left out: nobody here.
    const there = { spec: '', inPlace: true, unreachable: false };
    expect(ids(takeCandidates(t, role({ worktree: false, machine: there }), sessions))).toEqual({
      elsewhere: [],
      ours: [],
    });
    expect(
      ids(takeCandidates(t, role({ worktree: false, noFolder: 'Left out.' }), sessions)),
    ).toEqual({ elsewhere: [], ours: [] });
  });

  it('compares a Windows folder as Windows does', () => {
    const t: TeamView = { ...team('tm_w', 1), project: 'D:\\dev\\shop' };
    const sessions = [
      session('ours', { cwd: 'd:/dev/shop/' }),
      session('term', { owned: false, cwd: 'D:\\DEV\\shop\\web' }),
      session('other', { cwd: 'D:\\dev\\shop2' }),
    ];
    expect(ids(takeCandidates(t, role({ worktree: false }), sessions))).toEqual({
      elsewhere: ['term'],
      ours: ['ours'],
    });
  });

  it('keeps open goals first, oldest first, then ended ones, newest first', () => {
    const order = (gs: TeamGoal[]) => gs.map((g) => g.id);
    const goals = [goal(1, 'done'), goal(4, 'planning'), goal(2), goal(3, 'cancelled')];
    expect(order(goalsInOrder(goals))).toEqual([2, 4, 3, 1]);
    // A goal that ends moves among the ended ones; a new one joins the open.
    let list = upsertGoal(goalsInOrder(goals), { ...goal(2), status: 'done' });
    expect(order(list)).toEqual([4, 3, 2, 1]);
    list = upsertGoal(list, goal(5, 'planning'));
    expect(order(list)).toEqual([4, 5, 3, 2, 1]);
    expect(list.find((g) => g.id === 2)?.status).toBe('done');
  });

  it("lays the board out by goal and counts each goal's tasks", () => {
    const tasks = [
      { ...task(1, 'done'), goalId: 1 },
      { ...task(2, 'review'), goalId: 1 },
      { ...task(3, 'cancelled'), goalId: 1 },
      { ...task(4, 'failed'), goalId: 1 },
      task(5, 'todo'),
      // A goal the page does not know: with the tasks of no goal.
      { ...task(6, 'todo'), goalId: 9 },
    ];
    // The cancelled one does not count; the failed one counts and has ended.
    expect(goalProgress(1, tasks)).toEqual({ total: 3, done: 1, open: 1 });
    expect(goalProgress(2, tasks)).toEqual({ total: 0, done: 0, open: 0 });
    const lanes = goalLanes([goal(2, 'planning'), goal(1)], tasks);
    expect(lanes.map((l) => [l.goal?.id ?? null, l.tasks.map((t) => t.id)])).toEqual([
      [1, [1, 2, 3, 4]],
      [2, []],
      [null, [5, 6]],
    ]);
    // Every task in a goal: no lane for the rest.
    expect(goalLanes([goal(1)], tasks.slice(0, 4)).length).toBe(1);
  });

  it("names the kinds of a team's roles once each, in the roster's order", () => {
    const t: TeamView = {
      ...team('tm_k', 1),
      roles: [
        role({ id: 'lead', lead: true }),
        role({ id: 'impl-a', kind: 'implementer' }),
        role({ id: 'reviewer', kind: 'reviewer' }),
        role({ id: 'impl-b', kind: 'implementer' }),
      ],
    };
    expect(teamKinds(t)).toEqual(['implementer', 'reviewer']);
    expect(teamKinds(team('tm_none', 1))).toEqual([]);
  });

  it('says what a task waits for, in words', () => {
    const t: TeamView = {
      ...team('tm_w', 1),
      roles: [role({ id: 'frontend', title: 'Frontend' })],
    };
    expect(tasksNamed([3])).toBe('task 3');
    expect(tasksNamed([3, 4])).toBe('tasks 3 and 4');
    expect(tasksNamed([3, 4, 5])).toBe('tasks 3, 4 and 5');
    const waiting = (wait: TeamTask['wait'], over: Partial<TeamTask> = {}): TeamTask => ({
      ...task(7, 'todo'),
      wait,
      ...over,
    });
    expect(waitLine(waiting({ kind: 'goal', on: [2] }))).toBe(
      'Waits for the plan of goal 2 to be approved.',
    );
    expect(waitLine(waiting({ kind: 'deps', on: [3, 4] }))).toBe(
      'Waits for tasks 3 and 4 to be done.',
    );
    expect(waitLine(waiting({ kind: 'deps', on: [3, 4], ended: [4] }))).toBe(
      'Cannot start: task 4 ended without being done. Reopen it, or change what it builds on.',
    );
    expect(waitLine(waiting({ kind: 'after', on: [2] }))).toBe(
      'Waits for goal 2 to be done: its goal comes after it.',
    );
    expect(waitLine(waiting({ kind: 'after', on: [2, 3] }))).toBe(
      'Waits for goals 2 and 3 to be done: its goal comes after them.',
    );
    expect(waitLine(waiting({ kind: 'after', on: [2, 3], ended: [3] }))).toBe(
      'Cannot start: its goal comes after goal 3, which was cancelled. Open it again, or change what its goal comes after.',
    );
    expect(waitLine(waiting({ kind: 'after', on: [2, 3], ended: [2, 3] }))).toBe(
      'Cannot start: its goal comes after goals 2 and 3, which were cancelled. Open them again, or change what its goal comes after.',
    );
    expect(waitLine(waiting({ kind: 'proposal' }, { proposedBy: 'frontend' }), t)).toBe(
      'Proposed by Frontend: it starts once you or the lead accept it.',
    );
    expect(waitLine(waiting({ kind: 'need', need: 'decision' }, { blocked: 'Which API?' }))).toBe(
      'Needs a decision: Which API?',
    );
    expect(
      waitLine(
        waiting({ kind: 'need', need: 'access', askUser: true }, { blocked: 'The staging key?' }),
      ),
    ).toBe('Needs access from you: The staging key?');
    // An older board's text, or nothing at all.
    expect(waitLine(waiting(undefined, { blocked: 'Waits on the API.' }))).toBe(
      'Blocked: Waits on the API.',
    );
    expect(waitLine(task(8, 'todo'))).toBe('');
    // Only Mother Claude ends a wait for the plan or for other tasks.
    expect(waitsForBoard(waiting({ kind: 'goal' }))).toBe(true);
    expect(waitsForBoard(waiting({ kind: 'deps', on: [1] }))).toBe(true);
    expect(waitsForBoard(waiting({ kind: 'after', on: [1] }))).toBe(true);
    expect(waitsForBoard(waiting({ kind: 'need' }))).toBe(false);
    expect(isProposal(waiting({ kind: 'proposal' }))).toBe(true);
    expect(isProposal(task(8, 'todo'))).toBe(false);
  });

  it('says where a goal stands in the order, and which questions wait for you', () => {
    expect(goalsNamed([3])).toBe('goal 3');
    expect(goalsNamed([3, 4, 5])).toBe('goals 3, 4 and 5');
    const goals = [
      goal(1, 'done'),
      goal(2, 'active'),
      goal(3, 'cancelled'),
      { ...goal(4, 'planning'), after: [1, 2] },
      { ...goal(5, 'active'), after: [1, 9] },
      { ...goal(6, 'active'), after: [2, 3] },
      { ...goal(7, 'planning'), after: [2, 3, 8] },
      { ...goal(8, 'cancelled') },
      { ...goal(9, 'done'), after: [2] },
    ];
    const at = (id: number) => goals.find((g) => g.id === id) as TeamGoal;
    // A goal that is done, or no longer on the board, is waited for no more.
    expect(goalWaits(at(4), goals)).toEqual({ on: [2], cancelled: [] });
    expect(goalWaits(at(5), goals)).toEqual({ on: [], cancelled: [] });
    expect(goalWaits(at(6), goals)).toEqual({ on: [2, 3], cancelled: [3] });
    expect(orderLine(at(4), goals)).toBe(
      'It comes after goal 2: its tasks start once that goal is done.',
    );
    expect(orderLine({ ...at(4), after: [2, 6] }, goals)).toBe(
      'It comes after goals 2 and 6: its tasks start once they are done.',
    );
    expect(orderLine(at(5), goals)).toBe('');
    expect(orderLine(at(6), goals)).toBe(
      'It comes after goal 3, which was cancelled: its tasks cannot start until that goal is open again and done, or until this one no longer comes after it.',
    );
    expect(orderLine(at(7), goals)).toBe(
      'It comes after goals 3 and 8, which were cancelled: its tasks cannot start until they are open again and done, or until this one no longer comes after them.',
    );
    // An ended goal waits for nothing.
    expect(orderLine(at(9), goals)).toBe('');

    const asked = { askedAt: 1, askedBy: 'lead' };
    const g: TeamGoal = {
      ...goal(2, 'planning'),
      questions: [
        { id: 1, text: 'Which provider?', ...asked },
        {
          id: 2,
          text: 'Who must use it?',
          ...asked,
          answer: { at: 2, by: 'desktop', picked: [1] },
        },
        { id: 3, text: 'SMS?', ...asked, withdrawnAt: 3 },
        { id: 4, text: 'By when?', ...asked },
      ],
    };
    expect(openQuestions(g).map((q) => q.id)).toEqual([1, 4]);
    expect(openQuestions(goal(3))).toEqual([]);
  });

  it('reads the files a task must deliver, and says which may be read', () => {
    expect(parseDeliverables(' docs/report.md \n\n./docs/report.md\nslides/deck.pdf')).toEqual({
      paths: ['docs/report.md', 'slides/deck.pdf'],
      problem: '',
    });
    expect(parseDeliverables('docs\\report.md').problem).toBe(
      'Write docs\\report.md with / between folders.',
    );
    for (const bad of [
      '/etc/hosts',
      'C:/x.md',
      '../out.md',
      'docs//x.md',
      'a/./b',
      '.git/config',
    ]) {
      expect(parseDeliverables(bad).problem).toBe(
        `${bad} is no path in its role’s folder: name a file relative to that folder, with / between folders.`,
      );
    }
    const eleven = Array.from({ length: 11 }, (_, i) => `docs/${i}.md`).join('\n');
    expect(parseDeliverables(eleven)).toEqual({
      paths: [],
      problem: 'A task names at most 10 files to deliver.',
    });

    const t: TeamTask = {
      ...task(5, 'todo'),
      deliverables: ['docs/report.md', 'docs/chart.png', 'docs/missing.md'],
    };
    // Not finished: the files, nothing found, nothing to read.
    expect(deliverablesOf(t)).toEqual([
      { n: 1, path: 'docs/report.md', found: undefined },
      { n: 2, path: 'docs/chart.png', found: undefined },
      { n: 3, path: 'docs/missing.md', found: undefined },
    ]);
    expect(deliverablesOf(t).some((d) => mayReadDeliverable(t, d))).toBe(false);
    const done: TeamTask = {
      ...t,
      status: 'done',
      result: {
        summary: 'Wrote it.',
        delivered: [
          { path: 'docs/report.md', state: 'ok', bytes: 120 },
          { path: 'docs/chart.png', state: 'empty', bytes: 0 },
          { path: 'docs/missing.md', state: 'missing' },
        ],
      },
    };
    const items = deliverablesOf(done);
    expect(items.map((d) => d.found?.state)).toEqual(['ok', 'empty', 'missing']);
    expect(items.map((d) => mayReadDeliverable(done, d))).toEqual([true, false, false]);
    expect(deliverablesOf(task(6, 'todo'))).toEqual([]);
  });

  it('makes a merge patch of only what differs, null for what is gone', () => {
    expect(mergePatchOf({ a: 1, b: [1, 2] }, { b: [1, 2], a: 1 })).toBeUndefined();
    expect(mergePatchOf({ a: 1, b: 2, c: 'x' }, { a: 1, b: 3, d: true })).toEqual({
      b: 3,
      c: null,
      d: true,
    });
    // A list is sent whole; objects only by what changed in them, whatever
    // their keys' order.
    expect(mergePatchOf({ l: [1, 2] }, { l: [2] })).toEqual({ l: [2] });
    expect(
      mergePatchOf({ o: { x: 1, y: { z: 1, w: 2 } } }, { o: { y: { w: 2, z: 1 }, x: 2 } }),
    ).toEqual({ o: { x: 2 } });
    expect(mergePatchOf({ f: [{ a: 1, b: 2 }] }, { f: [{ b: 2, a: 1 }] })).toBeUndefined();
  });

  it("turns a running team's edited template into the calls that make it, in their order", () => {
    const before: TeamTemplate = {
      id: 'software-delivery',
      name: 'Software delivery',
      roles: [
        { id: 'lead', title: 'Lead', lead: true, model: 'opus' },
        { id: 'frontend', title: 'Frontend', model: 'sonnet', paths: ['src/**'], future: 1 },
        { id: 'scout', title: 'Scout', readOnly: true },
      ],
      flow: [{ from: 'scout', to: 'frontend' }],
      integration: { branch: 'main', gate: 'npm test', review: true },
      approvals: { plan: 'user' },
      folders: [{ id: 'api', title: 'API' }],
      layout: { lead: { x: 0, y: 0 } },
    };
    const after: TeamTemplate = structuredClone(before);
    after.name = 'Renamed';
    after.folders = [];
    after.layout = { lead: { x: 40, y: 0 } };
    after.integration = { branch: 'dev', review: true, gateRunner: 'auto' };
    after.roles[1] = { ...after.roles[1], model: 'opus', paths: undefined };
    after.roles = after.roles.filter((r) => r.id !== 'scout');
    after.roles.push({ id: 'docs', title: 'Docs', paths: ['docs/**'] });
    after.flow = [];
    const e = teamEdits(before, after, {
      before: { frontend: 'acc_work' },
      after: { docs: 'acc_work', lead: '' },
    });
    expect(e.add).toEqual([
      {
        role: { id: 'docs', title: 'Docs', paths: ['docs/**'] },
        account: 'acc_work',
        chosen: { model: false, effort: false },
      },
    ]);
    // A field this version does not know stays; one taken back is null. A
    // model that is no choice of the person's is said to be a default.
    expect(e.change).toEqual([
      {
        id: 'frontend',
        role: { model: 'opus', paths: null },
        account: null,
        chosen: { model: false },
      },
    ]);
    // The name, folders, layout and branch are not a running team's to
    // change: only the settings are sent, a setting taken back as null.
    expect(e.settings).toEqual({
      flow: [],
      integration: { gate: null, gateRunner: 'auto' },
    });
    expect(e.remove).toEqual(['scout']);
    expect(teamEditCount(e)).toBe(4);

    const none = teamEdits(before, structuredClone(before), {
      before: { frontend: 'acc_work' },
      after: { frontend: 'acc_work' },
    });
    expect(none).toEqual({ add: [], change: [], settings: null, remove: [] });
    expect(teamEditCount(none)).toBe(0);
    // Only an account: the role's change is that alone.
    const moved = teamEdits(before, structuredClone(before), {
      before: {},
      after: { scout: 'acc_work' },
    });
    expect(moved.change).toEqual([{ id: 'scout', account: 'acc_work' }]);
    // The checks change with the settings, sent whole.
    const checked: TeamTemplate = structuredClone(before);
    checked.integration = {
      ...before.integration,
      checks: [{ id: 'build', cmd: 'npm run build', whole: true }],
    };
    expect(
      teamEdits(before, checked, {
        before: { frontend: 'acc_work' },
        after: { frontend: 'acc_work' },
      }).settings,
    ).toEqual({ integration: { checks: [{ id: 'build', cmd: 'npm run build', whole: true }] } });
  });

  it('walks through a team with what is chosen for its roles, not with their defaults', () => {
    const t: TeamTemplate = {
      id: 'crew',
      name: 'Crew',
      roles: [
        { id: 'lead', title: 'Lead', lead: true, model: 'opus', effort: 'high' },
        { id: 'dev', title: 'Developer', model: 'opus' },
        { id: 'artist', title: 'Artist', assistant: 'chatgpt', model: 'gpt-6-luna' },
      ],
    };
    const models = asChosen(t, { dev: { model: 'haiku' } }).roles.map((r) => r.model);
    expect(models).toEqual([undefined, 'haiku', 'gpt-6-luna']);
    expect(t.roles[0].model).toBe('opus');
  });

  it('sends what is chosen for a role in a running team, and what is given back', () => {
    const team: TeamTemplate = {
      id: 'software-delivery',
      name: 'Software delivery',
      roles: [
        { id: 'lead', title: 'Lead', lead: true, model: 'opus', effort: 'high' },
        { id: 'dev', title: 'Developer', model: 'sonnet' },
      ],
    };
    const none = { before: {}, after: {} };
    const change = (
      before: Record<string, RoleChosen>,
      after: Record<string, RoleChosen>,
      to = structuredClone(team),
    ) => teamEdits(team, to, none, { before, after });
    // Chosen: it goes in place of the default, and says so.
    expect(change({}, { dev: { model: 'haiku', effort: 'low' } }).change).toEqual([
      { id: 'dev', role: { model: 'haiku', effort: 'low' }, chosen: { model: true, effort: true } },
    ]);
    // The one the default names already: only that it is a choice now.
    expect(change({}, { dev: { model: 'sonnet' } }).change).toEqual([
      { id: 'dev', chosen: { model: true } },
    ]);
    // Given back to their model rules: the role's own stays as a default.
    const lead = { model: 'opus', effort: 'high' };
    expect(change({ lead }, { lead: { effort: 'high' } }).change).toEqual([
      { id: 'lead', chosen: { model: false } },
    ]);
    // As it was: nothing to send.
    expect(teamEditCount(change({ lead }, { lead }))).toBe(0);
    // A role added comes with its choice.
    const more = structuredClone(team);
    more.roles.push({ id: 'qa', title: 'QA', model: 'sonnet' });
    expect(change({}, { qa: { model: 'opus' } }, more).add).toEqual([
      { role: { id: 'qa', title: 'QA', model: 'opus' }, chosen: { model: true, effort: false } },
    ]);
  });
});
