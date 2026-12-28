// The visual template editor's model (docs/TEAMS.md "Templates"): pure
// functions over a parsed `TeamTemplate` — where its nodes go, what an edit
// changes, which node or edge a problem is about. Every edit returns a new
// template and changes only what it is about: fields this version does not
// know (on the template, a role, the integration, a handoff) stay as they
// were, and a template typed as JSON may hold anything, so every read is
// tolerant.

import { tr } from '../../core/i18n/i18n';
import {
  BY_LEAD,
  BY_USER,
  Check,
  FOLDER_DESCRIPTION_MAX,
  FOLDER_ID_MAX,
  FOLDER_TITLE_MAX,
  FolderSlot,
  HANDOFF_NOTE_MAX,
  HOME_FOLDER,
  Handoff,
  Integration,
  MAX_FOLDERS,
  MAX_STAGES,
  MERGE_NODE,
  NodePosition,
  REVIEW_NODE,
  ROLE_ID_MAX,
  ReviewStage,
  RoleDef,
  RoleRunner,
  STAGE_ID_MAX,
  TeamTemplate,
  TemplateIssue,
  TemplateReview,
  byChatGpt,
  checksOf,
  giveTo,
  prefersChatGpt,
} from '../../core/teams';
import type { TemplateRoutine } from '../../core/routines';
import { teamIssues } from './template-teams';
import { toolIssues, toolsWithRole, toolsWithoutRole } from './template-tools';

/** The grid nodes snap to. */
export const GRID = 16;
/** Every node's size: a role's, and the merge node's. */
export const NODE_W = 184;
export const NODE_H = 104;
/** Room between two layers, and between the nodes of one layer. */
export const GAP_X = 104;
const GAP_Y = 24;
/** Where the first layer starts. */
const ORIGIN = 32;
/** The arrowhead's length. */
const ARROW = 9;

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What the editor has selected. */
export type Selection =
  | { kind: 'role'; id: string }
  | { kind: 'merge' }
  | { kind: 'review' }
  | { kind: 'handoff'; from: string; to: string }
  | null;

/** What a problem is about: a review stage's by its place (`stage`). */
export type IssueTarget =
  | { kind: 'role'; id: string; field?: string }
  | { kind: 'handoff'; from: string; to: string; field?: string }
  | { kind: 'merge'; field?: string }
  | { kind: 'review'; stage?: number; field?: string }
  | { kind: 'template'; field?: string };

/** An edge's curve, its arrowhead, its middle (where its note goes) and how
 * wide a note may be there. */
export interface EdgeGeometry {
  d: string;
  head: string;
  mid: NodePosition;
  room: number;
}

type Fields = Record<string, unknown>;

const isObject = (v: unknown): v is Fields => !!v && typeof v === 'object' && !Array.isArray(v);

/** `o` with `patch` applied: a key set to `undefined` is removed, the rest
 * are set (new keys go last, the others keep their place). */
function withFields<T extends object>(o: T, patch: Fields): T {
  const next: Fields = Object.assign<Fields, T>({}, o);
  for (const [k, v] of Object.entries(patch)) {
    if (v === undefined) delete next[k];
    else next[k] = v;
  }
  return next as T;
}

function without<T extends object>(o: T, key: string): T {
  const next: Fields = Object.assign<Fields, T>({}, o);
  delete next[key];
  return next as T;
}

// ───────────────────────────────────────────────────────────── reading

/** The roles the editor draws: objects with an id, the first of each id. */
export function rolesOf(t: TeamTemplate): RoleDef[] {
  if (!Array.isArray(t.roles)) return [];
  const seen = new Set<string>();
  return t.roles.filter((r): r is RoleDef => {
    if (!isObject(r) || typeof r.id !== 'string' || seen.has(r.id)) return false;
    seen.add(r.id);
    return true;
  });
}

/** The handoffs that name two roles (whether or not those exist). */
export function flowOf(t: TeamTemplate): Handoff[] {
  if (!Array.isArray(t.flow)) return [];
  return t.flow.filter(
    (h): h is Handoff => isObject(h) && typeof h.from === 'string' && typeof h.to === 'string',
  );
}

/** The handoffs the canvas draws: between two roles of the template, two
 * different ones, the first entry of each pair. */
