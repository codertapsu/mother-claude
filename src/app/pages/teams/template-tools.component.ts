import { Component, computed, inject } from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { OUTSIDE_TOOLS_MAX, OUTSIDE_TOOL_FOR_MAX, OutsideTool } from '../../core/team-tools';
import { IconComponent } from '../../shared/icon.component';
import { TemplateEditor } from './template-editor';
import { rolesOf } from './template-graph';
import { addTool, removeTool, toggleToolRole, toolsOf, updateTool } from './template-tools';

/**
 * The tools of other apps a template names, in the template editor: each by
 * its exact name, what the team uses it for, and the roles that do. Naming one
 * lets nobody use it: whoever starts the team says which run without a card.
 */
@Component({
  selector: 'mc-template-tools',
  imports: [IconComponent, TPipe],
  template: `
    @if (tools().length || ed.editable()) {
      <section class="tools">
        <div class="head">
          <h4 class="lbl">{{ 'Tools of other apps' | t }}</h4>
          <span class="spacer"></span>
          @if (ed.editable()) {
            <button
              class="btn small"
              type="button"
              name="add-tool"
              [disabled]="tools().length >= max"
              (click)="add()"
            >
              <mc-icon name="plus" [size]="13" /> {{ 'Add a tool' | t }}
            </button>
          }
        </div>
        <span class="field-hint">{{
          'Tools the roles use from your own MCP servers, such as a film studio or an issue tracker. Whoever starts a team says which of them run without asking; the others ask at each call.'
            | t
        }}</span>
        @for (i of issues(); track $index) {
          <p
            class="notice small"
            [class.error]="i.level === 'error'"
            [class.warn]="i.level !== 'error'"
          >
            {{ i.message }}
          </p>
        }
        @for (o of tools(); track $index; let n = $index) {
          <div class="tool" [attr.data-tool-slot]="n">
            <label class="field">
              <span class="lbl">{{ 'Name' | t }}</span>
              <input
                class="mono"
                [attr.name]="'tool-name-' + n"
                spellcheck="false"
                autocapitalize="off"
                maxlength="128"
                placeholder="mcp__studio__film_status"
                [value]="o.tool"
                [readOnly]="!ed.editable()"
                (input)="set(n, { tool: value($event).trim() })"
              />
            </label>
            <label class="field">
              <span class="lbl">{{ 'What for' | t }}</span>
              <input
                [attr.name]="'tool-for-' + n"
                [attr.maxlength]="forMax"
                [value]="o.description"
                [readOnly]="!ed.editable()"
                (input)="set(n, { description: value($event) })"
              />
            </label>
            <div class="row roles">
              <span class="lbl">{{ 'Who uses it' | t }}</span>
              @for (r of roles(); track r.id) {
                <label class="check small">
                  <input
                    type="checkbox"
                    [attr.name]="'tool-' + n + '-' + r.id"
                    [checked]="uses(o, r.id)"
                    [disabled]="!ed.editable()"
                    (change)="toggle(n, r.id, $any($event.target))"
                  />
                  <span>{{ r.title || r.id }}</span>
                </label>
              }
              @if (ed.editable()) {
                <span class="spacer"></span>
                <button
                  class="btn small danger"
                  type="button"
                  [attr.name]="'drop-tool-' + n"
                  (click)="drop(n)"
                >
                  <mc-icon name="trash" [size]="13" /> {{ 'Remove' | t }}
                </button>
              }
            </div>
          </div>
        }
      </section>
    }
  `,
  styles: [
    `
      .tools {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .head {
        display: flex;
        align-items: center;
        gap: 0.5rem;
      }
      .head h4,
      .notice {
        margin: 0;
      }
      .lbl {
        font-size: 0.78rem;
        color: var(--muted);
        font-weight: 600;
      }
      .tool {
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        padding: 0.55rem 0.65rem;
      }
      .roles {
        flex-wrap: wrap;
        gap: 0.2rem 0.8rem;
      }
    `,
  ],
})
export class TemplateToolsComponent {
  protected readonly ed = inject(TemplateEditor);
  protected readonly max = OUTSIDE_TOOLS_MAX;
  protected readonly forMax = OUTSIDE_TOOL_FOR_MAX;

  protected readonly tools = computed(() => toolsOf(this.ed.template()));
  protected readonly roles = computed(() => rolesOf(this.ed.template()));
  protected readonly issues = computed(() =>
    this.ed.issues().filter((i) => /^outsideTools(\[|$)/.test(i.path)),
  );

  protected value(e: Event): string {
    return (e.target as HTMLInputElement).value;
  }

  protected uses(o: OutsideTool, id: string): boolean {
    return !o.roles?.length || o.roles.includes(id);
  }

  protected add(): void {
    this.ed.apply(addTool(this.ed.template()));
  }

  protected set(n: number, patch: Partial<OutsideTool>): void {
    this.ed.apply(updateTool(this.ed.template(), n, patch));
  }

  protected toggle(n: number, id: string, box: HTMLInputElement): void {
    this.ed.apply(toggleToolRole(this.ed.template(), n, id, box.checked));
    // (The box as it is now: the last role stays.)
    const o = this.tools()[n];
    box.checked = !!o && this.uses(o, id);
  }

  protected drop(n: number): void {
    this.ed.apply(removeTool(this.ed.template(), n));
  }
}
