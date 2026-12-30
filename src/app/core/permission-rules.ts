// Permissions: what Claude may do without asking you (`/api/permissions`).
// Each one is an answer you remembered on a card (*Allow for…*): a tool in a
// session, in a project or everywhere on this computer; a command or a task
// a session sends to another computer; a session talking to other sessions
// (reading, messaging, asking, starting them) — from a session, a project,
// every session here (also Settings › Sessions working together), or
// between two sessions, both ways. Anything else, and anything dangerous,
// still asks — but talking to sessions that run without permission prompts,
// which a permission that says so (`ungated`) covers. What goes between
// Claude and ChatGPT asks too, unless one says that (`crossing`): the other
// one's company then sees it. The other exception is *Never ask*
// (`unasked`): what Claude Code itself still asks a session in Bypass
// permissions, for a session, a project or this computer. The words for them
// live here, shared by the card, the Permissions page, its sheet and
// Settings.

import { computerNoun, tr } from './i18n/i18n';
import type { GrantKind, GrantOffer, GrantScope, PatternKind } from './models';
import { shownAs } from './page-read';

/** A remembered answer (`GET /api/permissions`). */
export interface PermissionRule {
  /** `pr_` and 12 hex digits. */
  id: string;
  kind: GrantKind;
  /** A tool's, as in {@link GrantOffer.tool}. */
  tool?: string;
  /** Empty: any. */
  patterns: string[];
  patternKind?: PatternKind;
  scope: GrantScope;
  session?: string;
  sessionName?: string;
  project?: string;
  projectName?: string;
  /** A run's or a task's: the computer it runs on. */
  machine?: string;
  machineName?: string;
  /** Talking to other sessions: also sessions that run without permission
   * prompts (dangerous). */
  ungated?: boolean;
  /** Talking to other sessions: also between Claude and ChatGPT. */
  crossing?: boolean;
  /** Between two sessions: the other one's name (its id is the pattern). */
  withName?: string;
  /** Epoch ms. */
  createdAt: number;
  /** Who saved it ("Mac", a device's name). */
  createdBy: string;
  /** Epoch ms, once it allowed something. */
  usedAt?: number;
  uses: number;
}

/** `GET /api/permissions` (and the answer to every change of the list). */
export interface PermissionsView {
  rules: PermissionRule[];
  /** Mother Claude asks for everything; the rules are kept. */
  paused: boolean;
}

/** `PATCH /api/permissions/{id}`. */
export interface PermissionRulePatch {
  patterns?: string[];
  scope?: GrantScope;
  /** Talking to other sessions: also sessions that run without permission
   * prompts, or also between Claude and ChatGPT (saying either needs the
   * dangerous right). */
  ungated?: boolean;
  crossing?: boolean;
}

/** `POST /api/permissions`: every session here may talk to the others
 * without asking. */
export interface SessionsEverywhere {
  kind: 'sessions';
  scope: 'computer';
  ungated?: boolean;
  crossing?: boolean;
}

/** `POST /api/permissions`: no session here that runs in Bypass permissions
 * is asked what Claude Code still asks there. */
export interface UnaskedEverywhere {
  kind: 'unasked';
  scope: 'computer';
}

/** The permissions made without a card, in Settings. */
export type EverywhereBody = SessionsEverywhere | UnaskedEverywhere;

/** `{t:'permissions'}`: they changed — refetch. */
export interface PermissionsFrame {
  t: 'permissions';
}

/** Patterns a permission holds at most. */
export const MAX_PATTERNS = 20;

/** The scopes, narrowest first. */
export const SCOPES: readonly GrantScope[] = ['session', 'project', 'computer'];

/** A project or the whole computer needs the dangerous right; this
 * session is open to anyone who may answer. */
export function needsDangerous(scope: GrantScope): boolean {
  return scope !== 'session';
}

/** `to` reaches further than `from`. */
export function wider(from: GrantScope, to: GrantScope): boolean {
  return SCOPES.indexOf(to) > SCOPES.indexOf(from);
}

/** The patterns typed: trimmed, without the empty ones and repeats. */
export function cleanPatterns(rows: readonly string[]): string[] {
  const out: string[] = [];
  for (const row of rows) {
    const p = row.trim();
    if (p && !out.includes(p)) out.push(p);
  }
  return out;
}

// ──────────────────────────────────────────────────────────── Reading

const str = (v: unknown): string | undefined => (typeof v === 'string' && v ? v : undefined);
const num = (v: unknown): number | undefined =>
  typeof v === 'number' && Number.isFinite(v) ? v : undefined;
