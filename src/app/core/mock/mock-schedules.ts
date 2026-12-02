// Dev-only: scheduled prompts (`claude::schedule`, Help › Schedule a
// prompt) for `?mock=1` — `/api/sessions/:id/schedules*` and `/api/schedules`
// with the server's checks and words, `schedules` frames, and the sessions'
// `scheduled` summaries kept in step. Two to start with: a daily one on the
// docs session and a one-time one on the auth session in two hours. Nothing
// fires by itself here; *Send now* records a run. Never bundled in
// production builds.

import { SessionSummary, ServerFrame } from '../models';
import { Repeat, ScheduledInfo, ScheduledPrompt } from '../schedules';

const M = 60_000;
const H = 60 * M;
const DAY = 24 * H;

/** What the scheduler mock needs from the fixture backend. */
export interface SchedulesHost {
  sessions(): SessionSummary[];
  patchSession(id: string, change: Partial<SessionSummary>): void;
  broadcast(frame: ServerFrame): void;
}

type Body = Record<string, unknown>;

export class MockSchedules {
  private list: ScheduledPrompt[] = [];
  private n = 0;

  constructor(
    private readonly host: SchedulesHost,
    now = Date.now(),
  ) {
    const has = (id: string) => host.sessions().some((s) => s.id === id);
    if (has('s-docs')) {
      const daily: Repeat = { kind: 'weekly', days: [1, 2, 3, 4, 5], time: '09:00' };
      this.list.push(
        this.make(
          's-docs',
          'Summarize what changed in the repository since yesterday and list anything that needs a review.',
          daily,
          now - 3 * DAY,
          {
            runs: 3,
            last: { at: now - 20 * H, due: now - 20 * H, outcome: 'sent' },
          },
        ),
      );
    }
    if (has('s-auth')) {
      this.list.push(
        this.make(
          's-auth',
          'Run the whole test suite again and tell me which tests still fail.',
          { kind: 'once', at: now + 2 * H },
          now - 10 * M,
        ),
      );
    }
    for (const id of new Set(this.list.map((s) => s.session))) this.sync(id, false);
  }

  /** `/sessions/:id/schedules*` (`sub` after the id) and `/schedules`. */
  route(
    path: string,
    seg: string[],
    method: string,
    body: unknown,
    session: SessionSummary | undefined,
  ): Response | null {
    if (path === '/schedules' && method === 'GET') {
      return json({ schedules: this.sorted(this.list), zone: zone() });
    }
    if (seg[0] !== 'sessions' || !seg[1] || seg[2] !== 'schedules') return null;
    const id = decodeURIComponent(seg[1]);
    const b = (body ?? {}) as Body;
    const now = Date.now();
    const sid = seg[3];
    if (!sid) {
      if (method === 'GET') return this.answer(id);
      if (method === 'POST') {
        if (!session) return fail(404, 'not_found', 'No such session.');
        const prompt = checkedPrompt(b['prompt']);
        if (typeof prompt !== 'string') return prompt;
        const repeat = checkedRepeat(b['repeat'], now);
        if ('error' in repeat) return fail(422, 'invalid', repeat.error);
        if (this.list.filter((s) => s.session === id).length >= 50) {
          return fail(
            422,
            'invalid',
            'A session has 50 scheduled prompts at most: remove some first.',
          );
        }
        const s = this.make(id, prompt, repeat.ok, now);
        this.list.push(s);
        this.sync(id);
        return json(s, 201);
      }
      return null;
    }
    if (sid === 'preview' && !seg[4] && method === 'POST') {
      const repeat = checkedRepeat(b['repeat'], now);
      if ('error' in repeat) return fail(422, 'invalid', repeat.error);
      const next: number[] = [];
      let after = now;
      for (let i = 0; i < 3; i++) {
        const t = nextAfter(repeat.ok, after);
        if (t === undefined) break;
        next.push(t);
        after = t;
      }
      return json({ next, zone: zone() });
    }
    const s = this.list.find((x) => x.id === sid && x.session === id);
    if (!s) return fail(404, 'not_found', 'No such scheduled prompt.');
    if (seg[4] === 'run' && method === 'POST') {
      s.last = { at: now, due: now, outcome: session?.live ? 'sent' : 'continued' };
      s.runs += 1;
      if (s.repeat.kind === 'once') delete s.nextAt;
      delete s.waiting;
      this.sync(id);
      return json(s);
    }
    if (seg[4]) return null;
    if (method === 'PATCH') {
      const next = { ...s, repeat: { ...s.repeat } } as ScheduledPrompt;
      let recount = false;
      if (b['prompt'] !== undefined) {
        const prompt = checkedPrompt(b['prompt']);
        if (typeof prompt !== 'string') return prompt;
        next.prompt = prompt;
      }
      if (b['repeat'] !== undefined) {
        const repeat = checkedRepeat(b['repeat'], now);
        if ('error' in repeat) return fail(422, 'invalid', repeat.error);
        next.repeat = repeat.ok;
        recount = true;
      }
      if (typeof b['enabled'] === 'boolean') {
        recount ||= b['enabled'] && !s.enabled;
        next.enabled = b['enabled'];
      }
      if (recount) {
        const t =
          next.repeat.kind === 'once'
            ? next.repeat.at >= now - M
              ? next.repeat.at
              : undefined
            : nextAfter(next.repeat, now);
        if (t === undefined) delete next.nextAt;
        else next.nextAt = t;
        delete next.waiting;
      }
      Object.assign(s, next);
      if (next.nextAt === undefined) delete s.nextAt;
      this.sync(id);
      return json(s);
    }
    if (method === 'DELETE') {
      this.list = this.list.filter((x) => x !== s);
      this.sync(id);
      return this.answer(id);
    }
    return null;
  }

