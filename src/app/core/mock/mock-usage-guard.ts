// Dev-only: the usage guard (`claude::usage_guard`, Settings › Usage
// limits) for `?mock=1` — `/api/usage-guard*`, and pausing one session by
// hand: `GET|POST /api/sessions/:id/pause`, `POST /api/sessions/:id/resume`,
// with the server's checks and words, `usageGuard` frames, and the sessions'
// `paused` summaries kept in step. With `?mockguard=paused`, one pause that
// stopped two sessions and holds the scheduled run of a third (`s-watch`, a
// terminal `/loop`). A pause by hand of a session in the middle of a step
// waits a few seconds for it, as the real one waits for the step's end.
// Never bundled in production builds.

import { SessionPaused, SessionSummary, ServerFrame } from '../models';
import { urlParam } from '../platform';
import {
  DEFAULT_GUARD_SETTINGS,
  PausePreview,
  PausedSession,
  THRESHOLD_MAX,
  THRESHOLD_MIN,
  UsageGuardView,
  UsagePause,
  pausedOf,
} from '../usage-guard';

const M = 60_000;

/** How long a step the mock waits for takes to finish. */
const STEP_MS = 4_000;

/** What the guard mock needs from the fixture backend. */
export interface UsageGuardHost {
  desktop: boolean;
  /** The account a session runs under, and its name. */
  account(id: string): { id: string; name: string };
  sessions(): SessionSummary[];
  find(id: string): SessionSummary | undefined;
  patchSession(id: string, change: Partial<SessionSummary>): void;
  broadcast(frame: ServerFrame): void;
}

type Body = Record<string, unknown>;

export class MockUsageGuard {
  private view: UsageGuardView;
  private n = 0;

  constructor(
    private readonly host: UsageGuardHost,
    now = Date.now(),
  ) {
    const account = host.account('s-auth');
    this.view = {
      settings: { ...DEFAULT_GUARD_SETTINGS },
      pauses:
        urlParam('mockguard') === 'paused'
          ? [
              {
                id: 'up_0123456789ab',
                kind: 'limit',
                background: 'wait',
                account: account.id,
                accountName: 'Personal',
                window: 'five_hour',
                label: 'Current session',
                pct: 91,
                thresholdPct: 90,
                pausedAt: now - 5 * M,
                resetsAt: now + 75 * M,
                resumeAt: now + 76 * M,
                sessions: [
                  entry('s-auth', 'auth', true, {
                    doing: ['the turn it was working on'],
                    messageCount: 1,
                  }),
                  entry('s-docs', 'docs', false, { doing: ['Agent “check the links”'] }),
                  entry('s-watch', 'Watch the staging rollout', false, {
                    stopped: false,
                    held: true,
                    runAt: now + 12 * M,
                    run: 'Check whether the staging rollout finished',
                  }),
                ],
                hold: false,
              },
            ]
          : [],
    };
    this.sync(false);
  }

  /** `/usage-guard*` and `/sessions/:id/pause|resume`; null: not ours. */
  route(path: string, seg: string[], method: string, body: unknown): Response | null {
    if (path === '/usage-guard' || path.startsWith('/usage-guard/')) {
      return this.guardRoute(path, method, body);
    }
    if (seg[0] !== 'sessions' || !seg[1] || seg.length !== 3) return null;
    const id = decodeURIComponent(seg[1]);
    if (seg[2] === 'pause' && method === 'GET') return this.previewRoute(id);
    if (seg[2] === 'pause' && method === 'POST') return this.pauseRoute(id, (body ?? {}) as Body);
    if (seg[2] === 'resume' && method === 'POST') return this.resumeRoute(id);
    return null;
  }

  // ───────────────────────────────────────────── the account's pauses

