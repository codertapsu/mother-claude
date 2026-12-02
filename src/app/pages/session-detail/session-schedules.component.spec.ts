import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { ownedCaps } from '../../core/mock/fixtures';
import { setActiveMock } from '../../core/mock/mock-api';
import { SessionSummary } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { ScheduledPrompt, timeOfDay } from '../../core/schedules';
import { SessionContext } from './session-context';
import { SessionSchedulesComponent } from './session-schedules.component';

const M = 60_000;
const H = 60 * M;

const session = (over: Partial<SessionSummary> = {}): SessionSummary => ({
  id: 's1',
  name: 's1',
  title: 'Docs writer',
  projectName: 'api',
  cwd: '/Users/me/dev/api',
  surface: 'terminal',
  owned: true,
  live: true,
  status: 'idle',
  activity: { kind: 'idle', label: 'Idle' },
  usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
  messageCount: 1,
  agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
  queued: 0,
  pending: [],
  control: { ...ownedCaps(), channel: 'owned' },
  lastActivityAt: Date.now(),
  ...over,
});

const scheduled = (over: Partial<ScheduledPrompt> = {}): ScheduledPrompt => ({
  id: 'sch_000000000001',
  session: 's1',
  prompt: 'Run the whole test suite again',
  repeat: { kind: 'once', at: Date.now() + 2 * H },
  enabled: true,
  createdAt: Date.now() - H,
  createdBy: 'Mother Claude',
  nextAt: Date.now() + 2 * H,
  runs: 0,
  ...over,
});

/** A session's scheduled prompts: the chip in its header row, the sheet
 * with the list and the form, and the composer's *Schedule…*. */
