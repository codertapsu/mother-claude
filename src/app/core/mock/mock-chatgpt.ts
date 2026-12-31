// Dev-only: ChatGPT for `?mock=1` (docs/CHATGPT.md): `/api/chatgpt*` and its
// conversations on the session routes. Found in the ChatGPT app and turned
// on with a Plus plan; `?mockchatgpt=` shows the other states (`missing`,
// `off`, `signedOut`, `tooOld`). A sign-in finishes by itself after a moment.
// The demo has one conversation, with a picture and a question of its own.
// Never bundled in production builds.

import type { ChatGptFallback, ChatGptState } from '../chatgpt';
import type { ControlCaps, PendingItem, SessionSummary, UiEvent } from '../models';
import { urlParam } from '../platform';
import { ev, ownedCaps, toPreview } from './fixtures';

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

const START = urlParam('mockchatgpt') ?? 'ready';
/** `?mockusedup=1`: ChatGPT's plan is used up until then, and Claude goes on. */
export const USED_UP = urlParam('mockusedup') ? Date.now() + 3.6 * H : null;

const MODELS = [
  {
    id: 'gpt-6.3-astra',
    name: 'GPT-6.3-Astra',
    description: 'For complex work and long tasks',
    efforts: ['low', 'medium', 'high', 'xhigh', 'ultra'],
    defaultEffort: 'medium',
    isDefault: true,
  },
  {
    id: 'gpt-6-luna',
    name: 'GPT-6-Luna',
    description: 'Fast and light',
    efforts: ['low', 'medium', 'high'],
    defaultEffort: 'low',
    isDefault: false,
  },
].map((m) => ({
  ...m,
  seesPictures: true,
  efforts: m.efforts.map((id) => ({ id, description: '' })),
}));

const M = 60_000;

/** The ChatGPT app's own conversations. */
function appConversations(now: number): {
  id: string;
  name: string;
  cwd: string;
  updatedAt: number;
  folderHere: boolean;
}[] {
  return [
    {
      id: 's-app-names',
      name: 'Names for the spring release',
      cwd: '/Users/marcus/dev/marketing-site',
      updatedAt: now - 3 * H,
      folderHere: true,
    },
    {
      id: 's-app-faq',
      name: 'Rewrite the FAQ in plain words',
      cwd: '/Users/marcus/dev/docs-site',
      updatedAt: now - 26 * H,
      folderHere: true,
    },
    {
      id: 's-app-old',
      name: 'Banner ideas',
      cwd: '/Volumes/Old/banners',
      updatedAt: now - 400 * H,
      folderHere: false,
    },
  ];
}

export function chatGptCaps(open = true): ControlCaps {
  return {
    ...ownedCaps(),
    setMode: 'none',
    slashCommands: false,
    stopTask: false,
    fork: true,
    lifecycle: { stop: open, respawn: false, rm: true },
    setUltracode: false,
    setThinking: false,
  };
}

/** A ChatGPT conversation as the server shows one. */
export function chatGptSession(
  now: number,
  over: Partial<SessionSummary> & Pick<SessionSummary, 'id'>,
): SessionSummary {
  const cwd = over.cwd ?? '/Users/marcus/dev/marketing-site';
  return {
    name: 'ChatGPT',
    assistant: 'chatgpt',
    access: 'folder',
    projectName: cwd.split('/').filter(Boolean).pop() ?? 'project',
    cwd,
    surface: 'chatgpt',
    owned: true,
    live: true,
    status: 'idle',
    activity: { kind: 'idle', label: 'Idle' },
    model: { id: 'gpt-6.3-astra', label: 'GPT-6.3-Astra', contextWindow: 272_000 },
    effort: 'medium',
    usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
    messageCount: 0,
    agents: { running: 0, total: 0, workflowsRunning: 0, backgroundRunning: 0 },
    queued: 0,
    pending: [],
    control: chatGptCaps(),
    startedAt: now,
    lastActivityAt: now,
    ...over,
  };
}

/** The demo's conversation: a post, a picture, and a file it wants to
 * change outside its folder. */
