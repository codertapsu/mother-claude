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
import {
  Finding,
  MAX_FINDINGS,
  SEVERITIES,
  SEVERITY_LABELS,
  SPEC_LABELS,
  SPEC_VERDICTS,
  Severity,
  SpecVerdict,
  STATUS_LABELS,
  TeamTask,
  TeamView,
  VerdictDraft,
  gatePending,
  lines,
  reviewerWords,
  shortCommit,
  verdictProblem,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** A finding as it is typed. */
interface FindingRow {
  severity: Severity;
  file: string;
  line: string;
  text: string;
}

/** You may give the verdict on `t`'s work here: it waits in review at a
 * stage that is yours or the lead's, and no gate runs on it. */
export function verdictIsYours(t: TeamTask): boolean {
  return (
    t.status === 'review' &&
    !gatePending(t.gate) &&
    (t.review?.reviewer === 'user' || t.review?.reviewer === 'lead')
  );
}

/**
 * A task's review: the stage it is at (or was sent back from) and who
 * reviews it there, its review task, the verdicts on its work with their
 * findings, and — at a stage that is yours or the lead's — your verdict:
 * approve it on to the next stage (or done), or ask for changes, which
 * send it back to its role with your findings.
 */
@Component({
  selector: 'mc-task-review',
  imports: [FormsModule, TimeAgoComponent, TPipe],
  template: `
    @if (task(); as t) {
      @if (t.review; as s) {
        <div class="stage" [attr.data-stage]="s.stage">
          @if (t.status === 'review') {
            <div class="small">
              {{
                'At review stage {stage}, with {who} · round {round}'
                  | t: { stage: s.stage, who: who(), round: s.round }
              }}
            </div>
            @if (s.needsRuling) {
              <p class="small warn-line">
                {{
                  'Sent back past its rounds with new sessions too: it waits for the lead’s ruling.'
                    | t
                }}
              </p>
            }
            @if (gateRuns()) {
              <p class="small muted">{{ 'Its gate runs first.' | t }}</p>
            }
            @if (child(); as c) {
              <div class="small">
                <button class="link" type="button" (click)="openTask.emit(c.id)">
                  <span class="faint">#{{ c.id }}</span> {{ 'its review task' | t }}</button
                >{{ ' ' }}<span class="muted">· {{ statusOf(c) }}</span>
              </div>
            } @else if (s.reviewer === 'role' || s.reviewer === 'kind') {
              <p class="small muted">{{ 'Mother Claude opens its review task.' | t }}</p>
            }
          } @else if (!ended()) {
            <div class="small muted">
              {{
                'Sent back at review stage {stage}, round {round}: it comes back there once its role is done.'
                  | t: { stage: s.stage, round: s.round }
              }}
            </div>
            @if (s.fresh) {
              <p class="small warn-line">
                {{ 'A new session of its role takes it, on a stronger model.' | t }}
              </p>
            }
          }
        </div>
      }

      @if (verdicts().length) {
        <div class="verdicts">
          <div class="field-label">{{ 'Verdicts' | t }}</div>
          @for (v of verdicts(); track v.at) {
            <div class="verdict" [attr.data-verdict]="v.verdict">
              <div class="row vhead">
                <span
                  class="badge"
                  [class.ok]="v.verdict === 'approve'"
                  [class.warn]="v.verdict !== 'approve'"
                  >{{ v.verdict === 'approve' ? ('Approved' | t) : ('Changes asked' | t) }}</span
                >
                @if (v.stage) {
                  {{ ' '
                  }}<span class="small">{{
                    'stage {stage}, round {round}' | t: { stage: v.stage, round: v.round ?? 1 }
                  }}</span>
                }
                {{ ' ' }}<span class="small muted">{{ v.by }}</span
                >{{ ' ' }}
                <mc-time class="small faint" [ms]="v.at" />
                @if (v.head) {
                  {{ ' ' }}<span class="mono faint small">{{ short(v.head) }}</span>
                }
              </div>
              @if (v.spec !== 'ok') {
                <div class="small warn-line">{{ specLabel(v.spec) }}</div>
              }
              @if (v.summary) {
                <p class="small text">{{ v.summary }}</p>
              }
              @if (v.findings?.length) {
                <ul class="findings">
                  @for (f of v.findings; track $index) {
                    <li class="small" [attr.data-severity]="f.severity">
                      <span [class]="'badge ' + severityTone(f)">{{ severityLabel(f) }}</span>
                      @if (f.file) {
                        {{ ' '
                        }}<span class="mono">{{ f.file }}{{ f.line ? ':' + f.line : '' }}</span>
                      }
                      {{ ' ' }}<span class="text">{{ f.text }}</span>
                    </li>
                  }
                </ul>
              }
              @if (v.cannotVerify?.length) {
                <div class="small muted">
                  {{ 'Could not check:' | t }}
                  <ul>
                    @for (c of v.cannotVerify; track $index) {
                      <li>{{ c }}</li>
                    }
                  </ul>
                </div>
              }
            </div>
          }
        </div>
      }

      @if (yours()) {
        <div class="yours stack">
          <div class="field-label">{{ 'Your verdict' | t }}</div>
          @if (t.review?.reviewer === 'lead') {
            <p class="small muted">
              {{ 'It waits for the lead’s review here; your verdict counts as the lead’s.' | t }}
            </p>
          }
          <label class="field">
            <span class="field-label">{{ 'Does it do what its task asks?' | t }}</span>
            <select name="spec" [ngModel]="spec()" (ngModelChange)="spec.set($event)">
              @for (s of specs; track s) {
                <option [value]="s">{{ specLabel(s) }}</option>
              }
            </select>
          </label>
          <label class="field">
            <span class="field-label">{{ 'What you found' | t }}</span>
            <textarea
              name="summary"
              rows="2"
              [ngModel]="summary()"
              (ngModelChange)="summary.set($event)"
            ></textarea>
          </label>
          @for (f of findings(); track $index; let i = $index) {
            <div class="finding" [attr.data-finding]="i">
              <select
                [attr.name]="'severity-' + i"
                [attr.aria-label]="'How much it matters' | t"
                [ngModel]="f.severity"
                (ngModelChange)="setFinding(i, { severity: $event })"
              >
                @for (s of severities; track s) {
                  <option [value]="s">{{ severityLabel({ severity: s }) }}</option>
                }
              </select>
              <input
                class="file"
                [attr.name]="'file-' + i"
                [placeholder]="'File (optional)' | t"
                [attr.aria-label]="'File' | t"
                [ngModel]="f.file"
                (ngModelChange)="setFinding(i, { file: $event })"
              />
              <input
                class="line"
                [attr.name]="'line-' + i"
                inputmode="numeric"
                [placeholder]="'Line' | t"
                [attr.aria-label]="'Line' | t"
                [ngModel]="f.line"
                (ngModelChange)="setFinding(i, { line: $event })"
              />
              <input
                class="what"
                [attr.name]="'text-' + i"
                [placeholder]="'What is wrong' | t"
                [attr.aria-label]="'What is wrong' | t"
                [ngModel]="f.text"
                (ngModelChange)="setFinding(i, { text: $event })"
              />
              <button
                class="btn ghost small remove"
                type="button"
                [attr.aria-label]="'Remove this finding' | t"
                (click)="removeFinding(i)"
              >
                ×
              </button>
            </div>
          }
          @if (findings().length < maxFindings) {
            <div>
              <button class="btn small" type="button" (click)="addFinding()">
                {{ 'Add a finding' | t }}
              </button>
            </div>
          }
          <label class="field">
            <span class="field-label">{{ 'What you could not check (one a line)' | t }}</span>
            <textarea
              name="cannot-verify"
              rows="2"
              [ngModel]="cannotVerify()"
              (ngModelChange)="cannotVerify.set($event)"
            ></textarea>
          </label>
          @if (hint()) {
            <p class="small muted" role="status">{{ hint() }}</p>
          }
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="row actions">
            <span class="spacer"></span>
            <button
              class="btn small"
              type="button"
              [disabled]="busy() || !!changesProblem()"
              (click)="give('changes')"
            >
              {{ 'Ask for changes' | t }}
            </button>
            <button
              class="btn small ok"
              type="button"
              [disabled]="busy() || !!approveProblem()"
              (click)="give('approve')"
            >
              {{ 'Approve||a verdict' | t }}
            </button>
          </div>
        </div>
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      :host:empty {
        display: none;
      }
      .warn-line {
        color: var(--amber);
        margin: 0.15rem 0 0;
      }
      .stage p,
      .verdict p {
        margin: 0.15rem 0 0;
      }
      .verdict + .verdict {
        margin-top: 0.5rem;
        padding-top: 0.5rem;
        border-top: 1px solid var(--border);
      }
      .vhead {
        gap: 0.35rem;
        align-items: center;
      }
      .text {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .findings {
        list-style: none;
        margin: 0.3rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .findings li {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.35rem;
        overflow-wrap: anywhere;
      }
      ul {
        margin: 0.2rem 0 0;
        padding-left: 1.2rem;
      }
      .yours {
        padding-top: 0.5rem;
        border-top: 1px solid var(--border);
      }
      .yours p {
        margin: 0;
      }
      /* How much, the file and the line; then what is wrong, the whole
         width but the remove button: the sheet is narrow everywhere. */
      .finding {
        display: grid;
        grid-template-columns: 7.5rem minmax(0, 1fr) 4.5rem;
        gap: 0.3rem;
        align-items: center;
        padding: 0.4rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
      }
      .finding input,
      .finding select {
        min-width: 0;
      }
      .finding .what {
        grid-column: 1 / 3;
      }
      .finding .remove {
        justify-self: end;
      }
      .actions {
        gap: 0.35rem;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        cursor: pointer;
        text-align: left;
      }
      .link:hover {
        text-decoration: underline;
      }
    `,
  ],
})
export class TaskReviewComponent {
  private api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly task = input.required<TeamTask>();
  /** The board's tasks: its review task. */
  readonly tasks = input<TeamTask[]>([]);
  /** The task as your verdict left it. */
  readonly changed = output<TeamTask>();
  /** Its review task was clicked. */
  readonly openTask = output<number>();