describe('SessionSchedulesComponent', () => {
  let backend: FakeBackend;
  let list: ScheduledPrompt[];

  beforeEach(() => {
    backend = new FakeBackend();
    list = [
      scheduled(),
      scheduled({
        id: 'sch_000000000002',
        prompt: 'Summarize what changed since yesterday',
        repeat: { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' },
        nextAt: Date.now() + 20 * H,
        last: { at: Date.now() - 4 * H, due: Date.now() - 4 * H, outcome: 'missed' },
        runs: 3,
      }),
    ];
    backend.routes.set('/sessions/s1/schedules', (method, body) => {
      if (method === 'POST') {
        const b = body as { prompt: string; repeat: ScheduledPrompt['repeat'] };
        const s = scheduled({
          id: 'sch_000000000009',
          prompt: b.prompt,
          repeat: b.repeat,
          nextAt: b.repeat.kind === 'once' ? b.repeat.at : Date.now() + H,
        });
        list = [...list, s];
        return { status: 201, body: s };
      }
      return { status: 200, body: { schedules: list, zone: null } };
    });
    backend.routes.set('/sessions/s1/schedules/sch_000000000001', (method, body) => {
      if (method === 'DELETE') {
        list = list.filter((s) => s.id !== 'sch_000000000001');
        return { status: 200, body: { schedules: list, zone: null } };
      }
      const s = { ...list[0], ...(body as object) };
      list = [s, ...list.slice(1)];
      return { status: 200, body: s };
    });
    backend.routes.set('/sessions/s1/schedules/preview', () => ({
      status: 200,
      body: { next: [Date.now() + H, Date.now() + 25 * H], zone: null },
    }));
    backend.routes.set('/sessions/s1/schedules/sch_000000000001/run', () => ({
      status: 200,
      body: { ...list[0], nextAt: undefined, runs: 1, last: { at: 1, due: 1, outcome: 'sent' } },
    }));
    useFakeServer(backend, [provideRouter([]), SessionContext]);
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async (s: SessionSummary) => {
    const fixture = TestBed.createComponent(SessionSchedulesComponent);
    fixture.componentRef.setInput('session', s);
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const settle = async (ms = 0) => {
      if (ms) await new Promise((r) => setTimeout(r, ms));
      for (let i = 0; i < 3; i++) {
        await flush();
        fixture.detectChanges();
      }
    };
    const dialog = () => el.querySelector<HTMLDialogElement>('dialog')!;
    const button = (label: string, within: Element = dialog()) =>
      [...within.querySelectorAll<HTMLButtonElement>('button')].find((b) => text(b) === label);
    return { fixture, el, settle, dialog, button };
  };

  it('shows nothing until one keeps a time', async () => {
    const { el } = await render(session());
    expect(el.querySelector('[data-chip=schedules]')).toBeNull();
    expect(backend.calls.some((c) => c.includes('/schedules'))).toBe(false);
  });

  it('says when the next one sends, and lists them with what they can do', async () => {
    const { el, settle, dialog, button } = await render(
      session({ scheduled: { count: 2, nextAt: Date.now() + 2 * H } }),
    );
    const chip = el.querySelector<HTMLButtonElement>('[data-chip=schedules]')!;
    expect(text(chip)).toBe('2 prompts · next in 2 h');
    expect(chip.getAttribute('title')).toMatch(/^2 scheduled prompts: the next sends /);
    chip.click();
    await settle();
    expect(backend.calls).toContain('GET /sessions/s1/schedules');
    expect(dialog().open).toBe(true);
    const items = [...dialog().querySelectorAll('li.item')];
    expect(items.length).toBe(2);
    expect(text(items[0].querySelector('.prompt'))).toBe('Run the whole test suite again');
    expect(text(items[0].querySelector('.repeat'))).toBe('Once');
    expect(text(items[0].querySelector('.state'))).toMatch(
      /^Next today .+ \(in 2 h\)$|^Next tomorrow/,
    );
    expect(text(items[1].querySelector('.repeat'))).toBe(`Weekdays at ${timeOfDay('09:00')}`);
    expect(text(items[1].querySelector('.last'))).toMatch(
      /^Missed: Mother Claude wasn’t running then · /,
    );
    expect(items[1].querySelector('.last')!.classList.contains('bad')).toBe(true);
    expect([...items[0].querySelectorAll('button')].map((b) => text(b))).toEqual([
      'Edit',
      'Pause',
      'Send now',
      'Remove…',
    ]);

    // Pause.
    button('Pause', items[0])!.click();
    await settle();
    expect(backend.bodyOf('PATCH /sessions/s1/schedules/sch_000000000001')).toEqual({
      enabled: false,
    });
    expect(text(dialog().querySelector('li.item .state'))).toBe('Paused');
    expect(button('Resume', dialog().querySelector('li.item')!)).toBeTruthy();

    // Send now.
    button('Send now', dialog().querySelector('li.item')!)!.click();
    await settle();
    expect(backend.calls).toContain('POST /sessions/s1/schedules/sch_000000000001/run');

    // Remove asks first.
    button('Remove…', dialog().querySelector('li.item')!)!.click();
    await settle();
    expect(text(dialog().querySelector('li.item .acts'))).toContain(
      'Remove this scheduled prompt?',
    );
    button('Remove', dialog().querySelector('li.item')!)!.click();
    await settle();
    expect(backend.calls).toContain('DELETE /sessions/s1/schedules/sch_000000000001');
    expect(dialog().querySelectorAll('li.item').length).toBe(1);
  });

  it('says that one waits, or that they are paused', async () => {
    let { el } = await render(
      session({ scheduled: { count: 1, nextAt: Date.now(), waiting: true } }),
    );
    let chip = el.querySelector<HTMLButtonElement>('[data-chip=schedules]')!;
    expect(text(chip)).toBe('Prompt waiting');
    expect(chip.classList.contains('warn')).toBe(true);
    ({ el } = await render(session({ scheduled: { count: 0, paused: 2 } })));
    chip = el.querySelector<HTMLButtonElement>('[data-chip=schedules]')!;
    expect(text(chip)).toBe('2 prompts paused');
    expect(chip.classList.contains('off')).toBe(true);
  });

  it('opens on the form from the composer, and lets its draft go once kept', async () => {
    const ctx = TestBed.inject(SessionContext);
    const { settle, dialog, button } = await render(session());
    ctx.scheduling.set({ prompt: 'Check the deploy', at: Date.now() });
    await settle();
    expect(dialog().open).toBe(true);
    expect(text(dialog().querySelector('.title'))).toBe('Schedule a prompt');
    expect(dialog().querySelector<HTMLTextAreaElement>('textarea')!.value).toBe('Check the deploy');
    button('In 2 hours')!.click();
    await settle();
    button('Schedule prompt')!.click();
    await settle();
    const sent = backend.bodyOf('POST /sessions/s1/schedules') as {
      prompt: string;
      repeat: { kind: string; at: number };
    };
    expect(sent.prompt).toBe('Check the deploy');
    expect(sent.repeat.kind).toBe('once');
    expect(Math.abs(sent.repeat.at - (Date.now() + 2 * H))).toBeLessThan(5000);
    // Kept: the sheet closes and the composer's draft goes.
    expect(dialog().open).toBe(false);
    expect(ctx.scheduled()?.prompt).toBe('Check the deploy');
  });

  it('goes back to the list after a new one from it, and Cancel leaves the composer’s draft', async () => {
    const ctx = TestBed.inject(SessionContext);
    const { el, settle, dialog, button } = await render(
      session({ scheduled: { count: 2, nextAt: Date.now() + 2 * H } }),
    );
    el.querySelector<HTMLButtonElement>('[data-chip=schedules]')!.click();
    await settle();
    button('New schedule')!.click();
    await settle();
    const ta = dialog().querySelector<HTMLTextAreaElement>('textarea')!;
    expect(ta.value).toBe('');
    ta.value = 'Daily notes';
    ta.dispatchEvent(new Event('input'));
    button('Every day')!.click();
    await settle();
    await settle(350);
    button('Schedule prompt')!.click();
    await settle();
    expect(backend.bodyOf('POST /sessions/s1/schedules')).toEqual({
      prompt: 'Daily notes',
      repeat: { kind: 'daily', time: '09:00' },
    });
    // Back to the list, with it; nothing for the composer.
    expect(dialog().open).toBe(true);
    expect(dialog().querySelectorAll('li.item').length).toBe(3);
    expect(ctx.scheduled()).toBeNull();

    // From the composer, Cancel closes the sheet and keeps nothing.
    ctx.scheduling.set({ prompt: 'Later', at: Date.now() + 1 });
    await settle();
    button('Cancel')!.click();
    await settle();
    expect(dialog().open).toBe(false);
    expect(ctx.scheduled()).toBeNull();
  });
});
