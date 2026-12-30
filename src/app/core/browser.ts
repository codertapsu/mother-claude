// The browser extension (docs/BROWSER.md): what `GET /api/browser` and
// `/api/browser/*` answer, and the small pure helpers the Browser page and
// the approval card share. One code path for the desktop and the phone.

import { tr } from './i18n/i18n';

/** What a session may do on a site. */
export type SiteMode = 'off' | 'read' | 'act';

export const SITE_MODES: SiteMode[] = ['off', 'read', 'act'];

/** The kind of approval a standing grant skips on one origin. */
export type GrantAction =
  'eval' | 'upload' | 'navigate' | 'act' | 'secretForm' | 'burst' | 'secrets' | 'publish';

export const GRANT_ACTIONS: GrantAction[] = [
  'eval',
  'upload',
  'navigate',
  'act',
  'secretForm',
  'burst',
  'secrets',
  'publish',
];

export interface BrowserInfo {
  name: string;
  version: string;
}

/** A paired browser, with its connection right now. */
export interface PairedBrowser {
  id: string;
  name: string;
  browser: BrowserInfo;
  extensionVersion: string;
  /** The pinned extension (`chrome-extension://<id>`). */
  origin: string;
  createdAt: number;
  lastSeenAt?: number;
  revoked: boolean;
  revokedAt?: number;
  connected: boolean;
  connectedAt?: number;
  lastActiveAt?: number;
  capabilities?: Record<string, unknown> | null;
  /** Optional permissions the user granted (`debugger`, site patterns). */
  permissions?: string[];
  pinned?: boolean;
}

export interface BrowserSettings {
  defaultMode: SiteMode;
  screenshots: boolean;
  actionsPerMinute: number;
  pinnedBrowser?: string | null;
  uploadFolders: string[];
}

/** One site's own mode (`*` is every other site). */
export interface SiteEntry {
  origin: string;
  mode: SiteMode;
  /** Its sensitive category (`payment`, `banking`, `identity`). */
  sensitive?: string | null;
}

export interface SensitiveSite {
  domain: string;
  category: string;
}

export interface BrowserGrant {
  id: string;
  action: GrantAction | string;
  origin: string;
  createdAt: number;
  createdBy?: string;
}

/** A session acting in a browser (its tab group). */
export interface BrowserLease {
  id: string;
  session: string;
  title: string;
  browser: string;
  color: string;
  groupId?: number;
  openedAt: number;
  lastUsed: number;
  activeTab?: number;
  connected: boolean;
}

/** The Browser page's rows: one per session, with its lease in each
 * browser it works in (the most recently used first; so are the rows). */
export function leasesBySession(
  leases: readonly BrowserLease[],
): { session: string; leases: BrowserLease[] }[] {
  const by = new Map<string, BrowserLease[]>();
  for (const l of leases) by.set(l.session, [...(by.get(l.session) ?? []), l]);
  const latest = (ls: BrowserLease[]) => Math.max(...ls.map((l) => l.lastUsed));
  return [...by.entries()]
    .map(([session, ls]) => ({
      session,
      leases: [...ls].sort((a, b) => b.lastUsed - a.lastUsed),
    }))
    .sort((a, b) => latest(b.leases) - latest(a.leases));
}

/** Chrome's tab group colours, as a swatch shows them. */
export const GROUP_COLORS: Readonly<Record<string, string>> = {
  blue: '#1a73e8',
  green: '#1e8e3e',
  purple: '#a142f4',
  orange: '#fa903e',
  cyan: '#007b83',
  pink: '#d01884',
  yellow: '#f9ab00',
  red: '#d93025',
  grey: '#5f6368',
};

/** One tab of a session's groups: the browser it is in, its title and
 * address (origin and path, never a query), whether it is in a private
 * (incognito, InPrivate) window and whether it is the one the session acts
 * in. `tabId` is the session's own id for it, apart across browsers. */
export interface SessionTab {
  tabId: number;
  /** The paired browser's id, and its name. */
  browser: string;
  browserName: string;
  title?: string;
  url: string;
  active: boolean;
  private?: boolean;
}

/** A session's lease in one browser: its tab groups there. */
export interface SessionLease {
  browser: string;
  browserName: string;
  color: string;
  connected: boolean;
  openedAt: number;
  lastUsed: number;
}

/** `GET /api/sessions/{id}/browser`: the browsers a session acts in (the
 * one its commands without a tab go to first, also as `lease`), its tabs in
 * all of them, and the Stop that holds it (each null when there is none). */
