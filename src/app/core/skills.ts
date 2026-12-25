import { computerNoun, tr } from './i18n/i18n';

/**
 * Skills, as Mother Claude shows and changes them (docs/SKILLS.md): for one
 * session, for a project or everywhere. Every answer is read field by field.
 */

/** Where a skill applies. */
export type SkillPlace =
  | { level: 'session'; session: string }
  | { level: 'project'; project: string }
  /** Every session on that computer, of an account (none: the Default). */
  | { level: 'everywhere'; account?: string };

/** A skill in a list. */
export interface SkillRow {
  /** Its folder's name: how it is addressed. */
  name: string;
  /** What a person types to use it (`/pdf`, `/session:pdf`). */
  command: string;
  description: string;
  files: number;
  bytes: number;
  changedAt?: number;
  /** Claude may use it by itself. */
  byItself: boolean;
  /** A person can call it with `/`. */
  byHand: boolean;
  /** Its folder is a link to this one: only the link can go from here. */
  linked?: string;
  /** A session's own: the running session has it. */
  loaded?: boolean;
}

/** What the person should know before they add a skill. */
export type SkillAbout =
  | 'runs'
  | 'hooks'
  | 'tools'
  | 'programs'
  | 'secrets'
  | 'hidden'
  | 'model'
  | 'agent'
  | 'noDescription'
  | 'unread';

export interface SkillNote {
  about: SkillAbout;
  items: string[];
}

export interface SkillFile {
  path: string;
  bytes: number;
  /** It can be shown as a text. */
  text: boolean;
}

/** A skill with everything in it. */
export interface SkillLook {
  name: string;
  command: string;
  description: string;
  when?: string;
  byItself: boolean;
  byHand: boolean;
  argumentHint?: string;
  /** Its `SKILL.md`, whole. */
  text: string;
  files: SkillFile[];
  bytes: number;
  notes: SkillNote[];
  /** Why it cannot be added or moved. */
  problem?: string;
  /** What a change names, so that it is this skill it changes. */
  rev: string;
  linked?: string;
  /** One that was read: what was not taken along, and where it was. */
  leftOut: string[];
  at: string;
}

/** A skill that was read and may be added. */
export interface SkillOffer {
  index: number;
  /** The name it would get ('' when it has none). */
  name: string;
  /** Its folder in what was read. */
  at: string;
  description: string;
  files: number;
  bytes: number;
  problem?: string;
}

export interface SkillRead {
  read: string;
  skills: SkillOffer[];
  /** How many more there are than shown. */
  more: number;
}

/** A file sent along (base64). */
export interface SkillSentFile {
  path: string;
  data: string;
  exec?: boolean;
}

/** What to read a skill from. */
export type SkillSource =
  | { from: 'files'; files: SkillSentFile[]; name?: string }
  | { from: 'zip'; data: string; name: string }
  | { from: 'github'; link: string }
  | { from: 'written'; name: string; description: string; instructions: string };

/** The skills of one place. */
export interface SkillGroup {
  place: SkillPlace;
  /** The account's, project's or session's name. */
  name: string;
  /** The folder they are in, when it is said. */
  folder?: string;
  skills: SkillRow[];
  /** How many claude.ai put there (shown as a number: Claude Code keeps
   * them in step). */
  synced: number;
  /** A session's project. */
  projectName?: string;
  live?: boolean;
}

export type SkillWhat = 'added' | 'replaced' | 'edited' | 'removed' | 'moved' | 'copied';

/** A change that can be undone, for a week. */
export interface SkillChange {
  id: string;
  at: number;
  what: SkillWhat;
  name: string;
  place: SkillPlace;
  from?: SkillPlace;
  undoneAt?: number;
}

/** `GET /api/skills`. */
export interface SkillsView {
  everywhere: SkillGroup[];
  /** The projects that have some. */
  projects: SkillGroup[];
  /** Every project one can be added to: its folder. */
  folders: string[];
  sessions: SkillGroup[];
  changes: SkillChange[];
}

/** How a session's own skills stand. */
export type SkillLoading =
  | { state: 'loaded' | 'afterTurn' | 'held' | 'notLoaded' | 'whenContinued' }
  | { state: 'failed'; error: string };

