import { NgTemplateOutlet } from '@angular/common';
import { ChangeDetectionStrategy, Component, computed, input, signal } from '@angular/core';

import { tr } from '../core/i18n/i18n';
import { TPipe } from '../core/i18n/t.pipe';
import { shownAs } from '../core/page-read';
import { UnifiedRow, editToRows, hunksToRows } from './diff';
import { DiffViewComponent } from './diff-view.component';
import { IconComponent } from './icon.component';
import { shortPath } from './util';

/** More access than its session has (ChatGPT's, `chatgpt::approvals`):
 * `never`: left out of what it may read and change. */
interface Access {
  write: string[];
  read: string[];
  never: string[];
  network: boolean;
}

/** One file's change: where it is moved, its diff, and how many of its lines
 * are not shown. */
interface FileChange {
  path: string;
  to?: string;
  rows: UnifiedRow[];
  more: number;
}

type Preview =
  | {
      kind: 'bash';
      command: string;
      description?: string;
      background?: boolean;
      timeout?: number;
      /** Where it runs, when that is not the session's folder. */
      cwd?: string;
      access?: Access;
    }
  | { kind: 'edit'; path: string; edits: UnifiedRow[][]; replaceAll?: boolean }
  | { kind: 'changes'; why?: string; files: FileChange[] }
  | { kind: 'access'; why?: string; access: Access }
  | { kind: 'write'; path: string; head: string; lines: number; shown: number }
  | { kind: 'read'; path: string; range?: string }
  | { kind: 'fetch'; url: string; host: string; prompt?: string }
  | { kind: 'search'; query: string; domains?: string }
  | { kind: 'mcp'; server: string; tool: string; json: string }
  | { kind: 'notebook'; path: string; source: string }
  | { kind: 'pattern'; pattern: string; path?: string }
  | { kind: 'json'; json: string };

const WRITE_PREVIEW_LINES = 40;

function str(v: unknown): string {
  return typeof v === 'string' ? v : v === undefined || v === null ? '' : JSON.stringify(v);
}

function pretty(v: unknown): string {
  try {
    const text = JSON.stringify(v ?? {}, null, 2);
    return text === '{}' ? '' : text;
  } catch {
    return '';
  }
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string' && !!x) : [];
}

/** Every file a card names: the ones it says the change of (`changes`), and
 * whatever else is in `files`. */
function changesOf(input: Record<string, unknown>): FileChange[] {
  const changes = (Array.isArray(input['changes']) ? input['changes'] : []) as unknown[];
  const out: FileChange[] = [];
  const named = new Set<string>();
  for (const c of changes) {
    const r = (c && typeof c === 'object' ? c : {}) as Record<string, unknown>;
    const path = str(r['path']);
    if (!path) continue;
    const to = str(r['to']) || undefined;
    const rows = Array.isArray(r['hunks']) ? hunksToRows(r['hunks']) : [];
    out.push({ path, to, rows, more: typeof r['more'] === 'number' ? r['more'] : 0 });
    named.add(path);
    if (to) named.add(to);
  }
  const others = strings(input['files']).filter((path) => !named.has(path));
  return [...out, ...others.map((path) => ({ path, rows: [], more: 0 }))];
}

function accessOf(raw: unknown): Access {
  const a = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  return {
    write: strings(a['write']),
    read: strings(a['read']),
    never: strings(a['never']),
    network: a['network'] === true,
  };
}

