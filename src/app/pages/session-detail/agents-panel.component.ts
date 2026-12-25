import { NgTemplateOutlet } from '@angular/common';
import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { TPipe } from '../../core/i18n/t.pipe';
import { BackgroundTask, WorkflowRun } from '../../core/models';
import { NowService } from '../../core/now.service';
import { SESSION_MACHINE, agentLink } from '../../core/session-links';
import { ActivityLineComponent } from '../../shared/activity-line.component';
import {
  LevelledAgent,
  agentKindIcon,
  agentKindLabel,
  agentStatusTone,
  isTaskAgent,
  mayWork,
  mergeBackgroundTasks,
  newestFirst,
  split,
  splitAgents,
} from '../../shared/agents';
import { ChipComponent } from '../../shared/chip.component';
import { IconComponent, IconName } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { formatDuration, formatTokens } from '../../shared/util';
import { SessionContext } from './session-context';
import { TaskOutputComponent } from './task-output.component';

/** How many finished ones show until all of them are asked for. */
const SHORT = 8;

/** A workflow run with its agents, as its card shows it. */
interface RunView {
  run: WorkflowRun;
  /** Its own background task: where it is stopped, and its output. */
  task?: BackgroundTask;
  running: LevelledAgent[];
  finished: LevelledAgent[];
  /** The phases it is in, and the ones behind it. */
  current: Set<string>;
  past: Set<string>;
}

/**
 * Everything the session does on the side. What runs now comes first —
 * background tasks (shells, monitors, commands it runs on another computer),
 * then subagents, then workflow runs with their phases; also what nobody
 * said is over, which says its state (`mayWork`) — and what is over
 * comes below it, the newest first and only the last few until all are asked
 * for. Agents nest under their parent. Stop buttons where the session allows
 * it (a command on another computer: Cancel, whatever the session is); tap
 * an agent for its transcript.
 */
