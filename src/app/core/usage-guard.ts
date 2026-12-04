import { tr } from './i18n/i18n';
import { SessionPaused } from './models';

/**
 * The usage guard (Settings › Usage limits; `claude::usage_guard`): when an
 * account reaches the threshold of a plan window, Mother Claude pauses its
 * sessions' work, saves where each was, and resumes it a minute after the
 * window resets. Someone may also pause one session by hand (*Pause…*): it
 * stops at a safe moment and waits until they resume it. `GET
 * /api/usage-guard` answers this; `{t:'usageGuard'}` says it changed. Each
 * session's summary says how a pause holds it (`paused`, `sessionPaused`).
 */

export interface UsageGuardSettings {
  enabled: boolean;
  /** The percentage of a window that pauses (50–99). */
  thresholdPct: number;
  /** Resume by itself after the reset. */
  autoResume: boolean;
  /** Seconds after the reset before resuming. */
  bufferSecs: number;
  /** Also sessions started elsewhere (through the plugin's hooks or tmux). */
  includeElsewhere: boolean;
}

export type UsageGuardPatch = Partial<UsageGuardSettings>;

/** A session a pause stopped, holds or left alone. */
export interface PausedSession {
  id: string;
  name: string;
  owned: boolean;
  cwd?: string;
  /** A turn or background agents were stopped: it gets the resume message. */
  stopped: boolean;
  /** It waits on a scheduled run (a /loop wakeup, a cron job) the pause
   * holds: when the run starts a turn, the turn is stopped too. */
  held: boolean;
  /** When that run is due (absent: unknown, a recurring job). */
  runAt?: number;
  /** What runs then: the wakeup's reason or the job's schedule. */
  run?: string;
  /** What stopped: the turn, agents, workflows. */
  doing: string[];
  /** Messages queued behind its turn when it paused: held, handed over
   * when it goes on (how many; their text stays on the computer). */
  messageCount?: number;
  /** Its todos then: [done, total]. */
  todos?: [number, number];
  /** Someone sent it a message while paused: left alone. */
  released: boolean;
  resumedAt?: number;
  resumeError?: string;
}

export type PauseEnded = 'resumed' | 'resumedByHand' | 'dismissed';

/** `limit`: a window of an account reached the threshold; `manual`:
 * someone paused one session. */
export type PauseKind = 'limit' | 'manual';

/** What a pause by hand does with the session's background agents and
 * workflows: they finish their work, or stop with it. */
export type PauseBackground = 'wait' | 'stop';

/** A pause by hand waiting for its safe moment. */
export interface PausePausing {
  since: number;
  /** The step it waits for ("Bash: Run the tests"), since when. */
  step?: string;
  stepSince?: number;
  /** Through the plugin's hooks: it stops at its next tool call. */
  nextTool: boolean;
  /** Asked to stop at once: the step is cut off. */
  now: boolean;
}

/** One window of one account paused, or one session paused by hand. */
export interface UsagePause {
  id: string;
  kind: PauseKind;
  /** Paused by hand: the session, who paused it, what its background work
   * does, and whether it still waits for its safe moment. */
  session?: string;
  by?: string;
  background: PauseBackground;
  pausing?: PausePausing;
  /** Paused by Mother Claude for one session a resume could not reach:
   * what it was to carry waits for *Resume* or a message. */
  kept?: boolean;
  account: string;
  accountName: string;
  /** `five_hour`, `seven_day`, `seven_day_<model>`. */
  window: string;
  label: string;
  pct: number;
  thresholdPct: number;
  pausedAt: number;
  resetsAt: number;
  /** When it resumes by itself (the reset plus the buffer). */
  resumeAt: number;
  /** A per-model window: only sessions on this model. */
  model?: string;
  sessions: PausedSession[];
  /** It does not resume by itself. */
  hold: boolean;
  endedAt?: number;
  ended?: PauseEnded;
}

export interface UsageGuardView {
  settings: UsageGuardSettings;
  /** Active pauses first, then the last few that ended. */
  pauses: UsagePause[];
}

/** `{t:'usageGuard'}`: it changed — refetch. */
export interface UsageGuardFrame {
  t: 'usageGuard';
}

export const THRESHOLD_MIN = 50;
export const THRESHOLD_MAX = 99;

export const DEFAULT_GUARD_SETTINGS: UsageGuardSettings = {
  enabled: true,
  thresholdPct: 90,
  autoResume: true,
  bufferSecs: 60,
  includeElsewhere: true,
};

const num = (v: unknown, fallback: number): number =>
  typeof v === 'number' && Number.isFinite(v) ? v : fallback;
const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const list = (v: unknown): Record<string, unknown>[] =>
  Array.isArray(v)
    ? (v.filter((x) => x && typeof x === 'object') as Record<string, unknown>[])
    : [];