export interface SessionBrowserView {
  lease: SessionLease | null;
  leases: SessionLease[];
  tabs: SessionTab[];
  stop: { browser: string; browserName: string; at: number; until: number; by: string } | null;
}

/** A session's tabs by browser, in the order of its leases (a tab whose
 * lease is gone comes last, under its own browser). */
export function tabsByBrowser(
  v: SessionBrowserView,
): { lease: SessionLease; tabs: SessionTab[] }[] {
  const out = v.leases.map((lease) => ({
    lease,
    tabs: v.tabs.filter((t) => t.browser === lease.browser),
  }));
  for (const t of v.tabs) {
    if (out.some((g) => g.lease.browser === t.browser)) continue;
    out.push({
      lease: {
        browser: t.browser,
        browserName: t.browserName,
        color: '',
        connected: false,
        openedAt: 0,
        lastUsed: 0,
      },
      tabs: v.tabs.filter((x) => x.browser === t.browser),
    });
  }
  return out;
}

/** `GET /api/sessions/{id}/browser` as the server sent it, read field by
 * field. */
export function normalizeSessionBrowser(v: unknown): SessionBrowserView {
  const o = (v && typeof v === 'object' ? v : {}) as Record<string, unknown>;
  const rec = (x: unknown) => (x && typeof x === 'object' ? (x as Record<string, unknown>) : null);
  const str = (x: unknown) => (typeof x === 'string' ? x : '');
  const num = (x: unknown) => (typeof x === 'number' && Number.isFinite(x) ? x : 0);
  const lease = (x: Record<string, unknown>): SessionLease => ({
    browser: str(x['browser']),
    browserName: str(x['browserName']) || str(x['browser']),
    color: str(x['color']),
    connected: x['connected'] === true,
    openedAt: num(x['openedAt']),
    lastUsed: num(x['lastUsed']),
  });
  const l = rec(o['lease']);
  const st = rec(o['stop']);
  const tabs = Array.isArray(o['tabs']) ? o['tabs'] : [];
  // A computer on an older Mother Claude sends `lease` alone.
  const leases = Array.isArray(o['leases'])
    ? o['leases'].map(rec).filter((x): x is Record<string, unknown> => !!x)
    : l
      ? [l]
      : [];
  const first = leases[0] ?? l;
  const firstBrowser = first ? str(first['browser']) : '';
  const firstName = first ? str(first['browserName']) || firstBrowser : '';
  return {
    lease: first ? lease(first) : null,
    leases: leases.map(lease),
    tabs: tabs
      .map(rec)
      .filter((t): t is Record<string, unknown> => !!t && typeof t['tabId'] === 'number')
      .map((t) => {
        const browser = str(t['browser']) || firstBrowser;
        const browserName =
          str(t['browserName']) || (browser === firstBrowser ? firstName : browser);
        return {
          tabId: t['tabId'] as number,
          browser,
          browserName,
          ...(str(t['title']) ? { title: str(t['title']) } : {}),
          url: str(t['url']),
          active: t['active'] === true,
          ...(t['private'] === true ? { private: true } : {}),
        };
      }),
    stop: st
      ? {
          browser: str(st['browser']),
          browserName: str(st['browserName']) || str(st['browser']),
          at: num(st['at']),
          until: num(st['until']),
          by: str(st['by']),
        }
      : null,
  };
}

/** A session the user stopped (refused until `until`, unless resumed). */
export interface BrowserStop {
  session: string;
  browser: string;
  at: number;
  until: number;
  by: string;
}

/** A browser action waiting for approval (a pending item). */
export interface BrowserApproval {
  id: string;
  browser: string;
  lease: string;
  session: string;
  summary: string;
  detail?: string;
  createdAt: number;
}

/** `GET /api/browser`. */
export interface BrowserOverview {
  browsers: PairedBrowser[];
  settings: BrowserSettings;
  sites: SiteEntry[];
  sensitive: SensitiveSite[];
  grants: BrowserGrant[];
  leases: BrowserLease[];
  stops: BrowserStop[];
  approvals: BrowserApproval[];
  pairing: { liveCodes: number };
  /** Where the extension connects (`ws://127.0.0.1:6725/ws/browser`). */
  endpoint: string;
}

/** `POST /api/browser/pair`. */
export interface BrowserPairCode {
  code: string;
  /** `ABCD-EFGH`. */
  display: string;
  expiresAt: number;
  ttlSec: number;
}

