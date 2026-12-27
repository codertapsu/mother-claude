import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  GoalLane,
  STATUS_LABELS,
  TASK_STATUSES,
  TaskStatus,
  TeamGoal,
  TeamMessage,
  TeamTask,
  TeamView,
  columns,
  gatePending,
  goalEnded,
  goalLanes,
  goalProgress,
  goalWaits,
  needWords,
  mergeLine,
  openQuestions,
  orderLine,
  reviewerWords,
  unmerged,
  setAside,
  waitLine,
} from '../../core/teams';
import { asksLeader } from '../../core/team-links';
import { ViewportService } from '../../core/viewport.service';
import { IconComponent } from '../../shared/icon.component';
import { GoalSheetComponent, goalStatusLabel, goalTone } from './goal-sheet.component';
import { NewGoalSheetComponent } from './new-goal-sheet.component';
import { NewTaskSheetComponent } from './new-task-sheet.component';
import { resetClock } from '../../shared/util';
import { TaskSheetComponent } from './task-sheet.component';

/** A badge on a task's card. */
interface Chip {
  text: string;
  tone: string;
  title?: string;
}

/**
 * The team page's board: the tasks in a column per status on a wide
 * screen, one status at a time on a phone — in a lane per goal, with how
 * far each goal is, the goals it waits for and the lead's questions on it,
 * once the board has goals (an ended goal's lane folded).
 * A review task is under the task it reviews (a goal's final review in its
 * lane's head), never a card of its own nor in a count.
 * A task opens in its sheet (with the thread's messages about it), a goal in
 * its own; *New goal* and *New task* write one. What a sheet changes goes to
 * the page, which keeps the tasks and the goals (`changed`, `goalChanged`).
 */