/** `GET /api/sessions/{id}/skills`. */
export interface SessionSkillsView {
  /** It can have skills of its own; else why not. */
  can: boolean;
  why: string;
  loading: SkillLoading | null;
  own: SkillGroup;
  project: SkillGroup | null;
  everywhere: SkillGroup | null;
}

/** What a change did. */
export interface SkillDone {
  change: string;
  what: SkillWhat;
  name: string;
  place: SkillPlace;
  loading: SkillLoading | null;
}

/** `{t:'skills'}`: they changed — refetch. */
export interface SkillsFrame {
  t: 'skills';
}

// ─────────────────────────────── in words ───────────────────────────────

/** The skill's name as a person types it: lower-case letters without their
 * accents, digits and hyphens. One at the end may go on. */
export function skillNameFrom(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/\p{M}+/gu, '')
    .toLowerCase()
    .replace(/đ/g, 'd')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+/, '')
    .slice(0, 64);
}

/** The name without the hyphens left at its end. */
export function skillNameDone(name: string): string {
  return name.replace(/-+$/, '');
}

/** Why a name cannot be one ('' when it can). */
export function skillNameProblem(typed: string): string {
  const name = skillNameDone(typed);
  if (!name) return tr('Give the skill a name.');
  return name.length <= 64 && /^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(name)
    ? ''
    : tr("A skill's name has lower-case letters, digits and hyphens.");
}

/** What a note says, before its items. */
export function noteText(note: SkillNote): string {
  switch (note.about) {
    case 'runs':
      return tr('Runs these commands by itself each time it is used, before Claude reads it:');
    case 'hooks':
      return tr('Brings hooks: commands Claude Code runs by itself while it is used.');
    case 'tools':
      return tr('Lets Claude use these tools without asking you while it is used:');
    case 'programs':
      return tr('Comes with programs Claude may run:');
    case 'secrets':
      return tr('Holds files that usually keep a secret:');
    case 'hidden':
      return tr("Has characters you can't see but Claude reads. Be careful with it.");
    case 'model':
      return tr('Asks for its own model or effort:');
    case 'agent':
      return tr('Works in an agent of its own, beside the conversation.');
    case 'noDescription':
      return tr("Doesn't say what it is for: Claude can't tell when to use it.");
    case 'unread':
      return tr("Has settings Mother Claude can't read. Claude Code may use them:");
  }
}

/** Notes that let something run or be used without asking. */
export function isWarning(note: SkillNote): boolean {
  return ['runs', 'hooks', 'tools', 'secrets', 'hidden', 'unread'].includes(note.about);
}

/** How a session's own skills stand, in words. */
export function loadingText(l: SkillLoading): string {
  switch (l.state) {
    case 'loaded':
      return tr('This session has them now.');
    case 'afterTurn':
      return tr('This session gets them once it has finished what it is doing.');
    case 'held':
      return tr(
        'Not loaded yet: loading them now makes the next message read the whole conversation again, which costs more.',
      );
    case 'notLoaded':
      return tr('This session runs without them.');
    case 'whenContinued':
      return tr('It has them once you continue it here.');
    case 'failed':
      return tr('They could not be loaded: {error}', { error: l.error });
  }
}

/** The change, in words ("Added everywhere"). */
export function changeText(c: SkillChange): string {
  const level = c.place.level;
  switch (c.what) {
    case 'added':
      return level === 'session'
        ? tr('Added to a session')
        : level === 'project'
          ? tr('Added to a project')
          : tr('Added everywhere');
    case 'replaced':
      return tr('Replaced');
    case 'edited':
      return tr('Changed');
    case 'removed':
      return tr('Removed');
    case 'moved':
      return level === 'session'
        ? tr('Moved to a session')
        : level === 'project'
          ? tr('Moved to a project')
          : tr('Made available everywhere');
    case 'copied':
      return level === 'session'
        ? tr('Copied to a session')
        : level === 'project'
          ? tr('Copied to a project')
          : tr('Copied to everywhere');
  }
}

/** What a place is called where it is not the one everybody would think of. */
export interface PlaceNames {
  /** The session, on a page that is not its own. */
  session?: string;
  /** The account, where there are several. */
  account?: string;
  /** Another computer. */
  computer?: string;
}

