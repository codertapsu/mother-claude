import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { hostOsSignal } from '../core/i18n/i18n';
import { ListDetailService } from '../core/list-detail';
import { FakeBackend, flush, useFakeServer } from '../core/mock/fake-server.testing';
import { ownedCaps } from '../core/mock/fixtures';
import { setActiveMock } from '../core/mock/mock-api';
import { SessionSummary } from '../core/models';
import type { MachineTag } from '../core/remote-sessions.service';
import { ViewportService } from '../core/viewport.service';
import { SessionCardComponent } from './session-card.component';

const base = (over: Partial<SessionSummary>): SessionSummary => ({
  id: 's1',
  name: 'auth',
  projectName: 'api',
  cwd: '/Users/me/dev/api',
  surface: 'vscode',
  owned: false,
  live: true,
  status: 'idle',
  activity: { kind: 'idle', label: 'Idle' },
  model: { id: 'claude-opus-5-5', label: 'Opus 5.5' },
  usage: { input: 1_000, output: 41_000, cacheRead: 0, cacheWrite: 0 },
  messageCount: 3,
  agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
  queued: 0,
  pending: [],
  control: { ...ownedCaps(), channel: 'hooks' },
  ...over,
});

describe('SessionCardComponent chips', () => {
  beforeEach(() => useFakeServer(new FakeBackend(), [provideRouter([])]));
  afterEach(() => setActiveMock(null));

  const chips = (s: SessionSummary) => {
    const fixture = TestBed.createComponent(SessionCardComponent);
    fixture.componentRef.setInput('session', s);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    return [...el.querySelectorAll('.chips mc-chip')].map((c) => ({
      text: (c.textContent ?? '').replace(/\s+/g, ' ').trim(),
      title: c.getAttribute('title') ?? '',
      tone: c.getAttribute('data-tone') ?? '',
    }));
  };

  it('shows effort, ultracode, thinking and fast after the model', () => {
    const list = chips(
      base({
        effort: 'xhigh',
        effortSource: 'observed',
        ultracode: 'on',
        ultracodeSource: 'transcript',
        ultracodeAt: Date.now() - 5 * 60_000,
        usage: { input: 1_000, output: 41_000, cacheRead: 0, cacheWrite: 0, thinking: 9_800 },
        fast: true,
      }),
    );
    const texts = list.map((c) => c.text);
    expect(texts.slice(0, 5)).toEqual([
      'Opus 5.5',
      'Effort X-high',
      'Ultracode',
      'Thinking 24%',
      'Fast',
    ]);
    const effort = list[1];
    expect(effort.title).toBe('Effort: Extra high (as sent with the latest request)');
    const ultra = list[2];
    expect(ultra.tone).toBe('accent');
    expect(ultra.title).toBe('Ultracode: On (as of the last message, 5m ago)');
    expect(list[3].title).toContain('9.8k tokens, 24% of the output');
  });

  it('says when its next scheduled prompt sends, or that one waits', () => {
    const chip = (s: SessionSummary) => {
      const fixture = TestBed.createComponent(SessionCardComponent);
      fixture.componentRef.setInput('session', s);
      fixture.detectChanges();
      const c = (fixture.nativeElement as HTMLElement).querySelector('.chips mc-chip.schip');
      return c
        ? {
            shown: (c.querySelector('.stext')?.textContent ?? '').trim(),
            title: c.getAttribute('title') ?? '',
            tone: c.getAttribute('data-tone') ?? '',
          }
        : null;
    };
    expect(chip(base({}))).toBeNull();
    const next = chip(base({ scheduled: { count: 1, nextAt: Date.now() + 2 * 3_600_000 } }))!;
    expect(next.shown).toBe('Prompt in 2 h');
    expect(next.title).toMatch(/^Scheduled prompt: it sends /);
    expect(next.tone).toBe('accent');
    const waits = chip(base({ scheduled: { count: 1, nextAt: Date.now(), waiting: true } }))!;
    expect(waits.shown).toBe('Prompt waiting');
    expect(waits.tone).toBe('amber');
    expect(chip(base({ scheduled: { count: 0, paused: 1 } }))!.shown).toBe('Prompt paused');
  });

  it('says thinking is off; ultracode that is not running gets no chip', () => {
    const texts = chips(
      base({
        thinking: { mode: 'off', source: 'control' },
        ultracode: 'unavailable',
        ultracodeSource: 'applied',
      }),
    ).map((c) => c.text);
    expect(texts).toEqual(['Opus 5.5', 'Thinking off']);
  });

  it('adds nothing for values that are unknown, off or unused', () => {
    const texts = chips(
      base({ ultracode: 'off', thinking: { mode: 'adaptive', source: 'default' } }),
    ).map((c) => c.text);
    expect(texts).toEqual(['Opus 5.5']);
  });

  it('says fast mode may be switched on, not only seen, on an owned session', () => {
    const owned = chips(base({ owned: true, fast: true, control: ownedCaps() }));
    expect(owned.find((c) => c.text === 'Fast')?.title).toBe(
      'Fast mode: switched on, or the latest request ran in it',
    );
    const foreign = chips(base({ fast: true }));
    expect(foreign.find((c) => c.text === 'Fast')?.title).toBe(
      'Fast mode: the latest request ran in fast mode',
    );
  });

  it('shows the thinking used instead of a launch "off" the session has outgrown', () => {
    const now = Date.now();
    const off = {
      thinking: { mode: 'off' as const, source: 'launch' as const },
      startedAt: now - 30 * 60_000,
      usage: { input: 1_000, output: 41_000, cacheRead: 0, cacheWrite: 0, thinking: 9_800 },
    };
    const since = chips(base({ ...off, lastThinkingAt: now - 60_000 }));
    expect(since.map((c) => c.text)).toContain('Thinking 24%');
    expect(since.find((c) => c.text === 'Thinking 24%')?.title).toContain(
      'Off (at launch), but used since',
    );
    // Thinking from an earlier run of a resumed session says nothing.
    const earlier = chips(base({ ...off, lastThinkingAt: now - 60 * 60_000 }));
    expect(earlier.map((c) => c.text)).toContain('Thinking off');
  });

  it('names the Claude account only when the session carries one', () => {
    const render = (s: SessionSummary) => {
      const fixture = TestBed.createComponent(SessionCardComponent);
      fixture.componentRef.setInput('session', s);
      fixture.detectChanges();
      return fixture.nativeElement as HTMLElement;
    };
    // Only the Default exists: no account anywhere on the card.
    expect(render(base({})).querySelector('mc-account-chip')).toBeNull();
    const el = render(
      base({
        account: { id: 'acc_9b02d3e6c1f8', name: 'Marcus (Pro)', color: '#f59e0b', kind: 'token' },
      }),
    );
    const chip = el.querySelector('.chips mc-account-chip') as HTMLElement;
    expect((chip.textContent ?? '').replace(/\s+/g, ' ').trim()).toBe('Account Marcus (Pro)');
    expect(chip.getAttribute('title')).toBe('Claude account: Marcus (Pro) (token)');
    expect((chip.querySelector('.dot') as HTMLElement).style.background).toContain('245, 158, 11');
    // The setting chips are unchanged by it.
    expect(
      chips(
        base({ account: { id: 'default', name: 'Default', color: '#8b5cf6', kind: 'directory' } }),
      ).map((c) => c.text),
    ).toEqual(['Opus 5.5']);
  });

  it('packs the setting chips on the smallest screens', () => {
    TestBed.inject(ViewportService).narrow.set(true);
    const list = chips(
      base({
        effort: 'max',
        effortSource: 'observed',
        ultracode: 'on',
        ultracodeSource: 'transcript',
        ultracodeAt: Date.now() - 40 * 60_000,
        usage: { input: 1_000, output: 21_000, cacheRead: 0, cacheWrite: 0, thinking: 5_100 },
        fast: true,
      }),
    );
    // Screen readers still hear the words; the screen shows "Max · Ultracode · Fast" and "24%".
    expect(list.map((c) => c.text)).toEqual([
      'Opus 5.5',
      'Effort Max · Ultracode · Fast',
      'Thinking 24%',
    ]);
    const packed = list[1];
    expect(packed.title).toBe(
      'Effort: Max (as sent with the latest request) · Ultracode: On (as of the last message, 40m ago) · Fast mode: the latest request ran in fast mode',
    );
    expect(list[2].title).toContain('5.1k tokens, 24% of the output');
    // A single setting keeps its own look.
    const alone = chips(base({ ultracode: 'on', ultracodeSource: 'applied' }));
    expect(alone[1]).toEqual(expect.objectContaining({ text: 'Ultracode', tone: 'accent' }));
    expect(chips(base({})).map((c) => c.text)).toEqual(['Opus 5.5']);
  });
});

