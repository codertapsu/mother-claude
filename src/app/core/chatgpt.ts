import { SignInBrowser, PlanUsage, PlanWindow } from './models';

/**
 * ChatGPT on this computer (docs/CHATGPT.md): found or not, turned on or
 * not, who is signed in, the plan and its windows. `GET /api/chatgpt`
 * answers this view; `{t:'chatgpt'}` says it changed. Read tolerantly: a
 * newer server may add more.
 */

export type ChatGptState =
  'missing' | 'tooOld' | 'broken' | 'off' | 'checking' | 'signedOut' | 'ready' | 'failed';

export interface ChatGptAccount {
  email?: string;
  /** OpenAI's name of the plan: `plus`, `pro`, `free`, …. */
  plan?: string;
  /** The ChatGPT workspace, when one is selected. */
  workspace?: string;
}

export interface ChatGptSignIn {
  state: 'waiting' | 'done' | 'failed' | 'cancelled';
  startedAt: number;
  /** The page (the desktop only, while it waits). */
  link?: string;
  error?: string;
}

export interface ChatGptView {
  enabled: boolean;
  state: ChatGptState;
  /** Codex's version, and the oldest that is spoken to. */
  version?: string;
  minVersion: string;
  /** Where Codex is from: the ChatGPT app, the `codex` command, or named. */
  place?: 'app' | 'command' | 'setting';
  account?: ChatGptAccount;
  usage?: PlanUsage;
  /** The plan makes pictures. */
  images?: boolean;
  signIn?: ChatGptSignIn;
  refreshing: boolean;
  /** Why it cannot be used, or what the last check failed with. */
  error?: string;
}

/** `{t:'chatgpt', what}`: refetch what it names. */
export interface ChatGptFrame {
  t: 'chatgpt';
  what: string;
}

/** The browsers its sign-in page may open in. */
export type ChatGptBrowser = SignInBrowser;

const STATES: readonly ChatGptState[] = [
  'missing',
  'tooOld',
  'broken',
  'off',
  'checking',
  'signedOut',
  'ready',
  'failed',
];
const SIGN_IN_STATES: readonly ChatGptSignIn['state'][] = [
  'waiting',
  'done',
  'failed',
  'cancelled',
];
/** The only places its sign-in may lead (and their subdomains). */
const SIGN_IN_HOSTS = ['openai.com', 'chatgpt.com'];

function obj(v: unknown): Record<string, unknown> | null {
  return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
}

function str(v: unknown): string | undefined {
  return typeof v === 'string' && v.trim() ? v.trim() : undefined;
}

/** An `https` link to OpenAI's own pages, else undefined. */
export function safeOpenAiUrl(raw: unknown): string | undefined {
  const text = str(raw);
  if (!text) return undefined;
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return undefined;
  }
  if (url.protocol !== 'https:' || url.username || url.password) return undefined;
  const host = url.hostname.toLowerCase();
  return SIGN_IN_HOSTS.some((h) => host === h || host.endsWith(`.${h}`)) ? text : undefined;
}

function normalizeWindows(raw: unknown): PlanWindow[] {
  const out: PlanWindow[] = [];
  for (const w of Array.isArray(raw) ? raw : []) {
    const r = obj(w);
    const key = str(r?.['key']);
    const pct = r?.['pct'];
    if (!r || !key || typeof pct !== 'number' || !Number.isFinite(pct)) continue;
    const resetsAt = r['resetsAt'];
    out.push({
      key,
      label: str(r['label']) ?? key,
      pct,
      ...(typeof resetsAt === 'number' ? { resetsAt } : {}),
    });
  }
  return out;
}

function normalizeUsage(raw: unknown): PlanUsage | undefined {
  const r = obj(raw);
  if (!r) return undefined;
  const windows = normalizeWindows(r['windows']);
  const fetchedAt = r['fetchedAt'];
  return {
    available: r['available'] !== false && windows.length > 0,
    windows,
    ...(typeof fetchedAt === 'number' ? { fetchedAt } : {}),
    refreshing: r['refreshing'] === true,
    intervalSecs: 0,
  };
}

function normalizeSignIn(raw: unknown): ChatGptSignIn | undefined {
  const r = obj(raw);
  const state = SIGN_IN_STATES.find((s) => s === r?.['state']);
  if (!r || !state) return undefined;
  const link = safeOpenAiUrl(r['link']);
  const error = str(r['error']);
  const startedAt = r['startedAt'];
  return {
    state,
    startedAt: typeof startedAt === 'number' ? startedAt : 0,
    ...(link ? { link } : {}),
    ...(error ? { error } : {}),
  };
}

/** The server's answer, or null when it is none (an older server). */
export function normalizeChatGpt(raw: unknown): ChatGptView | null {
  const r = obj(raw);
  const state = STATES.find((s) => s === r?.['state']);
  if (!r || !state) return null;
  const account = obj(r['account']);
  const email = str(account?.['email']);
  const plan = str(account?.['plan']);
  const workspace = str(account?.['workspace']);
  const usage = normalizeUsage(r['usage']);
  const signIn = normalizeSignIn(r['signIn']);
  const place = (['app', 'command', 'setting'] as const).find((p) => p === r['place']);
  const version = str(r['version']);
  const error = str(r['error']);
  return {
    enabled: r['enabled'] === true,
    state,
    minVersion: str(r['minVersion']) ?? '',
    ...(version ? { version } : {}),
    ...(place ? { place } : {}),
    ...(account
      ? {
          account: {
            ...(email ? { email } : {}),
            ...(plan ? { plan } : {}),
            ...(workspace ? { workspace } : {}),
          },
        }
      : {}),
    ...(usage ? { usage } : {}),
    ...(typeof r['images'] === 'boolean' ? { images: r['images'] } : {}),
    ...(signIn ? { signIn } : {}),
    refreshing: r['refreshing'] === true,
    ...(error ? { error } : {}),
  };
}

/** The plans' own names (never translated). */
const PLANS: Record<string, string> = {
  free: 'Free',
  go: 'Go',
  plus: 'Plus',
  pro: 'Pro',
  prolite: 'Pro Lite',
  promax: 'Pro Max',
  team: 'Team',
  business: 'Business',
  enterprise: 'Enterprise',
  edu: 'Edu',
};

/** `plus` → "Plus"; one this build does not know, as OpenAI names it. */
export function chatGptPlan(plan: string | undefined): string {
  if (!plan) return '';
  return PLANS[plan] ?? plan.charAt(0).toUpperCase() + plan.slice(1).replace(/_/g, ' ');
}
