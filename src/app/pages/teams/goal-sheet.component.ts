import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Decision,
  GOAL_STATUS_LABELS,
  GoalPatch,
  STATUS_LABELS,
  TeamGoal,
  TeamTask,
  TeamView,
  goalEnded,
  goalProgress,
} from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** The tone of a goal's status badge. */
export function goalTone(g: TeamGoal): string {
  switch (g.status) {
    case 'active':
      return 'working';
    case 'done':
      return 'ok';
    case 'planning':
      return g.askedAt ? 'warn' : 'info';
    default:
      return '';
  }
}

/**
 * One goal of the board: its brief, where its plan is written, its tasks,
 * the report of what came of it and the rulings given on it; and what the
 * user can do with it — approve the plan the lead asked about, send it back
 * with what to change, record a ruling, cancel it. A phone can do each.
 */
@Component({
  selector: 'mc-goal-sheet',
  imports: [FormsModule, SheetComponent, TimeAgoComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [title]="heading()" (closed)="closed.emit()">
      @if (goal(); as g) {
        <div class="stack">
          <div class="row">
            <span [class]="'badge ' + tone(g)">{{ statusLabel(g) }}</span>
            <span class="muted small"
              >{{ 'by {who}' | t: { who: g.createdBy } }} · <mc-time [ms]="g.createdAt"
            /></span>
          </div>
          @if (asked()) {
            <p class="notice warn ask">
              {{
                'The lead asks you to approve this plan: its tasks wait until you do, or until you send it back with what to change.'
                  | t
              }}
            </p>
          } @else if (g.status === 'planning') {
            <p class="muted small">
              {{
                byUser()
                  ? ('The lead plans it: once its tasks are written, it asks you to approve the plan.'
                    | t)
                  : ('The lead plans it, and sets it going once its tasks are written.' | t)
              }}
            </p>
          }
          @if (g.brief) {
            <p class="brief">{{ g.brief }}</p>
          }
          @if (g.planRef) {
            <div>
              <div class="field-label">{{ 'Plan file' | t }}</div>
              <div class="mono small wrap plan">{{ g.planRef }}</div>
            </div>
          }
          <div>
            <div class="field-label">{{ 'Tasks' | t }}</div>
            @if (tasks().length) {
              <p class="small muted count">
                {{
                  'Done: {done} of {total}' | t: { done: progress().done, total: progress().total }
                }}
              </p>
              <ul class="tasks">
                @for (t of tasks(); track t.id) {
                  <li class="small">
                    <button class="link" type="button" (click)="openTask.emit(t.id)">
                      <span class="faint">#{{ t.id }}</span> {{ t.title }}</button
                    >{{ ' ' }}<span class="muted">· {{ taskStatus(t) }}</span>
                  </li>
                }
              </ul>
            } @else {
              <p class="small muted">{{ 'No tasks yet: the lead writes them.' | t }}</p>
            }
          </div>
          @if (g.report) {
            <div class="card report">
              <div class="field-label">{{ 'Report' | t }}</div>
              <p class="brief">{{ g.report }}</p>
            </div>
          }
          @if (decisions().length) {
            <div>
              <div class="field-label">{{ 'Rulings' | t }}</div>
              @for (d of decisions(); track $index) {
                <div class="small ruling">
                  <div>
                    <strong>{{ d.decided }}</strong>
                    @if (d.task !== undefined) {
                      {{ ' '
                      }}<button class="link faint" type="button" (click)="openTask.emit(d.task)">
                        #{{ d.task }}
                      </button>
                    }
                  </div>
                  <div>{{ 'Why: {why}' | t: { why: d.why } }}</div>
                  <div class="muted">
                    {{ 'If it is wrong: {cost}' | t: { cost: d.costIfWrong } }}
                  </div>
                  <div class="faint">{{ d.by }} · <mc-time [ms]="d.at" /></div>
                </div>
              }
            </div>
          }
          @if (decisionsError()) {
            <p class="small muted" role="alert">
              {{ 'The rulings could not be read: {error}' | t: { error: decisionsError() } }}
            </p>
          }

          @if (!ended()) {
            @if (g.status === 'planning') {
              <label class="field">
                <span class="field-label">{{ 'What to change (to send it back)' | t }}</span>
                <textarea
                  name="send-back-note"
                  rows="2"
                  [disabled]="!asked()"
                  [ngModel]="note()"
                  (ngModelChange)="note.set($event)"
                ></textarea>
              </label>
            }
            <details class="rule">
              <summary class="muted small">{{ 'Record a ruling' | t }}</summary>
              <div class="stack">
                <label class="field">
                  <span class="field-label">{{ 'Decided' | t }}</span>
                  <input
                    name="decided"
                    [ngModel]="decided()"
                    (ngModelChange)="decided.set($event)"
                  />
                </label>
                <label class="field">
                  <span class="field-label">{{ 'Why' | t }}</span>
                  <input name="why" [ngModel]="why()" (ngModelChange)="why.set($event)" />
                </label>
                <label class="field">
                  <span class="field-label">{{ 'What it costs if it is wrong' | t }}</span>
                  <input name="cost" [ngModel]="cost()" (ngModelChange)="cost.set($event)" />
                </label>
                <div class="row">
                  <span class="spacer"></span>
                  <button
                    class="btn small"
                    type="button"
                    [disabled]="busy() || !ruling()"
                    (click)="rule()"
                  >
                    {{ 'Record the ruling' | t }}
                  </button>
                </div>
              </div>
            </details>
          }
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          @if (!ended()) {
            <div class="row actions">
              <button class="btn small danger" type="button" [disabled]="busy()" (click)="cancel()">
                {{ 'Cancel the goal' | t }}
              </button>
              <span class="spacer"></span>
              @if (g.status === 'planning') {
                @if (asked()) {
                  <button
                    class="btn small"
                    type="button"
                    [disabled]="busy() || !note().trim()"
                    (click)="sendBack()"
                  >
                    {{ 'Send back' | t }}
                  </button>
                }
                <button
                  class="btn small ok"
                  type="button"
                  [disabled]="busy()"
                  (click)="patch({ status: 'active' })"
                >
                  {{ 'Approve the plan' | t }}
                </button>
              }
            </div>
          }
          @if (g.history?.length) {
            <details>
              <summary class="muted small">{{ 'History' | t }}</summary>
              @for (h of g.history; track $index) {
                <div class="small note">
                  <mc-time class="faint" [ms]="h.at" /> {{ h.by }} · {{ h.action }}
                  @if (h.detail) {
                    <span class="muted"> — {{ h.detail }}</span>
                  }
                </div>
              }
            </details>
          }
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .brief {
        white-space: pre-wrap;
        margin: 0;
        overflow-wrap: anywhere;
      }
      .ask {
        margin: 0;
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .count {
        margin: 0.1rem 0 0.2rem;
      }
      .tasks {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      .tasks li + li {
        margin-top: 0.15rem;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        cursor: pointer;
        text-align: left;
      }
      .link:hover {
        text-decoration: underline;
      }
      .report {
        margin: 0;
      }
      .ruling {
        overflow-wrap: anywhere;
      }
      .ruling + .ruling {
        margin-top: 0.5rem;
      }
      .note {
        margin-top: 0.2rem;
        overflow-wrap: anywhere;
      }
      .actions {
        gap: 0.35rem;
      }
      .rule .stack {
        margin-top: 0.4rem;
      }
    `,
  ],
})
export class GoalSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  readonly goal = input<TeamGoal | null>(null);
  /** The board's tasks: the goal's show here. */
  readonly allTasks = input<TeamTask[]>([]);
  readonly closed = output<void>();
  readonly changed = output<TeamGoal>();
  /** A task of the goal (or one a ruling was given on) was clicked. */
  readonly openTask = output<number>();

  protected readonly note = signal('');
  protected readonly decided = signal('');
  protected readonly why = signal('');
  protected readonly cost = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly decisions = signal<Decision[]>([]);
  protected readonly decisionsError = signal('');

  protected readonly heading = computed(() => {
    const g = this.goal();
    return g ? `#${g.id} ${g.title}` : tr('Goal');
  });
  protected readonly ended = computed(() => {
    const g = this.goal();
    return !g || goalEnded(g);
  });
  /** The lead asked the user to approve its plan. */
  protected readonly asked = computed(() => {
    const g = this.goal();
    return g?.status === 'planning' && !!g.askedAt;
  });
  protected readonly byUser = computed(() => this.team().approvals?.plan === 'user');
  protected readonly tasks = computed(() => {
    const id = this.goal()?.id;
    return this.allTasks()
      .filter((t) => t.goalId === id)
      .sort((a, b) => a.id - b.id);
  });
  protected readonly progress = computed(() =>
    goalProgress(this.goal()?.id ?? -1, this.allTasks()),
  );
  protected readonly ruling = computed(
    () => !!(this.decided().trim() && this.why().trim() && this.cost().trim()),
  );

  constructor() {
    // The rulings, read again when the sheet opens or the goal changes.
    effect(() => {
      const g = this.goal();
      if (!this.open() || !g) {
        this.loadedFor = '';
        return;
      }
      void this.loadDecisions(g.id, g.updatedAt);
    });
    effect(() => {
      if (this.open()) this.error.set('');
    });
  }

  private loadedFor = '';

  private async loadDecisions(goal: number, at: number): Promise<void> {
    const key = `${goal}@${at}`;
    if (this.loadedFor === key) return;
    this.loadedFor = key;
    try {
      const r = await this.api.getTeamDecisions(this.team().id, { goal });
      if (this.loadedFor !== key) return;
      this.decisions.set(r.decisions);
      this.decisionsError.set('');
    } catch (e) {
      if (this.loadedFor !== key) return;
      this.decisions.set([]);
      this.decisionsError.set(describeError(e).text);
    }
  }

  protected tone(g: TeamGoal): string {
    return goalTone(g);
  }

  protected statusLabel(g: TeamGoal): string {
    if (g.status === 'planning' && g.askedAt) return tr('Waits for your approval');
    const known = GOAL_STATUS_LABELS[g.status];
    return known ? tr(known) : g.status;
  }

  protected taskStatus(t: TeamTask): string {
    const known = STATUS_LABELS[t.status];
    return known ? tr(known) : t.status;
  }

  protected async patch(patch: GoalPatch): Promise<boolean> {
    const g = this.goal();
    if (!g || this.busy()) return false;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.updateTeamGoal(this.team().id, g.id, patch));
      return true;
    } catch (e) {
      this.error.set(describeError(e).text);
      return false;
    } finally {
      this.busy.set(false);
    }
  }

  protected async sendBack(): Promise<void> {
    const g = this.goal();
    const note = this.note().trim();
    if (!g || !note || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.sendBackTeamGoal(this.team().id, g.id, note));
      this.note.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected async rule(): Promise<void> {
    const ok = await this.patch({
      ruling: {
        decided: this.decided().trim(),
        why: this.why().trim(),
        costIfWrong: this.cost().trim(),
      },
    });
    if (!ok) return;
    for (const s of [this.decided, this.why, this.cost]) s.set('');
  }

  protected async cancel(): Promise<void> {
    if (!confirm(tr('Cancel this goal? Its tasks that have not ended are cancelled with it.'))) {
      return;
    }
    await this.patch({ status: 'cancelled' });
  }
}
