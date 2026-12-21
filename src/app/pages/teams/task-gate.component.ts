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

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  GATE_STATE_LABELS,
  GATE_STATE_TONE,
  GateRun,
  GateState,
  GateStep,
  LogPage,
  TeamGoal,
  TeamTask,
  TeamView,
  checkName,
  gatePending,
  shortCommit,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { formatDuration } from '../../shared/util';

/**
 * Mother Claude's run of the team's gate and checks on a task — or, given
 * a goal, of the checks on its whole change: each check's command, where
 * it is, how it ended and the end of what it printed — the only evidence
 * Mother Claude checked itself. The whole log is read on demand. A task's
 * run runs again (the dangerous right) once its task waits in review; a
 * run stops while it waits or runs.
 */
@Component({
  selector: 'mc-task-gate',
  imports: [TimeAgoComponent, TPipe],
  template: `
    @if (gate(); as g) {
      <div class="gate" [attr.data-gate]="g.state">
        <div class="row head">
          <span class="field-label">{{ heading() }}</span>{{ ' ' }}
          <span [class]="'badge ' + tone(g)">{{ label(g) }}</span>
          @if (g.exit !== undefined) {
            {{ ' '
            }}<span class="badge" [class.ok]="g.exit === 0" [class.danger]="g.exit !== 0">{{
              'exit {code}' | t: { code: g.exit }
            }}</span>
          }
          @if (g.run > 1) {
            {{ ' ' }}<span class="faint small">{{ 'run {n}' | t: { n: g.run } }}</span>
          }
        </div>
        @if (g.steps?.length) {
          <ol class="steps">
            @for (s of g.steps; track $index) {
              <li [attr.data-step]="s.state">
                <div class="row step-head">
                  <span [class]="'badge ' + stepTone(g, s)">{{ stepLabel(g, s) }}</span>{{ ' '
                  }}<span class="step-name">{{ name(s.check) }}</span>
                  @if (s.exit !== undefined && s.exit !== 0) {
                    {{ ' '
                    }}<span class="badge danger">{{ 'exit {code}' | t: { code: s.exit } }}</span>
                  }
                </div>
                <div class="mono small wrap">{{ s.cmd }}</div>
                @if (s.note) {
                  <p class="small warn-line wrap">{{ s.note }}</p>
                }
              </li>
            }
          </ol>
        } @else {
          <div class="mono small wrap">{{ g.cmd }}</div>
        }
        <div class="small muted">
          @if (g.endedAt) {
            {{ 'Ended' | t }} <mc-time [ms]="g.endedAt" />
            @if (g.startedAt) {
              · {{ duration(g) }}
            }
          } @else if (g.startedAt) {
            {{ 'Started' | t }} <mc-time [ms]="g.startedAt" />
          } @else if (g.state === 'queued') {
            {{ 'Waits for its turn: one gate runs at a time on this computer.' | t }}
          }
          @if (g.commit) {
            · <span class="mono">{{ 'at {commit}' | t: { commit: short(g.commit) } }}</span>
          }
        </div>
        @if (g.note) {
          <p class="small warn-line wrap">{{ g.note }}</p>
        }
        @if (g.state === 'passed' && g.thenDone) {
          <p class="small muted">{{ 'Its pass ended the task: this team reviews nothing.' | t }}</p>
        }
        @if (log(); as l) {
          @if (l.from > 0) {
            <p class="small muted">
              {{ 'The log is {size}: its end is shown.' | t: { size: size(l.size) } }}
            </p>
          }
          <pre class="tail">{{ l.text || ('It printed nothing.' | t) }}</pre>
        } @else if (g.tail) {
          <pre class="tail">{{ g.tail }}</pre>
        }
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        <div class="row actions">
          @if (!pending()) {
            <button class="btn small" type="button" [disabled]="busy()" (click)="readLog()">
              {{ log() ? ('Read the log again' | t) : ('Show the whole log' | t) }}
            </button>
          }
          <span class="spacer"></span>
          @if (pending()) {
            <button class="btn small" type="button" [disabled]="busy()" (click)="cancel()">
              {{ several() ? ('Stop the checks' | t) : ('Stop the gate' | t) }}
            </button>
          } @else if (mayRunAgain()) {
            <button class="btn small" type="button" [disabled]="busy()" (click)="runAgain()">
              {{ several() ? ('Run the checks again' | t) : ('Run the gate again' | t) }}
            </button>
          }
        </div>
      </div>
    }
  `,
  styles: [
    `
      .gate {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .head {
        gap: 0.35rem;
        align-items: center;
      }
      .head .field-label {
        margin: 0;
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .warn-line {
        color: var(--amber);
        margin: 0;
      }
      .tail {
        margin: 0.2rem 0 0;
        padding: 0.4rem 0.5rem;
        max-height: 14rem;
        overflow: auto;
        font-size: 0.78rem;
        background: var(--panel-2);
        border-radius: var(--radius);
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .actions {
        gap: 0.35rem;
      }
      .steps {
        list-style: none;
        margin: 0.1rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
      }
      .step-head {
        gap: 0.35rem;
        align-items: center;
      }
      .step-name {
        font-size: 0.85rem;
        font-weight: 600;
      }
    `,
  ],
})
export class TaskGateComponent {
  private api = inject(ApiService);

