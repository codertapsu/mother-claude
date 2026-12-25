import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { CapacityView, PolicyView, RoutingReport } from '../../core/capacity';
import { FileSaverService, SavedFile } from '../../core/file-saver.service';
import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { MOCK_MODELS } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { MockCapacity, defaultPolicy } from '../../core/mock/mock-capacity';
import { CapacityBudgetsComponent } from './capacity-budgets.component';
import { CapacitySettingsComponent } from './capacity-settings.component';
import { CapacityComponent } from './capacity.component';
import { RoutingPolicyComponent } from './routing-policy.component';
import { RoutingReportComponent } from './routing-report.component';

const view = (desktop = false): CapacityView => new MockCapacity({ desktop }).view();

const policyView = (canEdit: boolean): PolicyView => ({
  policy: defaultPolicy(),
  defaults: defaultPolicy(),
  isDefault: true,
  classes: [
    { class: 'plan', label: 'planning' },
    { class: 'implement', label: 'implementation' },
    { class: 'other', label: 'other' },
  ],
  models: ['haiku', 'sonnet', 'opus', 'fable'],
  efforts: ['low', 'medium', 'high', 'xhigh', 'max'],
  learned: [{ project: '/Users/me/app', class: 'implement', level: 1, clean: 0 }],
  escalations: [],
  canEdit,
});

describe('CapacityComponent', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    localStorage.removeItem('mc_capacity_tab');
  });

  afterEach(() => setActiveMock(null));

  it('shows the signals, who waits and why', async () => {
    backend.routes.set('/capacity', () => ({ status: 200, body: view() }));
    const fixture = TestBed.createComponent(CapacityComponent);
    await flush();
    fixture.detectChanges();
    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('of 3 workers');
    expect(text).toContain('9.6 GB');
    expect(text).toContain('reviewer');
    expect(text).toContain('the 5-hour usage window is at 91 %');
    expect(text).toContain("website's daily budget is spent");
    expect(text).toContain('Only the lead starts');
    expect(text).toContain('escalated 1 step from Sonnet · medium');
    fixture.destroy();
  });

  it("lists the teams' roles on other computers apart, with that computer's decision", async () => {
    const v = view();
    backend.routes.set('/capacity', () => ({
      status: 200,
      body: {
        ...v,
        remoteRoles: [
          {
            team: 'tm_1',
            teamLabel: 'shop',
            project: '/Users/me/shop',
            role: 'windows',
            roleTitle: 'Windows',
            machine: 'f'.repeat(32),
            machineName: 'DESKTOP-PC',
            session: null,
            alive: false,
            busy: false,
            unreachable: false,
            state: 'waiting',
            reasons: ['on DESKTOP-PC: 3 role sessions run already (your limit)'],
            waitingSince: Date.now() - 60_000,
            heardAt: Date.now() - 10_000,
          },
        ],
      },
    }));
    const fixture = TestBed.createComponent(CapacityComponent);
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const card = el.querySelector('.remote-roles');
    expect(card).not.toBeNull();
    const text = (card?.textContent ?? '').replace(/\s+/g, ' ');
    expect(text).toContain('Windows');
    expect(text).toContain('on DESKTOP-PC');
    expect(text).toContain('waiting there');
    expect(text).toContain('on DESKTOP-PC: 3 role sessions run already (your limit)');
    // Never counted here: the caps line is the server's, untouched.
    expect(el.textContent).toContain('of 3 workers');
    fixture.destroy();
  });

  it('shows how much room each computer has, once there are several', async () => {
    const pc = 'f'.repeat(32);
    const has = (places: number, busy: number) => ({
      hardware: { cpus: 16, memory: 64 * 1024 ** 3 },
      room: { freeMemory: 40 * 1024 ** 3, busy, sessions: 1, working: 0, fits: 9, places },
      chatgpt: { state: 'missing', usedUp: false },
      claude: [],
    });
    const here = { machine: '', name: 'MacBook', os: 'macos', online: true, has: has(0, 90) };
    const there = {
      machine: pc,
      name: 'DESKTOP-PC',
      os: 'windows',
      online: true,
      has: has(3, 5),
    };
    const role = { machine: pc, machineName: 'DESKTOP-PC', alive: true, state: 'running' };
    const remoteRoles = [
      { team: 't', role: 'a', roleTitle: 'A', project: '/p', reasons: [], ...role },
    ];
    backend.routes.set('/capacity', () => ({ status: 200, body: { ...view(), remoteRoles } }));
    let machines: object[] = [there];
    backend.routes.set('/machines/resources', () => ({ status: 200, body: { here, machines } }));
    const render = async () => {
      const fixture = TestBed.createComponent(CapacityComponent);
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
      return fixture;
    };
    let fixture = await render();
    const rows = () =>
      [...(fixture.nativeElement as HTMLElement).querySelectorAll('mc-computers-room .entry')].map(
        (r) =>
          [...r.querySelectorAll('strong, .badge, .muted')]
            .map((e) => (e.textContent ?? '').replace(/\s+/g, ' ').trim())
            .join(' '),
      );
    expect(rows()[0]).toContain('MacBook no room for another role now');
    expect(rows()[1]).toContain('DESKTOP-PC room for 3 more roles');
    expect(rows()[1]).toContain('1 role of your teams');
    expect(rows()[1]).toContain('40 GB of 64 GB memory free');
    fixture.destroy();
    // This computer alone: the page says that above.
    machines = [];
    fixture = await render();
    expect(rows()).toEqual([]);
    fixture.destroy();
  });

  it('is a tab of Teams, its sections Now · Budgets · Models · Costs · Settings', async () => {
    // A section kept under its name before opens under its new one.
    localStorage.setItem('mc_capacity_tab', 'reports');
    backend.routes.set('/capacity', () => ({ status: 200, body: view() }));
    const fixture = TestBed.createComponent(CapacityComponent);
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const text = (e: Element | null | undefined) =>
      (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
    const sections = [...el.querySelectorAll('[aria-label="Capacity sections"] button')];
    expect(sections.map((b) => text(b))).toEqual(['Now', 'Budgets', 'Models', 'Costs', 'Settings']);
    expect(sections.filter((b) => b.getAttribute('aria-pressed') === 'true').map(text)).toEqual([
      'Costs',
    ]);
    expect(el.querySelector('mc-routing-report')).not.toBeNull();
    // The Teams head; no Refresh: the page reads again by itself.
    expect(text(el.querySelector('mc-teams-head h1'))).toBe('Teams');
    expect([...el.querySelectorAll('button')].map((b) => text(b))).not.toContain('Refresh');
    fixture.destroy();
  });

  it('says so when the server has no capacity data', async () => {
    backend.routes.set('/capacity', () => ({
      status: 404,
      body: { error: { code: 'not_found' } },
    }));
    const fixture = TestBed.createComponent(CapacityComponent);
    await flush();
    fixture.detectChanges();
    expect((fixture.nativeElement as HTMLElement).textContent).toContain(
      'This Mother Claude has no capacity data yet',
    );
    fixture.destroy();
  });
});

