import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import {
  FakeBackend,
  RouteReply,
  flush,
  serveAccounts,
  useFakeServer,
} from '../../core/mock/fake-server.testing';
import { MOCK_ACCOUNT_WORK, MOCK_MODELS, buildAccounts } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import {
  MERGE_NODE,
  REVIEW_NODE,
  RoleView,
  TeamTemplate,
  TeamView,
  TemplateEntry,
} from '../../core/teams';
import { TemplateEditor } from './template-editor';
import { GRID } from './template-graph';
import { TeamDraft, TemplateSheetComponent, TemplateSheetMode } from './template-sheet.component';

const ok = { errors: [], warnings: [] };

/** Planner (lead), Writer → QA; fields this version does not know on the
 * template, a role, the integration and a handoff. */
const entry = (over: Partial<TemplateEntry> = {}): TemplateEntry => ({
  id: 'video',
  name: 'Video',
  builtin: false,
  report: ok,
  roles: [
    {
      id: 'planner',
      title: 'Planner',
      lead: true,
      model: 'opus',
      permissionMode: 'default',
      future: 1,
    },
    { id: 'writer', title: 'Writer', model: 'sonnet', permissionMode: 'acceptEdits' },
    { id: 'qa', title: 'QA', permissionMode: 'plan', readOnly: true },
  ],
  flow: [{ from: 'writer', to: 'qa', note: 'the script', weight: 2 }],
  integration: { branch: 'main', review: true, strategy: 'squash' },
  custom: { keep: true },
  ...over,
});

/** Another template: its lead orders a script, a cutter makes the film with
 * a tool of another app, and a routine files it work. */
const films = (over: Partial<TemplateEntry> = {}): TemplateEntry => ({
  id: 'films',
  name: 'Films',
  builtin: true,
  category: 'marketing',
  report: ok,
  roles: [
    { id: 'producer', title: 'Producer', lead: true, autostart: true },
    { id: 'writer', title: 'Writer', permissionMode: 'bypassPermissions', folder: 'studio' },
    { id: 'cutter', title: 'Cutter', description: 'Cuts the film.' },
  ],
  folders: [{ id: 'studio', title: 'The studio' }],
  flow: [
    { from: 'producer', to: 'writer', note: 'the order' },
    { from: 'writer', to: 'cutter', note: 'the script' },
  ],
  outsideTools: [{ tool: 'mcp__studio__cut', description: 'Cuts.', roles: ['cutter'] }],
  routines: [
    { repeat: { kind: 'daily', time: '08:00' }, task: { title: 'Daily cut', role: 'cutter' } },
  ],
  ...over,
});

