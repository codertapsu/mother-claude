import { tr } from './i18n/i18n';
import type { PluginScope } from './plugins';

/**
 * What Anthropic's directory offers beside the marketplaces' plugins
 * (docs/PLUGINS.md): **connectors** — services on the internet — and
 * **desktop extensions** — programs for this computer, made for the Claude
 * app. Every answer is read field by field: what the server or the directory
 * adds is left out.
 */

/** A remote server Claude Code has in its settings: a name and a host, never
 * its address (that can hold a key). */
export interface Connector {
  name: string;
  scope: PluginScope;
  /** The folder of a `project` or `local` one. */
  project?: string;
  host: string;
  /** What the directory knows it as. */
  entry?: string;
  title?: string;
  /** It has an account to sign in to; absent when nobody knows. */
  signsIn?: boolean;
}

/** What an installed plugin is, when it is a desktop extension added here. */
export interface ExtensionAbout {
  title: string;
  version: string;
  publisher?: string;
  entry?: string;
  /** The version the directory lists, when that is a later one. */
  newer?: string;
}

export interface ConnectorChoice {
  url: string;
  label: string;
  description?: string;
}

/** A part of a connector's address the person knows. */
export interface ConnectorField {
  key: string;
  title: string;
  description?: string;
  placeholder?: string;
}

export interface ConnectorDetails {
  host?: string;
  /** Several addresses to choose from (a region). */
  choices: ConnectorChoice[];
  fields: ConnectorField[];
  /** The person's own address is needed. */
  asksForAddress: boolean;
  /** The page that says where that address is found. */
  addressHelp?: string;
  /** An OAuth client of one's own, where the service wants one. */
  client?: { required: boolean; secret: boolean; secretRequired: boolean; help?: string };
  signsIn: boolean;
  /** The directory lists it for Claude Code. */
  worksHere: boolean;
}

export interface ExtensionDetails {
  /** The version the directory lists. */
  version: string;
  size: number;
  repository?: string;
  /** Its developers may publish it there. */
  onGithub: boolean;
  /** The page that opens it in the Claude app. */
  appPage?: string;
  /** The version the Claude app on this computer has. */
  inApp?: string;
  /** Why it does not run on this computer. */
  problem?: string;
  /** Its files are here already, as this plugin. */
  here?: { name: string; version: string };
}

/** An entry of the directory, for the window that adds it. */
export interface DirectoryEntry {
  kind: 'connector' | 'extension';
  id: string;
  name: string;
  summary: string;
  description: string;
  publisher?: string;
  links: { publisher?: string; documentation?: string; support?: string; privacy?: string };
  /** Its page on claude.ai. */
  page: string;
  tools: string[];
  connector?: ConnectorDetails;
  extension?: ExtensionDetails;
}

/** A connector to add. */
export interface ConnectorAdd {
  id: string;
  scope?: PluginScope;
  project?: string;
  account?: string;
  url?: string;
  fields?: Record<string, string>;
  clientId?: string;
  clientSecret?: string;
}

/** One of the servers Claude Code has. */
export interface ConnectorRef {
  name: string;
  scope?: PluginScope;
  project?: string;
  account?: string;
}

/** How a server stands, as Claude Code finds it when it asks it. */
export type ConnectorStatus = 'connected' | 'needsSignIn' | 'waitsForYou' | 'failed' | 'unknown';

export interface ConnectorCheck {
  status: ConnectorStatus;
  /** Why it failed, in Claude Code's words. */
  issue?: string;
}

export type SignInState = 'starting' | 'waiting' | 'done' | 'failed' | 'stopped';

/** The sign-in to a connector that runs, or ran last. */
export interface ConnectorSignIn extends ConnectorRef {
  run: string;
  state: SignInState;
  /** The service's page, to copy when no page opened. */
  link?: string;
  error?: string;
}

/** A release of an extension on GitHub. */
export interface ExtensionRelease {
  tag: string;
  version: string;
  prerelease: boolean;
  published?: string;
  /** The version Anthropic's directory lists. */
  listed: boolean;
  /** The likeliest for this computer first. */
  files: { name: string; size: number; other: boolean }[];
}

export type SettingKind = 'text' | 'number' | 'switch' | 'file' | 'folder';

/** Something an extension asks for. */
export interface ExtensionSetting {
  key: string;
  kind: SettingKind;
  title: string;
  description: string;
  required: boolean;
  /** Claude Code keeps it in its own store. */
  secret: boolean;
  /** Several of them. */
  multiple: boolean;
  default?: SettingValue;
  min?: number;
  max?: number;
}

export type SettingValue = string | number | boolean | string[];
export type SettingValues = Record<string, SettingValue>;

