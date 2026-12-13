import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';

import {
  MAIN_SERVER,
  ServerAccount,
  ServerStatus,
  exposureOf,
  exposureWarning,
  keyWords,
  reachWords,
  serverAccount,
  tunnelHint,
} from '../../core/api-servers';
import { AccountsService } from '../../core/accounts.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { AccountRef } from '../../core/models';
import { AccountChipComponent } from '../../shared/account-chip.component';
import { IconComponent } from '../../shared/icon.component';

interface Row {
  s: ServerStatus;
  account: ServerAccount;
  /** Its account's chip, when it names one that exists. */
  chip: Pick<AccountRef, 'name' | 'color' | 'kind'> | null;
  /** Running, open to tunnels and without a key: no token from anywhere. */
  open: boolean;
  /** Where it can be reached from, and whether it has a key, in words. */
  reach: string;
  key: string;
  /** Who can use it without its key, while it runs and anybody can. */
  warning: string | null;
  /** Who may call it through the tunnel that points at it (when the
   * warning doesn't already say). */
  tunnel: string | null;
}

/**
 * The API servers (docs/ACCOUNTS.md §13.6 item 5), main first: each with its
 * state, port, where it can be reached from, its key (or none), account
 * (and "only this account") and the tunnel that points at it — and, while it
 * runs, who can use it without a key when anybody beyond this computer can;
 * picking one shows its panel. Shown only while a server besides the main
 * one exists.
 */
@Component({
  selector: 'mc-api-server-list',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [AccountChipComponent, IconComponent, TPipe],
  template: `
    <section class="card servers" [attr.aria-label]="'API servers' | t">
      @for (r of rows(); track r.s.id) {
        <button
          type="button"
          class="srv"
          [class.on]="r.s.id === selected()"
          [attr.aria-pressed]="r.s.id === selected()"
          (click)="picked.emit(r.s.id)"
        >
          <span class="dot" [class.live]="r.s.running" aria-hidden="true"></span>
          <span class="smain">
            <span class="sline">
              <strong class="sname">{{ r.s.name }}</strong>
              <span class="badge" [class.working]="r.s.running">{{
                r.s.running ? ('running' | t) : ('stopped' | t)
              }}</span>
              @if (r.open) {
                <span class="badge warn">{{ 'open to tunnels' | t }}</span>
              }
            </span>
            <span class="meta muted small">
              @if (r.s.port) {
                <span>{{ 'port {port}' | t: { port: r.s.port } }}</span>
                <span class="sep" aria-hidden="true">·</span>
              }
              <span class="reach">{{ r.reach }}</span>
              <span class="sep" aria-hidden="true">·</span>
              <span class="key" [class.warn-text]="!!r.warning">{{ r.key }}</span>
              <span class="sep" aria-hidden="true">·</span>
              @if (r.chip) {
                <mc-account-chip [account]="r.chip" />
              } @else if (r.account.missing) {
                <span class="warn-text">{{ 'its account was removed' | t }}</span>
              } @else if (r.account.id) {
                <span>{{ r.account.name }}</span>
              } @else {
                <span>{{ 'automatic account' | t }}</span>
              }
              @if (r.account.only) {
                <span class="sep" aria-hidden="true">·</span>
                <span>{{ 'only this account' | t }}</span>
              }
            </span>
            @if (r.s.exposedByTunnel) {
              <span class="tunnel small">
                <mc-icon name="globe" [size]="13" />
                @if (r.s.tunnelUrl) {
                  <span
                    >{{ 'A tunnel points at it:' | t }}
                    <span class="mono">{{ r.s.tunnelUrl }}</span></span
                  >
                } @else {
                  <span>{{ 'A tunnel points at it' | t }}</span>
                }
              </span>
              @if (r.tunnel) {
                <span class="tunnel-who muted small">{{ r.tunnel }}</span>
              }
            }
            @if (r.warning) {
              <span class="exposed small" role="note">{{ r.warning }}</span>
            }
          </span>
        </button>
      }
      <div class="addrow">
        <button class="btn ghost small" type="button" (click)="add.emit()">
          <mc-icon name="plus" [size]="15" /> {{ 'Add API server' | t }}
        </button>
        <span class="muted small">{{
          'Another port with its own reach, key and settings.' | t
        }}</span>
      </div>
    </section>
  `,
  styles: [
    `
      .servers {
        display: flex;
        flex-direction: column;
        padding: 0.35rem;
      }
      .srv {
        appearance: none;
        display: flex;
        align-items: flex-start;
        gap: 0.65rem;
        width: 100%;
        min-height: var(--tap);
        padding: 0.6rem 0.65rem;
        border: 1px solid transparent;
        border-radius: var(--radius-sm);
        background: transparent;
        color: var(--text);
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .srv + .srv {
        margin-top: 2px;
      }
      .srv:hover {
        background: var(--panel-2);
      }
      .srv.on {
        border-color: var(--accent);
        background: var(--accent-soft);
      }
      .dot {
        flex: 0 0 auto;
        width: 0.6rem;
        height: 0.6rem;
        margin-top: 0.4rem;
        border-radius: 50%;
        background: var(--faint);
      }
      .dot.live {
        background: var(--green);
      }
      .smain {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .sline {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.4rem;
      }
      .sname {
        overflow-wrap: anywhere;
      }
      .meta {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.2rem 0.4rem;
      }
      .sep {
        color: var(--faint);
      }
      .warn-text {
        color: var(--amber);
      }
      .tunnel {
        display: flex;
        align-items: flex-start;
        gap: 0.3rem;
        color: var(--amber);
        overflow-wrap: anywhere;
        min-width: 0;
      }
      .tunnel mc-icon {
        margin-top: 0.1rem;
      }
      .tunnel .mono {
        color: var(--text);
      }
      .tunnel-who {
        padding-left: calc(13px + 0.3rem);
      }
      .exposed {
        color: var(--amber);
        font-weight: 600;
      }
      .addrow {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.2rem 0.6rem;
        padding: 0.3rem 0.2rem 0.1rem;
        border-top: 1px solid var(--border);
        margin-top: 0.35rem;
      }
    `,
  ],
})
export class ApiServerListComponent {
  private accounts = inject(AccountsService);

  readonly servers = input.required<ServerStatus[]>();
  /** The server whose panel shows. */
  readonly selected = input<string>(MAIN_SERVER);
  readonly picked = output<string>();
  readonly add = output<void>();

  protected readonly rows = computed<Row[]>(() =>
    this.servers().map((s) => {
      const account = serverAccount(s, (id) => this.accounts.byId(id)?.name);
      const a = account.id && !account.missing ? this.accounts.byId(account.id) : undefined;
      const warning = exposureWarning(s);
      return {
        s,
        account,
        chip: a ? { name: a.name, color: a.color, kind: a.kind } : null,
        open: s.running && exposureOf(s) === 'everything',
        reach: reachWords(s.defaults.access),
        key: keyWords(s),
        warning,
        tunnel: s.exposedByTunnel && !warning ? tunnelHint(s) : null,
      };
    }),
  );
}
