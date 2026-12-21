import { Component, computed, effect, input, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiError, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Finding,
  MAX_FINDINGS,
  SEVERITIES,
  SEVERITY_LABELS,
  SPEC_VERDICTS,
  Severity,
  SpecVerdict,
  VerdictDraft,
  VerdictSubject,
  lines,
  specLabel,
  verdictProblem,
} from '../../core/teams';

/** The server refused a verdict or an approval because what it names
 * moved on since it was read: the work (`409 work_moved`) or the plan
 * (`409 plan_changed`). */
export function movedOn(e: unknown): boolean {
  return e instanceof ApiError && (e.code === 'work_moved' || e.code === 'plan_changed');
}

/** A finding as it is typed. */
interface FindingRow {
  severity: Severity;
  file: string;
  line: string;
  text: string;
}

/**
 * Your verdict in a review — on a task's work, or on a goal's whole change:
 * whether the work does what it was asked, what you found, findings with
 * their file and line, what you could not check; then approve it, or ask
 * for changes. Each is refused here as the server refuses it, with the
 * reason. `send` gives it; the form starts again once it is in (kept as
 * typed when `send` answers `false`: not given, and nothing to say), and
 * when `resetKey` changes. With `approveOnly` (changes were asked for
 * already) it only approves the change as it is, with what you found.
 * `subject` says what it is on, in its words; `blocked`, why no verdict may
 * be given now (what it is on moved on while you were looking).
 */
@Component({
  selector: 'mc-verdict-form',
  imports: [FormsModule, TPipe],
  host: { class: 'yours stack' },
  template: `
    <div class="field-label">{{ 'Your verdict' | t }}</div>
    <ng-content />
    @if (!approveOnly()) {
      <label class="field">
        <span class="field-label">{{
          subject() === 'goal'
            ? ('Does it do what its goal asks?' | t)
            : ('Does it do what its task asks?' | t)
        }}</span>
        <select name="spec" [ngModel]="spec()" (ngModelChange)="spec.set($event)">
          @for (s of specs; track s) {
            <option [value]="s">{{ specLabel(s) }}</option>
          }
        </select>
      </label>
    }
    <label class="field">
      <span class="field-label">{{ 'What you found' | t }}</span>
      <textarea
        name="summary"
        rows="2"
        [ngModel]="summary()"
        (ngModelChange)="summary.set($event)"
      ></textarea>
    </label>
    @if (!approveOnly()) {
      @for (f of findings(); track $index; let i = $index) {
        <div class="finding" [attr.data-finding]="i">
          <select
            [attr.name]="'severity-' + i"
            [attr.aria-label]="'How much it matters' | t"
            [ngModel]="f.severity"
            (ngModelChange)="setFinding(i, { severity: $event })"
          >
            @for (s of severities; track s) {
              <option [value]="s">{{ severityLabel(s) }}</option>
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
    }
    @if (hint()) {
      <p class="small muted" role="status">{{ hint() }}</p>
    }
    @if (error()) {
      <p class="notice error" role="alert">{{ error() }}</p>
    }
    <div class="row actions">
      <span class="spacer"></span>
      @if (!approveOnly()) {
        <button
          class="btn small"
          type="button"
          [disabled]="busy() || !!blocked() || !!changesProblem()"
          (click)="give('changes')"
        >
          {{ 'Ask for changes' | t }}
        </button>
      }
      <button
        class="btn small ok"
        type="button"
        [disabled]="busy() || !!blocked() || !!approveProblem()"
        (click)="give('approve')"
      >
        {{ approveOnly() ? ('Approve it as it is' | t) : ('Approve||a verdict' | t) }}
      </button>
    </div>
  `,
  styles: [
    `
      :host {
        padding-top: 0.5rem;
        border-top: 1px solid var(--border);
      }
      p {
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
    `,
  ],
})
export class VerdictFormComponent {
  /** Gives the verdict; a refusal it throws is shown here, and `false`
   * keeps the verdict as typed without a word. */
  readonly send = input.required<(draft: VerdictDraft) => Promise<unknown>>();
  /** Why no verdict may be given now; empty when one may. */
  readonly blocked = input('');
  /** What the verdict is on: another one starts the form again. */
  readonly resetKey = input<unknown>(null);
  /** Changes were asked for already: it may only approve the change. */
  readonly approveOnly = input(false);
  /** A task's work, or a goal's whole change. */
  readonly subject = input<VerdictSubject>('task');

  protected readonly severities = SEVERITIES;
  protected readonly specs = SPEC_VERDICTS;
  protected readonly maxFindings = MAX_FINDINGS;

  protected readonly spec = signal<SpecVerdict>('ok');
  protected readonly summary = signal('');
  protected readonly findings = signal<FindingRow[]>([]);
  protected readonly cannotVerify = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected readonly approveProblem = computed(() =>
    verdictProblem(this.draft('approve'), this.subject()),
  );
  protected readonly changesProblem = computed(() =>
    this.approveOnly() ? '' : verdictProblem(this.draft('changes'), this.subject()),
  );
  /** Why a verdict cannot be given as it is (approving wins: it is the
   * likelier one). */
  protected readonly hint = computed(() => {
    const blocked = this.blocked();
    if (blocked) return blocked;
    const a = this.approveProblem();
    const c = this.changesProblem();
    if (a && c) return a;
    return a || c;
  });

  constructor() {
    // Another task or goal, or another round: a verdict begun on one is
    // not the next one's.
    effect(() => {
      this.resetKey();
      untracked(() => this.reset());
    });
  }

  protected specLabel(s: SpecVerdict): string {
    return specLabel(s, this.subject());
  }

  protected severityLabel(s: Severity): string {
    return tr(SEVERITY_LABELS[s] ?? s);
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
    const summary = this.summary().trim();
    if (this.approveOnly()) return { verdict, ...(summary ? { summary } : {}) };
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
      ...(summary ? { summary } : {}),
      ...(findings.length ? { findings } : {}),
      ...(cannotVerify.length ? { cannotVerify } : {}),
    };
  }

  protected async give(verdict: 'approve' | 'changes'): Promise<void> {
    const draft = this.draft(verdict);
    if (this.busy() || this.blocked() || verdictProblem(draft, this.subject())) return;
    this.busy.set(true);
    this.error.set('');
    try {
      if ((await this.send()(draft)) !== false) this.reset();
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
