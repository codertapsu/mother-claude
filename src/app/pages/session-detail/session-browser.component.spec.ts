import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SessionBrowserView } from '../../core/browser';
import { MachineContext } from '../../core/machine-context';
import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { ownedCaps } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { SessionSummary } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { SessionBrowserComponent } from './session-browser.component';

const session = (over: Partial<SessionSummary> = {}): SessionSummary => ({
  id: 's1',
  name: 's1',
  title: 'Docs writer',
  projectName: 'api',
  cwd: '/Users/me/dev/api',
  surface: 'terminal',
  owned: true,
  live: true,
  status: 'working',
  activity: { kind: 'thinking', label: 'Thinking' },
  usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
  messageCount: 1,
  agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
  queued: 0,
  pending: [],
  control: { ...ownedCaps(), channel: 'owned' },
  lastActivityAt: Date.now(),
  ...over,
});

const chrome = {
  browser: 'br_1',
  browserName: 'Chrome',
  color: 'blue',
  connected: true,
  openedAt: Date.now() - 60_000,
  lastUsed: Date.now() - 5_000,
};

const tabs: SessionBrowserView = {
  lease: chrome,
  leases: [chrome],
  tabs: [
    {
      tabId: 7,
      browser: 'br_1',
      browserName: 'Chrome',
      title: 'Pull requests',
      url: 'https://github.com/me/api/pulls',
      active: true,
    },
    {
      tabId: 8,
      browser: 'br_1',
      browserName: 'Chrome',
      url: 'https://docs.rs/serde/',
      active: false,
    },
  ],
  stop: null,
};

/** The same session in Edge too (where it works now), one tab in a private window. */
const edge = {
  browser: 'br_2',
  browserName: 'Edge',
  color: 'green',
  connected: true,
  openedAt: Date.now() - 30_000,
  lastUsed: Date.now() - 1_000,
};
const twoBrowsers: SessionBrowserView = {
  lease: edge,
  leases: [edge, chrome],
  tabs: [
    {
      tabId: 100000,
      browser: 'br_2',
      browserName: 'Edge',
      title: 'Bank',
      url: 'https://bank.example/',
      active: true,
      private: true,
    },
    ...tabs.tabs.map((t) => ({ ...t, active: false })),
  ],
  stop: null,
};

/** A session's browser tabs: a chip in its header row, a sheet with the
 * tabs. */
