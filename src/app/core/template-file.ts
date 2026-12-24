import { needsOf } from './computers';
import { tr } from './i18n/i18n';
import { RoleDef, TeamTemplate, TemplateEntry, TemplateProposal, templateJson } from './teams';

/**
 * A team template as a file (docs/TEAMS.md "A template to and from a
 * file"). Exported, it is the template's JSON as the editor shows it in a
 * small envelope that says what it is; an import also takes a template's
 * JSON alone, or `{template}` as the API does. An imported template is the
 * user's own only once they read it (`TemplateImportSheetComponent`): the
 * computers and accounts it names are left out — they are the other
 * person's pairings and sign-ins — a taken id or name gets the next free
 * one, and nothing starts.
 */

/** What an exported file says it is, and the version of that envelope. */
export const TEMPLATE_FILE_FORMAT = 'mother-claude/team-template';
export const TEMPLATE_FILE_VERSION = 1;
/** The largest file an import reads: twelve roles with the longest charters
 * fill about a quarter of it. */
export const TEMPLATE_FILE_MAX_BYTES = 1024 * 1024;
/** The server's longest template id and name. */
const TEMPLATE_ID_MAX = 64;
const TEMPLATE_NAME_MAX = 80;

/** A template exported to a file. */
export interface TemplateFile {
  format: typeof TEMPLATE_FILE_FORMAT;
  version: number;
  exportedAt: string;
  template: TeamTemplate;
}

/** A setting an import leaves out: the computer a role or a check ran on,
 * or an account, which name the other person's pairings and sign-ins. */
export interface LeftOut {
  /** The role's id and title; empty for the template's own. */
  role: string;
  title: string;
  /** The check whose computer it was (its title, else its id). */
  check?: string;
  what: 'computer' | 'account';
  value: string;
}

/** A file's template made ready to become one of the user's. */
export interface TemplateImport {
  /** What is saved: the file's template without its computers and
   * accounts, under a free id and name. */
  template: TeamTemplate;
  leftOut: LeftOut[];
  /** The id and the name it had, when they were taken here. */
  idWas?: string;
  nameWas?: string;
  /** A session proposed it: saving it takes the proposal away. */
  proposal?: Pick<TemplateProposal, 'id' | 'why' | 'at' | 'sessionName' | 'projectName'>;
}

const isObject = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);

/** The file's name: the template's id (lower-case letters, digits, `-`). */
export function templateFileName(t: Pick<TeamTemplate, 'id'>): string {
  const id = t.id
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, TEMPLATE_ID_MAX);
  return `${id || 'template'}.team-template.json`;
}

/** The file's text: the template as the editor shows it (the list's own
 * fields left out), in its envelope. */
export function templateFileText(t: TeamTemplate | TemplateEntry, now = new Date()): string {
  const file: TemplateFile = {
    format: TEMPLATE_FILE_FORMAT,
    version: TEMPLATE_FILE_VERSION,
    exportedAt: now.toISOString(),
    template: JSON.parse(templateJson(t)) as TeamTemplate,
  };
  return `${JSON.stringify(file, null, 2)}\n`;
}

/** The template a file holds — exported, `{template}`, or a template's JSON
 * alone — or why it holds none. */
export function readTemplateFile(text: string): { template?: TeamTemplate; error?: string } {
  let v: unknown;
  try {
    v = JSON.parse(text.replace(/^\uFEFF/, ''));
  } catch {
    return { error: tr('It is not JSON.') };
  }
  if (isObject(v) && 'format' in v) {
    if (v['format'] !== TEMPLATE_FILE_FORMAT) {
      return { error: tr('It is not a team template.') };
    }
    const version = v['version'];
    if (typeof version === 'number' && version > TEMPLATE_FILE_VERSION) {
      return { error: tr('A newer Mother Claude made it: update this one to import it.') };
    }
    v = v['template'];
  } else if (isObject(v) && isObject(v['template']) && !Array.isArray(v['roles'])) {
    v = v['template'];
  }
  if (!isObject(v) || typeof v['id'] !== 'string' || !Array.isArray(v['roles'])) {
    return { error: tr('A template has an "id" and a list of "roles".') };
  }
  return { template: v as TeamTemplate };
}

/** The first of `<id>-2`, `<id>-3`… not `taken`, within the longest id (the
 * server's rule for a template whose id a built-in took). */
