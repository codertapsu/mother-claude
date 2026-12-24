import { ChangeDetectionStrategy, Component, computed, input, output, signal } from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { fileName } from '../../core/team-checks';
import { GoalResult, TeamGoal, TeamTask, TeamView, resultsOf } from '../../core/teams';
import { DeliverableViewComponent } from './deliverable-view.component';

/** This many are open at first: a campaign's posts are read in one go, a
 * long goal's files are opened one by one. */
const OPEN_FIRST = 6;

/**
 * A goal's results in one place (docs/TEAMS.md "A goal's results"): every
 * file its tasks delivered as Mother Claude's check found it — of one
 * delivered again, the newest —, each read here, with the role and the task
 * it came from.
 */
@Component({
  selector: 'mc-goal-results',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [DeliverableViewComponent, TPipe],
  template: `
    @if (results().length) {
      <div class="field-label">
        {{ 'Results' | t }} <span class="muted">({{ results().length }})</span>
      </div>
      @for (r of results(); track key(r); let i = $index) {
        <section class="result" [attr.data-result]="r.item.path">
          <div class="head">
            <strong class="name" [title]="r.item.path">{{ fileName(r.item.path) }}</strong>
            <span class="small muted">
              {{ by(r.task) }} ·
              <button class="link" type="button" (click)="openTask.emit(r.task.id)">
                {{ 'task #{id}' | t: { id: r.task.id } }}
              </button>
              @if (r.task.status !== 'done') {
                · {{ 'not accepted yet' | t }}
              }
            </span>
            <span class="spacer"></span>
            <button
              class="btn small"
              type="button"
              [attr.aria-expanded]="isOpen(r, i)"
              (click)="toggle(r, i)"
            >
              {{ isOpen(r, i) ? ('Hide' | t) : ('Read' | t) }}
            </button>
          </div>
          @if (isOpen(r, i)) {
            <mc-deliverable-view
              [team]="team().id"
              [task]="r.task.id"
              [n]="r.item.n"
              [version]="r.task.updatedAt"
            />
          }
        </section>
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        min-width: 0;
      }
      .result {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.55rem 0.7rem;
        min-width: 0;
      }
      .head {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.15rem 0.6rem;
      }
      .name {
        overflow-wrap: anywhere;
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
    `,
  ],
})
export class GoalResultsComponent {
  readonly team = input.required<TeamView>();
  readonly goal = input.required<TeamGoal>();
  /** The team's tasks. */
  readonly tasks = input.required<readonly TeamTask[]>();
  readonly openTask = output<number>();

  protected readonly fileName = fileName;
  protected readonly results = computed(() => resultsOf(this.goal().id, this.tasks()));
  /** The ones the person opened or closed, by their key. */
  private readonly said = signal<ReadonlyMap<string, boolean>>(new Map());

  protected key(r: GoalResult): string {
    return `${r.task.id}|${r.item.n}`;
  }

  protected isOpen(r: GoalResult, i: number): boolean {
    return this.said().get(this.key(r)) ?? i < OPEN_FIRST;
  }

  protected toggle(r: GoalResult, i: number): void {
    const open = !this.isOpen(r, i);
    this.said.update((m) => new Map(m).set(this.key(r), open));
  }

  protected by(t: TeamTask): string {
    return this.team().roles.find((r) => r.id === t.role)?.title ?? t.role ?? tr('The lead');
  }
}