describe('TemplateSheetComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TemplateSheetComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    backend.routes.set('/machines', () => ({ status: 200, body: { peers: [] } }));
    backend.routes.set('/defaults', () => ({
      status: 200,
      body: { models: MOCK_MODELS, modelsRead: true },
    }));
    localStorage.removeItem('mc_template_hint');
  });

  afterEach(() => {
    setActiveMock(null);
    vi.restoreAllMocks();
  });

  const render = async (e: TemplateEntry | null, mode: TemplateSheetMode = 'edit') => {
    fixture = TestBed.createComponent(TemplateSheetComponent);
    fixture.componentRef.setInput('entry', e);
    fixture.componentRef.setInput('mode', mode);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const settle = async () => {
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
  };
  const ed = () => fixture.debugElement.injector.get(TemplateEditor);
  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const el = () => fixture.nativeElement as HTMLElement;
  const node = (key: string) =>
    el().querySelector(`mc-template-node[data-node="${key}"]`) as HTMLElement;
  const keys = () =>
    [...el().querySelectorAll('mc-template-node')].map((n) => n.getAttribute('data-node'));
  const button = (label: string) =>
    [...el().querySelectorAll('button')].find((b) => text(b) === label) as HTMLButtonElement;
  const tab = (label: string) =>
    [...el().querySelectorAll('[role="tab"]')].find((t) => text(t) === label) as
      HTMLButtonElement | undefined;
  const viewport = () => el().querySelector('.viewport') as HTMLElement;
  const centre = (e: Element) => {
    const r = e.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  };
  const pointer = (target: Element, type: string, at: { x: number; y: number }) =>
    target.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        clientX: at.x,
        clientY: at.y,
        pointerId: 7,
        pointerType: 'mouse',
        button: 0,
        isPrimary: true,
      }),
    );
  const type = async (input: HTMLInputElement | HTMLTextAreaElement, value: string) => {
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await settle();
  };
  const choose = async (select: HTMLSelectElement, value: string) => {
    select.value = value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
  };

  it('draws a node per role and Merge, and shows the one selected in the panel', async () => {
    await render(entry());
    expect(keys()).toEqual(['planner', 'writer', 'qa', MERGE_NODE]);
    expect(text(node('planner'))).toContain('Lead');
    expect(text(node('qa'))).toContain('read-only');
    expect(node('writer').getAttribute('aria-label')).toBe('Writer (writer)');
    // Lead → each role, the handoff, and the lead merging by default.
    const edges = [...el().querySelectorAll('[data-edge]')].map((e) => e.getAttribute('data-edge'));
    expect(edges).toContain('h:writer>qa');
    expect(edges).toContain('m:planner');
    expect(el().querySelectorAll('g.edge.assign').length).toBe(2);
    expect(text(el().querySelector('.label'))).toBe('the script');
    // Nothing selected: the template's own fields.
    const name = el().querySelector('input[name="template-name"]') as HTMLInputElement;
    expect(name.value).toBe('Video');

    pointer(node('writer'), 'pointerdown', centre(node('writer')));
    pointer(viewport(), 'pointerup', centre(node('writer')));
    await settle();
    expect(node('writer').getAttribute('aria-pressed')).toBe('true');
    const title = el().querySelector('input[name="role-title"]') as HTMLInputElement;
    expect(title.value).toBe('Writer');
    await type(title, 'Scriptwriter');
    expect(text(node('writer'))).toContain('Scriptwriter');
    expect(ed().template().roles[1].title).toBe('Scriptwriter');

    // A click on empty canvas selects nothing again.
    const empty = viewport().getBoundingClientRect();
    pointer(viewport(), 'pointerdown', { x: empty.right - 5, y: empty.bottom - 5 });
    pointer(viewport(), 'pointerup', { x: empty.right - 5, y: empty.bottom - 5 });
    await settle();
    expect(ed().selection()).toBeNull();
  });

  it('adds a role at a free spot, selected, and writes it into the JSON', async () => {
    await render(entry());
    button('Add role').click();
    await settle();
    expect(keys()).toEqual(['planner', 'writer', 'qa', 'role-4', MERGE_NODE]);
    expect(node('role-4').getAttribute('aria-pressed')).toBe('true');
    const title = el().querySelector('input[name="role-title"]') as HTMLInputElement;
    expect(title.value).toBe('Role 4');
    const t = ed().template();
    const placed = t.layout?.['role-4'];
    expect(placed && placed.x % GRID === 0 && placed.y % GRID === 0).toBe(true);
    for (const k of ['planner', 'writer', 'qa', MERGE_NODE]) {
      const p = t.layout?.[k];
      const apart =
        !p ||
        !placed ||
        placed.x + 184 <= p.x ||
        p.x + 184 <= placed.x ||
        placed.y + 104 <= p.y ||
        p.y + 104 <= placed.y;
      expect(apart, k).toBe(true);
    }
    button('JSON').click();
    await settle();
    const json = el().querySelector('textarea[name="json"]') as HTMLTextAreaElement;
    expect(JSON.parse(json.value).roles[3]).toEqual({
      id: 'role-4',
      title: 'Role 4',
      model: 'sonnet',
      permissionMode: 'default',
    });
  });

  /** *Add from a template…*, open, over the templates `list`. */
  const addFrom = async (...list: TemplateEntry[]) => {
    backend.routes.set('/team-templates', () => ({ status: 200, body: { templates: list } }));
    (el().querySelector('button[name="add-from"]') as HTMLButtonElement).click();
    await settle();
    await settle();
    const sheet = el().querySelector('mc-template-combine-sheet') as HTMLElement;
    return {
      sheet,
      from: sheet.querySelector('select[name="combine-template"]') as HTMLSelectElement,
      box: (id: string) => sheet.querySelector(`input[name="combine-${id}"]`) as HTMLInputElement,
      add: () => sheet.querySelector('button[name="combine-add"]') as HTMLButtonElement,
      dialog: sheet.querySelector('dialog') as HTMLDialogElement,
    };
  };

  it('adds roles of another template, and says first what comes along', async () => {
    await render(entry());
    const s = await addFrom(entry(), films());
    // Not its own: a role of its own is duplicated.
    expect([...s.from.options].map((o) => o.value)).toEqual(['', 'films']);
    expect(s.add().disabled).toBe(true);
    await choose(s.from, 'films');
    expect(['producer', 'writer', 'cutter'].map((id) => s.box(id).checked)).toEqual([
      false,
      true,
      true,
    ]);
    expect(text(s.add())).toBe('Add 2 roles');
    expect(text(s.sheet)).toContain('never asks');
    for (const said of [
      'Their id is taken here, so they get another: writer → writer-2.',
      '2 handoffs come along',
      'studio (1)',
      'Folders they work in: The studio.',
      'Routines for them: Daily cut.',
    ]) {
      expect(text(s.sheet)).toContain(said);
    }
    expect(text(s.sheet)).not.toContain('is a worker here');
    s.box('producer').click();
    await settle();
    expect(text(s.sheet)).toContain('Producer leads there and is a worker here.');
    expect(ed().template().roles.length).toBe(3);
    s.add().click();
    await settle();
    expect(s.dialog.open).toBe(false);
    expect(keys()).toEqual([
      'planner',
      'writer',
      'qa',
      'producer',
      'writer-2',
      'cutter',
      MERGE_NODE,
    ]);
    const now = JSON.parse(ed().text()) as TeamTemplate;
    expect(now.roles.filter((r) => r.lead).map((r) => r.id)).toEqual(['planner']);
    expect(now['custom']).toEqual({ keep: true });
    expect(now.routines?.length).toBe(1);
  });

  it('scrolls a long list of roles inside the window, over the editor', async () => {
    const roles = Array.from({ length: 13 }, (_, i) => ({
      id: `r${i}`,
      title: `R${i}`,
      description: 'It does one part of the work, and says so in a sentence.',
    }));
    await render(entry());
    const s = await addFrom(films({ roles: [...films().roles, ...roles], routines: [] }));
    await choose(s.from, 'films');
    const panel = s.dialog.querySelector('.panel') as HTMLElement;
    const body = s.dialog.querySelector('.body') as HTMLElement;
    expect(panel.getBoundingClientRect().height).toBeLessThanOrEqual(innerHeight * 0.88 + 1);
    expect(body.scrollHeight).toBeGreaterThan(body.clientHeight);
    // What adds them stays in view.
    const low = body.getBoundingClientRect().bottom;
    expect(s.add().getBoundingClientRect().bottom).toBeLessThanOrEqual(low + 1);
  });

  it('says when they are too many, and adds none then', async () => {
    const roles = Array.from({ length: 12 }, (_, i) => ({ id: `r${i}`, title: `R${i}` }));
    await render(entry({ roles: [...entry().roles, ...roles] }));
    const s = await addFrom(films());
    await choose(s.from, 'films');
    // They do not all fit: which ones is the person's to say.
    expect(s.sheet.querySelectorAll('input:checked').length).toBe(0);
    s.box('writer').click();
    s.box('cutter').click();
    await settle();
    expect(text(s.sheet)).toContain('One role too many: a template has at most 16.');
    expect(s.add().disabled).toBe(true);
    s.box('writer').click();
    await settle();
    expect(text(s.add())).toBe('Add 1 role');
    s.add().click();
    await settle();
    // Full now: nothing more to add.
    expect((el().querySelector('button[name="add-from"]') as HTMLButtonElement).disabled).toBe(
      true,
    );
  });

  it('connects roles with the panel checkboxes, with a note, and disconnects them', async () => {
    await render(entry());
    ed().select({ kind: 'role', id: 'planner' });
    await settle();
    const next = el().querySelector('input[name="next-writer"]') as HTMLInputElement;
    expect(next.checked).toBe(false);
    next.click();
    await settle();
    expect(ed().template().flow?.at(-1)).toEqual({ from: 'planner', to: 'writer' });
    expect(el().querySelector('[data-edge="h:planner>writer"]')).not.toBeNull();
    // The lead's own "assigns tasks" line to the writer gives way to it.
    expect(el().querySelectorAll('g.edge.assign').length).toBe(1);
    const note = el().querySelector('input[name="note-writer"]') as HTMLInputElement;
    await type(note, 'the outline');
    expect(ed().template().flow?.at(-1)).toEqual({
      from: 'planner',
      to: 'writer',
      note: 'the outline',
    });
    (el().querySelector('input[name="next-writer"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().flow).toEqual([
      { from: 'writer', to: 'qa', note: 'the script', weight: 2 },
    ]);
    // The role stays selected all along.
    expect(ed().selection()).toEqual({ kind: 'role', id: 'planner' });
  });

  it('draws a handoff from a node’s dot, and who merges by dragging to Merge', async () => {
    await render(entry());
    const from = node('qa').querySelector('[data-handle]') as HTMLElement;
    pointer(from, 'pointerdown', centre(from));
    pointer(viewport(), 'pointermove', centre(node('writer')));
    await settle();
    expect(node('writer').classList).toContain('link-over');
    expect(el().querySelector('g.edge.temp')).not.toBeNull();
    pointer(viewport(), 'pointerup', centre(node('writer')));
    await settle();
    expect(ed().template().flow?.at(-1)).toEqual({ from: 'qa', to: 'writer' });
    // The new handoff is selected, to note what passes along.
    expect(ed().selection()).toEqual({ kind: 'handoff', from: 'qa', to: 'writer' });
    expect(el().querySelector('input[name="handoff-note"]')).not.toBeNull();
    expect(el().querySelector('g.edge.temp')).toBeNull();

    const dot = node('writer').querySelector('[data-handle]') as HTMLElement;
    pointer(dot, 'pointerdown', centre(dot));
    pointer(viewport(), 'pointermove', centre(node(MERGE_NODE)));
    pointer(viewport(), 'pointerup', centre(node(MERGE_NODE)));
    await settle();
    expect(ed().template().integration).toEqual({
      branch: 'main',
      review: true,
      strategy: 'squash',
      mergeBy: 'writer',
    });
    expect(el().querySelector('[data-edge="m:writer"]')).not.toBeNull();
    // Dropped on nothing: nothing changes.
    const before = ed().template();
    pointer(dot, 'pointerdown', centre(dot));
    pointer(viewport(), 'pointermove', { x: centre(dot).x + 3, y: centre(dot).y + 400 });
    pointer(viewport(), 'pointerup', { x: centre(dot).x + 3, y: centre(dot).y + 400 });
    await settle();
    expect(ed().template()).toBe(before);
  });

  it('moves a node by dragging and with the arrow keys, on the grid', async () => {
    await render(entry());
    const start = ed().positions()['writer'];
    const at = centre(node('writer'));
    pointer(node('writer'), 'pointerdown', at);
    pointer(viewport(), 'pointermove', { x: at.x + 70, y: at.y + 45 });
    await settle();
    expect(node('writer').classList).toContain('dragging');
    pointer(viewport(), 'pointerup', { x: at.x + 70, y: at.y + 45 });
    await settle();
    const moved = ed().template().layout?.['writer'];
    expect(moved?.x).toBeGreaterThan(start.x);
    expect(moved?.y).toBeGreaterThan(start.y);
    expect((moved?.x ?? 1) % GRID).toBe(0);
    expect((moved?.y ?? 1) % GRID).toBe(0);
    // Every node's place is stored once one moved.
    expect(Object.keys(ed().template().layout ?? {}).sort()).toEqual(
      [MERGE_NODE, 'planner', 'qa', 'writer'].sort(),
    );

    node('writer').focus();
    node('writer').dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }),
    );
    node('writer').dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'ArrowDown',
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle();
    expect(ed().template().layout?.['writer']).toEqual({
      x: (moved?.x ?? 0) + GRID,
      y: (moved?.y ?? 0) + GRID * 4,
    });
  });

  it('keeps the JSON and the canvas in step, and a mistake keeps the last good template', async () => {
    await render(entry());
    button('JSON').click();
    await settle();
    const json = el().querySelector('textarea[name="json"]') as HTMLTextAreaElement;
    const t = JSON.parse(json.value) as TeamTemplate;
    expect(t['custom']).toEqual({ keep: true });
    expect('builtin' in t || 'report' in t).toBe(false);
    t.roles[2].title = 'Checker';
    await type(json, JSON.stringify(t, null, 2));
    button('Visual').click();
    await settle();
    expect(text(node('qa'))).toContain('Checker');

    button('JSON').click();
    await settle();
    const area = el().querySelector('textarea[name="json"]') as HTMLTextAreaElement;
    await type(area, '{ "id": "video", "roles": [');
    expect(text(el().querySelector('.notice.error'))).toContain('Not JSON');
    button('Visual').click();
    await settle();
    // The last good template, not editable until the JSON is fixed or dropped.
    expect(text(node('qa'))).toContain('Checker');
    expect(text(el())).toContain('The JSON has a mistake');
    expect(button('Add role')).toBeUndefined();
    expect(el().querySelector('[data-handle]')).toBeNull();
    button('Use this version').click();
    await settle();
    expect(button('Add role')).toBeDefined();
    expect(JSON.parse(ed().text()).roles[2].title).toBe('Checker');
  });

  it('shows a built-in template read-only, with Duplicate to edit', async () => {
    backend.routes.set('/team-templates/video/duplicate', () => ({
      status: 201,
      body: { ...entry(), id: 'video-copy' },
    }));
    await render(entry({ builtin: true }), 'view');
    // It opens on how its team works; the canvas is a tab away.
    expect(text(el().querySelector('[role="tab"][aria-selected="true"]'))).toBe('How it works');
    button('Visual').click();
    await settle();
    expect(keys()).toEqual(['planner', 'writer', 'qa', MERGE_NODE]);
    expect(button('Add role')).toBeUndefined();
    expect(button('Auto-arrange')).toBeUndefined();
    expect(el().querySelector('[data-handle]')).toBeNull();
    expect(text(el())).toContain('A built-in template cannot be changed');
    // Still selectable, nothing editable.
    pointer(node('writer'), 'pointerdown', centre(node('writer')));
    pointer(viewport(), 'pointerup', centre(node('writer')));
    await settle();
    expect((el().querySelector('input[name="role-title"]') as HTMLInputElement).readOnly).toBe(
      true,
    );
    expect((el().querySelector('select[name="role-mode"]') as HTMLSelectElement).disabled).toBe(
      true,
    );
    expect(button('Delete')).toBeUndefined();
    node('writer').dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }),
    );
    await settle();
    expect(ed().template().layout).toBeUndefined();
    button('JSON').click();
    await settle();
    expect((el().querySelector('textarea[name="json"]') as HTMLTextAreaElement).readOnly).toBe(
      true,
    );
    let duplicated = false;
    fixture.componentInstance.duplicated.subscribe(() => (duplicated = true));
    button('Duplicate to edit').click();
    await flush();
    expect(backend.calls).toContain('POST /team-templates/video/duplicate');
    expect(duplicated).toBe(true);
  });

  it("shows the server's problems on their nodes and edges, and saves every field", async () => {
    backend.routes.set('/team-templates/validate', (_m, body) => {
      const t = body as TeamTemplate;
      const bad = t.roles[1].paths?.[0] === '/etc';
      return {
        status: 200,
        body: bad
          ? {
              ok: false,
              errors: [
                { path: 'roles[1].paths[0]', message: 'A path glob is relative to the project.' },
                { path: 'flow[0].note', message: 'Too long.' },
              ],
              warnings: [{ path: 'integration.gate', message: 'No gate.' }],
            }
          : { ok: true, errors: [], warnings: [] },
      };
    });
    backend.routes.set('/team-templates/video', (method, body) => ({
      status: method === 'PUT' ? 200 : 404,
      body,
    }));
    await render(entry());
    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    const paths = el().querySelector('textarea[name="role-paths"]') as HTMLTextAreaElement;
    await type(paths, '/etc\n');
    // The line being written stays.
    expect(paths.value).toBe('/etc\n');
    button('Check').click();
    await settle();
    expect(text(node('writer').querySelector('.count'))).toBe('1');
    expect(text(node(MERGE_NODE).querySelector('.count'))).toBe('1');
    expect(el().querySelector('g.edge.handoff.bad')).not.toBeNull();
    const issues = [...el().querySelectorAll('.issue')].map((i) => text(i));
    expect(issues).toEqual([
      'Writer: A path glob is relative to the project.',
      'Writer → QA: Too long.',
      'Merge: No gate.',
    ]);
    // A problem leads to what it is about.
    (el().querySelectorAll('.issue')[1] as HTMLButtonElement).click();
    await settle();
    expect(ed().selection()).toEqual({ kind: 'handoff', from: 'writer', to: 'qa' });

    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    await type(el().querySelector('textarea[name="role-paths"]') as HTMLTextAreaElement, 'src/**');
    // Changed since: the old problems are out of date.
    expect(text(el().querySelector('.issue'))).toContain('(at the last check)');
    button('Save').click();
    await settle();
    const saved = backend.bodyOf('PUT /team-templates/video') as TeamTemplate;
    expect(saved['custom']).toEqual({ keep: true });
    expect(saved.roles[0]['future']).toBe(1);
    expect(saved.roles[1].paths).toEqual(['src/**']);
    expect(saved.flow).toEqual([{ from: 'writer', to: 'qa', note: 'the script', weight: 2 }]);
    expect(saved.integration).toEqual({ branch: 'main', review: true, strategy: 'squash' });
    expect(saved.layout).toBeUndefined();
  });

  it('gives a role to ChatGPT, which has no permission mode, worktree or budget', async () => {
    await render(entry());
    ed().select({ kind: 'role', id: 'planner' });
    await settle();
    // The lead stays Claude's.
    expect(el().querySelector('select[name="role-runner"]')).toBeNull();
    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    const runner = el().querySelector('select[name="role-runner"]') as HTMLSelectElement;
    expect(runner.value).toBe('claude');
    runner.value = 'chatgpt';
    runner.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().roles[1].assistant).toBe('chatgpt');
    for (const gone of ['role-mode', 'role-worktree', 'role-budget', 'role-add-dirs']) {
      expect(el().querySelector(`[name="${gone}"]`), gone).toBeNull();
    }
    expect(text(el())).toContain('what it reads goes to OpenAI');
    expect(text(node('writer'))).toContain('ChatGPT');
    expect(node('writer').getAttribute('aria-label')).toContain('ChatGPT');
  });

  it('shows how its team works, step by step, and starts a team from an example', async () => {
    const brief = 'Make a two-minute video about the new search.';
    const e = entry({
      builtin: true,
      approvals: { plan: 'user' },
      examples: [
        { title: 'A product video', setup: 'A folder for the script.', brief, outcome: 'A cut.' },
      ],
    });
    await render(e, 'view');
    const fx = fixture;
    const started: unknown[] = [];
    fx.componentInstance.startWith.subscribe((p) => started.push(p));
    const stations = [...el().querySelectorAll('mc-team-journey .station')];
    expect(stations.map((s) => text(s.querySelector('.head strong')))).toEqual([
      'Brief',
      'Plan',
      'Plan approval',
      'Work',
      'Review',
      'Final review',
      'Finish',
    ]);
    // The work's lanes: the writer, and QA that changes nothing.
    const lanes = [...el().querySelectorAll('mc-team-journey .lane')].map(
      (l) => `${text(l.querySelector('strong'))} | ${text(l.querySelector('.detail'))}`,
    );
    expect(lanes).toEqual(['Writer | sonnet', 'QA | changes nothing']);
    expect(text(el().querySelector('mc-team-journey .notes'))).toBe('Writer → QA: the script');
    // It starts at the brief; Next moves the work on, a dot jumps to its step.
    const current = () => text(el().querySelector('[aria-current="step"] .head strong'));
    expect(current()).toBe('Brief');
    expect(text(el().querySelector('.caption'))).toBe(
      'You give the team a brief: it becomes the team’s first goal.',
    );
    (el().querySelector('mc-team-journey button[name="next"]') as HTMLButtonElement).click();
    await settle();
    expect(current()).toBe('Plan');
    const work = stations[3].querySelector('.dot') as HTMLButtonElement;
    expect(work.getAttribute('aria-label')).toBe('Show the step Work');
    work.click();
    await settle();
    expect(current()).toBe('Work');
    expect(text(el().querySelector('.lane.on strong'))).toBe('Writer');
    // The example: what to have ready, the brief, what comes out.
    const example = el().querySelector('mc-template-examples article') as HTMLElement;
    expect(text(example.querySelector('h4'))).toBe('A product video');
    expect(text(example)).toContain('Before you start: A folder for the script.');
    expect(text(example.querySelector('pre'))).toBe(brief);
    expect(text(example)).toContain('What comes out: A cut.');
    (example.querySelector('button[name="use"]') as HTMLButtonElement).click();
    expect(started).toEqual([{ template: 'video', brief }]);
  });

  it('opens a template you change on its canvas, its examples not yet startable when new', async () => {
    await render(entry({ examples: [{ title: 'One', brief: 'Do one thing.' }] }), 'edit');
    expect(text(el().querySelector('[role="tab"][aria-selected="true"]'))).toBe('Visual');
    button('How it works').click();
    await settle();
    expect(el().querySelector('mc-team-journey')).not.toBeNull();
    expect(el().querySelector('mc-template-examples button[name="use"]')).not.toBeNull();
    await render(null, 'new');
    button('How it works').click();
    await settle();
    expect(el().querySelector('mc-team-journey')).not.toBeNull();
    expect(el().querySelector('mc-template-examples')).toBeNull();
  });

  it('deletes a role once confirmed, with its handoffs; renames one with its references', async () => {
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(true);
    await render(entry({ integration: { mergeBy: 'qa' } }));
    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    const id = el().querySelector('input[name="role-id"]') as HTMLInputElement;
    await type(id, 'Bad id');
    expect(text(el().querySelector('.problem'))).toContain('lower case');
    await type(id, 'author');
    id.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(keys()).toEqual(['planner', 'author', 'qa', MERGE_NODE]);
    expect(ed().template().flow?.[0].from).toBe('author');
    expect(ed().selection()).toEqual({ kind: 'role', id: 'author' });

    // An id typed, then another node clicked: the field is left after the
    // click selected that node, and the role it was typed for is renamed.
    const again = el().querySelector('input[name="role-id"]') as HTMLInputElement;
    await type(again, 'scribe');
    pointer(node('planner'), 'pointerdown', centre(node('planner')));
    pointer(viewport(), 'pointerup', centre(node('planner')));
    again.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(keys()).toEqual(['planner', 'scribe', 'qa', MERGE_NODE]);
    expect(ed().selection()).toEqual({ kind: 'role', id: 'planner' });

    ed().select({ kind: 'role', id: 'qa' });
    await settle();
    button('Delete').click();
    await settle();
    expect(ask).toHaveBeenCalled();
    expect(keys()).toEqual(['planner', 'scribe', MERGE_NODE]);
    expect(ed().template().flow).toEqual([]);
    expect(ed().template().integration).toEqual({});
    // The lead merges again, drawn as the default.
    expect(el().querySelector('[data-edge="m:planner"]')?.closest('g')?.classList).toContain(
      'dflt',
    );
    // The only lead can't be deleted.
    ed().select({ kind: 'role', id: 'planner' });
    await settle();
    expect(button('Delete').disabled).toBe(true);
  });

  it("names the template's folders, and the one each role works in", async () => {
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(true);
    await render(entry());
    // Nothing selected: the template's own fields, its folders among them.
    button('Add a folder').click();
    await settle();
    expect(ed().template().folders).toEqual([{ id: 'folder-1', title: 'Folder 1' }]);
    await type(el().querySelector('input[name="folder-title-0"]') as HTMLInputElement, 'The API');
    const id = el().querySelector('input[name="folder-id-0"]') as HTMLInputElement;
    await type(id, 'home');
    expect(text(el().querySelector('.folders .problem'))).toContain('"home" is the folder');
    expect(ed().template().folders?.[0].id).toBe('folder-1');
    await type(id, 'api');
    expect(ed().template().folders?.[0].id).toBe('api');
    expect(el().querySelector('.folders .problem')).toBeNull();
    await type(
      el().querySelector('input[name="folder-description-0"]') as HTMLInputElement,
      'The service',
    );
    (el().querySelector('input[name="folder-optional-0"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().folders).toEqual([
      { id: 'api', title: 'The API', description: 'The service', optional: true },
    ]);
    expect(text(el().querySelector('[data-folder]'))).toContain(
      'No role works in it or uses it yet',
    );

    // The writer works there, and uses the home folder besides.
    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    const where = el().querySelector('select[name="role-folder"]') as HTMLSelectElement;
    where.value = 'api';
    where.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().roles[1].folder).toBe('api');
    const uses = [...el().querySelectorAll('input[name^="uses-"]')].map((i) =>
      i.getAttribute('name'),
    );
    expect(uses).toEqual(['uses-home']);
    (el().querySelector('input[name="uses-home"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().roles[1].addFolders).toEqual(['home']);
    expect(text(node('writer'))).toContain('The API');
    // The lead works in the home folder, always.
    ed().select({ kind: 'role', id: 'planner' });
    await settle();
    expect(el().querySelector('select[name="role-folder"]')).toBeNull();
    expect(text(el())).toContain('The lead works in the home folder.');

    // Renamed, the folder keeps its roles; removed, it sends them home.
    ed().select(null);
    await settle();
    expect(text(el().querySelector('[data-folder]'))).toContain('Writer works here');
    await type(el().querySelector('input[name="folder-id-0"]') as HTMLInputElement, 'service');
    expect(ed().template().roles[1].folder).toBe('service');
    button('Remove this folder').click();
    await settle();
    expect(ask).toHaveBeenCalled();
    expect('folders' in ed().template()).toBe(false);
    expect('folder' in ed().template().roles[1]).toBe(false);
    expect('addFolders' in ed().template().roles[1]).toBe(false);
    expect(text(node('writer'))).not.toContain('The API');
  });

  it("gives a role a kind, and says who approves a goal's plan", async () => {
    // Fields this version does not know stay with the approvals.
    await render(entry({ approvals: { plan: 'user', later: 1 } as TemplateEntry['approvals'] }));
    const approver = el().querySelector('select[name="plan-approver"]') as HTMLSelectElement;
    expect(approver.value).toBe('user');
    const pick = async (value: string) => {
      approver.value = value;
      approver.dispatchEvent(new Event('change', { bubbles: true }));
      await settle();
    };
    // The lead's is the default: left out.
    await pick('lead');
    expect(ed().template().approvals).toEqual({ later: 1 });
    await pick('user');
    expect(ed().template().approvals).toEqual({ later: 1, plan: 'user' });
    expect(JSON.parse(ed().text()).approvals).toEqual({ later: 1, plan: 'user' });

    // A role's kind, trimmed; emptied, it goes.
    ed().select({ kind: 'role', id: 'writer' });
    await settle();
    const kind = el().querySelector('input[name="role-kind"]') as HTMLInputElement;
    expect(kind.value).toBe('');
    await type(kind, ' implementer ');
    expect(ed().template().roles[1].kind).toBe('implementer');
    await type(kind, '');
    expect('kind' in ed().template().roles[1]).toBe(false);
    // The lead has none.
    ed().select({ kind: 'role', id: 'planner' });
    await settle();
    expect(el().querySelector('input[name="role-kind"]')).toBeNull();
  });

  it('reviews in stages: a Review node before Merge, a stage drawn from a dot, its panel', async () => {
    const ask = vi.spyOn(window, 'confirm').mockReturnValue(true);
    await render(entry());
    const choose = async (name: string, value: string) => {
      const s = el().querySelector(`select[name="${name}"]`) as HTMLSelectElement;
      s.value = value;
      s.dispatchEvent(new Event('change', { bubbles: true }));
      await settle();
    };
    // No stages: no Review node, and Merge offers them.
    expect(keys()).toEqual(['planner', 'writer', 'qa', MERGE_NODE]);
    ed().select({ kind: 'merge' });
    await settle();
    expect(el().querySelector('input[name="merge-review"]')).not.toBeNull();
    (el().querySelector('button[name="add-review"]') as HTMLButtonElement).click();
    await settle();
    // QA changes nothing: it reviews first.
    expect(ed().template().review).toEqual({ stages: [{ id: 'qa', by: 'qa' }] });
    expect(ed().selection()).toEqual({ kind: 'review' });
    expect(keys()).toEqual(['planner', 'writer', 'qa', REVIEW_NODE, MERGE_NODE]);
    expect(text(node(REVIEW_NODE))).toContain('QA');
    expect(text(node(REVIEW_NODE))).toContain('1 stage');
    expect(el().querySelector('[data-edge="r:0:qa"]')).not.toBeNull();
    expect(text(el().querySelector('.legend'))).toContain('reviews');
    const pos = ed().positions();
    expect(pos[REVIEW_NODE].x).toBeGreaterThan(pos['qa'].x);
    expect(pos[MERGE_NODE].x).toBeGreaterThan(pos[REVIEW_NODE].x);
    // Merge says so, and leads there.
    ed().select({ kind: 'merge' });
    await settle();
    expect(el().querySelector('input[name="merge-review"]')).toBeNull();
    expect(text(el().querySelector('.staged'))).toBe('In stages: QA');
    (el().querySelector('button[name="open-review"]') as HTMLButtonElement).click();
    await settle();
    expect(ed().selection()).toEqual({ kind: 'review' });

    // The lead's stage, drawn from its dot onto Review; not twice.
    const dot = node('planner').querySelector('[data-handle]') as HTMLElement;
    const drag = () => {
      pointer(dot, 'pointerdown', centre(dot));
      pointer(viewport(), 'pointermove', centre(node(REVIEW_NODE)));
      pointer(viewport(), 'pointerup', centre(node(REVIEW_NODE)));
    };
    drag();
    await settle();
    expect(
      ed()
        .template()
        .review?.stages.map((s) => s.by),
    ).toEqual(['qa', 'lead']);
    expect(text(node(REVIEW_NODE))).toContain('QA → The lead');
    expect(el().querySelector('[data-edge="r:1:planner"]')).not.toBeNull();
    const before = ed().template();
    drag();
    await settle();
    expect(ed().template()).toBe(before);

    // The panel: who reviews, what it looks at, which tasks.
    ed().select({ kind: 'review' });
    await settle();
    expect(
      [...el().querySelectorAll('select[name="stage-by-0"] option')].map((o) => text(o)),
    ).toEqual(['Writer', 'QA', 'Planner, the lead', 'You']);
    await choose('stage-by-1', 'user');
    expect(ed().template().review?.stages[1]).toEqual({ id: 'lead', by: 'user' });
    await type(
      el().querySelector('textarea[name="stage-focus-0"]') as HTMLTextAreaElement,
      'Does it match the script?',
    );
    (el().querySelector('input[name="stage-class-0-fix"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().review?.stages[0]).toEqual({
      id: 'qa',
      by: 'qa',
      focus: 'Does it match the script?',
      classes: ['fix'],
    });
    // Some tasks only: the lead's review of the others is here now.
    const rest = el().querySelector('input[name="merge-review"]') as HTMLInputElement;
    expect(rest.checked).toBe(true);
    rest.click();
    await settle();
    expect(ed().template().integration?.review).toBe(false);
    // In another order, with fewer rounds.
    (el().querySelector('button[aria-label="Move stage 2 up"]') as HTMLButtonElement).click();
    await settle();
    expect(
      ed()
        .template()
        .review?.stages.map((s) => s.id),
    ).toEqual(['lead', 'qa']);
    const rounds = el().querySelector('input[name="max-rounds"]') as HTMLInputElement;
    rounds.value = '2';
    rounds.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().review?.maxRounds).toBe(2);
    expect(text(node(REVIEW_NODE))).toContain('up to 2 rounds');

    // Problems with a stage show on it, and on the Review node.
    await type(el().querySelector('input[name="stage-id-1"]') as HTMLInputElement, 'lead');
    expect(text(el().querySelector('li[data-stage="1"] .notice'))).toBe(
      'Two stages are called lead.',
    );
    expect(text(node(REVIEW_NODE).querySelector('.count'))).toBe('1');
    expect(text(el().querySelector('.issue'))).toBe('Review, stage 2: Two stages are called lead.');

    // Removing the last stage asks first; Review goes, the rounds stay.
    (el().querySelector('button[aria-label="Remove stage 2"]') as HTMLButtonElement).click();
    await settle();
    expect(ask).not.toHaveBeenCalled();
    (el().querySelector('button[aria-label="Remove stage 1"]') as HTMLButtonElement).click();
    await settle();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(ed().template().review).toEqual({ maxRounds: 2 });
    expect(keys()).toEqual(['planner', 'writer', 'qa', MERGE_NODE]);
    expect(ed().selection()).toEqual({ kind: 'merge' });
  });

  it('says who runs the gate, for how long, and what the lead does with a goal’s work', async () => {
    await render(entry({ integration: { branch: 'main', gate: 'npm test' } }));
    const choose = async (name: string, value: string) => {
      const s = el().querySelector(`select[name="${name}"]`) as HTMLSelectElement;
      s.value = value;
      s.dispatchEvent(new Event('change', { bubbles: true }));
      await settle();
    };
    ed().select({ kind: 'merge' });
    await settle();
    expect(el().querySelector('input[name="gate-minutes"]')).toBeNull();
    expect(node(MERGE_NODE).querySelector('.auto')).toBeNull();
    await choose('gate-runner', 'auto');
    expect(ed().template().integration).toEqual({
      branch: 'main',
      gate: 'npm test',
      gateRunner: 'auto',
    });
    expect(text(el().querySelector('mc-template-panel .notice.warn'))).toContain(
      'Mother Claude runs this command unasked',
    );
    const minutes = el().querySelector('input[name="gate-minutes"]') as HTMLInputElement;
    expect(minutes.placeholder).toBe('30');
    minutes.value = '45';
    minutes.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().integration?.gateMinutes).toBe(45);
    expect(node(MERGE_NODE).querySelector('.auto')).not.toBeNull();
    // Back to the lead: the time limit goes with it.
    await choose('gate-runner', 'lead');
    expect(ed().template().integration).toEqual({ branch: 'main', gate: 'npm test' });
    expect(el().querySelector('input[name="gate-minutes"]')).toBeNull();

    // A goal's work merged into another branch, which Mother Claude checks.
    expect(el().querySelector('input[name="finish-target"]')).toBeNull();
    await choose('finish-step', 'merge');
    await type(el().querySelector('input[name="finish-target"]') as HTMLInputElement, ' release ');
    expect(ed().template().integration).toEqual({
      branch: 'main',
      gate: 'npm test',
      finish: 'merge',
      target: 'release',
    });
    const hint = el().querySelector('select[name="finish-step"]')?.nextElementSibling;
    expect(text(hint)).toBe(
      'The lead merges it into release. Mother Claude finds the merge there before the goal closes.',
    );
    expect(text(node(MERGE_NODE))).toContain('into main · then into release');
    await choose('finish-step', 'pr');
    expect(text(node(MERGE_NODE))).toContain('then a pull request to release');
    // Kept on the team's branch: no target.
    await choose('finish-step', 'keep');
    expect(ed().template().integration).toEqual({ branch: 'main', gate: 'npm test' });

    // Who gives a goal's final verdict, beside who approves its plan.
    ed().select(null);
    await settle();
    const finisher = el().querySelector('select[name="finish-approver"]') as HTMLSelectElement;
    expect(finisher.value).toBe('lead');
    await choose('finish-approver', 'user');
    expect(ed().template().approvals).toEqual({ finish: 'user' });
    expect(text(finisher.closest('label'))).toContain('then you do');
    await choose('finish-approver', 'lead');
    expect(ed().template().approvals).toBeUndefined();

    // Who grants a role the lead asks for: you, unless the template lets
    // the lead add it itself.
    const granter = el().querySelector('select[name="roles-approver"]') as HTMLSelectElement;
    expect(granter.value).toBe('user');
    await choose('roles-approver', 'lead');
    expect(ed().template().approvals).toEqual({ roles: 'lead' });
    await choose('roles-approver', 'user');
    expect(ed().template().approvals).toBeUndefined();
  });

  it('adds checks besides the gate, and a review stage only for some files', async () => {
    await render(
      entry({
        integration: { branch: 'main', gate: 'npm test', gateRunner: 'auto' },
        review: { stages: [{ id: 'security', by: 'lead' }] },
      }),
    );
    ed().select({ kind: 'merge' });
    await settle();
    button('Add a check').click();
    await settle();
    expect(ed().template().integration?.checks).toEqual([{ id: 'check-1', cmd: '' }]);
    await type(el().querySelector('input[name="check-cmd-0"]') as HTMLInputElement, 'npm run lint');
    await type(el().querySelector('input[name="check-title-0"]') as HTMLInputElement, 'Lint');
    const paths = el().querySelector('textarea[name="check-paths-0"]') as HTMLTextAreaElement;
    paths.value = 'src/**\n\n  *.ts \nsrc/**';
    paths.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    (el().querySelector('input[name="check-class-0-test"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().integration?.checks).toEqual([
      {
        id: 'check-1',
        cmd: 'npm run lint',
        title: 'Lint',
        paths: ['src/**', '*.ts'],
        classes: ['test'],
      },
    ]);
    expect(
      (el().querySelector('input[name="check-minutes-0"]') as HTMLInputElement).placeholder,
    ).toBe('30');
    // On a goal's whole change: in the home folder, for no class.
    (el().querySelector('input[name="check-whole-0"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().integration?.checks).toEqual([
      { id: 'check-1', cmd: 'npm run lint', title: 'Lint', paths: ['src/**', '*.ts'], whole: true },
    ]);
    expect(el().querySelector('input[name="check-class-0-test"]')).toBeNull();
    expect(text(node(MERGE_NODE))).toContain('gate: npm test · 1 check');
    // On another computer, bringing files back; both go with the choice.
    const machine = () => el().querySelector('select[name="check-machine-0"]') as HTMLSelectElement;
    machine().value = 'os:windows';
    machine().dispatchEvent(new Event('change', { bubbles: true }));
    const out = el().querySelector('textarea[name="check-files-0"]') as HTMLTextAreaElement;
    out.value = 'dist/*.msi\n';
    out.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().integration?.checks?.[0]).toMatchObject({
      machine: 'os:windows',
      artifacts: ['dist/*.msi'],
    });
    expect((el().querySelector('input[name="check-minutes-0"]') as HTMLInputElement).max).toBe(
      '120',
    );
    (el().querySelector('input[name="check-whole-0"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().integration?.checks?.[0]).toMatchObject({ machine: 'os:windows' });
    expect(ed().template().integration?.checks?.[0].artifacts).toBeUndefined();
    expect(el().querySelector('textarea[name="check-files-0"]')).toBeNull();
    // Removed, asked first as it has a command: the field goes with the last.
    vi.spyOn(window, 'confirm').mockReturnValue(true);
    button('Remove this check').click();
    await settle();
    expect(window.confirm).toHaveBeenCalledWith('Remove the check check-1?');
    expect(ed().template().integration).toEqual({
      branch: 'main',
      gate: 'npm test',
      gateRunner: 'auto',
    });

    // A review stage that takes a task only when these files changed.
    ed().select({ kind: 'review' });
    await settle();
    const files = el().querySelector('textarea[name="stage-paths-0"]') as HTMLTextAreaElement;
    files.value = 'server/auth/**\n';
    files.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().review?.stages).toEqual([
      { id: 'security', by: 'lead', paths: ['server/auth/**'] },
    ]);
    files.value = '';
    files.dispatchEvent(new Event('change', { bubbles: true }));
    await settle();
    expect(ed().template().review?.stages).toEqual([{ id: 'security', by: 'lead' }]);

    // For a goal's final review alone: which tasks it takes is no question.
    expect(el().querySelector('input[name="merge-review"]')).toBeNull();
    (el().querySelector('input[name="stage-final-0"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().review?.stages).toEqual([
      { id: 'security', by: 'lead', finalOnly: true },
    ]);
    expect(el().querySelector('textarea[name="stage-paths-0"]')).toBeNull();
    expect(text(node(REVIEW_NODE))).toContain('(final review only)');
    // Its classes say which goals it is for: the ones with such work.
    expect(text(el())).toContain('None ticked: every goal.');
    const fix = () => el().querySelector('input[name="stage-class-0-fix"]') as HTMLInputElement;
    fix().click();
    await settle();
    expect(ed().template().review?.stages).toEqual([
      { id: 'security', by: 'lead', finalOnly: true, classes: ['fix'] },
    ]);
    expect(text(el())).toContain('Only a goal with work of these classes');
    fix().click();
    await settle();
    // No stage takes a task then: the lead does, or nobody.
    expect(el().querySelector('input[name="merge-review"]')).not.toBeNull();
    (el().querySelector('input[name="stage-final-0"]') as HTMLInputElement).click();
    await settle();
    expect(ed().template().review?.stages).toEqual([{ id: 'security', by: 'lead' }]);
  });

  it('starts a new template from a skeleton whose id follows its name', async () => {
    backend.routes.set('/team-templates/validate', () => ({
      status: 200,
      body: { ok: true, errors: [], warnings: [] },
    }));
    backend.routes.set('/team-templates', (method, body) => ({ status: 201, body }));
    await render(null, 'new');
    expect(keys()).toEqual(['lead', 'dev', MERGE_NODE]);
    expect(text(el())).toContain('Drag a role to move it.');
    const name = el().querySelector('input[name="template-name"]') as HTMLInputElement;
    await type(name, 'Weekly newsletter');
    expect(ed().template().id).toBe('weekly-newsletter');
    button('Check').click();
    await settle();
    expect(text(el())).toContain('The template is valid.');
    button('Save').click();
    await settle();
    expect((backend.bodyOf('POST /team-templates') as TeamTemplate).id).toBe('weekly-newsletter');
    // The tip goes for good once hidden.
    (el().querySelector('.hint button') as HTMLButtonElement).click();
    await settle();
    expect(el().querySelector('.hint')).toBeNull();
    expect(localStorage.getItem('mc_template_hint')).toBe('1');
  });

  it('keeps the versions its saves replaced, and brings one back as the newest', async () => {
    const was: TeamTemplate = {
      id: 'video',
      name: 'Video (before)',
      roles: entry().roles.slice(0, 2),
    };
    const now = Date.now();
    backend.routes.set('/team-templates/video/revisions', () => ({
      status: 200,
      body: {
        revisions: [
          {
            n: 2,
            savedAt: now - 3_600_000,
            replacedAt: now - 60_000,
            name: 'Video (before)',
            roles: 2,
          },
          { n: 1, savedAt: 0, replacedAt: now - 3_600_000, name: 'Video', roles: 3 },
        ],
      },
    }));
    backend.routes.set('/team-templates/video/revisions/2', () => ({
      status: 200,
      body: { n: 2, savedAt: now - 3_600_000, replacedAt: now - 60_000, template: was, report: ok },
    }));
    backend.routes.set('/team-templates/video/revisions/2/restore', () => ({
      status: 200,
      body: was,
    }));
    await render(entry({ revisions: 2 }));
    let saved = 0;
    fixture.componentInstance.saved.subscribe(() => saved++);
    tab('Earlier versions')!.click();
    await settle();
    const rows = () => [...el().querySelectorAll('button[name="version"]')] as HTMLButtonElement[];
    expect(rows().map((r) => text(r.querySelector('.what')))).toEqual([
      'Version 2: Video (before)',
      'Version 1: Video',
    ]);
    rows()[0].click();
    await settle();
    expect(rows()[0].getAttribute('aria-expanded')).toBe('true');
    expect(text(el().querySelector('.whole'))).toContain('Video (before) — Planner, Writer');
    button('Bring back').click();
    await settle();
    expect(text(el())).toContain('Save version 2 as the newest?');
    expect(backend.calls).not.toContain('POST /team-templates/video/revisions/2/restore');
    button('Bring it back').click();
    await settle();
    await settle();
    expect(backend.calls).toContain('POST /team-templates/video/revisions/2/restore');
    expect(saved).toBe(1);
    expect(ed().template().name).toBe('Video (before)');
    expect(text(el())).toContain('That version is back, saved as the newest.');
  });

  it('shows no earlier versions for a built-in, a new template or one that keeps none', async () => {
    await render(entry({ builtin: true, revisions: 2 }), 'view');
    expect(tab('Earlier versions')).toBeUndefined();
    await render(null, 'new');
    expect(tab('Earlier versions')).toBeUndefined();
    await render(entry());
    expect(tab('Earlier versions')).toBeUndefined();
    expect(tab('Visual')).toBeDefined();
  });

  describe('changing a running team', () => {
    const view = (over: Partial<TeamView> = {}): TeamView => ({
      id: 'tm_1',
      project: '/p/shop',
      label: 'shop',
      templateId: 'video',
      templateName: 'Video',
      account: 'default',
      stopped: false,
      createdAt: 0,
      integration: { branch: 'main', review: true },
      idleStopMinutes: 30,
      reviews: true,
      approvals: {},
      roles: [],
      counts: {},
      ...over,
    });
    /** A team whose writer has something of its own. */
    const withWriter = (own: Partial<RoleView>) =>
      view({ roles: [{ id: 'writer', title: 'Writer', ...own } as RoleView] });
    /** The team's template as the server keeps it: what each call made. */
    let running: TeamTemplate;
    /** The team as it is read again. */
    let now: TeamView;
    let changed: TeamView[];
    let closed: number;

    const serve = (refuse: (method: string, path: string, body: unknown) => RouteReply | null) => {
      const answer = (path: string) => (method: string, body?: unknown) =>
        refuse(method, path, body) ?? { status: method === 'POST' ? 201 : 200, body: view() };
      backend.routes.set('/teams/tm_1/template', () => ({ status: 200, body: running }));
      backend.routes.set('/teams/tm_1', () => ({ status: 200, body: now }));
      backend.routes.set('/teams/tm_1/roles', answer('/teams/tm_1/roles'));
      for (const r of ['writer', 'qa', 'docs']) {
        backend.routes.set(`/teams/tm_1/roles/${r}`, answer(`/teams/tm_1/roles/${r}`));
      }
      backend.routes.set('/teams/tm_1/settings', answer('/teams/tm_1/settings'));
      backend.routes.set('/team-templates/validate', () => ({
        status: 200,
        body: { ok: true, errors: [], warnings: [] },
      }));
    };
    const open = async (role: string | null = null, team = view()) => {
      fixture = TestBed.createComponent(TemplateSheetComponent);
      changed = [];
      closed = 0;
      fixture.componentInstance.teamChanged.subscribe((v) => changed.push(v));
      fixture.componentInstance.closed.subscribe(() => closed++);
      fixture.componentRef.setInput('mode', 'team');
      fixture.componentRef.setInput('team', team);
      fixture.componentRef.setInput('role', role);
      fixture.componentRef.setInput('open', true);
      await settle();
      await settle();
    };
    const sent = () => backend.calls.filter((c) => !c.startsWith('GET') && !c.includes('validate'));
    const model = () => el().querySelector('select[name="role-model"]') as HTMLSelectElement;

    beforeEach(() => {
      const t: Partial<TemplateEntry> = structuredClone(entry());
      delete t.builtin;
      delete t.report;
      delete t['custom'];
      running = t as TeamTemplate;
      now = view();
    });

    it('sends each change by its route, in the order the server takes them', async () => {
      serve(() => null);
      const ask = vi.spyOn(window, 'confirm').mockReturnValue(true);
      await open('writer');
      expect(text(el().querySelector('mc-sheet h2, .title'))).toContain('Change the team on shop');
      // The role asked for is shown: its id stays, and the lead stays.
      const id = el().querySelector('input[name="role-id"]') as HTMLInputElement;
      expect(id.value).toBe('writer');
      expect(id.readOnly).toBe(true);
      expect(text(el())).toContain('A running team’s role keeps its id');
      expect(button('Make lead')).toBeUndefined();
      await choose(model(), 'opus');
      // A role added, and one removed: its handoff goes with it.
      ed().addRole({ x: 600, y: 400 });
      await settle();
      const added = ed().selection();
      expect(added?.kind).toBe('role');
      ed().deleteRole('qa');
      expect(ask).toHaveBeenCalledWith(
        expect.stringContaining('Remove the QA role from the team?'),
      );
      await settle();
      button('Save changes').click();
      await settle();
      await settle();
      const newId = added?.kind === 'role' ? added.id : '';
      expect(sent()).toEqual([
        'POST /teams/tm_1/roles',
        'PATCH /teams/tm_1/roles/writer',
        'PATCH /teams/tm_1/settings',
        'DELETE /teams/tm_1/roles/qa',
      ]);
      expect((backend.bodyOf('POST /teams/tm_1/roles') as { role: { id: string } }).role.id).toBe(
        newId,
      );
      expect(backend.bodyOf('PATCH /teams/tm_1/roles/writer')).toEqual({
        role: { model: 'opus' },
        chosen: { model: true },
      });
      expect(backend.bodyOf('PATCH /teams/tm_1/settings')).toEqual({ flow: [] });
      expect(changed.length).toBe(1);
      expect(closed).toBe(1);
    });

    it('takes roles of another template, but not its folders or routines', async () => {
      serve(() => null);
      await open();
      const s = await addFrom(films());
      await choose(s.from, 'films');
      expect(text(s.sheet)).toContain('A running team keeps its folders');
      expect(text(s.sheet)).toContain('add these on its page if you want them: Daily cut.');
      s.add().click();
      await settle();
      button('Save changes').click();
      await settle();
      await settle();
      expect(sent()).toEqual([
        'POST /teams/tm_1/roles',
        'POST /teams/tm_1/roles',
        'PATCH /teams/tm_1/settings',
      ]);
      const added = backend.bodyOf('POST /teams/tm_1/roles') as { role: { folder?: string } };
      expect(added.role.folder).toBeUndefined();
      const settings = backend.bodyOf('PATCH /teams/tm_1/settings') as {
        flow: unknown[];
        outsideTools: unknown[];
      };
      expect(Object.keys(settings).sort()).toEqual(['flow', 'outsideTools']);
      expect(settings.flow.length).toBe(3);
    });

    it('picks a model from the ones offered, and says when a role names another', async () => {
      serve(() => null);
      running.roles[1] = { ...running.roles[1], model: 'claude-opus-4-9' };
      await open('writer', withWriter({ chosen: { model: 'claude-opus-4-9' } }));
      await settle();
      const problem = () => text(el().querySelector('mc-role-panel .problem'));
      expect(text(model().selectedOptions[0])).toBe('claude-opus-4-9 (not offered)');
      expect(problem()).toContain('Claude Code does not list claude-opus-4-9');
      await choose(model(), 'claude-haiku-4-5-20251001');
      expect(problem()).toBe('');
      // It has no effort levels: none is offered.
      const effort = el().querySelector('select[name="role-effort"]') as HTMLSelectElement;
      expect([...effort.options].map((o) => o.value)).toEqual(['']);
      expect(ed().chosen()['writer']).toEqual({ model: 'claude-haiku-4-5-20251001' });
    });

    it('keeps what is chosen for a role apart from its default, and gives it back', async () => {
      serve(() => null);
      running.roles[1] = { ...running.roles[1], model: 'opus', effort: 'max' };
      await open('writer', withWriter({ chosen: { model: 'opus', effort: 'max' } }));
      const effort = () => el().querySelector('select[name="role-effort"]') as HTMLSelectElement;
      const rules = () => text(el().querySelector('mc-role-panel [data-role="rules"]'));
      const lines = (key: string) => [...node(key).querySelectorAll('.line')].map(text);
      expect([model().value, effort().value]).toEqual(['opus', 'max']);
      expect(rules()).toBe('Your choice: every task of this role runs with it.');
      expect(lines('writer')).toContain('opus · Max');
      // What nobody chose is no more than a default: the card does not say it.
      expect(lines('planner')).toContain('By your rules');

      await choose(model(), '');
      expect(text(model().selectedOptions[0])).toBe('By your rules');
      expect(rules()).toBe('Your choice holds; your model rules choose the rest.');
      await choose(effort(), '');
      expect(rules()).toContain('choose by the kind of each task; where they say nothing');
      expect(rules()).toContain('Opus · max');
      expect(lines('writer')).toContain('By your rules');
      button('Save changes').click();
      await settle();
      await settle();
      // The role's own stays as it was: only the choice goes.
      expect(backend.bodyOf('PATCH /teams/tm_1/roles/writer')).toEqual({
        chosen: { model: false, effort: false },
      });
    });

    it("gives a role of ChatGPT's its own model back", async () => {
      serve(() => null);
      running.roles[1] = {
        id: 'writer',
        title: 'Writer',
        assistant: 'chatgpt',
        model: 'gpt-6-luna',
        effort: 'low',
      };
      await open('writer', withWriter({ chosen: { model: 'gpt-6-luna' } }));
      expect(model().value).toBe('gpt-6-luna');
      expect(text(model().options[0])).toBe('ChatGPT’s own');
      await choose(model(), '');
      button('Save changes').click();
      await settle();
      await settle();
      expect(backend.bodyOf('PATCH /teams/tm_1/roles/writer')).toMatchObject({
        role: { model: null },
        chosen: { model: false },
      });
    });

    it('takes an effort back that another model does not have', async () => {
      serve(() => null);
      await open('writer', withWriter({ chosen: { effort: 'max' } }));
      await choose(model(), 'claude-haiku-4-5-20251001');
      expect(ed().chosen()['writer']).toEqual({ model: 'claude-haiku-4-5-20251001' });
    });

    it.each([
      // The model was the template's own then, and no choice.
      [{ chosen: {} }, false],
      [{ chosen: { writer: { model: 'haiku' } } }, true],
      // From before that was kept: what is chosen now, as it was then.
      [{}, true],
    ])('goes back to earlier settings by the edits any change makes (%j)', async (then, theirs) => {
      serve(() => null);
      const before = structuredClone(running);
      before.roles[1] = { ...before.roles[1], model: 'haiku' };
      const row = {
        n: 1,
        savedAt: 0,
        replacedAt: Date.now() - 60_000,
        edit: 'change',
        role: 'writer',
        roleTitle: 'Writer',
        words: 'its model',
        by: 'Phone',
        roles: 3,
      };
      backend.routes.set('/teams/tm_1/revisions', () => ({
        status: 200,
        body: { revisions: [row] },
      }));
      backend.routes.set('/teams/tm_1/revisions/1', () => ({
        status: 200,
        body: { ...row, template: before, accounts: {}, ...then },
      }));
      await open('writer', withWriter({ chosen: { model: 'sonnet' } }));
      tab('Earlier versions')!.click();
      await settle();
      const version = el().querySelector('button[name="version"]') as HTMLButtonElement;
      expect(text(version.querySelector('.what'))).toBe('Phone changed Writer: its model');
      version.click();
      await settle();
      button('Go back to this').click();
      await settle();
      expect(text(el())).toContain('Nothing has changed yet');
      expect(sent()).toEqual([]);
      button('Save changes').click();
      await settle();
      await settle();
      expect(sent()).toEqual(['PATCH /teams/tm_1/roles/writer']);
      expect(backend.bodyOf('PATCH /teams/tm_1/roles/writer')).toEqual({
        role: { model: 'haiku' },
        chosen: { model: theirs },
      });
      expect(closed).toBe(1);
    });

    it("keeps the template's own name, folders, branch and JSON as they are", async () => {
      running.folders = [{ id: 'api', title: 'API' }];
      serve(() => null);
      await open();
      const name = el().querySelector('input[name="template-name"]') as HTMLInputElement;
      expect(name.readOnly).toBe(true);
      expect(button('Add a folder')).toBeUndefined();
      expect(text(el())).toContain('A running team’s folders were set when it started');
      ed().select({ kind: 'merge' });
      await settle();
      const branch = el().querySelector('input[name="merge-branch"]') as HTMLInputElement;
      expect(branch.readOnly).toBe(true);
      expect(text(el())).toContain('It stays while the team runs');
      expect(ed().renameRole('writer', 'author')).toContain('keeps its id');
      ed().makeLead('writer');
      expect(
        ed()
          .template()
          .roles.find((r) => r.lead)?.id,
      ).toBe('planner');
      button('JSON').click();
      await settle();
      const json = el().querySelector('textarea[name="json"]') as HTMLTextAreaElement;
      expect(json.readOnly).toBe(true);
      expect(text(el())).toContain('A running team is changed on the Visual tab');
      // Nothing changed: nothing is sent.
      button('Visual').click();
      await settle();
      button('Save changes').click();
      await settle();
      expect(sent()).toEqual([]);
      expect(closed).toBe(1);
    });

    it('confirms a gate Mother Claude is to run, and sends only what is left', async () => {
      let asked = 0;
      serve((method, path, body) => {
        if (path === '/teams/tm_1/roles/writer') {
          // Made: the team's template has it now.
          running.roles = running.roles.map((r) =>
            r.id === 'writer' ? { ...r, model: 'opus' } : r,
          );
          now = withWriter({ chosen: { model: 'opus' } });
          return null;
        }
        if (path !== '/teams/tm_1/settings') return null;
        asked++;
        if ((body as { acceptCommand?: string }).acceptCommand === 'abc123') return null;
        return {
          status: 409,
          body: {
            error: {
              code: 'confirm_command',
              message: 'Confirm the command.',
              command: 'npm test',
              sha256: 'abc123',
            },
          },
        };
      });
      running.integration = { branch: 'main', gate: 'npm test', review: true };
      await open('writer');
      await choose(model(), 'opus');
      ed().select({ kind: 'merge' });
      await settle();
      const runner = el().querySelector('select[name="gate-runner"]') as HTMLSelectElement;
      runner.value = 'auto';
      runner.dispatchEvent(new Event('change', { bubbles: true }));
      await settle();
      button('Save changes').click();
      await settle();
      await settle();
      expect(text(el().querySelector('mc-gate-confirm'))).toContain('npm test');
      expect(closed).toBe(0);
      expect(changed.length).toBe(1);
      button('Run it and save').click();
      await settle();
      await settle();
      expect(sent()).toEqual([
        'PATCH /teams/tm_1/roles/writer',
        'PATCH /teams/tm_1/settings',
        'PATCH /teams/tm_1/settings',
      ]);
      expect(backend.bodyOf('PATCH /teams/tm_1/settings')).toEqual({
        integration: { gateRunner: 'auto' },
        acceptCommand: 'abc123',
      });
      expect(asked).toBe(2);
      expect(closed).toBe(1);
    });

    it('says why a change is refused and keeps it to save again', async () => {
      let busy = true;
      serve((method, path) =>
        path === '/teams/tm_1/roles/qa' && busy
          ? {
              status: 409,
              body: {
                error: {
                  code: 'role_busy',
                  message: "The QA role's session runs: stop the role first.",
                },
              },
            }
          : null,
      );
      vi.spyOn(window, 'confirm').mockReturnValue(true);
      // The flow names no role here, so the removal is alone.
      running.flow = [];
      await open('qa');
      ed().deleteRole('qa');
      await settle();
      button('Save changes').click();
      await settle();
      await settle();
      expect(text(el().querySelector('.notice.error'))).toContain('stop the role first');
      expect(closed).toBe(0);
      busy = false;
      button('Save changes').click();
      await settle();
      await settle();
      expect(sent()).toEqual(['DELETE /teams/tm_1/roles/qa', 'DELETE /teams/tm_1/roles/qa']);
      expect(closed).toBe(1);
    });

    it('gives a role an account of its own when there are several', async () => {
      serveAccounts(backend, buildAccounts(0, true));
      serve(() => null);
      await open('writer', view({ roles: [] }));
      const more = el().querySelector('details.more') as HTMLDetailsElement;
      more.open = true;
      await settle();
      const account = el().querySelector('select[name="role-account"]') as HTMLSelectElement;
      expect(account).toBeTruthy();
      account.value = MOCK_ACCOUNT_WORK;
      account.dispatchEvent(new Event('change', { bubbles: true }));
      await settle();
      button('Save changes').click();
      await settle();
      await settle();
      expect(backend.bodyOf('PATCH /teams/tm_1/roles/writer')).toEqual({
        account: MOCK_ACCOUNT_WORK,
      });
    });
  });

  describe('changing it for one team', () => {
    let drafts: TeamDraft[];
    let closed: number;
    let report: { ok: boolean; errors: { path: string; message: string }[]; warnings: [] };

    const plain = (): TeamTemplate => {
      const t: Partial<TemplateEntry> = entry();
      delete t.builtin;
      delete t.report;
      return t as TeamTemplate;
    };
    const open = async (over: Partial<TeamDraft> = {}) => {
      report = { ok: true, errors: [], warnings: [] };
      backend.routes.set('/team-templates/validate', () => ({ status: 200, body: report }));
      fixture = TestBed.createComponent(TemplateSheetComponent);
      drafts = [];
      closed = 0;
      fixture.componentInstance.drafted.subscribe((d) => drafts.push(d));
      fixture.componentInstance.closed.subscribe(() => closed++);
      fixture.componentRef.setInput('mode', 'start');
      fixture.componentRef.setInput('draft', {
        template: plain(),
        chosen: {},
        accounts: {},
        account: 'default',
        ...over,
      });
      fixture.componentRef.setInput('open', true);
      await settle();
      await settle();
    };
    const select = (name: string) =>
      el().querySelector(`select[name="${name}"]`) as HTMLSelectElement;
    const pick = async (id: string) => {
      ed().select({ kind: 'role', id });
      await settle();
    };

    it('gives the template back as the team is to have it, and saves nothing', async () => {
      await open({ chosen: { writer: { effort: 'high' } } });
      expect(text(el().querySelector('.title'))).toBe('Video, for this team');
      expect(text(el())).toContain('the template stays as it is');
      expect(tab('Earlier versions')).toBeUndefined();
      await pick('writer');
      expect(select('role-effort').value).toBe('high');
      expect(text(select('role-model').selectedOptions[0])).toBe('By your rules');
      await choose(select('role-model'), 'claude-opus-5-6');
      await choose(select('role-mode'), 'plan');
      await type(
        el().querySelector('textarea[name="role-charter"]') as HTMLTextAreaElement,
        'Short words only.',
      );
      ed().addRole({ x: 600, y: 400 });
      await settle();
      button('Use for this team').click();
      await settle();
      expect(backend.calls.filter((c) => c !== 'POST /team-templates/validate')).toEqual(
        backend.calls.filter((c) => c.startsWith('GET')),
      );
      expect(drafts.length).toBe(1);
      const [{ template, chosen }] = drafts;
      // The template's own model stays the default beside what is chosen.
      expect(template.roles[1]).toMatchObject({
        model: 'sonnet',
        permissionMode: 'plan',
        charter: 'Short words only.',
      });
      expect(template.roles.length).toBe(4);
      expect(chosen['writer']).toEqual({ model: 'claude-opus-5-6', effort: 'high' });
      expect(template['custom']).toEqual({ keep: true });
    });

    it('leaves nothing of a role that is gone, and takes a copy with all it has', async () => {
      vi.spyOn(window, 'confirm').mockReturnValue(true);
      const template = plain();
      template.routines = [
        { repeat: { kind: 'daily', time: '09:00' }, task: { title: 'Look', role: 'writer' } },
      ];
      await open({ template, chosen: { writer: { model: 'haiku' } }, accounts: { writer: 'a_w' } });
      const copy = ed().duplicateRole('writer')!;
      expect([ed().chosen()[copy], ed().accounts()[copy]]).toEqual([{ model: 'haiku' }, 'a_w']);
      ed().renameRole('writer', 'author');
      expect(ed().template().routines?.[0].task.role).toBe('author');
      ed().deleteRole('author');
      expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('so do the routines'));
      expect(ed().template().routines).toBeUndefined();
      // One added since may get the same id: nothing is chosen for it.
      expect([ed().chosen()['author'], ed().accounts()['author']]).toEqual([undefined, undefined]);
      button('How it works').click();
      await settle();
      const walk = text(el().querySelector('mc-team-journey'));
      expect(walk).toContain('haiku');
      expect(walk).not.toContain('sonnet');
    });

    it('takes roles of another template for this team, its folders too', async () => {
      await open();
      const s = await addFrom(entry(), films());
      // (Its own template as well: this team has a copy of it.)
      expect([...s.from.options].map((o) => o.value)).toEqual(['', 'films', 'video']);
      await choose(s.from, 'films');
      s.add().click();
      await settle();
      button('Use for this team').click();
      await settle();
      const t = drafts[0].template;
      expect(t.roles.map((r) => r.id)).toEqual(['planner', 'writer', 'qa', 'writer-2', 'cutter']);
      expect(t.folders?.map((f) => f.id)).toEqual(['studio']);
      expect(drafts[0].chosen).toEqual({});
    });

    it('goes on in the editor while the server finds a mistake', async () => {
      await open();
      report = {
        ok: false,
        errors: [{ path: 'roles[1].title', message: 'No title.' }],
        warnings: [],
      };
      button('Use for this team').click();
      await settle();
      expect(drafts).toEqual([]);
      expect(text(el())).toContain('No title.');
      button('Cancel').click();
      expect(closed).toBe(1);
    });

    it('gives a role to ChatGPT or Claude alone, without what was chosen for the other', async () => {
      serveAccounts(backend, buildAccounts(0, true));
      await open({
        chosen: { writer: { model: 'opus', effort: 'max' } },
        accounts: { writer: MOCK_ACCOUNT_WORK },
      });
      await pick('writer');
      expect(select('role-account').value).toBe(MOCK_ACCOUNT_WORK);
      expect([...select('role-runner').options].map((o) => o.value)).toEqual(['claude', 'chatgpt']);
      await choose(select('role-runner'), 'chatgpt');
      expect(ed().chosen()['writer']).toEqual({});
      expect(ed().accounts()['writer']).toBe('');
      expect(select('role-account')).toBeNull();
    });

    it('is changed on the Visual tab: the JSON is there to read', async () => {
      await open();
      button('JSON').click();
      await settle();
      const json = el().querySelector('textarea[name="json"]') as HTMLTextAreaElement;
      expect(json.readOnly).toBe(true);
      expect(text(el())).toContain('A team is changed on the Visual tab');
      // A click beside it loses nothing.
      (el().querySelector('dialog') as HTMLElement).click();
      expect(closed).toBe(0);
    });
  });
});
