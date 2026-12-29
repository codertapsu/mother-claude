// Scheduled prompts (`claude::schedule`, Help › Schedule a prompt): a
// prompt Mother Claude sends a session at a time — once, every day, every
// week, or by a cron expression — with its own timer: no model, no tokens.
// The types, reading the server's answers tolerantly, and their words.

import { locale, tr } from './i18n/i18n';

/** When a prompt sends. Daily, weekly and cron times are the local time of
 * the computer the session runs on. */
export type Repeat =
  | { kind: 'once'; at: number }
  | { kind: 'daily'; time: string }
  /** `days`: 0 is Sunday. */
  | { kind: 'weekly'; days: number[]; time: string }
  | { kind: 'cron'; expr: string };

export type RepeatKind = Repeat['kind'];

export type ScheduleOutcome = 'sent' | 'queued' | 'relayed' | 'continued' | 'failed' | 'missed';

/** A scheduled prompt (`GET /api/sessions/{id}/schedules`). */
export interface ScheduledPrompt {
  id: string;
  session: string;
  prompt: string;
  repeat: Repeat;
  /** Paused (`false`): it keeps its place but sends nothing. */
  enabled: boolean;
  createdAt: number;
  createdBy: string;
  /** When it sends next (absent: a one-time prompt that ran, or no more). */
  nextAt?: number;
  /** Due, it waits: for the session's turn to end, a usage pause near a
   * plan limit, the resume of a session someone paused (`held`), or the start
   * of the role the session plays, which its team cannot start now (`team`). */
  waiting?: { since: number; why: 'busy' | 'paused' | 'held' | 'team' };
  last?: { at: number; due: number; outcome: ScheduleOutcome; detail?: string };
  runs: number;
  /** Every session's list (`GET /api/schedules`): its session as the
   * computer that keeps it names it, while it knows the session. */
  sessionName?: string;
  projectName?: string;
}

/** The computer the session runs on: its offset from UTC (minutes). */
export interface ScheduleZone {
  offsetMinutes: number;
}

export interface SchedulesView {
  schedules: ScheduledPrompt[];
  zone: ScheduleZone | null;
}

/** `POST /api/sessions/{id}/schedules/preview`: its next times. */
export interface SchedulePreview {
  next: number[];
  zone: ScheduleZone | null;
}

/** `{t:'schedules', session}`: a session's scheduled prompts changed. */
export interface SchedulesFrame {
  t: 'schedules';
  session: string;
}

const KINDS: readonly RepeatKind[] = ['once', 'daily', 'weekly', 'cron'];
const OUTCOMES: readonly ScheduleOutcome[] = [
  'sent',
  'queued',
  'relayed',
  'continued',
  'failed',
  'missed',
];

const WAITS = ['busy', 'paused', 'held', 'team'] as const;

const rec = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === 'object' ? (v as Record<string, unknown>) : null;
const str = (v: unknown) => (typeof v === 'string' ? v : '');
const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);

/** A repeat as the server sent it (null: not one this build knows). */
export function normalizeRepeat(v: unknown): Repeat | null {
  const o = rec(v);
  const kind = KINDS.find((k) => k === o?.['kind']);
  if (!o || !kind) return null;
  switch (kind) {
    case 'once': {
      const at = num(o['at']);
      return at === undefined ? null : { kind, at };
    }
    case 'daily':
      return str(o['time']) ? { kind, time: str(o['time']) } : null;
    case 'weekly': {
      const days = Array.isArray(o['days'])
        ? o['days'].filter((d): d is number => typeof d === 'number' && d >= 0 && d <= 6)
        : [];
      return str(o['time']) && days.length ? { kind, days, time: str(o['time']) } : null;
    }
    case 'cron':
      return str(o['expr']) ? { kind, expr: str(o['expr']) } : null;
  }
}

/** One scheduled prompt, read field by field (null: not one). */
export function normalizeSchedule(v: unknown): ScheduledPrompt | null {
  const o = rec(v);
  const repeat = normalizeRepeat(o?.['repeat']);
  if (!o || !str(o['id']) || !repeat) return null;
  const s: ScheduledPrompt = {
    id: str(o['id']),
    session: str(o['session']),
    prompt: str(o['prompt']),
    repeat,
    enabled: o['enabled'] !== false,
    createdAt: num(o['createdAt']) ?? 0,
    createdBy: str(o['createdBy']),
    runs: num(o['runs']) ?? 0,
  };
  const next = num(o['nextAt']);
  if (next !== undefined) s.nextAt = next;
  if (str(o['sessionName'])) s.sessionName = str(o['sessionName']);
  if (str(o['projectName'])) s.projectName = str(o['projectName']);
  const w = rec(o['waiting']);
  const why = WAITS.find((x) => x === w?.['why']);
  if (w && why) s.waiting = { since: num(w['since']) ?? 0, why };
  const l = rec(o['last']);
  const outcome = OUTCOMES.find((x) => x === l?.['outcome']);
  if (l && outcome) {
    s.last = { at: num(l['at']) ?? 0, due: num(l['due']) ?? 0, outcome };
    if (str(l['detail'])) s.last.detail = str(l['detail']);
  }
  return s;
}