@Component({
  selector: 'mc-team-board',
  imports: [
    FormsModule,
    NgTemplateOutlet,
    IconComponent,
    TPipe,
    GoalSheetComponent,
    NewGoalSheetComponent,
    NewTaskSheetComponent,
    TaskSheetComponent,
  ],
  template: `
    <div class="row board-head">
      <h2>{{ 'Board' | t }}</h2>
      <span class="spacer"></span>
      <button class="btn small" type="button" (click)="newGoalOpen.set(true)">
        <mc-icon name="plus" [size]="14" /> {{ 'New goal' | t }}
      </button>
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
    }
    @if (lanes(); as all) {
      @for (lane of all; track laneKey(lane)) {
        <section class="lane" [attr.data-goal]="lane.goal?.id ?? 'none'">
          <div class="lane-head">
            <button
              class="btn ghost icon-only fold"
              type="button"
              [attr.aria-expanded]="!folded(lane)"
              [attr.aria-label]="folded(lane) ? ('Show its tasks' | t) : ('Hide its tasks' | t)"
              (click)="fold(lane)"
            >
              <mc-icon [name]="folded(lane) ? 'plus' : 'minus'" [size]="14" />
            </button>
            @if (lane.goal; as g) {
              <button class="goal-title" type="button" (click)="goalId.set(g.id)">
                <span class="faint">#{{ g.id }}</span> {{ g.title }}
              </button>
              <span [class]="'badge ' + goalBadgeTone(g)">{{ goalStatusLabel(g) }}</span>
              @if (progressOf(g); as p) {
                @if (p.total) {
                  <span
                    class="bar"
                    role="progressbar"
                    aria-valuemin="0"
                    [attr.aria-valuemax]="p.total"
                    [attr.aria-valuenow]="p.done"
                    [attr.aria-label]="'{goal}: progress' | t: { goal: g.title }"
                    ><span class="fill" [style.width.%]="(100 * p.done) / p.total"></span
                  ></span>
                  <span class="muted small done-count">{{
                    '{done} of {total} done' | t: { done: p.done, total: p.total }
                  }}</span>
                } @else {
                  <span class="muted small">{{ 'No tasks yet' | t }}</span>
                }
              }
              @if (g.from; as from) {
                <span class="badge" [title]="'It is a task of the team this one works for' | t">{{
                  '{team} #{task}' | t: { team: from.label, task: from.task }
                }}</span>
              }
              @if (afterChip(g); as c) {
                <span [class]="'badge after ' + c.tone" [attr.title]="c.title ?? null">{{
                  c.text
                }}</span>
              }
              @if (questionsOf(g); as n) {
                <button
                  class="badge warn questions-chip"
                  type="button"
                  [attr.data-questions]="g.id"
                  (click)="goalId.set(g.id)"
                >
                  {{ n === 1 ? ('a question for you' | t) : ('{n} questions for you' | t: { n }) }}
                </button>
              }
              @if (finalReviewOf(g); as r) {
                <button
                  class="badge info review-chip"
                  type="button"
                  [attr.data-review]="r.id"
                  (click)="selectedId.set(r.id)"
                >
                  {{ 'final review #{id}' | t: { id: r.id } }} · {{ statusLabel(r.status) }}
                </button>
              }
            } @else {
              <h3 class="small other">{{ 'Tasks of no goal' | t }}</h3>
              <span class="faint small">{{ lane.tasks.length }}</span>
            }
          </div>
          @if (!folded(lane)) {
            <ng-container
              *ngTemplateOutlet="tasksOf; context: { $implicit: lane.tasks }"
            ></ng-container>
          }
        </section>
      }
    } @else {
      <ng-container *ngTemplateOutlet="tasksOf; context: { $implicit: tasks() }"></ng-container>
    }
    <ng-template #tasksOf let-list>
      @if (viewport.phone()) {
        <div class="stack">
          @for (task of ofStatus(list, status()); track task.id) {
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
                {{ statusLabel(s) }} <span class="faint">{{ ofStatus(list, s).length }}</span>
              </h3>
              @for (task of ofStatus(list, s); track task.id) {
                <ng-container *ngTemplateOutlet="card; context: { $implicit: task }"></ng-container>
              }
            </section>
          }
        </div>
      }
    </ng-template>
    <ng-template #card let-task>
      <div class="task-wrap">
        <button class="card task" type="button" (click)="selectedId.set(task.id)">
          <span class="small"
            ><span class="faint">#{{ task.id }}</span> {{ task.title }}</span
          >
          <span class="row chips">
            @if (task.role) {
              <span class="badge">{{ task.role }}</span>
            } @else if (task.kind) {
              <span class="badge">{{ 'any {kind}' | t: { kind: task.kind } }}</span>
            } @else if (task.team) {
              <span class="badge">{{ 'team {name}' | t: { name: task.team.label } }}</span>
            }
            <span class="badge" [class.warn]="task.priority <= 1">P{{ task.priority }}</span>
            @for (c of chips(task); track $index) {
              <span [class]="'badge ' + c.tone" [attr.title]="c.title ?? null">{{ c.text }}</span>
            }
            @if (task.escalations) {
              <span class="badge info">{{ 'escalated {n}' | t: { n: task.escalations } }}</span>
            }
          </span>
        </button>
        @for (r of reviewsOf(task); track r.id) {
          <button
            class="card review-task"
            type="button"
            [attr.data-review]="r.id"
            (click)="selectedId.set(r.id)"
          >
            <span class="small"
              ><span class="faint">#{{ r.id }}</span> {{ 'its review' | t }} ·
              {{ reviewHolder(r) }}</span
            >{{ ' ' }}
            <span [class]="'badge ' + (r.status === 'todo' ? '' : 'working')">{{
              statusLabel(r.status)
            }}</span>
          </button>
        }
      </div>
    </ng-template>
    <mc-new-goal-sheet
      [open]="newGoalOpen()"
      [team]="team()"
      [goals]="goals()"
      (closed)="newGoalOpen.set(false)"
      (created)="goalCreated($event)"
    />
    <mc-new-task-sheet
      [open]="newOpen()"
      [team]="team()"
      [goals]="goals()"
      [tasks]="tasks()"
      (closed)="newOpen.set(false)"
      (created)="created($event)"
    />
    <mc-task-sheet
      [open]="!!selected()"
      [team]="team()"
      [task]="selected()"
      [tasks]="tasks()"
      [goals]="goals()"
      [messages]="messages()"
      (closed)="selectedId.set(null)"
      (changed)="changed.emit($event)"
      (openTask)="selectedId.set($event)"
      (openGoal)="showGoal($event)"
    />
    <mc-goal-sheet
      [open]="!!goal()"
      [team]="team()"
      [goal]="goal()"
      [allTasks]="tasks()"
      [goals]="goals()"
      (closed)="goalId.set(null)"
      (changed)="goalChanged.emit($event)"
      (openTask)="showTask($event)"
      (openGoal)="goalId.set($event)"
    />
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .board-head {
        margin-top: 1.25rem;
        gap: 0.35rem;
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
      .lane {
        margin-top: 0.75rem;
        padding-top: 0.5rem;
        border-top: 1px solid var(--border);
      }
      .lane-head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.4rem;
        margin-bottom: 0.4rem;
        min-width: 0;
      }
      .goal-title {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        font-weight: 600;
        cursor: pointer;
        text-align: left;
        overflow-wrap: anywhere;
      }
      .goal-title:hover {
        text-decoration: underline;
      }
      .other {
        margin: 0;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .bar {
        display: inline-block;
        width: 6rem;
        height: 0.4rem;
        border-radius: 0.2rem;
        background: var(--panel-3);
        overflow: hidden;
      }
      .fill {
        display: block;
        height: 100%;
        border-radius: inherit;
        background: var(--green);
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
      .task-wrap {
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .review-task {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 0.35rem;
        margin: 0 0 0 0.9rem;
        padding: 0.3rem 0.5rem;
        text-align: left;
        cursor: pointer;
        color: inherit;
        font: inherit;
        border-style: dashed;
        overflow-wrap: anywhere;
      }
      .review-task:hover,
      .review-chip:hover,
      .questions-chip:hover {
        border-color: var(--accent);
      }
      .review-chip,
      .questions-chip {
        background: none;
        cursor: pointer;
        font: inherit;
        font-size: 0.75rem;
      }
    `,
  ],
})
export class TeamBoardComponent {
  protected readonly viewport = inject(ViewportService);