describe('CapacitySettingsComponent', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => setActiveMock(null));

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();

  it('sets the reminder of what still needs you at once, or only says it', async () => {
    const after = view();
    after.settings.needsReminderMinutes = 0;
    backend.routes.set('/capacity/settings', () => ({ status: 200, body: after }));
    const fixture = TestBed.createComponent(CapacitySettingsComponent);
    const custom = view();
    // A time set elsewhere is one of the choices too.
    custom.settings.needsReminderMinutes = 45;
    fixture.componentRef.setInput('view', custom);
    let emitted: CapacityView | undefined;
    fixture.componentInstance.changed.subscribe((v) => (emitted = v));
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const select = el.querySelector('select[name="needsReminder"]') as HTMLSelectElement;
    expect([...select.options].map((o) => text(o))).toEqual([
      'Never',
      'After 15 minutes',
      'After 30 minutes',
      'After 45 minutes',
      'After an hour',
      'After 2 hours',
      'After 4 hours',
      'After 8 hours',
      'After a day',
    ]);
    await flush();
    fixture.detectChanges();
    expect(text(select.selectedOptions[0])).toBe('After 45 minutes');
    select.value = select.options[0].value;
    select.dispatchEvent(new Event('change'));
    await flush();
    expect(backend.bodyOf('PUT /capacity/settings')).toEqual({ needsReminderMinutes: 0 });
    expect(emitted?.settings.needsReminderMinutes).toBe(0);

    // Where settings cannot be changed, it is said; an older server's none
    // is an hour.
    const old = view();
    delete old.settings.needsReminderMinutes;
    fixture.componentRef.setInput('view', { ...old, canManage: false });
    fixture.detectChanges();
    expect(el.querySelector('select[name="needsReminder"]')).toBeNull();
    expect(text(el.querySelector('.reminder .muted'))).toBe('After an hour');
  });

  it('sets how long a role without prompts waits for an answer', async () => {
    const after = view();
    after.settings.unansweredMinutes = 0;
    backend.routes.set('/capacity/settings', () => ({ status: 200, body: after }));
    const fixture = TestBed.createComponent(CapacitySettingsComponent);
    const now = view();
    now.settings.unansweredMinutes = 20;
    fixture.componentRef.setInput('view', now);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const select = el.querySelector('select[name="unanswered"]') as HTMLSelectElement;
    expect([...select.options].map((o) => text(o))).toEqual([
      'Never',
      'After 5 minutes',
      'After 10 minutes',
      'After 20 minutes',
      'After 30 minutes',
      'After an hour',
      'After 4 hours',
    ]);
    await flush();
    fixture.detectChanges();
    expect(text(select.selectedOptions[0])).toBe('After 20 minutes');
    select.value = select.options[0].value;
    select.dispatchEvent(new Event('change'));
    await flush();
    expect(backend.bodyOf('PUT /capacity/settings')).toEqual({ unansweredMinutes: 0 });

    // An older server lets it wait and has no such setting.
    const old = view();
    delete old.settings.unansweredMinutes;
    fixture.componentRef.setInput('view', old);
    fixture.detectChanges();
    expect(el.querySelector('.unanswered')).toBeNull();
  });
});

