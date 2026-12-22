import { Component, computed, input, output } from '@angular/core';

import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { CommandToConfirm, GATE_CHECK } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';

/**
 * A gate — or checks — Mother Claude would run unasked, shown before a
 * team starts or resumes with them: every command, with the computer it
 * runs on once one names another and the files it brings back, then
 * confirming them — their SHA-256 goes back as `acceptCommand` — or not.
 */
@Component({
  selector: 'mc-gate-confirm',
  imports: [IconComponent, TPipe],
  template: `
    <div class="notice warn small" role="alert">
      @if (checks().length) {
        <p>
          {{
            'Mother Claude runs this team’s checks itself, on the work its roles finish: code nobody approves at each run. Confirm them only if you trust every command:'
              | t
          }}
        </p>
        @if (elsewhere()) {
          <p class="more">
            {{
              'Each runs on the computer beside it, without asking there either: that computer’s Run permission allows it.'
                | t
            }}
          </p>
        }
        <ul class="checks">
          @for (c of checks(); track $index) {
            <li [attr.data-check]="c.id">
              <div class="top">
                <span class="name">{{ c.name }}</span>
                @if (elsewhere()) {
                  <span class="where" [class.other]="c.other"
                    ><mc-icon name="monitor" [size]="12" /> {{ c.where }}</span
                  >
                }
              </div>
              <pre class="cmd"><code>{{ c.cmd }}</code></pre>
              @if (c.files.length) {
                <p class="files">
                  {{ 'Brings back:' | t }} <span class="mono">{{ c.files.join(', ') }}</span>
                </p>
              }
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
      .more {
        margin-top: 0.3rem;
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
        margin: 0.4rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.55rem;
      }
      .top {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.2rem 0.5rem;
      }
      .name {
        font-weight: 600;
        font-size: 0.85rem;
      }
      .where {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
        font-size: 0.8rem;
        color: var(--muted);
      }
      .where.other {
        color: var(--text);
        font-weight: 600;
      }
      .files {
        margin-top: 0.3rem;
        overflow-wrap: anywhere;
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

  /** Every check with what it is called and where it runs, when there are
   * several. */
  protected readonly checks = computed(() =>
    (this.command().commands ?? []).map((c) => ({
      id: c.id,
      name: c.id === GATE_CHECK ? tr('The gate') : c.title || c.id,
      cmd: c.cmd,
      files: c.files ?? [],
      other: !!c.machine,
      where:
        c.machine && c.computer ? c.computer : tr('This {computer}', { computer: computerNoun() }),
    })),
  );
  /** One of them runs on another computer: each then says where. */
  protected readonly elsewhere = computed(() => this.checks().some((c) => c.other));
}