@Component({
  selector: 'mc-agents-panel',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    NgTemplateOutlet,
    RouterLink,
    ActivityLineComponent,
    ChipComponent,
    IconComponent,
    TaskOutputComponent,
    TimeAgoComponent,
    TPipe,
  ],
  template: `
    @if (!running() && !finished()) {
      <div class="card empty-state">
        <strong>{{ 'No agents' | t }}</strong>
        {{
          'Subagents, workflows and background shells this session starts show up here while they work.'
            | t
        }}
      </div>
    } @else {
      <section class="part" data-part="running" [attr.aria-label]="'Running now' | t">
        <h2>
          {{ 'Running now' | t }}
          @if (running()) {
            <mc-chip tone="green">{{ running() }}</mc-chip>
          }
        </h2>
        @if (tasks().running.length || agents().running.length) {
          <div class="card list">
            @for (t of tasks().running; track t.id) {
              <ng-container *ngTemplateOutlet="taskRow; context: { $implicit: t }" />
            }
            @for (a of agents().running; track a.id) {
              <ng-container *ngTemplateOutlet="agentRow; context: { $implicit: a }" />
            }
          </div>
        }
        @for (w of runs().running; track w.run.runId) {
          <section class="card" [attr.aria-label]="'Workflow {name}' | t: { name: w.run.name }">
            <ng-container *ngTemplateOutlet="runHead; context: { $implicit: w }" />
            <ng-container *ngTemplateOutlet="runBody; context: { $implicit: w }" />
          </section>
        }
        @if (!running()) {
          <p class="muted small none">{{ 'Nothing is running right now.' | t }}</p>
        }
      </section>
    }

    @if (finished()) {
      <section class="part" data-part="finished" [attr.aria-label]="'Finished' | t">
        <h2>{{ 'Finished' | t }}</h2>
        @if (agents().finished.length) {
          <section class="card" [attr.aria-label]="'Agents' | t">
            <h3>{{ 'Agents' | t }}</h3>
            <div class="list">
              @for (a of short('agents', agents().finished); track a.id) {
                <ng-container *ngTemplateOutlet="agentRow; context: { $implicit: a }" />
              }
            </div>
            <ng-container
              *ngTemplateOutlet="
                more;
                context: { $implicit: 'agents', count: agents().finished.length }
              "
            />
          </section>
        }
        @if (tasks().finished.length) {
          <section class="card" [attr.aria-label]="'Background tasks' | t">
            <h3>{{ 'Background tasks' | t }}</h3>
            <div class="list">
              @for (t of short('tasks', tasks().finished); track t.id) {
                <ng-container *ngTemplateOutlet="taskRow; context: { $implicit: t }" />
              }
            </div>
            <ng-container
              *ngTemplateOutlet="
                more;
                context: { $implicit: 'tasks', count: tasks().finished.length }
              "
            />
          </section>
        }
        @for (w of short('runs', runs().finished); track w.run.runId) {
          <details
            class="card"
            [open]="shown().has(w.run.runId)"
            (toggle)="show(w.run.runId, $any($event.target).open)"
          >
            <summary [attr.aria-label]="'Workflow {name}' | t: { name: w.run.name }">
              <ng-container *ngTemplateOutlet="runHead; context: { $implicit: w }" />
            </summary>
            @if (shown().has(w.run.runId)) {
              <ng-container *ngTemplateOutlet="runBody; context: { $implicit: w }" />
            }
          </details>
        }
        <ng-container
          *ngTemplateOutlet="more; context: { $implicit: 'runs', count: runs().finished.length }"
        />
      </section>
    }

    <mc-task-output [task]="output()" (closed)="output.set(null)" />

    <!-- The rest of a list that shows its first few. -->
    <ng-template #more let-what let-count="count">
      @if (count > SHORT && !shown().has(what)) {
        <button class="btn small more" type="button" (click)="show(what, true)">
          {{ 'Show all {n}' | t: { n: count } }}
        </button>
      }
    </ng-template>

    <ng-template #runHead let-w>
      <div class="rhead">
        <mc-icon name="workflow" [size]="18" />
        <strong class="rname">{{ w.run.name }}</strong>
        <mc-chip
          [tone]="
            w.run.status === 'running' ? 'green' : w.run.status === 'completed' ? 'muted' : 'red'
          "
          >{{ w.run.status | t }}</mc-chip
        >
        @if (w.task) {
          <ng-container *ngTemplateOutlet="taskButtons; context: { $implicit: w.task }" />
        }
      </div>
      <div class="rstats">
        <span>{{ '{n} running' | t: { n: w.run.agents.running } }}</span>
        <span>{{ '{n} done' | t: { n: w.run.agents.done } }}</span>
        @if (w.run.agents.failed) {
          <span class="bad">{{ '{n} failed' | t: { n: w.run.agents.failed } }}</span>
        }
        <span>{{ 'of {n}' | t: { n: w.run.agents.total } }}</span>
        @if (w.run.startedAt && w.run.status === 'running') {
          <span><mc-time [ms]="w.run.startedAt" mode="elapsed" /></span>
        } @else if (w.run.durationMs) {
          <span>{{ duration(w.run.durationMs) }}</span>
        }
        @if (w.run.totalTokens) {
          <span>{{ '{n} tokens' | t: { n: tokens(w.run.totalTokens) } }}</span>
        }
      </div>
    </ng-template>

    <ng-template #runBody let-w>
      @if (w.run.phases.length) {
        <ol class="phases">
          @for (p of w.run.phases; track $index) {
            <li [class.now]="w.current.has(p.title)" [class.past]="w.past.has(p.title)">
              <span class="pdot" aria-hidden="true"></span>
              <span>{{ p.title }}</span>
              @if (p.detail) {
                <span class="muted small">{{ p.detail }}</span>
              }
              @if (w.current.has(p.title)) {
                <span class="visually-hidden">{{ '(current phase)' | t }}</span>
              }
            </li>
          }
        </ol>
      }
      <div class="list">
        @for (a of w.running; track a.id) {
          <ng-container *ngTemplateOutlet="agentRow; context: { $implicit: a }" />
        }
        @for (a of over(w); track a.id) {
          <ng-container *ngTemplateOutlet="agentRow; context: { $implicit: a }" />
        }
      </div>
      <ng-container
        *ngTemplateOutlet="
          more;
          context: { $implicit: 'of:' + w.run.runId, count: w.finished.length }
        "
      />
    </ng-template>

    <ng-template #taskRow let-t>
      <div class="task" [attr.data-task]="t.id">
        <mc-icon [name]="taskIcon(t)" [size]="16" />
        <div class="tbody">
          <span class="tlabel mono" [title]="t.label">{{ t.label }}</span>
          <span class="tmeta">
            @if (t.status !== 'running') {
              <mc-chip [tone]="tone(t.status)">{{ t.status | t }}</mc-chip>
            }
            @if (t.startedAt) {
              <mc-time [ms]="t.startedAt" [until]="t.endedAt" mode="elapsed" />
            }
          </span>
        </div>
        <ng-container *ngTemplateOutlet="taskButtons; context: { $implicit: t }" />
      </div>
    </ng-template>

    <ng-template #taskButtons let-t>
      @if (t.outputAvailable) {
        <button class="btn small" type="button" (click)="openOutput($event, t)">
          {{ 'Output' | t }}
        </button>
      }
      @if (t.status === 'running' && t.kind === 'machine' && ctx.canAct()) {
        <!-- A command on another computer: cancelled there, its whole
             process tree with it. -->
        <button
          class="btn small danger"
          type="button"
          [attr.aria-label]="'Cancel {name}' | t: { name: t.label }"
          (click)="ctx.stopTask(t.id, t.label)"
        >
          <mc-icon name="stop" [size]="13" /> {{ 'Cancel' | t }}
        </button>
      } @else if (t.status === 'running' && ctx.caps()?.stopTask) {
        <button
          class="btn small danger"
          type="button"
          [attr.aria-label]="'Stop {name}' | t: { name: t.label }"
          (click)="ctx.stopTask(t.id, t.label)"
        >
          <mc-icon name="stop" [size]="13" /> {{ 'Stop' | t }}
        </button>
      }
    </ng-template>

    <ng-template #agentRow let-a>
      <div class="agent" [attr.data-agent]="a.id" [style.--level]="a.level ?? 0">
        <a class="main" [routerLink]="agentLink(ctx.id(), a.id, machine)">
          <span class="kind" [title]="kindLabel(a) | t" [attr.data-tone]="tone(a.status)"
            ><mc-icon [name]="kindIcon(a)" [size]="16"
          /></span>
          <span class="abody">
            <span class="atitle">
              <span class="alabel">{{ a.label }}</span>
              @if (a.type) {
                <mc-chip>{{ a.type }}</mc-chip>
              }
              @if (a.status !== 'running') {
                <mc-chip [tone]="tone(a.status)">{{ a.status | t }}</mc-chip>
              }
              @if (a.background) {
                <mc-chip tone="blue">{{ 'background' | t }}</mc-chip>
              }
            </span>
            @if (a.activity && a.status === 'running') {
              <mc-activity-line [activity]="a.activity" />
            }
            <span class="stats">
              @if (a.startedAt) {
                <span
                  ><mc-icon name="clock" [size]="12" />
                  <mc-time [ms]="a.startedAt" [until]="a.endedAt" mode="elapsed"
                /></span>
              }
              @if (a.tokens) {
                <span>{{ '{n} tokens' | t: { n: tokens(a.tokens) } }}</span>
              }
              @if (a.toolUses) {
                <span>{{
                  a.toolUses === 1
                    ? ('{n} tool use' | t: { n: a.toolUses })
                    : ('{n} tool uses' | t: { n: a.toolUses })
                }}</span>
              }
              @if (a.model) {
                <span>{{ a.model }}</span>
              }
            </span>
          </span>
        </a>
        @if (a.canStop && a.status === 'running') {
          <button
            class="btn danger small"
            type="button"
            [attr.aria-label]="'Stop {name}' | t: { name: a.label }"
            (click)="ctx.stopTask(a.taskId ?? a.id, a.label)"
          >
            <mc-icon name="stop" [size]="13" /> {{ 'Stop' | t }}
          </button>
        }
      </div>
    </ng-template>
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
        padding: 0.5rem 0 1rem;
      }
      .part {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      h2 {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        margin: 0.25rem 0 0;
        font-size: 1rem;
      }
      h3 {
        margin: 0;
        font-size: 0.85rem;
        color: var(--muted);
      }
      .none {
        margin: 0;
      }
      .more {
        align-self: flex-start;
        margin-top: 0.5rem;
      }
      summary {
        cursor: pointer;
        list-style: none;
      }
      summary::-webkit-details-marker {
        display: none;
      }
      .rhead {
        display: flex;
        align-items: center;
        gap: 0.5rem;
      }
      .rhead mc-icon {
        color: var(--accent-text);
      }
      .rname {
        flex: 1;
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
      }
      .rstats {
        display: flex;
        flex-wrap: wrap;
        gap: 0.75rem;
        margin: 0.4rem 0;
        font-size: 0.8rem;
        color: var(--muted);
      }
      .rstats .bad {
        color: var(--red);
      }
      .phases {
        list-style: none;
        margin: 0.25rem 0 0.5rem;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .phases li {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        font-size: 0.85rem;
        color: var(--muted);
      }
      .pdot {
        width: 0.6rem;
        height: 0.6rem;
        border-radius: 50%;
        border: 2px solid var(--border-strong);
        flex: 0 0 auto;
      }
      .phases li.past .pdot {
        background: var(--green);
        border-color: var(--green);
      }
      .phases li.now {
        color: var(--text);
        font-weight: 600;
      }
      .phases li.now .pdot {
        border-color: var(--accent-text);
        background: var(--accent-soft);
      }
      .list {
        display: flex;
        flex-direction: column;
      }
      .list > * + * {
        border-top: 1px solid var(--border);
      }
      .agent {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        padding: 0.6rem 0;
        padding-left: calc(min(var(--level, 0), 4) * 1.1rem);
      }
      .main {
        flex: 1;
        min-width: 0;
        display: flex;
        gap: 0.6rem;
        color: var(--text);
        text-decoration: none;
      }
      .kind {
        flex: 0 0 auto;
        width: 2rem;
        height: 2rem;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        border-radius: 0.5rem;
        background: var(--tone-soft);
        color: var(--tone);
      }
      .abody {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .atitle {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .alabel {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      .stats {
        display: flex;
        flex-wrap: wrap;
        gap: 0.75rem;
        font-size: 0.75rem;
        color: var(--faint);
      }
      .stats span {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
      }
      .task {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        padding: 0.55rem 0;
      }
      .task > mc-icon {
        color: var(--muted);
      }
      .tbody {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .tlabel {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .tmeta {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        font-size: 0.75rem;
        color: var(--faint);
      }
    `,
  ],
})
export class AgentsPanelComponent {
  protected readonly ctx = inject(SessionContext);
  private readonly clock = inject(NowService);
  /** The other computer the session runs on (null: this one). */
  protected readonly machine = inject(SESSION_MACHINE);
  protected readonly agentLink = agentLink;
  protected readonly output = signal<BackgroundTask | null>(null);