/** The program an extension needs on the computer. */
export interface ExtensionNeed {
  name: string;
  label: string;
  wants?: string;
  /** Whether it is there; absent when nobody looked yet. */
  here?: boolean;
  version?: string;
  enough: boolean;
}

/** What is known of an extension's files, read or added. */
export interface ExtensionView {
  title: string;
  version: string;
  description: string;
  publisher?: string;
  /** What runs, its settings named and not filled in. */
  line: string;
  tools: { name: string; description: string }[];
  settings: ExtensionSetting[];
  need?: ExtensionNeed;
}

/** An extension that was read and may be added. */
export interface ExtensionRead extends ExtensionView {
  read: string;
  from: 'claudeApp' | 'github' | 'file';
  repository?: string;
  bytes: number;
  files: number;
  /** What starts it gets its parts from the internet. */
  downloads: boolean;
  /** Why it does not run on this computer. */
  problem?: string;
  /** The name of the one it was chosen for, which it does not look like. */
  unlike?: string;
  /** GitHub gave no checksum to hold it to. */
  unchecked: boolean;
  /** It is here already, in this version. */
  replaces?: { name: string; version: string };
}

/** The settings of one that was added. */
export interface ExtensionSettings extends ExtensionView {
  name: string;
  values: SettingValues;
  /** The secrets this account's Claude Code has. */
  secrets: string[];
  /** This account has it. */
  installed: boolean;
}

export interface ReadProgress {
  unpacking: boolean;
  bytes: number;
  total: number;
}

/** An extension to add. */
export interface ExtensionAdd {
  /** What was read … */
  read?: string;
  /** … or one whose files are here. */
  name?: string;
  settings: SettingValues;
  scope?: PluginScope;
  project?: string;
  account?: string;
}

export interface ExtensionAdded {
  plugin: string;
  title: string;
  version: string;
  check?: ConnectorCheck;
}

// ─────────────────────────────── reading ───────────────────────────────

type Obj = Record<string, unknown>;

const obj = (v: unknown): Obj =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Obj) : {};
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const str = (v: unknown): string | undefined => (typeof v === 'string' && v !== '' ? v : undefined);
const num = (v: unknown): number | undefined =>
  typeof v === 'number' && Number.isFinite(v) ? v : undefined;
const strings = (v: unknown): string[] => list(v).filter((x): x is string => typeof x === 'string');
const each = <T>(v: unknown, read: (o: Obj) => T | null): T[] =>
  list(v)
    .map((x) => read(obj(x)))
    .filter((x): x is T => x !== null);

/** A page a link may lead to: `https` only, whatever the directory says. */
const page = (v: unknown): string | undefined => {
  const s = str(v);
  return s?.startsWith('https://') ? s : undefined;
};

const scopeOf = (v: unknown): PluginScope => (v === 'project' || v === 'local' ? v : 'user');

export function normalizeConnector(v: unknown): Connector | null {
  const o = obj(v);
  const name = str(o['name']);
  if (!name) return null;
  return {
    name,
    scope: scopeOf(o['scope']),
    project: str(o['project']),
    host: str(o['host']) ?? '',
    entry: str(o['entry']),
    title: str(o['title']),
    signsIn: typeof o['signsIn'] === 'boolean' ? o['signsIn'] : undefined,
  };
}

export function normalizeAbout(v: unknown): ExtensionAbout | undefined {
  const o = obj(v);
  const title = str(o['title']);
  if (!title) return undefined;
  return {
    title,
    version: str(o['version']) ?? '',
    publisher: str(o['publisher']),
    entry: str(o['entry']),
    newer: str(o['newer']),
  };
}

const kept = (v: unknown): { name: string; version: string } | undefined => {
  const o = obj(v);
  const name = str(o['name']);
  return name ? { name, version: str(o['version']) ?? '' } : undefined;
};

function connectorDetails(o: Obj): ConnectorDetails {
  const client = o['client'] ? obj(o['client']) : null;
  return {
    host: str(o['host']),
    choices: each(o['choices'], (c) => {
      const url = str(c['url']);
      return url
        ? { url, label: str(c['label']) ?? url, description: str(c['description']) }
        : null;
    }),
    fields: each(o['fields'], (f) => {
      const key = str(f['key']);
      if (!key) return null;
      return {
        key,
        title: str(f['title']) ?? key,
        description: str(f['description']),
        placeholder: str(f['placeholder']),
      };
    }),
    asksForAddress: o['asksForAddress'] === true,
    addressHelp: page(o['addressHelp']),
    client: client
      ? {
          required: client['required'] === true,
          secret: client['secret'] === true,
          secretRequired: client['secretRequired'] === true,
          help: page(client['help']),
        }
      : undefined,
    signsIn: o['signsIn'] !== false,
    worksHere: o['worksHere'] !== false,
  };
}

