import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { AuthService } from '../../core/auth.service';
import { FakeBackend, flush, me, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { goLive } from '../../core/mock/remote.testing';
import { NavBadges } from '../../core/nav-badges';
import { RealtimeService } from '../../core/realtime.service';
import { TeamNeedOf, TeamView, TemplateEntry } from '../../core/teams';
import { StartTeamSheetComponent } from './start-team-sheet.component';
import { TeamsComponent } from './teams.component';
import { TemplatesPageComponent } from './templates-page.component';

const ok = { errors: [], warnings: [] };

const templates: TemplateEntry[] = [
  {
    id: 'software-delivery',
    name: 'Software delivery',
    builtin: true,
    report: ok,
    roles: [
      { id: 'lead', title: 'Lead', lead: true, model: 'opus', autostart: true },
      { id: 'frontend', title: 'Frontend', model: 'sonnet', permissionMode: 'acceptEdits' },
    ],
    flow: [{ from: 'lead', to: 'frontend', note: 'the plan' }],
  },
  {
    id: 'mine',
    name: 'Mine',
    builtin: false,
    report: { errors: [{ path: 'roles', message: 'x' }], warnings: [] },
    roles: [{ id: 'lead', title: 'Lead', lead: true, permissionMode: 'bypassPermissions' }],
  },
];

const team = (over: Partial<TeamView> = {}): TeamView => ({
  id: 'tm_0123456789ab',
  project: '/Users/me/dev/shop',
  label: 'shop',
  templateId: 'software-delivery',
  templateName: 'Software delivery',
  account: 'default',
  stopped: false,
  createdAt: 1,
  integration: {},
  idleStopMinutes: 30,
  reviews: true,
  roles: [
    {
      id: 'lead',
      title: 'Lead',
      lead: true,
      state: 'idle',
      sessionName: 'shop/lead',
      foreign: false,
      permissionMode: 'default',
      worktree: false,
      paths: [],
      readOnly: false,
      budgetApplied: false,
      autostart: true,
      classes: [],
      queuedTasks: 0,
      guardDenials: 0,
    },
  ],
  counts: { todo: 2, review: 1, done: 3 },
  ...over,
});

describe('TeamsComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamsComponent>;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([])]);
    backend.routes.set('/teams', () => ({ status: 200, body: { teams: [team()] } }));
    backend.routes.set('/team-templates', () => ({ status: 200, body: { templates } }));
    backend.routes.set('/teams/events', () => ({ status: 200, body: { events: [] } }));
    backend.routes.set('/projects', () => ({
      status: 200,
      body: { projects: [{ name: 'shop', path: '/Users/me/dev/shop' }] },
    }));
  });

  afterEach(() => setActiveMock(null));

  const render = async () => {
    fixture = TestBed.createComponent(TeamsComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };

  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();

  it('lists the teams with their roles and board, under the Teams head', async () => {
    const el = await render();
    const card = el.querySelector('a.team') as HTMLAnchorElement;
    expect(card.textContent).toContain('shop');
    expect(card.textContent).toContain('Lead · Idle');
    expect(card.textContent).toContain('3 open · 3 done');
    expect(card.textContent).toContain('1 to review');
    expect(card.getAttribute('href')).toBe('/teams/tm_0123456789ab');
    // The templates are a tab of their own; nothing is read for them yet.
    expect(el.querySelector('.template')).toBeNull();
    expect(backend.calls).not.toContain('GET /team-templates');
    const head = el.querySelector('mc-teams-head')!;
    expect(text(head.querySelector('h1'))).toBe('Teams');
    expect(text(head.querySelector('.page-head .btn.primary'))).toBe('Start a team');
    expect([...head.querySelectorAll('nav.hub-tabs a')].map((a) => text(a))).toEqual([
      'Teams',
      'Templates',
      'Capacity',
    ]);
  });

  it('opens Start a team from the head, with the templates read then', async () => {
    const el = await render();
    (el.querySelector('mc-teams-head .btn.primary') as HTMLButtonElement).click();
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    expect(backend.calls).toContain('GET /team-templates');
    const sheet = el.querySelector('mc-start-team-sheet') as HTMLElement;
    const names = [...sheet.querySelectorAll('select[name="template"] option')].map((o) => text(o));
    expect(names).toEqual(['Software delivery', 'Mine']);
  });

  it('lists the templates on their tab: built in or yours, and their problems', async () => {
    const page = TestBed.createComponent(TemplatesPageComponent);
    page.detectChanges();
    await flush();
    page.detectChanges();
    const el = page.nativeElement as HTMLElement;
    expect(text(el.querySelector('mc-teams-head h1'))).toBe('Teams');
    const rows = [...el.querySelectorAll('.template')].map((r) => r.textContent ?? '');
    expect(rows[0]).toContain('built in');
    expect(rows[0]).toContain('View');
    expect(rows[0]).toContain('Lead (lead) · opus');
    // Where finished work goes next, when the template has a flow.
    const flows = [...el.querySelectorAll('.template')].map((r) => r.querySelector('.flow-line'));
    expect(text(flows[0])).toBe('Lead → Frontend');
    expect(flows[1]).toBeNull();
    expect(rows[1]).toContain('1 problem');
    expect(rows[1]).toContain('Edit');
    page.destroy();
  });

  it('shows what needs you first, across teams, each a link to where it is answered', async () => {
    const needs: TeamNeedOf[] = [
      {
        team: 'tm_0123456789ab',
        label: 'shop',
        kind: 'plan',
        since: Date.now() - 9 * 60_000,
        title: 'Password reset',
        detail: 'The lead asks you to approve the plan of goal 2.',
        goal: 2,
      },
      {
        team: 'tm_0123456789ab',
        label: 'shop',
        kind: 'budget',
        title: "The project's daily budget",
        detail:
          "The project's daily budget is spent ($2.50 of $1.00, estimated): no more workers start there today.",
      },
    ];
    backend.routes.set('/teams/needs', () => ({ status: 200, body: { needs } }));
    backend.routes.set('/teams', () => ({ status: 200, body: { teams: [team({ needs })] } }));
    const el = await render();
    const items = [...el.querySelectorAll('mc-team-needs li.need')];
    expect(text(el.querySelector('mc-team-needs h2'))).toBe('Needs you 2');
    expect(text(items[0].querySelector('.badge'))).toBe('Plan to approve');
    expect(text(items[0].querySelector('.team'))).toBe('shop');
    expect(text(items[0])).toContain('The lead asks you to approve the plan of goal 2.');
    const links = items.map((i) =>
      (i.querySelector('a[name="answer"]') as HTMLAnchorElement).getAttribute('href'),
    );
    expect(links).toEqual(['/teams/tm_0123456789ab?goal=2', '/teams/capacity']);
    expect(text(items[1].querySelector('a[name="answer"]'))).toBe('Capacity');
    expect(text(el.querySelector('a.team'))).toContain('2 need you');
    // The menu counts them.
    const badges = TestBed.inject(NavBadges);
    expect(badges.count('teams')).toBe(2);
    expect(badges.label({ label: 'Teams', badge: 'teams' })).toBe('Teams, 2 things need you');

    // The team's view says nothing is left: its needs go, here and on the menu.
    const socket = await goLive(backend);
    socket.frame({ t: 'teams', team: team() });
    await flush();
    fixture.detectChanges();
    expect(el.querySelector('mc-team-needs li')).toBeNull();
    expect(text(el.querySelector('a.team'))).not.toContain('need you');
    expect(badges.count('teams')).toBe(0);
    expect(badges.label({ label: 'Teams', badge: 'teams' })).toBeNull();
    TestBed.inject(RealtimeService).stop();
  });

  it('follows a team through `teams` frames', async () => {
    const el = await render();
    const rt = TestBed.inject(RealtimeService);
    await rt.start();
    backend.last.open();
    backend.last.frame({ t: 'hello', v: 2, me: me(), serverTime: Date.now() });
    backend.last.frame({ t: 'teams', team: team({ paused: { since: Date.now(), by: 'Phone' } }) });
    fixture.detectChanges();
    expect(el.querySelector('a.team .badge.warn')?.textContent).toContain('paused');
    backend.last.frame({ t: 'teams', team: team({ stopped: true }) });
    fixture.detectChanges();
    expect(el.querySelector('a.team')?.textContent).toContain('stopped');
    expect(el.querySelector('a.team')?.textContent).not.toContain('paused');
    backend.last.frame({ t: 'teams', removed: 'tm_0123456789ab' });
    fixture.detectChanges();
    expect(el.querySelector('a.team')).toBeNull();
    rt.stop();
  });

  it('starts a team, and asks for the dangerous right a bypass role needs', async () => {
    TestBed.inject(AuthService).me.set(me({ allowDangerous: false }));
    backend.routes.set('/teams', (method) =>
      method === 'POST'
        ? { status: 201, body: team({ id: 'tm_aaaaaaaaaaaa' }) }
        : { status: 200, body: { teams: [] } },
    );
    await render();
    const sheet = TestBed.createComponent(StartTeamSheetComponent);
    sheet.componentRef.setInput('templates', templates);
    sheet.componentRef.setInput('open', true);
    sheet.detectChanges();
    await flush();
    sheet.detectChanges();
    const el = sheet.nativeElement as HTMLElement;
    /** Choose the option of a `<select name>` whose text starts with
     * `text` (Angular gives bound options values of its own). */
    const select = async (name: string, text: string) => {
      await flush();
      sheet.detectChanges();
      const s = el.querySelector(`select[name="${name}"]`) as HTMLSelectElement;
      const option = [...s.options].find((o) => (o.textContent ?? '').trim().startsWith(text));
      expect(option, `${name}: ${text}`).toBeDefined();
      s.value = option?.value ?? '';
      s.dispatchEvent(new Event('change'));
      sheet.detectChanges();
      await flush();
      sheet.detectChanges();
    };
    await select('project', 'shop');
    await select('template', 'Mine');
    expect(el.textContent).toContain('A role runs without permission prompts.');
    const submit = el.querySelector('button[type="submit"]') as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    // Back to a safe template: it starts.
    await select('template', 'Software delivery');
    expect(el.textContent).not.toContain('A role runs without permission prompts.');
    await select('effort-frontend', 'high');
    expect(submit.disabled).toBe(false);
    let started: TeamView | undefined;
    sheet.componentInstance.started.subscribe((t: TeamView) => (started = t));
    submit.click();
    await flush();
    expect(started?.id).toBe('tm_aaaaaaaaaaaa');
    expect(backend.bodyOf('POST /teams')).toEqual({
      project: '/Users/me/dev/shop',
      template: 'software-delivery',
      overrides: { frontend: { effort: 'high' } },
    });
  });
});
