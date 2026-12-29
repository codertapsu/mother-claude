import { locale } from './i18n/i18n';
import {
  ScheduledPrompt,
  localInput,
  momentText,
  normalizePreview,
  normalizeSchedule,
  normalizeSchedules,
  onceChoices,
  repeatText,
  scheduledChip,
  stateText,
  timeOfDay,
  untilText,
  zoneText,
} from './schedules';

const M = 60_000;
const H = 60 * M;
/** A Wednesday, 14:00 local time. */
const NOW = new Date(2026, 11, 2, 14, 0, 0, 0).getTime();
/** A time of day as this browser writes it ("16:00", "04:00 PM"). */
const clock = (ms: number) =>
  new Date(ms).toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });

const prompt = (over: Partial<ScheduledPrompt> = {}): ScheduledPrompt => ({
  id: 'sch_000000000001',
  session: 's1',
  prompt: 'Run the tests',
  repeat: { kind: 'once', at: NOW + 2 * H },
  enabled: true,
  createdAt: NOW - H,
  createdBy: 'Mother Claude',
  nextAt: NOW + 2 * H,
  runs: 0,
  ...over,
});

/** Scheduled prompts' types and words (Help › Schedule a prompt). */
describe('schedules', () => {
  it('reads what the server sends field by field, and skips what it can’t', () => {
    const v = normalizeSchedules({
      schedules: [
        {
          id: 'sch_aaaaaaaaaaaa',
          session: 's1',
          prompt: 'Summarize',
          repeat: { kind: 'weekly', days: [1, 3, 9, 'x'], time: '09:00' },
          enabled: false,
          createdAt: 5,
          nextAt: NOW,
          waiting: { since: 3, why: 'busy' },
          last: { at: 1, due: 1, outcome: 'failed', detail: 'It ended.' },
          runs: 2,
          extra: true,
        },
        // A kind this build doesn't know, and no id: skipped.
        { id: 'sch_bbbbbbbbbbbb', repeat: { kind: 'monthly' } },
        { repeat: { kind: 'once', at: 1 } },
        'nonsense',
      ],
      zone: { offsetMinutes: 420 },
    });
    expect(v.zone).toEqual({ offsetMinutes: 420 });
    expect(v.schedules).toEqual([
      {
        id: 'sch_aaaaaaaaaaaa',
        session: 's1',
        prompt: 'Summarize',
        repeat: { kind: 'weekly', days: [1, 3], time: '09:00' },
        enabled: false,
        createdAt: 5,
        createdBy: '',
        nextAt: NOW,
        waiting: { since: 3, why: 'busy' },
        last: { at: 1, due: 1, outcome: 'failed', detail: 'It ended.' },
        runs: 2,
      },
    ]);
    // Absent: on, nothing next, no zone.
    expect(normalizeSchedule({ id: 'x', repeat: { kind: 'cron', expr: '0 9 * * *' } })).toEqual({
      id: 'x',
      session: '',
      prompt: '',
      repeat: { kind: 'cron', expr: '0 9 * * *' },
      enabled: true,
      createdAt: 0,
      createdBy: '',
      runs: 0,
    });
    expect(normalizeSchedules(null)).toEqual({ schedules: [], zone: null });
    expect(normalizePreview({ next: [1, 'x', 2] })).toEqual({ next: [1, 2], zone: null });
  });

  it('says when it sends', () => {
    expect(repeatText({ kind: 'once', at: NOW })).toBe('Once');
    // Times as this device writes them.
    const at = (t: string) => timeOfDay(t);
    expect(at('9:05')).toBe(clock(new Date(2026, 0, 1, 9, 5).getTime()));
    expect(at('nonsense')).toBe('nonsense');
    expect(repeatText({ kind: 'daily', time: '09:00' })).toBe(`Every day at ${at('09:00')}`);
    expect(repeatText({ kind: 'weekly', days: [5, 1, 2, 4, 3], time: '09:00' })).toBe(
      `Weekdays at ${at('09:00')}`,
    );
    expect(repeatText({ kind: 'weekly', days: [0, 6], time: '10:30' })).toBe(
      `Weekends at ${at('10:30')}`,
    );
    expect(repeatText({ kind: 'weekly', days: [0, 1, 2, 3, 4, 5, 6], time: '08:00' })).toBe(
      `Every day at ${at('08:00')}`,
    );
    // Monday first, Sunday last.
    expect(repeatText({ kind: 'weekly', days: [0, 4, 1], time: '18:30' })).toBe(
      `Every Mon, Thu, Sun at ${at('18:30')}`,
    );
    expect(repeatText({ kind: 'cron', expr: '*/30 * * * *' })).toBe('Cron */30 * * * *');
  });

  it('says how far away and which day', () => {
    expect(untilText(NOW - M, NOW)).toBe('now');
    expect(untilText(NOW + 12 * M, NOW)).toBe('in 12 min');
    expect(untilText(NOW + 118 * M, NOW)).toBe('in 1 h 58 min');
    expect(untilText(NOW + 2 * H, NOW)).toBe('in 2 h');
    expect(untilText(NOW + 72 * H, NOW)).toBe('in 3 days');
    expect(momentText(NOW + 2 * H, NOW)).toBe(`today ${clock(NOW + 2 * H)}`);
    expect(momentText(NOW + 19 * H, NOW)).toBe(`tomorrow ${clock(NOW + 19 * H)}`);
    expect(momentText(NOW + 5 * 24 * H, NOW)).not.toMatch(/^(today|tomorrow)/);
  });

  it('says its state: next, waiting, paused, done', () => {
    expect(stateText(prompt(), NOW)).toBe(`Next today ${clock(NOW + 2 * H)} (in 2 h)`);
    expect(stateText(prompt({ waiting: { since: NOW, why: 'busy' } }), NOW)).toBe(
      'Due: waiting for the session’s turn to end',
    );
    expect(stateText(prompt({ waiting: { since: NOW, why: 'paused' } }), NOW)).toBe(
      'Due: waiting for the usage limit to reset',
    );
    expect(stateText(prompt({ waiting: { since: NOW, why: 'team' } }), NOW)).toBe(
      'Due: waiting until its role can start',
    );
    expect(stateText(prompt({ enabled: false }), NOW)).toBe('Paused');
    expect(stateText(prompt({ nextAt: undefined, runs: 1 }), NOW)).toBe('Done');
    expect(stateText(prompt({ nextAt: undefined }), NOW)).toBe('Nothing more to send');
  });

  it('makes the chip of a session’s scheduled prompts', () => {
    expect(scheduledChip({ count: 1, nextAt: NOW + 2 * H }, NOW)).toEqual({
      text: 'Prompt in 2 h',
      title: `Scheduled prompt: it sends today ${clock(NOW + 2 * H)}`,
      tone: 'accent',
    });
    const several = scheduledChip({ count: 3, nextAt: NOW + 12 * M, paused: 1 }, NOW);
    expect(several.text).toBe('3 prompts · next in 12 min');
    expect(several.title).toMatch(/^3 scheduled prompts: the next sends today .+ · 1 paused$/);
    expect(scheduledChip({ count: 1, nextAt: NOW, waiting: true }, NOW)).toEqual({
      text: 'Prompt waiting',
      title:
        'A scheduled prompt is due: it waits for the session’s turn to end, or for a usage pause',
      tone: 'amber',
    });
    expect(scheduledChip({ count: 2, waiting: true }, NOW).text).toBe('2 prompts · one waiting');
    expect(scheduledChip({ count: 0, paused: 1 }, NOW)).toEqual({
      text: 'Prompt paused',
      title: 'Scheduled prompts: paused, nothing is sent until you resume them',
      tone: 'muted',
    });
    expect(scheduledChip({ count: 0, paused: 2 }, NOW).text).toBe('2 prompts paused');
  });

  it('offers quick times for a one-time prompt, and says another time zone', () => {
    const c = onceChoices(NOW);
    expect(c.map((x) => x.label)).toEqual([
      'In 30 min',
      'In 1 hour',
      'In 2 hours',
      'In 4 hours',
      `Tomorrow at ${timeOfDay('09:00')}`,
    ]);
    expect(c.find((x) => x.id === '2h')!.at).toBe(NOW + 2 * H);
    expect(new Date(c.find((x) => x.id === 'tomorrow')!.at)).toEqual(
      new Date(2026, 11, 3, 9, 0, 0, 0),
    );
    expect(localInput(NOW)).toBe('2026-12-02T14:00');
    const here = -new Date(NOW).getTimezoneOffset();
    expect(zoneText({ offsetMinutes: here }, NOW)).toBe('');
    expect(zoneText(null, NOW)).toBe('');
    const other = here === 420 ? -300 : 420;
    expect(zoneText({ offsetMinutes: other }, NOW)).toBe(other === 420 ? 'UTC+07:00' : 'UTC−05:00');
  });
});
