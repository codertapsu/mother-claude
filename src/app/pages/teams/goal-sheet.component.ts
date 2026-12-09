import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Decision,
  GOAL_STATUS_LABELS,
  GoalFinished,
  GoalPatch,
  STATUS_LABELS,
  TeamGoal,
  TeamTask,
  TeamView,
  VerdictDraft,
  finalVerdictIsYours,
  finishWords,
  finishedWords,
  goalEnded,
  goalProgress,
  goalWorkUnderWay,
  reviewerWords,
} from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { VerdictFormComponent } from './verdict-form.component';
import { VerdictListComponent } from './verdict-list.component';
import { WorkDiffComponent } from './work-diff.component';

/** Whether a goal's final review waits for your verdict: at your stage. */
function waitsForYou(g: TeamGoal): boolean {
  return g.status === 'active' && g.review?.state === 'open' && g.review.at.reviewer === 'user';
}

/** The tone of a goal's status badge. */
export function goalTone(g: TeamGoal): string {
  switch (g.status) {
    case 'active':
      if (waitsForYou(g)) return 'warn';
      return g.review?.state === 'approved' ? 'ok' : 'working';
    case 'done':
      return 'ok';
    case 'planning':
      return g.askedAt ? 'warn' : 'info';
    default:
      return '';
  }
}

/** A goal's status in the user's words: what waits for them says so, and
 * where its final review is. */
export function goalStatusLabel(g: TeamGoal): string {
  if (g.status === 'planning' && g.askedAt) return tr('Waits for your approval');
  if (g.status === 'active' && g.review) {
    if (waitsForYou(g)) return tr('Waits for your final verdict');
    if (g.review.state === 'approved') return tr('Approved: the lead finishes it');
    if (g.review.state === 'open') return tr('In its final review');
  }
  const known = GOAL_STATUS_LABELS[g.status];
  return known ? tr(known) : g.status;
}

/**
 * One goal of the board: its brief, where its plan is written, its tasks,
 * its final review on the whole change (its stage, its verdicts, what the
 * change is) and how it was finished, the report of what came of it and
 * the rulings given on it; and what the user can do with it — approve the
 * plan the lead asked about, send it back with what to change, give a
 * verdict in its final review, record a ruling, cancel it. A phone can do
 * each.
 */