  readonly team = input.required<TeamView>();
  readonly tasks = input.required<TeamTask[]>();
  /** The board's goals: with some, the board is in a lane per goal. */
  readonly goals = input<TeamGoal[]>([]);
  /** The team's thread, for a task's sheet. */
  readonly messages = input<TeamMessage[]>([]);
  /** A task a sheet created or changed. */
  readonly changed = output<TeamTask>();
  /** A goal a sheet created or changed. */
  readonly goalChanged = output<TeamGoal>();

  protected readonly newOpen = signal(false);
  protected readonly newGoalOpen = signal(false);
  /** The task open in its sheet, by id: the board's copy, kept current. */
  protected readonly selectedId = signal<number | null>(null);
  protected readonly selected = computed(
    () => this.tasks().find((t) => t.id === this.selectedId()) ?? null,
  );
  /** The goal open in its sheet, by id. */
  protected readonly goalId = signal<number | null>(null);
  protected readonly goal = computed(
    () => this.goals().find((g) => g.id === this.goalId()) ?? null,
  );
  protected readonly status = signal<TaskStatus>('todo');
  protected readonly statuses = TASK_STATUSES;
  protected readonly byStatus = computed(() => columns(this.tasks()));
  /** The lanes, once the board has goals. */
  protected readonly lanes = computed(() =>
    this.goals().length ? goalLanes(this.goals(), this.tasks()) : null,
  );
  /** The lanes folded or unfolded by hand (an ended goal's starts folded). */
  private readonly toggled = signal<ReadonlySet<string>>(new Set());

  /** Open a task's sheet (a message about it was clicked). */
  open(id: number): void {
    this.goalId.set(null);
    this.selectedId.set(id);
  }

  protected laneKey(lane: GoalLane): string {
    return lane.goal ? `g${lane.goal.id}` : 'none';
  }

  protected folded(lane: GoalLane): boolean {
    const ended = !!lane.goal && goalEnded(lane.goal);
    return ended !== this.toggled().has(this.laneKey(lane));
  }

