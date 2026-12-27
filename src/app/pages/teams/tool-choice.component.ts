import { ChangeDetectionStrategy, Component, computed, inject, input, model } from '@angular/core';

import { AccountsService } from '../../core/accounts.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamTool, byServer, toolParts } from '../../core/team-tools';

/**
 * Which of the tools of other apps a template names run without a card in a
 * team (docs/TEAMS.md "Tools of other apps"): each with what it is for and the
 * roles that use it, by the app it comes from — and which account has no such
 * app, where every call would fail.
 */
@Component({
  selector: 'mc-tool-choice',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @for (s of servers(); track s.server) {
      <fieldset class="app" [attr.data-server]="s.server">
        <legend>
          <strong>{{ s.server }}</strong>
          <span class="small muted">
            {{ '{n} of {all} without asking' | t: { n: ticked(s.tools), all: s.tools.length } }}
          </span>
          @if (may()) {
            <button class="link small" type="button" (click)="all(s.tools)">
              {{ ticked(s.tools) === s.tools.length ? ('None' | t) : ('All' | t) }}
            </button>
          }
        </legend>
        @for (a of s.missing; track a) {
          <p class="notice warn small" [attr.data-missing]="a">
            {{
              'The account {account} has no MCP server called {server}. Add it to Claude Code first, or every call fails.'
                | t: { account: account(a), server: s.server }
            }}
          </p>
        }
        @for (t of s.tools; track t.tool) {
          <label class="tool">
            <input
              type="checkbox"
              [attr.name]="'tool-' + t.tool"
              [checked]="allowed().includes(t.tool)"
              [disabled]="!may() && !allowed().includes(t.tool)"
              (change)="tick(t.tool, $any($event.target).checked)"
            />
            <span class="what">
              <span class="mono" [title]="t.tool">{{ name(t) }}</span>
              <span class="small">{{ t.description }}</span>
              @if (who(t); as roles) {
                <span class="small muted">{{ roles }}</span>
              }
            </span>
          </label>
        }
      </fieldset>
    }
    @if (unaskedRoles(); as roles) {
      <p class="field-hint" data-role="unprompted">
        {{ 'Without permission prompts, every tool runs, ticked or not: {roles}.' | t: { roles } }}
      </p>
    }
    @if (!may()) {
      <p class="field-hint">
        {{
          'Only the desktop app, or a device you let take dangerous actions, can let one run without asking.'
            | t
        }}
      </p>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
        min-width: 0;
      }
      .app {
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        margin: 0;
        padding: 0.35rem 0.7rem 0.55rem;
        min-width: 0;
      }
      legend {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.15rem 0.6rem;
        padding: 0 0.3rem;
        font-size: 0.9rem;
      }
      .tool {
        display: flex;
        align-items: baseline;
        gap: 0.5rem;
        padding: 0.2rem 0;
      }
      .what {
        display: flex;
        flex-wrap: wrap;
        gap: 0.05rem 0.6rem;
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .notice {
        margin: 0.3rem 0;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        font: inherit;
        cursor: pointer;
      }
      .link:hover {
        text-decoration: underline;
      }
    `,
  ],
})
export class ToolChoiceComponent {
  private readonly accounts = inject(AccountsService);

  readonly tools = input.required<readonly TeamTool[]>();
  /** What a role is called, by its id. */
  readonly titles = input.required<Readonly<Record<string, string>>>();
  /** The person may let one run without a card. */
  readonly may = input.required<boolean>();
  /** The roles that run without permission prompts, by their ids. */
  readonly unprompted = input<readonly string[]>([]);
  /** The ones that do, by name. */
  readonly allowed = model.required<readonly string[]>();

  protected readonly servers = computed(() => byServer(this.tools()));
  /** Those of them that use one of these tools, as they are called. */
  protected readonly unaskedRoles = computed(() => {
    const using = new Set(this.tools().flatMap((t) => t.roles.map((r) => r.role)));
    const ids = this.unprompted().filter((id) => using.has(id));
    return ids.map((id) => this.titles()[id] ?? id).join(', ');
  });

  protected ticked(tools: readonly TeamTool[]): number {
    return tools.filter((t) => this.allowed().includes(t.tool)).length;
  }

  protected name(t: TeamTool): string {
    return toolParts(t.tool)?.name ?? t.tool;
  }

  /** The roles that use it, unless all of them do. */
  protected who(t: TeamTool): string {
    const ids = t.roles.map((r) => r.role);
    if (!ids.length) return tr('no role Claude runs');
    const all = Object.keys(this.titles()).length;
    return ids.length === all ? '' : ids.map((id) => this.titles()[id] ?? id).join(', ');
  }

  protected account(id: string): string {
    return this.accounts.byId(id)?.name ?? id;
  }

  protected tick(tool: string, on: boolean): void {
    const rest = this.allowed().filter((t) => t !== tool);
    this.allowed.set(on ? [...rest, tool] : rest);
  }

  protected all(tools: readonly TeamTool[]): void {
    const these = tools.map((t) => t.tool);
    const rest = this.allowed().filter((t) => !these.includes(t));
    this.allowed.set(this.ticked(tools) === tools.length ? rest : [...rest, ...these]);
  }
}