function extensionDetails(o: Obj): ExtensionDetails {
  return {
    version: str(o['version']) ?? '',
    size: num(o['size']) ?? 0,
    repository: page(o['repository']),
    onGithub: o['onGithub'] === true,
    appPage: page(o['appPage']),
    inApp: str(o['inApp']),
    problem: str(o['problem']),
    here: kept(o['here']),
  };
}

export function normalizeEntry(v: unknown): DirectoryEntry | null {
  const o = obj(v);
  const id = str(o['id']);
  const name = str(o['name']);
  if (!id || !name) return null;
  const links = obj(o['links']);
  const kind = o['kind'] === 'extension' ? 'extension' : 'connector';
  return {
    kind,
    id,
    name,
    summary: str(o['summary']) ?? '',
    description: str(o['description']) ?? '',
    publisher: str(o['publisher']),
    links: {
      publisher: page(links['publisher']),
      documentation: page(links['documentation']),
      support: page(links['support']),
      privacy: page(links['privacy']),
    },
    page: page(o['page']) ?? 'https://claude.ai/',
    tools: strings(o['tools']),
    ...(kind === 'connector'
      ? { connector: connectorDetails(obj(o['connector'])) }
      : { extension: extensionDetails(obj(o['extension'])) }),
  };
}

export function normalizeCheck(v: unknown): ConnectorCheck | undefined {
  const o = obj(v);
  const status = str(o['status']);
  if (!status) return undefined;
  const known: ConnectorStatus[] = ['connected', 'needsSignIn', 'waitsForYou', 'failed'];
  return {
    status: known.find((k) => k === status) ?? 'unknown',
    issue: str(o['issue']),
  };
}

export function normalizeSignIn(v: unknown): ConnectorSignIn | null {
  const o = obj(v);
  const run = str(o['run']);
  const states: SignInState[] = ['starting', 'waiting', 'done', 'failed', 'stopped'];
  const state = states.find((s) => s === o['state']);
  if (!run || !state) return null;
  return {
    run,
    name: str(o['name']) ?? '',
    scope: scopeOf(o['scope']),
    project: str(o['project']),
    account: str(o['account']),
    state,
    // (A service on this very computer may have a plain address.)
    link:
      page(o['link']) ??
      /^http:\/\/(127\.0\.0\.1|localhost):\d+\/.*$/.exec(str(o['link']) ?? '')?.[0],
    error: str(o['error']),
  };
}

export function normalizeReleases(v: unknown): ExtensionRelease[] {
  return each(obj(v)['releases'], (r) => {
    const tag = str(r['tag']);
    const files = each(r['files'], (f) => {
      const name = str(f['name']);
      return name ? { name, size: num(f['size']) ?? 0, other: f['other'] === true } : null;
    });
    if (!tag || !files.length) return null;
    return {
      tag,
      version: str(r['version']) ?? tag,
      prerelease: r['prerelease'] === true,
      published: str(r['published']),
      listed: r['listed'] === true,
      files,
    };
  });
}

function settingValue(v: unknown): SettingValue | undefined {
  if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') return v;
  return Array.isArray(v) ? v.map(String) : undefined;
}

function extensionView(o: Obj): ExtensionView {
  const kinds: SettingKind[] = ['number', 'switch', 'file', 'folder'];
  const need = o['need'] ? obj(o['need']) : null;
  return {
    title: str(o['title']) ?? '',
    version: str(o['version']) ?? '',
    description: str(o['description']) ?? '',
    publisher: str(o['publisher']),
    line: str(o['line']) ?? '',
    tools: each(o['tools'], (t) => {
      const name = str(t['name']);
      return name ? { name, description: str(t['description']) ?? '' } : null;
    }),
    settings: each(o['settings'], (s) => {
      const key = str(s['key']);
      if (!key) return null;
      return {
        key,
        kind: kinds.find((k) => k === s['kind']) ?? 'text',
        title: str(s['title']) ?? key,
        description: str(s['description']) ?? '',
        required: s['required'] === true,
        secret: s['secret'] === true,
        multiple: s['multiple'] === true,
        default: settingValue(s['default']),
        min: num(s['min']),
        max: num(s['max']),
      };
    }),
    need: need
      ? {
          name: str(need['name']) ?? '',
          label: str(need['label']) ?? str(need['name']) ?? '',
          wants: str(need['wants']),
          here: typeof need['here'] === 'boolean' ? need['here'] : undefined,
          version: str(need['version']),
          enough: need['enough'] !== false,
        }
      : undefined,
  };
}

