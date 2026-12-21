import { Component, computed, input, output } from '@angular/core';

import { ApiError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { CommandToConfirm, GATE_CHECK } from '../../core/teams';
import { tr } from '../../core/i18n/i18n';

/** The commands a start or resume must confirm first (`409
 * confirm_command`): the gate's, or every check's with its check; else
 * `null`. */
export function commandToConfirm(e: unknown): CommandToConfirm | null {
  if (!(e instanceof ApiError) || e.code !== 'confirm_command') return null;
  const raw = e.extra['commands'];
  const commands = Array.isArray(raw)
    ? raw
        .filter((c): c is Record<string, unknown> => !!c && typeof c === 'object')
        .map((c) => ({
          id: typeof c['id'] === 'string' ? c['id'] : '',
          ...(typeof c['title'] === 'string' && c['title'] ? { title: c['title'] } : {}),
          cmd: typeof c['cmd'] === 'string' ? c['cmd'] : '',
        }))
    : [];
  return {
    command: e.detail('command'),
    sha256: e.detail('sha256'),
    ...(commands.length ? { commands } : {}),
  };
}

/**
 * A gate — or checks — Mother Claude would run unasked, shown before a
 * team starts or resumes with them: every command, then confirming them —
 * their SHA-256 goes back as `acceptCommand` — or not.
 */
@Component({
  selector: 'mc-gate-confirm',
  imports: [TPipe],
  template: `
    <div class="notice warn small" role="alert">
      @if (checks().length) {
        <p>
          {{
            'Mother Claude runs this team’s checks itself, on the work its roles finish: code nobody approves at each run. Confirm them only if you trust every command:'
              | t
          }}
        </p>
        <ul class="checks">
          @for (c of checks(); track $index) {
            <li>
              <span class="name">{{ c.name }}</span>
              <pre class="cmd"><code>{{ c.cmd }}</code></pre>
            </li>
          }
        </ul>
      } @else {
        <p>
          {{
            'Mother Claude runs this team’s gate itself, in each worker’s worktree after every task it finishes: code nobody approves at each run. Confirm it only if you trust this command:'
              | t
          }}
        </p>
        <pre class="cmd"><code>{{ command().command }}</code></pre>
      }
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
      .checks {
        list-style: none;
        margin: 0.3rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
      }
      .name {
        font-weight: 600;
        font-size: 0.85rem;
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

  /** Every check with what it is called, when there are several. */
  protected readonly checks = computed(() =>
    (this.command().commands ?? []).map((c) => ({
      name: c.id === GATE_CHECK ? tr('The gate') : c.title || c.id,
      cmd: c.cmd,
    })),
  );
}
