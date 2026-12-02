import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { FakeBackend, flush, useFakeServer } from '../../core/mock/fake-server.testing';
import { setActiveMock } from '../../core/mock/mock-api';
import { RealtimeService } from '../../core/realtime.service';
import { Repeat } from '../../core/schedules';
import { ScheduleDraft, ScheduleFormComponent } from './schedule-form.component';

const M = 60_000;
const H = 60 * M;

/** The scheduler's form: the prompt, when, and what that means. */
describe('ScheduleFormComponent', () => {
  let backend: FakeBackend;
  let preview: { status: number; body: unknown };

  beforeEach(() => {
    backend = new FakeBackend();
    preview = {
      status: 200,
      body: {
        next: [Date.now() + H, Date.now() + 25 * H, Date.now() + 49 * H],
        zone: { offsetMinutes: -new Date().getTimezoneOffset() },
      },
    };
    backend.routes.set('/sessions/s1/schedules/preview', () => preview);
    useFakeServer(backend, [provideRouter([])]);
  });

  afterEach(() => {
    TestBed.inject(RealtimeService).stop();
    setActiveMock(null);
  });

  const text = (el: Element | null | undefined) =>
    (el?.textContent ?? '').replace(/\s+/g, ' ').trim();

  const render = async (draft: ScheduleDraft = { prompt: '' }, editing = false) => {
    const fixture = TestBed.createComponent(ScheduleFormComponent);
    fixture.componentRef.setInput('session', 's1');
    fixture.componentRef.setInput('draft', draft);
    fixture.componentRef.setInput('editing', editing);
    const saved: { prompt: string; repeat: Repeat }[] = [];
    fixture.componentInstance.save.subscribe((v) => saved.push(v));
    fixture.detectChanges();
    await flush();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const settle = async (ms = 0) => {
      if (ms) await new Promise((r) => setTimeout(r, ms));
      await flush();
      fixture.detectChanges();
    };
    const button = (label: string) =>
      [...el.querySelectorAll<HTMLButtonElement>('button')].find((b) => text(b) === label)!;
    const submit = () => el.querySelector<HTMLButtonElement>('button[type=submit]')!;
    return { fixture, el, saved, settle, button, submit };
  };

  it('sends a typed prompt once, in 2 hours, with a tap', async () => {
    const { el, saved, settle, button, submit } = await render({ prompt: 'Run the tests' });
    // Once is the start, an hour ahead.
    expect(el.querySelector('[data-kind=once]')!.getAttribute('aria-pressed')).toBe('true');
    expect(el.querySelector('[data-choice="1h"]')!.getAttribute('aria-pressed')).toBe('true');
    expect(text(el.querySelector('.preview'))).toMatch(/^Sends .+ \(in 1 h\)\.$/);

    button('In 2 hours').click();
    await settle();
    expect(el.querySelector('[data-choice="2h"]')!.getAttribute('aria-pressed')).toBe('true');
    expect(text(el.querySelector('.preview'))).toMatch(/\(in 2 h\)\.$/);
    expect(text(submit())).toBe('Schedule prompt');

    const before = Date.now();
    submit().click();
    await settle();
    expect(saved.length).toBe(1);
    expect(saved[0].prompt).toBe('Run the tests');
    const r = saved[0].repeat as { kind: 'once'; at: number };
    expect(r.kind).toBe('once');
    expect(r.at).toBeGreaterThanOrEqual(before + 2 * H - 1000);
    expect(r.at).toBeLessThanOrEqual(Date.now() + 2 * H);
    // A one-time prompt asks the server nothing before it is saved.
    expect(backend.calls).not.toContain('POST /sessions/s1/schedules/preview');
  });

  it('needs a prompt and a time ahead', async () => {
    const { el, settle, submit } = await render();
    expect(submit().disabled).toBe(true);
    const ta = el.querySelector<HTMLTextAreaElement>('textarea')!;
    ta.value = 'Check the deploy';
    ta.dispatchEvent(new Event('input'));
    await settle();
    expect(submit().disabled).toBe(false);

    const at = el.querySelector<HTMLInputElement>('[data-field=at]')!;
    const past = new Date(Date.now() - 2 * H);
    const p = (n: number) => String(n).padStart(2, '0');
    at.value = `${past.getFullYear()}-${p(past.getMonth() + 1)}-${p(past.getDate())}T${p(past.getHours())}:${p(past.getMinutes())}`;
    at.dispatchEvent(new Event('change'));
    await settle();
    expect(text(el.querySelector('[role=alert]'))).toBe('That time has passed: choose one ahead.');
    expect(el.querySelector('[data-choice="1h"]')!.getAttribute('aria-pressed')).toBe('false');
    expect(submit().disabled).toBe(true);
  });

  it('repeats on chosen days, after asking the session’s computer when', async () => {
    const { el, saved, settle, button, submit } = await render({ prompt: 'Summarize' });
    button('Every week').click();
    await settle();
    // Weekdays to start with, Monday first.
    const days = [...el.querySelectorAll<HTMLButtonElement>('button.day')];
    expect(days.map((d) => text(d))).toEqual(['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']);
    expect(days.filter((d) => d.getAttribute('aria-pressed') === 'true').length).toBe(5);
    // Checked by the computer that runs it before it can be saved.
    expect(submit().disabled).toBe(true);
    await settle(350);
    expect(backend.bodyOf('POST /sessions/s1/schedules/preview')).toEqual({
      repeat: { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' },
    });
    expect(text(el.querySelector('.preview .when'))).toMatch(/^Next: .+ · .+ · .+$/);
    expect(submit().disabled).toBe(false);

    // No day: what is wrong, before asking.
    for (const d of days.slice(0, 5)) d.click();
    await settle();
    expect(text(el.querySelector('[role=alert]'))).toBe('Choose at least one day of the week.');
    expect(submit().disabled).toBe(true);
    days[6].click();
    const time = el.querySelector<HTMLInputElement>('[data-field=time]')!;
    time.value = '18:30';
    time.dispatchEvent(new Event('change'));
    // Asked again (after a pause), and answered.
    await settle();
    await settle(350);
    submit().click();
    await settle();
    expect(saved[0]).toEqual({
      prompt: 'Summarize',
      repeat: { kind: 'weekly', days: [0], time: '18:30' },
    });
  });

  it('takes a cron expression, an example a tap away, and says what is wrong', async () => {
    const { el, settle, button, submit } = await render({ prompt: 'Ping' });
    button('Cron').click();
    await settle(350);
    button('Every 30 min */30 * * * *').click();
    await settle();
    expect(el.querySelector<HTMLInputElement>('[data-field=cron]')!.value).toBe('*/30 * * * *');
    preview = {
      status: 422,
      body: { error: { code: 'invalid', message: 'The hour field “25” can’t be read.' } },
    };
    const input = el.querySelector<HTMLInputElement>('[data-field=cron]')!;
    input.value = '0 25 * * *';
    input.dispatchEvent(new Event('input'));
    await settle();
    await settle(350);
    expect(text(el.querySelector('[role=alert]'))).toContain('The hour field “25” can’t be read.');
    expect(submit().disabled).toBe(true);
  });

  it('says another time zone, and edits an existing one with Save', async () => {
    const here = -new Date().getTimezoneOffset();
    preview = {
      status: 200,
      body: { next: [Date.now() + H], zone: { offsetMinutes: here === 420 ? 60 : 420 } },
    };
    const { el, settle, submit } = await render(
      { prompt: 'Daily notes', repeat: { kind: 'daily', time: '08:30' } },
      true,
    );
    expect(el.querySelector('[data-kind=daily]')!.getAttribute('aria-pressed')).toBe('true');
    expect(el.querySelector<HTMLInputElement>('[data-field=time]')!.value).toBe('08:30');
    await settle(350);
    expect(text(el.querySelector('.preview'))).toMatch(
      /These times are the session’s computer’s \(UTC\+0[17]:00\)\./,
    );
    expect(text(submit())).toBe('Save');
  });
});