/** Parse a tool call's input into what a human needs to decide on it. */
export function buildPreview(tool: string, raw: unknown): Preview {
  const name = shownAs(tool);
  const input = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  if (name.startsWith('mcp__')) {
    const [, server = '', ...rest] = name.split('__');
    return { kind: 'mcp', server, tool: rest.join('__'), json: pretty(input) };
  }
  switch (name) {
    case 'Bash':
      return {
        kind: 'bash',
        command: str(input['command']),
        description: str(input['description']) || undefined,
        background: input['run_in_background'] === true,
        timeout: typeof input['timeout'] === 'number' ? input['timeout'] : undefined,
        cwd: str(input['cwd']) || undefined,
        access: input['access'] ? accessOf(input['access']) : undefined,
      };
    case 'Edit':
      // Several files at once, each with its diff (ChatGPT asks so).
      if (Array.isArray(input['files'])) {
        const why = str(input['description']) || undefined;
        return { kind: 'changes', why, files: changesOf(input) };
      }
      return {
        kind: 'edit',
        path: str(input['file_path']),
        edits: [editToRows(str(input['old_string']), str(input['new_string']))],
        replaceAll: input['replace_all'] === true,
      };
    case 'MultiEdit': {
      const edits = Array.isArray(input['edits']) ? (input['edits'] as unknown[]) : [];
      return {
        kind: 'edit',
        path: str(input['file_path']),
        edits: edits.map((e) => {
          const r = (e ?? {}) as Record<string, unknown>;
          return editToRows(str(r['old_string']), str(r['new_string']));
        }),
      };
    }
    case 'Write': {
      const content = str(input['content']);
      const lines = content ? content.split('\n') : [];
      return {
        kind: 'write',
        path: str(input['file_path']),
        head: lines.slice(0, WRITE_PREVIEW_LINES).join('\n'),
        lines: lines.length,
        shown: Math.min(lines.length, WRITE_PREVIEW_LINES),
      };
    }
    case 'Read': {
      const offset = input['offset'];
      const limit = input['limit'];
      return {
        kind: 'read',
        path: str(input['file_path']),
        range:
          typeof offset === 'number'
            ? tr('lines {from}–{to}', {
                from: offset,
                to: offset + (typeof limit === 'number' ? limit : 0),
              })
            : undefined,
      };
    }
    case 'Network':
    case 'WebFetch': {
      const url = str(input['url']);
      let host = url;
      try {
        host = new URL(url).host;
      } catch {
        /* not a URL: show it as is */
      }
      return { kind: 'fetch', url, host, prompt: str(input['prompt']) || undefined };
    }
    case 'WebSearch': {
      const allowed = input['allowed_domains'];
      return {
        kind: 'search',
        query: str(input['query']),
        domains: Array.isArray(allowed) ? allowed.join(', ') : undefined,
      };
    }
    case 'NotebookEdit':
      return {
        kind: 'notebook',
        path: str(input['notebook_path']),
        source: str(input['new_source']),
      };
    case 'Access':
      // More access for one answer (ChatGPT's, `chatgpt::approvals`).
      return {
        kind: 'access',
        why: str(input['description']) || undefined,
        access: accessOf(input),
      };
    case 'Grep':
    case 'Glob':
      return {
        kind: 'pattern',
        pattern: str(input['pattern']),
        path: str(input['path']) || undefined,
      };
    default:
      return { kind: 'json', json: pretty(input) };
  }
}

/**
 * What a tool call will actually do, before you approve it: the full Bash
 * command, an Edit as a diff, the head of a Write, the URL a fetch goes to,
 * an MCP server · tool with its arguments. Falls back to the input JSON.
 */
