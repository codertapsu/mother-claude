import { Component, input, output } from '@angular/core';

import { ApiError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { CommandToConfirm } from '../../core/teams';

/** The gate command a start or resume must confirm first (`409
 * confirm_command`), else `null`. */
export function commandToConfirm(e: unknown): CommandToConfirm | null {
  if (!(e instanceof ApiError) || e.code !== 'confirm_command') return null;
  return { command: e.detail('command'), sha256: e.detail('sha256') };
}

/**
 * A gate Mother Claude would run unasked, shown before a team starts or
 * resumes with it: the command, then confirming it — its SHA-256 goes back
 * as `acceptCommand` — or not.
 */
@Component({
  selector: 'mc-gate-confirm',
  imports: [TPipe],
  template: `
    <div class="notice warn small" role="alert">
      <p>
        {{
          'Mother Claude runs this team’s gate itself, in each worker’s worktree after every task it finishes: code nobody approves at each run. Confirm it only if you trust this command:'
            | t
        }}
      </p>
      <pre class="cmd"><code>{{ command().command }}</code></pre>
    </div>
    <div class="acts">
      <span class="spacer"></span>
      <button class="btn ghost" type="button" [disabled]="busy()" (click)="cancelled.emit()">
        {{ 'Cancel' | t }}
      </button>
      <button
        class="btn danger"
        type="button"
        [disabled]="busy()"
        (click)="confirmed.emit(command().sha256)"
      >
        {{ label() }}
      </button>
    </div>
  `,
  styles: [
    `
      :host {
        display: block;
      }
      p {
        margin: 0;
      }
      .cmd {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        background: var(--panel-2, var(--panel));
        padding: 0.5rem;
        border-radius: 0.4rem;
        margin: 0.4rem 0 0;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin-top: 0.5rem;
      }
      .spacer {
        flex: 1;
      }
    `,
  ],
})
export class GateConfirmComponent {
  /** The command and its SHA-256, as the server asked. */
  readonly command = input.required<CommandToConfirm>();
  /** What confirming does ("Run it and start the team"). */
  readonly label = input.required<string>();
  readonly busy = input(false);
  /** Confirmed: the command's SHA-256. */
  readonly confirmed = output<string>();
  readonly cancelled = output<void>();
}
