import {
  ChatGptAccess,
  PermissionMode,
  PlanUsage,
  PlanWindow,
  SessionSummary,
  SignInBrowser,
} from './models';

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

/** How Claude goes on once ChatGPT's plan is used up. */
export interface ChatGptFallback {
  /** Off: what ChatGPT does waits until its plan opens again. */
  on: boolean;
  model: string;
  /** `null`, or absent: the model's own. (Left out when it is set, it is the
   * default one.) */
  effort?: string | null;
  permissionMode: PermissionMode;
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
  /** The plan is used up for now (absent from an older server), and until
   * when, if OpenAI says it (epoch ms). */
  usedUp?: boolean;
  usedUpUntil?: number;
  /** The plan makes pictures. */
  images?: boolean;
  /** Where a conversation without a project works. */
  folder?: string;
  /** Absent from an older server, where everything waits. */
  fallback?: ChatGptFallback;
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

/** A model ChatGPT offers this person (`GET /api/chatgpt/models`). */
export interface ChatGptModel {
  id: string;
  name: string;
  description: string;
  /** The efforts it takes, in OpenAI's words, the least first. */
  efforts: { id: string; description: string }[];
  defaultEffort: string;
  /** The one Codex takes when none is named. */
  isDefault: boolean;
  /** It can look at pictures. */
  seesPictures: boolean;
}

/** A conversation of the ChatGPT app (`GET /api/chatgpt/conversations`). */
export interface ChatGptConversation {
  id: string;
  name: string;
  cwd: string;
  updatedAt: number;
  /** It is in Mother Claude's list already. */
  here: boolean;
  /** Its folder is on this computer. */
  folderHere: boolean;
}

export interface ChatGptConversations {
  conversations: ChatGptConversation[];
  /** There are more: `after` for the next page. */
  next?: string;
}

/** What is said to it now goes to Claude: its plan is used up, and the desktop
 * wants that. */
export function goesToClaude(v: Pick<ChatGptView, 'usedUp' | 'fallback'> | null): boolean {
  return !!v?.usedUp && !!v.fallback?.on;
}

/** The efforts a model takes, the least first: `id`'s, else (a model this
 * list does not name) every one that a model here takes. */
export function chatGptEfforts(models: readonly ChatGptModel[], id?: string): string[] {
  const own = models.find((m) => m.id === id) ?? (id ? undefined : defaultChatGptModel(models));
  if (own) return own.efforts.map((e) => e.id);
  const all = new Set(models.flatMap((m) => m.efforts.map((e) => e.id)));
  return Object.keys(EFFORTS)
    .filter((e) => all.has(e))
    .concat([...all].filter((e) => !EFFORTS[e]));
}

/** The efforts to offer for a model that may run on another computer, whose
 * models this one does not know. */
export function effortsFor(models: readonly ChatGptModel[], id?: string): string[] {
  const own = chatGptEfforts(models, id);
  return own.length ? own : ['low', 'medium', 'high', 'xhigh'];
}

/** The model Codex takes when none is named. */
export function defaultChatGptModel(models: readonly ChatGptModel[]): ChatGptModel | undefined {
  return models.find((m) => m.isDefault) ?? models[0];
}

/** Whether a session is a ChatGPT conversation. */
export function isChatGpt(s: Pick<SessionSummary, 'assistant'> | null | undefined): boolean {
  return s?.assistant === 'chatgpt';
}

/** Who answers in a session, by name (never translated). */
export function assistantName(s: Pick<SessionSummary, 'assistant'> | null | undefined): string {
  return isChatGpt(s) ? 'ChatGPT' : 'Claude';
}

/** What a ChatGPT conversation may do. English: translated where they are
 * read. */
export const CHATGPT_ACCESS: readonly {
  value: ChatGptAccess;
  label: string;
  hint: string;
  dangerous?: boolean;
}[] = [
  { value: 'read', label: 'Read only', hint: 'Reads this folder, changes nothing' },
  { value: 'folder', label: 'Work in this folder', hint: 'Asks before anything outside it' },
  {
    value: 'full',
    label: 'Full access',
    hint: 'Never asks (dangerous)',
    dangerous: true,
  },
];

/** The efforts OpenAI names, as words; one this build does not know shows
 * as OpenAI names it. English: translated where they are read. */
const EFFORTS: Record<string, string> = {
  none: 'None',
  minimal: 'Minimal',
  low: 'Low',
  medium: 'Medium',
  high: 'High',
  xhigh: 'Extra high',
  max: 'Max',
  ultra: 'Ultra',
  persistent: 'Persistent',
};

/** An effort's English word (its key in the dictionaries, with
 * `||effort`). */
export function chatGptEffort(id: string): string {
  return EFFORTS[id] ?? id;
}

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
  const folder = str(r['folder']);
  const until = r['usedUpUntil'];
  const fallback = normalizeFallback(r['fallback']);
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
    ...(r['usedUp'] === true ? { usedUp: true } : {}),
    ...(typeof until === 'number' ? { usedUpUntil: until } : {}),
    ...(typeof r['images'] === 'boolean' ? { images: r['images'] } : {}),
    ...(folder ? { folder } : {}),
    ...(fallback ? { fallback } : {}),
    ...(signIn ? { signIn } : {}),
    refreshing: r['refreshing'] === true,
    ...(error ? { error } : {}),
  };
}

function normalizeFallback(raw: unknown): ChatGptFallback | null {
  const r = obj(raw);
  const model = str(r?.['model']);
  if (!r || !model) return null;
  const effort = str(r['effort']);
  return {
    on: r['on'] === true,
    model,
    ...(effort ? { effort } : {}),
    permissionMode: (str(r['permissionMode']) ?? 'default') as PermissionMode,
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

/** `{models}` as this build reads them: one without an id is left out. */
export function normalizeChatGptModels(raw: unknown): ChatGptModel[] {
  const list = obj(raw)?.['models'];
  return (Array.isArray(list) ? list : []).flatMap((m) => {
    const r = obj(m);
    const id = str(r?.['id']);
    if (!r || !id) return [];
    const efforts = Array.isArray(r['efforts']) ? r['efforts'] : [];
    return [
      {
        id,
        name: str(r['name']) ?? id,
        description: str(r['description']) ?? '',
        efforts: efforts.flatMap((e) => {
          const effort = str(obj(e)?.['id']);
          return effort ? [{ id: effort, description: str(obj(e)?.['description']) ?? '' }] : [];
        }),
        defaultEffort: str(r['defaultEffort']) ?? '',
        isDefault: r['isDefault'] === true,
        seesPictures: r['seesPictures'] !== false,
      },
    ];
  });
}

/** `{conversations, next?}`: one without an id is left out. */
export function normalizeChatGptConversations(raw: unknown): ChatGptConversations {
  const r = obj(raw);
  const list = r?.['conversations'];
  const next = str(r?.['next']);
  return {
    conversations: (Array.isArray(list) ? list : []).flatMap((c) => {
      const v = obj(c);
      const id = str(v?.['id']);
      if (!v || !id) return [];
      const updatedAt = v['updatedAt'];
      return [
        {
          id,
          name: str(v['name']) ?? id.slice(0, 8),
          cwd: str(v['cwd']) ?? '',
          updatedAt: typeof updatedAt === 'number' ? updatedAt : 0,
          here: v['here'] === true,
          folderHere: v['folderHere'] === true,
        },
      ];
    }),
    ...(next ? { next } : {}),
  };
}
