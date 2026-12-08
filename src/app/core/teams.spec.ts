import { SessionSummary } from './models';
import {
  RoleView,
  TakeCandidates,
  TeamTask,
  TeamView,
  applyOverrides,
  columns,
  lines,
  machineWords,
  needsDangerous,
  openCount,
  parseTemplate,
  roleComputer,
  roleFolderHere,
  roleStatusLine,
  takeCandidates,
  templateJson,
  upsertTask,
  upsertTeam,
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

const ids = (c: TakeCandidates) => ({
  elsewhere: c.elsewhere.map((s) => s.id),
  ours: c.ours.map((s) => s.id),
});

describe('teams helpers', () => {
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
    });
    expect(shown).not.toContain('builtin');
    expect(shown).not.toContain('report');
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
});
