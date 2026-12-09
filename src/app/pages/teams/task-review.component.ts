import { Component, computed, inject, input, output } from '@angular/core';

import { ApiService } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  STATUS_LABELS,
  TeamTask,
  TeamView,
  VerdictDraft,
  gatePending,
  reviewerWords,
} from '../../core/teams';
import { VerdictFormComponent } from './verdict-form.component';
import { VerdictListComponent } from './verdict-list.component';

/** You may give the verdict on `t`'s work here: it waits in review at a
 * stage that is yours or the lead's, and no gate runs on it. */
export function verdictIsYours(t: TeamTask): boolean {
  return (
    t.status === 'review' &&
    !gatePending(t.gate) &&
    (t.review?.reviewer === 'user' || t.review?.reviewer === 'lead')
  );
}

/**
 * A task's review: the stage it is at (or was sent back from) and who
 * reviews it there, its review task, the verdicts on its work with their
 * findings, and — at a stage that is yours or the lead's — your verdict:
 * approve it on to the next stage (or done), or ask for changes, which
 * send it back to its role with your findings.
 */
@Component({
  selector: 'mc-task-review',
  imports: [TPipe, VerdictFormComponent, VerdictListComponent],
  template: `
    @if (task(); as t) {
      @if (t.review; as s) {
        <div class="stage" [attr.data-stage]="s.stage">
          @if (t.status === 'review') {
            <div class="small">
              {{
                'At review stage {stage}, with {who} · round {round}'
                  | t: { stage: s.stage, who: who(), round: s.round }
              }}
            </div>
            @if (s.needsRuling) {
              <p class="small warn-line">
                {{
                  'Sent back past its rounds with new sessions too: it waits for the lead’s ruling.'
                    | t
                }}
              </p>
            }
            @if (gateRuns()) {
              <p class="small muted">{{ 'Its gate runs first.' | t }}</p>
            }
            @if (child(); as c) {
              <div class="small">
                <button class="link" type="button" (click)="openTask.emit(c.id)">
                  <span class="faint">#{{ c.id }}</span> {{ 'its review task' | t }}</button
                >{{ ' ' }}<span class="muted">· {{ statusOf(c) }}</span>
              </div>
            } @else if (s.reviewer === 'role' || s.reviewer === 'kind') {
              <p class="small muted">{{ 'Mother Claude opens its review task.' | t }}</p>
            }
          } @else if (!ended()) {
            <div class="small muted">
              {{
                'Sent back at review stage {stage}, round {round}: it comes back there once its role is done.'
                  | t: { stage: s.stage, round: s.round }
              }}
            </div>
            @if (s.fresh) {
              <p class="small warn-line">
                {{ 'A new session of its role takes it, on a stronger model.' | t }}
              </p>
            }
          }
        </div>
      }

      <mc-verdict-list [verdicts]="t.verdicts" />

      @if (yours()) {
        <mc-verdict-form [resetKey]="t.id" [send]="send">
          @if (t.review?.reviewer === 'lead') {
            <p class="small muted note">
              {{ 'It waits for the lead’s review here; your verdict counts as the lead’s.' | t }}
            </p>
          }
        </mc-verdict-form>
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      :host:empty {
        display: none;
      }
      .warn-line {
        color: var(--amber);
        margin: 0.15rem 0 0;
      }
      .stage p {
        margin: 0.15rem 0 0;
      }
      .note {
        margin: 0;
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
    `,
  ],
})
export class TaskReviewComponent {
  private api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly task = input.required<TeamTask>();
  /** The board's tasks: its review task. */
  readonly tasks = input<TeamTask[]>([]);
  /** The task as your verdict left it. */
  readonly changed = output<TeamTask>();
  /** Its review task was clicked. */
  readonly openTask = output<number>();

  protected readonly ended = computed(() =>
    ['done', 'failed', 'cancelled'].includes(this.task().status),
  );
  protected readonly gateRuns = computed(() => gatePending(this.task().gate));
  protected readonly yours = computed(() => verdictIsYours(this.task()));
  protected readonly who = computed(() => {
    const s = this.task().review;
    return s ? reviewerWords(this.team(), s) : '';
  });
  /** The review task open at its stage, when the board has it. */
  protected readonly child = computed(() => {
    const id = this.task().review?.child;
    return id === undefined ? undefined : this.tasks().find((t) => t.id === id);
  });

  /** Your verdict, given on the task as it is now. */
  protected readonly send = async (draft: VerdictDraft): Promise<void> => {
    this.changed.emit(await this.api.reviewTeamTask(this.team().id, this.task().id, draft));
  };

  protected statusOf(t: TeamTask): string {
    return tr(STATUS_LABELS[t.status] ?? t.status);
  }
}