  private answer(id: string): Response {
    return json({
      schedules: this.sorted(this.list.filter((s) => s.session === id)),
      zone: zone(),
    });
  }

  private sorted(list: ScheduledPrompt[]): ScheduledPrompt[] {
    return [...list].sort(
      (a, b) =>
        Number(a.nextAt === undefined) - Number(b.nextAt === undefined) ||
        (a.nextAt ?? 0) - (b.nextAt ?? 0) ||
        a.createdAt - b.createdAt,
    );
  }

  private make(
    session: string,
    prompt: string,
    repeat: Repeat,
    createdAt: number,
    extra: Partial<ScheduledPrompt> = {},
  ): ScheduledPrompt {
    this.n += 1;
    const next = repeat.kind === 'once' ? repeat.at : nextAfter(repeat, Date.now());
    return {
      id: `sch_${String(this.n).padStart(12, '0')}`,
      session,
      prompt,
      repeat,
      enabled: true,
      createdAt,
      createdBy: 'Mother Claude',
      runs: 0,
      ...(next !== undefined ? { nextAt: next } : {}),
      ...extra,
    };
  }

  /** Its summary as the server builds it, and the frame. */
  private sync(session: string, tell = true): void {
    let info: ScheduledInfo | undefined;
    for (const s of this.list) {
      if (s.session !== session || s.nextAt === undefined) continue;
      info ??= { count: 0 };
      if (s.enabled) {
        info.count += 1;
        info.nextAt = Math.min(info.nextAt ?? s.nextAt, s.nextAt);
        if (s.waiting) info.waiting = true;
      } else {
        info.paused = (info.paused ?? 0) + 1;
      }
    }
    const s = this.host.sessions().find((x) => x.id === session);
    if (s) {
      if (tell) this.host.patchSession(session, { scheduled: info });
      else if (info) s.scheduled = info;
      else delete s.scheduled;
    }
    if (tell) this.host.broadcast({ t: 'schedules', session });
  }
}

// ─────────────────────────────────────────────────────────── checks

function checkedPrompt(v: unknown): string | Response {
  const p = typeof v === 'string' ? v : '';
  if (!p.trim()) return fail(422, 'invalid', 'Write the prompt to send.');
  if (p.length > 100_000) return fail(422, 'invalid', 'The prompt is too long.');
  return p;
}

function hhmm(t: unknown): [number, number] | null {
  const m = /^\s*(\d{1,2}):(\d{2})\s*$/.exec(typeof t === 'string' ? t : '');
  if (!m) return null;
  const h = Number(m[1]);
  const mi = Number(m[2]);
  return h <= 23 && mi <= 59 ? [h, mi] : null;
}

const pad = (n: number) => String(n).padStart(2, '0');

function checkedRepeat(v: unknown, now: number): { ok: Repeat } | { error: string } {
  const o = (v ?? {}) as Body;
  const timeError = 'A time is hours and minutes, such as 09:00.';
  switch (o['kind']) {
    case 'once': {
      const at = typeof o['at'] === 'number' ? o['at'] : NaN;
      if (!Number.isFinite(at) || at < now - M) {
        return { error: 'That time has passed: choose one ahead.' };
      }
      return { ok: { kind: 'once', at: Math.max(at, now) } };
    }
    case 'daily': {
      const t = hhmm(o['time']);
      return t
        ? { ok: { kind: 'daily', time: `${pad(t[0])}:${pad(t[1])}` } }
        : { error: timeError };
    }
    case 'weekly': {
      const t = hhmm(o['time']);
      if (!t) return { error: timeError };
      const days = Array.isArray(o['days'])
        ? [...new Set(o['days'].filter((d): d is number => Number.isInteger(d)))].sort()
        : [];
      if (!days.length || days.some((d) => d < 0 || d > 6)) {
        return { error: 'Choose at least one day of the week.' };
      }
      return { ok: { kind: 'weekly', days, time: `${pad(t[0])}:${pad(t[1])}` } };
    }
    case 'cron': {
      const expr = (typeof o['expr'] === 'string' ? o['expr'] : '').trim().split(/\s+/).join(' ');
      const c = parseCron(expr);
      if ('error' in c) return c;
      return { ok: { kind: 'cron', expr } };
    }
    default:
      return { error: 'Choose when it sends.' };
  }
}