const oneOf = <T extends string>(v: unknown, list: readonly T[]): T | undefined =>
  list.includes(v as T) ? (v as T) : undefined;

const KINDS: readonly GrantKind[] = ['tool', 'run', 'task', 'sessions', 'unasked'];
const PATTERN_KINDS: readonly PatternKind[] = ['command', 'path', 'domain', 'session'];

/** One rule as the server sent it, read field by field (null: not one). */
export function normalizeRule(v: unknown): PermissionRule | null {
  if (!v || typeof v !== 'object') return null;
  const o = v as Record<string, unknown>;
  const id = str(o['id']);
  const kind = oneOf(o['kind'], KINDS);
  const scope = oneOf(o['scope'], SCOPES);
  if (!id || !kind || !scope) return null;
  const rule: PermissionRule = {
    id,
    kind,
    patterns: Array.isArray(o['patterns'])
      ? o['patterns'].filter((p): p is string => typeof p === 'string' && !!p)
      : [],
    scope,
    createdAt: num(o['createdAt']) ?? 0,
    createdBy: str(o['createdBy']) ?? '',
    uses: num(o['uses']) ?? 0,
  };
  const patternKind = oneOf(o['patternKind'], PATTERN_KINDS);
  if (patternKind) rule.patternKind = patternKind;
  for (const key of [
    'tool',
    'session',
    'sessionName',
    'project',
    'projectName',
    'machine',
    'machineName',
    'withName',
  ] as const) {
    const s = str(o[key]);
    if (s) rule[key] = s;
  }
  if (o['ungated'] === true) rule.ungated = true;
  if (o['crossing'] === true) rule.crossing = true;
  const usedAt = num(o['usedAt']);
  if (usedAt) rule.usedAt = usedAt;
  return rule;
}

/** `{rules, paused}` as the server sent it (tolerant: a newer server's
 * rule of an unknown kind is left out). */
export function normalizePermissions(v: unknown): PermissionsView {
  const o = (v && typeof v === 'object' ? v : {}) as Record<string, unknown>;
  const rules = Array.isArray(o['rules'])
    ? o['rules'].map(normalizeRule).filter((r): r is PermissionRule => !!r)
    : [];
  return { rules, paused: o['paused'] === true };
}

// ──────────────────────────────────────────────────────────── Words

/** What a permission is for (an offer or a rule). */
export interface GrantTarget {
  kind: GrantKind;
  tool?: string;
  machineName?: string;
}

/** The tools a permission names by what they do. */
export type ToolFamily = 'shell' | 'edit' | 'read' | 'fetch' | 'search' | 'network' | 'other';

/** What a tool does, as a permission says it: run commands (Bash,
 * PowerShell), change files (Edit, Write, MultiEdit, NotebookEdit), read
 * them (Read, Glob, Grep, LS), fetch pages, search the web, reach a site from
 * a command (ChatGPT's), or anything else (by its name). */
export function familyOf(tool: string | undefined): ToolFamily {
  switch (tool && shownAs(tool)) {
    case 'Bash':
    case 'PowerShell':
      return 'shell';
    case 'Edit':
    case 'Write':
    case 'MultiEdit':
    case 'NotebookEdit':
      return 'edit';
    case 'Read':
    case 'Glob':
    case 'Grep':
    case 'LS':
      return 'read';
    case 'WebFetch':
      return 'fetch';
    case 'WebSearch':
      return 'search';
    case 'Network':
      return 'network';
    default:
      return 'other';
  }
}

const machineOf = (t: GrantTarget) => t.machineName || tr('the other computer');

/** Everything a permission without patterns allows: "Any Bash command",
 * "Changing any file", "Any command on MacBook". */
export function anyOf(t: GrantTarget): string {
  if (t.kind === 'run') return tr('Any command on {name}', { name: machineOf(t) });
  if (t.kind === 'task') return tr('Any task handed to {name}', { name: machineOf(t) });
  if (t.kind === 'sessions') return tr('Talking to other sessions');
  if (t.kind === 'unasked') return tr('Never asked in Bypass permissions');
  const tool = t.tool || tr('this tool');
  switch (familyOf(t.tool)) {
    case 'shell':
      return tr('Any {tool} command', { tool });
    case 'edit':
      return tr('Changing any file');
    case 'read':
      return tr('Reading any file');
    case 'fetch':
      return tr('Fetching any web page');
    case 'search':
      return tr('Any web search');
    case 'network':
      return tr('Commands reaching any site');
    default:
      return tr('Every use of {tool}', { tool });
  }
}