/** Where a skill applies, for a sentence ("only in this session"). */
export function placeText(place: SkillPlace, names: PlaceNames = {}): string {
  switch (place.level) {
    case 'session':
      return names.session
        ? tr('only in the session {name}', { name: names.session })
        : tr('only in this session');
    case 'project':
      return tr('in every session of the project {name}', { name: lastPart(place.project) });
    case 'everywhere': {
      const computer = names.computer ?? tr('this {computer}', { computer: computerNoun() });
      return names.account
        ? tr('in every session of the account {name} on {computer}', {
            name: names.account,
            computer,
          })
        : tr('in every session on {computer}', { computer });
    }
  }
}

/** A path's last name. */
export function lastPart(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** The same place. */
export function samePlace(a: SkillPlace, b: SkillPlace): boolean {
  if (a.level === 'session') return b.level === 'session' && a.session === b.session;
  if (a.level === 'project') return b.level === 'project' && a.project === b.project;
  return b.level === 'everywhere' && (a.account ?? 'default') === (b.account ?? 'default');
}

/** The place as a query names it. */
export function placeQuery(place: SkillPlace, more: Record<string, string> = {}): string {
  const q = new URLSearchParams({ level: place.level });
  if (place.level === 'session') q.set('session', place.session);
  if (place.level === 'project') q.set('project', place.project);
  if (place.level === 'everywhere' && place.account) q.set('account', place.account);
  for (const [k, v] of Object.entries(more)) q.set(k, v);
  return q.toString();
}

// ─────────────────────────────── reading ───────────────────────────────

type Obj = Record<string, unknown>;

const obj = (v: unknown): Obj =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Obj) : {};
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const str = (v: unknown): string | undefined => (typeof v === 'string' && v ? v : undefined);
const num = (v: unknown): number | undefined =>
  typeof v === 'number' && Number.isFinite(v) ? v : undefined;
const strings = (v: unknown): string[] => list(v).filter((x): x is string => typeof x === 'string');

function place(v: unknown): SkillPlace | null {
  const o = obj(v);
  const session = str(o['session']);
  const project = str(o['project']);
  if (o['level'] === 'session' && session) return { level: 'session', session };
  if (o['level'] === 'project' && project) return { level: 'project', project };
  if (o['level'] !== 'everywhere') return null;
  const account = str(o['account']);
  return account ? { level: 'everywhere', account } : { level: 'everywhere' };
}

function row(v: unknown): SkillRow | null {
  const o = obj(v);
  const name = str(o['name']);
  if (!name) return null;
  return {
    name,
    command: str(o['command']) ?? `/${name}`,
    description: str(o['description']) ?? '',
    files: num(o['files']) ?? 1,
    bytes: num(o['bytes']) ?? 0,
    changedAt: num(o['changedAt']),
    byItself: o['byItself'] !== false,
    byHand: o['byHand'] !== false,
    linked: str(o['linked']),
    loaded: typeof o['loaded'] === 'boolean' ? o['loaded'] : undefined,
  };
}

const rows = (v: unknown): SkillRow[] => list(v).flatMap((r) => row(r) ?? []);

function group(v: unknown, name: (o: Obj) => string | undefined): SkillGroup | null {
  const o = obj(v);
  const at = place(o['place']);
  if (!at) return null;
  return {
    place: at,
    name: name(o) ?? '',
    folder: str(o['folder']),
    skills: rows(o['skills']),
    synced: num(o['synced']) ?? 0,
    projectName: str(o['projectName']),
    live: o['live'] === true,
  };
}

const projectName = (o: Obj) =>
  str(o['name']) ?? lastPart(str(o['project']) ?? str(obj(o['place'])['project']) ?? '');

const WHATS: readonly SkillWhat[] = ['added', 'replaced', 'edited', 'removed', 'moved', 'copied'];
const what = (v: unknown): SkillWhat => WHATS.find((w) => w === v) ?? 'edited';

function loading(v: unknown): SkillLoading | null {
  const o = obj(v);
  switch (o['state']) {
    case 'loaded':
    case 'afterTurn':
    case 'held':
    case 'notLoaded':
    case 'whenContinued':
      return { state: o['state'] };
    case 'failed':
      return { state: 'failed', error: str(o['error']) ?? '' };
    default:
      return null;
  }
}