  protected fold(lane: GoalLane): void {
    const key = this.laneKey(lane);
    this.toggled.update((s) => {
      const next = new Set(s);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }

  protected ofStatus(list: readonly TeamTask[], s: TaskStatus): TeamTask[] {
    return columns(list)[s];
  }

  protected progressOf(g: TeamGoal) {
    return goalProgress(g.id, this.tasks());
  }

  protected goalBadgeTone(g: TeamGoal): string {
    return goalTone(g, this.team());
  }

  protected goalStatusLabel(g: TeamGoal): string {
    return goalStatusLabel(g, this.team());
  }

  protected statusLabel(s: TaskStatus): string {
    return tr(STATUS_LABELS[s]);
  }

  /** What holds a task, and what came of it, as badges. */
  protected chips(t: TeamTask): Chip[] {
    const out: Chip[] = [];
    const w = t.wait;
    if (w?.kind === 'proposal') {
      out.push({ text: tr('proposed'), tone: 'warn' });
    } else if (w?.kind === 'goal') {
      out.push({ text: tr('waits for the plan'), tone: '', title: t.blocked });
    } else if (w?.kind === 'after') {
      const on = w.on ?? [];
      out.push(
        w.ended?.length
          ? { text: tr('cannot start'), tone: 'danger', title: t.blocked }
          : {
              text:
                on.length === 1
                  ? tr('waits for goal #{id}', { id: on[0] })
                  : tr('waits for goals {list}', { list: on.map((g) => `#${g}`).join(', ') }),
              tone: '',
              title: t.blocked,
            },
      );
    } else if (w?.kind === 'deps') {
      out.push(
        w.ended?.length
          ? { text: tr('cannot start'), tone: 'danger', title: t.blocked }
          : {
              text: tr('waits for {tasks}', { tasks: (w.on ?? []).map((d) => `#${d}`).join(', ') }),
              tone: '',
            },
      );
    } else if (w?.kind === 'merge') {
      const list = (w.on ?? []).map((d) => `#${d}`).join(', ');
      out.push({ text: tr('waits for the merge of {tasks}', { tasks: list }), tone: '' });
    } else if (w?.kind === 'team') {
      const goal = t.team?.goal;
      out.push({
        text:
          goal === undefined ? tr('goes to that team next') : tr('their goal #{id}', { id: goal }),
        tone: goal === undefined ? '' : 'working',
        title: waitLine(t, this.team()),
      });
    } else if (w?.kind === 'need') {
      out.push({
        text: w.askUser ? tr('needs you') : tr('needs {need}', { need: needWords(w.need) }),
        tone: 'warn',
        title: t.blocked,
      });
    } else if (w?.forUser && setAside(t)) {
      out.push({ text: tr('waits for you elsewhere'), tone: 'warn', title: w.forUser });
    } else if (setAside(t)) {
      const time = resetClock(w?.until);
      out.push({
        text: tr('looks again at {time}', { time }),
        tone: 'info',
        title: waitLine(t, this.team()),
      });
    } else if (t.blocked) {
      out.push({ text: tr('blocked'), tone: 'warn', title: t.blocked });
    }
    if (unmerged(t)) {
      const title = mergeLine(t, this.tasks());
      out.push({ text: tr('to be merged'), tone: 'info', title });
    }
    if (t.result?.concerns?.length) out.push({ text: tr('concerns'), tone: 'warn' });
    const g = t.gate;
    if (gatePending(g)) {
      out.push({ text: tr('gate runs'), tone: 'working', title: g?.cmd });
    } else if (g && t.status !== 'done' && ['failed', 'timedOut'].includes(g.state)) {
      out.push({ text: tr('gate failed'), tone: 'danger', title: g.cmd });
    }
    const s = t.review;
    if (s && t.status === 'review') {
      if (s.needsRuling) {
        out.push({ text: tr('ruling due'), tone: 'warn' });
      } else if (s.reviewer === 'user') {
        out.push({ text: tr('needs your review'), tone: 'warn' });
      } else {
        out.push({
          text: tr('stage {stage}', { stage: s.stage }),
          tone: 'info',
          title: reviewerWords(this.team(), s),
        });
      }
    } else if (s && t.status === 'todo') {
      out.push({
        text: tr('sent back'),
        tone: 'warn',
        title: tr('stage {stage}', { stage: s.stage }),
      });
    }
    return out;
  }

  /** The goals an open goal waits for in the order, as a badge: which,
   * or that it cannot start (one of them was cancelled). */
  protected afterChip(g: TeamGoal): Chip | null {
    if (goalEnded(g)) return null;
    const { on, cancelled } = goalWaits(g, this.goals());
    if (!on.length) return null;
    const title = orderLine(g, this.goals());
    if (cancelled.length) return { text: tr('cannot start'), tone: 'danger', title };
    return {
      text:
        on.length === 1
          ? tr('after goal #{id}', { id: on[0] })
          : tr('after goals {list}', { list: on.map((x) => `#${x}`).join(', ') }),
      tone: '',
      title,
    };
  }

  /** How many of the lead's questions on an open goal wait for you. */
  protected questionsOf(g: TeamGoal): number {
    return goalEnded(g) || asksLeader(this.team(), g) ? 0 : openQuestions(g).length;
  }

  /** The open review of a task: under its card. */
  protected reviewsOf(t: TeamTask): TeamTask[] {
    return this.tasks().filter(
      (r) => r.reviewOf === t.id && !['done', 'failed', 'cancelled'].includes(r.status),
    );
  }

  /** The open final review of a goal: in its lane's head. */
  protected finalReviewOf(g: TeamGoal): TeamTask | undefined {
    return this.tasks().find(
      (r) => r.reviewOfGoal === g.id && !['done', 'failed', 'cancelled'].includes(r.status),
    );
  }

  /** Who holds (or will hold) a review task: its role, else any of its
   * kind. */
  protected reviewHolder(r: TeamTask): string {
    if (r.role) return this.team().roles.find((x) => x.id === r.role)?.title ?? r.role;
    return r.kind ? tr('any {kind}', { kind: r.kind }) : '';
  }

  /** A task of a goal, or one a goal's ruling was given on, was clicked. */
  protected showTask(id: number): void {
    this.goalId.set(null);
    this.selectedId.set(id);
  }

  /** A task's goal was clicked, or what needs you is its plan or its
   * final review. */
  showGoal(id: number): void {
    this.selectedId.set(null);
    this.goalId.set(id);
  }

  protected created(task: TeamTask): void {
    this.newOpen.set(false);
    this.changed.emit(task);
  }

  protected goalCreated(goal: TeamGoal): void {
    this.newGoalOpen.set(false);
    this.goalChanged.emit(goal);
  }
}
