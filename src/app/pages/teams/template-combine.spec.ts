import BUILTIN_TEMPLATES from '../../core/mock/builtin-templates.json';
import { validateTemplate } from '../../core/mock/mock-teams';
import { MAX_ROLES, RoleDef, TeamTemplate } from '../../core/teams';
import { TEMPLATE_ROUTINES_MAX, combine } from './template-combine';
import { boxOf, resolvedLayout, roleOf } from './template-graph';

/** The server's own built-ins (the mock's copy, pinned by a Rust test). */
const builtins = BUILTIN_TEMPLATES as unknown as TeamTemplate[];

const role = (id: string, over: Partial<RoleDef> = {}): RoleDef => ({
  id,
  title: id[0].toUpperCase() + id.slice(1),
  model: 'sonnet',
  permissionMode: 'default',
  ...over,
});

/** A lead and a writer, whose work a checker reads. */
const mine = (over: Partial<TeamTemplate> = {}): TeamTemplate => ({
  id: 'mine',
  name: 'Mine',
  roles: [role('lead', { lead: true, autostart: true }), role('writer'), role('checker')],
  flow: [{ from: 'writer', to: 'checker', note: 'the draft' }],
  integration: { branch: 'main', gate: 'make test' },
  approvals: { plan: 'user' },
  ...over,
});

/** Its lead, two cutters of one kind, a writer of its own. */
const theirs = (over: Partial<TeamTemplate> = {}): TeamTemplate => ({
  id: 'films',
  name: 'Films',
  roles: [
    role('producer', { lead: true, autostart: true, charter: 'You lead.' }),
    role('writer', { charter: 'You write scripts.', paths: ['scripts/**'], future: 7 }),
    role('cutter-1', { title: 'Cutter 1', kind: 'cutter' }),
    role('cutter-2', { title: 'Cutter 2', kind: 'cutter' }),
  ],
  flow: [
    { from: 'producer', to: 'writer', note: 'the order' },
    { from: 'writer', to: 'cutter-1', note: 'the script', weight: 3 },
    { from: 'cutter-1', to: 'producer', note: 'the film' },
  ],
  integration: { gate: 'npm test', mergeBy: 'producer' },
  review: { stages: [{ id: 'cut', by: 'producer' }] },
  approvals: { plan: 'lead' },
  ...over,
});

const all = (t: TeamTemplate) => new Set(t.roles.map((r) => r.id));
const but = (t: TeamTemplate, ...ids: string[]) =>
  new Set(t.roles.map((r) => r.id).filter((id) => !ids.includes(id)));