  private guardRoute(path: string, method: string, body: unknown): Response {
    const missing = () => fail(404, 'pause_not_found', 'No such pause.');
    if (path === '/usage-guard' && method === 'GET') return json(this.view);
    if (path === '/usage-guard/settings' && method === 'PUT') {
      const patch = body as Partial<UsageGuardView['settings']>;
      const pct = patch.thresholdPct;
      if (pct !== undefined && (pct < THRESHOLD_MIN || pct > THRESHOLD_MAX)) {
        return fail(
          422,
          'invalid_settings',
          `The threshold is a percentage from ${THRESHOLD_MIN} to ${THRESHOLD_MAX}.`,
        );
      }
      this.view = { ...this.view, settings: { ...this.view.settings, ...patch } };
      return this.changed();
    }
    if (path === '/usage-guard/resume' && method === 'POST') {
      const only = (body as { pause?: string }).pause;
      const hit = this.active().filter((p) => (only ? p.id === only : p.kind === 'limit'));
      if (!hit.length) return missing();
      for (const p of hit) this.end(p.id, 'resumedByHand');
      return this.changed();
    }
    const m = /^\/usage-guard\/pauses\/([^/]+)(\/hold)?$/.exec(path);
    if (m && method === 'DELETE' && !m[2]) {
      if (!this.active().some((p) => p.id === m[1])) return missing();
      this.end(m[1], 'dismissed');
      return this.changed();
    }
    if (m && method === 'POST' && m[2]) {
      const p = this.active().find((x) => x.id === m[1]);
      if (!p) return missing();
      const hold = p.kind === 'manual' || (body as { hold?: boolean }).hold === true;
      this.put({ ...p, hold });
      return this.changed();
    }
    return fail(404, 'not_found', `No mock for ${method} ${path}`);
  }

  // ───────────────────────────────────────────── one session, by hand

  private previewRoute(id: string): Response {
    const s = this.host.find(id);
    if (!s) return fail(404, 'session_not_found', 'No such session.');
    return json(this.preview(s));
  }

  private preview(s: SessionSummary): PausePreview {
    const channel = s.owned
      ? 'owned'
      : s.control.channel === 'hooks' || s.control.channel === 'tmux'
        ? s.control.channel
        : 'none';
    const working = s.live && s.status === 'working';
    const waiting = s.live && s.status === 'waiting';
    const a = s.activity;
    const step =
      working && (a.kind === 'tool' || a.kind === 'delegating')
        ? {
            tool: a.kind === 'delegating' ? 'Agent' : (a.tool ?? 'Bash'),
            ...(a.detail ? { detail: a.detail } : {}),
            ...(a.since ? { since: a.since } : {}),
            more: 0,
          }
        : undefined;
    const agents = Array.from(
      { length: s.agents.running && !step ? s.agents.running : 0 },
      (_, i) => ({
        label: i ? `Background agent ${i + 1}` : 'Background agent',
        since: Date.now() - (i + 2) * M,
      }),
    );
    const workflows = Array.from({ length: s.agents.workflowsRunning }, () => ({
      label: 'Workflow',
      since: Date.now() - 3 * M,
    }));
    const shells = Array.from({ length: s.agents.backgroundRunning }, () => ({
      label: s.activity.detail ?? 'Background command',
      since: Date.now() - 6 * M,
    }));
    const why = !s.live
      ? "It isn't running: there is nothing to pause."
      : channel === 'none'
        ? "Mother Claude can't reach this session to stop it: install Mother Claude's plugin for Claude Code, run it in tmux, or continue it here."
        : this.manualOf(s.id)
          ? 'It is paused already.'
          : undefined;
    const moment =
      !working && !waiting
        ? 'now'
        : channel === 'hooks'
          ? 'nextTool'
          : waiting || !step
            ? 'now'
            : 'afterStep';
    const scheduled = a.kind === 'scheduled';
    const paused = this.summaryFor(s.id);
    return {
      session: s.id,
      name: s.name || s.id.slice(0, 8),
      can: !why,
      ...(why ? { why } : {}),
      channel,
      working,
      waiting,
      ...(step ? { step } : {}),
      moment,
      agents,
      workflows,
      shells,
      canStopBackground: channel === 'owned' && (agents.length > 0 || workflows.length > 0),
      ...(scheduled && a.detail ? { run: a.detail } : {}),
      ...(scheduled && a.resumesAt ? { runAt: a.resumesAt } : {}),
      scheduled: s.scheduled?.count ?? 0,
      queued: channel === 'owned' && working ? s.queued : 0,
      ...(s.todos ? { todos: [s.todos.done, s.todos.total] as [number, number] } : {}),
      confirm: !!step || waiting || agents.length > 0 || workflows.length > 0 || shells.length > 0,
      ...(paused ? { paused } : {}),
    };
  }