  protected readonly SHORT = SHORT;
  /** The lists that show all of it, and the finished runs that are open. */
  protected readonly shown = signal<ReadonlySet<string>>(new Set());

  private readonly live = computed(() => !!this.ctx.session()?.live);
  /** The time, once a minute: what was quiet for too long is over. */
  private readonly minute = computed(() => Math.floor(this.clock.now() / 60_000) * 60_000);
  private readonly runIds = computed(() => new Set(this.ctx.workflows().map((w) => w.runId)));
  /** Every background task once: shells and monitors are listed here only
   * (they have no transcript). */
  private readonly allTasks = computed(() =>
    mergeBackgroundTasks(this.ctx.tasks(), this.ctx.agents()),
  );

  /** Agents that belong to no workflow run. */
  protected readonly agents = computed(() =>
    splitAgents(
      this.ctx
        .agents()
        .filter(
          (a) => !isTaskAgent(a) && (!a.workflowRunId || !this.runIds().has(a.workflowRunId)),
        ),
      this.live(),
      this.minute(),
    ),
  );
  protected readonly runs = computed(() => {
    const all = this.ctx.workflows().map((run) => this.viewOf(run));
    all.sort((a, b) => (b.run.startedAt ?? 0) - (a.run.startedAt ?? 0));
    return split(all, (w) => w.run.status === 'running');
  });
  /** The background tasks that are no workflow's own (its card has those). */
  protected readonly tasks = computed(() => {
    const ofRuns = new Set(this.ctx.workflows().map((w) => w.taskId));
    const own = this.allTasks().filter((t) => !ofRuns.has(t.id));
    own.sort(newestFirst);
    return split(own, (t) => mayWork(t, this.live(), this.minute()));
  });

