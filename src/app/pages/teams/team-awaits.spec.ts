import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { useLanguage } from '../../core/i18n/i18n';
import { RealtimeService } from '../../core/realtime.service';
import { RoleView, TeamView } from '../../core/teams';
import { TeamRosterComponent } from './team-roster.component';

const role = (over: Partial<RoleView>): RoleView => ({
  id: 'dev',
  title: 'Developer',
  lead: false,
  state: 'running',
  sessionId: 's-dev',
  sessionName: 'shop/dev',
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

const M = 60_000;

/** What a role waits for from other sessions (`session_ask`) shows on its card. */
describe('a role that waits for another session’s answer', () => {
  beforeEach(() => useFakeServer(new FakeBackend(), [provideRouter([])]));
  afterEach(async () => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
    await useLanguage('en');
  });

  const render = async () => {
    const team = {
      id: 'tm_0123456789ab',
      project: '/w/shop',
      label: 'shop',
      roles: [
        role({
          awaits: [
            {
              session: 's-api',
              name: 'Payments API',
              question: 'Which error is it?',
              since: Date.now() - 12 * M,
            },
            {
              session: 's-win',
              name: '',
              machine: 'm1',
              computer: 'WIN-BOX',
              question: '',
              since: Date.now() - M,
            },
          ],
        }),
        role({ id: 'writer', title: 'Writer' }),
      ],
      counts: {},
    } as unknown as TeamView;
    const fixture = TestBed.createComponent(TeamRosterComponent);
    fixture.componentRef.setInput('team', team);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };
  const text = (e: Element | null | undefined) =>
    (e?.textContent ?? '').replace(/\s+/g, ' ').trim();

  it('names the session, where it runs, since when and what was asked', async () => {
    const el = await render();
    const lines = [...el.querySelectorAll('[data-role="dev"] .awaits')];
    expect(lines.map((l) => text(l.querySelector('a')))).toEqual([
      'Waits for the answer of “Payments API”',
      'Waits for the answer of “another session” on WIN-BOX',
    ]);
    expect(text(lines[0])).toMatch(/ · 12m \d\ds/);
    expect(text(lines[0])).toContain('“Which error is it?”');
    expect(lines[1].querySelector('.faint')).toBeNull();
    // Each leads to that session, wherever it runs.
    expect(lines.map((l) => l.querySelector('a')?.getAttribute('href'))).toEqual([
      '/session/s-api',
      '/session/s-win/on/m1',
    ]);
    expect(el.querySelector('[data-role="writer"] .awaits')).toBeNull();
  });

  it('says it in Vietnamese', async () => {
    await useLanguage('vi');
    const el = await render();
    expect(text(el.querySelector('.awaits a'))).toBe('Đang chờ câu trả lời của “Payments API”');
  });
});