  private pauseRoute(id: string, b: Body): Response {
    const s = this.host.find(id);
    if (!s) return fail(404, 'session_not_found', 'No such session.');
    const now = b['now'] === true;
    const background = b['background'] === 'stop' ? 'stop' : 'wait';
    const had = this.manualOf(id);
    if (had) {
      if (!had.pausing) return fail(409, 'already_paused', 'It is paused already.');
      if (now) this.settle(had.id, true);
      else this.put({ ...had, background });
      this.changed();
      return json({ paused: this.summaryFor(id) });
    }
    const preview = this.preview(s);
    if (preview.why) return fail(409, 'cannot_pause', preview.why);
    if (preview.confirm && b['confirmed'] !== true) {
      return fail(409, 'confirm_pause', 'Work runs in this session: confirm to pause it.', {
        preview,
      });
    }
    const account = this.host.account(id);
    const at = Date.now();
    const waits = !now && preview.moment !== 'now';
    const step = preview.step
      ? `${preview.step.tool}: ${preview.step.detail ?? preview.step.tool}`
      : undefined;
    const pause: UsagePause = {
      id: `up_${(0xa0000000000 + ++this.n).toString(16)}`,
      kind: 'manual',
      session: id,
      by: this.host.desktop ? 'Mac' : "Marcus's iPhone",
      background: preview.channel === 'owned' ? background : 'wait',
      ...(waits
        ? {
            pausing: {
              since: at,
              ...(step && preview.moment === 'afterStep' ? { step } : {}),
              ...(preview.step?.since ? { stepSince: preview.step.since } : {}),
              nextTool: preview.moment === 'nextTool',
              now: false,
            },
          }
        : {}),
      account: account.id,
      accountName: account.name,
      window: '',
      label: '',
      pct: 0,
      thresholdPct: 0,
      pausedAt: at,
      resetsAt: 0,
      resumeAt: 0,
      sessions: [
        entry(id, s.name || id.slice(0, 8), s.owned, {
          stopped: false,
          held: preview.run !== undefined,
          ...(preview.runAt ? { runAt: preview.runAt } : {}),
          ...(preview.run ? { run: preview.run } : {}),
          // What waited behind its turn is held (the server takes it back).
          ...(preview.queued ? { messageCount: preview.queued } : {}),
        }),
      ],
      hold: true,
    };
    this.view = { ...this.view, pauses: [pause, ...this.view.pauses] };
    if (!waits) this.settle(pause.id, now);
    else setTimeout(() => this.settle(pause.id, false) && this.changed(), STEP_MS);
    this.changed();
    return json({ paused: this.summaryFor(id) });
  }