describe('combine', () => {
  it('adds roles whole, under ids and titles nobody has, and leaves the rest as it is', () => {
    const [a, b] = [mine(), theirs()];
    const before = structuredClone([a, b]);
    const c = combine(a, b, but(b, 'producer'));
    expect([a, b]).toEqual(before);
    expect(c.roles).toEqual([
      { from: 'writer', id: 'writer-2', title: 'Writer (Films)', led: false },
      { from: 'cutter-1', id: 'cutter-1', title: 'Cutter 1', led: false },
      { from: 'cutter-2', id: 'cutter-2', title: 'Cutter 2', led: false },
    ]);
    expect(c.template.roles.map((r) => r.id)).toEqual([
      'lead',
      'writer',
      'checker',
      'writer-2',
      'cutter-1',
      'cutter-2',
    ]);
    // What this version does not know comes along too.
    expect(roleOf(c.template, 'writer-2')).toMatchObject({
      charter: 'You write scripts.',
      paths: ['scripts/**'],
      future: 7,
    });
    expect(c.template.roles.slice(0, 3)).toEqual(a.roles);
    // Its lead stays behind: what went to it goes to this one.
    expect(c.template.flow).toEqual([
      ...(a.flow ?? []),
      { from: 'lead', to: 'writer-2', note: 'the order' },
      { from: 'writer-2', to: 'cutter-1', note: 'the script', weight: 3 },
      { from: 'cutter-1', to: 'lead', note: 'the film' },
    ]);
    expect(c.handoffs).toBe(3);
    // The reviews, the checks and the approvals are this template's.
    expect(c.template.integration).toEqual(a.integration);
    expect(c.template.review).toBeUndefined();
    expect(c.template.approvals).toEqual(a.approvals);
    expect(c.left).toEqual([]);
    expect(validateTemplate(c.template)).toEqual([]);
  });

  it('takes the other lead as a worker, or as the lead where there is none', () => {
    const [a, b] = [mine(), theirs()];
    const c = combine(a, b, new Set(['producer', 'cutter-1']));
    expect(c.roles[0]).toEqual({ from: 'producer', id: 'producer', title: 'Producer', led: true });
    const producer = roleOf(c.template, 'producer');
    expect(producer?.lead).toBeUndefined();
    expect(producer?.autostart).toBeUndefined();
    expect(producer?.charter).toBe('You lead.');
    // Added, it keeps its own handoffs: none of them goes to this lead.
    expect(c.template.flow?.slice(1)).toEqual([
      { from: 'cutter-1', to: 'producer', note: 'the film' },
    ]);
    expect(validateTemplate(c.template)).toEqual([]);

    const none = combine({ id: 'new', name: 'New', roles: [] }, b, all(b));
    expect(none.template.roles.map((r) => !!r.lead)).toEqual([true, false, false, false]);
    expect(none.roles.every((r) => !r.led)).toBe(true);
    expect(validateTemplate(none.template)).toEqual([]);
  });

  it('gives a second pair of one kind the next numbers, and shares their queue', () => {
    const [a, b] = [mine(), theirs()];
    const once = combine(a, b, new Set(['cutter-1', 'cutter-2']));
    expect(once.kinds).toEqual([]);
    const twice = combine(once.template, b, new Set(['cutter-1', 'cutter-2']));
    expect(twice.roles.map((r) => [r.id, r.title])).toEqual([
      ['cutter-3', 'Cutter 3'],
      ['cutter-4', 'Cutter 4'],
    ]);
    expect(twice.kinds).toEqual(['cutter']);
    expect(validateTemplate(twice.template)).toEqual([]);
    // A kind a role is called here, or that works in another folder, gets a
    // name of its own: the server takes neither.
    const pair = new Set(['cutter-1', 'cutter-2']);
    const named = combine(mine({ roles: [...mine().roles, role('cutter')] }), b, pair);
    expect(named.template.roles.slice(-2).map((r) => [r.id, r.kind])).toEqual([
      ['cutter-1', 'cutter-3'],
      ['cutter-2', 'cutter-3'],
    ]);
    expect(validateTemplate(named.template)).toEqual([]);
    const away = role('cutter-9', { kind: 'cutter', folder: 'studio' });
    const other = mine({ folders: [{ id: 'studio', title: 'S' }], roles: [...mine().roles, away] });
    expect(
      combine(other, b, pair)
        .template.roles.slice(-2)
        .map((r) => r.kind),
    ).toEqual(['cutter-3', 'cutter-3']);
    // Nor is a role called like a kind that is here.
    const cutter = theirs({ roles: [role('cutter')], flow: [], review: undefined });
    const called = combine(once.template, cutter, new Set(['cutter']));
    expect(called.roles.map((r) => r.id)).toEqual(['cutter-3']);
    expect(validateTemplate(called.template)).toEqual([]);
  });

  it('calls no added role by a word a review stage means the lead or you by', () => {
    const stage = { id: 'accepted', by: 'lead' };
    const a = mine({
      roles: [role('director', { lead: true })],
      flow: [],
      review: { stages: [stage] },
    });
    const b = theirs({
      roles: [role('lead', { lead: true }), role('user', { kind: 'user-2' })],
      flow: [],
      review: undefined,
    });
    const c = combine(a, b, all(b));
    expect(c.template.roles.slice(1).map((r) => [r.id, r.kind])).toEqual([
      ['lead-2', undefined],
      ['user-2', 'user-3'],
    ]);
    expect(validateTemplate(c.template)).toEqual([]);
    // Who leads may be called so.
    const none = combine({ id: 'new', name: 'New', roles: [] }, b, new Set(['lead']));
    expect(none.template.roles.map((r) => [r.id, r.lead])).toEqual([['lead', true]]);
  });

  it('names who reviewed there, and reviews nothing here', () => {
    const b = theirs({
      roles: [
        role('producer', { lead: true }),
        role('checker'),
        role('tester-1', { kind: 'tester' }),
        role('writer'),
      ],
      flow: [],
      review: {
        stages: [
          { id: 'check', by: 'checker' },
          { id: 'tried', by: 'tester', finalOnly: true },
          { id: 'accepted', by: 'lead' },
        ],
      },
    });
    const picks = but(b, 'producer');
    // (The checker here is another one.)
    const by = (who: string) => mine({ review: { stages: [{ id: 'try', by: who }] } });
    for (const a of [mine(), by('checker')]) {
      expect(combine(a, b, picks).unasked).toEqual(['Checker (Films)', 'Tester-1']);
    }
    // A stage here for its kind gives one its work.
    expect(combine(by('tester'), b, picks).unasked).toEqual(['Checker (Films)']);
  });

  it('brings the folders its roles work in, and leaves out what has no room', () => {
    const slot = (id: string, title = id) => ({ id, title });
    const b = theirs({
      folders: [slot('studio', 'The studio'), slot('shared', 'Shared'), slot('unused')],
      roles: [
        role('producer', { lead: true }),
        role('cutter', { folder: 'studio', addFolders: ['home', 'shared'] }),
        role('writer', { addFolders: ['studio'] }),
      ],
      flow: [],
      review: undefined,
      integration: {},
    });
    // One of the same id and title is the same folder; another gets an id.
    const a = mine({ folders: [slot('shared', 'Shared'), slot('studio', 'Another one')] });
    const c = combine(a, b, but(b, 'producer'));
    expect(c.folders).toEqual(['The studio']);
    expect(c.template.folders).toEqual([
      ...(a.folders ?? []),
      { id: 'studio-2', title: 'The studio' },
    ]);
    expect(roleOf(c.template, 'cutter')).toMatchObject({
      folder: 'studio-2',
      addFolders: ['home', 'shared'],
    });
    expect(roleOf(c.template, 'writer-2')?.addFolders).toEqual(['studio-2']);
    expect(validateTemplate(c.template)).toEqual([]);

    // Eight there already: the role works in the home folder.
    const full = mine({ folders: Array.from({ length: 8 }, (_, i) => slot(`f${i}`)) });
    const d = combine(full, b, new Set(['cutter']));
    expect(d.left).toEqual([
      { what: 'folder', name: 'The studio' },
      { what: 'folder', name: 'Shared' },
    ]);
    const cutter = roleOf(d.template, 'cutter');
    expect([cutter?.folder, cutter?.addFolders]).toEqual([undefined, undefined]);
    expect(d.template.folders).toEqual(full.folders);
  });

  it('brings the tools of other apps they use, for them alone', () => {
    const b = theirs({
      outsideTools: [
        { tool: 'mcp__studio__cut', description: 'Cuts.', roles: ['cutter-1', 'cutter-2'] },
        { tool: 'mcp__studio__say', description: 'Speaks.' },
        { tool: 'mcp__maps__find', description: 'Finds.', roles: ['producer'] },
      ],
    });
    const a = mine({
      outsideTools: [{ tool: 'mcp__studio__cut', description: 'Mine.', roles: ['writer'] }],
    });
    const c = combine(a, b, new Set(['writer', 'cutter-1']));
    expect(c.tools).toEqual(['mcp__studio__cut', 'mcp__studio__say']);
    expect(c.template.outsideTools).toEqual([
      // The one named here already says what it is for here.
      { tool: 'mcp__studio__cut', description: 'Mine.', roles: ['writer', 'cutter-1'] },
      // Every role's there: of the added ones here.
      { tool: 'mcp__studio__say', description: 'Speaks.', roles: ['writer-2', 'cutter-1'] },
    ]);
    const many = Array.from({ length: 40 }, (_, i) => ({
      tool: `mcp__a__t${i}`,
      description: 'x',
      roles: ['writer'],
    }));
    const full = combine(mine({ outsideTools: many }), b, new Set(['cutter-1']));
    expect(full.left.map((l) => l.name)).toEqual(['mcp__studio__cut', 'mcp__studio__say']);
    expect(full.template.outsideTools).toEqual(many);
  });

  it('brings the routines that file their tasks, five at most', () => {
    const routine = (title: string, task: object) => ({
      repeat: { kind: 'daily' as const, time: '08:00' },
      task: { title, ...task },
      skipIfOpen: true,
    });
    const b = theirs({
      routines: [
        routine('Scripts', { role: 'writer' }),
        routine('Cuts', { kind: 'cutter' }),
        routine('Orders', { role: 'producer' }),
      ],
    });
    const c = combine(mine(), b, but(b, 'producer'));
    expect(c.routines).toEqual(['Scripts', 'Cuts']);
    expect(c.template.routines?.map((r) => [r.task.role, r.task.kind, r.skipIfOpen])).toEqual([
      ['writer-2', undefined, true],
      [undefined, 'cutter', true],
    ]);
    const had = Array.from({ length: TEMPLATE_ROUTINES_MAX - 1 }, (_, i) =>
      routine(`R${i}`, { role: 'writer' }),
    );
    const full = combine(mine({ routines: had }), b, but(b, 'producer'));
    expect(full.routines).toEqual(['Scripts']);
    expect(full.left).toEqual([{ what: 'routine', name: 'Cuts' }]);
    expect(full.template.routines).toHaveLength(TEMPLATE_ROUTINES_MAX);
  });

  it('leaves a running team its folders and its routines', () => {
    const b = theirs({
      folders: [{ id: 'studio', title: 'The studio' }],
      roles: [
        role('producer', { lead: true }),
        role('cutter', { folder: 'studio', addFolders: ['home'] }),
      ],
      flow: [],
      routines: [
        { repeat: { kind: 'daily', time: '08:00' }, task: { title: 'Cuts', role: 'cutter' } },
      ],
    });
    const a = mine();
    const c = combine(a, b, new Set(['cutter']), { running: true });
    expect(c.left).toEqual([
      { what: 'folder', name: 'The studio' },
      { what: 'routine', name: 'Cuts' },
    ]);
    expect([c.template.folders, c.template.routines]).toEqual([undefined, undefined]);
    const cutter = roleOf(c.template, 'cutter');
    expect([cutter?.folder, cutter?.addFolders]).toEqual([undefined, undefined]);
  });

  it('says how many roles are too many', () => {
    const many = mine({
      roles: [
        role('lead', { lead: true }),
        ...Array.from({ length: MAX_ROLES - 3 }, (_, i) => role(`r${i}`)),
      ],
      flow: [],
    });
    const b = theirs();
    expect(combine(many, b, new Set(['cutter-1', 'cutter-2'])).over).toBe(0);
    expect(combine(many, b, all(b)).over).toBe(2);
    // Nothing ticked changes nothing.
    expect(combine(many, b, new Set()).template).toBe(many);
  });

  it('puts them under the ones that are there, none over another', () => {
    const a = mine();
    const before = resolvedLayout(a);
    const b = theirs();
    const c = combine(a, b, all(b));
    const after = resolvedLayout(c.template);
    for (const key of Object.keys(before)) expect(after[key], key).toEqual(before[key]);
    const low = Math.max(...Object.values(before).map((p) => p.y));
    for (const r of c.roles) expect(after[r.id].y, r.id).toBeGreaterThan(low);
    const boxes = Object.values(after).map(boxOf);
    boxes.forEach((p, i) =>
      boxes.slice(i + 1).forEach((q) => {
        const apart = p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
        expect(apart, `${JSON.stringify(p)} ${JSON.stringify(q)}`).toBe(true);
      }),
    );
  });

  it('makes one team of any two built-in templates that fit', () => {
    for (const a of builtins) {
      for (const b of builtins) {
        const c = combine(a, b, new Set(b.roles.filter((r) => !r.lead).map((r) => r.id)));
        if (c.over) continue;
        expect(validateTemplate(c.template), `${a.id} + ${b.id}`).toEqual([]);
      }
    }
  });
});
