import {
  ChangeDetectionStrategy,
  Component,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { ApiService } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import { Connector, ConnectorCheck, ConnectorRef, statusText } from '../../core/plugin-directory';
import { scopeText } from '../../core/plugins';
import { IconComponent } from '../../shared/icon.component';

/** The connectors Claude Code has (docs/PLUGINS.md): where each is on, its
 * sign-in, whether it answers, and *Remove…*. */
@Component({
  selector: 'mc-connector-rows',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    <p class="heard" role="status">{{ heard() }}</p>
    <ul class="list">
      @for (c of connectors(); track key(c)) {
        @let check = checks().get(key(c));
        <li class="connector" [attr.data-name]="c.name" [attr.data-scope]="c.scope">
          <mc-icon name="cloud" [size]="16" />
          <div class="grow">
            <div class="line">
              <strong>{{ c.title || c.name }}</strong>
              <span class="muted small">{{ c.host }}</span>
              <span class="chip">{{ scope(c.scope) }}</span>
              @if (check) {
                <span
                  class="chip"
                  [class.off]="check.status !== 'connected'"
                  [attr.data-status]="check.status"
                  >{{ status(check) }}</span
                >
              }
            </div>
            @if (c.title && c.title.toLowerCase() !== c.name.toLowerCase()) {
              <span class="muted small">{{
                'Claude Code calls it {name}' | t: { name: c.name }
              }}</span>
            }
            @if (check?.issue; as issue) {
              <span class="small issue">{{ issue }}</span>
            }
          </div>
          @if (canChange()) {
            <div class="acts">
              @if (confirming() === key(c)) {
                <button
                  class="btn danger small"
                  type="button"
                  [disabled]="!!busy()"
                  (click)="remove(c)"
                >
                  {{ busy() === key(c) ? ('Removing…' | t) : ('Remove' | t) }}
                </button>
                <button class="btn ghost small" type="button" (click)="confirming.set(null)">
                  {{ 'Keep it' | t }}
                </button>
              } @else {
                <button
                  class="btn ghost small"
                  type="button"
                  [disabled]="!!busy()"
                  [attr.aria-label]="'Check {name}' | t: { name: c.title || c.name }"
                  (click)="look(c)"
                >
                  {{ busy() === 'check:' + key(c) ? ('Checking…' | t) : ('Check' | t) }}
                </button>
                @if (c.signsIn !== false) {
                  <button
                    class="btn ghost small"
                    type="button"
                    [disabled]="!!busy()"
                    [attr.aria-label]="'Sign in to {name}' | t: { name: c.title || c.name }"
                    (click)="signIn.emit(c)"
                  >
                    {{ 'Sign in…' | t }}
                  </button>
                }
                <button
                  class="btn ghost small"
                  type="button"
                  [disabled]="!!busy()"
                  [attr.aria-label]="'Remove {name}' | t: { name: c.title || c.name }"
                  (click)="confirming.set(key(c))"
                >
                  {{ 'Remove…' | t }}
                </button>
              }
            </div>
          }
        </li>
      }
    </ul>
  `,
  styleUrl: './rows.scss',
  styles: [
    `
      .heard {
        position: absolute;
        width: 1px;
        height: 1px;
        margin: 0;
        overflow: hidden;
        clip-path: inset(50%);
      }
      .issue {
        color: var(--amber);
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class ConnectorRowsComponent {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);

  readonly connectors = input.required<Connector[]>();
  readonly canChange = input(false);
  readonly account = input('');
  /** One was removed, for this account ('' : the Default). */
  readonly changed = output<string>();
  readonly signIn = output<Connector>();

  protected readonly checks = signal(new Map<string, ConnectorCheck>());
  /** What the last check came to, for who hears the page. */
  protected readonly heard = signal('');
  protected readonly busy = signal<string | null>(null);
  protected readonly confirming = signal<string | null>(null);
  protected readonly scope = scopeText;

  constructor() {
    // Another list: signed in, removed, another account. What was checked
    // before says nothing about it.
    effect(() => {
      this.connectors();
      untracked(() => {
        this.checks.set(new Map());
        this.heard.set('');
      });
    });
  }

  protected key(c: Connector): string {
    return `${c.scope}|${c.project ?? ''}|${c.name}`;
  }

  protected status(c: ConnectorCheck): string {
    return statusText(c.status);
  }

  private ref(c: Connector): ConnectorRef {
    return {
      name: c.name,
      scope: c.scope,
      ...(c.project ? { project: c.project } : {}),
      ...(this.account() ? { account: this.account() } : {}),
    };
  }

  protected async look(c: Connector): Promise<void> {
    if (this.busy()) return;
    this.busy.set(`check:${this.key(c)}`);
    try {
      const check = await this.api.checkConnector(this.ref(c));
      this.checks.update((m) => new Map(m).set(this.key(c), check));
      const said = [c.title || c.name, statusText(check.status), check.issue];
      this.heard.set(said.filter(Boolean).join(': '));
    } catch (e) {
      this.notices.error(e, undefined, c.title || c.name);
    } finally {
      this.busy.set(null);
    }
  }

  protected async remove(c: Connector): Promise<void> {
    if (this.busy()) return;
    const name = c.title || c.name;
    const ref = this.ref(c);
    this.busy.set(this.key(c));
    try {
      await this.api.removeConnector(ref);
      this.confirming.set(null);
      this.notices.success(tr('{name} is removed.', { name }));
      this.changed.emit(ref.account ?? '');
    } catch (e) {
      this.notices.error(e, undefined, tr('Remove {name}', { name }));
    } finally {
      this.busy.set(null);
    }
  }
}