@Component({
  selector: 'mc-goal-sheet',
  imports: [
    FormsModule,
    SheetComponent,
    TimeAgoComponent,
    TPipe,
    VerdictFormComponent,
    VerdictListComponent,
    WorkDiffComponent,
  ],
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
          @if (g.review; as r) {
            <div class="final" [attr.data-final]="r.state">
              <div class="field-label">{{ 'Final review' | t }}</div>
              @switch (r.state) {
                @case ('approved') {
                  <p class="small">
                    {{ 'Every stage approved its whole change.' | t }}
                    @if (r.approvedAt) {
                      {{ ' ' }}<mc-time class="faint" [ms]="r.approvedAt" />
                    }
                  </p>
                }
                @case ('changes') {
                  <p class="small warn-line">
                    {{
                      'Changes asked at stage {stage}: the lead writes the fix tasks, and that stage reads the change again once they have ended.'
                        | t: { stage: r.at.stage }
                    }}
                  </p>
                }
                @default {
                  <p class="small">
                    {{
                      'At review stage {stage}, with {who} · round {round}'
                        | t: { stage: r.at.stage, who: finalWho(), round: r.at.round }
                    }}
                  </p>
                  @if (r.at.needsRuling) {
                    <p class="small warn-line">
                      {{ 'Changes asked for again: it waits for the lead’s ruling.' | t }}
                    </p>
                  }
                  @if (finalChild(); as c) {
                    <div class="small">
                      <button class="link" type="button" (click)="openTask.emit(c.id)">
                        <span class="faint">#{{ c.id }}</span> {{ 'its review task' | t }}</button
                      >{{ ' ' }}<span class="muted">· {{ taskStatus(c) }}</span>
                    </div>
                  } @else if (r.at.reviewer === 'role' || r.at.reviewer === 'kind') {
                    <p class="small muted">{{ 'Mother Claude opens its review task.' | t }}</p>
                  }
                }
              }
              @if (r.state !== 'approved' && underWay().length) {
                <p class="small muted">
                  {{ 'Its work is under way again: its review goes on once that has ended.' | t }}
                </p>
              }
              <mc-verdict-list subject="goal" [verdicts]="r.verdicts" />
            </div>
          }
          @if (finalYours()) {
            <mc-verdict-form
              subject="goal"
              [resetKey]="finalKey()"
              [approveOnly]="g.review?.state === 'changes'"
              [send]="sendVerdict"
            >
              @if (g.review?.state === 'changes') {
                <p class="small muted note">
                  {{
                    'Changes were asked for: the lead writes the fixes. Or approve the change as it is.'
                      | t
                  }}
                </p>
              } @else if (g.review?.at?.reviewer !== 'user') {
                <p class="small muted note">
                  {{
                    'It waits for {who} at this stage; your verdict counts in their place.'
                      | t: { who: finalWho() }
                  }}
                </p>
              }
            </mc-verdict-form>
          }
          @if (showsWork()) {
            <mc-work-diff [team]="team().id" [goal]="g.id" [version]="workVersion()" />
          }
          @if (g.finish; as f) {
            <div class="finish">
              <div class="field-label">{{ 'Finish step' | t }}</div>
              <p class="small">{{ finishedText(f) }}</p>
              @if (f.pullRequest) {
                <div class="mono small wrap">{{ f.pullRequest }}</div>
              }
            </div>
          } @else if (g.status === 'active' && g.review?.state === 'approved') {
            <div class="finish">
              <div class="field-label">{{ 'Finish step' | t }}</div>
              <p class="small">
                {{ finishStep() }}
                {{ 'Then the lead closes the goal with its report.' | t }}
              </p>
            </div>
          }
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
      .final {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
      }
      .final p,
      .finish p,
      .note {
        margin: 0;
      }
      .warn-line {
        color: var(--amber);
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
  /** Its tasks (reviews aside) that have not ended. */
  protected readonly underWay = computed(() =>
    goalWorkUnderWay(this.goal()?.id ?? -1, this.allTasks()),
  );
  /** Your verdict in its final review may be given now. */
  protected readonly finalYours = computed(() => {
    const g = this.goal();
    return !!g && finalVerdictIsYours(g, this.allTasks());
  });
  /** Who gives the verdict at its final review's stage. */
  protected readonly finalWho = computed(() => {
    const s = this.goal()?.review?.at;
    return s ? reviewerWords(this.team(), s) : '';
  });
  /** The review task open at its final review's stage. */
  protected readonly finalChild = computed(() => {
    const id = this.goal()?.review?.at.child;
    return id === undefined ? undefined : this.allTasks().find((t) => t.id === id);
  });
  /** A verdict begun is for this round at this stage. */
  protected readonly finalKey = computed(() => {
    const g = this.goal();
    const r = g?.review;
    return `${g?.id}|${r?.openedAt}|${r?.state}|${r?.at.stage}`;
  });
  /** Its whole change can be read: its plan was approved where Mother
   * Claude kept the commit, or its final review opened. */
  protected readonly showsWork = computed(() => {
    const g = this.goal();
    return !!g && g.status !== 'planning' && (!!g.base || !!g.review);
  });
  /** Where the change is: a new round, or the goal closing, reads it again. */
  protected readonly workVersion = computed(() => {
    const g = this.goal();
    return g ? `${g.status}|${g.review?.openedAt ?? ''}|${g.review?.head ?? ''}` : '';
  });
  /** What the lead does once the final review approved the goal. */
  protected readonly finishStep = computed(() => finishWords(this.team().integration));

  /** Your verdict, given in the goal's final review as it is now. */
  protected readonly sendVerdict = async (draft: VerdictDraft): Promise<void> => {
    const g = this.goal();
    if (!g) return;
    this.changed.emit(await this.api.reviewTeamGoal(this.team().id, g.id, draft));
  };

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
    return goalStatusLabel(g);
  }

  protected finishedText(f: GoalFinished): string {
    return finishedWords(f);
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