  readonly team = input.required<TeamView>();
  /** The task whose run it shows; else `goal`'s run on its whole change. */
  readonly task = input<TeamTask | null>(null);
  readonly goal = input<TeamGoal | null>(null);
  /** The task as the gate's run or stop left it. */
  readonly changed = output<TeamTask>();
  /** The goal as a stop of its run left it. */
  readonly goalChanged = output<TeamGoal>();

  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** The end of the whole log, once read. */
  protected readonly log = signal<LogPage | null>(null);

  protected readonly gate = computed(() => this.task()?.gate ?? this.goal()?.review?.gate);
  protected readonly pending = computed(() => gatePending(this.gate()));
  /** It runs more than the gate: a goal's run, or one of several checks. */
  protected readonly several = computed(() => !!this.goal() || !!this.gate()?.steps?.length);
  protected readonly heading = computed(() => {
    if (!this.task() && this.goal()) {
      return tr('The checks on its whole change, run by Mother Claude');
    }
    return this.several()
      ? tr('The checks, run by Mother Claude')
      : tr('The gate, run by Mother Claude');
  });
  /** The task (or goal) and its run as they are now: a log read is of
   * these. */
  private readonly runKey = computed(() => {
    const t = this.task();
    const who = t ? `t${t.id}` : `g${this.goal()?.id}`;
    return `${who}|${this.gate()?.run}|${this.gate()?.state}`;
  });
  /** Mother Claude runs this team's gate, and the task waits in review for
   * it (the server decides the rest: a worker's worktree on this computer,
   * the dangerous right). */
  protected readonly mayRunAgain = computed(
    () => this.team().integration.gateRunner === 'auto' && this.task()?.status === 'review',
  );

  constructor() {
    // Another task, or another run: the log read is not its.
    effect(() => {
      this.runKey();
      untracked(() => {
        this.log.set(null);
        this.error.set('');
      });
    });
  }

  protected label(g: GateRun): string {
    return tr(GATE_STATE_LABELS[g.state] ?? g.state);
  }

  protected tone(g: GateRun): string {
    return GATE_STATE_TONE[g.state] ?? '';
  }

  /** A check the run never reached, once it ended: not run. */
  private notRun(g: GateRun, s: GateStep): boolean {
    return !gatePending(g) && s.state === 'queued';
  }

  protected stepLabel(g: GateRun, s: GateStep): string {
    if (this.notRun(g, s)) return tr('Not run');
    return tr(GATE_STATE_LABELS[s.state as GateState] ?? s.state);
  }

  protected stepTone(g: GateRun, s: GateStep): string {
    return this.notRun(g, s) ? '' : (GATE_STATE_TONE[s.state as GateState] ?? '');
  }

  protected name(check: string): string {
    return checkName(this.team().integration, check);
  }

  protected short(id: string): string {
    return shortCommit(id);
  }

  /** How long it ran ("40s", "2m 05s"), as a run's duration is shown. */
  protected duration(g: GateRun): string {
    return formatDuration(Math.max(0, (g.endedAt ?? 0) - (g.startedAt ?? 0)));
  }

  protected size(bytes: number): string {
    return bytes >= 1024 * 1024
      ? `${(bytes / (1024 * 1024)).toFixed(1)} MB`
      : `${Math.ceil(bytes / 1024)} KB`;
  }

  protected async readLog(): Promise<void> {
    await this.act(async () => {
      const t = this.task();
      const g = this.goal();
      const v = t
        ? await this.api.getTaskGate(this.team().id, t.id)
        : g
          ? await this.api.getGoalGate(this.team().id, g.id)
          : null;
      if (!v) return;
      this.log.set(v.log ?? null);
      if (!v.log) this.error.set(tr('Its log is gone: the end above is what is kept.'));
    });
  }

  protected async runAgain(): Promise<void> {
    const t = this.task();
    if (!t) return;
    await this.act(async () => {
      this.changed.emit(await this.api.runTaskGate(this.team().id, t.id));
    });
  }

  protected async cancel(): Promise<void> {
    const t = this.task();
    const g = this.goal();
    const ask = t
      ? this.several()
        ? tr('Stop the checks? Its task goes on to its review without them.')
        : tr('Stop the gate? Its task goes on to its review without it.')
      : tr('Stop the checks? Its final review goes on without them.');
    if (!confirm(ask)) return;
    await this.act(async () => {
      if (t) this.changed.emit(await this.api.cancelTaskGate(this.team().id, t.id));
      else if (g) this.goalChanged.emit(await this.api.cancelGoalGate(this.team().id, g.id));
    });
  }

  private async act(f: () => Promise<void>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      await f();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