describe('CapacityBudgetsComponent', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => setActiveMock(null));

  it('lets a phone set a project budget and reads the answer', async () => {
    const after = view();
    after.settings.budgets.projects['/Users/me/app'] = 12.5;
    backend.routes.set('/capacity/settings', () => ({ status: 200, body: after }));
    const fixture = TestBed.createComponent(CapacityBudgetsComponent);
    fixture.componentRef.setInput('view', view());
    let emitted: CapacityView | undefined;
    fixture.componentInstance.changed.subscribe((v) => (emitted = v));
    fixture.detectChanges();
    const c = fixture.componentInstance as unknown as {
      edit(): void;
      addProject(): void;
      setProject(i: number, f: 'key' | 'usd', v: string): void;
      session: { set(v: string): void };
    };
    c.edit();
    c.addProject();
    c.setProject(1, 'key', '/Users/me/app');
    c.setProject(1, 'usd', '12.50');
    c.session.set('');
    await fixture.componentInstance.save();
    const sent = backend.bodyOf('PUT /capacity/settings') as {
      budgets: { projects: Record<string, number>; sessionUsd: number | null };
    };
    expect(sent.budgets.projects['/Users/me/app']).toBe(12.5);
    expect(sent.budgets.projects['/Users/marcus/dev/mother-claude']).toBe(20);
    expect(sent.budgets.sessionUsd).toBeNull();
    expect(emitted?.settings.budgets.projects['/Users/me/app']).toBe(12.5);
  });

  it('refuses an amount that is not one, before asking the server', async () => {
    const fixture = TestBed.createComponent(CapacityBudgetsComponent);
    fixture.componentRef.setInput('view', view());
    fixture.detectChanges();
    const c = fixture.componentInstance as unknown as {
      edit(): void;
      task: { set(v: string): void };
      error(): string;
    };
    c.edit();
    c.task.set('lots');
    await fixture.componentInstance.save();
    expect(backend.calls).not.toContain('PUT /capacity/settings');
    expect(c.error()).toBe('lots is not an amount in dollars.');
  });

  it('shows what each budget has spent', () => {
    const fixture = TestBed.createComponent(CapacityBudgetsComponent);
    fixture.componentRef.setInput('view', view());
    fixture.detectChanges();
    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('mother-claude today');
    expect(text).toContain('$16.40 of $20.00');
    expect(text).toContain('Opus work runs on Sonnet');
  });
});