function demo(now: number): { session: SessionSummary; events: UiEvent[]; card: PendingItem } {
  const id = 's-chatgpt';
  const card: PendingItem = {
    id: 'req-chatgpt-1',
    sessionId: id,
    kind: 'permission',
    source: 'chatgpt',
    toolName: 'Edit',
    title: 'ChatGPT wants to change 2 files',
    detail: '/Users/marcus/dev/announcements/2026-12.md\n/Users/marcus/dev/announcements/index.md',
    input: {
      file_path: '/Users/marcus/dev/announcements/2026-12.md',
      files: [
        '/Users/marcus/dev/announcements/2026-12.md',
        '/Users/marcus/dev/announcements/index.md',
      ],
      changes: [
        {
          path: '/Users/marcus/dev/announcements/2026-12.md',
          hunks: [
            { oldStart: 0, newStart: 1, lines: ['+# Faster search', '+', '+Results as you type.'] },
          ],
        },
        {
          path: '/Users/marcus/dev/announcements/index.md',
          hunks: [
            { oldStart: 3, newStart: 3, lines: [' ## 2026', '+- [Faster search](2026-12.md)'] },
          ],
        },
      ],
      description: 'The post belongs with the other announcements.',
    },
    suggestions: [],
    dangerous: false,
    answerable: true,
    createdAt: now - 40_000,
    grant: {
      kind: 'tool',
      tool: 'Edit',
      patterns: 'path',
      suggested: [],
      session: id,
      sessionName: 'Post about the faster search',
      project: '/Users/marcus/dev/marketing-site',
      projectName: 'marketing-site',
    },
  };
  const picture = `/api/sessions/${id}/pictures/turn_1/ig_1/0`;
  return {
    session: chatGptSession(now, {
      id,
      name: 'Post about the faster search',
      title: 'Post about the faster search',
      status: 'waiting',
      activity: {
        kind: 'waiting',
        label: 'Waiting for approval',
        tool: 'Edit',
        since: now - 40_000,
      },
      usage: { input: 14_000, output: 2_100, cacheRead: 38_000, cacheWrite: 0, thinking: 900 },
      context: { used: 16_100, window: 272_000, pct: 6 },
      messageCount: 4,
      startedAt: now - 9 * M,
      lastActivityAt: now - 40_000,
      lastPrompt: 'Put it with our other announcements too.',
      lastMessage: 'Here is the post and a picture for it.',
      pending: [toPreview(card)],
    }),
    events: [
      ev('g0', now - 9 * M, 'user', 'prompt', {
        text: 'Write a short post about the faster search, with a picture. Warm, no hype.',
      }),
      ev('g1', now - 8 * M, 'assistant', 'thinking', {
        text: 'A friendly post of two or three sentences and one flat illustration.',
      }),
      ev('g2', now - 8 * M, 'assistant', 'tool', {
        tool: {
          id: 'ig_1',
          name: 'ImageGeneration',
          summary: 'A magnifying glass over neat rows of notes, flat, soft colours',
          input: { prompt: 'A magnifying glass over neat rows of notes, flat, soft colours' },
        },
      }),
      ev('g3', now - 7 * M, 'user', 'result', { result: { toolUseId: 'ig_1', isError: false } }),
      ev('g4', now - 7 * M, 'assistant', 'image', {
        image: { mediaType: 'image/png', ref: picture },
      }),
      ev('g5', now - 7 * M, 'assistant', 'text', {
        text: 'Here is the post and a picture for it.\n\n**Search now keeps up with you.** Results appear while you type, and the note you opened last comes first.',
      }),
      ev('g6', now - M, 'user', 'prompt', { text: 'Put it with our other announcements too.' }),
    ],
    card,
  };
}

const idle = (): Pick<SessionSummary, 'status' | 'activity'> => ({
  status: 'idle',
  activity: { kind: 'idle', label: 'Idle' },
});

/** What the mock's backend does for these conversations. */
export interface ChatGptHost {
  changed(): void;
  add(s: SessionSummary, events: UiEvent[], card?: PendingItem): void;
  find(id: string): SessionSummary | undefined;
  patch(id: string, change: Partial<SessionSummary>): void;
  remove(id: string): void;
}

export class MockChatGpt {
  private state: ChatGptState = START as ChatGptState;
  private fetchedAt = Date.now() - 90_000;
  private signIn: { state: string; startedAt: number; link?: string } | null = null;
  private fallback: ChatGptFallback = {
    on: true,
    model: 'opus',
    effort: 'max',
    permissionMode: 'bypassPermissions',
  };

  constructor(
    private readonly desktop: boolean,
    private readonly host: ChatGptHost,
  ) {}

