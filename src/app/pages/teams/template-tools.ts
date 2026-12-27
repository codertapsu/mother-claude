// The tools of other apps a template names (docs/TEAMS.md "Tools of other
// apps"), as the template editor changes them: pure edits on the parsed
// object, so what this version does not know survives, and the checks the
// server makes on them. By place, as one is empty while it is typed.

import { tr } from '../../core/i18n/i18n';
import {
  OUTSIDE_TOOLS_MAX,
  OUTSIDE_TOOL_FOR_MAX,
  OutsideTool,
  toolParts,
} from '../../core/team-tools';
import { TeamTemplate } from '../../core/teams';

const isObject = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown): string => (typeof v === 'string' ? v : '');

/** Mother Claude's own, which no template names. */
const OURS = 'mcp__plugin_mother-claude_mc__';

/** The tools as they are: objects only. */
export function toolsOf(t: TeamTemplate): OutsideTool[] {
  return Array.isArray(t.outsideTools)
    ? t.outsideTools.filter(isObject).map((o) => o as unknown as OutsideTool)
    : [];
}

function withTools(t: TeamTemplate, tools: OutsideTool[]): TeamTemplate {
  if (tools.length) return { ...t, outsideTools: tools };
  const next = { ...t };
  delete next.outsideTools;
  return next;
}

/** One more, of the last one's app and for its roles. */
export function addTool(t: TeamTemplate): TeamTemplate {
  const all = toolsOf(t);
  const last = all.at(-1);
  const server = last ? toolParts(text(last.tool))?.server : undefined;
  return withTools(t, [
    ...all,
    {
      tool: server ? `mcp__${server}__` : 'mcp__',
      description: '',
      ...(last?.roles?.length ? { roles: [...last.roles] } : {}),
    },
  ]);
}

/** The `n`th with `patch` (a field set to `undefined` is removed). */
export function updateTool(t: TeamTemplate, n: number, patch: Partial<OutsideTool>): TeamTemplate {
  return withTools(
    t,
    toolsOf(t).map((o, i) => {
      if (i !== n) return o;
      const next: Record<string, unknown> = { ...o };
      for (const [k, v] of Object.entries(patch)) {
        if (v === undefined) delete next[k];
        else next[k] = v;
      }
      return next as unknown as OutsideTool;
    }),
  );
}

export function removeTool(t: TeamTemplate, n: number): TeamTemplate {
  return withTools(
    t,
    toolsOf(t).filter((_, i) => i !== n),
  );
}

/** Role `id` of the `n`th on or off: none named is every role, so the last one
 * stays (one nobody uses is removed). */
export function toggleToolRole(t: TeamTemplate, n: number, id: string, on: boolean): TeamTemplate {
  const had = toolsOf(t)[n]?.roles ?? [];
  const all = t.roles.map((r) => r.id);
  const now = all.filter((r) => (r === id ? on : had.length ? had.includes(r) : true));
  if (!now.length) return t;
  return updateTool(t, n, { roles: now.length === all.length ? undefined : now });
}

/** Role `id` gone from every tool; one named for it alone goes with it. */
export function toolsWithoutRole(t: TeamTemplate, id: string): TeamTemplate {
  if (!toolsOf(t).some((o) => o.roles?.includes(id))) return t;
  return withTools(
    t,
    toolsOf(t).flatMap((o) => {
      if (!o.roles?.includes(id)) return [o];
      const roles = o.roles.filter((r) => r !== id);
      return roles.length ? [{ ...o, roles }] : [];
    }),
  );
}

/** Role `from` called `to` in every tool. */
export function toolsWithRole(t: TeamTemplate, from: string, to: string): TeamTemplate {
  if (!toolsOf(t).some((o) => o.roles?.includes(from))) return t;
  return withTools(
    t,
    toolsOf(t).map((o) =>
      o.roles?.includes(from) ? { ...o, roles: o.roles.map((r) => (r === from ? to : r)) } : o,
    ),
  );
}

/** What the server would refuse of them (`validate_outside_tools`), each
 * problem with its place. */
export function toolIssues(t: TeamTemplate, add: (path: string, message: string) => void): void {
  const all = toolsOf(t);
  if (all.length > OUTSIDE_TOOLS_MAX) {
    add('outsideTools', tr('At most {n} tools.', { n: OUTSIDE_TOOLS_MAX }));
  }
  all.forEach((o, i) => {
    const tool = text(o.tool);
    if (!toolParts(tool)) {
      add(
        `outsideTools[${i}].tool`,
        tr(
          'Give the tool’s exact name, as Claude Code has it: mcp__<server>__<tool>. No pattern, and no whole server.',
        ),
      );
    } else if (tool.startsWith(OURS)) {
      add(`outsideTools[${i}].tool`, tr('That is one of Mother Claude’s own tools.'));
    } else if (all.slice(0, i).some((b) => b.tool === tool)) {
      add(`outsideTools[${i}].tool`, tr('{tool} is named twice.', { tool }));
    }
    const what = text(o.description);
    if (!what.trim()) {
      add(`outsideTools[${i}].description`, tr('Say in a line what the team uses it for.'));
    } else if ([...what].length > OUTSIDE_TOOL_FOR_MAX) {
      add(
        `outsideTools[${i}].description`,
        tr('At most {n} characters.', { n: OUTSIDE_TOOL_FOR_MAX }),
      );
    }
  });
}