function zoneOf(v: unknown): ScheduleZone | null {
  const z = rec(v);
  const m = num(z?.['offsetMinutes']);
  return m === undefined ? null : { offsetMinutes: m };
}

export function normalizeSchedules(v: unknown): SchedulesView {
  const o = rec(v) ?? {};
  return {
    schedules: Array.isArray(o['schedules'])
      ? o['schedules'].map(normalizeSchedule).filter((s): s is ScheduledPrompt => !!s)
      : [],
    zone: zoneOf(o['zone']),
  };
}

export function normalizePreview(v: unknown): SchedulePreview {
  const o = rec(v) ?? {};
  return {
    next: Array.isArray(o['next'])
      ? o['next'].filter((t): t is number => typeof t === 'number')
      : [],
    zone: zoneOf(o['zone']),
  };
}

// ──────────────────────────────────────────────────────────── Words

/** The days, Monday first, as a week shows them (0 is Sunday). */
export const WEEK: readonly number[] = [1, 2, 3, 4, 5, 6, 0];

/** A day's short name (`0` Sunday). */
export function dayShort(d: number): string {
  return [tr('Sun'), tr('Mon'), tr('Tue'), tr('Wed'), tr('Thu'), tr('Fri'), tr('Sat')][d] ?? '';
}

/** A moment as a person reads it: "today 16:05", "tomorrow 09:00", "Mon 8
 * Dec 09:00". */
export function momentText(ms: number, now: number): string {
  const d = new Date(ms);
  const time = d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(d) - day(new Date(now))) / 86_400_000);
  if (diff === 0) return tr('today {time}', { time });
  if (diff === 1) return tr('tomorrow {time}', { time });
  const date = d.toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' });
  return `${date} ${time}`;
}

/** How far away a moment is: "in 1 h 58 min", "in 12 min", "now". */
export function untilText(ms: number, now: number): string {
  const mins = Math.round((ms - now) / 60_000);
  if (mins <= 0) return tr('now');
  if (mins < 60) return tr('in {n} min', { n: mins });
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (h < 48) return m ? tr('in {h} h {m} min', { h, m }) : tr('in {h} h', { h });
  return tr('in {n} days', { n: Math.round(mins / 1440) });
}

/** A time of day (`HH:MM`) as this device writes one: "09:00", "09:00 AM". */
export function timeOfDay(time: string): string {
  const m = /^\s*(\d{1,2}):(\d{2})\s*$/.exec(time);
  if (!m) return time;
  return new Date(2000, 0, 1, Number(m[1]), Number(m[2])).toLocaleTimeString(locale(), {
    hour: '2-digit',
    minute: '2-digit',
  });
}

/** What a repeat says: "Once", "Every day at 09:00", "Weekdays at 09:00",
 * "Every Mon, Thu at 18:30", "Cron 0 9 * * 1-5". */
export function repeatText(r: Repeat): string {
  switch (r.kind) {
    case 'once':
      return tr('Once');
    case 'daily':
      return tr('Every day at {time}', { time: timeOfDay(r.time) });
    case 'weekly': {
      const time = timeOfDay(r.time);
      const days = [...r.days].sort((a, b) => WEEK.indexOf(a) - WEEK.indexOf(b));
      if (days.join() === '1,2,3,4,5') return tr('Weekdays at {time}', { time });
      if (days.join() === '6,0') return tr('Weekends at {time}', { time });
      if (days.length === 7) return tr('Every day at {time}', { time });
      return tr('Every {days} at {time}', { days: days.map(dayShort).join(', '), time });
    }
    case 'cron':
      return tr('Cron {expr}', { expr: r.expr });
  }
}

