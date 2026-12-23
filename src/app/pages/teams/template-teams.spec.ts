import { TestBed } from '@angular/core/testing';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { TeamTemplate } from '../../core/teams';
import { RunningTeam, TemplateEditor } from './template-editor';
import { localIssues } from './template-graph';
import { TemplateTeamsComponent } from './template-teams.component';
import { addTeam, removeTeam, sharedOf, teamsOf, updateTeam } from './template-teams';

const app: TeamTemplate = {
  id: 'app',
  name: 'App',
  roles: [{ id: 'lead', title: 'Lead', lead: true }],
};

describe('the teams a template names', () => {
  it('adds, changes and removes one, and keeps what it does not know', () => {
    const one = addTeam(app, 'module');
    expect(one.teams).toEqual([{ id: 'team-1', title: 'Team 1', template: 'module' }]);
    const two = addTeam({ ...one, teams: [{ ...one.teams![0], later: 1 }] }, 'module');
    expect(teamsOf(two).map((s) => s.id)).toEqual(['team-1', 'team-2']);
    const named = updateTeam(two, 0, { title: 'Pay', mount: 'apps/pay' });
    expect(named.teams?.[0]).toEqual({
      id: 'team-1',
      title: 'Pay',
      template: 'module',
      later: 1,
      mount: 'apps/pay',
    });
    expect(updateTeam(named, 0, { mount: undefined }).teams?.[0]).not.toHaveProperty('mount');
    // None left: as before there were any.
    expect(removeTeam(removeTeam(named, 0), 0)).toEqual(app);
    expect(teamsOf({ ...app, teams: [null, 3] as never })).toEqual([]);
  });

  it('says at once what the server would refuse', () => {
    const issues = (teams: object[]) =>
      localIssues({ ...app, teams: teams as never }).map((i) => `${i.path}: ${i.message}`);
    const ok = { id: 'pay', title: 'Pay', template: 'module' };
    expect(issues([ok])).toEqual([]);
    expect(issues([{ ...ok, id: 'Pay!' }])[0]).toContain('teams[0].id: Use lower case');
    expect(issues([ok, ok])).toEqual(['teams[1].id: Two teams are called pay.']);
    expect(issues([{ ...ok, title: ' ' }])).toEqual(['teams[0].title: Give the team a title.']);
    expect(issues([{ ...ok, template: 'app' }])[0]).toContain('leads none');
    expect(issues([{ ...ok, template: '' }])[0]).toContain('teams[0].template: Choose');
    expect(issues(Array.from({ length: 9 }, (_, i) => ({ ...ok, id: `t${i}` })))[0]).toBe(
      'teams: At most 8 teams work for one.',
    );
    const shared = Array.from({ length: 21 }, (_, i) => `d${i}/**`);
    expect(localIssues({ ...app, shared }).map((i) => i.path)).toEqual(['shared']);
    expect(sharedOf({ ...app, shared: ['a/**', 3] as never })).toEqual(['a/**']);
  });
});

describe('TemplateTeamsComponent', () => {
  let backend: FakeBackend;

  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [TemplateEditor]);
    const entry = (id: string, name: string) => ({ ...app, id, name });
    backend.routes.set('/team-templates', () => ({
      status: 200,
      body: { templates: [entry('app', 'App'), entry('module', 'Module')] },
    }));
  });
  afterEach(() => setActiveMock(null));

  it('names a team, what it owns, and the template it starts from', async () => {
    const ed = TestBed.inject(TemplateEditor);
    ed.load(app, { readOnly: false, isNew: false });
    const fixture = TestBed.createComponent(TemplateTeamsComponent);
    const el = fixture.nativeElement as HTMLElement;
    const settle = async () => {
      fixture.detectChanges();
      await flush();
      fixture.detectChanges();
    };
    await settle();
    (el.querySelector('[name="add-team"]') as HTMLButtonElement).click();
    await settle();
    // Every template but this one.
    const select = el.querySelector('[name="team-template-0"]') as HTMLSelectElement;
    expect([...select.options].map((o) => o.value)).toEqual(['module']);
    const type = async (name: string, value: string, event = 'input') => {
      const field = el.querySelector(`[name="${name}"]`) as HTMLInputElement;
      field.value = value;
      field.dispatchEvent(new Event(event));
      await settle();
    };
    await type('team-title-0', 'Payments');
    await type('team-id-0', 'pay');
    await type('team-owns-0', 'src/pay/**\n\n tests/pay/** ', 'change');
    expect(ed.template().teams).toEqual([
      { id: 'pay', title: 'Payments', template: 'module', owns: ['src/pay/**', 'tests/pay/**'] },
    ]);
    await type('shared', 'contracts/**\n\n docs/api/** ', 'change');
    expect(ed.template().shared).toEqual(['contracts/**', 'docs/api/**']);
    await type('shared', '', 'change');
    expect(ed.template()).not.toHaveProperty('shared');
    await type('team-id-0', 'Pay me');
    expect(el.querySelector('.notice.error')?.textContent).toContain('lower case');
    (el.querySelector('[name="drop-team-0"]') as HTMLButtonElement).click();
    await settle();
    expect(ed.template().teams).toBeUndefined();
  });

  it('lets a running team change what its teams share, not which they are', async () => {
    const ed = TestBed.inject(TemplateEditor);
    const teams = [{ id: 'pay', title: 'Pay', template: 'module' }];
    const running: RunningTeam = { roles: new Set() };
    const shown = { ...app, teams, shared: ['contracts/**'] };
    ed.load(shown, { readOnly: false, isNew: false, running });
    const fixture = TestBed.createComponent(TemplateTeamsComponent);
    const el = fixture.nativeElement as HTMLElement;
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    expect((el.querySelector('[name="team-title-0"]') as HTMLInputElement).readOnly).toBe(true);
    const shared = el.querySelector('[name="shared"]') as HTMLTextAreaElement;
    expect([shared.value, shared.readOnly]).toEqual(['contracts/**', false]);
    shared.value = 'docs/api/**';
    shared.dispatchEvent(new Event('change'));
    expect(ed.template().shared).toEqual(['docs/api/**']);
  });
});