  protected readonly severities = SEVERITIES;
  protected readonly specs = SPEC_VERDICTS;
  protected readonly maxFindings = MAX_FINDINGS;

  protected readonly spec = signal<SpecVerdict>('ok');
  protected readonly summary = signal('');
  protected readonly findings = signal<FindingRow[]>([]);
  protected readonly cannotVerify = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  private readonly taskId = computed(() => this.task().id);
  protected readonly ended = computed(() =>
    ['done', 'failed', 'cancelled'].includes(this.task().status),
  );
  protected readonly gateRuns = computed(() => gatePending(this.task().gate));
  protected readonly yours = computed(() => verdictIsYours(this.task()));
  /** The newest verdict first. */
  protected readonly verdicts = computed(() => [...(this.task().verdicts ?? [])].reverse());
  protected readonly who = computed(() => {
    const s = this.task().review;
    return s ? reviewerWords(this.team(), s) : '';
  });
  /** The review task open at its stage, when the board has it. */
  protected readonly child = computed(() => {
    const id = this.task().review?.child;
    return id === undefined ? undefined : this.tasks().find((t) => t.id === id);
  });
  protected readonly approveProblem = computed(() => verdictProblem(this.draft('approve')));
  protected readonly changesProblem = computed(() => verdictProblem(this.draft('changes')));
  /** Why a verdict cannot be given as it is (approving wins: it is the
   * likelier one). */
  protected readonly hint = computed(() => {
    const a = this.approveProblem();
    const c = this.changesProblem();
    if (a && c) return a;
    return a || c;
  });

