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
import { formatBytes } from '../../core/data-jobs';
import { computerNoun, tr } from '../../core/i18n/i18n';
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
  partWords,
} from '../../core/teams';
import { GateLane, filesWords, gateLanes, gateSplit } from '../../core/team-checks';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { formatDuration } from '../../shared/util';

/**
 * Mother Claude's run of the team's gate and checks on a task — or, given
 * a goal, of the checks on its whole change: each check's command, where
 * it is, how it ended and the end of what it printed — the only evidence
 * Mother Claude checked itself. A run on several computers goes by
 * computer: what each has done, why it waits for one that is off, and
 * going on without it. The whole log is read on demand. A task's run runs
 * again (the dangerous right) once its task waits in review; a run stops
 * while it waits or runs.
 */
@Component({
  selector: 'mc-task-gate',
  imports: [IconComponent, TimeAgoComponent, TPipe],
  template: `
    @if (gate(); as g) {
      <div class="gate" [attr.data-gate]="g.state">
        <div class="row head">
          <span class="field-label">{{ heading() }}</span>{{ ' ' }}
          @if (waitsElsewhere(); as who) {
            <span class="badge warn">{{ 'Waits for {computer}' | t: { computer: who } }}</span>
          } @else {
            <span [class]="'badge ' + tone(g)">{{ label(g) }}</span>
          }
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
          @for (l of lanes(); track l.machine) {
            <div [class.lane]="split()" [attr.data-lane]="l.machine || 'here'">
              @if (split()) {
                <div class="row lane-head">
                  <mc-icon name="monitor" [size]="13" />
                  <strong class="small">{{ laneName(l) }}</strong>
                </div>
              }
              <ol class="steps">
                @for (s of l.steps; track s.check) {
                  <li [attr.data-step]="s.state" [attr.data-check]="s.check">
                    <div class="row step-head">
                      <span [class]="'badge ' + stepTone(g, s)">{{ stepLabel(g, s) }}</span>{{ ' '
                      }}<span class="step-name">{{ name(s.check) }}</span>
                      @if (s.exit !== undefined && s.exit !== 0) {
                        {{ ' '
                        }}<span class="badge danger">{{
                          'exit {code}' | t: { code: s.exit }
                        }}</span>
                      }
                      @if (s.machine && hasLog(s)) {
                        <span class="spacer"></span>
                        <button
                          class="link small"
                          type="button"
                          [disabled]="busy()"
                          (click)="readLog(s.check)"
                        >
                          {{ 'Its log' | t }}
                        </button>
                      }
                    </div>
                    <div class="mono small wrap">{{ s.cmd }}</div>
                    @if (s.skippedBy) {
                      <p class="small warn-line wrap">
                        {{
                          'Never ran: {who} went on without {computer}.'
                            | t: { who: s.skippedBy, computer: laneName(l) }
                        }}
                        {{ s.note }}
                      </p>
                    } @else if (s.note) {
                      <p class="small warn-line wrap">{{ s.note }}</p>
                    }
                    @if (s.coming; as c) {
                      <p class="small muted">
                        {{
                          'It passed; the files it made are on their way here: {files}, {size}.'
                            | t: { files: files(c.files), size: bytes(c.bytes) }
                        }}
                      </p>
                    }
                    @if (logOf() === s.check && s.machine) {
                      @if (log(); as p) {
                        <pre class="tail">{{ p.text || ('It printed nothing.' | t) }}</pre>
                      }
                    }
                  </li>
                }
              </ol>
              @if (l.waits; as w) {
                <div class="waits">
                  <p class="small warn-line wrap">
                    {{ w.why }}
                    <span class="muted">{{ 'First tried' | t }} <mc-time [ms]="w.since" /></span>
                  </p>
                  <p class="small muted">
                    {{
                      'It is tried again by itself once {computer} can.'
                        | t: { computer: laneName(l) }
                    }}
                  </p>
                  <button
                    class="btn small"
                    type="button"
                    name="go-on-without"
                    [disabled]="busy()"
                    (click)="goOnWithout(l)"
                  >
                    {{ 'Go on without {computer}' | t: { computer: laneName(l) } }}
                  </button>
                </div>
              }
            </div>
          }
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
          } @else if (g.state === 'queued' && !waitsElsewhere()) {
            {{ 'Waits for its turn: one gate runs at a time on this computer.' | t }}
          }
          @if (g.commit && !g.together?.length) {
            · <span class="mono">{{ 'at {commit}' | t: { commit: short(g.commit) } }}</span>
          }
        </div>
        @if (g.together; as parts) {
          <details class="together small">
            <summary>{{ 'It ran on the application put together' | t }}</summary>
            <ul>
              @for (p of parts; track p.mount ?? '') {
                <li>{{ part(p) }}</li>
              }
            </ul>
          </details>
        }
        @if (g.note) {
          <p class="small warn-line wrap">{{ g.note }}</p>
        }
        @if (g.state === 'passed' && g.thenDone) {
          <p class="small muted">{{ 'Its pass ended the task: this team reviews nothing.' | t }}</p>
        }
        @if (!logOf() && log(); as l) {
          @if (l.from > 0) {
            <p class="small muted">
              {{ 'The log is {size}: its end is shown.' | t: { size: size(l.size) } }}
            </p>
          }
          <pre class="tail">{{ l.text || ('It printed nothing.' | t) }}</pre>
        } @else if (g.tail && !logOf()) {
          <pre class="tail">{{ g.tail }}</pre>
        }
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        <div class="row actions">
          @if (!pending() && ranHere()) {
            <button class="btn small" type="button" [disabled]="busy()" (click)="readLog()">
              {{ log() && !logOf() ? ('Read the log again' | t) : ('Show the whole log' | t) }}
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
      .link {
        background: none;
        border: 0;
        padding: 0.15rem 0;
        color: var(--accent-text);
        font: inherit;
        font-size: 0.8rem;
        text-decoration: underline;
        cursor: pointer;
      }
      .lane {
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.45rem 0.6rem;
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        min-width: 0;
      }
      .lane-head {
        gap: 0.35rem;
        align-items: center;
      }
      .waits {
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.3rem;
        border-top: 1px solid var(--border);
        padding-top: 0.4rem;
      }
      .waits p {
        margin: 0;
      }
      .together ul {
        margin: 0.2rem 0 0;
        padding-left: 1.1rem;
        color: var(--muted);
      }
      .together li {
        overflow-wrap: anywhere;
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
  /** The end of the whole log, once read; `logOf`: the check on another
   * computer whose it is ('' for what ran here). */
  protected readonly log = signal<LogPage | null>(null);
  protected readonly logOf = signal('');

  protected readonly gate = computed(() => this.task()?.gate ?? this.goal()?.review?.gate);
  protected readonly pending = computed(() => gatePending(this.gate()));
  /** It runs more than the gate: a goal's run, or one of several checks. */
  protected readonly several = computed(() => !!this.goal() || !!this.gate()?.steps?.length);
  /** Its steps by computer, and whether some run on another one. */
  protected readonly lanes = computed(() => gateLanes(this.gate()));
  protected readonly split = computed(() => gateSplit(this.gate()));
  /** The computer it waits for, once nothing of it runs meanwhile; ''. */
  protected readonly waitsElsewhere = computed(() => {
    const running = !!this.gate()?.steps?.some((s) => s.state === 'running');
    return running ? '' : (this.lanes().find((l) => !!l.waits)?.name ?? '');
  });
  protected readonly part = partWords;
  /** Something of it ran on this computer: it has a log here. */
  protected readonly ranHere = computed(
    () => !this.split() || !!this.gate()?.steps?.some((s) => !s.machine && this.hasLog(s)),
  );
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
        this.logOf.set('');
        this.error.set('');
      });
    });
  }

  /** "This Mac", "DESKTOP-PC". */
  protected laneName(l: GateLane): string {
    return l.machine ? l.name : tr('This {computer}', { computer: computerNoun() });
  }

  /** It has run, or runs: it printed something somewhere. */
  protected hasLog(s: GateStep): boolean {
    return s.state !== 'queued' && !s.skippedBy;
  }

  protected files(n: number): string {
    return filesWords(n);
  }

  protected bytes(n: number): string {
    return formatBytes(n);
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

  /** Read the log of what ran here, or of `check` on another computer. */
  protected async readLog(check?: string): Promise<void> {
    await this.act(async () => {
      const t = this.task();
      const g = this.goal();
      const v = t
        ? await this.api.getTaskGate(this.team().id, t.id, check)
        : g
          ? await this.api.getGoalGate(this.team().id, g.id, check)
          : null;
      if (!v) return;
      this.log.set(v.log ?? null);
      this.logOf.set(v.log ? (check ?? '') : '');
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

  /** The checks go on without computer `l`, which keeps them waiting: no
   * pass, said for good — or, where only the files its command made still
   * wait there, without those. */
  protected async goOnWithout(l: GateLane): Promise<void> {
    const t = this.task();
    const g = this.goal();
    const computer = this.laneName(l);
    const ask = l.filesOnly
      ? tr(
          'Go on without its files? The check passed on {computer}: only what it made stays there.',
          { computer },
        )
      : t
        ? tr(
            'Go on without {computer}? Its checks never run on this task then: that is no pass, and its review says who decided it.',
            { computer },
          )
        : tr(
            'Go on without {computer}? Its checks never run on this change then: that is no pass, and the goal says for good who decided it.',
            { computer },
          );
    if (!confirm(ask)) return;
    await this.act(async () => {
      if (t) this.changed.emit(await this.api.skipTaskGate(this.team().id, t.id, l.machine));
      else if (g) {
        this.goalChanged.emit(await this.api.skipGoalGate(this.team().id, g.id, l.machine));
      }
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
