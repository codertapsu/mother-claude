import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  PRIORITY_LABELS,
  TASK_CLASSES,
  TaskDraft,
  TeamGoal,
  TeamTask,
  TeamView,
  goalEnded,
  goalsInOrder,
  lines,
  parseDeliverables,
  parseDepends,
  teamKinds,
} from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';

/** The role select's value for "any role of this kind", and for a team that
 * works for this one (by its label). */
const KIND = 'kind:';
const TEAM = 'team:';

/** Write a task packet from the dashboard (the lead hears about it): for a
 * role, any role of a kind or a team that works for this one, for a goal, building on other tasks, with
 * the files it must deliver. */
@Component({
  selector: 'mc-new-task-sheet',
  imports: [FormsModule, SheetComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [title]="'New task' | t" (closed)="closed.emit()">
      <form class="stack form" (ngSubmit)="create()">
        <label class="field">
          <span class="field-label">{{ 'Title' | t }}</span>
          <input
            name="title"
            required
            maxlength="200"
            [ngModel]="title()"
            (ngModelChange)="title.set($event)"
          />
        </label>
        <label class="field">
          <span class="field-label">{{ 'What to do' | t }}</span>
          <textarea
            name="goal"
            rows="3"
            [placeholder]="'What and why, and what done looks like' | t"
            [ngModel]="goal()"
            (ngModelChange)="goal.set($event)"
          ></textarea>
        </label>
        @if (openGoals().length) {
          <label class="field">
            <span class="field-label">{{ 'For the goal' | t }}</span>
            <select name="goal-id" [ngModel]="goalId()" (ngModelChange)="goalId.set($event)">
              <option value="">{{ 'No goal' | t }}</option>
              @for (g of openGoals(); track g.id) {
                <option [value]="'' + g.id">#{{ g.id }} {{ g.title }}</option>
              }
            </select>
          </label>
        }
        <label class="field">
          <span class="field-label">{{ 'Builds on (task numbers)' | t }}</span>
          <input
            name="depends-on"
            inputmode="numeric"
            placeholder="3, 4"
            [attr.aria-invalid]="!!depends().problem"
            [ngModel]="dependsText()"
            (ngModelChange)="dependsText.set($event)"
          />
          @if (depends().problem) {
            <span class="problem" role="alert">{{ depends().problem }}</span>
          } @else {
            <span class="field-hint">{{
              'It starts once each of them is done (accepted).' | t
            }}</span>
          }
        </label>
        <label class="field">
          <span class="field-label">{{ 'Acceptance criteria (one per line)' | t }}</span>
          <textarea
            name="acceptance"
            rows="3"
            [ngModel]="acceptance()"
            (ngModelChange)="acceptance.set($event)"
          ></textarea>
        </label>
        <div class="grid">
          <label class="field">
            <span class="field-label">{{ (led().length ? 'Role or team' : 'Role') | t }}</span>
            <select name="role" [ngModel]="role()" (ngModelChange)="role.set($event)">
              @for (r of team().roles; track r.id) {
                <option [value]="r.id">{{ r.title }}</option>
              }
              @for (k of kinds(); track k) {
                <option [value]="kindValue(k)">{{ 'Any {kind}' | t: { kind: k } }}</option>
              }
              @for (l of led(); track l.team) {
                <option [value]="teamValue(l.label)">
                  {{ 'The {team} team' | t: { team: l.label } }}
                </option>
              }
            </select>
            @if (forTeam()) {
              <span class="field-hint">{{
                'It becomes a goal on that team’s board: its lead plans it, and its work comes back here for your team’s review.'
                  | t
              }}</span>
            }
          </label>
          <label class="field">
            <span class="field-label">{{ 'Priority' | t }}</span>
            <select name="priority" [ngModel]="priority()" (ngModelChange)="priority.set(+$event)">
              @for (p of priorities; track $index) {
                <option [value]="$index">{{ p | t }}</option>
              }
            </select>
          </label>
          <label class="field">
            <span class="field-label">{{ 'Class' | t }}</span>
            <select name="class" [ngModel]="klass()" (ngModelChange)="klass.set($event)">
              <option value="">—</option>
              @for (c of classes; track c) {
                <option [value]="c">{{ c }}</option>
              }
            </select>
          </label>
        </div>
        <label class="field">
          <span class="field-label">{{ 'Files (one per line)' | t }}</span>
          <textarea
            name="files"
            rows="2"
            class="mono"
            [ngModel]="files()"
            (ngModelChange)="files.set($event)"
          ></textarea>
        </label>
        @if (!forTeam()) {
          <label class="field">
            <span class="field-label">{{ 'Deliverables (one per line)' | t }}</span>
            <textarea
              name="deliverables"
              rows="2"
              class="mono"
              [attr.aria-invalid]="!!delivers().problem"
              placeholder="docs/report.md"
              [ngModel]="deliverables()"
              (ngModelChange)="deliverables.set($event)"
            ></textarea>
            @if (delivers().problem) {
              <span class="problem" role="alert">{{ delivers().problem }}</span>
            } @else {
              <span class="field-hint">{{
                'Files its role must leave in its folder: Mother Claude checks each one when the task is finished, and you read them from the task.'
                  | t
              }}</span>
            }
          </label>
        }
        <label class="field">
          <span class="field-label">{{ 'Constraints (one per line)' | t }}</span>
          <textarea
            name="constraints"
            rows="2"
            [ngModel]="constraints()"
            (ngModelChange)="constraints.set($event)"
          ></textarea>
        </label>
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }
        <div class="row">
          <span class="spacer"></span>
          <button class="btn" type="button" (click)="closed.emit()">{{ 'Cancel' | t }}</button>
          <button
            class="btn primary"
            type="submit"
            [disabled]="busy() || !title().trim() || !!depends().problem || !!delivers().problem"
          >
            {{ busy() ? ('Adding…' | t) : ('Add the task' | t) }}
          </button>
        </div>
      </form>
    </mc-sheet>
  `,
  styles: [
    `
      .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
        gap: 0.5rem;
      }
      .problem {
        font-size: 0.8rem;
        color: var(--red);
      }
    `,
  ],
})
export class NewTaskSheetComponent {
  private api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  /** The board's goals: a task may be for an open one. */
  readonly goals = input<TeamGoal[]>([]);
  /** The board's tasks. */
  readonly tasks = input<TeamTask[]>([]);
  readonly closed = output<void>();
  readonly created = output<TeamTask>();

  protected readonly priorities = PRIORITY_LABELS;
  protected readonly classes = TASK_CLASSES;
  protected readonly title = signal('');
  protected readonly goal = signal('');
  protected readonly acceptance = signal('');
  protected readonly role = signal('');
  protected readonly priority = signal(2);
  protected readonly klass = signal('');
  protected readonly files = signal('');
  protected readonly deliverables = signal('');
  protected readonly delivers = computed(() =>
    parseDeliverables(this.forTeam() ? '' : this.deliverables()),
  );
  protected readonly constraints = signal('');
  /** The goal it is for, as the select has it ('' for none). */
  protected readonly goalId = signal('');
  protected readonly dependsText = signal('');
  protected readonly depends = computed(() => parseDepends(this.dependsText()));
  protected readonly openGoals = computed(() =>
    goalsInOrder(this.goals()).filter((g) => !goalEnded(g)),
  );
  protected readonly kinds = computed(() => teamKinds(this.team()));
  /** The teams that work for this one. */
  protected readonly led = computed(() => this.team().leads ?? []);
  /** It is for one of them: that team says itself what its tasks deliver. */
  protected readonly forTeam = computed(() => this.role().startsWith(TEAM));
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  constructor() {
    effect(() => {
      if (!this.open()) return;
      const roles = this.team().roles;
      const kinds = teamKinds(this.team());
      const role = this.role();
      const team = this.led().some((l) => this.teamValue(l.label) === role);
      const known = roles.some((r) => r.id === role) || team;
      if (!known && !kinds.some((k) => this.kindValue(k) === role)) {
        this.role.set((roles.find((r) => !r.lead) ?? roles[0])?.id ?? '');
      }
      // A goal that ended (or went) is no choice any more.
      if (this.goalId() && !this.openGoals().some((g) => `${g.id}` === this.goalId())) {
        this.goalId.set('');
      }
      this.error.set('');
    });
  }

  protected kindValue(kind: string): string {
    return KIND + kind;
  }

  protected teamValue(label: string): string {
    return TEAM + label;
  }

  /** Whom it is for, as the draft names it. */
  private whom(): Pick<TaskDraft, 'role' | 'kind' | 'team'> {
    const role = this.role();
    if (role.startsWith(KIND)) return { kind: role.slice(KIND.length) };
    if (role.startsWith(TEAM)) return { team: role.slice(TEAM.length) };
    return { role: role || undefined };
  }

  protected async create(): Promise<void> {
    if (!this.title().trim() || this.busy() || this.depends().problem) return;
    if (this.delivers().problem) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const deps = this.depends().ids;
      const delivers = this.forTeam() ? [] : this.delivers().paths;
      const task = await this.api.createTeamTask(this.team().id, {
        title: this.title().trim(),
        goal: this.goal().trim(),
        acceptance: lines(this.acceptance()),
        ...this.whom(),
        class: this.klass() || undefined,
        priority: this.priority(),
        files: lines(this.files()),
        ...(delivers.length ? { deliverables: delivers } : {}),
        constraints: lines(this.constraints()),
        ...(this.goalId() ? { goalId: Number(this.goalId()) } : {}),
        ...(deps.length ? { dependsOn: deps } : {}),
      });
      for (const s of [
        this.title,
        this.goal,
        this.acceptance,
        this.files,
        this.deliverables,
        this.constraints,
        this.dependsText,
      ]) {
        s.set('');
      }
      this.created.emit(task);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