/** Read the server's answer tolerantly (a newer server may add more). */
export function normalizeUsageGuard(raw: unknown): UsageGuardView {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const s = (r['settings'] && typeof r['settings'] === 'object' ? r['settings'] : {}) as Record<
    string,
    unknown
  >;
  const d = DEFAULT_GUARD_SETTINGS;
  return {
    settings: {
      enabled: typeof s['enabled'] === 'boolean' ? s['enabled'] : d.enabled,
      thresholdPct: num(s['thresholdPct'], d.thresholdPct),
      autoResume: typeof s['autoResume'] === 'boolean' ? s['autoResume'] : d.autoResume,
      bufferSecs: num(s['bufferSecs'], d.bufferSecs),
      includeElsewhere:
        typeof s['includeElsewhere'] === 'boolean' ? s['includeElsewhere'] : d.includeElsewhere,
    },
    pauses: list(r['pauses']).map((p) => ({
      id: str(p['id']),
      kind: p['kind'] === 'manual' ? ('manual' as const) : ('limit' as const),
      ...(str(p['session']) ? { session: str(p['session']) } : {}),
      ...(str(p['by']) ? { by: str(p['by']) } : {}),
      background: p['background'] === 'stop' ? ('stop' as const) : ('wait' as const),
      ...(p['pausing'] && typeof p['pausing'] === 'object'
        ? { pausing: readPausing(p['pausing'] as Record<string, unknown>) }
        : {}),
      ...(p['kept'] === true ? { kept: true } : {}),
      account: str(p['account']),
      accountName: str(p['accountName']) || str(p['account']),
      window: str(p['window']),
      label: str(p['label']),
      pct: num(p['pct'], 0),
      thresholdPct: num(p['thresholdPct'], d.thresholdPct),
      pausedAt: num(p['pausedAt'], 0),
      resetsAt: num(p['resetsAt'], 0),
      resumeAt: num(p['resumeAt'], 0),
      ...(str(p['model']) ? { model: str(p['model']) } : {}),
      sessions: list(p['sessions']).map((x) => ({
        id: str(x['id']),
        name: str(x['name']) || str(x['id']).slice(0, 8),
        owned: x['owned'] === true,
        ...(str(x['cwd']) ? { cwd: str(x['cwd']) } : {}),
        stopped: x['stopped'] === true,
        held: x['held'] === true,
        ...(typeof x['runAt'] === 'number' ? { runAt: x['runAt'] } : {}),
        ...(str(x['run']) ? { run: str(x['run']) } : {}),
        doing: Array.isArray(x['doing'])
          ? (x['doing'] as unknown[]).filter((d): d is string => typeof d === 'string')
          : [],
        ...(num(x['messageCount'], 0) > 0 ? { messageCount: num(x['messageCount'], 0) } : {}),
        ...(Array.isArray(x['todos']) && x['todos'].length === 2
          ? { todos: [num(x['todos'][0], 0), num(x['todos'][1], 0)] as [number, number] }
          : {}),
        released: x['released'] === true,
        ...(typeof x['resumedAt'] === 'number' ? { resumedAt: x['resumedAt'] } : {}),
        ...(str(x['resumeError']) ? { resumeError: str(x['resumeError']) } : {}),
      })),
      hold: p['hold'] === true,
      ...(typeof p['endedAt'] === 'number' ? { endedAt: p['endedAt'] } : {}),
      ...(['resumed', 'resumedByHand', 'dismissed'].includes(str(p['ended']))
        ? { ended: str(p['ended']) as PauseEnded }
        : {}),
    })),
  };
}

function readPausing(w: Record<string, unknown>): PausePausing {
  return {
    since: num(w['since'], 0),
    ...(str(w['step']) ? { step: str(w['step']) } : {}),
    ...(typeof w['stepSince'] === 'number' ? { stepSince: w['stepSince'] } : {}),
    nextTool: w['nextTool'] === true,
    now: w['now'] === true,
  };
}

const PAUSED_STATES: readonly SessionPaused['state'][] = ['pausing', 'stopped', 'held', 'paused'];

/** How a pause holds a session, read tolerantly from its summary (another
 * computer may run an older or a newer Mother Claude). Null: nothing holds
 * it. */
