import { Component, computed, input } from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  Finding,
  SEVERITY_LABELS,
  SpecVerdict,
  Verdict,
  VerdictSubject,
  shortCommit,
  specLabel,
} from '../../core/teams';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/**
 * The verdicts of a review — on a task's work, or on a goal's whole change —
 * newest first: approved or changes asked, at which stage and round, who
 * gave it and where the work was then; whether the work does what it was
 * asked when it does not, the summary, each finding with its file and line,
 * and what the reviewer could not check.
 */
@Component({
  selector: 'mc-verdict-list',
  imports: [TimeAgoComponent, TPipe],
  template: `
    @if (newestFirst().length) {
      <div class="field-label">{{ 'Verdicts' | t }}</div>
      @for (v of newestFirst(); track v.at) {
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
                    {{ ' ' }}<span class="mono">{{ f.file }}{{ f.line ? ':' + f.line : '' }}</span>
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
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      :host:empty {
        display: none;
      }
      .warn-line {
        color: var(--amber);
        margin: 0.15rem 0 0;
      }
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
    `,
  ],
})
export class VerdictListComponent {
  /** The verdicts as the board keeps them, oldest first. */
  readonly verdicts = input<readonly Verdict[] | undefined>([]);
  /** On a task's work, or on a goal's whole change. */
  readonly subject = input<VerdictSubject>('task');

  protected readonly newestFirst = computed(() => [...(this.verdicts() ?? [])].reverse());

  protected short(id: string): string {
    return shortCommit(id);
  }

  protected specLabel(s: SpecVerdict): string {
    return specLabel(s, this.subject());
  }

  protected severityLabel(f: Pick<Finding, 'severity'>): string {
    return tr(SEVERITY_LABELS[f.severity] ?? f.severity);
  }

  protected severityTone(f: Finding): string {
    return f.severity === 'critical' ? 'danger' : f.severity === 'important' ? 'warn' : '';
  }
}