export function normalizeSkills(v: unknown): SkillsView {
  const o = obj(v);
  return {
    everywhere: list(o['everywhere']).flatMap((g) => group(g, (x) => str(x['accountName'])) ?? []),
    projects: list(o['projects']).flatMap((g) => group(g, projectName) ?? []),
    folders: strings(o['folders']),
    sessions: list(o['sessions']).flatMap((g) => group(g, (x) => str(x['name'])) ?? []),
    changes: list(o['changes']).flatMap((c) => {
      const x = obj(c);
      const [id, name, at] = [str(x['id']), str(x['name']), place(x['place'])];
      if (!id || !name || !at) return [];
      return [
        {
          id,
          name,
          at: num(x['at']) ?? 0,
          what: what(x['what']),
          place: at,
          from: place(x['from']) ?? undefined,
          undoneAt: num(x['undoneAt']),
        },
      ];
    }),
  };
}

export function normalizeSessionSkills(v: unknown, session: string): SessionSkillsView {
  const o = obj(v);
  const own = obj(o['own']);
  return {
    can: own['can'] === true,
    why: str(own['why']) ?? '',
    loading: loading(own['loading']),
    own: {
      place: { level: 'session', session },
      name: '',
      skills: rows(own['skills']),
      synced: 0,
    },
    project: group(o['project'], projectName),
    everywhere: group(o['everywhere'], (x) => str(x['accountName'])),
  };
}

const ABOUTS: readonly SkillAbout[] = [
  'runs',
  'hooks',
  'tools',
  'programs',
  'secrets',
  'hidden',
  'model',
  'agent',
  'noDescription',
  'unread',
];

export function normalizeLook(v: unknown): SkillLook {
  const o = obj(v);
  const base = row(o);
  return {
    name: str(o['name']) ?? '',
    command: base?.command ?? str(o['command']) ?? '',
    description: str(o['description']) ?? '',
    when: str(o['when']),
    byItself: o['byItself'] !== false,
    byHand: o['byHand'] !== false,
    argumentHint: str(o['argumentHint']),
    text: str(o['text']) ?? '',
    files: list(o['files']).flatMap((f) => {
      const x = obj(f);
      const path = str(x['path']);
      return path ? [{ path, bytes: num(x['bytes']) ?? 0, text: x['text'] === true }] : [];
    }),
    bytes: num(o['bytes']) ?? 0,
    notes: list(o['notes']).flatMap((n) => {
      const x = obj(n);
      const about = ABOUTS.find((a) => a === x['about']);
      return about ? [{ about, items: strings(x['items']) }] : [];
    }),
    problem: str(o['problem']),
    rev: str(o['rev']) ?? '',
    linked: str(o['linked']),
    leftOut: strings(o['leftOut']),
    at: str(o['at']) ?? '',
  };
}

export function normalizeRead(v: unknown): SkillRead {
  const o = obj(v);
  return {
    read: str(o['read']) ?? '',
    more: num(o['more']) ?? 0,
    skills: list(o['skills']).map((s, i) => {
      const x = obj(s);
      return {
        index: num(x['index']) ?? i,
        name: str(x['name']) ?? '',
        at: str(x['at']) ?? '',
        description: str(x['description']) ?? '',
        files: num(x['files']) ?? 0,
        bytes: num(x['bytes']) ?? 0,
        problem: str(x['problem']),
      };
    }),
  };
}

export function normalizeDone(v: unknown): SkillDone {
  const o = obj(v);
  return {
    change: str(o['change']) ?? '',
    what: what(o['what']),
    name: str(o['name']) ?? '',
    place: place(o['place']) ?? { level: 'everywhere' },
    loading: loading(o['loading']),
  };
}

export function normalizeSentFiles(v: unknown): SkillSentFile[] {
  return list(obj(v)['files']).flatMap((f) => {
    const x = obj(f);
    const path = str(x['path']);
    if (!path) return [];
    const data = str(x['data']) ?? '';
    return [x['exec'] === true ? { path, data, exec: true } : { path, data }];
  });
}
