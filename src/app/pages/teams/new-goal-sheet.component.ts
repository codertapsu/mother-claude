import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamGoal, TeamView } from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';

/** Add a goal to a team's board: the lead plans it (and, when the user
 * approves the team's plans, asks for the plan's approval). */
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
})
export class NewGoalSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  readonly closed = output<void>();
  readonly created = output<TeamGoal>();

  protected readonly title = signal('');
  protected readonly brief = signal('');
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
      if (this.open()) this.error.set('');
    });
  }

  protected async create(): Promise<void> {
    if (!this.title().trim() || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const goal = await this.api.createTeamGoal(this.team().id, {
        title: this.title().trim(),
        ...(this.brief().trim() ? { brief: this.brief().trim() } : {}),
      });
      this.title.set('');
      this.brief.set('');
      this.created.emit(goal);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
