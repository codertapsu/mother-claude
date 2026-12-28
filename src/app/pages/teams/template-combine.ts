// *Add from a template…* (docs/TEAMS.md "Adding roles from another
// template"): roles of one template added to another, with what belongs to
// them — the handoffs between them, the tools of other apps they use, the
// folders they work in, the routines that file their tasks. Pure functions
// over parsed templates; what the other one says of leading, reviewing and
// checking stays behind: the team has those of its own.

import { TemplateRoutine } from '../../core/routines';
import { OUTSIDE_TOOLS_MAX, OutsideTool } from '../../core/team-tools';
import {
  FOLDER_ID_MAX,
  FolderSlot,
  HOME_FOLDER,
  Handoff,
  MAX_FOLDERS,
  MAX_ROLES,
  NodePosition,
  ROLE_ID_MAX,
  RoleDef,
  TeamTemplate,
} from '../../core/teams';
import {
  GAP_X,
  NODE_W,
  addRole,
  autoLayout,
  bounds,
  boxOf,
  flowOf,
  foldersOf,
  freeSpot,
  kindsOf,
  leadOf,
  resolvedLayout,
  rolesOf,
} from './template-graph';
import { toolsOf } from './template-tools';

/** The most routines a template comes with (`TEMPLATE_ROUTINES_MAX`). */
export const TEMPLATE_ROUTINES_MAX = 5;
/** The longest role title. */
const TITLE_MAX = 60;

/** One added role: the id it had there, the one it has here. */
export interface AddedRole {
  from: string;
  id: string;
  title: string;
  /** It led there: here it is a worker. */
  led: boolean;
}

/** What cannot come along: there is no more room for it, or a running
 * team's folders and routines stay as they are. */
export interface LeftBehind {
  what: 'tool' | 'folder' | 'routine';
  name: string;
}

/** A template with roles of another one, and what came with them. */
export interface Combined {
  template: TeamTemplate;
  roles: AddedRole[];
  /** How many more roles than a template may have (0: they fit). */
  over: number;
  handoffs: number;
  tools: string[];
  folders: string[];
  routines: string[];
  left: LeftBehind[];
  /** The kinds whose tasks the added ones share with roles already there. */
  kinds: string[];
  /** The added ones (by title) that review at a stage there and at none here:
   * the reviews stay as they are, so nothing is handed to them for one. */
  unasked: string[];
}

/** What a review stage calls the lead and the user (the server's words): no
 * added role or kind goes by one. */
const RESERVED = ['lead', 'user'];

const text = (v: unknown): string => (typeof v === 'string' ? v.trim() : '');
const list = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];

/** Fields of `o` gone. */
function drop<T extends object>(o: T, ...keys: (keyof T & string)[]): T {
  const next = { ...o };
  for (const k of keys) delete next[k];
  return next;
}

/** `id`, or the first like it that is not `taken` (a role's id is never a
 * kind's name either): the next number for one that ends in a number
 * (`developer-1` → `developer-3`), else `<id>-2`. */
function freeId(taken: ReadonlySet<string>, id: string): string {
  if (!taken.has(id)) return id;
  const numbered = /^(.+)-(\d{1,3})$/.exec(id);
  const base = numbered?.[1] ?? id;
  for (let n = numbered ? Number(numbered[2]) + 1 : 2; ; n++) {
    const end = `-${n}`;
    const next = base.slice(0, ROLE_ID_MAX - end.length).replace(/-+$/, '') + end;
    if (!taken.has(next)) return next;
  }
}

/** A title no other role of `t` has: with its new number when its id got one
 * ("Developer 1" → "Developer 3"), else with the template it comes from. */
function freeTitle(t: TeamTemplate, r: RoleDef, id: string, from: TeamTemplate): string {
  const title = text(r.title) || r.id;
  if (!rolesOf(t).some((x) => text(x.title) === title)) return title;
  const [was, now] = [r.id, id].map((x) => /-(\d{1,3})$/.exec(x)?.[1]);
  const numbered = was && now && title.endsWith(` ${was}`);
  const next = numbered
    ? `${title.slice(0, -was.length)}${now}`
    : `${title} (${text(from.name) || from.id})`;
  return [...next].slice(0, TITLE_MAX).join('');
}

/** A kind the added roles may go by in `t`: theirs, unless a role is called
 * so (`ids`: every role's, the added ones among them), or roles of that kind
 * work in another folder. */
