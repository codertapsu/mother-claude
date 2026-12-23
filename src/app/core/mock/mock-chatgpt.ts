// Dev-only: ChatGPT for `?mock=1` (docs/CHATGPT.md): `/api/chatgpt*`. Found
// in the ChatGPT app and turned on with a Plus plan; `?mockchatgpt=` shows
// the other states (`missing`, `off`, `signedOut`, `tooOld`). A sign-in
// finishes by itself after a moment. Never bundled in production builds.

import type { ChatGptState } from '../chatgpt';

const H = 3_600_000;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function err(status: number, code: string, message: string): Response {
  return json({ error: { code, message } }, status);
}

const START = new URLSearchParams(globalThis.location?.search ?? '').get('mockchatgpt') ?? 'ready';

export class MockChatGpt {
  private state: ChatGptState = START as ChatGptState;
  private fetchedAt = Date.now() - 90_000;
  private signIn: { state: string; startedAt: number; link?: string } | null = null;

  constructor(
    private readonly desktop: boolean,
    private readonly changed: () => void,
  ) {}

  /** A conversation can start. */
  get ready(): boolean {
    return this.state === 'ready';
  }

  view(): object {
    const now = Date.now();
    const found = this.state !== 'missing';
    return {
      enabled: !['missing', 'off', 'tooOld'].includes(this.state),
      state: this.state,
      minVersion: '0.180.0',
      ...(found ? { version: this.state === 'tooOld' ? '0.150.2' : '0.180.0', place: 'app' } : {}),
      ...(this.state === 'ready'
        ? {
            account: { email: 'marcus@example.com', plan: 'plus' },
            images: true,
            usage: {
              available: true,
              windows: [
                { key: 'five_hour', label: '5 hours', pct: 22, resetsAt: now + 2.5 * H },
                { key: 'seven_day', label: 'Weekly', pct: 41, resetsAt: now + 90 * H },
              ],
              fetchedAt: this.fetchedAt,
              source: 'live',
              refreshing: false,
              intervalSecs: 0,
            },
          }
        : {}),
      ...(this.signIn && this.desktop ? { signIn: this.signIn } : {}),
      refreshing: false,
      ...(this.state === 'missing'
        ? { error: 'ChatGPT is not installed on this computer.' }
        : this.state === 'tooOld'
          ? {
              error:
                'Codex 0.150.2 is too old: Mother Claude needs 0.180.0. Update the ChatGPT app.',
            }
          : {}),
    };
  }

  /** `/chatgpt*`; null for a path that is not one of these. */
  handle(path: string, method: string, body: unknown): Response | null {
    if (path !== '/chatgpt' && !path.startsWith('/chatgpt/')) return null;
    const desktopOnly = () =>
      this.desktop ? null : err(403, 'desktop_only', 'Only the desktop app can do this.');
    switch (`${method} ${path}`) {
      case 'GET /chatgpt':
        return json(this.view());
      case 'POST /chatgpt/refresh':
        this.fetchedAt = Date.now();
        return json(this.view());
      case 'PUT /chatgpt': {
        const no = desktopOnly();
        if (no) return no;
        this.set((body as { enabled?: unknown }).enabled === true ? 'ready' : 'off');
        return json(this.view());
      }
      case 'POST /chatgpt/sign-in': {
        const no = desktopOnly();
        if (no) return no;
        this.signIn = {
          state: 'waiting',
          startedAt: Date.now(),
          link: 'https://auth.openai.com/oauth/authorize?state=mock',
        };
        setTimeout(() => {
          if (this.signIn?.state !== 'waiting') return;
          this.signIn = { state: 'done', startedAt: this.signIn.startedAt };
          this.set('ready');
        }, 4_000);
        this.changed();
        return json({ signIn: this.signIn }, 202);
      }
      case 'POST /chatgpt/sign-in/open':
        return desktopOnly() ?? json({ signIn: this.signIn });
      case 'DELETE /chatgpt/sign-in': {
        const no = desktopOnly();
        if (no) return no;
        if (this.signIn) this.signIn = { ...this.signIn, state: 'cancelled', link: undefined };
        this.changed();
        return json({ signIn: this.signIn });
      }
      default:
        return null;
    }
  }

  private set(state: ChatGptState): void {
    this.state = state;
    this.changed();
  }
}