  /** How many run, and whether anything is over. */
  protected readonly running = computed(
    () => this.tasks().running.length + this.agents().running.length + this.runs().running.length,
  );
  protected readonly finished = computed(
    () =>
      this.tasks().finished.length > 0 ||
      this.agents().finished.length > 0 ||
      this.runs().finished.length > 0,
  );

  private viewOf(run: WorkflowRun): RunView {
    const { running, finished } = splitAgents(
      this.ctx.agents().filter((a) => !isTaskAgent(a) && a.workflowRunId === run.runId),
      this.live() && run.status === 'running',
      this.minute(),
    );
    const current = new Set(running.flatMap((a) => (a.phase ? [a.phase] : [])));
    const titles = run.phases.map((p) => p.title);
    const firstNow = titles.findIndex((t) => current.has(t));
    const past = new Set(
      run.status === 'completed' ? titles : firstNow > 0 ? titles.slice(0, firstNow) : [],
    );
    const task = run.taskId ? this.allTasks().find((t) => t.id === run.taskId) : undefined;
    return { run, task, running, finished, current, past };
  }

  /** The first few of a list, or all of it once asked for. */
  protected short<T>(what: string, list: readonly T[]): readonly T[] {
    return this.shown().has(what) ? list : list.slice(0, SHORT);
  }

  /** A run's agents that are over: the last few, or all of them. */
  protected over(w: RunView): readonly LevelledAgent[] {
    return this.short(`of:${w.run.runId}`, w.finished);
  }

  protected show(what: string, on: boolean): void {
    if (this.shown().has(what) === on) return;
    this.shown.update((s) => {
      const next = new Set(s);
      if (on) next.add(what);
      else next.delete(what);
      return next;
    });
  }

  /** (On a finished run's line, which opens and closes at a click.) */
  protected openOutput(e: Event, t: BackgroundTask): void {
    e.preventDefault();
    this.output.set(t);
  }

  /** A shell, a monitor, or a command on another computer. */
  protected taskIcon(t: BackgroundTask): IconName {
    return t.kind === 'monitor' ? 'activity' : t.kind === 'machine' ? 'monitor' : 'terminal';
  }

  protected readonly tokens = formatTokens;
  protected readonly duration = formatDuration;
  protected readonly kindIcon = agentKindIcon;
  protected readonly kindLabel = agentKindLabel;
  protected readonly tone = agentStatusTone;
}