/** One action in the activity log (never a value or a page's content). */
export interface BrowserActivity {
  at: number;
  session: string;
  tool: string;
  action?: string;
  origin?: string;
  /** `scheme://host/path`, never the query. */
  page?: string;
  outcome: string;
  code?: string;
  approved?: boolean;
  ms?: number;
  browser?: string;
}

/** `PUT /api/browser/settings` (only what changes). */
export interface BrowserSettingsPatch {
  defaultMode?: SiteMode;
  screenshots?: boolean;
  actionsPerMinute?: number;
  /** `''` unpins. */
  pinnedBrowser?: string;
  uploadFolders?: string[];
}

// The labels below are English and translated where they are read
// (`tr(MODE_LABELS[m])`, `grantLabel`, `activityText`, `outcomeBadge`).

export const MODE_LABELS: Record<SiteMode, string> = {
  off: 'Off',
  read: 'Read',
  act: 'Act',
};

export const MODE_HINTS: Record<SiteMode, string> = {
  off: 'Sessions cannot open or see it',
  read: 'Sessions may read it, not act',
  act: 'Sessions may read and act (risky steps still ask)',
};

export const GRANT_LABELS: Record<GrantAction, string> = {
  eval: 'run scripts',
  upload: 'upload files',
  navigate: 'open this sensitive site',
  act: 'act on this sensitive site',
  secretForm: 'fill and submit forms with password or card fields',
  burst: 'go over the per-minute limit',
  secrets: 'read or change cookies and site storage',
  publish: 'publish and send in your name',
};

export function grantLabel(action: string): string {
  const label = GRANT_LABELS[action as GrantAction];
  return label ? tr(label) : action;
}

/** A host name or address a site can have (after the URL parser's own
 * normalisation: lower case, IDN in punycode, IPv6 in brackets). */
const HOST = /^(?:[a-z0-9-]+\.)*[a-z0-9-]+\.?$|^\[[0-9a-f:.]+\]$/i;

/**
 * A site key as the server will store it, or null when it cannot be one
 * (`*`, an origin, a wildcard `https://*.example.com`). The server is the
 * judge; this keeps obvious mistakes out of a request.
 */
export function normalizeSite(input: string): string | null {
  const raw = input.trim();
  if (raw === '*') return '*';
  const withScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : `https://${raw}`;
  const wildcard = /^(https?):\/\/\*\.(.+)$/i.exec(withScheme);
  try {
    if (wildcard) {
      const u = new URL(`${wildcard[1]}://${wildcard[2]}`);
      if (!u.hostname.includes('.')) return null;
      return `${u.protocol}//*.${u.host}`.toLowerCase();
    }
    const u = new URL(withScheme);
    if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
    if (!HOST.test(u.hostname)) return null;
    return `${u.protocol}//${u.host}`.toLowerCase();
  } catch {
    return null;
  }
}