export function sessionPaused(s: { paused?: unknown } | null | undefined): SessionPaused | null {
  const r = s?.paused;
  if (!r || typeof r !== 'object') return null;
  const x = r as Record<string, unknown>;
  const pause = str(x['pause']);
  const state = str(x['state']) as SessionPaused['state'];
  if (!pause || !PAUSED_STATES.includes(state)) return null;
  const opt = (key: string): number | undefined => {
    const v = x[key];
    return typeof v === 'number' && Number.isFinite(v) ? v : undefined;
  };
  const out: SessionPaused = {
    pause,
    kind: x['kind'] === 'manual' ? 'manual' : 'limit',
    state,
    since: num(x['since'], 0),
  };
  const resumeAt = opt('resumeAt');
  if (resumeAt !== undefined) out.resumeAt = resumeAt;
  const pct = opt('pct');
  if (pct !== undefined) out.pct = pct;
  if (str(x['window'])) out.window = str(x['window']);
  if (str(x['label'])) out.label = str(x['label']);
  if (str(x['by'])) out.by = str(x['by']);
  if (str(x['step'])) out.step = str(x['step']);
  const stepSince = opt('stepSince');
  if (stepSince !== undefined) out.stepSince = stepSince;
  if (x['nextTool'] === true) out.nextTool = true;
  const doing = strings(x['doing']);
  if (doing.length) out.doing = doing;
  if (str(x['run'])) out.run = str(x['run']);
  const runAt = opt('runAt');
  if (runAt !== undefined) out.runAt = runAt;
  const messages = opt('messages');
  if (messages !== undefined && messages > 0) out.messages = messages;
  if (x['background'] === 'wait' || x['background'] === 'stop') out.background = x['background'];
  if (x['kept'] === true) out.kept = true;
  if (str(x['error'])) out.error = str(x['error']);
  return out;
}

const strings = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((d): d is string => typeof d === 'string') : [];

/** A session a pause holds, as its summary would say it: what the banner
 * and Settings read with the same words as the session's own page. */
export function pausedOf(info: Pick<PausedInfo, 'pause' | 'session'>): SessionPaused {
  const p = info.pause;
  const s = info.session;
  const out: SessionPaused = {
    pause: p.id,
    kind: p.kind,
    state: p.pausing ? 'pausing' : s.stopped ? 'stopped' : s.held ? 'held' : 'paused',
    since: p.pausing?.since ?? p.pausedAt,
  };
  if (p.kind === 'limit') {
    if (!p.hold) out.resumeAt = p.resumeAt;
    out.pct = p.pct;
    out.window = p.window;
    out.label = p.label;
  } else if (p.kept) {
    out.kept = true;
  } else {
    if (p.by) out.by = p.by;
    out.background = p.background;
  }
  if (s.resumeError) out.error = s.resumeError;
  if (p.pausing?.step) out.step = p.pausing.step;
  if (p.pausing?.stepSince) out.stepSince = p.pausing.stepSince;
  if (p.pausing?.nextTool) out.nextTool = true;
  if (s.doing.length) out.doing = s.doing;
  if (s.run) out.run = s.run;
  if (s.runAt) out.runAt = s.runAt;
  if (s.messageCount) out.messages = s.messageCount;
  return out;
}

// ───────────────────────────── pausing one session by hand

/** A step a turn runs: a tool call. */
export interface PauseStep {
  tool: string;
  /** What it does, in a few words. */
  detail?: string;
  since?: number;
  /** More tool calls running beside it. */
  more: number;
}

/** A piece of background work. */
export interface PauseWork {
  label: string;
  since?: number;
}

/** What runs in a session someone wants to pause (`GET
 * /api/sessions/{id}/pause`): what the *Pause…* sheet shows before asking. */
export interface PausePreview {
  session: string;
  name: string;
  /** It can be paused now (else `why`). */
  can: boolean;
  why?: string;
  /** How Mother Claude reaches it: it runs it (`owned`), the plugin's
   * hooks, tmux, or nothing. */
  channel: 'owned' | 'hooks' | 'tmux' | 'none';
  /** It works on a turn. */
  working: boolean;
  /** It waits for an answer (a permission, a question). */
  waiting: boolean;
  /** The step its turn runs now. */
  step?: PauseStep;
  /** When it would stop: at once, once its step is done, or at its next
   * tool call (through its hooks). */
  moment: 'now' | 'afterStep' | 'nextTool';
  /** Background agents and workflows (they spend usage); background shells
   * and monitors (they keep running and spend none). */
  agents: PauseWork[];
  workflows: PauseWork[];
  shells: PauseWork[];
  /** Its background agents and workflows can stop with it; else they
   * finish their work. */
  canStopBackground: boolean;
  /** The run it waits on (a /loop wakeup, a cron job), when due. */
  run?: string;
  runAt?: number;
  /** Mother Claude's scheduled prompts for it: they wait while it is paused. */
  scheduled: number;
  /** Messages queued behind its turn that the pause holds (a session Mother
   * Claude runs; all of them or none): handed over when it goes on. */
  queued: number;
  todos?: [number, number];
  /** Something important runs: ask before pausing. */
  confirm: boolean;
  /** How a pause holds it already. */
  paused?: SessionPaused;
}

