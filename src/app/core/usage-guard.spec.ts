import { Component, inject } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { PauseSheetComponent } from '../pages/session-detail/pause-sheet.component';
import { SessionContext } from '../pages/session-detail/session-context';
import { UsageGuardSettingComponent } from '../pages/settings/usage-guard-setting.component';
import { SessionCardComponent } from '../shared/session-card.component';
import { UsagePauseBannerComponent } from '../shared/usage-pause-banner.component';
import { UsagePausedLineComponent } from '../shared/usage-paused-line.component';
import { pausedDetail, pausedWhat } from '../shared/usage-paused';
import { FakeBackend, flush, me, useFakeServer } from './mock/fake-server.testing';
import { ownedCaps } from './mock/fixtures';
import { setActiveMock } from './mock/mock-api';
import { SessionDetail, SessionPaused, SessionSummary } from './models';
import { NoticeService } from './notice.service';
import { RealtimeService } from './realtime.service';
import {
  DEFAULT_GUARD_SETTINGS,
  PausePreview,
  UsageGuardView,
  UsagePause,
  normalizePausePreview,
  normalizeResumed,
  normalizeUsageGuard,
  pausedOf,
  sessionPaused,
  windowText,
} from './usage-guard';
import { UsageGuardService } from './usage-guard.service';

