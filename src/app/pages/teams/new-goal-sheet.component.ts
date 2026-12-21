import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamGoal, TeamView, goalEnded, goalsInOrder } from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';

/** Add a goal to a team's board: the lead plans it (and, when the user
 * approves the team's plans, asks for the plan's approval). It may come
 * after open goals: its tasks then start once they are done. */
@Component({
  selector: 'mc-new-goal-sheet',
  imports: [FormsModule, SheetComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [title]="'New goal' | t" (closed)="closed.emit()">
      <form class="stack form" (ngSubmit)="create()">
        <label class="field">
          <span class="field-label">{{ 'Title' | t }}</span>
          <input
            name="goal-title"
            required
            maxlength="200"
            [ngModel]="title()"
            (ngModelChange)="title.set($event)"
          />
        </label>
        <label class="field">
          <span class="field-label">{{ 'Brief' | t }}</span>
          <textarea
            name="goal-brief"
            rows="4"
            [placeholder]="'What it is for, and what done looks like' | t"
            [ngModel]="brief()"
            (ngModelChange)="brief.set($event)"
          ></textarea>
          <span class="field-hint">{{ hint() }}</span>
        </label>
        @if (openGoals().length) {
          <fieldset class="after">
            <legend class="field-label">{{ 'Comes after' | t }}</legend>
            @for (g of openGoals(); track g.id) {
              <label class="check small">
                <input
                  type="checkbox"
                  [attr.name]="'after-' + g.id"
                  [checked]="after().includes(g.id)"
                  (change)="toggle(g.id)"
                />
                <span
                  ><span class="faint">#{{ g.id }}</span> {{ g.title }}</span
                >
              </label>
            }
            <span class="field-hint">{{
              'Its plan can be written and approved at once; its tasks start once the goals it comes after are done.'
                | t
            }}</span>
          </fieldset>
        }
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }
        <div class="row">
          <span class="spacer"></span>
          <button class="btn" type="button" (click)="closed.emit()">{{ 'Cancel' | t }}</button>
          <button class="btn primary" type="submit" [disabled]="busy() || !title().trim()">
            {{ busy() ? ('Adding…' | t) : ('Add the goal' | t) }}
          </button>
        </div>
      </form>
    </mc-sheet>
  `,
  styles: [
    `
      .after {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        margin: 0;
        padding: 0;
        border: 0;
        min-width: 0;
      }
      .after legend {
        padding: 0;
        margin-bottom: 0.2rem;
      }
      .check {
        display: flex;
        gap: 0.4rem;
        align-items: center;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class NewGoalSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  /** The board's goals: a new one may come after the open ones. */
  readonly goals = input<TeamGoal[]>([]);
  readonly closed = output<void>();
  readonly created = output<TeamGoal>();

  protected readonly title = signal('');
  protected readonly brief = signal('');
  /** The goals it comes after. */
  protected readonly after = signal<number[]>([]);
  protected readonly openGoals = computed(() =>
    goalsInOrder(this.goals()).filter((g) => !goalEnded(g)),
  );
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly hint = computed(() =>
    this.team().approvals?.plan === 'user'
      ? tr(
          'The lead plans it: it writes the plan and its tasks, then asks you to approve the plan.',
        )
      : tr('The lead plans it: it writes the plan and its tasks, then sets it going.'),
  );

  constructor() {
    effect(() => {
      if (!this.open()) return;
      this.error.set('');
      // A goal that ended (or went) is no choice any more.
      const open = new Set(this.openGoals().map((g) => g.id));
      if (untracked(this.after).some((id) => !open.has(id))) {
        this.after.update((a) => a.filter((id) => open.has(id)));
      }
    });
  }

  protected toggle(id: number): void {
    this.after.update((a) =>
      a.includes(id) ? a.filter((x) => x !== id) : [...a, id].sort((x, y) => x - y),
    );
  }

  protected async create(): Promise<void> {
    if (!this.title().trim() || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const goal = await this.api.createTeamGoal(this.team().id, {
        title: this.title().trim(),
        ...(this.brief().trim() ? { brief: this.brief().trim() } : {}),
        ...(this.after().length ? { after: this.after() } : {}),
      });
      this.title.set('');
      this.brief.set('');
      this.after.set([]);
      this.created.emit(goal);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