function freeKind(t: TeamTemplate, ids: ReadonlySet<string>, kind: string, folder: string): string {
  const elsewhere = rolesOf(t).filter((r) => text(r.folder) !== folder);
  return freeId(new Set([...ids, ...elsewhere.map((r) => text(r.kind))]), kind);
}

/** The folders the added roles need, in `t`: by the id each had there, the
 * one it has here. One of the same id and title is the same folder. */
function withFolders(
  t: TeamTemplate,
  from: TeamTemplate,
  roles: readonly RoleDef[],
  running: boolean,
): { template: TeamTemplate; ids: Map<string, string>; added: string[]; left: LeftBehind[] } {
  const used = new Set(roles.flatMap((r) => [text(r.folder), ...list(r.addFolders)]));
  const ids = new Map<string, string>();
  const added: string[] = [];
  const left: LeftBehind[] = [];
  const now: FolderSlot[] = [...foldersOf(t)];
  for (const f of foldersOf(from)) {
    if (f.id === HOME_FOLDER || !used.has(f.id)) continue;
    const name = text(f.title) || f.id;
    const same = now.find((x) => x.id === f.id && text(x.title) === text(f.title));
    if (same) {
      ids.set(f.id, f.id);
      continue;
    }
    if (running || now.length >= MAX_FOLDERS) {
      left.push({ what: 'folder', name });
      continue;
    }
    let id = f.id;
    for (let n = 2; now.some((x) => x.id === id); n++) {
      id = `${f.id.slice(0, FOLDER_ID_MAX - 4)}-${n}`;
    }
    ids.set(f.id, id);
    now.push({ ...structuredClone(f), id });
    added.push(name);
  }
  return { template: added.length ? { ...t, folders: now } : t, ids, added, left };
}

/** Role `r` in the folders it has here (`ids`): the home folder when its own
 * did not come along. */
function settledIn(r: RoleDef, ids: ReadonlyMap<string, string>): RoleDef {
  const own = ids.get(text(r.folder));
  const others = list(r.addFolders)
    .map((f) => (f === HOME_FOLDER ? f : ids.get(f)))
    // (A role already works in its own folder: the home one, without another.)
    .filter((f): f is string => !!f && f !== (own ?? HOME_FOLDER));
  const next = drop(r, 'folder', 'addFolders');
  if (own) next.folder = own;
  if (others.length) next.addFolders = [...new Set(others)];
  return next;
}

/** Where the added roles go: as they stand to each other, under the ones
 * already there. */
function placesBelow(
  t: TeamTemplate,
  from: TeamTemplate,
  roles: readonly RoleDef[],
): Record<string, NodePosition> {
  const theirs = autoLayout({
    ...drop(from, 'layout', 'review'),
    roles: roles.map((r) => drop(r, 'lead')),
  });
  const here = bounds(Object.values(resolvedLayout(t)).map(boxOf));
  const lead = leadOf(t);
  const left = lead ? (resolvedLayout(t)[lead.id]?.x ?? here.x) + NODE_W + GAP_X : here.x;
  const group = bounds(roles.map((r) => boxOf(theirs[r.id])));
  return Object.fromEntries(
    roles.map((r) => [
      r.id,
      {
        x: theirs[r.id].x - group.x + left,
        y: theirs[r.id].y - group.y + here.y + here.h + 48,
      },
    ]),
  );
}

/**
 * `t` with the roles `picks` names of `from`. Each comes whole — its
 * instructions, files, model, who runs it — under an id and a title no other
 * role has. The other lead comes as a worker (`t` has its own; one without
 * takes it as its lead), and where it stays behind, what was handed to and by
 * it goes to and from this one. `running`: the team runs, so its folders and
 * routines stay as they are, and the added roles work in its home folder.
 */