describe('SessionBrowserComponent', () => {
  let backend: FakeBackend;
  let view: SessionBrowserView;

  const setup = (providers: unknown[] = []) => {
    backend = new FakeBackend();
    view = tabs;
    backend.routes.set('/sessions/s1/browser', () => ({ status: 200, body: view }));
    backend.routes.set('/browser/sessions/s1/stop', () => ({ status: 200, body: {} }));
    backend.routes.set('/browser/sessions/s1/resume', () => ({ status: 204, body: {} }));
    useFakeServer(backend, [provideRouter([]), ...(providers as never[])]);
  };

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const render = async (s: SessionSummary) => {
    const fixture = TestBed.createComponent(SessionBrowserComponent);
    fixture.componentRef.setInput('session', s);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    return { fixture, el: fixture.nativeElement as HTMLElement };
  };
  const dialog = (el: HTMLElement) => el.querySelector<HTMLDialogElement>('dialog');
  const open = async (fixture: { detectChanges(): void }, el: HTMLElement) => {
    el.querySelector<HTMLButtonElement>('button.pick')!.click();
    for (let i = 0; i < 3; i++) {
      await flush();
      fixture.detectChanges();
    }
  };

  it('shows nothing for a session that never used the browser', async () => {
    setup();
    const { el } = await render(session());
    expect(el.querySelector('button.pick')).toBeNull();
    expect(backend.calls.some((c) => c.includes('/browser'))).toBe(false);
  });

  it('counts the tabs, and lists them with the one it acts in', async () => {
    setup();
    const { fixture, el } = await render(
      session({ browser: { tabs: 2, browser: 'Chrome', color: 'blue', connected: true } }),
    );
    const chip = el.querySelector<HTMLButtonElement>('button.pick')!;
    expect(text(chip)).toBe('2 tabs');
    expect(chip.getAttribute('title')).toBe('Browser tabs in Chrome');
    expect(chip.classList.contains('off')).toBe(false);
    await open(fixture, el);
    expect(backend.calls).toContain('GET /sessions/s1/browser');
    const d = dialog(el)!;
    expect(d.open).toBe(true);
    expect(text(d.querySelector('.where'))).toContain('In Chrome');
    const rows = [...d.querySelectorAll('li.tab')];
    expect(rows.map((r) => text(r))).toEqual([
      'Pull requests active https://github.com/me/api/pulls',
      // No title: its address stands for it.
      'https://docs.rs/serde/',
    ]);
    expect(rows[0].classList.contains('active')).toBe(true);
    // This computer's session: Stop is here.
    [...d.querySelectorAll<HTMLButtonElement>('button')].find((b) => text(b) === 'Stop')!.click();
    await flush();
    expect(backend.calls).toContain('POST /browser/sessions/s1/stop');
  });

  it('says when its browser is not connected or the user stopped it', async () => {
    setup();
    let { el } = await render(
      session({ browser: { tabs: 1, browser: 'Edge', color: 'green', connected: false } }),
    );
    let chip = el.querySelector<HTMLButtonElement>('button.pick')!;
    expect(text(chip)).toBe('1 tab');
    expect(chip.classList.contains('off')).toBe(true);
    expect(chip.getAttribute('title')).toBe('Browser tabs in Edge (not connected)');

    view = {
      lease: null,
      leases: [],
      tabs: [],
      stop: {
        browser: 'br_1',
        browserName: 'Chrome',
        at: Date.now(),
        until: Date.now() + 40_000,
        by: 'desktop',
      },
    };
    const r = await render(
      session({
        browser: {
          tabs: 0,
          browser: 'Chrome',
          connected: true,
          stoppedUntil: Date.now() + 40_000,
        },
      }),
    );
    el = r.el;
    chip = el.querySelector<HTMLButtonElement>('button.pick')!;
    expect(text(chip)).toBe('Browser stopped');
    await open(r.fixture, el);
    const d = dialog(el)!;
    expect(d.open).toBe(true);
    expect(text(d)).toContain('its browser actions are refused for');
    [...d.querySelectorAll<HTMLButtonElement>('button')].find((b) => text(b) === 'Resume')!.click();
    await flush();
    expect(backend.calls).toContain('POST /browser/sessions/s1/resume');
  });

  it('lists its tabs by browser, and the ones in private windows', async () => {
    setup();
    view = twoBrowsers;
    const { fixture, el } = await render(
      session({
        browser: {
          tabs: 3,
          browser: 'Edge',
          color: 'green',
          connected: true,
          others: ['Chrome'],
          privateTabs: 1,
        },
      }),
    );
    const chip = el.querySelector<HTMLButtonElement>('button.pick')!;
    expect(text(chip)).toBe('3 tabs');
    expect(chip.getAttribute('title')).toBe('Browser tabs in Edge, Chrome · 1 in a private window');
    expect(chip.querySelector('mc-icon.priv')).not.toBeNull();
    await open(fixture, el);
    const d = dialog(el)!;
    const groups = [...d.querySelectorAll('section.group')];
    expect(groups.map((g) => text(g.querySelector('.where')).split(' · ')[0])).toEqual([
      'In Edge',
      'In Chrome',
    ]);
    expect([...groups[0].querySelectorAll('li.tab')].map(text)).toEqual([
      'Bank active private window https://bank.example/',
    ]);
    expect(groups[1].querySelectorAll('li.tab').length).toBe(2);
    expect(text(d)).toContain('It stops in every browser.');
  });

  it("reads another computer's session through its proxy, and changes it there", async () => {
    setup([{ provide: MachineContext, useValue: { name: () => 'DESKTOP-PC' } }]);
    const { fixture, el } = await render(
      session({ browser: { tabs: 2, browser: 'Chrome', color: 'blue', connected: true } }),
    );
    await open(fixture, el);
    const d = dialog(el)!;
    expect(d.querySelectorAll('li.tab').length).toBe(2);
    expect(text(d)).toContain('Its browser is on DESKTOP-PC: stop it from there.');
    expect([...d.querySelectorAll('button')].some((b) => text(b) === 'Stop')).toBe(false);
    expect(d.querySelector('a[href="/browser"]')).toBeNull();
    fixture.destroy();
  });
});
