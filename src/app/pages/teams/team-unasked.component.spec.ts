import { ComponentFixture, TestBed } from '@angular/core/testing';

import { FakeBackend, asDesktop, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RoleView, TeamView } from '../../core/teams';
import { TeamUnaskedComponent } from './team-unasked.component';

/** *Never ask*, on a running team's page. */
describe('TeamUnaskedComponent', () => {
  let backend: FakeBackend;
  let fixture: ComponentFixture<TeamUnaskedComponent>;
  const team = (over: Partial<TeamView>, ...modes: string[]) =>
    ({
      id: 'tm_1',
      roles: modes.map((permissionMode, i) => ({ id: `r${i}`, permissionMode }) as RoleView),
      ...over,
    }) as TeamView;

  beforeEach(() => {
    backend = new FakeBackend();
    backend.routes.set('/teams/tm_1/unasked', (_method, body) => {
      const { unasked } = body as { unasked: boolean };
      return { status: 200, body: team(unasked ? { unasked } : {}, 'bypassPermissions') };
    });
    useFakeServer(backend);
  });

  afterEach(() => {
    fixture?.destroy();
    setActiveMock(null);
  });

  const el = () => fixture.nativeElement as HTMLElement;
  const text = () => (el().textContent ?? '').replace(/\s+/g, ' ').trim();
  const button = (name: string) => el().querySelector<HTMLButtonElement>(`button[name="${name}"]`);
  const render = (t: TeamView) => {
    fixture = TestBed.createComponent(TeamUnaskedComponent);
    fixture.componentRef.setInput('team', t);
    fixture.componentInstance.changed.subscribe((next) =>
      fixture.componentRef.setInput('team', next),
    );
    fixture.detectChanges();
  };
  const click = async (name: string) => {
    button(name)!.click();
    await flush();
    fixture.detectChanges();
  };

  it('says nothing of a team without a role in Bypass permissions', () => {
    render(team({}, 'acceptEdits', 'dontAsk'));
    expect(text()).toBe('');
    // ChatGPT asks in its own way.
    const theirs = team({}, 'bypassPermissions');
    theirs.roles[0].assistant = 'chatgpt';
    fixture.componentRef.setInput('team', theirs);
    fixture.detectChanges();
    expect(text()).toBe('');
    fixture.componentRef.setInput('team', team({ unasked: true }, 'acceptEdits'));
    fixture.detectChanges();
    expect(text()).toContain('you are never asked');
  });

  it('says the risk before it is turned on, and is taken back at once', async () => {
    asDesktop();
    render(team({}, 'acceptEdits', 'bypassPermissions'));
    expect(text()).toContain('you are still asked about the few risky commands');
    await click('never-ask');
    expect(text()).toContain('These questions are Claude Code’s last safety check');
    expect(backend.calls).not.toContain('PUT /teams/tm_1/unasked');
    await click('never-ask-yes');
    expect(backend.bodyOf('PUT /teams/tm_1/unasked')).toEqual({ unasked: true });
    expect(text()).toContain('you are never asked, not even about dangerous actions');
    expect(text()).not.toContain('last safety check');
    await click('ask-again');
    expect(text()).toContain('you are still asked');
  });

  it('needs the dangerous right to be turned on', async () => {
    render(team({}, 'bypassPermissions'));
    await click('never-ask');
    expect(button('never-ask-yes')!.disabled).toBe(true);
    expect(text()).toContain('or a device allowed dangerous actions, can turn it on');
  });
});