describe('SessionCardComponent beside an open session (docs/UI-REDESIGN.md §9)', () => {
  beforeEach(() => useFakeServer(new FakeBackend(), [provideRouter([])]));
  afterEach(() => setActiveMock(null));

  const render = (s: SessionSummary) => {
    const fixture = TestBed.createComponent(SessionCardComponent);
    fixture.componentRef.setInput('session', s);
    fixture.detectChanges();
    return fixture;
  };

  it('marks the card of the session open beside the list, and only on a wide screen', () => {
    const ld = TestBed.inject(ListDetailService);
    ld.showDetail({ id: 's1', machine: null, agent: null }, false);
    const fixture = render(base({}));
    const el = fixture.nativeElement as HTMLElement;
    const name = el.querySelector('a.name')!;
    // The link the list's keys go to.
    expect(name.hasAttribute('data-nav-open')).toBe(true);
    expect(el.classList).not.toContain('current');
    ld.wide.set(true);
    fixture.detectChanges();
    expect(el.classList).toContain('current');
    expect(el.hasAttribute('data-nav-current')).toBe(true);
    expect(name.getAttribute('aria-current')).toBe('page');
    // The same id on another computer is another session.
    ld.showDetail({ id: 's1', machine: 'm1', agent: null }, false);
    fixture.detectChanges();
    expect(el.classList).not.toContain('current');
    expect(name.getAttribute('aria-current')).toBeNull();
  });
});