describe('RoutingPolicyComponent', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => setActiveMock(null));

  it('is read-only on a phone', async () => {
    backend.routes.set('/routing/policy', () => ({ status: 200, body: policyView(false) }));
    const fixture = TestBed.createComponent(RoutingPolicyComponent);
    await flush();
    fixture.detectChanges();
    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('Opus · high');
    expect(text).toContain("the role's default");
    expect(text).toContain('The policy is edited on the desktop app.');
    expect(text).not.toContain('Edit the policy');
    expect(text).toContain('implement tasks in app');
  });

  it('says what the highest effort costs a team, once some work runs at it', async () => {
    const view = policyView(false);
    backend.routes.set('/routing/policy', () => ({ status: 200, body: view }));
    const says = async () => {
      const fixture = TestBed.createComponent(RoutingPolicyComponent);
      await flush();
      fixture.detectChanges();
      return (fixture.nativeElement as HTMLElement).querySelector('[data-role="max-effort"]');
    };
    expect(await says()).toBeNull();
    view.policy = {
      ...view.policy,
      classes: { ...view.policy.classes, review: { model: 'opus', effort: 'max' } },
    };
    expect((await says())?.textContent).toContain('High suits most work');
  });

  it('validates an edit on the desktop and saves it', async () => {
    asDesktop();
    backend.routes.set('/routing/policy', (method, body) =>
      method === 'PUT'
        ? { status: 200, body: { ...policyView(true), policy: body, isDefault: false } }
        : { status: 200, body: policyView(true) },
    );
    const fixture = TestBed.createComponent(RoutingPolicyComponent);
    await flush();
    fixture.detectChanges();
    const c = fixture.componentInstance as unknown as {
      edit(): void;
      setRung(i: number, f: 'model' | 'effort', v: string): void;
      setClass(cls: string, f: 'model' | 'effort', v: string): void;
      invalid(): boolean;
    };
    c.edit();
    c.setRung(1, 'model', 'fable');
    fixture.detectChanges();
    expect(c.invalid()).toBe(true);
    expect((fixture.nativeElement as HTMLElement).textContent).toContain(
      'Each rung must be above the one before it',
    );
    await fixture.componentInstance.save();
    expect(backend.calls).not.toContain('PUT /routing/policy');
    c.setRung(1, 'model', 'haiku');
    c.setClass('plan', 'model', 'sonnet');
    expect(c.invalid()).toBe(false);
    await fixture.componentInstance.save();
    const sent = backend.bodyOf('PUT /routing/policy') as { classes: Record<string, unknown> };
    expect(sent.classes['plan']).toEqual({ model: 'sonnet', effort: 'high' });
  });

  it('takes its models from what Claude Code lists, also the ones to fall back to', async () => {
    asDesktop();
    const policy = { ...defaultPolicy(), fallbacks: { opus: 'sonnet' } };
    backend.routes.set('/routing/policy', (method, body) =>
      method === 'PUT'
        ? { status: 200, body: { ...policyView(true), policy: body } }
        : { status: 200, body: { ...policyView(true), policy } },
    );
    backend.routes.set('/defaults', () => ({
      status: 200,
      body: { models: MOCK_MODELS, modelsRead: true },
    }));
    const fixture = TestBed.createComponent(RoutingPolicyComponent);
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    await settle();
    (fixture.componentInstance as unknown as { edit(): void }).edit();
    await settle();
    const el = fixture.nativeElement as HTMLElement;
    /** A select by its name, or by what it is called. */
    const field = (name: string) =>
      el.querySelector(
        `select[name="${name}"], select[aria-label="${name}"]`,
      ) as HTMLSelectElement | null;
    const values = (name: string) => [...(field(name)?.options ?? [])].map((o) => o.value);
    const choose = async (name: string, value: string) => {
      const s = field(name) as HTMLSelectElement;
      s.value = value;
      s.dispatchEvent(new Event('change'));
      await settle();
    };
    // Nothing is typed; a model that has no effort levels takes none.
    expect(el.querySelector('input:not([type="number"], [type="checkbox"])')).toBeNull();
    expect(values('model-plan')).toContain('claude-opus-5-6');
    await choose('model-plan', 'claude-haiku-4-5-20251001');
    const effort = 'Effort for planning tasks';
    expect(values(effort)).toEqual(['']);
    // A family falls back to others, in order, three at most.
    expect(field('fallback-opus-1')?.value).toBe('sonnet');
    const itself = ['opus', 'claude-opus-5-6'];
    expect(values('fallback-opus-2').some((v) => itself.includes(v))).toBe(false);
    await choose('fallback-opus-2', 'claude-sonnet-5-6');
    await choose('fallback-opus-3', 'haiku');
    expect(field('fallback-opus-4')).toBeNull();
    await choose('fallback-opus-1', '');
    await fixture.componentInstance.save();
    expect(backend.bodyOf('PUT /routing/policy')).toMatchObject({
      classes: { plan: { model: 'claude-haiku-4-5-20251001' } },
      fallbacks: { opus: 'claude-sonnet-5-6,haiku' },
    });
  });
});