/** What a permission with patterns allows, its patterns after it: "Bash
 * commands that start with", "Changing files that match". */
export function matchingOf(t: GrantTarget & { patternKind?: PatternKind }): string {
  if (t.kind === 'run') return tr('Commands on {name} that start with', { name: machineOf(t) });
  // These take no patterns.
  if (t.kind === 'sessions' || t.kind === 'unasked') return anyOf(t);
  const tool = t.tool || tr('this tool');
  const family = t.kind === 'task' ? 'other' : familyOf(t.tool);
  switch (family) {
    case 'shell':
      return tr('{tool} commands that start with', { tool });
    case 'edit':
      return tr('Changing files that match');
    case 'read':
      return tr('Reading files that match');
    case 'fetch':
      return tr('Fetching pages on');
    case 'search':
      return tr('Web searches on');
    case 'network':
      return tr('Commands reaching');
    default:
      break;
  }
  if (t.kind === 'task') return tr('Tasks handed to {name} that match', { name: machineOf(t) });
  switch (t.patternKind) {
    case 'command':
      return tr('{tool} with commands that start with', { tool });
    case 'path':
      return tr('{tool} on files that match', { tool });
    case 'domain':
      return tr('{tool} on these sites', { tool });
    default:
      return tr('{tool}, when it matches', { tool });
  }
}

/** A permission between two sessions (its session and the one its pattern
 * names, both ways). */
export function isBetween(r: Pick<PermissionRule, 'kind' | 'patterns'>): boolean {
  return r.kind === 'sessions' && r.patterns.length > 0;
}

/** The other session of a permission between two, by name. */
export function betweenName(r: Pick<PermissionRule, 'patterns' | 'withName'>): string {
  return r.withName || (r.patterns[0] ?? '').slice(0, 8);
}

/** Every session here may talk to the others (Settings › Sessions working
 * together): the computer's permission for talking to sessions. */
export function isSessionsEverywhere(r: PermissionRule): boolean {
  return r.kind === 'sessions' && r.scope === 'computer' && !r.patterns.length;
}

/** No session here that runs in Bypass permissions is asked (Settings ›
 * Bypass permissions). */
export function isUnaskedEverywhere(r: PermissionRule): boolean {
  return r.kind === 'unasked' && r.scope === 'computer';
}

/** Why a card is there although its user never wants to be asked here
 * (`PendingItem.stillAsks`; '' for a word this page does not know). */
export function stillAsksText(why: string | undefined): string {
  switch (why) {
    case 'own-data':
      return tr('Still asked: it touches Mother Claude’s own data.');
    case 'rule':
      return tr('Still asked: a rule in Claude Code’s settings says to ask about this.');
    case 'hook':
      return tr('Still asked: a hook says to ask about this.');
    case 'folders':
      return tr('Still asked: Claude Code’s settings close what is outside its folders.');
    case 'tool':
      return tr('Still asked: this tool needs a person’s answer.');
    case 'large':
      return tr('Still asked: it is too large to be read whole.');
    case 'other':
      return tr('Still asked: this is something else than Claude Code’s own safety check.');
    case 'paused':
      return tr('Still asked: Ask for everything is on in Permissions.');
    default:
      return '';
  }
}

/** What a rule allows, before its patterns (shown as chips; a permission
 * between two sessions shows none: its words name the other one). */
export function ruleAction(r: PermissionRule): string {
  if (isBetween(r)) return tr('Talking with “{name}”, both ways', { name: betweenName(r) });
  return r.patterns.length ? matchingOf(r) : anyOf(r);
}

/** The patterns a rule shows as chips. */
export function shownPatterns(r: PermissionRule): string[] {
  return isBetween(r) ? [] : r.patterns;
}

/** What remembering covers beyond the rest: sessions that run without
 * permission prompts. */
export function ungatedText(): string {
  return tr('Includes sessions that run without permission prompts.');
}

/** What remembering covers beyond the rest: words that go from Claude to
 * ChatGPT, or back. */
export function crossingText(): string {
  return tr('Includes what goes between Claude and ChatGPT.');
}

/** The heading over the pattern rows. */
export function patternsHeading(kind: PatternKind): string {
  switch (kind) {
    case 'path':
      return tr('Only files that match:');
    case 'domain':
      return tr('Only pages on these sites:');
    default:
      return tr('Only commands that start with:');
  }
}