export function drawnFlow(t: TeamTemplate): Handoff[] {
  const ids = new Set(rolesOf(t).map((r) => r.id));
  const seen = new Set<string>();
  return flowOf(t).filter((h) => {
    const key = `${h.from}\u0000${h.to}`;
    if (h.from === h.to || !ids.has(h.from) || !ids.has(h.to) || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

export function roleOf(t: TeamTemplate, id: string): RoleDef | undefined {
  return rolesOf(t).find((r) => r.id === id);
}

/** A role's title, else its id. */
export function titleOf(t: TeamTemplate, id: string): string {
  const title = roleOf(t, id)?.title;
  return typeof title === 'string' && title.trim() ? title : id;
}

export function leadOf(t: TeamTemplate): RoleDef | undefined {
  return rolesOf(t).find((r) => r.lead === true);
}

function integrationOf(t: TeamTemplate): Integration {
  return isObject(t.integration) ? (t.integration as Integration) : {};
}

/** The template's review, when it has one. */
function reviewOf(t: TeamTemplate): TemplateReview | undefined {
  return isObject(t.review) ? (t.review as TemplateReview) : undefined;
}

/** The review stages as they are, in order, whatever each is (a stage typed
 * as JSON may be anything: the panel shows it as an empty one). */
export function stagesOf(t: TeamTemplate): ReviewStage[] {
  const s = reviewOf(t)?.stages;
  return Array.isArray(s)
    ? s.map((x) => (isObject(x) ? (x as ReviewStage) : ({} as ReviewStage)))
    : [];
}

/** Whether the template reviews in stages (and so has the review node). */
export function hasStages(t: TeamTemplate): boolean {
  return stagesOf(t).length > 0;
}

/** The kinds its roles name (never the lead's). */
export function kindsOf(t: TeamTemplate): string[] {
  const out: string[] = [];
  for (const r of rolesOf(t)) {
    const k = typeof r.kind === 'string' ? r.kind.trim() : '';
    if (k && r.lead !== true && !out.includes(k)) out.push(k);
  }
  return out;
}

/** Who reviews at a stage, in words: a role's title, any role of a kind,
 * the lead, you. */
export function stageWho(t: TeamTemplate, by: unknown): string {
  const b = typeof by === 'string' ? by.trim() : '';
  if (b === BY_LEAD) return tr('The lead');
  if (b === BY_USER) return tr('You');
  if (roleOf(t, b)) return titleOf(t, b);
  if (kindsOf(t).includes(b)) return tr('Any {kind}', { kind: b });
  return b;
}

/** The roles a stage's `by` names: the role, the roles of the kind, the
 * lead; none for you. */
export function reviewersOf(t: TeamTemplate, by: unknown): string[] {
  const b = typeof by === 'string' ? by.trim() : '';
  if (!b || b === BY_USER) return [];
  if (b === BY_LEAD) {
    const lead = leadOf(t);
    return lead ? [lead.id] : [];
  }
  if (roleOf(t, b)) return [b];
  return rolesOf(t)
    .filter((r) => r.lead !== true && typeof r.kind === 'string' && r.kind.trim() === b)
    .map((r) => r.id);
}

/** What a role reviews as, as a stage's `by`: the lead as `lead`, any
 * other role by its id. */
export function stageByOf(t: TeamTemplate, role: string): string {
  return leadOf(t)?.id === role ? BY_LEAD : role;
}

/** "Reviewer → Lead → You": who reviews, stage after stage. */
export function stagesSummary(t: TeamTemplate): string {
  return stagesOf(t)
    .map((s) => {
      const who = stageWho(t, s.by) || '?';
      return s.finalOnly === true ? tr('{who} (final review only)', { who }) : who;
    })
    .join(' → ');
}

/** The role that merges: `integration.mergeBy` when set (`explicit`), else
 * the lead. */
export function mergerOf(t: TeamTemplate): { id: string; explicit: boolean } | null {
  const m = integrationOf(t).mergeBy;
  if (typeof m === 'string') return { id: m, explicit: true };
  const lead = leadOf(t);
  return lead ? { id: lead.id, explicit: false } : null;
}

/** An id of lower case letters, digits and inner `-`, at most `max`. */
function isSlug(id: string, max: number): boolean {
  return (
    id.length > 0 &&
    id.length <= max &&
    /^[a-z0-9-]+$/.test(id) &&
    !id.startsWith('-') &&
    !id.endsWith('-')
  );
}

/** A role id: lower case letters, digits and inner `-`, at most 32. */
export function isRoleId(id: string): boolean {
  return isSlug(id, ROLE_ID_MAX);
}

/** A folder id: as a role's, and never `home`. */
export function isFolderId(id: string): boolean {
  return isSlug(id, FOLDER_ID_MAX) && id !== HOME_FOLDER;
}

/** A template id: as a role's, at most 64. */
export function isTemplateId(id: string): boolean {
  return /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/.test(id);
}

/** A name as a template id ("Weekly newsletter" → `weekly-newsletter`). */
export function slugId(name: string): string {
  return name
    .toLowerCase()
    .replace(/đ/g, 'd')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+/, '')
    .slice(0, 64)
    .replace(/-+$/, '');
}

// ───────────────────────────────────────────────────────────── layout

export const snap = (v: number): number => Math.round(v / GRID) * GRID;

export function snapPos(p: NodePosition): NodePosition {
  return { x: snap(p.x), y: snap(p.y) };
}

function position(v: unknown): NodePosition | undefined {
  if (!isObject(v)) return undefined;
  const { x, y } = v;
  return typeof x === 'number' && Number.isFinite(x) && typeof y === 'number' && Number.isFinite(y)
    ? { x, y }
    : undefined;
}

export function boxOf(p: NodePosition): Box {
  return { x: p.x, y: p.y, w: NODE_W, h: NODE_H };
}

/** The box around `boxes` (one node's at the origin when there are none). */
export function bounds(boxes: readonly Box[]): Box {
  if (!boxes.length) return { x: 0, y: 0, w: NODE_W, h: NODE_H };
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  const right = Math.max(...boxes.map((b) => b.x + b.w));
  const bottom = Math.max(...boxes.map((b) => b.y + b.h));
  return { x, y, w: right - x, h: bottom - y };
}

/** The nodes: every role, the review node while there are review stages,
 * then the merge node. */
export function nodeKeys(t: TeamTemplate): string[] {
  return [...rolesOf(t).map((r) => r.id), ...(hasStages(t) ? [REVIEW_NODE] : []), MERGE_NODE];
}

/**
 * Where every node goes when nothing placed it: layers from left to right by
 * the flow — the lead first, each role after the roles that hand work to it
 * (a cycle is broken where it closes; work handed back to the lead does not
 * move it), the review node (with review stages) and the merge node last —
 * each layer centred, its roles in the template's order and then near the
 * roles they get work from.
 */
export function autoLayout(t: TeamTemplate): Record<string, NodePosition> {
  const ids = rolesOf(t).map((r) => r.id);
  const lead = leadOf(t)?.id;
  const next = new Map<string, string[]>(ids.map((id) => [id, []]));
  for (const h of drawnFlow(t)) {
    if (h.to !== lead) next.get(h.from)?.push(h.to);
  }
  // Depth first from the lead, then from each role in order: an edge back to
  // a role on the current path closes a cycle and is left out.
  const state = new Map<string, 'path' | 'done'>();
  const kept = new Map<string, string[]>(ids.map((id) => [id, []]));
  const finished: string[] = [];
  const visit = (id: string) => {
    state.set(id, 'path');
    for (const to of next.get(id) ?? []) {
      if (state.get(to) === 'path') continue;
      kept.get(id)?.push(to);
      if (!state.has(to)) visit(to);
    }
    state.set(id, 'done');
    finished.push(id);
  };
  for (const id of lead ? [lead, ...ids] : ids) {
    if (!state.has(id)) visit(id);
  }
  // The longest path to each role, in topological order (finish order
  // reversed): the lead in layer 0, every other role from layer 1.
  const layer = new Map<string, number>(ids.map((id) => [id, lead && id !== lead ? 1 : 0]));
  for (const id of finished.reverse()) {
    for (const to of kept.get(id) ?? []) {
      layer.set(to, Math.max(layer.get(to) ?? 0, (layer.get(id) ?? 0) + 1));
    }
  }
  const depth = ids.length ? Math.max(...layer.values()) : -1;
  const layers: string[][] = Array.from({ length: depth + 1 }, () => []);
  for (const id of ids) layers[layer.get(id) ?? 0].push(id);
  const from = new Map<string, string[]>(ids.map((id) => [id, []]));
  for (const [a, tos] of kept) for (const b of tos) from.get(b)?.push(a);

  const height = (n: number) => n * NODE_H + Math.max(0, n - 1) * GAP_Y;
  const tallest = Math.max(NODE_H, ...layers.map((l) => height(l.length)));
  const middle = ORIGIN + tallest / 2;
  const column = (i: number) => snap(ORIGIN + i * (NODE_W + GAP_X));
  const centre = new Map<string, number>();
  const out: Record<string, NodePosition> = {};
  layers.forEach((members, i) => {
    const top = middle - height(members.length) / 2;
    const slot = (j: number) => top + j * (NODE_H + GAP_Y) + NODE_H / 2;
    const keyed = members.map((id, j) => {
      const ys = (from.get(id) ?? [])
        .map((p) => centre.get(p))
        .filter((y): y is number => y !== undefined);
      return { id, j, key: ys.length ? ys.reduce((a, b) => a + b, 0) / ys.length : slot(j) };
    });
    keyed.sort((a, b) => a.key - b.key || a.j - b.j);
    keyed.forEach(({ id }, j) => {
      centre.set(id, slot(j));
      out[id] = { x: column(i), y: snap(slot(j) - NODE_H / 2) };
    });
  });
  const last = hasStages(t) ? depth + 2 : depth + 1;
  if (hasStages(t)) out[REVIEW_NODE] = { x: column(depth + 1), y: snap(middle - NODE_H / 2) };
  out[MERGE_NODE] = { x: column(last), y: snap(middle - NODE_H / 2) };
  return out;
}

/** Where every node is: its place in `layout`, else where nothing it holds
 * overlaps — the whole auto layout when `layout` places none of them. */
export function resolvedLayout(t: TeamTemplate): Record<string, NodePosition> {
  const keys = nodeKeys(t);
  const stored: Fields = isObject(t.layout) ? t.layout : {};
  const placed = new Map<string, NodePosition>();
  for (const k of keys) {
    const p = position(stored[k]);
    if (p) placed.set(k, p);
  }
  if (placed.size === keys.length) return Object.fromEntries(placed);
  const auto = autoLayout(t);
  if (!placed.size) return Object.fromEntries(keys.map((k) => [k, auto[k]]));
  const taken = [...placed.values()].map(boxOf);
  const out: Record<string, NodePosition> = {};
  for (const k of keys) {
    let p = placed.get(k);
    if (!p) {
      p = freeSpot(taken, auto[k]);
      taken.push(boxOf(p));
    }
    out[k] = p;
  }
  return out;
}

/** `t` with every node's place in its `layout` (the places it shows now), so
 * that a change to its roles or flow moves nothing. Other keys stay. */
export function withLayout(t: TeamTemplate): TeamTemplate {
  const stored = isObject(t.layout) ? (t.layout as Fields) : undefined;
  if (stored && nodeKeys(t).every((k) => position(stored[k]))) return t;
  return { ...t, layout: { ...(stored ?? {}), ...resolvedLayout(t) } } as TeamTemplate;
}

/** *Auto-arrange*: every node at its auto-layout place. */
export function arrange(t: TeamTemplate): TeamTemplate {
  const auto = autoLayout(t);
  const stored = isObject(t.layout) ? t.layout : {};
  const placed = Object.fromEntries(nodeKeys(t).map((k) => [k, auto[k]]));
  return { ...t, layout: { ...stored, ...placed } } as TeamTemplate;
}

/** A node moved to `p` (on the grid). */
export function moveNode(t: TeamTemplate, key: string, p: NodePosition): TeamTemplate {
  const base = withLayout(t);
  return { ...base, layout: { ...base.layout, [key]: snapPos(p) } };
}

/** The free place on the grid nearest `near` for a new node, clear of every
 * box in `taken` by a grid step. */
export function freeSpot(taken: readonly Box[], near: NodePosition): NodePosition {
  const start = snapPos(near);
  const free = (p: NodePosition) =>
    taken.every(
      (b) =>
        p.x + NODE_W + GRID <= b.x ||
        b.x + b.w + GRID <= p.x ||
        p.y + NODE_H + GRID <= b.y ||
        b.y + b.h + GRID <= p.y,
    );
  if (free(start)) return start;
  const step = GRID * 2;
  for (let ring = 1; ring <= 48; ring++) {
    const spots: NodePosition[] = [];
    for (let i = -ring; i <= ring; i++) {
      for (let j = -ring; j <= ring; j++) {
        if (Math.max(Math.abs(i), Math.abs(j)) === ring) {
          spots.push({ x: start.x + i * step, y: start.y + j * step });
        }
      }
    }
    const d = (p: NodePosition) => Math.hypot(p.x - start.x, p.y - start.y);
    spots.sort((a, b) => d(a) - d(b));
    const spot = spots.find(free);
    if (spot) return spot;
  }
  const right = Math.max(start.x, ...taken.map((b) => b.x + b.w));
  return { x: snap(right + GAP_X), y: start.y };
}

/** The curve from `a`'s right edge into `b`'s left edge. */
export function edgePath(a: Box, b: Box): EdgeGeometry {
  return curve(a.x + a.w, a.y + a.h / 2, b.x - 2, b.y + b.h / 2);
}

/** The curve from `a`'s right edge to a point (a handoff being drawn). */
export function linkPath(a: Box, p: NodePosition): EdgeGeometry {
  return curve(a.x + a.w, a.y + a.h / 2, p.x, p.y);
}

const r1 = (v: number) => Math.round(v * 10) / 10;

/** How far a curve's handles reach out of its ends. */
function reach(x1: number, y1: number, x2: number, y2: number): number {
  const span = x2 - x1;
  return span >= 24
    ? Math.max(40, span / 2)
    : Math.min(240, 80 + Math.abs(span) / 2 + Math.abs(y2 - y1) / 4);
}

function arrowHead(tipX: number, y: number): string {
  const x = tipX - ARROW;
  return `${r1(tipX)},${r1(y)} ${r1(x)},${r1(y - 5)} ${r1(x)},${r1(y + 5)}`;
}

function curve(x1: number, y1: number, tipX: number, y2: number): EdgeGeometry {
  const x2 = tipX - ARROW;
  const dx = reach(x1, y1, x2, y2);
  return {
    d: `M${r1(x1)},${r1(y1)} C${r1(x1 + dx)},${r1(y1)} ${r1(x2 - dx)},${r1(y2)} ${r1(x2)},${r1(y2)}`,
    head: arrowHead(tipX, y2),
    mid: { x: r1((x1 + x2) / 2), y: r1((y1 + y2) / 2) },
    room: Math.max(56, Math.min(160, x2 - x1 - 10)),
  };
}

/**
 * The edge from `a` into `b`, around the nodes in its way: when the plain
 * curve would run behind one of `others`, it leaves `a`, runs above (or
 * below) every node between them, and drops into `b` — so a long edge (the
 * lead assigning tasks to a role three layers on, who merges) never reads as
 * passing through another role. An edge back to a node on the left (work
 * sent back) loops out of `a`, runs under (or over) both, and comes into
 * `b` from its left.
 */
export function routeEdge(
  a: Box,
  b: Box,
  others: readonly Box[],
  side: 'above' | 'below',
  clearance = 24,
): EdgeGeometry {
  const plain = edgePath(a, b);
  const x1 = a.x + a.w;
  const y1 = a.y + a.h / 2;
  const tipX = b.x - 2;
  const y2 = b.y + b.h / 2;
  const x2 = tipX - ARROW;
  const g = 22;
  const level = (boxes: readonly Box[]) =>
    side === 'above'
      ? Math.min(...boxes.map((o) => o.y)) - clearance
      : Math.max(...boxes.map((o) => o.y + o.h)) + clearance;
  if (x2 < x1) {
    const lo = x2 - 2 * g;
    const hi = x1 + 2 * g;
    const yd = level([a, b, ...others.filter((o) => o.x + o.w > lo && o.x < hi)]);
    return {
      d:
        `M${r1(x1)},${r1(y1)} C${r1(hi)},${r1(y1)} ${r1(hi)},${r1(yd)} ${r1(x1)},${r1(yd)}` +
        ` L${r1(x2)},${r1(yd)} C${r1(lo)},${r1(yd)} ${r1(lo)},${r1(y2)} ${r1(x2)},${r1(y2)}`,
      head: arrowHead(tipX, y2),
      mid: { x: r1((x1 + x2) / 2), y: r1(yd) },
      room: Math.max(56, Math.min(160, x1 - x2 - 16)),
    };
  }
  if (x2 - x1 < 5 * g) return plain;
  const between = others.filter((o) => o !== a && o !== b && o.x + o.w > x1 && o.x < x2);
  const dx = reach(x1, y1, x2, y2);
  const at = (t: number) => {
    const u = 1 - t;
    return {
      x: u * u * u * x1 + 3 * u * u * t * (x1 + dx) + 3 * u * t * t * (x2 - dx) + t * t * t * x2,
      y: u * u * u * y1 + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t * y2,
    };
  };
  const blocked = between.some((o) =>
    Array.from({ length: 15 }, (_, i) => at((i + 1) / 16)).some(
      (p) => p.x > o.x - 2 && p.x < o.x + o.w + 2 && p.y > o.y - 2 && p.y < o.y + o.h + 2,
    ),
  );
  if (!blocked) return plain;
  const yd = level(between);
  const clear =
    side === 'above'
      ? Math.min(yd, y1 - clearance, y2 - clearance)
      : Math.max(yd, y1 + clearance, y2 + clearance);
  return {
    d:
      `M${r1(x1)},${r1(y1)} C${r1(x1 + g)},${r1(y1)} ${r1(x1 + g)},${r1(clear)} ${r1(x1 + 2 * g)},${r1(clear)}` +
      ` L${r1(x2 - 2 * g)},${r1(clear)} C${r1(x2 - g)},${r1(clear)} ${r1(x2 - g)},${r1(y2)} ${r1(x2)},${r1(y2)}`,
    head: arrowHead(tipX, y2),
    mid: { x: r1((x1 + x2) / 2), y: r1(clear) },
    room: Math.max(56, Math.min(160, x2 - x1 - 4 * g - 8)),
  };
}

// ───────────────────────────────────────────────────────────── roles

/** The role a new one starts as. */
export function newRole(id: string, title: string): RoleDef {
  return { id, title, model: 'sonnet', permissionMode: 'default' };
}

/** `base`, or `base-2`, `base-3`… — the first no role has (at most 32). */
export function uniqueRoleId(t: TeamTemplate, base: string): string {
  const taken = new Set(rolesOf(t).map((r) => r.id));
  const clean = base.slice(0, ROLE_ID_MAX).replace(/-+$/, '') || 'role';
  if (!taken.has(clean)) return clean;
  for (let n = 2; ; n++) {
    const suffix = `-${n}`;
    const id = clean.slice(0, ROLE_ID_MAX - suffix.length).replace(/-+$/, '') + suffix;
    if (!taken.has(id)) return id;
  }
}

/** A new role's id, `role-<n>` from the count of roles up, and its `n`. */
export function newRoleId(t: TeamTemplate): { id: string; n: number } {
  const taken = new Set(rolesOf(t).map((r) => r.id));
  let n = rolesOf(t).length + 1;
  while (taken.has(`role-${n}`)) n++;
  return { id: `role-${n}`, n };
}

/** Why `id` can't name a role (`current` is its own id), or ''. */
export function roleIdProblem(t: TeamTemplate, id: string, current?: string): string {
  if (!isRoleId(id)) {
    return tr('Use lower case letters, digits and - (at most {n}).', { n: ROLE_ID_MAX });
  }
  if (id !== current && rolesOf(t).some((r) => r.id === id)) {
    return tr('Another role is called {id}.', { id });
  }
  return '';
}

/** The roles as they are, whatever each is (JSON may hold anything). */
function rolesList(t: TeamTemplate): RoleDef[] {
  return Array.isArray(t.roles) ? t.roles : [];
}

/** `role` added at `at`. */
export function addRole(t: TeamTemplate, role: RoleDef, at: NodePosition): TeamTemplate {
  const base = withLayout(t);
  return {
    ...base,
    roles: [...rolesList(t), role] as RoleDef[],
    layout: { ...base.layout, [role.id]: snapPos(at) },
  };
}

/** A copy of role `id` (never the lead) at `at`, with the new id. */
export function duplicateRole(
  t: TeamTemplate,
  id: string,
  title: string,
  at: NodePosition,
): { template: TeamTemplate; id: string } | null {
  const src = roleOf(t, id);
  if (!src) return null;
  const copyId = uniqueRoleId(t, `${id}-copy`);
  const copy = without({ ...(structuredClone(src) as RoleDef), id: copyId, title }, 'lead');
  return { template: addRole(t, copy, at), id: copyId };
}

/** Whether role `id` may be deleted: any but the only lead. */
export function canRemove(t: TeamTemplate, id: string): boolean {
  const r = roleOf(t, id);
  if (!r) return false;
  return !(r.lead === true && rolesOf(t).filter((x) => x.lead === true).length === 1);
}

/** Role `id` gone, with its handoffs, the review stages it gave, the routines
 * that file tasks for it, its place, and `mergeBy` when it named it (the lead
 * merges then). */
export function removeRole(t: TeamTemplate, id: string): TeamTemplate {
  let next: TeamTemplate = {
    ...t,
    roles: rolesList(t).filter((r) => !(isObject(r) && r.id === id)) as RoleDef[],
  };
  if (Array.isArray(t.flow)) {
    next.flow = t.flow.filter((h) => !(isObject(h) && (h.from === id || h.to === id)));
  }
  if (isObject(t.integration) && t.integration.mergeBy === id) {
    next.integration = without(t.integration as Integration, 'mergeBy');
  }
  if (isObject(t.layout) && id in t.layout) next.layout = without(t.layout, id);
  if (id !== BY_LEAD && id !== BY_USER && stagesOf(t).some((s) => s.by === id)) {
    next = withStages(
      next,
      stagesList(t).filter((s) => !(isObject(s) && s['by'] === id)),
    );
  }
  if (hasRoutine(t, id)) {
    const rest = routinesList(t).filter((r) => !isRoutineOf(r, id));
    next = rest.length ? { ...next, routines: rest } : without(next, 'routines');
  }
  return toolsWithoutRole(next, id);
}

/** The routines it comes with, as they are, whatever each is. */
function routinesList(t: TeamTemplate): TemplateRoutine[] {
  return Array.isArray(t.routines) ? t.routines : [];
}

function isRoutineOf(r: unknown, role: string): boolean {
  return isObject(r) && isObject(r['task']) && r['task']['role'] === role;
}

/** Whether a routine it comes with files its task for role `id`. */
export function hasRoutine(t: TeamTemplate, id: string): boolean {
  return routinesList(t).some((r) => isRoutineOf(r, id));
}

/** Role `id` the lead, and no other: a lead runs here, in the home folder,
 * so its `machine` and its `folder` go. */
export function makeLead(t: TeamTemplate, id: string): TeamTemplate {
  if (!roleOf(t, id)) return t;
  const base = withLayout(t);
  return {
    ...base,
    roles: rolesList(t).map((r) => {
      if (!isObject(r)) return r;
      if (r.id === id) return toHome(without({ ...r, lead: true }, 'machine'));
      return 'lead' in r ? without(r, 'lead') : r;
    }) as RoleDef[],
  };
}

/** Role `r` in the home folder: no `folder`, and the home folder no longer
 * among the ones it uses besides. */
function toHome(r: RoleDef): RoleDef {
  if (!('folder' in r)) return r;
  const n = without(r, 'folder');
  if (!Array.isArray(r.addFolders) || !r.addFolders.includes(HOME_FOLDER)) return n;
  const rest = r.addFolders.filter((x) => x !== HOME_FOLDER);
  return rest.length ? { ...n, addFolders: rest } : without(n, 'addFolders');
}

/** Role `from` renamed `to`, and every handoff, review stage, routine,
 * `mergeBy` and the layout with it (a stage by `lead` stays the lead's). Unchanged when
 * `to` is taken or `from` missing. */
export function renameRole(t: TeamTemplate, from: string, to: string): TeamTemplate {
  if (from === to || !roleOf(t, from) || rolesOf(t).some((r) => r.id === to)) return t;
  const next: TeamTemplate = {
    ...toolsWithRole(t, from, to),
    roles: rolesList(t).map((r) =>
      isObject(r) && r.id === from ? { ...r, id: to } : r,
    ) as RoleDef[],
  };
  if (Array.isArray(t.flow)) {
    next.flow = t.flow.map((h) => {
      if (!isObject(h)) return h;
      let n = h;
      if (h.from === from) n = { ...n, from: to };
      if (h.to === from) n = { ...n, to };
      return n;
    }) as Handoff[];
  }
  if (isObject(t.integration) && t.integration.mergeBy === from) {
    next.integration = { ...(t.integration as Integration), mergeBy: to };
  }
  if (hasRoutine(t, from)) {
    next.routines = routinesList(t).map((r) =>
      isRoutineOf(r, from) ? { ...r, task: { ...r.task, role: to } } : r,
    );
  }
  if (isObject(t.layout) && from in t.layout) {
    next.layout = Object.fromEntries(
      Object.entries(t.layout).map(([k, v]) => [k === from ? to : k, v]),
    ) as Record<string, NodePosition>;
  }
  if (from !== BY_LEAD && from !== BY_USER && stagesOf(t).some((s) => s.by === from)) {
    return withStages(
      next,
      stagesList(t).map((s) => (isObject(s) && s['by'] === from ? { ...s, by: to } : s)),
    );
  }
  return next;
}

/** Who a template's role is for: one of the two, or ChatGPT where a computer
 * has it and Claude otherwise. */
export type RoleChoice = RoleRunner | 'either';

export function choiceOf(r: RoleDef): RoleChoice {
  return byChatGpt(r) ? 'chatgpt' : prefersChatGpt(r) ? 'either' : 'claude';
}

/** Role `id` given to Claude, to ChatGPT or to either; what only the one
 * before has goes with it (`giveTo`). */
export function giveRole(t: TeamTemplate, id: string, to: RoleChoice): TeamTemplate {
  let found = false;
  const roles = rolesList(t).map((r) => {
    if (found || !isObject(r) || r.id !== id) return r;
    found = true;
    const role = r as RoleDef;
    if (to !== 'either') return giveTo(role, to);
    // As Claude runs it where there is no ChatGPT.
    return prefersChatGpt(role) ? r : { ...giveTo(role, 'claude'), prefers: 'chatgpt' };
  });
  return found ? { ...t, roles: roles as RoleDef[] } : t;
}

/** Role `id` with `patch` (a field set to `undefined` is removed). */
export function updateRole(t: TeamTemplate, id: string, patch: Partial<RoleDef>): TeamTemplate {
  let found = false;
  const roles = rolesList(t).map((r) => {
    if (found || !isObject(r) || r.id !== id) return r;
    found = true;
    return withFields(r, patch);
  });
  return found ? { ...t, roles: roles as RoleDef[] } : t;
}

// ───────────────────────────────────────────────────────────── folders

/** The folders the editor shows: objects with an id, the first of each id. */
export function foldersOf(t: TeamTemplate): FolderSlot[] {
  if (!Array.isArray(t.folders)) return [];
  const seen = new Set<string>();
  return t.folders.filter((f): f is FolderSlot => {
    if (!isObject(f) || typeof f.id !== 'string' || seen.has(f.id)) return false;
    seen.add(f.id);
    return true;
  });
}

/** The folders as they are, whatever each is. */
function foldersList(t: TeamTemplate): FolderSlot[] {
  return Array.isArray(t.folders) ? t.folders : [];
}

/** A folder's title, else its id. */
export function folderTitleOf(t: TeamTemplate, id: string): string {
  const title = foldersOf(t).find((f) => f.id === id)?.title;
  return typeof title === 'string' && title.trim() ? title : id;
}

/** A new folder's id, `folder-<n>` from the count of folders up, and its `n`. */
export function newFolderId(t: TeamTemplate): { id: string; n: number } {
  const taken = new Set(foldersOf(t).map((f) => f.id));
  let n = foldersOf(t).length + 1;
  while (taken.has(`folder-${n}`)) n++;
  return { id: `folder-${n}`, n };
}

/** Why `id` can't name a folder (`current` is its own id), or ''. */
export function folderIdProblem(t: TeamTemplate, id: string, current?: string): string {
  if (id === HOME_FOLDER) {
    return tr('"home" is the folder the team is started on: give this one another id.');
  }
  if (!isFolderId(id)) {
    return tr('Use lower case letters, digits and - (at most {n}).', { n: FOLDER_ID_MAX });
  }
  if (id !== current && foldersOf(t).some((f) => f.id === id)) {
    return tr('Another folder is called {id}.', { id });
  }
  return '';
}

/** Who works in folder `id` (its `folder`) and who uses it as well
 * (`addFolders`), by their titles. */
export function folderUsers(t: TeamTemplate, id: string): { works: string[]; uses: string[] } {
  const roles = rolesOf(t);
  const has = (r: RoleDef) => Array.isArray(r.addFolders) && r.addFolders.includes(id);
  return {
    works: roles.filter((r) => r.folder === id).map((r) => titleOf(t, r.id)),
    uses: roles.filter((r) => r.folder !== id && has(r)).map((r) => titleOf(t, r.id)),
  };
}

/** `slot` after the template's other folders. */
export function addFolder(t: TeamTemplate, slot: FolderSlot): TeamTemplate {
  return { ...t, folders: [...foldersList(t), slot] };
}

/** Folder `id` with `patch` (a field set to `undefined` is removed). */
export function updateFolder(
  t: TeamTemplate,
  id: string,
  patch: Partial<FolderSlot>,
): TeamTemplate {
  let found = false;
  const folders = foldersList(t).map((f) => {
    if (found || !isObject(f) || f.id !== id) return f;
    found = true;
    return withFields(f, patch);
  });
  return found ? { ...t, folders: folders as FolderSlot[] } : t;
}

/** Folder `from` renamed `to`, and every role that works in it or uses it
 * with it. Unchanged when `to` can't name a folder or `from` is missing. */
export function renameFolder(t: TeamTemplate, from: string, to: string): TeamTemplate {
  const known = foldersOf(t).some((f) => f.id === from);
  if (from === to || !known || folderIdProblem(t, to, from)) return t;
  return {
    ...t,
    folders: foldersList(t).map((f) =>
      isObject(f) && f.id === from ? { ...f, id: to } : f,
    ) as FolderSlot[],
    roles: rolesList(t).map((r) => {
      if (!isObject(r)) return r;
      let n = r;
      if (r.folder === from) n = { ...n, folder: to };
      if (Array.isArray(r.addFolders) && r.addFolders.includes(from)) {
        n = { ...n, addFolders: r.addFolders.map((x) => (x === from ? to : x)) };
      }
      return n;
    }) as RoleDef[],
  };
}

/** Folder `id` gone: the roles that worked in it work in the home folder
 * (which they then no longer use besides), and no role uses it any more. */
export function removeFolder(t: TeamTemplate, id: string): TeamTemplate {
  const folders = foldersList(t).filter((f) => !(isObject(f) && f.id === id));
  const next: TeamTemplate = {
    ...t,
    roles: rolesList(t).map((r) => {
      if (!isObject(r)) return r;
      const n = r.folder === id ? toHome(r) : r;
      if (!Array.isArray(n.addFolders) || !n.addFolders.includes(id)) return n;
      const rest = n.addFolders.filter((x) => x !== id);
      return rest.length ? { ...n, addFolders: rest } : without(n, 'addFolders');
    }) as RoleDef[],
  };
  return folders.length ? { ...next, folders } : without(next, 'folders');
}

/** Role `id` working in folder `folder` ('' or `home`: the home folder);
 * that folder leaves the ones it uses as well (it works there). */
export function setRoleFolder(t: TeamTemplate, id: string, folder: string): TeamTemplate {
  const r = roleOf(t, id);
  if (!r) return t;
  const own = folder && folder !== HOME_FOLDER ? folder : '';
  const uses = Array.isArray(r.addFolders) ? r.addFolders : [];
  const rest = uses.filter((x) => x !== (own || HOME_FOLDER));
  return updateRole(t, id, {
    folder: own || undefined,
    addFolders: rest.length ? rest : undefined,
  });
}

/** The integration with `patch` (made when there was none). */
export function updateIntegration(t: TeamTemplate, patch: Partial<Integration>): TeamTemplate {
  if (!isObject(t.integration) && Object.values(patch).every((v) => v === undefined)) return t;
  return { ...t, integration: withFields(integrationOf(t), patch) };
}

/** A new check at the end of the template's (`integration.checks`), its id
 * one no other check has. */
export function addCheck(t: TeamTemplate): TeamTemplate {
  const list = checksOf(integrationOf(t));
  const taken = new Set(list.map((c) => c.id));
  let n = list.length + 1;
  while (taken.has(`check-${n}`)) n++;
  return updateIntegration(t, { checks: [...list, { id: `check-${n}`, cmd: '' }] });
}

/** Check `n` with `patch` (a field `undefined` is left out). */
export function updateCheck(t: TeamTemplate, n: number, patch: Partial<Check>): TeamTemplate {
  const list = checksOf(integrationOf(t));
  if (!list[n]) return t;
  return updateIntegration(t, {
    checks: list.map((c, i) => (i === n ? withFields(c, patch) : c)),
  });
}

/** The template without check `n` (and without `checks` once none is left). */
export function removeCheck(t: TeamTemplate, n: number): TeamTemplate {
  const list = checksOf(integrationOf(t)).filter((_, i) => i !== n);
  return updateIntegration(t, { checks: list.length ? list : undefined });
}

/** The template's own fields with `patch`. */
export function updateTemplate(t: TeamTemplate, patch: Partial<TeamTemplate>): TeamTemplate {
  return withFields(t, patch);
}

// ───────────────────────────────────────────────────────────── flow

export function hasHandoff(t: TeamTemplate, from: string, to: string): boolean {
  return flowOf(t).some((h) => h.from === from && h.to === to);
}

/** Whether role `from` can hand its work to `to` (a role; the merge node:
 * it merges then; the review node: it reviews in a stage of its own, when
 * none is its yet and there is room for one). */
export function canConnect(t: TeamTemplate, from: string, to: string): boolean {
  if (!roleOf(t, from)) return false;
  if (to === MERGE_NODE) return true;
  if (to === REVIEW_NODE) {
    const by = stageByOf(t, from);
    const stages = stagesOf(t);
    return stages.length < MAX_STAGES && !stages.some((s) => s.by === by);
  }
  return from !== to && !!roleOf(t, to) && !hasHandoff(t, from, to);
}

/** `from` → `to` added to the flow; to the merge node, `from` merges; to the
 * review node, `from` reviews in a new last stage. */
export function connect(t: TeamTemplate, from: string, to: string): TeamTemplate {
  if (to === MERGE_NODE) return roleOf(t, from) ? setMergeBy(t, from) : t;
  if (to === REVIEW_NODE) return canConnect(t, from, to) ? addStage(t, stageByOf(t, from)) : t;
  if (!canConnect(t, from, to)) return t;
  const base = withLayout(t);
  const flow = Array.isArray(t.flow) ? t.flow : [];
  return { ...base, flow: [...flow, { from, to }] };
}

/** Every `from` → `to` entry gone from the flow. */
export function disconnect(t: TeamTemplate, from: string, to: string): TeamTemplate {
  if (!Array.isArray(t.flow)) return t;
  const flow = t.flow.filter((h) => !(isObject(h) && h.from === from && h.to === to));
  if (flow.length === t.flow.length) return t;
  return { ...withLayout(t), flow };
}

/** The note on `from` → `to` (removed when blank). */
export function setHandoffNote(
  t: TeamTemplate,
  from: string,
  to: string,
  note: string,
): TeamTemplate {
  if (!Array.isArray(t.flow)) return t;
  return {
    ...t,
    flow: t.flow.map((h) =>
      isObject(h) && h.from === from && h.to === to
        ? withFields(h, { note: note.trim() ? note : undefined })
        : h,
    ) as Handoff[],
  };
}

/** Who merges: role `id`, or the lead when `undefined`. */
export function setMergeBy(t: TeamTemplate, id: string | undefined): TeamTemplate {
  return updateIntegration(t, { mergeBy: id });
}

// ───────────────────────────────────────────────────────────── review

/** The stages as they are, whatever each is. */
function stagesList(t: TeamTemplate): unknown[] {
  const s = reviewOf(t)?.stages;
  return Array.isArray(s) ? s : [];
}

/** `t` with `stages` as its review stages: without any, `review` keeps its
 * other fields (`maxRounds` counts the gate's failures too), and goes when
 * it has none left. */
function withStages(t: TeamTemplate, stages: unknown[]): TeamTemplate {
  const rest: Fields = { ...(reviewOf(t) ?? {}) };
  delete rest['stages'];
  if (stages.length) return { ...t, review: { ...rest, stages } as TemplateReview };
  return Object.keys(rest).length
    ? { ...t, review: rest as unknown as TemplateReview }
    : without(t, 'review');
}

/** A stage id from `by` (`reviewer`, `lead`, else `stage`), or it with `-2`,
 * `-3`… — the first no stage has (at most 32). */
export function newStageId(t: TeamTemplate, by: string): string {
  const taken = new Set(stagesOf(t).map((s) => s.id));
  const clean = isSlug(by, STAGE_ID_MAX) ? by : 'stage';
  if (!taken.has(clean)) return clean;
  for (let n = 2; ; n++) {
    const suffix = `-${n}`;
    const id = clean.slice(0, STAGE_ID_MAX - suffix.length).replace(/-+$/, '') + suffix;
    if (!taken.has(id)) return id;
  }
}

/** A new last stage reviewed by `by` (a role's id, a kind, `lead` or
 * `user`), when there is room for one. */
export function addStage(t: TeamTemplate, by: string): TeamTemplate {
  const stages = stagesList(t);
  if (stages.length >= MAX_STAGES) return t;
  return withStages(t, [...stages, { id: newStageId(t, by), by }]);
}

/** The stage at `index` with `patch` (a field set to `undefined` is
 * removed). */
export function updateStage(
  t: TeamTemplate,
  index: number,
  patch: Partial<ReviewStage>,
): TeamTemplate {
  const stages = stagesList(t);
  if (index < 0 || index >= stages.length) return t;
  return withStages(
    t,
    stages.map((s, i) => (i === index ? withFields(isObject(s) ? s : {}, patch) : s)),
  );
}

/** The stage at `index` gone. */
export function removeStage(t: TeamTemplate, index: number): TeamTemplate {
  const stages = stagesList(t);
  if (index < 0 || index >= stages.length) return t;
  return withStages(
    t,
    stages.filter((_, i) => i !== index),
  );
}

/** The stage at `index` one place earlier (`-1`) or later (`1`). */
export function moveStage(t: TeamTemplate, index: number, by: -1 | 1): TeamTemplate {
  const stages = [...stagesList(t)];
  const to = index + by;
  if (index < 0 || index >= stages.length || to < 0 || to >= stages.length) return t;
  [stages[index], stages[to]] = [stages[to], stages[index]];
  return withStages(t, stages);
}

/** The rounds a task's work gets from its role's conversation
 * (`review.maxRounds`; the default when `undefined`). */
export function setMaxRounds(t: TeamTemplate, n: number | undefined): TeamTemplate {
  const review = reviewOf(t);
  if (!review && n === undefined) return t;
  const next = withFields(review ?? ({} as TemplateReview), { maxRounds: n });
  return Object.keys(next).length ? { ...t, review: next } : without(t, 'review');
}

/** "Planner → Writer → QA": the flow as chains of role titles, joined by
 * " · " when it branches. Empty without a flow. */
export function flowSummary(t: TeamTemplate): string {
  const edges = drawnFlow(t);
  if (!edges.length) return '';
  const used = new Set<Handoff>();
  const into = new Set(edges.map((h) => h.to));
  const order = rolesOf(t).map((r) => r.id);
  const starts = [...order.filter((id) => !into.has(id)), ...order];
  const chains: string[][] = [];
  for (const start of starts) {
    for (;;) {
      const first = edges.find((h) => h.from === start && !used.has(h));
      if (!first) break;
      const chain = [start];
      let edge: Handoff | undefined = first;
      while (edge) {
        used.add(edge);
        chain.push(edge.to);
        const at: string = edge.to;
        edge =
          chain.indexOf(at) < chain.length - 1
            ? undefined
            : edges.find((h) => h.from === at && !used.has(h));
      }
      chains.push(chain);
    }
  }
  return chains.map((c) => c.map((id) => titleOf(t, id)).join(' → ')).join(' · ');
}

// ───────────────────────────────────────────────────────────── problems

/** What the editor sees at once, before the server's check: the template's
 * id and name, one lead, role ids, titles, the lead's computer, the flow's
 * ends and notes, whom `mergeBy` names, and the review stages' ids and who
 * reviews them. */
export function localIssues(t: TeamTemplate): TemplateIssue[] {
  const out: TemplateIssue[] = [];
  const add = (path: string, message: string) => out.push({ path, message });
  if (typeof t.id !== 'string' || !isTemplateId(t.id)) {
    add('id', tr('Use lower case letters, digits and - (at most {n}).', { n: 64 }));
  }
  if (typeof t.name !== 'string' || !t.name.trim()) add('name', tr('Give the template a name.'));
  const all = rolesList(t);
  const leads = all.filter((r) => isObject(r) && r['lead'] === true).length;
  if (!all.length) add('roles', tr('A team needs at least one role.'));
  else if (!leads) add('roles', tr('Make one role the lead.'));
  else if (leads > 1) add('roles', tr('Only one role can be the lead.'));
  const seen = new Set<string>();
  all.forEach((r, i) => {
    if (!isObject(r)) return;
    const id = typeof r['id'] === 'string' ? r['id'] : '';
    if (!isRoleId(id)) {
      add(
        `roles[${i}].id`,
        tr('Use lower case letters, digits and - (at most {n}).', { n: ROLE_ID_MAX }),
      );
    } else if (seen.has(id)) {
      add(`roles[${i}].id`, tr('Two roles are called {id}.', { id }));
    }
    seen.add(id);
    if (typeof r['title'] !== 'string' || !r['title'].trim()) {
      add(`roles[${i}].title`, tr('Give the role a title.'));
    }
    if (r['lead'] === true && typeof r['machine'] === 'string' && r['machine'].trim()) {
      add(`roles[${i}].machine`, tr('The lead runs on the computer that runs the team.'));
    }
  });
  const pairs = new Set<string>();
  if (Array.isArray(t.flow)) {
    t.flow.forEach((h, i) => {
      if (!isObject(h)) {
        add(`flow[${i}]`, tr('A handoff names the role it comes from and the one it goes to.'));
        return;
      }
      const from = typeof h['from'] === 'string' ? h['from'] : '';
      const to = typeof h['to'] === 'string' ? h['to'] : '';
      if (!seen.has(from)) add(`flow[${i}].from`, tr('No role is called "{id}".', { id: from }));
      if (!seen.has(to)) add(`flow[${i}].to`, tr('No role is called "{id}".', { id: to }));
      if (from && from === to) add(`flow[${i}]`, tr('A role cannot hand its work to itself.'));
      const key = `${from}\u0000${to}`;
      if (pairs.has(key)) add(`flow[${i}]`, tr('This handoff is there twice.'));
      pairs.add(key);
      const note = h['note'];
      if (note !== undefined && (typeof note !== 'string' || note.length > HANDOFF_NOTE_MAX)) {
        add(`flow[${i}].note`, tr('At most {n} characters.', { n: HANDOFF_NOTE_MAX }));
      }
    });
  }
  const m = integrationOf(t).mergeBy;
  if (m !== undefined && !seen.has(m)) {
    add('integration.mergeBy', tr('No role is called "{id}".', { id: String(m) }));
  }
  stageIssues(t, add);
  folderIssues(t, add);
  teamIssues(t, add);
  toolIssues(t, add);
  return out;
}

/** The checks the server makes on the review stages' ids and who reviews
 * them. */
function stageIssues(t: TeamTemplate, add: (path: string, message: string) => void): void {
  const stages = stagesOf(t);
  if (stages.length > MAX_STAGES)
    add('review.stages', tr('At most {n} stages.', { n: MAX_STAGES }));
  const ids = new Set<string>();
  const kinds = kindsOf(t);
  stages.forEach((s, i) => {
    const id = typeof s.id === 'string' ? s.id : '';
    if (!isSlug(id, STAGE_ID_MAX)) {
      add(
        `review.stages[${i}].id`,
        tr('Use lower case letters, digits and - (at most {n}).', { n: STAGE_ID_MAX }),
      );
    } else if (ids.has(id)) {
      add(`review.stages[${i}].id`, tr('Two stages are called {id}.', { id }));
    }
    ids.add(id);
    const by = typeof s.by === 'string' ? s.by.trim() : '';
    if (!by) {
      add(`review.stages[${i}].by`, tr('Say who reviews here.'));
    } else if (by !== BY_LEAD && by !== BY_USER && !roleOf(t, by) && !kinds.includes(by)) {
      add(`review.stages[${i}].by`, tr('No role or kind is called "{id}".', { id: by }));
    }
  });
}

/** The checks the server makes on a template's folders and the roles'
 * `folder` and `addFolders`. */
function folderIssues(t: TeamTemplate, add: (path: string, message: string) => void): void {
  const folders = foldersList(t);
  if (folders.length > MAX_FOLDERS) {
    add('folders', tr('At most {n} folders besides the home folder.', { n: MAX_FOLDERS }));
  }
  const slots = new Set<string>();
  folders.forEach((f, i) => {
    if (!isObject(f)) return;
    const id = typeof f.id === 'string' ? f.id : '';
    if (id === HOME_FOLDER) {
      add(
        `folders[${i}].id`,
        tr('"home" is the folder the team is started on: give this one another id.'),
      );
    } else if (!isFolderId(id)) {
      add(
        `folders[${i}].id`,
        tr('Use lower case letters, digits and - (at most {n}).', { n: FOLDER_ID_MAX }),
      );
    } else if (slots.has(id)) {
      add(`folders[${i}].id`, tr('Two folders are called {id}.', { id }));
    }
    slots.add(id);
    const title = typeof f.title === 'string' ? f.title : '';
    if (!title.trim()) add(`folders[${i}].title`, tr('Give the folder a title.'));
    else if ([...title].length > FOLDER_TITLE_MAX) {
      add(`folders[${i}].title`, tr('At most {n} characters.', { n: FOLDER_TITLE_MAX }));
    }
    const about = f.description;
    if (typeof about === 'string' && [...about].length > FOLDER_DESCRIPTION_MAX) {
      add(
        `folders[${i}].description`,
        tr('At most {n} characters.', { n: FOLDER_DESCRIPTION_MAX }),
      );
    }
  });
  rolesList(t).forEach((r, i) => {
    if (!isObject(r)) return;
    const folder = typeof r.folder === 'string' ? r.folder.trim() : '';
    if (folder) {
      if (r.lead === true) {
        add(`roles[${i}].folder`, tr('The lead works in the home folder.'));
      } else if (folder === HOME_FOLDER) {
        add(
          `roles[${i}].folder`,
          tr('Leave the folder out for a role that works in the home folder.'),
        );
      } else if (!slots.has(folder)) {
        add(`roles[${i}].folder`, tr('No folder is called "{id}".', { id: folder }));
      }
    }
    if (!Array.isArray(r.addFolders)) return;
    const own = folder || HOME_FOLDER;
    r.addFolders.forEach((x, j) => {
      const at = `roles[${i}].addFolders[${j}]`;
      if (typeof x !== 'string' || (x !== HOME_FOLDER && !slots.has(x))) {
        add(at, tr('No folder is called "{id}".', { id: String(x) }));
      } else if (x === own) {
        add(at, tr('A role already works in its own folder.'));
      } else if (r.addFolders?.slice(0, j).includes(x)) {
        add(at, tr('"{id}" is there twice.', { id: x }));
      }
    });
  });
}

/** What a problem at `path` (`roles[2].paths[0]`, `flow[1].to`,
 * `integration.mergeBy`) is about, in `t` as it was checked. */
export function issueTarget(t: TeamTemplate, path: string): IssueTarget {
  const role = /^roles\[(\d+)\](?:\.(\w+))?/.exec(path);
  if (role) {
    const r = rolesList(t)[Number(role[1])];
    return isObject(r) && typeof r['id'] === 'string'
      ? { kind: 'role', id: r['id'], ...(role[2] ? { field: role[2] } : {}) }
      : { kind: 'template', field: 'roles' };
  }
  const step = /^flow\[(\d+)\](?:\.(\w+))?/.exec(path);
  if (step) {
    const h = Array.isArray(t.flow) ? t.flow[Number(step[1])] : undefined;
    return isObject(h) && typeof h['from'] === 'string' && typeof h['to'] === 'string'
      ? { kind: 'handoff', from: h['from'], to: h['to'], ...(step[2] ? { field: step[2] } : {}) }
      : { kind: 'template', field: 'flow' };
  }
  if (path === 'integration' || path.startsWith('integration.')) {
    const field = path.slice('integration.'.length);
    return field && path !== 'integration' ? { kind: 'merge', field } : { kind: 'merge' };
  }
  const stage = /^review\.stages\[(\d+)\](?:\.(\w+))?/.exec(path);
  if (stage) {
    return {
      kind: 'review',
      stage: Number(stage[1]),
      ...(stage[2] ? { field: stage[2] } : {}),
    };
  }
  if (path === 'review' || path.startsWith('review.')) {
    const field = path.slice('review.'.length);
    return field && path !== 'review' ? { kind: 'review', field } : { kind: 'review' };
  }
  if (path === 'idleStopMinutes') return { kind: 'merge', field: path };
  const field = path.split(/[.[]/)[0];
  return field ? { kind: 'template', field } : { kind: 'template' };
}

/** The selection a problem leads to. */
export function selectionOf(target: IssueTarget): Selection {
  switch (target.kind) {
    case 'role':
      return { kind: 'role', id: target.id };
    case 'handoff':
      return { kind: 'handoff', from: target.from, to: target.to };
    case 'merge':
      return { kind: 'merge' };
    case 'review':
      return { kind: 'review' };
    default:
      return null;
  }
}
