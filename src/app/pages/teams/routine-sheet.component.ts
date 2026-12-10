import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { Routine, RoutinePatch, RoutineTask } from '../../core/routines';
import { Repeat } from '../../core/schedules';
import { PRIORITY_LABELS, TASK_CLASSES, TeamView, lines, teamKinds } from '../../core/teams';
import { AskPreview, RepeatPickerComponent } from '../../shared/repeat-picker.component';
import { SheetComponent } from '../../shared/sheet.component';

/** The role select's value for "any role of this kind". */
const KIND = 'kind:';
/** The role select's value for "the lead gives it". */
const LEAD = '';

/**
 * A routine of a team (docs/TEAMS.md "Routines"): the task it files — its
 * title, what to do, for whom (a role, any role of a kind, or the lead to
 * give), its priority and class, acceptance, files and constraints — and
 * when (`RepeatPickerComponent`, the team's computer counting the times,
 * `POST …/routines/preview`), and whether it waits while the last task it
 * filed is open. New, or the one given changed; emits what the server
 * kept.
 */
@Component({
  selector: 'mc-routine-sheet',
  imports: [FormsModule, RepeatPickerComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet
      [open]="open()"
      [title]="routine() ? ('Change the routine' | t) : ('New routine' | t)"
      (closed)="closed.emit()"
    >
      @if (open()) {
        <form class="stack form" (ngSubmit)="save()">
          <label class="field">
            <span class="field-label">{{ 'Title' | t }}</span>
            <input
              name="title"
              required
              maxlength="200"
              [placeholder]="'Update the dependencies' | t"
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
          <div class="grid">
            <label class="field">
              <span class="field-label">{{ 'For' | t }}</span>
              <select name="role" [ngModel]="role()" (ngModelChange)="role.set($event)">
                @for (r of workers(); track r.id) {
                  <option [value]="r.id">{{ r.title }}</option>
                }
                @for (k of kinds(); track k) {
                  <option [value]="kindValue(k)">{{ 'Any {kind}' | t: { kind: k } }}</option>
                }
                <option [value]="lead">{{ 'The lead gives it' | t }}</option>
              </select>
            </label>
            <label class="field">
              <span class="field-label">{{ 'Priority' | t }}</span>
              <select
                name="priority"
                [ngModel]="priority()"
                (ngModelChange)="priority.set(+$event)"
              >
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
            <span class="field-label">{{ 'Acceptance criteria (one per line)' | t }}</span>
            <textarea
              name="acceptance"
              rows="2"
              [ngModel]="acceptance()"
              (ngModelChange)="acceptance.set($event)"
            ></textarea>
          </label>
          <details class="more" [open]="!!files() || !!constraints()">
            <summary class="small">{{ 'Files and constraints' | t }}</summary>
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
            <label class="field">
              <span class="field-label">{{ 'Constraints (one per line)' | t }}</span>
              <textarea
                name="constraints"
                rows="2"
                [ngModel]="constraints()"
                (ngModelChange)="constraints.set($event)"
              ></textarea>
            </label>
          </details>

          <mc-repeat-picker [initial]="routine()?.repeat" [ask]="ask()" purpose="task" />
          <label class="check">
            <input
              type="checkbox"
              name="skip-if-open"
              [ngModel]="skipIfOpen()"
              (ngModelChange)="skipIfOpen.set($event)"
            />
            <span>
              {{ 'Skip it while the last task it filed is still open' | t }}
              <span class="muted small block">{{
                'So a routine that runs often does not pile up tasks nobody took.' | t
              }}</span>
            </span>
          </label>
          <p class="muted small note">
            {{
              'Mother Claude files it by itself: no tokens are used until then. A stopped or paused team files nothing; a time missed meanwhile is still filed within 15 minutes (within a day for a one-time routine), else it is recorded as missed.'
                | t
            }}
          </p>
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="row">
            <span class="spacer"></span>
            <button class="btn" type="button" (click)="closed.emit()">{{ 'Cancel' | t }}</button>
            <button class="btn primary" type="submit" [disabled]="!canSave()">
              {{ busy() ? ('Saving…' | t) : routine() ? ('Save' | t) : ('Add the routine' | t) }}
            </button>
          </div>
        </form>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
        gap: 0.5rem;
      }
      .more {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .more summary {
        cursor: pointer;
        color: var(--muted);
      }
      .more[open] summary {
        margin-bottom: 0.5rem;
      }
      .more .field + .field {
        margin-top: 0.5rem;
      }
      .check {
        display: flex;
        align-items: flex-start;
        gap: 0.5rem;
      }
      .check input {
        margin-top: 0.2rem;
      }
      .block {
        display: block;
      }
      .note {
        margin: 0;
      }
    `,
  ],
})
export class RoutineSheetComponent {
  private readonly api = inject(ApiService);
  private readonly picker = viewChild(RepeatPickerComponent);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  /** The one changed (null: a new one). */
  readonly routine = input<Routine | null>(null);
  readonly saved = output<Routine>();
  readonly closed = output<void>();

  protected readonly priorities = PRIORITY_LABELS;
  protected readonly classes = TASK_CLASSES;
  protected readonly lead = LEAD;
  protected readonly title = signal('');
  protected readonly goal = signal('');
  protected readonly role = signal(LEAD);
  protected readonly priority = signal(2);
  protected readonly klass = signal('');
  protected readonly acceptance = signal('');
  protected readonly files = signal('');
  protected readonly constraints = signal('');
  protected readonly skipIfOpen = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  /** The roles a task may name (the lead gives what names nobody). */
  protected readonly workers = computed(() => this.team().roles.filter((r) => !r.lead));
  protected readonly kinds = computed(() => teamKinds(this.team()));

  /** The team's computer says when a repeating one files next. */
  protected readonly ask = computed<AskPreview>(() => {
    const team = this.team().id;
    return (repeat) => this.api.previewRoutine(team, repeat);
  });

  protected readonly canSave = computed(
    () => !this.busy() && !!this.title().trim() && (this.picker()?.ok() ?? false),
  );

  constructor() {
    // Each opening starts from the routine given, or a blank one for the
    // first role that is not the lead.
    effect(() => {
      if (!this.open()) return;
      const r = this.routine();
      untracked(() => this.fill(r));
    });
  }

  protected kindValue(kind: string): string {
    return KIND + kind;
  }

  private fill(r: Routine | null): void {
    const t = r?.task;
    this.title.set(t?.title ?? '');
    this.goal.set(t?.goal ?? '');
    this.role.set(t?.kind ? KIND + t.kind : t ? (t.role ?? LEAD) : (this.workers()[0]?.id ?? LEAD));
    this.priority.set(t?.priority ?? 2);
    this.klass.set(t?.class ?? '');
    this.acceptance.set((t?.acceptance ?? []).join('\n'));
    this.files.set((t?.files ?? []).join('\n'));
    this.constraints.set((t?.constraints ?? []).join('\n'));
    this.skipIfOpen.set(r?.skipIfOpen ?? false);
    this.error.set('');
  }

  /** The task as the form has it; a model chosen elsewhere stays. */
  private task(): RoutineTask {
    const t: RoutineTask = { title: this.title().trim(), priority: this.priority() };
    const goal = this.goal().trim();
    if (goal) t.goal = goal;
    const role = this.role();
    if (role.startsWith(KIND)) t.kind = role.slice(KIND.length);
    else if (role) t.role = role;
    if (this.klass()) t.class = this.klass();
    for (const [k, v] of [
      ['acceptance', this.acceptance()],
      ['files', this.files()],
      ['constraints', this.constraints()],
    ] as const) {
      const list = lines(v);
      if (list.length) t[k] = list;
    }
    const model = this.routine()?.task.model;
    if (model !== undefined) t.model = model;
    return t;
  }

  protected async save(): Promise<void> {
    const repeat = this.picker()?.repeat();
    if (!this.canSave() || !repeat) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const team = this.team().id;
      const r = this.routine();
      const kept = r
        ? await this.api.updateRoutine(team, r.id, this.patch(r, repeat))
        : await this.api.createRoutine(team, {
            repeat,
            task: this.task(),
            skipIfOpen: this.skipIfOpen(),
          });
      this.saved.emit(kept);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  /** What changed: its times only when they did (new ones count from now). */
  private patch(r: Routine, repeat: Repeat): RoutinePatch {
    const p: RoutinePatch = { task: this.task(), skipIfOpen: this.skipIfOpen() };
    if (JSON.stringify(repeat) !== JSON.stringify(r.repeat)) p.repeat = repeat;
    return p;
  }
}
