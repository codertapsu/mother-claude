import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { GROUP_COLORS, SessionBrowserView } from '../../core/browser';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { SessionBrowser, SessionSummary } from '../../core/models';
import { NoticeService } from '../../core/notice.service';
import { NowService } from '../../core/now.service';
import { RealtimeService } from '../../core/realtime.service';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** How often an open sheet reads another computer's session again (its
 * browser frames don't come here). */
const REMOTE_EVERY_MS = 5000;

/**
 * A session's browser tabs (docs/BROWSER.md): a chip in its header row —
 * the tab group's colour and how many tabs, or that the user stopped it —
 * shown once the session used the browser (`SessionSummary.browser`), which
 * opens a sheet with the tabs (`GET /api/sessions/{id}/browser`): each
 * one's title and address (origin and path, never a query), the one it acts
 * in marked; the browser, whether it is connected, the last action. This
 * computer's sessions also get *Stop* (or *Resume* while stopped) and a
 * link to Browser; another computer's are read through its proxy (its See
 * permission) and changed there. The sheet reads again on every browser
 * frame here, when the summary changes, and every few seconds for another
 * computer's session.
 */
@Component({
  selector: 'mc-session-browser',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, RouterLink, SheetComponent, TimeAgoComponent, TPipe],
  host: { style: 'display: contents' },
  template: `
    @if (session().browser; as b) {
      <button
        class="pick"
        type="button"
        [class.off]="!b.connected || !!b.stoppedUntil"
        [title]="chipTitle()"
        [attr.aria-label]="chipTitle()"
        (click)="open()"
      >
        @if (b.stoppedUntil) {
          <mc-icon name="pauseCircle" [size]="13" />
        } @else {
          <span class="sw" [style.background]="swatch(b.color)" aria-hidden="true"></span>
        }
        <span class="pv">{{ chipText() }}</span>
      </button>

      <mc-sheet [open]="opened()" [title]="'Browser tabs' | t" (closed)="close()">
        @if (view(); as v) {
          @if (v.lease; as l) {
            <p class="where">
              <span class="sw" [style.background]="swatch(l.color)" aria-hidden="true"></span>
              <span>
                {{ 'In {browser}' | t: { browser: l.browserName } }}
                @if (!l.connected) {
                  <span class="muted"> · {{ 'not connected' | t }}</span>
                }
                @if (l.lastUsed) {
                  <span class="muted">
                    · {{ 'last action' | t }} <mc-time [ms]="l.lastUsed"
                  /></span>
                }
              </span>
            </p>
            @if (v.tabs.length) {
              <ul class="tabs">
                @for (t of v.tabs; track t.tabId) {
                  <li class="tab" [class.active]="t.active" [attr.data-tab]="t.tabId">
                    <span class="ttitle">
                      {{ t.title || t.url }}
                      @if (t.active) {
                        <span class="badge">{{ 'active' | t }}</span>
                      }
                    </span>
                    @if (t.title) {
                      <!-- A space between the title and the address, for whoever reads the text. -->
                      {{ ' ' }} <span class="turl muted small">{{ t.url }}</span>
                    }
                  </li>
                }
              </ul>
            } @else {
              <p class="muted small">{{ 'No tab with a page yet.' | t }}</p>
            }
          } @else if (v.stop; as st) {
            <p class="where">
              <mc-icon name="pauseCircle" [size]="15" />
              <span>
                {{ 'Stopped' | t }} <mc-time [ms]="st.at" /> ·
                {{
                  'its browser actions are refused for {n} s more' | t: { n: secondsLeft(st.until) }
                }}
              </span>
            </p>
          } @else {
            <p class="muted small">{{ 'It is not using the browser now.' | t }}</p>
          }
          @if (error()) {
            <p class="error-text small" role="alert">{{ error() }}</p>
          }
          <div class="acts">
            @if (machine) {
              <p class="muted small">
                {{ 'Its browser is on {name}: stop it from there.' | t: { name: machine.name() } }}
              </p>
            } @else {
              @if (v.lease) {
                <button class="btn danger small" type="button" [disabled]="busy()" (click)="stop()">
                  <mc-icon name="stop" [size]="13" /> {{ 'Stop' | t }}
                </button>
              } @else if (v.stop) {
                <button class="btn small" type="button" [disabled]="busy()" (click)="resume()">
                  {{ 'Resume' | t }}
                </button>
              }
              <a class="btn ghost small" routerLink="/browser" (click)="close()">{{
                'Browser settings' | t
              }}</a>
            }
          </div>
        } @else if (error()) {
          <p class="error-text small" role="alert">{{ error() }}</p>
        } @else {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        }
      </mc-sheet>
    }
  `,
  styles: [
    `
      .pick {
        appearance: none;
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
        min-height: 32px;
        padding: 0.1rem 0.55rem;
        border-radius: 0.5rem;
        border: 1px solid var(--border-strong);
        background: var(--panel);
        color: var(--text);
        font: inherit;
        font-size: 0.78rem;
        white-space: nowrap;
        cursor: pointer;
      }
      .pick:focus-visible {
        outline: 2px solid var(--focus);
        outline-offset: 1px;
      }
      .pick.off {
        border-style: dashed;
        color: var(--muted);
      }
      .pick mc-icon {
        color: var(--muted);
      }
      .sw {
        width: 0.7rem;
        height: 0.7rem;
        border-radius: 0.2rem;
        flex: 0 0 auto;
      }
      .where {
        display: flex;
        align-items: center;
        gap: 0.45rem;
        margin: 0 0 0.6rem;
      }
      .tabs {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
      }
      .tab {
        display: flex;
        flex-direction: column;
        gap: 0.1rem;
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-radius: 0.5rem;
        min-width: 0;
      }
      .tab.active {
        border-color: var(--accent);
      }
      .ttitle {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      .turl {
        overflow-wrap: anywhere;
      }
      .badge {
        margin-left: 0.35rem;
        font-weight: 400;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.45rem;
        margin-top: 0.8rem;
      }
      .acts p {
        margin: 0;
      }
      @media (max-width: 767px), (pointer: coarse) {
        .pick {
          min-height: 36px;
        }
      }
    `,
  ],
})
export class SessionBrowserComponent {
  readonly session = input.required<SessionSummary>();

  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);
  private readonly notices = inject(NoticeService);
  private readonly clock = inject(NowService);
  protected readonly machine = inject(MachineContext, { optional: true });

  protected readonly opened = signal(false);
  protected readonly view = signal<SessionBrowserView | null>(null);
  protected readonly error = signal('');
  protected readonly busy = signal(false);

  protected readonly chipText = computed(() => {
    const b = this.session().browser;
    if (!b) return '';
    if (b.stoppedUntil) return tr('Browser stopped');
    if (!b.tabs) return tr('Browser');
    return b.tabs === 1 ? tr('1 tab') : tr('{n} tabs', { n: b.tabs });
  });

  protected readonly chipTitle = computed(() => {
    const b: SessionBrowser | undefined = this.session().browser;
    if (!b) return '';
    if (b.stoppedUntil)
      return tr('Its browser use is stopped in {browser}', { browser: b.browser });
    return b.connected
      ? tr('Browser tabs in {browser}', { browser: b.browser })
      : tr('Browser tabs in {browser} (not connected)', { browser: b.browser });
  });

  constructor() {
    // Read again while open: on every browser frame here, and when the
    // summary says something changed.
    const sub = this.realtime.browser$.subscribe(() => {
      if (this.opened()) void this.load();
    });
    effect(() => {
      const b = this.session().browser;
      void b;
      if (untracked(this.opened)) void untracked(() => this.load());
    });
    // Another computer's frames for its browser don't come here.
    const timer = this.machine
      ? setInterval(() => {
          if (this.opened()) void this.load();
        }, REMOTE_EVERY_MS)
      : null;
    inject(DestroyRef).onDestroy(() => {
      sub.unsubscribe();
      if (timer) clearInterval(timer);
    });
  }

  protected swatch(color: string | undefined): string {
    return GROUP_COLORS[color ?? ''] ?? 'var(--faint)';
  }

  protected secondsLeft(until: number): number {
    return Math.max(0, Math.ceil((until - this.clock.now()) / 1000));
  }

  protected open(): void {
    this.opened.set(true);
    void this.load();
  }

  protected close(): void {
    this.opened.set(false);
  }

  private async load(): Promise<void> {
    try {
      this.view.set(await this.api.getSessionBrowser(this.session().id));
      this.error.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected async stop(): Promise<void> {
    await this.act(async () => {
      await this.api.stopBrowserSession(this.session().id);
      this.notices.success(tr('Stopped its browser use'));
    });
  }

  protected async resume(): Promise<void> {
    await this.act(async () => {
      await this.api.resumeBrowserSession(this.session().id);
      this.notices.success(tr('Its browser use goes on'));
    });
  }

  private async act(fn: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      await fn();
      await this.load();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