/** What a pattern of this kind means, in one line (`code` marks). */
export function patternHint(kind: PatternKind): string {
  switch (kind) {
    case 'path':
      return tr('Files matching these, relative to the project (`src/**`, `*.md`).');
    case 'domain':
      return tr('Pages on these sites (`docs.rs`, `*.github.com`).');
    default:
      return tr(
        'A command that starts with these words: `cargo test` covers `cargo test --lib`. One that chains or redirects (`;` `&&` `|` `>` `$(`) always asks.',
      );
  }
}

/** An example for an empty pattern row. */
export function patternExample(kind: PatternKind): string {
  return kind === 'path' ? 'src/**' : kind === 'domain' ? 'docs.rs' : 'npm test';
}

/** The names a scope is told by. */
export interface ScopeNames {
  /** The project's name. */
  project?: string;
  /** The session's name: "In the session …" (absent: "this session"). */
  session?: string;
  /** Another computer the request waits at: "Everywhere on …" (absent:
   * this one). */
  host?: string | null;
}

/** A scope as a choice: a tool's "In this session", "In shop (every
 * session)", "Everywhere on this Mac"; a run's or a task's "From this
 * session", "From shop", "From every project"; talking to sessions: "From
 * every session on this Mac" for the computer. */
export function scopeLabel(kind: GrantKind, scope: GrantScope, names: ScopeNames = {}): string {
  const project = names.project || tr('this project');
  if (kind === 'sessions' && scope === 'computer') {
    return names.host
      ? tr('From every session on {name}', { name: names.host })
      : tr('From every session on this {computer}', { computer: computerNoun() });
  }
  if (kind === 'tool' || kind === 'unasked') {
    switch (scope) {
      case 'session':
        return names.session
          ? tr('In the session {name}', { name: names.session })
          : tr('In this session');
      case 'project':
        return tr('In {project} (every session)', { project });
      default:
        return names.host
          ? tr('Everywhere on {name}', { name: names.host })
          : tr('Everywhere on this {computer}', { computer: computerNoun() });
    }
  }
  switch (scope) {
    case 'session':
      return names.session
        ? tr('From the session {name}', { name: names.session })
        : tr('From this session');
    case 'project':
      return tr('From {project}', { project });
    default:
      return tr('From every project');
  }
}

/** A one-tap choice of *Allow for…*: its label, and all it covers. */
export interface QuickChoice {
  /** Unique among the choices (two may share a scope). */
  key: string;
  scope: GrantScope;
  /** *Never ask*: for the scope, or for the team with this id. */
  never?: boolean;
  team?: string;
  /** Talking with one session: its id. */
  patterns?: string[];
  label: string;
  hint: string;
  /** It covers sessions that run without permission prompts: dangerous. */
  ungated?: boolean;
}

/** The one-tap choices an offer has, narrowest first (no project: none
 * for it). Worded for what is asked: a Bash command in shop — "In this
 * session", "In shop (every session)", "Everywhere on this Mac"; a run on
 * MacBook — "Commands from this session", "Commands from shop", "Every
 * command on MacBook". */
export function quickChoices(offer: GrantOffer, host: string | null = null): QuickChoice[] {
  const scopes = SCOPES.filter((s) => s !== 'project' || !!offer.project);
  const choices = scopes.map((scope) => ({ key: scope, ...scopeChoice(offer, scope, host) }));
  if (offer.kind !== 'sessions') return choices;
  // Talking to sessions: *with this session only* first (both ways), and
  // what each covers when the other assistant's sessions, or ones without
  // permission prompts, are in it.
  const ungated = (c: QuickChoice, yes: boolean): QuickChoice =>
    yes ? { ...c, ungated: true, hint: `${c.hint} ${ungatedText()}` } : c;
  const crossing = (c: QuickChoice): QuickChoice =>
    offer.crossing ? { ...c, hint: `${c.hint} ${crossingText()}` } : c;
  const out = choices.map((c) => ungated(crossing(c), !!offer.ungated));
  const w = offer.with;
  if (w) {
    out.unshift(
      ungated(
        {
          key: 'with',
          scope: 'session',
          patterns: [w.id],
          label: tr('With “{name}” only', { name: w.name }),
          hint: tr(
            'This session and “{name}” may read, message and ask each other without asking.',
            { name: w.name },
          ),
        },
        !!w.ungated,
      ),
    );
  }
  return out;
}

/** The choices that end the asking, narrowest first, on a card of a session in
 * Bypass permissions (`GrantOffer.unasked`; none on any other): this session,
 * its team here, its project. For the whole computer it is in Settings. */