/** `POST /api/sessions/{id}/pause`. */
export interface PauseRequest {
  /** Stop at once, cutting its step off (else once the step is done). */
  now?: boolean;
  background?: PauseBackground;
  /** The person saw what runs and confirmed. */
  confirmed?: boolean;
}

/** What `POST /api/sessions/{id}/resume` did. */
export interface ResumedSession {
  session: string;
  /** The pauses it was taken out of (the account's others stay). */
  pauses: string[];
  /** It was told what stopped (a message went to it). */
  told: boolean;
  /** Why that message could not go. */
  error?: string;
  /** Nothing reached it, so it stays paused with everything the pauses
   * held: Resume (or a message) tries again. */
  kept?: boolean;
}

const works = (v: unknown): PauseWork[] =>
  list(v).map((w) => ({
    label: str(w['label']),
    ...(typeof w['since'] === 'number' ? { since: w['since'] } : {}),
  }));

const CHANNELS: readonly PausePreview['channel'][] = ['owned', 'hooks', 'tmux', 'none'];
const MOMENTS: readonly PausePreview['moment'][] = ['now', 'afterStep', 'nextTool'];

export function normalizePausePreview(raw: unknown): PausePreview {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const step =
    r['step'] && typeof r['step'] === 'object' ? (r['step'] as Record<string, unknown>) : null;
  const channel = str(r['channel']) as PausePreview['channel'];
  const moment = str(r['moment']) as PausePreview['moment'];
  const todos = r['todos'];
  const paused = sessionPaused({ paused: r['paused'] });
  return {
    session: str(r['session']),
    name: str(r['name']) || str(r['session']).slice(0, 8),
    can: r['can'] === true,
    ...(str(r['why']) ? { why: str(r['why']) } : {}),
    channel: CHANNELS.includes(channel) ? channel : 'none',
    working: r['working'] === true,
    waiting: r['waiting'] === true,
    ...(step && str(step['tool'])
      ? {
          step: {
            tool: str(step['tool']),
            ...(str(step['detail']) ? { detail: str(step['detail']) } : {}),
            ...(typeof step['since'] === 'number' ? { since: step['since'] } : {}),
            more: num(step['more'], 0),
          },
        }
      : {}),
    moment: MOMENTS.includes(moment) ? moment : 'now',
    agents: works(r['agents']),
    workflows: works(r['workflows']),
    shells: works(r['shells']),
    canStopBackground: r['canStopBackground'] === true,
    ...(str(r['run']) ? { run: str(r['run']) } : {}),
    ...(typeof r['runAt'] === 'number' ? { runAt: r['runAt'] } : {}),
    scheduled: num(r['scheduled'], 0),
    queued: num(r['queued'], 0),
    ...(Array.isArray(todos) && todos.length === 2
      ? { todos: [num(todos[0], 0), num(todos[1], 0)] as [number, number] }
      : {}),
    confirm: r['confirm'] === true,
    ...(paused ? { paused } : {}),
  };
}

export function normalizeResumed(raw: unknown): ResumedSession {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  return {
    session: str(r['session']),
    pauses: strings(r['pauses']),
    told: r['told'] === true,
    ...(str(r['error']) ? { error: str(r['error']) } : {}),
    ...(r['kept'] === true ? { kept: true } : {}),
  };
}

/** The window as people say it: "the 5-hour limit", "the weekly Opus limit". */
export function windowText(key: string, label: string): string {
  if (key === 'five_hour') return tr('the 5-hour limit');
  if (key === 'seven_day') return tr('the weekly limit');
  const model = label.split('·')[1]?.trim();
  return model ? tr('the weekly {model} limit', { model }) : tr('its limit');
}

/** How a session is paused: `stopped` (its work was stopped; it resumes
 * after the reset), `held` (its scheduled run waits), or not at all (null:
 * someone sent it a message, or it was resumed). */
export type PausedKind = 'stopped' | 'held';

export function pausedKind(s: PausedSession): PausedKind | null {
  if (s.released || s.resumedAt) return null;
  if (s.stopped) return 'stopped';
  return s.held ? 'held' : null;
}

/** One paused session, with the pause that holds it. */
export interface PausedInfo {
  pause: UsagePause;
  session: PausedSession;
  kind: PausedKind;
}

/** The sessions pause `p` holds now: the stopped ones first. */
export function pausedSessions(p: UsagePause): PausedInfo[] {
  const out: PausedInfo[] = [];
  for (const session of p.sessions) {
    const kind = pausedKind(session);
    if (kind) out.push({ pause: p, session, kind });
  }
  return out.sort((a, b) => (a.kind === b.kind ? 0 : a.kind === 'stopped' ? -1 : 1));
}