@Component({
  selector: 'mc-tool-preview',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [DiffViewComponent, IconComponent, NgTemplateOutlet, TPipe],
  template: `
    @let p = preview();
    <ng-template #wants let-a>
      @for (path of a.write; track path) {
        <p class="path">
          <mc-icon name="edit" [size]="13" /> {{ 'Change files in' | t }}
          <span class="mono">{{ short(path) }}</span>
        </p>
      }
      @for (path of a.read; track path) {
        <p class="path">
          <mc-icon name="file" [size]="13" /> {{ 'Read' | t }}
          <span class="mono">{{ short(path) }}</span>
        </p>
      }
      @for (path of a.never; track path) {
        <p class="path">
          <mc-icon name="eyeOff" [size]="13" /> {{ 'But never' | t }}
          <span class="mono">{{ short(path) }}</span>
        </p>
      }
      @if (a.network) {
        <p class="path"><mc-icon name="globe" [size]="13" /> {{ 'Use the network' | t }}</p>
      }
    </ng-template>
    @switch (p.kind) {
      @case ('bash') {
        @if (p.description) {
          <p class="desc">{{ p.description }}</p>
        }
        <pre class="code cmd"><span class="prompt" aria-hidden="true">$ </span>{{ p.command }}</pre>
        @if (p.access; as a) {
          <p class="desc">{{ 'With it, this command may also:' | t }}</p>
          <ng-container [ngTemplateOutlet]="wants" [ngTemplateOutletContext]="{ $implicit: a }" />
        }
        @if (p.cwd) {
          <p class="path other">
            <mc-icon name="folder" [size]="13" /> {{ 'It runs in another folder:' | t }}
            <span class="mono">{{ short(p.cwd) }}</span>
          </p>
        }
        <p class="meta">
          @if (cwd() && !p.cwd) {
            <span><mc-icon name="folder" [size]="12" /> {{ short(cwd()) }}</span>
          }
          @if (p.background) {
            <span>{{ 'runs in the background' | t }}</span>
          }
          @if (p.timeout) {
            <span>{{ 'timeout {n}s' | t: { n: p.timeout / 1000 } }}</span>
          }
        </p>
      }
      @case ('edit') {
        <p class="path mono"><mc-icon name="edit" [size]="13" /> {{ short(p.path) }}</p>
        @for (rows of p.edits; track $index) {
          <mc-diff-view class="diff" [rows]="rows" />
        }
        @if (p.replaceAll) {
          <p class="meta">
            <span>{{ 'replaces every occurrence' | t }}</span>
          </p>
        }
      }
      @case ('changes') {
        @if (p.why) {
          <p class="desc">{{ p.why }}</p>
        }
        @for (f of p.files; track $index) {
          <p class="path mono"><mc-icon name="edit" [size]="13" /> {{ short(f.path) }}</p>
          @if (f.to) {
            <p class="path">
              <mc-icon name="move" [size]="13" /> {{ 'Moved to' | t }}
              <span class="mono">{{ short(f.to) }}</span>
            </p>
          }
          @if (f.rows.length) {
            <mc-diff-view class="diff" [rows]="f.rows" />
          }
          @if (f.more) {
            <p class="path other">
              <mc-icon name="info" [size]="13" />
              {{ 'And {n} more lines that are not shown here.' | t: { n: f.more } }}
            </p>
          }
        }
      }
      @case ('access') {
        @if (p.why) {
          <p class="desc">{{ p.why }}</p>
        }
        <ng-container
          [ngTemplateOutlet]="wants"
          [ngTemplateOutletContext]="{ $implicit: p.access }"
        />
      }
      @case ('write') {
        <p class="path mono"><mc-icon name="file" [size]="13" /> {{ short(p.path) }}</p>
        <pre class="code">{{ p.head }}</pre>
        <p class="meta">
          <span>{{ writeLines(p.lines, p.shown) }}</span>
        </p>
      }
      @case ('read') {
        <p class="path mono"><mc-icon name="file" [size]="13" /> {{ short(p.path) }}</p>
        @if (p.range) {
          <p class="meta">
            <span>{{ p.range }}</span>
          </p>
        }
      }
      @case ('fetch') {
        <p class="host"><mc-icon name="globe" [size]="15" /> {{ p.host }}</p>
        <p class="url mono">{{ p.url }}</p>
        @if (p.prompt) {
          <p class="desc">{{ p.prompt }}</p>
        }
      }
      @case ('search') {
        <p class="host"><mc-icon name="search" [size]="15" /> {{ p.query }}</p>
        @if (p.domains) {
          <p class="meta">
            <span>{{ 'only {domains}' | t: { domains: p.domains } }}</span>
          </p>
        }
      }
      @case ('mcp') {
        <p class="host"><mc-icon name="plug" [size]="15" /> {{ p.server }} · {{ p.tool }}</p>
        @if (p.json) {
          <button class="btn ghost small" type="button" (click)="open.set(!open())">
            <mc-icon [name]="open() ? 'chevronDown' : 'chevronRight'" [size]="14" />
            {{ 'Arguments' | t }}
          </button>
          @if (open()) {
            <pre class="code">{{ p.json }}</pre>
          }
        }
      }
      @case ('notebook') {
        <p class="path mono"><mc-icon name="file" [size]="13" /> {{ short(p.path) }}</p>
        <pre class="code">{{ p.source }}</pre>
      }
      @case ('pattern') {
        <pre class="code">{{ p.pattern }}</pre>
        @if (p.path) {
          <p class="meta">
            <span>{{ 'in {path}' | t: { path: short(p.path) } }}</span>
          </p>
        }
      }
      @default {
        @if (p.kind === 'json' && p.json) {
          <button class="btn ghost small" type="button" (click)="open.set(!open())">
            <mc-icon [name]="open() ? 'chevronDown' : 'chevronRight'" [size]="14" />
            {{ open() ? ('Hide input' | t) : ('Show input' | t) }}
          </button>
          @if (open()) {
            <pre class="code">{{ p.json }}</pre>
          }
        }
      }
    }
    @if (truncated()) {
      <p class="meta">
        <span>{{ 'Preview shortened; the full request is loading…' | t }}</span>
      </p>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      p {
        margin: 0;
      }
      .desc {
        color: var(--muted);
        font-size: 0.85rem;
      }
      .code {
        margin: 0;
        padding: 0.5rem 0.65rem;
        background: var(--code-bg);
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        font-size: 0.8rem;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        max-height: 16rem;
        overflow: auto;
      }
      .cmd {
        font-size: 0.85rem;
      }
      .prompt {
        color: var(--faint);
        user-select: none;
      }
      .path,
      .host {
        display: flex;
        align-items: center;
        gap: 0.35rem;
        overflow-wrap: anywhere;
      }
      .other {
        color: var(--amber);
      }
      .host {
        font-weight: 600;
        font-size: 0.95rem;
      }
      .url {
        color: var(--muted);
        overflow-wrap: anywhere;
      }
      .meta {
        display: flex;
        flex-wrap: wrap;
        gap: 0.75rem;
        font-size: 0.75rem;
        color: var(--faint);
      }
      .meta span {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
      }
      .diff {
        max-height: 18rem;
      }
    `,
  ],
})
export class ToolPreviewComponent {
  readonly name = input.required<string>();
  readonly input = input<unknown>(undefined);
  /** The session's working directory (Bash runs there). */
  readonly cwd = input('');
  readonly truncated = input(false);

  protected readonly preview = computed(() => buildPreview(this.name(), this.input()));
  protected readonly open = signal(false);
  protected readonly short = shortPath;

  /** "120 lines · first 40 shown". */
  protected writeLines(lines: number, shown: number): string {
    const count = lines === 1 ? tr('1 line') : tr('{n} lines', { n: lines });
    return shown < lines ? tr('{count} · first {n} shown', { count, n: shown }) : count;
  }
}