function freeId(id: string, taken: Set<string>): string {
  for (let n = 2; ; n++) {
    const suffix = `-${n}`;
    const candidate = `${id.slice(0, TEMPLATE_ID_MAX - suffix.length).replace(/-+$/, '')}${suffix}`;
    if (!taken.has(candidate)) return candidate;
  }
}

/** The first of `<name> (2)`, `(3)`… not `taken`, within the longest name. */
function freeName(name: string, taken: Set<string>): string {
  for (let n = 2; ; n++) {
    const suffix = ` (${n})`;
    const candidate = `${name.slice(0, TEMPLATE_NAME_MAX - suffix.length).trimEnd()}${suffix}`;
    if (!taken.has(candidate.toLowerCase())) return candidate;
  }
}

/** A string setting's value, when it names something. */
function named(v: unknown): string {
  return typeof v === 'string' ? v.trim() : '';
}

/** A template a session proposed, ready for the import sheet as a file's
 * would be: what the server left out of it listed, the proposal kept so a
 * save takes it away. */
export function planProposal(
  p: TemplateProposal,
  existing: readonly Pick<TeamTemplate, 'id' | 'name'>[],
): TemplateImport {
  const plan = planImport(p.template, existing);
  const roles = new Map((p.template.roles ?? []).map((r) => [r.id, r.title || r.id] as const));
  const checks = p.template.integration?.checks ?? [];
  for (const l of p.leftOut ?? []) {
    if (l.what !== 'computer' && l.what !== 'account') continue;
    const role = l.role ?? '';
    const check = l.check && (checks.find((c) => c.id === l.check)?.title || l.check);
    plan.leftOut.push({
      role,
      title: roles.get(role) ?? role,
      ...(check ? { check } : {}),
      what: l.what,
      value: l.value,
    });
  }
  plan.proposal = {
    id: p.id,
    why: p.why,
    at: p.at,
    ...(p.sessionName ? { sessionName: p.sessionName } : {}),
    ...(p.projectName ? { projectName: p.projectName } : {}),
  };
  return plan;
}

/**
 * Ready `t` to be imported among `existing` (every template here, built in
 * or the user's): the list's own fields, the computer each role and check
 * runs on and any account left out and listed; an id or a name already
 * taken here gives way to the next free one. Everything else — charters, modes, the
 * gate, which roles start with the team — is kept for the person to read.
 */
export function planImport(
  t: TeamTemplate,
  existing: readonly Pick<TeamTemplate, 'id' | 'name'>[],
): TemplateImport {
  const copy = JSON.parse(JSON.stringify(t)) as Record<string, unknown>;
  delete copy['builtin'];
  delete copy['report'];
  delete copy['revisions'];
  const leftOut: LeftOut[] = [];
  const account = named(copy['account']);
  if (account) leftOut.push({ role: '', title: '', what: 'account', value: account });
  delete copy['account'];
  const roles = Array.isArray(copy['roles']) ? (copy['roles'] as unknown[]) : [];
  for (const r of roles) {
    if (!isObject(r)) continue;
    const role = r as RoleDef;
    const id = named(role.id);
    const title = named(role.title) || id;
    const machine = named(role.machine);
    // (What any computer must have names none of them.)
    if (!needsOf(machine)) {
      if (machine) leftOut.push({ role: id, title, what: 'computer', value: machine });
      delete role.machine;
    }
    const roleAccount = named(role['account']);
    if (roleAccount) leftOut.push({ role: id, title, what: 'account', value: roleAccount });
    delete role['account'];
  }
  const checks = (copy['integration'] as { checks?: unknown } | undefined)?.checks;
  for (const c of Array.isArray(checks) ? checks : []) {
    if (!isObject(c)) continue;
    const machine = named(c['machine']);
    const check = named(c['title']) || named(c['id']);
    if (!needsOf(machine)) {
      if (machine) leftOut.push({ role: '', title: '', check, what: 'computer', value: machine });
      delete c['machine'];
    }
  }
  const out: TemplateImport = { template: copy as TeamTemplate, leftOut };
  const ids = new Set(existing.map((x) => x.id));
  const id = named(copy['id']);
  if (ids.has(id)) {
    out.idWas = id;
    copy['id'] = freeId(id, ids);
  }
  const names = new Set(existing.map((x) => x.name.trim().toLowerCase()));
  const name = named(copy['name']);
  if (name && names.has(name.toLowerCase())) {
    out.nameWas = name;
    copy['name'] = freeName(name, names);
  }
  return out;
}
