import { Component, computed, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Check,
  CommandToConfirm,
  GoalSuggestion,
  ReviewStage,
  TeamGoal,
  TeamView,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { commandToConfirm } from '../../core/team-checks';
import { GateConfirmComponent } from './gate-confirm.component';

const rec = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;

/** The stage a `stage` suggestion adds, when it reads as one. */
export function stageOf(s: GoalSuggestion): ReviewStage | null {
  const v = rec(s.value);
  return s.kind === 'stage' && v && typeof v['id'] === 'string' && typeof v['by'] === 'string'
    ? (v as ReviewStage)
    : null;
}

/** The check a `check` suggestion adds, when it reads as one. */
export function checkOf(s: GoalSuggestion): Check | null {
  const v = rec(s.value);
  return s.kind === 'check' && v && typeof v['id'] === 'string' && typeof v['cmd'] === 'string'
    ? (v as unknown as Check)
    : null;
}

/** The rounds a `reviewRounds` suggestion sets. */
export function roundsOf(s: GoalSuggestion): number | null {
  return s.kind === 'reviewRounds' && typeof s.value === 'number' ? s.value : null;
}

/**
 * The lead's suggestions at a goal's close (`Goal.suggestions`): a line
 * for a role's charter, the review rounds, a stage, a check. Each shows
 * its whole text and why; nothing changes until you apply one, as your own
 * edit of the team (`POST …/suggestions/{s}/apply`, with every check such
 * an edit has: a check's command confirmed first), and, if you ask, of the
 * template it was made from. Dismissing one leaves the team as it is.
 */
@Component({
  selector: 'mc-goal-suggestions',
  imports: [FormsModule, GateConfirmComponent, TimeAgoComponent, TPipe],
  template: `
    <div class="field-label">{{ 'The lead suggests' | t }}</div>
    @for (s of goal().suggestions ?? []; track s.id) {
      <div
        class="card suggestion"
        [attr.data-suggestion]="s.id"
        [class.decided]="s.state !== 'open'"
      >
        <strong class="what">{{ heading(s) }}</strong>
        @switch (s.kind) {
          @case ('charterAppend') {
            <blockquote class="text">{{ s.text }}</blockquote>
          }
          @case ('stage') {
            @if (stage(s); as st) {
              <div class="small">
                {{ 'Reviewed by {by}' | t: { by: st.by } }}
                @if (st.focus) {
                  · {{ st.focus }}
                }
              </div>
              @if (st.classes?.length) {
                <div class="small muted">
                  {{ 'For tasks of class: {classes}' | t: { classes: st.classes!.join(', ') } }}
                </div>
              }
              @if (st.paths?.length) {
                <div class="small muted">
                  {{ 'When a task changes: {paths}' | t: { paths: st.paths!.join(', ') } }}
                </div>
              }
            }
          }
          @case ('check') {
            @if (check(s); as c) {
              <code class="cmd">{{ c.cmd }}</code>
              @if (c.whole) {
                <div class="small muted">{{ "On a goal's whole change" | t }}</div>
              }
              @if (c.classes?.length) {
                <div class="small muted">
                  {{ 'For tasks of class: {classes}' | t: { classes: c.classes!.join(', ') } }}
                </div>
              }
              @if (c.paths?.length) {
                <div class="small muted">
                  {{ 'When a task changes: {paths}' | t: { paths: c.paths!.join(', ') } }}
                </div>
              }
            }
          }
        }
        @if (s.kind !== 'charterAppend' && s.text) {
          <p class="small text">{{ s.text }}</p>
        }
        <p class="small">{{ 'Why: {why}' | t: { why: s.why } }}</p>
        <div class="faint small">{{ s.suggestedBy }} · <mc-time [ms]="s.suggestedAt" /></div>
        @if (s.state === 'open') {
          @if (s.kind === 'other') {
            <p class="small muted">
              {{ 'This version of Mother Claude cannot apply this kind of suggestion.' | t }}
            </p>
          } @else {
            <label class="check small">
              <input
                type="checkbox"
                name="also-template"
                [ngModel]="also()[s.id] ?? false"
                (ngModelChange)="setAlso(s.id, $event)"
              />
              {{ 'Also in the template “{name}”' | t: { name: team().templateName } }}
            </label>
          }
          @if (confirm(); as c) {
            @if (c.id === s.id) {
              <mc-gate-confirm
                [command]="c.command"
                [label]="'Apply and let it run' | t"
                [busy]="busy() === s.id"
                (confirmed)="apply(s, $event)"
                (cancelled)="confirm.set(null)"
              />
            }
          }
          @if (errors()[s.id]; as e) {
            <p class="notice error small" role="alert">{{ e }}</p>
          }
          <div class="row">
            <span class="spacer"></span>
            <button
              class="btn ghost"
              type="button"
              name="dismiss"
              [disabled]="busy() !== null"
              (click)="dismiss(s)"
            >
              {{ 'Dismiss||a suggestion' | t }}
            </button>
            @if (s.kind !== 'other') {
              <button
                class="btn primary"
                type="button"
                name="apply"
                [disabled]="busy() !== null || confirm()?.id === s.id"
                (click)="apply(s)"
              >
                {{ busy() === s.id ? ('Applying…' | t) : ('Apply' | t) }}
              </button>
            }
          </div>
        } @else if (s.decided; as d) {
          <div class="small muted decided-by">
            {{
              s.state === 'applied'
                ? ('Applied by {who}' | t: { who: d.by })
                : ('Dismissed by {who}' | t: { who: d.by })
            }}
            · <mc-time [ms]="d.at" />
          </div>
        }
        @if (notes()[s.id]; as n) {
          <p class="notice small" role="status">{{ n }}</p>
        }
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .suggestion {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      .suggestion.decided {
        opacity: 0.8;
      }
      .text {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      blockquote.text {
        margin: 0;
        padding-left: 0.6rem;
        border-left: 3px solid var(--border);
      }
      .cmd {
        display: block;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      p {
        margin: 0;
      }
      .row {
        display: flex;
        gap: 0.5rem;
        align-items: center;
      }
      .spacer {
        flex: 1;
      }
    `,
  ],
})
export class GoalSuggestionsComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly goal = input.required<TeamGoal>();
  /** The goal as the server has it after an apply or a dismiss. */
  readonly changed = output<TeamGoal>();

  protected readonly busy = signal<number | null>(null);
  protected readonly errors = signal<Record<number, string>>({});
  protected readonly notes = signal<Record<number, string>>({});
  protected readonly also = signal<Record<number, boolean>>({});
  /** The commands a check would run, shown before it is applied. */
  protected readonly confirm = signal<{ id: number; command: CommandToConfirm } | null>(null);
  protected readonly stage = stageOf;
  protected readonly check = checkOf;

  private readonly roleTitles = computed(
    () => new Map(this.team().roles.map((r) => [r.id, r.title] as const)),
  );

  protected heading(s: GoalSuggestion): string {
    switch (s.kind) {
      case 'charterAppend': {
        const role = s.role ?? '';
        return tr('A line for the charter of {role}', {
          role: this.roleTitles().get(role) ?? role,
        });
      }
      case 'reviewRounds':
        return tr('Review rounds: {n}', { n: roundsOf(s) ?? String(s.value ?? '') });
      case 'stage':
        return tr('A review stage: {stage}', { stage: stageOf(s)?.id ?? '' });
      case 'check': {
        const c = checkOf(s);
        return tr('A check: {check}', { check: c?.title || c?.id || '' });
      }
      default:
        return tr('A change this version does not know');
    }
  }

  protected setAlso(id: number, on: boolean): void {
    this.also.update((a) => ({ ...a, [id]: on }));
  }

  private say(map: 'errors' | 'notes', id: number, text: string): void {
    this[map].update((m) => {
      const next = { ...m };
      if (text) next[id] = text;
      else delete next[id];
      return next;
    });
  }

  protected async apply(s: GoalSuggestion, acceptCommand?: string): Promise<void> {
    this.busy.set(s.id);
    this.say('errors', s.id, '');
    this.say('notes', s.id, '');
    const alsoTemplate = this.also()[s.id] ?? false;
    try {
      const res = await this.api.applyGoalSuggestion(this.team().id, this.goal().id, s.id, {
        ...(acceptCommand ? { acceptCommand } : {}),
        ...(alsoTemplate ? { alsoTemplate } : {}),
      });
      this.confirm.set(null);
      this.say(
        'notes',
        s.id,
        [
          s.kind === 'charterAppend'
            ? tr('Applied: {role} takes it at its next start.', {
                role: this.roleTitles().get(s.role ?? '') ?? s.role ?? '',
              })
            : tr('Applied to the team.'),
          !alsoTemplate
            ? ''
            : res.template
              ? tr('Its template has it too, as a new version.')
              : tr('Its template could not be saved: change it under Teams › Templates.'),
        ]
          .filter(Boolean)
          .join(' '),
      );
      if (res.goal) this.changed.emit(res.goal);
    } catch (e) {
      const command = commandToConfirm(e);
      if (command) this.confirm.set({ id: s.id, command });
      else this.say('errors', s.id, describeError(e).text);
    } finally {
      this.busy.set(null);
    }
  }

  protected async dismiss(s: GoalSuggestion): Promise<void> {
    this.busy.set(s.id);
    this.say('errors', s.id, '');
    try {
      const g = await this.api.dismissGoalSuggestion(this.team().id, this.goal().id, s.id);
      if (this.confirm()?.id === s.id) this.confirm.set(null);
      this.changed.emit(g);
    } catch (e) {
      this.say('errors', s.id, describeError(e).text);
    } finally {
      this.busy.set(null);
    }
  }
}