const words = (el: Element | null | undefined) =>
  (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

const session = (over: Partial<SessionSummary>): SessionSummary => ({
  id: 's1',
  name: 'auth',
  projectName: 'api',
  cwd: '/Users/me/dev/api',
  surface: 'vscode',
  owned: false,
  live: true,
  status: 'idle',
  activity: { kind: 'idle', label: 'Idle' },
  usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
  messageCount: 3,
  agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
  queued: 0,
  pending: [],
  control: { ...ownedCaps(), channel: 'hooks' },
  ...over,
});

const pause = (over: Partial<UsagePause> = {}): UsagePause => ({
  id: 'up_0123456789ab',
  kind: 'limit',
  background: 'wait',
  account: 'default',
  accountName: 'Personal',
  window: 'five_hour',
  label: 'Current session',
  pct: 91.4,
  thresholdPct: 90,
  pausedAt: Date.now() - 60_000,
  resetsAt: Date.now() + 75 * 60_000,
  resumeAt: Date.now() + 76 * 60_000,
  sessions: [
    {
      id: 's1',
      name: 'auth',
      owned: true,
      stopped: true,
      held: false,
      doing: ['the turn it was working on', 'Agent “tests”'],
      released: false,
    },
    {
      id: 's2',
      name: 'docs',
      owned: false,
      stopped: true,
      held: false,
      doing: [],
      released: true,
    },
    {
      id: 's3',
      name: 'deploy watch',
      owned: false,
      stopped: false,
      held: true,
      runAt: Date.now() + 10 * 60_000,
      run: 'Check the deploy',
      doing: [],
      released: false,
    },
  ],
  hold: false,
  ...over,
});

/** A pause by hand of session `s5`, as `GET /usage-guard` lists it. */
const manual = (over: Partial<UsagePause> = {}): UsagePause => ({
  ...pause(),
  id: 'up_00000000beef',
  kind: 'manual',
  session: 's5',
  by: 'Mac',
  window: '',
  label: '',
  pct: 0,
  thresholdPct: 0,
  resetsAt: 0,
  resumeAt: 0,
  hold: true,
  sessions: [
    {
      id: 's5',
      name: 'release',
      owned: true,
      stopped: true,
      held: false,
      doing: ['the turn it was working on'],
      released: false,
    },
  ],
  ...over,
});

/** How the limit's pause holds `s1` (its summary's `paused`). */
const limitPaused = (over: Partial<SessionPaused> = {}): SessionPaused => ({
  pause: 'up_0123456789ab',
  kind: 'limit',
  state: 'stopped',
  since: Date.now() - 60_000,
  resumeAt: Date.now() + 76 * 60_000,
  pct: 91.4,
  window: 'five_hour',
  label: 'Current session',
  doing: ['the turn it was working on', 'Agent “tests”'],
  ...over,
});

const preview = (over: Partial<PausePreview> = {}): PausePreview => ({
  session: 's1',
  name: 'auth',
  can: true,
  channel: 'owned',
  working: true,
  waiting: false,
  step: { tool: 'Bash', detail: 'Run the tests', since: Date.now() - 65_000, more: 0 },
  moment: 'afterStep',
  agents: [{ label: 'Review the API', since: Date.now() - 120_000 }],
  workflows: [],
  shells: [{ label: 'npm run dev' }],
  canStopBackground: true,
  scheduled: 2,
  queued: 1,
  confirm: true,
  ...over,
});

/** The session page's parts the pause uses, as its header wires them. */
@Component({
  imports: [UsagePausedLineComponent, PauseSheetComponent],
  template: `
    @if (ctx.session(); as s) {
      <mc-usage-paused-line
        [session]="s"
        [busy]="ctx.pauseBusy()"
        (askResume)="ctx.resumePaused()"
        (askPauseNow)="ctx.pauseNow()"
      />
    }
    <mc-pause-sheet />
  `,
})
class PageHost {
  readonly ctx = inject(SessionContext);
}

describe('usage guard', () => {
  let backend: FakeBackend;
  let view: UsageGuardView;

  beforeEach(() => {
    backend = new FakeBackend();
    view = { settings: { ...DEFAULT_GUARD_SETTINGS }, pauses: [] };
    backend.routes.set('/usage-guard', () => ({ status: 200, body: view }));
    backend.routes.set('/usage-guard/settings', (_m, body) => {
      view = { ...view, settings: { ...view.settings, ...(body as object) } };
      return { status: 200, body: view };
    });
    backend.routes.set('/usage-guard/resume', (_m, body) => {
      const only = (body as { pause?: string } | undefined)?.pause;
      view = {
        ...view,
        pauses: view.pauses.map((p) =>
          (!only && p.kind === 'limit') || p.id === only
            ? { ...p, ended: 'resumedByHand', endedAt: Date.now() }
            : p,
        ),
      };
      return { status: 200, body: view };
    });
    backend.routes.set('/usage-guard/pauses/up_0123456789ab/hold', (_m, body) => {
      view = {
        ...view,
        pauses: view.pauses.map((p) => ({ ...p, hold: (body as { hold: boolean }).hold })),
      };
      return { status: 200, body: view };
    });
    useFakeServer(backend, [provideRouter([]), SessionContext]);
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  it('reads the answer tolerantly and names the windows', () => {
    const v = normalizeUsageGuard({
      settings: { thresholdPct: 85, extra: 1 },
      pauses: [
        {
          id: 'up_1',
          window: 'seven_day_opus',
          label: 'Weekly · Opus',
          sessions: [
            { messageCount: 0 },
            { id: 's9', held: true, runAt: 5, run: 'Check', messageCount: 2 },
          ],
        },
        {
          id: 'up_2',
          kind: 'manual',
          session: 's5',
          by: 'Mac',
          background: 'stop',
          pausing: { since: 7, step: 'Bash: Run the tests', stepSince: 6, now: true },
          sessions: [],
        },
      ],
    });
    expect(v.settings).toEqual({ ...DEFAULT_GUARD_SETTINGS, thresholdPct: 85 });
    expect(v.pauses[0]).toEqual(expect.objectContaining({ kind: 'limit', background: 'wait' }));
    expect(v.pauses[0].sessions[0]).toEqual(
      expect.objectContaining({ stopped: false, held: false, released: false, doing: [] }),
    );
    expect(v.pauses[0].sessions[0].messageCount).toBeUndefined();
    expect(v.pauses[0].sessions[1]).toEqual(
      expect.objectContaining({ held: true, runAt: 5, run: 'Check', messageCount: 2 }),
    );
    expect(v.pauses[1]).toEqual(
      expect.objectContaining({
        kind: 'manual',
        session: 's5',
        by: 'Mac',
        background: 'stop',
        pausing: {
          since: 7,
          step: 'Bash: Run the tests',
          stepSince: 6,
          nextTool: false,
          now: true,
        },
      }),
    );
    expect(normalizeUsageGuard(null).pauses).toEqual([]);
    expect(windowText('five_hour', '')).toBe('the 5-hour limit');
    expect(windowText('seven_day', '')).toBe('the weekly limit');
    expect(windowText('seven_day_opus', 'Weekly · Opus')).toBe('the weekly Opus limit');
  });

  it("reads a session's pause from its summary, and a pause's entry the same way", () => {
    expect(sessionPaused(session({}))).toBeNull();
    // Not one this build knows (an unknown state, no pause): nothing.
    expect(sessionPaused({ paused: { pause: 'up_1', state: 'frozen' } })).toBeNull();
    expect(sessionPaused({ paused: { state: 'stopped' } })).toBeNull();
    expect(
      sessionPaused({
        paused: {
          pause: 'up_2',
          kind: 'manual',
          state: 'pausing',
          since: 5,
          step: 'Bash: Run the tests',
          stepSince: 4,
          nextTool: false,
          doing: ['x', 3],
          messages: 2,
          background: 'later',
          extra: true,
        },
      }),
    ).toEqual({
      pause: 'up_2',
      kind: 'manual',
      state: 'pausing',
      since: 5,
      step: 'Bash: Run the tests',
      stepSince: 4,
      doing: ['x'],
      messages: 2,
    });
    expect(
      sessionPaused({ paused: { pause: 'up_2', state: 'paused', messages: 0 } })?.messages,
    ).toBeUndefined();
    // The banner's entries read as the summaries say.
    const p = pause();
    expect(pausedOf({ pause: p, session: p.sessions[0] })).toEqual(
      expect.objectContaining({ kind: 'limit', state: 'stopped', resumeAt: p.resumeAt, pct: 91.4 }),
    );
    expect(pausedOf({ pause: p, session: p.sessions[2] }).state).toBe('held');
    expect(pausedOf({ pause: { ...p, hold: true }, session: p.sessions[0] }).resumeAt).toBe(
      undefined,
    );
    // The messages it holds: how many, as the summary says it.
    expect(pausedOf({ pause: p, session: { ...p.sessions[0], messageCount: 2 } }).messages).toBe(2);
    expect(pausedOf({ pause: p, session: p.sessions[0] }).messages).toBeUndefined();
    const m = manual({ sessions: [{ ...manual().sessions[0], stopped: false, doing: [] }] });
    expect(pausedOf({ pause: m, session: m.sessions[0] })).toEqual(
      expect.objectContaining({ kind: 'manual', state: 'paused', by: 'Mac', background: 'wait' }),
    );
    // A preview, field by field.
    const pv = normalizePausePreview({
      session: 's1',
      can: true,
      channel: 'carrier-pigeon',
      moment: 'someday',
      step: { tool: 'Edit', more: 2 },
      agents: [{ label: 'a', since: 1 }, 'x'],
      todos: [1, 3],
      queued: 2,
      confirm: true,
    });
    expect(pv).toEqual(
      expect.objectContaining({
        name: 's1',
        channel: 'none',
        moment: 'now',
        step: { tool: 'Edit', more: 2 },
        agents: [{ label: 'a', since: 1 }],
        workflows: [],
        todos: [1, 3],
        queued: 2,
        confirm: true,
      }),
    );
    // An older server says nothing of them: none.
    expect(normalizePausePreview({}).queued).toBe(0);
  });

  it('loads while watched, refetches on a `usageGuard` frame, and applies its answers', async () => {
    const svc = TestBed.inject(UsageGuardService);
    const release = svc.watch();
    await flush();
    expect(svc.view()?.settings.thresholdPct).toBe(90);
    expect(svc.active()).toEqual([]);

    view = { ...view, pauses: [pause(), manual()] };
    const rt = TestBed.inject(RealtimeService);
    await rt.start();
    backend.last.open();
    backend.last.frame({ t: 'hello', v: 2, me: me(), serverTime: Date.now() });
    await flush();
    backend.last.frame({ t: 'usageGuard' });
    await flush();
    expect(svc.active().map((p) => p.id)).toEqual(['up_0123456789ab', 'up_00000000beef']);
    // The banner's: near a limit only.
    expect(svc.limits().map((p) => p.id)).toEqual(['up_0123456789ab']);

    await svc.setSettings({ thresholdPct: 80 });
    expect(backend.bodyOf('PUT /usage-guard/settings')).toEqual({ thresholdPct: 80 });
    expect(svc.view()?.settings.thresholdPct).toBe(80);
    await svc.hold('up_0123456789ab', true);
    expect(backend.bodyOf('POST /usage-guard/pauses/up_0123456789ab/hold')).toEqual({
      hold: true,
    });
    await svc.resume();
    expect(backend.bodyOf('POST /usage-guard/resume')).toEqual({});
    // Every limit's; the session paused by hand stays paused.
    expect(svc.active().map((p) => p.id)).toEqual(['up_00000000beef']);
    expect(svc.ended().length).toBe(1);
    release();
  });

  it('shows a pause above every page: its limit, when it resumes, and which sessions', async () => {
    view = { ...view, pauses: [pause(), manual()] };
    const fixture = TestBed.createComponent(UsagePauseBannerComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    // The limit's only: a session paused by hand shows on its own card.
    expect(el.querySelectorAll('.ub').length).toBe(1);
    expect(words(el.querySelector('.ub-head'))).toBe('Personal reached 91 % of the 5-hour limit.');
    expect(words(el.querySelector('.ub-when'))).toMatch(/^Resumes at .+ \(in 1h 1[67]m\)\.$/);
    // The sessions it holds, each a link to its page: the stopped one
    // first, then the one whose scheduled run waits; not the one someone
    // sent a message to.
    const chips = [...el.querySelectorAll<HTMLAnchorElement>('.ub-chip')];
    expect(chips.map((c) => words(c.querySelector('.nm')))).toEqual(['auth', 'deploy watch']);
    expect(chips.map((c) => c.getAttribute('href'))).toEqual(['/session/s1', '/session/s3']);
    expect(chips[0].getAttribute('title')).toBe(
      'Stopped: the turn it was working on, agent “tests”.',
    );
    expect(chips[1].classList.contains('held')).toBe(true);
    expect(chips[1].getAttribute('title')).toMatch(
      /^Its scheduled run “Check the deploy” \(.+\) waits\.$/,
    );
    // Two sessions: *Resume all* says so.
    const resume = [...el.querySelectorAll('button')].find((b) =>
      words(b).includes('Resume all'),
    ) as HTMLButtonElement;
    expect(resume.getAttribute('title')).toBe('Resume every session this limit paused');
    resume.click();
    await flush();
    fixture.detectChanges();
    expect(backend.bodyOf('POST /usage-guard/resume')).toEqual({ pause: 'up_0123456789ab' });
    expect(words(el)).toBe('');
  });

  it('names five sessions at most, the rest in Settings', async () => {
    const many = Array.from({ length: 7 }, (_, i) => ({
      id: `m${i}`,
      name: `job ${i}`,
      owned: true,
      stopped: true,
      held: false,
      doing: [],
      released: false,
    }));
    view = { ...view, pauses: [pause({ sessions: many })] };
    const fixture = TestBed.createComponent(UsagePauseBannerComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelectorAll('.ub-chip').length).toBe(5);
    const more = el.querySelector('.ub-more') as HTMLAnchorElement;
    expect(words(more)).toBe('+2 more');
    expect(more.getAttribute('href')).toBe('/settings#usage-limits');
  });

  it('says a held pause waits for you', async () => {
    view = { ...view, pauses: [pause({ hold: true, sessions: [] })] };
    const fixture = TestBed.createComponent(UsagePauseBannerComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(words(el)).toContain('New work waits until you resume it.');
    expect(words(el)).toContain('Resume by itself');
    expect(words(el)).toContain('Resume now');
    expect(el.querySelector('.ub-list')).toBeNull();
  });

  it('marks each paused session in the list from its summary, here and on another computer', () => {
    const card = (s: Partial<SessionSummary>) => {
      const fixture = TestBed.createComponent(SessionCardComponent);
      fixture.componentRef.setInput('session', session(s));
      fixture.detectChanges();
      return fixture.nativeElement as HTMLElement;
    };
    // Its work was stopped: ⏸ Paused until …, an amber edge, why in the title.
    const stopped = card({ id: 's1', name: 'auth', paused: limitPaused() });
    expect(stopped.classList.contains('paused')).toBe(true);
    const chip = stopped.querySelector('.pchip') as HTMLElement;
    expect(words(chip.querySelector('.ptext'))).toMatch(/^Paused until \S+/);
    expect(chip.getAttribute('title')).toMatch(
      /^Mother Claude paused it at 91 % of the 5-hour limit\. It resumes at .+ \(in 1h 1[67]m\)\.$/,
    );
    // Its scheduled run waits.
    const held = card({
      id: 's3',
      name: 'deploy watch',
      paused: limitPaused({ state: 'held', doing: [], run: 'Check the deploy' }),
    });
    expect(held.querySelector('.pchip')?.getAttribute('title')).toMatch(
      /^Its scheduled run waits: Mother Claude paused this account at 91 % of the 5-hour limit\. The run waits until .+ \(in 1h 1[67]m\)\.$/,
    );
    // …but only while its process runs.
    expect(
      card({ id: 's3', live: false, paused: limitPaused({ state: 'held' }) }).querySelector(
        '.pchip',
      ),
    ).toBeNull();
    // Not paused: none.
    expect(card({ id: 's9', name: 'other' }).querySelector('.pchip')).toBeNull();
    // Another computer's says it too (its summary carries it).
    const elsewhere = card({ id: 's1', machine: 'mac', paused: limitPaused() });
    expect(words(elsewhere.querySelector('.pchip .ptext'))).toMatch(/^Paused until /);
    // Paused by hand: *Pausing…* while it waits for its step, then *Paused*.
    const pausing = card({
      id: 's5',
      paused: {
        pause: 'up_00000000beef',
        kind: 'manual',
        state: 'pausing',
        since: Date.now(),
        step: 'Bash: Run the tests',
      },
    });
    expect(words(pausing.querySelector('.pchip .ptext'))).toBe('Pausing…');
    expect(pausing.querySelector('.pchip')?.getAttribute('title')).toBe(
      'Pausing: it stops once its step “Bash: Run the tests” is done.',
    );
    const byHand = card({
      id: 's5',
      paused: {
        pause: 'up_00000000beef',
        kind: 'manual',
        state: 'stopped',
        since: Date.now(),
        by: 'Mac',
      },
    });
    expect(words(byHand.querySelector('.pchip .ptext'))).toBe('Paused');
    expect(byHand.querySelector('.pchip')?.getAttribute('title')).toBe(
      'You paused it (Mac). It waits until you resume it.',
    );
  });

  describe("on the session's page", () => {
    let current: SessionSummary;
    let resumed: number;

    beforeEach(() => {
      resumed = 0;
      backend.routes.set('/sessions/s1/resume', () => {
        resumed += 1;
        return {
          status: 200,
          body: { session: 's1', pauses: [current.paused?.pause], told: true },
        };
      });
    });

    const render = async (s: SessionSummary) => {
      current = s;
      const fixture = TestBed.createComponent(PageHost);
      const ctx = fixture.componentInstance.ctx;
      ctx.id.set(s.id);
      ctx.detail.set(s as SessionDetail);
      fixture.detectChanges();
      await flush();
      fixture.detectChanges();
      const el = fixture.nativeElement as HTMLElement;
      const settle = async () => {
        await flush();
        fixture.detectChanges();
      };
      const button = (name: string) =>
        [...el.querySelectorAll<HTMLButtonElement>('button')].find((b) => words(b) === name);
      return { fixture, ctx, el, settle, button };
    };

    it('resumes this session only: the limit goes on holding the others', async () => {
      const { el, settle, button } = await render(
        session({ paused: limitPaused({ messages: 1 }) }),
      );
      const line = el.querySelector('mc-usage-paused-line') as HTMLElement;
      expect(words(line)).toContain('Mother Claude paused it at 91 % of the 5-hour limit.');
      // What stopped, then the message waiting behind its turn.
      expect(words(line.querySelector('.what'))).toBe(
        'Stopped: the turn it was working on, agent “tests”. A message sent to it waits until it goes on.',
      );
      const resume = button('Resume this session') as HTMLButtonElement;
      expect(resume.getAttribute('title')).toBe(
        'Resume only this session: the account’s other paused sessions stay paused',
      );
      resume.click();
      await settle();
      expect(resumed).toBe(1);
      expect(backend.calls).toContain('POST /sessions/s1/resume');
      // Never the whole pause.
      expect(backend.calls).not.toContain('POST /usage-guard/resume');
    });

    it('says a session it could not reach stays paused with what it held', async () => {
      backend.routes.set('/sessions/s1/resume', () => ({
        status: 200,
        body: {
          session: 's1',
          pauses: [current.paused?.pause],
          told: false,
          error: 'The folder is gone.',
          kept: true,
        },
      }));
      const warn = vi.spyOn(TestBed.inject(NoticeService), 'warn');
      const { settle, button } = await render(session({ paused: limitPaused({ messages: 1 }) }));
      (button('Resume this session') as HTMLButtonElement).click();
      await settle();
      expect(warn).toHaveBeenCalledWith(
        'Couldn’t reach it to resume it: The folder is gone. It stays paused with everything it held; try again once it can be reached.',
      );
      expect(normalizeResumed({ told: false, kept: true }).kept).toBe(true);
      expect(normalizeResumed({ told: true }).kept).toBeUndefined();
    });

    it('waits for the step of a session paused by hand: Pause now, or call it off', async () => {
      const { el, settle, button } = await render(
        session({
          owned: true,
          control: { ...ownedCaps(), channel: 'owned' },
          paused: {
            pause: 'up_00000000beef',
            kind: 'manual',
            state: 'pausing',
            since: Date.now(),
            step: 'Bash: Run the tests',
            stepSince: Date.now() - 65_000,
            background: 'stop',
          },
        }),
      );
      expect(words(el.querySelector('mc-usage-paused-line'))).toMatch(
        /^Pausing: it stops once its step “Bash: Run the tests” is done \(running for 1m 0\ds\)\./,
      );
      let body: unknown;
      backend.routes.set('/sessions/s1/pause', (_m, b) => {
        body = b;
        return { status: 200, body: { paused: { ...current.paused, state: 'stopped' } } };
      });
      button('Pause now')?.click();
      await settle();
      // The step is cut off; its background choice stays.
      expect(body).toEqual({ now: true, background: 'stop', confirmed: true });
      button("Don't pause")?.click();
      await settle();
      expect(resumed).toBe(1);
    });

    it('through the hooks it stops at the next tool call: no Pause now', async () => {
      const { el, button } = await render(
        session({
          paused: {
            pause: 'up_00000000beef',
            kind: 'manual',
            state: 'pausing',
            since: Date.now(),
            nextTool: true,
          },
        }),
      );
      expect(words(el.querySelector('mc-usage-paused-line'))).toContain(
        'Pausing: it stops at its next tool call.',
      );
      expect(button('Pause now')).toBeUndefined();
      expect(button("Don't pause")).toBeDefined();
    });

    it('asks first while work runs, saying what runs and what waits', async () => {
      const { ctx, el, settle, button } = await render(session({ status: 'working' }));
      backend.routes.set('/sessions/s1/pause', (method, b) =>
        method === 'GET'
          ? { status: 200, body: preview() }
          : {
              status: 200,
              body: {
                paused: {
                  pause: 'up_1',
                  kind: 'manual',
                  state: 'pausing',
                  since: 1,
                  ...(b as object),
                },
              },
            },
      );
      await ctx.pause();
      await settle();
      // No pause yet: the sheet asks.
      expect(backend.calls).not.toContain('POST /sessions/s1/pause');
      const sheet = el.querySelector('mc-pause-sheet') as HTMLElement;
      expect(words(sheet)).toContain(
        'It is in the middle of a step. Mother Claude waits until the step is done, then pauses it, so nothing is cut off halfway.',
      );
      expect(words(sheet.querySelector('.step .sl'))).toBe('Bash Run the tests');
      expect(words(sheet.querySelector('.step .muted'))).toMatch(/^running for 1m 0\ds$/);
      const work = [...sheet.querySelectorAll('.work li')];
      expect(work.map((li) => words(li.querySelector('.wl')))).toEqual([
        'Review the API',
        'npm run dev',
      ]);
      expect(words(work[0].querySelector('.muted'))).toMatch(/^for (1m 59s|2m 0\ds)$/);
      expect(work[1].querySelector('.muted')).toBeNull();
      expect(words(sheet)).toContain('Background commands keep running');
      expect(words(sheet)).toContain('Its 2 scheduled prompts wait until you resume it.');
      expect(words(sheet.querySelector('[data-test="queued"]'))).toBe(
        'The message waiting behind its turn is held, and goes to it when it goes on.',
      );
      expect(words(sheet)).toContain('Nothing is lost');
      // Its background agents: they finish, unless asked to stop too.
      const stop = sheet.querySelector<HTMLInputElement>('input[value="stop"]') as HTMLInputElement;
      stop.click();
      await settle();
      button('Pause after this step')?.click();
      await settle();
      expect(backend.bodyOf('POST /sessions/s1/pause')).toEqual({
        now: false,
        background: 'stop',
        confirmed: true,
      });
      expect(ctx.pauseAsk()).toBeNull();
    });

    it('pauses at once when nothing important runs; asks when the server says work started', async () => {
      const { ctx, el, settle } = await render(session({ status: 'idle' }));
      let posts = 0;
      backend.routes.set('/sessions/s1/pause', (method) => {
        if (method === 'GET') {
          return {
            status: 200,
            body: preview({
              working: false,
              step: undefined,
              agents: [],
              shells: [],
              confirm: false,
              moment: 'now',
            }),
          };
        }
        posts += 1;
        // Work started between the look and the pause: the server asks.
        return posts === 1
          ? {
              status: 200,
              body: { paused: { pause: 'up_1', kind: 'manual', state: 'paused', since: 1 } },
            }
          : {
              status: 409,
              body: {
                error: {
                  code: 'confirm_pause',
                  message: 'Work runs in this session: confirm to pause it.',
                  preview: preview({ moment: 'now', step: undefined, waiting: true }),
                },
              },
            };
      });
      await ctx.pause();
      await settle();
      expect(backend.bodyOf('POST /sessions/s1/pause')).toEqual({ confirmed: false });
      expect(ctx.pauseAsk()).toBeNull();
      await ctx.pause();
      await settle();
      expect(ctx.pauseAsk()?.waiting).toBe(true);
      expect(words(el.querySelector('mc-pause-sheet'))).toContain(
        'It waits for an answer (a permission or a question).',
      );
    });

    it("says why it can't be paused, and pauses nothing", async () => {
      const { ctx, settle } = await render(session({ live: false }));
      backend.routes.set('/sessions/s1/pause', () => ({
        status: 200,
        body: preview({ can: false, why: "It isn't running: there is nothing to pause." }),
      }));
      await ctx.pause();
      await settle();
      expect(ctx.pauseAsk()).toBeNull();
      expect(backend.calls).not.toContain('POST /sessions/s1/pause');
    });
  });

  it('sets the threshold and the switches in Settings, and lists the pauses', async () => {
    view = {
      ...view,
      pauses: [
        pause({
          sessions: [
            ...pause().sessions,
            {
              id: 's4',
              name: 'billing',
              owned: true,
              stopped: true,
              held: false,
              doing: [],
              released: false,
              resumedAt: Date.now(),
            },
          ],
        }),
        manual(),
        pause({
          id: 'up_ffffffffffff',
          ended: 'resumed',
          endedAt: Date.now(),
          sessions: [
            {
              id: 's3',
              name: 'api',
              owned: true,
              stopped: true,
              held: false,
              doing: [],
              released: false,
              resumeError: 'It ended.',
            },
          ],
        }),
      ],
    };
    const fixture = TestBed.createComponent(UsageGuardSettingComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const input = el.querySelector('#usage-threshold') as HTMLInputElement;
    expect(input.value).toBe('90');
    input.value = '85';
    input.dispatchEvent(new Event('change'));
    await flush();
    expect(backend.bodyOf('PUT /usage-guard/settings')).toEqual({ thresholdPct: 85 });
    // Out of range: put back, nothing sent.
    const calls = backend.calls.length;
    input.value = '120';
    input.dispatchEvent(new Event('change'));
    await flush();
    expect(backend.calls.length).toBe(calls);
    fixture.detectChanges();
    expect(input.value).toBe('85');

    const switches = [...el.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    expect(switches.length).toBe(3);
    switches[1].click();
    await flush();
    expect(backend.bodyOf('PUT /usage-guard/settings')).toEqual({ autoResume: false });

    fixture.detectChanges();
    expect(words(el)).toContain('Personal: 91 % of the 5-hour limit');
    // Each session a link, with how the pause holds it: stopped first, then
    // the held run, then the ones someone went on with.
    const limit = el.querySelectorAll('.pause:not(.ended)')[0];
    const rows = [...limit.querySelectorAll('.sessions li')].map((r) => words(r));
    expect(rows[0]).toBe('auth · Stopped: the turn it was working on, agent “tests”.');
    expect(rows[1]).toMatch(/^deploy watch · Its scheduled run “Check the deploy” \(.+\) waits\.$/);
    expect(rows.slice(2)).toEqual([
      'docs · you sent it a message: left alone',
      'billing · resumed by hand',
    ]);
    expect(el.querySelector('.sessions a')?.getAttribute('href')).toBe('/session/s1');
    // A session paused by hand: its line, Resume, no Don't resume or Dismiss.
    const byHand = el.querySelector('.pause.manual') as HTMLElement;
    expect(words(byHand.querySelector('.what'))).toBe('release: paused by hand (Mac)');
    expect(words(byHand)).toContain('release · Stopped: the turn it was working on.');
    expect([...byHand.querySelectorAll('button')].map((b) => words(b))).toEqual(['Resume now']);
    expect(words(el)).toContain('Resumed after the reset, at');
    expect(words(el)).toContain('api: It ended.');
  });

  it('keeps a session no resume reached paused, and asks before a Dismiss drops what it holds', async () => {
    // What its summary says, and how the page words it.
    const kept = sessionPaused({
      paused: {
        pause: 'up_00000000cafe',
        kind: 'manual',
        state: 'stopped',
        since: 5,
        kept: true,
        error: 'No session abc',
        doing: ['the turn it was working on'],
        messages: 1,
      },
    });
    expect(kept).toEqual(expect.objectContaining({ kept: true, error: 'No session abc' }));
    expect(pausedDetail(kept!, Date.now())).toBe(
      'Mother Claude couldn’t reach it to resume it: No session abc. It waits until you resume it.',
    );
    expect(pausedWhat(kept!, Date.now())).toBe(
      'Stopped: the turn it was working on. A message sent to it waits until it goes on.',
    );
    // A pause that holds it again after its resume reached nothing says why.
    expect(pausedDetail(limitPaused({ error: 'The folder is gone.' }), Date.now())).toContain(
      'Its last resume couldn’t reach it: The folder is gone.',
    );
    // An older server says nothing of it.
    expect(sessionPaused({ paused: { pause: 'up_1', state: 'paused' } })?.kept).toBeUndefined();

    const keptPause = manual({
      id: 'up_00000000cafe',
      by: undefined,
      kept: true,
      sessions: [{ ...manual().sessions[0], messageCount: 2, resumeError: 'No session abc' }],
    });
    expect(normalizeUsageGuard({ pauses: [{ ...keptPause }] }).pauses[0].kept).toBe(true);
    expect(pausedOf({ pause: keptPause, session: keptPause.sessions[0] })).toEqual(
      expect.objectContaining({ kind: 'manual', kept: true, error: 'No session abc', messages: 2 }),
    );
    expect(pausedOf({ pause: keptPause, session: keptPause.sessions[0] }).background).toBe(
      undefined,
    );

    view = { ...view, pauses: [keptPause] };
    backend.routes.set('/usage-guard/pauses/up_00000000cafe', (_m, _b, url) => {
      if (url?.searchParams.get('drop') !== 'true') {
        return {
          status: 409,
          body: {
            error: {
              code: 'confirm_drop',
              message: 'Mother Claude can’t reach this session…',
              messages: 2,
            },
          },
        };
      }
      view = { ...view, pauses: [{ ...keptPause, ended: 'dismissed', endedAt: Date.now() }] };
      return { status: 200, body: view };
    });
    const fixture = TestBed.createComponent(UsageGuardSettingComponent);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const row = el.querySelector('.pause.manual') as HTMLElement;
    expect(words(row.querySelector('.what'))).toBe(
      'release: kept paused, Mother Claude couldn’t reach it',
    );
    expect(words(row)).toContain('release: No session abc');
    const buttons = () => [...row.querySelectorAll('button')];
    expect(buttons().map((b) => words(b))).toEqual(['Resume now', 'Dismiss pause']);

    // Nothing reaches it: asked first, nothing dropped yet.
    buttons()[1].click();
    await flush();
    fixture.detectChanges();
    expect(backend.urls.at(-2)).toBe('/usage-guard/pauses/up_00000000cafe');
    const ask = row.querySelector('.drop') as HTMLElement;
    expect(words(ask)).toContain(
      'Mother Claude can’t reach this session to hand it the 2 messages the pause holds.',
    );
    // Keep it: the question goes, the pause stays.
    [...ask.querySelectorAll('button')].find((b) => words(b) === 'Keep it paused')!.click();
    fixture.detectChanges();
    expect(row.querySelector('.drop')).toBeNull();

    buttons()[1].click();
    await flush();
    fixture.detectChanges();
    const again = row.querySelector('.drop') as HTMLElement;
    [...again.querySelectorAll('button')].find((b) => words(b) === 'Drop and dismiss')!.click();
    await flush();
    fixture.detectChanges();
    expect(backend.urls).toContain('/usage-guard/pauses/up_00000000cafe?drop=true');
    expect(el.querySelector('.drop')).toBeNull();
    expect(el.querySelector('.pause:not(.ended)')).toBeNull();
  });
});