  constructor() {
    // Another task: a verdict begun on one is not the next one's.
    effect(() => {
      this.taskId();
      untracked(() => this.reset());
    });
  }

  protected short(id: string): string {
    return shortCommit(id);
  }

  protected statusOf(t: TeamTask): string {
    return tr(STATUS_LABELS[t.status] ?? t.status);
  }

  protected specLabel(s: SpecVerdict): string {
    return tr(SPEC_LABELS[s] ?? s);
  }

  protected severityLabel(f: Pick<Finding, 'severity'>): string {
    return tr(SEVERITY_LABELS[f.severity] ?? f.severity);
  }

  protected severityTone(f: Finding): string {
    return f.severity === 'critical' ? 'danger' : f.severity === 'important' ? 'warn' : '';
  }

  protected addFinding(): void {
    this.findings.update((all) => [
      ...all,
      { severity: 'important', file: '', line: '', text: '' },
    ]);
  }

  protected removeFinding(i: number): void {
    this.findings.update((all) => all.filter((_, j) => j !== i));
  }

  protected setFinding(i: number, patch: Partial<FindingRow>): void {
    this.findings.update((all) => all.map((f, j) => (j === i ? { ...f, ...patch } : f)));
  }

  /** The verdict as typed. */
  private draft(verdict: 'approve' | 'changes'): VerdictDraft {
    const findings: Finding[] = this.findings().map((f) => {
      const file = f.file.trim();
      const line = String(f.line ?? '').trim();
      return {
        severity: f.severity,
        text: f.text.trim(),
        ...(file ? { file } : {}),
        ...(file && line ? { line: Number(line) } : {}),
      };
    });
    const cannotVerify = lines(this.cannotVerify());
    return {
      verdict,
      spec: this.spec(),
      ...(this.summary().trim() ? { summary: this.summary().trim() } : {}),
      ...(findings.length ? { findings } : {}),
      ...(cannotVerify.length ? { cannotVerify } : {}),
    };
  }

  protected async give(verdict: 'approve' | 'changes'): Promise<void> {
    const draft = this.draft(verdict);
    if (this.busy() || verdictProblem(draft)) return;
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.reviewTeamTask(this.team().id, this.task().id, draft));
      this.reset();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  private reset(): void {
    this.spec.set('ok');
    this.summary.set('');
    this.findings.set([]);
    this.cannotVerify.set('');
    this.error.set('');
  }
}
