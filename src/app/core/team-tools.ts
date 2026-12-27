// Tools of other apps a team's roles use (docs/TEAMS.md "Tools of other
// apps"): the template names them, and whoever starts the team says which run
// without a card.

/** The most a template names. */
export const OUTSIDE_TOOLS_MAX = 40;
/** The longest line on what one is for. */
export const OUTSIDE_TOOL_FOR_MAX = 200;

/** One a template names (`templates::OutsideTool`). */
export interface OutsideTool {
  /** Its exact name, as Claude Code has it: `mcp__<server>__<tool>`. */
  tool: string;
  description: string;
  /** The roles that use it; absent: every role. */
  roles?: string[];
}

/** Whether the account a role runs under has the server a tool comes from:
 * its settings name it, name none, or nobody here can say (a plugin's or
 * claude.ai's own, a role on another computer). */
export type ToolStanding = 'there' | 'missing' | 'unknown';

/** One as the start sheet and the team's page show it (`outside::ToolView`). */
export interface TeamTool {
  tool: string;
  description: string;
  server: string;
  /** It runs without a card in this team. */
  allowed: boolean;
  roles: { role: string; account: string; standing: ToolStanding }[];
}

/** How many a team's template names, and how many run without a card. */
export interface ToolCount {
  named: number;
  allowed: number;
}

/** The tools of one server, and the accounts without it. */
export interface ToolServer {
  server: string;
  tools: TeamTool[];
  /** The accounts (their ids) of roles that use one and have no such server. */
  missing: string[];
}

/** The server a tool comes from and its name there; `null`: no MCP tool's
 * name. */
export function toolParts(tool: string): { server: string; name: string } | null {
  const m = /^mcp__(.+?)__(.+)$/.exec(tool);
  return m && /^[A-Za-z0-9_-]+$/.test(tool) && tool.length <= 128
    ? { server: m[1], name: m[2] }
    : null;
}

/** `tools` by the server they come from, in the order they are named. */
export function byServer(tools: readonly TeamTool[]): ToolServer[] {
  const out: ToolServer[] = [];
  for (const t of tools) {
    let at = out.find((s) => s.server === t.server);
    if (!at) out.push((at = { server: t.server, tools: [], missing: [] }));
    at.tools.push(t);
    for (const r of t.roles) {
      if (r.standing === 'missing' && !at.missing.includes(r.account)) at.missing.push(r.account);
    }
  }
  return out;
}
