import { tr } from '../../core/i18n/i18n';
import { isPageRead } from '../../core/page-read';
import { IconName } from '../../shared/icon.component';

const TOOL_ICONS: Record<string, IconName> = {
  Bash: 'terminal',
  Read: 'file',
  Write: 'file',
  Edit: 'edit',
  MultiEdit: 'edit',
  NotebookEdit: 'edit',
  Grep: 'search',
  Glob: 'search',
  WebFetch: 'globe',
  WebSearch: 'globe',
  Agent: 'agents',
  Task: 'agents',
  Workflow: 'workflow',
  TodoWrite: 'list',
  // ChatGPT's (docs/CHATGPT.md).
  ImageGeneration: 'image',
  Network: 'globe',
};

export function toolIcon(name: string | undefined): IconName {
  if (!name) return 'terminal';
  if (isPageRead(name)) return 'globe';
  if (name.startsWith('mcp__')) return 'plug';
  return TOOL_ICONS[name] ?? 'terminal';
}

/** A tool as a step names it: by its own name, but for ChatGPT's picture
 * maker and Mother Claude's page reader, whose steps say what they are. */
export function toolLabel(name: string | undefined): string {
  if (!name) return tr('Tool');
  if (isPageRead(name)) return tr('Web page');
  return name === 'ImageGeneration' ? tr('Picture') : name;
}