export function neverChoices(offer: GrantOffer, host: string | null = null): QuickChoice[] {
  if (!offer.unasked) return [];
  const out: QuickChoice[] = [
    {
      key: 'never-session',
      scope: 'session',
      never: true,
      label: tr('Never ask this session'),
      hint: tr('Whatever Claude Code still asks it in Bypass permissions is allowed at once.'),
    },
  ];
  // (Another computer's team is changed there.)
  if (offer.team && !host) {
    out.push({
      key: 'never-team',
      scope: 'session',
      never: true,
      team: offer.team.id,
      label: tr('Never ask this team'),
      hint: tr('The same for every role of the team on {team} that runs in Bypass permissions.', {
        team: offer.team.label,
      }),
    });
  }
  if (offer.project) {
    const project = offer.projectName || tr('this project');
    out.push({
      key: 'never-project',
      scope: 'project',
      never: true,
      label: tr('Never ask any session of {project}', { project }),
      hint: tr('The same for each of its sessions that runs in Bypass permissions.'),
    });
  }
  return out;
}

/** The risk of never being asked, in one sentence. */
export function neverRisk(): string {
  return tr(
    'These questions are Claude Code’s last safety check: without it a wrong command can delete the wrong folder before anybody sees it.',
  );
}

/** One scope's choice (no key yet). */
function scopeChoice(
  offer: GrantOffer,
  scope: GrantScope,
  host: string | null,
): Omit<QuickChoice, 'key'> {
  const project = offer.projectName || tr('this project');
  const name = machineOf(offer);
  switch (offer.kind) {
    case 'run':
      return {
        scope,
        label:
          scope === 'session'
            ? tr('Commands from this session')
            : scope === 'project'
              ? tr('Commands from {project}', { project })
              : tr('Every command on {name}', { name }),
        hint:
          scope === 'session'
            ? tr('Any command this session runs on {name}.', { name })
            : scope === 'project'
              ? tr('Any command a session of {project} runs on {name}.', { project, name })
              : tr('From every session, in every project.'),
      };
    case 'sessions':
      return {
        scope,
        label: scopeLabel('sessions', scope, { project, host }),
        hint:
          scope === 'session'
            ? tr('This session may read, message, ask and start other sessions without asking.')
            : scope === 'project'
              ? tr(
                  'Every session of {project} may read, message, ask and start other sessions without asking.',
                  { project },
                )
              : tr(
                  'Every session on this {computer} may read, message, ask and start other sessions without asking.',
                  { computer: computerNoun() },
                ),
      };
    case 'task':
      return {
        scope,
        label:
          scope === 'session'
            ? tr('Tasks from this session')
            : scope === 'project'
              ? tr('Tasks from {project}', { project })
              : tr('Every task handed to {name}', { name }),
        hint:
          scope === 'session'
            ? tr('Any task this session hands to {name}.', { name })
            : scope === 'project'
              ? tr('Any task a session of {project} hands to {name}.', { project, name })
              : tr('From every session, in every project.'),
      };
    default: {
      const what = anyOf(offer);
      return {
        scope,
        label: scopeLabel('tool', scope, { project, host }),
        hint:
          scope === 'session'
            ? tr('{what}, in this session only.', { what })
            : scope === 'project'
              ? tr('{what}, in every session of {project}.', { what, project })
              : host
                ? tr('{what}, in every project on {name}.', { what, name: host })
                : tr('{what}, in every project on this {computer}.', {
                    what,
                    computer: computerNoun(),
                  }),
      };
    }
  }
}

/** What the card says once the answer is allowed and remembered. */
export function rememberedText(
  offer: GrantOffer,
  scope: GrantScope,
  patterns: readonly string[] = [],
  host: string | null = null,
  never = false,
): string {
  if (never) {
    return scope === 'project'
      ? tr('Allowed. Sessions of {project} in Bypass permissions are not asked any more.', {
          project: offer.projectName || tr('this project'),
        })
      : tr('Allowed. This session is not asked any more.');
  }
  if (offer.kind === 'sessions' && patterns.length && offer.with) {
    return tr('Allowed and remembered: {where}', {
      where: tr('With “{name}” only', { name: offer.with.name }),
    });
  }
  if (patterns.length) {
    return tr('Allowed and remembered: {where}, matching {patterns}', {
      where: scopeLabel(offer.kind, scope, { project: offer.projectName, host }),
      patterns: patterns.join(', '),
    });
  }
  const choice = quickChoices(offer, host).find((c) => c.scope === scope && !c.patterns);
  return tr('Allowed and remembered: {where}', {
    where: choice?.label ?? scopeLabel(offer.kind, scope, { project: offer.projectName, host }),
  });
}