describe('RoutingReportComponent', () => {
  let backend: FakeBackend;
  let saved: { name: string; text: string; type?: string }[];
  let answer: SavedFile;

  beforeEach(() => {
    saved = [];
    answer = { kind: 'downloaded' };
    backend = new FakeBackend();
    const files = {
      save: async (name: string, text: string, type?: string) => {
        saved.push({ name, text, type });
        return answer;
      },
    };
    useFakeServer(backend, [provideRouter([]), { provide: FileSaverService, useValue: files }]);
  });

  afterEach(() => setActiveMock(null));

  it('reads the report for the chosen period', async () => {
    const mock = new MockCapacity({ desktop: false });
    backend.routes.set('/routing/report', (_m, _b, url) => {
      const res =
        mock.route(
          '/routing/report',
          'GET',
          undefined,
          url?.searchParams ?? new URLSearchParams(),
        ) ?? new Response('{}');
      return res.json().then((body) => ({ status: 200, body: body as RoutingReport }));
    });
    const fixture = TestBed.createComponent(RoutingReportComponent);
    await flush();
    fixture.detectChanges();
    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('By class, model and effort');
    expect(text).toContain('implement');
    expect(text).toContain('Sonnet · medium');
    // The tasks accepted at their first review, and those sent back.
    const tile = (fixture.nativeElement as HTMLElement).querySelector('.tile.first-pass');
    expect(tile?.textContent).toContain('Accepted at first review');
    expect(tile?.textContent).toMatch(/\d+ of \d+ reviewed, \d+ sent back/);
    expect(backend.urls).toContain('/routing/report?days=30');
    const seven = [...(fixture.nativeElement as HTMLElement).querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === '7 days',
    );
    seven?.click();
    await flush();
    expect(backend.urls).toContain('/routing/report?days=7');
  });

  it('saves the CSV where the desktop asks, or as a download, and keeps it to copy', async () => {
    const mock = new MockCapacity({ desktop: true });
    backend.routes.set('/routing/report', (_m, _b, url) =>
      (mock.route('/routing/report', 'GET', undefined, url!.searchParams) ?? new Response('{}'))
        .json()
        .then((body) => ({ status: 200, body: body as RoutingReport })),
    );
    backend.routes.set('/routing/report.csv', () => ({ status: 200, body: 'class,model' }));
    const fixture = TestBed.createComponent(RoutingReportComponent);
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const button = (label: string) =>
      [...el.querySelectorAll('button')].find((b) => b.textContent?.trim() === label)!;

    button('Every task').click();
    await flush();
    fixture.detectChanges();
    expect(backend.urls).toContain('/routing/report.csv?days=30&rows=outcomes');
    expect(saved.map((s) => [s.name, s.type])).toEqual([
      ['mother-claude-task-outcomes-30d.csv', 'text/csv'],
    ]);
    expect(saved[0].text).toContain('class,model');
    expect(el.querySelector('.notice.saved')).toBeNull();
    expect(el.querySelector('mc-copy-button')).not.toBeNull();

    answer = { kind: 'saved', path: '/Users/me/Downloads/mother-claude-routing-30d.csv' };
    button('CSV').click();
    await flush();
    fixture.detectChanges();
    expect(saved[1].name).toBe('mother-claude-routing-30d.csv');
    expect(el.querySelector('.notice.saved')?.textContent?.trim()).toBe(
      'Saved to /Users/me/Downloads/mother-claude-routing-30d.csv.',
    );
  });
});