export function combine(
  t: TeamTemplate,
  from: TeamTemplate,
  picks: ReadonlySet<string>,
  opts: { running?: boolean } = {},
): Combined {
  const running = opts.running === true;
  const chosen = rolesOf(from).filter((r) => picks.has(r.id));
  const mine = leadOf(t);
  const theirLead = leadOf(from)?.id;
  const over = Math.max(0, rolesOf(t).length + chosen.length - MAX_ROLES);
  const folders = withFolders(t, from, chosen, running);
  const left = [...folders.left];
  const places = placesBelow(t, from, chosen);
  const were = new Set(kindsOf(t));

  const ids = new Map<string, string>();
  const taken = new Set([...RESERVED, ...rolesOf(t).map((r) => r.id), ...were]);
  for (const r of chosen) {
    // (Who leads here may be called so.)
    const id = r.lead === true && !mine ? r.id : freeId(taken, r.id);
    ids.set(r.id, id);
    taken.add(id);
  }
  const called = new Set([...RESERVED, ...rolesOf(t).map((r) => r.id), ...ids.values()]);

  let next = folders.template;
  const kindOf = new Map<string, string>();
  const roles: AddedRole[] = [];
  const kinds: string[] = [];
  for (const r of chosen) {
    const id = ids.get(r.id) ?? r.id;
    const title = freeTitle(next, r, id, from);
    const led = r.lead === true && !!mine;
    let role: RoleDef = { ...(structuredClone(r) as RoleDef), id, title };
    if (led) role = drop(role, 'lead', 'autostart');
    role = settledIn(role, folders.ids);
    const kind = text(r.kind);
    if (kind) {
      const now = kindOf.get(kind) ?? freeKind(t, called, kind, text(role.folder));
      kindOf.set(kind, now);
      role.kind = now;
      if (were.has(now) && !kinds.includes(now)) kinds.push(now);
    }
    const boxes = Object.values(resolvedLayout(next)).map(boxOf);
    next = addRole(next, role, freeSpot(boxes, places[r.id]));
    roles.push({ from: r.id, id, title, led });
  }

  // The handoffs between them; the other lead's go to this one while it
  // stays behind.
  const here = (id: string) =>
    ids.get(id) ?? (id === theirLead && chosen.length ? mine?.id : undefined);
  const flow: Handoff[] = flowOf(next).slice();
  const had = flow.length;
  for (const h of flowOf(from)) {
    const [a, b] = [here(h.from), here(h.to)];
    if (!a || !b || a === b || (!ids.has(h.from) && !ids.has(h.to))) continue;
    if (flow.some((x) => x.from === a && x.to === b)) continue;
    flow.push({ ...h, from: a, to: b });
  }
  if (flow.length > had) next = { ...next, flow };

  // The tools of other apps they use, for them alone.
  const tools: string[] = [];
  const all: OutsideTool[] = toolsOf(next).slice();
  for (const o of toolsOf(from)) {
    const users = (o.roles?.length ? o.roles : rolesOf(from).map((r) => r.id))
      .map((r) => ids.get(r))
      .filter((r): r is string => !!r);
    if (!users.length) continue;
    const at = all.findIndex((x) => text(x.tool) === text(o.tool));
    if (at >= 0) {
      // (One that names no role is every role's already.)
      const had = all[at].roles;
      if (had?.length) all[at] = { ...all[at], roles: [...new Set([...had, ...users])] };
    } else if (all.length < OUTSIDE_TOOLS_MAX) {
      all.push({ ...structuredClone(o), roles: users });
    } else {
      left.push({ what: 'tool', name: text(o.tool) });
      continue;
    }
    tools.push(text(o.tool));
  }
  if (tools.length) next = { ...next, outsideTools: all };

  // The routines that file a task for one of them, or for a kind of theirs.
  const routines: string[] = [];
  const kept: TemplateRoutine[] = Array.isArray(next.routines) ? next.routines.slice() : [];
  for (const r of Array.isArray(from.routines) ? from.routines : []) {
    const role = ids.get(text(r?.task?.role));
    const kind = kindOf.get(text(r?.task?.kind));
    if (!role && !kind) continue;
    const name = text(r.task.title);
    if (running || kept.length >= TEMPLATE_ROUTINES_MAX) {
      left.push({ what: 'routine', name });
      continue;
    }
    kept.push({
      ...structuredClone(r),
      task: { ...structuredClone(r.task), ...(role ? { role } : { kind }) },
    });
    routines.push(name);
  }
  if (routines.length) next = { ...next, routines: kept };

  // Who reviewed there: by its own name, or its kind's.
  const reviewers = (x: TeamTemplate) => new Set((x.review?.stages ?? []).map((s) => text(s?.by)));
  const [there, now] = [reviewers(from), reviewers(t)];
  const reads = (by: ReadonlySet<string>, r: RoleDef, id: string) =>
    by.has(id) || (!!text(r.kind) && by.has(text(r.kind)));
  const unasked = roles
    .filter((a) => {
      const [was, is] = [chosen, next.roles].map((l, i) =>
        l.find((r) => r.id === (i ? a.id : a.from)),
      );
      return !!was && !!is && !a.led && reads(there, was, a.from) && !reads(now, is, a.id);
    })
    .map((a) => a.title);

  return {
    template: chosen.length ? next : t,
    roles,
    over,
    handoffs: flow.length - had,
    tools,
    folders: folders.added,
    routines,
    left,
    kinds,
    unasked,
  };
}