@Component({ template: '' })
class BlankComponent {}

describe('SessionCardComponent stopped by a restart', () => {
  let backend: FakeBackend;
  beforeEach(() => {
    backend = new FakeBackend();
    useFakeServer(backend, [provideRouter([{ path: 'session/:id', component: BlankComponent }])]);
    hostOsSignal.set('macos');
  });
  afterEach(() => {
    hostOsSignal.set(undefined);
    setActiveMock(null);
  });

  const stopped = (over: Partial<SessionSummary> = {}) =>
    base({
      live: false,
      status: 'ended',
      activity: { kind: 'ended', label: 'Ended' },
      control: { ...ownedCaps(), channel: 'none', continueOwned: true },
      restart: {
        at: Date.now() - 3_600_000,
        cause: 'computer',
        model: 'claude-opus-5-5',
        effort: 'high',
        permissionMode: 'acceptEdits',
      },
      ...over,
    });
  const render = (s: SessionSummary, machine: MachineTag | null = null) => {
    const fixture = TestBed.createComponent(SessionCardComponent);
    fixture.componentRef.setInput('session', s);
    fixture.componentRef.setInput('machine', machine);
    fixture.detectChanges();
    return fixture;
  };
  const text = (el: Element | null) => (el?.textContent ?? '').replace(/\s+/g, ' ').trim();
  const buttons = (el: HTMLElement) =>
    [...el.querySelectorAll<HTMLButtonElement>('.restart button')].map((b) => text(b));

  it('says what stopped it, and continues it as it ran', async () => {
    backend.routes.set('/sessions/s1/continue', () => ({ status: 201, body: { id: 's1' } }));
    const fixture = render(stopped());
    const el = fixture.nativeElement as HTMLElement;
    expect(el.classList).toContain('restarted');
    expect(text(el.querySelector('.restart .rtext'))).toBe('Stopped when your Mac restarted');
    expect(buttons(el)).toEqual(['Continue', 'Dismiss']);
    el.querySelector<HTMLButtonElement>('.restart button.primary')!.click();
    await flush();
    expect(backend.bodyOf('POST /sessions/s1/continue')).toEqual({
      model: 'claude-opus-5-5',
      effort: 'high',
      permissionMode: 'acceptEdits',
    });
    expect(TestBed.inject(Router).url).toBe('/session/s1');
  });

  it('dismisses it', async () => {
    backend.routes.set('/sessions/s1/restart', () => ({ status: 200, body: { dismissed: true } }));
    const el = render(stopped()).nativeElement as HTMLElement;
    const dismiss = el.querySelector<HTMLButtonElement>('.restart button.ghost')!;
    expect(dismiss.getAttribute('aria-label')).toBe('Dismiss auth from this list');
    dismiss.click();
    await flush();
    expect(backend.calls).toEqual(['DELETE /sessions/s1/restart']);
  });

  it('offers only Dismiss for one that cannot go on from here', () => {
    const el = render(
      stopped({ control: { ...ownedCaps(), channel: 'none', continueOwned: false } }),
    ).nativeElement as HTMLElement;
    expect(buttons(el)).toEqual(['Dismiss']);
    const moved = render(
      stopped({ livesOn: { machine: 'm2', name: 'studio-pc', since: Date.now(), epoch: 2 } }),
    ).nativeElement as HTMLElement;
    expect(buttons(moved)).toEqual(['Dismiss']);
  });

  it('names another computer, and waits while it is offline', () => {
    const there = { id: 'm1', name: 'studio-pc', online: true, since: null };
    const el = render(stopped({ restart: { at: Date.now(), cause: 'app' } }), there)
      .nativeElement as HTMLElement;
    expect(text(el.querySelector('.restart .rtext'))).toBe(
      'Stopped when Mother Claude on studio-pc closed',
    );
    expect(buttons(el)).toEqual(['Continue', 'Dismiss']);
    const away = render(stopped(), { ...there, online: false, since: Date.now() - 60_000 })
      .nativeElement as HTMLElement;
    expect(text(away.querySelector('.restart .rtext'))).toBe('Stopped when studio-pc restarted');
    expect(buttons(away)).toEqual([]);
  });

  it('says nothing once it runs again', () => {
    const el = render(stopped({ live: true, status: 'idle' })).nativeElement as HTMLElement;
    expect(el.querySelector('.restart')).toBeNull();
    expect(el.classList).not.toContain('restarted');
    expect((render(base({})).nativeElement as HTMLElement).querySelector('.restart')).toBeNull();
  });
});