  /** A pause by hand reaches its moment: what ran stops (`cut`: its step
   * cut off). False: it is gone. */
  private settle(pauseId: string, cut: boolean): boolean {
    const p = this.active().find((x) => x.id === pauseId);
    const id = p?.session;
    const s = id ? this.host.find(id) : undefined;
    if (!p || !id || !s) return false;
    const working = s.live && (s.status === 'working' || s.status === 'waiting');
    const step = p.pausing?.step;
    const doing = working
      ? [
          cut && step
            ? `the turn it was working on, cut off in the middle of its step “${step}” (check whether that step finished)`
            : 'the turn it was working on',
        ]
      : [];
    if (p.background === 'stop') {
      for (let i = 0; i < s.agents.running + s.agents.workflowsRunning; i++) {
        doing.push(i < s.agents.running ? 'Agent “background agent”' : 'Workflow “workflow”');
      }
    }
    const { pausing: _done, ...rest } = p;
    void _done;
    this.put({
      ...rest,
      pausedAt: Date.now(),
      sessions: p.sessions.map((e) =>
        e.id === id ? { ...e, stopped: doing.length > 0, doing } : e,
      ),
    });
    if (working) {
      this.host.patchSession(id, {
        status: 'idle',
        activity: { kind: 'idle', label: 'Idle' },
        pending: [],
      });
    }
    return true;
  }

  private resumeRoute(id: string): Response {
    const holding = this.active().filter((p) =>
      p.kind === 'manual'
        ? p.session === id
        : p.sessions.some(
            (e) => e.id === id && (e.stopped || e.held) && !e.released && !e.resumedAt,
          ),
    );
    if (!holding.length) return fail(409, 'not_paused', "It isn't paused.");
    let told = false;
    for (const p of holding) {
      const e = p.sessions.find((x) => x.id === id);
      told ||= !!e?.stopped;
      if (p.kind === 'manual') this.end(p.id, 'resumedByHand');
      else {
        this.put({
          ...p,
          sessions: p.sessions.map((x) => (x.id === id ? { ...x, resumedAt: Date.now() } : x)),
        });
      }
    }
    this.changed();
    return json({ session: id, pauses: holding.map((p) => p.id), told });
  }

  // ───────────────────────────────────────────────────────── helpers

  private active(): UsagePause[] {
    return this.view.pauses.filter((p) => !p.ended);
  }

  private manualOf(id: string): UsagePause | undefined {
    return this.active().find((p) => p.kind === 'manual' && p.session === id);
  }

  private put(p: UsagePause): void {
    this.view = { ...this.view, pauses: this.view.pauses.map((x) => (x.id === p.id ? p : x)) };
  }

  private end(id: string, ended: 'resumedByHand' | 'dismissed'): void {
    const p = this.active().find((x) => x.id === id);
    if (!p) return;
    const { pausing: _gone, ...rest } = p;
    void _gone;
    this.put({ ...rest, ended, endedAt: Date.now() });
  }

  /** How the pauses hold session `id`, as its summary says it. */
  private summaryFor(id: string): SessionPaused | undefined {
    const manual = this.manualOf(id);
    if (manual) {
      const e =
        manual.sessions.find((x) => x.id === id) ?? entry(id, id, false, { stopped: false });
      return pausedOf({ pause: manual, session: e });
    }
    let best: SessionPaused | undefined;
    for (const p of this.active()) {
      const e = p.sessions.find((x) => x.id === id);
      if (!e || e.released || e.resumedAt || (!e.stopped && !e.held)) continue;
      const kind = e.stopped ? 'stopped' : 'held';
      if (best && !(best.state === 'held' && kind === 'stopped')) continue;
      best = pausedOf({ pause: p, session: e });
    }
    return best;
  }

  /** Each session's `paused` as the pauses say (`emit`: as frames). */
  private sync(emit = true): void {
    for (const s of this.host.sessions()) {
      const want = this.summaryFor(s.id);
      if (JSON.stringify(want ?? null) === JSON.stringify(s.paused ?? null)) continue;
      if (emit) this.host.patchSession(s.id, { paused: want });
      else s.paused = want;
    }
  }

  private changed(): Response {
    this.sync();
    this.host.broadcast({ t: 'usageGuard' });
    return json(this.view);
  }
}

function entry(
  id: string,
  name: string,
  owned: boolean,
  over: Partial<PausedSession>,
): PausedSession {
  return { id, name, owned, stopped: true, held: false, doing: [], released: false, ...over };
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

function fail(status: number, code: string, message: string, extra: Body = {}): Response {
  return json({ error: { code, message, ...extra } }, status);
}
