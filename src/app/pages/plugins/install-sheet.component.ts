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

import { ApiError, ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import { Offer, PluginScope } from '../../core/plugins';
import { SheetComponent } from '../../shared/sheet.component';
import { PluginPlaceComponent } from './plugin-place.component';

/**
 * *Install {name}* (docs/PLUGINS.md): where it goes — everywhere, or one
 * project for everyone or only you, the project picked from the ones Claude
 * Code knows (or typed) — then Claude Code installs it. When its
 * marketplace runs a command to install it, the sheet shows that command
 * and runs it only on *Run it and install*.
 */
@Component({
  selector: 'mc-plugin-install-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [PluginPlaceComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet
      [open]="!!plugin()"
      [title]="'Install {name}' | t: { name: plugin()?.name ?? '' }"
      (closed)="closed.emit()"
    >
      @if (plugin(); as p) {
        @if (p.description) {
          <p class="muted small">{{ p.description }}</p>
        }
        @if (command(); as c) {
          <div class="notice warn small" role="alert">
            <p>
              {{
                'Its marketplace installs it by running this command on this computer. Run it only if you trust where it comes from:'
                  | t
              }}
            </p>
            <pre
              class="cmd"
            ><code>{{ c.command || ('(the marketplace shows no command text)' | t) }}</code></pre>
          </div>
          <div class="acts">
            <button
              class="btn danger"
              type="button"
              [disabled]="busy()"
              (click)="install(c.sha256)"
            >
              {{ busy() ? ('Installing…' | t) : ('Run it and install' | t) }}
            </button>
            <button class="btn ghost" type="button" (click)="closed.emit()">
              {{ 'Cancel' | t }}
            </button>
          </div>
        } @else {
          <mc-plugin-place [accountName]="accountName()" [(scope)]="scope" [(project)]="project" />
          <p class="muted small">
            {{
              'A plugin can run commands on this computer (its hooks and MCP servers). Install plugins only from marketplaces you trust.'
                | t
            }}
          </p>
          @if (error()) {
            <p class="notice error small" role="alert">{{ error() }}</p>
          }
          <div class="acts">
            <button
              class="btn primary"
              type="button"
              [disabled]="busy() || (scope() !== 'user' && !project())"
              (click)="install()"
            >
              {{ busy() ? ('Installing…' | t) : ('Install' | t) }}
            </button>
            <button class="btn ghost" type="button" (click)="closed.emit()">
              {{ 'Cancel' | t }}
            </button>
          </div>
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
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
        gap: 0.5rem;
        margin-top: 0.75rem;
      }
    `,
  ],
})
export class PluginInstallSheetComponent {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);

  /** The plugin to install (null: closed). */
  readonly plugin = input<Offer | null>(null);
  /** The account whose plugins (none: the Default). */
  readonly account = input<string>('');
  readonly accountName = input('');
  /** A project to offer first (the page's). */
  readonly initialProject = input<string>('');
  readonly closed = output<void>();
  /** It was installed: where, and whose it is. */
  readonly installed = output<{ plugin: Offer; scope: PluginScope; account: string }>();

  protected readonly scope = signal<PluginScope>('user');
  protected readonly project = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** The command its marketplace runs, to be accepted. */
  protected readonly command = signal<{ command: string; sha256: string } | null>(null);

  /** Counts what the window was opened for: late answers are dropped. */
  private gen = 0;

  constructor() {
    effect(() => {
      this.plugin();
      untracked(() => {
        this.gen++;
        this.busy.set(false);
        this.scope.set('user');
        this.project.set(this.initialProject());
        this.error.set('');
        this.command.set(null);
      });
    });
  }

  protected async install(acceptCommand?: string): Promise<void> {
    const p = this.plugin();
    if (!p || this.busy()) return;
    const [scope, account] = [this.scope(), this.account()];
    const gen = this.gen;
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.installPlugin({
        plugin: p.id,
        scope,
        ...(scope !== 'user' ? { project: this.project() } : {}),
        ...(account ? { account } : {}),
        ...(acceptCommand ? { acceptCommand } : {}),
      });
      this.installed.emit({ plugin: p, scope, account });
    } catch (e) {
      if (gen !== this.gen) {
        // Its window is closed: what it needs is told all the same.
        this.notices.error(e, undefined, p.name);
      } else if (e instanceof ApiError && e.code === 'confirm_command' && !acceptCommand) {
        this.command.set({ command: e.detail('command'), sha256: e.detail('sha256') });
      } else {
        this.command.set(null);
        this.error.set(describeError(e).text || tr('It could not be installed.'));
      }
    } finally {
      if (gen === this.gen) this.busy.set(false);
    }
  }
}