/** How its last run went, in a few words. */
export function lastText(s: ScheduledPrompt): string {
  const l = s.last;
  if (!l) return '';
  switch (l.outcome) {
    case 'sent':
      return tr('Sent');
    case 'queued':
      return tr('Sent while it was busy: taken at its next step');
    case 'relayed':
      return tr('Handed over to the session');
    case 'continued':
      return l.detail
        ? tr('Continued the session that had ended: {detail}', { detail: l.detail })
        : tr('Continued the session that had ended');
    case 'missed':
      return tr('Missed: Mother Claude wasn’t running then');
    case 'failed':
      return l.detail ? tr('Not sent: {why}', { why: l.detail }) : tr('Not sent');
  }
}

/** Its state now: when next, paused, waiting, done. */
export function stateText(s: ScheduledPrompt, now: number): string {
  if (s.waiting) {
    switch (s.waiting.why) {
      case 'busy':
        return tr('Due: waiting for the session’s turn to end');
      case 'held':
        return tr('Due: waiting until the session is resumed');
      case 'team':
        return tr('Due: waiting until its role can start');
      default:
        return tr('Due: waiting for the usage limit to reset');
    }
  }
  if (!s.enabled) return tr('Paused');
  if (s.nextAt === undefined) return s.runs ? tr('Done') : tr('Nothing more to send');
  return tr('Next {when} ({until})', {
    when: momentText(s.nextAt, now),
    until: untilText(s.nextAt, now),
  });
}

/** What a session's summary says of its scheduled prompts
 * (`SessionSummary.scheduled`). */
export interface ScheduledInfo {
  count: number;
  nextAt?: number;
  waiting?: boolean;
  paused?: number;
}

/** The chip a session's scheduled prompts show, on its card and its page:
 * "Prompt in 2 h", "3 prompts · next in 12 min", "Prompt waiting",
 * "Prompt paused"; its tooltip says when. */
export function scheduledChip(
  sc: ScheduledInfo,
  now: number,
): { text: string; title: string; tone: 'accent' | 'amber' | 'muted' } {
  const paused = sc.paused ?? 0;
  const andPaused = paused ? ' · ' + tr('{n} paused', { n: paused }) : '';
  if (!sc.count) {
    return {
      text: paused === 1 ? tr('Prompt paused') : tr('{n} prompts paused', { n: paused }),
      title: tr('Scheduled prompts: paused, nothing is sent until you resume them'),
      tone: 'muted',
    };
  }
  if (sc.waiting) {
    return {
      text:
        sc.count === 1 ? tr('Prompt waiting') : tr('{n} prompts · one waiting', { n: sc.count }),
      title:
        tr(
          'A scheduled prompt is due: it waits for the session’s turn to end, or for a usage pause',
        ) + andPaused,
      tone: 'amber',
    };
  }
  const next = sc.nextAt ?? now;
  const until = untilText(next, now);
  const when = momentText(next, now);
  return {
    text:
      sc.count === 1
        ? tr('Prompt {until}', { until })
        : tr('{n} prompts · next {until}', { n: sc.count, until }),
    title:
      (sc.count === 1
        ? tr('Scheduled prompt: it sends {when}', { when })
        : tr('{n} scheduled prompts: the next sends {when}', { n: sc.count, when })) + andPaused,
    tone: 'accent',
  };
}

/** The quick choices for a one-time prompt: their label and when. */
export function onceChoices(now: number): { id: string; label: string; at: number }[] {
  const tomorrow9 = new Date(now);
  tomorrow9.setDate(tomorrow9.getDate() + 1);
  tomorrow9.setHours(9, 0, 0, 0);
  const min = 60_000;
  return [
    { id: '30m', label: tr('In 30 min'), at: now + 30 * min },
    { id: '1h', label: tr('In 1 hour'), at: now + 60 * min },
    { id: '2h', label: tr('In 2 hours'), at: now + 120 * min },
    { id: '4h', label: tr('In 4 hours'), at: now + 240 * min },
    {
      id: 'tomorrow',
      label: tr('Tomorrow at {time}', { time: timeOfDay('09:00') }),
      at: tomorrow9.getTime(),
    },
  ];
}

/** A moment as a `datetime-local` value (this device's time). */
export function localInput(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** The computer's zone, when this device's differs: "UTC+07:00". */
export function zoneText(zone: ScheduleZone | null, now: number): string {
  if (!zone) return '';
  const here = -new Date(now).getTimezoneOffset();
  if (here === zone.offsetMinutes) return '';
  const m = Math.abs(zone.offsetMinutes);
  const sign = zone.offsetMinutes < 0 ? '−' : '+';
  return `UTC${sign}${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;
}
