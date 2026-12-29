import { ActivityEvent, GoalCost } from '../activity';
import { normalizeApplication } from '../application';
import { ProjectInfo, SessionSummary } from '../models';
import {
  Decision,
  MessageSent,
  RoleRequest,
  TeamGoal,
  TeamNeedOf,
  WorkDiff,
  TeamMessage,
  TeamTask,
  TeamTemplate,
  TeamView,
  TeamsFrame,
  TemplateEntry,
} from '../teams';
import { defaultPolicy } from './mock-capacity';
import { MockTeams, templateWarnings, validateTemplate } from './mock-teams';

describe('MockTeams', () => {
  let frames: TeamsFrame[];
  let desktop: boolean;
  let mock: MockTeams;
  const projects: ProjectInfo[] = [
    { name: 'storefront', path: '/Users/marcus/dev/storefront' },
    { name: 'shop', path: '/Users/marcus/dev/shop' },
  ];

  beforeEach(() => {
    frames = [];
    desktop = true;
    mock = new MockTeams({
      get desktop() {
        return desktop;
      },
      broadcast: (f) => frames.push(f),
      projects: () => projects,
      sessions: () => [] as SessionSummary[],
      policy: defaultPolicy,
    });
  });

  const call = async (path: string, method = 'GET', body?: unknown) => {
    const r = mock.route(path, method, body);
    expect(r, `${method} ${path}`).not.toBeNull();
    const res = r as Response;
    return { status: res.status, body: res.status === 204 ? null : await res.json() };
  };

  it('runs a role with what is chosen for it, else by the model rules', async () => {
    const runs = async (body: object) =>
      (await call('/teams/models', 'POST', { template: 'software-delivery', ...body })).body.roles;
    const before = await runs({});
    expect(before.lead.runs).toEqual([
      expect.objectContaining({ classes: ['plan'], model: 'opus', effort: 'high', ruled: true }),
    ]);
    expect(before.backend.runs[0]).toMatchObject({ model: 'sonnet', effort: 'medium' });
    const overrides = { backend: { model: 'opus', effort: 'max' }, scout: { effort: 'max' } };
    const chosen = await runs({ overrides, quick: true });
    expect(chosen.backend).toMatchObject({ runs: [overrides.backend], chosen: overrides.backend });
    // An effort of yours holds in a team that aims for a first version soon.
    expect(chosen.scout).toMatchObject({ runs: [{ model: 'haiku', effort: 'max' }] });

    // A start keeps it, and an edit gives it back or chooses anew.
    const adapted = structuredClone(
      (await call('/team-templates')).body.templates.find(
        (t: TemplateEntry) => t.id === 'software-delivery',
      ),
    );
    adapted.roles = adapted.roles.filter((r: { id: string }) => r.id !== 'scout');
    adapted.flow = [];
    const start = { project: '/Users/marcus/dev/shop', template: 'software-delivery', adapted };
    const { status, body } = await call('/teams', 'POST', {
      ...start,
      overrides: { backend: overrides.backend },
    });
    expect(status).toBe(201);
    const role = (t: TeamView, id: string) => t.roles.find((r) => r.id === id);
    expect(role(body, 'scout')).toBeUndefined();
    expect(role(body, 'backend')).toMatchObject({
      ...overrides.backend,
      chosen: overrides.backend,
    });
    // One that never ran has no model unless you chose it.
    expect(role(body, 'reviewer')?.model).toBeUndefined();
    await call(`/teams/${body.id}/roles/reviewer/start`, 'POST');
    const ran = await call(`/teams/${body.id}`);
    expect(role(ran.body, 'reviewer')).toMatchObject({ model: 'opus', effort: 'high' });
    const at = `/teams/${body.id}/roles/backend`;
    const back = await call(at, 'PATCH', { chosen: { model: false } });
    expect(role(back.body, 'backend')?.chosen).toEqual({ effort: 'max' });
    const anew = await call(at, 'PATCH', { role: { model: 'haiku' } });
    expect(role(anew.body, 'backend')).toMatchObject({
      model: 'haiku',
      chosen: { model: 'haiku', effort: 'max' },
    });
    // What was chosen then comes back with the settings then.
    const versions = await call(`/teams/${body.id}/revisions/2`);
    expect(versions.body.chosen).toEqual({ backend: { effort: 'max' } });

    adapted.roles[0].title = '';
    adapted.roles[0].id = 'Not an id';
    expect(
      (await call('/teams', 'POST', { ...start, project: '/Users/marcus/dev/other' })).status,
    ).toBe(422);
  });

  it('lists the built-in templates, two of yours, and a demo team in every state', async () => {
    const { body } = await call('/team-templates');
    const list = body.templates as TemplateEntry[];
    const builtin = list.filter((t) => t.builtin);
    expect(list.map((t) => t.id)).toEqual([
      'software-delivery',
      'spec-driven-delivery',
      'end-to-end-delivery',
      'bug-fixing',
      'several-projects',
      'across-computers',
      'mac-windows-delivery',
      'several-teams',
      'module-team',
      'maintenance-crew',
      'migration',
      'security-review',
      'product-discovery',
      'game-studio',
      'mobile-app',
      'website',
      'campaign-studio',
      'marketing-campaign',
      'content-production',
      'documentation',
      'long-form-writing',
      'localization',
      'course-design',
      'research',
      'data-analysis',
      'browser-operations',
      'support-kb',
      'proposal-response',
      'contract-review',
      'hiring-kit',
      'event-planning',
      'weekly-newsletter',
      'app-and-api',
    ]);
    // Built-ins with the server's flows (arranged by the editor), yours
    // placed by it.
    expect(builtin.map((t) => t.flow?.length ?? 0)).toEqual([
      2, 0, 0, 0, 3, 2, 0, 0, 0, 0, 4, 4, 8, 8, 5, 6, 12, 6, 5, 1, 2, 1, 3, 2, 3, 1, 2, 4, 3, 4, 3,
    ]);
    const content = builtin.find((t) => t.id === 'content-production');
    expect(content?.flow?.[0]).toEqual({
      from: 'planner',
      to: 'scriptwriter',
      note: 'the outline',
    });
    expect(content?.layout).toBeUndefined();
    // Software delivery's work goes to its reviewer, then to the lead.
    expect(list[0].review?.stages.map((s) => s.by)).toEqual(['reviewer', 'lead']);
    expect(builtin.every((t) => validateTemplate(t).length === 0)).toBe(true);
    // Each says what it is for, with a worked example to start from.
    expect(builtin.every((t) => !!t.category && !!t.examples?.[0]?.brief)).toBe(true);
    const [newsletter, appAndApi] = list.slice(builtin.length);
    expect(newsletter.builtin).toBe(false);
    expect(Object.keys(newsletter.layout ?? {})).toContain('@merge');
    expect(validateTemplate(newsletter)).toEqual([]);
    // One with folders besides the project.
    expect(appAndApi.folders?.map((f) => f.id)).toEqual(['api', 'docs']);
    expect(appAndApi.roles.find((r) => r.id === 'backend')?.folder).toBe('api');
    const teams = (await call('/teams')).body.teams as TeamView[];
    expect(teams.map((t) => t.label)).toEqual(['storefront', 'superapp-pay', 'superapp']);
    const states = teams[0].roles.map((r) => r.state);
    expect(states).toEqual(['idle', 'running', 'waiting', 'stopped', 'running']);
    expect(teams[0].roles[2].waitReasons?.length).toBe(2);
    const tasks = (await call(`/teams/${teams[0].id}/tasks`)).body.tasks as TeamTask[];
    expect(new Set(tasks.map((t) => t.status)).size).toBeGreaterThan(4);
  });

  it('has an application of several teams, linked as the server links them', async () => {
    const team = async (id: string) => (await call(`/teams/${id}`)).body as TeamView;
    const [app, pay] = ['tm_demo00000002', 'tm_demo00000003'];
    const shop = await team(app);
    expect(shop.leads).toEqual([{ team: pay, label: 'superapp-pay' }]);
    expect(shop.teamSlots?.map((s) => [s.id, s.started?.label])).toEqual([
      ['pay', 'superapp-pay'],
      ['map', undefined],
    ]);
    expect((await team(pay)).ledBy).toMatchObject({ team: app, copy: true, plans: 'lead' });
    // Its plan waits for the leading lead, until the link leaves it to you.
    expect((await team(pay)).needs).toBeUndefined();
    const link = await call(`/teams/${pay}/link`, 'PATCH', { plans: 'user' });
    expect(link.body.needs[0]).toMatchObject({ kind: 'plan', goal: 2 });

    // What another team waits for ends once you confirmed it.
    const refused = async (path: string, method: string, body?: unknown) => {
      const r = await call(path, method, body);
      expect([r.status, r.body.error.code]).toEqual([409, 'confirm_links']);
      return r.body.error.links[0];
    };
    const cancel = { status: 'cancelled' };
    expect(await refused(`/teams/${app}/tasks/3`, 'PATCH', cancel)).toMatchObject({
      leads: false,
      goal: 2,
      openTasks: 1,
    });
    expect(await refused(`/teams/${pay}/goals/2`, 'PATCH', cancel)).toMatchObject({
      leads: true,
      task: 3,
    });
    await refused(`/teams/${pay}/stop`, 'POST', {});
    const stopped = await call(`/teams/${pay}/stop`, 'POST', { confirmLinks: true });
    expect(stopped.body.stopped).toBe(true);
    expect((await team(app)).needs?.map((n) => n.kind)).toEqual(['teamRequest', 'teamStopped']);
    expect((await call(`/teams/${pay}`, 'DELETE')).status).toBe(409);
    const sure = new URLSearchParams({ confirmLinks: 'true' });
    expect(mock.route(`/teams/${pay}`, 'DELETE', undefined, sure)?.status).toBe(204);
    const tasks = (await call(`/teams/${app}/tasks`)).body.tasks as TeamTask[];
    expect(tasks.find((t) => t.id === 3)?.status).toBe('failed');
    expect((await team(app)).leads).toBeUndefined();
  });

  it('reads the application at once, and pauses, continues and stops it', async () => {
    const [app, pay] = ['tm_demo00000002', 'tm_demo00000003'];
    const read = async (id: string) =>
      normalizeApplication((await call(`/teams/${id}/application`)).body);
    const at = await read(pay);
    expect(await read(app)).toEqual(at);
    expect(at.teams.map((t) => [t.label, !!t.ledBy])).toEqual([
      ['superapp', false],
      ['superapp-pay', true],
    ]);
    // What somebody has to decide comes before the work under way.
    expect(at.teams[0].goals[0].next).toMatchObject({ who: 'lead', kind: 'review', task: 2 });
    expect(at.teams[1].goals.map((g) => [g.id, g.task, g.next?.who, g.next?.kind])).toEqual([
      [3, 5, 'role', 'work'],
      [2, 3, 'team', 'approve'],
    ]);
    expect(at.teams[1].goals[1].shared?.files).toEqual(['docs/contracts/payments.md']);
    expect(at.teams[1].tasks.map((t) => [t.id, t.wait, t.after?.[0]?.roleTitle])).toEqual([
      [2, undefined, undefined],
      [3, 'team', undefined],
      [5, 'team', undefined],
      [6, 'deps', 'Contracts'],
    ]);
    expect(at.needs.map((n) => [n.label, n.kind])).toEqual([['superapp', 'teamRequest']]);
    const sum = at.teams.reduce((n, t) => n + (t.cost?.costUsd ?? 0), 0);
    expect(at.total?.costUsd).toBeCloseTo(sum);

    const act = (what: string, body: object = {}) =>
      call(`/teams/${app}/application/${what}`, 'POST', body);
    const asked = await act('pause');
    expect([asked.status, asked.body.error.code]).toEqual([409, 'confirm_pause']);
    expect(asked.body.error.roles[0]).toMatchObject({ team: pay, label: 'superapp-pay' });
    const paused = normalizeApplication((await act('pause', { confirmed: true })).body);
    expect(paused.teams.every((t) => t.paused?.whole)).toBe(true);
    // One that goes on by itself is no longer held with the others.
    await call(`/teams/${pay}/unpause`, 'POST');
    await call(`/teams/${pay}/pause`, 'POST', { confirmed: true });
    const on = normalizeApplication((await act('unpause')).body);
    expect(on.teams.map((t) => !!t.paused)).toEqual([false, true]);
    expect((await act('unpause')).body.error.code).toBe('not_paused');
    const stopped = normalizeApplication((await act('stop')).body);
    expect(stopped.teams.every((t) => t.stopped && !t.paused)).toBe(true);
    expect((await act('stop')).body.error.code).toBe('team_stopped');
  });

  it('starts the team a lead asks for in a copy, and declines one', async () => {
    const app = 'tm_demo00000002';
    const body = { project: '/Users/marcus/dev/superapp', name: 'superapp-chat' };
    const seen = await call('/teams/copies', 'POST', { ...body, dryRun: true });
    expect(seen.body).toMatchObject({ exists: false, fits: true, branch: 'main' });
    desktop = false;
    expect((await call('/teams/copies', 'POST', body)).status).toBe(403);
    desktop = true;
    const copy = await call('/teams/copies', 'POST', body);
    expect(copy.status).toBe(201);
    const ledBy = { team: app, request: 1 };
    const started = await call('/teams', 'POST', {
      project: copy.body.path,
      template: 'research',
      ledBy,
    });
    expect(started.status).toBe(201);
    expect(started.body.copyOf).toBe(body.project);
    expect(started.body.ledBy).toMatchObject({ slot: 'chat', owns: ['src/chat/**'], copy: true });
    const shop = (await call(`/teams/${app}`)).body as TeamView;
    expect(shop.teamRequests).toBeUndefined();
    expect(shop.leads?.length).toBe(2);
    const again = await call(`/teams/${app}/team-requests/1`, 'POST', { allow: false });
    expect(again.body.error.code).toBe('request_decided');
    // One that works for another leads none.
    const deeper = await call('/teams', 'POST', {
      project: '/Users/marcus/dev/shop',
      template: 'research',
      ledBy: { team: started.body.id },
    });
    expect(deeper.body.error.code).toBe('team_is_led');
    // A task for it waits for it.
    const made = await call(`/teams/${app}/tasks`, 'POST', {
      title: 'Chat',
      team: 'superapp-chat',
    });
    expect(made.body.wait).toEqual({ kind: 'team', team: 'superapp-chat' });
    expect(made.body.blocked).toBe('Goes to the superapp-chat team next.');
  });

  it('starts a team with the server refusals', async () => {
    expect(
      (await call('/teams', 'POST', { project: '/nowhere', template: 'research' })).status,
    ).toBe(422);
    const taken = await call('/teams', 'POST', {
      project: '/Users/marcus/dev/storefront',
      template: 'research',
    });
    expect(taken.status).toBe(409);
    desktop = false;
    const danger = await call('/teams', 'POST', {
      project: '/Users/marcus/dev/shop',
      template: 'research',
      overrides: { researcher: { permissionMode: 'bypassPermissions' } },
    });
    expect(danger.status).toBe(403);
    const ok = await call('/teams', 'POST', {
      project: '/Users/marcus/dev/shop',
      template: 'software-delivery',
      brief: 'Do it',
    });
    expect(ok.status).toBe(201);
    expect(ok.body.label).toBe('shop');
    expect(ok.body.roles[0].state).toBe('starting');
    expect(frames.some((f) => f.team?.id === ok.body.id)).toBe(true);
  });

  it('makes a new project on the desktop, and starts a team across its folders', async () => {
    const make = (name: string) =>
      call('/teams/projects', 'POST', { parent: '/Users/marcus/dev', name });
    desktop = false;
    expect((await make('garden')).status).toBe(403);
    desktop = true;
    expect((await make('a/b')).status).toBe(422);
    const made = await make('garden');
    expect(made.status).toBe(201);
    expect(made.body.path).toBe('/Users/marcus/dev/garden');
    expect((await make('garden')).status).toBe(409);
    // The folder the template needs besides the project.
    const missing = await call('/teams', 'POST', {
      project: made.body.path,
      template: 'app-and-api',
    });
    expect(missing.status).toBe(422);
    expect(missing.body.error.code).toBe('folder_missing');
    const started = await call('/teams', 'POST', {
      project: made.body.path,
      template: 'app-and-api',
      folders: { api: { path: 'D:\\dev\\api', machine: 'DESKTOP-PC' } },
      overrides: { backend: { account: 'acc_work' } },
    });
    expect(started.status).toBe(201);
    const team = started.body as TeamView;
    expect(team.folders?.map((f) => [f.id, f.path ?? null, f.machine ?? null])).toEqual([
      ['api', 'D:\\dev\\api', 'DESKTOP-PC'],
      ['docs', null, null],
    ]);
    const backend = team.roles.find((r) => r.id === 'backend');
    expect(backend?.folder).toBe('api');
    expect(backend?.account).toBe('acc_work');
    expect(team.roles.find((r) => r.id === 'lead')?.account).toBeUndefined();
  });

  it('works the board and publishes each task', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    const created = await call(`/teams/${team.id}/tasks`, 'POST', {
      title: 'Footer',
      role: 'frontend',
      priority: 3,
    });
    expect(created.status).toBe(201);
    const id = created.body.id as number;
    expect(frames.some((f) => f.task?.id === id && f.teamId === team.id)).toBe(true);
    const moved = await call(`/teams/${team.id}/tasks/${id}`, 'PATCH', { priority: 0 });
    expect(moved.body.priority).toBe(0);
    expect(moved.body.history.at(-1).action).toBe('priority');
    const bad = await call(`/teams/${team.id}/tasks/${id}`, 'PATCH', { status: 'sideways' });
    expect(bad.status).toBe(422);
    const cancelled = await call(`/teams/${team.id}/tasks/${id}`, 'PATCH', { status: 'cancelled' });
    expect(cancelled.body.status).toBe('cancelled');
    expect(
      (await call(`/teams/${team.id}/tasks/${id}`, 'PATCH', { status: 'cancelled' })).status,
    ).toBe(200);
    expect(
      (await call(`/teams/${team.id}/tasks`, 'POST', { title: 'x', role: 'nobody' })).status,
    ).toBe(422);
  });

  it('keeps a thread and answers a message as the server does', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    const seeded = (await call(`/teams/${team.id}/messages`)).body.messages as TeamMessage[];
    expect(seeded.map((m) => m.id)).toEqual([1, 2, 3, 4, 5]);
    expect(seeded[3]).toEqual(expect.objectContaining({ from: 'user', by: 'desktop', task: 5 }));

    // The lead's session runs: it takes the message at once.
    const sent = await call(`/teams/${team.id}/messages`, 'POST', {
      to: 'lead',
      text: '  Keep the old form for a week.  ',
      task: 3,
    });
    expect(sent.status).toBe(201);
    const out = sent.body as MessageSent;
    expect(out.message).toEqual(
      expect.objectContaining({ id: 6, from: 'user', to: 'lead', task: 3, by: 'desktop' }),
    );
    expect(out.message.text).toBe('Keep the old form for a week.');
    expect(out.delivered).toEqual(['lead']);
    expect(out.waiting).toBeUndefined();
    expect(frames.at(-1)).toEqual({ t: 'teams', teamId: team.id, message: out.message });

    // To every role: the ones not running get it later, and say why.
    const all = (await call(`/teams/${team.id}/messages`, 'POST', { to: 'all', text: 'Hi' }))
      .body as MessageSent;
    expect(all.message.to).toBe('all');
    expect(all.delivered).toEqual(['lead', 'frontend', 'reviewer']);
    expect(all.waiting?.map((w) => w.role)).toEqual(['backend', 'scout']);
    expect(all.waiting?.[0].why).toContain('not running');
    expect(all.message.waiting).toEqual(['backend', 'scout']);

    // The server's refusals.
    const post = (body: unknown) => call(`/teams/${team.id}/messages`, 'POST', body);
    expect((await post({ to: 'lead', text: '   ' })).status).toBe(422);
    expect((await post({ to: 'nobody', text: 'x' })).body.error.code).toBe('invalid_message');
    expect((await post({ to: 'lead', text: 'x', task: 99 })).status).toBe(422);
    expect((await post({ to: 'lead', text: 'x'.repeat(4001) })).status).toBe(422);
    await call(`/teams/${team.id}/stop`, 'POST');
    expect((await post({ to: 'lead', text: 'x' })).body.error.code).toBe('team_stopped');
  });

  it('keeps goals, waits and rulings as the server does', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    expect(team.approvals).toEqual({ plan: 'user', finish: 'user' });
    expect(team.briefGoal).toBe(1);
    const goals = (await call(`/teams/${team.id}/goals`)).body.goals as TeamGoal[];
    expect(goals.map((g) => [g.id, g.status, !!g.askedAt])).toEqual([
      [1, 'active', false],
      [2, 'planning', true],
      [3, 'active', false],
      [5, 'planning', false],
      [6, 'active', false],
      [4, 'done', false],
    ]);
    const task = async (id: number) =>
      ((await call(`/teams/${team.id}/tasks`)).body.tasks as TeamTask[]).find(
        (t) => t.id === id,
      ) as TeamTask;
    // Every kind of wait is on the board.
    expect((await task(3)).wait?.kind).toBe('need');
    expect((await task(4)).wait).toEqual({ kind: 'deps', on: [2] });
    expect((await task(5)).wait).toEqual({ kind: 'goal', on: [2] });
    expect((await task(7)).wait).toEqual({ kind: 'proposal' });

    // Only a plan the lead asked about goes back, with what to change.
    const goal = (n: number) => `/teams/${team.id}/goals/${n}`;
    expect((await call(`${goal(1)}/send-back`, 'POST', { note: 'x' })).status).toBe(409);
    expect((await call(`${goal(2)}/send-back`, 'POST', { note: ' ' })).status).toBe(422);
    // Approved: the task that waited for it may start.
    frames.length = 0;
    const approved = await call(goal(2), 'PATCH', { status: 'active' });
    expect(approved.body.status).toBe('active');
    expect(approved.body.askedAt).toBeUndefined();
    expect(approved.body.base).toBeTruthy();
    expect(frames.some((f) => f.goal?.id === 2 && f.teamId === team.id)).toBe(true);
    const five = frames.find((f) => f.task?.id === 5)?.task;
    expect(five?.wait).toBeUndefined();
    expect(five?.blocked).toBeUndefined();
    expect((await task(5)).history?.at(-1)?.action).toBe('may start');

    // A wait for the plan or for other tasks is nobody's to lift by hand;
    // a proposal is accepted; a cycle is refused.
    const patch = (id: number, body: unknown) =>
      call(`/teams/${team.id}/tasks/${id}`, 'PATCH', body);
    expect((await patch(4, { blocked: '' })).status).toBe(409);
    expect((await patch(7, { blocked: '' })).body.wait).toBeUndefined();
    const cycle = await patch(2, { dependsOn: [4] });
    expect(cycle.status).toBe(422);
    expect(cycle.body.error.message).toBe('Task 2 would end up waiting for itself.');
    // Its tasks not ended, a goal is not done.
    expect((await call(goal(1), 'PATCH', { status: 'done', report: 'x' })).status).toBe(409);

    // Rulings, on a goal and on its tasks; one that says less is refused.
    const ruled = await call(goal(1), 'PATCH', {
      ruling: { decided: 'Ship it', why: 'It works', costIfWrong: 'A patch release' },
    });
    expect(ruled.body.history.at(-1).action).toBe('ruling');
    expect((await call(goal(1), 'PATCH', { ruling: { decided: 'x', why: 'y' } })).status).toBe(422);
    const decisions = async (query: string) => {
      const r = mock.route(
        `/teams/${team.id}/decisions`,
        'GET',
        undefined,
        new URLSearchParams(query),
      ) as Response;
      return ((await r.json()).decisions as Decision[]).map((d) => d.decided);
    };
    expect(await decisions('goal=1')).toEqual([
      'bcrypt with a cost of 10 for the password hashes',
      'Ship it',
    ]);
    expect(await decisions('task=2')).toEqual(['bcrypt with a cost of 10 for the password hashes']);
    expect(await decisions('goal=2')).toEqual([]);
  });

  it('holds what builds on finished work until it is merged, as the server does', async () => {
    const { body } = await call('/teams');
    const id = (body.teams as TeamView[]).find((t) => t.roles.length > 2 && !t.stopped)!.id;
    const task = async (n: number) =>
      ((await call(`/teams/${id}/tasks`)).body.tasks as TeamTask[]).find((t) => t.id === n)!;
    // Work of its own waits for the lead's merge; none of its own, never.
    const done = await call(`/teams/${id}/tasks/2`, 'PATCH', { status: 'done' });
    expect(done.body.merge).toMatchObject({ state: 'waiting', commit: done.body.work.head });
    expect((await call(`/teams/${id}/tasks/9`, 'PATCH', { status: 'done' })).body.merge).toBe(
      undefined,
    );
    expect(await task(4)).toMatchObject({
      status: 'todo',
      wait: { kind: 'merge', on: [2] },
      blocked: 'Waits for the work of task 2 to be merged.',
    });
    const refused = await call(`/teams/${id}/tasks/4`, 'PATCH', { blocked: '' });
    expect(refused.status).toBe(409);
    expect(refused.body.error.message).toContain('waits for the work of task 2 to be merged');
    // Said to be merged: what builds on it may start.
    frames.length = 0;
    const said = await call(`/teams/${id}/tasks/2`, 'PATCH', { merged: true });
    expect(said.body.merge.state).toBe('said');
    expect((await task(4)).wait).toBe(undefined);
    expect(frames.some((f) => f.task?.id === 4)).toBe(true);
    // Opened again, it has nothing to merge until it is done again.
    const open = await call(`/teams/${id}/tasks/2`, 'PATCH', { status: 'todo' });
    expect(open.body.merge).toBe(undefined);
  });

  it("reads a goal's whole change and takes your verdict in its final review", async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    const goal = (n: number) => `/teams/${team.id}/goals/${n}`;
    const diff = async (n: number, query: string) => {
      const r = mock.route(`${goal(n)}/diff`, 'GET', undefined, new URLSearchParams(query));
      const res = r as Response;
      return { status: res.status, body: await res.json() };
    };
    // From where its plan was approved; the patches only when asked.
    const whole = (await diff(3, 'max=0')).body as WorkDiff;
    expect(whole.goal).toBe(3);
    expect(whole.git).toBe(true);
    expect(whole.base).toBe('2c26b46b68ffc68ff99b453c1d30413413422d70');
    expect(whole.branch).toBe('main');
    expect(whole.files?.map((f) => [f.path, !!f.patch])).toEqual([
      ['src/server/auth/logout.ts', false],
      ['src/server/auth/logout.test.ts', false],
    ]);
    expect((await diff(3, 'from=lastReview')).status).toBe(422);
    // A goal that is done: its change ends where it closed.
    const done = (await diff(4, 'max=0')).body as WorkDiff;
    expect(done.head).toBe('b6589fc6ab0dc82cf12099d1c2d40ab994e8410c');
    expect(done.notes?.[0]).toContain('Goal 4 is done');
    const unapproved = await diff(2, '');
    expect(unapproved.status).toBe(409);
    expect(unapproved.body.error.code).toBe('diff_not_recorded');

    // Goal 3 waits at your stage; goal 1 has no final review yet.
    const three = (await call(goal(3))).body as TeamGoal;
    expect(three.review?.at).toEqual({ stage: 'user', reviewer: 'user', round: 1 });
    expect(three.review?.verdicts?.map((v) => v.by)).toEqual(['reviewer', 'lead']);
    const verdict = (n: number, body: unknown) => call(`${goal(n)}/review`, 'POST', body);
    expect((await verdict(1, { verdict: 'approve' })).body.error.code).toBe('goal_conflict');
    expect((await verdict(4, { verdict: 'approve' })).status).toBe(409);
    // Changes say what to change.
    expect((await verdict(3, { verdict: 'changes', spec: 'ok' })).status).toBe(422);
    frames.length = 0;
    const changes = await verdict(3, {
      verdict: 'changes',
      spec: 'ok',
      findings: [{ severity: 'important', text: 'Ask before signing out.' }],
    });
    expect(changes.status).toBe(200);
    expect(changes.body.review.state).toBe('changes');
    expect(changes.body.review.verdicts.at(-1)).toEqual(
      expect.objectContaining({ by: 'user (desktop)', stage: 'user', verdict: 'changes' }),
    );
    expect(frames.some((f) => f.goal?.id === 3 && f.teamId === team.id)).toBe(true);
    // Then yours may only approve the change as it is.
    const again = await verdict(3, {
      verdict: 'changes',
      findings: [{ severity: 'important', text: 'x' }],
    });
    expect(again.status).toBe(422);
    expect(again.body.error.message).toContain('approve it');
    const approved = await verdict(3, { verdict: 'approve', summary: 'Fine as it is.' });
    expect(approved.body.review.state).toBe('approved');
    expect(approved.body.review.approvedAt).toBeGreaterThan(0);
    expect(approved.body.history.at(-1).detail).toBe("approved: the finish step is the lead's");
    expect((await verdict(3, { verdict: 'approve' })).status).toBe(409);
  });

  it('refuses a verdict on work that moved on, and an approval of a plan that changed', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    // Task 9 waits at the lead's stage: a verdict names the commit it read.
    const nine = (await call(`/teams/${team.id}/tasks/9`)).body as TeamTask;
    const review = (body: unknown) => call(`/teams/${team.id}/tasks/9/review`, 'POST', body);
    const moved = await review({ verdict: 'approve', head: 'feedfacecafe' });
    expect(moved.status).toBe(409);
    expect(moved.body.error.code).toBe('work_moved');
    expect(moved.body.error.message).toContain('its work is at');
    expect((await review({ verdict: 'approve', head: nine.work?.head })).status).toBe(200);

    // Goal 3's final verdict names where the team's branch was read.
    const goal = (n: number) => `/teams/${team.id}/goals/${n}`;
    const tip = ((await call(`${goal(3)}/diff`)).body as WorkDiff).head;
    const verdict = (body: unknown) => call(`${goal(3)}/review`, 'POST', body);
    const behind = await verdict({ verdict: 'approve', head: '2c26b46b68ff' });
    expect(behind.status).toBe(409);
    expect(behind.body.error.code).toBe('work_moved');
    expect(behind.body.error.message).toContain("the team's branch is at");
    expect((await verdict({ verdict: 'approve', head: tip })).status).toBe(200);

    // Goal 2 plans: it shows its plan's revision, which its tasks change.
    const rev = async () => ((await call(goal(2))).body as TeamGoal).planRev;
    const seen = await rev();
    expect(seen).toMatch(/^[0-9a-f]{16}$/);
    const listed = (await call(`/teams/${team.id}/goals`)).body.goals as TeamGoal[];
    expect(listed.find((g) => g.id === 2)?.planRev).toBe(seen);
    expect(listed.find((g) => g.id === 1)?.planRev).toBeUndefined();
    const edited = await call(`/teams/${team.id}/tasks/5`, 'PATCH', { priority: 1 });
    expect(edited.status).toBe(200);
    const now = await rev();
    expect(now).not.toBe(seen);
    const stale = await call(goal(2), 'PATCH', { status: 'active', planRev: seen });
    expect(stale.status).toBe(409);
    expect(stale.body.error.code).toBe('plan_changed');
    const approved = await call(goal(2), 'PATCH', { status: 'active', planRev: now });
    expect(approved.body.status).toBe('active');
    expect(approved.body.planRev).toBeUndefined();
  });

  it('goes on without a computer that is off, and hands out what a check made', async () => {
    const id = 'tm_demo00000001';
    const pc = 'f'.repeat(32);
    const skip = (machine: string) => call(`/teams/${id}/goals/6/gate/skip`, 'POST', { machine });
    expect((await skip('x')).body.error.code).toBe('gate_not_waiting');
    const goal = (await skip(pc)).body as TeamGoal;
    const step = goal.review?.gate?.steps?.[1];
    expect(goal.review?.gate?.state).toBe('cancelled');
    expect(step).toMatchObject({ skippedBy: 'user (desktop)', note: 'DESKTOP-PC is offline.' });
    expect(step?.waits).toBeUndefined();
    expect((await skip(pc)).status).toBe(409);
    await Promise.resolve();
    const team = (await call(`/teams/${id}`)).body as TeamView;
    expect(team.needs?.map((n) => n.kind)).not.toContain('checkWaits');

    // The installer of goal 3: its log there, its file, and no other.
    const q = new URLSearchParams({ check: 'installer' });
    const log = await mock.route(`/teams/${id}/goals/3/gate`, 'GET', undefined, q)?.json();
    expect(log.log.text).toContain('storefront-1.5.0-x64.msi');
    const file = (n: number) => `/teams/${id}/goals/3/packages/installer/${n}`;
    expect((await call(`${file(1)}/reveal`, 'POST')).status).toBe(204);
    expect((await call(file(2))).body.error.code).toBe('package_not_found');
  });

  it("asks to confirm the gate's command before a team runs it unasked", async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    expect(team.integration.gateRunner).toBe('auto');
    // Resuming the demo team: its commands first (the gate, then the
    // build and the Windows installer on a goal's whole change, each with
    // its computer and its files), then their SHA-256 back.
    const asked = await call(`/teams/${team.id}/resume`, 'POST', {});
    expect(asked.status).toBe(409);
    expect(asked.body.error.code).toBe('confirm_command');
    expect(asked.body.error.command).toBe('npm test\nnpm run build\nnpm run package');
    expect(asked.body.error.commands).toEqual([
      { id: 'gate', title: '', cmd: 'npm test' },
      { id: 'build', title: 'The build', cmd: 'npm run build' },
      {
        id: 'installer',
        title: 'The Windows installer',
        cmd: 'npm run package',
        computer: 'DESKTOP-PC',
        machine: 'f'.repeat(32),
        files: ['out/*.msi'],
      },
    ]);
    expect(team.checkMachines).toEqual([
      { check: 'installer', machine: 'f'.repeat(32), name: 'DESKTOP-PC' },
    ]);
    expect(asked.body.error.sha256).toMatch(/^[0-9a-f]{64}$/);
    const resumed = await call(`/teams/${team.id}/resume`, 'POST', {
      acceptCommand: asked.body.error.sha256,
    });
    expect(resumed.status).toBe(200);
    expect(
      (await call(`/teams/${team.id}/resume`, 'POST', { acceptCommand: '0'.repeat(64) })).status,
    ).toBe(409);
    // Only with the dangerous right.
    desktop = false;
    expect((await call(`/teams/${team.id}/resume`, 'POST', {})).status).toBe(403);
    desktop = true;
    // A start on a template whose gate Mother Claude runs.
    const copy = (await call('/team-templates/software-delivery/duplicate', 'POST', {})).body;
    const auto = { ...copy, integration: { ...copy.integration, gateRunner: 'auto' } };
    expect((await call(`/team-templates/${copy.id}`, 'PUT', auto)).status).toBe(200);
    const start = (body: object) =>
      call('/teams', 'POST', { project: '/Users/marcus/dev/shop', template: copy.id, ...body });
    const first = await start({});
    expect(first.body.error.code).toBe('confirm_command');
    const started = await start({ acceptCommand: first.body.error.sha256 });
    expect(started.status).toBe(201);
  });

  it("keeps built-ins fixed and validates the user's templates", async () => {
    expect((await call('/team-templates/research', 'DELETE')).status).toBe(409);
    const copy = await call('/team-templates/research/duplicate', 'POST', { name: 'Mine' });
    expect(copy.status).toBe(201);
    expect(copy.body.id).toBe('research-copy');
    const bad = await call(`/team-templates/${copy.body.id}`, 'PUT', { ...copy.body, roles: [] });
    expect(bad.status).toBe(422);
    const v = await call('/team-templates/validate', 'POST', { id: 'X Y', name: '', roles: [] });
    expect(v.body.ok).toBe(false);
    expect(
      validateTemplate({ id: 'a', name: 'A', roles: [{ id: 'r', title: 'R' }] })[0].message,
    ).toContain('lead');
    expect((await call(`/team-templates/${copy.body.id}`, 'DELETE')).status).toBe(204);
    expect(frames.filter((f) => f.templates).length).toBe(2);
  });

  it('checks review stages, the gate and the finish step as the server does', async () => {
    const roles = [
      { id: 'lead', title: 'Lead', lead: true },
      { id: 'dev', title: 'Dev' },
      { id: 'own', title: 'Own', worktree: true },
      { id: 'reader', title: 'Reader', readOnly: true },
    ];
    const paths = (t: Partial<TeamTemplate>) => validateTemplate(t).map((i) => i.path);
    expect(
      paths({
        id: 'a',
        name: 'A',
        roles,
        review: {
          stages: [
            { id: 'x', by: 'ghost' },
            { id: 'x', by: 'user' },
          ],
        },
        integration: { gateRunner: 'auto', gateMinutes: 500, finish: 'merge', target: 'main' },
      }),
    ).toEqual([
      'review.stages[0].by',
      'review.stages[1].id',
      'integration.gateMinutes',
      'integration.gateRunner',
      'integration.finish',
    ]);
    const staged: Partial<TeamTemplate> = {
      id: 'a',
      name: 'A',
      roles,
      review: { stages: [{ id: 'reader', by: 'reader' }] },
      integration: { branch: 'work', gate: 'npm test', gateRunner: 'auto', target: 'main' },
    };
    expect(validateTemplate(staged)).toEqual([]);
    // A writer in the shared checkout, the lead's gate for it, an unused
    // target: warnings, and the check answers them.
    expect(templateWarnings(staged).map((i) => i.path)).toEqual([
      'roles[1].worktree',
      'integration.gateRunner',
      'integration.target',
    ]);
    const v = await call('/team-templates/validate', 'POST', staged);
    expect(v.body.ok).toBe(true);
    expect(v.body.warnings).toHaveLength(3);
    // What a role on another computer brings back is checked only once a
    // check names a computer.
    const away: Partial<TeamTemplate> = {
      ...staged,
      roles: [roles[0], { ...roles[1], machine: 'os:windows' }, roles[2]],
      integration: { gate: 'npm test', gateRunner: 'auto' },
    };
    expect(templateWarnings(away).map((i) => i.path)).toEqual(['integration.gateRunner']);
    const checks = [{ id: 'windows', title: 'Windows', cmd: 'npm test', machine: 'os:windows' }];
    away.integration = { ...away.integration, checks };
    expect(templateWarnings(away)).toEqual([]);
  });

  it('reports a flow that names no role, a role to itself, twice, a long note', async () => {
    const roles = [
      { id: 'lead', title: 'Lead', lead: true },
      { id: 'dev', title: 'Dev' },
    ];
    const flow = [
      { from: 'dev', to: 'ghost' },
      { from: 'dev', to: 'dev' },
      { from: 'lead', to: 'dev' },
      { from: 'lead', to: 'dev', note: 'x'.repeat(201) },
      { from: 'nobody', to: 'lead' },
    ];
    const v = await call('/team-templates/validate', 'POST', {
      id: 'mine',
      name: 'Mine',
      roles,
      flow,
      integration: { mergeBy: 'ghost' },
    });
    expect(v.body.ok).toBe(false);
    expect((v.body.errors as { path: string }[]).map((e) => e.path)).toEqual([
      'flow[0].to',
      'flow[1]',
      'flow[3]',
      'flow[3].note',
      'flow[4].from',
      'integration.mergeBy',
    ]);
    // Saved, a flow and a layout stay as they were sent.
    const saved = await call('/team-templates', 'POST', {
      id: 'mine',
      name: 'Mine',
      roles,
      flow: [{ from: 'lead', to: 'dev', note: 'the plan' }],
      layout: { lead: { x: 0, y: 0 }, '@merge': { x: 300, y: 0 } },
    });
    expect(saved.status).toBe(201);
    const mine = ((await call('/team-templates')).body.templates as TemplateEntry[]).find(
      (t) => t.id === 'mine',
    );
    expect(mine?.flow).toEqual([{ from: 'lead', to: 'dev', note: 'the plan' }]);
    expect(mine?.layout?.['@merge']).toEqual({ x: 300, y: 0 });
  });

  it("changes a running team's roles and settings, with the server's refusals", async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    const base = `/teams/${team.id}`;
    const template = async () => (await call(`${base}/template`)).body as TeamTemplate;
    const before = await template();
    expect(before.roles.map((r) => r.id)).toEqual([
      'lead',
      'frontend',
      'backend',
      'scout',
      'reviewer',
    ]);
    expect(before.integration?.gateRunner).toBe('auto');
    expect(before.approvals).toEqual({ plan: 'user', finish: 'user' });
    // A role is added once; one without prompts only from the desktop.
    const docs = { id: 'docs', title: 'Docs', charter: 'Write the docs.', paths: ['docs/**'] };
    const added = await call(`${base}/roles`, 'POST', { role: docs });
    expect(added.status).toBe(201);
    expect((added.body as TeamView).roles.at(-1)).toMatchObject({
      id: 'docs',
      state: 'notStarted',
    });
    expect(frames.at(-1)?.team?.roles.some((r) => r.id === 'docs')).toBe(true);
    expect((await call(`${base}/roles`, 'POST', { role: docs })).body.error.code).toBe(
      'role_exists',
    );
    desktop = false;
    const bypass = { ...docs, id: 'ops', title: 'Ops', permissionMode: 'bypassPermissions' };
    expect((await call(`${base}/roles`, 'POST', { role: bypass })).status).toBe(403);
    // A second lead is no valid template.
    const lead2 = { ...docs, id: 'boss', title: 'Boss', lead: true };
    expect((await call(`${base}/roles`, 'POST', { role: lead2 })).status).toBe(422);
    // A change is a merge patch on the role: its id and its lead stay.
    const opus = await call(`${base}/roles/backend`, 'PATCH', { role: { model: 'opus' } });
    expect(opus.status).toBe(200);
    expect((await template()).roles.find((r) => r.id === 'backend')?.model).toBe('opus');
    const renamed = await call(`${base}/roles/backend`, 'PATCH', { role: { id: 'api' } });
    expect(renamed.body.error.code).toBe('role_id_fixed');
    const promoted = await call(`${base}/roles/backend`, 'PATCH', { role: { lead: true } });
    expect(promoted.body.error.code).toBe('lead_fixed');
    expect((await call(`${base}/roles/nobody`, 'PATCH', { role: {} })).status).toBe(404);
    // One whose session runs moves, or goes, only once it stopped.
    const moved = await call(`${base}/roles/frontend`, 'PATCH', { role: { worktree: false } });
    expect(moved.status).toBe(409);
    expect(moved.body.error.code).toBe('role_busy');
    expect((await call(`${base}/roles/frontend`, 'DELETE')).body.error.code).toBe('role_busy');
    expect((await call(`${base}/roles/lead`, 'DELETE')).body.error.message).toContain(
      'A team needs its lead',
    );
    // The scout feeds the flow; one task waits for a review, one is set aside.
    const scout = await call(`${base}/roles/scout`, 'DELETE');
    expect(scout.body.error.message).toBe(
      'The Scout role is still part of how the team works: the flow hands work to it or on from it; task 9, task 14 are not over. Change that first.',
    );
    expect((await call(`${base}/roles/docs`, 'DELETE')).status).toBe(200);
    expect((await template()).roles.some((r) => r.id === 'docs')).toBe(false);
    // Settings: only the ones a running team changes.
    expect((await call(`${base}/settings`, 'PATCH', { name: 'x' })).status).toBe(422);
    const branch = await call(`${base}/settings`, 'PATCH', { integration: { branch: 'dev' } });
    expect(branch.body.error.message).toBe(
      'integration.branch is not a setting a running team changes.',
    );
    const flow = await call(`${base}/settings`, 'PATCH', { flow: null, idleStopMinutes: 45 });
    expect(flow.status).toBe(200);
    expect((flow.body as TeamView).idleStopMinutes).toBe(45);
    expect((await template()).flow).toBeUndefined();
    // A new gate Mother Claude runs is confirmed, from the desktop.
    const gate = { integration: { gate: 'npm run check' } };
    expect((await call(`${base}/settings`, 'PATCH', gate)).status).toBe(403);
    desktop = true;
    const asked = await call(`${base}/settings`, 'PATCH', gate);
    expect(asked.status).toBe(409);
    expect(asked.body.error.code).toBe('confirm_command');
    expect(asked.body.error.command).toBe('npm run check\nnpm run build\nnpm run package');
    const sure = { ...gate, acceptCommand: asked.body.error.sha256 };
    const set = await call(`${base}/settings`, 'PATCH', sure);
    expect(set.status).toBe(200);
    expect((set.body as TeamView).integration.gate).toBe('npm run check');
    // Without the flow, only its task holds the scout.
    expect((await call(`${base}/roles/scout`, 'DELETE')).body.error.message).toBe(
      'The Scout role is still part of how the team works: task 9, task 14 are not over. Change that first.',
    );
  });

  it('takes your answers, keeps goals in order and shows what a task delivered, as the server does', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    const goal = (n: number) => `/teams/${team.id}/goals/${n}`;
    const tasks = async () => (await call(`/teams/${team.id}/tasks`)).body.tasks as TeamTask[];

    // The lead's questions: refusals first, each with the server's words.
    const ask = (q: number, body: unknown, g = 5) =>
      call(`${goal(g)}/questions/${q}`, 'POST', body);
    expect((await ask(9, { picked: [1] })).body.error.code).toBe('question_not_found');
    expect((await ask(1, { picked: [1] }, 2)).body.error.message).toBe(
      'Question 1 on goal 2 is answered already.',
    );
    const none = await ask(1, {});
    expect([none.status, none.body.error.message]).toEqual([
      422,
      'Pick an option (picked: its number), or answer in words (text).',
    ]);
    expect((await ask(1, { picked: [4] })).body.error.message).toBe(
      "Question 1's options are 1 to 3: there is no option 4.",
    );
    expect((await ask(1, { picked: [1, 2] })).body.error.message).toBe(
      'Question 1 takes one option.',
    );
    frames.length = 0;
    const one = (await ask(1, { picked: [2] })).body as TeamGoal;
    expect(one.questions?.[0].answer).toMatchObject({ by: 'desktop', picked: [2] });
    expect(one.history?.at(-1)).toMatchObject({ action: 'answered', detail: 'question 1' });
    expect(frames.some((f) => f.goal?.id === 5)).toBe(true);
    // Several options and words: the last question answered, nothing waits.
    const two = (await ask(2, { picked: [1, 3], text: ' Passkeys later. ' })).body as TeamGoal;
    expect(two.questions?.[1].answer).toMatchObject({ picked: [1, 3], text: 'Passkeys later.' });
    const team2 = (await call(`/teams/${team.id}`)).body as TeamView;
    expect(team2.needs?.some((n) => n.kind === 'question' && n.goal === 5)).toBe(false);

    // Goals in order: goal 5 comes after goal 1, which is not done; a
    // cycle and a cancelled goal are refused.
    const cycle = await call(goal(1), 'PATCH', { after: [5] });
    expect([cycle.status, cycle.body.error.code]).toEqual([422, 'invalid_goal']);
    expect(cycle.body.error.message).toBe(
      'That would be a cycle, which never starts: goal 1 would end up coming after itself.',
    );
    expect((await call(goal(5), 'PATCH', { after: [5] })).body.error.message).toBe(
      'Goal 5 cannot come after itself.',
    );
    const task = (
      await call(`/teams/${team.id}/tasks`, 'POST', {
        title: 'TOTP codes',
        goal: 'Codes from an authenticator app.',
        role: 'backend',
        goalId: 5,
      })
    ).body as TeamTask;
    expect(task.wait).toEqual({ kind: 'goal', on: [5] });
    // Its plan approved: its work waits for goal 1, and starts from where
    // goal 1's left the branch, once it is done.
    const approved = (await call(goal(5), 'PATCH', { status: 'active' })).body as TeamGoal;
    expect(approved.base).toBeUndefined();
    let waits = (await tasks()).find((t) => t.id === task.id) as TeamTask;
    expect(waits.wait).toEqual({ kind: 'after', on: [1] });
    expect(waits.blocked).toBe('Waits for goal 1 to be done: its goal comes after it.');
    const lifted = await call(`/teams/${team.id}/tasks/${task.id}`, 'PATCH', { blocked: '' });
    expect([lifted.status, lifted.body.error.message]).toEqual([
      409,
      `Task ${task.id} waits for goal 1 to be done, as its goal comes after it, and starts once it is; or change what its goal comes after (team_goal after).`,
    ]);
    // No longer after goal 1: it may start, from where the branch is now.
    const free = (await call(goal(5), 'PATCH', { after: [] })).body as TeamGoal;
    expect(free.after).toBeUndefined();
    expect(free.history?.at(-1)).toMatchObject({ action: 'comes after', detail: 'no other goal' });
    waits = (await tasks()).find((t) => t.id === task.id) as TeamTask;
    expect(waits.wait).toBeUndefined();
    await call(goal(5), 'PATCH', { status: 'cancelled' });
    const added = await call(`/teams/${team.id}/goals`, 'POST', { title: 'After', after: [5] });
    expect([added.status, added.body.error.code]).toEqual([409, 'goal_conflict']);
    const made = (await call(`/teams/${team.id}/goals`, 'POST', { title: 'Later', after: [1, 1] }))
      .body as TeamGoal;
    expect(made.after).toEqual([1]);

    // What a task delivered: the Markdown note and the image task 1 left.
    const read = (t: number, n: number) => call(`/teams/${team.id}/tasks/${t}/deliverables/${n}`);
    const md = (await read(1, 1)).body;
    expect(md).toMatchObject({
      task: 1,
      n: 1,
      path: 'docs/notes/auth-map.md',
      size: 468,
      from: 'commit',
      kind: 'text',
      format: 'markdown',
      blob: '3b18e512dba79e4c8300dd08aeb37f8e728b8dad',
    });
    expect(new TextEncoder().encode(md.text).length).toBe(468);
    const png = (await read(1, 2)).body;
    expect([png.kind, png.mime]).toEqual(['image', 'image/png']);
    expect(atob(png.data).length).toBe(99);
    expect((await read(1, 3)).body.error.code).toBe('deliverable_not_found');
    // A recording is played from an address of its own.
    expect((await read(12, 1)).body).toMatchObject({ kind: 'video', mime: 'video/mp4' });
    const film = (await call(`/teams/${team.id}/tasks/12/deliverables/1/open`)).body;
    const bytes = await (mock.route('/media', 'GET', null) as Response).arrayBuffer();
    expect([film.url.split('?')[0], bytes.byteLength]).toEqual(['/api/media', film.size]);
    expect((await read(99, 1)).body.error.code).toBe('task_not_found');
    // A task that names files to deliver, checked once it is finished.
    const bad = await call(`/teams/${team.id}/tasks`, 'POST', {
      title: 'Notes',
      deliverables: ['../notes.md'],
    });
    expect([bad.status, bad.body.error.code]).toEqual([422, 'invalid_task']);
    const notes = (
      await call(`/teams/${team.id}/tasks`, 'POST', {
        title: 'Notes',
        deliverables: ['./docs/notes.md', 'docs/notes.md', ' '],
      })
    ).body as TeamTask;
    expect(notes.deliverables).toEqual(['docs/notes.md']);
    const early = await read(notes.id, 1);
    expect([early.status, early.body.error.code]).toEqual([409, 'not_delivered']);
  });

  it('lists what needs you and answers a role the lead asks for, as the server does', async () => {
    const id = ((await call('/teams')).body.teams as TeamView[])[0].id;
    const needs = (await call('/teams/needs')).body.needs as TeamNeedOf[];
    // Oldest first: a team the lead of the demo's application asks for, a
    // question passed on to you, a lead that sits quiet
    // though reminded of the proposal it is to answer, a final review at
    // your stage, checks that wait for a computer that is off, a role that
    // waits for room, the plan that waits for you, the lead's questions on
    // a goal, a role the lead asks for, what a task waits for you to do
    // elsewhere.
    expect(needs.shift()).toMatchObject({ kind: 'teamRequest', label: 'superapp', request: 1 });
    expect(needs.map((n) => n.kind)).toEqual([
      'question',
      'stalled',
      'finalReview',
      'checkWaits',
      'roleWaits',
      'plan',
      'question',
      'roleRequest',
      'outside',
    ]);
    expect(needs.at(-1)).toMatchObject({ task: 14, detail: expect.stringContaining('https://') });
    expect(needs.every((n) => n.team === id && n.label === 'storefront')).toBe(true);
    expect(needs[1]).toMatchObject({ kind: 'stalled', role: 'lead', goal: 1, task: 7 });
    expect(needs[1].detail).toBe(
      'The Lead role has sat idle for 24 min, though Mother Claude reminded it of what waits for it: Accept task 7 «Show how strong the password is», which the frontend role proposes, or decline it (task_update).',
    );
    expect(needs[3]).toMatchObject({ goal: 6, machineName: 'DESKTOP-PC' });
    expect(needs[3].detail).toBe(
      "Goal 6's whole change has waited 14 min to be checked on DESKTOP-PC: DESKTOP-PC is offline. It runs by itself once DESKTOP-PC can; or go on without it.",
    );
    expect(needs[5]).toMatchObject({ kind: 'plan', goal: 2, title: 'Password reset by email' });
    expect(needs[6]).toMatchObject({ kind: 'question', goal: 5, title: 'Two-step sign-in' });
    expect(needs[6].task).toBeUndefined();
    expect(needs[6].detail).toBe(
      'The lead asks you about goal 5: «Who must use the second step?» (and 1 more).',
    );
    const team = (await call(`/teams/${id}`)).body as TeamView;
    expect(team.needs?.length).toBe(9);
    expect(team.roleRequests?.map((q) => q.role.id)).toEqual(['docs']);

    // Answered: refusals first, then a grant.
    expect((await call(`/teams/${id}/role-requests/9`, 'POST', { allow: true })).status).toBe(404);
    const unsaid = await call(`/teams/${id}/role-requests/1`, 'POST', {});
    expect(unsaid.body.error.code).toBe('invalid_decision');
    const granted = (
      await call(`/teams/${id}/role-requests/1`, 'POST', { allow: true, reason: 'Yes.' })
    ).body as TeamView;
    expect(granted.roles.map((r) => r.id)).toContain('docs');
    expect(granted.roleRequests).toBeUndefined();
    expect(granted.needs?.map((n) => n.kind)).not.toContain('roleRequest');
    const again = await call(`/teams/${id}/role-requests/1`, 'POST', { allow: false });
    expect(again.body.error.code).toBe('request_decided');
    const listed = (await call(`/teams/${id}/role-requests`)).body.requests as RoleRequest[];
    expect(listed[0].decided).toMatchObject({ allow: true, by: 'desktop', reason: 'Yes.' });

    // The plan approved: what the team's view says follows.
    frames.length = 0;
    await call(`/teams/${id}/goals/2`, 'PATCH', { status: 'active' });
    await Promise.resolve();
    const last = frames.filter((f) => f.team).at(-1)?.team;
    expect(last?.needs?.map((n) => n.kind)).not.toContain('plan');
    // Done elsewhere: the task goes on, and nothing is left to do there.
    const done = await call(`/teams/${id}/tasks/14`, 'PATCH', { later: 'now' });
    expect([done.status, done.body.wait, done.body.look.until > Date.now()]).toEqual([
      200,
      undefined,
      true,
    ]);
    expect(done.body.look.userDid).toContain('Confirm storefront.example');
    expect((await call(`/teams/${id}`)).body.needs.map((n: TeamNeedOf) => n.kind)).not.toContain(
      'outside',
    );
    // A stopped team needs nothing.
    await call(`/teams/${id}/stop`, 'POST');
    const left = (await call('/teams/needs')).body.needs as TeamNeedOf[];
    expect(left.filter((n) => n.team === id)).toEqual([]);
  });

  it('pauses a team after what works is confirmed, and lets it go on', async () => {
    vi.useFakeTimers();
    try {
      const team = (await call('/teams/tm_demo00000001')).body as TeamView;
      const asked = await call(`/teams/${team.id}/pause`, 'POST', {});
      expect(asked.status).toBe(409);
      expect(asked.body.error.code).toBe('confirm_pause');
      const roles = asked.body.error.roles as { role: string; preview: { moment: string } }[];
      expect(roles.map((r) => [r.role, r.preview.moment])).toEqual([
        ['frontend', 'afterStep'],
        ['reviewer', 'now'],
      ]);
      const paused = (await call(`/teams/${team.id}/pause`, 'POST', { confirmed: true }))
        .body as TeamView;
      expect(paused.paused?.pausing).toEqual(['frontend']);
      const of = (v: TeamView, id: string) => v.roles.find((r) => r.id === id);
      expect(of(paused, 'lead')?.paused).toBe('paused');
      expect(of(paused, 'frontend')?.paused).toBe('pausing');
      expect(of(paused, 'reviewer')?.paused).toBe('paused');
      // Nothing waits for room while nothing starts; nothing starts by hand.
      expect(of(paused, 'backend')?.state).toBe('notStarted');
      expect((await call(`/teams/${team.id}/roles/backend/start`, 'POST')).status).toBe(409);
      // Its step done, the frontend pauses too.
      vi.advanceTimersByTime(4000);
      const settled = (await call(`/teams/${team.id}`)).body as TeamView;
      expect(settled.paused?.pausing).toBeUndefined();
      expect(of(settled, 'frontend')?.paused).toBe('paused');
      const on = (await call(`/teams/${team.id}/unpause`, 'POST')).body as TeamView;
      expect(on.paused).toBeUndefined();
      expect(on.roles.some((r) => r.paused)).toBe(false);
      expect((await call(`/teams/${team.id}/unpause`, 'POST')).status).toBe(409);
    } finally {
      vi.useRealTimers();
    }
  });

  it('tells what happened in a team, a page at a time, and what each goal cost', async () => {
    const id = 'tm_demo00000001';
    const page = async (q: Record<string, string>) => {
      const r = mock.route(`/teams/${id}/activity`, 'GET', undefined, new URLSearchParams(q));
      expect(r).not.toBeNull();
      const res = r as Response;
      return { status: res.status, body: await res.json() };
    };
    const all = await page({ limit: '200' });
    expect(all.body.more).toBe(false);
    const events = all.body.events as ActivityEvent[];
    const ats = events.map((e) => e.at);
    expect(ats).toEqual([...ats].sort((a, c) => c - a));
    expect(new Set(events.map((e) => e.kind))).toEqual(
      new Set(['task', 'goal', 'message', 'team']),
    );
    expect(events.find((e) => e.action === 'start')?.by).toBe('user (desktop)');
    expect(events.find((e) => e.action === 'guard.deny')?.facts['file']).toBe('session.ts');
    expect(events.find((e) => e.action === 'note')?.task).toBe(3);
    // A page at a time: the next one starts before the last one shown.
    const first = await page({ limit: '5' });
    const shown = first.body.events as ActivityEvent[];
    expect(shown.length).toBeGreaterThanOrEqual(5);
    expect(first.body.more).toBe(true);
    const next = await page({ limit: '5', before: String(shown.at(-1)!.at) });
    expect((next.body.events as ActivityEvent[])[0].at).toBeLessThan(shown.at(-1)!.at);
    // One kind at a time; an unknown one is refused.
    const messages = (await page({ kind: 'message' })).body.events as ActivityEvent[];
    expect(messages.length).toBe(5);
    expect(messages.every((e) => e.kind === 'message')).toBe(true);
    const refused = await page({ kind: 'tasks' });
    expect([refused.status, refused.body.error.code]).toEqual([422, 'invalid_kind']);
    // Stopping the team is something done to it, by whoever did it.
    desktop = false;
    await call(`/teams/${id}/stop`, 'POST');
    const stop = ((await page({ kind: 'team', limit: '1' })).body.events as ActivityEvent[])[0];
    expect([stop.action, stop.by]).toEqual(['stop', 'user (phone)']);

    // What each goal cost: the goals in order, the work of no goal last.
    const { body: costs } = await call(`/teams/${id}/costs`);
    const goals = costs.goals as GoalCost[];
    const ids = goals.map((g) => g.goal);
    const numbered = ids.filter((g): g is number => g !== undefined);
    expect(numbered).toEqual([...numbered].sort((a, c) => a - c));
    if (ids.includes(undefined)) expect(ids.at(-1)).toBeUndefined();
    expect(goals[0]).toMatchObject({ goal: 1, title: 'Sign-in with a password' });
    expect(goals.every((g) => g.costUsd > 0 && g.tasks > 0)).toBe(true);
    expect(costs.total.tasks).toBe(goals.reduce((n, g) => n + g.tasks, 0));
    expect(costs.estimateNote).toMatch(/^Estimates: /);
  });

  it('keeps routines as the server does, and files one now', async () => {
    const id = 'tm_demo00000001';
    const url = `/teams/${id}/routines`;
    const team = (await call(`/teams/${id}`)).body as TeamView;
    expect(team.routines?.map((r) => [r.title, r.enabled])).toEqual([
      ['Update the dependencies', true],
      ['Read the overnight error reports', false],
    ]);
    const { body } = await call(url);
    expect(body.routines[0].task.goal).toContain('Bump the patch and minor versions');
    expect(body.zone.offsetMinutes).toBe(-new Date().getTimezoneOffset());
    // The server's refusals.
    const refusals: [unknown, string][] = [
      [
        { repeat: { kind: 'once', at: Date.now() - 3_600_000 }, task: { title: 'x' } },
        'invalid_routine',
      ],
      [{ repeat: { kind: 'daily', time: '09:00' }, task: { title: '' } }, 'invalid_task'],
      [
        { repeat: { kind: 'daily', time: '09:00' }, task: { title: 'x', role: 'nobody' } },
        'invalid_task',
      ],
      [
        { repeat: { kind: 'daily', time: '09:00' }, task: { title: 'x', goalId: 1 } },
        'invalid_routine',
      ],
    ];
    for (const [sent, code] of refusals) {
      const r = await call(url, 'POST', sent);
      expect([r.status, r.body.error.code]).toEqual([422, code]);
    }
    const preview = await call(`${url}/preview`, 'POST', {
      repeat: { kind: 'weekly', days: [1, 3], time: '09:00' },
    });
    const next = preview.body.next as number[];
    expect(next.length).toBe(3);
    expect(next.every((t) => [1, 3].includes(new Date(t).getDay()))).toBe(true);
    const made = await call(url, 'POST', {
      repeat: { kind: 'daily', time: '07:00' },
      task: { title: 'Read the alerts', role: 'scout' },
    });
    expect(made.status).toBe(201);
    expect(made.body.nextAt).toBeGreaterThan(Date.now());
    const seen = frames.filter((f) => f.team?.id === id).at(-1)?.team;
    expect(seen?.routines?.length).toBe(3);
    // File now: a task of Mother Claude's on the board.
    const filed = await call(`${url}/${made.body.id}/run`, 'POST');
    expect(filed.body.routine.runs).toBe(1);
    const task = (await call(`/teams/${id}/tasks/${filed.body.task}`)).body as TeamTask;
    expect([task.title, task.role, task.createdBy]).toEqual([
      'Read the alerts',
      'scout',
      'Mother Claude',
    ]);
    const off = await call(`${url}/${made.body.id}`, 'PATCH', { enabled: false });
    expect(off.body.enabled).toBe(false);
    const left = await call(`${url}/${made.body.id}`, 'DELETE');
    expect(left.body.routines.length).toBe(2);
    expect((await call(`${url}/${made.body.id}`, 'PATCH', {})).status).toBe(404);
  });

  it('stops and removes a team', async () => {
    const team = (await call('/teams')).body.teams[0] as TeamView;
    expect((await call(`/teams/${team.id}`, 'DELETE')).status).toBe(409);
    const stopped = await call(`/teams/${team.id}/stop`, 'POST');
    expect(stopped.body.stopped).toBe(true);
    expect((await call(`/teams/${team.id}/roles/frontend/start`, 'POST')).status).toBe(409);
    expect((await call(`/teams/${team.id}`, 'DELETE')).status).toBe(204);
    expect(frames.at(-1)?.removed).toBe(team.id);
  });
});
