import { Component, effect, inject, input, output, signal, untracked } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { Routine, RoutineHistory, RoutineHistoryRun, routineLastText } from '../../core/routines';
import { STATUS_LABELS, TaskStatus } from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { formatUsd } from '../../shared/util';

/**
 * A routine's last runs (`GET …/routines/{rid}/history`), newest first:
 * when each ran and how it went, the task a filed one put on the board as
 * the board has it now, and what that task cost (estimates). Read again
 * whenever the routine runs.
 */
@Component({
  selector: 'mc-routine-history',
  imports: [TimeAgoComponent, TPipe],
  template: `
    @if (error()) {
      <p class="small muted history-error">
        {{ 'Its history could not be read: {error}' | t: { error: error() } }}
      </p>
    } @else if (history(); as h) {
      @if (!h.runs.length) {
        <p class="small muted">{{ 'It has not run yet.' | t }}</p>
      } @else {
        <ol class="runs small">
          @for (run of h.runs; track $index) {
            <li
              [attr.data-outcome]="run.outcome"
              [class.bad]="run.outcome === 'failed' || run.outcome === 'missed'"
            >
              <mc-time class="faint" [ms]="run.at" />
              <span class="what">{{ runText(run) }}</span>
              @if (run.title && run.task !== undefined) {
                <button class="link" type="button" (click)="openTask.emit(run.task)">
                  {{ run.title }}
                </button>
              }
              @if (run.status) {
                <span class="muted status">{{ statusText(run.status) }}</span>
              }
              @if (run.cost) {
                <span class="cost">{{ usd(run.cost.costUsd) }}</span>
              }
            </li>
          }
        </ol>
        @if (totalLine(h); as line) {
          <p class="small muted total">{{ line }}</p>
        }
      }
    } @else {
      <p class="small muted">{{ 'Loading…' | t }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .runs {
        margin: 0;
        padding-left: 1.1rem;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .runs li > * + * {
        margin-left: 0.4rem;
      }
      .runs li.bad .what {
        color: var(--warn, inherit);
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .link:hover {
        text-decoration: underline;
      }
      .cost {
        font-variant-numeric: tabular-nums;
      }
      p {
        margin: 0.2rem 0 0;
      }
    `,
  ],
})
export class RoutineHistoryComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<string>();
  readonly routine = input.required<Routine>();
  readonly openTask = output<number>();

  protected readonly history = signal<RoutineHistory | null>(null);
  protected readonly error = signal('');
  protected readonly usd = formatUsd;

  /** The read each run of the routine asks for; an older one's answer is
   * dropped. */
  private asked = 0;
  /** The run the shown history is of. */
  private shown = '';

  constructor() {
    effect(() => {
      const team = this.team();
      const r = this.routine();
      const key = `${r.id}:${r.runs}:${r.last?.at ?? 0}`;
      untracked(() => void this.load(team, r.id, key));
    });
  }

  private async load(team: string, id: string, key: string): Promise<void> {
    if (key === this.shown) return;
    this.shown = key;
    const n = ++this.asked;
    try {
      const h = await this.api.routineHistory(team, id);
      if (n !== this.asked) return;
      this.history.set(h);
      this.error.set('');
    } catch (e) {
      if (n !== this.asked) return;
      this.shown = '';
      this.error.set(describeError(e).text);
    }
  }

  protected runText(run: RoutineHistoryRun): string {
    return routineLastText({ last: run });
  }

  protected statusText(status: string): string {
    const label = STATUS_LABELS[status as TaskStatus];
    return label ? tr(label) : status;
  }

  protected totalLine(h: RoutineHistory): string {
    const parts: string[] = [];
    if (h.total?.tasks) {
      parts.push(tr('Est. {usd} for the tasks it filed.', { usd: formatUsd(h.total.costUsd) }));
    }
    if (h.pending === 1) parts.push(tr('{n} task end is still being read.', { n: h.pending }));
    else if (h.pending > 1) {
      parts.push(tr('{n} task ends are still being read.', { n: h.pending }));
    }
    return parts.join(' ');
  }
}