// ─────────────────────────────────────────────────────────── times

interface CronFields {
  minute: Set<number>;
  hour: Set<number>;
  dom: Set<number>;
  month: Set<number>;
  dow: Set<number>;
  domAny: boolean;
  dowAny: boolean;
}

const MACROS: Record<string, string> = {
  '@hourly': '0 * * * *',
  '@daily': '0 0 * * *',
  '@midnight': '0 0 * * *',
  '@weekly': '0 0 * * 0',
  '@monthly': '0 0 1 * *',
  '@yearly': '0 0 1 1 *',
  '@annually': '0 0 1 1 *',
};
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'];
const DAYS = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];

/** A five-field expression (the server's `Cron::parse`, simplified). */
function parseCron(expr: string): CronFields | { error: string } {
  const parts = (MACROS[expr.toLowerCase()] ?? expr).split(' ');
  if (parts.length !== 5 || !parts[0]) {
    return {
      error:
        'A cron expression has five fields: minute, hour, day of month, month, day of week (such as 0 9 * * 1-5).',
    };
  }
  const names = ['minute', 'hour', 'day of month', 'month', 'day of week'];
  const ranges: [number, number][] = [
    [0, 59],
    [0, 23],
    [1, 31],
    [1, 12],
    [0, 7],
  ];
  const sets: Set<number>[] = [];
  for (let i = 0; i < 5; i++) {
    const [lo, hi] = ranges[i];
    const set = new Set<number>();
    for (const item of parts[i].toLowerCase().split(',')) {
      const [range, stepText] = item.split('/');
      const step = stepText === undefined ? 1 : Number(stepText);
      const value = (t: string) => {
        if (i === 3 && MONTHS.includes(t)) return MONTHS.indexOf(t) + 1;
        if (i === 4 && DAYS.includes(t)) return DAYS.indexOf(t);
        return /^\d+$/.test(t) ? Number(t) : NaN;
      };
      let from = lo;
      let to = hi;
      if (range !== '*') {
        const [a, b] = range.split('-');
        from = value(a);
        to = b === undefined ? (stepText === undefined ? from : hi) : value(b);
      }
      if (
        !Number.isInteger(step) ||
        step < 1 ||
        !Number.isFinite(from) ||
        !Number.isFinite(to) ||
        from < lo ||
        to > hi ||
        from > to
      ) {
        return { error: `The ${names[i]} field “${parts[i]}” can't be read.` };
      }
      for (let x = from; x <= to; x += step) set.add(i === 4 && x === 7 ? 0 : x);
    }
    sets.push(set);
  }
  return {
    minute: sets[0],
    hour: sets[1],
    dom: sets[2],
    month: sets[3],
    dow: sets[4],
    domAny: parts[2] === '*',
    dowAny: parts[4] === '*',
  };
}

function cronOf(r: Repeat): CronFields | null {
  switch (r.kind) {
    case 'once':
      return null;
    case 'daily': {
      const [h, m] = hhmm(r.time) ?? [9, 0];
      const c = parseCron(`${m} ${h} * * *`);
      return 'error' in c ? null : c;
    }
    case 'weekly': {
      const [h, m] = hhmm(r.time) ?? [9, 0];
      const c = parseCron(`${m} ${h} * * ${r.days.join(',')}`);
      return 'error' in c ? null : c;
    }
    case 'cron': {
      const c = parseCron(r.expr);
      return 'error' in c ? null : c;
    }
  }
}

/** The first time strictly after `after` (this device's local time). */
function nextAfter(r: Repeat, after: number): number | undefined {
  if (r.kind === 'once') return r.at > after ? r.at : undefined;
  const c = cronOf(r);
  if (!c) return undefined;
  const start = new Date(after);
  const day = new Date(start.getFullYear(), start.getMonth(), start.getDate());
  const hours = [...c.hour].sort((a, b) => a - b);
  const minutes = [...c.minute].sort((a, b) => a - b);
  for (let i = 0; i < 5 * 366; i++, day.setDate(day.getDate() + 1)) {
    if (!c.month.has(day.getMonth() + 1)) continue;
    const domOk = c.dom.has(day.getDate());
    const dowOk = c.dow.has(day.getDay());
    const dayOk =
      c.domAny && c.dowAny ? true : c.domAny ? dowOk : c.dowAny ? domOk : domOk || dowOk;
    if (!dayOk) continue;
    for (const h of hours) {
      for (const m of minutes) {
        const t = new Date(day.getFullYear(), day.getMonth(), day.getDate(), h, m).getTime();
        if (t > after) return t;
      }
    }
  }
  return undefined;
}

function zone(): { offsetMinutes: number } {
  return { offsetMinutes: -new Date().getTimezoneOffset() };
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function fail(status: number, code: string, message: string): Response {
  return json({ error: { code, message } }, status);
}