  /** The demo page has a conversation to look at. */
  showDemo(): void {
    if (!this.ready) return;
    const d = demo(Date.now());
    if (!USED_UP) return this.host.add(d.session, d.events, d.card);
    const wentOn = { session: 's-claude', at: Date.now(), until: USED_UP, now: true };
    this.host.add({ ...d.session, ...idle(), pending: [], wentOn }, d.events);
  }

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
            ...(USED_UP ? { usedUp: true, usedUpUntil: USED_UP } : {}),
            usage: {
              available: true,
              windows: [
                USED_UP
                  ? { key: 'five_hour', label: '5 hours', pct: 100, resetsAt: USED_UP }
                  : { key: 'five_hour', label: '5 hours', pct: 22, resetsAt: now + 2.5 * H },
                { key: 'seven_day', label: 'Weekly', pct: 41, resetsAt: now + 90 * H },
              ],
              fetchedAt: this.fetchedAt,
              source: 'live',
              refreshing: false,
              intervalSecs: 0,
            },
          }
        : {}),
      fallback: this.fallback,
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
        const { enabled, fallback } = body as { enabled?: boolean; fallback?: ChatGptFallback };
        if (fallback) this.fallback = fallback;
        if (enabled !== undefined) this.set(enabled ? 'ready' : 'off');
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
        this.host.changed();
        return json({ signIn: this.signIn }, 202);
      }
      case 'GET /chatgpt/models':
        return json({ models: MODELS });
      case 'POST /chatgpt/sign-in/open':
        return desktopOnly() ?? json({ signIn: this.signIn });
      case 'DELETE /chatgpt/sign-in': {
        const no = desktopOnly();
        if (no) return no;
        if (this.signIn) this.signIn = { ...this.signIn, state: 'cancelled', link: undefined };
        this.host.changed();
        return json({ signIn: this.signIn });
      }
      default:
        return null;
    }
  }

  /** `GET /chatgpt/conversations`, and bringing one in. */
  conversations(path: string, q: string, method: string, body: unknown): Response | null {
    const now = Date.now();
    if (path === '/chatgpt/conversations' && method === 'GET') {
      const found = appConversations(now).filter((c) =>
        c.name.toLowerCase().includes(q.trim().toLowerCase()),
      );
      return json({
        conversations: found.map((c) => ({ ...c, here: !!this.host.find(c.id) })),
      });
    }
    const id = /^\/chatgpt\/conversations\/([^/]+)\/bring$/.exec(path)?.[1];
    const c = appConversations(now).find((x) => x.id === id);
    if (!c || method !== 'POST') return null;
    const folder = (body as { folder?: string }).folder;
    if (!c.folderHere && !folder) {
      return json(
        {
          error: {
            code: 'folder_elsewhere',
            message: `${c.cwd} is not on this computer. Choose the folder it works in here.`,
            recorded: c.cwd,
          },
        },
        409,
      );
    }
    this.host.add(
      chatGptSession(now, { id: c.id, name: c.name, title: c.name, cwd: folder ?? c.cwd }),
      [ev(`${c.id}-0`, c.updatedAt, 'user', 'prompt', { text: c.name })],
    );
    return json({ id: c.id }, 201);
  }

  /** `POST /sessions {assistant: 'chatgpt'}`. */
  spawn(body: { cwd?: string; prompt?: string; model?: string; effort?: string; access?: string }) {
    const now = Date.now();
    const id = `s-gpt-${now}`;
    const model = MODELS.find((m) => m.id === body.model) ?? MODELS[0];
    this.host.add(
      chatGptSession(now, {
        id,
        cwd: body.cwd,
        name: body.prompt?.slice(0, 60) || 'ChatGPT',
        access: (body.access ?? 'folder') as SessionSummary['access'],
        model: { id: model.id, label: model.name },
        effort: body.effort ?? model.defaultEffort,
        ...(body.prompt
          ? {
              status: 'working' as const,
              activity: { kind: 'thinking' as const, label: 'Writing', since: now },
              lastPrompt: body.prompt,
            }
          : {}),
      }),
      body.prompt ? [ev(`${id}-p`, now, 'user', 'prompt', { text: body.prompt })] : [],
    );
    return { id };
  }

  /** What differs from a Claude session on the session routes; null: as one. */
  sessionRoute(s: SessionSummary, sub: string, method: string, body: unknown): Response | null {
    const b = (body ?? {}) as { access?: string; model?: string; effort?: string };
    const ok = () => json({ ok: true });
    if (sub.startsWith('pictures/')) {
      return method === 'POST'
        ? json({
            path: `${s.cwd}/pictures/a-magnifying-glass.png`,
            file: 'pictures/a-magnifying-glass.png',
          })
        : picture();
    }
    if (method !== 'POST') return null;
    switch (sub) {
      case 'access':
        if (b.access === 'full' && !this.desktop) {
          return err(403, 'dangerous_blocked', 'Full access is restricted to the desktop app.');
        }
        this.host.patch(s.id, { access: b.access as SessionSummary['access'] });
        return ok();
      case 'model': {
        const m = MODELS.find((x) => x.id === b.model);
        if (m) this.host.patch(s.id, { model: { id: m.id, label: m.name } });
        return ok();
      }
      case 'effort':
        this.host.patch(s.id, { effort: b.effort });
        return ok();
      case 'stop':
        this.host.patch(s.id, {
          live: false,
          status: 'ended',
          activity: { kind: 'ended', label: 'Ended' },
          control: chatGptCaps(false),
        });
        return ok();
      case 'rm':
        this.host.remove(s.id);
        return ok();
      default:
        return null;
    }
  }

  private set(state: ChatGptState): void {
    this.state = state;
    this.host.changed();
  }
}

/** A picture as ChatGPT draws one, near enough. */
function picture(): Response {
  const rows = [70, 105, 140, 175, 210]
    .map((y) => `<rect x="60" y="${y}" width="280" height="18" rx="9" fill="#ffd9b0"/>`)
    .join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="300"><rect width="480" height="300" fill="#fff4e6"/>${rows}<circle cx="310" cy="150" r="62" fill="#ffffffcc" stroke="#e8590c" stroke-width="12"/><path d="M356 196l46 46" stroke="#e8590c" stroke-width="16" stroke-linecap="round"/></svg>`;
  return new Response(svg, { status: 200, headers: { 'content-type': 'image/svg+xml' } });
}