/** The host of an origin or URL (for labels). */
export function hostOf(originOrUrl: string | undefined): string {
  if (!originOrUrl) return '';
  try {
    return new URL(originOrUrl).host;
  } catch {
    return originOrUrl.replace(/^[a-z]+:\/\//i, '').split('/')[0];
  }
}

/** The sensitive category of a host, from the server's list. */
export function sensitiveCategory(originOrUrl: string, list: SensitiveSite[]): string | undefined {
  const host = hostOf(originOrUrl).split(':')[0].toLowerCase().replace(/\.$/, '');
  return list.find((s) => host === s.domain || host.endsWith(`.${s.domain}`))?.category;
}

/** Raising this site to `act` needs the dangerous right (the desktop): every
 * site, a wildcard, or a sensitive one. */
export function actNeedsDesktop(site: string, sensitive: SensitiveSite[]): boolean {
  return site === '*' || site.includes('://*.') || !!sensitiveCategory(site, sensitive);
}

const ACTION_VERBS: Record<string, string> = {
  'tabs.list': 'Listed tabs',
  'tabs.open': 'Opened a tab',
  'tabs.select': 'Switched tabs',
  'tabs.close': 'Closed a tab',
  navigate: 'Opened',
  back: 'Went back',
  forward: 'Went forward',
  reload: 'Reloaded',
  snapshot: 'Read the page',
  read: 'Read the content',
  find: 'Searched the page',
  click: 'Clicked',
  dblclick: 'Double-clicked',
  hover: 'Hovered',
  type: 'Typed',
  fill: 'Filled a form',
  select: 'Chose an option',
  check: 'Checked a box',
  press: 'Pressed a key',
  scroll: 'Scrolled',
  wait: 'Waited',
  screenshot: 'Took a screenshot',
  eval: 'Ran a script',
  console: 'Read the console',
  dialog: 'Answered a dialog',
  upload: 'Uploaded files',
  'download.started': 'Download started',
};

const LIFECYCLE: Record<string, string> = {
  'lease.open': 'Started using the browser',
  'lease.close': 'Stopped using the browser',
  stop: 'Stopped by you',
  download: 'Download started',
  page_read: 'Read a public page, without your browser',
};

/** One activity line: "Clicked · github.com/issues". */
export function activityText(e: BrowserActivity): string {
  const known = (e.action ? ACTION_VERBS[e.action] : undefined) ?? LIFECYCLE[e.tool];
  const verb = known ? tr(known) : (e.action ?? e.tool);
  const where = e.page ?? e.origin;
  return where ? `${verb} · ${where.replace(/^https?:\/\//, '')}` : verb;
}

/** How an outcome reads, and its badge class. */
export function outcomeBadge(outcome: string): { label: string; cls: string } {
  switch (outcome) {
    case 'ok':
    case 'started':
      return { label: outcome === 'ok' ? tr('done') : tr('started'), cls: 'ok' };
    case 'denied':
      return { label: tr('denied'), cls: 'danger' };
    case 'refused':
      return { label: tr('refused'), cls: 'warn' };
    case 'stopped':
      return { label: tr('stopped'), cls: 'warn' };
    case 'approval_timeout':
      return { label: tr('not approved'), cls: 'warn' };
    case 'error':
      return { label: tr('failed'), cls: 'danger' };
    default:
      return { label: outcome, cls: 'info' };
  }
}

/** What a browser approval's card shows, from the item's `input`. */
export interface BrowserActionView {
  action: string;
  url?: string;
  origin?: string;
  browser?: string;
  element?: { ref: string; role?: string; name?: string };
  selector?: string;
  text?: string;
  key?: string;
  expression?: string;
  /** The tab is in a private (incognito, InPrivate) window. */
  private?: boolean;
  touchesStorage?: boolean;
  submit?: boolean;
  /** What is written on the page, when it could go out in your name, and in
   * how many more fields there is something. */
  written: { name?: string; text: string }[];
  writtenMore: number;
  /** `cookies` with `export`: the values go to a file for a program, never to the session. */
  export?: boolean;
  /** The cookies an export takes (all when empty). */
  names: string[];
  fields: { ref: string; name?: string; value?: string }[];
  files: { name: string; size?: number }[];
  reasons: string[];
}

const str = (v: unknown): string | undefined => (typeof v === 'string' ? v : undefined);

/** Read a browser item's `input` tolerantly (a newer server may add more). */
export function browserActionView(input: unknown): BrowserActionView | null {
  if (!input || typeof input !== 'object') return null;
  const i = input as Record<string, unknown>;
  const action = str(i['action']);
  if (!action) return null;
  const el = i['element'] as Record<string, unknown> | undefined;
  const list = (v: unknown) => (Array.isArray(v) ? (v as Record<string, unknown>[]) : []);
  return {
    action,
    url: str(i['url']),
    origin: str(i['origin']),
    browser: str(i['browser']),
    element:
      el && typeof el === 'object' && str(el['ref'])
        ? { ref: str(el['ref'])!, role: str(el['role']), name: str(el['name']) }
        : undefined,
    selector: str(i['selector']),
    text: str(i['text']),
    key: str(i['key']),
    expression: str(i['expression']),
    ...(i['private'] === true ? { private: true } : {}),
    touchesStorage: i['touchesStorage'] === true,
    submit: i['submit'] === true,
    written: list(i['written']).map((w) => ({
      name: str(w['name']),
      text: str(w['text']) ?? '',
    })),
    writtenMore: typeof i['writtenMore'] === 'number' ? i['writtenMore'] : 0,
    export: i['export'] === true,
    names: Array.isArray(i['names'])
      ? (i['names'] as unknown[]).filter((n): n is string => typeof n === 'string')
      : [],
    fields: list(i['fields']).map((f) => ({
      ref: str(f['ref']) ?? '',
      name: str(f['name']),
      value: str(f['value']),
    })),
    files: list(i['files']).map((f) => ({
      name: str(f['name']) ?? '',
      size: typeof f['size'] === 'number' ? (f['size'] as number) : undefined,
    })),
    reasons: Array.isArray(i['reasons'])
      ? (i['reasons'] as unknown[]).filter((r): r is string => typeof r === 'string')
      : [],
  };
}

/** `12 KB`, `3.4 MB`, `1.4 GB`. */
export function fileSize(bytes: number | undefined): string {
  if (bytes === undefined) return '';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}