export function normalizeExtensionRead(v: unknown): ExtensionRead | null {
  const o = obj(v);
  const read = str(o['read']);
  if (!read) return null;
  const from = o['from'];
  return {
    ...extensionView(o),
    read,
    from: from === 'claudeApp' || from === 'github' ? from : 'file',
    repository: str(o['repository']),
    bytes: num(o['bytes']) ?? 0,
    files: num(o['files']) ?? 0,
    downloads: o['downloads'] === true,
    problem: str(o['problem']),
    unlike: str(o['unlike']),
    unchecked: o['unchecked'] === true,
    replaces: kept(o['replaces']),
  };
}

export function normalizeExtensionSettings(v: unknown): ExtensionSettings | null {
  const o = obj(v);
  const name = str(o['name']);
  if (!name) return null;
  const values: SettingValues = {};
  for (const [k, x] of Object.entries(obj(o['values']))) {
    const value = settingValue(x);
    if (value !== undefined) values[k] = value;
  }
  return {
    ...extensionView(o),
    name,
    values,
    secrets: strings(o['secrets']),
    installed: o['installed'] === true,
  };
}

export function normalizeProgress(v: unknown): ReadProgress | null {
  const o = obj(v)['progress'];
  if (!o) return null;
  const p = obj(o);
  return {
    unpacking: p['unpacking'] === true,
    bytes: num(p['bytes']) ?? 0,
    total: num(p['total']) ?? 0,
  };
}

export function normalizeAdded(v: unknown): ExtensionAdded {
  const o = obj(v);
  return {
    plugin: str(o['plugin']) ?? '',
    title: str(o['title']) ?? '',
    version: str(o['version']) ?? '',
    check: normalizeCheck(o['check']),
  };
}

// ─────────────────────────────── words ───────────────────────────────

/** How a server stands, in words. */
export function statusText(status: ConnectorStatus): string {
  switch (status) {
    case 'connected':
      return tr('Connected');
    case 'needsSignIn':
      return tr('Needs sign-in');
    case 'waitsForYou':
      return tr('Waits for your OK in a terminal');
    case 'failed':
      return tr('Did not connect');
    default:
      return tr('Claude Code could not say');
  }
}

/** Why an extension does not run here, in the language shown
 * (`manifest::not_for` writes it in English; change both together). */
export function problemText(problem: string): string {
  const m = /^It is made for (.+) only\.$/.exec(problem);
  if (!m) return problem;
  const systems = m[1].split(' and ').join(` ${tr('and')} `);
  return tr('It is made for {systems} only.', { systems });
}

/** The release offered first: the one Anthropic's directory lists, else the
 * newest that is no trial version. */
export function firstRelease(releases: ExtensionRelease[]): ExtensionRelease | undefined {
  return releases.find((r) => r.listed) ?? releases.find((r) => !r.prerelease) ?? releases[0];
}

/** Two references to one server: its name, where it is on, whose it is. */
export function sameConnector(a: ConnectorRef, b: ConnectorRef): boolean {
  return (
    a.name === b.name &&
    (a.scope ?? 'user') === (b.scope ?? 'user') &&
    (a.project ?? '') === (b.project ?? '') &&
    (a.account ?? '') === (b.account ?? '')
  );
}

/** Where a program comes from, for the ones extensions ask for most. */
export function programPage(name: string): string | undefined {
  const pages: Record<string, string> = {
    node: 'https://nodejs.org/en/download',
    python: 'https://www.python.org/downloads/',
    uv: 'https://docs.astral.sh/uv/getting-started/installation/',
    docker: 'https://docs.docker.com/get-started/get-docker/',
  };
  return pages[name];
}

/** What is wrong with the settings as they are, or nothing. The server looks
 * again; this says it beside the field. */
export function settingProblem(
  s: ExtensionSetting,
  value: SettingValue | undefined,
  kept: boolean,
): string {
  // One nobody touched is off, as it looks.
  if (s.kind === 'switch') return '';
  const empty = value === '' || (Array.isArray(value) && !value.some((v) => v.trim()));
  if (value === undefined || empty) {
    const needed = s.required && s.default === undefined && !(s.secret && kept);
    return needed ? tr('This is needed.') : '';
  }
  if (s.kind === 'number') {
    const n = Number(value);
    if (!Number.isFinite(n)) return tr('A number, please.');
    if (s.min !== undefined && n < s.min) return tr('{n} at least.', { n: s.min });
    if (s.max !== undefined && n > s.max) return tr('{n} at most.', { n: s.max });
  }
  if (typeof value === 'string' && value.includes('${')) {
    return tr('This cannot have ${ in it.');
  }
  return '';
}
