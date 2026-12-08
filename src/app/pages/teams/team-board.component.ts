import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  STATUS_LABELS,
  TASK_STATUSES,
  TaskStatus,
  TeamMessage,
  TeamTask,
  TeamView,
  columns,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { IconComponent } from '../../shared/icon.component';
import { NewTaskSheetComponent } from './new-task-sheet.component';
import { TaskSheetComponent } from './task-sheet.component';

/**
 * The team page's board: the tasks in a column per status on a wide
 * screen, one status at a time on a phone; a task opens in its sheet (with
 * the thread's messages about it), and *New task* writes one. What a sheet
 * changes goes to the page, which keeps the tasks (`changed`).
 */
@Component({
  selector: 'mc-team-board',
  imports: [
    FormsModule,
    NgTemplateOutlet,
    IconComponent,
    TPipe,
    NewTaskSheetComponent,
    TaskSheetComponent,
  ],
  template: `
    <div class="row board-head">
      <h2>{{ 'Board' | t }}</h2>
      <span class="spacer"></span>
      <button class="btn small primary" type="button" (click)="newOpen.set(true)">
        <mc-icon name="plus" [size]="14" /> {{ 'New task' | t }}
      </button>
    </div>
    @if (viewport.phone()) {
      <label class="field status-pick">
        <span class="field-label">{{ 'Status' | t }}</span>
        <select [ngModel]="status()" (ngModelChange)="status.set($event)">
          @for (s of statuses; track s) {
            <option [value]="s">{{ statusLabel(s) }} ({{ byStatus()[s].length }})</option>
          }
        </select>
      </label>
      <div class="stack">
        @for (task of byStatus()[status()]; track task.id) {
          <ng-container *ngTemplateOutlet="card; context: { $implicit: task }"></ng-container>
        } @empty {
          <p class="muted small">{{ 'Nothing here.' | t }}</p>
        }
      </div>
    } @else {
      <div class="board">
        @for (s of statuses; track s) {
          <section class="column" [attr.aria-label]="statusLabel(s)">
            <h3 class="small">
              {{ statusLabel(s) }} <span class="faint">{{ byStatus()[s].length }}</span>
            </h3>
            @for (task of byStatus()[s]; track task.id) {
              <ng-container *ngTemplateOutlet="card; context: { $implicit: task }"></ng-container>
            }
          </section>
        }
      </div>
    }
    <ng-template #card let-task>
      <button class="card task" type="button" (click)="selectedId.set(task.id)">
        <span class="small"
          ><span class="faint">#{{ task.id }}</span> {{ task.title }}</span
        >
        <span class="row chips">
          @if (task.role) {
            <span class="badge">{{ task.role }}</span>
          }
          <span class="badge" [class.warn]="task.priority <= 1">P{{ task.priority }}</span>
          @if (task.blocked) {
            <span class="badge warn">{{ 'blocked' | t }}</span>
          }
          @if (task.escalations) {
            <span class="badge info">{{ 'escalated {n}' | t: { n: task.escalations } }}</span>
          }
        </span>
      </button>
    </ng-template>
    <mc-new-task-sheet
      [open]="newOpen()"
      [team]="team()"
      (closed)="newOpen.set(false)"
      (created)="created($event)"
    />
    <mc-task-sheet
      [open]="!!selected()"
      [team]="team()"
      [task]="selected()"
      [messages]="messages()"
      (closed)="selectedId.set(null)"
      (changed)="changed.emit($event)"
    />
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .board-head {
        margin-top: 1.25rem;
      }
      .board-head h2 {
        margin: 0;
      }
      .board {
        display: grid;
        grid-auto-flow: column;
        grid-auto-columns: minmax(13rem, 1fr);
        gap: 0.6rem;
        overflow-x: auto;
        padding-bottom: 0.5rem;
      }
      .column {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .column h3 {
        margin: 0.25rem 0;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .card + .card {
        margin-top: 0;
      }
      .status-pick {
        margin: 0.5rem 0;
      }
      .task {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
        text-align: left;
        width: 100%;
        cursor: pointer;
        color: inherit;
        font: inherit;
        overflow-wrap: anywhere;
      }
      .task:hover {
        border-color: var(--accent);
      }
      .chips {
        gap: 0.25rem;
      }
    `,
  ],
})
export class TeamBoardComponent {
  protected readonly viewport = inject(ViewportService);

  readonly team = input.required<TeamView>();
  readonly tasks = input.required<TeamTask[]>();
  /** The team's thread, for a task's sheet. */
  readonly messages = input<TeamMessage[]>([]);
  /** A task a sheet created or changed. */
  readonly changed = output<TeamTask>();

  protected readonly newOpen = signal(false);
  /** The task open in its sheet, by id: the board's copy, kept current. */
  protected readonly selectedId = signal<number | null>(null);
  protected readonly selected = computed(
    () => this.tasks().find((t) => t.id === this.selectedId()) ?? null,
  );
  protected readonly status = signal<TaskStatus>('todo');
  protected readonly statuses = TASK_STATUSES;
  protected readonly byStatus = computed(() => columns(this.tasks()));

  /** Open a task's sheet (a message about it was clicked). */
  open(id: number): void {
    this.selectedId.set(id);
  }

  protected statusLabel(s: TaskStatus): string {
    return tr(STATUS_LABELS[s]);
  }

  protected created(task: TeamTask): void {
    this.newOpen.set(false);
    this.changed.emit(task);
  }
}
